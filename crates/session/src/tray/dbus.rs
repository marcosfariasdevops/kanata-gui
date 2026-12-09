//! The status icon over D-Bus: `org.kde.StatusNotifierItem` and `com.canonical.dbusmenu`, served by our own zbus 6 code
//! ([ADR 0020](../../../../docs/adr/0020-tray-and-desktop-seams.md)).
//!
//! One connection serves both objects. A helper thread holds it with the signal streams and does what only the owner of
//! [`BACKGROUND`] may ([ADR 0009](../../../../docs/adr/0009-frontend-identity.md)): it requests the name in the queue, waits
//! until it is its own, then follows `org.kde.StatusNotifierWatcher` (its owner and its host) and registers the item
//! under the connection's unique name whenever the watcher has a host and the item is shown. Streams of signals drop what
//! is not from the owner of the name they were made for ([`follow`]); a call on our own objects is any process of the
//! user's, which the record accepts.
//!
//! `show` and `hide` only change what the objects serve and send the signals that say so; no call of the seam waits on
//! the watcher.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kanata_gui_core::log;
use kanata_gui_core::service::dbus::BusAddress;
use kanata_gui_core::text;
use kanata_gui_core::tray::{Entry, Label, State};
use zbus::fdo::{self, RequestNameFlags, RequestNameReply};
use zbus::proxy::CacheProperties;
use zbus::{
    Connection, OwnedObjectPath, OwnedVariant, Str, Variant, block_on, connection, interface, proxy,
};

use super::{Tray, TrayEvent};
use crate::layout::follow;

/// The name whose owner shows the tray and the notifications; it serves no object.
pub const BACKGROUND: &str = "dev.marcosfarias.KanataGui.Background";

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const ITEM_INTERFACE: &str = "org.kde.StatusNotifierItem";
const MENU_INTERFACE: &str = "com.canonical.dbusmenu";

/// How often the helper looks at the watcher and at what is shown when no signal woke it.
const LOOK: Duration = Duration::from_millis(250);

#[proxy(
    interface = "org.kde.StatusNotifierWatcher",
    default_service = "org.kde.StatusNotifierWatcher",
    default_path = "/StatusNotifierWatcher"
)]
trait Watcher {
    fn register_status_notifier_item(&self, service: &str) -> zbus::Result<()>;

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> zbus::Result<bool>;

    #[zbus(signal)]
    fn status_notifier_host_registered(&self) -> zbus::Result<()>;
}

/// What a menu line does when chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    Toggle,
    Preset(String),
    Open,
    Quit,
}

/// How a menu line is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    None,
    Check(bool),
    Radio(bool),
}

/// One line of the menu, with its words in the user's language.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    /// None for a separator.
    label: Option<String>,
    target: Option<Target>,
    mark: Mark,
    enabled: bool,
}

/// What the item serves while it is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shown {
    icon: &'static str,
    attention: bool,
    title: String,
    description: String,
    lines: Vec<Line>,
}

fn say(message: &kanata_gui_core::text::Message) -> String {
    text::show(message).text
}

impl Shown {
    fn render(state: &State) -> Self {
        let lines = state
            .entries
            .iter()
            .map(|entry| {
                let label = entry.label().map(|label| match label {
                    Label::Words(message) => say(&message),
                    Label::Name(name) => name.to_owned(),
                });
                let (target, mark, enabled) = match entry {
                    Entry::Toggle { checked, enabled } => {
                        (Some(Target::Toggle), Mark::Check(*checked), *enabled)
                    }
                    Entry::Separator => (None, Mark::None, true),
                    Entry::Preset {
                        name,
                        checked,
                        enabled,
                    } => (
                        Some(Target::Preset(name.clone())),
                        Mark::Radio(*checked),
                        *enabled,
                    ),
                    Entry::Open => (Some(Target::Open), Mark::None, true),
                    Entry::Quit => (Some(Target::Quit), Mark::None, true),
                };
                Line {
                    label,
                    target,
                    mark,
                    enabled,
                }
            })
            .collect();
        Self {
            icon: state.icon.name(),
            attention: state.attention,
            title: say(&state.title),
            description: say(&state.description),
            lines,
        }
    }
}

#[derive(Default)]
struct Inner {
    /// What the item shows; none before the first `show` and after `hide`.
    shown: Option<Shown>,
    /// The menu's revision, which grows with every change of the lines.
    revision: u32,
}

struct Shared {
    inner: Mutex<Inner>,
    events: Sender<TrayEvent>,
    /// This app owns the background name, there is a watcher and it has a host.
    available: AtomicBool,
    /// The seam was dropped: the helper ends and lets the connection go.
    stop: AtomicBool,
}

impl Shared {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, event: TrayEvent) {
        // why: the receiver is gone once the session is, and then nobody is left to hear the click
        self.events.send(event).ok();
    }

    fn status(&self) -> &'static str {
        match &self.inner().shown {
            None => "Passive",
            Some(shown) if shown.attention => "NeedsAttention",
            Some(_) => "Active",
        }
    }

    /// The line with the menu id `id`: the ids are the lines' places, from 1.
    fn line(&self, id: i32) -> Option<Line> {
        let at = usize::try_from(id).ok()?.checked_sub(1)?;
        self.inner().shown.as_ref()?.lines.get(at).cloned()
    }
}

/// The tooltip's icon name, its pixmaps, its title and its description.
type ToolTip = (String, Vec<(i32, i32, Vec<u8>)>, String, String);

/// The item the desktop shows.
struct Item(Arc<Shared>);

// why: the interface macro writes each method as a call on the object, which the desktop's methods and properties
// have to take as `&self` and, for the arguments they ignore, as names the specification gives
#[expect(
    clippy::unused_self,
    clippy::used_underscore_binding,
    reason = "the bodies of an interface's methods need no state, and the macro uses the names of the arguments"
)]
#[interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> String {
        "ApplicationStatus".to_owned()
    }

    #[zbus(property)]
    fn id(&self) -> String {
        "kanata-gui".to_owned()
    }

    #[zbus(property)]
    fn title(&self) -> String {
        self.0
            .inner()
            .shown
            .as_ref()
            .map_or_default(|shown| shown.title.clone())
    }

    #[zbus(property)]
    fn status(&self) -> String {
        self.0.status().to_owned()
    }

    #[zbus(property)]
    fn window_id(&self) -> u32 {
        0
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> String {
        String::new()
    }

    #[zbus(property)]
    fn icon_name(&self) -> String {
        self.icon()
    }

    #[zbus(property)]
    fn overlay_icon_name(&self) -> String {
        String::new()
    }

    #[zbus(property)]
    fn attention_icon_name(&self) -> String {
        self.icon()
    }

    #[zbus(property)]
    fn attention_movie_name(&self) -> String {
        String::new()
    }

    #[zbus(property)]
    fn tool_tip(&self) -> ToolTip {
        let (title, description) = self.0.inner().shown.as_ref().map_or_else(
            || (String::new(), String::new()),
            |shown| (shown.title.clone(), shown.description.clone()),
        );
        (self.icon(), Vec::new(), title, description)
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(MENU_PATH).unwrap_or_default()
    }

    fn activate(&self, _x: i32, _y: i32) {
        self.0.send(TrayEvent::Activate);
    }

    // why: the menu is the desktop's own, which it shows from the Menu property; the item has nothing else to do
    fn context_menu(&self, _x: i32, _y: i32) {}

    // why: a middle click has no meaning here, and a scroll none either
    fn secondary_activate(&self, _x: i32, _y: i32) {}

    fn scroll(&self, _delta: i32, _orientation: &str) {}
}

impl Item {
    fn icon(&self) -> String {
        self.0
            .inner()
            .shown
            .as_ref()
            .map_or_default(|shown| shown.icon.to_owned())
    }
}

/// A string as a variant.
fn string(value: &str) -> OwnedVariant {
    OwnedVariant::from(Str::from(value.to_owned()))
}

/// The properties of the menu line `line`.
fn properties(line: &Line) -> HashMap<String, OwnedVariant> {
    let mut properties = HashMap::new();
    let Some(label) = &line.label else {
        properties.insert("type".to_owned(), string("separator"));
        return properties;
    };
    properties.insert("label".to_owned(), string(label));
    properties.insert("enabled".to_owned(), OwnedVariant::from(line.enabled));
    properties.insert("visible".to_owned(), OwnedVariant::from(true));
    let (kind, state) = match line.mark {
        Mark::None => return properties,
        Mark::Check(on) => ("checkmark", on),
        Mark::Radio(on) => ("radio", on),
    };
    properties.insert("toggle-type".to_owned(), string(kind));
    properties.insert(
        "toggle-state".to_owned(),
        OwnedVariant::from(i32::from(state)),
    );
    properties
}

/// A child of the root: its id, its properties and no children.
fn node(id: i32, line: &Line) -> Option<OwnedVariant> {
    OwnedVariant::try_from(Variant::from((
        id,
        properties(line),
        Vec::<OwnedVariant>::new(),
    )))
    .ok()
}

/// The menu: the root, which has the lines as its children.
struct Menu(Arc<Shared>);

type Layout = (i32, HashMap<String, OwnedVariant>, Vec<OwnedVariant>);

#[expect(
    clippy::unused_self,
    clippy::used_underscore_binding,
    reason = "the bodies of an interface's methods need no state, and the macro uses the names of the arguments"
)]
#[interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> String {
        "ltr".to_owned()
    }

    #[zbus(property)]
    fn status(&self) -> String {
        "normal".to_owned()
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: Vec<String>,
    ) -> (u32, Layout) {
        drop(property_names);
        let inner = self.0.inner();
        let lines: &[Line] = inner.shown.as_ref().map_or_default(|s| s.lines.as_slice());
        let layout = if parent_id == 0 {
            let children = if recursion_depth == 0 {
                Vec::new()
            } else {
                (1_i32..)
                    .zip(lines)
                    .filter_map(|(id, line)| node(id, line))
                    .collect()
            };
            let mut root = HashMap::new();
            root.insert("children-display".to_owned(), string("submenu"));
            (0, root, children)
        } else {
            let own = usize::try_from(parent_id)
                .ok()
                .and_then(|id| lines.get(id.wrapping_sub(1)))
                .map_or_default(properties);
            (parent_id, own, Vec::new())
        };
        (inner.revision, layout)
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        property_names: Vec<String>,
    ) -> Vec<(i32, HashMap<String, OwnedVariant>)> {
        drop(property_names);
        ids.into_iter()
            .filter_map(|id| Some((id, properties(&self.0.line(id)?))))
            .collect()
    }

    fn get_property(&self, id: i32, name: &str) -> fdo::Result<OwnedVariant> {
        self.0
            .line(id)
            .and_then(|line| properties(&line).remove(name))
            .ok_or_else(|| fdo::Error::InvalidArgs(format!("no property {name} on item {id}")))
    }

    fn event(&self, id: i32, event_id: &str, data: OwnedVariant, timestamp: u32) {
        drop((data, timestamp));
        if event_id != "clicked" {
            return;
        }
        // a line that is off, or that has nothing to do (a separator), is not acted on
        let Some(line) = self.0.line(id).filter(|line| line.enabled) else {
            return;
        };
        let event = match line.target {
            Some(Target::Toggle) => TrayEvent::Toggle,
            Some(Target::Preset(name)) => TrayEvent::Preset(name),
            Some(Target::Open) => TrayEvent::Open,
            Some(Target::Quit) => TrayEvent::Quit,
            None => return,
        };
        self.0.send(event);
    }

    fn event_group(&self, events: Vec<(i32, String, OwnedVariant, u32)>) -> Vec<i32> {
        let mut unknown = Vec::new();
        for (id, event_id, data, timestamp) in events {
            if self.0.line(id).is_none() {
                unknown.push(id);
            }
            self.event(id, &event_id, data, timestamp);
        }
        unknown
    }

    // why: the lines are always current: nothing is built when a menu is about to show
    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    fn about_to_show_group(&self, ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        drop(ids);
        (Vec::new(), Vec::new())
    }
}

/// The tray over the session bus of a desktop, or a private one in a test.
pub struct DbusTray {
    shared: Arc<Shared>,
    connection: Connection,
}

impl DbusTray {
    /// Connects to the bus at `address`, serves the item and the menu, and starts the helper that owns the background
    /// name and registers the item. `None` when the bus cannot be reached; a desktop with no watcher gives a tray that is
    /// not [available](Tray::available) until one appears.
    #[must_use]
    pub fn start(address: &BusAddress, events: Sender<TrayEvent>) -> Option<Self> {
        let shared = Arc::new(Shared {
            inner: Mutex::new(Inner::default()),
            events,
            available: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        });
        let connection = block_on(connect(address, &shared))
            .map_err(|e| log::warn(&format!("no tray: the bus: {e}")))
            .ok()?;
        let (helper, held) = (connection.clone(), shared.clone());
        std::thread::spawn(move || {
            block_on(async {
                if let Err(e) = follow_desktop(&helper, &held).await {
                    log::warn(&format!("the tray stopped following the desktop: {e}"));
                }
            });
            held.available.store(false, Ordering::Relaxed);
        });
        Some(Self { shared, connection })
    }

    /// Sends `signal` of `interface` at `path`; a signal that cannot be sent is logged, since the next change sends
    /// another.
    fn signal<B>(&self, path: &str, interface: &str, signal: &str, body: &B)
    where
        B: zbus::export::serde::Serialize + zbus::DynamicType,
    {
        let sent =
            block_on(
                self.connection
                    .emit_signal(None::<&str>, path, interface, signal, body),
            );
        if let Err(e) = sent {
            log::warn(&format!("the tray could not send {signal}: {e}"));
        }
    }

    fn announce(&self, revision: Option<u32>) {
        let status = self.shared.status();
        self.signal(ITEM_PATH, ITEM_INTERFACE, "NewTitle", &());
        self.signal(ITEM_PATH, ITEM_INTERFACE, "NewIcon", &());
        self.signal(ITEM_PATH, ITEM_INTERFACE, "NewAttentionIcon", &());
        self.signal(ITEM_PATH, ITEM_INTERFACE, "NewToolTip", &());
        self.signal(ITEM_PATH, ITEM_INTERFACE, "NewStatus", &status);
        if let Some(revision) = revision {
            self.signal(
                MENU_PATH,
                MENU_INTERFACE,
                "LayoutUpdated",
                &(revision, 0_i32),
            );
        }
    }
}

impl Tray for DbusTray {
    fn available(&self) -> bool {
        self.shared.available.load(Ordering::Relaxed)
    }

    fn show(&self, state: &State) {
        let shown = Shown::render(state);
        let revision = {
            let mut inner = self.shared.inner();
            let lines_changed = inner
                .shown
                .as_ref()
                .is_none_or(|before| before.lines != shown.lines);
            inner.shown = Some(shown);
            if lines_changed {
                inner.revision = inner.revision.wrapping_add(1);
            }
            lines_changed.then_some(inner.revision)
        };
        self.announce(revision);
    }

    fn hide(&self) {
        self.shared.inner().shown = None;
        self.signal(ITEM_PATH, ITEM_INTERFACE, "NewStatus", &"Passive");
    }
}

impl Drop for DbusTray {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

async fn connect(address: &BusAddress, shared: &Arc<Shared>) -> zbus::Result<Connection> {
    let builder = match address {
        BusAddress::Session => connection::Builder::session(),
        BusAddress::System => connection::Builder::system(),
        BusAddress::Address(a) => connection::Builder::address(a.as_str()),
    };
    builder
        .serve_at(ITEM_PATH, Item(shared.clone()))
        .serve_at(MENU_PATH, Menu(shared.clone()))
        .build()
        .await
}

/// Waits until the background name is this connection's, then keeps the item registered with the watcher while it has
/// a host and the item is shown. Ends when the seam is dropped or the bus goes away.
async fn follow_desktop(connection: &Connection, shared: &Shared) -> zbus::Result<()> {
    let bus = fdo::DBusProxy::new(connection).await?;
    // why: made before the request, so the answer of a queued request is not missed
    let mut acquired = follow::change(bus.receive_name_acquired().await?);
    // why: no flag: the request queues, never replaces an owner and lets nobody replace it (ADR 0009)
    let reply = connection
        .request_name_with_flags(BACKGROUND, RequestNameFlags::empty())
        .await?;
    if !matches!(
        reply,
        RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner
    ) {
        // queued: the bus hands the name over when the owner quits; any NameAcquired of ours is read as that, and the
        // stream is rechecked against the owner of the name
        loop {
            if shared.stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            let heard =
                follow::within(LOOK, follow::any(std::slice::from_mut(&mut acquired))).await;
            // the stream ended: the bus went away
            if heard == Some(None) {
                return Ok(());
            }
            if heard.is_some() && owns(&bus, connection).await {
                break;
            }
        }
    }
    let watcher = WatcherProxy::builder(connection)
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let mut changes = [
        follow::owner_changes(connection, WATCHER).await?,
        follow::change(watcher.receive_status_notifier_host_registered().await?),
    ];
    let me = connection.unique_name().map(ToString::to_string);
    let mut registered = false;
    while !shared.stop.load(Ordering::Relaxed) {
        let present = follow::has_owner(connection, WATCHER)
            .await
            .unwrap_or(false)
            && watcher
                .is_status_notifier_host_registered()
                .await
                .unwrap_or(false);
        shared.available.store(present, Ordering::Relaxed);
        let shown = shared.inner().shown.is_some();
        if !present {
            registered = false;
        } else if !registered
            && shown
            && let Some(me) = &me
        {
            match watcher.register_status_notifier_item(me).await {
                Ok(()) => registered = true,
                Err(e) => log::warn(&format!("the tray could not register its item: {e}")),
            }
        }
        // a stream that ended is a bus that went away
        if follow::within(LOOK, follow::any(&mut changes)).await == Some(None) {
            return Ok(());
        }
    }
    Ok(())
}

/// Whether this connection owns the background name now.
async fn owns(bus: &fdo::DBusProxy<'_>, connection: &Connection) -> bool {
    let Ok(name) = zbus::names::BusName::try_from(BACKGROUND) else {
        return false;
    };
    let (Ok(owner), Some(me)) = (bus.get_name_owner(name).await, connection.unique_name()) else {
        return false;
    };
    owner.as_str() == me.as_str()
}

#[cfg(test)]
mod render_tests {
    use kanata_gui_core::text::Message;
    use kanata_gui_core::tray::{Entry, Icon, State};

    use super::{Mark, Shown, Target};

    #[test]
    fn the_state_is_rendered_with_its_words_marks_and_targets() {
        let state = State {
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
                    name: "home".to_owned(),
                    checked: false,
                    enabled: false,
                },
                Entry::Open,
                Entry::Quit,
            ],
        };
        let shown = Shown::render(&state);
        assert_eq!(shown.icon, "input-keyboard");
        assert!(!shown.attention);
        assert_eq!(shown.title, "Kanata");
        assert_eq!(shown.description, "Running");
        let lines: Vec<_> = shown
            .lines
            .iter()
            .map(|line| {
                (
                    line.label.as_deref(),
                    line.target.clone(),
                    line.mark,
                    line.enabled,
                )
            })
            .collect();
        assert_eq!(
            lines,
            vec![
                (
                    Some("Run kanata"),
                    Some(Target::Toggle),
                    Mark::Check(true),
                    true
                ),
                (None, None, Mark::None, true),
                (
                    Some("home"),
                    Some(Target::Preset("home".to_owned())),
                    Mark::Radio(false),
                    false
                ),
                (Some("Open"), Some(Target::Open), Mark::None, true),
                (Some("Quit"), Some(Target::Quit), Mark::None, true),
            ]
        );
    }
}
