use super::*;
use crate::kbd::{self, generate};
use crate::layout::LayoutId;

const KEY_CAPSLOCK: u16 = 58;
const KEY_A: u16 = 30;
const KEY_H: u16 = 35;

/// A preset whose base layer reaches `nav` from Caps Lock and `sym` from A, and `sym` reaches `nav` from H.
fn preset() -> (Preset, LayerId, LayerId) {
    let mut p = Preset::new(LayoutId::Ansi);
    let nav = p.add_layer("nav").unwrap();
    let sym = p.add_layer("sym").unwrap();
    p.layers[0]
        .keys
        .insert(KEY_CAPSLOCK, Action::LayerWhileHeld { layer: nav });
    p.layers[0]
        .keys
        .insert(KEY_A, Action::LayerSwitch { layer: sym });
    p.layers[2]
        .keys
        .insert(KEY_H, Action::LayerSwitch { layer: nav });
    (p, nav, sym)
}

fn names(p: &Preset) -> Vec<&str> {
    p.layers.iter().map(|l| l.name.as_str()).collect()
}

#[test]
fn an_added_layer_is_last_with_a_new_id_and_a_trimmed_name() {
    let (mut p, nav, sym) = preset();
    let fn_layer = p.add_layer("  Fn keys ").unwrap();
    assert!(![p.layers[0].id, nav, sym].contains(&fn_layer));
    assert_eq!(names(&p), ["base", "nav", "sym", "Fn keys"]);
    assert!(p.layers[3].keys.is_empty());
    generate(&p).unwrap();
}

#[test]
fn a_name_must_not_be_empty_or_taken() {
    let (mut p, nav, _) = preset();
    assert_eq!(p.add_layer("  "), Err(LayerError::EmptyName));
    assert_eq!(
        p.add_layer(" NAV"),
        Err(LayerError::NameTaken("NAV".to_owned()))
    );
    assert_eq!(
        p.rename_layer(nav, "Base"),
        Err(LayerError::NameTaken("Base".to_owned()))
    );
    // a layer keeps its own name, in another case
    p.rename_layer(nav, "Nav").unwrap();
    assert_eq!(names(&p), ["base", "Nav", "sym"]);
    // the name it has, trimmed, is refused, so the rename is told
    assert_eq!(p.rename_layer(nav, " Nav "), Err(LayerError::Unchanged));
    assert_eq!(LayerError::Unchanged.message(), Message::LayerNameUnchanged);
}

#[test]
fn a_rename_keeps_the_keys_that_point_at_the_layer_and_the_kanata_name_valid_and_unique() {
    let (mut p, nav, sym) = preset();
    p.rename_layer(nav, "My (nav) \"layer\"").unwrap();
    p.rename_layer(sym, "my nav layer").unwrap();
    assert_eq!(
        p.layers[0].keys.get(&KEY_CAPSLOCK),
        Some(&Action::LayerWhileHeld { layer: nav })
    );
    let kanata = kbd::layer_names(&p);
    assert_eq!(kanata, ["base", "my-nav-layer", "my-nav-layer-2"]);
    let text = generate(&p).unwrap();
    assert!(text.contains("(layer-while-held my-nav-layer)"), "{text}");
    assert!(text.contains("(layer-switch my-nav-layer-2)"), "{text}");
    // the kanata names map back to the layers
    assert_eq!(kbd::layer_by_name(&p, "my-nav-layer-2"), Some(sym));
    assert_eq!(kbd::layer_by_name(&p, "base"), Some(p.layers[0].id));
    assert_eq!(kbd::layer_by_name(&p, "nav"), None);
    assert_eq!(
        p.rename_layer(LayerId(99), "x"),
        Err(LayerError::Unknown(LayerId(99)))
    );
}

#[test]
fn a_layer_moves_but_the_base_layer_stays_first() {
    let (mut p, nav, sym) = preset();
    let base = p.layers[0].id;
    p.move_layer(sym, 1).unwrap();
    assert_eq!(names(&p), ["base", "sym", "nav"]);
    p.move_layer(sym, 2).unwrap();
    assert_eq!(names(&p), ["base", "nav", "sym"]);
    assert_eq!(p.move_layer(base, 1), Err(LayerError::Base));
    assert_eq!(p.move_layer(nav, 0), Err(LayerError::Base));
    assert_eq!(p.move_layer(nav, 3), Err(LayerError::Base));
    assert_eq!(names(&p), ["base", "nav", "sym"]);
    generate(&p).unwrap();
}

#[test]
fn the_base_layer_cannot_be_deleted() {
    let (mut p, _, _) = preset();
    let before = p.clone();
    assert_eq!(p.delete_layer(p.layers[0].id), Err(LayerError::Base));
    assert_eq!(
        p.delete_layer(LayerId(99)),
        Err(LayerError::Unknown(LayerId(99)))
    );
    assert_eq!(p, before);
}

#[test]
fn a_delete_resets_the_keys_that_point_at_the_layer() {
    let (mut p, nav, sym) = preset();
    assert_eq!(p.references(nav), 2);
    assert_eq!(p.references(sym), 1);
    assert_eq!(p.delete_layer(nav), Ok(2));
    assert_eq!(names(&p), ["base", "sym"]);
    assert!(!p.layers[0].keys.contains_key(&KEY_CAPSLOCK));
    assert!(p.layers[1].keys.is_empty());
    assert_eq!(
        p.layers[0].keys.get(&KEY_A),
        Some(&Action::LayerSwitch { layer: sym })
    );
    generate(&p).unwrap();
}

#[test]
fn a_layer_nothing_points_at_is_deleted_with_no_reset() {
    let (mut p, nav, sym) = preset();
    p.layers[0].keys.clear();
    p.layers[2].keys.clear();
    p.layers[0]
        .keys
        .insert(KEY_H, Action::LayerSwitch { layer: sym });
    // a key of the layer itself does not count: it goes with it
    p.layers[2]
        .keys
        .insert(KEY_H, Action::LayerSwitch { layer: sym });
    assert_eq!(p.references(nav), 0);
    assert_eq!(p.delete_layer(nav), Ok(0));
    assert_eq!(p.references(sym), 1);
}

#[test]
fn the_errors_have_words() {
    assert_eq!(LayerError::EmptyName.message(), Message::LayerNameEmpty);
    assert_eq!(
        LayerError::NameTaken("nav".to_owned()).message(),
        Message::LayerNameTaken {
            name: "nav".to_owned()
        }
    );
    assert_eq!(LayerError::Base.message(), Message::LayerNotChanged);
}

#[test]
fn deleting_a_layer_removes_the_chords_that_point_at_it_and_turns_it_off_in_none() {
    let (mut p, nav, sym) = preset();
    let to_nav = crate::preset::Chord::new([30, 31].into(), Action::LayerSwitch { layer: nav });
    let mut off = crate::preset::Chord::new([36, 37].into(), Action::Key { code: 45 });
    off.disabled_layers = [nav, sym].into();
    p.chords = vec![to_nav, off];
    // the base layer's Caps Lock and sym's H, and the chord
    assert_eq!(p.references(nav), 3);

    assert_eq!(p.delete_layer(nav), Ok(3));
    assert_eq!(p.chords.len(), 1);
    assert_eq!(p.chords[0].disabled_layers, [sym].into());
    assert!(generate(&p).is_ok());
}

#[test]
fn deleting_a_layer_removes_the_sequences_that_point_at_it() {
    let (mut p, nav, _) = preset();
    p.sequences = vec![
        crate::preset::Sequence {
            keys: vec![36],
            action: Action::LayerSwitch { layer: nav },
        },
        crate::preset::Sequence {
            keys: vec![37],
            action: Action::Key { code: 45 },
        },
    ];
    assert_eq!(p.references(nav), 3);
    assert_eq!(p.delete_layer(nav), Ok(3));
    assert_eq!(p.sequences.len(), 1);
}
