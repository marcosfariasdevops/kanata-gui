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

    function unitText(unit: string): string {
        switch (unit) {
        case "unreachable":
            return "systemd cannot be reached";
        case "notInstalled":
            return "Never started";
        case "broken":
            return "The unit cannot be used";
        case "starting":
            return "Starting";
        case "running":
            return "Running";
        case "stopping":
            return "Stopping";
        case "stopped":
            return "Stopped";
        case "failed":
            return "Failed";
        default:
            return "Checking…";
        }
    }

    function linkText(link: string, version: string): string {
        switch (link) {
        case "connecting":
            return "Connecting…";
        case "connected":
            return "Connected to kanata " + version;
        case "lost":
            return "Lost, reconnecting…";
        case "foreign":
            return version.length > 0 ? "kanata " + version + " is not supported" : "Another program uses kanata's port";
        default:
            return "Not connected";
        }
    }

    title: "Kanata"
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
            quitDialog.subtitle = note === "keepsRunning" ? "kanata keeps remapping the keyboard after the app quits. Stop it first to get the keyboard back as it was." : "kanata may keep remapping the keyboard after the app quits.";
            quitDialog.open();
        }
        onQuit: code => {
            root.quitting = true;
            Qt.exit(code);
        }
    }

    Kirigami.PromptDialog {
        id: quitDialog

        title: "Quit Kanata?"
        standardButtons: Kirigami.Dialog.Ok | Kirigami.Dialog.Cancel
        onAccepted: kanata.quitConfirmed()
    }

    pageStack.initialPage: Kirigami.ScrollablePage {
        title: "Kanata"

        actions: [
            Kirigami.Action {
                text: kanata.restarts ? "Restart" : "Start"
                icon.name: kanata.restarts ? "view-refresh" : "media-playback-start"
                enabled: kanata.canStart
                onTriggered: kanata.start()
            },
            Kirigami.Action {
                text: "Stop"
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
                    Kirigami.FormData.label: "kanata:"
                    text: root.unitText(kanata.unit)
                }

                Controls.Label {
                    Kirigami.FormData.label: "Connection:"
                    text: root.linkText(kanata.link, kanata.version)
                }

                Controls.Label {
                    Kirigami.FormData.label: "Layer:"
                    text: kanata.layer.length > 0 ? kanata.layer : "—"
                }

                Controls.BusyIndicator {
                    Kirigami.FormData.label: "Working:"
                    visible: kanata.busy
                    running: kanata.busy
                }
            }

            Kirigami.Heading {
                level: 4
                text: "Journal"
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
