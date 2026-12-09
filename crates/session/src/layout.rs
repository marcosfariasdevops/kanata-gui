//! The active keyboard layout: the seam of ADR 0013 and what the session publishes from it.
//!
//! A [`LayoutSource`] says which XKB layout the desktop has active and which source said so; the session asks it on
//! every poll and, when the answer changes, tells the frontend with an [`crate::Event::Layout`] carrying the labels
//! core computes (`kanata_gui_core::xkb`). The implementations over D-Bus (KDE, GNOME's input sources, locale1) are
//! zbus code of their own; the seam is synchronous, so a poll never waits on the bus.

use kanata_gui_core::text::Message;
use kanata_gui_core::xkb::{Labels, Names};

pub(crate) mod follow;
mod gnome;
mod kde;
mod locale1;

#[cfg(test)]
mod tests;

pub use follow::TIMEOUT;
pub use gnome::GnomeSource;
pub use kde::KdeSource;
pub use locale1::SystemDefaultSource;

/// Where the active layout was read from, or that it was not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// KDE: `org.kde.keyboard` and kxkbrc.
    Kde,
    /// GNOME: the input sources, through the Settings portal.
    Gnome,
    /// `org.freedesktop.locale1`: the system's default keymap, not the session's active layout.
    SystemDefault,
    /// No source answered, or its layout did not compile: core's fallback is used.
    Fallback,
}

impl Source {
    /// What to tell the user about where the labels come from, when it is not the desktop's own layout.
    #[must_use]
    pub fn note(self) -> Option<Message> {
        match self {
            Self::Kde | Self::Gnome => None,
            Self::SystemDefault => Some(Message::LayoutSystemDefault),
            Self::Fallback => Some(Message::LayoutFallback),
        }
    }
}

impl Source {
    /// Where the labels come from, for the diagnostic report.
    #[must_use]
    pub const fn report(self) -> Message {
        match self {
            Self::Kde => Message::DiagSourceKde,
            Self::Gnome => Message::DiagSourceGnome,
            Self::SystemDefault => Message::DiagSourceSystem,
            Self::Fallback => Message::DiagSourceFallback,
        }
    }
}

/// A layout a source reported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Never [`Source::Fallback`].
    pub source: Source,
    pub names: Names,
}

/// Reads the active layout. Cheap and non-blocking: an implementation keeps what its bus last said.
pub trait LayoutSource: Send + Sync {
    /// The active layout, or `None` when this source has none to give.
    fn active(&self) -> Option<Found>;
}

impl<T: LayoutSource + ?Sized> LayoutSource for std::sync::Arc<T> {
    fn active(&self) -> Option<Found> {
        (**self).active()
    }
}

/// Sources in order of preference: the first that has an answer wins.
pub struct Chain(pub Vec<Box<dyn LayoutSource>>);

impl LayoutSource for Chain {
    fn active(&self) -> Option<Found> {
        self.0.iter().find_map(|source| source.active())
    }
}

/// The layout the session published: who said so, its names and what each key types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub source: Source,
    pub names: Names,
    pub labels: Labels,
}

impl Layout {
    /// The labels of what `found` says, or of core's fallback when nothing was found or the layout does not compile.
    ///
    /// # Panics
    /// When the fallback layout does not compile: the image lacks xkeyboard-config.
    #[must_use]
    // why: xkeyboard-config is a dependency of every package of the app, and without the fallback there are no labels to show
    #[expect(
        clippy::expect_used,
        reason = "the fallback layout ships with xkeyboard-config"
    )]
    pub fn resolve(found: Option<&Found>) -> Self {
        if let Some(found) = found
            && let Ok(labels) = Labels::compute(&found.names)
        {
            return Self {
                source: found.source,
                names: found.names.clone(),
                labels,
            };
        }
        let names = Names::fallback();
        Self {
            source: Source::Fallback,
            labels: Labels::compute(&names).expect("xkeyboard-config has the fallback layout"),
            names,
        }
    }
}
