//! kanata's life as a user sees it: the app starts, kanata starts and runs, stops, and the app quits.

use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Event, Link, Order, QuitNote, Unit};

use crate::common::Frontend;

#[test]
fn starts_runs_and_stops_kanata_then_quits() {
    let world = World::new(hold);
    let mut app = Frontend::start(&world);

    // start-up: the window shows and kanata is not there yet
    let first = app.state("the first state", |_| true);
    assert_eq!(first.unit, Unit::NotInstalled);
    assert_eq!(first.link, Link::Off);
    assert_eq!(
        app.until("the window to show", |e| match e {
            Event::Window(order) => Some(order.clone()),
            _ => None,
        }),
        Order::Show
    );
    assert!(app.ui.window().shown);

    // start: kanata runs and the link follows its layer
    app.ui.start_kanata();
    let running = app.state("kanata running and connected", |s| {
        !s.busy && s.unit == Unit::Running && matches!(s.link, Link::Connected { .. })
    });
    assert_eq!(running.layer.as_deref(), Some("base"));
    let activated = app
        .until("the start's outcome", |e| match e {
            Event::Started(result) => Some(result.clone()),
            _ => None,
        })
        .expect("kanata starts");
    assert_eq!(activated.layer, "base");

    // stop: kanata stops and the link goes
    app.ui.stop_kanata();
    let stopped = app.state("kanata stopped", |s| {
        !s.busy && s.unit == Unit::Stopped && s.link == Link::Off
    });
    assert_eq!(stopped.layer, None);
    let outcome = app.until("the stop's outcome", |e| match e {
        Event::Stopped(result) => Some(result.is_ok()),
        _ => None,
    });
    assert!(outcome);

    // quit: kanata does not run, so nothing is asked
    assert_eq!(app.ui.window().exit, None);
    app.ui.close_window();
    app.until("the order to quit", |e| {
        matches!(e, Event::Window(Order::Quit { .. })).then_some(())
    });
    assert_eq!(app.ui.window().exit, Some(0));
}

#[test]
fn quit_asks_first_while_kanata_runs() {
    let world = World::new(hold).running();
    let mut app = Frontend::start(&world);
    app.state("kanata running", |s| s.unit == Unit::Running);

    app.ui.choose_quit();
    let asked = app.until("the Quit question", |e| match e {
        Event::Window(order @ Order::ConfirmQuit(_)) => Some(order.clone()),
        _ => None,
    });
    assert_eq!(asked, Order::ConfirmQuit(QuitNote::KanataKeepsRunning));
    assert_eq!(app.ui.window().exit, None);

    app.ui.confirm_quit();
    app.until("the order to quit", |e| {
        matches!(e, Event::Window(Order::Quit { .. })).then_some(())
    });
    assert_eq!(app.ui.window().exit, Some(0));
}
