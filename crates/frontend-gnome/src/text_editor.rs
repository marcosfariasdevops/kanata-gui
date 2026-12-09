//! The text editor of a text preset (#29).

use adw::subclass::prelude::*;
use gtk::glib;

mod imp {
    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/text_editor_dialog.ui")]
    pub struct TextEditorDialog {}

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

    impl ObjectImpl for TextEditorDialog {}
    impl WidgetImpl for TextEditorDialog {}
    impl AdwDialogImpl for TextEditorDialog {}
}

glib::wrapper! {
    pub struct TextEditorDialog(ObjectSubclass<imp::TextEditorDialog>)
        @extends adw::Dialog, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
}

impl TextEditorDialog {
    #[must_use]
    pub fn new() -> Self {
        glib::Object::new()
    }
}
