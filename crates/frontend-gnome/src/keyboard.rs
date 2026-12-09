//! The keyboard page: the active preset's keyboard and its layers.

use adw::subclass::prelude::*;
use gtk::glib;
use kanata_gui_session::Event;

mod imp {
    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/keyboard_page.ui")]
    pub struct KeyboardPage {}

    #[glib::object_subclass]
    impl ObjectSubclass for KeyboardPage {
        const NAME: &'static str = "KanataGuiKeyboardPage";
        type Type = super::KeyboardPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for KeyboardPage {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for KeyboardPage {}
    impl BinImpl for KeyboardPage {}
}

glib::wrapper! {
    pub struct KeyboardPage(ObjectSubclass<imp::KeyboardPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl KeyboardPage {
    /// The words and the commands of the page's widgets.
    fn set_up(&self) {
        let _ = self.imp();
    }

    /// One event of the session's, on the main thread.
    pub fn hear(&self, event: &Event) {
        let _ = event;
    }
}
