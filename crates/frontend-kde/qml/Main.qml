import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.marcosfarias.kanatagui

Kirigami.ApplicationWindow {
    id: root

    // True once the session said to quit, so closing the window then ends the app.
    property bool quitting: false
    // What the last start or stop reported when it failed.
    property string lastError: ""

    title: Words.appTitle
    visible: false
    width: Kirigami.Units.gridUnit * 50
    height: Kirigami.Units.gridUnit * 34

    onClosing: close => {
        if (!root.quitting) {
            close.accepted = false;
            kanata.windowClosed();
        }
    }

    Kanata {
        id: kanata

        onShowWindow: root.show()
        onFinished: error => root.lastError = error
        onConfirmQuit: note => {
            quitDialog.subtitle = note;
            quitDialog.open();
        }
        onQuit: code => {
            root.quitting = true;
            Qt.exit(code);
        }
    }

    Kirigami.PromptDialog {
        id: quitDialog

        title: Words.quitTitle
        standardButtons: Kirigami.Dialog.Ok | Kirigami.Dialog.Cancel
        onAccepted: kanata.quitConfirmed()
    }

    pageStack.initialPage: Kirigami.ScrollablePage {
        title: Words.appTitle

        actions: [
            Kirigami.Action {
                text: kanata.restarts ? Words.restart : Words.start
                icon.name: kanata.restarts ? "view-refresh" : "media-playback-start"
                enabled: kanata.canStart
                onTriggered: kanata.start()
            },
            Kirigami.Action {
                text: Words.stop
                icon.name: "media-playback-stop"
                enabled: kanata.canStop
                onTriggered: kanata.stop()
            }
        ]

        ColumnLayout {
            spacing: Kirigami.Units.largeSpacing

            Kirigami.InlineMessage {
                Layout.fillWidth: true
                type: Kirigami.MessageType.Error
                visible: root.lastError.length > 0
                text: root.lastError
                showCloseButton: true
                onVisibleChanged: {
                    if (!visible) {
                        root.lastError = "";
                    }
                }
            }

            Kirigami.InlineMessage {
                Layout.fillWidth: true
                type: Kirigami.MessageType.Error
                visible: kanata.failure.length > 0
                text: kanata.failure
            }

            Kirigami.FormLayout {
                Layout.fillWidth: true

                Controls.Label {
                    Kirigami.FormData.label: Words.labelKanata
                    text: kanata.unitText
                }

                Controls.Label {
                    Kirigami.FormData.label: Words.labelConnection
                    text: kanata.linkText
                }

                Controls.Label {
                    Kirigami.FormData.label: Words.labelLayer
                    text: kanata.layer
                }

                Controls.BusyIndicator {
                    Kirigami.FormData.label: Words.labelWorking
                    visible: kanata.busy
                    running: kanata.busy
                }
            }

            Kirigami.Heading {
                level: 4
                text: kanata.journalTitle
                visible: kanata.journal.length > 0
            }

            Controls.TextArea {
                Layout.fillWidth: true
                visible: kanata.journal.length > 0
                readOnly: true
                wrapMode: TextEdit.Wrap
                font.family: "monospace"
                text: kanata.journal
            }
        }
    }
}
