//! A keyboard geometry imported by the user (#46): the file is read, each key gets its code, a refusal names the keys, and
//! the saved board is picked as the physical layout.

use std::fs;

use kanata_gui_core::text::Message;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Checks, Event, GeometryDraft};

use crate::common::Frontend;

const CORNE: &str = include_str!("../../../core/src/geometry/fixtures/corne-info.json");

/// The codes for the keys the legends do not name: the two Shifts, Win, Lower, Raise and Alt.
const SPARE: [u16; 6] = [42, 54, 125, 29, 97, 100];

fn draft(app: &mut Frontend) -> GeometryDraft {
    app.until("the draft", |e| match e {
        Event::GeometryDraft(d) => Some((**d).clone()),
        _ => None,
    })
}

fn refusal(app: &mut Frontend) -> Message {
    app.until("the refusal", |e| match e {
        Event::GeometryRefused(m) => Some(m.clone()),
        _ => None,
    })
}

#[test]
fn a_split_board_is_imported_refused_while_keys_are_wrong_and_then_picked() {
    let world = World::new(hold);
    let dirs = world.dirs();
    fs::create_dir_all(&dirs.config).unwrap();
    let file = dirs.config.join("corne.json");
    fs::write(&file, CORNE).unwrap();
    let mut app = Frontend::start(&world);

    app.ui.import_geometry(file, None);
    let draft = draft(&mut app);
    assert_eq!(draft.keys.len(), 42);
    let suggested: Vec<Option<u16>> = draft.keys.iter().map(|k| k.suggested).collect();

    // the keys the legends leave are named
    app.ui.save_geometry("Corne", suggested.clone());
    let Message::GeometryUnassigned { keys } = refusal(&mut app) else {
        panic!("not the unassigned refusal");
    };
    assert!(keys.contains("\"Shift\""), "{keys}");

    // a code twice is named too
    let mut spare = SPARE.into_iter();
    let mut codes: Vec<Option<u16>> = suggested
        .iter()
        .map(|c| c.or_else(|| spare.next()))
        .collect();
    codes[2] = codes[1];
    app.ui.save_geometry("Corne", codes.clone());
    let Message::GeometryDoubled { keys } = refusal(&mut app) else {
        panic!("not the doubled refusal");
    };
    assert!(keys.contains("\"Q\"") && keys.contains("\"W\""), "{keys}");

    // fixed, it is saved and listed, and picking it makes it the layout in use
    codes[2] = suggested[2];
    app.ui.save_geometry("Corne", codes);
    let saved = app.until("the board saved", |e| match e {
        Event::GeometrySaved(s) => Some(s.clone()),
        _ => None,
    });
    assert_eq!(saved.id, "corne");
    app.ui.pick_custom_layout(&saved.id);
    let checks: Checks = app.until("the checks with the board", |e| match e {
        Event::Checks(c) if c.custom_chosen.is_some() => Some((**c).clone()),
        _ => None,
    });
    assert_eq!(checks.custom_chosen.as_deref(), Some("corne"));
    assert_eq!(checks.custom_layouts.len(), 1);
    assert!(checks.layout.passed());
}

#[test]
fn a_file_that_is_not_a_keyboard_is_refused() {
    let world = World::new(hold);
    let dirs = world.dirs();
    fs::create_dir_all(&dirs.config).unwrap();
    let file = dirs.config.join("nope.json");
    fs::write(&file, "{}").unwrap();
    let mut app = Frontend::start(&world);
    app.ui.import_geometry(file, None);
    assert!(matches!(
        refusal(&mut app),
        Message::GeometryUnreadable { .. }
    ));
}
