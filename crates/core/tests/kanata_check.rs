//! Runs the real kanata (the pinned one the dev box and CI install) on generated files.

// why: the helpers below fail the test the way a #[test] does (clippy holds unwrap, expect and panic to that)
#![cfg(test)]

use kanata_gui_core::check::{CheckOutcome, check_file, check_text};
use kanata_gui_core::kanata::PINNED_VERSION;
use kanata_gui_core::kanata::locate::Version;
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

/// A temporary directory that is removed when it goes out of scope, a failed assertion included.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let d = std::env::temp_dir().join(format!("kanata-gui-it-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Scratch(d)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let file = self.0.join(name);
        std::fs::write(&file, text).unwrap();
        file
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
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
    // Names that need sanitising or de-duplicating: the real binary has to accept the identifiers.
    for (id, name) in [(2, "123"), (3, "esc"), (4, "Fn layer"), (5, "  ")] {
        p.layers.push(Layer {
            id: LayerId(id),
            name: name.to_owned(),
            keys: BTreeMap::from([(
                7,
                Action::LayerWhileHeld {
                    layer: LayerId(id - 1),
                },
            )]),
        });
    }
    p
}

#[test]
fn the_binary_is_the_pinned_version() {
    let out = std::process::Command::new(kanata())
        .arg("--version")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let found = Version::from_output(&text).unwrap_or_else(|| panic!("unreadable version: {text}"));
    assert_eq!(
        found,
        PINNED_VERSION.parse().unwrap(),
        "{KANATA} is not the pinned kanata"
    );
}

#[test]
fn generated_files_pass_kanata_check_for_every_layout() {
    let dir = Scratch::new("ok");
    for id in LayoutId::ALL {
        for (label, preset) in [("empty", Preset::new(id)), ("busy", busy(id))] {
            let text = generate(&preset).unwrap();
            let file = dir.write(&format!("{id:?}-{label}.kbd"), &text);
            match check_file(kanata(), &file).unwrap() {
                CheckOutcome::Valid { log } => {
                    // No warnings at all; the fixed defcfg also removes kanata's "no defcfg" one.
                    assert!(
                        !log.lines().any(|l| l.contains("WARN")),
                        "{id:?} {label}: {log}"
                    );
                }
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
}

#[test]
fn every_change_to_the_layers_passes_kanata_check() {
    let mut p = busy(LayoutId::Ansi);
    let check = |p: &Preset, step: &str| {
        let text = generate(p).unwrap();
        assert!(
            matches!(
                check_text(kanata(), &text).unwrap(),
                CheckOutcome::Valid { .. }
            ),
            "after {step}:\n{text}"
        );
    };
    let added = p.add_layer("(new) \"layer\"").unwrap();
    p.layers[0]
        .keys
        .insert(8, Action::LayerSwitch { layer: added });
    check(&p, "an add");
    p.rename_layer(added, "Fn layer 2").unwrap();
    check(&p, "a rename");
    let last = p.layers.len() - 1;
    p.move_layer(added, 1).unwrap();
    check(&p, "a move");
    p.move_layer(added, last).unwrap();
    check(&p, "a move back");
    assert_eq!(p.delete_layer(LayerId(1)).unwrap(), 3);
    check(&p, "a delete that resets keys");
    assert_eq!(p.delete_layer(added).unwrap(), 1);
    check(&p, "a delete");
}

#[test]
fn the_golden_files_pass_kanata_check() {
    let dir = Scratch::new("golden");
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut n = 0;
    for entry in std::fs::read_dir(golden).unwrap() {
        let path = entry.unwrap().path();
        match check_file(kanata(), &path).unwrap() {
            CheckOutcome::Valid { .. } => n += 1,
            other @ CheckOutcome::Invalid { .. } => panic!("{}: {other:?}", path.display()),
        }
    }
    assert!(n >= 2, "only {n} golden files");
    drop(dir);
}

#[test]
fn a_broken_file_fails_with_diagnostics() {
    let dir = Scratch::new("bad");
    let mut text = generate(&busy(LayoutId::Ansi)).unwrap();
    text.push_str("\n(deflayer oops (nosuch-action))\n");
    let file = dir.write("broken.kbd", &text);
    match check_file(kanata(), &file).unwrap() {
        CheckOutcome::Invalid { diagnostics } => {
            assert!(!diagnostics.trim().is_empty(), "no diagnostics");
        }
        other @ CheckOutcome::Valid { .. } => panic!("{other:?}"),
    }
    assert!(matches!(
        check_text(kanata(), &text).unwrap(),
        CheckOutcome::Invalid { .. }
    ));
}
