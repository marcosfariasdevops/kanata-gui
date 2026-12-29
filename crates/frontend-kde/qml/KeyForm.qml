pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import dev.marcosfarias.kanatagui

// The action of the key being changed (#19) and that action's fields. The state is the editor's; this shows it and sends the
// user's choices back, each of which counts at once (#278). The output key is picked in KeyPicker.
Kirigami.FormLayout {
    id: form

    required property KeyEditor editor

    // the keyboard starts at the chosen action
    function focusFirst(reason: int) {
        kindBox.forceActiveFocus(reason);
    }

    // the actions offered, one choice
    Controls.ComboBox {
        id: kindBox

        Layout.fillWidth: true
        // the actions' own names, which the texts translate
        readonly property list<string> keys: form.editor.kindKeys

        objectName: "keyKind"
        // the wheel scrolls the form
        wheelEnabled: false
        Kirigami.FormData.label: Words.labelAction
        Accessible.name: Words.labelAction
        model: form.editor.kindNames
        currentIndex: form.editor.kind
        // room for the line under each name
        popup.width: Math.max(kindBox.width, Kirigami.Units.gridUnit * 18)
        delegate: Controls.ItemDelegate {
            id: kindRow

            required property int index
            required property string modelData
            readonly property string section: form.editor.kindSections[kindRow.index] ?? ""
            readonly property string note: form.editor.kindNotes[kindRow.index] ?? ""

            width: ListView.view?.width ?? implicitWidth
            text: kindRow.modelData
            highlighted: kindBox.highlightedIndex === kindRow.index
            // the heading of a section is over its first action, and no part of it
            topInset: heading.visible ? heading.height : 0
            topPadding: kindRow.topInset + kindRow.bottomPadding
            containmentMask: Item {
                parent: kindRow
                y: kindRow.topInset
                width: kindRow.width
                height: kindRow.height - kindRow.topInset
            }
            Accessible.description: kindRow.note

            contentItem: TwoLines {
                title: kindRow.text
                note: kindRow.note
                selected: kindRow.highlighted || kindRow.down
            }

            Controls.Label {
                id: heading

                visible: kindRow.section !== ""
                x: kindRow.leftPadding
                topPadding: Kirigami.Units.largeSpacing
                bottomPadding: Kirigami.Units.smallSpacing
                text: kindRow.section
                font: Kirigami.Theme.smallFont
                opacity: 0.7
            }
        }
        onActivated: row => form.editor.chooseKind(row)
    }

    // what the chosen action does
    Controls.Label {
        objectName: "keyKindNote"
        Layout.fillWidth: true
        visible: form.editor.kindNote !== ""
        text: form.editor.kindNote
        wrapMode: Text.Wrap
        font: Kirigami.Theme.smallFont
    }

    // the output key, picked among the keys beside the form
    Controls.Label {
        id: output

        objectName: "outputKey"
        Layout.fillWidth: true
        visible: form.editor.wantsKey
        Kirigami.FormData.label: form.editor.tapHold ? form.editor.labelTapKey : Words.labelOutputKey
        Accessible.name: output.Kirigami.FormData.label
        Accessible.description: output.text
        text: form.editor.output
        font.bold: true
        elide: Text.ElideRight
        padding: Kirigami.Units.smallSpacing
        leftPadding: Kirigami.Units.largeSpacing

        background: Rectangle {
            Kirigami.Theme.colorSet: Kirigami.Theme.View
            Kirigami.Theme.inherit: false
            radius: Kirigami.Units.cornerRadius
            color: Kirigami.Theme.backgroundColor
            border.color: Kirigami.Theme.highlightColor
            border.width: 1
        }
    }

    Flow {
        Layout.fillWidth: true
        // it wraps: its one-line width must not push the labels over the fields
        Layout.preferredWidth: Kirigami.Units.gridUnit * 10
        visible: form.editor.wantsModifiers
        Kirigami.FormData.label: Words.labelModifiers
        spacing: Kirigami.Units.smallSpacing

        Repeater {
            model: form.editor.modifierNames

            delegate: Controls.CheckBox {
                id: modifier

                required property int index
                required property string modelData

                text: modifier.modelData
                checked: (form.editor.held & (1 << modifier.index)) !== 0
                onToggled: form.editor.toggle(modifier.index)
            }
        }
    }

    // the key is as it was until the choice is complete
    Controls.Label {
        objectName: "keyMissing"
        Layout.fillWidth: true
        visible: form.editor.missing !== ""
        text: form.editor.missing
        wrapMode: Text.Wrap
        color: Kirigami.Theme.neutralTextColor
    }

    // a tap-hold: how it decides, what it holds, and its timings (the tap key is the output key above)
    Controls.ComboBox {
        Layout.fillWidth: true
        objectName: "tapHoldVariant"
        visible: form.editor.tapHold
        // the wheel scrolls the form
        wheelEnabled: false
        Kirigami.FormData.label: form.editor.labelVariant
        Accessible.name: form.editor.labelVariant
        model: form.editor.variantNames
        currentIndex: form.editor.variant
        onActivated: row => form.editor.chooseVariant(row)
    }

    Controls.ComboBox {
        Layout.fillWidth: true
        objectName: "tapHoldHold"
        visible: form.editor.tapHold || form.editor.oneShot
        // the wheel scrolls the form
        wheelEnabled: false
        Kirigami.FormData.label: form.editor.oneShot ? form.editor.labelOneShotEffect : form.editor.labelHold
        Accessible.name: form.editor.oneShot ? form.editor.labelOneShotEffect : form.editor.labelHold
        model: form.editor.holdNames
        currentIndex: form.editor.hold
        onActivated: row => form.editor.chooseHold(row)
    }

    Controls.ComboBox {
        Layout.fillWidth: true
        objectName: "tapHoldModifier"
        visible: (form.editor.tapHold || form.editor.oneShot) && form.editor.wantsHoldModifier
        // the wheel scrolls the form
        wheelEnabled: false
        Kirigami.FormData.label: form.editor.labelHoldModifier
        Accessible.name: form.editor.labelHoldModifier
        model: form.editor.modifierNames
        currentIndex: form.editor.holdModifier
        onActivated: row => form.editor.chooseHoldModifier(row)
    }

    Controls.ComboBox {
        Layout.fillWidth: true
        visible: form.editor.wantsLayer
        // the wheel scrolls the form
        wheelEnabled: false
        Kirigami.FormData.label: Words.labelTargetLayer
        Accessible.name: Words.labelTargetLayer
        model: form.editor.targetNames
        currentIndex: form.editor.target
        onActivated: row => form.editor.chooseTarget(row)
    }

    Controls.SpinBox {
        id: tapTimeout

        objectName: "tapHoldTapTimeout"
        visible: form.editor.tapHold
        // the wheel scrolls the form
        wheelEnabled: false
        Kirigami.FormData.label: form.editor.labelTapTimeout
        Accessible.name: form.editor.labelTapTimeout
        editable: true
        from: 0
        to: 65535
        stepSize: 10
        onValueModified: form.editor.setTapTimeoutMs(tapTimeout.value)

        // the user's own value does not break the binding to the panel's
        Binding {
            target: tapTimeout
            property: "value"
            value: form.editor.tapTimeout
        }
    }

    Controls.SpinBox {
        id: holdTimeout

        objectName: "tapHoldHoldTimeout"
        visible: form.editor.tapHold
        // the wheel scrolls the form
        wheelEnabled: false
        Kirigami.FormData.label: form.editor.labelHoldTimeout
        Accessible.name: form.editor.labelHoldTimeout
        editable: true
        from: 1
        to: 65535
        stepSize: 10
        onValueModified: form.editor.setHoldTimeoutMs(holdTimeout.value)

        Binding {
            target: holdTimeout
            property: "value"
            value: form.editor.holdTimeout
        }
    }

    // a tap-hold can wait for typing to pause: a key pressed this recently before it makes it a tap (0 is off)
    Controls.SpinBox {
        id: priorIdle

        objectName: "tapHoldPriorIdle"
        visible: form.editor.tapHold
        // the wheel scrolls the form
        wheelEnabled: false
        Kirigami.FormData.label: form.editor.labelPriorIdle
        Accessible.name: form.editor.labelPriorIdle
        editable: true
        from: 0
        to: 65535
        stepSize: 10
        onValueModified: form.editor.setPriorIdleMs(priorIdle.value)

        Binding {
            target: priorIdle
            property: "value"
            value: form.editor.priorIdle
        }
    }

    Controls.SpinBox {
        id: danceTimeout

        objectName: "tapDanceTimeout"
        visible: form.editor.tapDance
        // the wheel scrolls the form
        wheelEnabled: false
        Kirigami.FormData.label: form.editor.labelDanceTimeout
        Accessible.name: form.editor.labelDanceTimeout
        editable: true
        from: 1
        to: 65535
        stepSize: 10
        onValueModified: form.editor.setDanceTimeoutMs(danceTimeout.value)

        Binding {
            target: danceTimeout
            property: "value"
            value: form.editor.danceTimeout
        }
    }

    Controls.CheckBox {
        id: capsToggle

        objectName: "capsWordToggle"
        visible: form.editor.capsWord
        text: form.editor.capsToggleText
        checked: form.editor.capsToggle
        onToggled: form.editor.setCapsToggleOn(capsToggle.checked)
    }

    Controls.SpinBox {
        id: capsTimeout

        objectName: "capsWordTimeout"
        visible: form.editor.capsWord
        // the wheel scrolls the form
        wheelEnabled: false
        Kirigami.FormData.label: form.editor.labelCapsTimeout
        Accessible.name: form.editor.labelCapsTimeout
        editable: true
        from: 1
        to: 65535
        stepSize: 100
        onValueModified: form.editor.setCapsTimeoutMs(capsTimeout.value)

        Binding {
            target: capsTimeout
            property: "value"
            value: form.editor.capsTimeout
        }
    }

    Controls.SpinBox {
        id: oneShotTimeout

        objectName: "oneShotTimeout"
        visible: form.editor.oneShot
        // the wheel scrolls the form
        wheelEnabled: false
        Kirigami.FormData.label: form.editor.labelOneShotTimeout
        Accessible.name: form.editor.labelOneShotTimeout
        editable: true
        from: 1
        to: 65535
        stepSize: 100
        onValueModified: form.editor.setOneShotTimeoutMs(oneShotTimeout.value)

        Binding {
            target: oneShotTimeout
            property: "value"
            value: form.editor.oneShotTimeout
        }
    }

    Controls.Button {
        objectName: "tapHoldPresetTimings"
        visible: form.editor.tapHold || form.editor.oneShot || form.editor.pointerKind || form.editor.tapDance || form.editor.capsWord
        text: form.editor.resetTimings
        enabled: form.editor.ownTimings
        onClicked: form.editor.usePresetTimings()
    }

    // a Unicode character: typed as itself or as its U+ code, with what the application it goes to must support
    Controls.TextField {
        id: unicodeText

        objectName: "unicodeText"
        visible: form.editor.unicodeKind
        Kirigami.FormData.label: form.editor.labelUnicode
        Accessible.name: form.editor.labelUnicode
        // every edit counts; the panel's text is shown back once the field loses the focus
        onTextEdited: form.editor.typeUnicode(unicodeText.text)

        Binding {
            target: unicodeText
            property: "text"
            when: !unicodeText.activeFocus
            value: form.editor.unicodeText
        }
    }

    Controls.Label {
        visible: form.editor.unicodeKind
        text: form.editor.unicodeCode
        font: Kirigami.Theme.fixedWidthFont
    }

    Controls.Label {
        Layout.fillWidth: true
        visible: form.editor.unicodeKind
        text: form.editor.unicodeLimitation
        wrapMode: Text.Wrap
        font: Kirigami.Theme.smallFont
    }

    // a mouse button
    Controls.ComboBox {
        Layout.fillWidth: true
        objectName: "mouseButton"
        visible: form.editor.mouseButtonKind
        // the wheel scrolls the form
        wheelEnabled: false
        Kirigami.FormData.label: form.editor.labelMouseButton
        Accessible.name: form.editor.labelMouseButton
        model: form.editor.buttonNames
        currentIndex: form.editor.button
        onActivated: row => form.editor.chooseButton(row)
    }

    // the wheel or the pointer: a direction, and the interval and the distance of each step
    Controls.ComboBox {
        Layout.fillWidth: true
        objectName: "mouseDirection"
        visible: form.editor.pointerKind
        // the wheel scrolls the form
        wheelEnabled: false
        Kirigami.FormData.label: form.editor.labelMouseDirection
        Accessible.name: form.editor.labelMouseDirection
        model: form.editor.directionNames
        currentIndex: form.editor.direction
        onActivated: row => form.editor.chooseDirection(row)
    }

    Controls.SpinBox {
        id: mouseInterval

        objectName: "mouseInterval"
        visible: form.editor.pointerKind
        // the wheel scrolls the form
        wheelEnabled: false
        Kirigami.FormData.label: form.editor.labelMouseInterval
        Accessible.name: form.editor.labelMouseInterval
        editable: true
        from: 1
        to: 65535
        onValueModified: form.editor.setMouseIntervalMs(mouseInterval.value)

        Binding {
            target: mouseInterval
            property: "value"
            value: form.editor.mouseInterval
        }
    }

    Controls.SpinBox {
        id: mouseDistance

        objectName: "mouseDistance"
        visible: form.editor.pointerKind
        // the wheel scrolls the form
        wheelEnabled: false
        Kirigami.FormData.label: form.editor.labelMouseDistance
        Accessible.name: form.editor.labelMouseDistance
        editable: true
        from: 1
        to: form.editor.maxMouseDistance
        onValueModified: form.editor.setMouseDistanceUnits(mouseDistance.value)

        Binding {
            target: mouseDistance
            property: "value"
            value: form.editor.mouseDistance
        }
    }

    // a macro: its steps, each moved, changed or removed; the output key above, with the modifiers, or a delay is added as
    // a step
    ColumnLayout {
        Layout.fillWidth: true
        visible: form.editor.macroKind
        Kirigami.FormData.label: form.editor.labelSteps
        Kirigami.FormData.labelAlignment: Qt.AlignTop

        // records the keys typed as steps (#69, ADR 0039): kanata stops meanwhile; the recording ends where the
        // focus leaves the button, on Esc or when it is clicked again
        Controls.Button {
            readonly property bool active: form.editor.recording || form.editor.recordPausing

            objectName: "macroRecord"
            text: active ? form.editor.stopRecordText : form.editor.recordText
            icon.name: active ? "media-playback-stop" : "media-record"
            checkable: true
            checked: active
            enabled: form.editor.opened && (active || !form.editor.macroFull)
            onClicked: form.editor.record(!active)
            onActiveFocusChanged: {
                if (!activeFocus && active) {
                    form.editor.record(false);
                }
            }
            Keys.onPressed: event => {
                if (!form.editor.recording) {
                    return;
                }
                event.accepted = true;
                if (event.key === Qt.Key_Escape) {
                    form.editor.record(false);
                } else if (!event.isAutoRepeat) {
                    form.editor.recordPress(event.nativeScanCode);
                }
            }
            Keys.onReleased: event => {
                if (!form.editor.recording) {
                    return;
                }
                event.accepted = true;
                if (!event.isAutoRepeat) {
                    form.editor.recordRelease(event.nativeScanCode);
                }
            }
        }

        Controls.Label {
            Layout.fillWidth: true
            visible: form.editor.macroKind && (form.editor.recording || form.editor.recordPausing)
            text: form.editor.recording ? form.editor.recordingNote : form.editor.recordPausingText
            wrapMode: Text.Wrap
        }

        Controls.Label {
            visible: form.editor.stepCount === 0
            text: form.editor.noSteps
        }

        Repeater {
            model: form.editor.stepNames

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
                    onClicked: form.editor.selectStep(step.index)
                }

                Controls.ToolButton {
                    objectName: "macroStepUp" + step.index
                    icon.name: "go-up"
                    text: form.editor.moveUp
                    display: Controls.AbstractButton.IconOnly
                    enabled: form.editor.opened && step.index > 0
                    Accessible.name: form.editor.moveUp
                    Controls.ToolTip.text: form.editor.moveUp
                    Controls.ToolTip.visible: hovered
                    onClicked: form.editor.moveStep(step.index, false)
                }

                Controls.ToolButton {
                    objectName: "macroStepDown" + step.index
                    icon.name: "go-down"
                    text: form.editor.moveDown
                    display: Controls.AbstractButton.IconOnly
                    enabled: form.editor.opened && step.index < form.editor.stepCount - 1
                    Accessible.name: form.editor.moveDown
                    Controls.ToolTip.text: form.editor.moveDown
                    Controls.ToolTip.visible: hovered
                    onClicked: form.editor.moveStep(step.index, true)
                }

                Controls.ToolButton {
                    objectName: "macroStepChange" + step.index
                    icon.name: "document-edit"
                    enabled: form.editor.opened
                    text: form.editor.changeStepText
                    display: Controls.AbstractButton.IconOnly
                    Accessible.name: form.editor.changeStepText
                    Controls.ToolTip.text: form.editor.changeStepText
                    Controls.ToolTip.visible: hovered
                    onClicked: form.editor.changeStep(step.index)
                }

                Controls.ToolButton {
                    objectName: "macroStepRemove" + step.index
                    icon.name: "edit-delete"
                    enabled: form.editor.opened
                    text: form.editor.removeStepText
                    display: Controls.AbstractButton.IconOnly
                    Accessible.name: form.editor.removeStepText
                    Controls.ToolTip.text: form.editor.removeStepText
                    Controls.ToolTip.visible: hovered
                    onClicked: form.editor.removeStep(step.index)
                }
            }
        }

        Controls.Label {
            Layout.fillWidth: true
            text: form.editor.macroLimits
            wrapMode: Text.Wrap
            font: Kirigami.Theme.smallFont
        }
    }

    Controls.SpinBox {
        id: macroDelay

        objectName: "macroDelay"
        visible: form.editor.macroKind && form.editor.hasDelays
        // the wheel scrolls the form
        wheelEnabled: false
        Kirigami.FormData.label: form.editor.labelDelay
        Accessible.name: form.editor.labelDelay
        editable: true
        from: 1
        to: form.editor.maxDelay
        stepSize: 10
        onValueModified: form.editor.setDelayMs(macroDelay.value)

        Binding {
            target: macroDelay
            property: "value"
            value: form.editor.delay
        }
    }

    Flow {
        Layout.fillWidth: true
        // it wraps: its one-line width must not push the labels over the fields
        Layout.preferredWidth: Kirigami.Units.gridUnit * 10
        visible: form.editor.macroKind
        spacing: Kirigami.Units.smallSpacing

        Controls.Button {
            objectName: "macroAddKey"
            text: form.editor.addKey
            icon.name: "list-add"
            enabled: form.editor.opened && form.editor.canAddKey
            onClicked: form.editor.addKeyStep()
        }

        Controls.Button {
            objectName: "macroAddDelay"
            visible: form.editor.hasDelays
            text: form.editor.addDelay
            icon.name: "chronometer"
            enabled: form.editor.opened && !form.editor.macroFull
            onClicked: form.editor.addDelayStep()
        }
    }
}
