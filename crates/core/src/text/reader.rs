//! The reader of the catalog: gettext-rs 0.9 with `gettext-system`, which binds glibc's own libintl (ADR 0011). The only
//! place that names it: message in, string out, and one call at start-up.

use std::path::{Path, PathBuf};

use gettextrs::{
    LocaleCategory, bind_textdomain_codeset, bindtextdomain, npgettext, pgettext, setlocale,
    textdomain,
};

use super::{DOMAIN, Entry};

/// The directory of the catalogs when the environment names none: `<lang>/LC_MESSAGES/kanata-gui.mo` lies under it.
const INSTALLED: &str = "/usr/share/kanata-gui/locale";

/// The variable that points at another directory of catalogs, as a dev run of the app does.
pub const LOCALEDIR: &str = "KANATA_GUI_LOCALEDIR";

/// Picks the language from the environment (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`, in gettext's order) and reads
/// the catalog under `dir`, or under `$KANATA_GUI_LOCALEDIR` or the installed data directory when there is none. Called
/// once at start-up, before the first message is shown: the locale is the process's and does not change while it runs.
pub fn init(dir: Option<&Path>) {
    let dir = dir.map_or_else(
        || std::env::var_os(LOCALEDIR).map_or_else(|| PathBuf::from(INSTALLED), PathBuf::from),
        Path::to_path_buf,
    );
    // SAFETY: called once at start-up, before the app starts a thread that reads the locale (the frontend calls it first in main)
    unsafe { setlocale(LocaleCategory::LcAll, "") };
    // why: a failure leaves every message in the English it is written in, which is a working app
    if let Err(error) = bindtextdomain(DOMAIN, dir)
        .and_then(|_| bind_textdomain_codeset(DOMAIN, "UTF-8"))
        .and_then(|_| textdomain(DOMAIN))
    {
        eprintln!("the catalog is not read: {error}");
    }
}

/// The entry's text as the catalog gives it: its own English where the catalog lacks it.
pub(super) fn lookup(entry: &Entry) -> String {
    match entry.plural {
        Some((plural, count)) => npgettext(entry.context, entry.id, plural, count),
        None => pgettext(entry.context, entry.id),
    }
}
