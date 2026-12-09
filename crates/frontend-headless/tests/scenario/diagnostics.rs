//! The diagnostic report (#62): asked for by the user, it is finished text even while kanata is failed.

use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Event, Unit};

use crate::common::Frontend;

fn report(app: &mut Frontend) -> String {
    app.ui.copy_diagnostics();
    app.until("the diagnostic report", |e| match e {
        Event::Diagnostics(text) => Some(text.clone()),
        _ => None,
    })
}

#[test]
fn the_report_of_a_failed_kanata_has_the_reason_and_the_journal() {
    let world = World::new(hold);
    world
        .systemd
        .set_journal(&["kanata[1]: error in config", "kanata[1]: exit 1"]);
    let mut app = Frontend::start(&world);
    app.state("the first state", |s| s.unit == Unit::NotInstalled);

    // a start that fails, then the unit failed after systemd's retries
    world.systemd.set_crashing(true);
    app.ui.start_kanata();
    app.until("the failed start", |e| {
        matches!(e, Event::Started(Err(_))).then_some(())
    });
    for _ in 0..4 {
        world.systemd.advance();
    }
    app.state("kanata failed", |s| matches!(s.unit, Unit::Failed { .. }));

    let text = report(&mut app);
    assert!(
        text.starts_with("kanata-gui diagnostic information\n"),
        "{text}"
    );
    assert!(text.contains("\nUnit: Failed\n"), "{text}");
    assert!(text.contains("\nWhy it failed: "), "{text}");
    assert!(text.contains("\nkanata[1]: error in config\n"), "{text}");
    assert!(text.contains("\nkanata: "), "{text}");
    assert!(!text.contains("still looking"), "{text}");
    // the world's temporary directory is the home: it never appears
    let home = world.dirs().config;
    let home = home
        .ancestors()
        .nth(2)
        .expect("the home")
        .to_string_lossy()
        .into_owned();
    assert!(!text.contains(&home), "{text}");
}

#[test]
fn the_report_is_there_before_kanata_ever_started() {
    let world = World::new(hold);
    let mut app = Frontend::start(&world);
    let text = report(&mut app);
    assert!(text.contains("\nUnit: Never started\n"), "{text}");
    assert!(text.contains("\nActive preset: none\n"), "{text}");
    assert!(!text.contains("journal"), "{text}");
}
