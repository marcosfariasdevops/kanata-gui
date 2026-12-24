//! The preset list as a `QAbstractListModel`, a row per preset, for the Presets page (#23): the session's list converted
//! for the QML, and the page's commands forwarded to the session (ADR 0008). The marks and what each row offers are the
//! session's and core's; this decides nothing.

// why: cxx-qt makes a boxed constructor for every object, and this one holds only the list, which clippy finds too small to
// box
#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one is small"
)]

use core::pin::Pin;
use std::path::PathBuf;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QUrl, QVariant,
};
use kanata_gui_core::store::Kind;
use kanata_gui_core::text::Message;
use kanata_gui_core::transfer;
use kanata_gui_session::{Event, PresetList, PresetRefusal, Session, Template, Verdict};

use crate::hub;
use crate::text::qt;

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegate reads, in role order.
const ROLES: [&str; 15] = [
    "name",
    "active",
    "selected",
    "note",
    "canSelect",
    "canDuplicate",
    "canRename",
    "canDelete",
    "canExport",
    "canExportJson",
    "canApply",
    "applyWhy",
    "canEditText",
    "details",
    "description",
];

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The presets, a row each, as the store sorts them. A row has its `name` (never translated), whether it is the
        /// `active` preset (kanata runs it) and the `selected` one (the Keyboard page shows it), its `details` (its kind, and that it is shown), its `note` (why the app cannot read it; empty for none) and what it offers: `canSelect`,
        /// `canDuplicate`, `canRename`, `canDelete`.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        type PresetsModel = super::PresetsModelRust;

        /// A change of the list was refused; `text` says why.
        #[qsignal]
        fn refused(self: Pin<&mut PresetsModel>, text: &QString);

        /// The preset shown has changes that are not applied: ask before `name` is shown, with `text` as the question.
        #[qsignal]
        fn confirm_select(self: Pin<&mut PresetsModel>, name: &QString, text: &QString);

        /// A file was imported or a preset exported; `text` says which.
        #[qsignal]
        fn transferred(self: Pin<&mut PresetsModel>, text: &QString);

        /// The file at `path` would be a preset named like another: ask for another name, `suggested` being a free one, with
        /// `text` as the question.
        #[qsignal]
        fn import_clash(
            self: Pin<&mut PresetsModel>,
            path: &QString,
            suggested: &QString,
            text: &QString,
        );

        /// The text of the text preset `name` came, to edit: its `title`, and whether kanata runs the preset (`active`).
        #[qsignal]
        fn text_loaded(
            self: Pin<&mut PresetsModel>,
            name: &QString,
            title: &QString,
            text: &QString,
            active: bool,
        );

        /// What kanata said of a text: whether it accepts it (`ok`), the line that says it (`summary`), its `diagnostics` when
        /// it refused, and the flag for `cmd` (`danger`, empty for none).
        #[qsignal]
        fn text_checked(
            self: Pin<&mut PresetsModel>,
            ok: bool,
            summary: &QString,
            diagnostics: &QString,
            danger: &QString,
        );

        /// A text that uses `cmd` is about to run on a kanata that may have it: ask first, with `text` as the question. `draft`
        /// is the draft to run when `is_draft`, else the stored preset `name` is the one to run.
        #[qsignal]
        fn confirm_danger(
            self: Pin<&mut PresetsModel>,
            name: &QString,
            draft: &QString,
            is_draft: bool,
            text: &QString,
        );

        /// A text preset cannot become an app preset: `text` says so and lists what blocks it, a line each.
        #[qsignal]
        fn convert_refused(self: Pin<&mut PresetsModel>, text: &QString);

        /// A text was saved; `text` says so.
        #[qsignal]
        fn text_saved(self: Pin<&mut PresetsModel>, text: &QString);

        /// A text that uses `cmd` is about to run; `text` is the flag.
        #[qsignal]
        fn text_warned(self: Pin<&mut PresetsModel>, text: &QString);

        /// Make a new text preset.
        #[qinvokable]
        fn create_text(self: Pin<&mut PresetsModel>);

        /// Turn the text preset `name` into an app preset, after the question of `convert_question`.
        #[qinvokable]
        fn convert(self: Pin<&mut PresetsModel>, name: &QString);

        /// The question before the text preset `name` is converted.
        #[qinvokable]
        fn convert_question(self: &PresetsModel, name: &QString) -> QString;

        /// Open the text of the text preset `name`.
        #[qinvokable]
        fn edit_text(self: Pin<&mut PresetsModel>, name: &QString);

        /// Ask what kanata says of `text`, the draft of the preset `name`.
        #[qinvokable]
        fn check_text(self: Pin<&mut PresetsModel>, name: &QString, text: &QString);

        /// Save `text` as the text of the preset `name`.
        #[qinvokable]
        fn save_text(self: Pin<&mut PresetsModel>, name: &QString, text: &QString);

        /// Run `text` as the text of the active preset `name`, on trial.
        #[qinvokable]
        fn run_text(self: Pin<&mut PresetsModel>, name: &QString, text: &QString);

        /// The user confirmed the question of `confirm_danger`: run the draft (when `is_draft`) or the stored preset `name`.
        #[qinvokable]
        fn confirm_danger_run(
            self: Pin<&mut PresetsModel>,
            name: &QString,
            draft: &QString,
            is_draft: bool,
        );

        /// Show the preset `name`.
        #[qinvokable]
        fn select(self: Pin<&mut PresetsModel>, name: &QString);

        /// The user confirmed that the changes go and `name` is shown.
        #[qinvokable]
        fn select_confirmed(self: Pin<&mut PresetsModel>, name: &QString);

        /// Run the preset `name` in place of the active one, on trial behind the revert countdown.
        #[qinvokable]
        fn apply_to(self: Pin<&mut PresetsModel>, name: &QString);

        /// Make a new preset.
        #[qinvokable]
        fn create(self: Pin<&mut PresetsModel>);

        /// Make a new preset from the template at `index` of the list below.
        #[qinvokable]
        fn create_from_template(self: Pin<&mut PresetsModel>, index: i32);

        /// How many templates a new preset can start from.
        #[qinvokable]
        fn template_count(self: &PresetsModel) -> i32;

        /// The name of the template at `index`.
        #[qinvokable]
        fn template_name(self: &PresetsModel, index: i32) -> QString;

        /// The line on what the template at `index` does.
        #[qinvokable]
        fn template_about(self: &PresetsModel, index: i32) -> QString;

        /// Copy the preset `name`.
        #[qinvokable]
        fn duplicate(self: Pin<&mut PresetsModel>, name: &QString);

        /// Rename the preset `from` to `to`.
        #[qinvokable]
        fn rename(self: Pin<&mut PresetsModel>, from: &QString, to: &QString);

        /// Delete the preset `name`.
        #[qinvokable]
        fn remove(self: Pin<&mut PresetsModel>, name: &QString);

        /// Make a preset of the JSON file `file` (a local one), named after the file.
        #[qinvokable]
        fn import_file(self: Pin<&mut PresetsModel>, file: &QUrl);

        /// Make a preset of the file at `path`, named `name`.
        #[qinvokable]
        fn import_as(self: Pin<&mut PresetsModel>, path: &QString, name: &QString);

        /// Write the preset `name` to the local file `file`, with the extension `suffix` (of the dialog's filter, `kbd` or `json`)
        /// when the name has none of those.
        #[qinvokable]
        fn export_to(self: Pin<&mut PresetsModel>, name: &QString, file: &QUrl, suffix: &QString);

        /// The question before `name` is deleted.
        #[qinvokable]
        fn delete_question(self: &PresetsModel, name: &QString) -> QString;

        #[cxx_override]
        fn data(self: &PresetsModel, index: &QModelIndex, role: i32) -> QVariant;

        #[cxx_override]
        fn row_count(self: &PresetsModel, parent: &QModelIndex) -> i32;

        #[cxx_override]
        fn role_names(self: &PresetsModel) -> QHash_i32_QByteArray;

        #[inherit]
        unsafe fn begin_reset_model(self: Pin<&mut PresetsModel>);

        #[inherit]
        unsafe fn end_reset_model(self: Pin<&mut PresetsModel>);
    }

    impl cxx_qt::Threading for PresetsModel {}
    impl cxx_qt::Initialize for PresetsModel {}
}

#[derive(Default)]
pub struct PresetsModelRust {
    /// The list the session sent last.
    list: PresetList,
}

/// The words of `messages`, with `between` between them.
fn joined(messages: &[Message], between: &str) -> String {
    let words: Vec<String> = messages.iter().map(qt).collect();
    words.join(between)
}

fn words(message: &Message) -> QString {
    QString::from(qt(message).as_str())
}

/// The template the page listed at `index`.
fn template_at(index: i32) -> Option<Template> {
    usize::try_from(index)
        .ok()
        .and_then(|at| Template::ALL.get(at))
        .copied()
}

// why: the commands forward to the frontend's one session, the hub's, and a method Qt invokes has to take self
#[expect(
    clippy::unused_self,
    reason = "the commands forward to the frontend's one session, the hub's, and a method Qt invokes has to take self"
)]
impl ffi::PresetsModel {
    fn select(self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        hub::with(|session| session.select_preset(name));
    }

    fn select_confirmed(self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        hub::with(|session| session.select_confirmed(name));
    }

    fn apply_to(self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        hub::with(|session| session.switch_preset(name));
    }

    fn create(self: Pin<&mut Self>) {
        hub::with(Session::create_preset);
    }

    fn create_text(self: Pin<&mut Self>) {
        hub::with(Session::create_text_preset);
    }

    fn convert(self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        hub::with(|session| session.convert_preset(name));
    }

    fn convert_question(&self, name: &QString) -> QString {
        words(&Message::ConvertQuestion {
            name: name.to_string(),
        })
    }

    fn edit_text(self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        hub::with(|session| session.open_text(name));
    }

    fn check_text(self: Pin<&mut Self>, name: &QString, text: &QString) {
        let (name, text) = (name.to_string(), text.to_string());
        hub::with(|session| session.check_text(name, text));
    }

    fn save_text(self: Pin<&mut Self>, name: &QString, text: &QString) {
        let (name, text) = (name.to_string(), text.to_string());
        hub::with(|session| session.save_text(name, text));
    }

    fn run_text(self: Pin<&mut Self>, name: &QString, text: &QString) {
        let (name, text) = (name.to_string(), text.to_string());
        hub::with(|session| session.run_text(name, text));
    }

    fn confirm_danger_run(self: Pin<&mut Self>, name: &QString, draft: &QString, is_draft: bool) {
        let (name, draft) = (name.to_string(), draft.to_string());
        hub::with(move |session| {
            if is_draft {
                session.run_text_confirmed(name, draft);
            } else {
                session.switch_preset_confirmed(name);
            }
        });
    }

    fn create_from_template(self: Pin<&mut Self>, index: i32) {
        if let Some(template) = template_at(index) {
            hub::with(|session| session.create_preset_from_template(template));
        }
    }

    fn template_count(&self) -> i32 {
        i32::try_from(Template::ALL.len()).unwrap_or(i32::MAX)
    }

    fn template_name(&self, index: i32) -> QString {
        template_at(index).map_or_else(QString::default, |t| words(&t.name()))
    }

    fn template_about(&self, index: i32) -> QString {
        template_at(index).map_or_else(QString::default, |t| words(&t.about()))
    }

    fn duplicate(self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        hub::with(|session| session.duplicate_preset(name));
    }

    fn rename(self: Pin<&mut Self>, from: &QString, to: &QString) {
        let (from, to) = (from.to_string(), to.to_string());
        hub::with(|session| session.rename_preset(from, to));
    }

    fn remove(self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        hub::with(|session| session.delete_preset(name));
    }

    fn import_file(self: Pin<&mut Self>, file: &QUrl) {
        let Some(path) = file.to_local_file() else {
            return;
        };
        let path = PathBuf::from(path.to_string());
        hub::with(|session| session.import_preset(path));
    }

    fn import_as(self: Pin<&mut Self>, path: &QString, name: &QString) {
        let (path, name) = (PathBuf::from(path.to_string()), name.to_string());
        hub::with(|session| session.import_preset_as(path, name));
    }

    fn export_to(self: Pin<&mut Self>, name: &QString, file: &QUrl, suffix: &QString) {
        let Some(path) = file.to_local_file() else {
            return;
        };
        let path =
            transfer::with_extension(PathBuf::from(path.to_string()), suffix.to_string() == "kbd");
        let name = name.to_string();
        hub::with(|session| session.export_preset(name, path));
    }

    fn delete_question(&self, name: &QString) -> QString {
        words(&Message::DeleteQuestion {
            name: name.to_string(),
        })
    }

    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let list = &self.rust().list;
        let Some(item) = usize::try_from(index.row())
            .ok()
            .and_then(|at| list.items.get(at))
        else {
            return QVariant::default();
        };
        let name = item.name.as_str();
        match role - USER_ROLE {
            0 => QVariant::from(&QString::from(name)),
            1 => QVariant::from(&item.active),
            2 => QVariant::from(&item.selected),
            3 => QVariant::from(&item.note().map_or_else(QString::default, |m| words(&m))),
            4 => QVariant::from(&list.may_select(name).is_ok()),
            5 => QVariant::from(&list.may_duplicate(name).is_ok()),
            8 => QVariant::from(&list.may_export(name).is_ok()),
            6 => QVariant::from(&list.may_rename(name).is_ok()),
            7 => QVariant::from(&list.may_delete(name).is_ok()),
            9 => QVariant::from(&(item.kind == Kind::App && list.may_export(name).is_ok())),
            10 => QVariant::from(&(!item.active && list.may_switch(name).is_ok())),
            // why the preset cannot be applied now; none for the active one and for one the app cannot read, whose note
            // says why
            11 => QVariant::from(&match list.may_switch(name) {
                Err(PresetRefusal::Unusable(_)) | Ok(()) => QString::default(),
                Err(_) if item.active => QString::default(),
                Err(refusal) => words(&refusal.message()),
            }),
            12 => QVariant::from(&(item.kind == Kind::Text && list.may_open_text(name).is_ok())),
            13 => QVariant::from(&QString::from(joined(&item.details(), " \u{b7} ").as_str())),
            // the row as a screen reader says it: the note, or whether kanata runs the preset, then its details
            14 => {
                let mut said: Vec<Message> = item.note().into_iter().collect();
                if said.is_empty() {
                    said.extend(item.active.then_some(Message::PresetActive));
                    said.extend(item.details());
                }
                QVariant::from(&QString::from(joined(&said, ", ").as_str()))
            }
            _ => QVariant::default(),
        }
    }

    fn row_count(&self, _parent: &QModelIndex) -> i32 {
        i32::try_from(self.rust().list.items.len()).unwrap_or(i32::MAX)
    }

    // why: a Qt override has to take self, and the roles are the same for every list
    #[expect(
        clippy::unused_self,
        reason = "a Qt override has to take self, and the roles are the same for every list"
    )]
    fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut names = QHash::<QHashPair_i32_QByteArray>::default();
        for (at, name) in (USER_ROLE..).zip(ROLES) {
            names.insert(at, QByteArray::from(name));
        }
        names
    }

    /// Runs on the UI thread: one event of the session's.
    fn hear(mut self: Pin<&mut Self>, event: Event) {
        match event {
            Event::Presets(list) => {
                // SAFETY: called on this model's own QObject from the Qt thread that runs the queued call; the list is
                // replaced only between `begin_reset_model` and `end_reset_model`, so Qt sees one bracketed change.
                unsafe { self.as_mut().begin_reset_model() };
                self.as_mut().rust_mut().list = *list;
                // SAFETY: closes the `begin_reset_model` above on the same QObject and thread.
                unsafe { self.as_mut().end_reset_model() };
            }
            Event::ConfirmSelect(note) => {
                let text = words(&note.message());
                self.confirm_select(&QString::from(note.name.as_str()), &text);
            }
            Event::PresetRefused(refusal) => self.refused(&words(&refusal.message())),
            Event::PresetImported(name) => {
                self.transferred(&words(&Message::PresetImported { name }));
            }
            Event::PresetConverted { from, name } => {
                self.transferred(&words(&Message::PresetConverted { from, name }));
            }
            Event::ConvertRefused(refused) => {
                // the sentence over the list, then a line for each construct that blocks the conversion
                let mut text = qt(&refused.message());
                for reason in &refused.reasons {
                    text.push_str("\n\u{2022} ");
                    text.push_str(&qt(reason));
                }
                self.convert_refused(&QString::from(text.as_str()));
            }
            Event::PresetExported { name, path } => {
                self.transferred(&words(&Message::PresetExported {
                    name,
                    path: path.display().to_string(),
                }));
            }
            Event::ImportClash(clash) => self.import_clash(
                &QString::from(clash.path.to_string_lossy().as_ref()),
                &QString::from(clash.suggested.as_str()),
                &words(&clash.message()),
            ),
            Event::TextOpened(opened) => {
                let active = self
                    .rust()
                    .list
                    .get(&opened.name)
                    .is_some_and(|item| item.active);
                let title = words(&Message::TextEditorTitle {
                    name: opened.name.clone(),
                });
                self.text_loaded(
                    &QString::from(opened.name.as_str()),
                    &title,
                    &QString::from(opened.text.as_str()),
                    active,
                );
            }
            Event::TextChecked(checked) => {
                let danger = checked
                    .danger_message()
                    .map_or_else(QString::default, |message| words(&message));
                self.text_checked(
                    checked.verdict == Verdict::Valid,
                    &words(&checked.message()),
                    &QString::from(checked.diagnostics()),
                    &danger,
                );
            }
            Event::ConfirmDanger(ask) => self.confirm_danger(
                &QString::from(ask.name.as_str()),
                &QString::from(ask.draft.as_deref().unwrap_or_default()),
                ask.draft.is_some(),
                &words(&ask.message()),
            ),
            Event::TextSaved(name) => self.text_saved(&words(&Message::TextSaved { name })),
            Event::TextWarned(warned) => {
                if let Some(message) = warned.message() {
                    self.text_warned(&words(&message));
                }
            }
            _ => {}
        }
    }
}

impl cxx_qt::Initialize for ffi::PresetsModel {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        hub::listen(move |event| {
            if !matches!(
                event,
                Event::Presets(_)
                    | Event::ConfirmSelect(_)
                    | Event::PresetRefused(_)
                    | Event::PresetImported(_)
                    | Event::PresetExported { .. }
                    | Event::PresetConverted { .. }
                    | Event::ConvertRefused(_)
                    | Event::ImportClash(_)
                    | Event::TextOpened(_)
                    | Event::TextChecked(_)
                    | Event::TextSaved(_)
                    | Event::TextWarned(_)
                    | Event::ConfirmDanger(_)
            ) {
                return true;
            }
            let event = event.clone();
            // a failed queue means the object is gone, and with it the page: the hub drops this listener
            object.queue(move |object| object.hear(event)).is_ok()
        });
    }
}
