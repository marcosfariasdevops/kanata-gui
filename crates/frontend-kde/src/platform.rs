//! Qt calls with no cxx-qt-lib binding: the choice of the `QtQuick` Controls style, the fallback icon theme, triggering an action by its name and
//! finding the controls a screen reader would not name.

use cxx_qt_lib::{QQmlApplicationEngine, QString};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qqmlapplicationengine.h");
        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("src/platform.h");

        fn choose_style(engine: &QQmlApplicationEngine);
        fn current_style() -> QString;
        fn choose_icon_theme();
        fn keep_running_without_window();
        fn trigger(engine: &QQmlApplicationEngine, name: &QString) -> bool;
        fn choose(engine: &QQmlApplicationEngine, name: &QString, key: &QString) -> bool;
        fn enter(engine: &QQmlApplicationEngine, name: &QString, text: &QString) -> bool;
        fn loaded(engine: &QQmlApplicationEngine) -> bool;
        fn unnamed_controls(engine: &QQmlApplicationEngine) -> QString;
        fn set_activation_token(token: &QString);
        fn press_key(engine: &QQmlApplicationEngine, key: i32) -> bool;
        fn focused(engine: &QQmlApplicationEngine) -> QString;
        fn shown(engine: &QQmlApplicationEngine, name: &QString) -> bool;
        fn grab(engine: &QQmlApplicationEngine, path: &QString) -> bool;
    }
}

/// Call before loading any QML: honor Union if installed, otherwise fall back to desktop or Basic.
pub fn choose_style(engine: &QQmlApplicationEngine) {
    ffi::choose_style(engine);
}

/// Reports Qt's selected style after the application has loaded.
pub fn current_style() -> String {
    ffi::current_style().to_string()
}

/// Call once the application exists: Breeze is the fallback icon theme, so icons load outside Plasma.
pub fn choose_icon_theme() {
    ffi::choose_icon_theme();
}

/// Call once the application exists: hiding the window to the tray does not end the app.
pub fn keep_running_without_window() {
    ffi::keep_running_without_window();
}

/// Call just before raising the window for a second launch: its activation token, which the compositor wants for the focus.
pub fn set_activation_token(token: &str) {
    ffi::set_activation_token(&QString::from(token));
}

/// Whether the engine made a window: false when its QML failed to load.
pub fn loaded(engine: &QQmlApplicationEngine) -> bool {
    ffi::loaded(engine)
}

/// The visible controls of the engine's windows a screen reader would find without a name, one line each; empty for none.
pub fn unnamed_controls(engine: &QQmlApplicationEngine) -> String {
    ffi::unnamed_controls(engine).to_string()
}

/// Presses and releases the key `key` (a `Qt::Key`) in the engine's window; false when there is none.
pub fn press_key(engine: &QQmlApplicationEngine, key: i32) -> bool {
    ffi::press_key(engine, key)
}

/// The `objectName` of the item with the keyboard focus, or of its nearest ancestor that has one; empty for none.
pub fn focused(engine: &QQmlApplicationEngine) -> String {
    ffi::focused(engine).to_string()
}

/// Whether an object named `name` is visible: an item, or a popup that is open.
pub fn shown(engine: &QQmlApplicationEngine, name: &QString) -> bool {
    ffi::shown(engine, name)
}

/// Triggers the action whose `objectName` is `name` in the engine's windows; false when there is none or it is disabled.
pub fn trigger(engine: &QQmlApplicationEngine, name: &QString) -> bool {
    ffi::trigger(engine, name)
}

/// Picks the entry `key` of the list whose `objectName` is `name`; false when no visible list has it.
pub fn choose(engine: &QQmlApplicationEngine, name: &QString, key: &QString) -> bool {
    ffi::choose(engine, name, key)
}

/// Puts `text` in the field whose `objectName` is `name`, in place of what it holds; false when no visible field has it.
pub fn enter(engine: &QQmlApplicationEngine, name: &QString, text: &QString) -> bool {
    ffi::enter(engine, name, text)
}

/// Writes what the window shows to the PNG `path`; false when there is no window or the file is not written.
pub fn grab(engine: &QQmlApplicationEngine, path: &QString) -> bool {
    ffi::grab(engine, path)
}
