//! The Setup page: undoing the setup of this user's account (#63). Undoing takes kanata's service and the account's
//! membership of the input and uinput groups out, after a question that says what it does and offers to delete the presets
//! and settings too (they are kept by default). What each step did is the session's; the page draws it.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib;
use kanata_gui_core::text::Message;
use kanata_gui_session::Event;

use crate::{hub, text, widgets};

mod imp {
    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/setup_page.ui")]
    pub struct SetupPage {
        #[template_child]
        pub access_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub result_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub result_icon: TemplateChild<gtk::Image>,
        #[template_child]
        pub undo: TemplateChild<gtk::Button>,
    }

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

/// The response of the question that undoes the setup, and the name of its button.
const UNDO: &str = "undoConfirmed";

impl SetupPage {
    /// The words and the commands of the page's widgets.
    fn set_up(&self) {
        let imp = self.imp();
        imp.undo.set_label(&text::show(&Message::UndoButton));
        imp.undo.connect_clicked(|button| {
            let delete_data =
                gtk::CheckButton::with_mnemonic(&text::show(&Message::UndoDeleteData));
            let dialog = widgets::question(
                &text::plain(&Message::UndoTitle),
                Some(&text::plain(&Message::UndoQuestion)),
                UNDO,
                &text::show(&Message::UndoConfirm),
                true,
            );
            dialog.set_extra_child(Some(&delete_data));
            dialog.connect_response(Some(UNDO), move |_, _| {
                let delete = delete_data.is_active();
                hub::with(|session| session.undo_setup(delete));
            });
            dialog.present(Some(button));
        });
    }

    /// One event of the session's, on the main thread.
    pub fn hear(&self, event: &Event) {
        let imp = self.imp();
        match event {
            Event::Access(access) => {
                let words = access
                    .message()
                    .map_or_else(String::new, |message| text::plain(&message));
                imp.access_row.set_title(&words);
                imp.access_row.set_visible(!words.is_empty());
                imp.undo.set_sensitive(!access.busy);
            }
            Event::Undone(undone) => {
                let lines: Vec<String> = undone.messages().iter().map(text::plain).collect();
                imp.result_row.set_title(&lines.join("\n"));
                imp.result_row.set_visible(!lines.is_empty());
                let (icon, class, other) = if undone.worked() {
                    ("emblem-ok-symbolic", "success", "error")
                } else {
                    ("dialog-error-symbolic", "error", "success")
                };
                imp.result_icon.set_icon_name(Some(icon));
                imp.result_icon.remove_css_class(other);
                imp.result_icon.add_css_class(class);
            }
            _ => {}
        }
    }
}
