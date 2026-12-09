use super::*;
use crate::presets::Item;
use crate::store::Kind;

fn item(name: &str, active: bool, status: Status) -> Item {
    Item {
        name: name.to_owned(),
        kind: Kind::App,
        status,
        active,
        selected: active,
    }
}

fn list(items: Vec<Item>) -> List {
    List {
        items,
        locked: false,
        unapplied: false,
    }
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn four() -> List {
    list(vec![
        item("home", false, Status::Readable),
        item("work", true, Status::Readable),
        item("new", false, Status::Readable),
        item("broken", false, Status::Invalid("bad".to_owned())),
    ])
}

#[test]
fn next_and_previous_go_through_the_kept_presets_and_the_active_one() {
    // "new" was never kept and "broken" cannot be read: neither is a step
    let kept = names(&["home", "broken"]);
    assert_eq!(step(&four(), &kept, true), Some("home".to_owned()));
    assert_eq!(step(&four(), &kept, false), Some("home".to_owned()));
}

#[test]
fn next_wraps_around_the_end_and_previous_around_the_start() {
    let kept = names(&["home", "work", "new"]);
    let at_end = list(vec![
        item("home", false, Status::Readable),
        item("work", false, Status::Readable),
        item("new", true, Status::Readable),
    ]);
    assert_eq!(step(&at_end, &kept, true), Some("home".to_owned()));
    let at_start = list(vec![
        item("home", true, Status::Readable),
        item("work", false, Status::Readable),
        item("new", false, Status::Readable),
    ]);
    assert_eq!(step(&at_start, &kept, false), Some("new".to_owned()));
    assert_eq!(step(&at_start, &kept, true), Some("work".to_owned()));
}

#[test]
fn a_preset_never_kept_is_skipped() {
    let kept = names(&["home", "new"]);
    let list = list(vec![
        item("home", true, Status::Readable),
        item("work", false, Status::Readable),
        item("new", false, Status::Readable),
    ]);
    assert_eq!(step(&list, &kept, true), Some("new".to_owned()));
    assert_eq!(step(&list, &kept, false), Some("new".to_owned()));
}

#[test]
fn with_a_single_preset_there_is_nothing_to_switch_to() {
    let only = list(vec![item("home", true, Status::Readable)]);
    assert_eq!(step(&only, &names(&["home"]), true), None);
    assert_eq!(step(&only, &names(&["home"]), false), None);
    // the others were never kept
    assert_eq!(step(&four(), &[], true), None);
}

#[test]
fn with_no_active_preset_there_is_no_step() {
    let none = list(vec![
        item("home", false, Status::Readable),
        item("work", false, Status::Readable),
    ]);
    assert_eq!(step(&none, &names(&["home", "work"]), true), None);
}

#[test]
fn the_ids_are_stable_and_every_action_is_found_by_its_own() {
    assert_eq!(
        Action::ALL.map(Action::id),
        ["toggle", "next-preset", "previous-preset"]
    );
    for action in Action::ALL {
        assert_eq!(Action::from_id(action.id()), Some(action));
    }
    assert_eq!(Action::from_id("other"), None);
}
