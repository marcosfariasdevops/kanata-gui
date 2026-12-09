use super::fake::{Conn, Fake, fixture};
use super::*;

fn fast() -> Timing {
    Timing {
        poll: Duration::from_millis(5),
        connect_timeout: Duration::from_millis(500),
        hello_timeout: Duration::from_millis(300),
        backoff_initial: Duration::from_millis(10),
        backoff_max: Duration::from_millis(40),
        stable_after: Duration::from_secs(10),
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
fn the_current_layer_info_is_requested_and_answered() {
    let fake = kanata(|conn| {
        assert!(conn.recv().is_some());
        conn.send("current_layer_info");
    });
    let link = connect(&fake);
    link.send(Command::RequestCurrentLayerInfo);
    assert_eq!(
        next(&link),
        Event::CurrentLayerInfo {
            name: "nav".to_owned(),
            cfg_text: "(deflayer nav\n  a b\n)".to_owned()
        }
    );
    assert_eq!(
        fake.received()[1..],
        [line("client_request_current_layer_info")]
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
    assert_eq!(
        next(&link),
        Event::Disconnected,
        "a stuck server is dropped"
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
    assert_eq!(next(&link), Event::Disconnected);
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
    assert_finished(&link);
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
    assert_finished(&link);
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
    assert_finished(&link);
}

fn assert_finished(link: &TcpLink) {
    reload(link, 5000);
    assert_eq!(
        next(link),
        Event::ReloadDone(ReloadOutcome::Failed {
            msg: "kanata link closed".to_owned()
        }),
        "a finished link answers reloads and sends nothing else"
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
    // Wait until several refused tries have happened (10, 20, 40 ms apart) before anything listens.
    let start = Instant::now();
    while link.attempts() < 3 {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "tries keep coming"
        );
        thread::sleep(Duration::from_millis(5));
    }
    let _fake = Fake::start_on(addr, |conn| {
        conn.handshake();
        conn.hold();
    });
    assert_eq!(next(&link), connected());
    // the try that connects may be the third, already counted while the fake started
    assert!(
        link.attempts() >= 3,
        "connected on a later try, not the first"
    );
    assert_eq!(next(&link), layer("base"));
}

#[test]
fn the_backoff_doubles_up_to_its_cap_and_starts_over_after_a_stable_connection() {
    let timing = Timing::default();
    let mut backoff = Backoff::new(&timing);
    let waits: Vec<u128> = (0..8)
        .map(|_| backoff.next_wait(None).as_millis())
        .collect();
    assert_eq!(waits, [100, 200, 400, 800, 1600, 3200, 5000, 5000]);
    // A connection that dropped at once (crash loop) does not reset it.
    assert_eq!(
        backoff
            .next_wait(Some(Duration::from_millis(50)))
            .as_millis(),
        5000
    );
    // One that lasted stable_after does.
    assert_eq!(
        backoff.next_wait(Some(timing.stable_after)).as_millis(),
        100
    );
    assert_eq!(backoff.next_wait(None).as_millis(), 200);
}

#[test]
fn three_connections_closed_before_hello_ok_make_the_server_too_old() {
    let fake = Fake::start(|conn| {
        conn.send("layer_change_base");
        // The script ends: the connection closes before any HelloOk.
    });
    let link = TcpLink::connect(fake.addr, fast());
    assert_eq!(next(&link), Event::TooOld { version: None });
    assert_eq!(link.attempts(), 3);
    assert_finished(&link);
}

#[test]
fn a_connection_that_got_through_hello_resets_the_count_of_early_closes() {
    let fake = Fake::start(|conn| match conn.index {
        0 | 1 => conn.send("layer_change_base"),
        2 => conn.handshake(),
        _ => conn.hold(),
    });
    let link = TcpLink::connect(fake.addr, fast());
    assert_eq!(next(&link), connected());
    assert_eq!(next(&link), layer("base"));
    // Two early closes, then a good connection that ends: the count starts over, so no TooOld follows.
    assert_eq!(next(&link), Event::Disconnected);
    assert_eq!(link.attempts(), 3);
}

#[test]
fn a_chatty_server_cannot_keep_the_handshake_open() {
    let fake = Fake::start(|conn| {
        for _ in 0..100 {
            conn.send("layer_change_nav");
            thread::sleep(Duration::from_millis(10));
        }
    });
    let link = TcpLink::connect(fake.addr, fast());
    assert_eq!(next(&link), Event::TooOld { version: None });
}

#[test]
fn a_line_split_across_writes_is_read_whole() {
    let fake = kanata(|conn| {
        conn.send_raw("{\"LayerChange\":{\"new\":\"na");
        // Longer than the poll interval, so the read times out in the middle of the line.
        thread::sleep(Duration::from_millis(60));
        conn.send_raw("v\"}}\n");
    });
    let link = connect(&fake);
    assert_eq!(next(&link), layer("nav"));
}

#[test]
fn two_messages_in_one_write_are_both_read() {
    let fake = kanata(|conn| {
        let both = format!(
            "{}{}",
            fixture("layer_change_nav"),
            fixture("layer_change_base")
        );
        conn.send_raw(&both);
    });
    let link = connect(&fake);
    assert_eq!(next(&link), layer("nav"));
    assert_eq!(next(&link), layer("base"));
}

#[test]
fn a_line_over_the_limit_drops_the_connection() {
    let fake = Fake::start(|conn| {
        conn.handshake();
        if conn.index == 0 {
            conn.send_raw(&"x".repeat(MAX_LINE + 10));
            thread::sleep(Duration::from_millis(100));
        } else {
            conn.hold();
        }
    });
    let link = connect(&fake);
    assert_eq!(next(&link), Event::Disconnected);
    assert_eq!(next(&link), connected());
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
        C::RequestCurrentLayerInfo {}.to_line(),
        fixture("client_request_current_layer_info")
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
