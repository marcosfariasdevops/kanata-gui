//! The keyboard page (#17): kanata's connection and its active layer, the tabs of the active preset's layers with what can
//! be done with the shown one (#21), the keyboard with that layer's actions on it, the key edit dialog on a key (#19), and,
//! while a change runs on trial, kanata's way out. The view, the tabs and every refusal are the session's; this shows them
//! and sends the user's choices back.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib;
use kanata_gui_core::text::Message;
use kanata_gui_session::{Changes, Event, KanataState, KeyboardView, LayerTab, LayerText};

use crate::key_edit::KeyEditDialog;
use crate::{hub, text, widgets, window};

/// The dialog that asks for a layer's name, while it is open.
pub struct NameAsk {
    dialog: adw::Dialog,
    entry: adw::EntryRow,
    refusal: gtk::Label,
    renaming: bool,
    /// The name sent, while the session has not answered.
    sent: Option<String>,
}

mod imp {
    use std::cell::{Cell, RefCell};

    use adw::subclass::prelude::*;
    use gtk::glib;
    use kanata_gui_session::{KeyboardView, LayerTab};

    use super::NameAsk;
    use crate::board::KeyboardBoard;
    use crate::key_edit::KeyEditDialog;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/keyboard_page.ui")]
    pub struct KeyboardPage {
        #[template_child]
        pub emergency: TemplateChild<gtk::Label>,
        #[template_child]
        pub connection_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub layer_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub note: TemplateChild<gtk::Label>,
        #[template_child]
        pub layer_text_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub layer_text_title: TemplateChild<gtk::Label>,
        #[template_child]
        pub layer_text: TemplateChild<gtk::TextView>,
        #[template_child]
        pub layers_bar: TemplateChild<gtk::Box>,
        #[template_child]
        pub tabs: TemplateChild<gtk::Box>,
        #[template_child]
        pub add_layer: TemplateChild<gtk::Button>,
        #[template_child]
        pub rename_layer: TemplateChild<gtk::Button>,
        #[template_child]
        pub move_left: TemplateChild<gtk::Button>,
        #[template_child]
        pub move_right: TemplateChild<gtk::Button>,
        #[template_child]
        pub delete_layer: TemplateChild<gtk::Button>,
        #[template_child]
        pub board: TemplateChild<KeyboardBoard>,
        /// The view the session sent last.
        pub view: RefCell<Option<KeyboardView>>,
        /// The tabs shown, and a toggle button each.
        pub tabs_shown: RefCell<Vec<LayerTab>>,
        pub tab_buttons: RefCell<Vec<gtk::ToggleButton>>,
        /// The tabs are being set from the view: a toggle is not the user's choice.
        pub updating: Cell<bool>,
        /// The active preset's keys can be changed now: an app preset, with no change on trial and none under way.
        pub editable: Cell<bool>,
        /// The key edit dialog, while it is open.
        pub editor: RefCell<Option<KeyEditDialog>>,
        /// The dialog that asks for a layer's name, while it is open.
        pub name_ask: RefCell<Option<NameAsk>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for KeyboardPage {
        const NAME: &'static str = "KanataGuiKeyboardPage";
        type Type = super::KeyboardPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            <KeyboardBoard as gtk::prelude::StaticType>::static_type();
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

/// Whether the tabs `old` and `new` are the same layers with the same names and marks, which only the shown one may
/// tell apart: the buttons stay, and with them the focus.
fn same_tabs(old: &[LayerTab], new: &[LayerTab]) -> bool {
    old.len() == new.len()
        && old
            .iter()
            .zip(new)
            .all(|(old, new)| old.id == new.id && old.name == new.name && old.active == new.active)
}

impl KeyboardPage {
    /// The words and the commands of the page's widgets.
    fn set_up(&self) {
        let imp = self.imp();
        imp.emergency
            .set_label(&text::plain(&Message::EmergencyExit));
        imp.connection_row
            .set_title(&text::plain(&Message::LabelConnection));
        imp.layer_row.set_title(&text::plain(&Message::LabelLayer));
        widgets::label(&*imp.tabs, &text::plain(&Message::Layers));
        widgets::label(&*imp.board, &text::plain(&Message::PageKeyboard));
        let buttons: [(&gtk::Button, Message); 5] = [
            (&*imp.add_layer, Message::AddLayer),
            (&*imp.rename_layer, Message::RenameLayer),
            (&*imp.move_left, Message::MoveLayerLeft),
            (&*imp.move_right, Message::MoveLayerRight),
            (&*imp.delete_layer, Message::DeleteLayer),
        ];
        for (button, message) in buttons {
            widgets::name(button, &text::plain(&message));
        }
        let page = self.downgrade();
        imp.add_layer.connect_clicked(move |_| {
            if let Some(page) = page.upgrade() {
                page.ask_name(false);
            }
        });
        let page = self.downgrade();
        imp.rename_layer.connect_clicked(move |_| {
            if let Some(page) = page.upgrade() {
                page.ask_name(true);
            }
        });
        let page = self.downgrade();
        imp.move_left.connect_clicked(move |_| {
            if let Some(page) = page.upgrade() {
                page.move_shown(true);
            }
        });
        let page = self.downgrade();
        imp.move_right.connect_clicked(move |_| {
            if let Some(page) = page.upgrade() {
                page.move_shown(false);
            }
        });
        let page = self.downgrade();
        imp.delete_layer.connect_clicked(move |_| {
            if let Some(page) = page.upgrade() {
                page.delete_shown();
            }
        });
        let page = self.downgrade();
        imp.board.connect_activated(move |code| {
            if let Some(page) = page.upgrade() {
                page.open_key(code);
            }
        });
    }

    /// One event of the session's, on the main thread.
    pub fn hear(&self, event: &Event) {
        match event {
            Event::Keyboard(view) => self.show_view(view),
            Event::LayerRefused(message) => self.refused(message),
            Event::Kanata(state) => self.show_kanata(state),
            Event::LayerText(layer) => self.show_layer_text(layer.as_ref()),
            Event::Changes(changes) => self.show_changes(changes),
            _ => {}
        }
    }

    /// kanata's connection and its active layer.
    fn show_kanata(&self, state: &KanataState) {
        let imp = self.imp();
        let words = state.words();
        imp.connection_row.set_subtitle(&text::plain(&words.link));
        imp.layer_row.set_subtitle(&text::plain(&words.layer));
    }

    /// The source of the layer kanata is on, while it runs a text preset: read-only text, not drawn on keys.
    fn show_layer_text(&self, layer: Option<&LayerText>) {
        let imp = self.imp();
        imp.layer_text_box.set_visible(layer.is_some());
        let title = layer.map_or_else(String::new, |layer| text::plain(&layer.message()));
        imp.layer_text_title.set_label(&title);
        widgets::label(&*imp.layer_text, &title);
        imp.layer_text
            .buffer()
            .set_text(layer.map_or("", |layer| layer.text.as_str()));
    }

    /// Whether the keys and the layers can be changed now, and kanata's way out while a change runs on trial.
    fn show_changes(&self, changes: &Changes) {
        let imp = self.imp();
        let on_trial = changes.revert_in.is_some();
        imp.editable
            .set(changes.editable && !on_trial && !changes.busy);
        imp.emergency.set_visible(on_trial);
        self.show_layer_actions();
    }

    /// The view the session sent: the keys, the note, the tabs; an open key edit dialog follows it, and the name dialog
    /// closes once the session took its name.
    fn show_view(&self, view: &KeyboardView) {
        let imp = self.imp();
        imp.board.show(view);
        let note = view.note.as_ref().map_or_else(String::new, text::plain);
        imp.note.set_visible(!note.is_empty());
        imp.note.set_label(&note);
        imp.view.replace(Some(view.clone()));
        self.show_tabs(&view.layers);
        self.show_layer_actions();
        let editor = imp.editor.borrow().clone();
        if let Some(editor) = editor {
            editor.follow(view);
        }
        let shown = view
            .layers
            .iter()
            .find(|tab| tab.shown)
            .map(|tab| tab.name.as_str());
        let taken = imp
            .name_ask
            .borrow()
            .as_ref()
            .is_some_and(|ask| ask.sent.is_some() && ask.sent.as_deref() == shown);
        if taken {
            let dialog = imp.name_ask.borrow().as_ref().map(|ask| ask.dialog.clone());
            if let Some(dialog) = dialog {
                dialog.close();
            }
        }
    }

    /// The tabs of the layers, the shown one toggled on; the layer kanata is on is marked.
    fn show_tabs(&self, tabs: &[LayerTab]) {
        let imp = self.imp();
        imp.layers_bar.set_visible(!tabs.is_empty());
        imp.updating.set(true);
        if !same_tabs(&imp.tabs_shown.borrow(), tabs) {
            for button in imp.tab_buttons.take() {
                imp.tabs.remove(&button);
            }
            let mut buttons: Vec<gtk::ToggleButton> = Vec::new();
            for (at, tab) in tabs.iter().enumerate() {
                let button = self.tab(tab);
                button.set_widget_name(&format!("layerTab{at}"));
                if let Some(first) = buttons.first() {
                    button.set_group(Some(first));
                }
                imp.tabs.append(&button);
                buttons.push(button);
            }
            imp.tab_buttons.replace(buttons);
        }
        for (button, tab) in imp.tab_buttons.borrow().iter().zip(tabs) {
            if button.is_active() != tab.shown {
                button.set_active(tab.shown);
            }
        }
        imp.tabs_shown.replace(tabs.to_vec());
        imp.updating.set(false);
    }

    /// A tab's button: the layer's name, and the mark of the layer kanata is on; toggled on, it shows its layer.
    fn tab(&self, tab: &LayerTab) -> gtk::ToggleButton {
        let button = gtk::ToggleButton::new();
        if tab.active {
            let active = text::plain(&Message::LayerActive);
            let content = adw::ButtonContent::builder()
                .icon_name("media-playback-start-symbolic")
                .label(tab.name.as_str())
                .build();
            button.set_child(Some(&content));
            button.set_tooltip_text(Some(&active));
            button.update_property(&[gtk::accessible::Property::Description(&active)]);
        } else {
            button.set_label(&tab.name);
        }
        let id = tab.id;
        let page = self.downgrade();
        button.connect_toggled(move |button| {
            if button.is_active()
                && let Some(page) = page.upgrade()
                && !page.imp().updating.get()
            {
                hub::with(|session| session.show_layer(id));
            }
        });
        button
    }

    /// The shown layer's tab, if there is one.
    fn shown_tab(&self) -> Option<LayerTab> {
        self.imp()
            .tabs_shown
            .borrow()
            .iter()
            .find(|tab| tab.shown)
            .cloned()
    }

    /// What can be done with the shown layer, while the preset can be changed.
    fn show_layer_actions(&self) {
        let imp = self.imp();
        let editable = imp.editable.get();
        let shown = self.shown_tab();
        imp.add_layer.set_sensitive(editable);
        imp.rename_layer.set_sensitive(editable && shown.is_some());
        imp.move_left
            .set_sensitive(editable && shown.as_ref().is_some_and(|tab| tab.move_left.is_some()));
        imp.move_right
            .set_sensitive(editable && shown.as_ref().is_some_and(|tab| tab.move_right.is_some()));
        imp.delete_layer
            .set_sensitive(editable && shown.as_ref().is_some_and(|tab| tab.deletable));
    }

    /// Moves the shown layer one tab to the left, or to the right.
    fn move_shown(&self, left: bool) {
        let Some(tab) = self.shown_tab() else {
            return;
        };
        let to = if left { tab.move_left } else { tab.move_right };
        if let Some(to) = to {
            hub::with(|session| session.move_layer(tab.id, to));
        }
    }

    /// Deletes the shown layer; when keys point at it, after the question, since the delete resets them.
    fn delete_shown(&self) {
        let Some(tab) = self.shown_tab() else {
            return;
        };
        let id = tab.id;
        let Some(question) = tab.delete_question else {
            hub::with(|session| session.delete_layer(id));
            return;
        };
        let dialog = widgets::question(
            &text::plain(&Message::DeleteLayerTitle),
            Some(text::plain(&question).as_str()),
            "delete",
            &text::show(&Message::DeleteLayerConfirm),
            true,
        );
        dialog.connect_response(Some("delete"), move |_, _| {
            hub::with(|session| session.delete_layer(id));
        });
        dialog.present(Some(self));
    }

    /// Asks for the name of a new layer, or the shown one's new name. The dialog stays open until the session takes the
    /// name: a name it refuses is told in the dialog, with the typed text kept (#192).
    fn ask_name(&self, renaming: bool) {
        let (title, confirm) = if renaming {
            (Message::RenameLayerTitle, Message::RenameLayerConfirm)
        } else {
            (Message::AddLayerTitle, Message::AddLayerConfirm)
        };
        let dialog = adw::Dialog::builder()
            .title(text::plain(&title))
            .content_width(400)
            .build();
        dialog.set_widget_name("layerNameDialog");
        let cancel = gtk::Button::with_mnemonic(&text::show(&Message::Cancel));
        let ok = gtk::Button::with_mnemonic(&text::show(&confirm));
        ok.set_widget_name("layerNameOk");
        ok.add_css_class("suggested-action");
        let header = adw::HeaderBar::builder()
            .show_start_title_buttons(false)
            .show_end_title_buttons(false)
            .build();
        header.pack_start(&cancel);
        header.pack_end(&ok);
        let entry = adw::EntryRow::builder()
            .title(text::plain(&Message::LayerNameField))
            .use_markup(false)
            .activates_default(true)
            .build();
        entry.set_widget_name("layerNameField");
        if renaming && let Some(tab) = self.shown_tab() {
            entry.set_text(&tab.name);
        }
        let refusal = gtk::Label::builder()
            .wrap(true)
            .xalign(0.0)
            .visible(false)
            .css_classes(["error"])
            .build();
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        list.append(&entry);
        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(12)
            .margin_bottom(24)
            .margin_start(12)
            .margin_end(12)
            .build();
        body.append(&refusal);
        body.append(&list);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&body));
        dialog.set_child(Some(&view));
        dialog.set_default_widget(Some(&ok));
        dialog.set_focus(Some(&entry));

        let weak = dialog.downgrade();
        cancel.connect_clicked(move |_| {
            if let Some(dialog) = weak.upgrade() {
                dialog.close();
            }
        });
        let page = self.downgrade();
        ok.connect_clicked(move |_| {
            if let Some(page) = page.upgrade() {
                page.send_name();
            }
        });
        let page = self.downgrade();
        dialog.connect_closed(move |closed| {
            let Some(page) = page.upgrade() else {
                return;
            };
            let imp = page.imp();
            // why: a dialog opened after this one has its own ask, which must outlive this one's closing
            let ours = imp
                .name_ask
                .borrow()
                .as_ref()
                .is_some_and(|ask| ask.dialog == *closed);
            if ours {
                imp.name_ask.replace(None);
            }
        });
        self.imp().name_ask.replace(Some(NameAsk {
            dialog: dialog.clone(),
            entry,
            refusal,
            renaming,
            sent: None,
        }));
        dialog.present(Some(self));
    }

    /// Sends the name typed in the name dialog: a new layer's, or the shown one's new name.
    fn send_name(&self) {
        let shown = self.shown_tab().map(|tab| tab.id);
        let sent = {
            let mut ask = self.imp().name_ask.borrow_mut();
            let Some(ask) = ask.as_mut() else {
                return;
            };
            // why: core trims the name it is given (layers.rs), so the name the view then shows is the trimmed one
            let name = ask.entry.text().trim().to_string();
            ask.refusal.set_visible(false);
            ask.sent = Some(name.clone());
            (name, ask.renaming)
        };
        match sent {
            (name, true) => {
                if let Some(id) = shown {
                    hub::with(|session| session.rename_layer(id, name));
                }
            }
            (name, false) => hub::with(|session| session.add_layer(name)),
        }
    }

    /// A name the session refused: told in the name dialog while it waits for its answer, else in a toast.
    fn refused(&self, message: &Message) {
        let words = text::plain(message);
        let in_dialog = {
            let mut ask = self.imp().name_ask.borrow_mut();
            match ask.as_mut().filter(|ask| ask.sent.is_some()) {
                Some(ask) => {
                    ask.sent = None;
                    ask.refusal.set_label(&words);
                    ask.refusal.set_visible(true);
                    true
                }
                None => false,
            }
        };
        if !in_dialog {
            window::toast(self, &words);
        }
    }

    /// Opens the key edit dialog on the key with evdev `code`, while the preset's keys can be changed.
    fn open_key(&self, code: u16) {
        let imp = self.imp();
        if !imp.editable.get() {
            return;
        }
        let view = imp.view.borrow().clone();
        let Some(dialog) = view.and_then(|view| KeyEditDialog::open(&view, code)) else {
            return;
        };
        let page = self.downgrade();
        dialog.connect_closed(move |_| {
            if let Some(page) = page.upgrade() {
                page.imp().editor.replace(None);
                // the focus goes back to the key the dialog changed
                page.imp().board.focus_code(code);
            }
        });
        imp.editor.replace(Some(dialog.clone()));
        dialog.present(Some(self));
    }
}
