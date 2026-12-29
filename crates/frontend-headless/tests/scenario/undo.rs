//! Undoing the setup as a user meets it (ADR 0014, #63): kanata runs from our unit and the user is in the groups; the
//! undo takes both out, and keeps or deletes the presets and settings.

use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::Preset;
use kanata_gui_core::service::TEMPLATE_NAME;
use kanata_gui_core::store::Store;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Data, Event, SetupOutcome, UinputAccess, Undone, Unit, Verb};

use crate::common::Frontend;

fn running(world: &World) -> Frontend {
    Store::open(&world.dirs().config)
        .and_then(|store| store.save("work", &Preset::new(LayoutId::Ansi)))
        .expect("the preset is saved");
    let mut app = Frontend::start(world);
    app.ui.start_kanata();
    app.state("kanata running", |s| s.unit == Unit::Running && !s.busy);
    app
}

fn undone(app: &mut Frontend) -> Undone {
    app.until("the end of the undo", |e| match e {
        Event::Undone(u) => Some(u.clone()),
        _ => None,
    })
}

#[test]
fn the_whole_undo_keeps_the_presets_by_default() {
    let world = World::new(hold);
    let mut app = running(&world);
    // the groups were added after this session started
    world.access.set(UinputAccess::NeedsRelogin {
        group: "uinput".into(),
    });

    app.ui.undo_setup(false);
    // the state and the access are told before the end of the undo
    app.state("kanata gone", |s| s.unit == Unit::NotInstalled && !s.busy);
    let access = app.until("the access after the undo", |e| match e {
        Event::Access(a) if !a.busy => Some(a.clone()),
        _ => None,
    });
    assert_eq!(access.uinput, UinputAccess::NotMember);
    let done = undone(&mut app);
    assert!(done.worked());
    assert_eq!(done.data, Data::Kept);
    assert_eq!(done.access, SetupOutcome::Done(Verb::Remove));
    assert!(!world.dirs().units.join(TEMPLATE_NAME).exists());
    assert!(world.dirs().config.join("presets/work.json").exists());
}

#[test]
fn the_undo_deletes_the_presets_and_settings_when_the_user_says_so() {
    let world = World::new(hold);
    let mut app = running(&world);

    app.ui.undo_setup(true);
    let done = undone(&mut app);
    assert!(done.worked());
    assert_eq!(done.data, Data::Deleted);
    assert!(!world.dirs().config.exists());
}

#[test]
fn a_refused_helper_is_reported_and_the_rest_is_still_undone() {
    let world = World::new(hold);
    world.access.answer(Some(SetupOutcome::Dismissed));
    let mut app = running(&world);

    app.ui.undo_setup(false);
    let done = undone(&mut app);
    assert!(!done.worked());
    assert!(done.unit.is_ok());
    assert_eq!(done.access, SetupOutcome::Dismissed);
}
