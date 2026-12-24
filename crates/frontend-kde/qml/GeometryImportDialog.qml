pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import QtQuick.Dialogs as Dialogs
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.kanatagui

// The import of a keyboard geometry (#46): a file (a keyboard-layout-editor JSON or a QMK info.json), then each key's code
// picked from a list, then a name. What a file may hold and what a refusal says are the session's; this draws the steps.
KirigamiDialogs.Dialog {
    id: dialog

    // the kanata name picked for each key, "" for none; the delegates read and write it
    property var picked: []
    // what the list offers: no code, then every kanata name
    readonly property var options: [""].concat(geometry.codeNames)

    objectName: "geometryImportDialog"
    title: Words.importKeyboardTitle
    padding: Kirigami.Units.largeSpacing
    preferredWidth: Kirigami.Units.gridUnit * 36
    standardButtons: KirigamiDialogs.Dialog.Cancel
    customFooterActions: [
        Kirigami.Action {
            objectName: "saveKeyboard"
            text: Words.saveKeyboard
            icon.name: "document-save"
            enabled: geometry.ready && nameField.text !== ""
            onTriggered: geometry.save(nameField.text, dialog.picked.join("\n"))
        }
    ]
    onClosed: geometry.reset()

    GeometryImport {
        id: geometry

        onReadyChanged: {
            if (ready) {
                const names = [];
                for (let i = 0; i < suggested.length; i++) {
                    names.push(suggested[i]);
                }
                dialog.picked = names;
                nameField.text = boardName;
            }
        }
        onSavedChanged: {
            if (saved) {
                dialog.close();
            }
        }
    }

    Dialogs.FileDialog {
        id: fileDialog

        title: Words.keyboardFileTitle
        fileMode: Dialogs.FileDialog.OpenFile
        nameFilters: [Words.filterKeyboardFile]
        onAccepted: geometry.openFile(fileDialog.selectedFile, "")
    }

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        Kirigami.InlineMessage {
            objectName: "geometryRefusal"
            Layout.fillWidth: true
            type: Kirigami.MessageType.Error
            visible: geometry.refusal !== ""
            text: geometry.refusal
        }

        // the first step: the file
        ColumnLayout {
            Layout.fillWidth: true
            visible: !geometry.ready
            spacing: Kirigami.Units.smallSpacing

            Controls.Label {
                Layout.fillWidth: true
                text: Words.keyboardChooseIntro
                wrapMode: Text.Wrap
            }

            Controls.Button {
                objectName: "chooseKeyboardFile"
                text: Words.chooseKeyboardFile
                icon.name: "document-open"
                onClicked: fileDialog.open()
            }

            // a QMK file with several layouts asks which
            RowLayout {
                visible: geometry.choices.length > 0
                spacing: Kirigami.Units.smallSpacing

                Controls.Label {
                    text: Words.labelKeyboardLayout
                }

                Controls.ComboBox {
                    id: layoutChoice

                    objectName: "keyboardLayoutChoice"
                    Accessible.name: Words.labelKeyboardLayout
                    model: geometry.choices
                    onActivated: index => geometry.choose(geometry.choices[index])
                }
            }
        }

        // the second step: each key's code, and a name
        ColumnLayout {
            Layout.fillWidth: true
            visible: geometry.ready
            spacing: Kirigami.Units.smallSpacing

            Controls.Label {
                Layout.fillWidth: true
                text: Words.keyboardAssignIntro
                wrapMode: Text.Wrap
            }

            Kirigami.FormLayout {
                Layout.fillWidth: true

                Controls.TextField {
                    id: nameField

                    objectName: "keyboardName"
                    Kirigami.FormData.label: Words.labelKeyboardName
                    Accessible.name: Words.labelKeyboardName
                }
            }

            ListView {
                id: keys

                objectName: "keyboardKeys"
                Layout.fillWidth: true
                Layout.preferredHeight: Kirigami.Units.gridUnit * 18
                clip: true
                model: geometry.keyLabels
                reuseItems: false
                Controls.ScrollBar.vertical: Controls.ScrollBar {}

                delegate: RowLayout {
                    id: row

                    required property int index
                    required property string modelData

                    width: ListView.view.width
                    spacing: Kirigami.Units.largeSpacing

                    Controls.Label {
                        Layout.fillWidth: true
                        text: row.modelData
                        elide: Text.ElideRight
                    }

                    Controls.ComboBox {
                        Accessible.name: row.modelData
                        model: dialog.options
                        displayText: currentIndex > 0 ? currentText : Words.noKeyCode
                        currentIndex: Math.max(0, dialog.options.indexOf(dialog.picked[row.index]))
                        onActivated: index => dialog.picked[row.index] = dialog.options[index]
                    }
                }
            }
        }
    }
}
