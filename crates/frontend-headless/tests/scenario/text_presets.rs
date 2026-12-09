//! Text presets (#29): a preset written as kanata's own config, made, opened, checked, saved and run, with the flag for
//! `cmd` and the rule that a text kanata refuses is reported and nothing runs.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use kanata_gui_core::activate::DEFAULT_ACTIVE_FILE;
use kanata_gui_core::kanata::locate::Located;
use kanata_gui_core::kbd;
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::Preset;
use kanata_gui_core::revert::{self, Class};
use kanata_gui_core::store::{Kind, Loaded, Store};
use kanata_gui_core::text_preset;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{
    Answered, Changes, Danger, Event, LayerText, PresetList, PresetRefusal, Settings, TextChecked,
    Verdict, danger_message,
};

use crate::common::Frontend;

const TEXT: &str = "(defsrc a)\n(deflayer base a)\n";
const EDITED: &str = "(defsrc a b)\n(deflayer base b a)\n";

fn store(world: &World) -> Store {
    Store::open(&world.dirs().config).unwrap()
}

fn active_kbd(world: &World) -> String {
    fs::read_to_string(world.dirs().state.join(DEFAULT_ACTIVE_FILE)).unwrap()
}

fn list(app: &mut Frontend, what: &str, wanted: impl Fn(&PresetList) -> bool) -> PresetList {
    app.until(what, |e| match e {
        Event::Presets(list) if wanted(list) => Some((**list).clone()),
        _ => None,
    })
}

fn refused(app: &mut Frontend) -> PresetRefusal {
    app.until("a refusal", |e| match e {
        Event::PresetRefused(r) => Some(r.clone()),
        _ => None,
    })
}

fn checked(app: &mut Frontend) -> TextChecked {
    app.until("a check", |e| match e {
        Event::TextChecked(c) => Some(c.clone()),
        _ => None,
    })
}

fn opened(app: &mut Frontend) -> String {
    app.until("the text", |e| match e {
        Event::TextOpened(o) => Some(o.text.clone()),
        _ => None,
    })
}

fn applied(app: &mut Frontend) -> bool {
    app.until("the run", |e| match e {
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

fn changes(app: &mut Frontend, what: &str, wanted: impl Fn(&Changes) -> bool) -> Changes {
    app.until(what, |e| match e {
        Event::Changes(c) if wanted(c) => Some(c.clone()),
        _ => None,
    })
}

fn started(app: &mut Frontend) {
    started_with(app, Settings::default());
}

fn started_with(app: &mut Frontend, settings: Settings) {
    app.ui.change_settings(Settings {
        layout: Some(LayoutId::Ansi),
        ..settings
    });
    app.ui.start_kanata();
    let ok = app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(ok, "kanata starts");
}

/// kanata runs the app preset `default`; `text` is a text preset beside it.
fn running_default(world: &World, text: &str) -> Frontend {
    let s = store(world);
    s.save("default", &Preset::new(LayoutId::Ansi)).unwrap();
    s.save_text("text", text).unwrap();
    let mut app = Frontend::start(world);
    changes(&mut app, "an editable preset", |c| c.editable);
    started(&mut app);
    app
}

/// kanata runs the text preset `text`.
fn running_text(world: &World, text: &str) -> Frontend {
    let s = store(world);
    s.save_text("text", text).unwrap();
    s.save("work", &Preset::new(LayoutId::Ansi)).unwrap();
    fs::create_dir_all(world.dirs().state).unwrap();
    fs::write(
        world.dirs().state.join("state.toml"),
        "version = 1\nactive_preset = \"text\"\n",
    )
    .unwrap();
    let mut app = Frontend::start(world);
    started(&mut app);
    app
}

/// A kanata whose `--check` refuses every config, as the one the search finds from now on.
fn refusing(world: &World) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("kanata-gui-scenario-text-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("kanata");
    fs::write(
        &path,
        "#!/bin/sh\necho 'error: no deflayer here' >&2\nexit 1\n",
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    world.kanata.set_bundled(Some(Located::Found {
        path: path.clone(),
        version: "1.12.0".parse().unwrap(),
        tcp_server: true,
        bundled_problem: None,
    }));
    dir
}

#[test]
fn a_text_preset_is_made_opened_checked_and_saved() {
    let world = World::new(hold);
    let mut app = running_default(&world, TEXT);

    app.ui.create_text_preset();
    let l = list(&mut app, "the new text preset", |l| {
        l.get("New text preset").is_some()
    });
    assert_eq!(l.get("New text preset").map(|i| i.kind), Some(Kind::Text));
    assert_eq!(
        store(&world).load("New text preset").unwrap(),
        Loaded::Text(text_preset::STARTER.to_owned())
    );
    // another one takes the next free name
    app.ui.create_text_preset();
    list(&mut app, "the second", |l| {
        l.get("New text preset 2").is_some()
    });

    app.ui.open_text("New text preset");
    assert_eq!(opened(&mut app), text_preset::STARTER);

    app.ui.check_text("New text preset", EDITED);
    let c = checked(&mut app);
    assert_eq!(c.verdict, Verdict::Valid);
    assert_eq!(c.dangers, []);
    assert_eq!(c.danger_message(), None);
    // checking saves nothing
    assert_eq!(
        store(&world).load("New text preset").unwrap(),
        Loaded::Text(text_preset::STARTER.to_owned())
    );

    app.ui.save_text("New text preset", EDITED);
    app.until("the save", |e| {
        matches!(e, Event::TextSaved(name) if name == "New text preset").then_some(())
    });
    assert_eq!(
        store(&world).load("New text preset").unwrap(),
        Loaded::Text(EDITED.to_owned())
    );
    app.ui.open_text("New text preset");
    assert_eq!(opened(&mut app), EDITED);
}

#[test]
fn a_text_that_kanata_refuses_is_reported_and_nothing_runs() {
    let world = World::new(hold);
    let mut app = running_text(&world, TEXT);
    let before = active_kbd(&world);
    let dir = refusing(&world);

    app.ui.check_text("text", "(defsrc");
    let c = checked(&mut app);
    assert!(
        matches!(&c.verdict, Verdict::Invalid { diagnostics } if diagnostics.contains("no deflayer here")),
        "{c:?}"
    );
    assert!(c.diagnostics().contains("no deflayer here"));

    // running the draft: kanata refuses it, so it is neither saved nor run
    app.ui.run_text("text", EDITED);
    let c = checked(&mut app);
    assert!(matches!(c.verdict, Verdict::Invalid { .. }));
    assert_eq!(active_kbd(&world), before);
    assert_eq!(
        store(&world).load("text").unwrap(),
        Loaded::Text(TEXT.to_owned())
    );

    // a later command's answer proves the run ended without an apply
    app.ui.open_text("text");
    assert_eq!(opened(&mut app), TEXT);
    assert!(!app.ui.seen().iter().any(|e| matches!(e, Event::Applied(_))));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_kanata_that_cannot_be_found_leaves_the_check_unanswered() {
    let world = World::new(hold);
    let mut app = running_text(&world, TEXT);
    world
        .kanata
        .set_bundled(Some(Located::NotFound { searched: vec![] }));

    app.ui.check_text("text", TEXT);
    let c = checked(&mut app);
    assert!(matches!(c.verdict, Verdict::Unchecked(_)), "{c:?}");
}

#[test]
fn cmd_is_flagged_with_its_reason_before_it_runs() {
    let world = World::new(hold);
    let danger = "(defcfg danger-enable-cmd yes)\n(defsrc a)\n(deflayer base (cmd true))\n";
    let mut app = running_default(&world, danger);

    // in the editor
    app.ui.check_text("text", danger);
    let c = checked(&mut app);
    assert_eq!(c.dangers, [Danger::EnableCmd, Danger::Cmd]);
    assert_eq!(
        c.danger_message(),
        danger_message(&[Danger::EnableCmd, Danger::Cmd])
    );
    assert!(c.danger_message().is_some());

    // and before a switch runs it: the flag comes before the run, which is not blocked
    app.ui.switch_preset("text");
    let warned = app.until("the flag", |e| match e {
        Event::TextWarned(w) => Some(w.clone()),
        _ => None,
    });
    assert_eq!(warned.name, "text");
    assert_eq!(warned.dangers, [Danger::EnableCmd, Danger::Cmd]);
    assert!(applied(&mut app), "the switch is not refused for it");
}

#[test]
fn a_plain_text_is_not_flagged() {
    let world = World::new(hold);
    let mut app = running_default(&world, TEXT);
    app.ui.switch_preset("text");
    assert!(applied(&mut app));
    assert!(
        !app.ui
            .seen()
            .iter()
            .any(|e| matches!(e, Event::TextWarned(_)))
    );
}

#[test]
fn switching_to_a_text_preset_and_back_restarts_kanata() {
    let world = World::new(hold);
    let mut app = running_default(&world, TEXT);
    let default = kbd::generate(&Preset::new(LayoutId::Ansi)).unwrap();
    assert_eq!(active_kbd(&world), default);

    app.ui.switch_preset("text");
    assert!(applied(&mut app), "the switch to the text works");
    changes(&mut app, "the countdown", Changes::offers_keep);
    assert_eq!(active_kbd(&world), TEXT);
    let record = revert::read(&world.dirs().state).unwrap().unwrap();
    assert_eq!(record.class, Class::Restart);
    app.ui.keep_changes();
    assert_eq!(answered(&mut app), Answered::Kept);
    list(&mut app, "text active", |l| {
        l.active() == Some("text") && !l.locked
    });

    app.ui.switch_preset("default");
    assert!(applied(&mut app), "the switch back works");
    changes(&mut app, "the second countdown", Changes::offers_keep);
    assert_eq!(active_kbd(&world), default);
    // kanata ran a config the app did not generate: a restart, never a reload
    let record = revert::read(&world.dirs().state).unwrap().unwrap();
    assert_eq!(record.class, Class::Restart);
    app.ui.keep_changes();
    assert_eq!(answered(&mut app), Answered::Kept);
}

#[test]
fn the_draft_runs_on_trial_and_keep_saves_it() {
    let world = World::new(hold);
    let mut app = running_text(&world, TEXT);

    app.ui.run_text("text", EDITED);
    assert!(applied(&mut app), "the run works");
    changes(&mut app, "the countdown", Changes::offers_keep);
    assert_eq!(active_kbd(&world), EDITED);
    // on trial, the stored text is as it was
    assert_eq!(
        store(&world).load("text").unwrap(),
        Loaded::Text(TEXT.to_owned())
    );
    let record = revert::read(&world.dirs().state).unwrap().unwrap();
    assert_eq!(record.class, Class::Restart);

    app.ui.keep_changes();
    assert_eq!(answered(&mut app), Answered::Kept);
    let l = list(&mut app, "unlocked", |l| !l.locked);
    assert_eq!(l.active(), Some("text"));
    assert_eq!(active_kbd(&world), EDITED);
    assert_eq!(
        store(&world).load("text").unwrap(),
        Loaded::Text(EDITED.to_owned())
    );
}

#[test]
fn reverting_the_draft_leaves_the_stored_text_as_it_was() {
    let world = World::new(hold);
    let mut app = running_text(&world, TEXT);
    let before = active_kbd(&world);

    app.ui.run_text("text", EDITED);
    assert!(applied(&mut app), "the run works");
    changes(&mut app, "the countdown", Changes::offers_keep);
    app.ui.revert_changes();
    assert_eq!(answered(&mut app), Answered::Reverted);

    let l = list(&mut app, "text active again", |l| {
        l.active() == Some("text") && !l.locked
    });
    assert_eq!(l.active(), Some("text"));
    assert_eq!(active_kbd(&world), before);
    assert_eq!(
        store(&world).load("text").unwrap(),
        Loaded::Text(TEXT.to_owned())
    );

    // switching away and back runs the old text
    app.ui.switch_preset("work");
    assert!(applied(&mut app));
    changes(&mut app, "the countdown", Changes::offers_keep);
    app.ui.keep_changes();
    assert_eq!(answered(&mut app), Answered::Kept);
    list(&mut app, "work active", |l| {
        l.active() == Some("work") && !l.locked
    });
    app.ui.switch_preset("text");
    assert!(applied(&mut app));
    assert_eq!(active_kbd(&world), TEXT);
}

#[test]
fn the_rules_of_the_text_commands() {
    let world = World::new(hold);
    let mut app = running_default(&world, TEXT);

    // an app preset has no text
    app.ui.open_text("default");
    assert_eq!(refused(&mut app), PresetRefusal::NotText("default".into()));
    app.ui.save_text("default", TEXT);
    assert_eq!(refused(&mut app), PresetRefusal::NotText("default".into()));
    app.ui.open_text("nope");
    assert_eq!(refused(&mut app), PresetRefusal::NotFound("nope".into()));

    // only the active preset's text runs again
    app.ui.run_text("text", EDITED);
    assert_eq!(refused(&mut app), PresetRefusal::NotFound("text".into()));
    assert_eq!(
        store(&world).load("text").unwrap(),
        Loaded::Text(TEXT.to_owned())
    );

    // a text larger than a preset can be
    let big = "a".repeat(text_preset::MAX_BYTES + 1);
    app.ui.save_text("text", &big);
    assert_eq!(refused(&mut app), PresetRefusal::TextTooBig);
    app.ui.check_text("text", &big);
    assert_eq!(refused(&mut app), PresetRefusal::TextTooBig);
}

#[test]
fn a_text_is_not_saved_while_a_change_runs_on_trial() {
    let world = World::new(hold);
    let mut app = running_default(&world, TEXT);

    app.ui.switch_preset("text");
    assert!(applied(&mut app));
    changes(&mut app, "the countdown", Changes::offers_keep);
    app.ui.save_text("text", EDITED);
    assert_eq!(refused(&mut app), PresetRefusal::Locked);
    app.ui.run_text("text", EDITED);
    assert_eq!(refused(&mut app), PresetRefusal::Locked);
    assert_eq!(
        store(&world).load("text").unwrap(),
        Loaded::Text(TEXT.to_owned())
    );
    app.ui.keep_changes();
    assert_eq!(answered(&mut app), Answered::Kept);
}

fn layer_text(app: &mut Frontend, what: &str, wanted: impl Fn(Option<&LayerText>) -> bool) {
    app.until(what, |e| match e {
        Event::LayerText(text) if wanted(text.as_ref()) => Some(()),
        _ => None,
    });
}

#[test]
fn the_active_layers_text_is_shown_while_kanata_runs_a_text_preset() {
    let world = World::new(hold);
    let mut app = running_text(&world, TEXT);

    // asked of kanata on connect and with each layer: the deflayer source, as read-only text
    layer_text(&mut app, "the layer's text", |t| {
        t.is_some_and(|t| t.layer == "base" && t.text == "(deflayer base\n  a\n)")
    });

    // running an app preset takes it away
    app.ui.switch_preset("work");
    assert!(applied(&mut app), "the switch works");
    // the text went when the link did, before the run was answered: the last word on it is that there is none
    let last = app.ui.seen().iter().rev().find_map(|e| match e {
        Event::LayerText(text) => Some(text.clone()),
        _ => None,
    });
    assert_eq!(last, Some(None));
}

#[test]
fn an_app_preset_has_no_layer_text() {
    let world = World::new(hold);
    let mut app = running_default(&world, TEXT);
    // a later command's answer proves the start's events have passed
    app.ui.open_text("text");
    assert_eq!(opened(&mut app), TEXT);
    assert!(
        !app.ui
            .seen()
            .iter()
            .any(|e| matches!(e, Event::LayerText(_)))
    );
}

#[test]
fn a_text_larger_than_a_preset_can_be_is_not_read_or_switched_to() {
    let world = World::new(hold);
    let big = "a".repeat(text_preset::MAX_BYTES + 1);
    // a file the app did not write
    let presets = store(&world);
    drop(presets);
    fs::write(world.dirs().config.join("presets").join("big.kbd"), &big).unwrap();
    let mut app = running_default(&world, TEXT);

    // a new preset brings the list again
    app.ui.create_text_preset();
    let l = list(&mut app, "the list", |l| {
        l.get("big").is_some() && l.get("New text preset").is_some()
    });
    assert!(matches!(
        l.get("big").unwrap().status,
        kanata_gui_core::store::Status::Invalid(_)
    ));
    app.ui.switch_preset("big");
    assert!(matches!(refused(&mut app), PresetRefusal::Unusable(_)));
    app.ui.open_text("big");
    assert!(matches!(refused(&mut app), PresetRefusal::Unusable(_)));
    assert!(!app.ui.seen().iter().any(|e| matches!(e, Event::Applied(_))));
}

/// A kanata of the user's own, chosen in the settings (a stand-in program the fake search finds).
fn own_kanata(world: &World) -> Settings {
    let path = std::path::PathBuf::from("/usr/bin/true");
    world.kanata.set_chosen(Some(Located::Found {
        path: path.clone(),
        version: "1.12.0".parse().unwrap(),
        tcp_server: true,
        bundled_problem: None,
    }));
    Settings {
        kanata: Some(path),
        ..Settings::default()
    }
}

fn asked(app: &mut Frontend) -> kanata_gui_session::DangerAsk {
    app.until("the question", |e| match e {
        Event::ConfirmDanger(ask) => Some(ask.clone()),
        _ => None,
    })
}

const DANGER: &str = "(defcfg danger-enable-cmd yes)\n(defsrc a)\n(deflayer base (cmd true))\n";

#[test]
fn a_switch_to_a_cmd_text_on_a_kanata_of_the_users_own_waits_for_the_answer() {
    let world = World::new(hold);
    let settings = own_kanata(&world);
    let s = store(&world);
    s.save("default", &Preset::new(LayoutId::Ansi)).unwrap();
    s.save_text("text", DANGER).unwrap();
    let mut app = Frontend::start(&world);
    changes(&mut app, "an editable preset", |c| c.editable);
    started_with(&mut app, settings);
    let before = active_kbd(&world);

    app.ui.switch_preset("text");
    let ask = asked(&mut app);
    assert_eq!(ask.name, "text");
    assert_eq!(ask.draft, None);
    assert_eq!(ask.dangers, [Danger::EnableCmd, Danger::Cmd]);
    // nothing runs until the user says so
    assert_eq!(active_kbd(&world), before);
    assert!(!app.ui.seen().iter().any(|e| matches!(e, Event::Applied(_))));

    app.ui.switch_preset_confirmed("text");
    assert!(applied(&mut app), "the confirmed switch runs");
    assert_eq!(active_kbd(&world), DANGER);
}

#[test]
fn a_cmd_draft_on_a_kanata_of_the_users_own_waits_for_the_answer() {
    let world = World::new(hold);
    let settings = own_kanata(&world);
    let s = store(&world);
    s.save_text("text", TEXT).unwrap();
    s.save("work", &Preset::new(LayoutId::Ansi)).unwrap();
    fs::create_dir_all(world.dirs().state).unwrap();
    fs::write(
        world.dirs().state.join("state.toml"),
        "version = 1\nactive_preset = \"text\"\n",
    )
    .unwrap();
    let mut app = Frontend::start(&world);
    started_with(&mut app, settings);
    let before = active_kbd(&world);

    app.ui.run_text("text", DANGER);
    let ask = asked(&mut app);
    assert_eq!(ask.draft.as_deref(), Some(DANGER));
    assert_eq!(active_kbd(&world), before);
    assert!(!app.ui.seen().iter().any(|e| matches!(e, Event::Applied(_))));

    app.ui.run_text_confirmed("text", DANGER);
    assert!(applied(&mut app));
    assert_eq!(active_kbd(&world), DANGER);
}
