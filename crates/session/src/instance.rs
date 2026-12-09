//! One instance per session ([ADR 0009](../../../docs/adr/0009-frontend-identity.md), [ADR 0013](../../../docs/adr/0013-desktop-integrations.md)).
//!
//! The first launch owns the frontend's app id as a name on the session bus and serves `org.freedesktop.Application` at
//! the path the id makes. A second launch finds the name taken, calls `Activate` on it with its activation token and
//! exits; the first instance turns the call into [`crate::Order::Raise`], so the window comes up on Wayland too. The
//! toolkit application is non-unique: no toolkit creates this name. Without a session bus, or when the owner does not
//! answer, the app runs anyway ([`Claim::Alone`]).

use std::collections::HashMap;
use std::env;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use kanata_gui_core::service::dbus::BusAddress;
use zbus::fdo::RequestNameFlags;
use zbus::{Connection, block_on, connection, interface, proxy};
use zbus::{OwnedVariant, Variant};

/// How long a second launch waits for the first to answer `Activate`.
const TIMEOUT: Duration = Duration::from_secs(2);

/// The keys of `platform_data` that hold an activation token, in the order they are tried: the Wayland one, then the X11
/// startup id.
const TOKEN_KEYS: [&str; 2] = ["activation-token", "desktop-startup-id"];

/// What a launch found.
pub enum Claim {
    /// This launch is the first: it owns the name. Hand the [`Instance`] to [`crate::Session::serve`].
    First(Instance),
    /// Another instance owns the name and was told to raise its window: this launch exits.
    Second,
    /// The app runs with no guard against a second instance; the reason says why, in English, for a log.
    Alone(String),
}

/// A call of `Activate`: the activation token of the launch that made it, if it had one.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Activation {
    pub(crate) token: Option<String>,
}

/// The name and the object of the first instance on its bus, and the activations that come in.
pub struct Instance {
    // why: dropping the connection gives the name up
    _connection: Connection,
    activations: Receiver<Activation>,
}

impl Instance {
    /// The next activation, waiting up to `timeout`; `None` when none came.
    pub(crate) fn next(&self, timeout: Duration) -> Option<Activation> {
        self.activations.recv_timeout(timeout).ok()
    }
}

/// The object path of an app id: `dev.marcosfarias.KanataGui.Kde` is `/dev/marcosfarias/KanataGui/Kde`.
fn path(app_id: &str) -> String {
    format!("/{}", app_id.replace('.', "/"))
}

/// The activation token in the platform data of a call, if it carries one.
fn token(mut platform_data: HashMap<String, OwnedVariant>) -> Option<String> {
    TOKEN_KEYS
        .iter()
        .find_map(|key| match &*platform_data.remove(*key)? {
            Variant::Str(s) if !s.is_empty() => Some(s.to_string()),
            _ => None,
        })
}

/// The token this process was started with: `XDG_ACTIVATION_TOKEN`, else `DESKTOP_STARTUP_ID`.
fn env_token() -> Option<String> {
    ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"]
        .iter()
        .find_map(|name| env::var(name).ok().filter(|v| !v.is_empty()))
}

/// The served side of `org.freedesktop.Application`.
struct Served(Sender<Activation>);

impl Served {
    fn activated(&self, platform_data: HashMap<String, OwnedVariant>) {
        // why: the receiver is gone once the session is, and then nothing is left to raise
        self.0
            .send(Activation {
                token: token(platform_data),
            })
            .ok();
    }
}

#[interface(name = "org.freedesktop.Application")]
impl Served {
    fn activate(&self, platform_data: HashMap<String, OwnedVariant>) {
        self.activated(platform_data);
    }

    // why: a launcher may call Open with the files it was given; the app opens none, so it only raises its window
    fn open(&self, uris: Vec<String>, platform_data: HashMap<String, OwnedVariant>) {
        drop(uris);
        self.activated(platform_data);
    }

    // why: the app has no actions of its own; as for Open
    fn activate_action(
        &self,
        name: String,
        parameter: Vec<OwnedVariant>,
        platform_data: HashMap<String, OwnedVariant>,
    ) {
        drop((name, parameter));
        self.activated(platform_data);
    }
}

#[proxy(interface = "org.freedesktop.Application")]
trait Application {
    fn activate(&self, platform_data: HashMap<&str, Variant<'_>>) -> zbus::Result<()>;
}

/// Claims `app_id` on the user's session bus; a second launch hands the first the token this process was started with.
#[must_use]
pub fn claim_session(app_id: &str) -> Claim {
    claim(&BusAddress::Session, app_id, env_token().as_deref())
}

/// Claims `app_id` on the bus at `address`. A second launch sends `token`, the activation token it was started with.
#[must_use]
pub fn claim(address: &BusAddress, app_id: &str, token: Option<&str>) -> Claim {
    block_on(async {
        let (sender, activations) = channel();
        match own(address, app_id, sender).await {
            Ok(connection) => Claim::First(Instance {
                _connection: connection,
                activations,
            }),
            Err(zbus::Error::NameTaken) => match activate(address, app_id, token).await {
                Ok(()) => Claim::Second,
                Err(e) => Claim::Alone(format!(
                    "{app_id} is owned by an instance that did not answer: {e}"
                )),
            },
            Err(e) => Claim::Alone(format!("no single instance: the session bus: {e}")),
        }
    })
}

pub(crate) fn builder(address: &BusAddress) -> connection::Builder<'static> {
    match address {
        BusAddress::Session => connection::Builder::session(),
        BusAddress::System => connection::Builder::system(),
        BusAddress::Address(a) => connection::Builder::address(a.as_str()),
    }
}

async fn own(
    address: &BusAddress,
    app_id: &str,
    sender: Sender<Activation>,
) -> zbus::Result<Connection> {
    let connection = builder(address)
        .serve_at(path(app_id), Served(sender))
        .build()
        .await?;
    // why: the object is served before the name is owned, so a second launch that finds the name finds the object too;
    // the request neither queues nor replaces an owner, so a taken name is NameTaken and never a place in a queue
    connection
        .request_name_with_flags(app_id.to_owned(), RequestNameFlags::DO_NOT_QUEUE)
        .await?;
    Ok(connection)
}

async fn activate(address: &BusAddress, app_id: &str, token: Option<&str>) -> zbus::Result<()> {
    let connection = builder(address).method_timeout(TIMEOUT).build().await?;
    let application = ApplicationProxy::builder(&connection)
        .destination(app_id.to_owned())
        .path(path(app_id))
        .build()
        .await?;
    let mut data = HashMap::new();
    if let Some(token) = token {
        data.insert(TOKEN_KEYS[0], Variant::new(token.to_owned()));
    }
    application.activate(data).await
}

#[cfg(test)]
mod tests;
