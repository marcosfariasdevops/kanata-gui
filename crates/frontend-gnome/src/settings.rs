//! The app's settings (#32): each applies as soon as it changes. The values, whether a port is taken and what a change
//! restarts are the session's; the page only draws them and forwards the changes (ADR 0008). The physical layout and the
//! kanata check come with the checks, which the page shows as well.

use std::cell::Cell;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib;
use kanata_gui_core::text::Message;
use kanata_gui_session::{
    AutostartState, Checks, Event, LayoutId, Session, Settings, ShortcutAction, ShortcutsState,
};

use crate::geometry::GeometryImportDialog;
use crate::{checks, choose, hub, text};

mod imp {
    use std::cell::{Cell, RefCell};

    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/settings_page.ui")]
    pub struct SettingsPage {
        #[template_child]
        pub problem: TemplateChild<adw::Banner>,
        #[template_child]
        pub refused: TemplateChild<adw::Banner>,
        #[template_child]
        pub layout_picker: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub layout_names: TemplateChild<gtk::StringList>,
        #[template_child]
        pub import_keyboard: TemplateChild<gtk::Button>,
        #[template_child]
        pub follow_layer: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub autostart: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub kanata_at_login: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub shortcuts_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub shortcuts: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub port_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub port_field: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub use_default_port: TemplateChild<gtk::Button>,
        #[template_child]
        pub kanata_program: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub choose_kanata: TemplateChild<gtk::Button>,
        #[template_child]
        pub use_bundled: TemplateChild<gtk::Button>,
        #[template_child]
        pub kanata_check: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub kanata_icon: TemplateChild<gtk::Image>,
        /// The widgets are set from the session's values, not by the user: their change is no command.
        pub quiet: Cell<bool>,
        /// The port the settings name, or the default one; the field shows it again after a refusal.
        pub port: Cell<u16>,
        /// The port used while the settings name none.
        pub default_port: Cell<u16>,
        /// The ids of the imported geometries the picker lists after the built-in layouts.
        pub custom_ids: RefCell<Vec<String>>,
        /// Whether the app starts at login, as the desktop last said.
        pub autostart_on: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SettingsPage {
        const NAME: &'static str = "KanataGuiSettingsPage";
        type Type = super::SettingsPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for SettingsPage {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for SettingsPage {}
    impl BinImpl for SettingsPage {}
}

glib::wrapper! {
    pub struct SettingsPage(ObjectSubclass<imp::SettingsPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// One line of the shortcuts: the action and what the user assigned to it, or that nothing is.
fn shortcut_line(action: ShortcutAction, trigger: &str) -> String {
    let action = text::plain(&action.description());
    if trigger.is_empty() {
        text::plain(&Message::ShortcutUnassigned { action })
    } else {
        text::plain(&Message::ShortcutAssigned {
            action,
            trigger: trigger.to_owned(),
        })
    }
}

/// Shows `words` on `banner`, or hides it when there are none.
fn banner(banner: &adw::Banner, words: &str) {
    banner.set_title(words);
    banner.set_revealed(!words.is_empty());
}

/// Runs `then` while `quiet` holds, so the widgets it sets send no command.
fn quietly(quiet: &Cell<bool>, then: impl FnOnce()) {
    quiet.set(true);
    then();
    quiet.set(false);
}

impl SettingsPage {
    /// The words and the commands of the page's widgets.
    fn set_up(&self) {
        let imp = self.imp();
        imp.layout_picker
            .set_title(&text::show(&Message::LabelPhysicalLayout));
        for id in LayoutId::ALL {
            imp.layout_names
                .append(&text::plain(&Message::PhysicalLayout(id)));
        }
        imp.follow_layer
            .set_title(&text::show(&Message::FollowLayer));
        imp.autostart.set_title(&text::show(&Message::StartAtLogin));
        imp.autostart
            .set_subtitle(&text::plain(&Message::StartAtLoginHint));
        imp.kanata_at_login
            .set_title(&text::show(&Message::StartKanataAtLogin));
        imp.kanata_at_login
            .set_subtitle(&text::plain(&Message::StartKanataAtLoginHint));
        imp.shortcuts_group
            .set_title(&text::markup(&Message::ShortcutsLabel));
        imp.port_field.set_title(&text::show(&Message::LabelPort));
        crate::widgets::label(&*imp.port_field, &text::plain(&Message::PortName));
        imp.kanata_program
            .set_title(&text::plain(&Message::LabelKanataProgram));
        imp.kanata_program
            .set_subtitle(&text::plain(&Message::BundledKanataChosen));
        imp.kanata_check
            .set_title(&text::plain(&Message::LabelKanata));
        for (button, words) in [
            (&*imp.import_keyboard, Message::ImportKeyboard),
            (&*imp.use_default_port, Message::UseDefaultPort),
            (&*imp.choose_kanata, Message::ChooseKanata),
            (&*imp.use_bundled, Message::UseBundledKanata),
        ] {
            button.set_label(&text::show(&words));
        }
        self.connect_commands();
    }

    /// What each widget does when the user changes it.
    fn connect_commands(&self) {
        let imp = self.imp();
        let page = self.downgrade();
        imp.layout_picker.connect_selected_notify(move |row| {
            if let Some(page) = page.upgrade()
                && !page.imp().quiet.get()
            {
                checks::pick(row.selected(), &page.imp().custom_ids.borrow());
            }
        });
        imp.import_keyboard.connect_clicked(|button| {
            GeometryImportDialog::new().present(Some(button));
        });
        let page = self.downgrade();
        imp.follow_layer.connect_active_notify(move |row| {
            if let Some(page) = page.upgrade()
                && !page.imp().quiet.get()
            {
                page.clear_refused();
                let on = row.is_active();
                hub::with(|session| session.set_follow_layer(on));
            }
        });
        let page = self.downgrade();
        imp.autostart.connect_active_notify(move |row| {
            if let Some(page) = page.upgrade()
                && !page.imp().quiet.get()
            {
                page.clear_refused();
                let on = row.is_active();
                hub::with(|session| session.set_autostart(on));
            }
        });
        let page = self.downgrade();
        imp.kanata_at_login.connect_active_notify(move |row| {
            if let Some(page) = page.upgrade()
                && !page.imp().quiet.get()
            {
                page.clear_refused();
                let on = row.is_active();
                hub::with(|session| session.set_kanata_at_login(on));
            }
        });
        let page = self.downgrade();
        imp.port_field.connect_apply(move |field| {
            if let Some(page) = page.upgrade() {
                page.change_port(&field.text());
            }
        });
        let page = self.downgrade();
        imp.use_default_port.connect_clicked(move |_| {
            if let Some(page) = page.upgrade() {
                page.clear_refused();
                hub::with(|session| session.set_port(None));
            }
        });
        let page = self.downgrade();
        imp.use_bundled.connect_clicked(move |_| {
            if let Some(page) = page.upgrade() {
                page.clear_refused();
                hub::with(Session::use_bundled_kanata);
            }
        });
        let page = self.downgrade();
        imp.choose_kanata.connect_clicked(move |button| {
            let page = page.clone();
            choose::file(button, &Message::ChooseKanataTitle, None, move |path| {
                if let Some(page) = page.upgrade() {
                    page.clear_refused();
                    hub::with(|session| session.choose_kanata(path));
                }
            });
        });
    }

    /// The user set the port to `typed`: a value that is not a port shows the port again.
    fn change_port(&self, typed: &str) {
        let imp = self.imp();
        match typed.trim().parse::<u16>() {
            Ok(port) if port != 0 && port != imp.port.get() => {
                self.clear_refused();
                hub::with(|session| session.set_port(Some(port)));
            }
            _ => self.show_port(),
        }
    }

    fn clear_refused(&self) {
        banner(&self.imp().refused, "");
    }

    /// The port the settings name, or the default one, in the field.
    fn show_port(&self) {
        let imp = self.imp();
        imp.port_field.set_text(&imp.port.get().to_string());
    }

    /// One event of the session's, on the main thread.
    pub fn hear(&self, event: &Event) {
        let imp = self.imp();
        match event {
            Event::DefaultPort(port) => {
                imp.default_port.set(*port);
                imp.port_group.set_description(Some(
                    glib::markup_escape_text(&text::plain(&Message::PortHint { port: *port }))
                        .as_str(),
                ));
            }
            Event::Settings(settings) => self.show_settings(settings),
            Event::Checks(checks) => self.show_checks(checks),
            Event::Autostart(state) => self.show_autostart(state),
            Event::Shortcuts(state) => self.show_shortcuts(state),
            Event::UnitAtLogin(unit) => {
                quietly(&imp.quiet, || imp.kanata_at_login.set_active(unit.enabled));
                imp.kanata_at_login.set_subtitle(&text::plain(
                    unit.note
                        .as_ref()
                        .unwrap_or(&Message::StartKanataAtLoginHint),
                ));
            }
            Event::SettingsRefused(refused) => {
                banner(&imp.refused, &text::plain(&refused.message()));
                self.show_port();
            }
            Event::SettingsProblem(problem) => {
                banner(&imp.problem, &text::plain(&problem.message()));
            }
            _ => {}
        }
    }

    fn show_settings(&self, settings: &Settings) {
        let imp = self.imp();
        imp.port
            .set(settings.port.unwrap_or(imp.default_port.get()));
        self.show_port();
        imp.use_default_port.set_visible(settings.port.is_some());
        imp.kanata_program
            .set_subtitle(&settings.kanata.as_deref().map_or_else(
                || text::plain(&Message::BundledKanataChosen),
                |path| path.display().to_string(),
            ));
        imp.use_bundled.set_visible(settings.kanata.is_some());
        quietly(&imp.quiet, || {
            imp.follow_layer.set_active(settings.follow_layer);
        });
    }

    /// The physical layout and the kanata check, as the checks page has them.
    fn show_checks(&self, checks: &Checks) {
        let imp = self.imp();
        quietly(&imp.quiet, || {
            checks::set_custom_names(&imp.layout_names, checks);
            imp.layout_picker
                .set_selected(u32::try_from(checks::layout_index(checks)).unwrap_or(0));
        });
        imp.custom_ids
            .replace(checks.custom_layouts.iter().map(|c| c.id.clone()).collect());
        checks::state(&imp.kanata_icon, checks.kanata.passed());
        imp.kanata_check
            .set_subtitle(&text::plain(&checks.kanata_message()));
    }

    /// What the desktop says of the start at login: on or off, awaited (busy) or not to be changed at all, and why.
    fn show_autostart(&self, state: &AutostartState) {
        let imp = self.imp();
        let (on, busy, available, note) = match state {
            AutostartState::Enabled => (true, false, true, None),
            AutostartState::Disabled => (false, false, true, None),
            AutostartState::Pending => (
                imp.autostart_on.get(),
                true,
                true,
                Some(Message::AutostartPending),
            ),
            AutostartState::Failed { was, why } => (*was, false, true, Some(why.clone())),
            AutostartState::Unavailable(why) => (false, false, false, Some(why.clone())),
        };
        imp.autostart_on.set(on);
        quietly(&imp.quiet, || imp.autostart.set_active(on));
        imp.autostart.set_sensitive(available && !busy);
        imp.autostart.set_subtitle(&text::plain(
            note.as_ref().unwrap_or(&Message::StartAtLoginHint),
        ));
    }

    /// What the desktop says of the global shortcuts: each action with its shortcut, one per line, or why there are none.
    fn show_shortcuts(&self, state: &ShortcutsState) {
        let shown = match state {
            ShortcutsState::Pending => text::plain(&Message::ShortcutsPending),
            ShortcutsState::Bound(actions) => actions
                .iter()
                .map(|(action, trigger)| shortcut_line(*action, trigger))
                .collect::<Vec<_>>()
                .join("\n"),
            ShortcutsState::Failed(why) | ShortcutsState::Unavailable(why) => text::plain(why),
        };
        self.imp().shortcuts.set_title(&shown);
    }
}
