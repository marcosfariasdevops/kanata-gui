use super::*;

const PASSWD: &str = "root:x:0:0:root:/root:/bin/bash\nalice:x:1000:1000::/home/alice:/bin/bash\nbob:x:1001:1001::/home/bob:/bin/bash\n";
const GROUP: &str = "root:x:0:\ninput:x:104:bob\nuinput:x:986:\n";

fn alice() -> Result<Caller, Refused> {
    caller(Some(0), Some(b"1000"), PASSWD)
}

fn refusal<T: std::fmt::Debug>(r: Result<T, Refused>) -> Refusal {
    r.expect_err("refused").refusal
}

#[test]
fn two_verbs_and_no_other_argument() {
    assert_eq!(verb(&["add"]), Ok(Verb::Add));
    assert_eq!(verb(&["remove"]), Ok(Verb::Remove));
    let none: [&str; 0] = [];
    for args in [
        &none[..],
        &["add", "remove"],
        &["add", "alice"],
        &["remove", "--"],
        &["ADD"],
        &["add "],
        &["--add"],
        &[""],
        &["delete"],
    ] {
        assert_eq!(refusal(verb(args)), Refusal::Usage, "{args:?}");
    }
    // a verb with a byte after it that is not UTF-8
    assert_eq!(refusal(verb(&[b"add\xff".as_slice()])), Refusal::Usage);
}

#[test]
fn the_effective_uid_is_the_second_of_the_uid_line() {
    assert_eq!(effective_uid("Name:\tx\nUid:\t1000\t0\t0\t0\n"), Some(0));
    assert_eq!(effective_uid("Uid:\t0\t1000\t1000\t1000\n"), Some(1000));
    assert_eq!(effective_uid("Name:\tx\n"), None);
}

#[test]
fn the_account_comes_from_pkexec_uid_only() {
    assert_eq!(
        alice(),
        Ok(Caller {
            uid: 1000,
            name: "alice".into()
        })
    );
    assert_eq!(caller(Some(0), Some(b"1001"), PASSWD).unwrap().name, "bob");
}

#[test]
fn refused_when_not_started_by_pkexec() {
    // not root, whatever PKEXEC_UID says
    assert_eq!(
        refusal(caller(Some(1000), Some(b"1000"), PASSWD)),
        Refusal::NotPkexec
    );
    assert_eq!(
        refusal(caller(None, Some(b"1000"), PASSWD)),
        Refusal::NotPkexec
    );
    // root, but PKEXEC_UID is unset (sudo, or root's own shell)
    assert_eq!(refusal(caller(Some(0), None, PASSWD)), Refusal::NotPkexec);
}

#[test]
fn refused_for_a_pkexec_uid_that_is_not_one_account() {
    for raw in [
        &b""[..],
        b"+1000",
        b"-1000",
        b" 1000",
        b"1000 ",
        b"1000\n",
        b"1e3",
        b"0x3e8",
        b"alice",
        b"4294967296",
        b"99999999999999999999",
        b"\xff",
    ] {
        assert_eq!(
            refusal(caller(Some(0), Some(raw), PASSWD)),
            Refusal::Caller,
            "{:?}",
            String::from_utf8_lossy(raw)
        );
    }
    // root itself
    assert_eq!(
        refusal(caller(Some(0), Some(b"0"), PASSWD)),
        Refusal::Caller
    );
    assert_eq!(
        refusal(caller(Some(0), Some(b"00"), PASSWD)),
        Refusal::Caller
    );
    // no such account
    assert_eq!(
        refusal(caller(Some(0), Some(b"1002"), PASSWD)),
        Refusal::Caller
    );
    // the caller's name is another account's first: gpasswd, which looks the name up, would change that one
    let shadowed = format!("alice:x:999:999::/home/a:/bin/sh\n{PASSWD}");
    assert_eq!(
        refusal(caller(Some(0), Some(b"1000"), &shadowed)),
        Refusal::Caller
    );
    // two accounts with the id: which one is meant cannot be told
    let twice = format!("{PASSWD}mallory:x:1000:1000::/home/m:/bin/sh\n");
    assert_eq!(
        refusal(caller(Some(0), Some(b"1000"), &twice)),
        Refusal::Caller
    );
}

#[test]
fn refused_for_an_account_whose_name_gpasswd_would_misread() {
    for name in ["-a", "-rroot", "a b", "a,b", "123", "", ".x", "a\u{e9}"] {
        let passwd = format!("{name}:x:1000:1000::/home/x:/bin/sh\n");
        assert_eq!(
            refusal(caller(Some(0), Some(b"1000"), &passwd)),
            Refusal::Caller,
            "{name:?}"
        );
    }
    for name in ["alice", "a.b-c_d", "_svc", "host$", "u1"] {
        let passwd = format!("{name}:x:1000:1000::/home/x:/bin/sh\n");
        assert_eq!(caller(Some(0), Some(b"1000"), &passwd).unwrap().name, name);
    }
}

#[test]
fn membership_reads_the_member_list_by_exact_name() {
    assert_eq!(member(GROUP, "input", "bob"), Some(true));
    assert_eq!(member(GROUP, "input", "bo"), Some(false));
    assert_eq!(member(GROUP, "uinput", "bob"), Some(false));
    assert_eq!(member(GROUP, "uinput", ""), Some(false));
    assert_eq!(member(GROUP, "inputs", "bob"), None);
    assert_eq!(
        member("input:x:104:alice,bob\n", "input", "bob"),
        Some(true)
    );
}

#[test]
fn add_changes_only_what_is_missing() {
    assert_eq!(
        plan(Verb::Add, "alice", GROUP),
        Ok(vec![
            Step::Change {
                group: "input",
                flag: "-a"
            },
            Step::Change {
                group: "uinput",
                flag: "-a"
            },
        ])
    );
    assert_eq!(
        plan(Verb::Add, "bob", GROUP),
        Ok(vec![
            Step::Already { group: "input" },
            Step::Change {
                group: "uinput",
                flag: "-a"
            },
        ])
    );
}

#[test]
fn add_twice_is_nothing_the_second_time() {
    let after = "input:x:104:bob,alice\nuinput:x:986:alice\n";
    assert_eq!(
        plan(Verb::Add, "alice", after),
        Ok(vec![
            Step::Already { group: "input" },
            Step::Already { group: "uinput" }
        ])
    );
}

#[test]
fn add_creates_no_group_and_changes_nothing_when_one_is_missing() {
    assert_eq!(
        refusal(plan(Verb::Add, "alice", "input:x:104:\n")),
        Refusal::NoGroup
    );
    assert_eq!(
        refusal(plan(Verb::Add, "alice", "uinput:x:986:\n")),
        Refusal::NoGroup
    );
}

#[test]
fn remove_takes_out_of_the_groups_and_leaves_them() {
    let after = "input:x:104:bob,alice\nuinput:x:986:alice\n";
    assert_eq!(
        plan(Verb::Remove, "alice", after),
        Ok(vec![
            Step::Change {
                group: "input",
                flag: "-d"
            },
            Step::Change {
                group: "uinput",
                flag: "-d"
            },
        ])
    );
    assert_eq!(
        plan(Verb::Remove, "alice", GROUP),
        Ok(vec![
            Step::Already { group: "input" },
            Step::Already { group: "uinput" }
        ])
    );
    assert_eq!(
        plan(Verb::Remove, "alice", "input:x:104:alice\n"),
        Ok(vec![
            Step::Change {
                group: "input",
                flag: "-d"
            },
            Step::NoGroup { group: "uinput" },
        ])
    );
}

#[test]
fn every_refusal_has_its_own_code_and_none_is_pkexecs() {
    let mut codes: Vec<u8> = Refusal::ALL.iter().map(|r| r.code()).collect();
    for r in Refusal::ALL {
        assert_eq!(Refusal::from_code(i32::from(r.code())), Some(r));
    }
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), Refusal::ALL.len());
    assert!(codes.iter().all(|c| ![0, 1, 101, 126, 127].contains(c)));
    assert_eq!(Refusal::from_code(0), None);
    assert_eq!(Refusal::from_code(126), None);
}

#[test]
fn the_reports_name_the_user_and_the_group() {
    let add = Step::Change {
        group: "uinput",
        flag: "-a",
    };
    assert_eq!(report(Verb::Add, "alice", &add), "alice added to uinput");
    assert_eq!(
        report(Verb::Remove, "alice", &Step::NoGroup { group: "uinput" }),
        "there is no group uinput, so alice is not in it"
    );
}
