//! The window as a user sees it: it opens at the size it had when it closed.

use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Event, Order, WindowState};

use crate::common::Frontend;

fn quit(app: &mut Frontend) {
    app.until("the order to quit", |e| {
        matches!(e, Event::Window(Order::Quit { .. })).then_some(())
    });
}

#[test]
fn the_window_opens_at_the_size_it_closed_at() {
    let world = World::new(hold);
    let mut app = Frontend::start_with_window(&world);
    app.until("the window to show", |e| {
        matches!(e, Event::Window(Order::Show)).then_some(())
    });
    assert_eq!(app.ui.window().restored, Some(WindowState::default()));

    let closed = WindowState {
        width: Some(1000),
        height: Some(700),
        maximized: false,
    };
    app.ui.report_window(closed);
    app.ui.close_window();
    quit(&mut app);
    drop(app);

    let mut app = Frontend::start_with_window(&world);
    app.until("the window to show", |e| {
        matches!(e, Event::Window(Order::Show)).then_some(())
    });
    assert_eq!(app.ui.window().restored, Some(closed));
}
