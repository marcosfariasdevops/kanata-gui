//! Runs the real kanata (the pinned one the dev box and CI install) on generated files.

use kanata_gui_core::check::{CheckOutcome, check_file, check_text};
use kanata_gui_core::kbd::generate;
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::{Action, Layer, LayerId, Modifier, Preset};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const KANATA: &str = "/usr/local/bin/kanata";

fn kanata() -> &'static Path {
    let p = Path::new(KANATA);
    assert!(
        p.exists(),
        "{KANATA} is missing: run this in the dev box (sh scripts/dev/box cargo test), which installs the pinned kanata"
    );
    p
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("kanata-gui-it-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A preset with every action on its first keys (codes 1..5 exist in every layout).
fn busy(layout: LayoutId) -> Preset {
    let mut p = Preset::new(layout);
    p.layers[0].keys = BTreeMap::from([
        (2, Action::Key { code: 30 }),
        (
            3,
            Action::KeyWithMods {
                mods: [Modifier::LeftCtrl, Modifier::RightAlt].into(),
                code: 31,
            },
        ),
        (4, Action::NoOp),
        (5, Action::LayerWhileHeld { layer: LayerId(1) }),
        (6, Action::LayerSwitch { layer: LayerId(1) }),
    ]);
    p.layers.push(Layer {
        id: LayerId(1),
        name: "Fn layer".to_owned(),
        keys: BTreeMap::from([
            (6, Action::LayerSwitch { layer: LayerId(0) }),
            (2, Action::NoOp),
        ]),
    });
    p
}

#[test]
fn generated_files_pass_kanata_check_for_every_layout() {
    let dir = scratch("ok");
    for id in LayoutId::ALL {
        for (label, preset) in [("empty", Preset::new(id)), ("busy", busy(id))] {
            let text = generate(&preset).unwrap();
            let file = dir.join(format!("{id:?}-{label}.kbd"));
            std::fs::write(&file, &text).unwrap();
            match check_file(kanata(), &file).unwrap() {
                CheckOutcome::Valid { .. } => {}
                other @ CheckOutcome::Invalid { .. } => panic!("{id:?} {label}: {other:?}\n{text}"),
            }
            assert!(
                matches!(
                    check_text(kanata(), &text).unwrap(),
                    CheckOutcome::Valid { .. }
                ),
                "{id:?} {label} on stdin"
            );
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_broken_file_fails_with_diagnostics() {
    let dir = scratch("bad");
    let file = dir.join("broken.kbd");
    let mut text = generate(&busy(LayoutId::Ansi)).unwrap();
    text.push_str("\n(deflayer oops (nosuch-action))\n");
    std::fs::write(&file, &text).unwrap();
    match check_file(kanata(), &file).unwrap() {
        CheckOutcome::Invalid { diagnostics } => {
            assert!(
                diagnostics.contains("Error in configuration"),
                "{diagnostics}"
            );
        }
        other @ CheckOutcome::Valid { .. } => panic!("{other:?}"),
    }
    assert!(matches!(
        check_text(kanata(), &text).unwrap(),
        CheckOutcome::Invalid { .. }
    ));
    std::fs::remove_dir_all(dir).unwrap();
}
