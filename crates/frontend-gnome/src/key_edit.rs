//! The key edit dialog (#19): core's panel open on one key of the shown layer.

use adw::subclass::prelude::*;
use gtk::glib;

mod imp {
    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/key_edit_dialog.ui")]
    pub struct KeyEditDialog {}

    #[glib::object_subclass]
    impl ObjectSubclass for KeyEditDialog {
        const NAME: &'static str = "KanataGuiKeyEditDialog";
        type Type = super::KeyEditDialog;
        type ParentType = adw::Dialog;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for KeyEditDialog {}
    impl WidgetImpl for KeyEditDialog {}
    impl AdwDialogImpl for KeyEditDialog {}
}

glib::wrapper! {
    pub struct KeyEditDialog(ObjectSubclass<imp::KeyEditDialog>)
        @extends adw::Dialog, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
}

impl KeyEditDialog {
    #[must_use]
    pub fn new() -> Self {
        glib::Object::new()
    }
}
