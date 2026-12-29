pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import QtQuick.Dialogs as Dialogs
import org.kde.kirigami as Kirigami
import dev.marcosfarias.kanatagui

// The app's settings (#32): each applies as soon as it changes. The values and what a change does are the session's,
// through the Settings and Checks objects; the page only draws them.
Kirigami.ScrollablePage {
    id: page

    required property KanataStatus kanata
    required property Settings settings
    required property Checks checks
    // the keyboards with a preset of their own (#45)
    readonly property ClaimsModel claims: ClaimsModel {}

    title: Words.pageSettings

    // a keyboard plugged in since the page was last open is listed
    Component.onCompleted: page.claims.refresh()
    onVisibleChanged: {
        if (page.visible) {
            page.claims.refresh();
        }
    }

    actions: [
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
            type: Kirigami.MessageType.Warning
            visible: page.settings.problem !== ""
            text: page.settings.problem
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            position: Kirigami.InlineMessage.Position.Header
            type: Kirigami.MessageType.Error
            visible: page.settings.refused !== ""
            text: page.settings.refused
        }
    }

    // A field the user edited, or a change the session refused, shows the settings again.
    Connections {
        target: page.settings

        function onShown() {
            portField.text = String(page.settings.port);
            followLayer.checked = page.settings.followLayer;
            autostart.checked = page.settings.autostart;
            kanataAtLogin.checked = page.settings.kanataAtLogin;
        }
    }

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        Kirigami.FormLayout {
            Layout.fillWidth: true

            RowLayout {
                Kirigami.FormData.label: Words.labelPhysicalLayout
                Kirigami.FormData.buddyFor: layoutPicker
                spacing: Kirigami.Units.smallSpacing

                Controls.ComboBox {
                    id: layoutPicker

                    objectName: "layoutPicker"
                    Accessible.name: Words.labelPhysicalLayout
                    model: page.checks.layoutNames
                    currentIndex: page.checks.layoutIndex
                    onActivated: index => page.checks.pickLayout(index)
                }

                Controls.Button {
                    objectName: "importKeyboard"
                    text: Words.importKeyboard
                    icon.name: "document-import"
                    onClicked: geometryDialog.open()
                }
            }

            Controls.Switch {
                id: followLayer

                objectName: "followLayer"
                text: Words.followLayer
                checked: page.settings.followLayer
                onToggled: page.settings.changeFollowLayer(checked)
            }

            Kirigami.Separator {
                Kirigami.FormData.isSection: true
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: Kirigami.Units.smallSpacing

                Controls.Switch {
                    id: autostart

                    objectName: "autostart"
                    text: Words.startAtLogin
                    checked: page.settings.autostart
                    enabled: page.settings.autostartAvailable && !page.settings.autostartBusy
                    onToggled: page.settings.changeAutostart(checked)
                }

                Controls.Label {
                    Layout.fillWidth: true
                    text: page.settings.autostartNote !== "" ? page.settings.autostartNote : Words.startAtLoginHint
                    wrapMode: Text.Wrap
                    font: Kirigami.Theme.smallFont
                }

                Controls.Switch {
                    id: kanataAtLogin

                    objectName: "kanataAtLogin"
                    text: Words.startKanataAtLogin
                    checked: page.settings.kanataAtLogin
                    onToggled: page.settings.changeKanataAtLogin(checked)
                }

                Controls.Label {
                    Layout.fillWidth: true
                    text: page.settings.kanataLoginNote !== "" ? page.settings.kanataLoginNote : Words.startKanataAtLoginHint
                    wrapMode: Text.Wrap
                    font: Kirigami.Theme.smallFont
                }
            }

            Kirigami.Separator {
                Kirigami.FormData.isSection: true
            }

            Controls.Label {
                id: shortcuts

                Kirigami.FormData.label: page.settings.shortcutsLabel
                objectName: "shortcuts"
                Layout.fillWidth: true
                text: page.settings.shortcuts
                wrapMode: Text.Wrap
            }

            Kirigami.Separator {
                Kirigami.FormData.isSection: true
            }

            ColumnLayout {
                Layout.fillWidth: true
                Kirigami.FormData.label: Words.labelPort
                Kirigami.FormData.buddyFor: portField
                spacing: Kirigami.Units.smallSpacing

                RowLayout {
                    spacing: Kirigami.Units.smallSpacing

                    Controls.TextField {
                        id: portField

                        objectName: "portField"
                        text: String(page.settings.port)
                        // why: Qt does not pass Kirigami.FormLayout's label on to a screen reader as the field's name
                        Accessible.name: Words.portName
                        inputMethodHints: Qt.ImhDigitsOnly
                        validator: IntValidator {
                            bottom: 1
                            top: 65535
                        }
                        onEditingFinished: {
                            if (acceptableInput && Number(text) !== page.settings.port) {
                                page.settings.changePort(Number(text));
                            }
                        }
                    }

                    Controls.Button {
                        visible: page.settings.customPort
                        action: Kirigami.Action {
                            objectName: "useDefaultPort"
                            text: Words.useDefaultPort
                            icon.name: "edit-undo"
                            enabled: page.settings.customPort
                            onTriggered: page.settings.useDefaultPort()
                        }
                    }
                }

                Controls.Label {
                    Layout.fillWidth: true
                    text: page.settings.portHint
                    wrapMode: Text.Wrap
                    font: Kirigami.Theme.smallFont
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                Kirigami.FormData.label: Words.labelKanataProgram
                spacing: Kirigami.Units.smallSpacing

                Kirigami.SelectableLabel {
                    Layout.fillWidth: true
                    text: page.settings.kanataText
                    wrapMode: Text.WrapAnywhere
                }

                RowLayout {
                    spacing: Kirigami.Units.smallSpacing

                    Controls.Button {
                        action: Kirigami.Action {
                            objectName: "chooseKanata"
                            text: Words.chooseKanata
                            icon.name: "document-open"
                            onTriggered: kanataDialog.open()
                        }
                    }

                    Controls.Button {
                        visible: page.settings.customKanata
                        action: Kirigami.Action {
                            objectName: "useBundledKanata"
                            text: Words.useBundledKanata
                            icon.name: "edit-undo"
                            enabled: page.settings.customKanata
                            onTriggered: page.settings.useBundledKanata()
                        }
                    }
                }

                CheckState {
                    Layout.fillWidth: true
                    passed: page.checks.kanataPassed
                    text: page.checks.kanataText
                }
            }
        }

        // A preset per keyboard (#45): a keyboard with a preset of its own runs a kanata of its own.
        Kirigami.Heading {
            Layout.fillWidth: true
            level: 2
            text: Words.claimsTitle
        }

        Controls.Label {
            Layout.fillWidth: true
            text: Words.claimsIntro
            wrapMode: Text.Wrap
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            type: Kirigami.MessageType.Error
            visible: page.claims.refusal !== ""
            text: page.claims.refusal
        }

        Repeater {
            model: page.claims

            delegate: ColumnLayout {
                id: claimRow

                required property string name
                required property bool claimed
                required property bool claimable
                required property string note
                required property string preset
                required property string port
                required property int instance
                required property string runState
                required property string problem

                Layout.fillWidth: true
                spacing: Kirigami.Units.smallSpacing

                RowLayout {
                    Layout.fillWidth: true
                    spacing: Kirigami.Units.largeSpacing

                    Controls.Switch {
                        id: claimSwitch

                        objectName: "claimKeyboard"
                        Layout.fillWidth: true
                        text: claimRow.name
                        Accessible.name: claimRow.name
                        Accessible.description: Words.claimKeyboard
                        checked: claimRow.claimed
                        enabled: !page.claims.busy && (claimRow.claimed || claimRow.claimable)
                        onToggled: page.claims.claim(claimRow.name, checked)

                        // a switch the session did not follow is put back
                        Connections {
                            target: claimRow

                            function onClaimedChanged() {
                                claimSwitch.checked = claimRow.claimed;
                            }
                        }
                    }

                    Controls.Label {
                        visible: claimRow.claimed
                        text: Words.labelKeyboardPreset
                    }

                    Controls.ComboBox {
                        id: keyboardPreset

                        objectName: "keyboardPreset"
                        visible: claimRow.claimed
                        enabled: !page.claims.busy
                        Accessible.name: Words.labelKeyboardPreset
                        model: page.claims.presets
                        currentIndex: page.claims.presets.indexOf(claimRow.preset)
                        onActivated: index => {
                            page.claims.switchPreset(claimRow.instance, page.claims.presets[index]);
                            // the session decides: until the keyboard runs the preset, the box shows the one it runs
                            keyboardPreset.currentIndex = Qt.binding(() => page.claims.presets.indexOf(claimRow.preset));
                        }
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    visible: claimRow.claimed
                    spacing: Kirigami.Units.largeSpacing

                    Controls.Label {
                        text: claimRow.runState
                        font: Kirigami.Theme.smallFont
                    }

                    Controls.Label {
                        Layout.fillWidth: true
                        text: claimRow.port
                        font: Kirigami.Theme.smallFont
                    }
                }

                // the keyboard's kanata did not start: why, and the way to start it again
                Kirigami.InlineMessage {
                    Layout.fillWidth: true
                    type: Kirigami.MessageType.Error
                    visible: claimRow.claimed && claimRow.problem !== ""
                    text: claimRow.problem
                    actions: [
                        Kirigami.Action {
                            objectName: "startKeyboardAgain"
                            text: Words.instanceStartAgain
                            icon.name: "media-playback-start"
                            enabled: !page.claims.busy
                            onTriggered: page.claims.startAgain(claimRow.instance)
                        }
                    ]
                }

                Controls.Label {
                    Layout.fillWidth: true
                    visible: claimRow.note !== ""
                    text: claimRow.note
                    wrapMode: Text.Wrap
                    font: Kirigami.Theme.smallFont
                }
            }
        }
    }

    Dialogs.FileDialog {
        id: kanataDialog

        title: Words.chooseKanataTitle
        fileMode: Dialogs.FileDialog.OpenFile
        onAccepted: page.settings.chooseKanata(selectedFile)
    }

    GeometryImportDialog {
        id: geometryDialog
    }
}
