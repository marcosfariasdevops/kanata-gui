//! The smoke test's steps on the Presets page: a preset made from a template, a new preset made with its button, shown in
//! place of the active one and the active one shown again, both marks on the page; the new preset run on trial and kept,
//! then the first one again; the text editor; a preset imported from a file, then the same file again, whose name is taken
//! so the page asks for another; and a `.kbd` imported as a text preset. File dialogs are the portal's, which a test cannot
//! drive, so the imports are the session's commands the dialogs send.

use std::time::Instant;

use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::Preset;
use kanata_gui_core::templates::Template;
use kanata_gui_core::text;
use kanata_gui_session::{Answered, Event, Session, Verdict};

use super::{WAIT, Window};

/// The page's steps.
pub fn run(window: &mut Window) {
    window.press("presets");
    // the list sent last, which may have come long before the page
    let active = window
        .last(|e| match e {
            Event::Presets(list) => list.active().map(str::to_owned),
            _ => None,
        })
        .expect("an active preset");
    window.named("the presets page");
    new_from_template(window);
    window.press("win.new-preset");
    window.until("the new preset", |e| {
        matches!(e, Event::Presets(l) if l.get("New preset").is_some()).then_some(())
    });
    window
        .app
        .session(|session| session.select_preset("New preset".to_owned()));
    window.until("the new preset shown", |e| {
        matches!(e, Event::Presets(l) if l.selected() == Some("New preset")).then_some(())
    });
    window.named("the presets page with both marks");
    window
        .app
        .session(|session| session.select_preset(active.clone()));
    window.until("the active preset shown again", |e| {
        matches!(e, Event::Presets(l) if l.selected() == Some(active.as_str())).then_some(())
    });
    // the new preset run on trial and kept, then the first one again
    for name in ["New preset", active.as_str()] {
        window
            .app
            .session(|session| session.switch_preset(name.to_owned()));
        window.until("the switch", |e| {
            matches!(e, Event::Applied(Ok(_))).then_some(())
        });
        window.until("the countdown", |e| {
            matches!(e, Event::Changes(c) if c.offers_keep()).then_some(())
        });
        window.app.session(Session::keep_changes);
        window.until("the switch kept", |e| {
            matches!(e, Event::Answered(Answered::Kept)).then_some(())
        });
    }
    window.until("the first preset active again", |e| {
        matches!(e, Event::Presets(l) if l.active() == Some(active.as_str()) && !l.locked)
            .then_some(())
    });
    text_editor(window);
    imports(window);
    window.press("keyboard");
}

/// The templates (#36): the dialog the button opens lists each one with its line, and a choice makes the preset, shown on
/// the list under the template's name.
fn new_from_template(window: &mut Window) {
    window.press("win.new-from-template");
    assert!(
        window.app.shown("templateDialog"),
        "the button opens no dialog"
    );
    window.named("the templates dialog");
    window.press("template1");
    let name = text::english(&Template::HomeRowMods.name());
    window.until("the preset from the template", |e| {
        matches!(e, Event::Presets(l) if l.get(&name).is_some()).then_some(())
    });
    window.wait_for("the templates dialog closed", |app| {
        !app.shown("templateDialog")
    });
}

/// The text editor (#29): a new text preset opened in the editor, kanata's answer to its text, the text saved, and the
/// editor closed.
fn text_editor(window: &mut Window) {
    window.press("win.new-text-preset");
    window.until("the new text preset", |e| {
        matches!(e, Event::Presets(l) if l.get("New text preset").is_some()).then_some(())
    });
    // the row's Edit button opens the first text preset's text; this one is opened by name
    window
        .app
        .session(|session| session.open_text("New text preset".to_owned()));
    window.until("the text", |e| {
        matches!(e, Event::TextOpened(o) if o.name == "New text preset").then_some(())
    });
    assert!(
        window.app.shown("textEditorDialog"),
        "the editor is not open"
    );
    window.named("the text editor");
    window.press("textCheck");
    window.until("kanata's answer", |e| {
        matches!(e, Event::TextChecked(c) if c.verdict == Verdict::Valid).then_some(())
    });
    window.named("the text editor with kanata's answer");
    window.press("textSave");
    window.until("the text saved", |e| {
        matches!(e, Event::TextSaved(name) if name == "New text preset").then_some(())
    });
    window.close_dialogs();
    window.wait_for("the editor closed", |app| !app.shown("textEditorDialog"));
}

/// A preset imported from a file, then the same file again, whose name is taken: the page asks for another, and Cancel
/// leaves it; a `.kbd` imported as a text preset (#66).
fn imports(window: &mut Window) {
    let stem = format!("kanata-gui-smoke-import-{}", std::process::id());
    let file = std::env::temp_dir().join(format!("{stem}.json"));
    std::fs::write(
        &file,
        kanata_gui_core::transfer::to_json(&Preset::new(LayoutId::Ansi)).unwrap(),
    )
    .unwrap();
    let again = file.clone();
    window.app.session(|session| session.import_preset(again));
    window.until("the imported preset", |e| {
        matches!(e, Event::PresetImported(name) if *name == stem).then_some(())
    });
    window.until("the imported preset listed", |e| {
        matches!(e, Event::Presets(l) if l.get(&stem).is_some()).then_some(())
    });
    let again = file.clone();
    window.app.session(|session| session.import_preset(again));
    window.until("the name clash", |e| {
        matches!(e, Event::ImportClash(c) if c.suggested == format!("{stem} 2")).then_some(())
    });
    window.named("the presets page with an imported preset and the name question");
    window.answer("cancel");
    std::fs::remove_file(&file).unwrap();
    let kbd_stem = format!("kanata-gui-smoke-kbd-{}", std::process::id());
    let kbd = std::env::temp_dir().join(format!("{kbd_stem}.kbd"));
    std::fs::write(&kbd, kanata_gui_core::text_preset::STARTER).unwrap();
    let again = kbd.clone();
    window.app.session(|session| session.import_preset(again));
    window.until("the imported config", |e| {
        matches!(e, Event::PresetImported(name) if *name == kbd_stem).then_some(())
    });
    window.until("the imported config listed", |e| {
        matches!(e, Event::Presets(l) if l.get(&kbd_stem).is_some()).then_some(())
    });
    std::fs::remove_file(&kbd).unwrap();
    let end = Instant::now() + WAIT;
    while window.app.close_dialogs() > 0 {
        assert!(Instant::now() < end, "a dialog stays open");
        window.settle();
    }
}
