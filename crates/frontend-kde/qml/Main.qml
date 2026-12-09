pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.kanatagui

// The shell: kanata's state over every page (KanataHeader), the pages behind a sidebar that becomes a drawer when the window
// is narrow, and the questions the session asks. A page is a Component below and an action of the drawer.
Kirigami.ApplicationWindow {
    id: root

    // The page the drawer shows as current: "checks", "keyboard", "presets", "presetSettings", "settings", "setup" or "about".
    property string current: ""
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
        kanata.windowState(root.windowedWidth, root.windowedHeight, root.lastMaximized);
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
            kanata.windowClosed();
        }
    }

    Kanata {
        id: kanata

        onRestoreWindow: (width, height, maximized) => {
            if (width > 0 && height > 0) {
                root.width = width;
                root.height = height;
            }
            root.startMaximized = maximized;
        }
        onShowWindow: root.raiseWindow()
        onHideWindow: root.hide()
        onFinished: error => header.lastError = error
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
        id: checks

        onKnownChanged: root.showPage(checks.passed ? "keyboard" : "checks", checks.passed ? keyboardPage : checksPage)
    }

    // The settings, which the settings page shows; here from the start, so it hears the session's first events.
    Settings {
        id: settings
    }

    // The settings of the active preset, which its page shows; here from the start, so it hears the session's first events.
    PresetSettingsModel {
        id: presetSettings
    }

    // Kirigami moves the header by the sidebar's width to the left (x = -contentItem.x), as it does its own header, which sits in the
    // content item; this one is in the window, so the slot takes the move and the header stays at the window's left edge
    header: Item {
        id: headerSlot

        implicitHeight: header.implicitHeight

        KanataHeader {
            id: header

            x: -headerSlot.x
            width: headerSlot.width
            kanata: kanata
            onJournalRequested: journalDialog.open()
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
                objectName: "checks"
                text: Words.goChecks
                icon.name: "checkmark"
                checkable: true
                checked: root.current === "checks"
                onTriggered: {
                    root.showPage("checks", checksPage);
                    checked = Qt.binding(() => root.current === "checks");
                }
            },
            Kirigami.Action {
                objectName: "keyboard"
                text: Words.goKeyboard
                // the main page waits for the checks
                enabled: checks.passed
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
                enabled: checks.passed
                icon.name: "document-properties"
                checkable: true
                checked: root.current === "presetSettings"
                onTriggered: {
                    root.showPage("presetSettings", presetSettingsPage);
                    checked = Qt.binding(() => root.current === "presetSettings");
                }
            },
            Kirigami.Action {
                objectName: "settings"
                text: Words.goSettings
                icon.name: "settings-configure"
                checkable: true
                checked: root.current === "settings"
                onTriggered: {
                    root.showPage("settings", settingsPage);
                    checked = Qt.binding(() => root.current === "settings");
                }
            },
            Kirigami.Action {
                objectName: "setup"
                text: Words.goSetup
                icon.name: "configure"
                checkable: true
                checked: root.current === "setup"
                onTriggered: {
                    root.showPage("setup", setupPage);
                    checked = Qt.binding(() => root.current === "setup");
                }
            },
            Kirigami.Action {
                separator: true
            },
            Kirigami.Action {
                objectName: "about"
                text: Words.goAbout
                icon.name: "help-about"
                checkable: true
                checked: root.current === "about"
                onTriggered: {
                    root.showPage("about", aboutPage);
                    checked = Qt.binding(() => root.current === "about");
                }
            },
            Kirigami.Action {
                objectName: "copyDiagnostics"
                text: Words.copyDiagnostics
                icon.name: "edit-copy"
                onTriggered: kanata.copyDiagnostics()
            },
            Kirigami.Action {
                objectName: "quit"
                text: Words.quit
                icon.name: "application-exit"
                shortcut: StandardKey.Quit
                onTriggered: {
                    root.reportWindow();
                    kanata.quitChosen();
                }
            }
        ]
    }

    // Qt Quick has no clipboard of its own: a text edit that copies its text is the way to put the report on it
    TextEdit {
        id: clipboard

        visible: false
    }

    KirigamiDialogs.PromptDialog {
        id: quitDialog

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
                    kanata.quitConfirmed();
                }
            }
        ]
    }

    // the journal's last lines of a unit that failed, as systemd wrote them
    KirigamiDialogs.Dialog {
        id: journalDialog

        title: kanata.journalTitle
        standardButtons: KirigamiDialogs.Dialog.Close
        preferredWidth: Kirigami.Units.gridUnit * 36

        Controls.TextArea {
            readOnly: true
            wrapMode: TextEdit.Wrap
            textFormat: TextEdit.PlainText
            font: Kirigami.Theme.fixedWidthFont
            text: kanata.journal
            Accessible.name: kanata.journalTitle
        }
    }

    Component {
        id: checksPage

        ChecksPage {
            checks: checks
            onContinueRequested: root.showPage("keyboard", keyboardPage)
        }
    }

    Component {
        id: keyboardPage

        KeyboardPage {
            kanata: kanata
        }
    }

    Component {
        id: presetsPage

        PresetsPage {}
    }

    Component {
        id: presetSettingsPage

        PresetSettingsPage {
            preset: presetSettings
        }
    }

    Component {
        id: settingsPage

        SettingsPage {
            settings: settings
            checks: checks
        }
    }

    Component {
        id: setupPage

        SetupPage {}
    }

    Component {
        id: aboutPage

        Kirigami.AboutPage {
            title: Words.pageAbout
            aboutData: AppAbout.data
        }
    }
}
