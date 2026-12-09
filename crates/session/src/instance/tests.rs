//! The single instance against a private bus: the first launch owns the name, the second one calls Activate and
//! exits, and the first hears it with the token. Needs `dbus-daemon`, which the CI image has.

use std::collections::HashMap;
use std::time::Duration;

use kanata_gui_core::service::dbus::BusAddress;
use zbus::{OwnedVariant, Variant};
use zbus::{block_on, connection};

use super::{Activation, Claim, Instance, claim, path, token};
use crate::fake::PrivateBus;

const ID: &str = "dev.marcosfarias.KanataGui.Kde";
const SLOW: Duration = Duration::from_secs(5);

fn first(bus: &PrivateBus) -> Instance {
    match claim(&bus.bus(), ID, None) {
        Claim::First(instance) => instance,
        Claim::Second => panic!("the name was free, yet this launch was told it is second"),
        Claim::Alone(why) => panic!("the first launch ran alone: {why}"),
    }
}

fn owned(entries: &[(&str, &str)]) -> HashMap<String, OwnedVariant> {
    entries
        .iter()
        .map(|(k, v)| {
            (
                (*k).to_owned(),
                Variant::new((*v).to_owned())
                    .try_to_owned()
                    .expect("a string has no fd"),
            )
        })
        .collect()
}

#[test]
fn the_object_path_is_the_app_id() {
    assert_eq!(path(ID), "/dev/marcosfarias/KanataGui/Kde");
}

#[test]
fn the_token_is_the_wayland_one_then_the_startup_id_and_never_an_empty_one() {
    assert_eq!(
        token(owned(&[
            ("activation-token", "w"),
            ("desktop-startup-id", "x")
        ])),
        Some("w".to_owned())
    );
    assert_eq!(
        token(owned(&[("desktop-startup-id", "x")])),
        Some("x".to_owned())
    );
    assert_eq!(token(owned(&[("activation-token", "")])), None);
    assert_eq!(token(owned(&[])), None);
}

#[test]
fn the_first_launch_owns_the_name() {
    let bus = PrivateBus::start();
    let _instance = first(&bus);
    let stranger = block_on(connection::Builder::address(bus.address.as_str()).build()).unwrap();
    let has_owner = block_on(async {
        zbus::fdo::DBusProxy::new(&stranger)
            .await?
            .name_has_owner(ID.try_into().unwrap())
            .await
    })
    .unwrap();
    assert!(has_owner);
}

#[test]
fn a_second_launch_activates_the_first_with_its_token_and_exits() {
    let bus = PrivateBus::start();
    let instance = first(&bus);
    assert!(matches!(
        claim(&bus.bus(), ID, Some("token-1")),
        Claim::Second
    ));
    assert_eq!(
        instance.next(SLOW),
        Some(Activation {
            token: Some("token-1".to_owned())
        })
    );
    // a launch with no token still raises the window
    assert!(matches!(claim(&bus.bus(), ID, None), Claim::Second));
    assert_eq!(instance.next(SLOW), Some(Activation { token: None }));
}

#[test]
fn another_frontend_is_its_own_instance() {
    let bus = PrivateBus::start();
    let _kde = first(&bus);
    let gnome = claim(&bus.bus(), "dev.marcosfarias.KanataGui.Gnome", None);
    assert!(matches!(gnome, Claim::First(_)));
}

#[test]
fn the_name_is_free_again_once_the_instance_is_dropped() {
    let bus = PrivateBus::start();
    drop(first(&bus));
    let _again = first(&bus);
}

#[test]
fn without_a_bus_the_app_runs_alone() {
    let nowhere = BusAddress::Address("unix:path=/nonexistent/kanata-gui-bus".to_owned());
    assert!(matches!(claim(&nowhere, ID, None), Claim::Alone(_)));
}

#[test]
fn an_owner_that_does_not_serve_the_application_leaves_the_app_running() {
    let bus = PrivateBus::start();
    let _squatter = block_on(
        connection::Builder::address(bus.address.as_str())
            .name(ID)
            .build(),
    )
    .unwrap();
    assert!(matches!(claim(&bus.bus(), ID, None), Claim::Alone(_)));
}
