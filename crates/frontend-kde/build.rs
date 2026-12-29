use cxx_qt_build::{CxxQtBuilder, QmlModule};

const QML_MODULE: &str = "dev.marcosfarias.kanatagui";

fn main() {
    CxxQtBuilder::new_qml_module(
        QmlModule::new(QML_MODULE)
            // why: KeyboardModel is a QAbstractListModel, whose QML type qmllint finds in QtQml.Models
            .depend("QtQml.Models")
            .qml_files([
                "qml/Main.qml",
                "qml/KanataStatus.qml",
                "qml/KanataAction.qml",
                "qml/KanataBanners.qml",
                "qml/ChangesBanner.qml",
                "qml/MoreButton.qml",
                "qml/CheckRow.qml",
                "qml/SettingsPage.qml",
                "qml/GeometryImportDialog.qml",
                "qml/CheckState.qml",
                "qml/KeyboardPage.qml",
                "qml/KeyboardView.qml",
                "qml/Keycap.qml",
                "qml/KeyForm.qml",
                "qml/KeyPanel.qml",
                "qml/KeyPicker.qml",
                "qml/SetupPage.qml",
                "qml/TwoLines.qml",
                "qml/PresetsPage.qml",
                "qml/PresetSettingsPage.qml",
            ]),
    )
    .file("src/kanata.rs")
    .file("src/checks.rs")
    .file("src/geometry.rs")
    .file("src/settings.rs")
    .file("src/keyboard.rs")
    .file("src/layers.rs")
    .file("src/chords.rs")
    .file("src/key_edit.rs")
    .file("src/changes.rs")
    .file("src/identity.rs")
    .file("src/undo.rs")
    .file("src/presets.rs")
    .file("src/preset_settings.rs")
    .file("src/claims.rs")
    .file("src/words.rs")
    .file("src/platform.rs")
    .cpp_file("src/platform.cpp")
    .qt_module("Widgets")
    .qt_module("Quick")
    .qt_module("QuickControls2")
    .build();
}
