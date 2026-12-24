//! The import of a keyboard geometry (#46): the file the user chose goes to the session, which reads it into a draft; the
//! dialog then shows one row per key to pick its code from a list, and sends the codes back to be saved under a name. What
//! a file may hold, what a refusal says and where the layout is kept are the session's and core's (ADR 0033, ADR 0008).

use std::path::PathBuf;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib;
use kanata_gui_core::keys;
use kanata_gui_core::text::Message;
use kanata_gui_session::{Event, GeometryDraft};

use crate::{choose, hub, text};

mod imp {
    use std::cell::{Cell, RefCell};
    use std::path::PathBuf;

    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/geometry_import_dialog.ui")]
    pub struct GeometryImportDialog {
        #[template_child]
        pub cancel: TemplateChild<gtk::Button>,
        #[template_child]
        pub save: TemplateChild<gtk::Button>,
        #[template_child]
        pub refusal: TemplateChild<adw::Banner>,
        #[template_child]
        pub steps: TemplateChild<gtk::Stack>,
        #[template_child]
        pub file_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub choose_file: TemplateChild<gtk::Button>,
        #[template_child]
        pub choices_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub layout_choice: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub choices: TemplateChild<gtk::StringList>,
        #[template_child]
        pub keys_intro: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub name_field: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub keys_group: TemplateChild<adw::PreferencesGroup>,
        /// The file read last, for the choice of a layout.
        pub file: RefCell<Option<PathBuf>>,
        /// The codes the key rows offer, after "none": every key kanata names.
        pub codes: RefCell<Vec<u16>>,
        /// What each key row lists: "none", then the kanata name of each of `codes`.
        pub names: RefCell<Option<gtk::StringList>>,
        /// A row per key of the draft, in the file's order.
        pub key_rows: RefCell<Vec<adw::ComboRow>>,
        /// The choice of layouts is set from the session, not by the user: its change is no choice.
        pub quiet: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for GeometryImportDialog {
        const NAME: &'static str = "KanataGuiGeometryImportDialog";
        type Type = super::GeometryImportDialog;
        type ParentType = adw::Dialog;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for GeometryImportDialog {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for GeometryImportDialog {}
    impl AdwDialogImpl for GeometryImportDialog {}
}

glib::wrapper! {
    pub struct GeometryImportDialog(ObjectSubclass<imp::GeometryImportDialog>)
        @extends adw::Dialog, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for GeometryImportDialog {
    fn default() -> Self {
        Self::new()
    }
}

impl GeometryImportDialog {
    /// The dialog at its first step, which hears the session's events while it is open.
    #[must_use]
    pub fn new() -> Self {
        glib::Object::new()
    }

    /// The words and the commands of the dialog's widgets.
    fn set_up(&self) {
        let imp = self.imp();
        self.set_title(&text::plain(&Message::ImportKeyboardTitle));
        imp.cancel.set_label(&text::show(&Message::Cancel));
        imp.save.set_label(&text::show(&Message::SaveKeyboard));
        imp.choose_file
            .set_label(&text::show(&Message::ChooseKeyboardFile));
        imp.file_group.set_description(Some(
            glib::markup_escape_text(&text::plain(&Message::KeyboardChooseIntro)).as_str(),
        ));
        imp.layout_choice
            .set_title(&text::plain(&Message::LabelKeyboardLayout));
        imp.keys_intro.set_description(Some(
            glib::markup_escape_text(&text::plain(&Message::KeyboardAssignIntro)).as_str(),
        ));
        imp.name_field
            .set_title(&text::plain(&Message::LabelKeyboardName));

        let codes: Vec<u16> = keys::codes()
            .filter(|code| keys::kanata_name(*code).is_some())
            .collect();
        let mut names = vec![text::plain(&Message::NoKeyCode)];
        names.extend(
            codes
                .iter()
                .filter_map(|code| keys::kanata_name(*code))
                .map(str::to_owned),
        );
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        imp.names.replace(Some(gtk::StringList::new(&names)));
        imp.codes.replace(codes);

        let dialog = self.downgrade();
        imp.cancel.connect_clicked(move |_| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.close();
            }
        });
        let dialog = self.downgrade();
        imp.choose_file.connect_clicked(move |button| {
            let dialog = dialog.clone();
            choose::file(
                button,
                &Message::KeyboardFileTitle,
                Some((&Message::FilterKeyboardFile, "*.json")),
                move |path| {
                    if let Some(dialog) = dialog.upgrade() {
                        dialog.open_file(path);
                    }
                },
            );
        });
        let dialog = self.downgrade();
        imp.layout_choice.connect_selected_notify(move |row| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.choose(row.selected());
            }
        });
        let dialog = self.downgrade();
        imp.name_field.connect_changed(move |_| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.allow_save();
            }
        });
        let dialog = self.downgrade();
        imp.save.connect_clicked(move |_| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.save();
            }
        });
        let dialog = self.downgrade();
        hub::listen(move |event| {
            // a dialog that is gone drops its listener
            let Some(dialog) = dialog.upgrade() else {
                return false;
            };
            dialog.hear(event);
            true
        });
    }

    /// Reads the KLE or QMK file the user chose.
    fn open_file(&self, path: PathBuf) {
        let imp = self.imp();
        imp.file.replace(Some(path.clone()));
        imp.refusal.set_revealed(false);
        self.show_choices(&[]);
        hub::with(|session| session.import_geometry(path, None));
    }

    /// The user chose the layout at `index` of a QMK file with several.
    fn choose(&self, index: u32) {
        let imp = self.imp();
        if imp.quiet.get() {
            return;
        }
        let Some(layout) = imp.choices.string(index) else {
            return;
        };
        let path = imp.file.borrow().clone();
        if let Some(path) = path {
            let layout = layout.to_string();
            hub::with(|session| session.import_geometry(path, Some(layout)));
        }
    }

    /// Save is offered once the keys are drawn and the board has a name.
    fn allow_save(&self) {
        let imp = self.imp();
        imp.save.set_sensitive(
            imp.steps.visible_child_name().as_deref() == Some("keys")
                && !imp.name_field.text().trim().is_empty(),
        );
    }

    /// Saves the board under its name with the code picked for each key, `None` for a key left without one.
    fn save(&self) {
        let imp = self.imp();
        imp.refusal.set_revealed(false);
        let chosen: Vec<Option<u16>> = {
            let codes = imp.codes.borrow();
            imp.key_rows
                .borrow()
                .iter()
                .map(|row| {
                    usize::try_from(row.selected())
                        .ok()
                        .and_then(|at| at.checked_sub(1))
                        .and_then(|at| codes.get(at).copied())
                })
                .collect()
        };
        let name = imp.name_field.text().trim().to_owned();
        hub::with(|session| session.save_geometry(name, chosen));
    }

    /// The layouts of a QMK file to choose from, none chosen yet; none hides the choice.
    fn show_choices(&self, names: &[&str]) {
        let imp = self.imp();
        imp.quiet.set(true);
        imp.choices.splice(0, imp.choices.n_items(), names);
        imp.layout_choice.set_selected(gtk::INVALID_LIST_POSITION);
        imp.quiet.set(false);
        imp.choices_group.set_visible(!names.is_empty());
    }

    /// The draft's keys, each with the code its legend suggests picked, and the name the file gives the board.
    fn show_draft(&self, draft: &GeometryDraft) {
        let imp = self.imp();
        for row in imp.key_rows.take() {
            imp.keys_group.remove(&row);
        }
        let names = imp.names.borrow().clone();
        let codes = imp.codes.borrow();
        let search = gtk::PropertyExpression::new(
            gtk::StringObject::static_type(),
            None::<gtk::Expression>,
            "string",
        );
        let rows: Vec<adw::ComboRow> = draft
            .keys
            .iter()
            .map(|key| {
                let row = adw::ComboRow::new();
                row.set_use_markup(false);
                row.set_title(&key.label);
                row.set_model(names.as_ref());
                row.set_expression(Some(&search));
                row.set_enable_search(true);
                let picked = key
                    .suggested
                    .and_then(|code| codes.iter().position(|c| *c == code))
                    .map_or(0, |at| at + 1);
                row.set_selected(u32::try_from(picked).unwrap_or(0));
                imp.keys_group.add(&row);
                row
            })
            .collect();
        imp.key_rows.replace(rows);
        imp.name_field.set_text(&draft.name);
        imp.refusal.set_revealed(false);
        imp.steps.set_visible_child_name("keys");
        self.allow_save();
    }

    /// One event of the session's, on the main thread.
    fn hear(&self, event: &Event) {
        let imp = self.imp();
        match event {
            Event::GeometryDraft(draft) => self.show_draft(draft),
            Event::GeometryChoose(names) => {
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                self.show_choices(&names);
            }
            Event::GeometryRefused(message) => {
                imp.refusal.set_title(&text::plain(message));
                imp.refusal.set_revealed(true);
            }
            Event::GeometrySaved(_) => {
                self.close();
            }
            _ => {}
        }
    }
}
