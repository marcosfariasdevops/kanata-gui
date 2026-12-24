//! The main window (`ui/window.blp`): the pages in a sidebar beside the page shown, which collapse into one column in a
//! narrow window; the top bar with the shown page's own buttons and, on every page, kanata's state with Start (or Restart)
//! and Stop in its menu (ADR 0034); why the unit failed with its journal, the notice of the kanata found; the preset's
//! changes with Apply and Discard, Keep and Revert; the preferences; and what the session orders the window to do. Each page hears every event of the session's after the window ([`Window::handle`]).

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gio, glib};
use kanata_gui_core::about;
use kanata_gui_core::text::Message;
use kanata_gui_session::{
    Changes, Checks, Event, KanataState, Notice, Order, QuitNote, Session, Unit, WindowState,
};

use crate::{hub, text, widgets};

/// A page of the window, a row of the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Keyboard,
    Presets,
    PresetSettings,
    Setup,
}

impl Section {
    const ALL: [Self; 4] = [
        Self::Keyboard,
        Self::Presets,
        Self::PresetSettings,
        Self::Setup,
    ];

    /// The name of its page in the stack and of its row (`ui/window.blp`): the window's own name for it, which nothing
    /// shows, and what a test presses.
    const fn name(self) -> &'static str {
        match self {
            Self::Keyboard => "keyboard",
            Self::Presets => "presets",
            Self::PresetSettings => "presetSettings",
            Self::Setup => "setup",
        }
    }

    /// Its page's title, and its row's words.
    const fn title(self) -> Message {
        match self {
            Self::Keyboard => Message::PageKeyboard,
            Self::Presets => Message::PagePresets,
            Self::PresetSettings => Message::PagePresetSettings,
            Self::Setup => Message::PageSetup,
        }
    }

    /// Its row's icon, from the icon theme: a key of this frontend's (ADR 0011), not words.
    const fn icon(self) -> &'static str {
        match self {
            Self::Keyboard => "input-keyboard-symbolic",
            Self::Presets => "view-list-symbolic",
            Self::PresetSettings => "document-properties-symbolic",
            Self::Setup => "system-run-symbolic",
        }
    }

    /// Whether its page waits for the first-run checks to pass: the keyboard and the active preset's settings.
    const fn waits_for_checks(self) -> bool {
        matches!(self, Self::Keyboard | Self::PresetSettings)
    }
}

/// The names of the window's actions that its code offers or shows off: nothing shows them.
const LINK: &str = "kanata-link";
const START: &str = "start-kanata";
const STOP: &str = "stop-kanata";
const UNDO_SETUP: &str = "undo-setup";

/// An action of the window: its name and what it does.
type Entry<T> = (&'static str, fn(&T));

mod imp {
    use std::cell::{Cell, RefCell};

    use adw::subclass::prelude::*;
    use gtk::{gio, glib};

    #[derive(gtk::CompositeTemplate, Default)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/window.ui")]
    pub struct Window {
        #[template_child]
        pub toasts: TemplateChild<adw::ToastOverlay>,
        #[template_child]
        pub split: TemplateChild<adw::NavigationSplitView>,
        #[template_child]
        pub sidebar_page: TemplateChild<adw::NavigationPage>,
        #[template_child]
        pub menu_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub sections: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub content_page: TemplateChild<adw::NavigationPage>,
        #[template_child]
        pub add_preset: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub check_again: TemplateChild<gtk::Button>,
        #[template_child]
        pub state_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub state_icon: TemplateChild<gtk::Image>,
        #[template_child]
        pub busy: TemplateChild<adw::Spinner>,
        #[template_child]
        pub state_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub setup_menu: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub failure: TemplateChild<adw::Banner>,
        #[template_child]
        pub notice: TemplateChild<adw::Banner>,
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub keyboard: TemplateChild<crate::keyboard::KeyboardPage>,
        #[template_child]
        pub presets: TemplateChild<crate::presets::PresetsPage>,
        #[template_child]
        pub preset_settings: TemplateChild<crate::preset_settings::PresetSettingsPage>,
        #[template_child]
        pub preferences_dialog: TemplateChild<adw::Dialog>,
        #[template_child]
        pub settings: TemplateChild<crate::settings::SettingsPage>,
        #[template_child]
        pub setup: TemplateChild<crate::setup::SetupPage>,
        #[template_child]
        pub changes_bar: TemplateChild<gtk::ActionBar>,
        #[template_child]
        pub changes_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub emergency: TemplateChild<gtk::Label>,
        #[template_child]
        pub apply: TemplateChild<gtk::Button>,
        #[template_child]
        pub discard: TemplateChild<gtk::Button>,
        #[template_child]
        pub keep: TemplateChild<gtk::Button>,
        #[template_child]
        pub revert: TemplateChild<gtk::Button>,
        #[template_child]
        pub journal_dialog: TemplateChild<adw::Dialog>,
        #[template_child]
        pub journal_view: TemplateChild<gtk::TextView>,
        /// The page shown.
        pub section: Cell<usize>,
        /// Whether the first-run checks were heard once: the first ones say which page the window opens on.
        pub checks_known: Cell<bool>,
        /// Whether the first show maximizes the window, as the session restored it.
        pub start_maximized: Cell<bool>,
        /// The state's menu, and what it says now: its items change in place, so an open menu stays open.
        pub state_menu: gio::Menu,
        pub state_items: RefCell<Vec<(String, &'static str)>>,
        /// The words of the last toast, for a test.
        pub told: RefCell<Option<String>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Window {
        const NAME: &'static str = "KanataGuiWindow";
        type Type = super::Window;
        type ParentType = adw::ApplicationWindow;

        fn class_init(klass: &mut Self::Class) {
            <crate::keyboard::KeyboardPage as gtk::prelude::StaticType>::static_type();
            <crate::presets::PresetsPage as gtk::prelude::StaticType>::static_type();
            <crate::preset_settings::PresetSettingsPage as gtk::prelude::StaticType>::static_type();
            <crate::settings::SettingsPage as gtk::prelude::StaticType>::static_type();
            <crate::setup::SetupPage as gtk::prelude::StaticType>::static_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for Window {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for Window {}

    impl WindowImpl for Window {
        // the session decides what closing does: hide to the tray, or quit (ADR 0020)
        fn close_request(&self) -> glib::Propagation {
            self.obj().report_size();
            crate::hub::with(kanata_gui_session::Session::window_closed);
            glib::Propagation::Stop
        }
    }

    impl ApplicationWindowImpl for Window {}
    impl AdwApplicationWindowImpl for Window {}
}

glib::wrapper! {
    pub struct Window(ObjectSubclass<imp::Window>)
        @extends adw::ApplicationWindow, gtk::ApplicationWindow, gtk::Window, gtk::Widget,
        @implements gio::ActionGroup, gio::ActionMap, gtk::Accessible, gtk::Buildable,
            gtk::ConstraintTarget, gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl Window {
    #[must_use]
    pub fn new(app: &adw::Application) -> Self {
        glib::Object::builder().property("application", app).build()
    }

    /// The words, the sidebar, the menu, the actions, and the buttons' commands.
    fn set_up(&self) {
        let imp = self.imp();
        let title = text::plain(&Message::AppTitle);
        self.set_title(Some(&title));
        self.set_icon_name(Some(crate::APP_ID));
        imp.sidebar_page.set_title(&title);
        for section in Section::ALL {
            let row = gtk::Box::builder().spacing(12).build();
            let icon = gtk::Image::from_icon_name(section.icon());
            icon.set_accessible_role(gtk::AccessibleRole::Presentation);
            row.append(&icon);
            row.append(&gtk::Label::new(Some(&text::plain(&section.title()))));
            let entry = gtk::ListBoxRow::builder()
                .name(section.name())
                .child(&row)
                .build();
            imp.sections.append(&entry);
        }
        imp.sections.connect_row_activated(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_, row| {
                if let Some(section) = usize::try_from(row.index())
                    .ok()
                    .and_then(|at| Section::ALL.get(at))
                {
                    window.show_section(*section);
                }
            }
        ));

        self.set_up_menus();
        widgets::name(&*imp.check_again, &text::plain(&Message::CheckAgain));
        widgets::label(&*imp.busy, &text::plain(&Message::LabelWorking));
        imp.check_again
            .connect_clicked(|_| hub::with(Session::check_again));
        imp.preferences_dialog
            .set_title(&text::plain(&Message::PagePreferences));
        imp.emergency
            .set_label(&text::plain(&Message::EmergencyExit));
        imp.failure
            .set_button_label(Some(&text::show(&Message::ShowJournal)));
        imp.failure.set_use_markup(false);
        imp.notice.set_use_markup(false);

        imp.apply.set_label(&text::show(&Message::ApplyChanges));
        imp.discard.set_label(&text::show(&Message::DiscardChanges));
        imp.keep.set_label(&text::show(&Message::KeepChanges));
        imp.revert.set_label(&text::show(&Message::RevertChanges));
        imp.apply
            .connect_clicked(|_| hub::with(Session::apply_changes));
        imp.discard
            .connect_clicked(|_| hub::with(Session::discard_changes));
        imp.keep
            .connect_clicked(|_| hub::with(Session::keep_changes));
        imp.revert
            .connect_clicked(|_| hub::with(Session::revert_changes));
        self.show_changes(&Changes::default());

        self.show_kanata(&KanataState::default());
        self.show_section(Section::Setup);
    }

    /// The menus of the top bars, whose items are the window's and the application's actions.
    fn set_up_menus(&self) {
        let imp = self.imp();
        let menu = |items: &[(&Message, &str)]| {
            let menu = gio::Menu::new();
            for (words, action) in items {
                menu.append(Some(&text::show(words)), Some(action));
            }
            menu
        };
        let main = gio::Menu::new();
        main.append_section(
            None,
            &menu(&[(&Message::CopyDiagnostics, "app.diagnostics")]),
        );
        main.append_section(
            None,
            &menu(&[
                (&Message::GoPreferences, "win.preferences"),
                (&Message::GoAbout, "app.about"),
            ]),
        );
        imp.menu_button.set_menu_model(Some(&main));
        widgets::name(&*imp.menu_button, &text::plain(&Message::MainMenu));

        let add = gio::Menu::new();
        add.append_section(
            None,
            &menu(&[
                (&Message::NewPreset, "win.new-preset"),
                (&Message::NewFromTemplate, "win.new-from-template"),
                (&Message::NewTextPreset, "win.new-text-preset"),
            ]),
        );
        add.append_section(
            None,
            &menu(&[(&Message::ImportPreset, "win.import-preset")]),
        );
        imp.add_preset.set_menu_model(Some(&add));
        widgets::name(&*imp.add_preset, &text::plain(&Message::AddPreset));

        imp.setup_menu
            .set_menu_model(Some(&menu(&[(&Message::UndoButton, "win.undo-setup")])));
        widgets::name(&*imp.setup_menu, &text::plain(&Message::MoreActions));
        imp.state_button.set_menu_model(Some(&imp.state_menu));

        let actions: [Entry<Self>; 9] = [
            ("show-journal", |window| {
                window.imp().journal_dialog.present(Some(window));
            }),
            ("preferences", |window| {
                window.imp().preferences_dialog.present(Some(window));
            }),
            (START, |_| hub::with(Session::start_kanata)),
            (STOP, |_| hub::with(Session::stop_kanata)),
            ("new-preset", |_| hub::with(Session::create_preset)),
            ("new-from-template", |window| {
                window.imp().presets.choose_template();
            }),
            ("new-text-preset", |_| {
                hub::with(Session::create_text_preset);
            }),
            ("import-preset", |window| window.imp().presets.import()),
            (UNDO_SETUP, |window| window.imp().setup.ask_undo()),
        ];
        for (name, run) in actions {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |_, _| run(&window)
            ));
            self.add_action(&action);
        }
        // the menu's line that says the link to kanata: to read, not to choose
        let link = gio::SimpleAction::new(LINK, None);
        link.set_enabled(false);
        self.add_action(&link);
    }

    /// Offers the window's action `name`, or shows it off.
    fn offer(&self, name: &str, offered: bool) {
        if let Some(action) = self.lookup_action(name).and_downcast::<gio::SimpleAction>() {
            action.set_enabled(offered);
        }
    }

    /// One event of the session's, on the main thread: the window's part, then every page's.
    pub fn handle(&self, event: &Event) {
        match event {
            Event::Kanata(state) => self.show_kanata(state),
            Event::Installation(notice) => self.show_notice(notice.as_ref()),
            Event::Started(Err(e)) => self.alert(&text::plain(&e.message())),
            Event::Stopped(Err(e)) => self.alert(&text::plain(&e.message())),
            Event::Diagnostics(report) => {
                self.clipboard().set_text(report);
                self.toast(&text::plain(&Message::DiagnosticsCopied));
            }
            Event::Window(order) => self.obey(order),
            Event::Changes(changes) => self.show_changes(changes),
            Event::Applied(Err(e)) => self.alert(&text::plain(&e.message())),
            Event::Answered(answered) => {
                if let Some(message) = answered.message() {
                    self.toast(&text::plain(&message));
                }
            }
            Event::Checks(checks) => {
                self.imp().check_again.set_sensitive(!checks.busy);
                self.gate(checks);
            }
            Event::Access(access) => self.offer(UNDO_SETUP, !access.busy),
            _ => {}
        }
        let imp = self.imp();
        imp.keyboard.hear(event);
        imp.presets.hear(event);
        imp.preset_settings.hear(event);
        imp.settings.hear(event);
        imp.setup.hear(event);
    }

    /// kanata's state: the button's words and icon, a spinner while a start or stop runs, what its menu says and offers,
    /// and why the unit failed.
    fn show_kanata(&self, state: &KanataState) {
        let imp = self.imp();
        let words = state.words();
        let unit = text::plain(&words.unit);
        let link = text::plain(&words.link);
        imp.state_label.set_label(&unit);
        imp.state_button.set_tooltip_text(Some(&link));
        for named in [
            Some(imp.state_button.get().upcast::<gtk::Widget>()),
            imp.state_button.first_child(),
        ]
        .into_iter()
        .flatten()
        {
            widgets::label(&named, &unit);
        }
        imp.state_icon.set_icon_name(Some(unit_icon(&state.unit)));
        imp.state_icon.set_visible(!state.busy);
        imp.busy.set_visible(state.busy);
        let offer = state.offer();
        let start = if offer.restarts {
            Message::Restart
        } else {
            Message::Start
        };
        self.show_state_menu(vec![
            (link.replace('_', "__"), LINK),
            (text::show(&start), START),
            (text::show(&Message::Stop), STOP),
        ]);
        self.offer(START, offer.start);
        self.offer(STOP, offer.stop);
        imp.failure
            .set_title(&words.failure.as_ref().map_or_else(String::new, text::plain));
        imp.failure.set_revealed(words.failure.is_some());
        // the journal's button only when there are lines to show
        imp.failure.set_button_label(
            (!words.journal.is_empty())
                .then(|| text::show(&Message::ShowJournal))
                .as_deref(),
        );
        let title = text::plain(&words.journal_title);
        imp.journal_dialog.set_title(&title);
        imp.journal_view
            .update_property(&[gtk::accessible::Property::Label(&title)]);
        imp.journal_view
            .buffer()
            .set_text(&words.journal.join("\n"));
    }

    /// The state's menu, changed only when it says something else.
    fn show_state_menu(&self, items: Vec<(String, &'static str)>) {
        let imp = self.imp();
        if *imp.state_items.borrow() == items {
            return;
        }
        imp.state_menu.remove_all();
        let (link, offered) = (gio::Menu::new(), gio::Menu::new());
        for (words, action) in &items {
            let section = if *action == LINK { &link } else { &offered };
            section.append(Some(words), Some(&format!("win.{action}")));
        }
        imp.state_menu.append_section(None, &link);
        imp.state_menu.append_section(None, &offered);
        imp.state_items.replace(items);
    }

    /// What the search for the kanata program found: the notice and its reason, or nothing.
    fn show_notice(&self, notice: Option<&Notice>) {
        let imp = self.imp();
        let words = notice.map_or_else(String::new, |notice| {
            format!(
                "{}\n{}",
                text::plain(&notice.message),
                text::plain(&notice.detail)
            )
        });
        imp.notice.set_title(&words);
        imp.notice.set_revealed(notice.is_some());
    }

    /// The preset's changes and the countdown: what the bar says, and which of its buttons it offers.
    fn show_changes(&self, changes: &Changes) {
        let imp = self.imp();
        let message = changes.message();
        imp.changes_label
            .set_label(&message.as_ref().map_or_else(String::new, text::plain));
        imp.changes_bar.set_revealed(message.is_some());
        let on_trial = changes.revert_in.is_some();
        imp.emergency.set_visible(on_trial);
        imp.apply.set_visible(!on_trial);
        imp.discard.set_visible(!on_trial);
        imp.keep.set_visible(on_trial);
        imp.revert.set_visible(on_trial);
        imp.apply.set_sensitive(changes.offers_apply());
        imp.discard.set_sensitive(changes.offers_apply());
        imp.keep.set_sensitive(changes.offers_keep());
        imp.revert.set_sensitive(changes.offers_keep());
    }

    /// The first-run checks: the pages that wait for them are offered once they pass, and the first ones say which page
    /// the window opens on.
    fn gate(&self, checks: &Checks) {
        let imp = self.imp();
        let passed = checks.passed();
        for (at, section) in Section::ALL.iter().enumerate() {
            if section.waits_for_checks()
                && let Some(row) = imp
                    .sections
                    .row_at_index(i32::try_from(at).unwrap_or_default())
            {
                row.set_sensitive(passed);
            }
        }
        if !imp.checks_known.replace(true) {
            self.show_section(if passed {
                Section::Keyboard
            } else {
                Section::Setup
            });
        }
    }

    /// Shows the page of `section`, as a click on its row does; a page that waits for the checks is not shown before they
    /// pass.
    pub fn show_section(&self, section: Section) {
        let imp = self.imp();
        let Some(at) = Section::ALL.iter().position(|s| *s == section) else {
            return;
        };
        let row = imp
            .sections
            .row_at_index(i32::try_from(at).unwrap_or_default());
        if row.as_ref().is_some_and(|row| !row.is_sensitive()) {
            return;
        }
        imp.section.set(at);
        imp.sections.select_row(row.as_ref());
        imp.stack.set_visible_child_name(section.name());
        imp.content_page.set_title(&text::plain(&section.title()));
        imp.add_preset.set_visible(section == Section::Presets);
        imp.check_again.set_visible(section == Section::Setup);
        imp.setup_menu.set_visible(section == Section::Setup);
        imp.split.set_show_content(true);
    }

    /// The page shown.
    #[must_use]
    pub fn section(&self) -> Section {
        Section::ALL
            .get(self.imp().section.get())
            .copied()
            .unwrap_or(Section::Setup)
    }

    /// Says `words` in passing.
    pub fn toast(&self, words: &str) {
        self.imp().told.replace(Some(words.to_owned()));
        self.imp()
            .toasts
            .add_toast(adw::Toast::builder().title(words).use_markup(false).build());
    }

    /// Says `words`, about something that failed, until the user dismisses them.
    pub fn alert(&self, words: &str) {
        self.imp().told.replace(Some(words.to_owned()));
        self.imp().toasts.add_toast(
            adw::Toast::builder()
                .title(words)
                .use_markup(false)
                .timeout(0)
                .priority(adw::ToastPriority::High)
                .build(),
        );
    }

    /// The words of the last toast, for a test.
    #[must_use]
    pub fn told(&self) -> Option<String> {
        self.imp().told.borrow().clone()
    }

    /// Chooses the action named `kind` in the open key edit dialog; false without one.
    #[must_use]
    pub fn choose_kind(&self, kind: &str) -> bool {
        self.imp().keyboard.choose_kind(kind)
    }

    /// Tells the session the window's size and whether it is maximized, before it closes or quits; the size is the one
    /// it has when it is not maximized, which GTK keeps as the default size.
    pub fn report_size(&self) {
        let (width, height) = self.default_size();
        let size = |n: i32| u32::try_from(n).ok().filter(|n| *n > 0);
        let state = WindowState {
            width: size(width),
            height: size(height),
            maximized: self.is_maximized(),
        };
        hub::with(|session| session.window_state(state));
    }

    /// Does what the session orders.
    fn obey(&self, order: &Order) {
        let imp = self.imp();
        match order {
            Order::Restore(state) => {
                if let (Some(width), Some(height)) = (state.width, state.height) {
                    self.set_default_size(
                        i32::try_from(width).unwrap_or(i32::MAX),
                        i32::try_from(height).unwrap_or(i32::MAX),
                    );
                }
                imp.start_maximized.set(state.maximized);
            }
            Order::Show => self.raise(),
            Order::Hide => self.set_visible(false),
            Order::Raise(token) => {
                if let Some(token) = token {
                    self.set_startup_id(token);
                }
                self.raise();
            }
            Order::ConfirmQuit(note) => self.confirm_quit(*note),
            Order::Quit { code } => {
                hub::quit_with(*code);
                if let Some(app) = self.application() {
                    app.quit();
                }
            }
        }
    }

    /// Shows the window, maximized the first time when the session restored it so.
    fn raise(&self) {
        if self.imp().start_maximized.replace(false) {
            self.maximize();
        }
        self.present();
    }

    /// Shows the window and asks to confirm Quit, saying why it matters.
    fn confirm_quit(&self, note: QuitNote) {
        self.raise();
        let dialog = widgets::question(
            &text::plain(&Message::QuitTitle),
            Some(&text::plain(&note.message())),
            "quit",
            &text::show(&Message::QuitButton),
            true,
        );
        dialog.connect_response(None, |_, response| {
            if response == "quit" {
                hub::with(Session::quit_confirmed);
            }
        });
        dialog.present(Some(self));
    }
}

/// The icon of the unit's state, from the icon theme: a key of this frontend's (ADR 0011), not words; the words beside it
/// say the same.
const fn unit_icon(unit: &Unit) -> &'static str {
    match unit {
        Unit::Running => "media-playback-start-symbolic",
        Unit::Starting | Unit::Stopping => "emblem-synchronizing-symbolic",
        Unit::Stopped | Unit::NotInstalled => "media-playback-stop-symbolic",
        Unit::Unknown => "dialog-question-symbolic",
        Unit::Unreachable(_) | Unit::Broken { .. } | Unit::Failed { .. } => "dialog-error-symbolic",
    }
}

/// The window `widget` is in, if it is in one.
pub fn of(widget: &impl IsA<gtk::Widget>) -> Option<Window> {
    widget.root().and_downcast::<Window>()
}

/// Says `words` in passing, in the window `widget` is in.
pub fn toast(widget: &impl IsA<gtk::Widget>, words: &str) {
    if let Some(window) = of(widget) {
        window.toast(words);
    }
}

/// Shows the page of `section` in the window `widget` is in.
pub fn go(widget: &impl IsA<gtk::Widget>, section: Section) {
    if let Some(window) = of(widget) {
        window.show_section(section);
    }
}

/// About Kanata, with the facts of the KDE About page: the app's identity is core's, its icon this app's own id; the
/// dialog's own labels are libadwaita's.
#[must_use]
pub fn about_dialog() -> adw::AboutDialog {
    let authors: Vec<&str> = about::authors().iter().map(|person| person.name).collect();
    let dialog = adw::AboutDialog::builder()
        .application_name(text::plain(&Message::AppTitle))
        .application_icon(crate::APP_ID)
        .version(about::VERSION)
        .developer_name(authors.join(", "))
        .developers(authors)
        .copyright(about::COPYRIGHT)
        .license_type(gtk::License::Gpl30)
        .comments(text::plain(&Message::AppDescription))
        .build();
    for person in about::credits() {
        let who = if person.web.is_empty() {
            person.name.to_owned()
        } else {
            format!("{} {}", person.name, person.web)
        };
        dialog.add_credit_section(Some(&text::plain(&person.task)), &[who.as_str()]);
    }
    dialog
}
