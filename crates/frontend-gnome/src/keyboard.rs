//! The keyboard page (#17): the tabs of the active preset's layers with a button that adds one and a menu for the shown one
//! (#21, ADR 0034), the keyboard with that layer's actions on it, and the key edit panel on a key (#19, #278). The view, the tabs
//! and every refusal are the session's; this shows them and sends the user's choices back.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gio, glib};
use kanata_gui_core::text::Message;
use kanata_gui_session::{Changes, Event, KeyboardView, LayerTab, LayerText};

use crate::{hub, text, widgets, window};

/// The names of the actions of the shown layer's menu: nothing shows them.
const RENAME: &str = "rename";
const MOVE_LEFT: &str = "move-left";
const MOVE_RIGHT: &str = "move-right";
const DELETE: &str = "delete";

/// The width of the panel beside the keyboard.
const SIDE_WIDTH: i32 = 380;

/// An entry of the shown layer's menu: its words, its action's name and what it does.
type LayerEntry<T> = (Message, &'static str, fn(&T));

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
    use gtk::{gio, glib};
    use kanata_gui_session::{KeyboardView, LayerTab};

    use super::NameAsk;
    use crate::board::KeyboardBoard;
    use crate::key_panel::KeyPanel;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/keyboard_page.ui")]
    pub struct KeyboardPage {
        #[template_child]
        pub about: TemplateChild<adw::Clamp>,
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
        pub layer_menu: TemplateChild<gtk::MenuButton>,
        /// The actions of the shown layer's menu.
        pub layer_actions: gio::SimpleActionGroup,
        #[template_child]
        pub board: TemplateChild<KeyboardBoard>,
        #[template_child]
        pub breakpoints: TemplateChild<adw::BreakpointBin>,
        #[template_child]
        pub wide: TemplateChild<adw::Breakpoint>,
        #[template_child]
        pub narrow: TemplateChild<adw::Breakpoint>,
        #[template_child]
        pub low: TemplateChild<adw::Breakpoint>,
        #[template_child]
        pub sheet: TemplateChild<adw::BottomSheet>,
        #[template_child]
        pub split: TemplateChild<gtk::Box>,
        #[template_child]
        pub scroll: TemplateChild<gtk::ScrolledWindow>,
        #[template_child]
        pub line: TemplateChild<gtk::Separator>,
        #[template_child]
        pub place: TemplateChild<adw::Bin>,
        #[template_child]
        pub panel: TemplateChild<KeyPanel>,
        /// The view the session sent last.
        pub view: RefCell<Option<KeyboardView>>,
        /// The tabs shown, and a toggle button each.
        pub tabs_shown: RefCell<Vec<LayerTab>>,
        pub tab_buttons: RefCell<Vec<gtk::ToggleButton>>,
        /// The tabs are being set from the view: a toggle is not the user's choice.
        pub updating: Cell<bool>,
        /// The active preset's keys can be changed now: an app preset, with no change on trial and none under way.
        pub editable: Cell<bool>,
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
            <KeyPanel as gtk::prelude::StaticType>::static_type();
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
        widgets::label(&*imp.tabs, &text::plain(&Message::Layers));
        widgets::label(&*imp.board, &text::plain(&Message::PageKeyboard));
        widgets::name(&*imp.add_layer, &text::plain(&Message::AddLayer));
        widgets::name(&*imp.layer_menu, &text::plain(&Message::MoreActions));
        imp.add_layer.connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.ask_name(false)
        ));
        self.set_up_layer_menu();
        let page = self.downgrade();
        imp.board.connect_activated(move |code| {
            if let Some(page) = page.upgrade() {
                page.open_key(code);
            }
        });
        self.set_up_panel();
    }

    /// Where the panel is follows the page's size, and closing it gives the focus back to the key it changed.
    fn set_up_panel(&self) {
        let imp = self.imp();
        let page = self.downgrade();
        imp.breakpoints.connect_current_breakpoint_notify(move |_| {
            if let Some(page) = page.upgrade() {
                page.place_panel();
            }
        });
        let page = self.downgrade();
        imp.panel.connect_closed(move |code| {
            if let Some(page) = page.upgrade() {
                page.place_panel();
                page.imp().board.set_edited(None);
                page.imp().board.focus_code(code);
            }
        });
        // the sheet closed by a click outside it, a swipe or Esc closes the panel
        let page = self.downgrade();
        imp.sheet.connect_open_notify(move |sheet| {
            if let Some(page) = page.upgrade()
                && !sheet.is_open()
                && page.is_small()
            {
                page.imp().panel.close();
            }
        });
        self.place_panel();
    }

    /// The page has no room for the panel by the keyboard.
    fn is_small(&self) -> bool {
        let imp = self.imp();
        imp.breakpoints
            .current_breakpoint()
            .is_some_and(|now| now == *imp.narrow || now == *imp.low)
    }

    /// Puts the panel under the keyboard, beside it in a wide page, or in the sheet over it in a small one, and shows it
    /// while it is open.
    fn place_panel(&self) {
        let imp = self.imp();
        let now = imp.breakpoints.current_breakpoint();
        let wide = now.as_ref() == Some(&*imp.wide);
        let small = self.is_small();
        let open = imp.panel.code().is_some();
        let in_sheet = imp.sheet.sheet().is_some();
        if small && !in_sheet {
            imp.place.set_child(gtk::Widget::NONE);
            imp.sheet.set_sheet(Some(&*imp.panel));
        } else if !small && in_sheet {
            imp.sheet.set_sheet(gtk::Widget::NONE);
            imp.place.set_child(Some(&*imp.panel));
        }
        imp.panel.set_stacked(wide || small);
        imp.split.set_orientation(if wide {
            gtk::Orientation::Horizontal
        } else {
            gtk::Orientation::Vertical
        });
        imp.line.set_orientation(if wide {
            gtk::Orientation::Vertical
        } else {
            gtk::Orientation::Horizontal
        });
        let by_keyboard = open && !small;
        // under the keyboard the panel has what the keyboard leaves; beside it, a column of its own
        imp.scroll.set_hexpand(true);
        imp.scroll.set_vexpand(wide || !by_keyboard);
        imp.scroll.set_propagate_natural_height(!wide);
        imp.place.set_hexpand(!wide);
        imp.place.set_vexpand(true);
        imp.place
            .set_size_request(if wide { SIDE_WIDTH } else { -1 }, -1);
        imp.line.set_visible(by_keyboard);
        imp.place.set_visible(by_keyboard);
        imp.sheet.set_open(open && small);
    }

    /// The menu of the shown layer and its actions.
    fn set_up_layer_menu(&self) {
        let imp = self.imp();
        let actions: [LayerEntry<Self>; 4] = [
            (Message::RenameLayer, RENAME, |page| page.ask_name(true)),
            (Message::MoveLayerLeft, MOVE_LEFT, |page| {
                page.move_shown(true);
            }),
            (Message::MoveLayerRight, MOVE_RIGHT, |page| {
                page.move_shown(false);
            }),
            (Message::DeleteLayer, DELETE, Self::delete_shown),
        ];
        let (usual, risky) = (gio::Menu::new(), gio::Menu::new());
        for (words, name, run) in actions {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_, _| run(&page)
            ));
            imp.layer_actions.add_action(&action);
            let section = if name == DELETE { &risky } else { &usual };
            section.append(Some(&text::show(&words)), Some(&format!("layer.{name}")));
        }
        let menu = gio::Menu::new();
        menu.append_section(None, &usual);
        menu.append_section(None, &risky);
        imp.layer_menu.set_menu_model(Some(&menu));
        self.insert_action_group("layer", Some(&imp.layer_actions));
    }

    /// One event of the session's, on the main thread.
    pub fn hear(&self, event: &Event) {
        match event {
            Event::Keyboard(view) => self.show_view(view),
            Event::LayerRefused(message) => self.refused(message),
            Event::LayerText(layer) => self.show_layer_text(layer.as_ref()),
            Event::Changes(changes) => self.show_changes(changes),
            _ => {}
        }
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
        self.show_about();
    }

    /// Shows the part over the tabs while it has something to say.
    fn show_about(&self) {
        let imp = self.imp();
        imp.about
            .set_visible(imp.note.get_visible() || imp.layer_text_box.get_visible());
    }

    /// Whether the keys and the layers can be changed now.
    fn show_changes(&self, changes: &Changes) {
        let imp = self.imp();
        let on_trial = changes.revert_in.is_some();
        imp.editable
            .set(changes.editable && !on_trial && !changes.busy);
        imp.panel.set_editable(imp.editable.get());
        self.show_layer_actions();
    }

    /// The view the session sent: the keys, the note, the tabs; an open key edit panel follows it, and the name dialog
    /// closes once the session took its name.
    fn show_view(&self, view: &KeyboardView) {
        let imp = self.imp();
        imp.board.show(view);
        let note = view.note.as_ref().map_or_else(String::new, text::plain);
        imp.note.set_visible(!note.is_empty());
        imp.note.set_label(&note);
        self.show_about();
        imp.view.replace(Some(view.clone()));
        self.show_tabs(&view.layers);
        self.show_layer_actions();
        imp.panel.follow(view);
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
        let offers = [
            (RENAME, shown.is_some()),
            (
                MOVE_LEFT,
                shown.as_ref().is_some_and(|tab| tab.move_left.is_some()),
            ),
            (
                MOVE_RIGHT,
                shown.as_ref().is_some_and(|tab| tab.move_right.is_some()),
            ),
            (DELETE, shown.as_ref().is_some_and(|tab| tab.deletable)),
        ];
        for (name, offered) in offers {
            if let Some(action) = imp
                .layer_actions
                .lookup_action(name)
                .and_downcast::<gio::SimpleAction>()
            {
                action.set_enabled(editable && offered);
            }
        }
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

    /// Chooses the action named `kind` in the open key edit panel; false without one.
    pub fn choose_kind(&self, kind: &str) -> bool {
        self.imp().panel.choose_kind(kind)
    }

    /// Opens the key edit panel on the key with evdev `code`, while the preset's keys can be changed; open on another key,
    /// it goes on with this one.
    fn open_key(&self, code: u16) {
        let imp = self.imp();
        if !imp.editable.get() {
            return;
        }
        let view = imp.view.borrow().clone();
        if view.is_none_or(|view| !imp.panel.open(&view, code)) {
            return;
        }
        imp.board.set_edited(Some(code));
        self.place_panel();
        imp.panel.focus_first();
    }
}
