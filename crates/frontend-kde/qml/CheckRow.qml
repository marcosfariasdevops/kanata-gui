import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// One thing kanata needs, as a row: an icon for whether it is there, what it is, the session's words for its state (which say
// so too), and what can be done about it, at the row's end or, in a narrow window, under the words.
GridLayout {
    id: row

    required property string title
    required property string text
    property bool passed: true
    // how what the row offers ended last, empty before it was used
    property string result: ""
    // what the row offers
    default property alias controls: offered.data
    readonly property bool wide: row.width > Kirigami.Units.gridUnit * 28

    columnSpacing: Kirigami.Units.largeSpacing
    rowSpacing: Kirigami.Units.smallSpacing

    Kirigami.Icon {
        Layout.row: 0
        Layout.column: 0
        Layout.alignment: Qt.AlignTop
        implicitWidth: Kirigami.Units.iconSizes.smallMedium
        implicitHeight: Kirigami.Units.iconSizes.smallMedium
        source: row.passed ? "emblem-success" : "emblem-warning"
        // the words beside it say the same
        Accessible.ignored: true
    }

    ColumnLayout {
        Layout.row: 0
        Layout.column: 1
        Layout.fillWidth: true
        spacing: 0

        Controls.Label {
            Layout.fillWidth: true
            text: row.title
            wrapMode: Text.Wrap
        }

        Kirigami.SelectableLabel {
            Layout.fillWidth: true
            visible: row.text !== ""
            text: row.text
            font: Kirigami.Theme.smallFont
            color: Kirigami.Theme.disabledTextColor
            wrapMode: Text.Wrap
        }

        Kirigami.SelectableLabel {
            Layout.fillWidth: true
            visible: row.result !== ""
            text: row.result
            font: Kirigami.Theme.smallFont
            wrapMode: Text.Wrap
        }
    }

    RowLayout {
        id: offered

        Layout.row: row.wide ? 0 : 1
        Layout.column: row.wide ? 2 : 1
        visible: visibleChildren.length > 0
        spacing: Kirigami.Units.smallSpacing
    }
}
