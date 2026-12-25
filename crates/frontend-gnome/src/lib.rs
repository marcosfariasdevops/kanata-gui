//! The GNOME frontend (ADR 0008, ADR 0031): an `AdwApplication` and its window, built from the Blueprint files under `ui/`,
//! bound to the session's events, and [`App`], which runs them. `main` runs it on the system's parts; the smoke test
//! (`tests/smoke.rs`) on the session's fakes, under Xvfb.

use adw::prelude::*;
use gtk::{gio, glib};
use kanata_gui_core::service::Systemd;
use kanata_gui_session::{Event, Parts};

mod board;
mod choose;
mod geometry;
mod hub;
mod key_panel;
mod key_picker;
mod keyboard;
mod kind_item;
mod preset_settings;
mod presets;
mod settings;
mod setup;
mod text;
mod text_editor;
mod widgets;
mod window;

/// The GNOME frontend's app id: its desktop file, metainfo, icon and resource path (ADR 0009).
pub const APP_ID: &str = "dev.marcosfarias.KanataGui.Gnome";

/// The application with its window. The session starts on the parts [`App::new`] was given and says when the window
/// shows.
pub struct App {
    application: adw::Application,
    window: window::Window,
    /// Keeps the application running while its window is hidden; it ends when the session says to quit.
    _hold: gio::ApplicationHoldGuard,
}

impl App {
    /// Creates the application and its window and starts the session on `parts`. One per process, on its main thread.
    ///
    /// # Errors
    /// The application could not be registered, so GTK did not start.
    pub fn new<S>(parts: Parts<S>) -> Result<Self, glib::Error>
    where
        S: Systemd + Send + Sync + 'static,
    {
        register_resources();
        // why: the single instance is the session's, claimed by `main` before this (ADR 0009); a unique GApplication would
        // try to own the app id's name on the bus and make the first run the primary instance
        let app = adw::Application::builder()
            .application_id(APP_ID)
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        // why: the session says when the window shows (Order::Show); GApplication warns when nothing handles activate
        app.connect_activate(|_| {});
        add_actions(&app);
        // why: a window joins an application once its startup has run, which registering emits (it initializes GTK and
        // libadwaita)
        app.register(None::<&gio::Cancellable>)?;
        let window = window::Window::new(&app);
        let hold = app.hold();
        hub::start(parts, &window);
        Ok(Self {
            application: app,
            window,
            _hold: hold,
        })
    }

    /// Runs the main loop until the session says to quit, then ends the session; its exit code.
    #[must_use]
    pub fn exec(self) -> i32 {
        // why: an order to quit that came while a test ran the loop by hand has already ended the app
        let code = if let Some(code) = hub::exit_code() {
            code
        } else {
            let ran = self.application.run_with_args::<&str>(&[]);
            hub::exit_code().unwrap_or_else(|| i32::from(ran))
        };
        self.window.destroy();
        hub::stop();
        code
    }

    /// Runs the events that are waiting, and returns.
    pub fn process_events(&self) {
        let context = glib::MainContext::default();
        while context.iteration(false) {}
    }

    /// Presses what `name` names, as a click on it would: the widget of that name (`name:` in its Blueprint file, or set
    /// in Rust) that is on screen and sensitive, in the window or a dialog, or the action `win.<name>`, `app.<name>` or a
    /// shown widget's `<group>.<name>` when `name` holds a dot. False when there is none, or it is disabled.
    #[must_use]
    pub fn trigger(&self, name: &str) -> bool {
        if let Some((group, action)) = name.split_once('.') {
            return match group {
                "win" => activate(&self.window, action),
                "app" => activate(&self.application, action),
                _ => widgets::activate_shown(name),
            };
        }
        widgets::find_shown(name).is_some_and(|widget| widgets::press(&widget))
    }

    /// Answers the question on screen (an `AdwAlertDialog`) with its response `response`, as a click on its button would,
    /// and closes it; false when no question on screen has that response enabled.
    #[must_use]
    pub fn answer(&self, response: &str) -> bool {
        widgets::answer(response)
    }

    /// Closes every dialog on screen, as Esc would; how many it closed.
    #[must_use]
    pub fn close_dialogs(&self) -> usize {
        widgets::close_dialogs()
    }

    /// Whether a widget whose name is `name` is on screen: in the window, or in a dialog that is open.
    #[must_use]
    pub fn shown(&self, name: &str) -> bool {
        widgets::find_shown(name).is_some()
    }

    /// The controls on screen that a screen reader would find without a name (their type, name and role); empty when every
    /// control has one.
    #[must_use]
    pub fn unnamed_controls(&self) -> Vec<String> {
        widgets::unnamed_controls()
    }

    /// Sets the text of the editable field named `name` that is on screen, as typing it would; false without one.
    #[must_use]
    pub fn type_text(&self, name: &str, text: &str) -> bool {
        widgets::find_shown(name).is_some_and(|widget| widgets::type_text(&widget, text))
    }

    /// Chooses the action named `kind` in the open key edit dialog, as picking it in the list does; false when it is not
    /// offered or no dialog is open.
    #[must_use]
    pub fn choose_kind(&self, kind: &str) -> bool {
        self.window.choose_kind(kind)
    }

    /// The words of the last toast the window showed, if it showed any.
    #[must_use]
    pub fn told(&self) -> Option<String> {
        self.window.told()
    }

    /// Runs `command` on the session, as a page does.
    pub fn session(&self, command: impl FnOnce(&kanata_gui_session::Session)) {
        hub::with(command);
    }

    /// Hands every event of the session's from now on to `listener`, on the UI thread, after the window has it, until it
    /// returns false.
    pub fn listen(&self, listener: impl Fn(&Event) -> bool + 'static) {
        hub::listen(listener);
    }
}

/// Keeps the single-instance name this launch claimed ([`kanata_gui_session::claim_session`]) until the session starts, which
/// serves it. Call before [`App::new`].
pub fn keep_instance(instance: kanata_gui_session::Instance) {
    hub::keep(instance);
}

/// Activates the enabled action `name` of `group`; false when it has none, or it is disabled.
fn activate(group: &impl IsA<gio::ActionGroup>, name: &str) -> bool {
    let group = group.as_ref();
    if !group.has_action(name) || !group.is_action_enabled(name) {
        return false;
    }
    group.activate_action(name, None);
    true
}

/// The UI the build compiled from `ui/` and bundled into the binary (build.rs).
fn register_resources() {
    if let Err(e) = gio::resources_register_include!("resources.gresource") {
        kanata_gui_core::log::error(&format!("the window's resources: {e}"));
    }
}

/// The application's actions and their shortcuts: About and the diagnostic report, in the window's main menu,
/// and Quit, which has its key alone (ADR 0034).
fn add_actions(app: &adw::Application) {
    let quit = gio::ActionEntry::builder("quit")
        .activate(|app: &adw::Application, _, _| {
            if let Some(window) = app.active_window().and_downcast::<window::Window>() {
                window.report_size();
            }
            hub::with(kanata_gui_session::Session::quit_chosen);
        })
        .build();
    let about = gio::ActionEntry::builder("about")
        .activate(|app: &adw::Application, _, _| {
            window::about_dialog().present(app.active_window().as_ref());
        })
        .build();
    let diagnostics = gio::ActionEntry::builder("diagnostics")
        .activate(|_: &adw::Application, _, _| {
            hub::with(kanata_gui_session::Session::diagnostics);
        })
        .build();
    app.add_action_entries([quit, about, diagnostics]);
    app.set_accels_for_action("app.quit", &["<Control>q"]);
    app.set_accels_for_action("win.preferences", &["<Control>comma"]);
    app.set_accels_for_action("window.close", &["<Control>w"]);
}
