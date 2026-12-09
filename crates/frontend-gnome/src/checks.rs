//! The first-run checks (#15): what kanata needs before it can remap the keyboard, each a row with its state, the session's
//! words for it and a way forward. Whether each check passes, what it says and what it offers are the session's; the page
//! only draws them and forwards its commands (ADR 0008).

use std::path::PathBuf;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib;
use kanata_gui_core::text::Message;
use kanata_gui_session::{Checks, Event, LayoutId, Session, UinputAccess};

use crate::window::Section;
use crate::{choose, hub, text, widgets, window};

mod imp {
    use std::cell::{Cell, RefCell};
    use std::path::PathBuf;

    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/checks_page.ui")]
    pub struct ChecksPage {
        #[template_child]
        pub page: TemplateChild<adw::PreferencesPage>,
        #[template_child]
        pub busy: TemplateChild<adw::Spinner>,
        #[template_child]
        pub check_again: TemplateChild<gtk::Button>,
        #[template_child]
        pub kanata_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub kanata_icon: TemplateChild<gtk::Image>,
        #[template_child]
        pub use_bundled: TemplateChild<gtk::Button>,
        #[template_child]
        pub access_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub access_icon: TemplateChild<gtk::Image>,
        #[template_child]
        pub access_busy: TemplateChild<adw::Spinner>,
        #[template_child]
        pub set_up_access: TemplateChild<gtk::Button>,
        #[template_child]
        pub layout_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub layout_names: TemplateChild<gtk::StringList>,
        #[template_child]
        pub layout_icon: TemplateChild<gtk::Image>,
        #[template_child]
        pub use_this_layout: TemplateChild<gtk::Button>,
        #[template_child]
        pub config_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub import_found: TemplateChild<gtk::Button>,
        #[template_child]
        pub import_file: TemplateChild<gtk::Button>,
        #[template_child]
        pub others_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub checks_continue: TemplateChild<gtk::Button>,
        /// The rows of the other kanata, drawn again with each checks.
        pub other_rows: RefCell<Vec<adw::ActionRow>>,
        /// The ids of the imported geometries the picker lists after the built-in layouts.
        pub custom_ids: RefCell<Vec<String>>,
        /// The picker is set from the checks, not by the user: its change is no pick.
        pub quiet: Cell<bool>,
        /// An import this page started is under way, so its name clash is answered here.
        pub importing: Cell<bool>,
        /// kanata's own config, which the page offers to make a preset of.
        pub config_path: RefCell<Option<PathBuf>>,
        /// What the access check says, and how the last run of the setup ended.
        pub access_text: RefCell<String>,
        pub setup_result: RefCell<String>,
        /// What the config check says, and how the last import ended.
        pub config_text: RefCell<String>,
        pub import_result: RefCell<String>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ChecksPage {
        const NAME: &'static str = "KanataGuiChecksPage";
        type Type = super::ChecksPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for ChecksPage {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for ChecksPage {}
    impl BinImpl for ChecksPage {}
}

glib::wrapper! {
    pub struct ChecksPage(ObjectSubclass<imp::ChecksPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// Shows on `icon` whether a check passed, from the icon theme: a key of this frontend's (ADR 0011), not words; the words
/// beside it say the same.
pub fn state(icon: &gtk::Image, passed: bool) {
    let (name, class, other) = if passed {
        ("emblem-ok-symbolic", "success", "warning")
    } else {
        ("dialog-warning-symbolic", "warning", "success")
    };
    icon.set_icon_name(Some(name));
    icon.remove_css_class(other);
    icon.add_css_class(class);
}

/// An icon for a check's state, which a screen reader skips: the words beside it say the same.
#[must_use]
pub fn state_icon(passed: bool) -> gtk::Image {
    let icon = gtk::Image::builder()
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build();
    state(&icon, passed);
    icon
}

/// `first`, then `second` on a line of its own when there is one.
fn lines(first: &str, second: &str) -> String {
    match (first.is_empty(), second.is_empty()) {
        (_, true) => first.to_owned(),
        (true, false) => second.to_owned(),
        (false, false) => format!("{first}\n{second}"),
    }
}

/// A row of the other kanata: what it is, with its state.
fn other_row(words: &str, passed: bool) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_use_markup(false);
    row.set_title(words);
    row.set_title_selectable(true);
    row.add_prefix(&state_icon(passed));
    row
}

impl ChecksPage {
    /// The words and the commands of the page's widgets.
    fn set_up(&self) {
        let imp = self.imp();
        imp.page
            .set_description(&text::markup(&Message::ChecksIntro));
        let working = text::plain(&Message::LabelWorking);
        widgets::label(&*imp.busy, &working);
        widgets::label(&*imp.access_busy, &working);
        for (row, title) in [
            (&*imp.kanata_row, Message::LabelKanata),
            (&*imp.access_row, Message::LabelAccess),
            (&*imp.config_row, Message::LabelKanataConfig),
        ] {
            row.set_use_markup(false);
            row.set_title(&text::plain(&title));
        }
        imp.layout_row.set_use_markup(false);
        imp.layout_row
            .set_title(&text::show(&Message::LabelPhysicalLayout));
        imp.others_group
            .set_title(&text::markup(&Message::LabelOthers));
        for (button, words) in [
            (&*imp.check_again, Message::CheckAgain),
            (&*imp.use_bundled, Message::UseBundledKanata),
            (&*imp.set_up_access, Message::SetUpAccess),
            (&*imp.use_this_layout, Message::UseThisLayout),
            (&*imp.import_found, Message::ImportConfig),
            (&*imp.import_file, Message::ImportPreset),
            (&*imp.checks_continue, Message::ChecksContinue),
        ] {
            button.set_label(&text::show(&words));
        }
        for id in LayoutId::ALL {
            imp.layout_names
                .append(&text::plain(&Message::PhysicalLayout(id)));
        }

        imp.check_again
            .connect_clicked(|_| hub::with(Session::check_again));
        imp.use_bundled
            .connect_clicked(|_| hub::with(Session::use_bundled_kanata));
        imp.set_up_access
            .connect_clicked(|_| hub::with(Session::set_up_access));
        imp.checks_continue
            .connect_clicked(|button| window::go(button, Section::Keyboard));
        let page = self.downgrade();
        imp.layout_row.connect_selected_notify(move |row| {
            if let Some(page) = page.upgrade()
                && !page.imp().quiet.get()
            {
                pick(row.selected(), &page.imp().custom_ids.borrow());
            }
        });
        let page = self.downgrade();
        imp.use_this_layout.connect_clicked(move |_| {
            if let Some(page) = page.upgrade() {
                let imp = page.imp();
                pick(imp.layout_row.selected(), &imp.custom_ids.borrow());
            }
        });
        let page = self.downgrade();
        imp.import_found.connect_clicked(move |_| {
            if let Some(page) = page.upgrade() {
                let path = page.imp().config_path.borrow().clone();
                if let Some(path) = path {
                    page.import(path);
                }
            }
        });
        let page = self.downgrade();
        imp.import_file.connect_clicked(move |button| {
            let page = page.clone();
            choose::file(
                button,
                &Message::ImportTitle,
                Some((&Message::FilterKbdFile, "*.kbd")),
                move |path| {
                    if let Some(page) = page.upgrade() {
                        page.import(path);
                    }
                },
            );
        });
    }

    /// Makes a text preset of the config at `path`; the row says how it went.
    fn import(&self, path: PathBuf) {
        let imp = self.imp();
        imp.import_result.replace(String::new());
        self.show_config_words();
        imp.importing.set(true);
        hub::with(|session| session.import_preset(path));
    }

    /// One event of the session's, on the main thread.
    pub fn hear(&self, event: &Event) {
        let imp = self.imp();
        match event {
            Event::Checks(checks) => self.show(checks),
            Event::SetupEnded { outcome, .. } => {
                imp.setup_result.replace(text::plain(&outcome.message()));
                self.show_access_words();
            }
            Event::PresetImported(name) if imp.importing.get() => {
                imp.importing.set(false);
                imp.import_result
                    .replace(text::plain(&Message::PresetImported { name: name.clone() }));
                self.show_config_words();
            }
            Event::PresetRefused(refusal) if imp.importing.get() => {
                imp.importing.set(false);
                imp.import_result.replace(text::plain(&refusal.message()));
                self.show_config_words();
            }
            // a name another preset has: the page takes the first free one, as it asks nothing of the import
            Event::ImportClash(clash) if imp.importing.get() => {
                let (path, name) = (clash.path.clone(), clash.suggested.clone());
                hub::with(|session| session.import_preset_as(path, name));
            }
            _ => {}
        }
    }

    fn show(&self, checks: &Checks) {
        let imp = self.imp();
        imp.busy.set_visible(checks.busy);
        imp.check_again.set_sensitive(!checks.busy);
        imp.checks_continue.set_sensitive(checks.passed());

        state(&imp.kanata_icon, checks.kanata.passed());
        imp.kanata_row
            .set_subtitle(&text::plain(&checks.kanata_message()));
        imp.use_bundled.set_visible(checks.kanata.offers_bundled());
        imp.use_bundled.set_sensitive(!checks.busy);

        state(
            &imp.access_icon,
            checks.access.uinput == UinputAccess::Ready,
        );
        imp.access_text
            .replace(text::plain(&checks.access_message()));
        if checks.access.busy {
            // a new run: what the last one said no longer holds
            imp.setup_result.replace(String::new());
        }
        self.show_access_words();
        imp.set_up_access
            .set_visible(checks.access.offers_setup() || checks.access.busy);
        imp.set_up_access
            .set_sensitive(checks.access.offers_setup());
        imp.access_busy.set_visible(checks.access.busy);

        self.show_layout(checks);
        self.show_others(checks);

        imp.config_path.replace(checks.config.clone());
        imp.import_found.set_visible(checks.config.is_some());
        imp.config_text.replace(
            checks
                .config_message()
                .map_or_else(String::new, |message| text::plain(&message)),
        );
        self.show_config_words();
    }

    /// The physical layouts in the picker, the one in use chosen, and whether it is only guessed.
    fn show_layout(&self, checks: &Checks) {
        let imp = self.imp();
        state(&imp.layout_icon, checks.layout.passed());
        imp.layout_row.set_subtitle(&if checks.layout.passed() {
            String::new()
        } else {
            text::plain(&Message::CheckLayoutGuessed)
        });
        imp.use_this_layout.set_visible(!checks.layout.passed());
        let index = layout_index(checks);
        imp.quiet.set(true);
        set_custom_names(&imp.layout_names, checks);
        imp.layout_row
            .set_selected(u32::try_from(index).unwrap_or(0));
        imp.quiet.set(false);
        imp.custom_ids
            .replace(checks.custom_layouts.iter().map(|c| c.id.clone()).collect());
    }

    /// The other kanata: that there is none, or a row for each with the command to run and the unit the page can stop.
    fn show_others(&self, checks: &Checks) {
        let imp = self.imp();
        for row in imp.other_rows.take() {
            imp.others_group.remove(&row);
        }
        let mut rows = Vec::new();
        if checks.others.passed()
            && let Some(message) = checks.others_message()
        {
            rows.push(other_row(&text::plain(&message), true));
        }
        for other in &checks.others.found {
            let row = other_row(&text::plain(&other.message), false);
            if let Some(command) = &other.command {
                row.set_subtitle(command);
                row.set_subtitle_selectable(true);
            }
            if let Some(unit) = &other.stop_unit {
                let stop = gtk::Button::with_mnemonic(&text::show(&Message::StopAndDisable));
                stop.set_valign(gtk::Align::Center);
                stop.set_sensitive(!checks.busy);
                let unit = unit.clone();
                stop.connect_clicked(move |_| {
                    let unit = unit.clone();
                    hub::with(|session| session.stop_other_kanata(unit));
                });
                row.add_suffix(&stop);
            }
            rows.push(row);
        }
        if let Some(failed) = &checks.stop_failed {
            let row = other_row(&text::plain(failed), false);
            row.add_css_class("error");
            rows.push(row);
        }
        for row in &rows {
            imp.others_group.add(row);
        }
        imp.others_group.set_visible(!rows.is_empty());
        imp.other_rows.replace(rows);
    }

    fn show_access_words(&self) {
        let imp = self.imp();
        let words = lines(&imp.access_text.borrow(), &imp.setup_result.borrow());
        imp.access_row.set_subtitle(&words);
    }

    fn show_config_words(&self) {
        let imp = self.imp();
        let words = lines(&imp.config_text.borrow(), &imp.import_result.borrow());
        imp.config_row.set_subtitle(&words);
    }
}

/// Where the physical layout in use is in a picker of the built-in layouts followed by the imported ones.
#[must_use]
pub fn layout_index(checks: &Checks) -> usize {
    let current = checks.layout.current();
    checks
        .custom_chosen
        .as_ref()
        .and_then(|id| checks.custom_layouts.iter().position(|c| &c.id == id))
        .map(|at| LayoutId::ALL.len() + at)
        .or_else(|| LayoutId::ALL.iter().position(|id| *id == current))
        .unwrap_or(0)
}

/// Puts the imported layouts of `checks` after the built-in ones in `names`, a picker's list.
pub fn set_custom_names(names: &gtk::StringList, checks: &Checks) {
    let custom: Vec<&str> = checks
        .custom_layouts
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    let built_in = u32::try_from(LayoutId::ALL.len()).unwrap_or(u32::MAX);
    names.splice(built_in, names.n_items().saturating_sub(built_in), &custom);
}

/// The user picked the physical layout at `index` of a picker of the built-in layouts followed by the imported ones, whose
/// ids are `custom_ids`.
pub fn pick(index: u32, custom_ids: &[String]) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    if let Some(layout) = LayoutId::ALL.get(index) {
        let layout = *layout;
        hub::with(|session| session.pick_layout(layout));
    } else if let Some(id) = index
        .checked_sub(LayoutId::ALL.len())
        .and_then(|at| custom_ids.get(at))
    {
        let id = id.clone();
        hub::with(|session| session.pick_custom_layout(id));
    }
}
