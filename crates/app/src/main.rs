use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use kanata_gui_core::about;

const MAIN_QML: &str = "qrc:/qt/qml/dev/marcosfarias/kanatagui/qml/Main.qml";

fn main() {
    let mut app = QGuiApplication::new();
    if let Some(mut app) = app.as_mut() {
        app.as_mut()
            .set_application_name(&QString::from(about::NAME));
        app.as_mut()
            .set_application_display_name(&QString::from(about::TITLE));
    }
    QGuiApplication::set_desktop_file_name(&QString::from(about::APP_ID));

    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine.load(&QUrl::from(MAIN_QML));
    }

    if let Some(app) = app.as_mut() {
        std::process::exit(app.exec());
    }
}
