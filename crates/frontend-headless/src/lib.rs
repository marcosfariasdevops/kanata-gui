//! A frontend with no toolkit, for the scenario tests ([ADR 0008](../../../docs/adr/0008-session-and-frontends.md)).
//!
//! It drives the [`Session`] the way the KDE frontend does: its UI thread is the caller's, and a closure sent to it
//! is a message on a channel that `Headless::pump` runs. It keeps what a window would: whether it is shown and the
//! exit code of a quit. It starts no thread and opens no file, socket or process.
//! Dropping it waits for the session to end.

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use kanata_gui_session::{
    Action, ChordChange, DefcfgOptions, Event, Instance, InstanceId, Job, LayerId, LayoutId,
    MouseTimings, Order, Parts, SequenceChange, Session, Settings, TapHoldTimings, Template,
    WindowState,
};

/// What the window is, as the orders of the session left it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Window {
    /// Is shown: true once a `Show`, `Raise` or `ConfirmQuit` order came, until a `Hide` order.
    pub shown: bool,
    /// The exit code of the order to quit, once it came.
    pub exit: Option<i32>,
    /// The size the session restored, once it did.
    pub restored: Option<WindowState>,
}

impl Window {
    fn obey(&mut self, order: &Order) {
        match order {
            Order::Restore(state) => self.restored = Some(*state),
            Order::Show | Order::Raise(_) | Order::ConfirmQuit(_) => self.shown = true,
            Order::Hide => self.shown = false,
            Order::Quit { code } => self.exit = Some(*code),
        }
    }
}

/// The frontend: a session, the events it told, and the window they left.
pub struct Headless {
    session: Session,
    jobs: Receiver<Job>,
    events: Receiver<Event>,
    seen: Vec<Event>,
    window: Window,
    /// Where [`Headless::until`] looks next in `seen`.
    next: usize,
}

impl Headless {
    /// Starts the session on `parts`, as a frontend's main does.
    pub fn start<S>(parts: Parts<S>) -> Self
    where
        S: kanata_gui_core::service::Systemd + Send + Sync + 'static,
    {
        let (jobs_in, jobs) = channel::<Job>();
        let (events_in, events) = channel();
        let session = Session::start(
            parts,
            move |job| {
                // why: the receiver is gone only when the frontend was dropped, and then no one wants the job
                jobs_in.send(job).ok();
            },
            move |event| {
                // why: as above
                events_in.send(event).ok();
            },
        );
        Self {
            session,
            jobs,
            events,
            seen: Vec::new(),
            window: Window::default(),
            next: 0,
        }
    }

    /// Every event the UI thread has run so far, in order.
    #[must_use]
    pub fn seen(&self) -> &[Event] {
        &self.seen
    }

    /// The window as the orders so far left it.
    #[must_use]
    pub fn window(&self) -> Window {
        self.window
    }

    /// Runs the UI thread until an event `wanted` takes arrives, looking first at the events after the one the last
    /// call found; an event before that match is not looked at again. The session's events come in one deterministic
    /// order, so that order is part of what a scenario asserts. `None` after `timeout`.
    pub fn until<T>(
        &mut self,
        timeout: Duration,
        wanted: impl Fn(&Event) -> Option<T>,
    ) -> Option<T> {
        let end = Instant::now() + timeout;
        loop {
            while self.next < self.seen.len() {
                self.next += 1;
                if let Some(found) = wanted(&self.seen[self.next - 1]) {
                    return Some(found);
                }
            }
            let left = end.saturating_duration_since(Instant::now());
            if !self.pump(left) {
                return None;
            }
        }
    }

    /// Runs one job of the UI thread, waiting up to `timeout` for it; false when none came.
    fn pump(&mut self, timeout: Duration) -> bool {
        let Ok(job) = self.jobs.recv_timeout(timeout) else {
            return false;
        };
        job();
        for event in self.events.try_iter() {
            if let Event::Window(order) = &event {
                self.window.obey(order);
            }
            self.seen.push(event);
        }
        true
    }

    /// Serves the instance this launch claimed, as a frontend's main does after it starts the session.
    pub fn serve(&self, instance: Instance) {
        self.session.serve(instance);
    }

    /// Start kanata, or restart it.
    pub fn start_kanata(&self) {
        self.session.start_kanata();
    }

    /// Stop kanata.
    pub fn stop_kanata(&self) {
        self.session.stop_kanata();
    }

    /// The user asked for the keyboard access.
    pub fn set_up_access(&self) {
        self.session.set_up_access();
    }

    /// The user asked to give the keyboard access back.
    pub fn remove_access(&self) {
        self.session.remove_access();
    }

    /// The user asked to undo the setup, keeping or deleting the presets and settings.
    pub fn undo_setup(&self, delete_data: bool) {
        self.session.undo_setup(delete_data);
    }

    /// The user asked to run the checks again.
    pub fn check_again(&self) {
        self.session.check_again();
    }

    /// The user chose the bundled kanata over the one the settings name.
    pub fn use_bundled_kanata(&self) {
        self.session.use_bundled_kanata();
    }

    /// The user asked to stop and disable another kanata's user unit.
    pub fn stop_other_kanata(&self, unit: &str) {
        self.session.stop_other_kanata(unit.to_owned());
    }

    /// The user picked a physical layout.
    pub fn pick_layout(&self, layout: LayoutId) {
        self.session.pick_layout(layout);
    }

    /// The user picked an imported keyboard geometry as the physical layout.
    pub fn pick_custom_layout(&self, id: &str) {
        self.session.pick_custom_layout(id.to_owned());
    }

    /// The user chose a KLE or QMK file to import as a keyboard geometry, and the layout of a QMK file that has several.
    pub fn import_geometry(&self, path: std::path::PathBuf, layout: Option<&str>) {
        self.session
            .import_geometry(path, layout.map(str::to_owned));
    }

    /// The user gave each key of the imported file its code and a name for the keyboard.
    pub fn save_geometry(&self, name: &str, codes: Vec<Option<u16>>) {
        self.session.save_geometry(name.to_owned(), codes);
    }

    /// The user changed the settings.
    pub fn change_settings(&self, settings: Settings) {
        self.session.change_settings(settings);
    }

    /// The user turned following kanata's active layer on or off.
    pub fn set_follow_layer(&self, on: bool) {
        self.session.set_follow_layer(on);
    }

    /// The user set the port kanata listens on, or went back to the default.
    pub fn set_port(&self, port: Option<u16>) {
        self.session.set_port(port);
    }

    /// The user chose the kanata program at `path`.
    pub fn choose_kanata(&self, path: &std::path::Path) {
        self.session.choose_kanata(path.to_owned());
    }

    /// The user asked to copy the diagnostic report.
    pub fn copy_diagnostics(&self) {
        self.session.diagnostics();
    }

    /// The window's size, reported before it closes or Quit is chosen.
    pub fn report_window(&self, state: WindowState) {
        self.session.window_state(state);
    }

    /// The user set what a key of the shown layer does.
    pub fn set_key(&self, code: u16, action: Action) {
        self.session.set_key(code, action);
    }

    /// The user switched `process-unmapped-keys` of the active preset.
    pub fn set_unmapped_keys(&self, on: bool) {
        self.session.set_unmapped_keys(on);
    }

    /// The user checked or unchecked the keyboard `name` among the ones kanata leaves alone.
    pub fn exclude_keyboard(&self, name: &str, excluded: bool) {
        self.session.exclude_keyboard(name.to_owned(), excluded);
    }

    /// The user set the timings of the preset's tap-holds.
    pub fn set_tap_hold_timings(&self, timings: TapHoldTimings) {
        self.session.set_tap_hold_timings(timings);
    }

    /// The user set how long the preset's one-shots wait for the next key.
    pub fn set_one_shot_timeout(&self, timeout: u16) {
        self.session.set_one_shot_timeout(timeout);
    }

    /// The user set the preset's other `defcfg` options and its raw list.
    pub fn set_defcfg_options(&self, options: DefcfgOptions) {
        self.session.set_defcfg_options(options);
    }

    /// The user started recording a macro by typing it (#69): kanata pauses while the keys are read.
    pub fn start_recording(&self) {
        self.session.start_recording();
    }

    /// The user ended the recording: kanata runs again if it ran before.
    pub fn stop_recording(&self) {
        self.session.stop_recording();
    }

    /// The user changed the preset's chords: added one, changed or removed one, or set their idle time (#43).
    pub fn change_chord(&self, change: ChordChange) {
        self.session.change_chord(change);
    }

    /// The user changed the preset's leader sequences: added, changed or removed one, or set their timeout or input mode
    /// (#70).
    pub fn change_sequence(&self, change: SequenceChange) {
        self.session.change_sequence(change);
    }

    /// The user set the interval and the distance of the preset's wheel and pointer keys.
    pub fn set_mouse_timings(&self, timings: MouseTimings) {
        self.session.set_mouse_timings(timings);
    }

    /// The user asked for the list of keyboards again.
    pub fn refresh_keyboards(&self) {
        self.session.refresh_keyboards();
    }

    /// The user gave the keyboard `name` a preset of its own, or took it away.
    pub fn claim_keyboard(&self, name: &str, claim: bool) {
        self.session.claim_keyboard(name.to_owned(), claim);
    }

    /// The user picked the preset `name` for the claimed keyboard whose kanata is `instance`.
    pub fn switch_keyboard_preset(&self, instance: InstanceId, name: &str) {
        self.session
            .switch_keyboard_preset(instance, name.to_owned());
    }

    /// The user picked the instance the window shows.
    pub fn show_instance(&self, instance: InstanceId) {
        self.session.show_instance(instance);
    }

    /// The user started a claimed keyboard's kanata again from its row.
    pub fn start_keyboard(&self, instance: InstanceId) {
        self.session.start_keyboard(instance);
    }

    /// The user chose a layer's tab.
    pub fn show_layer(&self, layer: LayerId) {
        self.session.show_layer(layer);
    }

    /// The user added a layer and named it.
    pub fn add_layer(&self, name: &str) {
        self.session.add_layer(name.to_owned());
    }

    /// The user renamed a layer.
    pub fn rename_layer(&self, layer: LayerId, name: &str) {
        self.session.rename_layer(layer, name.to_owned());
    }

    /// The user moved a layer's tab to the place `to`.
    pub fn move_layer(&self, layer: LayerId, to: usize) {
        self.session.move_layer(layer, to);
    }

    /// The user deleted a layer, having answered its question.
    pub fn delete_layer(&self, layer: LayerId) {
        self.session.delete_layer(layer);
    }

    /// The user chose Apply.
    pub fn apply_changes(&self) {
        self.session.apply_changes();
    }

    /// The user chose Discard.
    pub fn discard_changes(&self) {
        self.session.discard_changes();
    }

    /// The user chose Keep.
    pub fn keep_changes(&self) {
        self.session.keep_changes();
    }

    /// The user chose Revert.
    pub fn revert_changes(&self) {
        self.session.revert_changes();
    }

    /// The user picked the preset `name` to show.
    pub fn select_preset(&self, name: &str) {
        self.session.select_preset(name.to_owned());
    }

    /// The user asked to run the preset `name` in place of the active one, on trial.
    pub fn switch_preset(&self, name: &str) {
        self.session.switch_preset(name.to_owned());
    }

    /// The user confirmed the question before another preset is shown.
    pub fn confirm_select(&self, name: &str) {
        self.session.select_confirmed(name.to_owned());
    }

    /// The user asked for a new preset.
    pub fn create_preset(&self) {
        self.session.create_preset();
    }

    /// The user asked for a new preset from `template`.
    pub fn create_preset_from_template(&self, template: Template) {
        self.session.create_preset_from_template(template);
    }

    /// The user asked for a copy of the preset `name`.
    pub fn duplicate_preset(&self, name: &str) {
        self.session.duplicate_preset(name.to_owned());
    }

    /// The user asked to turn the text preset `name` into an app preset.
    pub fn convert_preset(&self, name: &str) {
        self.session.convert_preset(name.to_owned());
    }

    /// The user renamed the preset `from` to `to`.
    pub fn rename_preset(&self, from: &str, to: &str) {
        self.session.rename_preset(from.to_owned(), to.to_owned());
    }

    /// The user deleted the preset `name`.
    pub fn delete_preset(&self, name: &str) {
        self.session.delete_preset(name.to_owned());
    }

    /// The user chose the JSON file `path` to import as a preset.
    pub fn import_preset(&self, path: &std::path::Path) {
        self.session.import_preset(path.to_owned());
    }

    /// The user answered the question of a name clash: import the file as `name`.
    pub fn import_preset_as(&self, path: &std::path::Path, name: &str) {
        self.session
            .import_preset_as(path.to_owned(), name.to_owned());
    }

    /// The user chose where to write the preset `name`; a `.kbd` path writes its config, any other JSON.
    pub fn export_preset(&self, name: &str, path: &std::path::Path) {
        self.session.export_preset(name.to_owned(), path.to_owned());
    }

    /// The user turned the app's start at login on or off.
    pub fn set_autostart(&self, on: bool) {
        self.session.set_autostart(on);
    }

    /// The user turned kanata's start at login on or off.
    pub fn set_kanata_at_login(&self, on: bool) {
        self.session.set_kanata_at_login(on);
    }

    /// The user asked for a new text preset.
    pub fn create_text_preset(&self) {
        self.session.create_text_preset();
    }

    /// The user opened the text of the text preset `name` in the editor.
    pub fn open_text(&self, name: &str) {
        self.session.open_text(name.to_owned());
    }

    /// The user asked for the check of `text`, the draft of the preset `name`.
    pub fn check_text(&self, name: &str, text: &str) {
        self.session.check_text(name.to_owned(), text.to_owned());
    }

    /// The user saved `text` as the text of the preset `name`.
    pub fn save_text(&self, name: &str, text: &str) {
        self.session.save_text(name.to_owned(), text.to_owned());
    }

    /// The user asked to run `text` as the text of the active text preset `name`.
    pub fn run_text(&self, name: &str, text: &str) {
        self.session.run_text(name.to_owned(), text.to_owned());
    }

    /// The user confirmed the question before a text that uses `cmd` runs: run the preset `name`.
    pub fn switch_preset_confirmed(&self, name: &str) {
        self.session.switch_preset_confirmed(name.to_owned());
    }

    /// The same, for the draft `text` of the active text preset `name`.
    pub fn run_text_confirmed(&self, name: &str, text: &str) {
        self.session
            .run_text_confirmed(name.to_owned(), text.to_owned());
    }

    /// The user closed the window.
    pub fn close_window(&self) {
        self.session.window_closed();
    }

    /// The user chose Quit.
    pub fn choose_quit(&self) {
        self.session.quit_chosen();
    }

    /// The user confirmed the Quit question.
    pub fn confirm_quit(&self) {
        self.session.quit_confirmed();
    }
}

impl Drop for Headless {
    /// Waits for the session to end ([`Session::end`]): a scenario that drops its frontend goes on with no session
    /// left behind to act on what it does next.
    fn drop(&mut self) {
        self.session.end();
    }
}
