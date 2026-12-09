//! One instance per session: a second launch raises the first one's window, with its token.

use kanata_gui_session::fake::{PrivateBus, World, hold};
use kanata_gui_session::{Claim, Event, Order, claim};

use crate::common::Frontend;

const ID: &str = "dev.marcosfarias.KanataGui.Headless";

#[test]
fn a_second_launch_raises_the_first_window_and_exits() {
    let bus = PrivateBus::start();
    let world = World::new(hold);
    let mut app = Frontend::start(&world);
    app.until("the window to show", |e| {
        matches!(e, Event::Window(Order::Show)).then_some(())
    });
    let Claim::First(instance) = claim(&bus.bus(), ID, None) else {
        panic!("the first launch did not get the name");
    };
    app.ui.serve(instance);

    assert!(matches!(
        claim(&bus.bus(), ID, Some("the-token")),
        Claim::Second
    ));
    let token = app.until("the order to raise", |e| match e {
        Event::Window(Order::Raise(token)) => Some(token.clone()),
        _ => None,
    });
    assert_eq!(token.as_deref(), Some("the-token"));
}

#[test]
fn a_launch_with_no_bus_runs_alone() {
    let nowhere = kanata_gui_core::service::dbus::BusAddress::Address(
        "unix:path=/nonexistent/kanata-gui-bus".to_owned(),
    );
    assert!(matches!(claim(&nowhere, ID, None), Claim::Alone(_)));
}
