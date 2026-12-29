//! The keyboard view (#17) as keycaps: each key of the view the session sent where its rectangles put it, scaled to the
//! width between a smallest and a comfortable key size. A keycap is a button, named for a screen reader with its label and,
//! when remapped, its action; a remapped key shows its action under a bold label and takes the accent's tint and edge, so
//! it differs by more than colour; a key the shown layer leaves transparent is faded. The arrow keys move between keys as
//! the view says. The key the key edit panel is open on has a thicker edge.

use std::rc::Rc;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gdk, glib, pango};
use kanata_gui_core::layout::Rect;
use kanata_gui_session::{KeyView, KeyboardView, Neighbours};

use crate::{text, widgets};

/// The smallest size of one key unit, in pixels: a wider keyboard scrolls.
const MIN_UNIT: f64 = 32.0;
/// The letters per key unit above which a label is drawn smaller (`ui/style.css`), and smaller again, so `Home` and
/// `Num Lock` are read whole on the smallest key.
const CROWDED: f64 = 3.2;
const PACKED: f64 = 5.5;
/// The largest size of one key unit, in pixels: a comfortable key.
const MAX_UNIT: f64 = 54.0;
/// The space on each side of a cap, in pixels.
const GAP: i32 = 2;

/// One key on the board: its button, the second part of an L-shaped key, and where they go.
pub struct Cap {
    button: gtk::Button,
    label: gtk::Label,
    action: gtk::Label,
    /// The other part of an L-shaped key: a click on it is a click on the key.
    part: Option<gtk::Widget>,
    rect: Rect,
    extra: Option<Rect>,
    code: u16,
    neighbours: Neighbours,
}

mod imp {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use adw::prelude::*;
    use adw::subclass::prelude::*;
    use gtk::glib;

    use super::Cap;

    /// What a press on a key does, given its code.
    pub type Activated = Rc<dyn Fn(u16)>;

    #[derive(Default)]
    pub struct KeyboardBoard {
        pub caps: RefCell<Vec<Cap>>,
        /// The keyboard's width and height in key units.
        pub size: Cell<(f32, f32)>,
        /// The key the key edit panel is open on.
        pub edited: Cell<Option<u16>>,
        /// What a click, Enter or Space on a key does, with the key's evdev code.
        pub activated: RefCell<Option<Activated>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for KeyboardBoard {
        const NAME: &'static str = "KanataGuiKeyboardBoard";
        type Type = super::KeyboardBoard;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_css_name("keyboard");
            klass.set_accessible_role(gtk::AccessibleRole::List);
        }
    }

    impl ObjectImpl for KeyboardBoard {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }

        fn dispose(&self) {
            self.caps.borrow_mut().clear();
            let obj = self.obj();
            while let Some(child) = obj.first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for KeyboardBoard {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let (width, height) = self.size.get();
            let (width, height) = (f64::from(width), f64::from(height));
            if orientation == gtk::Orientation::Horizontal {
                return (
                    super::px(width * super::MIN_UNIT),
                    super::px(width * super::MAX_UNIT),
                    -1,
                    -1,
                );
            }
            if for_size < 0 || width <= 0.0 {
                return (
                    super::px(height * super::MIN_UNIT),
                    super::px(height * super::MAX_UNIT),
                    -1,
                    -1,
                );
            }
            let tall = super::px(height * super::unit(f64::from(for_size), width));
            (tall, tall, -1, -1)
        }

        fn size_allocate(&self, width: i32, _height: i32, _baseline: i32) {
            let (keys, _) = self.size.get();
            let keys = f64::from(keys);
            if keys <= 0.0 {
                return;
            }
            let unit = super::unit(f64::from(width), keys);
            // the keys in the middle of a board wider than they need
            let left = (f64::from(width) - unit * keys) / 2.0;
            for cap in self.caps.borrow().iter() {
                if let (Some(part), Some(extra)) = (&cap.part, cap.extra) {
                    super::place(part, extra, unit, left);
                }
                super::place(&cap.button, cap.rect, unit, left);
            }
        }
    }
}

glib::wrapper! {
    pub struct KeyboardBoard(ObjectSubclass<imp::KeyboardBoard>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// The size of one key unit on a board `width` pixels wide for a keyboard `keys` units wide.
fn unit(width: f64, keys: f64) -> f64 {
    if keys <= 0.0 {
        return MAX_UNIT;
    }
    (width / keys).clamp(MIN_UNIT, MAX_UNIT)
}

/// Pixels, rounded, from a length in pixels.
// why: a board's lengths are a few thousand pixels at most, well inside i32
#[expect(
    clippy::cast_possible_truncation,
    reason = "a board's lengths are a few thousand pixels at most, well inside i32"
)]
fn px(length: f64) -> i32 {
    length.round().clamp(0.0, f64::from(i32::MAX)) as i32
}

/// Gives `widget` the rectangle `rect` (in key units) of a board whose unit is `unit` pixels and whose keys start `left`
/// pixels in, less the gap on each side. Neighbours' edges are rounded the same way, so they line up.
fn place(widget: &impl IsA<gtk::Widget>, rect: Rect, unit: f64, left: f64) {
    let x = px(left + f64::from(rect.x) * unit);
    let y = px(f64::from(rect.y) * unit);
    let right = px(left + f64::from(rect.x + rect.w) * unit);
    let bottom = px(f64::from(rect.y + rect.h) * unit);
    // why: GTK asks that a widget be measured before it is given a size
    widget.measure(gtk::Orientation::Horizontal, -1);
    widget.measure(gtk::Orientation::Vertical, -1);
    widget.size_allocate(
        &gtk::Allocation::new(
            x + GAP,
            y + GAP,
            (right - x - 2 * GAP).max(1),
            (bottom - y - 2 * GAP).max(1),
        ),
        -1,
    );
}

/// Adds or removes the style class `class` on `widget`.
fn mark(widget: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    if on {
        widget.add_css_class(class);
    } else {
        widget.remove_css_class(class);
    }
}

impl KeyboardBoard {
    /// Marks the key with evdev `code` as the one being changed, or none.
    pub fn set_edited(&self, code: Option<u16>) {
        self.imp().edited.set(code);
        for cap in self.imp().caps.borrow().iter() {
            show_edited(cap, code);
        }
    }

    /// The arrow keys move between keys as the view says.
    fn set_up(&self) {
        let keys = gtk::EventControllerKey::new();
        let board = self.downgrade();
        keys.connect_key_pressed(move |_, key, _, _| {
            board
                .upgrade()
                .map_or(glib::Propagation::Proceed, |board| board.arrow(key))
        });
        self.add_controller(keys);
    }

    /// Calls `activated` with the key's evdev code when a key is clicked, or Enter or Space is pressed on it.
    pub fn connect_activated(&self, activated: impl Fn(u16) + 'static) {
        self.imp().activated.replace(Some(Rc::new(activated)));
    }

    /// Moves the focus from the focused key to its neighbour the arrow `key` points at.
    fn arrow(&self, key: gdk::Key) -> glib::Propagation {
        let caps = self.imp().caps.borrow();
        let Some(focused) = caps.iter().find(|cap| cap.button.has_focus()) else {
            return glib::Propagation::Proceed;
        };
        let neighbours = focused.neighbours;
        let to = match key {
            gdk::Key::Left | gdk::Key::KP_Left => neighbours.left,
            gdk::Key::Right | gdk::Key::KP_Right => neighbours.right,
            gdk::Key::Up | gdk::Key::KP_Up => neighbours.up,
            gdk::Key::Down | gdk::Key::KP_Down => neighbours.down,
            _ => return glib::Propagation::Proceed,
        };
        if let Some(cap) = to.and_then(|to| caps.get(to)) {
            cap.button.grab_focus();
        }
        glib::Propagation::Stop
    }

    /// Gives the focus to the key with evdev `code`, as it was before the panel opened on it.
    pub fn focus_code(&self, code: u16) {
        if let Some(cap) = self.imp().caps.borrow().iter().find(|cap| cap.code == code) {
            cap.button.grab_focus();
        }
    }

    /// Shows the keys of `view`. The same keys as before (a new layer, new labels) keep their buttons, and with them the
    /// focus; other keys are new buttons.
    pub fn show(&self, view: &KeyboardView) {
        let imp = self.imp();
        imp.size.set((view.width, view.height));
        let same = {
            let caps = imp.caps.borrow();
            caps.len() == view.keys.len()
                && caps.iter().zip(&view.keys).all(|(cap, key)| {
                    cap.code == key.code && cap.part.is_some() == key.extra.is_some()
                })
        };
        if !same {
            imp.caps.borrow_mut().clear();
            while let Some(child) = self.first_child() {
                child.unparent();
            }
            let caps = view.keys.iter().map(|key| self.cap(key)).collect();
            imp.caps.replace(caps);
        }
        let edited = imp.edited.get();
        for (cap, key) in imp.caps.borrow_mut().iter_mut().zip(&view.keys) {
            show_key(cap, key);
            show_edited(cap, edited);
        }
        self.queue_resize();
    }

    /// A new keycap for `key`, on the board: its button and, for an L-shaped key, its other part under it.
    fn cap(&self, key: &KeyView) -> Cap {
        let code = key.code;
        let part = key.extra.map(|_| {
            let part = gtk::Box::builder()
                .css_classes(["keycap", "keycap-part"])
                .build();
            let click = gtk::GestureClick::new();
            let board = self.downgrade();
            click.connect_released(move |_, _, _, _| {
                if let Some(board) = board.upgrade() {
                    board.focus_code(code);
                    board.activate_key(code);
                }
            });
            part.add_controller(click);
            part.set_parent(self);
            part.upcast::<gtk::Widget>()
        });
        let label = gtk::Label::builder()
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["keycap-label"])
            .build();
        let action = gtk::Label::builder()
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["caption"])
            .visible(false)
            .build();
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .valign(gtk::Align::Center)
            .build();
        content.append(&label);
        content.append(&action);
        let button = gtk::Button::builder()
            .child(&content)
            .css_classes(["keycap"])
            .overflow(gtk::Overflow::Hidden)
            .build();
        button.set_widget_name("keycap");
        let board = self.downgrade();
        button.connect_clicked(move |_| {
            if let Some(board) = board.upgrade() {
                board.activate_key(code);
            }
        });
        // the button over its other part, so the overlap reads as one cap
        button.set_parent(self);
        Cap {
            button,
            label,
            action,
            part,
            rect: key.rect,
            extra: key.extra,
            code,
            neighbours: key.neighbours,
        }
    }

    /// Tells the board's user that the key with evdev `code` was activated.
    fn activate_key(&self, code: u16) {
        let activated = self.imp().activated.borrow().clone();
        if let Some(activated) = activated {
            activated(code);
        }
    }
}

/// Marks `cap` where it is the key being changed.
fn show_edited(cap: &Cap, edited: Option<u16>) {
    let on = edited == Some(cap.code);
    mark(&cap.button, "edited", on);
    if let Some(part) = &cap.part {
        mark(part, "edited", on);
    }
}

/// Shows `key` on `cap`: its words, its look and where it goes.
fn show_key(cap: &mut Cap, key: &KeyView) {
    let marked = key.remapped;
    let faded = key.transparent;
    let words = text::plain(&key.label);
    let crowd = f64::from(u16::try_from(words.chars().count()).unwrap_or(u16::MAX))
        / f64::from(key.rect.w).max(1.0);
    mark(&cap.button, "crowded", crowd > CROWDED);
    mark(&cap.button, "packed", crowd > PACKED);
    cap.label.set_label(&words);
    cap.action
        .set_label(&key.action.as_ref().map_or_else(String::new, text::plain));
    cap.action.set_visible(marked && key.action.is_some());
    mark(&cap.button, "remapped", marked);
    mark(&cap.button, "transparent", faded);
    if let Some(part) = &cap.part {
        mark(part, "remapped", marked);
        mark(part, "transparent", faded);
    }
    widgets::label(&cap.button, &text::plain(&key.name));
    cap.rect = key.rect;
    cap.extra = key.extra;
    cap.neighbours = key.neighbours;
}
