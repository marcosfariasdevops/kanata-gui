use super::*;
use crate::fsutil::testutil::TempDir;

const PROC: &str = "I: Bus=0011 Vendor=0001 Product=0001 Version=ab41
N: Name=\"AT Translated Set 2 keyboard\"
P: Phys=isa0060/serio0/input0
S: Sysfs=/devices/platform/i8042/serio0/input/input3
U: Uniq=
H: Handlers=sysrq kbd leds event3
B: PROP=0
B: EV=120013

I: Bus=0003 Vendor=046d Product=c52b Version=0111
N: Name=\"Logitech USB Receiver Mouse\"
P: Phys=usb-0000:00:14.0-2/input1
H: Handlers=mouse0 event5
B: EV=17

I: Bus=0006 Vendor=0000 Product=0000 Version=0000
N: Name=\"kanata\"
P: Phys=
S: Sysfs=/devices/virtual/input/input20
H: Handlers=sysrq kbd event20
B: EV=120013

I: Bus=0003 Vendor=feed Product=0001 Version=0001
N: Name=\"Das \"Keyboard\" 4\"
H: Handlers=sysrq kbd leds event8
B: EV=120013

I: Bus=0003 Vendor=feed Product=0001 Version=0001
N: Name=\"Das \"Keyboard\" 4\"
H: Handlers=sysrq kbd leds event9
B: EV=120013
";

#[test]
fn the_list_has_the_keyboards_and_leaves_out_kanatas_output_device() {
    assert_eq!(
        parse_proc(PROC),
        ["AT Translated Set 2 keyboard", "Das \"Keyboard\" 4"]
    );
}

#[test]
fn a_name_that_fakes_more_lines_or_blocks_is_no_device() {
    // a name with a newline: two N lines in the block, or a block that is split in two
    let two_names =
        "I: Bus=0003\nN: Name=\"a\nN: Name=\"kbd-b\"\"\nH: Handlers=kbd event1\nB: EV=3\n";
    assert_eq!(parse_proc(two_names), Vec::<String>::new());
    let split =
        "I: Bus=0003\nN: Name=\"a\n\nI: Bus=0003\nN: Name=\"b\"\nH: Handlers=kbd event1\nB: EV=3\n";
    assert_eq!(parse_proc(split), ["b"]);
    // not between quotes, or no handlers
    assert_eq!(
        parse_proc("I: x\nN: Name=plain\nH: Handlers=kbd\nB: EV=3\n"),
        Vec::<String>::new()
    );
    assert_eq!(parse_proc("I: x\nN: Name=\"x\"\n"), Vec::<String>::new());
    // no key bit among the event types, no event types, or two lines of them
    let block = |ev: &str| format!("I: x\nN: Name=\"k\"\nH: Handlers=kbd\n{ev}");
    assert_eq!(parse_proc(&block("B: EV=3\n")), ["k"]);
    for ev in ["B: EV=1d\n", "", "B: EV=3\nB: EV=3\n", "B: EV=zz\n"] {
        assert_eq!(parse_proc(&block(ev)), Vec::<String>::new(), "{ev:?}");
    }
    assert_eq!(parse_proc(""), Vec::<String>::new());
}

#[test]
fn the_proc_source_reads_a_file_and_reports_one_that_is_missing() {
    let d = TempDir::new();
    let file = d.path().join("devices");
    fs::write(&file, PROC).unwrap();
    assert_eq!(ProcDevices::at(file).keyboards().unwrap().len(), 2);
    assert!(ProcDevices::at(d.path().join("none")).keyboards().is_err());
    // a file past the bound is read to the bound, and its keyboards before it are found
    let long = d.path().join("long");
    fs::write(&long, format!("{PROC}{}", "x".repeat(2 << 20))).unwrap();
    assert_eq!(ProcDevices::at(long).keyboards().unwrap().len(), 2);
    let bytes = d.path().join("bytes");
    fs::write(
        &bytes,
        b"I: x\nN: Name=\"a\xff\"\nH: Handlers=kbd\nB: EV=3\n",
    )
    .unwrap();
    let names = ProcDevices::at(bytes).keyboards().unwrap();
    assert_eq!(names, ["a\u{FFFD}"]);
    assert!(!writable(&names[0]));
}

#[test]
fn only_a_name_a_string_can_hold_is_written() {
    for ok in [
        "Keyboard",
        "a b",
        "x;;y",
        "#| z |#",
        "(a)",
        "a:b",
        "back\\slash",
        "ção",
        "r#\"x",
        "\"q\"",
        "a\"b",
        "ends\"",
    ] {
        assert!(writable(ok), "{ok:?}");
    }
    for bad in [
        "",
        "a\nb",
        "a\rb",
        "a\tb",
        "a\0b",
        "a\u{7f}b",
        "a\"#b",
        "\"#",
        "a\u{FFFD}",
        &"x".repeat(256),
    ] {
        assert!(!writable(bad), "{bad:?}");
        assert_eq!(config_atom(bad), None);
    }
    assert!(writable(&"x".repeat(255)));
}

#[test]
fn a_name_is_an_atom_of_kanatas_own_syntax() {
    assert_eq!(config_atom("AT keyboard").unwrap(), "\"AT keyboard\"");
    assert_eq!(config_atom("a;;b (c)").unwrap(), "\"a;;b (c)\"");
    assert_eq!(config_atom("Das \"K\" 4").unwrap(), "r#\"Das \"K\" 4\"#");
    assert_eq!(config_atom("ends\"").unwrap(), "r#\"ends\"\"#");
}

#[test]
fn rows_keep_an_excluded_keyboard_that_is_gone() {
    let connected = ["B kbd".to_owned(), "A kbd".to_owned()];
    let excluded: BTreeSet<String> = ["Z gone".to_owned(), "B kbd".to_owned()].into();
    let rows = rows(&connected, &excluded);
    let got: Vec<_> = rows
        .iter()
        .map(|r| (r.name.as_str(), r.excluded, r.connected, r.excludable))
        .collect();
    assert_eq!(
        got,
        [
            ("A kbd", false, true, true),
            ("B kbd", true, true, true),
            ("Z gone", true, false, true),
        ]
    );
    // an unwritable name is listed and cannot be excluded
    let odd = rows_of("odd\nname");
    assert_eq!((odd.excluded, odd.excludable), (false, false));
}

fn rows_of(name: &str) -> Row {
    rows(&[name.to_owned()], &BTreeSet::new()).remove(0)
}

/// ADR 0029: a claim takes every node of the name, so its row counts them and names their kinds; a claimed keyboard that
/// is unplugged keeps its row.
#[test]
fn a_claim_row_lists_the_nodes_its_name_stands_for() {
    let text = format!(
        "{PROC}\nI: Bus=0003 Vendor=046d Product=c52b Version=0111\nN: Name=\"Logitech USB Receiver\"\nH: Handlers=sysrq kbd event6\nB: EV=120013\n\nI: Bus=0003 Vendor=046d Product=c52b Version=0111\nN: Name=\"Logitech USB Receiver\"\nH: Handlers=mouse1 event7\nB: EV=17\n\nI: Bus=0003 Vendor=046d Product=c52b Version=0111\nN: Name=\"Logitech USB Receiver\"\nH: Handlers=event8\nB: EV=1f\n"
    );
    let nodes = parse_nodes(&text);
    assert!(nodes.iter().all(|n| n.name != KANATA_OUTPUT_NAME));
    let claims = vec![
        Claim {
            name: "Logitech USB Receiver".into(),
            instance: 1,
            port: 21_001,
        },
        Claim {
            name: "Gone".into(),
            instance: 2,
            port: 21_002,
        },
    ];
    let rows = claim_rows(&nodes, &claims);
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "AT Translated Set 2 keyboard",
            "Das \"Keyboard\" 4",
            "Gone",
            "Logitech USB Receiver"
        ]
    );
    let receiver = &rows[3];
    assert_eq!(receiver.devices, 3);
    assert_eq!(
        receiver.kinds,
        [NodeKind::Keyboard, NodeKind::Mouse, NodeKind::Other]
    );
    assert_eq!(receiver.claim.as_ref().map(|c| c.instance), Some(1));
    assert!(receiver.connected);
    let twins = &rows[1];
    assert_eq!((twins.devices, twins.claim.clone()), (2, None));
    let gone = &rows[2];
    assert!(!gone.connected && gone.claimable);
    assert_eq!(gone.devices, 0);
    // the mouse alone is no keyboard to claim
    assert!(rows.iter().all(|r| r.name != "Logitech USB Receiver Mouse"));
}
