//! The first-run checks as a `QObject` (#15): the session's `Checks` converted for the QML, and the page's commands forwarded
//! to the session (ADR 0008). Whether each check passes, what it says and what it offers are the session's; this decides
//! nothing.

use core::pin::Pin;
use std::path::PathBuf;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QStringList, QUrl};
use kanata_gui_core::text::Message;
use kanata_gui_session::{Checks, Event, LayoutId, Session};

use crate::hub;
use crate::text::qt;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The checks, as the session reports them, in finished words. `known` once the first checks came; `passed` when
        /// every required one passes, so the main page need not wait; `busy` while they run again. Each check has its
        /// state (`kanataPassed`, `accessPassed`, `othersPassed`, `layoutPassed`) and words. `offersBundled`,
        /// `offersSetup`: what the page offers. The other kanata come as three lists of one row each: what it is
        /// (`otherTexts`), the command to run (`otherCommands`) and the user unit the page can stop (`otherUnits`),
        /// empty where there is none. `layoutNames` lists the physical layouts, `layoutIndex` is the one in use.
        /// `setupResult` says how the last run of the setup ended.
        #[qobject]
        #[qml_element]
        #[qproperty(bool, known)]
        #[qproperty(bool, passed)]
        #[qproperty(bool, busy)]
        #[qproperty(bool, kanata_passed)]
        #[qproperty(QString, kanata_text)]
        #[qproperty(bool, offers_bundled)]
        #[qproperty(bool, access_passed)]
        #[qproperty(QString, access_text)]
        #[qproperty(bool, offers_setup)]
        #[qproperty(bool, access_busy)]
        #[qproperty(QString, setup_result)]
        #[qproperty(bool, others_passed)]
        #[qproperty(QString, others_text)]
        #[qproperty(QStringList, other_texts)]
        #[qproperty(QStringList, other_commands)]
        #[qproperty(QStringList, other_units)]
        #[qproperty(QString, stop_failed)]
        #[qproperty(bool, layout_passed)]
        #[qproperty(QStringList, layout_names)]
        #[qproperty(i32, layout_index)]
        #[qproperty(QString, config_text)]
        #[qproperty(QString, config_path)]
        #[qproperty(QString, import_result)]
        type Checks = super::ChecksRust;

        /// Run the checks again.
        #[qinvokable]
        fn check_again(self: Pin<&mut Checks>);

        /// Ask for the keyboard access.
        #[qinvokable]
        fn set_up_access(self: Pin<&mut Checks>);

        /// Use the bundled kanata in place of the chosen one.
        #[qinvokable]
        fn use_bundled_kanata(self: Pin<&mut Checks>);

        /// Stop and disable the other kanata's user unit `unit`, one of `otherUnits`.
        #[qinvokable]
        fn stop_other_kanata(self: Pin<&mut Checks>, unit: &QString);

        /// Make a text preset of kanata's own config, `configPath`; `importResult` says how it went.
        #[qinvokable]
        fn import_config(self: Pin<&mut Checks>);

        /// Make a text preset of the config file the user chose.
        #[qinvokable]
        fn import_file(self: Pin<&mut Checks>, file: &QUrl);

        /// The user picked the physical layout at `index` of `layoutNames`.
        #[qinvokable]
        fn pick_layout(self: Pin<&mut Checks>, index: i32);
    }

    impl cxx_qt::Threading for Checks {}
    impl cxx_qt::Initialize for Checks {}
}

// why: each bool backs its own Qt property, which QML binds to by name
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool backs its own Qt property, which QML binds to by name"
)]
pub struct ChecksRust {
    known: bool,
    passed: bool,
    busy: bool,
    kanata_passed: bool,
    kanata_text: QString,
    offers_bundled: bool,
    access_passed: bool,
    access_text: QString,
    offers_setup: bool,
    access_busy: bool,
    setup_result: QString,
    others_passed: bool,
    others_text: QString,
    other_texts: QStringList,
    other_commands: QStringList,
    other_units: QStringList,
    stop_failed: QString,
    layout_passed: bool,
    layout_names: QStringList,
    layout_index: i32,
    config_text: QString,
    config_path: QString,
    import_result: QString,
    /// An import this page started is under way, so its name clash is answered here.
    importing: bool,
    /// The ids of the imported geometries the picker lists after the built-in layouts.
    custom_ids: Vec<String>,
}

impl Default for ChecksRust {
    fn default() -> Self {
        Self {
            known: false,
            passed: false,
            busy: false,
            kanata_passed: false,
            kanata_text: QString::default(),
            offers_bundled: false,
            access_passed: false,
            access_text: QString::default(),
            offers_setup: false,
            access_busy: false,
            setup_result: QString::default(),
            others_passed: false,
            others_text: QString::default(),
            other_texts: QStringList::default(),
            other_commands: QStringList::default(),
            other_units: QStringList::default(),
            stop_failed: QString::default(),
            layout_passed: false,
            layout_names: LayoutId::ALL
                .iter()
                .map(|id| text(&Message::PhysicalLayout(*id)))
                .collect(),
            layout_index: 0,
            config_text: QString::default(),
            config_path: QString::default(),
            import_result: QString::default(),
            importing: false,
            custom_ids: Vec::new(),
        }
    }
}

fn text(message: &Message) -> QString {
    QString::from(qt(message).as_str())
}

fn optional(message: Option<&Message>) -> QString {
    message.map_or_else(QString::default, text)
}

// why: the commands forward to the frontend's one session, the hub's, and a method Qt invokes has to take self
#[expect(
    clippy::unused_self,
    reason = "the commands forward to the frontend's one session, the hub's, and a method Qt invokes has to take self"
)]
impl ffi::Checks {
    fn check_again(self: Pin<&mut Self>) {
        hub::with(Session::check_again);
    }

    fn set_up_access(self: Pin<&mut Self>) {
        hub::with(Session::set_up_access);
    }

    fn use_bundled_kanata(self: Pin<&mut Self>) {
        hub::with(Session::use_bundled_kanata);
    }

    fn stop_other_kanata(self: Pin<&mut Self>, unit: &QString) {
        let unit = unit.to_string();
        hub::with(|session| session.stop_other_kanata(unit));
    }

    fn import_config(mut self: Pin<&mut Self>) {
        let path = PathBuf::from(self.config_path().to_string());
        if !path.as_os_str().is_empty() {
            self.as_mut().start_import(path);
        }
    }

    fn import_file(mut self: Pin<&mut Self>, file: &QUrl) {
        if let Some(path) = file.to_local_file() {
            self.as_mut().start_import(PathBuf::from(path.to_string()));
        }
    }

    fn start_import(mut self: Pin<&mut Self>, path: PathBuf) {
        self.as_mut().set_import_result(QString::default());
        self.as_mut().rust_mut().importing = true;
        hub::with(|session| session.import_preset(path));
    }

    fn pick_layout(self: Pin<&mut Self>, index: i32) {
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        if let Some(layout) = LayoutId::ALL.get(index) {
            hub::with(|session| session.pick_layout(*layout));
        } else if let Some(id) = self
            .rust()
            .custom_ids
            .get(index - LayoutId::ALL.len())
            .cloned()
        {
            hub::with(|session| session.pick_custom_layout(id));
        }
    }

    fn show(mut self: Pin<&mut Self>, checks: &Checks) {
        self.as_mut().set_kanata_passed(checks.kanata.passed());
        self.as_mut()
            .set_kanata_text(text(&checks.kanata_message()));
        self.as_mut()
            .set_offers_bundled(checks.kanata.offers_bundled());
        self.as_mut()
            .set_access_passed(checks.access.uinput == kanata_gui_session::UinputAccess::Ready);
        self.as_mut()
            .set_access_text(text(&checks.access_message()));
        self.as_mut().set_offers_setup(checks.access.offers_setup());
        self.as_mut().set_access_busy(checks.access.busy);
        if checks.access.busy {
            // a new run: what the last one said no longer holds
            self.as_mut().set_setup_result(QString::default());
        }
        self.as_mut().set_others_passed(checks.others.passed());
        self.as_mut()
            .set_others_text(optional(checks.others_message().as_ref()));
        let column = |cell: fn(&kanata_gui_session::OtherKanata) -> QString| -> QStringList {
            checks.others.found.iter().map(cell).collect()
        };
        self.as_mut()
            .set_other_texts(column(|other| text(&other.message)));
        self.as_mut().set_other_commands(column(|other| {
            other
                .command
                .as_deref()
                .map_or_else(QString::default, QString::from)
        }));
        self.as_mut().set_other_units(column(|other| {
            other
                .stop_unit
                .as_deref()
                .map_or_else(QString::default, QString::from)
        }));
        self.as_mut()
            .set_stop_failed(optional(checks.stop_failed.as_ref()));
        self.as_mut().set_layout_passed(checks.layout.passed());
        let current = checks.layout.current();
        let index = checks
            .custom_chosen
            .as_ref()
            .and_then(|id| checks.custom_layouts.iter().position(|c| &c.id == id))
            .map(|at| LayoutId::ALL.len() + at)
            .or_else(|| LayoutId::ALL.iter().position(|id| *id == current));
        self.as_mut().set_layout_names(
            LayoutId::ALL
                .iter()
                .map(|id| text(&Message::PhysicalLayout(*id)))
                .chain(
                    checks
                        .custom_layouts
                        .iter()
                        .map(|c| QString::from(c.name.as_str())),
                )
                .collect(),
        );
        self.as_mut().rust_mut().custom_ids =
            checks.custom_layouts.iter().map(|c| c.id.clone()).collect();
        self.as_mut()
            .set_layout_index(index.and_then(|i| i32::try_from(i).ok()).unwrap_or(0));
        self.as_mut()
            .set_config_text(optional(checks.config_message().as_ref()));
        self.as_mut().set_config_path(
            checks
                .config
                .as_ref()
                .map_or_else(QString::default, |path| {
                    QString::from(path.to_string_lossy().as_ref())
                }),
        );
        self.as_mut().set_busy(checks.busy);
        self.as_mut().set_passed(checks.passed());
        self.set_known(true);
    }

    /// Runs on the UI thread: one event of the session's.
    fn hear(mut self: Pin<&mut Self>, event: &Event) {
        match event {
            Event::Checks(checks) => self.show(checks),
            Event::SetupEnded { outcome, .. } => {
                self.as_mut().set_setup_result(text(&outcome.message()));
            }
            Event::PresetImported(name) if self.rust().importing => {
                self.as_mut().rust_mut().importing = false;
                self.set_import_result(text(&Message::PresetImported { name: name.clone() }));
            }
            Event::PresetRefused(refusal) if self.rust().importing => {
                self.as_mut().rust_mut().importing = false;
                self.set_import_result(text(&refusal.message()));
            }
            // a name another preset has: the page takes the first free one, as it has no dialog for it
            Event::ImportClash(clash) if self.rust().importing => {
                let (path, name) = (clash.path.clone(), clash.suggested.clone());
                hub::with(|session| session.import_preset_as(path, name));
            }
            _ => {}
        }
    }
}

impl cxx_qt::Initialize for ffi::Checks {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        hub::listen(move |event| {
            let event = event.clone();
            // a failed queue means the object is gone, and with it the page: the hub drops this listener
            object.queue(move |object| object.hear(&event)).is_ok()
        });
    }
}
