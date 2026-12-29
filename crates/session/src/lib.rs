//! The session ([ADR 0008](../../../docs/adr/0008-session-and-frontends.md)): what any frontend needs between
//! `kanata-gui-core` and its widgets.
//!
//! A frontend starts one [`Session`] and then only talks to it: it sends commands (the methods of [`Session`]) and
//! is handed typed [`Event`]s on its UI thread. The session owns its threads:
//! - the session thread, which holds the state, follows the unit through systemd's announcements (and reads it every
//!   [`Parts::safety`] regardless), asks the layout every [`Parts::tick`] and decides what the window does;
//! - one thread per start or stop of kanata, since both block on systemd and the start also on kanata's answer;
//! - one thread per TCP link, which hands the link's events to the session thread. A link is made while the unit is
//!   running or starting, and dropped when it is not.
//!
//! None of them needs a call from the UI to keep going. Every event reaches the frontend's handler through the `ui`
//! closure of [`Session::start`], in the order the session made them.

mod autostart;
/// Fakes for the tests of the session and of a frontend; no release build enables the `fake` feature.
#[cfg(any(test, feature = "fake"))]
// why: a test double behind the `fake` feature: a broken fake or a misused one is a failed test, so it panics where the
// real implementation returns an error
#[expect(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "a test double panics on misuse"
)]
pub mod fake;
mod instance;
mod layout;
mod notify;
mod parts;
mod portal;
mod shortcuts;
mod state;
#[cfg(test)]
mod tests;
mod thread;
mod tray;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

pub use autostart::{Autostart, AutostartSeam, AutostartState, FileAutostart, PortalAutostart};
pub use instance::{Claim, Instance, claim, claim_session};
/// What a start that worked reports: the preset, kanata's version and its layer.
pub use kanata_gui_core::activate::Activated;
pub use kanata_gui_core::autostart::{Launch, Start};
pub use kanata_gui_core::chords::{ChordChange, SequenceChange};
pub use kanata_gui_core::defcfg_options::{DefcfgOptions, DetectMode, RawOption, RepeatRate};
pub use kanata_gui_core::devices::Row as KeyboardRow;
pub use kanata_gui_core::first_run::{KanataCheck, LayoutCheck, OtherKanata, Others};
pub use kanata_gui_core::instance::InstanceId;
pub use kanata_gui_core::keyboard::{
    ChordView, KeyView, KeyboardView, LayerTab, Neighbours, SequenceView,
};
pub use kanata_gui_core::layout::LayoutId;
pub use kanata_gui_core::preset::{
    Action, Chord, ChordRelease, LayerId, MouseTimings, SequenceInputMode, TapHoldTimings,
};
pub use kanata_gui_core::preset_settings::View as PresetSettings;
pub use kanata_gui_core::presets::{
    Item as PresetItem, List as PresetList, Refusal as PresetRefusal,
};
pub use kanata_gui_core::sandbox::UinputSetup;
pub use kanata_gui_core::service::UinputAccess;
pub use kanata_gui_core::settings::{Problem, Settings, WindowState};
pub use kanata_gui_core::setup::{Outcome as SetupOutcome, Verb};
pub use kanata_gui_core::templates::Template;
pub use kanata_gui_core::text_preset::Danger;
pub use layout::{
    Chain, Found, GnomeSource, KdeSource, Layout, LayoutSource, Source, SystemDefaultSource,
    TIMEOUT,
};
pub use notify::{DbusNotifier, Notification, NotificationId, Notifier, NotifierSeam, NotifyEvent};
pub use parts::{Connect, Dirs, Parts, version};
pub use shortcuts::{
    PortalShortcuts, ShortcutAction, ShortcutEvent, Shortcuts, ShortcutsSeam, ShortcutsState,
};
pub use state::{
    Access, Answered, ApplyError, Changes, Checks, ClaimRow, ConvertRefused, CustomLayout,
    DangerAsk, Data, Event, GeometryDraft, GeometryRow, ImportClash, KanataState, KanataWords,
    KeyboardClaims, LayerText, Link, LoginUnit, Notice, Offer, Order, OwnKanata, QuitNote,
    Recording, Refused, SelectNote, Severity, StartError, StopError, TextChecked, TextOpened,
    TextWarned, Undone, Unit, Verdict, danger_message,
};
use thread::Input;
pub use tray::{BACKGROUND, DbusTray, Tray, TrayEvent, TraySeam, background_owned, system_seams};

/// The variable that sets how much the app logs on stderr: `error`, `warn`, `info` (the default) or `debug`.
pub const LOG_VAR: &str = "KANATA_GUI_LOG";

/// Sets the log's level from [`LOG_VAR`]; a frontend calls it first in `main`. The lines go to stderr, which the journal
/// keeps when the desktop starts the app ([`kanata_gui_core::log`]).
pub fn init_logging() {
    let level = std::env::var(LOG_VAR)
        .ok()
        .and_then(|name| kanata_gui_core::log::Level::named(&name));
    kanata_gui_core::log::init(level.unwrap_or(kanata_gui_core::log::Level::Info));
}

/// Whether some app on the user's session bus owns the background name ([`BACKGROUND`]): an autostarted run that finds it
/// taken exits with code 0 ([ADR 0009](../../../docs/adr/0009-frontend-identity.md)).
#[must_use]
pub fn background_taken() -> bool {
    background_owned(&kanata_gui_core::service::dbus::BusAddress::Session)
}

/// A closure for the frontend's UI thread.
pub type Job = Box<dyn FnOnce() + Send>;

/// The frontend's handle on the session. Dropping it tells the session's threads to end, without waiting for a systemd
/// call that may hang; kanata keeps running, since it is a systemd user unit. [`Session::end`] waits.
pub struct Session {
    input: Sender<Input>,
    /// Set when the session is dropped, so the thread that serves the instance ends and gives the name up.
    stop: Arc<AtomicBool>,
    /// The session thread, until [`Session::end`] waits for it.
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Session {
    /// Starts the session on `parts`. `ui` runs a job on the frontend's UI thread; `handler` is called there with
    /// each event. The first events are the state of kanata and [`Order::Show`].
    pub fn start<S>(
        parts: Parts<S>,
        ui: impl Fn(Job) + Send + 'static,
        handler: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self
    where
        S: kanata_gui_core::service::Systemd + Send + Sync + 'static,
    {
        let (input, inputs) = channel();
        let handler = Arc::new(handler);
        let emit = move |event: Event| {
            let handler = handler.clone();
            ui(Box::new(move || handler(event)));
        };
        let thread = thread::spawn(parts, input.clone(), inputs, emit);
        Self {
            input,
            stop: Arc::new(AtomicBool::new(false)),
            thread: Some(thread),
        }
    }

    /// Serve the [`Instance`] this launch claimed: a second launch's call turns into [`Order::Raise`] with its
    /// activation token. The name is given up when the session is dropped.
    pub fn serve(&self, instance: Instance) {
        let input = self.input.clone();
        let stop = self.stop.clone();
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                if let Some(activation) = instance.next(Duration::from_millis(200)) {
                    // why: the session thread ends with the session, and then no one is left to raise
                    input.send(Input::Raise(activation.token)).ok();
                }
            }
        });
    }

    /// Start kanata on the active preset, or restart it when it runs.
    pub fn start_kanata(&self) {
        self.send(Input::Start);
    }

    /// Stop kanata.
    pub fn stop_kanata(&self) {
        self.send(Input::Stop);
    }

    /// Start recording a macro by typing it (#69, [ADR 0039](../../../docs/adr/0039-record-macros-with-kanata-paused.md)):
    /// kanata, which grabs the keyboard, is stopped so that the window reads the keys as the keyboard sends them. Told with
    /// [`Event::Recording`]: `Pausing` while kanata stops, then `On`; at once `On` when kanata does not run. Ignored while
    /// a start or a stop runs, or while recording already.
    pub fn start_recording(&self) {
        self.send(Input::StartRecording);
    }

    /// End the recording: kanata starts again if the recording stopped it, and [`Event::Recording`] tells `Off`.
    pub fn stop_recording(&self) {
        self.send(Input::StopRecording);
    }

    /// Ask for the keyboard access: the setup helper adds the user to the `input` and `uinput` groups, behind an
    /// administrator's password ([ADR 0014](../../../docs/adr/0014-privileged-setup.md)). The session runs it, never the
    /// frontend; it ends with [`Event::Access`] and [`Event::SetupEnded`]. In a Flatpak nothing runs, and the outcome
    /// carries the commands for the host. Ignored while a run is under way.
    pub fn set_up_access(&self) {
        self.send(Input::Setup(Verb::Add));
    }

    /// Ask for the diagnostic report: versions, kanata's path and version, the unit's and the link's state, the settings,
    /// the active preset, where the key labels come from and the journal lines a failed unit carries, with the home
    /// directory written as `~`. Answered at once by [`Event::Diagnostics`], from what the session holds, so it works
    /// while kanata is failed or out of reach. The frontend puts the text on the clipboard.
    pub fn diagnostics(&self) {
        self.send(Input::Diagnostics);
    }

    /// Take the user out of the `input` and `uinput` groups, as [`Session::set_up_access`] puts them in; the groups
    /// stay, and this session keeps them until the user logs out.
    pub fn remove_access(&self) {
        self.send(Input::Setup(Verb::Remove));
    }

    /// Undo the setup of this user's account ([ADR 0014](../../../docs/adr/0014-privileged-setup.md)): stop, disable and
    /// delete kanata's unit, delete the presets and settings when `delete_data` (they are kept otherwise), and take the
    /// user out of the groups as [`Session::remove_access`] does. The steps run one after the other, whatever the one
    /// before ended with, and the end is [`Event::Undone`]. Ignored while a start, a stop or a setup is under way.
    pub fn undo_setup(&self, delete_data: bool) {
        self.send(Input::Undo { delete_data });
    }

    /// Run the first-run checks again; they end with [`Event::Checks`].
    pub fn check_again(&self) {
        self.send(Input::CheckAgain);
    }

    /// Run the bundled kanata in place of the one the settings name: the setting is cleared and the checks run again.
    pub fn use_bundled_kanata(&self) {
        self.send(Input::UseBundledKanata);
    }

    /// Stop another kanata's user `unit` and keep it from starting at login, as a check offered; the checks run again
    /// after it.
    pub fn stop_other_kanata(&self, unit: String) {
        self.send(Input::StopOther(unit));
    }

    /// The user picked the physical layout `layout`: it is written to the settings.
    pub fn pick_layout(&self, layout: LayoutId) {
        self.send(Input::PickLayout(layout));
    }

    /// The user picked the imported keyboard geometry `id` (one of [`Checks::custom_layouts`]) as the physical layout.
    pub fn pick_custom_layout(&self, id: String) {
        self.send(Input::PickCustomLayout(id));
    }

    /// Read the KLE or QMK file at `path` as a keyboard geometry (#46). A QMK file with several layouts needs `layout`,
    /// one of them: without it [`Event::GeometryChoose`] lists them. Ends with [`Event::GeometryDraft`], or
    /// [`Event::GeometryRefused`] when the file is not one. The session keeps the draft for [`Session::save_geometry`].
    pub fn import_geometry(&self, path: PathBuf, layout: Option<String>) {
        self.send(Input::ImportGeometry(path, layout));
    }

    /// Save the draft [`Session::import_geometry`] made as `name`, with `codes` the evdev code of each key in the order
    /// of [`GeometryDraft::keys`] (`None` for a key left unassigned). Ends with [`Event::GeometrySaved`], and the checks
    /// then list it; or with [`Event::GeometryRefused`] naming the unassigned or doubly assigned keys, the draft kept.
    pub fn save_geometry(&self, name: String, codes: Vec<Option<u16>>) {
        self.send(Input::SaveGeometry(name, codes));
    }

    /// Make `settings` the settings. They are written when they differ from the current ones, and not at all to a
    /// file reported untrusted; then they are sent as [`Event::Settings`]. A layout shows at once and applies at the next
    /// start. A new port or kanata program restarts kanata when it runs, with the unit rewritten for it; a port another
    /// program listens on is refused with [`Event::SettingsRefused`], and the settings stay as they were.
    pub fn change_settings(&self, settings: Settings) {
        self.send(Input::ChangeSettings(settings));
    }

    /// Set the port kanata listens on, `None` for the default, as [`Session::change_settings`] does with the other
    /// settings kept.
    pub fn set_port(&self, port: Option<u16>) {
        self.send(Input::SetPort(port));
    }

    /// Set whether the keyboard view shows kanata's active layer when it changes (off by default), as
    /// [`Session::change_settings`] does with the other settings kept. The active layer's tab is marked ([`LayerTab::active`])
    /// either way, while the preset shown is what kanata runs.
    pub fn set_follow_layer(&self, on: bool) {
        self.send(Input::SetFollowLayer(on));
    }

    /// Run the kanata program at `path`, as [`Session::change_settings`] does with the other settings kept; the checks
    /// look at it again.
    pub fn choose_kanata(&self, path: std::path::PathBuf) {
        self.send(Input::ChooseKanata(path));
    }

    /// The window's size and whether it is maximized, as it is when the window closes or Quit is chosen: report it
    /// before [`Session::window_closed`] or [`Session::quit_chosen`]. Remembered in the frontend's own state file; a
    /// maximized window keeps the size remembered before, since its own is the screen's.
    pub fn window_state(&self, state: WindowState) {
        self.send(Input::WindowState(state));
    }

    /// Set what the key with evdev `code` does on the active preset's shown layer ([`Session::show_layer`]). The change
    /// stays unapplied until [`Session::apply_changes`]; it is refused while a change is on trial. Ends with
    /// [`Event::Changes`] and the keyboard view.
    pub fn set_key(&self, code: u16, action: Action) {
        self.send(Input::SetKey(code, action));
    }

    /// Set `process-unmapped-keys` of the active preset (#31). The change stays unapplied until [`Session::apply_changes`]
    /// and is refused, as [`Session::set_key`] is, while a change is on trial or another preset is shown; kanata reads
    /// the option on a reload. Ends with [`Event::Changes`] and [`Event::PresetSettings`].
    pub fn set_unmapped_keys(&self, on: bool) {
        self.send(Input::SetUnmappedKeys(on));
    }

    /// Have kanata leave the keyboard `name` alone, or stop doing so, in the active preset (#31), as
    /// [`Session::set_unmapped_keys`] does. A name a config cannot hold ([`KeyboardRow::excludable`]) is not excluded.
    /// kanata reads the option only when it starts, so applying the change restarts it.
    pub fn exclude_keyboard(&self, name: String, excluded: bool) {
        self.send(Input::ExcludeKeyboard(name, excluded));
    }

    /// Set the timings every tap-hold of the active preset takes that has none of its own (#31), as
    /// [`Session::set_unmapped_keys`] does; a hold timeout of 0 is raised to 1.
    pub fn set_tap_hold_timings(&self, timings: TapHoldTimings) {
        self.send(Input::SetTapHoldTimings(timings));
    }

    /// Set how long a one-shot of the active preset waits for the next press, in milliseconds (#31), as
    /// [`Session::set_unmapped_keys`] does; 0 is raised to 1.
    pub fn set_one_shot_timeout(&self, timeout: u16) {
        self.send(Input::SetOneShotTimeout(timeout));
    }

    /// Set the interval and the distance every wheel and pointer key of the active preset takes that has none of its own
    /// (#42), as [`Session::set_unmapped_keys`] does; an interval of 0 is raised to 1 and a distance is kept from 1 to
    /// the most kanata takes.
    pub fn set_mouse_timings(&self, timings: MouseTimings) {
        self.send(Input::SetMouseTimings(timings));
    }

    /// Set the other `defcfg` options of the active preset (#48), as [`Session::set_unmapped_keys`] does: the named
    /// ones and the raw list, all at once. Options whose raw list [`DefcfgOptions::check`] refuses are not taken and are
    /// told with [`Event::DefcfgRefused`] (a frontend can check a text first with [`kanata_gui_core::defcfg_options::parse_raw`]). kanata reads some only when it
    /// starts, so applying the change restarts it for those and reloads for the others; `kanata --check` judges a raw
    /// option when the change is applied, and a refusal there keeps the old config.
    pub fn set_defcfg_options(&self, options: DefcfgOptions) {
        self.send(Input::SetDefcfgOptions(Box::new(options)));
    }

    /// Change the active preset's chords (#43): add one, change its action, timeout, release or layers, remove one, or
    /// set the chords' idle time. The change stays unapplied until [`Session::apply_changes`] and is refused, as
    /// [`Session::set_key`] is, while a change is on trial or another preset is shown; one the preset cannot hold is
    /// refused with [`Event::ChordRefused`]. Ends with the keyboard view, whose chords list the change, and
    /// [`Event::PresetSettings`].
    pub fn change_chord(&self, change: ChordChange) {
        self.send(Input::ChangeChord(Box::new(change)));
    }

    /// Change the active preset's leader sequences (#70): add one, change its action, remove one, or set their timeout or
    /// input mode, as [`Session::change_chord`] changes the chords; one the preset cannot hold is refused with
    /// [`Event::SequenceRefused`].
    pub fn change_sequence(&self, change: SequenceChange) {
        self.send(Input::ChangeSequence(Box::new(change)));
    }

    /// Read the machine's keyboards again, for the list of [`Event::PresetSettings`]; the session reads them once at
    /// start-up.
    pub fn refresh_keyboards(&self) {
        self.send(Input::RefreshKeyboards);
    }

    /// Give the keyboard of this kernel name a preset and a kanata of its own, or take them away (ADR 0029). A claim runs
    /// the default preset on it, after the default kanata, restarted, left the keyboard; a release stops the keyboard's
    /// kanata and gives the keyboard back to the default one. Ends with [`Event::Keyboards`]; refused or failed with
    /// [`Event::KeyboardRefused`]: while a change is on trial, a start or stop runs, for a name claimed already, and while
    /// the default preset is a text preset.
    pub fn claim_keyboard(&self, name: String, claim: bool) {
        self.send(Input::ClaimKeyboard(name, claim));
    }

    /// Run the preset `name` on the kanata of `instance` alone: the window shows that instance, as
    /// [`Session::show_instance`] does, and the switch runs there on trial, as [`Session::switch_preset`] does. Refused
    /// with [`Event::KeyboardRefused`] as a show is, and with [`Event::PresetRefused`] as a switch is.
    pub fn switch_keyboard_preset(&self, instance: InstanceId, name: String) {
        self.send(Input::SwitchKeyboardPreset(instance, name));
    }

    /// Show the kanata of `instance` in the window: [`KanataState::shown`] names it, and the unit, the link, the layer, the
    /// presets' active mark, the keyboard view and the changes are its. Refused with [`Event::KeyboardRefused`] while the
    /// shown preset has changes not applied or on trial, or while a start, a stop or a claim runs (ADR 0029).
    pub fn show_instance(&self, instance: InstanceId) {
        self.send(Input::ShowInstance(instance));
    }

    /// Start the claimed keyboard's kanata of `instance` again, after it failed: its row's problem goes when it runs.
    /// Ends with [`Event::Keyboards`]; refused with [`Event::KeyboardRefused`] as a claim is.
    pub fn start_keyboard(&self, instance: InstanceId) {
        self.send(Input::StartKeyboard(instance));
    }

    /// Show the layer `layer` of the active preset: the keyboard view shows its actions and [`Session::set_key`] changes
    /// it. The base layer is shown at first, after another preset becomes the active one, and in place of a layer that is
    /// gone. Ends with the keyboard view.
    pub fn show_layer(&self, layer: LayerId) {
        self.send(Input::ShowLayer(layer));
    }

    /// Add a layer named `name` to the active preset, last, and show it. Changes the layers as [`Session::set_key`]
    /// changes a key; a name that is empty or another layer's is refused with [`Event::LayerRefused`].
    pub fn add_layer(&self, name: String) {
        self.send(Input::AddLayer(name));
    }

    /// Rename the layer `layer`; the keys that point at it follow. Refused as [`Session::add_layer`] refuses a name.
    pub fn rename_layer(&self, layer: LayerId, name: String) {
        self.send(Input::RenameLayer(layer, name));
    }

    /// Move the layer `layer` to the place `to` in the order, as [`LayerTab::move_left`] and
    /// [`LayerTab::move_right`] offer. The base layer stays first.
    pub fn move_layer(&self, layer: LayerId, to: usize) {
        self.send(Input::MoveLayer(layer, to));
    }

    /// Delete the layer `layer`, resetting the keys that point at it: ask [`LayerTab::delete_question`] first, and
    /// send this only when the user confirms. The base layer cannot be deleted.
    pub fn delete_layer(&self, layer: LayerId) {
        self.send(Input::DeleteLayer(layer));
    }

    /// Run the changes on trial: kanata runs them behind the revert timer
    /// ([ADR 0012](../../../docs/adr/0012-revert-outlives-the-app.md)). Ends with [`Event::Applied`]; the countdown
    /// comes in [`Event::Changes`].
    pub fn apply_changes(&self) {
        self.send(Input::Apply);
    }

    /// Drop the changes that are not applied.
    pub fn discard_changes(&self) {
        self.send(Input::Discard);
    }

    /// Keep the change on trial; the preset is saved with it. Ends with [`Event::Answered`].
    pub fn keep_changes(&self) {
        self.send(Input::Keep);
    }

    /// Revert the change on trial now. Ends with [`Event::Answered`].
    pub fn revert_changes(&self) {
        self.send(Input::Revert);
    }

    /// Show the preset `name` in the keyboard view; kanata keeps running the active one. When the shown preset has
    /// changes that are not applied, the session asks first with [`Event::ConfirmSelect`]. Refused with
    /// [`Event::PresetRefused`] while a change runs on trial, and for a preset the app cannot read. Ends with
    /// [`Event::Presets`] and the keyboard view.
    pub fn select_preset(&self, name: String) {
        self.send(Input::SelectPreset(name, false));
    }

    /// The user confirmed the question of [`Event::ConfirmSelect`]: the changes are dropped and `name` is shown.
    pub fn select_confirmed(&self, name: String) {
        self.send(Input::SelectPreset(name, true));
    }

    /// Make the preset `name` the one kanata runs: its config is checked, written as active.kbd and run by a reload,
    /// or by a restart when a device option differs or either side is a text preset, and a stopped unit is started. It
    /// runs on trial behind the revert countdown like an apply: answer with [`Session::keep_changes`] or
    /// [`Session::revert_changes`]. The active preset moves when the preset runs, and goes back on a revert. Ends with
    /// [`Event::Applied`], the countdown in [`Event::Changes`] and [`Event::Presets`]. Refused with
    /// [`Event::PresetRefused`] while a change is on trial, when the shown preset has changes that are not applied
    /// ([`PresetRefusal::Unapplied`]) and for a preset the app cannot read; the active preset is a no-op. A text preset that uses `cmd` is asked about first when kanata is the user's own
    /// ([`Event::ConfirmDanger`], answered by [`Session::switch_preset_confirmed`]).
    pub fn switch_preset(&self, name: String) {
        self.send(Input::SwitchPreset(name));
    }

    /// Make a new preset, a copy of the default one that passes every key through, on the physical layout in use. Its
    /// name is the next free one of "New preset", "New preset 2"... Ends with [`Event::Presets`].
    pub fn create_preset(&self) {
        self.send(Input::CreatePreset);
    }

    /// Make a new preset from `template` (#36), on the physical layout in use: the template's keys and nothing else. Its
    /// name is the template's, or the next free one of it with a number. Ends with [`Event::Presets`].
    pub fn create_preset_from_template(&self, template: Template) {
        self.send(Input::CreateFromTemplate(template));
    }

    /// Copy the preset `name`, as it is stored, to the next free name of "Copy of …". Ends with [`Event::Presets`].
    pub fn duplicate_preset(&self, name: String) {
        self.send(Input::DuplicatePreset(name));
    }

    /// Turn the text preset `name` into an app preset (#47, ADR 0030), with kanata's own parser: a new preset named after it
    /// (the next free suffix), which keeps only what the model holds, so the text preset stays as it was. Everything in the
    /// text must fit the model: else [`Event::ConvertRefused`] lists every construct that blocks it and nothing is saved.
    /// Ends with [`Event::PresetConverted`] and [`Event::Presets`], or [`Event::ConvertRefused`] or [`Event::PresetRefused`].
    pub fn convert_preset(&self, name: String) {
        self.send(Input::ConvertPreset(name));
    }

    /// Rename the preset `from` to `to`, which no other preset has; the active and the shown preset stay marked.
    /// Refused while a change runs on trial. Ends with [`Event::Presets`] or [`Event::PresetRefused`].
    pub fn rename_preset(&self, from: String, to: String) {
        self.send(Input::RenamePreset(from, to));
    }

    /// Delete the preset `name`: not the active one, not the last one, and not while a change runs on trial. Ends with
    /// [`Event::Presets`] or [`Event::PresetRefused`].
    pub fn delete_preset(&self, name: String) {
        self.send(Input::DeletePreset(name));
    }

    /// Make a preset of the JSON file at `path` (#30), named after the file. The file is checked (a size limit, the format
    /// and its schema, a layout the app has): refused with [`Event::PresetRefused`] when it is not a preset. When another
    /// preset has the file's name nothing is saved and [`Event::ImportClash`] asks for another name. Ends with
    /// [`Event::PresetImported`] and [`Event::Presets`].
    pub fn import_preset(&self, path: PathBuf) {
        self.send(Input::ImportPreset(path, None));
    }

    /// Import the file as the preset `name`, which no other preset has: the answer to [`Event::ImportClash`].
    pub fn import_preset_as(&self, path: PathBuf, name: String) {
        self.send(Input::ImportPreset(path, Some(name)));
    }

    /// Write the stored preset `name` to `path`: the destination's extension tells the format, `.kbd` the config kanata
    /// reads (an app preset's generated one, a text preset's own text), anything else JSON, which a text preset has not.
    /// Ends with [`Event::PresetExported`] or [`Event::PresetRefused`].
    pub fn export_preset(&self, name: String, path: PathBuf) {
        self.send(Input::ExportPreset(name, path));
    }

    /// Make a new text preset (#29), a config the user writes: it starts with one layer that passes a key through. Its name
    /// is the next free one of "New text preset", "New text preset 2"... Ends with [`Event::Presets`].
    pub fn create_text_preset(&self) {
        self.send(Input::CreateTextPreset);
    }

    /// Open the text of the text preset `name` in the editor. Ends with [`Event::TextOpened`], or [`Event::PresetRefused`]
    /// for a preset that has no text, or a text too large.
    pub fn open_text(&self, name: String) {
        self.send(Input::OpenText(name));
    }

    /// Ask what `kanata --check` says of `text`, the draft of the preset `name`: nothing is saved or run, and the text is
    /// only read by kanata's check, on a file staged where the unit reads its config from. Ends with
    /// [`Event::TextChecked`], which also flags a text that uses `cmd`, which the bundled kanata is built without.
    pub fn check_text(&self, name: String, text: String) {
        self.send(Input::CheckText(name, text));
    }

    /// Save `text` as the text of the preset `name`, whether kanata accepts it or not. Refused with
    /// [`Event::PresetRefused`] while a change runs on trial. Ends with [`Event::TextSaved`] and [`Event::Presets`].
    pub fn save_text(&self, name: String, text: String) {
        self.send(Input::SaveText(name, text));
    }

    /// Run the draft `text` as the text of the active text preset `name`: kanata checks it first, and one it refuses ends with
    /// [`Event::TextChecked`] with nothing run. Otherwise it runs by a restart, on trial behind the revert countdown like a
    /// switch ([`Session::switch_preset`]): answer with [`Session::keep_changes`], which saves the draft as the preset's
    /// text, or [`Session::revert_changes`], which leaves the stored text as it was. A text that uses `cmd` is flagged by
    /// [`Event::TextWarned`] on the bundled kanata, which refuses it, and asked about by [`Event::ConfirmDanger`] on a
    /// kanata of the user's own, which may run it; nothing runs until [`Session::run_text_confirmed`]. Ends with
    /// [`Event::Applied`] and the countdown in [`Event::Changes`]; refused as [`Session::switch_preset`] is, and for a
    /// preset that is not the active one.
    pub fn run_text(&self, name: String, text: String) {
        self.send(Input::RunText(name, text));
    }

    /// The user confirmed [`Event::ConfirmDanger`] for a switch: run the preset `name`.
    pub fn switch_preset_confirmed(&self, name: String) {
        self.send(Input::SwitchPresetConfirmed(name));
    }

    /// The user confirmed [`Event::ConfirmDanger`] for a run: run `text` as the active text preset `name`.
    pub fn run_text_confirmed(&self, name: String, text: String) {
        self.send(Input::RunTextConfirmed(name, text));
    }

    /// The user closed the window. When a tray host exists the window hides ([`Order::Hide`]) and the app stays in the
    /// tray; without one it quits as [`Session::quit_chosen`] does ([`kanata_gui_core::autostart::on_close`]).
    pub fn window_closed(&self) {
        self.send(Input::WindowClosed);
    }

    /// Turn the start of the app at login on or off: the XDG autostart file natively, the Background portal in a Flatpak
    /// ([ADR 0020](../../../docs/adr/0020-tray-and-desktop-seams.md)). Answered by [`Event::Autostart`]; while the portal's
    /// dialog is open the state is [`AutostartState::Pending`] and the answer follows.
    pub fn set_autostart(&self, on: bool) {
        self.send(Input::SetAutostart(on));
    }

    /// Turn the start of kanata's unit at login on or off, independent of the app's own. Answered by
    /// [`Event::UnitAtLogin`], with a note when it was refused (kanata never ran from the app) or failed.
    pub fn set_kanata_at_login(&self, on: bool) {
        self.send(Input::SetUnitAtLogin(on));
    }

    /// The user chose Quit.
    pub fn quit_chosen(&self) {
        self.send(Input::Quit);
    }

    /// The user confirmed the Quit question.
    pub fn quit_confirmed(&self) {
        self.send(Input::QuitConfirmed);
    }

    /// Ends the session and waits for its thread, which does nothing more once this returns: unlike a drop, it waits
    /// for a systemd call the thread is in. A job the session started on a thread of its own (an apply, a revert) may
    /// still finish. For a frontend that must know the session is over before it goes on, as the headless one does when
    /// it is dropped; an order sent afterwards goes nowhere.
    pub fn end(&mut self) {
        self.halt();
        if let Some(thread) = self.thread.take() {
            // why: an Err is the thread's panic, which the panic hook has already reported
            thread.join().ok();
        }
    }

    fn halt(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.send(Input::Halt);
    }

    fn send(&self, input: Input) {
        // why: the session thread ends only on Halt, after which the session is over and its orders go nowhere
        self.input.send(input).ok();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.halt();
    }
}
