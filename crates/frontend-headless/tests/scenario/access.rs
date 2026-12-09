//! The keyboard access as a user meets it (ADR 0014): not a member, a member whose session predates it, ready.

use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Access, Event, SetupOutcome, UinputAccess, Verb};

use crate::common::Frontend;

fn access(app: &mut Frontend) -> Access {
    app.until("the keyboard access", |e| match e {
        Event::Access(a) => Some(a.clone()),
        _ => None,
    })
}

#[test]
fn a_user_who_is_not_a_member_sets_it_up_and_is_told_to_log_in_again() {
    let world = World::new(hold);
    world.access.set(UinputAccess::NotMember);
    let mut app = Frontend::start(&world);

    let before = access(&mut app);
    assert_eq!(before.uinput, UinputAccess::NotMember);
    assert!(before.offers_setup());

    app.ui.set_up_access();
    assert!(access(&mut app).busy);
    let after = access(&mut app);
    assert!(matches!(after.uinput, UinputAccess::NeedsRelogin { .. }));
    assert!(!after.offers_setup());
    let outcome = app.until("the end of the setup", |e| match e {
        Event::SetupEnded { verb, outcome } => Some((*verb, outcome.clone())),
        _ => None,
    });
    assert_eq!(outcome, (Verb::Add, SetupOutcome::Done(Verb::Add)));
}

#[test]
fn a_member_whose_session_predates_it_is_offered_no_setup() {
    let world = World::new(hold);
    world.access.set(UinputAccess::NeedsRelogin {
        group: "uinput".into(),
    });
    let mut app = Frontend::start(&world);
    let access = access(&mut app);
    assert!(!access.offers_setup());
    assert!(access.message().is_some());
}

#[test]
fn a_ready_session_shows_nothing_about_it() {
    let world = World::new(hold);
    let mut app = Frontend::start(&world);
    let access = access(&mut app);
    assert_eq!(access.uinput, UinputAccess::Ready);
    assert!(!access.offers_setup());
    assert_eq!(access.message(), None);
}
