import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// One check's state: an icon for whether it passed, and the session's words for it, which say so too.
RowLayout {
    id: check

    required property bool passed
    required property string text

    spacing: Kirigami.Units.smallSpacing

    Kirigami.Icon {
        Layout.alignment: Qt.AlignTop
        implicitWidth: Kirigami.Units.iconSizes.small
        implicitHeight: Kirigami.Units.iconSizes.small
        source: check.passed ? "emblem-success" : "emblem-warning"
        // the words beside it say the same
        Accessible.ignored: true
    }

    Kirigami.SelectableLabel {
        Layout.fillWidth: true
        text: check.text
        wrapMode: Text.Wrap
    }
}
