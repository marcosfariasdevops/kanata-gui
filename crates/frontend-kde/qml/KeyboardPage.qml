import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import dev.marcosfarias.kanatagui

// The main page: kanata's connection and its active layer, the keyboard with the active preset's actions on it, the
// changes made to it and, while an applied change runs on trial, the question to keep it.
Kirigami.ScrollablePage {
    id: page

    required property Kanata kanata
    // the keyboard view the session sends
    readonly property KeyboardModel keyboard: KeyboardModel {}
    // the preset's changes and the countdown of an applied one
    readonly property Changes changes: Changes {
        onTold: text => (page.Controls.ApplicationWindow.window as Kirigami.ApplicationWindow)?.showPassiveNotification(text)
    }

    title: Words.pageKeyboard

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        // a change on trial: Keep or Revert before the countdown reverts it
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            type: Kirigami.MessageType.Warning
            visible: page.changes.onTrial
            text: page.changes.message
            actions: [
                Kirigami.Action {
                    objectName: "keepChanges"
                    text: Words.keepChanges
                    icon.name: "dialog-ok"
                    enabled: page.changes.canKeep
                    onTriggered: page.changes.keep()
                },
                Kirigami.Action {
                    objectName: "revertChanges"
                    text: Words.revertChanges
                    icon.name: "edit-undo"
                    enabled: page.changes.canKeep
                    onTriggered: page.changes.revert()
                }
            ]
        }

        // kanata's way out, while a change on trial may have left the keyboard unusable
        Controls.Label {
            Layout.fillWidth: true
            visible: page.changes.onTrial
            text: Words.emergencyExit
            wrapMode: Text.Wrap
        }

        // changes kanata does not run yet
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            type: Kirigami.MessageType.Information
            visible: !page.changes.onTrial && page.changes.message !== ""
            text: page.changes.message
            actions: [
                Kirigami.Action {
                    objectName: "applyChanges"
                    text: Words.applyChanges
                    icon.name: "dialog-ok-apply"
                    enabled: page.changes.canApply
                    onTriggered: page.changes.apply()
                },
                Kirigami.Action {
                    objectName: "discardChanges"
                    text: Words.discardChanges
                    icon.name: "edit-delete-remove"
                    enabled: page.changes.canApply
                    onTriggered: page.changes.discard()
                }
            ]
        }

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
            id: board

            Layout.fillWidth: true
            keyboard: page.keyboard
            // the arrow keys can reach a key out of view, at a large font size or in a small window
            onKeyFocused: key => {
                const at = key.mapToItem(page.flickable.contentItem, 0, 0);
                page.ensureVisible(key, at.x - key.x, at.y - key.y);
            }
            onKeyActivated: key => {
                if (page.changes.editable) {
                    keyMenu.popup(key);
                }
            }
        }
    }

    // what can be done with the key focused last; the editor of every action is #19's
    Controls.Menu {
        id: keyMenu

        Controls.MenuItem {
            action: Controls.Action {
                objectName: "keyDisable"
                text: Words.keyDisable
                icon.name: "dialog-cancel"
                enabled: page.changes.editable && board.currentCode >= 0
                onTriggered: page.changes.disableKey(board.currentCode)
            }
        }

        Controls.MenuItem {
            action: Controls.Action {
                objectName: "keyReset"
                text: Words.keyReset
                icon.name: "edit-reset"
                enabled: page.changes.editable && board.currentCode >= 0
                onTriggered: page.changes.resetKey(board.currentCode)
            }
        }
    }
}
