//! The smoke test's steps on the preset settings page (#31, #48): its keyboards listed with a screen reader's names, a
//! keyboard left alone, the tap-hold and one-shot timings and `process-unmapped-keys` changed, then applied on trial and
//! kept; a change discarded; the other options drawn, a switch of theirs and the raw list's Set pressed as a click would,
//! and dropped with Discard.

use kanata_gui_session::{Answered, DefcfgOptions, Event, RawOption, TapHoldTimings};

use super::Window;

/// The page's steps.
pub fn run(window: &mut Window) {
    window.press("presetSettings");
    // the settings sent last, which may have come long before the page
    let view = window
        .last(|e| match e {
            Event::PresetSettings(Some(view)) => Some((**view).clone()),
            _ => None,
        })
        .expect("the settings of an app preset");
    assert!(!view.keyboards.is_empty(), "the fake machine has keyboards");
    window.named("the preset settings page");
    window.press("refreshKeyboards");
    let name = view.keyboards[0].name.clone();
    // the session may tell the changes before the settings, so both are looked for from here
    let mark = window.next;
    window.app.session(|session| {
        session.exclude_keyboard(name.clone(), true);
        session.set_unmapped_keys(true);
        session.set_tap_hold_timings(TapHoldTimings {
            tap_timeout: 150,
            hold_timeout: 250,
        });
        session.set_one_shot_timeout(900);
    });
    window.until("the settings changed", |e| {
        matches!(e, Event::PresetSettings(Some(v))
            if v.process_unmapped_keys && v.tap_hold.hold_timeout == 250 && v.one_shot_timeout == 900
                && v.keyboards.iter().any(|k| k.name == name && k.excluded))
        .then_some(())
    });
    window.next = mark;
    window.until("the unapplied change", |e| {
        matches!(e, Event::Changes(c) if c.offers_apply()).then_some(())
    });
    window.named("the preset settings page with changes");
    window.press("applyChanges");
    window.until("the countdown", |e| {
        matches!(e, Event::Changes(c) if c.offers_keep()).then_some(())
    });
    window.named("the preset settings page with a change on trial");
    window.press("keepChanges");
    window.until("the answer", |e| {
        matches!(e, Event::Answered(Answered::Kept)).then_some(())
    });
    // a change dropped with Discard
    window
        .app
        .session(|session| session.exclude_keyboard(name.clone(), false));
    window.until("the keyboard back", |e| {
        matches!(e, Event::Changes(c) if c.offers_apply()).then_some(())
    });
    window.press("discardChanges");
    window.until("no change", |e| {
        matches!(e, Event::Changes(c) if c.editable && !c.unapplied).then_some(())
    });
    window.named("the preset settings page without changes");
    other_options(window);
    window.press("keyboard");
}

/// The other options (#48) drawn on the page: a control of each and the raw list, dropped with Discard.
fn other_options(window: &mut Window) {
    let mark = window.next;
    window.app.session(|session| {
        session.set_defcfg_options(DefcfgOptions {
            block_unmapped_keys: true,
            rapid_event_delay: 12,
            raw: vec![RawOption {
                name: "log-layer-changes".to_owned(),
                value: "no".to_owned(),
            }],
            ..DefcfgOptions::default()
        });
    });
    window.until("the other options", |e| {
        matches!(e, Event::PresetSettings(Some(v)) if v.defcfg.rapid_event_delay == 12 && v.defcfg.raw.len() == 1)
            .then_some(())
    });
    window.named("the preset settings page with the other options");
    // a switch of the section and the raw list's Set button, pressed as a click would
    window.press("continueNoDevs");
    window.until("the switch on", |e| {
        matches!(e, Event::PresetSettings(Some(v)) if v.defcfg.continue_if_no_devs_found)
            .then_some(())
    });
    window.press("setRawOptions");
    // the session may tell the changes before the settings, so they are looked for from the first one
    window.next = mark;
    window.until("the unapplied options", |e| {
        matches!(e, Event::Changes(c) if c.offers_apply()).then_some(())
    });
    window.press("discardChanges");
    window.until("the options dropped", |e| {
        matches!(e, Event::Changes(c) if c.editable && !c.unapplied).then_some(())
    });
}
