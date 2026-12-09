import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.marcosfarias.kanatagui

// kanata's state over every page: the unit's state with Start (or Restart) and Stop, why the unit failed with its journal,
// and why the last start or stop failed. The state follows the session's events; nothing here asks.
ColumnLayout {
    id: header

    required property Kanata kanata
    // What the last start or stop reported when it failed; empty when it worked.
    property string lastError: ""

    // The user asked for the journal's last lines.
    signal journalRequested

    spacing: 0

    Controls.ToolBar {
        Layout.fillWidth: true
        position: Controls.ToolBar.Header

        RowLayout {
            anchors.fill: parent
            spacing: Kirigami.Units.smallSpacing

            Kirigami.Icon {
                Layout.leftMargin: Kirigami.Units.smallSpacing
                implicitWidth: Kirigami.Units.iconSizes.smallMedium
                implicitHeight: Kirigami.Units.iconSizes.smallMedium
                source: header.kanata.unitIcon
                visible: !header.kanata.busy
                // the unit's state beside it says the same
                Accessible.ignored: true
            }

            Controls.BusyIndicator {
                Layout.leftMargin: Kirigami.Units.smallSpacing
                implicitWidth: Kirigami.Units.iconSizes.smallMedium
                implicitHeight: Kirigami.Units.iconSizes.smallMedium
                padding: 0
                running: header.kanata.busy
                visible: header.kanata.busy
                Accessible.name: Words.labelWorking
            }

            Controls.Label {
                text: Words.labelKanata
            }

            Controls.Label {
                Layout.fillWidth: true
                text: header.kanata.unitText
                elide: Text.ElideRight
                font.bold: true
            }

            Controls.ToolButton {
                display: Controls.AbstractButton.TextBesideIcon
                action: Kirigami.Action {
                    objectName: "start"
                    text: header.kanata.restarts ? Words.restart : Words.start
                    icon.name: header.kanata.restarts ? "view-refresh" : "media-playback-start"
                    enabled: header.kanata.canStart
                    onTriggered: header.kanata.start()
                }
            }

            Controls.ToolButton {
                display: Controls.AbstractButton.TextBesideIcon
                action: Kirigami.Action {
                    objectName: "stop"
                    text: Words.stop
                    icon.name: "media-playback-stop"
                    enabled: header.kanata.canStop
                    onTriggered: header.kanata.stop()
                }
            }
        }
    }

    Kirigami.InlineMessage {
        Layout.fillWidth: true
        position: Kirigami.InlineMessage.Position.Header
        type: Kirigami.MessageType.Error
        visible: header.kanata.failure.length > 0
        text: header.kanata.failure
        actions: [
            Kirigami.Action {
                objectName: "showJournal"
                text: Words.showJournal
                icon.name: "view-list-text"
                visible: header.kanata.journal.length > 0
                onTriggered: header.journalRequested()
            }
        ]
    }

    // the kanata program the app found: a broken installation, or another kanata used in its place
    Kirigami.InlineMessage {
        Layout.fillWidth: true
        position: Kirigami.InlineMessage.Position.Header
        type: header.kanata.noticeIsError ? Kirigami.MessageType.Error : Kirigami.MessageType.Warning
        visible: header.kanata.notice.length > 0
        text: header.kanata.notice
    }

    Kirigami.InlineMessage {
        Layout.fillWidth: true
        position: Kirigami.InlineMessage.Position.Header
        type: Kirigami.MessageType.Error
        visible: header.lastError.length > 0
        text: header.lastError
        showCloseButton: true
        // the close button hides the message by assignment: the error is cleared and the binding made again, so the
        // next one shows
        onVisibleChanged: {
            if (!visible) {
                header.lastError = "";
                visible = Qt.binding(() => header.lastError.length > 0);
            }
        }
    }
}
