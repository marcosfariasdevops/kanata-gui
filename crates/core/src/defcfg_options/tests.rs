use super::*;

fn raw(name: &str, value: &str) -> RawOption {
    RawOption {
        name: name.to_owned(),
        value: value.to_owned(),
    }
}

#[test]
fn no_option_is_no_line() {
    let options = DefcfgOptions::default();
    assert!(options.is_default());
    assert_eq!(options.lines().unwrap(), Vec::<String>::new());
    assert_eq!(serde_json::to_string(&options).unwrap(), "{}");
}

#[test]
fn each_named_option_is_a_line_in_the_pages_order() {
    let options = DefcfgOptions {
        continue_if_no_devs_found: true,
        device_detect_mode: Some(DetectMode::KeyboardMice),
        block_unmapped_keys: true,
        rapid_event_delay: 20,
        drop_hardware_repeat: true,
        x11_repeat: Some(RepeatRate {
            delay: 400,
            rate: 50,
        }),
        raw: vec![raw("linux-use-trackpoint-property", "yes")],
    };
    assert!(!options.is_default());
    assert_eq!(
        options.lines().unwrap(),
        [
            "linux-continue-if-no-devs-found yes",
            "linux-device-detect-mode keyboard-mice",
            "block-unmapped-keys yes",
            "rapid-event-delay 20",
            "allow-hardware-repeat no",
            "linux-x11-repeat-delay-rate 400,50",
            "linux-use-trackpoint-property yes",
        ]
    );
}

#[test]
fn kanatas_own_delay_is_not_written() {
    let options = DefcfgOptions {
        rapid_event_delay: RAPID_EVENT_DELAY,
        ..DefcfgOptions::default()
    };
    assert_eq!(options.lines().unwrap(), Vec::<String>::new());
}

#[test]
fn every_detect_mode_has_its_kanata_name_in_the_file_too() {
    for mode in DetectMode::ALL {
        let json = serde_json::to_string(&mode).unwrap();
        assert_eq!(json, format!("\"{}\"", mode.kanata_name()));
    }
}

#[test]
fn the_options_round_trip_through_json() {
    let options = DefcfgOptions {
        device_detect_mode: Some(DetectMode::Any),
        rapid_event_delay: 9,
        x11_repeat: Some(RepeatRate { delay: 1, rate: 2 }),
        raw: vec![raw("a-b", "(c d)")],
        ..DefcfgOptions::default()
    };
    let json = serde_json::to_string(&options).unwrap();
    assert_eq!(
        serde_json::from_str::<DefcfgOptions>(&json).unwrap(),
        options
    );
    // an unknown field is refused, as everywhere in the preset
    assert!(serde_json::from_str::<DefcfgOptions>(r#"{"nope":1}"#).is_err());
}

#[test]
fn the_owned_options_and_danger_are_refused_in_the_raw_list() {
    for name in OWNED {
        assert_eq!(
            raw(name, "yes").check(),
            Err(RawError::Owned(name.to_owned()))
        );
    }
    assert_eq!(
        raw("danger-enable-cmd", "yes").check(),
        Err(RawError::Danger("danger-enable-cmd".to_owned()))
    );
    assert!(matches!(
        raw("danger-anything-else", "yes").check(),
        Err(RawError::Danger(_))
    ));
    for name in NAMED {
        assert_eq!(
            raw(name, "yes").check(),
            Err(RawError::Named(name.to_owned()))
        );
    }
}

#[test]
fn a_refused_raw_option_is_never_a_line() {
    let options = DefcfgOptions {
        raw: vec![raw("linux-dev", "(/dev/input/event0)")],
        ..DefcfgOptions::default()
    };
    assert!(options.lines().is_err());
    let options = DefcfgOptions {
        raw: vec![raw("a", "yes"), raw("a", "no")],
        ..DefcfgOptions::default()
    };
    assert_eq!(options.lines(), Err(RawError::Twice("a".to_owned())));
}

#[test]
fn a_name_is_letters_digits_dash_and_underscore() {
    for name in ["", "a b", "a(b", "a\"b", "a;b", "a\nb", "ção"] {
        assert!(
            matches!(raw(name, "yes").check(), Err(RawError::Name(_))),
            "{name:?}"
        );
    }
    assert!(raw("linux-use-trackpoint-property", "yes").check().is_ok());
    assert!(raw("a_b1", "yes").check().is_ok());
}

#[test]
fn a_value_is_one_atom_string_or_list() {
    for ok in [
        "yes",
        "400,50",
        "\"my kbd\"",
        "r#\"a \"quoted\" name\"#",
        "(a b (c d))",
        "  (a \"b c\")  ",
    ] {
        assert!(raw("x", ok).check().is_ok(), "{ok:?}");
    }
    for bad in [
        "",
        "   ",
        "a b",
        "yes)\n(defcfg danger-enable-cmd yes",
        "yes) (defsrc a",
        "(a b",
        "a)",
        "\"open",
        "r#\"open\"",
        "yes ;; comment",
        "#| yes",
        "yes\n",
        "(a) (b)",
        "\"a\" \"b\"",
    ] {
        assert!(
            matches!(raw("x", bad).check(), Err(RawError::Value(_))),
            "{bad:?}"
        );
    }
}

#[test]
fn the_pages_text_is_a_line_per_option() {
    let list =
        parse_raw("linux-use-trackpoint-property yes\n\n  windows-altgr   cancel-lctl-press  \n")
            .unwrap();
    assert_eq!(
        list,
        [
            raw("linux-use-trackpoint-property", "yes"),
            raw("windows-altgr", "cancel-lctl-press"),
        ]
    );
    assert_eq!(
        raw_text(&list),
        "linux-use-trackpoint-property yes\nwindows-altgr cancel-lctl-press"
    );
    assert_eq!(parse_raw("").unwrap(), []);
    assert_eq!(parse_raw("x").unwrap_err(), RawError::Value("x".to_owned()));
    assert_eq!(
        parse_raw("danger-enable-cmd yes").unwrap_err(),
        RawError::Danger("danger-enable-cmd".to_owned())
    );
    assert_eq!(
        parse_raw("a yes\na no").unwrap_err(),
        RawError::Twice("a".to_owned())
    );
}
