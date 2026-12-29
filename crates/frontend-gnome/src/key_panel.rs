//! The key edit panel (#19, #278): core's [`Panel`] open on one key of the keyboard view the session sent last, its state shown
//! in libadwaita's rows, and each change it gives forwarded to the session at once (ADR 0008). Every decision is the panel's:
//! this shows its rows and its words and decides nothing. The output key is picked in [`KeyPicker`].

use std::rc::Rc;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gdk, glib};
use kanata_gui_core::key_edit::{
    HoldChoice, Kind, MODIFIERS, Panel, button_message, direction_message, variant_message,
};
use kanata_gui_core::preset::{
    MACRO_MAX_DELAY_MS, MOUSE_MAX_DISTANCE, MouseButton, MouseDirection, TapHoldVariant,
};
use kanata_gui_core::text::Message;
use kanata_gui_session::KeyboardView;

use crate::kind_item::{self, KindItem};
use crate::{hub, text, widgets};

mod imp {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use adw::subclass::prelude::*;
    use gtk::glib;
    use kanata_gui_core::key_edit::{Kind, Panel};

    use crate::key_picker::KeyPicker;

    /// What closing the panel does, given the code of the key it was open on.
    pub type Closed = Rc<dyn Fn(u16)>;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/key_panel.ui")]
    pub struct KeyPanel {
        #[template_child]
        pub key_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub on_layer: TemplateChild<gtk::Label>,
        #[template_child]
        pub reset: TemplateChild<gtk::Button>,
        #[template_child]
        pub close: TemplateChild<gtk::Button>,
        #[template_child]
        pub body: TemplateChild<gtk::Box>,
        #[template_child]
        pub fields: TemplateChild<gtk::ScrolledWindow>,
        #[template_child]
        pub missing: TemplateChild<gtk::Label>,
        #[template_child]
        pub kind: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub variant: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub hold: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub hold_modifier: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub target: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub tap_timeout: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub hold_timeout: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub one_shot_timeout: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub prior_idle: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub dance_timeout: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub caps_toggle: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub caps_timeout: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub unicode_text: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub unicode_code: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub mouse_button: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub mouse_direction: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub mouse_interval: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub mouse_distance: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub preset_timings: TemplateChild<adw::ButtonRow>,
        #[template_child]
        pub unicode_note: TemplateChild<gtk::Label>,
        #[template_child]
        pub steps_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub delay_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub delay: TemplateChild<adw::SpinRow>,
        #[template_child]
        pub macro_buttons: TemplateChild<adw::WrapBox>,
        #[template_child]
        pub add_key: TemplateChild<gtk::Button>,
        #[template_child]
        pub add_key_content: TemplateChild<adw::ButtonContent>,
        #[template_child]
        pub add_delay: TemplateChild<gtk::Button>,
        #[template_child]
        pub add_delay_content: TemplateChild<adw::ButtonContent>,
        #[template_child]
        pub output_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub output: TemplateChild<gtk::Label>,
        #[template_child]
        pub modifiers_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub picker: TemplateChild<KeyPicker>,
        /// The panel while it is open on a key.
        pub panel: RefCell<Option<Panel>>,
        /// The rows are being set from the panel: what they tell is not the user's choice.
        pub updating: Cell<bool>,
        /// The key can be changed now.
        pub editable: Cell<bool>,
        /// The actions offered, in the order of the list's items.
        pub kinds: RefCell<Vec<Kind>>,
        /// What the panel does once it is closed, with the key it was open on.
        pub closed: RefCell<Option<Closed>>,
        /// A check button per modifier, in the order of the panel's modifiers.
        pub modifiers: RefCell<Vec<gtk::CheckButton>>,
        /// The macro's steps as their rows say them, and the rows.
        pub steps: RefCell<Vec<String>>,
        pub step_rows: RefCell<Vec<adw::ActionRow>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for KeyPanel {
        const NAME: &'static str = "KanataGuiKeyPanel";
        type Type = super::KeyPanel;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            <KeyPicker as gtk::prelude::StaticType>::static_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for KeyPanel {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for KeyPanel {}
    impl BinImpl for KeyPanel {}
}

glib::wrapper! {
    pub struct KeyPanel(ObjectSubclass<imp::KeyPanel>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// The frontend's own name of a kind, for the widgets' names (docs/frontends.md: enums, named at the edge).
const fn key(kind: Kind) -> &'static str {
    match kind {
        Kind::Key => "Key",
        Kind::KeyWithMods => "KeyWithMods",
        Kind::TapHold => "TapHold",
        Kind::Macro => "Macro",
        Kind::OneShot => "OneShot",
        Kind::TapDance => "TapDance",
        Kind::CapsWord => "CapsWord",
        Kind::Leader => "Leader",
        Kind::Unicode => "Unicode",
        Kind::MouseButton => "MouseButton",
        Kind::MouseWheel => "MouseWheel",
        Kind::MouseMove => "MouseMove",
        Kind::Disable => "Disable",
        Kind::LayerWhileHeld => "LayerWhileHeld",
        Kind::LayerSwitch => "LayerSwitch",
        Kind::Reset => "Reset",
    }
}

/// A spin row's value as a whole number of milliseconds or units; none outside `u16`.
// why: the value is rounded and checked to be inside u16's range before the cast
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is rounded and checked to be inside u16's range before the cast"
)]
fn whole(value: f64) -> Option<u16> {
    let value = value.round();
    (0.0..=f64::from(u16::MAX))
        .contains(&value)
        .then_some(value as u16)
}

/// Gives the combo row `row` the choices `names`, unless it has them already (a new model loses the selection).
fn fill(row: &adw::ComboRow, names: &[String]) {
    let same = row
        .model()
        .and_downcast::<gtk::StringList>()
        .is_some_and(|list| {
            let shown: Vec<String> = (0..list.n_items())
                .filter_map(|at| list.string(at))
                .map(String::from)
                .collect();
            shown == names
        });
    if !same {
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        row.set_model(Some(&gtk::StringList::new(&names)));
    }
}

/// Selects the choice at `at` of the combo row `row`, or none.
fn select(row: &adw::ComboRow, at: Option<usize>) {
    let at = at
        .and_then(|at| u32::try_from(at).ok())
        .unwrap_or(gtk::INVALID_LIST_POSITION);
    if row.selected() != at {
        row.set_selected(at);
    }
}

/// Sets the spin row `row` to `value`.
fn set_spin(row: &adw::SpinRow, value: u16) {
    let value = f64::from(value);
    if (row.value() - value).abs() > f64::EPSILON {
        row.set_value(value);
    }
}

/// The words of `messages`, plain.
fn words(messages: &[Message]) -> Vec<String> {
    messages.iter().map(text::plain).collect()
}

fn choose_variant(panel: &mut Panel, at: usize) {
    if let Some(variant) = TapHoldVariant::ALL.get(at) {
        panel.set_variant(*variant);
    }
}

fn choose_kind_at(panel: &mut Panel, at: usize) {
    if let Some(kind) = panel.editor.kinds.get(at).copied() {
        panel.set_kind(kind);
    }
}

fn choose_hold(panel: &mut Panel, at: usize) {
    if let Some(hold) = panel.editor.holds.get(at).copied() {
        panel.set_hold(hold);
    }
}

fn choose_hold_modifier(panel: &mut Panel, at: usize) {
    if let Some(modifier) = MODIFIERS.get(at) {
        panel.set_hold_modifier(*modifier);
    }
}

fn choose_target(panel: &mut Panel, at: usize) {
    if let Some(id) = panel.editor.targets.get(at).map(|target| target.id) {
        panel.set_layer(id);
    }
}

fn choose_button(panel: &mut Panel, at: usize) {
    if let Some(button) = MouseButton::ALL.get(at) {
        panel.set_button(*button);
    }
}

fn choose_direction(panel: &mut Panel, at: usize) {
    if let Some(direction) = MouseDirection::ALL.get(at) {
        panel.set_direction(*direction);
    }
}

/// A step's buttons: each one's name, icon and words, whether it does anything for the step at `at` of a macro whose last
/// step is at `last`, and what it does.
type StepButton = (
    &'static str,
    &'static str,
    Message,
    bool,
    fn(&mut Panel, usize),
);

fn step_buttons(at: usize, last: usize) -> [StepButton; 4] {
    [
        (
            "macroStepUp",
            "go-up-symbolic",
            Message::MacroMoveUp,
            at > 0,
            |panel: &mut Panel, at: usize| {
                panel.move_step(at, false);
            },
        ),
        (
            "macroStepDown",
            "go-down-symbolic",
            Message::MacroMoveDown,
            at < last,
            |panel: &mut Panel, at: usize| {
                panel.move_step(at, true);
            },
        ),
        (
            "macroStepChange",
            "document-edit-symbolic",
            Message::MacroChangeStep,
            true,
            |panel: &mut Panel, at: usize| {
                panel.change_step(at);
            },
        ),
        (
            "macroStepRemove",
            "user-trash-symbolic",
            Message::MacroRemoveStep,
            true,
            |panel: &mut Panel, at: usize| {
                panel.remove_step(at);
            },
        ),
    ]
}

impl KeyPanel {
    /// Opens the panel on the key with evdev `code` of `view`; false when the view cannot change that key.
    pub fn open(&self, view: &KeyboardView, code: u16) -> bool {
        let Some(panel) = Panel::open(view, code) else {
            return false;
        };
        let imp = self.imp();
        imp.picker.stop_waiting();
        imp.panel.replace(Some(panel));
        self.show();
        true
    }

    /// The key the panel is open on.
    pub fn code(&self) -> Option<u16> {
        self.imp().panel.borrow().as_ref().map(|panel| panel.code)
    }

    /// The keyboard's way into the panel: its first field takes the focus.
    pub fn focus_first(&self) {
        self.imp().kind.grab_focus();
    }

    /// Calls `closed` with the key's evdev code each time the panel closes.
    pub fn connect_closed(&self, closed: impl Fn(u16) + 'static) {
        self.imp().closed.replace(Some(Rc::new(closed)));
    }

    /// Closes the panel. The changes made stay.
    pub fn close(&self) {
        let imp = self.imp();
        imp.picker.stop_waiting();
        // why: statements of their own, so both borrows end before the page hears of it
        let panel = imp.panel.take();
        let closed = imp.closed.borrow().clone();
        if let (Some(panel), Some(closed)) = (panel, closed) {
            closed(panel.code);
        }
    }

    /// Puts the keys to pick from under the fields, for a narrow panel, or beside them.
    pub fn set_stacked(&self, stacked: bool) {
        let imp = self.imp();
        imp.body.set_orientation(if stacked {
            gtk::Orientation::Vertical
        } else {
            gtk::Orientation::Horizontal
        });
        // beside each other both have half; under the fields the keys have what the fields leave
        imp.body.set_homogeneous(!stacked);
        imp.fields.set_vexpand(!stacked);
        imp.fields.set_propagate_natural_height(stacked);
        imp.picker.ask_height(stacked);
        imp.reset.set_label(&text::show(&if stacked {
            Message::ResetShort
        } else {
            Message::ResetToDefault
        }));
    }

    /// A new view from the session: the panel follows it, or closes when its key or its layer is no longer shown.
    pub fn follow(&self, view: &KeyboardView) {
        let imp = self.imp();
        let Some(open) = imp
            .panel
            .borrow_mut()
            .as_mut()
            .map(|panel| panel.follow(view))
        else {
            return;
        };
        if open {
            self.show();
        } else {
            self.close();
        }
    }

    /// Whether the key can be changed now; the panel stays open either way.
    pub fn set_editable(&self, editable: bool) {
        let imp = self.imp();
        imp.body.set_sensitive(editable);
        imp.editable.set(editable);
        self.show();
    }

    /// The words that do not change, the choices that do not change, and what each control does.
    fn set_up(&self) {
        self.set_up_words();
        self.set_up_lists();
        self.set_up_controls();
        self.set_up_kinds();
        self.set_up_picker();
        self.set_stacked(false);
    }

    /// The words of the panel's fixed parts.
    fn set_up_words(&self) {
        let imp = self.imp();
        widgets::name(&*imp.close, &text::plain(&Message::Close));
        let titles: [(&adw::PreferencesRow, Message); 14] = [
            (imp.variant.upcast_ref(), Message::LabelVariant),
            (imp.hold_modifier.upcast_ref(), Message::LabelHoldModifier),
            (imp.target.upcast_ref(), Message::LabelTargetLayer),
            (imp.tap_timeout.upcast_ref(), Message::LabelTapTimeout),
            (imp.hold_timeout.upcast_ref(), Message::LabelHoldTimeout),
            (
                imp.one_shot_timeout.upcast_ref(),
                Message::LabelOneShotTimeout,
            ),
            (
                imp.unicode_text.upcast_ref(),
                Message::LabelUnicodeCharacter,
            ),
            (imp.mouse_button.upcast_ref(), Message::LabelMouseButton),
            (
                imp.mouse_direction.upcast_ref(),
                Message::LabelMouseDirection,
            ),
            (imp.delay.upcast_ref(), Message::LabelMacroDelay),
            (imp.prior_idle.upcast_ref(), Message::LabelPriorIdle),
            (
                imp.dance_timeout.upcast_ref(),
                Message::LabelTapDanceTimeout,
            ),
            (imp.caps_toggle.upcast_ref(), Message::CapsWordToggle),
            (imp.caps_timeout.upcast_ref(), Message::LabelCapsWordTimeout),
        ];
        for (row, message) in titles {
            row.set_title(&text::plain(&message));
        }
        imp.preset_timings
            .set_title(&text::plain(&Message::ResetTimings));
        imp.kind.set_title(&text::plain(&Message::LabelAction));
        imp.steps_group
            .set_title(&text::markup(&Message::LabelMacroSteps));
        imp.modifiers_group
            .set_title(&text::markup(&Message::LabelModifiers));
        imp.unicode_note
            .set_label(&text::plain(&Panel::unicode_limitation()));
        imp.add_key_content
            .set_label(&text::show(&Message::MacroAddKey));
        imp.add_delay_content
            .set_label(&text::show(&Message::MacroAddDelay));
    }

    /// The choices that are the same for every key, and a check button per modifier.
    fn set_up_lists(&self) {
        let imp = self.imp();
        let variants: Vec<Message> = TapHoldVariant::ALL
            .iter()
            .map(|variant| variant_message(*variant))
            .collect();
        fill(&imp.variant, &words(&variants));
        fill(&imp.hold_modifier, &words(&Panel::modifier_names()));
        let buttons: Vec<Message> = MouseButton::ALL
            .iter()
            .map(|button| button_message(*button))
            .collect();
        fill(&imp.mouse_button, &words(&buttons));
        let directions: Vec<Message> = MouseDirection::ALL
            .iter()
            .map(|direction| direction_message(*direction))
            .collect();
        fill(&imp.mouse_direction, &words(&directions));
        imp.delay.set_range(1.0, f64::from(MACRO_MAX_DELAY_MS));
        imp.mouse_distance
            .set_range(1.0, f64::from(MOUSE_MAX_DISTANCE));

        let mut checks = Vec::new();
        for (at, name) in words(&Panel::modifier_names()).into_iter().enumerate() {
            let check = gtk::CheckButton::builder()
                .valign(gtk::Align::Center)
                .build();
            check.set_widget_name(&format!("modifier{at}"));
            let row = adw::ActionRow::builder()
                .title(name)
                .use_markup(false)
                .activatable_widget(&check)
                .build();
            row.add_prefix(&check);
            let this = self.downgrade();
            check.connect_toggled(move |_| {
                let (Some(this), Some(modifier)) = (this.upgrade(), MODIFIERS.get(at)) else {
                    return;
                };
                this.change(|panel| panel.toggle(*modifier));
            });
            imp.modifiers_group.add(&row);
            checks.push(check);
        }
        imp.modifiers.replace(checks);
    }

    /// What each fixed control does to the panel.
    fn set_up_controls(&self) {
        let imp = self.imp();
        let this = self.downgrade();
        imp.close.connect_clicked(move |_| {
            if let Some(this) = this.upgrade() {
                this.close();
            }
        });
        self.on_press(&imp.reset, Panel::reset);
        let keys = gtk::EventControllerKey::new();
        let this = self.downgrade();
        keys.connect_key_pressed(move |_, key, _, _| match this.upgrade() {
            Some(this) if key == gdk::Key::Escape => {
                this.close();
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
        self.add_controller(keys);
        self.on_choice(&imp.kind, choose_kind_at);
        self.on_choice(&imp.variant, choose_variant);
        self.on_choice(&imp.hold, choose_hold);
        self.on_choice(&imp.hold_modifier, choose_hold_modifier);
        self.on_choice(&imp.target, choose_target);
        self.on_choice(&imp.mouse_button, choose_button);
        self.on_choice(&imp.mouse_direction, choose_direction);
        self.on_value(&imp.tap_timeout, Panel::set_tap_timeout);
        self.on_value(&imp.hold_timeout, Panel::set_hold_timeout);
        self.on_value(&imp.one_shot_timeout, Panel::set_one_shot_timeout);
        self.on_value(&imp.prior_idle, |panel, ms| {
            panel.set_prior_idle(ms.unwrap_or(0));
        });
        self.on_value(&imp.dance_timeout, Panel::set_dance_timeout);
        self.on_value(&imp.caps_timeout, Panel::set_caps_timeout);
        let this = self.downgrade();
        imp.caps_toggle.connect_active_notify(move |row| {
            let on = row.is_active();
            if let Some(this) = this.upgrade() {
                this.change(|panel| panel.set_caps_toggle(on));
            }
        });
        self.on_value(&imp.mouse_interval, Panel::set_mouse_interval);
        self.on_value(&imp.mouse_distance, Panel::set_mouse_distance);
        self.on_value(&imp.delay, |panel, ms| {
            panel.set_delay(ms.unwrap_or(u16::MAX));
        });
        let this = self.downgrade();
        imp.unicode_text.connect_changed(move |entry| {
            let typed = entry.text();
            if let Some(this) = this.upgrade() {
                this.change(|panel| {
                    panel.set_unicode_text(&typed);
                });
            }
        });
        self.on_press(&imp.add_key, |panel| {
            panel.add_key_step();
        });
        self.on_press(&imp.add_delay, |panel| {
            panel.add_delay_step();
        });
        let this = self.downgrade();
        imp.preset_timings.connect_activated(move |_| {
            if let Some(this) = this.upgrade() {
                this.change(|panel| {
                    panel.set_tap_timeout(None);
                    panel.set_hold_timeout(None);
                    panel.set_one_shot_timeout(None);
                    panel.set_prior_idle(0);
                    panel.set_dance_timeout(None);
                    panel.set_caps_timeout(None);
                    panel.clear_mouse_timings();
                });
            }
        });
    }

    /// The list of actions: each with what it does under its name, under the heading of its section.
    fn set_up_kinds(&self) {
        let row = &self.imp().kind;
        row.set_expression(Some(KindItem::this_expression("name")));
        row.set_list_factory(Some(&kind_item::rows(row)));
        row.set_header_factory(Some(&kind_item::headings()));
    }

    /// The keys an output key is picked from change the panel, as every field does.
    fn set_up_picker(&self) {
        let this = self.downgrade();
        self.imp().picker.connect_changed(move |change| {
            if let Some(this) = this.upgrade() {
                this.change(change);
            }
        });
    }

    /// The combo row `row` chooses with `choose` the choice at its selected row.
    fn on_choice(&self, row: &adw::ComboRow, choose: fn(&mut Panel, usize)) {
        let this = self.downgrade();
        row.connect_selected_notify(move |row| {
            let (Some(this), Ok(at)) = (this.upgrade(), usize::try_from(row.selected())) else {
                return;
            };
            this.change(|panel| choose(panel, at));
        });
    }

    /// The spin row `row` sets its value with `set`.
    fn on_value(&self, row: &adw::SpinRow, set: fn(&mut Panel, Option<u16>)) {
        let this = self.downgrade();
        row.connect_value_notify(move |row| {
            let value = whole(row.value());
            if let Some(this) = this.upgrade() {
                this.change(|panel| set(panel, value));
            }
        });
    }

    /// The button `button` changes the panel with `press`.
    fn on_press(&self, button: &gtk::Button, press: fn(&mut Panel)) {
        let this = self.downgrade();
        button.connect_clicked(move |_| {
            if let Some(this) = this.upgrade() {
                this.change(press);
            }
        });
    }

    /// Changes the open panel with `change`, as the user's choice, sends the key's new action where that completed one, then
    /// shows the panel.
    fn change(&self, change: impl FnOnce(&mut Panel)) {
        let imp = self.imp();
        if imp.updating.get() {
            return;
        }
        let changed = imp.panel.borrow_mut().as_mut().and_then(|panel| {
            change(panel);
            panel.take_change()
        });
        if let Some((code, action)) = changed {
            hub::with(|session| session.set_key(code, action));
        }
        self.show();
    }

    /// Shows the panel in the rows; what they tell while they are set is not the user's choice.
    fn show(&self) {
        let imp = self.imp();
        let Some(panel) = imp.panel.borrow().clone() else {
            return;
        };
        imp.updating.set(true);
        let key = text::plain(&panel.label);
        imp.key_label.set_label(&key);
        imp.on_layer
            .set_label(&text::plain(&Message::KeyEditOnLayer {
                layer: panel.layer.clone(),
            }));
        widgets::label(self, &text::plain(&Message::KeyEditTitleOf { key }));
        imp.reset
            .set_sensitive(imp.editable.get() && panel.choice.kind != Kind::Reset);
        let missing = panel.missing();
        imp.missing.set_visible(missing.is_some());
        imp.missing
            .set_label(&missing.as_ref().map_or_else(String::new, text::plain));
        self.show_kinds(&panel);
        self.show_tap_hold(&panel);
        self.show_unicode_and_mouse(&panel);
        self.show_macro(&panel);
        self.show_output(&panel);
        imp.updating.set(false);
    }

    /// The actions offered, the chosen one selected.
    fn show_kinds(&self, panel: &Panel) {
        let imp = self.imp();
        if !imp.kinds.borrow().iter().eq(panel.editor.kinds.iter()) {
            imp.kind.set_model(Some(&kind_item::model(&panel.editor)));
            imp.kinds.replace(panel.editor.kinds.clone());
        }
        let chosen = imp
            .kinds
            .borrow()
            .iter()
            .position(|kind| *kind == panel.choice.kind);
        select(&imp.kind, chosen);
        let explanation = panel.editor.explanation(panel.choice.kind);
        imp.kind
            .set_subtitle(&explanation.as_ref().map_or_else(String::new, text::plain));
    }

    /// Chooses the action named `name` ([`key`]), as picking it in the list does; false when it is not offered.
    pub fn choose_kind(&self, name: &str) -> bool {
        let imp = self.imp();
        let at = imp
            .kinds
            .borrow()
            .iter()
            .position(|kind| key(*kind) == name);
        select(&imp.kind, at);
        at.is_some()
    }

    /// The fields of a tap-hold (how it decides, what it holds, its timings) and of a one-shot (what it gives the next
    /// key, its timeout), and the layer a layer action points at.
    fn show_tap_hold(&self, panel: &Panel) {
        let imp = self.imp();
        let kind = panel.choice.kind;
        let tap_hold = kind == Kind::TapHold;
        let one_shot = kind == Kind::OneShot;
        imp.variant.set_visible(tap_hold);
        select(
            &imp.variant,
            TapHoldVariant::ALL
                .iter()
                .position(|variant| *variant == panel.choice.variant),
        );
        imp.hold.set_visible(tap_hold || one_shot);
        imp.hold.set_title(&text::plain(&if one_shot {
            Message::LabelOneShotEffect
        } else {
            Message::LabelHold
        }));
        let holds: Vec<Message> = panel
            .editor
            .holds
            .iter()
            .map(|hold| hold.message())
            .collect();
        fill(&imp.hold, &words(&holds));
        select(
            &imp.hold,
            panel
                .editor
                .holds
                .iter()
                .position(|hold| *hold == panel.choice.hold),
        );
        imp.hold_modifier
            .set_visible((tap_hold || one_shot) && panel.choice.hold == HoldChoice::Modifier);
        select(
            &imp.hold_modifier,
            MODIFIERS
                .iter()
                .position(|modifier| *modifier == panel.choice.hold_modifier),
        );
        imp.target.set_visible(panel.wants_layer());
        let targets: Vec<String> = panel
            .editor
            .targets
            .iter()
            .map(|target| target.name.clone())
            .collect();
        fill(&imp.target, &targets);
        select(
            &imp.target,
            panel
                .editor
                .targets
                .iter()
                .position(|target| Some(target.id) == panel.choice.layer),
        );
        imp.tap_timeout.set_visible(tap_hold);
        set_spin(&imp.tap_timeout, panel.tap_timeout());
        imp.hold_timeout.set_visible(tap_hold);
        set_spin(&imp.hold_timeout, panel.hold_timeout());
        imp.one_shot_timeout.set_visible(one_shot);
        set_spin(&imp.one_shot_timeout, panel.one_shot_timeout());
        imp.prior_idle.set_visible(tap_hold);
        set_spin(&imp.prior_idle, panel.choice.prior_idle.unwrap_or(0));
        let dance = kind == Kind::TapDance;
        let caps = kind == Kind::CapsWord;
        imp.dance_timeout.set_visible(dance);
        set_spin(&imp.dance_timeout, panel.dance_timeout());
        imp.caps_toggle.set_visible(caps);
        if imp.caps_toggle.is_active() != panel.choice.caps_toggle {
            imp.caps_toggle.set_active(panel.choice.caps_toggle);
        }
        imp.caps_timeout.set_visible(caps);
        set_spin(&imp.caps_timeout, panel.caps_timeout());
        imp.preset_timings
            .set_visible(tap_hold || one_shot || dance || caps || kind.is_pointer());
        imp.preset_timings.set_sensitive(panel.has_own_timings());
    }

    /// The fields of a Unicode character (typed as itself or as its `U+` code, with what the application must support) and
    /// of the mouse actions (a button; a direction, and the interval and distance of each step).
    fn show_unicode_and_mouse(&self, panel: &Panel) {
        let imp = self.imp();
        let kind = panel.choice.kind;
        let unicode = kind == Kind::Unicode;
        imp.unicode_text.set_visible(unicode);
        // what is being typed stays as typed; the panel's text is shown once the field loses the focus
        let typed = panel.unicode_text();
        if !imp
            .unicode_text
            .state_flags()
            .contains(gtk::StateFlags::FOCUS_WITHIN)
            && imp.unicode_text.text().as_str() != typed
        {
            imp.unicode_text.set_text(&typed);
        }
        let code = panel.unicode_code();
        imp.unicode_code.set_visible(unicode && !code.is_empty());
        imp.unicode_code.set_title(&code);
        imp.unicode_note.set_visible(unicode);
        imp.mouse_button.set_visible(kind == Kind::MouseButton);
        select(
            &imp.mouse_button,
            MouseButton::ALL
                .iter()
                .position(|button| *button == panel.choice.button),
        );
        let pointer = kind.is_pointer();
        imp.mouse_direction.set_visible(pointer);
        select(
            &imp.mouse_direction,
            MouseDirection::ALL
                .iter()
                .position(|direction| *direction == panel.choice.direction),
        );
        let (interval, distance) = if kind == Kind::MouseMove {
            (Message::LabelMoveInterval, Message::LabelMoveDistance)
        } else {
            (Message::LabelWheelInterval, Message::LabelWheelDistance)
        };
        imp.mouse_interval.set_visible(pointer);
        imp.mouse_interval.set_title(&text::plain(&interval));
        set_spin(&imp.mouse_interval, panel.mouse_interval());
        imp.mouse_distance.set_visible(pointer);
        imp.mouse_distance.set_title(&text::plain(&distance));
        set_spin(&imp.mouse_distance, panel.mouse_distance());
    }

    /// A macro's or a tap-dance's steps, the delay the next delay step of a macro gets, and the buttons that add a step.
    fn show_macro(&self, panel: &Panel) {
        let imp = self.imp();
        let dance = panel.choice.kind == Kind::TapDance;
        let macro_kind = panel.choice.kind == Kind::Macro || dance;
        imp.steps_group.set_visible(macro_kind);
        imp.steps_group.set_description(Some(
            text::markup(&if dance {
                Panel::tap_dance_limits()
            } else {
                Panel::macro_limits()
            })
            .as_str(),
        ));
        imp.delay_group
            .set_visible(macro_kind && panel.has_delays());
        imp.add_delay.set_visible(panel.has_delays());
        imp.macro_buttons.set_visible(macro_kind);
        let steps: Vec<String> = words(&panel.steps());
        if *imp.steps.borrow() != steps {
            self.show_steps(&steps);
        }
        set_spin(&imp.delay, panel.choice.delay);
        imp.add_key
            .set_sensitive(panel.choice.key.is_some() && !panel.macro_is_full());
        imp.add_delay
            .set_sensitive(panel.has_delays() && !panel.macro_is_full());
    }

    /// A row per step of the macro: selected, it loads the step into the fields; its buttons move it, change it to what the
    /// fields hold, or remove it.
    fn show_steps(&self, steps: &[String]) {
        let imp = self.imp();
        for row in imp.step_rows.take() {
            imp.steps_group.remove(&row);
        }
        let mut rows = Vec::new();
        if steps.is_empty() {
            let row = adw::ActionRow::builder()
                .title(text::plain(&Message::MacroNoSteps))
                .use_markup(false)
                .build();
            imp.steps_group.add(&row);
            rows.push(row);
        }
        let last = steps.len().saturating_sub(1);
        for (at, step) in steps.iter().enumerate() {
            let row = adw::ActionRow::builder()
                .title(step.as_str())
                .use_markup(false)
                .activatable(true)
                .build();
            row.set_widget_name(&format!("macroStepSelect{at}"));
            row.connect_activated(changer(self, move |panel| {
                panel.select_step(at);
            }));
            for (name, icon, tip, sensitive, act) in step_buttons(at, last) {
                let button = gtk::Button::builder()
                    .icon_name(icon)
                    .valign(gtk::Align::Center)
                    .sensitive(sensitive)
                    .css_classes(["flat"])
                    .build();
                button.set_widget_name(&format!("{name}{at}"));
                widgets::name(&button, &text::plain(&tip));
                button.connect_clicked(changer(self, move |panel| act(panel, at)));
                row.add_suffix(&button);
            }
            imp.steps_group.add(&row);
            rows.push(row);
        }
        imp.step_rows.replace(rows);
        imp.steps.replace(steps.to_vec());
    }

    /// The output key (the tap key of a tap-hold), the modifiers held, and the keys it is picked from.
    fn show_output(&self, panel: &Panel) {
        let imp = self.imp();
        let kind = panel.choice.kind;
        imp.output_row.set_visible(kind.wants_key());
        imp.output_row
            .set_title(&text::plain(&if kind == Kind::TapHold {
                Message::LabelTapKey
            } else {
                Message::LabelOutputKey
            }));
        let output = panel.output().unwrap_or(Message::NoOutputKey);
        imp.output.set_label(&text::plain(&output));
        imp.picker.set_visible(panel.picks_key());
        if panel.picks_key() {
            imp.picker.show(panel);
        } else {
            imp.picker.stop_waiting();
        }
        imp.modifiers_group.set_visible(kind.wants_modifiers());
        for (at, check) in imp.modifiers.borrow().iter().enumerate() {
            let held = MODIFIERS
                .get(at)
                .is_some_and(|modifier| panel.choice.mods.contains(modifier));
            if check.is_active() != held {
                check.set_active(held);
            }
        }
    }
}

/// A handler that makes `change` to the panel of the widget `this`, while it is still there.
fn changer<W>(this: &KeyPanel, change: impl Fn(&mut Panel) + 'static) -> impl Fn(&W) + 'static {
    let this = this.downgrade();
    move |_| {
        if let Some(this) = this.upgrade() {
            this.change(&change);
        }
    }
}
