//! Recording a macro by typing it (#69, ADR 0034) as a user sees kanata through it: kanata stops while the keys are read
//! and starts again when the recording ends; with kanata stopped, the recording starts at once and leaves it stopped.

use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Event, Link, Recording, Unit};

use crate::common::Frontend;

fn recording(app: &mut Frontend, wanted: Recording) {
    app.until("the recording", |e| match e {
        Event::Recording(r) if *r == wanted => Some(()),
        _ => None,
    });
}

#[test]
fn a_recording_pauses_kanata_and_its_end_starts_it_again() {
    let world = World::new(hold);
    let mut app = Frontend::start(&world);

    // kanata stopped: the recording starts at once, and its end leaves kanata stopped
    app.state("the first state", |s| s.unit == Unit::NotInstalled);
    app.ui.start_recording();
    recording(&mut app, Recording::On);
    app.ui.stop_recording();
    recording(&mut app, Recording::Off);

    app.ui.start_kanata();
    app.state("kanata running", |s| {
        !s.busy && s.unit == Unit::Running && matches!(s.link, Link::Connected { .. })
    });

    // kanata runs: it stops before the keys are read
    app.ui.start_recording();
    recording(&mut app, Recording::Pausing);
    let stopped = app.until("the pause", |e| match e {
        Event::Stopped(result) => Some(result.is_ok()),
        _ => None,
    });
    assert!(stopped, "kanata stops for the recording");
    recording(&mut app, Recording::On);
    app.state("kanata stopped", |s| !s.busy && s.unit == Unit::Stopped);

    // the recording ends: kanata runs again
    app.ui.stop_recording();
    recording(&mut app, Recording::Off);
    let started = app.until("the start", |e| match e {
        Event::Started(result) => Some(result.is_ok()),
        _ => None,
    });
    assert!(started, "kanata starts again after the recording");
    app.state("kanata running again", |s| {
        !s.busy && s.unit == Unit::Running
    });
}
