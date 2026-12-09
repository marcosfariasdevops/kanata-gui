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
fn create_from_a_template_stores_the_template_on_the_layout() {
    let d = TempDir::new();
    let s = three(&d);
    let list = List::read(&s, None, None, false).unwrap();
    let name = create_from_template(
        &s,
        &list,
        "Home row",
        LayoutId::Abnt2,
        Template::HomeRowMods,
    )
    .unwrap();
    assert_eq!(name, "Home row");
    assert_eq!(
        s.load(&name).unwrap(),
        Loaded::App(Template::HomeRowMods.preset(LayoutId::Abnt2))
    );
    // a name that is taken gets a number, and a name that is no name is refused
    let list = List::read(&s, None, None, false).unwrap();
    assert_eq!(
        create_from_template(&s, &list, "work", LayoutId::Ansi, Template::CapsEscCtrl).unwrap(),
        "work 2"
    );
    assert_eq!(
        create_from_template(&s, &list, "a/b", LayoutId::Ansi, Template::CapsEscCtrl),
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
        Refusal::RunsOnKeyboard("a".into()),
        Refusal::Unusable("a".into()),
        Refusal::NotKept("a".into()),
        Refusal::Locked,
        Refusal::Store("disk full".into()),
        Refusal::NotText("a".into()),
        Refusal::TextTooBig,
    ] {
        assert_ne!(crate::text::english(&refusal.message()), "");
    }
}

fn json_file(d: &TempDir, file: &str, preset: &Preset) -> std::path::PathBuf {
    let path = d.path().join(file);
    fs::write(&path, crate::transfer::to_json(preset).unwrap()).unwrap();
    path
}

fn read_list(s: &Store) -> List {
    List::read(s, None, None, false).unwrap()
}

#[test]
fn an_exported_json_imports_to_an_equal_preset() {
    let d = TempDir::new();
    let s = three(&d);
    let out = d.path().join("out.json");
    export(&s, "work", &out).unwrap();
    let other = open_at(&d, "other");
    assert_eq!(
        import(&other, &read_list(&other), &out, None, "New preset").unwrap(),
        Imported::Done("out".to_owned())
    );
    assert_eq!(other.load("out").unwrap(), Loaded::App(remapped()));
}

fn open_at(d: &TempDir, dir: &str) -> Store {
    Store::open(&d.path().join(dir)).unwrap()
}

#[test]
fn a_kbd_export_is_the_generated_config_or_the_text() {
    let d = TempDir::new();
    let s = three(&d);
    let app = d.path().join("work.kbd");
    export(&s, "work", &app).unwrap();
    assert_eq!(
        fs::read_to_string(&app).unwrap(),
        kbd::generate(&remapped()).unwrap()
    );
    let text = d.path().join("text.kbd");
    export(&s, "text", &text).unwrap();
    assert_eq!(
        fs::read_to_string(&text).unwrap(),
        "(defsrc a)\n(deflayer base b)\n"
    );
    // a text preset has no JSON form
    assert_eq!(
        export(&s, "text", &d.path().join("text.json")),
        Err(Refusal::ExportKind("text".to_owned()))
    );
    assert!(!d.path().join("text.json").exists());
    assert_eq!(
        export(&s, "gone", &d.path().join("gone.json")),
        Err(Refusal::NotFound("gone".to_owned()))
    );
}

#[test]
fn a_clash_suggests_a_free_name_and_saves_nothing() {
    let d = TempDir::new();
    let s = three(&d);
    let file = json_file(&d, "work.json", &Preset::new(LayoutId::Abnt2));
    let list = read_list(&s);
    assert_eq!(
        import(&s, &list, &file, None, "New preset").unwrap(),
        Imported::Clash {
            name: "work".to_owned(),
            suggested: "work 2".to_owned()
        }
    );
    assert_eq!(s.load("work").unwrap(), Loaded::App(remapped()));
    // the user's own name is taken
    assert_eq!(
        import(&s, &list, &file, Some("text"), "New preset"),
        Err(Refusal::Taken("text".to_owned()))
    );
    assert_eq!(
        import(&s, &list, &file, Some("work 2"), "New preset").unwrap(),
        Imported::Done("work 2".to_owned())
    );
    assert_eq!(
        s.load("work 2").unwrap(),
        Loaded::App(Preset::new(LayoutId::Abnt2))
    );
    assert!(matches!(
        import(&s, &list, &file, Some("a/b"), "New preset"),
        Err(Refusal::InvalidName(_))
    ));
}

#[test]
fn a_file_with_no_usable_name_is_named_by_the_fallback() {
    let d = TempDir::new();
    let s = open(&d);
    let file = json_file(&d, ".json", &Preset::new(LayoutId::Ansi));
    assert_eq!(
        import(&s, &read_list(&s), &file, None, "New preset").unwrap(),
        Imported::Done("New preset".to_owned())
    );
}

#[test]
fn a_bad_file_is_refused_and_nothing_is_saved() {
    let d = TempDir::new();
    let s = three(&d);
    let list = read_list(&s);
    let bad = d.path().join("bad.json");
    fs::write(&bad, "nope").unwrap();
    assert!(matches!(
        import(&s, &list, &bad, None, "x"),
        Err(Refusal::ImportInvalid(_))
    ));
    let newer = d.path().join("newer.json");
    fs::write(&newer, r#"{"schema":99}"#).unwrap();
    assert_eq!(
        import(&s, &list, &newer, None, "x"),
        Err(Refusal::ImportTooNew(99))
    );
    let big = d.path().join("big.json");
    fs::write(&big, vec![b' '; crate::transfer::MAX_BYTES + 1]).unwrap();
    assert_eq!(
        import(&s, &list, &big, None, "x"),
        Err(Refusal::ImportTooBig)
    );
    assert!(matches!(
        import(&s, &list, &d.path().join("none.json"), None, "x"),
        Err(Refusal::Store(_))
    ));
    assert_eq!(s.list().unwrap().len(), 3);
}

#[test]
fn a_file_in_the_stores_own_directory_is_not_written() {
    let d = TempDir::new();
    let s = three(&d);
    let inside = s.presets_dir();
    for dest in [
        inside.join("copy.json"),
        inside.join("copy.kbd"),
        inside.join("work.json"),
        inside.join("../presets/x.json"),
    ] {
        assert_eq!(
            export(&s, "work", &dest),
            Err(Refusal::ExportInStore),
            "{dest:?}"
        );
    }
    // a link to the directory is no way in either
    let link = d.path().join("link");
    std::os::unix::fs::symlink(&inside, &link).unwrap();
    assert_eq!(
        export(&s, "work", &link.join("sneaky.json")),
        Err(Refusal::ExportInStore)
    );
    assert_eq!(s.list().unwrap().len(), 3);
    assert_eq!(s.load("work").unwrap(), Loaded::App(remapped()));
    // a directory beside it is fine
    export(&s, "work", &d.path().join("ok.json")).unwrap();
}

#[test]
fn an_export_replaces_a_link_and_leaves_what_it_pointed_to() {
    let d = TempDir::new();
    let s = three(&d);
    let target = d.path().join("precious.txt");
    fs::write(&target, "mine").unwrap();
    let dest = d.path().join("out.json");
    std::os::unix::fs::symlink(&target, &dest).unwrap();
    export(&s, "work", &dest).unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), "mine");
    assert!(
        !fs::symlink_metadata(&dest)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(fs::read_to_string(&dest).unwrap().contains("\"schema\""));
    // no temp file is left beside it
    let left: Vec<_> = fs::read_dir(d.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.contains(".tmp"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn only_a_preset_the_app_can_read_is_exported() {
    let d = TempDir::new();
    let s = three(&d);
    fs::write(s.presets_dir().join("bad.json"), "nope").unwrap();
    let list = read_list(&s);
    assert_eq!(list.may_export("work"), Ok(()));
    assert_eq!(
        list.may_export("bad"),
        Err(Refusal::Unusable("bad".to_owned()))
    );
    assert_eq!(
        list.may_export("gone"),
        Err(Refusal::NotFound("gone".to_owned()))
    );
}

#[test]
fn a_new_text_preset_starts_with_the_starter_text() {
    let d = TempDir::new();
    let s = three(&d);
    let list = read_list(&s);
    let name = create_text(&s, &list, "New text preset").unwrap();
    assert_eq!(name, "New text preset");
    assert_eq!(
        s.load(&name).unwrap(),
        Loaded::Text(text_preset::STARTER.to_owned())
    );
    // the name is made unique across kinds, as for any preset
    let list = read_list(&s);
    assert_eq!(
        create_text(&s, &list, "New text preset").unwrap(),
        "New text preset 2"
    );
    assert_eq!(create_text(&s, &list, "text").unwrap(), "text 2");
    assert_eq!(
        create_text(&s, &list, "  ").unwrap_err(),
        Refusal::InvalidName(String::new())
    );
}

#[test]
fn a_text_is_opened_and_saved_as_it_is() {
    let d = TempDir::new();
    let s = three(&d);
    let list = read_list(&s);
    assert_eq!(
        open_text(&s, &list, "text").unwrap(),
        "(defsrc a)\n(deflayer base b)\n"
    );
    // a draft that kanata would refuse is kept all the same: the check is not the store's
    let draft = "(defsrc a\n";
    save_text(&s, &list, "text", draft).unwrap();
    assert_eq!(open_text(&s, &read_list(&s), "text").unwrap(), draft);
    assert_eq!(s.load("text").unwrap(), Loaded::Text(draft.to_owned()));
}

#[test]
fn only_a_text_preset_has_text() {
    let d = TempDir::new();
    let s = three(&d);
    let list = read_list(&s);
    assert_eq!(
        open_text(&s, &list, "work"),
        Err(Refusal::NotText("work".to_owned()))
    );
    assert_eq!(
        save_text(&s, &list, "work", "(defsrc a)"),
        Err(Refusal::NotText("work".to_owned()))
    );
    assert_eq!(
        open_text(&s, &list, "gone"),
        Err(Refusal::NotFound("gone".to_owned()))
    );
    // the app preset stays as it was
    assert_eq!(s.load("work").unwrap(), Loaded::App(remapped()));
}

#[test]
fn a_text_is_not_saved_while_the_list_is_locked() {
    let d = TempDir::new();
    let s = three(&d);
    let locked = List::read(&s, Some("text"), None, true).unwrap();
    assert_eq!(
        save_text(&s, &locked, "text", "(defsrc b)"),
        Err(Refusal::Locked)
    );
    assert_eq!(
        s.load("text").unwrap(),
        Loaded::Text("(defsrc a)\n(deflayer base b)\n".to_owned())
    );
    // reading it is no change
    assert!(open_text(&s, &locked, "text").is_ok());
    assert_eq!(locked.may_run_text("text"), Err(Refusal::Locked));
}

#[test]
fn a_text_larger_than_a_preset_can_be_is_refused() {
    let d = TempDir::new();
    let s = three(&d);
    let list = read_list(&s);
    let big = "a".repeat(text_preset::MAX_BYTES + 1);
    assert_eq!(save_text(&s, &list, "text", &big), Err(Refusal::TextTooBig));
    // a file larger than that, which the app did not write, is one it cannot read: listed as unreadable, not opened,
    // not switched to
    s.save_text("text", &big).unwrap();
    let list = read_list(&s);
    assert!(matches!(
        list.get("text").map(|i| &i.status),
        Some(Status::Invalid(_))
    ));
    assert_eq!(
        open_text(&s, &list, "text"),
        Err(Refusal::Unusable("text".to_owned()))
    );
    assert_eq!(
        list.may_switch("text"),
        Err(Refusal::Unusable("text".to_owned()))
    );
    assert!(s.load("text").is_err());
    let fits = "a".repeat(text_preset::MAX_BYTES);
    s.save_text("text", &fits).unwrap();
    assert_eq!(
        open_text(&s, &read_list(&s), "text").unwrap().len(),
        fits.len()
    );
}

#[test]
fn only_the_active_text_preset_can_be_run_again() {
    let d = TempDir::new();
    let s = three(&d);
    let list = List::read(&s, Some("text"), None, false).unwrap();
    assert_eq!(list.may_run_text("text"), Ok(()));
    assert_eq!(
        list.may_run_text("work"),
        Err(Refusal::NotText("work".to_owned()))
    );
    let other = List::read(&s, Some("work"), None, false).unwrap();
    assert_eq!(
        other.may_run_text("text"),
        Err(Refusal::NotFound("text".to_owned()))
    );
}

#[test]
fn a_text_that_is_not_utf8_is_unusable() {
    let d = TempDir::new();
    let s = three(&d);
    fs::write(d.path().join("kanata-gui/presets/bin.kbd"), [0xff, 0xfe]).unwrap();
    let list = read_list(&s);
    assert_eq!(
        open_text(&s, &list, "bin"),
        Err(Refusal::Unusable("bin".to_owned()))
    );
    assert_eq!(
        save_text(&s, &list, "bin", "x"),
        Err(Refusal::Unusable("bin".to_owned()))
    );
}

fn kbd_file(d: &TempDir, name: &str, text: &str) -> std::path::PathBuf {
    let path = d.path().join(name);
    fs::write(&path, text).unwrap();
    path
}

#[test]
fn a_kbd_imports_as_a_text_preset_under_the_files_name() {
    let d = TempDir::new();
    let s = open(&d);
    let text = "(defsrc caps)\n(deflayer base esc)\n";
    let file = kbd_file(&d, "mine.kbd", text);
    assert_eq!(
        import(&s, &read_list(&s), &file, None, "x").unwrap(),
        Imported::Done("mine".to_owned())
    );
    assert_eq!(s.load("mine").unwrap(), Loaded::Text(text.to_owned()));
}

#[test]
fn a_kbd_with_cmd_imports_as_it_is() {
    let d = TempDir::new();
    let s = open(&d);
    let text = "(defcfg danger-enable-cmd yes)\n(defsrc a)\n(deflayer base (cmd true))\n";
    let file = kbd_file(&d, "run.kbd", text);
    import(&s, &read_list(&s), &file, None, "x").unwrap();
    assert_eq!(s.load("run").unwrap(), Loaded::Text(text.to_owned()));
    assert!(crate::text_preset::dangers(text).contains(&crate::text_preset::Danger::Cmd));
}

#[test]
fn a_kbd_with_include_is_refused_and_nothing_is_saved() {
    let d = TempDir::new();
    let s = three(&d);
    let file = kbd_file(&d, "inc.kbd", "(include other.kbd)\n(defsrc a)\n");
    assert_eq!(
        import(&s, &read_list(&s), &file, None, "x"),
        Err(Refusal::ImportInclude)
    );
    let bin = d.path().join("bin.kbd");
    fs::write(&bin, [0xff, 0xfe]).unwrap();
    assert!(matches!(
        import(&s, &read_list(&s), &bin, None, "x"),
        Err(Refusal::ImportInvalid(_))
    ));
    assert_eq!(s.list().unwrap().len(), 3);
}

#[test]
fn a_kbd_whose_name_is_taken_is_a_clash() {
    let d = TempDir::new();
    let s = three(&d);
    let file = kbd_file(&d, "work.kbd", "(defsrc a)\n(deflayer base b)\n");
    assert!(matches!(
        import(&s, &read_list(&s), &file, None, "x").unwrap(),
        Imported::Clash { .. }
    ));
    assert_eq!(s.list().unwrap().len(), 3);
}
