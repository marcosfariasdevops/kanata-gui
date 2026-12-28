pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import dev.marcosfarias.kanatagui

// The keys an output key is picked from (#278): a search over all of them, a key to press, and the keys of a category. Each is
// the editor's; this shows them and sends the pick back.
ColumnLayout {
    id: picker

    required property KeyEditor editor
    // "press it" waits for a key
    property bool listening: false

    spacing: Kirigami.Units.largeSpacing

    // a category or another key's panel empties the search
    Connections {
        target: picker.editor

        function onSearchChanged() {
            if (search.text !== picker.editor.search) {
                search.text = picker.editor.search;
            }
        }
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: Kirigami.Units.smallSpacing

        Kirigami.SearchField {
            id: search

            objectName: "keySearch"
            Layout.fillWidth: true
            placeholderText: Words.searchKeys
            Accessible.name: Words.searchKeys
            Component.onCompleted: text = picker.editor.search
            onTextChanged: {
                if (text !== picker.editor.search) {
                    picker.editor.searchKeys(text);
                }
            }
        }

        // takes the next key pressed while it waits; Esc stops waiting
        Controls.Button {
            objectName: "pressIt"
            text: picker.listening ? Words.pressItWaiting : Words.pressIt
            icon.name: "input-keyboard"
            checkable: true
            checked: picker.listening
            onClicked: picker.listening = !picker.listening
            // the wait ends where the focus leaves the button, which alone takes the key
            onActiveFocusChanged: {
                if (!activeFocus) {
                    picker.listening = false;
                }
            }
            Keys.onPressed: event => {
                if (!picker.listening) {
                    return;
                }
                picker.listening = false;
                event.accepted = true;
                if (event.key !== Qt.Key_Escape) {
                    picker.editor.press(event.nativeScanCode);
                }
            }
        }
    }

    Controls.Label {
        Layout.fillWidth: true
        visible: picker.listening
        text: Words.pressItNote
        wrapMode: Text.Wrap
        font: Kirigami.Theme.smallFont
    }

    Flow {
        Layout.fillWidth: true
        visible: !picker.editor.searching
        spacing: Kirigami.Units.smallSpacing
        Accessible.role: Accessible.Grouping
        Accessible.name: Words.labelKeyCategories

        Repeater {
            model: picker.editor.categoryNames

            delegate: Controls.ToolButton {
                id: category

                required property int index
                required property string modelData

                objectName: "keyCategory" + category.index
                text: category.modelData
                checkable: true
                checked: picker.editor.category === category.index
                onClicked: {
                    category.checked = Qt.binding(() => picker.editor.category === category.index);
                    picker.editor.chooseCategory(category.index);
                }
            }
        }
    }

    // the keys of the category
    Controls.ScrollView {
        id: scroll

        Layout.fillWidth: true
        Layout.fillHeight: true
        visible: !picker.editor.searching
        contentWidth: availableWidth
        Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff

        Flow {
            id: keys

            // the key the arrow keys are on: the keys' one stop in the Tab chain
            property int current: Math.max(0, picker.editor.choice)

            function focusKey(at: int) {
                const key = buttons.itemAt(at);
                if (key) {
                    keys.current = at;
                    key.forceActiveFocus(Qt.TabFocusReason);
                }
            }

            // the key nearest to the middle of the one at `at`, in the row above or below
            function beside(at: int, down: bool): int {
                const from = buttons.itemAt(at);
                let best = -1;
                let bestRow = 0;
                let bestOff = 0;
                for (let i = 0; i < buttons.count; ++i) {
                    const key = buttons.itemAt(i);
                    const row = down ? key.y - from.y : from.y - key.y;
                    if (row <= 0) {
                        continue;
                    }
                    const off = Math.abs(key.x + key.width / 2 - from.x - from.width / 2);
                    if (best < 0 || row < bestRow || (row === bestRow && off < bestOff)) {
                        best = i;
                        bestRow = row;
                        bestOff = off;
                    }
                }
                return best;
            }

            width: scroll.availableWidth
            spacing: Kirigami.Units.smallSpacing

            FontMetrics {
                id: metrics

                font.family: Kirigami.Theme.defaultFont.family
                font.pointSize: Kirigami.Theme.defaultFont.pointSize
                font.bold: true
            }

            Repeater {
                id: buttons

                model: picker.editor.searching ? [] : picker.editor.choiceNames

                delegate: Controls.Button {
                    id: key

                    required property int index
                    required property string modelData
                    readonly property bool chosen: picker.editor.choice === key.index

                    objectName: "keyChoice" + key.index
                    // as wide as its name asks, and no narrower than a square key
                    width: Math.max(metrics.advanceWidth(key.modelData) + Kirigami.Units.gridUnit, Kirigami.Units.gridUnit * 2.5)
                    // the letters are the keys' names, not shortcuts of the buttons
                    Kirigami.MnemonicData.enabled: false
                    text: key.modelData
                    checkable: true
                    checked: key.chosen
                    font.bold: key.chosen
                    activeFocusOnTab: key.index === Math.min(keys.current, buttons.count - 1)
                    onClicked: {
                        // a click toggles the button: the editor says again which key is chosen
                        console.log("TRACE key picker checked begin")
                        key.checked = Qt.binding(() => key.chosen);
                        console.log("TRACE key picker current begin")
                        keys.current = key.index;
                        console.log("TRACE key picker rust call begin")
                        picker.editor.pickChoice(key.index);
                        console.log("TRACE key picker rust call returned")
                    }
                    Keys.onLeftPressed: keys.focusKey(key.index - 1)
                    Keys.onRightPressed: keys.focusKey(key.index + 1)
                    Keys.onUpPressed: keys.focusKey(keys.beside(key.index, false))
                    Keys.onDownPressed: keys.focusKey(keys.beside(key.index, true))
                    onActiveFocusChanged: {
                        const flick = scroll.contentItem as Flickable;
                        if (key.activeFocus && flick) {
                            flick.contentY = Math.max(Math.min(flick.contentY, key.y), key.y + key.height - flick.height);
                        }
                    }
                }
            }
        }
    }

    // the keys the search finds
    Controls.ScrollView {
        Layout.fillWidth: true
        Layout.fillHeight: true
        visible: picker.editor.searching
        Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff

        ListView {
            id: results

            clip: true
            model: picker.editor.searching ? picker.editor.choiceNames : []
            currentIndex: picker.editor.choice
            keyNavigationEnabled: true
            Accessible.name: Words.searchKeys

            delegate: Controls.ItemDelegate {
                id: found

                required property int index
                required property string modelData
                readonly property bool chosen: picker.editor.choice === found.index

                objectName: "keyFound" + found.index
                width: ListView.view.width
                text: found.modelData
                icon.name: picker.editor.choiceIcons[found.index] ?? ""
                highlighted: found.chosen
                Accessible.description: picker.editor.choiceNotes[found.index] ?? ""
                onClicked: picker.editor.pickChoice(found.index)

                contentItem: RowLayout {
                    spacing: Kirigami.Units.smallSpacing

                    Kirigami.Icon {
                        source: found.icon.name
                        implicitWidth: Kirigami.Units.iconSizes.smallMedium
                        implicitHeight: Kirigami.Units.iconSizes.smallMedium
                    }

                    TwoLines {
                        Layout.fillWidth: true
                        title: found.text
                        note: picker.editor.choiceNotes[found.index] ?? ""
                        selected: found.highlighted || found.down
                    }

                    Kirigami.Icon {
                        visible: found.chosen
                        source: "dialog-ok"
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: Kirigami.Units.iconSizes.small
                    }
                }
            }

            Kirigami.PlaceholderMessage {
                anchors.centerIn: parent
                width: parent.width - Kirigami.Units.gridUnit * 2
                visible: picker.editor.searching && results.count === 0
                text: Words.noKeyFound
            }
        }
    }
}
