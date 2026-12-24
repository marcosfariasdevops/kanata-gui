pragma ComponentBehavior: Bound

import QtCore
import QtQuick
import QtQuick.Dialogs as Dialogs
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.kanatagui

// The presets: a row each, with the active one (kanata runs it) and the shown one (the Keyboard page shows it) marked apart.
// A click on a row shows that preset; its button applies it (kanata runs it, on trial), and its menu holds the rest. What each
// row offers is the session's.
Kirigami.ScrollablePage {
    id: page

    required property KanataStatus kanata

    // the session's list and the answers to the page's commands
    readonly property PresetsModel presets: PresetsModel {
        // the name typed in the question was refused: ask again with it kept
        onRefused: text => {
            if (clashDialog.asking) {
                clashDialog.asking = false;
                clashDialog.subtitle = text;
                clashDialog.open();
                clashField.forceActiveFocus();
            } else if (textDialog.visible) {
                // the editor is open: the refusal shows there, where the user is looking
                textDialog.refusal = text;
            } else {
                page.tell(text);
            }
        }
        onTransferred: text => {
            clashDialog.asking = false;
            page.tell(text);
        }
        onImportClash: (path, suggested, text) => {
            clashDialog.asking = false;
            clashDialog.path = path;
            clashDialog.subtitle = text;
            clashField.text = suggested;
            clashDialog.open();
            clashField.selectAll();
            clashField.forceActiveFocus();
        }
        onConfirmSelect: (name, text) => {
            selectDialog.name = name;
            selectDialog.subtitle = text;
            selectDialog.open();
        }
        // the text of a text preset came: the editor opens on it, with no answer of kanata's yet
        onTextLoaded: (name, title, text, active) => {
            textDialog.name = name;
            textDialog.title = title;
            textDialog.active = active;
            textDialog.answered = false;
            textDialog.refusal = "";
            textArea.text = text;
            textDialog.open();
            textArea.forceActiveFocus();
        }
        // kanata's answer to the text, which stays on the editor until the text changes; a run that kanata refused brings
        // the editor back
        onTextChecked: (ok, summary, diagnostics, danger) => {
            textDialog.accepted = ok;
            textDialog.summary = summary;
            textDialog.diagnostics = diagnostics;
            textDialog.danger = danger;
            textDialog.answered = true;
            textDialog.refusal = "";
            if (!textDialog.visible) {
                textDialog.open();
            }
        }
        // a text that uses cmd is about to run on a kanata that may have it: nothing runs until the user says so
        onConfirmDanger: (name, draft, isDraft, text) => {
            dangerDialog.name = name;
            dangerDialog.draft = draft;
            dangerDialog.isDraft = isDraft;
            dangerDialog.subtitle = text;
            dangerDialog.open();
        }
        // the text preset cannot become an app preset: the dialog lists what blocks it
        onConvertRefused: text => {
            convertReasons.text = text;
            convertRefusedDialog.open();
        }
        onTextSaved: text => page.tell(text)
        onTextWarned: text => page.tell(text)
    }

    function tell(text: string) {
        (page.Controls.ApplicationWindow.window as Kirigami.ApplicationWindow)?.showPassiveNotification(text);
    }

    title: Words.pagePresets

    actions: [
        // what a new preset starts from
        Kirigami.Action {
            text: Words.addPreset
            icon.name: "list-add"

            Kirigami.Action {
                objectName: "newPreset"
                text: Words.newPreset
                icon.name: "document-new"
                onTriggered: page.presets.create()
            }

            Kirigami.Action {
                objectName: "newFromTemplate"
                text: Words.newFromTemplate
                icon.name: "document-new-from-template"
                onTriggered: templateDialog.open()
            }

            Kirigami.Action {
                objectName: "newTextPreset"
                text: Words.newTextPreset
                icon.name: "document-edit"
                onTriggered: page.presets.createText()
            }
        },
        Kirigami.Action {
            objectName: "importPreset"
            text: Words.importPreset
            icon.name: "document-import"
            onTriggered: importDialog.open()
        },
        KanataAction {
            kanata: page.kanata
        }
    ]

    header: KanataBanners {
        kanata: page.kanata
    }

    ListView {
        id: list

        model: page.presets
        Accessible.name: Words.pagePresets

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.gridUnit * 4
            visible: list.count === 0
            icon.name: "document-multiple"
            text: Words.presetsEmpty
        }

        delegate: Controls.ItemDelegate {
            id: row

            required property int index
            required property string name
            required property bool active
            required property bool selected
            required property string details
            required property string description
            required property string note
            required property bool canSelect
            required property bool canDuplicate
            required property bool canRename
            required property bool canDelete
            required property bool canApply
            required property string applyWhy
            required property bool canExport
            required property bool canExportJson
            required property bool canEditText

            width: ListView.view.width
            highlighted: row.selected
            // a preset the app cannot read is not shown; its note says why
            hoverEnabled: row.canSelect
            text: row.name
            Accessible.name: row.name
            Accessible.description: row.description
            onClicked: {
                if (row.canSelect && !row.selected) {
                    page.presets.select(row.name);
                }
            }

            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing

                Kirigami.Icon {
                    implicitWidth: Kirigami.Units.iconSizes.smallMedium
                    implicitHeight: Kirigami.Units.iconSizes.smallMedium
                    source: row.note !== "" ? "dialog-warning" : row.canEditText ? "text-plain" : "input-keyboard"
                    // the line under the name says the same
                    Accessible.ignored: true
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 0

                    Controls.Label {
                        Layout.fillWidth: true
                        text: row.name
                        elide: Text.ElideRight
                        font.bold: row.active
                        color: row.highlighted ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
                        // a name is the user's own: shown as it is
                        textFormat: Text.PlainText
                    }

                    Controls.Label {
                        Layout.fillWidth: true
                        text: row.note !== "" ? row.note : row.details
                        wrapMode: Text.Wrap
                        color: row.highlighted ? Kirigami.Theme.highlightedTextColor : row.note !== "" ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.disabledTextColor
                        font: Kirigami.Theme.smallFont
                    }
                }

                // kanata runs this one: the mark stands where the others have Apply
                Kirigami.Icon {
                    visible: row.active
                    implicitWidth: Kirigami.Units.iconSizes.small
                    implicitHeight: Kirigami.Units.iconSizes.small
                    source: "checkmark"
                    color: row.highlighted ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.positiveTextColor
                    isMask: true
                    Accessible.ignored: true
                }

                Controls.Label {
                    visible: row.active
                    text: Words.presetActive
                    color: row.highlighted ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.positiveTextColor
                }

                Controls.Button {
                    objectName: "applyPreset"
                    // offered on every preset kanata does not run; while it cannot be applied, the tooltip says why
                    visible: row.canApply || row.applyWhy !== ""
                    enabled: row.canApply
                    text: Words.applyPreset
                    icon.name: "dialog-ok-apply"
                    onClicked: page.presets.applyTo(row.name)
                    Controls.ToolTip.text: row.applyWhy
                    Controls.ToolTip.visible: hovered && row.applyWhy !== ""
                    Controls.ToolTip.delay: Kirigami.Units.toolTipDelay
                }

                MoreButton {
                    objectName: "presetMenu:" + row.name

                    // only a text preset has a text, and only it converts, after a question
                    Controls.MenuItem {
                        objectName: "editText"
                        visible: row.canEditText
                        height: visible ? implicitHeight : 0
                        text: Words.editText
                        icon.name: "document-edit"
                        onTriggered: page.presets.editText(row.name)
                    }

                    Controls.MenuItem {
                        objectName: "convertText"
                        visible: row.canEditText
                        height: visible ? implicitHeight : 0
                        text: Words.convertPreset
                        icon.name: "go-next"
                        onTriggered: {
                            convertDialog.name = row.name;
                            convertDialog.subtitle = page.presets.convertQuestion(row.name);
                            convertDialog.open();
                        }
                    }

                    Controls.MenuItem {
                        objectName: "duplicatePreset"
                        text: Words.duplicatePreset
                        icon.name: "edit-copy"
                        enabled: row.canDuplicate
                        onTriggered: page.presets.duplicate(row.name)
                    }

                    Controls.MenuItem {
                        objectName: "exportPreset"
                        text: Words.exportPreset
                        icon.name: "document-export"
                        enabled: row.canExport
                        onTriggered: {
                            exportDialog.name = row.name;
                            exportDialog.json = row.canExportJson;
                            exportDialog.open();
                        }
                    }

                    Controls.MenuItem {
                        objectName: "renamePreset"
                        text: Words.renamePreset
                        icon.name: "edit-rename"
                        enabled: row.canRename
                        onTriggered: {
                            renameDialog.from = row.name;
                            nameField.text = row.name;
                            renameDialog.open();
                            nameField.selectAll();
                            nameField.forceActiveFocus();
                        }
                    }

                    Controls.MenuSeparator {}

                    Controls.MenuItem {
                        objectName: "deletePreset"
                        text: Words.deletePreset
                        icon.name: "edit-delete"
                        enabled: row.canDelete
                        onTriggered: {
                            deleteDialog.name = row.name;
                            deleteDialog.subtitle = page.presets.deleteQuestion(row.name);
                            deleteDialog.open();
                        }
                    }
                }
            }
        }
    }

    // the templates a new preset can start from: a choice makes the preset at once
    KirigamiDialogs.Dialog {
        id: templateDialog

        objectName: "templateDialog"
        title: Words.templatesTitle
        standardButtons: KirigamiDialogs.Dialog.Cancel
        preferredWidth: Kirigami.Units.gridUnit * 30

        ColumnLayout {
            spacing: 0

            Repeater {
                model: page.presets.templateCount()

                delegate: Controls.ItemDelegate {
                    id: option

                    required property int index

                    Layout.fillWidth: true
                    objectName: "template" + option.index
                    text: page.presets.templateName(option.index)
                    Accessible.name: option.text
                    Accessible.description: page.presets.templateAbout(option.index)
                    onClicked: {
                        templateDialog.close();
                        page.presets.createFromTemplate(option.index);
                    }

                    contentItem: ColumnLayout {
                        spacing: Kirigami.Units.smallSpacing

                        Controls.Label {
                            Layout.fillWidth: true
                            text: option.text
                            font.bold: true
                            elide: Text.ElideRight
                        }

                        Controls.Label {
                            Layout.fillWidth: true
                            text: page.presets.templateAbout(option.index)
                            color: Kirigami.Theme.disabledTextColor
                            wrapMode: Text.Wrap
                        }
                    }
                }
            }
        }
    }

    // the JSON file to make an app preset of, or the .kbd to make a text preset of
    Dialogs.FileDialog {
        id: importDialog

        title: Words.importTitle
        fileMode: Dialogs.FileDialog.OpenFile
        nameFilters: [Words.filterPresetFile, Words.filterKbdFile]
        onAccepted: page.presets.importFile(importDialog.selectedFile)
    }

    // where to write a preset: JSON for an app preset, or the config it generates; a text preset is only a config
    Dialogs.FileDialog {
        id: exportDialog

        // the preset exported, and whether it can be written as JSON
        property string name: ""
        property bool json: true

        title: Words.exportTitle
        fileMode: Dialogs.FileDialog.SaveFile
        nameFilters: exportDialog.json ? [Words.filterPresetFile, Words.filterKbdFile] : [Words.filterKbdFile]
        currentFolder: StandardPaths.writableLocation(StandardPaths.DocumentsLocation)
        // a name that does not end in .json or .kbd takes the extension of the filter, which the bridge adds
        onAccepted: {
            const extensions = exportDialog.selectedNameFilter.extensions;
            const suffix = extensions.length > 0 ? String(extensions[0]).replace(/^[*.]+/, "") : (exportDialog.json ? "json" : "kbd");
            page.presets.exportTo(exportDialog.name, exportDialog.selectedFile, suffix);
        }
    }

    // the name of the file to import is another preset's
    KirigamiDialogs.PromptDialog {
        id: clashDialog

        maximumWidth: Kirigami.Units.gridUnit * 25

        // the file, and whether a name sent is waiting for the session's answer
        property string path: ""
        property bool asking: false

        title: Words.importClashTitle
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                objectName: "importConfirmed"
                text: Words.importButton
                icon.name: "document-import"
                enabled: clashField.text !== ""
                onTriggered: {
                    clashDialog.close();
                    clashDialog.asking = true;
                    page.presets.importAs(clashDialog.path, clashField.text);
                }
            }
        ]

        Kirigami.FormLayout {
            Controls.TextField {
                id: clashField

                Kirigami.FormData.label: Words.labelPresetName
                Accessible.name: Words.labelPresetName
                onAccepted: {
                    if (text !== "") {
                        clashDialog.close();
                        clashDialog.asking = true;
                        page.presets.importAs(clashDialog.path, text);
                    }
                }
            }
        }
    }

    KirigamiDialogs.PromptDialog {
        id: renameDialog

        maximumWidth: Kirigami.Units.gridUnit * 25

        // the preset renamed
        property string from: ""

        title: Words.renameTitle
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                objectName: "renameConfirmed"
                text: Words.renameButton
                icon.name: "edit-rename"
                enabled: nameField.text !== "" && nameField.text !== renameDialog.from
                onTriggered: {
                    renameDialog.close();
                    page.presets.rename(renameDialog.from, nameField.text);
                }
            }
        ]

        Kirigami.FormLayout {
            Controls.TextField {
                id: nameField

                Kirigami.FormData.label: Words.labelPresetName
                Accessible.name: Words.labelPresetName
                onAccepted: {
                    if (text !== "" && text !== renameDialog.from) {
                        renameDialog.close();
                        page.presets.rename(renameDialog.from, text);
                    }
                }
            }
        }
    }

    KirigamiDialogs.PromptDialog {
        id: deleteDialog

        maximumWidth: Kirigami.Units.gridUnit * 25

        // the preset to delete
        property string name: ""

        title: Words.deleteTitle
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                objectName: "deleteConfirmed"
                text: Words.deleteButton
                icon.name: "edit-delete"
                onTriggered: {
                    deleteDialog.close();
                    page.presets.remove(deleteDialog.name);
                }
            }
        ]
    }

    // the question before a text preset becomes an app preset: the text preset stays, and the app preset keeps only the model
    KirigamiDialogs.PromptDialog {
        id: convertDialog

        maximumWidth: Kirigami.Units.gridUnit * 25

        // the text preset to convert
        property string name: ""

        objectName: "convertDialog"
        title: Words.convertTitle
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                objectName: "convertConfirmed"
                text: Words.convertButton
                icon.name: "go-next"
                onTriggered: {
                    convertDialog.close();
                    page.presets.convert(convertDialog.name);
                }
            }
        ]
    }

    // why a text preset cannot become an app preset: every construct that blocks it, which the dialog scrolls when they are many
    KirigamiDialogs.Dialog {
        id: convertRefusedDialog

        objectName: "convertRefusedDialog"
        title: Words.convertRefusedTitle
        standardButtons: KirigamiDialogs.Dialog.Close
        preferredWidth: Kirigami.Units.gridUnit * 30

        ColumnLayout {
            Controls.Label {
                id: convertReasons

                Layout.fillWidth: true
                // kanata's words in it are the user's own config's: shown as they are
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
            }
        }
    }

    // the text of a text preset: kanata's own config, written here and checked by kanata before it runs; the text is only
    // data until kanata accepts it
    KirigamiDialogs.Dialog {
        id: textDialog

        // the preset, whether kanata runs it, and what kanata said of the text last (cleared when the text changes)
        property string name: ""
        property bool active: false
        property bool answered: false
        property bool accepted: false
        property string summary: ""
        property string diagnostics: ""
        property string danger: ""
        // why the session refused the last order of the editor, which stays until the text changes
        property string refusal: ""

        objectName: "textEditorDialog"
        padding: Kirigami.Units.largeSpacing
        preferredWidth: Kirigami.Units.gridUnit * 40
        standardButtons: KirigamiDialogs.Dialog.Close
        customFooterActions: [
            Kirigami.Action {
                objectName: "textCheck"
                text: Words.textCheck
                icon.name: "dialog-ok"
                onTriggered: page.presets.checkText(textDialog.name, textArea.text)
            },
            Kirigami.Action {
                objectName: "textSave"
                text: Words.textSave
                icon.name: "document-save"
                onTriggered: page.presets.saveText(textDialog.name, textArea.text)
            },
            Kirigami.Action {
                objectName: "textApply"
                text: Words.applyChanges
                icon.name: "media-playback-start"
                // only the preset kanata runs can run again
                enabled: textDialog.active
                onTriggered: {
                    textDialog.close();
                    page.presets.runText(textDialog.name, textArea.text);
                }
            }
        ]

        ColumnLayout {
            spacing: Kirigami.Units.smallSpacing

            Kirigami.InlineMessage {
                objectName: "textRefusal"
                Layout.fillWidth: true
                visible: textDialog.refusal !== ""
                type: Kirigami.MessageType.Error
                text: textDialog.refusal
            }

            Kirigami.InlineMessage {
                Layout.fillWidth: true
                visible: textDialog.answered && textDialog.danger !== ""
                type: Kirigami.MessageType.Warning
                text: textDialog.danger
            }

            Controls.ScrollView {
                Layout.fillWidth: true
                Layout.preferredHeight: Kirigami.Units.gridUnit * 16

                Controls.TextArea {
                    id: textArea

                    objectName: "textEditorField"
                    Accessible.name: Words.textEditorLabel
                    font: Kirigami.Theme.fixedWidthFont
                    wrapMode: TextEdit.NoWrap
                    textFormat: TextEdit.PlainText
                    selectByMouse: true
                    // the answer is about the text as it was
                    onTextChanged: {
                        textDialog.answered = false;
                        textDialog.refusal = "";
                    }
                }
            }

            Controls.Label {
                Layout.fillWidth: true
                visible: textDialog.answered
                text: textDialog.summary
                wrapMode: Text.Wrap
                color: textDialog.accepted ? Kirigami.Theme.positiveTextColor : Kirigami.Theme.negativeTextColor
            }

            // kanata's own words, as it printed them
            Controls.Label {
                Layout.fillWidth: true
                visible: textDialog.answered && textDialog.diagnostics !== ""
                text: textDialog.diagnostics
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                font: Kirigami.Theme.fixedWidthFont
            }
        }
    }

    // the session asks before a text that uses cmd runs on a kanata of the user's own
    KirigamiDialogs.PromptDialog {
        id: dangerDialog

        maximumWidth: Kirigami.Units.gridUnit * 25

        // the preset, and the draft to run (the stored text runs when it is not a draft)
        property string name: ""
        property string draft: ""
        property bool isDraft: false

        objectName: "dangerDialog"
        title: Words.textDangerTitle
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                objectName: "dangerConfirmed"
                text: Words.textDangerConfirm
                icon.name: "dialog-warning"
                onTriggered: {
                    dangerDialog.close();
                    page.presets.confirmDangerRun(dangerDialog.name, dangerDialog.draft, dangerDialog.isDraft);
                }
            }
        ]
    }

    // the session asks before the changes of the shown preset go
    KirigamiDialogs.PromptDialog {
        id: selectDialog

        maximumWidth: Kirigami.Units.gridUnit * 25

        // the preset the user picked
        property string name: ""

        title: Words.selectTitle
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                objectName: "selectConfirmed"
                text: Words.selectDiscard
                icon.name: "edit-delete-remove"
                onTriggered: {
                    selectDialog.close();
                    page.presets.selectConfirmed(selectDialog.name);
                }
            }
        ]
    }
}
