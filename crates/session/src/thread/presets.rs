//! The preset list (#23): showing another preset than the active one, and making, copying, renaming and deleting
//! presets. The rules are core's ([`kanata_gui_core::presets`]); this runs them on the store and keeps the marks.

use std::path::Path;

use kanata_gui_core::check::{self, CheckOutcome};
use kanata_gui_core::edits::Edits;
use kanata_gui_core::fsutil;
use kanata_gui_core::instance::InstanceId;
use kanata_gui_core::kanata::locate::Located;
use kanata_gui_core::log;
use kanata_gui_core::presets::{self, Imported, List, Refusal};
use kanata_gui_core::service::Systemd;
use kanata_gui_core::settings::Claim;
use kanata_gui_core::store::{Loaded, Store};
use kanata_gui_core::templates::Template;
use kanata_gui_core::text::{self, Message};
use kanata_gui_core::text_preset;

use super::{Input, Runner, SwitchFrom};
use crate::state::{
    ConvertRefused, DangerAsk, Event, ImportClash, SelectNote, StartError, TextChecked, TextOpened,
    TextWarned, Verdict,
};

/// The name of the file the draft is copied to for `kanata --check`, in the state directory beside active.kbd.
const CHECK_FILE: &str = "check.kbd";

impl<S, E> Runner<S, E>
where
    S: Systemd + Send + Sync + 'static,
    E: Fn(Event),
{
    /// Takes a command about the preset list.
    pub(super) fn handle_presets(&mut self, input: Input) {
        let result = match input {
            Input::SelectPreset(name, confirmed) => self.select(name, confirmed),
            Input::CreatePreset => self.create(),
            Input::CreateFromTemplate(template) => self.create_from_template(template),
            Input::DuplicatePreset(name) => self.duplicate(&name),
            Input::ConvertPreset(name) => self.convert(&name),
            Input::RenamePreset(from, to) => self.rename(&from, to),
            Input::DeletePreset(name) => self.delete(&name),
            Input::SwitchPreset(name) => self.switch(name, false),
            Input::SwitchPresetConfirmed(name) => self.switch(name, true),
            Input::SwitchPresetFromTray(name) => self.switch_from_tray(name),
            Input::ImportPreset(path, name) => self.import(&path, name.as_deref()),
            Input::ExportPreset(name, path) => self.export(&name, &path),
            Input::CreateTextPreset => self.create_text(),
            Input::OpenText(name) => self.open_text(&name),
            Input::CheckText(name, text) => self.check_text(name, &text),
            Input::SaveText(name, text) => self.save_text(name, &text),
            Input::RunText(name, text) => self.run_text(name, text, false),
            Input::RunTextConfirmed(name, text) => self.run_text(name, text, true),
            _ => Ok(()),
        };
        if let Err(refusal) = result {
            log::warn(&format!(
                "preset list: {}",
                text::english(&refusal.message())
            ));
            (self.emit)(Event::PresetRefused(refusal));
        }
    }

    /// Runs `name` for a global shortcut. A press that cannot be followed (a change on trial, a switch running, a preset
    /// never kept) is dropped with a line in the log: no refusal reaches the window, so a held key is no flood of notices.
    pub(super) fn switch_from_shortcut(&mut self, name: String) {
        if self.locked() {
            log::info("a shortcut press is dropped: a change is on trial");
            return;
        }
        // the shortcuts act on the default instance (ADR 0029)
        if !self.show_instance(InstanceId::Default) {
            log::info("a shortcut press is dropped: the default instance cannot be shown now");
            return;
        }
        if let Err(refusal) = self.switch_from_tray(name) {
            log::info(&format!(
                "a shortcut press is dropped: {}",
                text::english(&refusal.message())
            ));
        }
    }

    /// Whether the window shows the active preset, the one kanata runs.
    pub(super) fn shows_active(&self) -> bool {
        self.selected.is_none() || self.selected == self.active
    }

    /// No change of the list while a change runs on trial: Keep saves the preset it was made in, and a revert puts the
    /// active one back by name.
    fn locked(&self) -> bool {
        self.changes.busy || self.changes.revert_in.is_some()
    }

    /// The list as it is now, read again when the store changed since.
    pub(super) fn list(&mut self) -> List {
        let locked = self.locked();
        if self.listed.is_none() {
            // why: a store whose directory an undo deleted is not made again by reading it
            let stored = self.parts.dirs.config.exists();
            let read = if stored {
                let wanted = self.active_preset();
                Store::open(&self.parts.dirs.config).and_then(|store| {
                    List::read(&store, wanted.as_deref(), self.selected.as_deref(), locked)
                })
            } else {
                Ok(List::default())
            };
            // a preset removed outside the app is no longer one the user kept (ADR 0022); with no store there is nothing
            // to compare, and writing the state would make the directory an undo deleted again
            if stored
                && let Ok(read) = &read
                && self
                    .remembered
                    .value()
                    .kept
                    .iter()
                    .any(|name| read.get(name).is_none())
            {
                self.change_kept(|kept| kept.retain(|name| read.get(name).is_some()));
            }
            self.listed = Some(read.unwrap_or_else(|e| {
                log::error(&format!("the presets cannot be listed: {e}"));
                List::default()
            }));
        }
        let mut list = self.listed.clone().unwrap_or_default();
        list.locked = locked;
        list.unapplied = self.edits.as_ref().is_some_and(Edits::is_dirty);
        list
    }

    /// Sends the list when it differs from the one sent last.
    pub(super) fn publish_presets(&mut self) {
        let list = self.list();
        if self.presets_sent.as_ref() != Some(&list) {
            self.presets_sent = Some(list.clone());
            (self.emit)(Event::Presets(Box::new(list)));
        }
    }

    /// Runs `change` on the store and the list as the store holds it now (a file may have come or gone since the list
    /// was read), then reads the list again, whether the change worked or not.
    fn on_store<T>(
        &mut self,
        change: impl FnOnce(&Store, &List) -> Result<T, Refusal>,
    ) -> Result<T, Refusal> {
        self.listed = None;
        let list = self.list();
        self.listed = None;
        let store =
            Store::open(&self.parts.dirs.config).map_err(|e| Refusal::Store(e.to_string()))?;
        change(&store, &list)
    }

    /// Shows `name`; asks first, unless `confirmed`, when the changes of the one shown would go.
    fn select(&mut self, name: String, confirmed: bool) -> Result<(), Refusal> {
        let list = self.list();
        list.may_select(&name)?;
        if list.selected() == Some(name.as_str()) {
            return Ok(());
        }
        if !confirmed && self.changes.asks_before_leaving() {
            (self.emit)(Event::ConfirmSelect(SelectNote { name }));
            return Ok(());
        }
        if let Some(edits) = &mut self.edits {
            edits.discard();
        }
        self.selected = Some(name);
        self.read_preset();
        Ok(())
    }

    /// Runs `name` in place of the active preset, on trial. Not while the shown preset has changes that are not
    /// applied, which a switch would lose without the question selecting asks. With no active preset (a first run, or
    /// an active.kbd the app did not write) the switch runs all the same.
    fn switch(&mut self, name: String, confirmed: bool) -> Result<(), Refusal> {
        let list = self.list();
        list.may_switch(&name)?;
        let previous = list.active().map(str::to_owned);
        if previous.as_deref() == Some(name.as_str()) {
            return Ok(());
        }
        if self.state.busy || self.changes.busy {
            return Err(Refusal::Locked);
        }
        let store =
            Store::open(&self.parts.dirs.config).map_err(|e| Refusal::Store(e.to_string()))?;
        let loaded = store
            .load(&name)
            .map_err(|e| Refusal::Store(e.to_string()))?;
        if let Loaded::Text(text) = &loaded
            && !self.cmd_is_confirmed(&name, None, text, confirmed)
        {
            return Ok(());
        }
        log::info(&format!("switching from the preset {previous:?} to {name}"));
        self.switching_from = Some(SwitchFrom {
            previous: previous.clone(),
            keep_at_once: false,
        });
        self.start_apply(name, loaded, previous);
        Ok(())
    }

    /// Runs `name` as `Runner::switch` does, for the tray: only a preset that was kept before, which the user has seen
    /// work, since nobody answers a countdown there; Keep follows the apply at once (`SwitchFrom::keep_at_once`).
    fn switch_from_tray(&mut self, name: String) -> Result<(), Refusal> {
        let list = self.list();
        let offered =
            list.active() == Some(name.as_str()) || self.remembered.value().kept.contains(&name);
        if !offered {
            // why: the tray cannot show the countdown, so a preset the user never kept is not one it can run
            return Err(Refusal::NotKept(name));
        }
        self.switch(name, false)?;
        if let Some(from) = &mut self.switching_from {
            from.keep_at_once = true;
        }
        Ok(())
    }

    fn create(&mut self) -> Result<(), Refusal> {
        let base = text::show(&Message::PresetNewName).text;
        let layout = self.layout_check().current();
        let custom = self.custom_geometry();
        let name = self.on_store(|store, list| match &custom {
            Some(geometry) => presets::create_on_geometry(store, list, &base, geometry, None),
            None => presets::create(store, list, &base, layout),
        })?;
        log::info(&format!("made the preset {name}"));
        Ok(())
    }

    /// Makes a text preset with the starter text.
    fn create_text(&mut self) -> Result<(), Refusal> {
        let base = text::show(&Message::TextPresetNewName).text;
        let name = self.on_store(|store, list| presets::create_text(store, list, &base))?;
        log::info(&format!("made the text preset {name}"));
        Ok(())
    }

    /// Sends the text of the text preset `name`.
    fn open_text(&mut self, name: &str) -> Result<(), Refusal> {
        let text = self.on_store(|store, list| presets::open_text(store, list, name))?;
        (self.emit)(Event::TextOpened(TextOpened {
            name: name.to_owned(),
            text,
        }));
        Ok(())
    }

    /// What `kanata --check` says of `text`, run on a file staged beside active.kbd, where it would be read from: the
    /// check that gates a run ([ADR 0003](../../../../docs/adr/0003-drive-kanata.md)). The text is never run here.
    fn check_of(&self, text: &str) -> Verdict {
        let chosen = self.settings.value().kanata.clone();
        let kanata = match (self.parts.kanata)(chosen.as_deref()) {
            Located::Found {
                path,
                tcp_server: true,
                ..
            } => path,
            other => return Verdict::Unchecked(StartError::NoKanata(other).message()),
        };
        let unchecked = |e: &dyn std::fmt::Display| {
            Verdict::Unchecked(Message::TextUnchecked {
                detail: e.to_string(),
            })
        };
        let state_dir = &self.parts.dirs.state;
        if let Err(e) = fsutil::ensure_private_dir(state_dir) {
            return unchecked(&e);
        }
        // dropped, the staged file goes
        let staged = match fsutil::stage(&state_dir.join(CHECK_FILE), text.as_bytes()) {
            Ok(staged) => staged,
            Err(e) => return unchecked(&e),
        };
        match check::check_file(&kanata, staged.path()) {
            Ok(CheckOutcome::Valid { .. }) => Verdict::Valid,
            Ok(CheckOutcome::Invalid { diagnostics }) => Verdict::Invalid { diagnostics },
            Err(e) => unchecked(&e),
        }
    }

    /// Tells the frontend what kanata says of `text`, and what it uses that needs `cmd`. Nothing is saved or run.
    fn check_text(&mut self, name: String, text: &str) -> Result<(), Refusal> {
        if text.len() > text_preset::MAX_BYTES {
            return Err(Refusal::TextTooBig);
        }
        let verdict = self.check_of(text);
        (self.emit)(Event::TextChecked(TextChecked {
            name,
            verdict,
            dangers: text_preset::dangers(text),
        }));
        Ok(())
    }

    /// Replaces the text of the text preset `name`, whether kanata accepts it or not.
    fn save_text(&mut self, name: String, text: &str) -> Result<(), Refusal> {
        self.on_store(|store, list| presets::save_text(store, list, &name, text))?;
        log::info(&format!("saved the text of the preset {name}"));
        self.read_preset();
        (self.emit)(Event::TextSaved(name));
        Ok(())
    }

    /// Runs the draft `text` as the active text preset `name`, on trial. kanata checks it first: a text it refuses is
    /// reported and nothing runs. Else it runs by a restart, as a switch to a text preset does; Keep saves the draft, and
    /// a revert leaves the stored text as it was.
    fn run_text(&mut self, name: String, text: String, confirmed: bool) -> Result<(), Refusal> {
        if self.state.busy || self.changes.busy {
            return Err(Refusal::Locked);
        }
        self.list().may_run_text(&name)?;
        if text.len() > text_preset::MAX_BYTES {
            return Err(Refusal::TextTooBig);
        }
        let verdict = self.check_of(&text);
        if verdict != Verdict::Valid {
            (self.emit)(Event::TextChecked(TextChecked {
                name,
                verdict,
                dangers: text_preset::dangers(&text),
            }));
            return Ok(());
        }
        if !self.cmd_is_confirmed(&name, Some(&text), &text, confirmed) {
            return Ok(());
        }
        log::info(&format!("running the draft text of the preset {name}"));
        // Keep saves the draft; a revert leaves the stored text as it was
        self.trial_text = Some((name.clone(), text.clone()));
        self.switching_from = Some(SwitchFrom {
            previous: Some(name.clone()),
            keep_at_once: false,
        });
        self.start_apply(name.clone(), Loaded::Text(text), Some(name));
        Ok(())
    }

    /// Whether kanata is one of the user's own: the settings name a program, or the bundled one was passed over for
    /// another. The bundled kanata is built without `cmd`; another may have it.
    fn own_kanata(&self) -> bool {
        let chosen = self.settings.value().kanata.clone();
        match (self.parts.kanata)(chosen.as_deref()) {
            Located::Found {
                bundled_problem, ..
            } => chosen.is_some() || bundled_problem.is_some(),
            _ => false,
        }
    }

    /// Whether `text`, which `name` runs, may go on: it uses nothing that needs `cmd`; or kanata is the bundled one, which
    /// refuses it, and the flag is sent; or the user confirmed. Else the question is sent (`draft` is the draft the run
    /// would use, none for a stored preset) and the run waits for the answer.
    fn cmd_is_confirmed(
        &self,
        name: &str,
        draft: Option<&str>,
        text: &str,
        confirmed: bool,
    ) -> bool {
        let dangers = text_preset::dangers(text);
        if dangers.is_empty() || confirmed {
            return true;
        }
        if self.own_kanata() {
            (self.emit)(Event::ConfirmDanger(DangerAsk {
                name: name.to_owned(),
                draft: draft.map(str::to_owned),
                dangers,
            }));
            return false;
        }
        (self.emit)(Event::TextWarned(TextWarned {
            name: name.to_owned(),
            dangers,
        }));
        true
    }

    /// Makes a preset of the template, named as the template is, on the layout in use.
    fn create_from_template(&mut self, template: Template) -> Result<(), Refusal> {
        let base = text::show(&template.name()).text;
        let layout = self.layout_check().current();
        let custom = self.custom_geometry();
        let name = self.on_store(|store, list| match &custom {
            Some(geometry) => {
                presets::create_on_geometry(store, list, &base, geometry, Some(template))
            }
            None => presets::create_from_template(store, list, &base, layout, template),
        })?;
        log::info(&format!("made the preset {name} from a template"));
        Ok(())
    }

    fn duplicate(&mut self, source: &str) -> Result<(), Refusal> {
        let base = text::show(&Message::PresetCopyName {
            name: source.to_owned(),
        })
        .text;
        let name = self.on_store(|store, list| presets::duplicate(store, list, source, &base))?;
        log::info(&format!("copied the preset {source} to {name}"));
        Ok(())
    }

    /// Makes an app preset of the text preset `name`, or says what blocks it (ADR 0030). The text is read by upstream's parser
    /// alone ([`kanata_gui_convert`]); nothing is run, and the text preset stays as it was.
    fn convert(&mut self, name: &str) -> Result<(), Refusal> {
        let text = self.on_store(|store, list| presets::open_text(store, list, name))?;
        let layout = self.layout_check().current();
        match kanata_gui_convert::convert(&text, layout) {
            Ok(preset) => {
                let created = self.on_store(|store, list| {
                    presets::create_converted(store, list, name, &preset)
                })?;
                log::info(&format!("converted the text preset {name} to {created}"));
                (self.emit)(Event::PresetConverted {
                    from: name.to_owned(),
                    name: created,
                });
            }
            Err(refusal) => {
                log::info(&format!(
                    "the text preset {name} cannot be converted: {} reasons",
                    refusal.reasons.len()
                ));
                (self.emit)(Event::ConvertRefused(ConvertRefused {
                    name: name.to_owned(),
                    reasons: refusal.messages(),
                }));
            }
        }
        Ok(())
    }

    /// Renames `from`; the marks, the state's active name and the changes follow it.
    fn rename(&mut self, from: &str, to: String) -> Result<(), Refusal> {
        self.on_store(|store, list| presets::rename(store, list, from, &to))?;
        log::info(&format!("renamed the preset {from} to {to}"));
        self.change_kept(|kept| {
            for name in kept.iter_mut().filter(|name| *name == from) {
                name.clone_from(&to);
            }
        });
        self.rename_in_state(from, &to);
        if self.selected.as_deref() == Some(from) {
            self.selected = Some(to.clone());
        }
        if self.running_preset.as_deref() == Some(from) {
            self.running_preset = Some(to.clone());
        }
        if let Some(edits) = &mut self.edits
            && edits.name() == from
        {
            edits.rename(to);
        }
        self.read_preset();
        Ok(())
    }

    /// Makes a preset of the file; a name another preset has is asked about, not taken.
    fn import(&mut self, path: &Path, name: Option<&str>) -> Result<(), Refusal> {
        let fallback = text::show(&Message::PresetNewName).text;
        let done =
            self.on_store(|store, list| presets::import(store, list, path, name, &fallback))?;
        match done {
            Imported::Done(name) => {
                log::info(&format!("imported {} as the preset {name}", path.display()));
                (self.emit)(Event::PresetImported(name));
            }
            Imported::Clash { name, suggested } => (self.emit)(Event::ImportClash(ImportClash {
                path: path.to_owned(),
                name,
                suggested,
            })),
        }
        Ok(())
    }

    /// Writes the stored preset to the file; the list does not change.
    fn export(&mut self, name: &str, path: &Path) -> Result<(), Refusal> {
        let store =
            Store::open(&self.parts.dirs.config).map_err(|e| Refusal::Store(e.to_string()))?;
        presets::export(&store, name, path)?;
        log::info(&format!("exported the preset {name} to {}", path.display()));
        (self.emit)(Event::PresetExported {
            name: name.to_owned(),
            path: path.to_owned(),
        });
        Ok(())
    }

    /// Writes `to` for `from` wherever the state names the preset an instance runs.
    fn rename_in_state(&mut self, from: &str, to: &str) {
        let mut state = self.remembered.value().clone();
        let mut changed = false;
        for running in state
            .active_preset
            .iter_mut()
            .chain(state.instances.values_mut())
            .filter(|running| running.as_str() == from)
        {
            to.clone_into(running);
            changed = true;
        }
        if changed && let Err(problem) = self.remembered.set(state) {
            self.settings_problem(problem);
        }
    }

    /// Whether an instance other than the shown one runs `name`: a keyboard's, or the default one while a keyboard's is
    /// shown.
    fn runs_elsewhere(&self, name: &str) -> bool {
        let state = self.remembered.value();
        let runs = |instance| {
            state
                .active(instance)
                .or_else(|| state.active(InstanceId::Default))
                == Some(name)
        };
        std::iter::once(InstanceId::Default)
            .chain(self.settings.value().keyboards.iter().map(Claim::id))
            .filter(|instance| *instance != self.shown)
            .any(runs)
    }

    fn delete(&mut self, name: &str) -> Result<(), Refusal> {
        if self.runs_elsewhere(name) {
            return Err(Refusal::RunsOnKeyboard(name.to_owned()));
        }
        self.on_store(|store, list| presets::delete(store, list, name))?;
        log::info(&format!("deleted the preset {name}"));
        self.change_kept(|kept| kept.retain(|kept| kept != name));
        if self.selected.as_deref() == Some(name) {
            self.selected = None;
        }
        self.read_preset();
        Ok(())
    }
}
