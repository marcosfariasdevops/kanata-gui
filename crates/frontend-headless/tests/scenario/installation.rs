//! The kanata program the app found: a broken bundled one is told, a good one is not.

use std::path::PathBuf;

use kanata_gui_core::kanata::locate::{BundledProblem, Located};
use kanata_gui_core::text::Message;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Event, Notice, Severity};

use crate::common::Frontend;

const BUNDLED: &str = "/usr/libexec/kanata-gui/kanata";

fn found_on_path(bundled_problem: Option<BundledProblem>) -> Located {
    Located::Found {
        path: PathBuf::from("/usr/bin/kanata"),
        version: "1.12.0".parse().unwrap(),
        tcp_server: true,
        bundled_problem,
    }
}

fn missing() -> BundledProblem {
    BundledProblem::Missing {
        path: PathBuf::from(BUNDLED),
    }
}

fn installation(app: &mut Frontend) -> Option<Notice> {
    app.until("the answer of the search for kanata", |e| match e {
        Event::Installation(notice) => Some(notice.clone()),
        _ => None,
    })
}

#[test]
fn a_usable_bundled_kanata_shows_no_notice() {
    let world = World::new(hold);
    let mut app = Frontend::start(&world);
    assert_eq!(installation(&mut app), None);
}

#[test]
fn a_kanata_found_elsewhere_while_the_bundled_one_is_broken_is_a_warning_that_says_why() {
    let world = World::new(hold);
    let mut app = Frontend::start_finding(&world, found_on_path(Some(missing())));
    assert_eq!(
        installation(&mut app),
        Some(Notice {
            severity: Severity::Warning,
            message: Message::KanataInstead {
                path: "/usr/bin/kanata".to_owned()
            },
            detail: Message::BundledMissing {
                path: BUNDLED.to_owned()
            },
        })
    );
}

#[test]
fn a_broken_bundled_kanata_with_nothing_else_is_a_broken_installation_and_a_start_says_so() {
    let world = World::new(hold);
    let problem = BundledProblem::TooOld {
        path: PathBuf::from(BUNDLED),
        version: "1.9.0".parse().unwrap(),
        minimum: "1.12.0".parse().unwrap(),
    };
    let mut app = Frontend::start_finding(&world, Located::BrokenInstall(problem));
    let notice = installation(&mut app).expect("a notice");
    assert_eq!(notice.severity, Severity::Error);
    assert_eq!(notice.message, Message::InstallBroken);
    assert_eq!(
        notice.detail,
        Message::BundledTooOld {
            path: BUNDLED.to_owned(),
            version: "1.9.0".to_owned(),
            minimum: "1.12.0".to_owned(),
        }
    );

    app.ui.start_kanata();
    let error = app
        .until("the start's outcome", |e| match e {
            Event::Started(Err(error)) => Some(error.clone()),
            _ => None,
        })
        .message();
    assert_eq!(error, notice.detail);
}
