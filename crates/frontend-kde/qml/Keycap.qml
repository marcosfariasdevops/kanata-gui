import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

// One key of the keyboard view, as the model gives it: its cap's rectangle (and the second one of an L-shaped key) in key
// units, its label and, when remapped, its action. A remapped key shows its action under a bold label and takes the
// highlight's tint and edge, so it differs by more than colour. A key the shown layer leaves transparent is faded, and its
// accessible name says so.
Item {
    id: key

    objectName: "keycap"
    required property int index
    required property real keyX
    required property real keyY
    required property real keyW
    required property real keyH
    required property bool hasExtra
    required property real extraX
    required property real extraY
    required property real extraW
    required property real extraH
    required property string label
    required property string action
    required property bool remapped
    required property string accessibleName
    required property int toLeft
    required property int toRight
    required property int toUp
    required property int toDown
    required property int code
    required property bool transparent
    // the size of one key unit, in pixels
    required property real unit
    // whether Tab stops on this key
    property bool tabStop: false
    // the cap alone, as a key to pick: no action, no remapped or transparent look
    property bool plain: false
    // the key shows itself remapped
    readonly property bool marked: remapped && !plain

    // the arrow keys ask for the key at this row
    signal moveTo(int at)
    // a click, Enter, Space or the Menu key asks for what can be done with the key
    signal activated

    // the space between neighbouring caps
    readonly property real gap: Kirigami.Units.smallSpacing / 2
    // why: a remapped key's fill is a light tint of the highlight, under the label, so the label keeps its contrast
    readonly property color fill: activeFocus ? Kirigami.Theme.highlightColor : marked ? Kirigami.ColorUtils.tintWithAlpha(Kirigami.Theme.backgroundColor, Kirigami.Theme.highlightColor, 0.2) : Kirigami.Theme.backgroundColor
    readonly property color edge: marked || activeFocus ? Kirigami.Theme.highlightColor : Kirigami.ColorUtils.linearInterpolation(Kirigami.Theme.backgroundColor, Kirigami.Theme.textColor, Kirigami.Theme.frameContrast)
    // why: a hairline edge, twice as thick on a remapped or focused key
    readonly property real edgeWidth: marked || activeFocus ? 2 : 1

    // why: half opacity is the fade of a transparent key; Kirigami has no unit for it
    opacity: transparent && !plain && !activeFocus ? 0.5 : 1
    x: keyX * unit
    y: keyY * unit
    width: keyW * unit
    height: keyH * unit
    activeFocusOnTab: tabStop

    Kirigami.Theme.colorSet: Kirigami.Theme.Button
    Kirigami.Theme.inherit: false

    Accessible.role: Accessible.ListItem
    Accessible.name: plain ? label : accessibleName
    Accessible.focusable: true

    Keys.onLeftPressed: key.moveTo(key.toLeft)
    Keys.onRightPressed: key.moveTo(key.toRight)
    Keys.onUpPressed: key.moveTo(key.toUp)
    Keys.onDownPressed: key.moveTo(key.toDown)
    Keys.onReturnPressed: key.activated()
    Keys.onEnterPressed: key.activated()
    Keys.onSpacePressed: key.activated()
    Keys.onMenuPressed: key.activated()
    Accessible.onPressAction: {
        key.forceActiveFocus(Qt.OtherFocusReason);
        key.activated();
    }

    TapHandler {
        onTapped: {
            key.forceActiveFocus(Qt.MouseFocusReason);
            key.activated();
        }
    }

    // the other part of an L-shaped key
    Rectangle {
        visible: key.hasExtra
        x: (key.extraX - key.keyX) * key.unit + key.gap
        y: (key.extraY - key.keyY) * key.unit + key.gap
        width: key.extraW * key.unit - 2 * key.gap
        height: key.extraH * key.unit - 2 * key.gap
        radius: Kirigami.Units.cornerRadius
        color: key.fill
        border.color: key.edge
        border.width: key.edgeWidth
    }

    Rectangle {
        anchors.fill: parent
        anchors.margins: key.gap
        radius: Kirigami.Units.cornerRadius
        color: key.fill
        border.color: key.edge
        border.width: key.edgeWidth
    }

    // over the edges where the two parts of an L-shaped key overlap, so it reads as one cap
    Rectangle {
        visible: key.hasExtra
        x: (key.extraX - key.keyX) * key.unit + key.gap + key.edgeWidth
        y: (key.extraY - key.keyY) * key.unit + key.gap + key.edgeWidth
        width: key.extraW * key.unit - 2 * (key.gap + key.edgeWidth)
        height: key.extraH * key.unit - 2 * (key.gap + key.edgeWidth)
        color: key.fill
    }

    Rectangle {
        visible: key.hasExtra
        anchors.fill: parent
        anchors.margins: key.gap + key.edgeWidth
        color: key.fill
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: key.gap + Kirigami.Units.smallSpacing / 2
        spacing: 0

        Controls.Label {
            Layout.fillWidth: true
            Layout.fillHeight: true
            text: key.label
            color: key.activeFocus ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
            font.bold: key.marked
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            fontSizeMode: Text.Fit
            minimumPointSize: Kirigami.Theme.smallFont.pointSize / 2
        }

        Controls.Label {
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: key.marked
            text: key.action
            color: key.activeFocus ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
            font: Kirigami.Theme.smallFont
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            fontSizeMode: Text.Fit
            minimumPointSize: Kirigami.Theme.smallFont.pointSize / 2
        }
    }
}
