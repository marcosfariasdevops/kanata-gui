//! The settings of the active preset (#31, #48, `ui/preset_settings_page.blp`): `process-unmapped-keys`, the timings of the
//! tap-holds, one-shots and mouse keys, the other `defcfg` options with the raw list, and the keyboards kanata leaves
//! alone. A change is a change like a key's, applied or discarded with the window's bar, and the page takes changes only
//! while the session says the preset is editable. What a setting does, what a change restarts and which keyboards can
//! be left alone are core's and the session's; this draws them and forwards the user's changes.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib;
use kanata_gui_core::defcfg_options::{self, DefcfgOptions, DetectMode, RepeatRate};
use kanata_gui_core::text::Message;
use kanata_gui_session::{
    Event, KeyboardRow, MouseTimings, PresetSettings, Session, TapHoldTimings,
};

use crate::{hub, text, widgets};

mod imp {
    use std::cell::{Cell, RefCell};

    use adw::subclass::prelude::*;
    use gtk::glib;
    use kanata_gui_core::defcfg_options::DefcfgOptions;
    use kanata_gui_session::KeyboardRow;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/preset_settings_page.ui")]
    pub struct PresetSettingsPage {
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub empty: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub intro_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub unmapped_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub unmapped: TemplateChild<gtk::Switch>,
        #[template_child]
        pub timings_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub tap_timeout: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub hold_timeout: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub one_shot_timeout: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub mouse_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub wheel_interval: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub wheel_distance: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub move_interval: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub move_distance: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub defcfg_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub continue_no_devs_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub continue_no_devs: TemplateChild<gtk::Switch>,
        #[template_child]
        pub detect_mode: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub block_unmapped_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub block_unmapped: TemplateChild<gtk::Switch>,
        #[template_child]
        pub rapid_event_delay: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub hardware_repeat_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub hardware_repeat: TemplateChild<gtk::Switch>,
        #[template_child]
        pub x11_repeat_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub x11_repeat: TemplateChild<gtk::Switch>,
        #[template_child]
        pub x11_delay: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub x11_rate: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub raw_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub set_raw: TemplateChild<gtk::Button>,
        #[template_child]
        pub raw_options: TemplateChild<gtk::TextView>,
        #[template_child]
        pub raw_refused: TemplateChild<gtk::Label>,
        #[template_child]
        pub raw_unset: TemplateChild<gtk::Label>,
        #[template_child]
        pub devices_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub refresh: TemplateChild<gtk::Button>,
        #[template_child]
        pub unreadable: TemplateChild<gtk::Label>,
        #[template_child]
        pub no_keyboards: TemplateChild<gtk::Label>,
        #[template_child]
        pub keyboards: TemplateChild<gtk::ListBox>,
        /// The settings are being shown: a control set to the session's value sends nothing back.
        pub showing: Cell<bool>,
        /// The preset's settings can be changed now ([`kanata_gui_session::Changes::editable`], no change on trial or
        /// under way).
        pub editable: Cell<bool>,
        /// A tap-hold needs `process-unmapped-keys` on.
        pub forced: Cell<bool>,
        /// The other options the session sent last, which a change starts from.
        pub options: RefCell<DefcfgOptions>,
        /// The raw list the session sent last, as text.
        pub raw: RefCell<String>,
        /// The keyboards the session sent last, and the box of each.
        pub rows: RefCell<Vec<KeyboardRow>>,
        pub checks: RefCell<Vec<gtk::CheckButton>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PresetSettingsPage {
        const NAME: &'static str = "KanataGuiPresetSettingsPage";
        type Type = super::PresetSettingsPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for PresetSettingsPage {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for PresetSettingsPage {}
    impl BinImpl for PresetSettingsPage {}
}

glib::wrapper! {
    pub struct PresetSettingsPage(ObjectSubclass<imp::PresetSettingsPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// A row's title, with its mnemonic.
fn titled(row: &impl IsA<adw::PreferencesRow>, message: &Message) {
    row.set_title(&text::show(message));
    row.set_use_underline(true);
}

/// A group's title and the line under it.
fn heading(group: &adw::PreferencesGroup, title: &Message, intro: &Message) {
    group.set_title(&text::plain(title));
    group.set_description(Some(&text::markup(intro)));
}

/// The whole number in a spin row, as the session takes it.
// why: the row's adjustment holds the value between 0 and 65535, and it is rounded first
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the row's adjustment holds the value between 0 and 65535, and it is rounded first"
)]
fn whole(row: &adw::SpinRow) -> u16 {
    row.value().round().clamp(0.0, f64::from(u16::MAX)) as u16
}

impl PresetSettingsPage {
    /// The words, and the controls' commands.
    fn set_up(&self) {
        self.words();
        self.connect_settings();
        self.connect_options();
        let imp = self.imp();
        imp.refresh
            .connect_clicked(|_| hub::with(Session::refresh_keyboards));
        // the keyboards are read again whenever the page is shown
        self.connect_map(|_| hub::with(Session::refresh_keyboards));
        self.gate();
    }

    /// The page's words, each the shared code's.
    fn words(&self) {
        let imp = self.imp();
        imp.empty
            .set_title(&text::plain(&Message::NoPresetSettings));
        imp.intro_group
            .set_description(Some(&text::markup(&Message::PresetSettingsIntro)));
        titled(&*imp.unmapped_row, &Message::ProcessUnmappedKeys);
        heading(
            &imp.timings_group,
            &Message::TimingsTitle,
            &Message::TimingsIntro,
        );
        titled(&*imp.tap_timeout, &Message::LabelTapTimeout);
        titled(&*imp.hold_timeout, &Message::LabelHoldTimeout);
        titled(&*imp.one_shot_timeout, &Message::LabelOneShotTimeout);
        heading(&imp.mouse_group, &Message::MouseTitle, &Message::MouseIntro);
        titled(&*imp.wheel_interval, &Message::LabelWheelInterval);
        titled(&*imp.wheel_distance, &Message::LabelWheelDistance);
        titled(&*imp.move_interval, &Message::LabelMoveInterval);
        titled(&*imp.move_distance, &Message::LabelMoveDistance);
        heading(
            &imp.defcfg_group,
            &Message::DefcfgTitle,
            &Message::DefcfgIntro,
        );
        titled(&*imp.continue_no_devs_row, &Message::LabelContinueNoDevs);
        titled(&*imp.detect_mode, &Message::LabelDetectMode);
        let modes = [
            Message::DetectModeDefault,
            Message::DetectKeyboardOnly,
            Message::DetectKeyboardMice,
            Message::DetectAny,
        ]
        .map(|message| text::plain(&message));
        let modes: Vec<&str> = modes.iter().map(String::as_str).collect();
        imp.detect_mode
            .set_model(Some(&gtk::StringList::new(&modes)));
        titled(&*imp.block_unmapped_row, &Message::LabelBlockUnmapped);
        titled(&*imp.rapid_event_delay, &Message::LabelRapidEventDelay);
        titled(&*imp.hardware_repeat_row, &Message::LabelHardwareRepeat);
        titled(&*imp.x11_repeat_row, &Message::LabelX11Repeat);
        imp.x11_repeat_row
            .set_subtitle(&text::plain(&Message::X11RepeatNote));
        titled(&*imp.x11_delay, &Message::LabelX11Delay);
        titled(&*imp.x11_rate, &Message::LabelX11Rate);
        heading(
            &imp.raw_group,
            &Message::RawOptionsTitle,
            &Message::RawOptionsIntro,
        );
        imp.set_raw.set_label(&text::show(&Message::RawOptionsSet));
        widgets::label(&*imp.raw_options, &text::plain(&Message::RawOptionsTitle));
        imp.raw_unset
            .set_label(&text::plain(&Message::RawOptionsUnset));
        heading(
            &imp.devices_group,
            &Message::DevicesTitle,
            &Message::DevicesIntro,
        );
        widgets::name(&*imp.refresh, &text::plain(&Message::RefreshDevices));
        imp.unreadable
            .set_label(&text::plain(&Message::DevicesUnreadable));
        imp.no_keyboards
            .set_label(&text::plain(&Message::NoKeyboards));
    }

    /// The commands of `process-unmapped-keys` and the timings.
    fn connect_settings(&self) {
        let imp = self.imp();
        imp.unmapped.connect_active_notify(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |switch| {
                if page.taking() {
                    let on = switch.is_active();
                    hub::with(|session| session.set_unmapped_keys(on));
                }
            }
        ));
        for row in [&*imp.tap_timeout, &*imp.hold_timeout] {
            row.connect_value_notify(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_| page.send_timings()
            ));
        }
        imp.one_shot_timeout.connect_value_notify(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |row| {
                if page.taking() {
                    let timeout = whole(row);
                    hub::with(|session| session.set_one_shot_timeout(timeout));
                }
            }
        ));
        for row in [
            &*imp.wheel_interval,
            &*imp.wheel_distance,
            &*imp.move_interval,
            &*imp.move_distance,
        ] {
            row.connect_value_notify(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_| page.send_mouse()
            ));
        }
    }

    /// The commands of the other options and the raw list.
    fn connect_options(&self) {
        let imp = self.imp();
        let switches: [(&gtk::Switch, fn(&mut DefcfgOptions, bool)); 3] = [
            (&*imp.continue_no_devs, |o, on| {
                o.continue_if_no_devs_found = on
            }),
            (&*imp.block_unmapped, |o, on| o.block_unmapped_keys = on),
            (&*imp.hardware_repeat, |o, on| o.drop_hardware_repeat = !on),
        ];
        for (switch, set) in switches {
            switch.connect_active_notify(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |switch| {
                    let on = switch.is_active();
                    page.change_options(|options| set(options, on));
                }
            ));
        }
        imp.detect_mode.connect_selected_notify(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |row| {
                // the first choice is kanata's own, the others the modes in order
                let mode = usize::try_from(row.selected())
                    .ok()
                    .and_then(|at| at.checked_sub(1))
                    .and_then(|at| DetectMode::ALL.get(at).copied());
                page.change_options(|options| options.device_detect_mode = mode);
            }
        ));
        imp.rapid_event_delay.connect_value_notify(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |row| {
                let delay = whole(row);
                page.change_options(|options| options.rapid_event_delay = delay);
            }
        ));
        imp.x11_repeat.connect_active_notify(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.send_x11_repeat()
        ));
        for row in [&*imp.x11_delay, &*imp.x11_rate] {
            row.connect_value_notify(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_| page.send_x11_repeat()
            ));
        }
        imp.set_raw.connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.send_raw()
        ));
        imp.raw_options.buffer().connect_changed(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.show_unset()
        ));
    }

    /// Whether a control the user changed is sent: not while the session's settings are being shown.
    fn taking(&self) -> bool {
        !self.imp().showing.get()
    }

    fn send_timings(&self) {
        if !self.taking() {
            return;
        }
        let imp = self.imp();
        let timings = TapHoldTimings {
            tap_timeout: whole(&imp.tap_timeout),
            hold_timeout: whole(&imp.hold_timeout),
        };
        hub::with(|session| session.set_tap_hold_timings(timings));
    }

    fn send_mouse(&self) {
        if !self.taking() {
            return;
        }
        let imp = self.imp();
        let timings = MouseTimings {
            wheel_interval: whole(&imp.wheel_interval),
            wheel_distance: whole(&imp.wheel_distance),
            move_interval: whole(&imp.move_interval),
            move_distance: whole(&imp.move_distance),
        };
        hub::with(|session| session.set_mouse_timings(timings));
    }

    /// Sends the other options as they were last told, changed by `change`.
    fn change_options(&self, change: impl FnOnce(&mut DefcfgOptions)) {
        if !self.taking() {
            return;
        }
        let mut options = self.imp().options.borrow().clone();
        change(&mut options);
        hub::with(|session| session.set_defcfg_options(options));
    }

    /// The X11 key repeat as the switch and its two rows say.
    fn send_x11_repeat(&self) {
        let imp = self.imp();
        let rate = imp.x11_repeat.is_active().then(|| RepeatRate {
            delay: whole(&imp.x11_delay),
            rate: whole(&imp.x11_rate),
        });
        self.change_options(|options| options.x11_repeat = rate);
    }

    /// Takes the raw list as written in the box, one option and its value per line, or says why it is refused.
    fn send_raw(&self) {
        let imp = self.imp();
        let buffer = imp.raw_options.buffer();
        let (start, end) = buffer.bounds();
        match defcfg_options::parse_raw(&buffer.text(&start, &end, false)) {
            Ok(raw) => {
                imp.raw_refused.set_visible(false);
                self.change_options(|options| options.raw = raw);
            }
            Err(refused) => self.refuse_raw(&refused.message()),
        }
    }

    fn refuse_raw(&self, message: &Message) {
        let imp = self.imp();
        imp.raw_refused.set_label(&text::plain(message));
        imp.raw_refused.set_visible(true);
    }

    /// Says when the list in the box is not the preset's.
    fn show_unset(&self) {
        let imp = self.imp();
        let buffer = imp.raw_options.buffer();
        let (start, end) = buffer.bounds();
        let unset = buffer.text(&start, &end, false).as_str() != imp.raw.borrow().as_str();
        imp.raw_unset.set_visible(unset);
    }

    /// One event of the session's, on the main thread.
    pub fn hear(&self, event: &Event) {
        match event {
            Event::PresetSettings(view) => self.show(view.as_deref()),
            Event::Changes(changes) => {
                self.imp()
                    .editable
                    .set(changes.editable && changes.revert_in.is_none() && !changes.busy);
                self.gate();
            }
            Event::DefcfgRefused(message) => self.refuse_raw(message),
            _ => {}
        }
    }

    /// The settings of the active preset, or that there are none to set.
    fn show(&self, view: Option<&PresetSettings>) {
        let imp = self.imp();
        let Some(view) = view else {
            imp.stack.set_visible_child_name("empty");
            self.show_rows(&[]);
            return;
        };
        imp.stack.set_visible_child_name("settings");
        imp.showing.set(true);
        imp.unmapped.set_active(view.process_unmapped_keys);
        imp.forced.set(view.unmapped_keys_forced);
        imp.unmapped_row
            .set_subtitle(&if view.unmapped_keys_forced {
                text::plain(&Message::UnmappedKeysNeeded)
            } else {
                String::new()
            });
        let values = [
            (&imp.tap_timeout, view.tap_hold.tap_timeout),
            (&imp.hold_timeout, view.tap_hold.hold_timeout),
            (&imp.one_shot_timeout, view.one_shot_timeout),
            (&imp.wheel_interval, view.mouse.wheel_interval),
            (&imp.wheel_distance, view.mouse.wheel_distance),
            (&imp.move_interval, view.mouse.move_interval),
            (&imp.move_distance, view.mouse.move_distance),
        ];
        for (row, value) in values {
            row.set_value(f64::from(value));
        }
        self.show_options(&view.defcfg);
        imp.showing.set(false);
        imp.unreadable.set_visible(view.keyboards_unreadable);
        self.show_rows(&view.keyboards);
        self.gate();
    }

    /// The other options; the raw list's box is written again only when the session's list changed, so what the user
    /// types stays until it is set or the preset's list changes (Set, Discard, a revert).
    fn show_options(&self, options: &DefcfgOptions) {
        let imp = self.imp();
        imp.continue_no_devs
            .set_active(options.continue_if_no_devs_found);
        let mode = options
            .device_detect_mode
            .and_then(|mode| DetectMode::ALL.iter().position(|m| *m == mode))
            .map_or(0, |at| u32::try_from(at + 1).unwrap_or(0));
        imp.detect_mode.set_selected(mode);
        imp.block_unmapped.set_active(options.block_unmapped_keys);
        imp.rapid_event_delay
            .set_value(f64::from(options.rapid_event_delay));
        imp.hardware_repeat
            .set_active(!options.drop_hardware_repeat);
        imp.x11_repeat.set_active(options.x11_repeat.is_some());
        if let Some(rate) = options.x11_repeat {
            imp.x11_delay.set_value(f64::from(rate.delay));
            imp.x11_rate.set_value(f64::from(rate.rate));
        }
        let raw = defcfg_options::raw_text(&options.raw);
        if *imp.raw.borrow() != raw {
            imp.raw.replace(raw.clone());
            imp.raw_options.buffer().set_text(&raw);
            imp.raw_refused.set_visible(false);
        }
        self.show_unset();
        imp.options.replace(options.clone());
    }

    /// The keyboards, a row each with the box that leaves it alone. The same names in the same order keep their rows and
    /// boxes, so the focus stays; a box the session did not change is put back.
    fn show_rows(&self, rows: &[KeyboardRow]) {
        let imp = self.imp();
        let same = imp.rows.borrow().len() == rows.len()
            && imp
                .rows
                .borrow()
                .iter()
                .zip(rows)
                .all(|(old, new)| old.name == new.name);
        if !same {
            imp.keyboards.remove_all();
            let checks: Vec<gtk::CheckButton> =
                rows.iter().map(|row| self.keyboard_row(row)).collect();
            imp.checks.replace(checks);
        }
        imp.rows.replace(rows.to_vec());
        imp.no_keyboards
            .set_visible(rows.is_empty() && !imp.unreadable.is_visible());
        self.show_checks();
    }

    /// The row of the keyboard `row`, added to the list; its box.
    fn keyboard_row(&self, row: &KeyboardRow) -> gtk::CheckButton {
        let check = gtk::CheckButton::builder()
            .name("keyboard")
            .valign(gtk::Align::Center)
            .build();
        // a name is the machine's: shown as it is
        let entry = adw::ActionRow::builder()
            .title(row.name.as_str())
            .use_markup(false)
            .activatable_widget(&check)
            .build();
        entry.add_prefix(&check);
        let note = if !row.excludable {
            Some(Message::DeviceNameUnwritable)
        } else if !row.connected {
            Some(Message::DeviceNotConnected)
        } else {
            None
        };
        if let Some(note) = note {
            entry.set_subtitle(&text::plain(&note));
        }
        let name = row.name.clone();
        check.connect_toggled(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |check| {
                if page.taking() {
                    let (name, excluded) = (name.clone(), check.is_active());
                    hub::with(|session| session.exclude_keyboard(name, excluded));
                }
            }
        ));
        self.imp().keyboards.append(&entry);
        check
    }

    /// Each keyboard's box as the session has it.
    fn show_checks(&self) {
        let imp = self.imp();
        imp.showing.set(true);
        let editable = imp.editable.get();
        for (check, row) in imp.checks.borrow().iter().zip(imp.rows.borrow().iter()) {
            check.set_active(row.excluded);
            check.set_sensitive(editable && row.excludable);
        }
        imp.showing.set(false);
    }

    /// What can be changed now: nothing while the preset cannot be edited, `process-unmapped-keys` only while no tap-hold
    /// needs it, the X11 repeat's rows only while it is on.
    fn gate(&self) {
        let imp = self.imp();
        let editable = imp.editable.get();
        for group in [
            &*imp.intro_group,
            &*imp.timings_group,
            &*imp.mouse_group,
            &*imp.defcfg_group,
            &*imp.raw_group,
        ] {
            group.set_sensitive(editable);
        }
        imp.unmapped.set_sensitive(!imp.forced.get());
        let x11 = imp.x11_repeat.is_active();
        imp.x11_delay.set_sensitive(x11);
        imp.x11_rate.set_sensitive(x11);
        self.show_checks();
    }
}
