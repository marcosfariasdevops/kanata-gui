//! The smoke test's steps on the preferences: a port set and back to the default, the global shortcuts as the desktop
//! tells them, the layer followed, the keyboard import's dialog opened and closed, then a port another program listens on,
//! refused.

use std::net::TcpListener;

use kanata_gui_core::text::Message;
use kanata_gui_session::fake::World;
use kanata_gui_session::{Event, ShortcutAction, ShortcutsState};

use super::Window;

/// The page's steps.
pub fn run(window: &mut Window, world: &World) {
    window.press("win.preferences");
    assert!(
        window.app.shown("preferencesDialog"),
        "the preferences are not shown"
    );
    let free = TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .expect("a free port")
        .port();
    window.app.session(|session| session.set_port(Some(free)));
    window.until("the port set", |e| {
        matches!(e, Event::Settings(s) if s.port == Some(free)).then_some(())
    });
    window.named("the preferences");
    // the global shortcuts: one assigned and the others not, then a failure with its reason
    let assigned = ShortcutsState::Bound(vec![
        (ShortcutAction::Toggle, "Ctrl+Alt+K".to_owned()),
        (ShortcutAction::NextPreset, String::new()),
        (ShortcutAction::PreviousPreset, String::new()),
    ]);
    world.shortcuts.change(assigned.clone());
    window.until("the shortcuts", |e| {
        matches!(e, Event::Shortcuts(s) if *s == assigned).then_some(())
    });
    window.named("the preferences with shortcuts");
    world
        .shortcuts
        .change(ShortcutsState::Failed(Message::ShortcutsRefused));
    window.until("the shortcuts refused", |e| {
        matches!(e, Event::Shortcuts(ShortcutsState::Failed(_))).then_some(())
    });
    window.named("the preferences with the shortcuts refused");
    window.press("useDefaultPort");
    window.until("the default port", |e| {
        matches!(e, Event::Settings(s) if s.port.is_none()).then_some(())
    });
    window.app.session(|session| session.set_follow_layer(true));
    window.until("the follow setting", |e| {
        matches!(e, Event::Settings(s) if s.follow_layer).then_some(())
    });
    window.named("the preferences with the follow setting on");
    keyboard_import(window);
    let taken = TcpListener::bind("127.0.0.1:0").expect("a port to hold");
    let port = taken.local_addr().expect("its address").port();
    window.app.session(|session| session.set_port(Some(port)));
    window.until("the refusal", |e| {
        matches!(e, Event::SettingsRefused(_)).then_some(())
    });
    window.named("the preferences with the port refused");
    drop(taken);
    window.close_dialogs();
}

/// The keyboard import (#46): the preferences have the layout picker and the button that opens the import dialog, which closes as
/// Esc closes it.
fn keyboard_import(window: &Window) {
    assert!(
        window.app.shown("layoutPicker"),
        "the preferences have no layout picker"
    );
    window.press("importKeyboard");
    assert!(
        window.app.shown("geometryImportDialog"),
        "the button opens no dialog"
    );
    window.named("the keyboard import dialog");
    window.close_dialogs();
    window.wait_for("the keyboard import dialog closed", |app| {
        !app.shown("geometryImportDialog")
    });
    // the import's dialog closed with every dialog open, the preferences among them
    window.press("win.preferences");
}
