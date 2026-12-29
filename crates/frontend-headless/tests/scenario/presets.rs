//! The preset list (#23): the active and the selected preset marked apart, a new preset, a copy, a rename and a delete
//! with their rules, and the question before another preset is shown while the shown one has unapplied changes.

use std::fs;

use kanata_gui_core::activate::DEFAULT_ACTIVE_FILE;
use kanata_gui_core::kbd;
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::{Action, Preset};
use kanata_gui_core::revert::{self, Class};
use kanata_gui_core::store::{Loaded, Store};
use kanata_gui_core::templates::Template;
use kanata_gui_core::text;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{
    Answered, Changes, Event, Order, PresetList, PresetRefusal, QuitNote, Settings,
};

use crate::common::Frontend;

const KEY_CAPSLOCK: u16 = 58;

fn store(world: &World) -> Store {
    Store::open(&world.dirs().config).unwrap()
}

/// A store with the default preset and `work`, which remaps a key.
fn two(world: &World) {
    let s = store(world);
    s.save("default", &Preset::new(LayoutId::Ansi)).unwrap();
    let mut work = Preset::new(LayoutId::Ansi);
    work.layers[0].keys.insert(KEY_CAPSLOCK, Action::NoOp);
    s.save("work", &work).unwrap();
}

fn list(app: &mut Frontend, what: &str, wanted: impl Fn(&PresetList) -> bool) -> PresetList {
    app.until(what, |e| match e {
        Event::Presets(list) if wanted(list) => Some((**list).clone()),
        _ => None,
    })
}

fn names(list: &PresetList) -> Vec<&str> {
    list.items.iter().map(|i| i.name.as_str()).collect()
}

fn refused(app: &mut Frontend) -> PresetRefusal {
    app.until("a refusal", |e| match e {
        Event::PresetRefused(r) => Some(r.clone()),
        _ => None,
    })
}

fn changes(app: &mut Frontend, what: &str, wanted: impl Fn(&Changes) -> bool) -> Changes {
    app.until(what, |e| match e {
        Event::Changes(c) if wanted(c) => Some(c.clone()),
        _ => None,
    })
}

/// kanata runs the default preset, on ANSI. A store with presets has its active one editable from start-up on.
fn running(world: &World) -> Frontend {
    let filled = !store(world).list().unwrap().is_empty();
    let mut app = Frontend::start(world);
    if filled {
        changes(&mut app, "an editable preset", |c| c.editable);
    }
    app.ui.change_settings(Settings {
        layout: Some(LayoutId::Ansi),
        ..Settings::default()
    });
    app.ui.start_kanata();
    let started = app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(started, "kanata starts");
    app
}

#[test]
fn the_selected_preset_is_shown_and_the_active_one_stays() {
    let world = World::new(hold);
    two(&world);
    let mut app = Frontend::start(&world);
    // the changes come before the list
    changes(&mut app, "the active preset editable", |c| c.editable);
    let first = list(&mut app, "the list", |l| !l.items.is_empty());
    assert_eq!(names(&first), ["default", "work"]);
    assert_eq!(first.active(), Some("default"));
    assert_eq!(first.selected(), Some("default"));

    // the keyboard view, the changes and the list come in that order
    app.ui.select_preset("work");
    // the view shows work's remapped key; it is not run, so its keys are not changed here (#24 switches)
    app.until("work's keyboard", |e| match e {
        Event::Keyboard(view) => view
            .keys
            .iter()
            .any(|k| k.code == KEY_CAPSLOCK && k.remapped)
            .then_some(()),
        _ => None,
    });
    changes(&mut app, "not editable", |c| !c.editable);
    let l = list(&mut app, "work selected", |l| l.selected() == Some("work"));
    assert_eq!(l.active(), Some("default"));

    app.ui.select_preset("default");
    changes(&mut app, "editable again", |c| c.editable);
    list(&mut app, "default selected again", |l| {
        l.selected() == Some("default")
    });
}

#[test]
fn presets_are_made_copied_renamed_and_deleted_by_the_rules() {
    let world = World::new(hold);
    two(&world);
    let mut app = Frontend::start(&world);
    list(&mut app, "the list", |l| l.items.len() == 2);

    app.ui.create_preset();
    list(&mut app, "the new preset", |l| {
        l.get("New preset").is_some()
    });
    assert_eq!(
        store(&world).load("New preset").unwrap(),
        Loaded::App(Preset::new(LayoutId::Ansi))
    );
    app.ui.create_preset();
    list(&mut app, "a second new preset", |l| {
        l.get("New preset 2").is_some()
    });

    app.ui.duplicate_preset("work");
    list(&mut app, "the copy", |l| l.get("Copy of work").is_some());
    assert_eq!(
        store(&world).load("Copy of work").unwrap(),
        store(&world).load("work").unwrap()
    );

    app.ui.rename_preset("Copy of work", "work");
    assert_eq!(refused(&mut app), PresetRefusal::Taken("work".into()));
    app.ui.rename_preset("Copy of work", "home");
    list(&mut app, "the rename", |l| {
        l.get("home").is_some() && l.get("Copy of work").is_none()
    });

    app.ui.delete_preset("default");
    assert_eq!(refused(&mut app), PresetRefusal::Active("default".into()));
    // the shown one can go; the window then shows the active one
    app.ui.select_preset("home");
    list(&mut app, "home selected", |l| l.selected() == Some("home"));
    app.ui.delete_preset("home");
    let l = list(&mut app, "home deleted", |l| l.get("home").is_none());
    assert_eq!(l.selected(), Some("default"));
}

#[test]
fn a_preset_is_made_from_each_template_on_the_layout_in_use() {
    let world = World::new(hold);
    two(&world);
    let mut app = Frontend::start(&world);
    list(&mut app, "the list", |l| l.items.len() == 2);

    for template in Template::ALL {
        let name = text::english(&template.name());
        app.ui.create_preset_from_template(template);
        list(&mut app, "the preset from the template", |l| {
            l.get(&name).is_some()
        });
        assert_eq!(
            store(&world).load(&name).unwrap(),
            Loaded::App(template.preset(LayoutId::Ansi)),
            "{name}"
        );
    }
    // the same template again gets the next free name, and the first one is left as it was
    app.ui.create_preset_from_template(Template::CapsEscCtrl);
    let again = format!("{} 2", text::english(&Template::CapsEscCtrl.name()));
    let l = list(&mut app, "a second preset from the template", |l| {
        l.get(&again).is_some()
    });
    assert_eq!(
        store(&world).load(&again).unwrap(),
        Loaded::App(Template::CapsEscCtrl.preset(LayoutId::Ansi))
    );
    // the two there were, one of each template and the second one
    assert_eq!(l.items.len(), 2 + Template::ALL.len() + 1);
    assert_eq!(l.active(), Some("default"), "making a preset runs nothing");

    // the keyboard view shows the template's key as remapped once the preset is shown
    app.ui
        .select_preset(&text::english(&Template::NavigationLayer.name()));
    app.until("the navigation preset's keyboard", |e| match e {
        Event::Keyboard(view) => view
            .keys
            .iter()
            .any(|k| k.code == KEY_CAPSLOCK && k.remapped)
            .then_some(()),
        _ => None,
    });
}

#[test]
fn renaming_the_active_preset_keeps_it_active() {
    let world = World::new(hold);
    let mut app = running(&world);
    list(&mut app, "the default preset active", |l| {
        l.active() == Some("default")
    });
    app.ui.rename_preset("default", "main");
    let l = list(&mut app, "the rename", |l| l.active() == Some("main"));
    assert_eq!(l.selected(), Some("main"));
    assert_eq!(names(&l), ["main"]);
    app.ui.delete_preset("main");
    assert_eq!(refused(&mut app), PresetRefusal::Active("main".into()));
}

#[test]
fn renaming_the_active_preset_keeps_its_unapplied_changes() {
    let world = World::new(hold);
    two(&world);
    let mut app = running(&world);
    app.ui.set_key(KEY_CAPSLOCK, Action::NoOp);
    changes(&mut app, "the unapplied change", |c| c.unapplied);
    app.ui.rename_preset("default", "main");
    list(&mut app, "the rename", |l| l.active() == Some("main"));
    app.ui.choose_quit();
    app.until("the question", |e| match e {
        Event::Window(Order::ConfirmQuit(QuitNote::UnappliedChanges)) => Some(()),
        _ => None,
    });
}

#[test]
fn showing_another_preset_with_unapplied_changes_asks_first() {
    let world = World::new(hold);
    two(&world);
    let mut app = running(&world);
    app.ui.set_key(KEY_CAPSLOCK, Action::NoOp);
    changes(&mut app, "the unapplied change", |c| c.unapplied);

    app.ui.select_preset("work");
    let note = app.until("the question", |e| match e {
        Event::ConfirmSelect(note) => Some(note.clone()),
        _ => None,
    });
    assert_eq!(note.name, "work");

    app.ui.confirm_select("work");
    changes(&mut app, "the change dropped", |c| !c.unapplied);
    list(&mut app, "work selected", |l| l.selected() == Some("work"));
    app.ui.select_preset("default");
    changes(&mut app, "no change left", |c| c.editable && !c.unapplied);
    list(&mut app, "default selected", |l| {
        l.selected() == Some("default")
    });
}

#[test]
fn the_list_is_locked_while_a_change_runs_on_trial() {
    let world = World::new(hold);
    two(&world);
    let mut app = running(&world);
    app.ui.set_key(KEY_CAPSLOCK, Action::NoOp);
    changes(&mut app, "the unapplied change", |c| c.unapplied);
    app.ui.apply_changes();
    // locked from the start of the apply on
    list(&mut app, "the list locked", |l| l.locked);
    changes(&mut app, "the countdown", |c| c.revert_in.is_some());

    app.ui.select_preset("work");
    assert_eq!(refused(&mut app), PresetRefusal::Locked);
    app.ui.rename_preset("default", "main");
    assert_eq!(refused(&mut app), PresetRefusal::Locked);
    app.ui.delete_preset("work");
    assert_eq!(refused(&mut app), PresetRefusal::Locked);

    app.ui.keep_changes();
    list(&mut app, "the list unlocked", |l| !l.locked);
}

fn imported(app: &mut Frontend) -> String {
    app.until("an import", |e| match e {
        Event::PresetImported(name) => Some(name.clone()),
        _ => None,
    })
}

/// A scratch directory for the files the user picks; removed by the test.
fn files(what: &str) -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("kanata-gui-scenario-{what}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_preset_is_exported_and_imported_back_equal() {
    let world = World::new(hold);
    two(&world);
    let mut app = Frontend::start(&world);
    list(&mut app, "the list", |l| l.items.len() == 2);
    let dir = files("roundtrip");

    let json = dir.join("mine.json");
    app.ui.export_preset("work", &json);
    app.until("the export", |e| {
        matches!(e, Event::PresetExported { name, path } if name == "work" && *path == json)
            .then_some(())
    });
    app.ui.import_preset(&json);
    assert_eq!(imported(&mut app), "mine");
    let l = list(&mut app, "mine listed", |l| l.get("mine").is_some());
    assert_eq!(names(&l), ["default", "mine", "work"]);
    let Loaded::App(got) = store(&world).load("mine").unwrap() else {
        panic!("an app preset")
    };
    let Loaded::App(want) = store(&world).load("work").unwrap() else {
        panic!("an app preset")
    };
    assert_eq!(got, want);

    // the generated config is written, and importing it makes a text preset of it (#66)
    let kbd = dir.join("config.kbd");
    app.ui.export_preset("work", &kbd);
    app.until("the config export", |e| {
        matches!(e, Event::PresetExported { path, .. } if *path == kbd).then_some(())
    });
    let written = std::fs::read_to_string(&kbd).unwrap();
    assert!(written.contains("defsrc"));
    app.ui.import_preset(&kbd);
    assert_eq!(imported(&mut app), "config");
    list(&mut app, "config listed", |l| l.get("config").is_some());
    assert_eq!(store(&world).load("config").unwrap(), Loaded::Text(written));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A .kbd is imported as a text preset, as written, whatever it uses (`cmd` is flagged where it runs); one that includes
/// another file is refused and nothing is saved (#66).
#[test]
fn a_kbd_imports_as_a_text_preset_unless_it_includes_a_file() {
    let world = World::new(hold);
    two(&world);
    let mut app = Frontend::start(&world);
    list(&mut app, "the list", |l| l.items.len() == 2);
    let dir = files("kbd");
    let write = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    };

    let plain = "(defsrc caps)\n(deflayer base esc)\n";
    app.ui.import_preset(&write("plain.kbd", plain));
    assert_eq!(imported(&mut app), "plain");
    let cmd = "(defcfg danger-enable-cmd yes)\n(defsrc a)\n(deflayer base (cmd true))\n";
    app.ui.import_preset(&write("runs.kbd", cmd));
    assert_eq!(imported(&mut app), "runs");
    list(&mut app, "both listed", |l| {
        l.get("plain").is_some() && l.get("runs").is_some()
    });
    assert_eq!(
        store(&world).load("plain").unwrap(),
        Loaded::Text(plain.to_owned())
    );
    assert_eq!(
        store(&world).load("runs").unwrap(),
        Loaded::Text(cmd.to_owned())
    );

    app.ui
        .import_preset(&write("inc.kbd", "(include other.kbd)\n(defsrc a)\n"));
    assert_eq!(refused(&mut app), PresetRefusal::ImportInclude);
    assert_eq!(store(&world).list().unwrap().len(), 4);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_name_clash_asks_for_another_name() {
    let world = World::new(hold);
    two(&world);
    let mut app = Frontend::start(&world);
    list(&mut app, "the list", |l| l.items.len() == 2);
    let dir = files("clash");
    let file = dir.join("work.json");
    app.ui.export_preset("default", &file);
    app.until("the export", |e| {
        matches!(e, Event::PresetExported { .. }).then_some(())
    });

    app.ui.import_preset(&file);
    let clash = app.until("the clash", |e| match e {
        Event::ImportClash(c) => Some(c.clone()),
        _ => None,
    });
    assert_eq!(
        (clash.name.as_str(), clash.suggested.as_str()),
        ("work", "work 2")
    );
    // nothing was saved, and work is as it was
    let Loaded::App(work) = store(&world).load("work").unwrap() else {
        panic!("an app preset")
    };
    assert!(work.layers[0].keys.contains_key(&KEY_CAPSLOCK));
    assert_eq!(store(&world).list().unwrap().len(), 2);

    // a name another preset has is refused, a free one imports
    app.ui.import_preset_as(&clash.path, "default");
    assert_eq!(
        refused(&mut app),
        PresetRefusal::Taken("default".to_owned())
    );
    app.ui.import_preset_as(&clash.path, &clash.suggested);
    assert_eq!(imported(&mut app), "work 2");
    list(&mut app, "work 2 listed", |l| l.get("work 2").is_some());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_file_that_is_not_a_preset_is_refused() {
    let world = World::new(hold);
    two(&world);
    let mut app = Frontend::start(&world);
    list(&mut app, "the list", |l| l.items.len() == 2);
    let dir = files("refused");

    let write = |name: &str, bytes: &[u8]| {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    app.ui
        .import_preset(&write("newer.json", br#"{"schema":99}"#));
    assert_eq!(refused(&mut app), PresetRefusal::ImportTooNew(99));
    app.ui.import_preset(&write("broken.json", b"{"));
    assert!(matches!(refused(&mut app), PresetRefusal::ImportInvalid(_)));
    app.ui
        .import_preset(&write("huge.json", &vec![b' '; 2 << 20]));
    assert_eq!(refused(&mut app), PresetRefusal::ImportTooBig);
    app.ui.import_preset(&dir.join("missing.json"));
    assert!(matches!(refused(&mut app), PresetRefusal::Store(_)));
    assert_eq!(store(&world).list().unwrap().len(), 2);

    // a text preset has no JSON form
    store(&world)
        .save_text("notes", "(defsrc a)\n(deflayer base b)\n")
        .unwrap();
    app.ui.export_preset("notes", &dir.join("notes.json"));
    assert_eq!(
        refused(&mut app),
        PresetRefusal::ExportKind("notes".to_owned())
    );

    // a file in the store's own directory would be taken for a preset
    let inside = world.dirs().config.join("presets").join("copy.json");
    app.ui.export_preset("work", &inside);
    assert_eq!(refused(&mut app), PresetRefusal::ExportInStore);
    assert!(!inside.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}
fn active_kbd(world: &World) -> String {
    fs::read_to_string(world.dirs().state.join(DEFAULT_ACTIVE_FILE)).unwrap()
}

fn remembered(world: &World) -> String {
    fs::read_to_string(world.dirs().state.join("state.toml")).unwrap()
}

fn applied(app: &mut Frontend) -> bool {
    app.until("the switch", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    })
}

fn answered(app: &mut Frontend) -> Answered {
    app.until("an answer", |e| match e {
        Event::Answered(a) => Some(a.clone()),
        _ => None,
    })
}

#[test]
fn switching_runs_the_preset_on_trial_and_keep_makes_it_the_active_one() {
    let world = World::new(hold);
    two(&world);
    let mut app = running(&world);
    let mut work = Preset::new(LayoutId::Ansi);
    work.layers[0].keys.insert(KEY_CAPSLOCK, Action::NoOp);

    app.ui.switch_preset("work");
    assert!(applied(&mut app), "the switch works");
    changes(&mut app, "the countdown", Changes::offers_keep);
    let l = list(&mut app, "work active", |l| l.active() == Some("work"));
    assert_eq!(l.selected(), Some("work"));
    assert_eq!(active_kbd(&world), kbd::generate(&work).unwrap());
    assert!(remembered(&world).contains("work"));

    app.ui.keep_changes();
    assert_eq!(answered(&mut app), Answered::Kept);
    list(&mut app, "the list unlocked", |l| {
        !l.locked && l.active() == Some("work")
    });
    // Keep saved nothing: the preset on trial is the stored one
    assert_eq!(store(&world).load("work").unwrap(), Loaded::App(work));
    assert!(remembered(&world).contains("work"));
}

#[test]
fn reverting_a_switch_makes_the_previous_preset_the_active_one_again() {
    let world = World::new(hold);
    two(&world);
    let mut app = running(&world);
    let before = active_kbd(&world);

    app.ui.switch_preset("work");
    assert!(applied(&mut app), "the switch works");
    changes(&mut app, "the countdown", Changes::offers_keep);
    list(&mut app, "work active", |l| l.active() == Some("work"));
    app.ui.revert_changes();
    assert_eq!(answered(&mut app), Answered::Reverted);

    let l = list(&mut app, "default active again", |l| {
        l.active() == Some("default") && !l.locked
    });
    assert_eq!(l.selected(), Some("default"));
    assert_eq!(active_kbd(&world), before);
    assert!(remembered(&world).contains("default"));
}

#[test]
fn a_text_preset_is_switched_to_as_it_is() {
    let world = World::new(hold);
    two(&world);
    let text = "(defsrc a)\n(deflayer base a)\n";
    store(&world).save_text("text", text).unwrap();
    let mut app = running(&world);

    app.ui.switch_preset("text");
    assert!(applied(&mut app), "the switch works");
    changes(&mut app, "the countdown", Changes::offers_keep);
    list(&mut app, "text active", |l| l.active() == Some("text"));
    assert_eq!(active_kbd(&world), text);

    app.ui.keep_changes();
    assert_eq!(answered(&mut app), Answered::Kept);
}

#[test]
fn a_switch_is_refused_while_the_shown_preset_has_unapplied_changes() {
    let world = World::new(hold);
    two(&world);
    let mut app = running(&world);
    let before = active_kbd(&world);
    app.ui.set_key(KEY_CAPSLOCK, Action::NoOp);
    changes(&mut app, "the unapplied change", |c| c.unapplied);

    app.ui.switch_preset("work");
    assert_eq!(refused(&mut app), PresetRefusal::Unapplied);
    app.ui.switch_preset("nope");
    assert_eq!(refused(&mut app), PresetRefusal::NotFound("nope".into()));
    assert_eq!(active_kbd(&world), before);
}

#[test]
fn switching_to_the_active_preset_does_nothing() {
    let world = World::new(hold);
    two(&world);
    let mut app = running(&world);
    let before = active_kbd(&world);

    app.ui.switch_preset("default");
    // a later command's answer proves the switch ended without one
    app.ui.select_preset("work");
    list(&mut app, "work selected", |l| l.selected() == Some("work"));
    assert_eq!(active_kbd(&world), before);
    assert!(!app.ui.seen().iter().any(|e| matches!(e, Event::Applied(_))));
}

#[test]
fn a_reverted_switch_leaves_what_kanata_ran_so_the_next_one_restarts() {
    let world = World::new(hold);
    let s = store(&world);
    // a text preset that holds the app's own defcfg block: only its kind says that the app did not write it
    let text = format!("{}\n(defsrc a)\n(deflayer base a)\n", kbd::DEFCFG);
    s.save_text("text", &text).unwrap();
    s.save("work", &Preset::new(LayoutId::Ansi)).unwrap();
    fs::create_dir_all(world.dirs().state).unwrap();
    fs::write(
        world.dirs().state.join("state.toml"),
        "version = 1\nactive_preset = \"text\"\n",
    )
    .unwrap();
    let mut app = Frontend::start(&world);
    app.ui.change_settings(Settings {
        layout: Some(LayoutId::Ansi),
        ..Settings::default()
    });
    app.ui.start_kanata();
    let started = app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(started, "kanata starts");

    app.ui.switch_preset("work");
    assert!(applied(&mut app), "the switch works");
    changes(&mut app, "the countdown", Changes::offers_keep);
    app.ui.revert_changes();
    assert_eq!(answered(&mut app), Answered::Reverted);
    list(&mut app, "text active again", |l| {
        l.active() == Some("text") && !l.locked
    });

    app.ui.switch_preset("work");
    assert!(applied(&mut app), "the second switch works");
    // kanata still runs the text preset's kind of config: a restart, never a reload
    let record = revert::read(&world.dirs().state).unwrap().unwrap();
    assert_eq!(record.class, Class::Restart);
}

#[test]
fn a_switch_whose_countdown_expires_is_taken_back() {
    let world = World::new(hold);
    two(&world);
    let mut app = running(&world);
    let before = active_kbd(&world);

    app.ui.switch_preset("work");
    assert!(applied(&mut app), "the switch works");
    changes(&mut app, "the countdown", Changes::offers_keep);
    list(&mut app, "work active", |l| l.active() == Some("work"));

    // the user manager fires the timer, and the session finds the record gone
    assert!(world.fire_revert());
    assert_eq!(answered(&mut app), Answered::Reverted);
    list(&mut app, "default active again", |l| {
        l.active() == Some("default") && !l.locked
    });
    assert_eq!(active_kbd(&world), before);
    assert!(remembered(&world).contains("default"));
    assert_eq!(revert::read(&world.dirs().state).unwrap(), None);
}
