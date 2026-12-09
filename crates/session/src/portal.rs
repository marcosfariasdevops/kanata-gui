//! What the portals the app calls have in common ([ADR 0020](../../../docs/adr/0020-tray-and-desktop-seams.md)): the
//! `Request` handshake, and why a call ended with no answer to use.
//!
//! A call that can open a dialog returns the path of a `Request` object, which later emits `Response` once. The path is
//! known before the call (`/org/freedesktop/portal/desktop/request/<our unique name>/<handle_token>`), so the signal is
//! subscribed first and none is missed. The stream is made with the portal's name as its sender, so the bus hands over
//! only what the owner of that name emits; a process of the user's own that emits a `Response` on that path is not heard.

use std::future::poll_fn;
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, Ordering};

use zbus::export::futures_core::Stream;
use zbus::{Connection, Message, OwnedObjectPath};

use crate::instance::builder;
use kanata_gui_core::service::dbus::BusAddress;

/// The portals' well-known name.
pub(crate) const PORTAL: &str = "org.freedesktop.portal.Desktop";
/// Where the portals' interfaces are served.
pub(crate) const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const REQUEST_INTERFACE: &str = "org.freedesktop.portal.Request";

/// Why a request ended with no answer to use.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// Nothing on the bus serves the portal.
    NoPortal,
    /// The user or the desktop said no.
    Refused,
    /// No answer came in time.
    TimedOut,
    /// Anything else, in the system's words.
    Other(String),
}

pub(crate) fn other(e: impl std::fmt::Display) -> Failure {
    Failure::Other(e.to_string())
}

/// The next number for a `handle_token`.
fn token() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    format!("kanata_gui_{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// What a failed call of the bus is: a bus that has no portal answers `ServiceUnknown`, or cannot start it.
pub(crate) fn classify(e: &zbus::Error) -> Failure {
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

/// A connection to the bus at `address`.
pub(crate) async fn connect(address: &BusAddress) -> Result<Connection, Failure> {
    builder(address).build().await.map_err(|e| classify(&e))
}

/// Makes a call that answers on a `Request` object, and waits for the one `Response` it emits. `call` is given the
/// `handle_token` to put in the options, and returns the path of the request; the answer is the signal's message, whose
/// body is the response code and the results.
pub(crate) async fn handshake<F, Fut>(connection: &Connection, call: F) -> Result<Message, Failure>
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = zbus::Result<OwnedObjectPath>>,
{
    let unique = connection
        .unique_name()
        .map(ToString::to_string)
        .ok_or_else(|| Failure::Other("the bus gave no name".to_owned()))?;
    let token = token();
    let path = format!(
        "{PORTAL_PATH}/request/{}/{token}",
        unique.trim_start_matches(':').replace('.', "_")
    );
    let request = zbus::Proxy::new(connection, PORTAL, path.as_str(), REQUEST_INTERFACE)
        .await
        .map_err(|e| classify(&e))?;
    // why: before the call, so the one signal is not missed
    let mut responses = Box::pin(
        request
            .receive_signal("Response")
            .await
            .map_err(|e| classify(&e))?,
    );
    call(token).await.map_err(|e| classify(&e))?;
    poll_fn(|cx| Pin::new(&mut responses).poll_next(cx))
        .await
        .ok_or_else(|| Failure::Other("the bus went away".to_owned()))
}

/// What the response code of a request says: 0 is success, 1 the user cancelled and 2 the desktop ended it.
pub(crate) fn code(code: u32) -> Result<(), Failure> {
    match code {
        0 => Ok(()),
        1 | 2 => Err(Failure::Refused),
        code => Err(Failure::Other(format!("the portal answered {code}"))),
    }
}
