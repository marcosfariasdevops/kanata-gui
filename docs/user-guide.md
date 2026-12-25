# User guide

How to set up and use Kanata GUI. The words in quotes are the ones on screen; the terms are in the [glossary](glossary.md).

## What you should know first

Kanata GUI runs [kanata](https://github.com/jtroo/kanata), which reads your keyboards directly. For that, your account must be in the `input` and `uinput` groups. **A member of `input` lets every program that runs as you read every keystroke you type, passwords included, and a member of `uinput` lets a program type as a keyboard.** Join only on a machine and an account you trust with that. The app asks for the change once, with an administrator's password, and never runs as root ([ADR 0014](adr/0014-privileged-setup.md)). The [undo](#undoing-the-setup) takes it back.

## Setup

1. Install the packages ([README](../README.md#install)). The first start opens the "Setup" page: kanata needs these before it can remap the keyboard, and each row says what is missing and how to fix it.
2. "Keyboard access": press "Set up access…" and give the administrator's password. The app adds your account to the two groups.
3. Log out and back in. A session that started before the change cannot use the groups yet; the app says so ("Log out and back in for this session to use them").
4. "Other kanata": if another kanata runs or starts at login, it fights this one for the keyboard. For a user unit of yours, "Stop and disable" fixes it. A system service or a process of another user needs root, and the app shows the command to run in a terminal.
5. "Physical layout": pick the keyboard you type on (ANSI, ISO or ABNT2, with or without a numpad). The app only guesses it from the desktop's keyboard layout. "Import keyboard…" adds a split or ergonomic board from a keyboard-layout-editor (KLE) JSON or a QMK `info.json`: you pick each key's key code from a list (keys whose legend names the key are filled in), and the board then appears in the same list. A rotated key (a thumb cluster turned a few degrees) is drawn upright: it keeps its centre and is drawn as the largest upright rectangle of its own proportions that fits inside it, a little smaller, so its neighbours do not overlap. A name already saved is refused, not replaced. A new preset is made on the board picked, and the active preset moves to it as a change you apply or discard (what it does with keys the board does not have goes with them). The other presets keep their own.
6. "Check again", then "Continue" once everything passes.

![The Setup page with the first-run checks](screenshots/setup.png)

## Editing

- The "Keyboard" page shows the shown preset as a keyboard, with the labels of your own layout, and a tab per layer. The base layer is first and cannot be deleted. The button after the last tab adds a layer, and the menu at the end of the row renames, moves and deletes the shown one. The layer kanata is on has a mark on its tab.
- The button at the end of the top bar, on every page, says what kanata is doing ("Running", "Stopped"). Its menu says how the app is connected to kanata and has "Start", or "Restart", and "Stop".
- Pick a key to change what it does. A panel opens under the keyboard, beside it in a wide window, or over it from the bottom in a small one, and the keyboard stays in view: pick another key and the panel goes on with that one. The "Action" list groups the actions and says what each one does: keys ("Remap to a key", "Key with modifiers", "Macro", "Unicode character"), more than one use ("Tap and hold", "Tap dance", "One-shot", "Caps word"), layers, the mouse, and "Disable".
- To choose the output key, search for it by its name or by what it does ("volume"), pick it from a category ("Typing", "Editing", "F1–F24", "Media", "System"), or use "Press it" and press it. While kanata runs it holds the keyboard, so a key pressed there is what kanata sends for it.
- Each choice counts as soon as it is complete, and the panel says what is missing until then. "Reset to default" gives the key back what its cap says. Close the panel with its button or Esc: what you chose stays, as a change you apply or discard.
- The "Presets" page lists your presets: click one to see it on the Keyboard page, which does not change what kanata runs, and press "Apply" to run it. The menu of each row has the rest. "Add preset" offers three starts: "New preset" makes one that passes every key through, and "New from template…" one that starts from a template: "Caps as Esc and Ctrl", "Home-row mods" (which can misfire when you type fast), "Caps and Esc swapped", "Caps word on Caps Lock" (capitals for one word), "One-shot Shift" (a tapped Shift applies to the next key), "Navigation layer" (the arrows on H J K L while you hold Caps Lock), "Space layer" (while you hold Space, the arrows on I J K L, Home, End, Page Up and Page Down around them, and F1 to F12 on the number row) or "Numbers layer" (a numpad under the right hand while you hold Tab); "New text preset" is described below. In a row's menu, "Duplicate", "Rename…" and "Delete…" do what they say. The active preset cannot be deleted, nor can the last one.
- A preset written as a kanata config (text) is shown without actions, and the app leaves its text as it is. "New text preset" makes one, with a starter config, and "Edit text…" opens it in an editor. "Check" asks kanata (`kanata --check`) whether it accepts the text and shows kanata's own words when it does not; "Save" keeps the text whether kanata accepts it or not. For the active text preset, "Apply" checks the text and runs it on trial like any change (below), and Keep saves it; a text kanata refuses is reported and nothing runs, and a revert leaves the saved text as it was. The "Setup" page offers the same for kanata's own config, when it finds one, and for a `.kbd` file you pick. "Import…" also takes a `.kbd` and makes a text preset of it, as written, named after the file; a `.kbd` that has `(include …)` is refused (its path would not mean the same from the app's folder), so paste the included text into it first. Importing runs nothing: the text is checked by kanata before it runs, and `cmd` is flagged as above. "Convert to app preset…" in a text preset's menu makes an app preset of it, named after it with a number added, which the visual editor opens; the text preset stays as it was. kanata's own parser reads the text, so the app preset does what the text does, but it keeps only what an app preset can hold: the names of aliases, the comments and the layout of the text are lost. The `defcfg` options the preset holds (its settings and raw options) come with it. A text with anything an app preset cannot hold (a form such as `defseq` or `defoverrides`, a `defcfg` option the app never writes (`danger-*`, or one the app decides itself), an action such as `fork` or `tap-dance-eager`, a key the keyboard layout does not have) is not converted at all: a dialog lists every such construct, in kanata's words, and nothing is saved. A text preset runs only as kanata reads it, so running one, or leaving one, restarts kanata. A text that uses `cmd` (`danger-enable-cmd`, or an action that runs a program) is flagged before it runs: the bundled kanata is built without `cmd`, so it refuses such a text, and with a kanata of your own the app asks you first.
- Edits are not live: "The preset has changes that are not applied." "Discard" drops them.

![The keyboard view of a running preset](screenshots/keyboard.png)

![Editing what a key does](screenshots/key-edit.png)

## Apply, then keep or revert

"Apply" writes the config, has `kanata --check` validate it and starts or restarts kanata on it. If kanata refuses it, the app reverts to the previous config by itself and says why.

![A change on trial, kept or reverted](screenshots/keep-or-revert.png)

A change that runs is on trial: "Keep these changes? Reverting in N seconds." The countdown starts at 20 seconds. "Keep" makes it the active preset; "Revert" goes back at once. If you do nothing, the timer reverts it, even if you closed the app ([ADR 0012](adr/0012-revert-outlives-the-app.md)). This is the safety net for a mapping that makes the keyboard unusable. You cannot apply again before you keep or revert.

## Emergency exit

If the keyboard does not work, press **Left Ctrl, Space and Esc together**: kanata stops and the keyboard is as it was. The app shows this next to the question.

## Settings and problems

- "Settings": "Follow the active layer" makes the view switch to the layer kanata is on; "TCP port" is the port the app reads the layer through, on this computer only; "kanata program" picks another kanata than the bundled one.
- "Start at login" starts the app when you log in: with its window hidden in the tray when the desktop has a tray, with its window otherwise. It is a file in `~/.config/autostart` (in a Flatpak, a request to the desktop's Background portal, which may ask you first; the app remembers the portal's last answer, since the portal cannot be asked, so a change made in the desktop's own settings shows here after the next change). If the desktop refuses or does not answer, the switch keeps what it was and a note says why. "Start kanata at login" is separate: it enables kanata's user unit, so kanata runs whether the app is open or not; it writes the active preset's config for the unit, so kanata need not have run from the app, but needs the app to have found kanata. Run by hand, `--minimized` starts the app the same way as the login does; the autostart entry runs it with `--autostart`, which does nothing when another instance is already running. If the tray goes away while the window is hidden, the window comes back.
- Global shortcuts: the app registers three actions with the desktop's GlobalShortcuts portal while it runs (and so, with "Start at login" and the tray, with the window closed): turn kanata on or off, apply the next preset and apply the previous preset. None has a key at first; assign one in the desktop's own shortcut settings (in Plasma, System Settings, Shortcuts, under the app's name). Next and previous go through the presets the tray offers, the ones kept at least once, in the list's order and wrapping around, with no revert countdown; with one such preset nothing happens. The Settings page lists the three actions with the shortcut assigned to each, or "not assigned", and says why when the desktop refused or has no portal. The desktop matches a shortcut against what kanata outputs, not against the physical keys, so a key kanata remaps counts as the key it becomes. A desktop without the portal has no global shortcuts.
- Closing the window keeps the app in the tray while the desktop has one; the tray's "Open" shows the window again and "Quit" quits. Without a tray, closing the window quits.
- When kanata does not start, "Show journal" shows its last lines, and "Copy diagnostics" in the "Setup" page's menu puts a report on the clipboard for an issue.
- Quitting the app does not stop kanata. Stop it first to get the keyboard back as it was.
- Presets and settings are in `$XDG_CONFIG_HOME/kanata-gui` (default `~/.config/kanata-gui`); the generated config and the revert record are in `$XDG_STATE_HOME/kanata-gui` (default `~/.local/state/kanata-gui`) ([ADR 0010](adr/0010-settings-and-state.md)).

## Undoing the setup

Open the "Setup" page and choose "Undo the setup…" in its menu. It stops kanata, removes its service from your account and takes your account out of the `input` and `uinput` groups, which asks for an administrator's password. Your presets and settings are kept unless you tick "Also delete my presets and settings". The groups apply until you log out, so log out and back in afterwards.

The program files, the udev rule and the `uinput` group belong to the package `kanata-gui-common`; uninstalling it removes them. In a Flatpak the app shows the commands to run on the host instead.
