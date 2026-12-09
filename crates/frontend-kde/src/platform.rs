//! Qt calls with no cxx-qt-lib binding: the choice of the `QtQuick` Controls style.

use cxx_qt_lib::{QQmlApplicationEngine, QString};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qqmlapplicationengine.h");
        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;
        include!("src/platform.h");

        fn choose_style(engine: &QQmlApplicationEngine);
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        fn set_activation_token(token: &QString);
    }
}

/// Call before loading any QML: `org.kde.desktop` unless another style is chosen, or Qt's Basic one when it is missing.
pub fn choose_style(engine: &QQmlApplicationEngine) {
    ffi::choose_style(engine);
}

/// Call just before raising the window for a second launch: its activation token, which the compositor wants for the focus.
pub fn set_activation_token(token: &str) {
    ffi::set_activation_token(&QString::from(token));
}
