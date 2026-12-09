use std::path::PathBuf;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use cxx_qt_lib_extras::QApplication;
use kanata_gui_core::about;
use kanata_gui_core::text::Message;
use kanata_gui_session::{Claim, claim_session};

mod hub;
mod identity;
mod kanata;
mod keyboard;
mod platform;
mod text;
mod words;
#[cfg(test)]
mod words_bridge;

/// The KDE frontend's app id: its desktop file, metainfo and icon (ADR 0009).
const APP_ID: &str = "dev.marcosfarias.KanataGui.Kde";
/// The variable that points a dev run at another directory of catalogs.
const LOCALE_DIR_VAR: &str = "KANATA_GUI_LOCALEDIR";
/// The package installs `<lang>/LC_MESSAGES/kanata-gui.mo` under it (#101).
const INSTALLED_LOCALE_DIR: &str = "/usr/share/kanata-gui/locale";
const MAIN_QML: &str = "qrc:/qt/qml/dev/marcosfarias/kanatagui/qml/Main.qml";

/// Where the catalogs are: `$KANATA_GUI_LOCALEDIR` in a dev run (scripts/i18n/pseudo.sh), else the package's data directory.
fn locale_dir() -> PathBuf {
    std::env::var_os(LOCALE_DIR_VAR)
        .map_or_else(|| PathBuf::from(INSTALLED_LOCALE_DIR), PathBuf::from)
}

fn main() {
    // why: before anything else starts, so a second launch exits at once; the session serves the name for the first (ADR 0009)
    match claim_session(APP_ID) {
        Claim::First(instance) => hub::keep(instance),
        Claim::Second => return,
        Claim::Alone(why) => eprintln!("{} {why}", about::NAME),
    }
    // why: before the first message is shown; the language is the process's and does not change while it runs
    kanata_gui_core::text::init(&locale_dir());
    // why: a QApplication, not a QGuiApplication, so Plasma's platform theme picks the org.kde.desktop style (ADR 0008)
    let mut app = QApplication::new();
    if let Some(mut app) = app.as_mut() {
        app.as_mut()
            .set_application_name(&QString::from(about::NAME));
        app.as_mut()
            .set_application_display_name(&QString::from(text::qt(&Message::AppTitle).as_str()));
        app.as_mut()
            .set_application_version(&QString::from(about::VERSION));
    }
    QGuiApplication::set_desktop_file_name(&QString::from(APP_ID));

    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        platform::choose_style(&engine);
        engine.as_mut().load(&QUrl::from(MAIN_QML));
    }

    if let Some(app) = app.as_mut() {
        std::process::exit(app.exec());
    }
}
