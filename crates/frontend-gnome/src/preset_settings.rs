//! The settings of the active preset (#31).

use adw::subclass::prelude::*;
use gtk::glib;
use kanata_gui_session::Event;

mod imp {
    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/preset_settings_page.ui")]
    pub struct PresetSettingsPage {}

    #[glib::object_subclass]
    impl ObjectSubclass for PresetSettingsPage {
        const NAME: &'static str = "KanataGuiPresetSettingsPage";
        type Type = super::PresetSettingsPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for PresetSettingsPage {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for PresetSettingsPage {}
    impl BinImpl for PresetSettingsPage {}
}

glib::wrapper! {
    pub struct PresetSettingsPage(ObjectSubclass<imp::PresetSettingsPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl PresetSettingsPage {
    /// The words and the commands of the page's widgets.
    fn set_up(&self) {
        let _ = self.imp();
    }

    /// One event of the session's, on the main thread.
    pub fn hear(&self, event: &Event) {
        let _ = event;
    }
}
