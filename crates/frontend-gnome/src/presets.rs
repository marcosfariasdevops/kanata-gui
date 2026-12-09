//! The Presets page: the user's presets, the active and the shown one marked.

use adw::subclass::prelude::*;
use gtk::glib;
use kanata_gui_session::Event;

mod imp {
    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/presets_page.ui")]
    pub struct PresetsPage {}

    #[glib::object_subclass]
    impl ObjectSubclass for PresetsPage {
        const NAME: &'static str = "KanataGuiPresetsPage";
        type Type = super::PresetsPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for PresetsPage {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for PresetsPage {}
    impl BinImpl for PresetsPage {}
}

glib::wrapper! {
    pub struct PresetsPage(ObjectSubclass<imp::PresetsPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl PresetsPage {
    /// The words and the commands of the page's widgets.
    fn set_up(&self) {
        let _ = self.imp();
    }

    /// One event of the session's, on the main thread.
    pub fn hear(&self, event: &Event) {
        let _ = event;
    }
}
