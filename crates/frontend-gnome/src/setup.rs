//! The Setup page: undoing the setup of this user's account (#63).

use adw::subclass::prelude::*;
use gtk::glib;
use kanata_gui_session::Event;

mod imp {
    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/setup_page.ui")]
    pub struct SetupPage {}

    #[glib::object_subclass]
    impl ObjectSubclass for SetupPage {
        const NAME: &'static str = "KanataGuiSetupPage";
        type Type = super::SetupPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for SetupPage {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for SetupPage {}
    impl BinImpl for SetupPage {}
}

glib::wrapper! {
    pub struct SetupPage(ObjectSubclass<imp::SetupPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl SetupPage {
    /// The words and the commands of the page's widgets.
    fn set_up(&self) {
        let _ = self.imp();
    }

    /// One event of the session's, on the main thread.
    pub fn hear(&self, event: &Event) {
        let _ = event;
    }
}
