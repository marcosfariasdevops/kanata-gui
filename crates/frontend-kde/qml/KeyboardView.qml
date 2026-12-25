pragma ComponentBehavior: Bound

import QtQuick
import org.kde.kirigami as Kirigami
import dev.marcosfarias.kanatagui

// The keyboard: each key where the model puts it, scaled to the width up to a comfortable key size. The arrow keys move
// between keys as the model says; Tab enters and leaves the keyboard at the key focused last.
Item {
    id: board

    required property KeyboardModel keyboard
    // the evdev code of the key being changed, -1 for none
    property int editedCode: -1
    // the key focused last: the keyboard's one stop in the Tab chain
    property int current: 0
    // the evdev code of the key focused last, -1 before there is one
    readonly property int currentCode: keys.count > 0 ? (keys.itemAt(Math.min(current, keys.count - 1)) as Keycap)?.code ?? -1 : -1

    // a key asks for what can be done with it
    signal keyActivated(Item key)

    // a key took the focus, so the page can scroll it into view
    signal keyFocused(Item key)

    // the size of one key unit, in pixels
    readonly property real unit: keyboard.size.width > 0 ? Math.min(width / keyboard.size.width, Kirigami.Units.gridUnit * 3) : 0

    implicitHeight: unit * keyboard.size.height
    Accessible.role: Accessible.List
    Accessible.name: Words.pageKeyboard

    function focusKey(at: int) {
        const key = at >= 0 ? keys.itemAt(at) : null;
        if (key) {
            key.forceActiveFocus(Qt.TabFocusReason);
        }
    }

    Item {
        anchors.horizontalCenter: parent.horizontalCenter
        width: board.unit * board.keyboard.size.width
        height: board.implicitHeight

        Repeater {
            id: keys

            model: board.keyboard

            delegate: Keycap {
                id: cap

                unit: board.unit
                edited: cap.code === board.editedCode
                tabStop: cap.index === Math.min(board.current, keys.count - 1)
                onActiveFocusChanged: {
                    if (cap.activeFocus) {
                        board.current = cap.index;
                        board.keyFocused(cap);
                    }
                }
                onMoveTo: at => board.focusKey(at)
                onActivated: board.keyActivated(cap)
            }
        }
    }
}
