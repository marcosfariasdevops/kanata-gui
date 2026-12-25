//! The keys an output key is picked from in the key edit panel (#278): a search over all of them, a key to press, and the
//! keys of a category. What they are is core's [`Panel`]; this shows them and hands the user's choices to the panel.

use std::rc::Rc;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gdk, glib};
use kanata_gui_core::key_edit::Panel;
use kanata_gui_core::key_picker::{Category, Found};
use kanata_gui_core::text::Message;

use crate::{text, widgets};

mod imp {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use adw::subclass::prelude::*;
    use gtk::glib;
    use kanata_gui_core::key_edit::Panel;
    use kanata_gui_core::key_picker::Found;

    /// Makes a change of the user's to the panel.
    pub type Changed = Rc<dyn Fn(&dyn Fn(&mut Panel))>;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/key_picker.ui")]
    pub struct KeyPicker {
        #[template_child]
        pub search: TemplateChild<gtk::SearchEntry>,
        #[template_child]
        pub press_it: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub press_note: TemplateChild<gtk::Label>,
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub categories: TemplateChild<adw::ToggleGroup>,
        #[template_child]
        pub keys_scroll: TemplateChild<gtk::ScrolledWindow>,
        #[template_child]
        pub keys: TemplateChild<adw::WrapBox>,
        #[template_child]
        pub found_scroll: TemplateChild<gtk::ScrolledWindow>,
        #[template_child]
        pub found: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub no_key: TemplateChild<gtk::Label>,
        /// The keys shown, and the button of each key or the mark of each row that says it is the output key.
        pub shown: RefCell<Vec<Found>>,
        pub buttons: RefCell<Vec<gtk::Button>>,
        pub marks: RefCell<Vec<gtk::Image>>,
        /// The keys shown are what a search finds.
        pub searching: Cell<bool>,
        /// The widgets are being set from the panel: what they tell is not the user's choice.
        pub updating: Cell<bool>,
        pub changed: RefCell<Option<Changed>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for KeyPicker {
        const NAME: &'static str = "KanataGuiKeyPicker";
        type Type = super::KeyPicker;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for KeyPicker {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for KeyPicker {}
    impl BinImpl for KeyPicker {}
}

glib::wrapper! {
    pub struct KeyPicker(ObjectSubclass<imp::KeyPicker>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// The icon of a key a search found, by its evdev code: what it does where the desktop has an icon for it, else a keyboard.
const fn icon(code: u16) -> &'static str {
    match code {
        113 => "audio-volume-muted-symbolic",
        114 => "audio-volume-low-symbolic",
        115 => "audio-volume-high-symbolic",
        163 => "media-skip-forward-symbolic",
        164 => "media-playback-start-symbolic",
        165 => "media-skip-backward-symbolic",
        161 => "media-eject-symbolic",
        224 | 225 => "display-brightness-symbolic",
        116 => "system-shutdown-symbolic",
        140 => "accessories-calculator-symbolic",
        155 => "mail-unread-symbolic",
        158 => "go-previous-symbolic",
        159 => "go-next-symbolic",
        172 => "go-home-symbolic",
        _ => "input-keyboard-symbolic",
    }
}

impl KeyPicker {
    /// Calls `changed` with each change the user makes, to be made to the panel.
    pub fn connect_changed(&self, changed: impl Fn(&dyn Fn(&mut Panel)) + 'static) {
        self.imp().changed.replace(Some(Rc::new(changed)));
    }

    /// Hands `change` to the panel, unless the widgets are only being set.
    fn change(&self, change: &dyn Fn(&mut Panel)) {
        let imp = self.imp();
        if imp.updating.get() {
            return;
        }
        let changed = imp.changed.borrow().clone();
        if let Some(changed) = changed {
            changed(change);
        }
    }

    /// The words, the categories and what each fixed control does.
    fn set_up(&self) {
        let imp = self.imp();
        let search = text::plain(&Message::SearchKeys);
        imp.search.set_placeholder_text(Some(&search));
        widgets::label(&*imp.search, &search);
        widgets::label(&*imp.found, &search);
        widgets::label(&*imp.categories, &text::plain(&Message::LabelKeyCategories));
        imp.no_key.set_label(&text::plain(&Message::NoKeyFound));
        imp.press_it.set_label(&text::show(&Message::PressIt));
        imp.press_note
            .set_label(&text::plain(&Message::PressItNote));
        for category in Category::ALL {
            imp.categories.add(
                adw::Toggle::builder()
                    .label(text::plain(&category.message()))
                    .build(),
            );
        }
        let picker = self.downgrade();
        imp.categories.connect_active_notify(move |group| {
            let category = usize::try_from(group.active())
                .ok()
                .and_then(|at| Category::ALL.get(at));
            if let (Some(picker), Some(category)) = (picker.upgrade(), category) {
                picker.change(&|panel| panel.set_category(*category));
            }
        });
        // why: changed and not search-changed, which comes a moment later, when a view may already have shown the old text again
        let picker = self.downgrade();
        imp.search.connect_changed(move |entry| {
            let typed = entry.text();
            if let Some(picker) = picker.upgrade() {
                picker.change(&|panel| panel.set_search(&typed));
            }
        });
        let picker = self.downgrade();
        imp.found.connect_row_activated(move |_, row| {
            let (Some(picker), Ok(at)) = (picker.upgrade(), usize::try_from(row.index())) else {
                return;
            };
            picker.pick(at);
        });
        self.set_up_press_it();
    }

    /// "Press it": the toggle waits for the next key pressed, which becomes the output key; Esc stops waiting, and so does the
    /// focus leaving the toggle.
    fn set_up_press_it(&self) {
        let imp = self.imp();
        let note = imp.press_note.get();
        imp.press_it.connect_toggled(move |press_it| {
            note.set_visible(press_it.is_active());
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
        let picker = self.downgrade();
        keys.connect_key_pressed(move |_, key, code, _| {
            picker
                .upgrade()
                .map_or(glib::Propagation::Proceed, |picker| {
                    picker.pressed(key, code)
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
            self.change(&|panel| {
                panel.press(code);
            });
        }
        glib::Propagation::Stop
    }

    /// Picks the key at `at` of those shown.
    fn pick(&self, at: usize) {
        let code = self
            .imp()
            .shown
            .borrow()
            .get(at)
            .map(|found| found.key.code);
        if let Some(code) = code {
            self.change(&|panel| {
                panel.pick(code);
            });
        }
    }

    /// Whether the keys ask for the height they need, for a panel that shares its height with the fields.
    pub fn ask_height(&self, ask: bool) {
        let imp = self.imp();
        imp.keys_scroll.set_propagate_natural_height(ask);
        imp.found_scroll.set_propagate_natural_height(ask);
    }

    /// Stops waiting for a key.
    pub fn stop_waiting(&self) {
        self.imp().press_it.set_active(false);
    }

    /// Shows the keys the panel offers, and the output key among them.
    pub fn show(&self, panel: &Panel) {
        let imp = self.imp();
        imp.updating.set(true);
        if imp.search.text().as_str() != panel.search {
            imp.search.set_text(&panel.search);
        }
        let category = Category::ALL
            .iter()
            .position(|category| *category == panel.category)
            .and_then(|at| u32::try_from(at).ok());
        if let Some(category) = category
            && imp.categories.active() != category
        {
            imp.categories.set_active(category);
        }
        let searching = panel.searches();
        let choices = panel.choices();
        if *imp.shown.borrow() != choices || imp.searching.get() != searching {
            imp.searching.set(searching);
            if searching {
                self.show_found(&choices);
            } else {
                self.show_keys(&choices);
            }
            imp.shown.replace(choices);
        }
        imp.stack.set_visible_child_name(if !searching {
            "keys"
        } else if imp.shown.borrow().is_empty() {
            "none"
        } else {
            "found"
        });
        for (at, found) in imp.shown.borrow().iter().enumerate() {
            let chosen = panel.choice.key == Some(found.key.code);
            if let Some(button) = imp.buttons.borrow().get(at) {
                if chosen {
                    button.add_css_class("suggested-action");
                } else {
                    button.remove_css_class("suggested-action");
                }
                button.update_state(&[gtk::accessible::State::Pressed(if chosen {
                    gtk::AccessibleTristate::True
                } else {
                    gtk::AccessibleTristate::False
                })]);
            }
            if let Some(mark) = imp.marks.borrow().get(at) {
                mark.set_visible(chosen);
            }
        }
        imp.updating.set(false);
    }

    /// Takes the keys shown away.
    fn clear(&self) {
        let imp = self.imp();
        for button in imp.buttons.take() {
            imp.keys.remove(&button);
        }
        imp.found.remove_all();
        imp.marks.take();
    }

    /// A button for each key of the category.
    fn show_keys(&self, keys: &[Found]) {
        let imp = self.imp();
        self.clear();
        let mut buttons = Vec::new();
        for (at, found) in keys.iter().enumerate() {
            let name = text::plain(&found.key.name);
            let button = gtk::Button::builder().label(&name).build();
            button.set_widget_name(&format!("keyChoice{at}"));
            widgets::label(&button, &name);
            let picker = self.downgrade();
            button.connect_clicked(move |_| {
                if let Some(picker) = picker.upgrade() {
                    picker.pick(at);
                }
            });
            imp.keys.append(&button);
            buttons.push(button);
        }
        imp.buttons.replace(buttons);
    }

    /// A row for each key the search finds, the one that is the output key marked.
    fn show_found(&self, keys: &[Found]) {
        let imp = self.imp();
        self.clear();
        let mut marks = Vec::new();
        for (at, found) in keys.iter().enumerate() {
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(text::plain(&found.key.name))
                .subtitle(text::plain(&found.note))
                .activatable(true)
                .build();
            row.set_widget_name(&format!("keyFound{at}"));
            row.add_prefix(&gtk::Image::from_icon_name(icon(found.key.code)));
            let mark = gtk::Image::from_icon_name("object-select-symbolic");
            row.add_suffix(&mark);
            imp.found.append(&row);
            marks.push(mark);
        }
        imp.marks.replace(marks);
    }
}
