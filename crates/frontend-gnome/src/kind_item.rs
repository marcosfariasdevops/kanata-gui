//! The items of the key edit panel's list of actions (#278): an action's name, what it does and the section it is in, and the
//! rows and the headings that show them.

use adw::prelude::*;
use gtk::{gio, glib};
use kanata_gui_core::key_edit::{Editor, Kind};

use crate::text;

mod imp {
    use std::cell::{Cell, RefCell};

    use glib::Properties;
    use gtk::glib;
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;

    #[derive(Default, Properties)]
    #[properties(wrapper_type = super::KindItem)]
    pub struct KindItem {
        /// The action's name.
        #[property(get, construct_only)]
        pub name: RefCell<String>,
        /// What it does.
        #[property(get, construct_only)]
        pub explanation: RefCell<String>,
        /// The name of the section it is in; empty in none.
        #[property(get, construct_only)]
        pub section: RefCell<String>,
        /// The section's place among the sections.
        #[property(get, construct_only)]
        pub place: Cell<u32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for KindItem {
        const NAME: &'static str = "KanataGuiKindItem";
        type Type = super::KindItem;
    }

    #[glib::derived_properties]
    impl ObjectImpl for KindItem {}
}

glib::wrapper! {
    pub struct KindItem(ObjectSubclass<imp::KindItem>);
}

impl KindItem {
    /// The item of `kind`, as `editor` explains it.
    fn new(editor: &Editor, kind: Kind, place: u32) -> Self {
        glib::Object::builder()
            .property("name", text::plain(&kind.message()))
            .property("explanation", explained(editor, kind))
            .property("section", section(kind))
            .property("place", place)
            .build()
    }
}

/// What `kind` does; empty where its name says it all.
fn explained(editor: &Editor, kind: Kind) -> String {
    editor
        .explanation(kind)
        .as_ref()
        .map_or_else(String::new, text::plain)
}

/// The name of the section `kind` is in; empty in none.
fn section(kind: Kind) -> String {
    kind.section()
        .map_or_else(String::new, |section| text::plain(&section.message()))
}

/// The actions `editor` offers, in its order, in their sections.
pub fn model(editor: &Editor) -> gtk::SortListModel {
    let items = gio::ListStore::new::<KindItem>();
    let mut place = 0;
    let mut before = None;
    for kind in &editor.kinds {
        if before.is_some_and(|before| before != kind.section()) {
            place += 1;
        }
        before = Some(kind.section());
        items.append(&KindItem::new(editor, *kind, place));
    }
    let places = gtk::NumericSorter::new(Some(KindItem::this_expression("place")));
    gtk::SortListModel::builder()
        .model(&items)
        .section_sorter(&places)
        .build()
}

/// The rows of the list `combo` opens: the action's name over what it does, and a check on the chosen one.
pub fn rows(combo: &adw::ComboRow) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(glib::clone!(
        #[weak]
        combo,
        move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let name = gtk::Label::builder().xalign(0.0).build();
            let explanation = gtk::Label::builder()
                .xalign(0.0)
                .css_classes(["caption", "dim-label"])
                .build();
            let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
            words.set_hexpand(true);
            words.append(&name);
            words.append(&explanation);
            let check = gtk::Image::from_icon_name("object-select-symbolic");
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            row.append(&words);
            row.append(&check);
            item.set_child(Some(&row));

            let shown = item.property_expression("item");
            shown
                .chain_property::<KindItem>("name")
                .bind(&name, "label", gtk::Widget::NONE);
            let explained = shown.chain_property::<KindItem>("explanation");
            explained.bind(&explanation, "label", gtk::Widget::NONE);
            explained
                .chain_closure::<bool>(glib::closure!(
                    |_: Option<glib::Object>, words: Option<&str>| {
                        words.is_some_and(|words| !words.is_empty())
                    }
                ))
                .bind(&explanation, "visible", gtk::Widget::NONE);
            // the check keeps its room in every row, so the rows' words line up
            gtk::ClosureExpression::new::<f64>(
                [
                    shown.upcast(),
                    combo.property_expression("selected-item").upcast(),
                ],
                glib::closure!(|_: Option<glib::Object>,
                                item: Option<glib::Object>,
                                chosen: Option<glib::Object>| {
                    if item.is_some() && item == chosen {
                        1.0
                    } else {
                        0.0
                    }
                }),
            )
            .bind(&check, "opacity", gtk::Widget::NONE);
        }
    ));
    factory
}

/// The headings of the list: the section's name; nothing over the actions of none.
pub fn headings() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, header| {
        let Some(header) = header.downcast_ref::<gtk::ListHeader>() else {
            return;
        };
        let name = gtk::Label::builder().xalign(0.0).build();
        header
            .property_expression("item")
            .chain_property::<KindItem>("section")
            .bind(&name, "label", gtk::Widget::NONE);
        header.set_child(Some(&name));
    });
    factory
}
