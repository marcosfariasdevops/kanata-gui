import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import dev.marcosfarias.kanatagui

// The key edit panel (#19, #278): what the key it opened on does on the shown layer, and the keys its output key is picked from.
// The panel's state is the editor's. A complete choice counts at once, so there is nothing to accept: the panel is closed, or
// opened on another key.
FocusScope {
    id: panel

    required property KeyEditor editor
    // the keys can be changed now
    required property bool editable
    // the keys to pick from are under the fields, not beside them: the panel is narrow
    property bool stacked: false
    // where the panel has a line that parts it from the keyboard: Qt.TopEdge, Qt.LeftEdge or none
    property int edge: 0

    objectName: "keyPanel"
    implicitHeight: content.implicitHeight
    Accessible.role: Accessible.Grouping
    Accessible.name: panel.editor.title

    function focusFirst(reason: int) {
        form.focusFirst(reason);
    }

    Keys.onEscapePressed: panel.editor.close()

    Kirigami.Separator {
        id: line

        visible: panel.edge !== 0
        width: panel.edge === Qt.LeftEdge ? implicitWidth : panel.width
        height: panel.edge === Qt.LeftEdge ? panel.height : implicitHeight
    }

    ColumnLayout {
        id: content

        anchors.fill: parent
        anchors.leftMargin: panel.edge === Qt.LeftEdge ? line.width : 0
        anchors.topMargin: panel.edge === Qt.TopEdge ? line.height : 0
        spacing: 0

        RowLayout {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            Layout.leftMargin: Kirigami.Units.largeSpacing
            spacing: Kirigami.Units.smallSpacing

            Kirigami.Heading {
                level: 4
                type: Kirigami.Heading.Type.Primary
                text: panel.editor.keyLabel
                textFormat: Text.PlainText
            }

            Controls.Label {
                Layout.fillWidth: true
                text: panel.editor.editingGroup ? panel.editor.title : panel.editor.onLayer
                textFormat: Text.PlainText
                elide: Text.ElideRight
                opacity: 0.7
            }

            Controls.ToolButton {
                objectName: "keyEditApply"
                visible: panel.editor.editingGroup
                text: Words.textSave
                icon.name: "document-save"
                enabled: panel.editable && panel.editor.missing === ""
                onClicked: panel.editor.accept()
            }

            Controls.ToolButton {
                objectName: "keyReset"
                visible: !panel.editor.editingGroup
                text: panel.stacked ? Words.resetShort : Words.resetToDefault
                icon.name: "edit-undo"
                enabled: panel.editable && panel.editor.opened && !panel.editor.resets
                onClicked: panel.editor.resetKey()
            }

            Controls.ToolButton {
                objectName: "keyPanelClose"
                text: Words.close
                icon.name: "window-close-symbolic"
                display: Controls.AbstractButton.IconOnly
                Controls.ToolTip.text: Words.close
                Controls.ToolTip.visible: hovered
                Controls.ToolTip.delay: Kirigami.Units.toolTipDelay
                onClicked: panel.editor.close()
            }
        }

        GridLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            Layout.bottomMargin: Kirigami.Units.largeSpacing
            columns: panel.stacked ? 1 : 2
            columnSpacing: Kirigami.Units.gridUnit
            rowSpacing: Kirigami.Units.largeSpacing
            enabled: panel.editable

            Controls.ScrollView {
                id: fields

                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredWidth: Kirigami.Units.gridUnit * 18
                Layout.preferredHeight: form.implicitHeight
                // the rest of a narrow panel's height is for the keys
                Layout.maximumHeight: panel.stacked && picker.visible ? form.implicitHeight : -1
                contentWidth: availableWidth
                Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff

                KeyForm {
                    id: form

                    width: fields.availableWidth
                    editor: panel.editor
                }
            }

            KeyPicker {
                id: picker

                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredWidth: Kirigami.Units.gridUnit * 22
                Layout.minimumHeight: Kirigami.Units.gridUnit * 8
                visible: panel.editor.picksKey
                editor: panel.editor
            }
        }
    }
}
