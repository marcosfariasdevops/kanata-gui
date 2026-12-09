use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use cxx_qt_lib_extras::QApplication;
use kanata_gui_core::about;

mod kanata;

/// The KDE frontend's app id: its desktop file, metainfo and icon (ADR 0009).
const APP_ID: &str = "dev.marcosfarias.KanataGui.Kde";
const MAIN_QML: &str = "qrc:/qt/qml/dev/marcosfarias/kanatagui/qml/Main.qml";

fn main() {
    // why: a QApplication, not a QGuiApplication, so Plasma's platform theme picks the org.kde.desktop style (ADR 0008)
    let mut app = QApplication::new();
    if let Some(mut app) = app.as_mut() {
        app.as_mut()
            .set_application_name(&QString::from(about::NAME));
        app.as_mut()
            .set_application_display_name(&QString::from(about::TITLE));
        app.as_mut()
            .set_application_version(&QString::from(about::VERSION));
    }
    QGuiApplication::set_desktop_file_name(&QString::from(APP_ID));

    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine.load(&QUrl::from(MAIN_QML));
    }

    if let Some(app) = app.as_mut() {
        std::process::exit(app.exec());
    }
}
