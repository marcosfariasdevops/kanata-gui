use super::*;
use crate::fsutil::testutil::TempDir;
use crate::text;

const CORNE_KLE: &str = include_str!("fixtures/corne-kle.json");
const CORNE_QMK: &str = include_str!("fixtures/corne-info.json");

/// Codes for the keys the legends do not name (the two Shifts, Win, Lower, Raise, Alt), none of them taken by a legend.
const SPARE: [u16; 6] = [42, 54, 125, 29, 97, 100];

/// The suggestion with every gap filled from `SPARE`, in order.
fn assigned(draft: &Draft) -> Vec<Option<u16>> {
    let mut spare = SPARE.into_iter();
    draft
        .suggest()
        .into_iter()
        .map(|c| c.or_else(|| spare.next()))
        .collect()
}

fn english(r: &Refusal) -> String {
    text::english(&r.message())
}

fn square(legend: &str, x: f32, y: f32) -> DraftKey {
    DraftKey {
        rect: Rect {
            x,
            y,
            w: 1.0,
            h: 1.0,
        },
        extra: None,
        legend: legend.to_owned(),
    }
}

#[test]
fn a_split_board_imports_from_kle_and_from_qmk() {
    for json in [CORNE_KLE, CORNE_QMK] {
        let draft = import(json, None).unwrap();
        assert_eq!(draft.name, "Corne");
        assert_eq!(draft.keys.len(), 42);
        let layout = draft.build("Corne", &assigned(&draft)).unwrap();
        assert_eq!(layout.keys.len(), 42);
        // passes the checks of the built-in layouts, and every key has a kanata name
        assert!(layout.validate().is_ok());
        assert!(layout.keys.iter().all(|k| k.kanata_name().is_some()));
    }
}

#[test]
fn both_sources_give_the_same_geometry() {
    let build = |json| {
        let draft = import(json, None).unwrap();
        draft.build("Corne", &assigned(&draft)).unwrap()
    };
    assert_eq!(build(CORNE_KLE), build(CORNE_QMK));
}

#[test]
fn the_halves_are_apart_and_the_thumbs_sit_under_the_inner_columns() {
    let draft = import(CORNE_QMK, None).unwrap();
    let layout = draft.build("Corne", &assigned(&draft)).unwrap();
    let at = |code: u16| {
        let k = layout.keys.iter().find(|k| k.code == code).unwrap();
        (k.x, k.y)
    };
    assert_eq!(at(15), (0.0, 0.0)); // Tab
    assert_eq!(at(16), (1.0, 0.0)); // Q
    assert_eq!(at(21), (7.0, 0.0)); // Y: one unit of gap after T at 5
    assert_eq!(at(57), (5.0, 3.0)); // Space, the left thumb nearest the middle
    assert_eq!(at(28), (7.0, 3.0)); // Enter
}

#[test]
fn the_result_is_the_apps_layout_json() {
    let draft = import(CORNE_KLE, None).unwrap();
    let layout = draft.build("Corne", &assigned(&draft)).unwrap();
    let json = serde_json::to_string_pretty(&layout).unwrap();
    assert_eq!(Layout::parse(&json).unwrap(), layout);
}

#[test]
fn legends_suggest_codes_and_a_second_claim_is_dropped() {
    let draft = import(CORNE_KLE, None).unwrap();
    let suggested = draft.suggest();
    let code_of = |legend: &str| {
        let at = draft.keys.iter().position(|k| k.legend == legend).unwrap();
        suggested[at]
    };
    assert_eq!(code_of("Q"), Some(16));
    assert_eq!(code_of("Esc"), Some(1));
    assert_eq!(code_of("Enter"), Some(28));
    assert_eq!(code_of("Space"), Some(57));
    assert_eq!(code_of(";"), Some(39));
    assert_eq!(code_of("Shift"), None); // which side?
    assert_eq!(
        suggested.iter().filter(|c| c.is_none()).count(),
        SPARE.len()
    );

    let twice = Draft {
        name: "x".to_owned(),
        keys: vec![square("A", 0.0, 0.0), square("a", 1.0, 0.0)],
    };
    assert_eq!(twice.suggest(), [Some(30), None]);
}

#[test]
fn an_unassigned_key_is_refused_with_the_key_named() {
    let draft = import(CORNE_KLE, None).unwrap();
    let mut codes = assigned(&draft);
    let q = draft.keys.iter().position(|k| k.legend == "Q").unwrap();
    codes[q] = None;
    let Err(e) = draft.build("Corne", &codes) else {
        panic!("accepted");
    };
    assert_eq!(e, Refusal::Unassigned(vec![format!("#{} \"Q\"", q + 1)]));
    assert!(english(&e).contains("\"Q\""), "{}", english(&e));
    // a list shorter than the keys leaves the rest unassigned
    assert!(matches!(
        draft.build("Corne", &[]),
        Err(Refusal::Unassigned(keys)) if keys.len() == 42
    ));
}

#[test]
fn a_code_on_two_keys_is_refused_with_both_keys_named() {
    let draft = import(CORNE_QMK, None).unwrap();
    let mut codes = assigned(&draft);
    let w = draft.keys.iter().position(|k| k.legend == "W").unwrap();
    let e = draft.keys.iter().position(|k| k.legend == "E").unwrap();
    codes[e] = codes[w];
    let err = draft.build("Corne", &codes).unwrap_err();
    assert_eq!(
        err,
        Refusal::Doubled(vec![(
            "w".to_owned(),
            vec![format!("#{} \"W\"", w + 1), format!("#{} \"E\"", e + 1)],
        )])
    );
    let said = english(&err);
    assert!(said.contains("\"W\"") && said.contains("\"E\""), "{said}");
}

#[test]
fn unassigned_is_reported_before_doubled() {
    let draft = Draft {
        name: "x".to_owned(),
        keys: vec![
            square("A", 0.0, 0.0),
            square("B", 1.0, 0.0),
            square("C", 2.0, 0.0),
        ],
    };
    let r = draft.build("x", &[Some(30), Some(30), None]);
    assert_eq!(r, Err(Refusal::Unassigned(vec!["#3 \"C\"".to_owned()])));
}

#[test]
fn a_code_with_no_kanata_name_is_refused() {
    let draft = Draft {
        name: "x".to_owned(),
        keys: vec![square("", 0.0, 0.0)],
    };
    assert_eq!(
        draft.build("x", &[Some(0)]),
        Err(Refusal::NoKanataName {
            key: "#1".to_owned(),
            code: 0
        })
    );
}

#[test]
fn overlapping_keys_are_refused_with_both_named() {
    let draft = Draft {
        name: "x".to_owned(),
        keys: vec![square("A", 0.0, 0.0), square("B", 0.5, 0.0)],
    };
    assert_eq!(
        draft.build("x", &[Some(30), Some(48)]),
        Err(Refusal::Overlap(
            "#1 \"A\"".to_owned(),
            "#2 \"B\"".to_owned()
        ))
    );
}

#[test]
fn a_name_with_no_letter_is_refused() {
    let draft = import(CORNE_KLE, None).unwrap();
    for name in ["", "  ", "***"] {
        assert_eq!(
            draft.build(name, &assigned(&draft)),
            Err(Refusal::NameEmpty),
            "{name:?}"
        );
    }
}

#[test]
fn kle_steps_wide_keys_and_l_shapes() {
    // an ISO Enter: 1.25 wide and 2 tall, with the top 1.5 wide starting a quarter unit to the left
    let json = r#"[["Q",{"x":0.25,"w":1.25,"h":2,"w2":1.5,"h2":1,"x2":-0.25},"Enter"],
                   [{"w":2},"Shift"]]"#;
    let draft = import(json, None).unwrap();
    assert_eq!(draft.keys.len(), 3);
    let enter = &draft.keys[1];
    assert_eq!(
        enter.rect,
        Rect {
            x: 1.25,
            y: 0.0,
            w: 1.25,
            h: 2.0
        }
    );
    assert_eq!(
        enter.extra,
        Some(Rect {
            x: 1.0,
            y: 0.0,
            w: 1.5,
            h: 1.0
        })
    );
    let shift = &draft.keys[2];
    assert_eq!(
        shift.rect,
        Rect {
            x: 0.0,
            y: 1.0,
            w: 2.0,
            h: 1.0
        }
    );
}

#[test]
fn kle_decals_take_room_but_are_not_keys() {
    let json = r#"[["A",{"d":true,"w":2},"logo","B"]]"#;
    let draft = import(json, None).unwrap();
    let xs: Vec<f32> = draft.keys.iter().map(|k| k.rect.x).collect();
    assert_eq!(xs, [0.0, 3.0]);
}

#[test]
fn kle_rotation_turns_the_keys_about_the_point_and_drops_the_angle() {
    // a key whose centre is 1.5 right of the pivot, turned a quarter, has its centre 1.5 below it; it is drawn a little
    // smaller than the key (ROTATED_MARGIN) about that centre
    let json = r#"[[{"r":90,"rx":0,"ry":0,"x":1},"A"]]"#;
    let draft = import(json, None).unwrap();
    let r = draft.keys[0].rect;
    let near = |a: f32, b: f32| (a - b).abs() < 0.002;
    assert!(
        near(r.x, -0.99) && near(r.y, 1.01) && near(r.w, 0.98) && near(r.h, 0.98),
        "{r:?}"
    );
}

#[test]
fn kle_rotation_in_the_middle_of_a_row_is_refused() {
    let json = r#"[["A",{"r":10},"B"]]"#;
    assert!(matches!(import(json, None), Err(Refusal::Unreadable(_))));
}

#[test]
fn kle_metadata_names_the_board_and_a_move_makes_negative_positions_start_at_zero() {
    let json = r#"[{"name":"Left half"},[{"x":-2},"Q","W"]]"#;
    let draft = import(json, None).unwrap();
    assert_eq!(draft.name, "Left half");
    let layout = draft.build("Left half", &[Some(16), Some(17)]).unwrap();
    assert_eq!(layout.keys[0].x, 0.0);
    assert_eq!(layout.keys[1].x, 1.0);
}

#[test]
fn a_file_that_is_neither_is_refused() {
    for json in ["not json", "42", r#"{"keys":[]}"#, "[[1]]", r#"["Q",1]"#] {
        assert!(
            matches!(import(json, None), Err(Refusal::Unreadable(_))),
            "{json}"
        );
    }
    assert_eq!(import("[]", None), Err(Refusal::NoKeys));
    assert_eq!(import("[[]]", None), Err(Refusal::NoKeys));
}

#[test]
fn a_qmk_file_with_several_layouts_asks_which() {
    let json = r#"{"layouts":{
        "LAYOUT_b":{"layout":[{"x":0,"y":0},{"x":1,"y":0,"w":2}]},
        "LAYOUT_a":{"layout":[{"x":0,"y":0}]}}}"#;
    assert_eq!(
        import(json, None),
        Err(Refusal::ChooseLayout(vec![
            "LAYOUT_a".to_owned(),
            "LAYOUT_b".to_owned()
        ]))
    );
    assert_eq!(qmk_layouts(json).unwrap(), ["LAYOUT_a", "LAYOUT_b"]);
    assert_eq!(import(json, Some("LAYOUT_b")).unwrap().keys.len(), 2);
    assert!(matches!(
        import(json, Some("LAYOUT_c")),
        Err(Refusal::NoSuchLayout { name, .. }) if name == "LAYOUT_c"
    ));
}

#[test]
fn qmk_sizes_default_to_one_and_labels_are_optional() {
    let json = r#"{"layouts":{"L":{"layout":[{"x":0,"y":0},{"x":1,"y":0,"w":1.5,"h":2,"label":" Tab "}]}}}"#;
    let draft = import(json, None).unwrap();
    assert_eq!(draft.keys[0].rect.w, 1.0);
    assert_eq!(draft.keys[0].legend, "");
    assert_eq!(draft.keys[1].rect.h, 2.0);
    assert_eq!(draft.keys[1].legend, "Tab");
    assert_eq!(draft.name, "Imported keyboard");
}

#[test]
fn the_library_saves_lists_gets_and_removes() {
    let dir = TempDir::new();
    let lib = Library::new(dir.path());
    assert_eq!(lib.list(), Vec::<Stored>::new());
    let draft = import(CORNE_QMK, None).unwrap();
    let layout = draft.build("My Corne!", &assigned(&draft)).unwrap();
    let id = lib.save(&layout).unwrap();
    assert_eq!(id, "my-corne");
    assert!(dir.path().join("layouts/my-corne.json").is_file());
    assert_eq!(lib.get("my-corne"), Some(layout.clone()));
    assert_eq!(
        lib.list(),
        [Stored {
            id: id.clone(),
            layout: layout.clone()
        }]
    );
    // a name that makes the same file is refused, and the saved one stays
    let err = lib.save(&layout).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    let mut again = layout.clone();
    again.name = "my corne".to_owned();
    assert_eq!(
        lib.save(&again).unwrap_err().kind(),
        std::io::ErrorKind::AlreadyExists
    );
    assert_eq!(lib.list().len(), 1);
    assert_eq!(lib.get(&id), Some(layout.clone()));
    lib.remove(&id).unwrap();
    lib.remove(&id).unwrap();
    assert_eq!(lib.list(), Vec::<Stored>::new());
}

#[test]
fn the_library_leaves_out_a_file_that_is_not_a_layout_and_never_reads_outside_itself() {
    let dir = TempDir::new();
    let lib = Library::new(dir.path());
    let draft = import(CORNE_QMK, None).unwrap();
    let id = lib
        .save(&draft.build("Corne", &assigned(&draft)).unwrap())
        .unwrap();
    std::fs::write(dir.path().join("layouts/broken.json"), "{").unwrap();
    std::fs::write(dir.path().join("layouts/notes.txt"), "x").unwrap();
    assert_eq!(lib.list().len(), 1);
    assert!(lib.get(&id).is_some());
    assert!(lib.get("../layouts/corne").is_none());
    assert!(lib.get("broken").is_none());
}

#[test]
fn every_refusal_reads_as_a_sentence() {
    let refusals = [
        Refusal::Unreadable("x".to_owned()),
        Refusal::NoKeys,
        Refusal::ChooseLayout(vec!["A".to_owned(), "B".to_owned()]),
        Refusal::NoSuchLayout {
            name: "C".to_owned(),
            available: vec!["A".to_owned()],
        },
        Refusal::NameEmpty,
        Refusal::NameTaken("Corne".to_owned()),
        Refusal::Unassigned(vec!["#1".to_owned()]),
        Refusal::Doubled(vec![(
            "a".to_owned(),
            vec!["#1".to_owned(), "#2".to_owned()],
        )]),
        Refusal::NoKanataName {
            key: "#1".to_owned(),
            code: 0,
        },
        Refusal::BadSize("#1".to_owned()),
        Refusal::Overlap("#1".to_owned(), "#2".to_owned()),
        Refusal::Invalid("x".to_owned()),
    ];
    for r in refusals {
        assert!(!english(&r).is_empty(), "{r:?}");
        assert!(!r.to_string().contains('{'), "{r:?}");
    }
}

#[test]
fn a_preset_carries_its_imported_geometry_and_a_built_in_one_is_unchanged() {
    use crate::layout::LayoutId;
    use crate::preset::Preset;

    let plain = Preset::new(LayoutId::Ansi);
    assert!(
        !serde_json::to_string(&plain)
            .unwrap()
            .contains("custom_layout")
    );
    assert_eq!(plain.geometry(), Layout::builtin(LayoutId::Ansi));

    let draft = import(CORNE_QMK, None).unwrap();
    let layout = draft.build("Corne", &assigned(&draft)).unwrap();
    let mut preset = Preset::new(LayoutId::Ansi);
    preset.custom_layout = Some(layout.clone());
    assert_eq!(preset.geometry(), layout);
    let json = serde_json::to_string(&preset).unwrap();
    assert_eq!(serde_json::from_str::<Preset>(&json).unwrap(), preset);

    // the config has a column for each of the board's 42 keys
    let config = crate::kbd::generate(&preset).unwrap();
    let defsrc = config
        .split("(defsrc")
        .nth(1)
        .and_then(|rest| rest.split(')').next())
        .unwrap();
    assert_eq!(defsrc.split_whitespace().count(), 42, "{config}");
}

#[test]
fn a_corne_with_rotated_thumbs_imports_and_the_thumbs_do_not_overlap() {
    let draft = import(include_str!("fixtures/corne-rotated-kle.json"), None).unwrap();
    assert_eq!(draft.keys.len(), 42);
    let layout = draft.build("Corne", &assigned(&draft)).unwrap();
    assert_eq!(layout.keys.len(), 42);
    // a key turned 15 degrees is drawn smaller than 1 unit, and its neighbours clear it
    let space = draft.keys.iter().find(|k| k.legend == "Space").unwrap();
    assert!(space.rect.w < 0.9 && space.rect.w > 0.7, "{:?}", space.rect);
    assert!((space.rect.w - space.rect.h).abs() < 2.5e-3);
    // the left cluster sits under the left half and the right one under the right half
    let enter = draft.keys.iter().find(|k| k.legend == "Enter").unwrap();
    assert!(space.rect.x < 6.0 && enter.rect.x > 6.0);
    assert!(space.rect.y > 3.0 && enter.rect.y > 3.0);
}

#[test]
fn a_key_turned_a_quarter_keeps_its_size_and_one_turned_45_degrees_shrinks() {
    let quarter = import(r#"[[{"r":90,"rx":0,"ry":0,"w":2,"x":1},"A"]]"#, None).unwrap();
    // a quarter turn of a 2 by 1 key is a 1 by 2 key, which fits as it is, less the margin
    let r = quarter.keys[0].rect;
    assert!(
        (r.w - 0.98).abs() < 0.01 && (r.h - 1.96).abs() < 0.01,
        "{r:?}"
    );
    let eighth = import(r#"[[{"r":45,"rx":0,"ry":0,"x":1},"A"]]"#, None).unwrap();
    let r = eighth.keys[0].rect;
    assert!((r.w - 0.693).abs() < 0.01, "{r:?}");
}

#[test]
fn a_template_that_needs_keys_the_board_lacks_is_refused_naming_them() {
    use crate::presets::{self, List, Refusal as PresetRefusal};
    use crate::store::Store;
    use crate::templates::Template;

    let dir = TempDir::new();
    let store = Store::open(&dir.path().join("kanata-gui")).unwrap();
    let list = List::read(&store, None, None, false).unwrap();
    let draft = import(CORNE_QMK, None).unwrap();
    let layout = draft.build("Corne", &assigned(&draft)).unwrap();

    // the Corne has no Caps Lock
    let refused =
        presets::create_on_geometry(&store, &list, "caps", &layout, Some(Template::CapsEscCtrl));
    let Err(PresetRefusal::TemplateNeedsKeys(keys)) = refused else {
        panic!("not refused: {refused:?}");
    };
    assert_eq!(keys, ["caps"]);
    let said = text::english(&PresetRefusal::TemplateNeedsKeys(keys).message());
    assert!(said.contains("caps"), "{said}");

    // the home row is all on it
    let name =
        presets::create_on_geometry(&store, &list, "home", &layout, Some(Template::HomeRowMods))
            .unwrap();
    let crate::store::Loaded::App(preset) = store.load(&name).unwrap() else {
        panic!("not an app preset");
    };
    assert_eq!(preset.geometry(), layout);
}
