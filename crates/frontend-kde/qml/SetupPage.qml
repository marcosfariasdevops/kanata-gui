pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Dialogs as Dialogs
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.kanatagui

// What kanata needs before it can remap the keyboard (#15), a row each with its state and a way forward, and the way back:
// undoing the setup takes kanata's service and the account's membership of the input and uinput groups out, after a question
// that offers to delete the presets and settings too (they are kept by default). The window opens on this page while a check
// fails. Every value is the session's; the page only draws it.
Kirigami.ScrollablePage {
    id: page

    required property KanataStatus kanata
    required property Checks checks
    // The main page waits for the checks: this one leads to it.
    required property bool leads
    // what the session says of the last undo
    readonly property SetupUndo setup: SetupUndo {}

    // The user goes on to the main page, which the checks no longer hold back.
    signal continueRequested

    title: Words.pageSetup

    actions: [
        Kirigami.Action {
            objectName: "checksContinue"
            text: Words.checksContinue
            icon.name: "go-next"
            visible: page.leads
            enabled: page.checks.passed
            onTriggered: page.continueRequested()
        },
        Kirigami.Action {
            objectName: "checkAgain"
            text: Words.checkAgain
            icon.name: "view-refresh"
            enabled: !page.checks.busy
            onTriggered: page.checks.checkAgain()
        },
        Kirigami.Action {
            objectName: "copyDiagnostics"
            text: Words.copyDiagnostics
            icon.name: "edit-copy"
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: page.kanata.copyDiagnostics()
        },
        Kirigami.Action {
            objectName: "undoSetup"
            text: Words.undoButton
            icon.name: "edit-undo"
            displayHint: Kirigami.DisplayHint.AlwaysHide
            enabled: !page.setup.busy
            onTriggered: undoDialog.open()
        },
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

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            position: Kirigami.InlineMessage.Position.Header
            type: Kirigami.MessageType.Error
            visible: page.checks.stopFailed !== ""
            text: page.checks.stopFailed
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            position: Kirigami.InlineMessage.Position.Header
            type: page.setup.resultIsError ? Kirigami.MessageType.Error : Kirigami.MessageType.Positive
            visible: page.setup.result !== ""
            text: page.setup.result
        }
    }

    ColumnLayout {
        spacing: Kirigami.Units.gridUnit

        RowLayout {
            Layout.fillWidth: true
            spacing: Kirigami.Units.smallSpacing

            Controls.Label {
                Layout.fillWidth: true
                text: Words.checksIntro
                wrapMode: Text.Wrap
            }

            Controls.BusyIndicator {
                implicitWidth: Kirigami.Units.iconSizes.smallMedium
                implicitHeight: Kirigami.Units.iconSizes.smallMedium
                padding: 0
                running: page.checks.busy || page.checks.accessBusy
                visible: running
                Accessible.name: Words.labelWorking
            }
        }

        CheckRow {
            Layout.fillWidth: true
            title: Words.checkKanata
            passed: page.checks.kanataPassed
            text: page.checks.kanataText

            Controls.Button {
                visible: page.checks.offersBundled
                action: Kirigami.Action {
                    text: Words.useBundledKanata
                    icon.name: "edit-undo"
                    enabled: !page.checks.busy
                    onTriggered: page.checks.useBundledKanata()
                }
            }
        }

        CheckRow {
            Layout.fillWidth: true
            title: Words.checkAccess
            passed: page.checks.accessPassed
            text: page.checks.accessText
            result: page.checks.setupResult

            Controls.Button {
                visible: page.checks.offersSetup || page.checks.accessBusy
                action: Kirigami.Action {
                    text: Words.setUpAccess
                    icon.name: "object-unlocked"
                    enabled: page.checks.offersSetup
                    onTriggered: page.checks.setUpAccess()
                }
            }
        }

        CheckRow {
            Layout.fillWidth: true
            visible: page.checks.othersPassed
            title: Words.checkOthers
            text: page.checks.othersText
        }

        Repeater {
            model: page.checks.otherTexts

            delegate: ColumnLayout {
                id: other

                required property int index
                required property string modelData
                readonly property string command: page.checks.otherCommands[other.index] ?? ""
                readonly property string unit: page.checks.otherUnits[other.index] ?? ""

                Layout.fillWidth: true
                spacing: Kirigami.Units.smallSpacing

                CheckRow {
                    Layout.fillWidth: true
                    title: Words.checkOthers
                    passed: false
                    text: other.modelData

                    Controls.Button {
                        visible: other.unit !== ""
                        action: Kirigami.Action {
                            text: Words.stopAndDisable
                            icon.name: "media-playback-stop"
                            enabled: !page.checks.busy
                            onTriggered: page.checks.stopOtherKanata(other.unit)
                        }
                    }
                }

                Kirigami.SelectableLabel {
                    Layout.fillWidth: true
                    Layout.leftMargin: Kirigami.Units.iconSizes.smallMedium + Kirigami.Units.largeSpacing
                    visible: other.command !== ""
                    font: Kirigami.Theme.fixedWidthFont
                    wrapMode: Text.WrapAnywhere
                    text: other.command
                }
            }
        }

        CheckRow {
            Layout.fillWidth: true
            title: Words.checkLayout
            passed: page.checks.layoutPassed
            text: page.checks.layoutPassed ? "" : Words.checkLayoutGuessed

            Controls.ComboBox {
                id: layoutBox

                Accessible.name: Words.labelPhysicalLayout
                model: page.checks.layoutNames
                currentIndex: page.checks.layoutIndex
                onActivated: index => page.checks.pickLayout(index)
            }

            Controls.Button {
                visible: !page.checks.layoutPassed
                action: Kirigami.Action {
                    objectName: "useThisLayout"
                    text: Words.useThisLayout
                    icon.name: "dialog-ok-apply"
                    onTriggered: page.checks.pickLayout(layoutBox.currentIndex)
                }
            }
        }

        // a config of kanata's own, offered and never needed: imported here, or from the Presets page
        CheckRow {
            Layout.fillWidth: true
            visible: page.checks.configPath !== "" || page.checks.configText !== "" || page.checks.importResult !== ""
            title: Words.checkConfig
            text: page.checks.configText
            result: page.checks.importResult

            Controls.Button {
                objectName: "importFoundConfig"
                visible: page.checks.configPath !== ""
                text: Words.importConfig
                icon.name: "document-import"
                onClicked: page.checks.importConfig()
            }

            Controls.Button {
                objectName: "importConfigFile"
                text: Words.importPreset
                icon.name: "document-open"
                onClicked: configDialog.open()
            }
        }
    }

    // a kanata config of the user's to make a text preset of
    Dialogs.FileDialog {
        id: configDialog

        title: Words.importTitle
        fileMode: Dialogs.FileDialog.OpenFile
        nameFilters: [Words.filterKbdFile]
        onAccepted: page.checks.importFile(configDialog.selectedFile)
    }

    KirigamiDialogs.PromptDialog {
        id: undoDialog

        maximumWidth: Kirigami.Units.gridUnit * 25
        title: Words.undoTitle
        subtitle: Words.undoQuestion
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                objectName: "undoConfirmed"
                text: Words.undoConfirm
                icon.name: "edit-undo"
                onTriggered: {
                    undoDialog.close();
                    page.setup.undo(deleteData.checked);
                    // the next question starts from the default again
                    deleteData.checked = false;
                }
            }
        ]

        Controls.CheckBox {
            id: deleteData

            text: Words.undoDeleteData
            checked: false
        }
    }
}
