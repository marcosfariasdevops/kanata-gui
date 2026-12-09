//! The Background portal: `RequestBackground` with `autostart` and `commandline`, and the `Response` that tells whether the
//! desktop allowed it ([ADR 0020](../../../../docs/adr/0020-tray-and-desktop-seams.md)).
//!
//! The portal's handshake: the call returns the path of a `Request` object, which later emits `Response` once. The path
//! is known before the call (`/org/freedesktop/portal/desktop/request/<our unique name>/<handle_token>`), so the signal is
//! subscribed first and none is missed. The stream is made with the portal's name as its sender, so the bus hands over
//! only what the owner of that name emits; a process of the user's own that emits a `Response` on that path is not heard.

use std::collections::HashMap;
use std::future::poll_fn;
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kanata_gui_core::autostart::Launch;
use kanata_gui_core::log;
use kanata_gui_core::service::dbus::BusAddress;
use kanata_gui_core::text::{self, Message};
use zbus::export::futures_core::Stream;
use zbus::{OwnedObjectPath, OwnedVariant, Variant, block_on, proxy};

use super::{Autostart, AutostartState, Shared, settle};
use crate::instance::builder;
use crate::layout::follow::within;

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const REQUEST_INTERFACE: &str = "org.freedesktop.portal.Request";

#[proxy(
    interface = "org.freedesktop.portal.Background",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait Background {
    fn request_background(
        &self,
        parent_window: &str,
        options: HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<OwnedObjectPath>;
}

/// Why a request ended with no answer to use.
#[derive(Debug, PartialEq, Eq)]
enum Failure {
    /// Nothing on the bus serves the portal.
    NoPortal,
    /// The user or the desktop said no.
    Refused,
    /// No answer came in time.
    TimedOut,
    /// Anything else, in the system's words.
    Other(String),
}

fn other(e: impl std::fmt::Display) -> Failure {
    Failure::Other(e.to_string())
}

/// The next number for a `handle_token`.
fn token() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    format!("kanata_gui_{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// What a failed call of the bus is: a bus that has no portal answers `ServiceUnknown`, or cannot start it.
fn classify(e: &zbus::Error) -> Failure {
    let text = format!("{e} {e:?}");
    if ["ServiceUnknown", "NameHasNoOwner", "Spawn"]
        .iter()
        .any(|name| text.contains(name))
    {
        Failure::NoPortal
    } else {
        other(e)
    }
}

/// Asks the portal to turn the start at login on or off, and waits at most `timeout` in all for its answer, which is whether
/// the app starts at login now.
async fn request(
    address: &BusAddress,
    enabled: bool,
    argv: &[String],
    timeout: Duration,
) -> Result<bool, Failure> {
    within(timeout, ask(address, enabled, argv))
        .await
        .unwrap_or(Err(Failure::TimedOut))
}

/// The steps of [`request`], which has the one limit of time for all of them.
async fn ask(address: &BusAddress, enabled: bool, argv: &[String]) -> Result<bool, Failure> {
    let connection = builder(address).build().await.map_err(|e| classify(&e))?;
    let unique = connection
        .unique_name()
        .map(ToString::to_string)
        .ok_or_else(|| Failure::Other("the bus gave no name".to_owned()))?;
    let token = token();
    let path = format!(
        "/org/freedesktop/portal/desktop/request/{}/{token}",
        unique.trim_start_matches(':').replace('.', "_")
    );
    let request = zbus::Proxy::new(&connection, PORTAL, path.as_str(), REQUEST_INTERFACE)
        .await
        .map_err(|e| classify(&e))?;
    // why: before the call, so the one signal is not missed
    let mut responses = Box::pin(
        request
            .receive_signal("Response")
            .await
            .map_err(|e| classify(&e))?,
    );
    let background = BackgroundProxy::new(&connection)
        .await
        .map_err(|e| classify(&e))?;
    let reason = text::show(&Message::AutostartReason).text;
    let mut options: HashMap<&str, Variant<'_>> = HashMap::new();
    options.insert("handle_token", Variant::new(token.clone()));
    options.insert("reason", Variant::new(reason));
    options.insert("autostart", Variant::new(enabled));
    options.insert("commandline", Variant::new(argv.to_vec()));
    options.insert("dbus-activatable", Variant::new(false));
    background
        .request_background("", options)
        .await
        .map_err(|e| classify(&e))?;
    let answer = poll_fn(|cx| Pin::new(&mut responses).poll_next(cx))
        .await
        .ok_or_else(|| Failure::Other("the bus went away".to_owned()))?;
    let (code, results): (u32, HashMap<String, OwnedVariant>) =
        answer.body().deserialize().map_err(other)?;
    match code {
        0 => Ok(results
            .get("autostart")
            .is_some_and(|v| matches!(&**v, Variant::Bool(true)))),
        1 | 2 => Err(Failure::Refused),
        code => Err(Failure::Other(format!("the portal answered {code}"))),
    }
}

/// What a finished request makes of the seam's state, for a request of `enabled` made while the app started at login as
/// `was` said. An answer that is not what was asked for is a refusal, and the state is what the answer says.
fn outcome(enabled: bool, was: bool, result: Result<bool, Failure>) -> AutostartState {
    let failed = |was, why| AutostartState::Failed { was, why };
    match result {
        Ok(now) if now == enabled && now => AutostartState::Enabled,
        Ok(now) if now == enabled => AutostartState::Disabled,
        Ok(now) => failed(now, Message::AutostartRefused),
        Err(Failure::NoPortal) => AutostartState::Unavailable(Message::AutostartNoPortal),
        Err(Failure::Refused) => failed(was, Message::AutostartRefused),
        Err(Failure::TimedOut) => failed(was, Message::AutostartTimedOut),
        Err(Failure::Other(detail)) => failed(was, Message::AutostartFailed { detail }),
    }
}

/// Autostart through the Background portal. The portal cannot be asked what it holds, so the state is what its last answer
/// said: this run's, else the one a run before kept in `state.toml` (the session writes it), else disabled.
pub struct PortalAutostart {
    address: BusAddress,
    timeout: Duration,
    state: Shared,
    events: Sender<AutostartState>,
}

impl PortalAutostart {
    /// A seam on the bus at `address`: each call waits at most `timeout` for the portal. `remembered` is whether the last
    /// answer of an earlier run said the app starts at login.
    #[must_use]
    pub fn new(
        address: &BusAddress,
        timeout: Duration,
        remembered: bool,
        events: Sender<AutostartState>,
    ) -> Self {
        let state = if remembered {
            AutostartState::Enabled
        } else {
            AutostartState::Disabled
        };
        Self {
            address: address.clone(),
            timeout,
            state: Arc::new(Mutex::new(state)),
            events,
        }
    }
}

impl Autostart for PortalAutostart {
    fn state(&self) -> AutostartState {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn set(&self, enabled: bool, launch: &Launch) {
        let was = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let was = match *state {
                // one dialog at a time
                AutostartState::Pending => return,
                AutostartState::Enabled | AutostartState::Failed { was: true, .. } => true,
                _ => false,
            };
            *state = AutostartState::Pending;
            was
        };
        let (address, timeout, argv) = (self.address.clone(), self.timeout, launch.argv());
        let (state, events) = (self.state.clone(), self.events.clone());
        std::thread::spawn(move || {
            let result = block_on(request(&address, enabled, &argv, timeout));
            if let Err(Failure::Other(detail)) = &result {
                log::warn(&format!("the Background portal: {detail}"));
            }
            settle(&state, &events, outcome(enabled, was, result));
        });
    }
}
