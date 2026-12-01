use super::fake::{Conn, Fake, fixture};
use super::*;
use std::sync::mpsc::RecvTimeoutError;

fn fast() -> Timing {
    Timing {
        poll: Duration::from_millis(5),
        connect_timeout: Duration::from_millis(500),
        hello_timeout: Duration::from_millis(300),
        backoff_initial: Duration::from_millis(10),
        backoff_max: Duration::from_millis(40),
        reload_grace: Duration::from_millis(100),
    }
}

fn next(link: &TcpLink) -> Event {
    link.events()
        .recv_timeout(Duration::from_secs(5))
        .expect("an event within five seconds")
}

fn layer(name: &str) -> Event {
    Event::LayerChange {
        name: name.to_owned(),
    }
}

/// What the Connected event of the `hello_ok` fixture holds.
fn connected() -> Event {
    Event::Connected {
        version: "1.12.0".to_owned(),
        protocol: 1,
        capabilities: vec![
            "reload",
            "layer-names",
            "fake-key-names",
            "layer-change",
            "hold-activated",
            "tap-activated",
            "current-layer-name",
            "current-layer-info",
            "fake-key",
            "set-mouse",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
    }
}

fn line(name: &str) -> &'static str {
    fixture(name).trim_end()
}

/// A kanata that greets, then runs `then` and keeps the connection open.
fn kanata(then: impl Fn(&mut Conn) + Send + 'static) -> Fake {
    Fake::start(move |conn| {
        conn.handshake();
        then(conn);
        conn.hold();
    })
}

/// Connects to `fake` and consumes the Connected event and the layer pushed on connect.
fn connect(fake: &Fake) -> TcpLink {
    let link = TcpLink::connect(fake.addr, fast());
    assert_eq!(next(&link), connected());
    assert_eq!(next(&link), layer("base"));
    link
}

fn reload(link: &TcpLink, timeout_ms: u64) {
    link.send(Command::Reload {
        timeout: Duration::from_millis(timeout_ms),
    });
}

#[test]
fn the_layer_pushed_on_connect_follows_connected() {
    let fake = kanata(|_| {});
    let link = TcpLink::connect(fake.addr, fast());
    assert_eq!(next(&link), connected());
    assert_eq!(next(&link), layer("base"));
    assert_eq!(fake.received(), [line("client_hello")]);
}

#[test]
fn later_layer_changes_are_events() {
    let fake = kanata(|conn| {
        conn.send("layer_change_nav");
        conn.send("layer_change_base");
    });
    let link = connect(&fake);
    assert_eq!(next(&link), layer("nav"));
    assert_eq!(next(&link), layer("base"));
}

#[test]
fn layer_names_and_the_current_layer_are_requested_and_answered() {
    let fake = kanata(|conn| {
        assert!(conn.recv().is_some());
        conn.send("layer_names");
        assert!(conn.recv().is_some());
        conn.send("current_layer_name");
    });
    let link = connect(&fake);
    link.send(Command::RequestLayerNames);
    assert_eq!(
        next(&link),
        Event::LayerNames {
            names: vec!["base".to_owned(), "nav".to_owned()]
        }
    );
    link.send(Command::RequestCurrentLayerName);
    assert_eq!(
        next(&link),
        Event::CurrentLayerName {
            name: "nav".to_owned()
        }
    );
    assert_eq!(
        fake.received()[1..],
        [
            line("client_request_layer_names"),
            line("client_request_current_layer_name")
        ]
    );
}

#[test]
fn change_layer_is_sent_as_upstream_writes_it() {
    let fake = kanata(|conn| {
        assert!(conn.recv().is_some());
        conn.send("layer_change_nav");
    });
    let link = connect(&fake);
    link.send(Command::ChangeLayer {
        name: "nav".to_owned(),
    });
    assert_eq!(next(&link), layer("nav"));
    assert_eq!(fake.received()[1], line("client_change_layer"));
}

#[test]
fn reload_that_kanata_applied_is_ok() {
    let fake = kanata(|conn| {
        assert!(conn.recv().is_some());
        conn.send("status_ok");
        conn.send("reload_result_ok");
        // What kanata pushes after a reload: the file, then the reset layer.
        conn.send("config_file_reload");
        conn.send("layer_change_base");
    });
    let link = connect(&fake);
    reload(&link, 5000);
    assert_eq!(next(&link), Event::ReloadDone(ReloadOutcome::Ok));
    assert_eq!(
        next(&link),
        Event::ConfigFileReload {
            path: "/home/user/.config/kanata-gui/active.kbd".to_owned()
        }
    );
    assert_eq!(next(&link), layer("base"));
    assert_eq!(fake.received()[1], line("client_reload"));
}

#[test]
fn reload_that_kanata_could_not_load_fails() {
    let fake = kanata(|conn| {
        assert!(conn.recv().is_some());
        conn.send("status_ok");
        conn.send("reload_result_failed");
    });
    let link = connect(&fake);
    reload(&link, 5000);
    assert!(matches!(
        next(&link),
        Event::ReloadDone(ReloadOutcome::Failed { .. })
    ));
}

#[test]
fn reload_refused_with_status_error_fails_with_the_message() {
    let fake = kanata(|conn| {
        assert!(conn.recv().is_some());
        conn.send("status_error");
    });
    let link = connect(&fake);
    reload(&link, 5000);
    assert_eq!(
        next(&link),
        Event::ReloadDone(ReloadOutcome::Failed {
            msg: "Failed to parse the config: bad syntax".to_owned()
        })
    );
}

#[test]
fn reload_result_with_timeout_is_unknown_whatever_its_ok() {
    let fake = kanata(|conn| {
        assert!(conn.recv().is_some());
        conn.send("status_ok");
        conn.send("reload_result_timeout");
    });
    let link = connect(&fake);
    reload(&link, 5000);
    assert_eq!(next(&link), Event::ReloadDone(ReloadOutcome::Unknown));
}

#[test]
fn reload_kanata_never_answers_is_unknown_after_the_timeout() {
    let fake = kanata(|conn| {
        assert!(conn.recv().is_some());
        conn.send("status_ok");
    });
    let link = connect(&fake);
    let start = Instant::now();
    reload(&link, 100);
    assert_eq!(next(&link), Event::ReloadDone(ReloadOutcome::Unknown));
    assert!(
        start.elapsed() >= Duration::from_millis(200),
        "timeout plus grace"
    );
}

#[test]
fn a_second_reload_while_one_runs_is_refused() {
    let fake = kanata(|conn| {
        assert!(conn.recv().is_some());
        conn.send("status_ok");
    });
    let link = connect(&fake);
    reload(&link, 200);
    reload(&link, 200);
    assert!(matches!(
        next(&link),
        Event::ReloadDone(ReloadOutcome::Failed { .. })
    ));
    assert_eq!(next(&link), Event::ReloadDone(ReloadOutcome::Unknown));
}

#[test]
fn a_reload_cut_off_by_a_lost_connection_is_unknown() {
    let fake = Fake::start(|conn| {
        conn.handshake();
        assert!(conn.recv().is_some());
        // The script ends: kanata went away mid-reload.
    });
    let link = connect(&fake);
    reload(&link, 5000);
    assert_eq!(next(&link), Event::ReloadDone(ReloadOutcome::Unknown));
    assert_eq!(next(&link), Event::Disconnected);
}

#[test]
fn reload_without_a_connection_fails_at_once() {
    let link = TcpLink::connect(Fake::unused_addr(), fast());
    reload(&link, 5000);
    assert!(matches!(
        next(&link),
        Event::ReloadDone(ReloadOutcome::Failed { .. })
    ));
}

#[test]
fn the_error_message_is_surfaced() {
    let fake = kanata(|conn| conn.send("error"));
    let link = connect(&fake);
    assert_eq!(
        next(&link),
        Event::ServerError {
            msg: "unknown virtual/fake key: nope".to_owned()
        }
    );
}

#[test]
fn unknown_messages_and_garbage_are_ignored() {
    let fake = kanata(|conn| {
        conn.send("hold_activated");
        conn.send("message_push");
        conn.send_raw("not json at all\n");
        conn.send_raw("{\"SomethingNew\":{\"x\":1}}\n");
        conn.send("layer_change_nav");
    });
    let link = connect(&fake);
    assert_eq!(next(&link), layer("nav"));
}

#[test]
fn a_server_that_never_answers_hello_is_too_old() {
    let fake = Fake::start(|conn| {
        conn.send("layer_change_base");
        conn.hold();
    });
    let link = TcpLink::connect(fake.addr, fast());
    assert_eq!(next(&link), Event::TooOld { version: None });
    assert_stopped(&link);
}

#[test]
fn a_server_that_answers_hello_with_an_error_is_too_old() {
    let fake = Fake::start(|conn| {
        conn.send("layer_change_base");
        assert!(conn.recv().is_some());
        conn.send("deserialize_error");
    });
    let link = TcpLink::connect(fake.addr, fast());
    assert_eq!(next(&link), Event::TooOld { version: None });
    assert_stopped(&link);
}

#[test]
fn a_server_message_error_to_hello_is_too_old_too() {
    let fake = Fake::start(|conn| {
        assert!(conn.recv().is_some());
        conn.send("error");
    });
    let link = TcpLink::connect(fake.addr, fast());
    assert_eq!(next(&link), Event::TooOld { version: None });
}

#[test]
fn a_hello_ok_below_the_pinned_version_is_too_old() {
    let fake = Fake::start(|conn| {
        conn.send("layer_change_base");
        assert!(conn.recv().is_some());
        conn.send("hello_ok_old");
        conn.hold();
    });
    let link = TcpLink::connect(fake.addr, fast());
    assert_eq!(
        next(&link),
        Event::TooOld {
            version: Some("1.11.0".to_owned())
        }
    );
    assert_stopped(&link);
}

fn assert_stopped(link: &TcpLink) {
    assert_eq!(
        link.events().recv_timeout(Duration::from_secs(5)),
        Err(RecvTimeoutError::Disconnected),
        "the link stops after TooOld"
    );
}

#[test]
fn it_reconnects_after_kanata_restarts() {
    let fake = Fake::start(|conn| {
        conn.handshake();
        if conn.index == 0 {
            // kanata goes away: the script ends and the connection closes.
            return;
        }
        conn.send("layer_change_nav");
        conn.hold();
    });
    let link = connect(&fake);
    assert_eq!(next(&link), Event::Disconnected);
    assert_eq!(next(&link), connected());
    assert_eq!(next(&link), layer("base"));
    assert_eq!(next(&link), layer("nav"));
}

#[test]
fn it_keeps_trying_while_the_connection_is_refused() {
    let addr = Fake::unused_addr();
    let link = TcpLink::connect(addr, fast());
    // Several refused tries (10, 20, 40 ms apart) before anything listens.
    thread::sleep(Duration::from_millis(150));
    let _fake = Fake::start_on(addr, |conn| {
        conn.handshake();
        conn.hold();
    });
    assert_eq!(next(&link), connected());
    assert_eq!(next(&link), layer("base"));
}

#[test]
fn the_backoff_doubles_up_to_its_cap() {
    // Refused tries are not events, so check the rule the loop uses: 100 ms, 200, 400 ... capped at 5 s.
    let timing = Timing::default();
    let mut wait = timing.backoff_initial;
    let mut waits = Vec::new();
    for _ in 0..8 {
        waits.push(wait.as_millis());
        wait = timing.next_backoff(wait);
    }
    assert_eq!(waits, [100, 200, 400, 800, 1600, 3200, 5000, 5000]);
}

#[test]
fn dropping_the_link_closes_the_connection() {
    let (tx, rx) = mpsc::channel();
    let fake = Fake::start(move |conn| {
        conn.handshake();
        conn.hold();
        tx.send(()).unwrap();
    });
    drop(connect(&fake));
    rx.recv_timeout(Duration::from_secs(5))
        .expect("the fake saw the close");
}

#[test]
fn the_messages_match_what_upstream_serialises() {
    use protocol::ClientMessage as C;
    assert_eq!(C::Hello {}.to_line(), fixture("client_hello"));
    assert_eq!(
        C::RequestLayerNames {}.to_line(),
        fixture("client_request_layer_names")
    );
    assert_eq!(
        C::RequestCurrentLayerName {}.to_line(),
        fixture("client_request_current_layer_name")
    );
    assert_eq!(
        C::ChangeLayer {
            new: "nav".to_owned()
        }
        .to_line(),
        fixture("client_change_layer")
    );
    assert_eq!(
        C::Reload {
            wait: true,
            timeout_ms: 5000
        }
        .to_line(),
        fixture("client_reload")
    );
}
