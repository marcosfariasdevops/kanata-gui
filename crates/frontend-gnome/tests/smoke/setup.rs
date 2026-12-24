//! The smoke test's steps on the setup page: the undo's question, confirmed with the presets kept; our unit and the
//! groups go.

use kanata_gui_session::{Event, Unit};

use super::Window;

/// The page's steps.
pub fn run(window: &mut Window) {
    window.press("setup");
    window.named("the Setup page");
    window.press("win.undo-setup");
    window.named("the undo question");
    window.answer("undoConfirmed");
    // the unit's state is told before the end of the undo
    window.state("kanata gone with its unit", |s| {
        s.unit == Unit::NotInstalled
    });
    let undone = window.until("the end of the undo", |e| match e {
        Event::Undone(undone) => Some(undone.clone()),
        _ => None,
    });
    assert!(undone.worked(), "the undo ended with {undone:?}");
    window.named("the Setup page after the undo");
}
