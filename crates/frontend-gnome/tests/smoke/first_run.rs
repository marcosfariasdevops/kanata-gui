//! The smoke test's steps on the Setup page, where the window opens: run again, kanata's own config made a text preset (#66), the guessed layout
//! kept, then on to the keyboard page.

use kanata_gui_session::Event;

use super::Window;

/// The page's steps.
pub fn run(window: &mut Window) {
    window.named("the Setup page");
    window.press("checkAgain");
    window.until("the checks running again", |e| {
        matches!(e, Event::Checks(c) if c.busy).then_some(())
    });
    window.until("the checks run again", |e| {
        matches!(e, Event::Checks(c) if !c.busy).then_some(())
    });
    // kanata's own config, offered on the page and made a text preset: the first preset, so the active one
    window.press("importFoundConfig");
    window.until("kanata's own config imported", |e| {
        matches!(e, Event::PresetImported(name) if *name == "kanata").then_some(())
    });
    window.named("the Setup page with kanata's config imported");
    window.press("useThisLayout");
    window.until("the checks passed", |e| {
        matches!(e, Event::Checks(c) if c.passed()).then_some(())
    });
    window.press("checksContinue");
    assert!(
        !window.app.shown("checksContinue"),
        "Continue left the Setup page on screen"
    );
}
