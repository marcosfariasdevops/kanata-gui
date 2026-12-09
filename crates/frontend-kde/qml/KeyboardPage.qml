import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import dev.marcosfarias.kanatagui

// The main page: kanata's connection and its active layer, and the keyboard with the active preset's actions on it.
Kirigami.ScrollablePage {
    id: page

    required property Kanata kanata
    // the keyboard view the session sends
    readonly property KeyboardModel keyboard: KeyboardModel {}

    title: Words.pageKeyboard

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        Kirigami.FormLayout {
            Layout.fillWidth: true

            Controls.Label {
                Kirigami.FormData.label: Words.labelConnection
                text: page.kanata.linkText
            }

            Controls.Label {
                Kirigami.FormData.label: Words.labelLayer
                text: page.kanata.layer
            }

            Controls.Label {
                Kirigami.FormData.label: Words.labelShownLayer
                text: page.keyboard.shownLayer
                visible: page.keyboard.shownLayer !== ""
            }
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            type: Kirigami.MessageType.Information
            text: page.keyboard.note
            visible: page.keyboard.note !== ""
        }

        KeyboardView {
            Layout.fillWidth: true
            keyboard: page.keyboard
            // the arrow keys can reach a key out of view, at a large font size or in a small window
            onKeyFocused: key => {
                const at = key.mapToItem(page.flickable.contentItem, 0, 0);
                page.ensureVisible(key, at.x - key.x, at.y - key.y);
            }
        }
    }
}
