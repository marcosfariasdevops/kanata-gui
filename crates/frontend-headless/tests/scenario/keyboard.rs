//! The keyboard view as a user sees it: the layout of the settings with every key as its cap says until a preset remaps
//! one, and the tabs of its layers, which the user adds, renames, moves and deletes (#20).

use kanata_gui_core::key_edit::{HoldChoice, Kind, Panel};
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::LayerId;
use kanata_gui_core::preset::{
    Action, Hold, MacroStep, Modifier, MouseButton, MouseDirection, Preset, TapHoldVariant,
};
use kanata_gui_core::store::{Loaded, Store};
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Answered, Event, KeyboardView, Settings};

use crate::common::Frontend;

const KEY_CAPSLOCK: u16 = 58;
const KEY_ESC: u16 = 1;

fn keyboard(
    app: &mut Frontend,
    what: &str,
    wanted: impl Fn(&KeyboardView) -> bool,
) -> KeyboardView {
    app.until(what, |e| match e {
        Event::Keyboard(view) if wanted(view) => Some((**view).clone()),
        _ => None,
    })
}

#[test]
fn shows_the_layout_of_the_settings_then_the_preset_kanata_runs() {
    let world = World::new(hold);
    let mut app = Frontend::start(&world);

    // no preset yet: the layout of the settings, nothing remapped
    let first = keyboard(&mut app, "the first keyboard", |_| true);
    assert_eq!((first.keys.len(), first.layer.as_deref()), (104, None));
    assert!(first.keys.iter().all(|k| !k.remapped));
    app.ui.change_settings(Settings {
        layout: Some(LayoutId::Iso60),
        ..Settings::default()
    });
    let sixty = keyboard(&mut app, "the 60% keyboard", |v| v.keys.len() == 62);
    assert!(
        sixty
            .keys
            .iter()
            .all(|k| k.rect.x + k.rect.w <= sixty.width)
    );

    // a preset that makes Caps Lock an Esc, on ISO, is what kanata runs
    let mut preset = Preset::new(LayoutId::Iso);
    preset.layers[0]
        .keys
        .insert(KEY_CAPSLOCK, Action::Key { code: KEY_ESC });
    Store::open(&world.dirs().config)
        .unwrap()
        .save("caps", &preset)
        .unwrap();
    app.ui.start_kanata();
    let iso = keyboard(&mut app, "the preset's keyboard", |v| v.keys.len() == 105);
    assert_eq!(iso.layer.as_deref(), Some("base"));
    let caps = iso.keys.iter().find(|k| k.code == KEY_CAPSLOCK).unwrap();
    assert!(caps.remapped && caps.action.is_some());
    assert_eq!(iso.keys.iter().filter(|k| k.remapped).count(), 1);
}

#[test]
fn the_layers_change_by_their_tabs_and_are_kept_with_the_preset() {
    const KEY_H: u16 = 35;
    let world = World::new(hold);
    Store::open(&world.dirs().config)
        .unwrap()
        .save("tabs", &Preset::new(LayoutId::Ansi))
        .unwrap();
    let mut app = Frontend::start(&world);
    let names = |v: &KeyboardView| v.layers.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    let first = keyboard(&mut app, "the preset's one tab", |v| names(v) == ["base"]);
    let base = first.layers[0].id;
    assert!(!first.layers[0].deletable && first.layers[0].move_right.is_none());
    // kanata runs the preset, so the changes can be applied
    app.ui.start_kanata();
    let started = app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(started, "kanata starts");

    // a layer added is shown, and a key changed goes to it
    app.ui.add_layer("nav");
    let nav = keyboard(&mut app, "the tab nav", |v| {
        v.layer.as_deref() == Some("nav")
    })
    .layers[1]
        .id;
    app.ui.set_key(KEY_H, Action::NoOp);
    app.ui.add_layer("sym");
    app.ui.rename_layer(nav, "Nav");
    app.ui.move_layer(nav, 2);
    keyboard(&mut app, "nav moved", |v| {
        names(v) == ["base", "sym", "Nav"]
    });

    // Caps Lock holds Nav: its delete asks first; the base layer's tab cannot go
    app.ui.show_layer(base);
    app.ui
        .set_key(KEY_CAPSLOCK, Action::LayerWhileHeld { layer: nav });
    let asked = keyboard(&mut app, "the question", |v| {
        v.layers.get(2).is_some_and(|t| t.delete_question.is_some())
    });
    assert_eq!(asked.layer.as_deref(), Some("base"));
    let sym: LayerId = asked.layers[1].id;
    app.ui.delete_layer(base);
    app.ui.delete_layer(sym);
    keyboard(&mut app, "sym deleted", |v| names(v) == ["base", "Nav"]);

    // applied and kept: the preset is saved with its layers
    app.ui.apply_changes();
    let applied = app.until("the apply", |e| match e {
        Event::Applied(r) => Some(
            r.as_ref()
                .map(|_| ())
                .map_err(|e| format!("{:?}", e.message())),
        ),
        _ => None,
    });
    assert_eq!(applied, Ok(()), "the apply works");
    app.until("the countdown", |e| match e {
        Event::Changes(c) if c.offers_keep() => Some(()),
        _ => None,
    });
    app.ui.keep_changes();
    let kept = app.until("the answer", |e| match e {
        Event::Answered(a) => Some(a.clone()),
        _ => None,
    });
    assert_eq!(kept, Answered::Kept);
    let Ok(Loaded::App(saved)) = Store::open(&world.dirs().config).unwrap().load("tabs") else {
        panic!("the preset is saved as an app preset");
    };
    assert_eq!(saved.layers.len(), 2);
    assert_eq!(saved.layers[1].name, "Nav");
    assert_eq!(saved.layers[1].keys.get(&KEY_H), Some(&Action::NoOp));
    assert_eq!(
        saved.layers[0].keys.get(&KEY_CAPSLOCK),
        Some(&Action::LayerWhileHeld { layer: nav })
    );
}

/// The user opens the key edit panel on a key of the shown layer, chooses in it and sets what it gives.
fn edit(
    app: &mut Frontend,
    view: &KeyboardView,
    code: u16,
    choose: impl FnOnce(&mut Panel),
) -> KeyboardView {
    let mut panel = Panel::open(view, code).expect("the panel opens on the key");
    choose(&mut panel);
    let action = panel.action().expect("the choice is complete");
    app.ui.set_key(code, action.clone());
    let shown = view.layer.clone();
    keyboard(app, "the key changed", move |v| {
        v.layer == shown
            && v.keys
                .iter()
                .any(|k| k.code == code && k.choice.action() == Some(action.clone()))
    })
}

#[test]
fn the_key_edit_panel_sets_every_action_on_the_shown_layer_and_apply_keeps_them() {
    const KEY_A: u16 = 30;
    const KEY_B: u16 = 48;
    const KEY_H: u16 = 35;
    const KEY_J: u16 = 36;
    const KEY_LEFT: u16 = 105;
    let world = World::new(hold);
    Store::open(&world.dirs().config)
        .unwrap()
        .save("panel", &Preset::new(LayoutId::Ansi))
        .unwrap();
    let mut app = Frontend::start(&world);
    let first = keyboard(&mut app, "the preset", |v| v.editor.is_some());
    // one layer: no layer action is offered
    let panel = Panel::open(&first, KEY_CAPSLOCK).unwrap();
    assert!(!panel.editor.kinds.contains(&Kind::LayerSwitch));
    app.ui.start_kanata();
    app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()).filter(|ok| *ok),
        _ => None,
    });
    app.ui.add_layer("nav");
    let nav_view = keyboard(&mut app, "nav shown", |v| v.layer.as_deref() == Some("nav"));
    let base = nav_view.layers[0].id;
    let nav = nav_view.layers[1].id;

    // on nav, a key the layer leaves transparent opens on the reset, and becomes another key, then one with modifiers
    let h = nav_view.keys.iter().find(|k| k.code == KEY_H).unwrap();
    assert!(h.transparent && h.choice.kind == Kind::Reset);
    let v = edit(&mut app, &nav_view, KEY_H, |p| {
        p.set_kind(Kind::Key);
        assert!(p.pick(KEY_LEFT));
    });
    assert!(!v.keys.iter().find(|k| k.code == KEY_H).unwrap().transparent);
    let v = edit(&mut app, &v, KEY_J, |p| {
        p.set_kind(Kind::KeyWithMods);
        assert!(p.press(u32::from(KEY_LEFT) + 8));
        p.toggle(Modifier::LeftShift);
    });
    let v = edit(&mut app, &v, KEY_A, |p| p.set_kind(Kind::LayerSwitch));
    assert_eq!(
        v.keys
            .iter()
            .find(|k| k.code == KEY_A)
            .unwrap()
            .choice
            .layer,
        Some(base)
    );

    // on base: Caps Lock holds nav, B switches to it, A does nothing, then is reset
    app.ui.show_layer(base);
    let v = keyboard(&mut app, "base shown", |v| {
        v.layer.as_deref() == Some("base")
    });
    let v = edit(&mut app, &v, KEY_CAPSLOCK, |p| {
        p.set_kind(Kind::LayerWhileHeld);
    });
    let v = edit(&mut app, &v, KEY_B, |p| p.set_kind(Kind::LayerSwitch));
    let v = edit(&mut app, &v, KEY_A, |p| p.set_kind(Kind::Disable));
    edit(&mut app, &v, KEY_A, |p| p.set_kind(Kind::Reset));

    // applied on trial and kept: the preset is saved with every action
    app.ui.apply_changes();
    let applied = app.until("the apply", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(applied, "kanata runs the changes");
    app.until("the countdown", |e| match e {
        Event::Changes(c) if c.offers_keep() => Some(()),
        _ => None,
    });
    app.ui.keep_changes();
    app.until("the answer", |e| match e {
        Event::Answered(Answered::Kept) => Some(()),
        _ => None,
    });
    let Ok(Loaded::App(saved)) = Store::open(&world.dirs().config).unwrap().load("panel") else {
        panic!("the preset is saved as an app preset");
    };
    assert_eq!(
        saved.layers[0].keys,
        [
            (KEY_B, Action::LayerSwitch { layer: nav }),
            (KEY_CAPSLOCK, Action::LayerWhileHeld { layer: nav }),
        ]
        .into()
    );
    assert_eq!(
        saved.layers[1].keys,
        [
            (KEY_A, Action::LayerSwitch { layer: base }),
            (KEY_H, Action::Key { code: KEY_LEFT }),
            (
                KEY_J,
                Action::KeyWithMods {
                    mods: [Modifier::LeftShift].into(),
                    code: KEY_LEFT
                }
            ),
        ]
        .into()
    );
}

/// A kanata that greets the link on its base layer and then reports the layer `nav`.
fn goes_to_nav(conn: &mut kanata_gui_core::kanata::tcp::fake::Conn) {
    conn.handshake();
    conn.send("layer_change_nav");
    conn.hold();
}

#[test]
fn marks_the_tab_of_kanatas_layer_and_shows_it_when_asked_to_follow() {
    let world = World::new(goes_to_nav);
    let mut preset = Preset::new(LayoutId::Iso);
    preset.layers.push(kanata_gui_core::preset::Layer {
        id: LayerId(1),
        name: "nav".to_owned(),
        keys: std::collections::BTreeMap::new(),
    });
    Store::open(&world.dirs().config)
        .unwrap()
        .save("default", &preset)
        .unwrap();
    let mut app = Frontend::start(&world);
    app.ui.start_kanata();
    // marked, not shown: following is off
    let marked = keyboard(&mut app, "nav marked", |v| {
        v.layers.iter().any(|t| t.active && t.name == "nav")
    });
    assert!(marked.layers[0].shown);

    app.ui.set_follow_layer(true);
    keyboard(&mut app, "nav shown", |v| {
        v.layers
            .iter()
            .any(|t| t.active && t.shown && t.name == "nav")
    });
}

/// A tap-hold (#33) made, changed and removed in the key edit panel, and kept by an apply.
#[test]
fn the_key_edit_panel_makes_changes_and_removes_a_tap_hold() {
    const KEY_A: u16 = 30;
    const KEY_B: u16 = 48;
    const KEY_F: u16 = 33;
    const KEY_J: u16 = 36;
    let world = World::new(hold);
    Store::open(&world.dirs().config)
        .unwrap()
        .save("taphold", &Preset::new(LayoutId::Ansi))
        .unwrap();
    let mut app = Frontend::start(&world);
    let first = keyboard(&mut app, "the preset", |v| v.editor.is_some());
    // a modifier can be held without another layer to point at, a layer cannot
    let panel = Panel::open(&first, KEY_F).unwrap();
    assert!(panel.editor.kinds.contains(&Kind::TapHold));
    assert_eq!(panel.editor.holds, [HoldChoice::Modifier]);
    app.ui.start_kanata();
    app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()).filter(|ok| *ok),
        _ => None,
    });
    app.ui.add_layer("nav");
    let nav_view = keyboard(&mut app, "nav shown", |v| v.layer.as_deref() == Some("nav"));
    let base = nav_view.layers[0].id;
    app.ui.show_layer(base);
    let v = keyboard(&mut app, "base shown", |v| {
        v.layer.as_deref() == Some("base")
    });

    // F taps A and holds Ctrl, J taps B and holds nav
    let v = edit(&mut app, &v, KEY_F, |p| {
        p.set_kind(Kind::TapHold);
        assert!(p.pick(KEY_A));
        p.set_hold_modifier(Modifier::LeftCtrl);
    });
    let f = v.keys.iter().find(|k| k.code == KEY_F).unwrap();
    assert!(
        f.remapped && f.action.is_some(),
        "the cap shows both actions"
    );
    let v = edit(&mut app, &v, KEY_J, |p| {
        p.set_kind(Kind::TapHold);
        assert!(p.pick(KEY_B));
        p.set_hold(HoldChoice::Layer);
        p.set_variant(TapHoldVariant::TapHoldRelease);
        p.set_hold_timeout(Some(300));
    });
    // F decides on another key's press instead, with a timing of its own
    let v = edit(&mut app, &v, KEY_F, |p| {
        assert_eq!(
            p.choice.kind,
            Kind::TapHold,
            "the panel opens on the tap-hold"
        );
        p.set_variant(TapHoldVariant::TapHoldPress);
        p.set_tap_timeout(Some(0));
    });
    // J is a plain key again
    edit(&mut app, &v, KEY_J, |p| p.set_kind(Kind::Reset));
    app.ui.apply_changes();
    let applied = app.until("the apply", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(applied, "kanata runs the changes");
    app.until("the countdown", |e| match e {
        Event::Changes(c) if c.offers_keep() => Some(()),
        _ => None,
    });
    app.ui.keep_changes();
    app.until("the answer", |e| match e {
        Event::Answered(Answered::Kept) => Some(()),
        _ => None,
    });
    let Ok(Loaded::App(saved)) = Store::open(&world.dirs().config).unwrap().load("taphold") else {
        panic!("the preset is saved as an app preset");
    };
    assert_eq!(
        saved.layers[0].keys,
        [(
            KEY_F,
            Action::TapHold {
                variant: TapHoldVariant::TapHoldPress,
                tap: KEY_A,
                hold: Hold::Modifier {
                    modifier: Modifier::LeftCtrl
                },
                tap_timeout: Some(0),
                hold_timeout: None,
                prior_idle: None,
            }
        )]
        .into()
    );
    assert!(saved.layers[1].keys.is_empty());
}

/// A one-shot (#34) made, changed and removed in the key edit panel, and kept by an apply.
#[test]
fn the_key_edit_panel_makes_changes_and_removes_a_one_shot() {
    const KEY_F: u16 = 33;
    const KEY_J: u16 = 36;
    let world = World::new(hold);
    Store::open(&world.dirs().config)
        .unwrap()
        .save("oneshot", &Preset::new(LayoutId::Ansi))
        .unwrap();
    let mut app = Frontend::start(&world);
    let first = keyboard(&mut app, "the preset", |v| v.editor.is_some());
    // a modifier can be given without another layer to point at, a layer cannot
    let panel = Panel::open(&first, KEY_F).unwrap();
    assert!(panel.editor.kinds.contains(&Kind::OneShot));
    assert_eq!(panel.editor.holds, [HoldChoice::Modifier]);
    assert_eq!(panel.editor.one_shot_timeout, 500);
    app.ui.start_kanata();
    app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()).filter(|ok| *ok),
        _ => None,
    });
    app.ui.add_layer("nav");
    let nav_view = keyboard(&mut app, "nav shown", |v| v.layer.as_deref() == Some("nav"));
    let base = nav_view.layers[0].id;
    app.ui.show_layer(base);
    let v = keyboard(&mut app, "base shown", |v| {
        v.layer.as_deref() == Some("base")
    });

    // F gives Shift to the next key, J the nav layer, within a timeout of its own
    let v = edit(&mut app, &v, KEY_F, |p| {
        p.set_kind(Kind::OneShot);
        p.set_hold_modifier(Modifier::LeftShift);
    });
    let f = v.keys.iter().find(|k| k.code == KEY_F).unwrap();
    assert!(f.remapped && f.action.is_some(), "the cap shows the action");
    let v = edit(&mut app, &v, KEY_J, |p| {
        p.set_kind(Kind::OneShot);
        p.set_hold(HoldChoice::Layer);
        p.set_one_shot_timeout(Some(1200));
    });
    // F waits for the next key with a timeout of its own as well
    let v = edit(&mut app, &v, KEY_F, |p| {
        assert_eq!(
            p.choice.kind,
            Kind::OneShot,
            "the panel opens on the one-shot"
        );
        p.set_one_shot_timeout(Some(250));
    });
    // J is a plain key again
    edit(&mut app, &v, KEY_J, |p| p.set_kind(Kind::Reset));
    app.ui.apply_changes();
    let applied = app.until("the apply", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(applied, "kanata runs the changes");
    app.until("the countdown", |e| match e {
        Event::Changes(c) if c.offers_keep() => Some(()),
        _ => None,
    });
    app.ui.keep_changes();
    app.until("the answer", |e| match e {
        Event::Answered(Answered::Kept) => Some(()),
        _ => None,
    });
    let Ok(Loaded::App(saved)) = Store::open(&world.dirs().config).unwrap().load("oneshot") else {
        panic!("the preset is saved as an app preset");
    };
    assert_eq!(
        saved.layers[0].keys,
        [(
            KEY_F,
            Action::OneShot {
                effect: Hold::Modifier {
                    modifier: Modifier::LeftShift
                },
                timeout: Some(250),
            }
        )]
        .into()
    );
    assert!(saved.layers[1].keys.is_empty());
}

/// A macro (#35) built, changed (a step moved, one replaced, one removed) and kept by an apply.
#[test]
fn the_key_edit_panel_builds_changes_and_keeps_a_macro() {
    const KEY_A: u16 = 30;
    const KEY_B: u16 = 48;
    const KEY_F: u16 = 33;
    const KEY_1: u16 = 2;
    const KEY_2: u16 = 3;
    let world = World::new(hold);
    Store::open(&world.dirs().config)
        .unwrap()
        .save("macro", &Preset::new(LayoutId::Ansi))
        .unwrap();
    let mut app = Frontend::start(&world);
    let first = keyboard(&mut app, "the preset", |v| v.editor.is_some());
    assert!(
        Panel::open(&first, KEY_F)
            .unwrap()
            .editor
            .kinds
            .contains(&Kind::Macro)
    );
    app.ui.start_kanata();
    app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()).filter(|ok| *ok),
        _ => None,
    });

    // F types A, Shift and B, waits 200 ms, then types 1
    let v = edit(&mut app, &first, KEY_F, |p| {
        p.set_kind(Kind::Macro);
        assert_eq!(p.action(), None, "a macro with no step is not complete");
        assert!(p.pick(KEY_A));
        assert!(p.add_key_step());
        p.toggle(Modifier::LeftShift);
        assert!(p.pick(KEY_B));
        assert!(p.add_key_step());
        p.set_delay(200);
        assert!(p.add_delay_step());
        p.toggle(Modifier::LeftShift);
        assert!(p.pick(KEY_1));
        assert!(p.add_key_step());
    });
    let f = v.keys.iter().find(|k| k.code == KEY_F).unwrap();
    assert!(f.remapped && f.action.is_some(), "the cap says the macro");

    // the panel opens on the macro: the delay goes first, the last key becomes 2, and the first step goes
    edit(&mut app, &v, KEY_F, |p| {
        assert_eq!(p.choice.kind, Kind::Macro);
        assert_eq!(p.choice.steps.len(), 4);
        assert!(p.move_step(2, false));
        assert!(p.move_step(1, false));
        assert!(p.pick(KEY_2));
        assert!(p.change_step(3));
        assert!(p.remove_step(1));
    });
    app.ui.apply_changes();
    let applied = app.until("the apply", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(applied, "kanata runs the changes");
    app.until("the countdown", |e| match e {
        Event::Changes(c) if c.offers_keep() => Some(()),
        _ => None,
    });
    app.ui.keep_changes();
    app.until("the answer", |e| match e {
        Event::Answered(Answered::Kept) => Some(()),
        _ => None,
    });
    let Ok(Loaded::App(saved)) = Store::open(&world.dirs().config).unwrap().load("macro") else {
        panic!("the preset is saved as an app preset");
    };
    assert_eq!(
        saved.layers[0].keys,
        [(
            KEY_F,
            Action::Macro {
                steps: vec![
                    MacroStep::Delay { ms: 200 },
                    MacroStep::KeyWithMods {
                        mods: [Modifier::LeftShift].into(),
                        code: KEY_B
                    },
                    MacroStep::Key { code: KEY_2 },
                ]
            }
        )]
        .into()
    );
}

/// A Unicode character (#41) and the mouse actions (#42) made in the key edit panel and kept by an apply, with the
/// preset's wheel and pointer values and a key's own.
#[test]
fn the_key_edit_panel_makes_a_unicode_character_and_the_mouse_actions() {
    const KEY_F: u16 = 33;
    const KEY_G: u16 = 34;
    const KEY_H: u16 = 35;
    const KEY_J: u16 = 36;
    let world = World::new(hold);
    Store::open(&world.dirs().config)
        .unwrap()
        .save("mouse", &Preset::new(LayoutId::Ansi))
        .unwrap();
    let mut app = Frontend::start(&world);
    let first = keyboard(&mut app, "the preset", |v| v.editor.is_some());
    let panel = Panel::open(&first, KEY_F).unwrap();
    for kind in [
        Kind::Unicode,
        Kind::MouseButton,
        Kind::MouseWheel,
        Kind::MouseMove,
    ] {
        assert!(panel.editor.kinds.contains(&kind), "{kind:?}");
    }
    assert_eq!(panel.editor.mouse.wheel_distance, 120);
    app.ui.start_kanata();
    app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()).filter(|ok| *ok),
        _ => None,
    });
    let v = keyboard(&mut app, "base shown", |v| {
        v.layer.as_deref() == Some("base")
    });

    let v = edit(&mut app, &v, KEY_F, |p| {
        p.set_kind(Kind::Unicode);
        assert!(p.set_unicode_text("U+1F686"));
    });
    let f = v.keys.iter().find(|k| k.code == KEY_F).unwrap();
    assert!(f.remapped && f.action.is_some(), "the cap shows the action");
    let v = edit(&mut app, &v, KEY_G, |p| {
        p.set_kind(Kind::MouseButton);
        p.set_button(MouseButton::Right);
    });
    let v = edit(&mut app, &v, KEY_H, |p| {
        p.set_kind(Kind::MouseWheel);
        p.set_direction(MouseDirection::Down);
    });
    let v = edit(&mut app, &v, KEY_J, |p| {
        p.set_kind(Kind::MouseMove);
        p.set_direction(MouseDirection::Left);
        p.set_mouse_distance(Some(8));
    });
    // the panel opens on what was made
    assert_eq!(Panel::open(&v, KEY_J).unwrap().choice.kind, Kind::MouseMove);
    app.ui.apply_changes();
    let applied = app.until("the apply", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(applied, "kanata runs the changes");
    app.until("the countdown", |e| match e {
        Event::Changes(c) if c.offers_keep() => Some(()),
        _ => None,
    });
    app.ui.keep_changes();
    app.until("the answer", |e| match e {
        Event::Answered(Answered::Kept) => Some(()),
        _ => None,
    });
    let Ok(Loaded::App(saved)) = Store::open(&world.dirs().config).unwrap().load("mouse") else {
        panic!("the preset is saved as an app preset");
    };
    assert_eq!(
        saved.layers[0].keys,
        [
            (KEY_F, Action::Unicode { codepoint: 0x1F686 }),
            (
                KEY_G,
                Action::MouseButton {
                    button: MouseButton::Right
                }
            ),
            (
                KEY_H,
                Action::MouseWheel {
                    direction: MouseDirection::Down,
                    interval: None,
                    distance: None,
                }
            ),
            (
                KEY_J,
                Action::MouseMove {
                    direction: MouseDirection::Left,
                    interval: None,
                    distance: Some(8),
                }
            ),
        ]
        .into()
    );
}

/// Applies the pending changes, keeps them when the countdown offers it, and loads the preset the apply saved.
pub(crate) fn apply_and_keep(app: &mut Frontend, world: &World, name: &str) -> Preset {
    app.ui.apply_changes();
    let applied = app.until("the apply", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(applied, "kanata runs the changes");
    app.until("the countdown", |e| match e {
        Event::Changes(c) if c.offers_keep() => Some(()),
        _ => None,
    });
    app.ui.keep_changes();
    app.until("the answer", |e| match e {
        Event::Answered(Answered::Kept) => Some(()),
        _ => None,
    });
    let Ok(Loaded::App(saved)) = Store::open(&world.dirs().config).unwrap().load(name) else {
        panic!("the preset is saved as an app preset");
    };
    saved
}

/// An opposite-hand tap-hold (#68), a tap-dance and a caps-word (#71) made in the key edit panel and kept by an apply.
#[test]
fn the_key_edit_panel_makes_an_opposite_hand_a_tap_dance_and_a_caps_word() {
    const KEY_A: u16 = 30;
    const KEY_B: u16 = 48;
    const KEY_F: u16 = 33;
    const KEY_J: u16 = 36;
    const KEY_K: u16 = 37;
    let world = World::new(hold);
    Store::open(&world.dirs().config)
        .unwrap()
        .save("variants", &Preset::new(LayoutId::Ansi))
        .unwrap();
    let mut app = Frontend::start(&world);
    let first = keyboard(&mut app, "the preset", |v| v.editor.is_some());
    let panel = Panel::open(&first, KEY_F).unwrap();
    assert!(panel.editor.kinds.contains(&Kind::TapDance));
    assert!(panel.editor.kinds.contains(&Kind::CapsWord));
    app.ui.start_kanata();
    app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()).filter(|ok| *ok),
        _ => None,
    });

    // F taps A and holds Shift when a key of the other hand follows, unless typing paused less than 150 ms before
    let v = edit(&mut app, &first, KEY_F, |p| {
        p.set_kind(Kind::TapHold);
        assert!(p.pick(KEY_A));
        p.set_variant(TapHoldVariant::TapHoldOppositeHand);
        p.set_hold_modifier(Modifier::LeftShift);
        p.set_prior_idle(150);
    });
    let f = v.keys.iter().find(|k| k.code == KEY_F).unwrap();
    assert!(f.remapped && f.action.is_some(), "the cap shows the action");
    // J is A on one tap and Ctrl+B on two; K a caps-word that a second press ends
    let v = edit(&mut app, &v, KEY_J, |p| {
        p.set_kind(Kind::TapDance);
        assert!(p.pick(KEY_A));
        assert!(p.add_key_step());
        assert!(p.pick(KEY_B));
        p.toggle(Modifier::LeftCtrl);
        assert!(p.add_key_step());
        p.set_dance_timeout(Some(300));
    });
    let j = v.keys.iter().find(|k| k.code == KEY_J).unwrap();
    assert!(j.remapped && j.action.is_some(), "the cap shows the action");
    edit(&mut app, &v, KEY_K, |p| {
        p.set_kind(Kind::CapsWord);
        p.set_caps_toggle(true);
    });
    let saved = apply_and_keep(&mut app, &world, "variants");
    assert_eq!(
        saved.layers[0].keys,
        [
            (
                KEY_F,
                Action::TapHold {
                    variant: TapHoldVariant::TapHoldOppositeHand,
                    tap: KEY_A,
                    hold: Hold::Modifier {
                        modifier: Modifier::LeftShift
                    },
                    tap_timeout: None,
                    hold_timeout: None,
                    prior_idle: Some(150),
                }
            ),
            (
                KEY_J,
                Action::TapDance {
                    steps: vec![
                        MacroStep::Key { code: KEY_A },
                        MacroStep::KeyWithMods {
                            mods: [Modifier::LeftCtrl].into(),
                            code: KEY_B
                        },
                    ],
                    timeout: Some(300),
                }
            ),
            (
                KEY_K,
                Action::CapsWord {
                    toggle: true,
                    timeout: None
                }
            ),
        ]
        .into()
    );
}

/// Picking the physical layout moves the preset kanata runs onto it: the keyboard view shows it at once, as a change that
/// Discard takes back and that Apply and Keep save.
#[test]
fn a_picked_layout_is_a_change_of_the_active_preset() {
    const KEY_KP7: u16 = 71;
    let world = World::new(hold);
    let store = Store::open(&world.dirs().config).unwrap();
    let mut preset = Preset::new(LayoutId::Ansi);
    let keys = &mut preset.layers[0].keys;
    keys.insert(KEY_CAPSLOCK, Action::Key { code: KEY_ESC });
    keys.insert(KEY_KP7, Action::NoOp);
    store.save("caps", &preset).unwrap();
    let mut app = Frontend::start(&world);
    keyboard(&mut app, "the preset on ANSI", |v| v.keys.len() == 104);
    app.ui.start_kanata();
    let started = app.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(started, "kanata starts");

    // ABNT2 shows at once, with what the preset does
    app.ui.pick_layout(LayoutId::Abnt2);
    let abnt2 = keyboard(&mut app, "the ABNT2 keyboard", |v| v.keys.len() == 107);
    assert_eq!(abnt2.keys.iter().filter(|k| k.remapped).count(), 2);
    app.until("the unapplied change", |e| match e {
        Event::Changes(c) if c.offers_apply() => Some(()),
        _ => None,
    });
    app.ui.discard_changes();
    keyboard(&mut app, "ANSI again", |v| v.keys.len() == 104);

    // a board with no numpad has no use for the numpad's key, which is back with the numpad while nothing is applied
    app.ui.pick_layout(LayoutId::Abnt2Tkl);
    let tkl = keyboard(&mut app, "the board with no numpad", |v| v.keys.len() < 104);
    assert_eq!(tkl.keys.iter().filter(|k| k.remapped).count(), 1);
    app.ui.pick_layout(LayoutId::Abnt2);
    let full = keyboard(&mut app, "the numpad again", |v| v.keys.len() == 107);
    assert_eq!(full.keys.iter().filter(|k| k.remapped).count(), 2);

    // applied and kept, it is saved
    app.ui.apply_changes();
    app.until("the countdown", |e| match e {
        Event::Changes(c) if c.offers_keep() => Some(()),
        _ => None,
    });
    // picked while the change is on trial: it waits for the answer
    app.ui.pick_layout(LayoutId::Iso);
    app.ui.keep_changes();
    keyboard(&mut app, "the ISO keyboard", |v| v.keys.len() == 105);
    let Loaded::App(saved) = store.load("caps").unwrap() else {
        panic!("not an app preset");
    };
    assert_eq!(saved.layout, LayoutId::Abnt2);
    assert_eq!(saved.layers[0].keys.len(), 2);
}
