//! The active preset's changes (its keys and its layers, #20), the apply with its revert countdown, and Keep and Revert
//! (#65, [ADR 0012](../../../../docs/adr/0012-revert-outlives-the-app.md)).
//!
//! The changes stay in memory until they are kept: an apply runs them on trial behind the revert timer, Keep saves the
//! preset with them, and a revert (Revert, the timer, or a session that finds the timer lost) leaves them unapplied
//! again. A change is refused while one is on trial, so Keep never saves what kanata did not run.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use kanata_gui_core::activate::Setup;
use kanata_gui_core::apply::{self, Countdown};
use kanata_gui_core::chords::{ChordChange, SequenceChange};
use kanata_gui_core::edits::Edits;
use kanata_gui_core::instance::InstanceId;
use kanata_gui_core::kanata::locate::Located;
use kanata_gui_core::layers::LayerError;
use kanata_gui_core::log;
use kanata_gui_core::preset::{Action, LayerId, Preset};
use kanata_gui_core::revert::{self, Kept, Outcome, Reverted, Waits};
use kanata_gui_core::service::Systemd;
use kanata_gui_core::settings::Slot;
use kanata_gui_core::store::{Kind, Loaded, Store};
use kanata_gui_core::text::Message;

use super::{Answer, BoxedLink, Input, Runner};

/// How long before a record whose timer was lost, and whose revert here failed, is reverted again.
const ORPHAN_RETRY: Duration = Duration::from_secs(60);
use crate::state::{Answered, ApplyError, Event, Link};

impl<S, E> Runner<S, E>
where
    S: Systemd + Send + Sync + 'static,
    E: Fn(Event),
{
    /// Takes a command or an answer about the changes.
    pub(super) fn handle_changes(&mut self, input: Input) {
        match input {
            Input::SetKey(code, action) => self.set_key(code, &action),
            Input::ShowLayer(layer) => self.show_layer(Some(layer)),
            Input::AddLayer(name) => {
                if let Some(Ok(layer)) = self.change_layers(|p| p.add_layer(&name)) {
                    self.show_layer(Some(layer));
                }
            }
            Input::RenameLayer(layer, name) => {
                self.change_layers(|p| p.rename_layer(layer, &name));
            }
            Input::MoveLayer(layer, to) => {
                self.change_layers(|p| p.move_layer(layer, to));
            }
            Input::DeleteLayer(layer) => {
                if let Some(Ok(reset)) = self.change_layers(|p| p.delete_layer(layer)) {
                    log::info(&format!(
                        "deleted a layer, resetting {reset} keys that pointed at it"
                    ));
                    if self.shown_layer == Some(layer) {
                        self.show_layer(None);
                    }
                }
            }
            Input::SetUnmappedKeys(on) => {
                self.change_preset_settings(|p| p.set_process_unmapped_keys(on));
            }
            Input::ExcludeKeyboard(name, excluded) => {
                self.change_preset_settings(|p| p.set_device_excluded(&name, excluded));
            }
            Input::SetTapHoldTimings(timings) => {
                self.change_preset_settings(|p| p.set_tap_hold(timings));
            }
            Input::SetOneShotTimeout(timeout) => {
                self.change_preset_settings(|p| p.set_one_shot_timeout(timeout));
            }
            Input::SetDefcfgOptions(options) => {
                if let Err(refused) = options.check() {
                    (self.emit)(Event::DefcfgRefused(refused.message()));
                    return;
                }
                self.change_preset_settings(|p| p.set_defcfg_options(*options));
            }
            Input::SetMouseTimings(timings) => {
                self.change_preset_settings(|p| p.set_mouse(timings));
            }
            Input::ChangeChord(change) => self.change_chord(*change),
            Input::ChangeSequence(change) => self.change_sequence(*change),
            Input::Apply => self.apply(),
            Input::Discard => self.discard(),
            Input::Keep => self.keep(),
            Input::Revert => self.revert(),
            Input::Applied(result) => self.applied(result),
            Input::Answered(answered, held) => self.answered(answered, held),
            _ => {}
        }
    }

    /// Sets what the key with evdev `code` does on the shown layer, while no change is on trial.
    fn set_key(&mut self, code: u16, action: &Action) {
        if self.changes.busy || self.changes.revert_in.is_some() || !self.shows_active() {
            return;
        }
        if let Some(edits) = &mut self.edits {
            let layer = self
                .shown_layer
                .filter(|id| edits.edited().layer_at(*id).is_some())
                .or_else(|| edits.edited().layers.first().map(|l| l.id));
            if let Some(layer) = layer
                && edits.set(layer, code, action)
            {
                self.keyboard_stale = true;
            }
        }
    }

    /// Changes the active preset's settings (#31), while no change is on trial and the preset shown is the active one.
    fn change_preset_settings(&mut self, change: impl FnOnce(&mut Preset) -> bool) {
        if self.changes.busy || self.changes.revert_in.is_some() || !self.shows_active() {
            return;
        }
        if let Some(edits) = &mut self.edits {
            edits.change_settings(change);
        }
    }

    /// Changes the active preset's chords (#43), as [`Self::change_preset_settings`] does; a refused change is told with
    /// [`Event::ChordRefused`].
    fn change_chord(&mut self, change: ChordChange) {
        let mut refused = None;
        self.change_preset_settings(|p| {
            p.change_chord(change).unwrap_or_else(|e| {
                refused = Some(e);
                false
            })
        });
        match refused {
            Some(e) => {
                log::info(&format!("a change to the chords was refused: {e:?}"));
                (self.emit)(Event::ChordRefused(e.message()));
            }
            None => self.keyboard_stale = true,
        }
    }

    /// Changes the active preset's leader sequences (#70), as [`Self::change_chord`] does the chords; a refused change is
    /// told with [`Event::SequenceRefused`].
    fn change_sequence(&mut self, change: SequenceChange) {
        let mut refused = None;
        self.change_preset_settings(|p| {
            p.change_sequence(change).unwrap_or_else(|e| {
                refused = Some(e);
                false
            })
        });
        match refused {
            Some(e) => {
                log::info(&format!(
                    "a change to the leader sequences was refused: {e:?}"
                ));
                (self.emit)(Event::SequenceRefused(e.message()));
            }
            None => self.keyboard_stale = true,
        }
    }

    /// Shows the layer `layer` of the active preset, the base layer for none.
    fn show_layer(&mut self, layer: Option<LayerId>) {
        if self.shown_layer != layer {
            self.shown_layer = layer;
            self.keyboard_stale = true;
        }
    }

    /// Shows the base layer in place of a shown layer the edited preset no longer has, so a later layer that takes its id
    /// is not shown in its place.
    pub(super) fn forget_missing_layer(&mut self) {
        if let (Some(edits), Some(layer)) = (&self.edits, self.shown_layer)
            && edits.edited().layer_at(layer).is_none()
        {
            self.shown_layer = None;
        }
    }

    /// Changes the active preset's layers, while no change is on trial; what the change answered, `None` when there was
    /// nothing to change. A refused change is told with [`Event::LayerRefused`].
    fn change_layers<T>(
        &mut self,
        change: impl FnOnce(&mut Preset) -> Result<T, LayerError>,
    ) -> Option<Result<T, LayerError>> {
        // another preset shown is not run until it is switched to, so its layers stay as they are
        if self.changes.busy || self.changes.revert_in.is_some() || !self.shows_active() {
            return None;
        }
        let result = self.edits.as_mut()?.change_layers(change);
        match &result {
            Ok(_) => self.keyboard_stale = true,
            Err(e) => {
                log::info(&format!("a change to the layers was refused: {e:?}"));
                (self.emit)(Event::LayerRefused(e.message()));
            }
        }
        Some(result)
    }

    /// Drops the changes that are not applied.
    fn discard(&mut self) {
        if !self.changes.offers_apply() {
            return;
        }
        if let Some(edits) = &mut self.edits {
            edits.discard();
            self.keyboard_stale = true;
        }
        self.forget_missing_layer();
    }

    /// Runs the changes on trial, on their own thread: the apply waits on systemd and on kanata.
    fn apply(&mut self) {
        let Some(edits) = &self.edits else {
            return;
        };
        // another preset shown is not run until it is switched to
        if !self.changes.offers_apply() || self.state.busy || !self.shows_active() {
            return;
        }
        let (name, preset) = (edits.name().to_owned(), edits.edited().clone());
        let active = self.active_preset();
        self.start_apply(name, Loaded::App(preset), active);
    }

    /// Runs the stored preset `loaded`, named `name`, on trial, on its own thread. `active` is the active preset
    /// before, which a revert puts back.
    pub(super) fn start_apply(&mut self, name: String, loaded: Loaded, active: Option<String>) {
        self.changes.busy = true;
        self.state.busy = true;
        self.journal_stale = true;
        self.before_trial = Some((self.running_preset.clone(), self.running_kind));
        self.trial_kind = Some(match &loaded {
            Loaded::App(_) => Kind::App,
            Loaded::Text(_) => Kind::Text,
        });
        // the apply restarts kanata, which ends the connection anyway
        self.drop_link();
        let service = self.service();
        let systemd = self.parts.systemd.clone();
        let (find, chosen, uinput, connect) = (
            self.parts.kanata.clone(),
            self.settings.value().kanata.clone(),
            self.parts.uinput.clone(),
            self.parts.connect.clone(),
        );
        let (state_dir, wait, port, layout) = (
            self.parts.dirs.state.clone(),
            self.parts.wait,
            self.shown_port(),
            self.layout_check().current(),
        );
        self.link_port = port;
        // the change is on the shown instance alone (ADR 0029)
        let (instance, devices) = (self.shown, self.devices_of(self.shown));
        // the app wrote active.kbd only when the preset kanata runs is an app preset; unknown (kanata was running when
        // the app started) is the safe answer, a restart
        let previous_generated = self.running_kind == Some(Kind::App);
        let countdown = Countdown {
            ctl: self.parts.ctl.clone(),
            length: apply::COUNTDOWN,
            waits: Waits::default(),
            last_reload: self.last_reload.clone(),
            previous_generated,
            // a switch runs the stored preset, which has nothing to save; an edited app preset and the draft of a text
            // preset are what Keep saves, from the record, in whichever session answers (ADR 0025)
            save_trial: self.switching_from.is_none() || self.trial_text.is_some(),
        };
        let answer = Answer {
            input: self.input.clone(),
            fallback: Some(Input::Answered(
                Answered::Failed(Message::IoFailed {
                    detail: "the apply's thread ended without an answer".to_owned(),
                }),
                true,
            )),
        };
        thread::spawn(move || {
            let result = match find(chosen.as_deref()) {
                Located::Found {
                    path,
                    tcp_server: true,
                    ..
                } => {
                    let setup = Setup {
                        kanata: path,
                        state_dir,
                        instance,
                        devices,
                        port,
                        layout,
                        wait,
                    };
                    apply::apply_loaded(
                        &name,
                        &loaded,
                        active.as_deref(),
                        &service,
                        &*systemd,
                        |port| connect(port),
                        &setup,
                        &countdown,
                        &uinput(),
                    )
                }
                _ => Err(apply::Error::Activate(
                    kanata_gui_core::activate::Error::NoPreset,
                )),
            };
            answer.send(Input::Applied(result.map_err(|e| ApplyError(Arc::new(e)))));
        });
    }

    /// An apply ended.
    fn applied(
        &mut self,
        result: Result<(kanata_gui_core::activate::Activated, BoxedLink), ApplyError>,
    ) {
        self.state.busy = false;
        self.changes.busy = false;
        let worked = result.is_ok();
        let at_once = self
            .switching_from
            .as_ref()
            .is_some_and(|from| from.keep_at_once);
        let result = result.map(|(activated, link)| {
            log::info(&format!("applied preset {} on trial", activated.preset));
            self.running_preset = Some(activated.preset.clone());
            if self.switching_from.is_some() {
                // the preset runs on trial: it is the active one from now on, and a revert puts the old one back
                self.remember(&activated.preset);
                self.read_preset();
            }
            self.running_kind = self.trial_kind.take();
            // kanata now runs active.kbd, whatever it was reloaded from before
            self.last_reload = None;
            self.config_pid = None;
            self.adopt(link);
            self.state.link = Link::Connected {
                version: activated.version.clone(),
            };
            self.state.layer = Some(activated.layer.clone());
            activated
        });
        if let Err(e) = &result {
            log::error(&format!("apply failed: {}", e.0));
            self.switching_from = None;
            self.before_trial = None;
            self.trial_text = None;
        }
        self.follow_countdown();
        self.poll();
        self.publish();
        (self.emit)(Event::Applied(result));
        // a switch from the tray has no question to leave to the user: the countdown only guarded the apply
        if at_once && worked {
            self.keep();
        }
    }

    /// Keep: the timer stops, the record goes and the preset on trial is saved, which the record holds: the session that
    /// applied the change and any other (a restarted app, another frontend) keep it alike (ADR 0025).
    fn keep(&mut self) {
        if !self.changes.offers_keep() {
            return;
        }
        self.changes.busy = true;
        let (systemd, state_dir, config) = (
            self.parts.systemd.clone(),
            self.parts.dirs.state.clone(),
            self.parts.dirs.config.clone(),
        );
        let id = self.trial_id.clone();
        let answer = self.answer(false);
        thread::spawn(move || {
            let answered = match Store::open(&config) {
                Err(e) => Answered::Failed(Message::KeepFailed {
                    detail: e.to_string(),
                }),
                Ok(store) => match revert::keep_saving(&state_dir, &*systemd, &store) {
                    Ok(Kept::Kept) => Answered::Kept,
                    Ok(Kept::KeptUnsaved(detail)) => {
                        Answered::KeptUnsaved(Message::KeepFailed { detail })
                    }
                    // the preset on trial cannot be saved: nothing was kept, the countdown goes on
                    Ok(Kept::Refused(detail)) => Answered::Failed(Message::KeepRefused { detail }),
                    // the record went meanwhile: its marker says who answered it and how
                    Ok(Kept::NothingPending) => gone(&state_dir, id.as_deref()),
                    Ok(Kept::Reverting) => Answered::Reverting,
                    Err(e) => Answered::Failed(Message::KeepFailed {
                        detail: e.to_string(),
                    }),
                },
            };
            answer.send(Input::Answered(answered, false));
        });
    }

    /// Revert: the change on trial goes back at once.
    fn revert(&mut self) {
        if self.changes.offers_keep() {
            self.revert_now();
        }
    }

    /// Runs `kanata-gui-ctl`'s revert in this process, on its own thread: for Revert, and for a record whose timer was
    /// lost.
    fn revert_now(&mut self) {
        if self.state.busy {
            return;
        }
        self.changes.busy = true;
        self.state.busy = true;
        self.drop_link();
        let (systemd, state_dir, connect) = (
            self.parts.systemd.clone(),
            self.parts.dirs.state.clone(),
            self.parts.connect.clone(),
        );
        let id = self.trial_id.clone();
        let answer = self.answer(true);
        thread::spawn(move || {
            let answered = match revert::revert(
                &state_dir,
                &*systemd,
                |port| connect(port),
                &Waits::default(),
            ) {
                Ok(Reverted::Reverted) => Answered::Reverted,
                Ok(Reverted::NothingPending) => gone(&state_dir, id.as_deref()),
                Err(e) => Answered::Failed(Message::ApplyRevertFailed {
                    detail: e.to_string(),
                }),
            };
            answer.send(Input::Answered(answered, true));
        });
    }

    /// The answer of a thread that runs Keep (`held` false) or a revert (`held`: it holds the unit).
    fn answer(&self, held: bool) -> Answer {
        Answer {
            input: self.input.clone(),
            fallback: Some(Input::Answered(
                Answered::Failed(Message::IoFailed {
                    detail: "the answer's thread ended without an answer".to_owned(),
                }),
                held,
            )),
        }
    }

    /// Keep, Revert, or the revert of a lost timer ended.
    fn answered(&mut self, answered: Answered, held: bool) {
        // whether this session made the apply: another one (a restarted app, another frontend) has to read what the
        // answer changed from the disk
        let local = self.before_trial.is_some();
        self.changes.busy = false;
        if held {
            self.state.busy = false;
        }
        if matches!(
            answered,
            Answered::Kept | Answered::KeptUnsaved(_) | Answered::Reverted
        ) {
            // this answer is the one told, not a revert the countdown would find
            self.changes.revert_in = None;
            self.trial_id = None;
        }
        match &answered {
            Answered::Kept | Answered::KeptUnsaved(_) => {
                self.trial_kept(local, matches!(answered, Answered::Kept));
            }
            Answered::Reverted => self.trial_reverted(local),
            // the keep failed: the change is still on trial, so the window shows its countdown and Keep after all
            Answered::Failed(_) | Answered::Reverting => {
                if let Some(from) = &mut self.switching_from {
                    from.keep_at_once = false;
                }
            }
        }
        match &answered {
            Answered::Failed(message) => log::error(&format!(
                "keep or revert failed: {}",
                kanata_gui_core::text::english(message)
            )),
            Answered::KeptUnsaved(message) => log::error(&format!(
                "kept, but the preset was not saved: {}",
                kanata_gui_core::text::english(message)
            )),
            Answered::Kept | Answered::Reverted | Answered::Reverting => {}
        }
        self.follow_countdown();
        self.poll();
        self.publish();
        (self.emit)(Event::Answered(answered));
    }

    /// A change on trial was kept, by this session or another. `saved`: the preset on trial was saved.
    ///
    /// Another session (`local` false) holds neither the state the apply wrote nor what runs: it reads the state again, and
    /// what the kept preset is, before it marks it as kept (ADR 0022), and shows the stored preset, which the Keep saved
    /// from the record (ADR 0025).
    fn trial_kept(&mut self, local: bool, saved: bool) {
        if !local {
            self.remembered = Slot::open(&self.parts.dirs.state);
            self.running_preset = self.active_preset();
            self.running_kind = self
                .running_preset
                .as_deref()
                .and_then(|name| self.kind_of(name));
        }
        self.switching_from = None;
        self.before_trial = None;
        self.trial_text = None;
        // the preset that runs was confirmed: the tray offers it from now on (ADR 0022)
        if let Some(name) = self.active_preset() {
            self.mark_kept(&name);
        }
        if saved && let Some(edits) = &mut self.edits {
            edits.keep();
        }
        if !local {
            self.read_preset();
        }
    }

    /// A change on trial is gone and nothing says how it ended: nothing is claimed. The state and the stored preset are
    /// read again, and what kanata runs is not known.
    fn trial_unknown(&mut self) {
        self.remembered = Slot::open(&self.parts.dirs.state);
        self.running_preset = None;
        self.running_kind = None;
        self.switching_from = None;
        self.before_trial = None;
        self.trial_text = None;
        self.read_preset();
    }

    /// A change on trial was reverted, by Revert, by the timer or because its record vanished: what kanata runs is what
    /// it ran before, and after a switch the preset that was active is the active one again.
    ///
    /// `local`: this session made the apply. Another one holds neither what ran before nor the stored preset's state, so it
    /// reads the active preset the revert put back in state.toml and shows the stored preset again.
    fn trial_reverted(&mut self, local: bool) {
        self.trial_text = None;
        if !local {
            self.remembered = Slot::open(&self.parts.dirs.state);
            // what kanata runs is not known to a session that did not apply
            self.running_preset = None;
            self.running_kind = None;
            self.read_preset();
        }
        if let Some((preset, kind)) = self.before_trial.take() {
            self.running_preset = preset;
            self.running_kind = kind;
        }
        if let Some(previous) = self.switching_from.take() {
            self.set_active(previous.previous);
            self.read_preset();
        }
    }

    /// Reads the countdown from the revert timer. A record whose timer is gone and whose revert does not run is reverted
    /// at once (ADR 0012, "A record without a timer"); a record that went while nothing here answered was reverted by
    /// the timer.
    pub(super) fn follow_countdown(&mut self) {
        if self.changes.busy {
            return;
        }
        let state_dir = self.parts.dirs.state.clone();
        let record = match revert::read(&state_dir) {
            Ok(record) => record,
            Err(e) => {
                log::error(&format!("the revert record cannot be read: {e}"));
                return;
            }
        };
        let Some(record) = record else {
            if self.changes.revert_in.take().is_some() {
                // another session or the timer answered it: the record's marker says how
                let local = self.before_trial.is_some();
                let id = self.trial_id.take();
                match id.and_then(|id| revert::outcome(&state_dir, &id)) {
                    Some(Outcome::Kept) => {
                        self.trial_kept(local, true);
                        (self.emit)(Event::Answered(Answered::Kept));
                    }
                    Some(Outcome::Reverted) => {
                        self.trial_reverted(local);
                        (self.emit)(Event::Answered(Answered::Reverted));
                    }
                    None => self.trial_unknown(),
                }
            }
            return;
        };
        // a change on trial another session made shows its instance, whose countdown it is (ADR 0029)
        if let Some(instance) = record.instance
            && instance != self.shown
            && self.before_trial.is_none()
            && !self.state.busy
            && !self.claim_status.busy
            && (instance == InstanceId::Default || self.settings.value().claim(instance).is_some())
        {
            self.set_shown(instance);
        }
        self.trial_id = Some(record.id);
        let now = (self.parts.monotonic)();
        match revert::remaining(&*self.parts.systemd, now) {
            Ok(Some(left)) => {
                let seconds = u32::try_from(left.as_secs()).unwrap_or(u32::MAX);
                self.changes.revert_in =
                    Some(seconds.saturating_add(u32::from(left.subsec_nanos() > 0)));
            }
            Ok(None) => {
                // the timer fired and its revert runs, or it was lost: the change is still on trial until the record goes
                self.changes.revert_in = Some(0);
                let retry = self
                    .orphan_tried
                    .is_none_or(|at| at.elapsed() >= ORPHAN_RETRY);
                if retry && revert::orphaned(&state_dir, &*self.parts.systemd).unwrap_or(false) {
                    self.orphan_tried = Some(Instant::now());
                    log::info("a revert record has no timer: reverting it");
                    self.revert_now();
                }
            }
            Err(e) => log::error(&format!("the revert timer cannot be read: {e}")),
        }
    }

    /// Sends the changes when they differ from the ones sent last.
    pub(super) fn publish_changes(&mut self) {
        self.changes.editable = self.edits.is_some() && self.shows_active();
        self.changes.unapplied = self.edits.as_ref().is_some_and(Edits::is_dirty);
        // a switch from the tray is kept at once: its countdown is never shown, since nobody is there to answer it
        let at_once = self
            .switching_from
            .as_ref()
            .is_some_and(|from| from.keep_at_once);
        if !at_once && self.changes_sent.as_ref() != Some(&self.changes) {
            self.changes_sent = Some(self.changes.clone());
            (self.emit)(Event::Changes(self.changes.clone()));
        }
    }
}

/// What a thread that found no record answers: how the record ended, when its marker says (ADR 0025). Without it nothing is
/// claimed: the session reads the disk instead.
fn gone(state_dir: &std::path::Path, id: Option<&str>) -> Answered {
    match id.and_then(|id| revert::outcome(state_dir, id)) {
        Some(Outcome::Kept) => Answered::Kept,
        Some(Outcome::Reverted) => Answered::Reverted,
        None => Answered::Failed(Message::KeepFailed {
            detail: "the change was answered elsewhere, and how is not known".to_owned(),
        }),
    }
}
