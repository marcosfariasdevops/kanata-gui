//! Starting the app at login, and what a start and a close of the window do ([ADR 0020](../../../docs/adr/0020-tray-and-desktop-seams.md),
//! [ADR 0009](../../../docs/adr/0009-frontend-identity.md), #26).
//!
//! Natively the app owns the XDG autostart file `$XDG_CONFIG_HOME/autostart/<app id>.desktop`: it is written to turn the
//! setting on and removed to turn it off, and a file the user edited (`Hidden=true`) reads as off. The file's `Exec` is
//! the frontend's own command with `--autostart` ([`Launch`]). In a Flatpak the Background portal does the same, which is
//! the session's, since this crate has no bus. What the start and the close do is decided here, from the flags of the run and
//! whether a tray host exists ([`start_window`], [`on_close`]), so they are tested with no desktop.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::about;
use crate::fsutil;

/// The flag of a run the desktop started at login: it exits with code 0 when the background name is owned, and starts with
/// the tray only (ADR 0009, ADR 0020).
pub const AUTOSTART_FLAG: &str = "--autostart";

/// The flag of a manual launch that starts with the tray only, as an autostarted run does.
pub const MINIMIZED_FLAG: &str = "--minimized";

/// What an autostarted run is: the frontend's own command and the one flag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    /// The frontend's executable: its absolute path where it is known, else its binary's name, which the desktop finds on
    /// `PATH` (`kanata-gui-kde`).
    pub program: String,
}

impl Launch {
    /// The command line, as arguments: the program and [`AUTOSTART_FLAG`].
    #[must_use]
    pub fn argv(&self) -> Vec<String> {
        vec![self.program.clone(), AUTOSTART_FLAG.to_owned()]
    }

    /// The `Exec` value of a desktop file for it, quoted as the Desktop Entry Specification says.
    #[must_use]
    pub fn exec(&self) -> String {
        self.argv()
            .iter()
            .map(|arg| exec_arg(arg))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// One argument of an `Exec` line: `%` doubled (field codes), an argument with a reserved character in double quotes with
/// `"`, a backtick, `$` and a backslash escaped, and the value's own escaping of the backslash on top.
fn exec_arg(arg: &str) -> String {
    const RESERVED: &str = " \t\n\"'\\><~|&;$*?#()`";
    let arg = arg.replace('%', "%%");
    let quoted = if !arg.is_empty() && !arg.chars().any(|c| RESERVED.contains(c)) {
        arg
    } else {
        let mut quoted = String::from("\"");
        for c in arg.chars() {
            if matches!(c, '"' | '`' | '$' | '\\') {
                quoted.push('\\');
            }
            quoted.push(c);
        }
        quoted.push('"');
        quoted
    };
    quoted.replace('\\', "\\\\").replace('\n', "\\n")
}

/// The autostart file of the app whose id is `app_id`, under the autostart directory `dir` (`$XDG_CONFIG_HOME/autostart`).
#[must_use]
pub fn file_path(dir: &Path, app_id: &str) -> PathBuf {
    dir.join(format!("{app_id}.desktop"))
}

/// The text of the autostart file for `launch`.
#[must_use]
pub fn desktop_entry(launch: &Launch) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName={}\nExec={}\nTerminal=false\nStartupNotify=false\nX-KDE-autostart-after=panel\nX-GNOME-Autostart-enabled=true\n",
        about::NAME,
        launch.exec()
    )
}

/// Whether the text of an autostart file turns the app on: it has an `Exec` and is neither `Hidden=true` (what a desktop
/// writes to switch an entry off) nor `X-GNOME-Autostart-enabled=false`.
#[must_use]
pub fn is_enabled(text: &str) -> bool {
    let mut in_entry = false;
    let mut exec = false;
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            in_entry = name == "Desktop Entry";
        } else if in_entry && let Some((key, value)) = line.split_once('=') {
            let (key, value) = (key.trim(), value.trim());
            match key {
                "Exec" if !value.is_empty() => exec = true,
                "Hidden" if value == "true" => return false,
                "X-GNOME-Autostart-enabled" if value == "false" => return false,
                _ => {}
            }
        }
    }
    exec
}

/// Whether the file at `path` turns the app on; a missing or unreadable file is off.
#[must_use]
pub fn read(path: &Path) -> bool {
    fs::read_to_string(path).is_ok_and(|text| is_enabled(&text))
}

/// Writes the autostart file for `launch` at `path`, replacing one that is there.
///
/// # Errors
/// The directory or the file cannot be written.
pub fn enable(path: &Path, launch: &Launch) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fsutil::write_atomic(path, desktop_entry(launch).as_bytes())
}

/// Removes the autostart file at `path`; one that is not there is already off.
///
/// # Errors
/// The file cannot be removed.
pub fn disable(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// How this run was started, from its arguments.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Start {
    /// `--autostart`: the desktop started it at login.
    pub autostart: bool,
    /// `--minimized`: the user asked for the tray only.
    pub minimized: bool,
}

impl Start {
    /// The flags among `args` (the program's own name left out); any other argument is not ours and is ignored.
    #[must_use]
    pub fn from_args<I, S>(args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut start = Self::default();
        for arg in args {
            match arg.as_ref() {
                AUTOSTART_FLAG => start.autostart = true,
                MINIMIZED_FLAG => start.minimized = true,
                _ => {}
            }
        }
        start
    }

    /// Whether the run asks for the tray only.
    #[must_use]
    pub const fn tray_only(self) -> bool {
        self.autostart || self.minimized
    }
}

/// What the window does at the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartWindow {
    /// It shows.
    Show,
    /// It stays hidden: the tray is the app until the user opens the window.
    Hidden,
}

/// The window at the start: hidden when the run asks for the tray only and a tray host exists, shown otherwise (a run with
/// no host to show an icon would leave the user no way in).
#[must_use]
pub const fn start_window(start: Start, tray_host: bool) -> StartWindow {
    if start.tray_only() && tray_host {
        StartWindow::Hidden
    } else {
        StartWindow::Show
    }
}

/// What closing the window does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Close {
    /// The window hides and the app stays in the tray.
    Hide,
    /// The app quits, as Quit does.
    Quit,
}

/// Closing the window keeps the app in the tray only when a tray host exists to show it.
#[must_use]
pub const fn on_close(tray_host: bool) -> Close {
    if tray_host { Close::Hide } else { Close::Quit }
}

#[cfg(test)]
mod tests;
