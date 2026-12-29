pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.kanatagui

// The main page: the tabs of the active preset's layers with what can be done with the shown one, the keyboard with that layer's
// actions on it, the panel on the key being changed, the changes made to the preset and, while an applied change runs on trial, the
// question to keep it. The panel is under the keyboard, beside it where the page is wide, and over it from the bottom where it is
// small.
Kirigami.Page {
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
    // the key edit panel's state, and the keys of a new chord while they are picked
    readonly property KeyEditor editor: KeyEditor {}
    // the active preset's chords (#43)
    readonly property ChordsModel chords: ChordsModel {
        onRefused: text => (page.Controls.ApplicationWindow.window as Kirigami.ApplicationWindow)?.showPassiveNotification(text)
    }
    // the keyboards with a preset of their own, whose kanata the page can show (#45)
    readonly property ClaimsModel claims: ClaimsModel {}
    // the preset's changes and the countdown of an applied one
    readonly property Changes changes: Changes {
        onTold: text => (page.Controls.ApplicationWindow.window as Kirigami.ApplicationWindow)?.showPassiveNotification(text)
    }

    readonly property bool beside: page.width >= Kirigami.Units.gridUnit * 60
    readonly property bool small: !page.beside && (page.width < Kirigami.Units.gridUnit * 34 || page.height < Kirigami.Units.gridUnit * 24)

    title: Words.pageKeyboard
    padding: 0

    // the panel opens over the keyboard, or goes back into the page, as the page's size says
    function placePanel() {
        if (page.small && page.editor.opened) {
            sheet.open();
        } else {
            sheet.close();
        }
    }

    // the panel opened on a key takes the focus
    function focusPanel() {
        const panel = (page.small ? over.item : under.item) as KeyPanel;
        panel?.focusFirst(Qt.TabFocusReason);
    }

    onSmallChanged: page.placePanel()

    Connections {
        target: page.editor

        function onOpenedChanged() {
            page.placePanel();
            if (!page.editor.opened) {
                // the focus goes back to the key the panel changed
                board.focusKey(board.current);
            }
        }
    }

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

            Loader {
                Layout.fillWidth: true
                // as wide as the loaded tabs, so that the button that adds one follows the last
                Layout.maximumWidth: implicitWidth
                // The desktop style reads the first tab's height, even in an empty model.
                active: page.layers.count > 0 && !page.layers.resetting

                sourceComponent: Controls.TabBar {
                    id: tabs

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

                            required property int index
                            required property string name
                            // kanata is on this layer, and the preset shown is what kanata runs
                            required property bool active

                            objectName: `layerTab${tab.index}`
                            text: tab.name
                            width: tab.implicitWidth
                            icon.name: tab.active ? "media-playback-start" : ""
                            font.bold: tab.active
                            Accessible.description: tab.active ? Words.layerActive : ""
                            Controls.ToolTip.visible: tab.active && tab.hovered
                            Controls.ToolTip.text: Words.layerActive
                        }
                    }

                    // Picking a tab breaks the binding of currentIndex: the session's shown layer sets it again.
                    Connections {
                        target: page.layers

                        function onCurrentChanged() {
                            tabs.currentIndex = page.layers.current;
                        }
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

    GridLayout {
        anchors.fill: parent
        columns: page.beside ? 2 : 1
        columnSpacing: 0
        rowSpacing: 0

        Controls.ScrollView {
            id: scroll

            // scrolls the least that shows `item`: the arrow keys can reach a key out of view, at a large font size or in a small
            // window
            function reveal(item: Item) {
                const view = scroll.contentItem as Flickable;
                if (view) {
                    const y = item.mapToItem(view.contentItem, 0, 0).y;
                    view.contentY = Math.max(Math.min(view.contentY, y), y + item.height - view.height);
                }
            }

            Layout.fillWidth: true
            Layout.fillHeight: true
            // the panel under the keyboard has the rest of the page
            Layout.maximumHeight: under.active && !page.beside ? scroll.implicitHeight : -1
            contentWidth: availableWidth
            contentHeight: parts.implicitHeight + 2 * parts.y
            Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff

            ColumnLayout {
                id: parts

                x: Kirigami.Units.gridUnit
                y: Kirigami.Units.gridUnit
                width: scroll.availableWidth - 2 * parts.x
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
                    editedCode: page.editor.code
                    onKeyFocused: key => scroll.reveal(key)
                    onKeyActivated: key => {
                        const code = (key as Keycap)?.code ?? -1;
                        if (page.editor.picking) {
                            page.editor.clickKey(code);
                        } else if (page.changes.editable && page.editor.openKey(code)) {
                            page.focusPanel();
                        }
                    }
                }

                // the preset's chords (#43): keys pressed together, the preset's and not a layer's
                ColumnLayout {
                    Layout.fillWidth: true
                    visible: page.chords.shown
                    spacing: Kirigami.Units.smallSpacing

                    Kirigami.Heading {
                        Layout.fillWidth: true
                        level: 3
                        text: page.chords.heading
                        wrapMode: Text.Wrap
                    }

                    Controls.Label {
                        Layout.fillWidth: true
                        text: page.chords.intro
                        wrapMode: Text.Wrap
                    }

                    // the keys of a new chord are clicked on the keyboard above
                    Kirigami.InlineMessage {
                        Layout.fillWidth: true
                        type: Kirigami.MessageType.Information
                        visible: page.editor.picking
                        text: page.editor.pickingSequence ? page.chords.sequencePickIntro : page.chords.pickIntro
                        actions: [
                            Kirigami.Action {
                                objectName: "chordPickDone"
                                text: page.chords.pickNext
                                icon.name: "go-next"
                                enabled: page.editor.pickReady
                                onTriggered: {
                                    if (page.editor.pickDone()) {
                                        page.focusPanel();
                                    }
                                }
                            },
                            Kirigami.Action {
                                objectName: "chordPickCancel"
                                text: page.chords.cancelPick
                                icon.name: "dialog-cancel"
                                onTriggered: page.editor.cancelPick()
                            }
                        ]
                    }

                    Controls.Label {
                        Layout.fillWidth: true
                        objectName: "chordPicked"
                        visible: page.editor.picking
                        text: page.editor.picked
                        font.bold: true
                        wrapMode: Text.Wrap
                    }

                    Controls.Button {
                        objectName: "addChord"
                        text: page.chords.addText
                        icon.name: "list-add"
                        enabled: page.changes.editable && !page.editor.picking
                        onClicked: page.editor.startChord()
                    }

                    Controls.Label {
                        Layout.fillWidth: true
                        visible: page.chords.count === 0 && !page.editor.picking
                        text: page.chords.empty
                        wrapMode: Text.Wrap
                    }

                    Repeater {
                        model: page.chords

                        delegate: ColumnLayout {
                            id: chordRow

                            required property int index
                            required property string keys
                            required property string action
                            required property string warning
                            required property int timeout
                            required property int release
                            // a bit per layer the chord is on
                            required property int layers

                            Layout.fillWidth: true
                            spacing: Kirigami.Units.smallSpacing

                            Kirigami.Separator {
                                Layout.fillWidth: true
                            }

                            RowLayout {
                                Layout.fillWidth: true

                                Controls.Label {
                                    text: chordRow.keys
                                    font.bold: true
                                }

                                Controls.Label {
                                    Layout.fillWidth: true
                                    text: chordRow.action
                                    elide: Text.ElideRight
                                }

                                Controls.Button {
                                    objectName: "editChord"
                                    text: page.chords.editText
                                    icon.name: "document-edit"
                                    enabled: page.changes.editable && !page.editor.picking
                                    onClicked: {
                                        if (page.editor.openChord(chordRow.index)) {
                                            page.focusPanel();
                                        }
                                    }
                                }

                                Controls.Button {
                                    objectName: "removeChord"
                                    text: page.chords.removeText
                                    icon.name: "edit-delete"
                                    enabled: page.changes.editable && !page.editor.picking
                                    onClicked: page.chords.remove(chordRow.index)
                                }
                            }

                            Kirigami.InlineMessage {
                                Layout.fillWidth: true
                                type: Kirigami.MessageType.Warning
                                visible: chordRow.warning !== ""
                                text: chordRow.warning
                            }

                            Kirigami.FormLayout {
                                Layout.fillWidth: true

                                Controls.SpinBox {
                                    Kirigami.FormData.label: page.chords.labelTimeout
                                    objectName: "chordTimeout"
                                    from: 1
                                    to: 65535
                                    editable: true
                                    value: chordRow.timeout
                                    enabled: page.changes.editable
                                    onValueModified: page.chords.setTimeout(chordRow.index, value)
                                }

                                Controls.ComboBox {
                                    Kirigami.FormData.label: page.chords.labelRelease
                                    objectName: "chordRelease"
                                    model: page.chords.releaseNames
                                    currentIndex: chordRow.release
                                    enabled: page.changes.editable
                                    onActivated: at => page.chords.setRelease(chordRow.index, at)
                                }

                                Flow {
                                    Kirigami.FormData.label: page.chords.labelLayers
                                    Layout.fillWidth: true
                                    spacing: Kirigami.Units.smallSpacing

                                    Repeater {
                                        model: page.chords.layerNames

                                        delegate: Controls.CheckBox {
                                            id: layerBox

                                            required property int index
                                            required property string modelData

                                            text: layerBox.modelData
                                            checked: (chordRow.layers & (1 << layerBox.index)) !== 0
                                            enabled: page.changes.editable
                                            onToggled: page.chords.setLayerOn(chordRow.index, layerBox.index, layerBox.checked)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // the preset's leader sequences (#70): keys typed in order after the leader key
                ColumnLayout {
                    Layout.fillWidth: true
                    visible: page.chords.shown
                    spacing: Kirigami.Units.smallSpacing

                    Kirigami.Heading {
                        Layout.fillWidth: true
                        level: 3
                        text: page.chords.sequencesHeading
                        wrapMode: Text.Wrap
                    }

                    Controls.Label {
                        Layout.fillWidth: true
                        text: page.chords.sequencesIntro
                        wrapMode: Text.Wrap
                    }

                    Kirigami.InlineMessage {
                        Layout.fillWidth: true
                        type: Kirigami.MessageType.Warning
                        visible: page.chords.sequenceNote !== ""
                        text: page.chords.sequenceNote
                    }

                    Controls.Button {
                        objectName: "addSequence"
                        text: page.chords.addSequenceText
                        icon.name: "list-add"
                        enabled: page.changes.editable && !page.editor.picking
                        onClicked: page.editor.startSequence()
                    }

                    Controls.Label {
                        Layout.fillWidth: true
                        visible: page.chords.sequenceCount === 0
                        text: page.chords.sequencesEmpty
                        wrapMode: Text.Wrap
                    }

                    Repeater {
                        model: page.chords.sequenceKeys

                        delegate: RowLayout {
                            id: sequenceRow

                            required property int index
                            required property string modelData

                            Layout.fillWidth: true

                            Controls.Label {
                                text: sequenceRow.modelData
                                font.bold: true
                            }

                            Controls.Label {
                                Layout.fillWidth: true
                                text: page.chords.sequenceActions[sequenceRow.index] ?? ""
                                elide: Text.ElideRight
                            }

                            Controls.Button {
                                objectName: "editSequence"
                                text: page.chords.editText
                                icon.name: "document-edit"
                                enabled: page.changes.editable && !page.editor.picking
                                onClicked: {
                                    if (page.editor.openSequence(sequenceRow.index)) {
                                        page.focusPanel();
                                    }
                                }
                            }

                            Controls.Button {
                                objectName: "removeSequence"
                                text: page.chords.removeText
                                icon.name: "edit-delete"
                                enabled: page.changes.editable && !page.editor.picking
                                onClicked: page.chords.removeSequence(sequenceRow.index)
                            }
                        }
                    }
                }
            }
        }

        // the panel in the page
        Loader {
            id: under

            Layout.fillWidth: !page.beside
            Layout.fillHeight: true
            Layout.preferredWidth: Kirigami.Units.gridUnit * 21
            Layout.minimumHeight: Kirigami.Units.gridUnit * 13
            // the keyboard has the height it asks for first
            Layout.preferredHeight: Layout.minimumHeight
            active: page.editor.opened && !page.small
            visible: under.active

            sourceComponent: KeyPanel {
                editor: page.editor
                editable: page.changes.editable
                stacked: page.beside
                edge: page.beside ? Qt.LeftEdge : Qt.TopEdge
            }
        }
    }

    // the panel over the keyboard, where the page has no room for both
    Kirigami.OverlayDrawer {
        id: sheet

        edge: Qt.BottomEdge
        handleVisible: false
        height: Math.round((sheet.parent?.height ?? 0) * 0.85)
        // closed by hand, not to go back into the page
        onClosed: {
            if (page.small) {
                page.editor.close();
            }
        }

        contentItem: Loader {
            id: over

            active: page.editor.opened && page.small

            sourceComponent: KeyPanel {
                editor: page.editor
                editable: page.changes.editable
                stacked: true
            }
        }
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
                objectName: "layerNameField"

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
