//! GNOME: the input sources, through the Settings portal (ADR 0013): `ReadAll` of `org.gnome.desktop.input-sources` and
//! the portal's `SettingChanged`. `portal.xml`, beside this file, is the Settings interface of the portal as `busctl
//! --xml-interface introspect` printed it (xdg-desktop-portal 1.22); the proxy is checked against it by hand.

use std::collections::HashMap;
use std::time::Duration;

use kanata_gui_core::service::dbus::BusAddress;
use kanata_gui_core::xkb::Names;
use zbus::{Connection, OwnedVariant, Variant, proxy};

use super::follow::{self, Backend, Changes, Followed};
use super::{Found, LayoutSource, Source};

/// The namespace of GNOME's input sources.
const NAMESPACE: &str = "org.gnome.desktop.input-sources";

/// The portal's bus name.
const NAME: &str = "org.freedesktop.portal.Desktop";

#[proxy(
    interface = "org.freedesktop.portal.Settings",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
pub trait Settings {
    fn read_all(
        &self,
        namespaces: &[&str],
    ) -> zbus::Result<HashMap<String, HashMap<String, OwnedVariant>>>;

    #[zbus(signal)]
    fn setting_changed(&self, namespace: &str, key: &str, value: Variant<'_>) -> zbus::Result<()>;
}

struct Gnome;

impl Backend for Gnome {
    const SOURCE: Source = Source::Gnome;

    async fn changes(&self, conn: &Connection) -> zbus::Result<Vec<Changes>> {
        let settings = SettingsProxy::new(conn).await?;
        Ok(vec![
            follow::change(
                settings
                    .receive_setting_changed_with_args(&[(0, NAMESPACE)])
                    .await?,
            ),
            follow::owner_changes(conn, NAME).await?,
        ])
    }

    async fn read(&self, conn: &Connection) -> zbus::Result<Option<Names>> {
        // asking a name nobody owns would start the portal, which is not this app's to do
        if !follow::has_owner(conn, NAME).await? {
            return Ok(None);
        }
        let all = SettingsProxy::new(conn)
            .await?
            .read_all(&[NAMESPACE])
            .await?;
        Ok(all.get(NAMESPACE).and_then(names))
    }
}

/// A list of `(type, id)` pairs: the value of `sources` and of `mru-sources`.
fn pairs(value: &Variant<'_>) -> Option<Vec<(String, String)>> {
    match value {
        Variant::Variant(inner) => pairs(inner),
        Variant::Array(items) => items
            .iter()
            .map(|item| match item {
                Variant::Structure(pair) => match pair.fields() {
                    [Variant::Str(kind), Variant::Str(id)] => {
                        Some((kind.as_str().to_owned(), id.as_str().to_owned()))
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect(),
        _ => None,
    }
}

fn text(value: &Variant<'_>) -> Option<String> {
    match value {
        Variant::Variant(inner) => text(inner),
        Variant::Str(s) => Some(s.as_str().to_owned()),
        _ => None,
    }
}

fn texts(value: &Variant<'_>) -> Option<Vec<String>> {
    match value {
        Variant::Variant(inner) => texts(inner),
        Variant::Array(items) => items.iter().map(text).collect(),
        _ => None,
    }
}

/// The active source of GNOME, from the settings of the namespace: the first of `mru-sources` that is also in
/// `sources`, else the first of `sources`. `None` while there are no sources, and when the active one is not an XKB
/// layout (an `IBus` engine has none to label).
pub(super) fn names(settings: &HashMap<String, OwnedVariant>) -> Option<Names> {
    let sources = pairs(settings.get("sources")?)?;
    let recent = settings
        .get("mru-sources")
        .and_then(|v| pairs(v))
        .unwrap_or_default();
    let (kind, id) = recent
        .iter()
        .find(|entry| sources.contains(entry))
        .or_else(|| sources.first())?;
    if kind != "xkb" {
        return None;
    }
    let (layout, variant) = id.split_once('+').unwrap_or((id, ""));
    let mut names = Names::new(layout, variant);
    if let Some(model) = settings.get("xkb-model").and_then(|v| text(v)) {
        names.model = model;
    }
    if let Some(options) = settings.get("xkb-options").and_then(|v| texts(v)) {
        names.options = options.join(",");
    }
    Some(names)
}

/// The GNOME source: follows the portal's input sources on the session bus.
pub struct GnomeSource(Followed);

impl GnomeSource {
    /// Follows the session bus.
    #[must_use]
    pub fn new() -> Self {
        Self::on(BusAddress::Session, follow::TIMEOUT)
    }

    /// Follows the bus at `address`, giving a read `timeout`.
    #[must_use]
    pub fn on(address: BusAddress, timeout: Duration) -> Self {
        Self(Followed::start(Gnome, address, timeout))
    }

    /// Waits for the first read, at most `wait`.
    pub fn settle(&self, wait: Duration) {
        self.0.settle(wait);
    }
}

impl Default for GnomeSource {
    fn default() -> Self {
        Self::new()
    }
}

impl LayoutSource for GnomeSource {
    fn active(&self) -> Option<Found> {
        self.0.active()
    }
}
