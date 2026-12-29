//! The tray against a private bus: a fake `StatusNotifierWatcher` registers the item, and the tests read and click what the
//! item and its menu serve ([ADR 0020](../../../../docs/adr/0020-tray-and-desktop-seams.md)). Needs `dbus-daemon`, which the
//! CI image has.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use kanata_gui_core::instance::InstanceId;
use kanata_gui_core::service::dbus::BusAddress;
use kanata_gui_core::text::Message;
use kanata_gui_core::tray::{Entry, Icon, State};
use zbus::{Connection, OwnedVariant, Variant, block_on, connection, interface};

use super::dbus::BACKGROUND;
use super::{DbusTray, Tray, TrayEvent};
use crate::fake::PrivateBus;

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const SLOW: Duration = Duration::from_secs(10);

fn state() -> State {
    State {
        icon: Icon::On,
        attention: false,
        title: Message::AppTitle,
        description: Message::UnitRunning,
        entries: vec![
            Entry::Toggle {
                checked: true,
                enabled: true,
            },
            Entry::Separator,
            Entry::Preset {
                instance: InstanceId::Default,
                name: "work".to_owned(),
                checked: true,
                enabled: true,
            },
            Entry::Preset {
                instance: InstanceId::Default,
                name: "home".to_owned(),
                checked: false,
                enabled: false,
            },
            Entry::Separator,
            Entry::Open,
            Entry::Quit,
        ],
    }
}

/// The fake watcher: records what registers and says whether a host is there.
struct FakeWatcher {
    registered: Arc<Mutex<Vec<String>>>,
    host: Arc<AtomicBool>,
}

#[expect(clippy::unused_self, reason = "an interface's property takes `&self`")]
#[interface(name = "org.kde.StatusNotifierWatcher")]
impl FakeWatcher {
    fn register_status_notifier_item(&self, service: String) {
        self.registered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(service);
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        self.host.load(Ordering::SeqCst)
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }
}

/// A desktop with a watcher on the private bus.
struct Desktop {
    registered: Arc<Mutex<Vec<String>>>,
    host: Arc<AtomicBool>,
    _connection: Connection,
}

impl Desktop {
    fn start(bus: &PrivateBus, host: bool) -> Self {
        let registered = Arc::new(Mutex::new(Vec::new()));
        let host = Arc::new(AtomicBool::new(host));
        let watcher = FakeWatcher {
            registered: registered.clone(),
            host: host.clone(),
        };
        let connection = block_on(async {
            let connection = connection::Builder::address(bus.address.as_str())
                .serve_at("/StatusNotifierWatcher", watcher)
                .build()
                .await
                .expect("a connection to the private bus");
            connection
                .request_name(WATCHER)
                .await
                .expect("the watcher's name is free");
            connection
        });
        Self {
            registered,
            host,
            _connection: connection,
        }
    }

    fn registered(&self) -> Vec<String> {
        self.registered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

fn until(what: &str, mut wanted: impl FnMut() -> bool) {
    let end = Instant::now() + SLOW;
    while !wanted() {
        assert!(Instant::now() < end, "no {what} within {SLOW:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn tray(bus: &PrivateBus) -> (DbusTray, Receiver<TrayEvent>) {
    let (sender, events) = channel();
    let tray = DbusTray::start(&bus.bus(), sender).expect("the bus answers");
    (tray, events)
}

/// A client on the bus, which calls what the item serves.
struct Client(Connection);

impl Client {
    fn new(bus: &PrivateBus) -> Self {
        Self(block_on(async {
            connection::Builder::address(bus.address.as_str())
                .build()
                .await
                .expect("a connection to the private bus")
        }))
    }

    fn call<B, T>(&self, to: &str, path: &str, interface: &str, member: &str, body: &B) -> T
    where
        B: zbus::export::serde::Serialize + zbus::DynamicType,
        T: for<'d> zbus::wire::DynamicDeserialize<'d>,
    {
        let reply = block_on(
            self.0
                .call_method(Some(to), path, Some(interface), member, body),
        )
        .unwrap_or_else(|e| panic!("{interface}.{member}: {e}"));
        reply
            .body()
            .deserialize::<T>()
            .unwrap_or_else(|e| panic!("{interface}.{member}'s reply: {e}"))
    }

    fn property(&self, to: &str, path: &str, interface: &str, name: &str) -> OwnedVariant {
        self.call(
            to,
            path,
            "org.freedesktop.DBus.Properties",
            "Get",
            &(interface, name),
        )
    }
}

/// What `GetLayout` answers: the revision, then the root's id, properties and children.
type Layout = (u32, (i32, HashMap<String, OwnedVariant>, Vec<OwnedVariant>));

#[test]
fn the_background_name_is_owned_once_a_tray_owns_it() {
    let bus = PrivateBus::start();
    assert!(!super::background_owned(&bus.bus()));
    let _desktop = Desktop::start(&bus, true);
    let (tray, _events) = tray(&bus);
    until("an available tray", || tray.available());
    assert!(super::background_owned(&bus.bus()));
    // a bus that is not there owns nothing
    assert!(!super::background_owned(&BusAddress::Address(
        "unix:path=/nonexistent".to_owned()
    )));
}

const ITEM: &str = "/StatusNotifierItem";
const MENU: &str = "/MenuBar";

#[test]
fn the_item_registers_with_the_watcher_and_serves_what_is_shown() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(&bus, true);
    let (tray, _events) = tray(&bus);
    until("an available tray", || tray.available());
    // nothing is registered before something is shown
    assert_eq!(desktop.registered(), Vec::<String>::new());

    tray.show(&state());
    until("the registration", || !desktop.registered().is_empty());
    let name = desktop.registered().remove(0);
    let client = Client::new(&bus);
    let item = "org.kde.StatusNotifierItem";

    let string = |property: &str| {
        String::try_from(client.property(&name, ITEM, item, property)).expect("a string")
    };
    assert_eq!(string("IconName"), "input-keyboard");
    assert_eq!(string("Status"), "Active");
    assert_eq!(string("Id"), "kanata-gui");
    assert_eq!(string("Title"), "Kanata");
    let tooltip = client.property(&name, ITEM, item, "ToolTip").to_string();
    assert!(
        tooltip.contains("\"input-keyboard\"")
            && tooltip.contains("\"Kanata\"")
            && tooltip.contains("\"Running\""),
        "{tooltip}"
    );

    // a state that fails asks for attention and changes the icon
    let mut failed = state();
    failed.icon = Icon::Failed;
    failed.attention = true;
    tray.show(&failed);
    assert_eq!(string("IconName"), "dialog-error");
    assert_eq!(string("Status"), "NeedsAttention");

    // hidden: the item is passive
    tray.hide();
    assert_eq!(string("Status"), "Passive");
}

#[test]
fn the_menu_serves_the_lines_and_a_click_is_an_event() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(&bus, true);
    let (tray, events) = tray(&bus);
    tray.show(&state());
    until("the registration", || !desktop.registered().is_empty());
    let name = desktop.registered().remove(0);
    let client = Client::new(&bus);
    let menu = "com.canonical.dbusmenu";

    let (revision, (root, _, children)): Layout = client.call(
        &name,
        MENU,
        menu,
        "GetLayout",
        &(0_i32, -1_i32, Vec::<String>::new()),
    );
    assert_eq!((root, children.len()), (0, 7));
    assert!(revision >= 1);

    let props: Vec<(i32, HashMap<String, OwnedVariant>)> = client.call(
        &name,
        MENU,
        menu,
        "GetGroupProperties",
        &(vec![1_i32, 2, 3, 4], Vec::<String>::new()),
    );
    let text = |id: usize, key: &str| {
        String::try_from(props[id].1[key].clone()).unwrap_or_else(|e| panic!("{key}: {e}"))
    };
    assert_eq!(text(0, "label"), "Run kanata");
    assert_eq!(text(0, "toggle-type"), "checkmark");
    assert_eq!(text(1, "type"), "separator");
    assert_eq!(text(2, "label"), "work");
    assert_eq!(text(2, "toggle-type"), "radio");
    assert_eq!(
        i32::try_from(props[2].1["toggle-state"].clone()).unwrap_or(-1),
        1
    );
    assert!(!bool::try_from(props[3].1["enabled"].clone()).unwrap_or(true));

    let click = |id: i32| {
        let _: () = client.call(
            &name,
            MENU,
            menu,
            "Event",
            &(id, "clicked", Variant::from(0_i32), 0_u32),
        );
    };
    let expected = [
        (1, Some(TrayEvent::Toggle)),
        // a separator, and a line that is off, do nothing
        (2, None),
        (4, None),
        (
            3,
            Some(TrayEvent::Preset(InstanceId::Default, "work".to_owned())),
        ),
        (6, Some(TrayEvent::Open)),
        (7, Some(TrayEvent::Quit)),
    ];
    for (id, event) in expected {
        click(id);
        if let Some(event) = event {
            assert_eq!(events.recv_timeout(SLOW), Ok(event), "the line {id}");
        }
    }
    assert!(
        events.try_recv().is_err(),
        "a line that does nothing sent an event"
    );

    // a click on the item itself shows the window
    let _: () = client.call(
        &name,
        ITEM,
        "org.kde.StatusNotifierItem",
        "Activate",
        &(0_i32, 0_i32),
    );
    assert_eq!(events.recv_timeout(SLOW), Ok(TrayEvent::Activate));
}

#[test]
fn without_a_host_the_tray_is_not_available_until_one_registers() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(&bus, false);
    let (tray, _events) = tray(&bus);
    tray.show(&state());
    std::thread::sleep(Duration::from_millis(800));
    assert!(!tray.available());
    assert_eq!(desktop.registered(), Vec::<String>::new());

    desktop.host.store(true, Ordering::SeqCst);
    until("an available tray", || tray.available());
    until("the registration", || !desktop.registered().is_empty());
}

#[test]
fn a_desktop_with_no_watcher_has_no_tray_until_one_appears() {
    let bus = PrivateBus::start();
    let (tray, _events) = tray(&bus);
    tray.show(&state());
    std::thread::sleep(Duration::from_millis(800));
    assert!(!tray.available());

    let desktop = Desktop::start(&bus, true);
    until("an available tray", || tray.available());
    until("the registration", || !desktop.registered().is_empty());
}

#[test]
fn a_watcher_that_restarts_gets_the_item_again() {
    let bus = PrivateBus::start();
    let first = Desktop::start(&bus, true);
    let (tray, _events) = tray(&bus);
    tray.show(&state());
    until("the first registration", || !first.registered().is_empty());

    drop(first);
    let second = Desktop::start(&bus, true);
    until("the registration with the new watcher", || {
        !second.registered().is_empty()
    });
    assert!(tray.available());
}

#[test]
fn a_signal_from_a_process_that_is_not_the_watcher_is_ignored() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(&bus, false);
    let (tray, _events) = tray(&bus);
    tray.show(&state());
    let stranger = Client::new(&bus);
    block_on(stranger.0.emit_signal(
        None::<&str>,
        "/StatusNotifierWatcher",
        "org.kde.StatusNotifierWatcher",
        "StatusNotifierHostRegistered",
        &(),
    ))
    .expect("the signal is sent");
    std::thread::sleep(Duration::from_millis(800));
    assert!(!tray.available());
    assert_eq!(desktop.registered(), Vec::<String>::new());
}

#[test]
fn only_the_owner_of_the_background_name_shows_the_tray() {
    let bus = PrivateBus::start();
    let desktop = Desktop::start(&bus, true);
    let (first, _first_events) = tray(&bus);
    until("the first tray to be available", || first.available());
    let (second, _second_events) = tray(&bus);
    first.show(&state());
    second.show(&state());
    until("the first registration", || {
        !desktop.registered().is_empty()
    });
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(desktop.registered().len(), 1);
    assert!(!second.available());

    // the owner quits: the bus hands the name to the one in the queue, which then registers
    drop(first);
    until("the second registration", || {
        desktop.registered().len() == 2
    });
    until("the second tray to be available", || second.available());
    let owner = block_on(async {
        let client = Client::new(&bus);
        client
            .0
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "GetNameOwner",
                &BACKGROUND,
            )
            .await
            .expect("the name has an owner")
            .body()
            .deserialize::<String>()
            .expect("a name")
    });
    assert_eq!(owner, desktop.registered()[1]);
}
