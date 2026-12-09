use cxx_qt_build::{CxxQtBuilder, QmlModule};

const QML_MODULE: &str = "dev.marcosfarias.kanatagui";

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new(QML_MODULE).qml_files(["qml/Main.qml"]))
        .file("src/kanata.rs")
        .qt_module("Widgets")
        .build();
}
