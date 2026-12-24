pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.kanatagui

// The main page: the tabs of the active preset's layers with what can be done with the shown one, the keyboard with that layer's
// actions on it, the changes made to it and, while an applied change runs on trial, the question to keep it.
Kirigami.ScrollablePage {
    id: page

    required property KanataStatus kanata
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
    // the preset's changes and the countdown of an applied one
    readonly property Changes changes: Changes {
        onTold: text => (page.Controls.ApplicationWindow.window as Kirigami.ApplicationWindow)?.showPassiveNotification(text)
    }

    title: Words.pageKeyboard

    actions: [
        KanataAction {
            kanata: page.kanata
        }
    ]

    header: ColumnLayout {
        spacing: 0

        KanataBanners {
            Layout.fillWidth: true
            kanata: page.kanata
        }

        ChangesBanner {
            Layout.fillWidth: true
            changes: page.changes
        }

        // the layers: a tab each, the base layer first, then the button that adds one and the menu of the shown one. A tab
        // picked by a click or the arrow keys asks the session to show its layer; the session's shown layer is the tab the bar
        // shows.
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.smallSpacing
            Layout.rightMargin: Kirigami.Units.smallSpacing
            Layout.topMargin: Kirigami.Units.smallSpacing
            visible: page.layers.count > 0
            spacing: Kirigami.Units.smallSpacing

            Controls.TabBar {
                id: tabs

                Layout.fillWidth: true
                // as wide as its tabs, so that the button that adds one follows the last
                Layout.maximumWidth: implicitWidth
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

            Controls.ToolButton {
                display: Controls.AbstractButton.IconOnly
                action: Kirigami.Action {
                    objectName: "addLayer"
                    text: Words.addLayer
                    icon.name: "list-add"
                    enabled: page.changes.editable
                    onTriggered: nameDialog.ask(false)
                }
                Controls.ToolTip.text: text
                Controls.ToolTip.visible: hovered
                Controls.ToolTip.delay: Kirigami.Units.toolTipDelay
            }

            Item {
                Layout.fillWidth: true
            }

            MoreButton {
                objectName: "layerMenu"
                enabled: page.changes.editable && page.layers.currentId >= 0

                Controls.MenuItem {
                    objectName: "renameLayer"
                    text: Words.renameLayer
                    icon.name: "edit-rename"
                    onTriggered: nameDialog.ask(true)
                }

                Controls.MenuItem {
                    objectName: "moveLayerLeft"
                    text: Words.moveLayerLeft
                    icon.name: "go-previous"
                    enabled: page.layers.moveLeftTo >= 0
                    onTriggered: page.layers.moveTo(page.layers.currentId, page.layers.moveLeftTo)
                }

                Controls.MenuItem {
                    objectName: "moveLayerRight"
                    text: Words.moveLayerRight
                    icon.name: "go-next"
                    enabled: page.layers.moveRightTo >= 0
                    onTriggered: page.layers.moveTo(page.layers.currentId, page.layers.moveRightTo)
                }

                Controls.MenuSeparator {}

                Controls.MenuItem {
                    objectName: "deleteLayer"
                    text: Words.deleteLayer
                    icon.name: "edit-delete"
                    enabled: page.layers.deletable
                    onTriggered: {
                        if (page.layers.deleteQuestion !== "") {
                            deleteDialog.open();
                        } else {
                            page.layers.remove(page.layers.currentId);
                        }
                    }
                }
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

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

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

        maximumWidth: Kirigami.Units.gridUnit * 25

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

        maximumWidth: Kirigami.Units.gridUnit * 25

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
