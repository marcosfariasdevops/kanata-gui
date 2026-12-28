pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.marcosfarias.kanatagui

// The preset's changes under a page's toolbar.
ColumnLayout {
    id: banner

    required property Changes changes

    spacing: 0

    // a change on trial: Keep or Revert before the countdown reverts it
    Kirigami.InlineMessage {
        Layout.fillWidth: true
        position: Kirigami.InlineMessage.Position.Header
        type: Kirigami.MessageType.Warning
        visible: banner.changes.onTrial
        text: banner.changes.message
        actions: [
            Kirigami.Action {
                objectName: "keepChanges"
                text: Words.keepChanges
                icon.name: "dialog-ok"
                enabled: banner.changes.canKeep
                onTriggered: banner.changes.keep()
            },
            Kirigami.Action {
                objectName: "revertChanges"
                text: Words.revertChanges
                icon.name: "edit-undo"
                enabled: banner.changes.canKeep
                onTriggered: banner.changes.revert()
            }
        ]
    }

    // kanata's way out, while a change on trial may have left the keyboard unusable
    Controls.Label {
        Layout.fillWidth: true
        visible: banner.changes.onTrial
        padding: Kirigami.Units.largeSpacing
        text: Words.emergencyExit
        wrapMode: Text.Wrap
    }

    // changes kanata does not run yet; instantiate the message already visible. Revealing an existing InlineMessage
    // while the key form reflows can leave Union's header layout oscillating (the TapHold regression in #282).
    // Retain the loaded item when hidden: destroying its ActionToolBar can interrupt delegate incubation.
    Loader {
        Layout.fillWidth: true
        readonly property bool pending: !banner.changes.onTrial && banner.changes.message !== ""
        property bool loadedOnce: false
        active: pending || loadedOnce
        visible: pending
        onLoaded: loadedOnce = true

        sourceComponent: Kirigami.InlineMessage {
            position: Kirigami.InlineMessage.Position.Header
            type: Kirigami.MessageType.Information
            visible: true
            text: banner.changes.message
            actions: [
                Kirigami.Action {
                    objectName: "applyChanges"
                    text: Words.applyChanges
                    icon.name: "dialog-ok-apply"
                    enabled: banner.changes.canApply
                    onTriggered: banner.changes.apply()
                },
                Kirigami.Action {
                    objectName: "discardChanges"
                    text: Words.discardChanges
                    icon.name: "edit-delete-remove"
                    enabled: banner.changes.canApply
                    onTriggered: banner.changes.discard()
                }
            ]
        }
    }
}
