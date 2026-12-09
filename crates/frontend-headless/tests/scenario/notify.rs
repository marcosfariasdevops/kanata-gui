//! The notification when kanata fails (#28): one notification for a failure and for a loop of restarts, none for a clean stop
//! or the emergency exit, and what the button does ([ADR 0020](../../../../docs/adr/0020-tray-and-desktop-seams.md)). The
//! notification server is the fake of the world: it records what the session sends and numbers it.

use std::thread::sleep;
use std::time::{Duration, Instant};

use kanata_gui_core::service::fake::props;
use kanata_gui_core::service::{Scope, UNIT_NAME};
use kanata_gui_core::text::{self, Message};
use kanata_gui_core::tray::Icon;
use kanata_gui_headless::Headless;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Event, NotificationId, NotifyEvent, Order, Start, TrayEvent};

use crate::common::{Frontend, WAIT};

fn unit(world: &World, active: &str, sub: &str, result: &str) {
    world.systemd.add(
        Scope::User,
        UNIT_NAME,
        props(active, sub, result, 4242, "enabled", ""),
    );
}

fn running(world: &World) {
    unit(world, "active", "running", "success");
}

fn failed(world: &World, result: &str) {
    unit(world, "failed", "failed", result);
}

fn restarting(world: &World, result: &str) {
    unit(world, "activating", "auto-restart", result);
}

/// Waits until `wanted` holds; fails the step after [`WAIT`].
fn until(world: &World, what: &str, wanted: impl Fn(&World) -> bool) {
    let end = Instant::now() + WAIT;
    while !wanted(world) {
        assert!(
            Instant::now() < end,
            "no {what} within {WAIT:?}; sent: {:#?}",
            world.notifier.sent()
        );
        sleep(Duration::from_millis(10));
    }
}

/// Waits until the session shows the tray with `icon`, which it does once it has looked at the unit.
fn shows(world: &World, icon: Icon) {
    until(world, &format!("the {icon:?} icon"), |w| {
        w.tray.last().is_some_and(|state| state.icon == icon)
    });
}

#[test]
fn a_failure_is_one_notification_with_the_reason_and_a_button() {
    let world = World::new(hold);
    running(&world);
    let _app = Frontend::start(&world);
    shows(&world, Icon::On);
    assert_eq!(world.notifier.sent(), Vec::new());

    failed(&world, "exit-code");
    until(&world, "the notification", |w| {
        !w.notifier.sent().is_empty()
    });
    let sent = world.notifier.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].title, text::show(&Message::NotifyFailedTitle).text);
    assert_eq!(sent[0].body, text::show(&Message::FailExit).text);
    assert_eq!(sent[0].action, Some(text::show(&Message::NotifyShow).text));
    assert_eq!(sent[0].replaces, None);
}

#[test]
fn a_failure_found_when_the_app_starts_is_not_told() {
    let world = World::new(hold);
    failed(&world, "exit-code");
    let _app = Frontend::start(&world);
    shows(&world, Icon::Failed);
    // later states pass through the same loop, so the first one has been looked at
    running(&world);
    shows(&world, Icon::On);
    assert_eq!(world.notifier.sent(), Vec::new());
}

#[test]
fn a_failure_found_when_the_window_starts_hidden_is_told() {
    let world = World::new(hold);
    failed(&world, "exit-code");
    let mut parts = world.parts();
    parts.start = Start::from_args(["--minimized"]);
    let _app = Frontend {
        ui: Headless::start(parts),
    };
    until(&world, "the notification", |w| w.notifier.sent().len() == 1);
}

#[test]
fn a_loop_of_restarts_is_one_notification() {
    let world = World::new(hold);
    running(&world);
    let _app = Frontend::start(&world);
    shows(&world, Icon::On);

    for _ in 0..3 {
        failed(&world, "exit-code");
        shows(&world, Icon::Failed);
        restarting(&world, "exit-code");
        shows(&world, Icon::On);
    }
    failed(&world, "exit-code");
    shows(&world, Icon::Failed);
    until(&world, "the notification", |w| {
        !w.notifier.sent().is_empty()
    });
    assert_eq!(world.notifier.sent().len(), 1);
}

#[test]
fn another_reason_in_the_burst_replaces_the_notification() {
    let world = World::new(hold);
    running(&world);
    let _app = Frontend::start(&world);
    shows(&world, Icon::On);

    failed(&world, "exit-code");
    until(&world, "the first notification", |w| {
        w.notifier.sent().len() == 1
    });
    restarting(&world, "exit-code");
    shows(&world, Icon::On);
    failed(&world, "signal");
    until(&world, "the second notification", |w| {
        w.notifier.sent().len() == 2
    });
    let sent = world.notifier.sent();
    assert_eq!(sent[1].body, text::show(&Message::FailSignal).text);
    assert_eq!(sent[1].replaces, Some(NotificationId(1)));
}

#[test]
fn a_clean_stop_and_the_emergency_exit_tell_nothing() {
    let world = World::new(hold);
    running(&world);
    let _app = Frontend::start(&world);
    shows(&world, Icon::On);

    // the emergency exit: SIGTERM, which leaves the unit inactive
    world.systemd.emergency_exit(UNIT_NAME);
    shows(&world, Icon::Off);
    assert_eq!(world.notifier.sent(), Vec::new());

    // the Stop action
    running(&world);
    shows(&world, Icon::On);
    world.tray.click(TrayEvent::Toggle);
    shows(&world, Icon::Off);
    assert_eq!(world.notifier.sent(), Vec::new());
}

#[test]
fn a_stop_after_a_failure_takes_the_notification_off_and_the_next_failure_tells_again() {
    let world = World::new(hold);
    running(&world);
    let _app = Frontend::start(&world);
    shows(&world, Icon::On);

    failed(&world, "exit-code");
    until(&world, "the notification", |w| {
        !w.notifier.sent().is_empty()
    });
    world.systemd.emergency_exit(UNIT_NAME);
    until(&world, "the notification closed", |w| {
        w.notifier.closed() == vec![NotificationId(1)]
    });

    running(&world);
    shows(&world, Icon::On);
    failed(&world, "exit-code");
    until(&world, "a notification for the new failure", |w| {
        w.notifier.sent().len() == 2
    });
    assert_eq!(world.notifier.sent()[1].replaces, None);
}

#[test]
fn kanata_running_on_ends_the_burst_and_takes_the_notification_off() {
    // the fake's calm is short (Parts::calm), so no real half minute passes
    let world = World::new(hold);
    running(&world);
    let _app = Frontend::start(&world);
    shows(&world, Icon::On);

    failed(&world, "exit-code");
    until(&world, "the notification", |w| w.notifier.sent().len() == 1);
    running(&world);
    until(&world, "the notification closed", |w| {
        w.notifier.closed() == vec![NotificationId(1)]
    });

    // a failure after the calm is a new burst: a new notification, replacing nothing
    failed(&world, "exit-code");
    until(&world, "the new notification", |w| {
        w.notifier.sent().len() == 2
    });
    assert_eq!(world.notifier.sent()[1].replaces, None);
}

#[test]
fn the_button_shows_the_window() {
    let world = World::new(hold);
    running(&world);
    let mut app = Frontend::start(&world);
    shows(&world, Icon::On);
    failed(&world, "exit-code");
    until(&world, "the notification", |w| {
        !w.notifier.sent().is_empty()
    });

    // the session learns the id of its notification a moment after the server shows it: the press is repeated until heard
    let end = Instant::now() + WAIT;
    let order = loop {
        world.notifier.raise(NotifyEvent::Action {
            id: NotificationId(1),
            token: Some("token".to_owned()),
        });
        let raised = app.ui.until(Duration::from_millis(100), |e| match e {
            Event::Window(order @ Order::Raise(_)) => Some(order.clone()),
            _ => None,
        });
        if let Some(order) = raised {
            break order;
        }
        assert!(Instant::now() < end, "no window raised within {WAIT:?}");
    };
    assert_eq!(order, Order::Raise(Some("token".to_owned())));
}

#[test]
fn a_notification_the_server_did_not_show_is_tried_again_while_the_unit_is_failed() {
    let world = World::new(hold);
    world.notifier.set_shown(false);
    running(&world);
    let _app = Frontend::start(&world);
    shows(&world, Icon::On);
    failed(&world, "exit-code");
    shows(&world, Icon::Failed);
    // it was tried, so the silence is not that nothing was asked
    until(&world, "an attempt", |w| w.notifier.attempts() >= 1);
    assert_eq!(world.notifier.sent(), Vec::new());

    // the server comes back: the next try shows it, once
    world.notifier.set_shown(true);
    until(&world, "the notification", |w| w.notifier.sent().len() == 1);
}
