pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.kanatagui

// The shell: the pages behind a sidebar that becomes a drawer when the window is narrow, and the questions the session asks. A
// page is a Component below and an action of the drawer; each has kanata's state at the end of its toolbar (KanataAction).
Kirigami.ApplicationWindow {
    id: root

    // The page the drawer shows as current: "keyboard", "presets", "presetSettings", "setup", "settings" or "about".
    property string current: ""
    // True while the main page waits for the checks: the Setup page then leads to it.
    property bool waiting: false
    // True once the session said to quit, so closing the window then ends the app.
    property bool quitting: false
    // Whether the first show maximizes the window, as the session restored it.
    property bool startMaximized: false
    // What the Quit question says beside it, in the session's words.
    property string quitText: ""
    // The size the window last had while neither maximized, minimized nor full screen, and whether it was last maximized:
    // what the session remembers, since a maximized or minimized window's own size is not the one to restore.
    property int windowedWidth: 0
    property int windowedHeight: 0
    property bool lastMaximized: false

    title: Words.appTitle
    // shown when the session says so
    visible: false
    width: Kirigami.Units.gridUnit * 50
    height: Kirigami.Units.gridUnit * 34
    minimumWidth: Kirigami.Units.gridUnit * 22
    minimumHeight: Kirigami.Units.gridUnit * 16

    // Puts the page `page`, made by `component`, on the stack in place of the current one.
    function showPage(page: string, component: Component) {
        if (root.current === page && pageStack.depth > 0) {
            return;
        }
        root.current = page;
        pageStack.clear();
        pageStack.push(component);
    }

    // The window's size goes to the session before it closes or quits, which remembers it (state.toml of kanata-gui-kde).
    function reportWindow() {
        kanataStatus.windowState(root.windowedWidth, root.windowedHeight, root.lastMaximized);
    }

    function noteSize() {
        if (root.visibility === Window.Windowed) {
            root.windowedWidth = root.width;
            root.windowedHeight = root.height;
        }
    }

    onWidthChanged: root.noteSize()
    onHeightChanged: root.noteSize()
    onVisibilityChanged: {
        if (root.visibility === Window.Maximized) {
            root.lastMaximized = true;
        } else if (root.visibility === Window.Windowed) {
            root.lastMaximized = false;
            root.noteSize();
        }
    }

    function raiseWindow() {
        if (root.startMaximized) {
            root.startMaximized = false;
            root.showMaximized();
        } else if (root.visibility === Window.Hidden || root.visibility === Window.Minimized) {
            root.showNormal();
        }
        root.raise();
        root.requestActivate();
    }

    // the session says whether closing quits or asks first (onConfirmQuit)
    onClosing: close => {
        if (!root.quitting) {
            close.accepted = false;
            root.reportWindow();
            kanataStatus.windowClosed();
        }
    }

    KanataStatus {
        id: kanataStatus

        onRestoreWindow: (width, height, maximized) => {
            if (width > 0 && height > 0) {
                root.width = width;
                root.height = height;
            }
            root.startMaximized = maximized;
        }
        onShowWindow: root.raiseWindow()
        onHideWindow: root.hide()
        onDiagnosticsReady: report => {
            clipboard.text = report;
            clipboard.selectAll();
            clipboard.copy();
            root.showPassiveNotification(Words.diagnosticsCopied);
        }
        onConfirmQuit: note => {
            root.quitText = note;
            root.raiseWindow();
            quitDialog.open();
        }
        onQuit: code => {
            root.quitting = true;
            Qt.exit(code);
        }
    }

    // The first-run checks: the first ones say which page the window opens on, since the main page waits for them.
    Checks {
        id: firstChecks

        onKnownChanged: {
            root.waiting = !firstChecks.passed;
            root.showPage(firstChecks.passed ? "keyboard" : "setup", firstChecks.passed ? keyboardPage : setupPage);
        }
    }

    // The settings, which the settings page shows; here from the start, so it hears the session's first events.
    Settings {
        id: appSettings
    }

    // The settings of the active preset, which its page shows; here from the start, so it hears the session's first events.
    PresetSettingsModel {
        id: presetSettings
    }

    // Quit has a key and is in the tray icon's menu; the drawer holds pages only (ADR 0034)
    Kirigami.Action {
        id: quitAction

        objectName: "quit"
        text: Words.quit
        shortcut: StandardKey.Quit
        onTriggered: {
            root.reportWindow();
            kanataStatus.quitChosen();
        }
    }

    globalDrawer: Kirigami.GlobalDrawer {
        title: Words.appTitle
        titleIcon: AppAbout.appId
        isMenu: false
        // a sidebar beside the page while the window has room for both, as in System Settings; a drawer behind the
        // toolbar's button when it has not
        modal: !root.wideScreen
        handleVisible: modal

        actions: [
            Kirigami.Action {
                objectName: "keyboard"
                text: Words.goKeyboard
                // the main page waits for the checks
                enabled: firstChecks.passed
                icon.name: "input-keyboard"
                checkable: true
                checked: root.current === "keyboard"
                onTriggered: {
                    root.showPage("keyboard", keyboardPage);
                    checked = Qt.binding(() => root.current === "keyboard");
                }
            },
            Kirigami.Action {
                objectName: "presets"
                text: Words.goPresets
                icon.name: "document-multiple"
                checkable: true
                checked: root.current === "presets"
                onTriggered: {
                    root.showPage("presets", presetsPage);
                    checked = Qt.binding(() => root.current === "presets");
                }
            },
            Kirigami.Action {
                objectName: "presetSettings"
                text: presetSettings.goText
                enabled: firstChecks.passed
                icon.name: "document-properties"
                checkable: true
                checked: root.current === "presetSettings"
                onTriggered: {
                    root.showPage("presetSettings", presetSettingsPage);
                    checked = Qt.binding(() => root.current === "presetSettings");
                }
            }
        ]

        // what is not a page of the keyboard and its presets, at the foot of the drawer
        footer: ColumnLayout {
            spacing: 0

            Kirigami.Separator {
                Layout.fillWidth: true
            }

            Controls.ItemDelegate {
                Layout.fillWidth: true
                highlighted: checked
                action: Kirigami.Action {
                    objectName: "setup"
                    text: Words.pageSetup
                    icon.name: "tools-wizard"
                    checkable: true
                    checked: root.current === "setup"
                    onTriggered: {
                        root.showPage("setup", setupPage);
                        checked = Qt.binding(() => root.current === "setup");
                    }
                }
            }

            Controls.ItemDelegate {
                Layout.fillWidth: true
                highlighted: checked
                action: Kirigami.Action {
                    objectName: "settings"
                    text: Words.pageSettings
                    icon.name: "settings-configure"
                    shortcut: StandardKey.Preferences
                    checkable: true
                    checked: root.current === "settings"
                    onTriggered: {
                        root.showPage("settings", settingsPage);
                        checked = Qt.binding(() => root.current === "settings");
                    }
                }
            }

            Controls.ItemDelegate {
                Layout.fillWidth: true
                highlighted: checked
                action: Kirigami.Action {
                    objectName: "about"
                    text: Words.pageAbout
                    icon.name: "help-about"
                    checkable: true
                    checked: root.current === "about"
                    onTriggered: {
                        root.showPage("about", aboutPage);
                        checked = Qt.binding(() => root.current === "about");
                    }
                }
            }
        }
    }

    // Qt Quick has no clipboard of its own: a text edit that copies its text is the way to put the report on it
    TextEdit {
        id: clipboard

        visible: false
    }

    KirigamiDialogs.PromptDialog {
        id: quitDialog

        maximumWidth: Kirigami.Units.gridUnit * 25
        title: Words.quitTitle
        subtitle: root.quitText
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                objectName: "quitConfirmed"
                text: Words.quitButton
                icon.name: "application-exit"
                onTriggered: {
                    quitDialog.close();
                    kanataStatus.quitConfirmed();
                }
            }
        ]
    }

    Component {
        id: keyboardPage

        KeyboardPage {
            kanata: kanataStatus
        }
    }

    Component {
        id: presetsPage

        PresetsPage {
            kanata: kanataStatus
        }
    }

    Component {
        id: presetSettingsPage

        PresetSettingsPage {
            kanata: kanataStatus
            preset: presetSettings
        }
    }

    Component {
        id: setupPage

        SetupPage {
            kanata: kanataStatus
            checks: firstChecks
            leads: root.waiting
            onContinueRequested: {
                root.waiting = false;
                root.showPage("keyboard", keyboardPage);
            }
        }
    }

    Component {
        id: settingsPage

        SettingsPage {
            kanata: kanataStatus
            settings: appSettings
            checks: firstChecks
        }
    }

    Component {
        id: aboutPage

        Kirigami.AboutPage {
            title: Words.pageAbout
            aboutData: AppAbout.data
            actions: [
                KanataAction {
                    kanata: kanataStatus
                }
            ]
            header: KanataBanners {
                kanata: kanataStatus
            }
        }
    }
}
