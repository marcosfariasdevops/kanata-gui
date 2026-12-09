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

    // The page the drawer shows as current: "keyboard" or "about".
    property string current: ""
    // True once the session said to quit, so closing the window then ends the app.
    property bool quitting: false
    // Whether the first show maximizes the window, as the session restored it.
    property bool startMaximized: false
    // What the Quit question says beside it, in the session's words.
    property string quitText: ""

    title: Words.appTitle
    // shown when the session says so
    visible: false
    width: Kirigami.Units.gridUnit * 50
    height: Kirigami.Units.gridUnit * 34
    minimumWidth: Kirigami.Units.gridUnit * 22
    minimumHeight: Kirigami.Units.gridUnit * 16

    // Puts the page `page`, made by `component`, on the stack in place of the current one.
    function show(page: string, component: Component) {
        if (root.current === page && pageStack.depth > 0) {
            return;
        }
        root.current = page;
        pageStack.clear();
        pageStack.push(component);
    }

    // The window's size goes to the session before it closes or quits, which remembers it (state.toml of kanata-gui-kde).
    function reportWindow() {
        kanata.windowState(root.width, root.height, root.visibility === Window.Maximized);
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
        onFinished: error => header.lastError = error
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

    header: KanataHeader {
        id: header

        kanata: kanata
        onJournalRequested: journalDialog.open()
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
                text: Words.goKeyboard
                icon.name: "input-keyboard"
                checkable: true
                checked: root.current === "keyboard"
                onTriggered: {
                    root.show("keyboard", keyboardPage);
                    checked = Qt.binding(() => root.current === "keyboard");
                }
            },
            Kirigami.Action {
                separator: true
            },
            Kirigami.Action {
                text: Words.goAbout
                icon.name: "help-about"
                checkable: true
                checked: root.current === "about"
                onTriggered: {
                    root.show("about", aboutPage);
                    checked = Qt.binding(() => root.current === "about");
                }
            },
            Kirigami.Action {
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

    KirigamiDialogs.PromptDialog {
        id: quitDialog

        title: Words.quitTitle
        subtitle: root.quitText
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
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
        }
    }

    Component {
        id: keyboardPage

        KeyboardPage {
            kanata: kanata
        }
    }

    Component {
        id: aboutPage

        Kirigami.AboutPage {
            title: Words.pageAbout
            aboutData: AppAbout.data
        }
    }

    Component.onCompleted: root.show("keyboard", keyboardPage)
}
