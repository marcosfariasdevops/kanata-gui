//! The reader of the catalog: gettext-rs 0.9 with `gettext-system`, which binds glibc's own libintl (ADR 0011). The only
//! place that names it: message in, string out, and one call at start-up.

use std::path::Path;
use std::sync::Once;

use gettextrs::{
    LocaleCategory, bind_textdomain_codeset, bindtextdomain, npgettext, pgettext, setlocale,
    textdomain,
};

use super::{DOMAIN, Entry};

/// Picks the language from the environment (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`, in gettext's order) and reads
/// the catalog under `dir`, which holds `<lang>/LC_MESSAGES/kanata-gui.mo`; the frontend says where it is. Only the
/// messages' locale is set, so numbers and character classes stay as they are. Runs once, at start-up, before the first
/// message is shown: the locale is the process's and does not change while it runs. glibc ignores `LANGUAGE` while the
/// locale is `C` or `POSIX`.
pub fn init(dir: &Path) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: the Once keeps it to one call, made at start-up before the app starts a thread that reads the locale
        // (the frontend calls it first in main)
        if unsafe { setlocale(LocaleCategory::LcMessages, "") }.is_none() {
            eprintln!("the locale of the environment is not installed: messages stay in English");
        }
        // why: a failure leaves every message in the English it is written in, which is a working app
        if let Err(error) = bindtextdomain(DOMAIN, dir)
            .and_then(|_| bind_textdomain_codeset(DOMAIN, "UTF-8"))
            .and_then(|_| textdomain(DOMAIN))
        {
            eprintln!("the catalog is not read: {error}");
        }
    });
}

/// The entry's text as the catalog gives it: its own English where the catalog lacks it.
pub(super) fn lookup(entry: &Entry) -> String {
    match entry.plural {
        Some((plural, count)) => npgettext(entry.context, entry.id, plural, count),
        None => pgettext(entry.context, entry.id),
    }
}
