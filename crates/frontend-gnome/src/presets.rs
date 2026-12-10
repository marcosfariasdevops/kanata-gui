//! The Presets page (#23, `ui/presets_page.blp`): a row per preset, the active one (kanata runs it) and the shown one (the
//! Keyboard page shows it) marked apart. A row shows its preset when activated; its buttons apply it (on trial) and open
//! the text of a text preset, and its menu copies, exports, renames and deletes it. New presets, from a template or as
//! text, and imports are the page's own buttons. The questions are the session's (another preset shown over unapplied
//! changes, a text that uses `cmd`, an imported name that is taken) and the page's (delete, rename). What each row offers
//! is the session's and core's; this decides nothing.
//!
//! As on KDE, where the page exists only while it is shown, the page answers the session's events only while it is on
//! screen; the list is kept current all the time.

use std::path::PathBuf;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gio, glib};
use kanata_gui_core::store::Kind;
use kanata_gui_core::text::Message;
use kanata_gui_core::transfer;
use kanata_gui_session::{
    DangerAsk, Event, ImportClash, PresetItem, PresetList, PresetRefusal, SelectNote, Session,
    Template,
};

use crate::text_editor::TextEditorDialog;
use crate::{hub, text, widgets, window};

mod imp {
    use std::cell::{Cell, OnceCell, RefCell};
    use std::path::PathBuf;

    use adw::subclass::prelude::*;
    use gtk::glib;
    use kanata_gui_session::PresetList;

    use crate::text_editor::TextEditorDialog;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/KanataGui/Gnome/presets_page.ui")]
    pub struct PresetsPage {
        #[template_child]
        pub intro: TemplateChild<gtk::Label>,
        #[template_child]
        pub new_preset: TemplateChild<gtk::Button>,
        #[template_child]
        pub new_preset_content: TemplateChild<adw::ButtonContent>,
        #[template_child]
        pub new_from_template: TemplateChild<gtk::Button>,
        #[template_child]
        pub new_from_template_content: TemplateChild<adw::ButtonContent>,
        #[template_child]
        pub new_text_preset: TemplateChild<gtk::Button>,
        #[template_child]
        pub new_text_preset_content: TemplateChild<adw::ButtonContent>,
        #[template_child]
        pub import_preset: TemplateChild<gtk::Button>,
        #[template_child]
        pub import_preset_content: TemplateChild<adw::ButtonContent>,
        #[template_child]
        pub list: TemplateChild<gtk::ListBox>,
        /// The list the session sent last.
        pub presets: RefCell<PresetList>,
        /// The editor of a text preset, made the first time it opens.
        pub editor: OnceCell<TextEditorDialog>,
        /// The file of the last name question, and the name the user gave for it.
        pub clash: RefCell<Option<(PathBuf, String)>>,
        /// A name given in the name question waits for the session's answer.
        pub asking: Cell<bool>,
    }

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
    /// The words, the page's buttons, and the actions of a row's menu.
    fn set_up(&self) {
        let imp = self.imp();
        imp.intro.set_label(&text::plain(&Message::PresetsIntro));
        imp.new_preset_content
            .set_label(&text::show(&Message::NewPreset));
        imp.new_from_template_content
            .set_label(&text::show(&Message::NewFromTemplate));
        imp.new_text_preset_content
            .set_label(&text::show(&Message::NewTextPreset));
        imp.import_preset_content
            .set_label(&text::show(&Message::ImportPreset));
        widgets::label(&*imp.list, &text::plain(&Message::PagePresets));
        let empty = gtk::Label::builder()
            .label(text::plain(&Message::PresetsEmpty))
            .wrap(true)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .css_classes(["dim-label"])
            .build();
        imp.list.set_placeholder(Some(&empty));

        imp.new_preset
            .connect_clicked(|_| hub::with(Session::create_preset));
        imp.new_text_preset
            .connect_clicked(|_| hub::with(Session::create_text_preset));
        imp.new_from_template.connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.choose_template()
        ));
        imp.import_preset.connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.import()
        ));
        self.add_row_actions();
    }

    /// The actions of a row's menu, each taking the preset's name.
    fn add_row_actions(&self) {
        let group = gio::SimpleActionGroup::new();
        let actions: [(&str, RowAction<Self>); 4] = [
            ("duplicate", |_, name| {
                hub::with(|session| session.duplicate_preset(name));
            }),
            ("export", Self::export),
            ("rename", Self::ask_rename),
            ("delete", Self::ask_delete),
        ];
        for (id, run) in actions {
            let action = gio::SimpleAction::new(id, Some(glib::VariantTy::STRING));
            action.connect_activate(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_, parameter| {
                    if let Some(name) = parameter.and_then(glib::Variant::get::<String>) {
                        run(&page, name);
                    }
                }
            ));
            group.add_action(&action);
        }
        self.insert_action_group("preset", Some(&group));
    }

    /// One event of the session's, on the main thread.
    pub fn hear(&self, event: &Event) {
        if let Event::Presets(list) = event {
            self.show_list(list);
            return;
        }
        // the page answers while it is on screen, where the user asked
        if !self.is_mapped() {
            return;
        }
        match event {
            Event::ConfirmSelect(note) => self.confirm_select(note),
            Event::PresetRefused(refusal) => self.refused(refusal),
            Event::PresetImported(name) => {
                self.imp().asking.set(false);
                window::toast(
                    self,
                    &text::plain(&Message::PresetImported { name: name.clone() }),
                );
            }
            Event::PresetExported { name, path } => window::toast(
                self,
                &text::plain(&Message::PresetExported {
                    name: name.clone(),
                    path: path.display().to_string(),
                }),
            ),
            Event::ImportClash(clash) => {
                self.imp().asking.set(false);
                self.ask_clash(clash);
            }
            Event::TextOpened(opened) => {
                let active = self
                    .imp()
                    .presets
                    .borrow()
                    .get(&opened.name)
                    .is_some_and(|item| item.active);
                self.editor().open(self, &opened.name, &opened.text, active);
            }
            Event::TextChecked(checked) => self.editor().checked(self, checked),
            Event::ConfirmDanger(ask) => self.confirm_danger(ask),
            Event::TextSaved(name) => window::toast(
                self,
                &text::plain(&Message::TextSaved { name: name.clone() }),
            ),
            Event::TextWarned(warned) => {
                if let Some(message) = warned.message() {
                    window::toast(self, &text::plain(&message));
                }
            }
            _ => {}
        }
    }

    /// The editor of a text preset.
    fn editor(&self) -> TextEditorDialog {
        self.imp().editor.get_or_init(TextEditorDialog::new).clone()
    }

    /// The presets, a row each.
    fn show_list(&self, list: &PresetList) {
        let imp = self.imp();
        imp.list.remove_all();
        for item in &list.items {
            imp.list.append(&row(list, item));
        }
        imp.presets.replace(list.clone());
    }

    /// A change was refused: the editor says why when it is open, the name question asks again with the name kept, and
    /// a toast says it otherwise.
    fn refused(&self, refusal: &PresetRefusal) {
        let words = text::plain(&refusal.message());
        let imp = self.imp();
        if imp.asking.replace(false) {
            let clash = imp.clash.borrow().clone();
            if let Some((path, name)) = clash {
                self.ask_name(path, &name, &words);
                return;
            }
        }
        if imp.editor.get().is_some_and(|editor| editor.refuse(&words)) {
            return;
        }
        window::toast(self, &words);
    }

    /// The templates a new preset can start from: a choice makes the preset at once.
    fn choose_template(&self) {
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .margin_top(6)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&list));
        let dialog = adw::Dialog::builder()
            .title(text::plain(&Message::TemplatesTitle))
            .content_width(480)
            .child(&view)
            .name("templateDialog")
            .build();
        for (at, template) in Template::ALL.into_iter().enumerate() {
            let row = adw::ActionRow::builder()
                .title(text::plain(&template.name()))
                .subtitle(text::plain(&template.about()))
                .use_markup(false)
                .activatable(true)
                .name(format!("template{at}"))
                .build();
            row.connect_activated(glib::clone!(
                #[weak]
                dialog,
                move |_| {
                    dialog.close();
                    hub::with(|session| session.create_preset_from_template(template));
                }
            ));
            list.append(&row);
        }
        dialog.present(Some(self));
    }

    /// Asks for a file to make a preset of: a JSON preset, or kanata's own config for a text preset.
    fn import(&self) {
        let dialog = gtk::FileDialog::builder()
            .title(text::plain(&Message::ImportTitle))
            .modal(true)
            .filters(&filters(true))
            .build();
        dialog.open(
            window::of(self).as_ref(),
            None::<&gio::Cancellable>,
            |chosen| {
                // why: an error is the dialog dismissed, which asks for nothing
                if let Ok(file) = chosen
                    && let Some(path) = file.path()
                {
                    hub::with(|session| session.import_preset(path));
                }
            },
        );
    }

    /// Asks where to write the preset `name`: as JSON for an app preset, or the config it generates; a text preset is
    /// only a config. A name without the extension takes the one of the format.
    fn export(&self, name: String) {
        let json = self
            .imp()
            .presets
            .borrow()
            .get(&name)
            .is_some_and(|item| item.kind == Kind::App);
        let dialog = gtk::FileDialog::builder()
            .title(text::plain(&Message::ExportTitle))
            .modal(true)
            .initial_name(format!("{name}.{}", if json { "json" } else { "kbd" }))
            .filters(&filters(json))
            .build();
        dialog.save(
            window::of(self).as_ref(),
            None::<&gio::Cancellable>,
            move |chosen| {
                // why: an error is the dialog dismissed, which asks for nothing
                let Some(path) = chosen.ok().as_ref().and_then(FileExt::path) else {
                    return;
                };
                let kbd = !json
                    || path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("kbd"));
                let path = transfer::with_extension(path, kbd);
                hub::with(|session| session.export_preset(name, path));
            },
        );
    }

    /// The question before the preset `from` takes another name.
    fn ask_rename(&self, from: String) {
        let entry = name_entry(&from);
        let dialog = widgets::question(
            &text::plain(&Message::RenameTitle),
            None,
            "rename",
            &text::show(&Message::RenameButton),
            false,
        );
        dialog.set_extra_child(Some(&entry));
        dialog.set_response_enabled("rename", false);
        let old = from.clone();
        entry.connect_changed(glib::clone!(
            #[weak]
            dialog,
            move |entry| {
                let to = entry.text();
                dialog.set_response_enabled("rename", !to.is_empty() && to.as_str() != old);
            }
        ));
        dialog.connect_response(Some("rename"), move |_, _| {
            let (from, to) = (from.clone(), entry.text().to_string());
            hub::with(|session| session.rename_preset(from, to));
        });
        dialog.present(Some(self));
    }

    /// The question before the preset `name` is deleted.
    fn ask_delete(&self, name: String) {
        let dialog = widgets::question(
            &text::plain(&Message::DeleteTitle),
            Some(&text::plain(&Message::DeleteQuestion {
                name: name.clone(),
            })),
            "delete",
            &text::show(&Message::DeleteButton),
            true,
        );
        dialog.connect_response(Some("delete"), move |_, _| {
            let name = name.clone();
            hub::with(|session| session.delete_preset(name));
        });
        dialog.present(Some(self));
    }

    /// The session asks before the changes of the shown preset go.
    fn confirm_select(&self, note: &SelectNote) {
        let dialog = widgets::question(
            &text::plain(&Message::SelectTitle),
            Some(&text::plain(&note.message())),
            "discard",
            &text::show(&Message::SelectDiscard),
            true,
        );
        let name = note.name.clone();
        dialog.connect_response(Some("discard"), move |_, _| {
            let name = name.clone();
            hub::with(|session| session.select_confirmed(name));
        });
        dialog.present(Some(self));
    }

    /// The session asks before a text that uses `cmd` runs on a kanata of the user's own: the draft of the editor, or the
    /// stored preset a switch runs.
    fn confirm_danger(&self, ask: &DangerAsk) {
        let dialog = widgets::question(
            &text::plain(&Message::TextDangerTitle),
            Some(&text::plain(&ask.message())),
            "run",
            &text::show(&Message::TextDangerConfirm),
            true,
        );
        let (name, draft) = (ask.name.clone(), ask.draft.clone());
        dialog.connect_response(Some("run"), move |_, _| {
            let (name, draft) = (name.clone(), draft.clone());
            hub::with(move |session| match draft {
                Some(draft) => session.run_text_confirmed(name, draft),
                None => session.switch_preset_confirmed(name),
            });
        });
        dialog.present(Some(self));
    }

    /// The name of the file to import is another preset's: the question offers a free one.
    fn ask_clash(&self, clash: &ImportClash) {
        self.ask_name(
            clash.path.clone(),
            &clash.suggested,
            &text::plain(&clash.message()),
        );
    }

    /// Asks for the name the file at `path` is imported under, `name` offered, `body` saying why.
    fn ask_name(&self, path: PathBuf, name: &str, body: &str) {
        let imp = self.imp();
        imp.clash.replace(Some((path.clone(), name.to_owned())));
        let entry = name_entry(name);
        let dialog = widgets::question(
            &text::plain(&Message::ImportClashTitle),
            Some(body),
            "import",
            &text::show(&Message::ImportButton),
            false,
        );
        dialog.set_extra_child(Some(&entry));
        entry.connect_changed(glib::clone!(
            #[weak]
            dialog,
            move |entry| dialog.set_response_enabled("import", !entry.text().is_empty())
        ));
        dialog.connect_response(
            Some("import"),
            glib::clone!(
                #[weak(rename_to = page)]
                self,
                #[strong]
                entry,
                move |_, _| {
                    let name = entry.text().to_string();
                    page.imp().clash.replace(Some((path.clone(), name.clone())));
                    page.imp().asking.set(true);
                    let path = path.clone();
                    hub::with(|session| session.import_preset_as(path, name));
                }
            ),
        );
        dialog.present(Some(self));
        entry.grab_focus();
    }
}

/// The row of the preset `item`: its name and why the app cannot read it, its marks, Apply (with why not, when it is
/// offered but cannot be done now), Edit for a text preset, and the menu of what else it offers.
fn row(list: &PresetList, item: &PresetItem) -> adw::ActionRow {
    let name = item.name.as_str();
    // a name is the user's own: shown as it is
    let row = adw::ActionRow::builder()
        .title(name)
        .use_markup(false)
        .build();
    if let Some(note) = item.note() {
        row.set_subtitle(&text::plain(&note));
    }
    let selectable = list.may_select(name).is_ok() && !item.selected;
    row.set_activatable(selectable);
    if selectable {
        let owned = name.to_owned();
        row.connect_activated(move |_| {
            let name = owned.clone();
            hub::with(|session| session.select_preset(name));
        });
    }
    if item.active {
        row.add_suffix(&mark(&Message::PresetActive, "accent"));
    }
    if item.selected {
        row.add_suffix(&mark(&Message::PresetSelected, "dim-label"));
    }
    if let Some(apply) = apply_button(list, item) {
        row.add_suffix(&apply);
    }
    if item.kind == Kind::Text && list.may_open_text(name).is_ok() {
        let edit = suffix_button(&Message::EditText, "editText");
        let owned = name.to_owned();
        edit.connect_clicked(move |_| {
            let name = owned.clone();
            hub::with(|session| session.open_text(name));
        });
        row.add_suffix(&edit);
    }
    if let Some(menu) = menu(list, item) {
        row.add_suffix(&menu);
    }
    row
}

/// A mark of a row, in its own words.
fn mark(message: &Message, style: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text::plain(message))
        .valign(gtk::Align::Center)
        .css_classes(["caption-heading", style])
        .build()
}

/// A button with words at the end of a row, named `name` for a test.
fn suffix_button(message: &Message, name: &str) -> gtk::Button {
    gtk::Button::builder()
        .label(text::show(message))
        .use_underline(true)
        .valign(gtk::Align::Center)
        .name(name)
        .build()
}

/// Apply on a preset kanata does not run: offered while it can be applied, and shown off with why while it cannot;
/// none for the active one and for one the app cannot read, whose note says why.
fn apply_button(list: &PresetList, item: &PresetItem) -> Option<gtk::Button> {
    let name = item.name.as_str();
    let can = !item.active && list.may_switch(name).is_ok();
    let why = match list.may_switch(name) {
        Err(PresetRefusal::Unusable(_)) | Ok(()) => None,
        Err(_) if item.active => None,
        Err(refusal) => Some(text::plain(&refusal.message())),
    };
    if !can && why.is_none() {
        return None;
    }
    let button = suffix_button(&Message::ApplyPreset, "applyPreset");
    button.set_sensitive(can);
    button.set_tooltip_text(why.as_deref());
    let owned = name.to_owned();
    button.connect_clicked(move |_| {
        let name = owned.clone();
        hub::with(|session| session.switch_preset(name));
    });
    Some(button)
}

/// The menu of a row: copy, export, rename and delete, each while the preset offers it; none when it offers none.
fn menu(list: &PresetList, item: &PresetItem) -> Option<gtk::MenuButton> {
    let name = item.name.as_str();
    let entries = [
        (
            Message::DuplicatePreset,
            "preset.duplicate",
            list.may_duplicate(name).is_ok(),
        ),
        (
            Message::ExportPreset,
            "preset.export",
            list.may_export(name).is_ok(),
        ),
        (
            Message::RenamePreset,
            "preset.rename",
            list.may_rename(name).is_ok(),
        ),
        (
            Message::DeletePreset,
            "preset.delete",
            list.may_delete(name).is_ok(),
        ),
    ];
    let model = gio::Menu::new();
    for (message, action, offered) in entries {
        if offered {
            let entry = gio::MenuItem::new(Some(&text::show(&message)), None);
            entry.set_action_and_target_value(Some(action), Some(&name.to_variant()));
            model.append_item(&entry);
        }
    }
    if model.n_items() == 0 {
        return None;
    }
    let button = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .menu_model(&model)
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    widgets::name(&button, &text::plain(&Message::PresetMenu));
    Some(button)
}

/// The field of a preset's name in a question, holding `name`; Enter answers the question.
fn name_entry(name: &str) -> gtk::Entry {
    let entry = gtk::Entry::builder()
        .text(name)
        .activates_default(true)
        .build();
    widgets::label(&entry, &text::plain(&Message::LabelPresetName));
    entry
}

/// The kinds of file a preset is read from or written to: a JSON preset (when `json`) and kanata's own config.
fn filters(json: bool) -> gio::ListStore {
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    if json {
        filters.append(&filter(&Message::FilterPresetFile, "json"));
    }
    filters.append(&filter(&Message::FilterKbdFile, "kbd"));
    filters
}

fn filter(message: &Message, suffix: &str) -> gtk::FileFilter {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some(&text::plain(message)));
    filter.add_suffix(suffix);
    filter
}

/// What an action of a row's menu does, given the page and the preset's name.
type RowAction<T> = fn(&T, String);
