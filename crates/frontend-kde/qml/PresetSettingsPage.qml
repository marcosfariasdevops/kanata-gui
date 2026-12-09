pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import dev.marcosfarias.kanatagui

// The settings of the active preset (#31): `process-unmapped-keys`, the keyboards kanata leaves alone and the timings of the
// tap-holds. They are changes like a key's: the page offers Apply and Discard as the Keyboard page does, and a change
// on trial waits for Keep or Revert. What each setting does, what a change restarts and which keyboards can be left
// alone are the session's and core's, through the PresetSettingsModel and Changes objects; the page only draws them.
Kirigami.ScrollablePage {
    id: page

    required property PresetSettingsModel preset
    // the preset's changes and the countdown of an applied one
    readonly property Changes changes: Changes {
        onTold: text => (page.Controls.ApplicationWindow.window as Kirigami.ApplicationWindow)?.showPassiveNotification(text)
    }

    title: page.preset.title

    // the keyboards are read when the page opens
    Component.onCompleted: page.preset.refresh()

    // A value the user edited, or a change the session dropped (Discard, a revert), shows the settings again.
    Connections {
        target: page.preset

        function onProcessUnmappedKeysChanged() {
            unmapped.checked = page.preset.processUnmappedKeys;
        }

        function onTapTimeoutChanged() {
            tapTimeout.value = page.preset.tapTimeout;
        }

        function onHoldTimeoutChanged() {
            holdTimeout.value = page.preset.holdTimeout;
        }

        function onOneShotTimeoutChanged() {
            oneShotTimeout.value = page.preset.oneShotTimeout;
        }

        function onChordsMinIdleChanged() {
            chordsMinIdle.value = page.preset.chordsMinIdle;
        }

        function onSequenceTimeoutChanged() {
            sequenceTimeout.value = page.preset.sequenceTimeout;
        }

        function onSequenceModeChanged() {
            sequenceMode.currentIndex = page.preset.sequenceMode;
        }

        function onContinueNoDevsChanged() {
            continueNoDevs.checked = page.preset.continueNoDevs;
        }

        function onDetectModeChanged() {
            detectMode.currentIndex = page.preset.detectMode;
        }

        function onBlockUnmappedChanged() {
            blockUnmapped.checked = page.preset.blockUnmapped;
        }

        function onRapidEventDelayChanged() {
            rapidEventDelay.value = page.preset.rapidEventDelay;
        }

        function onHardwareRepeatChanged() {
            hardwareRepeat.checked = page.preset.hardwareRepeat;
        }

        function onX11RepeatChanged() {
            x11Repeat.checked = page.preset.x11Repeat;
        }

        function onX11DelayChanged() {
            x11Delay.value = page.preset.x11Delay;
        }

        function onX11RateChanged() {
            x11Rate.value = page.preset.x11Rate;
        }

        // the raw list as the session has it, which also shows a change the session dropped (Discard)
        function onRawTextChanged() {
            rawArea.text = page.preset.rawText;
            rawRefused.text = "";
        }

        function onWheelIntervalChanged() {
            wheelInterval.value = page.preset.wheelInterval;
        }

        function onWheelDistanceChanged() {
            wheelDistance.value = page.preset.wheelDistance;
        }

        function onMoveIntervalChanged() {
            moveInterval.value = page.preset.moveInterval;
        }

        function onMoveDistanceChanged() {
            moveDistance.value = page.preset.moveDistance;
        }
    }

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        // a change on trial: Keep or Revert before the countdown reverts it
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            type: Kirigami.MessageType.Warning
            visible: page.changes.onTrial
            text: page.changes.message
            actions: [
                Kirigami.Action {
                    objectName: "keepChanges"
                    text: Words.keepChanges
                    icon.name: "dialog-ok"
                    enabled: page.changes.canKeep
                    onTriggered: page.changes.keep()
                },
                Kirigami.Action {
                    objectName: "revertChanges"
                    text: Words.revertChanges
                    icon.name: "edit-undo"
                    enabled: page.changes.canKeep
                    onTriggered: page.changes.revert()
                }
            ]
        }

        // kanata's way out, while a change on trial may have left the keyboard unusable
        Controls.Label {
            Layout.fillWidth: true
            visible: page.changes.onTrial
            text: Words.emergencyExit
            wrapMode: Text.Wrap
        }

        // changes kanata does not run yet
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            type: Kirigami.MessageType.Information
            visible: !page.changes.onTrial && page.changes.message !== ""
            text: page.changes.message
            actions: [
                Kirigami.Action {
                    objectName: "applyChanges"
                    text: Words.applyChanges
                    icon.name: "dialog-ok-apply"
                    enabled: page.changes.canApply
                    onTriggered: page.changes.apply()
                },
                Kirigami.Action {
                    objectName: "discardChanges"
                    text: Words.discardChanges
                    icon.name: "edit-delete-remove"
                    enabled: page.changes.canApply
                    onTriggered: page.changes.discard()
                }
            ]
        }

        Kirigami.PlaceholderMessage {
            Layout.fillWidth: true
            visible: !page.preset.available
            text: page.preset.noSettings
        }

        ColumnLayout {
            Layout.fillWidth: true
            visible: page.preset.available
            spacing: Kirigami.Units.largeSpacing

            Controls.Label {
                Layout.fillWidth: true
                text: page.preset.intro
                wrapMode: Text.Wrap
            }

            Kirigami.FormLayout {
                Layout.fillWidth: true

                ColumnLayout {
                    Kirigami.FormData.label: ""
                    spacing: Kirigami.Units.smallSpacing

                    Controls.CheckBox {
                        id: unmapped

                        objectName: "processUnmappedKeys"
                        text: page.preset.unmappedLabel
                        checked: page.preset.processUnmappedKeys
                        // a tap-hold that decides on another key needs it on
                        enabled: page.changes.editable && !page.preset.unmappedForced
                        onToggled: page.preset.changeUnmappedKeys(checked)
                    }

                    Controls.Label {
                        Layout.fillWidth: true
                        visible: page.preset.unmappedForced
                        text: page.preset.unmappedNeeded
                        wrapMode: Text.Wrap
                        font: Kirigami.Theme.smallFont
                    }
                }

                Kirigami.Separator {
                    Kirigami.FormData.isSection: true
                    Kirigami.FormData.label: page.preset.timingsTitle
                }

                Controls.Label {
                    Layout.fillWidth: true
                    text: page.preset.timingsIntro
                    wrapMode: Text.Wrap
                    font: Kirigami.Theme.smallFont
                }

                Controls.SpinBox {
                    id: tapTimeout

                    Kirigami.FormData.label: page.preset.tapTimeoutLabel
                    objectName: "tapTimeout"
                    Accessible.name: page.preset.tapTimeoutLabel
                    from: 0
                    to: 65535
                    editable: true
                    value: page.preset.tapTimeout
                    enabled: page.changes.editable
                    onValueModified: page.preset.changeTimings(tapTimeout.value, holdTimeout.value)
                }

                Controls.SpinBox {
                    id: holdTimeout

                    Kirigami.FormData.label: page.preset.holdTimeoutLabel
                    objectName: "holdTimeout"
                    Accessible.name: page.preset.holdTimeoutLabel
                    from: 1
                    to: 65535
                    editable: true
                    value: page.preset.holdTimeout
                    enabled: page.changes.editable
                    onValueModified: page.preset.changeTimings(tapTimeout.value, holdTimeout.value)
                }

                Controls.SpinBox {
                    id: oneShotTimeout

                    Kirigami.FormData.label: page.preset.oneShotTimeoutLabel
                    objectName: "oneShotTimeout"
                    Accessible.name: page.preset.oneShotTimeoutLabel
                    from: 1
                    to: 65535
                    editable: true
                    value: page.preset.oneShotTimeout
                    enabled: page.changes.editable
                    onValueModified: page.preset.changeOneShotTimeout(oneShotTimeout.value)
                }

                // the chords (#43): their idle time, and concurrent-tap-hold, which they need and so lock on
                Controls.SpinBox {
                    id: chordsMinIdle

                    Kirigami.FormData.label: page.preset.chordsMinIdleLabel
                    objectName: "chordsMinIdle"
                    Accessible.name: page.preset.chordsMinIdleLabel
                    Accessible.description: page.preset.chordsMinIdleHint
                    from: 5
                    to: 65535
                    editable: true
                    value: page.preset.chordsMinIdle
                    enabled: page.changes.editable
                    onValueModified: page.preset.changeChordsMinIdle(chordsMinIdle.value)
                }

                Controls.Label {
                    Layout.fillWidth: true
                    text: page.preset.chordsMinIdleHint
                    wrapMode: Text.Wrap
                    font: Kirigami.Theme.smallFont
                }

                // the leader sequences (#70): how long the next key may take, and what the keys typed into one do
                Controls.SpinBox {
                    id: sequenceTimeout

                    Kirigami.FormData.label: page.preset.sequenceTimeoutLabel
                    objectName: "sequenceTimeout"
                    Accessible.name: page.preset.sequenceTimeoutLabel
                    from: 1
                    to: 65535
                    editable: true
                    value: page.preset.sequenceTimeout
                    enabled: page.changes.editable
                    onValueModified: page.preset.changeSequenceTimeout(sequenceTimeout.value)
                }

                Controls.ComboBox {
                    id: sequenceMode

                    Kirigami.FormData.label: page.preset.sequenceModeLabel
                    objectName: "sequenceMode"
                    Accessible.name: page.preset.sequenceModeLabel
                    model: page.preset.sequenceModes
                    currentIndex: page.preset.sequenceMode
                    enabled: page.changes.editable
                    onActivated: index => page.preset.changeSequenceMode(index)
                }

                Controls.CheckBox {
                    objectName: "concurrentTapHold"
                    text: page.preset.concurrentLabel
                    checked: page.preset.concurrentTapHold
                    enabled: false
                    Accessible.description: page.preset.concurrentHint
                }

                Controls.Label {
                    Layout.fillWidth: true
                    visible: page.preset.concurrentTapHold
                    text: page.preset.concurrentHint
                    wrapMode: Text.Wrap
                    font: Kirigami.Theme.smallFont
                }

                Kirigami.Separator {
                    Kirigami.FormData.isSection: true
                    Kirigami.FormData.label: page.preset.mouseTitle
                }

                Controls.Label {
                    Layout.fillWidth: true
                    text: page.preset.mouseIntro
                    wrapMode: Text.Wrap
                    font: Kirigami.Theme.smallFont
                }

                Controls.SpinBox {
                    id: wheelInterval

                    Kirigami.FormData.label: page.preset.wheelIntervalLabel
                    objectName: "wheelInterval"
                    Accessible.name: page.preset.wheelIntervalLabel
                    from: 1
                    to: 65535
                    editable: true
                    value: page.preset.wheelInterval
                    enabled: page.changes.editable
                    onValueModified: page.preset.changeMouse(wheelInterval.value, wheelDistance.value, moveInterval.value, moveDistance.value)
                }

                Controls.SpinBox {
                    id: wheelDistance

                    Kirigami.FormData.label: page.preset.wheelDistanceLabel
                    objectName: "wheelDistance"
                    Accessible.name: page.preset.wheelDistanceLabel
                    from: 1
                    to: 30000
                    editable: true
                    value: page.preset.wheelDistance
                    enabled: page.changes.editable
                    onValueModified: page.preset.changeMouse(wheelInterval.value, wheelDistance.value, moveInterval.value, moveDistance.value)
                }

                Controls.SpinBox {
                    id: moveInterval

                    Kirigami.FormData.label: page.preset.moveIntervalLabel
                    objectName: "moveInterval"
                    Accessible.name: page.preset.moveIntervalLabel
                    from: 1
                    to: 65535
                    editable: true
                    value: page.preset.moveInterval
                    enabled: page.changes.editable
                    onValueModified: page.preset.changeMouse(wheelInterval.value, wheelDistance.value, moveInterval.value, moveDistance.value)
                }

                Controls.SpinBox {
                    id: moveDistance

                    Kirigami.FormData.label: page.preset.moveDistanceLabel
                    objectName: "moveDistance"
                    Accessible.name: page.preset.moveDistanceLabel
                    from: 1
                    to: 30000
                    editable: true
                    value: page.preset.moveDistance
                    enabled: page.changes.editable
                    onValueModified: page.preset.changeMouse(wheelInterval.value, wheelDistance.value, moveInterval.value, moveDistance.value)
                }

                Kirigami.Separator {
                    Kirigami.FormData.isSection: true
                    Kirigami.FormData.label: page.preset.defcfgTitle
                }

                Controls.Label {
                    Layout.fillWidth: true
                    text: page.preset.defcfgIntro
                    wrapMode: Text.Wrap
                    font: Kirigami.Theme.smallFont
                }

                Controls.CheckBox {
                    id: continueNoDevs

                    Kirigami.FormData.label: ""
                    objectName: "continueNoDevs"
                    text: page.preset.continueNoDevsLabel
                    checked: page.preset.continueNoDevs
                    enabled: page.changes.editable
                    onToggled: page.preset.changeContinueNoDevs(checked)
                }

                Controls.ComboBox {
                    id: detectMode

                    Kirigami.FormData.label: page.preset.detectModeLabel
                    objectName: "detectMode"
                    Accessible.name: page.preset.detectModeLabel
                    model: [page.preset.detectDefault, page.preset.detectKeyboardOnly, page.preset.detectKeyboardMice, page.preset.detectAny]
                    currentIndex: page.preset.detectMode
                    enabled: page.changes.editable
                    onActivated: index => page.preset.changeDetectMode(index)
                }

                Controls.CheckBox {
                    id: blockUnmapped

                    Kirigami.FormData.label: ""
                    objectName: "blockUnmapped"
                    text: page.preset.blockUnmappedLabel
                    checked: page.preset.blockUnmapped
                    enabled: page.changes.editable
                    onToggled: page.preset.changeBlockUnmapped(checked)
                }

                Controls.SpinBox {
                    id: rapidEventDelay

                    Kirigami.FormData.label: page.preset.rapidEventDelayLabel
                    objectName: "rapidEventDelay"
                    Accessible.name: page.preset.rapidEventDelayLabel
                    from: 0
                    to: 65535
                    editable: true
                    value: page.preset.rapidEventDelay
                    enabled: page.changes.editable
                    onValueModified: page.preset.changeRapidEventDelay(rapidEventDelay.value)
                }

                Controls.CheckBox {
                    id: hardwareRepeat

                    Kirigami.FormData.label: ""
                    objectName: "hardwareRepeat"
                    text: page.preset.hardwareRepeatLabel
                    checked: page.preset.hardwareRepeat
                    enabled: page.changes.editable
                    onToggled: page.preset.changeHardwareRepeat(checked)
                }

                Controls.CheckBox {
                    id: x11Repeat

                    Kirigami.FormData.label: ""
                    objectName: "x11Repeat"
                    text: page.preset.x11RepeatLabel
                    checked: page.preset.x11Repeat
                    enabled: page.changes.editable
                    onToggled: page.preset.changeX11Repeat(checked, x11Delay.value, x11Rate.value)
                }

                Controls.Label {
                    Layout.fillWidth: true
                    text: page.preset.x11Note
                    wrapMode: Text.Wrap
                    font: Kirigami.Theme.smallFont
                }

                Controls.SpinBox {
                    id: x11Delay

                    Kirigami.FormData.label: page.preset.x11DelayLabel
                    objectName: "x11Delay"
                    Accessible.name: page.preset.x11DelayLabel
                    from: 0
                    to: 65535
                    editable: true
                    value: page.preset.x11Delay
                    enabled: page.changes.editable && page.preset.x11Repeat
                    onValueModified: page.preset.changeX11Repeat(true, x11Delay.value, x11Rate.value)
                }

                Controls.SpinBox {
                    id: x11Rate

                    Kirigami.FormData.label: page.preset.x11RateLabel
                    objectName: "x11Rate"
                    Accessible.name: page.preset.x11RateLabel
                    from: 0
                    to: 65535
                    editable: true
                    value: page.preset.x11Rate
                    enabled: page.changes.editable && page.preset.x11Repeat
                    onValueModified: page.preset.changeX11Repeat(true, x11Delay.value, x11Rate.value)
                }
            }

            Kirigami.Heading {
                Layout.fillWidth: true
                level: 3
                text: page.preset.rawTitle
            }

            Controls.Label {
                Layout.fillWidth: true
                text: page.preset.rawIntro
                wrapMode: Text.Wrap
                font: Kirigami.Theme.smallFont
            }

            Controls.TextArea {
                id: rawArea

                Layout.fillWidth: true
                Layout.preferredHeight: Kirigami.Units.gridUnit * 6
                objectName: "rawOptions"
                Accessible.name: page.preset.rawTitle
                font: Kirigami.Theme.fixedWidthFont
                text: page.preset.rawText
                wrapMode: TextEdit.NoWrap
                enabled: page.changes.editable
            }

            Kirigami.InlineMessage {
                id: rawRefused

                Layout.fillWidth: true
                objectName: "rawRefused"
                type: Kirigami.MessageType.Error
                visible: text !== ""
            }

            Controls.Label {
                Layout.fillWidth: true
                visible: rawArea.text !== page.preset.rawText
                text: page.preset.rawUnset
                wrapMode: Text.Wrap
                font: Kirigami.Theme.smallFont
            }

            Controls.Button {
                enabled: page.changes.editable
                action: Kirigami.Action {
                    objectName: "setRawOptions"
                    text: page.preset.rawSetText
                    icon.name: "dialog-ok-apply"
                    onTriggered: rawRefused.text = page.preset.changeRaw(rawArea.text)
                }
            }

            Kirigami.Heading {
                Layout.fillWidth: true
                level: 3
                text: page.preset.devicesTitle
            }

            Controls.Label {
                Layout.fillWidth: true
                text: page.preset.devicesIntro
                wrapMode: Text.Wrap
                font: Kirigami.Theme.smallFont
            }

            Kirigami.InlineMessage {
                Layout.fillWidth: true
                type: Kirigami.MessageType.Warning
                visible: page.preset.unreadable
                text: page.preset.unreadableText
            }

            Controls.Label {
                Layout.fillWidth: true
                visible: keyboards.count === 0 && !page.preset.unreadable
                text: page.preset.noKeyboards
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: Kirigami.Units.smallSpacing

                Repeater {
                    id: keyboards

                    model: page.preset

                    delegate: RowLayout {
                        id: row

                        required property string name
                        required property bool excluded
                        required property bool excludable
                        required property string note

                        Layout.fillWidth: true
                        spacing: Kirigami.Units.largeSpacing

                        Controls.CheckBox {
                            id: box

                            objectName: "keyboard"
                            text: row.name
                            checked: row.excluded
                            enabled: page.changes.editable && row.excludable
                            onToggled: page.preset.exclude(row.name, checked)

                            // a box the session did not change is put back
                            Connections {
                                target: row

                                function onExcludedChanged() {
                                    box.checked = row.excluded;
                                }
                            }
                        }

                        Controls.Label {
                            visible: row.note !== ""
                            text: row.note
                            font: Kirigami.Theme.smallFont
                        }
                    }
                }
            }

            Controls.Button {
                action: Kirigami.Action {
                    objectName: "refreshKeyboards"
                    text: page.preset.refreshText
                    icon.name: "view-refresh"
                    onTriggered: page.preset.refresh()
                }
            }
        }
    }
}
