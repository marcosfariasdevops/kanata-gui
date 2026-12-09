//! KDE: `org.kde.keyboard` and kxkbrc (ADR 0013). The bus gives the active index and the short names of the layouts; the
//! variant, the model and the options are read from the `[Layout]` group of `~/.config/kxkbrc` as plain text, and matched
//! to the bus by position. `kde.xml`, beside this file, is `busctl --xml-interface introspect org.kde.keyboard /Layouts` of
//! Plasma 6.8; the members of the proxy are checked against it by hand.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use kanata_gui_core::service::dbus::BusAddress;
use kanata_gui_core::xkb::Names;
use zbus::{Connection, proxy};

use super::follow::{self, Backend, Changes, Followed};
use super::{Found, LayoutSource, Source};

/// The bus name that serves the layouts.
const NAME: &str = "org.kde.keyboard";

/// One entry of `getLayoutsList`: the short name, the name the user set and the translated description.
type Layout = (String, String, String);

#[proxy(
    interface = "org.kde.KeyboardLayouts",
    default_service = "org.kde.keyboard",
    default_path = "/Layouts"
)]
pub trait KeyboardLayouts {
    #[zbus(name = "getLayout")]
    fn get_layout(&self) -> zbus::Result<u32>;
    #[zbus(name = "getLayoutsList")]
    fn get_layouts_list(&self) -> zbus::Result<Vec<Layout>>;

    #[zbus(signal, name = "layoutChanged")]
    fn layout_changed(&self, index: u32) -> zbus::Result<()>;
    #[zbus(signal, name = "layoutListChanged")]
    fn layout_list_changed(&self) -> zbus::Result<()>;
}

struct Kde {
    /// kxkbrc, in the host's config directory.
    kxkbrc: PathBuf,
}

impl Backend for Kde {
    const SOURCE: Source = Source::Kde;

    async fn changes(&self, conn: &Connection) -> zbus::Result<Vec<Changes>> {
        let layouts = KeyboardLayoutsProxy::new(conn).await?;
        Ok(vec![
            follow::change(layouts.receive_layout_changed().await?),
            follow::change(layouts.receive_layout_list_changed().await?),
            follow::owner_changes(conn, NAME).await?,
        ])
    }

    async fn read(&self, conn: &Connection) -> zbus::Result<Option<Names>> {
        // asking a name nobody owns would start the service, which is not this app's to do
        if !follow::has_owner(conn, NAME).await? {
            return Ok(None);
        }
        let layouts = KeyboardLayoutsProxy::new(conn).await?;
        let list = layouts.get_layouts_list().await?;
        let index = layouts.get_layout().await?;
        let file = fs::read_to_string(&self.kxkbrc).ok();
        Ok(names(&list, index, file.as_deref()))
    }
}

/// The active layout of KDE: the one at `index` of the bus's list, with the variant, model and options of kxkbrc when
/// its `LayoutList` is the bus's list.
pub(super) fn names(list: &[Layout], index: u32, kxkbrc: Option<&str>) -> Option<Names> {
    let (short, ..) = list.get(usize::try_from(index).ok()?)?;
    let mut names = Names::new(short, "");
    let group = kxkbrc.map_or_default(layout_group);
    let value = |key: &str| {
        group
            .iter()
            .find(|(k, _)| *k == key)
            .map_or("", |(_, v)| *v)
    };
    let same_layouts = value("LayoutList")
        .split(',')
        .eq(list.iter().map(|l| l.0.as_str()));
    if value("Use") == "true" && same_layouts {
        value("VariantList")
            .split(',')
            .nth(usize::try_from(index).ok()?)
            .unwrap_or_default()
            .clone_into(&mut names.variant);
        value("Model").clone_into(&mut names.model);
        value("Options").clone_into(&mut names.options);
    }
    Some(names)
}

/// The `key=value` lines of the `[Layout]` group.
fn layout_group(text: &str) -> Vec<(&str, &str)> {
    let mut in_group = false;
    let mut out = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_group = line == "[Layout]";
        } else if in_group && let Some((key, value)) = line.split_once('=') {
            out.push((key.trim(), value.trim()));
        }
    }
    out
}

/// The KDE source: follows `org.kde.keyboard` on a bus.
pub struct KdeSource(Followed);

impl KdeSource {
    /// Follows the session bus, reading the variant from `kxkbrc`.
    #[must_use]
    pub fn new(kxkbrc: PathBuf) -> Self {
        Self::on(BusAddress::Session, kxkbrc, follow::TIMEOUT)
    }

    /// Follows the bus at `address`, giving a read `timeout`.
    #[must_use]
    pub fn on(address: BusAddress, kxkbrc: PathBuf, timeout: Duration) -> Self {
        Self(Followed::start(Kde { kxkbrc }, address, timeout))
    }

    /// Waits for the first read, at most `wait`.
    pub fn settle(&self, wait: Duration) {
        self.0.settle(wait);
    }
}

impl LayoutSource for KdeSource {
    fn active(&self) -> Option<Found> {
        self.0.active()
    }
}
