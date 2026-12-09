//! The key edit dialog (#19): core's [`Panel`] open on one key of the keyboard view the session sent last, its state shown
//! in libadwaita's rows, and the action it gives forwarded to the session (ADR 0008). Every decision is the panel's: this
//! shows its rows and its words and decides nothing. The output key is picked on the keyboard under the rows, or pressed.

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

use crate::{hub, text, widgets};

mod imp {
    use std::cell::{Cell, RefCell};

    use adw::subclass::prelude::*;
    use gtk::glib;
    use kanata_gui_core::key_edit::{Kind, Panel};
    use kanata_gui_session::KeyboardView;

    use crate::board::KeyboardBoard;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/key_edit_dialog.ui")]
    pub struct KeyEditDialog {
        #[template_child]
        pub cancel: TemplateChild<gtk::Button>,
        #[template_child]
        pub apply: TemplateChild<gtk::Button>,
        #[template_child]
        pub key_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub kanata_name_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub layer_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub kinds_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub reset_note: TemplateChild<gtk::Label>,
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
        pub macro_buttons: TemplateChild<gtk::Box>,
        #[template_child]
        pub add_key: TemplateChild<gtk::Button>,
        #[template_child]
        pub add_key_content: TemplateChild<adw::ButtonContent>,
        #[template_child]
        pub add_delay: TemplateChild<gtk::Button>,
        #[template_child]
        pub add_delay_content: TemplateChild<adw::ButtonContent>,
        #[template_child]
        pub output_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub output_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub press_it: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub modifiers_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub pick_note: TemplateChild<gtk::Label>,
        #[template_child]
        pub press_note: TemplateChild<gtk::Label>,
        #[template_child]
        pub picker: TemplateChild<KeyboardBoard>,
        /// The view the session sent last.
        pub view: RefCell<Option<KeyboardView>>,
        /// The panel while the dialog is open on a key.
        pub panel: RefCell<Option<Panel>>,
        /// The rows are being set from the panel: what they tell is not the user's choice.
        pub updating: Cell<bool>,
        /// The actions offered, each with its radio button and its row.
        pub kinds: RefCell<Vec<(Kind, gtk::CheckButton, adw::ActionRow)>>,
        /// A check button per modifier, in the order of the panel's modifiers.
        pub modifiers: RefCell<Vec<gtk::CheckButton>>,
        /// The macro's steps as their rows say them, and the rows.
        pub steps: RefCell<Vec<String>>,
        pub step_rows: RefCell<Vec<adw::ActionRow>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for KeyEditDialog {
        const NAME: &'static str = "KanataGuiKeyEditDialog";
        type Type = super::KeyEditDialog;
        type ParentType = adw::Dialog;

        fn class_init(klass: &mut Self::Class) {
            <KeyboardBoard as gtk::prelude::StaticType>::static_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for KeyEditDialog {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for KeyEditDialog {}
    impl AdwDialogImpl for KeyEditDialog {}
}

glib::wrapper! {
    pub struct KeyEditDialog(ObjectSubclass<imp::KeyEditDialog>)
        @extends adw::Dialog, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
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

impl KeyEditDialog {
    /// The dialog open on the key with evdev `code` of `view`; none when the view cannot change that key.
    #[must_use]
    pub fn open(view: &KeyboardView, code: u16) -> Option<Self> {
        let panel = Panel::open(view, code)?;
        let dialog: Self = glib::Object::new();
        let imp = dialog.imp();
        imp.view.replace(Some(view.clone()));
        imp.panel.replace(Some(panel));
        imp.picker.show(view);
        dialog.show();
        Some(dialog)
    }

    /// A new view from the session: the panel follows it, or the dialog closes when its key or its layer is no longer
    /// shown.
    pub fn follow(&self, view: &KeyboardView) {
        let imp = self.imp();
        let open = imp
            .panel
            .borrow_mut()
            .as_mut()
            .is_some_and(|panel| panel.follow(view));
        imp.view.replace(Some(view.clone()));
        imp.picker.show(view);
        if open {
            self.show();
        } else {
            imp.panel.replace(None);
            self.close();
        }
    }

    /// The words that do not change, the choices that do not change, and what each control does.
    fn set_up(&self) {
        self.set_up_words();
        self.set_up_lists();
        self.set_up_controls();
        self.set_up_press_it();
    }

    /// The words of the dialog's fixed parts.
    fn set_up_words(&self) {
        let imp = self.imp();
        self.set_title(&text::plain(&Message::KeyEditTitle));
        imp.cancel.set_label(&text::show(&Message::Cancel));
        imp.apply.set_label(&text::show(&Message::KeyEditApply));
        let titles: [(&adw::PreferencesRow, Message); 17] = [
            (imp.key_row.upcast_ref(), Message::LabelKey),
            (imp.kanata_name_row.upcast_ref(), Message::LabelKanataName),
            (imp.layer_row.upcast_ref(), Message::LabelLayer),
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
        imp.kinds_group
            .set_title(&text::markup(&Message::LabelAction));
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
        imp.pick_note
            .set_label(&text::plain(&Message::PickOutputKey));
        imp.press_note
            .set_label(&text::plain(&Message::PressItNote));
        imp.press_it.set_label(&text::show(&Message::PressIt));
    }

    /// The choices that are the same for every key, and a check button per modifier.
    fn set_up_lists(&self) {
        let imp = self.imp();
        imp.picker.set_plain(true);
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
            let dialog = self.downgrade();
            check.connect_toggled(move |_| {
                if let Some(dialog) = dialog.upgrade() {
                    dialog.change(|panel| {
                        if let Some(modifier) = MODIFIERS.get(at) {
                            panel.toggle(*modifier);
                        }
                    });
                }
            });
            imp.modifiers_group.add(&row);
            checks.push(check);
        }
        imp.modifiers.replace(checks);
    }

    /// What each fixed control does to the panel.
    fn set_up_controls(&self) {
        let imp = self.imp();
        let dialog = self.downgrade();
        imp.cancel.connect_clicked(move |_| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.close();
            }
        });
        let dialog = self.downgrade();
        imp.apply.connect_clicked(move |_| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.accept();
            }
        });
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
        let dialog = self.downgrade();
        imp.caps_toggle.connect_active_notify(move |row| {
            let on = row.is_active();
            if let Some(dialog) = dialog.upgrade() {
                dialog.change(|panel| panel.set_caps_toggle(on));
            }
        });
        self.on_value(&imp.mouse_interval, Panel::set_mouse_interval);
        self.on_value(&imp.mouse_distance, Panel::set_mouse_distance);
        self.on_value(&imp.delay, |panel, ms| {
            panel.set_delay(ms.unwrap_or(u16::MAX));
        });
        let dialog = self.downgrade();
        imp.unicode_text.connect_changed(move |entry| {
            let typed = entry.text();
            if let Some(dialog) = dialog.upgrade() {
                dialog.change(|panel| {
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
        let dialog = self.downgrade();
        imp.preset_timings.connect_activated(move |_| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.change(|panel| {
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
        let dialog = self.downgrade();
        imp.picker.connect_activated(move |code| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.change(|panel| {
                    panel.pick(code);
                });
            }
        });
    }

    /// "Press it": the toggle waits for the next key pressed in the dialog, which becomes the output key; Esc stops
    /// waiting, and so does the focus leaving the toggle.
    fn set_up_press_it(&self) {
        let imp = self.imp();
        imp.press_it.connect_toggled(|press_it| {
            press_it.set_label(&text::show(&if press_it.is_active() {
                Message::PressItWaiting
            } else {
                Message::PressIt
            }));
        });
        imp.press_it.connect_has_focus_notify(|press_it| {
            if !press_it.has_focus() {
                press_it.set_active(false);
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let dialog = self.downgrade();
        keys.connect_key_pressed(move |_, key, code, _| {
            dialog
                .upgrade()
                .map_or(glib::Propagation::Proceed, |dialog| {
                    dialog.pressed(key, code)
                })
        });
        self.add_controller(keys);
    }

    /// The key pressed while "Press it" waits: the output key, by its XKB keycode; Esc only stops the wait.
    fn pressed(&self, key: gdk::Key, code: u32) -> glib::Propagation {
        let press_it = &self.imp().press_it;
        if !press_it.is_active() {
            return glib::Propagation::Proceed;
        }
        press_it.set_active(false);
        if key != gdk::Key::Escape {
            self.change(|panel| {
                panel.press(code);
            });
        }
        glib::Propagation::Stop
    }

    /// The combo row `row` chooses with `choose` the choice at its selected row.
    fn on_choice(&self, row: &adw::ComboRow, choose: fn(&mut Panel, usize)) {
        let dialog = self.downgrade();
        row.connect_selected_notify(move |row| {
            let (Some(dialog), Ok(at)) = (dialog.upgrade(), usize::try_from(row.selected())) else {
                return;
            };
            dialog.change(|panel| choose(panel, at));
        });
    }

    /// The spin row `row` sets its value with `set`.
    fn on_value(&self, row: &adw::SpinRow, set: fn(&mut Panel, Option<u16>)) {
        let dialog = self.downgrade();
        row.connect_value_notify(move |row| {
            let value = whole(row.value());
            if let Some(dialog) = dialog.upgrade() {
                dialog.change(|panel| set(panel, value));
            }
        });
    }

    /// The button `button` changes the panel with `press`.
    fn on_press(&self, button: &gtk::Button, press: fn(&mut Panel)) {
        let dialog = self.downgrade();
        button.connect_clicked(move |_| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.change(press);
            }
        });
    }

    /// Changes the open panel with `change`, as the user's choice, then shows it.
    fn change(&self, change: impl FnOnce(&mut Panel)) {
        let imp = self.imp();
        if imp.updating.get() {
            return;
        }
        if let Some(panel) = imp.panel.borrow_mut().as_mut() {
            change(panel);
        }
        self.show();
    }

    /// Sets the key's action on the shown layer, and closes the dialog.
    fn accept(&self) {
        let panel = self.imp().panel.take();
        if let Some((code, action)) =
            panel.and_then(|panel| panel.action().map(|a| (panel.code, a)))
        {
            hub::with(|session| session.set_key(code, action));
        }
        self.close();
    }

    /// Shows the panel in the rows; what they tell while they are set is not the user's choice.
    fn show(&self) {
        let imp = self.imp();
        let Some(panel) = imp.panel.borrow().clone() else {
            return;
        };
        let view = imp.view.borrow().clone();
        imp.updating.set(true);
        imp.key_row.set_subtitle(&text::plain(&panel.label));
        imp.kanata_name_row.set_subtitle(&panel.kanata_name);
        imp.layer_row.set_subtitle(&panel.layer);
        imp.reset_note.set_label(&text::plain(&panel.editor.reset));
        imp.reset_note.set_visible(panel.choice.kind == Kind::Reset);
        self.show_kinds(&panel);
        self.show_tap_hold(&panel);
        self.show_unicode_and_mouse(&panel);
        self.show_macro(&panel, view.as_ref());
        self.show_output(&panel, view.as_ref());
        imp.apply.set_sensitive(panel.action().is_some());
        imp.updating.set(false);
    }

    /// The actions offered, a radio row each, the chosen one checked.
    fn show_kinds(&self, panel: &Panel) {
        let imp = self.imp();
        let same = imp.kinds.borrow().iter().map(|(kind, _, _)| *kind).eq(panel
            .editor
            .kinds
            .iter()
            .copied());
        if !same {
            for (_, _, row) in imp.kinds.take() {
                imp.kinds_group.remove(&row);
            }
            let mut kinds = Vec::new();
            let mut first: Option<gtk::CheckButton> = None;
            for kind in panel.editor.kinds.iter().copied() {
                let check = gtk::CheckButton::builder()
                    .valign(gtk::Align::Center)
                    .build();
                check.set_widget_name(&format!("keyKind{}", key(kind)));
                if let Some(first) = &first {
                    check.set_group(Some(first));
                } else {
                    first = Some(check.clone());
                }
                let row = adw::ActionRow::builder()
                    .title(text::plain(&kind.message()))
                    .use_markup(false)
                    .activatable_widget(&check)
                    .build();
                row.add_prefix(&check);
                let dialog = self.downgrade();
                check.connect_toggled(move |check| {
                    if check.is_active()
                        && let Some(dialog) = dialog.upgrade()
                    {
                        dialog.change(|panel| panel.set_kind(kind));
                    }
                });
                imp.kinds_group.add(&row);
                kinds.push((kind, check, row));
            }
            imp.kinds.replace(kinds);
        }
        for (kind, check, _) in imp.kinds.borrow().iter() {
            let chosen = *kind == panel.choice.kind;
            if check.is_active() != chosen {
                check.set_active(chosen);
            }
        }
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
    fn show_macro(&self, panel: &Panel, view: Option<&KeyboardView>) {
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
        let steps: Vec<String> = view.map_or_else(Vec::new, |view| words(&panel.steps(view)));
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
            let dialog = self.downgrade();
            row.connect_activated(move |_| {
                if let Some(dialog) = dialog.upgrade() {
                    dialog.change(|panel| {
                        panel.select_step(at);
                    });
                }
            });
            for (name, icon, tip, sensitive, act) in step_buttons(at, last) {
                let button = gtk::Button::builder()
                    .icon_name(icon)
                    .valign(gtk::Align::Center)
                    .sensitive(sensitive)
                    .css_classes(["flat"])
                    .build();
                button.set_widget_name(&format!("{name}{at}"));
                widgets::name(&button, &text::plain(&tip));
                let dialog = self.downgrade();
                button.connect_clicked(move |_| {
                    if let Some(dialog) = dialog.upgrade() {
                        dialog.change(|panel| act(panel, at));
                    }
                });
                row.add_suffix(&button);
            }
            imp.steps_group.add(&row);
            rows.push(row);
        }
        imp.step_rows.replace(rows);
        imp.steps.replace(steps.to_vec());
    }

    /// The output key (the tap key of a tap-hold) with "Press it", the modifiers held, and the keyboard it is picked on.
    fn show_output(&self, panel: &Panel, view: Option<&KeyboardView>) {
        let imp = self.imp();
        let kind = panel.choice.kind;
        let wants_key = kind.wants_key();
        let label = text::plain(&if kind == Kind::TapHold {
            Message::LabelTapKey
        } else {
            Message::LabelOutputKey
        });
        imp.output_group.set_visible(wants_key);
        imp.output_row.set_title(&label);
        let output = view
            .and_then(|view| panel.output(view))
            .unwrap_or(Message::NoOutputKey);
        imp.output_row.set_subtitle(&text::plain(&output));
        if !wants_key {
            imp.press_it.set_active(false);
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
        imp.pick_note.set_visible(wants_key);
        imp.press_note.set_visible(wants_key);
        imp.picker.set_visible(wants_key);
        widgets::label(&*imp.picker, &label);
    }
}
