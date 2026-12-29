#pragma once

#include <QtQml/QQmlApplicationEngine>

// Picks the org.kde.desktop QtQuick Controls style where no style is chosen and it is installed, as Plasma's platform theme
// does; honors org.kde.union when selected and present, otherwise falls back to desktop and then Basic.
void choose_style(const QQmlApplicationEngine& engine);

// Reports the selected Qt Quick Controls style.
QString current_style();

// Makes Breeze the theme Qt looks in for an icon the current theme lacks, as KIconTheme::initTheme() does for KDE apps, so the
// icons load outside Plasma (GNOME, a window manager); a no-op where Breeze is not installed. Call it once the application exists.
void choose_icon_theme();

// Triggers the first object named `name` (its objectName) under the engine's root objects, an action or a button, as a click on
// it would; false when there is none or it is disabled.
bool trigger(const QQmlApplicationEngine& engine, const QString& name);

// Picks, in the list named `name`, the entry whose key in the list's `keys` is `key`, as the user does; false when there is no such
// visible and enabled list or entry.
bool choose(const QQmlApplicationEngine& engine, const QString& name, const QString& key);

// Puts `text` in the visible and enabled field named `name`, in place of what it holds; false when there is none.
bool enter(const QQmlApplicationEngine& engine, const QString& name, const QString& text);

// The visible controls of the engine's windows (buttons, fields, boxes, list items...) that a screen reader would find
// without a name, neither their own nor a label's, one per line: their class, objectName and role; empty when there is none.
// It makes accessibility active first, as a screen reader does.
QString unnamed_controls(const QQmlApplicationEngine& engine);

// Keeps the application running when its last window hides or closes: the tray is the app while the window is away (#26).
void keep_running_without_window();

// Hands the activation token of a second launch to Qt, which a Wayland compositor asks for before it lets a window take the
// focus; call it just before the window is raised.
void set_activation_token(const QString& token);

// Presses and releases the key `key` (a Qt::Key) in the engine's window, as the keyboard does: the item with the focus gets
// it. False when there is no window.
bool press_key(const QQmlApplicationEngine& engine, int key);

// The objectName of the item with the keyboard focus in the engine's window, or of its nearest ancestor that has one; empty
// for none.
QString focused(const QQmlApplicationEngine& engine);

// Whether an object named `name` under the engine's root objects is visible (an item, or a popup that is open).
bool shown(const QQmlApplicationEngine& engine, const QString& name);

// Whether the engine made a root object, the window: false when its QML failed to load.
bool loaded(const QQmlApplicationEngine& engine);

// Writes what the engine's window shows to `path` as a PNG, as the window drew it; false when there is no window or the file is not
// written. For the screenshots of docs/screenshots (scripts/dev/screenshots.sh).
bool grab(const QQmlApplicationEngine& engine, const QString& path);
