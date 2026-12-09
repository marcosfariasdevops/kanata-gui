pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Dialogs as Dialogs
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import dev.marcosfarias.kanatagui

// The first-run checks (#15): what kanata needs before it can remap the keyboard, each with its state and a way forward.
// Every value is the session's, through the Checks object; the page only draws it.
Kirigami.ScrollablePage {
    id: page

    required property Checks checks

    // The user goes on to the main page, which the checks no longer hold back.
    signal continueRequested

    title: Words.pageChecks

    actions: [
        Kirigami.Action {
            objectName: "checkAgain"
            text: Words.checkAgain
            icon.name: "view-refresh"
            enabled: !page.checks.busy
            onTriggered: page.checks.checkAgain()
        },
        Kirigami.Action {
            objectName: "checksContinue"
            text: Words.checksContinue
            icon.name: "go-next"
            enabled: page.checks.passed
            onTriggered: page.continueRequested()
        }
    ]

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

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
                running: page.checks.busy
                visible: page.checks.busy
                Accessible.name: Words.labelWorking
            }
        }

        Kirigami.FormLayout {
            Layout.fillWidth: true

            ColumnLayout {
                Layout.fillWidth: true
                Kirigami.FormData.label: Words.labelKanata
                spacing: Kirigami.Units.smallSpacing

                CheckState {
                    Layout.fillWidth: true
                    passed: page.checks.kanataPassed
                    text: page.checks.kanataText
                }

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

            ColumnLayout {
                Layout.fillWidth: true
                Kirigami.FormData.label: Words.labelAccess
                spacing: Kirigami.Units.smallSpacing

                CheckState {
                    Layout.fillWidth: true
                    passed: page.checks.accessPassed
                    text: page.checks.accessText
                }

                RowLayout {
                    spacing: Kirigami.Units.smallSpacing
                    visible: page.checks.offersSetup || page.checks.accessBusy

                    Controls.Button {
                        action: Kirigami.Action {
                            text: Words.setUpAccess
                            icon.name: "object-unlocked"
                            enabled: page.checks.offersSetup
                            onTriggered: page.checks.setUpAccess()
                        }
                    }

                    Controls.BusyIndicator {
                        implicitWidth: Kirigami.Units.iconSizes.smallMedium
                        implicitHeight: Kirigami.Units.iconSizes.smallMedium
                        padding: 0
                        running: page.checks.accessBusy
                        visible: page.checks.accessBusy
                        Accessible.name: Words.labelWorking
                    }
                }

                Controls.Label {
                    Layout.fillWidth: true
                    visible: page.checks.setupResult !== ""
                    text: page.checks.setupResult
                    wrapMode: Text.Wrap
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                Kirigami.FormData.label: Words.labelOthers
                spacing: Kirigami.Units.largeSpacing

                CheckState {
                    Layout.fillWidth: true
                    visible: page.checks.othersPassed
                    passed: true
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

                        CheckState {
                            Layout.fillWidth: true
                            passed: false
                            text: other.modelData
                        }

                        Kirigami.SelectableLabel {
                            Layout.fillWidth: true
                            visible: other.command !== ""
                            font: Kirigami.Theme.fixedWidthFont
                            wrapMode: Text.WrapAnywhere
                            text: other.command
                        }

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
                }

                Kirigami.InlineMessage {
                    Layout.fillWidth: true
                    type: Kirigami.MessageType.Error
                    visible: page.checks.stopFailed !== ""
                    text: page.checks.stopFailed
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                Kirigami.FormData.label: Words.labelPhysicalLayout
                Kirigami.FormData.buddyFor: layoutBox
                spacing: Kirigami.Units.smallSpacing

                Controls.ComboBox {
                    id: layoutBox

                    model: page.checks.layoutNames
                    currentIndex: page.checks.layoutIndex
                    onActivated: index => page.checks.pickLayout(index)
                }

                Controls.Label {
                    Layout.fillWidth: true
                    visible: !page.checks.layoutPassed
                    text: Words.checkLayoutGuessed
                    wrapMode: Text.Wrap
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

            ColumnLayout {
                Kirigami.FormData.label: Words.labelKanataConfig
                Layout.fillWidth: true

                Kirigami.SelectableLabel {
                    Layout.fillWidth: true
                    visible: page.checks.configText !== ""
                    text: page.checks.configText
                    wrapMode: Text.Wrap
                }

                RowLayout {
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

                Controls.Label {
                    Layout.fillWidth: true
                    visible: page.checks.importResult !== ""
                    text: page.checks.importResult
                    wrapMode: Text.Wrap
                }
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
}
