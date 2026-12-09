pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.kanatagui

// The key edit panel (#19): what the key it opened on does on the shown layer. The panel's state is the editor's; this
// shows it and sends the user's choices back. The output key is picked on the keyboard below, or pressed.
KirigamiDialogs.Dialog {
    id: dialog

    required property KeyEditor editor
    required property KeyboardModel keyboard
    // "press it" waits for a key
    property bool listening: false

    objectName: "keyEditDialog"
    title: Words.keyEditTitle
    padding: Kirigami.Units.largeSpacing
    preferredWidth: Kirigami.Units.gridUnit * 40
    standardButtons: KirigamiDialogs.Dialog.Cancel
    customFooterActions: [
        Kirigami.Action {
            objectName: "keyEditApply"
            text: Words.keyEditApply
            icon.name: "dialog-ok-apply"
            enabled: dialog.editor.opened && dialog.editor.canAccept
            onTriggered: {
                dialog.editor.accept();
                dialog.close();
            }
        }
    ]
    // the keyboard starts at the chosen action
    onOpened: (kindButtons.itemAt(dialog.editor.kind) as Controls.RadioButton)?.forceActiveFocus(Qt.TabFocusReason)
    onClosed: {
        dialog.listening = false;
        if (dialog.editor.opened) {
            dialog.editor.cancel();
        }
    }

    // the key or its layer is no longer shown
    Connections {
        target: dialog.editor

        function onOpenedChanged() {
            if (!dialog.editor.opened) {
                dialog.close();
            }
        }

        function onWantsKeyChanged() {
            dialog.listening = false;
        }
    }

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        Kirigami.FormLayout {
            Layout.fillWidth: true

            Controls.Label {
                Kirigami.FormData.label: Words.labelKey
                text: dialog.editor.keyLabel
            }

            Controls.Label {
                Kirigami.FormData.label: Words.labelKanataName
                text: dialog.editor.kanataName
                font: Kirigami.Theme.fixedWidthFont
            }

            Controls.Label {
                Kirigami.FormData.label: Words.labelLayer
                text: dialog.editor.layerName
            }

            // the actions offered, one choice
            ColumnLayout {
                Kirigami.FormData.label: Words.labelAction
                spacing: 0

                Repeater {
                    id: kindButtons

                    model: dialog.editor.kindNames

                    delegate: Controls.RadioButton {
                        id: kind

                        required property int index
                        required property string modelData

                        objectName: "keyKind" + (dialog.editor.kindKeys[kind.index] ?? "")
                        text: kind.modelData
                        checked: dialog.editor.kind === kind.index
                        onClicked: dialog.editor.chooseKind(kind.index)
                    }
                }
            }

            Controls.Label {
                Layout.fillWidth: true
                visible: dialog.editor.resets
                text: dialog.editor.resetNote
                wrapMode: Text.Wrap
            }

            // a tap-hold: how it decides, what it holds, and its timings (the tap key is the output key below)
            Controls.ComboBox {
                objectName: "tapHoldVariant"
                visible: dialog.editor.tapHold
                Kirigami.FormData.label: dialog.editor.labelVariant
                Accessible.name: dialog.editor.labelVariant
                model: dialog.editor.variantNames
                currentIndex: dialog.editor.variant
                onActivated: row => dialog.editor.chooseVariant(row)
            }

            Controls.ComboBox {
                objectName: "tapHoldHold"
                visible: dialog.editor.tapHold || dialog.editor.oneShot
                Kirigami.FormData.label: dialog.editor.oneShot ? dialog.editor.labelOneShotEffect : dialog.editor.labelHold
                Accessible.name: dialog.editor.oneShot ? dialog.editor.labelOneShotEffect : dialog.editor.labelHold
                model: dialog.editor.holdNames
                currentIndex: dialog.editor.hold
                onActivated: row => dialog.editor.chooseHold(row)
            }

            Controls.ComboBox {
                objectName: "tapHoldModifier"
                visible: (dialog.editor.tapHold || dialog.editor.oneShot) && dialog.editor.wantsHoldModifier
                Kirigami.FormData.label: dialog.editor.labelHoldModifier
                Accessible.name: dialog.editor.labelHoldModifier
                model: dialog.editor.modifierNames
                currentIndex: dialog.editor.holdModifier
                onActivated: row => dialog.editor.chooseHoldModifier(row)
            }

            Controls.ComboBox {
                visible: dialog.editor.wantsLayer
                Kirigami.FormData.label: Words.labelTargetLayer
                Accessible.name: Words.labelTargetLayer
                model: dialog.editor.targetNames
                currentIndex: dialog.editor.target
                onActivated: row => dialog.editor.chooseTarget(row)
            }

            Controls.SpinBox {
                id: tapTimeout

                objectName: "tapHoldTapTimeout"
                visible: dialog.editor.tapHold
                Kirigami.FormData.label: dialog.editor.labelTapTimeout
                Accessible.name: dialog.editor.labelTapTimeout
                editable: true
                from: 0
                to: 65535
                stepSize: 10
                onValueModified: dialog.editor.setTapTimeoutMs(tapTimeout.value)

                // the user's own value does not break the binding to the panel's
                Binding {
                    target: tapTimeout
                    property: "value"
                    value: dialog.editor.tapTimeout
                }
            }

            Controls.SpinBox {
                id: holdTimeout

                objectName: "tapHoldHoldTimeout"
                visible: dialog.editor.tapHold
                Kirigami.FormData.label: dialog.editor.labelHoldTimeout
                Accessible.name: dialog.editor.labelHoldTimeout
                editable: true
                from: 1
                to: 65535
                stepSize: 10
                onValueModified: dialog.editor.setHoldTimeoutMs(holdTimeout.value)

                Binding {
                    target: holdTimeout
                    property: "value"
                    value: dialog.editor.holdTimeout
                }
            }

            Controls.SpinBox {
                id: oneShotTimeout

                objectName: "oneShotTimeout"
                visible: dialog.editor.oneShot
                Kirigami.FormData.label: dialog.editor.labelOneShotTimeout
                Accessible.name: dialog.editor.labelOneShotTimeout
                editable: true
                from: 1
                to: 65535
                stepSize: 100
                onValueModified: dialog.editor.setOneShotTimeoutMs(oneShotTimeout.value)

                Binding {
                    target: oneShotTimeout
                    property: "value"
                    value: dialog.editor.oneShotTimeout
                }
            }

            Controls.Button {
                objectName: "tapHoldPresetTimings"
                visible: dialog.editor.tapHold || dialog.editor.oneShot
                text: dialog.editor.resetTimings
                enabled: dialog.editor.ownTimings
                onClicked: dialog.editor.usePresetTimings()
            }

            RowLayout {
                visible: dialog.editor.wantsKey
                Kirigami.FormData.label: dialog.editor.tapHold ? dialog.editor.labelTapKey : Words.labelOutputKey

                Controls.Label {
                    text: dialog.editor.output
                }

                // takes the next key pressed while it waits; Esc stops waiting
                Controls.Button {
                    objectName: "pressIt"
                    text: dialog.listening ? Words.pressItWaiting : Words.pressIt
                    icon.name: "input-keyboard"
                    checkable: true
                    checked: dialog.listening
                    onClicked: dialog.listening = !dialog.listening
                    // the wait ends where the focus leaves the button, which alone takes the key
                    onActiveFocusChanged: {
                        if (!activeFocus) {
                            dialog.listening = false;
                        }
                    }
                    Keys.onPressed: event => {
                        if (!dialog.listening) {
                            return;
                        }
                        dialog.listening = false;
                        event.accepted = true;
                        if (event.key !== Qt.Key_Escape) {
                            dialog.editor.press(event.nativeScanCode);
                        }
                    }
                }
            }

            Flow {
                Layout.fillWidth: true
                visible: dialog.editor.wantsModifiers
                Kirigami.FormData.label: Words.labelModifiers
                spacing: Kirigami.Units.smallSpacing

                Repeater {
                    model: dialog.editor.modifierNames

                    delegate: Controls.CheckBox {
                        id: modifier

                        required property int index
                        required property string modelData

                        text: modifier.modelData
                        checked: (dialog.editor.held & (1 << modifier.index)) !== 0
                        onToggled: dialog.editor.toggle(modifier.index)
                    }
                }
            }
        }

        Controls.Label {
            Layout.fillWidth: true
            visible: dialog.editor.wantsKey
            text: Words.pickOutputKey
            wrapMode: Text.Wrap
        }

        Controls.Label {
            Layout.fillWidth: true
            visible: dialog.editor.wantsKey
            text: Words.pressItNote
            wrapMode: Text.Wrap
            font: Kirigami.Theme.smallFont
        }

        // the output key, picked by a click or the keyboard
        KeyboardView {
            Layout.fillWidth: true
            visible: dialog.editor.wantsKey
            keyboard: dialog.keyboard
            plain: true
            Accessible.name: dialog.editor.tapHold ? dialog.editor.labelTapKey : Words.labelOutputKey
            onKeyActivated: key => dialog.editor.pick((key as Keycap)?.code ?? -1)
        }
    }
}
