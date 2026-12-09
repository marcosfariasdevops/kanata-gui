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
    // a key's or a chord's (#43)
    title: dialog.editor.title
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

            // a chord is the preset's, not a layer's
            Controls.Label {
                Kirigami.FormData.label: Words.labelLayer
                visible: dialog.editor.layerName !== ""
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

            // a tap-hold can wait for typing to pause: a key pressed this recently before it makes it a tap (0 is off)
            Controls.SpinBox {
                id: priorIdle

                objectName: "tapHoldPriorIdle"
                visible: dialog.editor.tapHold
                Kirigami.FormData.label: dialog.editor.labelPriorIdle
                Accessible.name: dialog.editor.labelPriorIdle
                editable: true
                from: 0
                to: 65535
                stepSize: 10
                onValueModified: dialog.editor.setPriorIdleMs(priorIdle.value)

                Binding {
                    target: priorIdle
                    property: "value"
                    value: dialog.editor.priorIdle
                }
            }

            Controls.SpinBox {
                id: danceTimeout

                objectName: "tapDanceTimeout"
                visible: dialog.editor.tapDance
                Kirigami.FormData.label: dialog.editor.labelDanceTimeout
                Accessible.name: dialog.editor.labelDanceTimeout
                editable: true
                from: 1
                to: 65535
                stepSize: 10
                onValueModified: dialog.editor.setDanceTimeoutMs(danceTimeout.value)

                Binding {
                    target: danceTimeout
                    property: "value"
                    value: dialog.editor.danceTimeout
                }
            }

            Controls.CheckBox {
                id: capsToggle

                objectName: "capsWordToggle"
                visible: dialog.editor.capsWord
                text: dialog.editor.capsToggleText
                checked: dialog.editor.capsToggle
                onToggled: dialog.editor.setCapsToggleOn(capsToggle.checked)
            }

            Controls.SpinBox {
                id: capsTimeout

                objectName: "capsWordTimeout"
                visible: dialog.editor.capsWord
                Kirigami.FormData.label: dialog.editor.labelCapsTimeout
                Accessible.name: dialog.editor.labelCapsTimeout
                editable: true
                from: 1
                to: 65535
                stepSize: 100
                onValueModified: dialog.editor.setCapsTimeoutMs(capsTimeout.value)

                Binding {
                    target: capsTimeout
                    property: "value"
                    value: dialog.editor.capsTimeout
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
                visible: dialog.editor.tapHold || dialog.editor.oneShot || dialog.editor.pointerKind || dialog.editor.tapDance || dialog.editor.capsWord
                text: dialog.editor.resetTimings
                enabled: dialog.editor.ownTimings
                onClicked: dialog.editor.usePresetTimings()
            }

            // a Unicode character: typed as itself or as its U+ code, with what the application it goes to must support
            Controls.TextField {
                id: unicodeText

                objectName: "unicodeText"
                visible: dialog.editor.unicodeKind
                Kirigami.FormData.label: dialog.editor.labelUnicode
                Accessible.name: dialog.editor.labelUnicode
                // every edit counts, so Apply (and Enter) sees what is typed; the panel's text is shown back once the field loses the focus
                onTextEdited: dialog.editor.typeUnicode(unicodeText.text)

                Binding {
                    target: unicodeText
                    property: "text"
                    when: !unicodeText.activeFocus
                    value: dialog.editor.unicodeText
                }
            }

            Controls.Label {
                visible: dialog.editor.unicodeKind
                text: dialog.editor.unicodeCode
                font: Kirigami.Theme.fixedWidthFont
            }

            Controls.Label {
                Layout.fillWidth: true
                visible: dialog.editor.unicodeKind
                text: dialog.editor.unicodeLimitation
                wrapMode: Text.Wrap
                font: Kirigami.Theme.smallFont
            }

            // a mouse button
            Controls.ComboBox {
                objectName: "mouseButton"
                visible: dialog.editor.mouseButtonKind
                Kirigami.FormData.label: dialog.editor.labelMouseButton
                Accessible.name: dialog.editor.labelMouseButton
                model: dialog.editor.buttonNames
                currentIndex: dialog.editor.button
                onActivated: row => dialog.editor.chooseButton(row)
            }

            // the wheel or the pointer: a direction, and the interval and the distance of each step
            Controls.ComboBox {
                objectName: "mouseDirection"
                visible: dialog.editor.pointerKind
                Kirigami.FormData.label: dialog.editor.labelMouseDirection
                Accessible.name: dialog.editor.labelMouseDirection
                model: dialog.editor.directionNames
                currentIndex: dialog.editor.direction
                onActivated: row => dialog.editor.chooseDirection(row)
            }

            Controls.SpinBox {
                id: mouseInterval

                objectName: "mouseInterval"
                visible: dialog.editor.pointerKind
                Kirigami.FormData.label: dialog.editor.labelMouseInterval
                Accessible.name: dialog.editor.labelMouseInterval
                editable: true
                from: 1
                to: 65535
                onValueModified: dialog.editor.setMouseIntervalMs(mouseInterval.value)

                Binding {
                    target: mouseInterval
                    property: "value"
                    value: dialog.editor.mouseInterval
                }
            }

            Controls.SpinBox {
                id: mouseDistance

                objectName: "mouseDistance"
                visible: dialog.editor.pointerKind
                Kirigami.FormData.label: dialog.editor.labelMouseDistance
                Accessible.name: dialog.editor.labelMouseDistance
                editable: true
                from: 1
                to: dialog.editor.maxMouseDistance
                onValueModified: dialog.editor.setMouseDistanceUnits(mouseDistance.value)

                Binding {
                    target: mouseDistance
                    property: "value"
                    value: dialog.editor.mouseDistance
                }
            }

            // a macro: its steps, each moved, changed or removed; the output key below, with the modifiers, or a delay is added as
            // a step
            ColumnLayout {
                Layout.fillWidth: true
                visible: dialog.editor.macroKind
                Kirigami.FormData.label: dialog.editor.labelSteps
                Kirigami.FormData.labelAlignment: Qt.AlignTop

                Controls.Label {
                    visible: dialog.editor.stepCount === 0
                    text: dialog.editor.noSteps
                }

                Repeater {
                    model: dialog.editor.stepNames

                    delegate: RowLayout {
                        id: step

                        required property int index
                        required property string modelData

                        Layout.fillWidth: true

                        // selecting a step loads it into the fields above
                        Controls.ItemDelegate {
                            objectName: "macroStepSelect" + step.index
                            Layout.fillWidth: true
                            text: step.modelData
                            onClicked: dialog.editor.selectStep(step.index)
                        }

                        Controls.ToolButton {
                            objectName: "macroStepUp" + step.index
                            icon.name: "go-up"
                            text: dialog.editor.moveUp
                            display: Controls.AbstractButton.IconOnly
                            enabled: dialog.editor.opened && step.index > 0
                            Accessible.name: dialog.editor.moveUp
                            Controls.ToolTip.text: dialog.editor.moveUp
                            Controls.ToolTip.visible: hovered
                            onClicked: dialog.editor.moveStep(step.index, false)
                        }

                        Controls.ToolButton {
                            objectName: "macroStepDown" + step.index
                            icon.name: "go-down"
                            text: dialog.editor.moveDown
                            display: Controls.AbstractButton.IconOnly
                            enabled: dialog.editor.opened && step.index < dialog.editor.stepCount - 1
                            Accessible.name: dialog.editor.moveDown
                            Controls.ToolTip.text: dialog.editor.moveDown
                            Controls.ToolTip.visible: hovered
                            onClicked: dialog.editor.moveStep(step.index, true)
                        }

                        Controls.ToolButton {
                            objectName: "macroStepChange" + step.index
                            icon.name: "document-edit"
                            enabled: dialog.editor.opened
                            text: dialog.editor.changeStepText
                            display: Controls.AbstractButton.IconOnly
                            Accessible.name: dialog.editor.changeStepText
                            Controls.ToolTip.text: dialog.editor.changeStepText
                            Controls.ToolTip.visible: hovered
                            onClicked: dialog.editor.changeStep(step.index)
                        }

                        Controls.ToolButton {
                            objectName: "macroStepRemove" + step.index
                            icon.name: "edit-delete"
                            enabled: dialog.editor.opened
                            text: dialog.editor.removeStepText
                            display: Controls.AbstractButton.IconOnly
                            Accessible.name: dialog.editor.removeStepText
                            Controls.ToolTip.text: dialog.editor.removeStepText
                            Controls.ToolTip.visible: hovered
                            onClicked: dialog.editor.removeStep(step.index)
                        }
                    }
                }

                Controls.Label {
                    Layout.fillWidth: true
                    text: dialog.editor.macroLimits
                    wrapMode: Text.Wrap
                    font: Kirigami.Theme.smallFont
                }
            }

            Controls.SpinBox {
                id: macroDelay

                objectName: "macroDelay"
                visible: dialog.editor.macroKind && dialog.editor.hasDelays
                Kirigami.FormData.label: dialog.editor.labelDelay
                Accessible.name: dialog.editor.labelDelay
                editable: true
                from: 1
                to: dialog.editor.maxDelay
                stepSize: 10
                onValueModified: dialog.editor.setDelayMs(macroDelay.value)

                Binding {
                    target: macroDelay
                    property: "value"
                    value: dialog.editor.delay
                }
            }

            Flow {
                Layout.fillWidth: true
                visible: dialog.editor.macroKind
                spacing: Kirigami.Units.smallSpacing

                Controls.Button {
                    objectName: "macroAddKey"
                    text: dialog.editor.addKey
                    icon.name: "list-add"
                    enabled: dialog.editor.opened && dialog.editor.canAddKey
                    onClicked: dialog.editor.addKeyStep()
                }

                Controls.Button {
                    objectName: "macroAddDelay"
                    visible: dialog.editor.hasDelays
                    text: dialog.editor.addDelay
                    icon.name: "chronometer"
                    enabled: dialog.editor.opened && !dialog.editor.macroFull
                    onClicked: dialog.editor.addDelayStep()
                }

                // records the keys typed as steps (#69, ADR 0034): kanata stops meanwhile; the recording ends where the
                // focus leaves the button, on Esc or when it is clicked again
                Controls.Button {
                    readonly property bool active: dialog.editor.recording || dialog.editor.recordPausing

                    objectName: "macroRecord"
                    text: active ? dialog.editor.stopRecordText : dialog.editor.recordText
                    icon.name: active ? "media-playback-stop" : "media-record"
                    checkable: true
                    checked: active
                    enabled: dialog.editor.opened && (active || !dialog.editor.macroFull)
                    onClicked: dialog.editor.record(!active)
                    onActiveFocusChanged: {
                        if (!activeFocus && active) {
                            dialog.editor.record(false);
                        }
                    }
                    Keys.onPressed: event => {
                        if (!dialog.editor.recording) {
                            return;
                        }
                        event.accepted = true;
                        if (event.key === Qt.Key_Escape) {
                            dialog.editor.record(false);
                        } else if (!event.isAutoRepeat) {
                            dialog.editor.recordPress(event.nativeScanCode);
                        }
                    }
                    Keys.onReleased: event => {
                        if (!dialog.editor.recording) {
                            return;
                        }
                        event.accepted = true;
                        if (!event.isAutoRepeat) {
                            dialog.editor.recordRelease(event.nativeScanCode);
                        }
                    }
                }
            }

            Controls.Label {
                Layout.fillWidth: true
                visible: dialog.editor.macroKind && (dialog.editor.recording || dialog.editor.recordPausing)
                text: dialog.editor.recording ? dialog.editor.recordingNote : dialog.editor.recordPausingText
                wrapMode: Text.Wrap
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
