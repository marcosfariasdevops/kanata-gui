use std::fs;

use super::*;
use crate::fsutil::testutil::TempDir;
use crate::layout::LayoutId;
use crate::preset::{Action, LayerId};

fn busy() -> Preset {
    let mut p = Preset::new(LayoutId::Iso);
    p.layers[0].keys.insert(30, Action::Key { code: 31 });
    p
}

#[test]
fn an_exported_json_parses_to_an_equal_preset() {
    let p = busy();
    assert_eq!(parse(&to_json(&p).unwrap()).unwrap(), p);
}

#[test]
fn an_unknown_schema_is_refused() {
    let json = String::from_utf8(to_json(&busy()).unwrap()).unwrap();
    let current = format!("\"schema\": {},", crate::preset::SCHEMA);
    let newer = json.replacen(&current, "\"schema\": 99,", 1);
    assert_eq!(parse(newer.as_bytes()), Err(ImportError::TooNew(99)));
    let none = json.replacen(&current, "", 1);
    assert!(matches!(
        parse(none.as_bytes()),
        Err(ImportError::Invalid(_))
    ));
}

#[test]
fn malformed_files_are_refused() {
    for bytes in [
        &b""[..],
        b"not json",
        b"[]",
        b"{\"schema\":1}",
        b"{\"schema\":1,\"layout\":\"qwerty\",\"layers\":[]}",
        b"\xff\xfe",
        // an unknown field
        b"{\"schema\":1,\"layout\":\"ansi\",\"layers\":[],\"x\":1}",
    ] {
        assert!(
            matches!(parse(bytes), Err(ImportError::Invalid(_))),
            "{bytes:?}"
        );
    }
}

#[test]
fn a_preset_the_generator_refuses_is_refused() {
    let mut none = busy();
    none.layers.clear();
    assert!(matches!(
        parse(&to_json(&none).unwrap()),
        Err(ImportError::Invalid(_))
    ));
    let mut dangling = busy();
    dangling.layers[0]
        .keys
        .insert(2, Action::LayerSwitch { layer: LayerId(7) });
    assert!(matches!(
        parse(&to_json(&dangling).unwrap()),
        Err(ImportError::Invalid(_))
    ));
    let mut off_layout = busy();
    off_layout.layers[0].keys.insert(60000, Action::NoOp);
    assert!(matches!(
        parse(&to_json(&off_layout).unwrap()),
        Err(ImportError::Invalid(_))
    ));
}

#[test]
fn a_deeply_nested_file_is_refused_not_a_crash() {
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    assert!(matches!(
        parse(deep.as_bytes()),
        Err(ImportError::Invalid(_))
    ));
}

#[test]
fn a_file_over_the_limit_is_refused_before_it_is_parsed() {
    let d = TempDir::new();
    let big = d.path().join("big.json");
    fs::write(&big, vec![b' '; MAX_BYTES + 1]).unwrap();
    assert_eq!(read(&big), Err(ImportError::TooBig));
    let bytes = vec![b' '; MAX_BYTES + 1];
    assert_eq!(parse(&bytes), Err(ImportError::TooBig));
    let edge = d.path().join("edge.json");
    fs::write(&edge, vec![b' '; MAX_BYTES]).unwrap();
    assert_eq!(read(&edge).unwrap().len(), MAX_BYTES);
}

#[test]
fn only_a_regular_file_is_read() {
    let d = TempDir::new();
    assert!(matches!(read(d.path()), Err(ImportError::Invalid(_))));
    assert!(matches!(
        read(&d.path().join("gone.json")),
        Err(ImportError::Io(_))
    ));
}

#[test]
fn the_format_comes_from_the_extension() {
    assert_eq!(Format::of(Path::new("a.kbd")), Format::Kbd);
    assert_eq!(Format::of(Path::new("a.KBD")), Format::Kbd);
    assert_eq!(Format::of(Path::new("a.json")), Format::Json);
    assert_eq!(Format::of(Path::new("a")), Format::Json);
}

#[test]
fn the_name_is_the_file_name_without_its_extension_when_it_can_be_one() {
    assert_eq!(stem(Path::new("/x/work.json")).as_deref(), Some("work"));
    assert_eq!(
        stem(Path::new("/x/my keys.v2.json")).as_deref(),
        Some("my keys.v2")
    );
    assert_eq!(stem(Path::new("/x/.json")), None);
    assert_eq!(stem(Path::new("/x/ .json")), None);
    assert_eq!(stem(Path::new("/")), None);
}

#[test]
fn a_link_and_a_fifo_are_not_read() {
    let d = TempDir::new();
    let real = d.path().join("real.json");
    fs::write(&real, to_json(&busy()).unwrap()).unwrap();
    let link = d.path().join("link.json");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    assert!(matches!(read(&link), Err(ImportError::Invalid(_))));
    assert!(read(&real).is_ok());
    // a FIFO with no writer would block a plain read for ever
    let fifo = d.path().join("fifo.json");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    assert!(matches!(read(&fifo), Err(ImportError::Invalid(_))));
}

#[test]
fn the_extension_is_added_unless_it_is_there() {
    let ext = |p: &str, kbd| with_extension(PathBuf::from(p), kbd);
    assert_eq!(ext("/x/a", false), PathBuf::from("/x/a.json"));
    assert_eq!(ext("/x/a.json", false), PathBuf::from("/x/a.json"));
    assert_eq!(ext("/x/a.JSON", false), PathBuf::from("/x/a.JSON"));
    assert_eq!(ext("/x/a.txt", true), PathBuf::from("/x/a.txt.kbd"));
    assert_eq!(ext("/x/a.kbd", true), PathBuf::from("/x/a.kbd"));
    // the filter wins over the other of the two extensions
    assert_eq!(ext("/x/a.json", true), PathBuf::from("/x/a.json.kbd"));
}

/// A file of schema 4 (with a macro) imports as it is, and older ones (tap-holds, schema 2) and 1, written before it,
/// migrate.
#[test]
fn a_file_of_schema_4_with_a_macro_imports_and_older_ones_migrate() {
    let v4 = parse(include_bytes!(
        "../../tests/fixtures/presets/app-v4-macro.json"
    ))
    .unwrap();
    assert!(
        v4.layers[0]
            .keys
            .values()
            .any(|action| matches!(action, Action::Macro { .. }))
    );
    assert_eq!(parse(&to_json(&v4).unwrap()).unwrap(), v4);
    let v2 = parse(include_bytes!(
        "../../tests/fixtures/presets/app-v2-tap-hold.json"
    ))
    .unwrap();
    assert!(
        v2.layers[0]
            .keys
            .values()
            .any(|action| matches!(action, Action::TapHold { .. }))
    );
    assert_eq!(parse(&to_json(&v2).unwrap()).unwrap(), v2);
    let v1 = parse(include_bytes!("../../tests/fixtures/presets/app-v1.json")).unwrap();
    assert_eq!(v1.schema, crate::preset::SCHEMA);
    assert_eq!(v1.layers[0].keys[&30], Action::Key { code: 31 });
}

/// A file of schema 3 with one-shots imports as it is.
#[test]
fn a_file_of_schema_3_with_one_shots_imports() {
    let v3 = parse(include_bytes!(
        "../../tests/fixtures/presets/app-v3-one-shot.json"
    ))
    .unwrap();
    assert!(
        v3.layers[0]
            .keys
            .values()
            .any(|action| matches!(action, Action::OneShot { .. }))
    );
    assert_eq!(parse(&to_json(&v3).unwrap()).unwrap(), v3);
}

/// A file of schema 9 with the tap variants imports as it is, and what the app exports reads back.
#[test]
fn a_file_of_schema_6_with_tap_dances_and_caps_words_imports() {
    let v6 = parse(include_bytes!(
        "../../tests/fixtures/presets/app-v9-tap-variants.json"
    ))
    .unwrap();
    assert!(
        v6.layers[0]
            .keys
            .values()
            .any(|action| matches!(action, Action::TapDance { .. }))
    );
    assert!(
        v6.layers[0]
            .keys
            .values()
            .any(|action| matches!(action, Action::CapsWord { .. }))
    );
    assert_eq!(parse(&to_json(&v6).unwrap()).unwrap(), v6);
}

/// A file of schema 10 with chords imports as it is, and what the app exports reads back.
#[test]
fn a_file_of_schema_10_with_chords_imports() {
    let v10 = parse(include_bytes!(
        "../../tests/fixtures/presets/app-v10-chords-sequences.json"
    ))
    .unwrap();
    assert_eq!(v10.chords.len(), 2);
    assert_eq!(parse(&to_json(&v10).unwrap()).unwrap(), v10);
}

#[test]
fn a_kbd_is_text_unless_it_includes_a_file() {
    let plain = "(defsrc caps)\n(deflayer base esc)\n";
    assert_eq!(parse_kbd(plain.as_bytes().to_vec()).unwrap(), plain);
    // cmd is flagged where it runs, not refused here
    let cmd = "(defcfg danger-enable-cmd yes)\n(defsrc a)\n(deflayer base (cmd true))\n";
    assert_eq!(parse_kbd(cmd.as_bytes().to_vec()).unwrap(), cmd);
    assert_eq!(
        parse_kbd(b"(include other.kbd)\n(defsrc a)\n".to_vec()),
        Err(ImportError::Include)
    );
    // as kanata reads it: a comment and a string are not the word
    let quiet = ";; (include other.kbd)\n#| (include x) |#\n(defalias a (macro \"include\"))\n";
    assert_eq!(parse_kbd(quiet.as_bytes().to_vec()).unwrap(), quiet);
}

#[test]
fn a_kbd_that_is_not_text_or_is_too_big_is_refused() {
    assert!(matches!(
        parse_kbd(vec![0xff, 0xfe, b'(']),
        Err(ImportError::Invalid(_))
    ));
    assert_eq!(
        parse_kbd(vec![b' '; MAX_BYTES + 1]),
        Err(ImportError::TooBig)
    );
    assert_eq!(parse_kbd(vec![b' '; MAX_BYTES]).unwrap().len(), MAX_BYTES);
}

/// A file of schema 6 with a Unicode and mouse actions imports as it is.
#[test]
fn a_file_of_schema_6_with_unicode_and_mouse_actions_imports() {
    let v6 = parse(include_bytes!(
        "../../tests/fixtures/presets/app-v6-unicode-mouse.json"
    ))
    .unwrap();
    let keys = &v6.layers[0].keys;
    assert!(keys.values().any(|a| matches!(a, Action::Unicode { .. })));
    assert!(keys.values().any(|a| matches!(a, Action::MouseMove { .. })));
    assert_eq!(parse(&to_json(&v6).unwrap()).unwrap(), v6);
}
