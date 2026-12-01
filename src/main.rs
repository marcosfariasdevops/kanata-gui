use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};

fn main() {
    let mut app = QGuiApplication::new();
    if let Some(app) = app.as_mut() {
        app.set_organization_domain(&QString::from("marcosfarias.dev"));
        app.set_application_name(&QString::from("kanata-gui"));
        app.set_application_display_name(&QString::from("Kanata"));
    }

    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine.load(&QUrl::from("qrc:/qt/qml/dev/marcosfarias/kanatagui/qml/Main.qml"));
    }

    if let Some(app) = app.as_mut() {
        std::process::exit(app.exec());
    }
}
