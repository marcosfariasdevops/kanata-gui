//! The system's default keymap: `org.freedesktop.locale1` on the system bus (ADR 0013). `locale1.xml`, beside this
//! file, is `busctl --system --xml-interface introspect org.freedesktop.locale1 /org/freedesktop/locale1` of systemd 262;
//! the proxy is checked against it by hand. It is the default of the machine, not the active layout of the session, and
//! is not asked for in a Flatpak, which has no permission for the system bus name.

use std::time::Duration;

use kanata_gui_core::service::dbus::BusAddress;
use kanata_gui_core::xkb::Names;
use zbus::proxy::CacheProperties;
use zbus::{Connection, fdo, proxy};

use super::follow::{self, Backend, Changes, Followed};
use super::{Found, LayoutSource, Source};

const NAME: &str = "org.freedesktop.locale1";
const PATH: &str = "/org/freedesktop/locale1";

#[proxy(
    interface = "org.freedesktop.locale1",
    default_service = "org.freedesktop.locale1",
    default_path = "/org/freedesktop/locale1"
)]
pub trait Locale1 {
    #[zbus(property, name = "X11Layout")]
    fn x11_layout(&self) -> zbus::Result<String>;
    #[zbus(property, name = "X11Variant")]
    fn x11_variant(&self) -> zbus::Result<String>;
    #[zbus(property, name = "X11Model")]
    fn x11_model(&self) -> zbus::Result<String>;
    #[zbus(property, name = "X11Options")]
    fn x11_options(&self) -> zbus::Result<String>;
}

struct Locale1;

impl Backend for Locale1 {
    const SOURCE: Source = Source::SystemDefault;

    async fn changes(&self, conn: &Connection) -> zbus::Result<Vec<Changes>> {
        let properties = fdo::PropertiesProxy::builder(conn)
            .destination(NAME)
            .path(PATH)
            .build()
            .await?;
        Ok(vec![
            follow::change(properties.receive_properties_changed().await?),
            follow::owner_changes(conn, NAME).await?,
        ])
    }

    async fn read(&self, conn: &Connection) -> zbus::Result<Option<Names>> {
        let proxy = Locale1Proxy::builder(conn)
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        Ok(names(
            &proxy.x11_layout().await?,
            &proxy.x11_variant().await?,
            &proxy.x11_model().await?,
            &proxy.x11_options().await?,
        ))
    }
}

/// The first layout of the lists locale1 holds (comma-separated, one entry per layout), with its variant and the model
/// and options; `None` when no layout is set.
pub(super) fn names(layout: &str, variant: &str, model: &str, options: &str) -> Option<Names> {
    let layout = layout.split(',').next().filter(|l| !l.is_empty())?;
    let variant = variant.split(',').next().unwrap_or_default();
    let mut names = Names::new(layout, variant);
    model.clone_into(&mut names.model);
    options.clone_into(&mut names.options);
    Some(names)
}

/// The system default source: follows locale1 on the system bus.
pub struct SystemDefaultSource(Followed);

impl SystemDefaultSource {
    /// Follows the system bus.
    #[must_use]
    pub fn new() -> Self {
        Self::on(BusAddress::System, follow::TIMEOUT)
    }

    /// Follows the bus at `address`, giving a read `timeout`.
    #[must_use]
    pub fn on(address: BusAddress, timeout: Duration) -> Self {
        Self(Followed::start(Locale1, address, timeout))
    }

    /// Waits for the first read, at most `wait`.
    pub fn settle(&self, wait: Duration) {
        self.0.settle(wait);
    }
}

impl Default for SystemDefaultSource {
    fn default() -> Self {
        Self::new()
    }
}

impl LayoutSource for SystemDefaultSource {
    fn active(&self) -> Option<Found> {
        self.0.active()
    }
}
