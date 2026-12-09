use std::fs;

use super::*;
use crate::fsutil::testutil::TempDir;
use crate::preset::Action;

fn open(d: &TempDir) -> Store {
    Store::open(&d.path().join("kanata-gui")).unwrap()
}

fn remapped() -> Preset {
    let mut p = Preset::new(LayoutId::Iso);
    p.layers[0].keys.insert(30, Action::Key { code: 31 });
    p
}

/// A store with the app presets `default` and `work` and the text preset `text`.
fn three(d: &TempDir) -> Store {
    let s = open(d);
    s.save("default", &Preset::new(LayoutId::Ansi)).unwrap();
    s.save("work", &remapped()).unwrap();
    s.save_text("text", "(defsrc a)\n(deflayer base b)\n")
        .unwrap();
    s
}

fn names(list: &List) -> Vec<&str> {
    list.items.iter().map(|i| i.name.as_str()).collect()
}

#[test]
fn the_active_and_the_selected_are_marked_apart() {
    let d = TempDir::new();
    let s = three(&d);
    let list = List::read(&s, Some("work"), Some("text"), false).unwrap();
    assert_eq!(names(&list), ["default", "text", "work"]);
    assert_eq!(list.active(), Some("work"));
    assert_eq!(list.selected(), Some("text"));
    assert!(list.get("work").is_some_and(|i| i.active && !i.selected));
    assert!(list.get("text").is_some_and(|i| i.selected && !i.active));
}

#[test]
fn another_preset_can_be_switched_to_unless_unreadable_or_locked() {
    let d = TempDir::new();
    let s = three(&d);
    let list = List::read(&s, Some("work"), None, false).unwrap();
    assert_eq!(list.may_switch("default"), Ok(()));
    assert_eq!(list.may_switch("text"), Ok(()));
    assert_eq!(
        list.may_switch("nope"),
        Err(Refusal::NotFound("nope".into()))
    );
    let locked = List::read(&s, Some("work"), None, true).unwrap();
    assert_eq!(locked.may_switch("default"), Err(Refusal::Locked));
    let unapplied = List {
        unapplied: true,
        ..list
    };
    assert_eq!(unapplied.may_switch("default"), Err(Refusal::Unapplied));
}

#[test]
fn the_selected_is_the_active_until_another_is_picked() {
    let d = TempDir::new();
    let s = three(&d);
    let list = List::read(&s, Some("work"), None, false).unwrap();
    assert_eq!(list.selected(), Some("work"));
    // a name the store does not have, or the state's dangling name, falls back as a start does
    let list = List::read(&s, Some("gone"), Some("gone too"), false).unwrap();
    assert_eq!(list.active(), Some("default"));
    assert_eq!(list.selected(), Some("default"));
}

#[test]
fn a_preset_the_app_cannot_read_is_listed_but_not_selected() {
    let d = TempDir::new();
    let s = three(&d);
    fs::write(
        d.path().join("kanata-gui/presets/newer.json"),
        r#"{"schema":99,"layout":"ansi","layers":[]}"#,
    )
    .unwrap();
    let list = List::read(&s, None, Some("newer"), false).unwrap();
    let newer = list.get("newer").unwrap();
    assert_eq!(newer.note(), Some(Message::PresetTooNew));
    assert!(!newer.selected);
    assert_eq!(list.selected(), Some("default"));
    assert_eq!(
        list.may_select("newer"),
        Err(Refusal::Unusable("newer".into()))
    );
    assert_eq!(
        list.may_duplicate("newer"),
        Err(Refusal::Unusable("newer".into()))
    );
    assert_eq!(list.may_select("text"), Ok(()));
    assert_eq!(
        list.may_select("nope"),
        Err(Refusal::NotFound("nope".into()))
    );
}

#[test]
fn names_are_made_unique() {
    let d = TempDir::new();
    let s = three(&d);
    let list = List::read(&s, None, None, false).unwrap();
    assert_eq!(list.unique("fresh"), "fresh");
    assert_eq!(list.unique(" work "), "work 2");
    s.save("work 2", &remapped()).unwrap();
    let list = List::read(&s, None, None, false).unwrap();
    assert_eq!(list.unique("work"), "work 3");
    // a long base is cut to leave room for the number, on a character's boundary
    let long = "é".repeat(MAX_NAME_BYTES);
    let name = List::read(&s, None, None, false).unwrap().unique(&long);
    assert!(name.len() <= MAX_NAME_BYTES);
    assert!(store::check_name(&name).is_ok());
}

#[test]
fn create_makes_a_copy_of_the_default_identity_preset() {
    let d = TempDir::new();
    let s = three(&d);
    let list = List::read(&s, None, None, false).unwrap();
    let name = create(&s, &list, "New preset", LayoutId::Abnt2).unwrap();
    assert_eq!(name, "New preset");
    assert_eq!(
        s.load(&name).unwrap(),
        Loaded::App(Preset::new(LayoutId::Abnt2))
    );
    let list = List::read(&s, None, None, false).unwrap();
    assert_eq!(
        create(&s, &list, "New preset", LayoutId::Abnt2).unwrap(),
        "New preset 2"
    );
    assert_eq!(
        create(&s, &list, "a/b", LayoutId::Abnt2),
        Err(Refusal::InvalidName("a/b".into()))
    );
}

#[test]
fn duplicate_copies_either_kind_as_stored() {
    let d = TempDir::new();
    let s = three(&d);
    let list = List::read(&s, None, None, false).unwrap();
    let copy = duplicate(&s, &list, "work", "Copy of work").unwrap();
    assert_eq!(s.load(&copy).unwrap(), Loaded::App(remapped()));
    let copy = duplicate(&s, &list, "text", "Copy of text").unwrap();
    assert_eq!(s.load(&copy).unwrap(), s.load("text").unwrap());
    let list = List::read(&s, None, None, false).unwrap();
    assert_eq!(
        duplicate(&s, &list, "work", "Copy of work").unwrap(),
        "Copy of work 2"
    );
    assert_eq!(
        duplicate(&s, &list, "nope", "x"),
        Err(Refusal::NotFound("nope".into()))
    );
}

#[test]
fn rename_keeps_names_unique() {
    let d = TempDir::new();
    let s = three(&d);
    let list = List::read(&s, None, None, false).unwrap();
    assert_eq!(
        rename(&s, &list, "work", "text"),
        Err(Refusal::Taken("text".into()))
    );
    assert_eq!(
        rename(&s, &list, "work", ".hidden"),
        Err(Refusal::InvalidName(".hidden".into()))
    );
    rename(&s, &list, "work", "home").unwrap();
    assert_eq!(s.load("home").unwrap(), Loaded::App(remapped()));
    let list = List::read(&s, None, None, false).unwrap();
    assert_eq!(names(&list), ["default", "home", "text"]);
}

#[test]
fn the_active_and_the_last_preset_are_not_deleted() {
    let d = TempDir::new();
    let s = three(&d);
    let list = List::read(&s, Some("work"), Some("text"), false).unwrap();
    assert_eq!(
        delete(&s, &list, "work"),
        Err(Refusal::Active("work".into()))
    );
    // the selected one can go: the window then shows the active one
    delete(&s, &list, "text").unwrap();
    delete(&s, &list, "default").unwrap();
    let list = List::read(&s, Some("work"), Some("text"), false).unwrap();
    assert_eq!(names(&list), ["work"]);
    assert_eq!(list.selected(), Some("work"));
    assert_eq!(
        delete(&s, &list, "work"),
        Err(Refusal::Active("work".into()))
    );
    // the last one, even when it is not active: one the app cannot read
    s.delete("work").unwrap();
    fs::write(d.path().join("kanata-gui/presets/broken.json"), "{").unwrap();
    let list = List::read(&s, None, None, false).unwrap();
    assert_eq!(list.active(), None);
    assert_eq!(delete(&s, &list, "broken"), Err(Refusal::Last));
}

#[test]
fn a_locked_list_only_grows() {
    let d = TempDir::new();
    let s = three(&d);
    let list = List::read(&s, Some("work"), None, true).unwrap();
    assert_eq!(list.may_select("default"), Err(Refusal::Locked));
    assert_eq!(rename(&s, &list, "default", "x"), Err(Refusal::Locked));
    assert_eq!(delete(&s, &list, "default"), Err(Refusal::Locked));
    assert!(create(&s, &list, "New preset", LayoutId::Ansi).is_ok());
    assert!(duplicate(&s, &list, "work", "Copy of work").is_ok());
}

#[test]
fn every_refusal_has_words() {
    for refusal in [
        Refusal::NotFound("a".into()),
        Refusal::InvalidName("a".into()),
        Refusal::Taken("a".into()),
        Refusal::Active("a".into()),
        Refusal::Last,
        Refusal::Unusable("a".into()),
        Refusal::Locked,
        Refusal::Store("disk full".into()),
    ] {
        assert_ne!(crate::text::english(&refusal.message()), "");
    }
}
