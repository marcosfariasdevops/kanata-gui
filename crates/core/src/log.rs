//! The app's log (#62): lines on stderr, which the journal keeps when the desktop starts the app. One filter for the
//! process, set once at start-up by the session; core never reads the environment, so the caller hands the level over.

use std::io::Write as _;
use std::sync::atomic::{AtomicU8, Ordering};

/// How much a line matters; a line is written when its level is at most the filter's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error,
    Warn,
    Info,
    Debug,
}

impl Level {
    /// The level a name says (`error`, `warn`, `info`, `debug`, in any case); `None` for any other name.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "error" => Some(Self::Error),
            "warn" => Some(Self::Warn),
            "info" => Some(Self::Info),
            "debug" => Some(Self::Debug),
            _ => None,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN",
            Self::Info => "INFO",
            Self::Debug => "DEBUG",
        }
    }
}

static FILTER: AtomicU8 = AtomicU8::new(Level::Info as u8);

/// Sets the filter for the rest of the process.
pub fn init(level: Level) {
    FILTER.store(level as u8, Ordering::Relaxed);
}

/// Whether a line of `level` is written.
#[must_use]
pub fn enabled(level: Level) -> bool {
    level as u8 <= FILTER.load(Ordering::Relaxed)
}

/// The line as written: the level and the message, on one line.
#[must_use]
pub fn line(level: Level, message: &str) -> String {
    format!("{} {}", level.label(), message.replace('\n', " "))
}

/// Writes a line to stderr when `level` passes the filter.
pub fn write(level: Level, message: &str) {
    if enabled(level) {
        // why: a log that cannot be written is not worth failing for
        writeln!(std::io::stderr().lock(), "{}", line(level, message)).ok();
    }
}

pub fn error(message: &str) {
    write(Level::Error, message);
}

pub fn warn(message: &str) {
    write(Level::Warn, message);
}

pub fn info(message: &str) {
    write(Level::Info, message);
}

pub fn debug(message: &str) {
    write(Level::Debug, message);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_is_read_by_name_in_any_case() {
        assert_eq!(Level::named(" Debug "), Some(Level::Debug));
        assert_eq!(Level::named("WARN"), Some(Level::Warn));
        assert_eq!(Level::named("loud"), None);
    }

    #[test]
    fn the_filter_keeps_the_lines_at_or_above_its_level() {
        // why: the filter is the process's, so the cases run in one test
        init(Level::Warn);
        assert!(enabled(Level::Error) && enabled(Level::Warn));
        assert!(!enabled(Level::Info) && !enabled(Level::Debug));
        init(Level::Debug);
        assert!(enabled(Level::Debug));
        init(Level::Info);
    }

    #[test]
    fn a_line_is_one_line() {
        assert_eq!(line(Level::Info, "a\nb"), "INFO a b");
    }
}
