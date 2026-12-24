import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.kanatagui

// What every page says under its toolbar while something is wrong with kanata: why the unit failed, with its journal, what is
// wrong with the kanata program, and why the last start or stop failed.
ColumnLayout {
    id: banners

    required property KanataStatus kanata

    spacing: 0

    Kirigami.InlineMessage {
        Layout.fillWidth: true
        position: Kirigami.InlineMessage.Position.Header
        type: Kirigami.MessageType.Error
        visible: banners.kanata.failure.length > 0
        text: banners.kanata.failure
        actions: [
            Kirigami.Action {
                objectName: "showJournal"
                text: Words.showJournal
                icon.name: "view-list-text"
                visible: banners.kanata.journal.length > 0
                onTriggered: journalDialog.open()
            }
        ]
    }

    // the kanata program the app found: a broken installation, or another kanata used in its place
    Kirigami.InlineMessage {
        Layout.fillWidth: true
        position: Kirigami.InlineMessage.Position.Header
        type: banners.kanata.noticeIsError ? Kirigami.MessageType.Error : Kirigami.MessageType.Warning
        visible: banners.kanata.notice.length > 0
        text: banners.kanata.notice
    }

    Kirigami.InlineMessage {
        id: error

        Layout.fillWidth: true
        position: Kirigami.InlineMessage.Position.Header
        type: Kirigami.MessageType.Error
        visible: banners.kanata.lastError.length > 0
        text: banners.kanata.lastError
        showCloseButton: true
        // the close button hides the message by assignment: the error is cleared and the binding made again, so the
        // next one shows
        onVisibleChanged: {
            if (!error.visible && banners.visible) {
                banners.kanata.lastError = "";
                error.visible = Qt.binding(() => banners.kanata.lastError.length > 0);
            }
        }
    }

    // the journal's last lines of a unit that failed, as systemd wrote them
    KirigamiDialogs.Dialog {
        id: journalDialog

        title: banners.kanata.journalTitle
        standardButtons: KirigamiDialogs.Dialog.Close
        preferredWidth: Kirigami.Units.gridUnit * 36

        Controls.TextArea {
            readOnly: true
            wrapMode: TextEdit.Wrap
            textFormat: TextEdit.PlainText
            font: Kirigami.Theme.fixedWidthFont
            text: banners.kanata.journal
            Accessible.name: banners.kanata.journalTitle
        }
    }
}
