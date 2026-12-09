pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.kanatagui

// The main page: kanata's connection and its active layer, the tabs of the active preset's layers with what can be done
// with the shown one, the keyboard with that layer's actions on it, the changes made to it and, while an applied change
// runs on trial, the question to keep it.
Kirigami.ScrollablePage {
    id: page

    required property Kanata kanata
    // the keyboard view the session sends
    readonly property KeyboardModel keyboard: KeyboardModel {}
    // the tabs of the active preset's layers
    readonly property LayersModel layers: LayersModel {
        // a refused name is told in its dialog
        onRefused: text => {
            if (!nameDialog.opened) {
                (page.Controls.ApplicationWindow.window as Kirigami.ApplicationWindow)?.showPassiveNotification(text);
            }
        }
    }
    // the key edit panel's state
    readonly property KeyEditor editor: KeyEditor {}
    // the keyboards with a preset of their own, whose kanata the page can show (#45)
    readonly property ClaimsModel claims: ClaimsModel {}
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

        // why the session did not show another keyboard's kanata
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            type: Kirigami.MessageType.Error
            visible: page.claims.refusal !== ""
            text: page.claims.refusal
        }

        Kirigami.FormLayout {
            Layout.fillWidth: true

            // the kanata the page shows, while a keyboard has a preset of its own: the default one, or a keyboard's
            Controls.ComboBox {
                id: shownInstance

                objectName: "shownInstance"
                Kirigami.FormData.label: Words.labelShownInstance
                visible: page.claims.instanceNames.length > 0
                enabled: !page.claims.busy
                Accessible.name: Words.labelShownInstance
                model: page.claims.instanceNames
                currentIndex: page.claims.shownIndex
                onActivated: index => {
                    page.claims.show(index);
                    // the session decides: until it shows the kanata, the box shows the one shown
                    shownInstance.currentIndex = Qt.binding(() => page.claims.shownIndex);
                }
            }

            Controls.Label {
                Kirigami.FormData.label: Words.labelConnection
                text: page.kanata.linkText
            }

            Controls.Label {
                Kirigami.FormData.label: Words.labelLayer
                text: page.kanata.layer
            }
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            type: Kirigami.MessageType.Information
            text: page.keyboard.note
            visible: page.keyboard.note !== ""
        }

        // the source of the layer kanata is on, while it runs a text preset: read-only text, not drawn on keys
        ColumnLayout {
            Layout.fillWidth: true
            visible: page.kanata.layerText !== ""
            spacing: Kirigami.Units.smallSpacing

            Kirigami.Heading {
                Layout.fillWidth: true
                level: 4
                text: page.kanata.layerTextTitle
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
            }

            Controls.TextArea {
                Layout.fillWidth: true
                objectName: "layerText"
                readOnly: true
                text: page.kanata.layerText
                textFormat: TextEdit.PlainText
                wrapMode: TextEdit.NoWrap
                font: Kirigami.Theme.fixedWidthFont
                Accessible.name: page.kanata.layerTextTitle
            }
        }

        // the layers: a tab each, the base layer first. A tab picked by a click or the arrow keys asks the session to show
        // its layer; the session's shown layer is the tab the bar shows.
        Controls.TabBar {
            id: tabs

            Layout.fillWidth: true
            visible: page.layers.count > 0
            currentIndex: page.layers.current
            Accessible.name: Words.layers
            onCurrentIndexChanged: {
                if (tabs.currentIndex >= 0 && tabs.currentIndex !== page.layers.current) {
                    page.layers.showAt(tabs.currentIndex);
                }
            }

            Repeater {
                model: page.layers

                delegate: Controls.TabButton {
                    id: tab

                    required property string name
                    // kanata is on this layer, and the preset shown is what kanata runs
                    required property bool active

                    text: tab.name
                    width: tab.implicitWidth
                    icon.name: tab.active ? "media-playback-start" : ""
                    font.bold: tab.active
                    Accessible.description: tab.active ? Words.layerActive : ""
                    Controls.ToolTip.visible: tab.active && tab.hovered
                    Controls.ToolTip.text: Words.layerActive
                }
            }
        }

        // picking a tab breaks the binding of currentIndex, and new tabs reset it: the session's shown layer sets it again
        Connections {
            target: page.layers

            function onCurrentChanged() {
                tabs.currentIndex = page.layers.current;
            }

            function onModelReset() {
                tabs.currentIndex = page.layers.current;
            }
        }

        Kirigami.ActionToolBar {
            Layout.fillWidth: true
            visible: page.layers.count > 0
            actions: [
                Kirigami.Action {
                    objectName: "addLayer"
                    text: Words.addLayer
                    icon.name: "list-add"
                    enabled: page.changes.editable
                    onTriggered: nameDialog.ask(false)
                },
                Kirigami.Action {
                    objectName: "renameLayer"
                    text: Words.renameLayer
                    icon.name: "edit-rename"
                    enabled: page.changes.editable && page.layers.currentId >= 0
                    onTriggered: nameDialog.ask(true)
                },
                Kirigami.Action {
                    objectName: "moveLayerLeft"
                    text: Words.moveLayerLeft
                    icon.name: "go-previous"
                    enabled: page.changes.editable && page.layers.moveLeftTo >= 0
                    onTriggered: page.layers.moveTo(page.layers.currentId, page.layers.moveLeftTo)
                },
                Kirigami.Action {
                    objectName: "moveLayerRight"
                    text: Words.moveLayerRight
                    icon.name: "go-next"
                    enabled: page.changes.editable && page.layers.moveRightTo >= 0
                    onTriggered: page.layers.moveTo(page.layers.currentId, page.layers.moveRightTo)
                },
                Kirigami.Action {
                    objectName: "deleteLayer"
                    text: Words.deleteLayer
                    icon.name: "edit-delete"
                    enabled: page.changes.editable && page.layers.deletable
                    onTriggered: {
                        if (page.layers.deleteQuestion !== "") {
                            deleteDialog.open();
                        } else {
                            page.layers.remove(page.layers.currentId);
                        }
                    }
                }
            ]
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
                if (page.changes.editable && page.editor.openKey((key as Keycap)?.code ?? -1)) {
                    keyDialog.open();
                }
            }
        }
    }

    // the key edit panel on the key activated last
    KeyEditDialog {
        id: keyDialog

        editor: page.editor
        keyboard: page.keyboard
        // the focus goes back to the key the panel changed
        onClosed: board.focusKey(board.current)
    }

    // the name of a new layer, or the shown one's new name. The dialog stays open until the session takes the name: a name
    // it refuses is told in the dialog, with the typed text kept (#192).
    KirigamiDialogs.PromptDialog {
        id: nameDialog

        property bool renaming: false
        // the name was sent and the session has not answered yet
        property bool waiting: false

        function ask(rename: bool) {
            renaming = rename;
            waiting = false;
            refusal.text = "";
            nameField.text = rename ? page.layers.currentName : "";
            open();
            nameField.forceActiveFocus();
        }

        function send() {
            refusal.text = "";
            waiting = true;
            if (renaming) {
                page.layers.rename(page.layers.currentId, nameField.text);
            } else {
                page.layers.add(nameField.text);
            }
        }

        title: renaming ? Words.renameLayerTitle : Words.addLayerTitle
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                objectName: "layerNameOk"
                text: nameDialog.renaming ? Words.renameLayerConfirm : Words.addLayerConfirm
                icon.name: "dialog-ok"
                onTriggered: nameDialog.send()
            }
        ]
        onClosed: waiting = false

        ColumnLayout {
            Kirigami.InlineMessage {
                id: refusal

                Layout.fillWidth: true
                type: Kirigami.MessageType.Error
                visible: refusal.text !== ""
            }

            Controls.TextField {
                id: nameField

                Layout.fillWidth: true
                Accessible.name: Words.layerNameField
                placeholderText: Words.layerNameField
                onAccepted: nameDialog.send()
            }
        }
    }

    // the session took the name: the new layer is shown, or the shown one has its new name
    Connections {
        target: page.layers

        function onCurrentNameChanged() {
            if (nameDialog.waiting) {
                nameDialog.close();
            }
        }

        function onRefused(text: string) {
            if (nameDialog.waiting) {
                nameDialog.waiting = false;
                refusal.text = text;
            }
        }
    }

    // keys point at the shown layer: delete it and reset them, or cancel
    KirigamiDialogs.PromptDialog {
        id: deleteDialog

        title: Words.deleteLayerTitle
        subtitle: page.layers.deleteQuestion
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                objectName: "deleteLayerConfirmed"
                text: Words.deleteLayerConfirm
                icon.name: "edit-delete"
                onTriggered: {
                    deleteDialog.close();
                    page.layers.remove(page.layers.currentId);
                }
            }
        ]
    }
}
