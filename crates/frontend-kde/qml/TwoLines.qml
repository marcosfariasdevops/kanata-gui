import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

// What a row of a list says: a name, and a line in small letters under it.
ColumnLayout {
    id: lines

    required property string title
    required property string note
    // the row is drawn in the highlight colour
    property bool selected: false
    readonly property color ink: lines.selected ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor

    spacing: 0

    Controls.Label {
        Layout.fillWidth: true
        text: lines.title
        textFormat: Text.PlainText
        elide: Text.ElideRight
        color: lines.ink
    }

    Controls.Label {
        Layout.fillWidth: true
        visible: lines.note !== ""
        text: lines.note
        textFormat: Text.PlainText
        elide: Text.ElideRight
        font: Kirigami.Theme.smallFont
        color: lines.ink
        opacity: 0.7
    }
}
