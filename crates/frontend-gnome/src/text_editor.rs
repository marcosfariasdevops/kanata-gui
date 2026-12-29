//! The text editor of a text preset (#29, `ui/text_editor_dialog.blp`): kanata's own config, checked by kanata, saved, and
//! run again when kanata runs the preset. What kanata said of the text stays until the text changes; why the session
//! refused the editor's last order shows on the editor, where the user is looking. The session decides; this draws.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib;
use kanata_gui_core::text::Message;
use kanata_gui_session::{TextChecked, Verdict};

use crate::{hub, text, widgets};

mod imp {
    use std::cell::{Cell, RefCell};

    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/text_editor_dialog.ui")]
    pub struct TextEditorDialog {
        #[template_child]
        pub refusal: TemplateChild<gtk::Label>,
        #[template_child]
        pub danger: TemplateChild<gtk::Label>,
        #[template_child]
        pub field: TemplateChild<gtk::TextView>,
        #[template_child]
        pub summary: TemplateChild<gtk::Label>,
        #[template_child]
        pub diagnostics: TemplateChild<gtk::Label>,
        #[template_child]
        pub check: TemplateChild<gtk::Button>,
        #[template_child]
        pub save: TemplateChild<gtk::Button>,
        #[template_child]
        pub apply: TemplateChild<gtk::Button>,
        /// The text preset edited.
        pub name: RefCell<String>,
        /// Whether the editor is on screen.
        pub open: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for TextEditorDialog {
        const NAME: &'static str = "KanataGuiTextEditorDialog";
        type Type = super::TextEditorDialog;
        type ParentType = adw::Dialog;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for TextEditorDialog {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for TextEditorDialog {}

    impl AdwDialogImpl for TextEditorDialog {
        fn closed(&self) {
            self.open.set(false);
            self.parent_closed();
        }
    }
}

glib::wrapper! {
    pub struct TextEditorDialog(ObjectSubclass<imp::TextEditorDialog>)
        @extends adw::Dialog, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
}

impl Default for TextEditorDialog {
    fn default() -> Self {
        Self::new()
    }
}

impl TextEditorDialog {
    #[must_use]
    pub fn new() -> Self {
        glib::Object::new()
    }

    /// The words and the buttons' commands.
    fn set_up(&self) {
        let imp = self.imp();
        widgets::label(&*imp.field, &text::plain(&Message::TextEditorLabel));
        imp.check.set_label(&text::show(&Message::TextCheck));
        imp.save.set_label(&text::show(&Message::TextSave));
        imp.apply.set_label(&text::show(&Message::ApplyChanges));
        imp.field.buffer().connect_changed(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            // the answer was about the text as it was
            move |_| dialog.clear()
        ));
        imp.check.connect_clicked(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |_| {
                let (name, draft) = dialog.draft();
                hub::with(|session| session.check_text(name, draft));
            }
        ));
        imp.save.connect_clicked(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |_| {
                let (name, draft) = dialog.draft();
                hub::with(|session| session.save_text(name, draft));
            }
        ));
        // a run kanata refuses brings the editor back with its answer
        imp.apply.connect_clicked(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |_| {
                let (name, draft) = dialog.draft();
                dialog.close();
                hub::with(|session| session.run_text(name, draft));
            }
        ));
    }

    /// The preset edited and the text as it is now.
    fn draft(&self) -> (String, String) {
        let buffer = self.imp().field.buffer();
        let (start, end) = buffer.bounds();
        (
            self.imp().name.borrow().clone(),
            buffer.text(&start, &end, false).to_string(),
        )
    }

    /// Hides kanata's answer and the refusal, which were about another text.
    fn clear(&self) {
        let imp = self.imp();
        imp.refusal.set_visible(false);
        imp.danger.set_visible(false);
        imp.summary.set_visible(false);
        imp.diagnostics.set_visible(false);
    }

    /// Whether the editor is on screen.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.imp().open.get()
    }

    /// Opens the editor over `parent` on the text of the preset `name`, with no answer of kanata's yet; `active`: kanata
    /// runs the preset, so the text can run again.
    pub fn open(&self, parent: &impl IsA<gtk::Widget>, name: &str, words: &str, active: bool) {
        let imp = self.imp();
        imp.name.replace(name.to_owned());
        self.set_title(&text::plain(&Message::TextEditorTitle {
            name: name.to_owned(),
        }));
        imp.field.buffer().set_text(words);
        self.clear();
        imp.apply.set_sensitive(active);
        self.show_over(parent);
        imp.field.grab_focus();
    }

    /// kanata's answer to the text, shown until the text changes; the editor comes back over `parent` when it was closed
    /// (a run kanata refused).
    pub fn checked(&self, parent: &impl IsA<gtk::Widget>, checked: &TextChecked) {
        let imp = self.imp();
        let valid = checked.verdict == Verdict::Valid;
        imp.summary.set_label(&text::plain(&checked.message()));
        imp.summary
            .set_css_classes(if valid { &["success"] } else { &["error"] });
        imp.summary.set_visible(true);
        imp.diagnostics.set_label(checked.diagnostics());
        imp.diagnostics
            .set_visible(!checked.diagnostics().is_empty());
        let danger = checked.danger_message();
        imp.danger
            .set_label(&danger.as_ref().map_or_else(String::new, text::plain));
        imp.danger.set_visible(danger.is_some());
        imp.refusal.set_visible(false);
        if !self.is_open() {
            self.show_over(parent);
        }
    }

    /// Shows why the session refused the editor's last order, when the editor is on screen; false when it is not.
    pub fn refuse(&self, words: &str) -> bool {
        if !self.is_open() {
            return false;
        }
        let imp = self.imp();
        imp.refusal.set_label(words);
        imp.refusal.set_visible(true);
        true
    }

    fn show_over(&self, parent: &impl IsA<gtk::Widget>) {
        self.imp().open.set(true);
        self.present(Some(parent));
    }
}
