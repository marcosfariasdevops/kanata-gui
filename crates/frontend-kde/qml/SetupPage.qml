import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.kanatagui

// The keyboard access, and the way back from it: undoing the setup takes kanata's service and the account's membership of
// the input and uinput groups out, after a question that says what it does and offers to delete the presets and settings
// too (they are kept by default).
Kirigami.ScrollablePage {
    id: page

    // what the session says of the keyboard access and of the last undo
    readonly property SetupUndo setup: SetupUndo {}

    title: Words.pageSetup

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            type: Kirigami.MessageType.Information
            text: page.setup.accessText
            visible: page.setup.accessText !== ""
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            type: page.setup.resultIsError ? Kirigami.MessageType.Error : Kirigami.MessageType.Positive
            text: page.setup.result
            visible: page.setup.result !== ""
        }

        Controls.Button {
            Layout.alignment: Qt.AlignLeft
            action: Kirigami.Action {
                objectName: "undoSetup"
                text: Words.undoButton
                icon.name: "edit-undo"
                enabled: !page.setup.busy
                onTriggered: undoDialog.open()
            }
        }
    }

    KirigamiDialogs.PromptDialog {
        id: undoDialog

        title: Words.undoTitle
        subtitle: Words.undoQuestion
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                objectName: "undoConfirmed"
                text: Words.undoConfirm
                icon.name: "edit-undo"
                onTriggered: {
                    undoDialog.close();
                    page.setup.undo(deleteData.checked);
                    // the next question starts from the default again
                    deleteData.checked = false;
                }
            }
        ]

        Controls.CheckBox {
            id: deleteData

            text: Words.undoDeleteData
            checked: false
        }
    }
}
