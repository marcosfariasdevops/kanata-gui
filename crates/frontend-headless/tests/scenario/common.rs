//! What the scenarios share: a frontend on a fake world, and the waits on its UI thread.

use std::sync::Arc;
use std::time::Duration;

use kanata_gui_core::kanata::locate::Located;
use kanata_gui_headless::Headless;
use kanata_gui_session::fake::World;
use kanata_gui_session::{Event, KanataState};

/// A guard against a hang, never the rule under test: far longer than a loaded machine needs.
pub const WAIT: Duration = Duration::from_secs(60);

/// A frontend with no toolkit on a fake world.
pub struct Frontend {
    pub ui: Headless,
}

impl Frontend {
    pub fn start(world: &World) -> Self {
        Self {
            ui: Headless::start(world.parts()),
        }
    }

    /// A frontend whose search for kanata finds `found`, as the packages and the user's directories would have it.
    pub fn start_finding(world: &World, found: Located) -> Self {
        let mut parts = world.parts();
        parts.kanata = Arc::new(move |_chosen| found.clone());
        Self {
            ui: Headless::start(parts),
        }
    }

    /// A frontend that keeps its window's size, as a desktop one does.
    pub fn start_with_window(world: &World) -> Self {
        let mut parts = world.parts();
        parts.dirs = parts.dirs.with_window("kanata-gui-headless");
        Self {
            ui: Headless::start(parts),
        }
    }

    /// The first event after the last one found that `wanted` takes; fails the step after [`WAIT`].
    pub fn until<T>(&mut self, what: &str, wanted: impl Fn(&Event) -> Option<T>) -> T {
        self.ui
            .until(WAIT, wanted)
            .unwrap_or_else(|| panic!("no {what} within {WAIT:?}; seen: {:#?}", self.ui.seen()))
    }

    /// Waits for a state of kanata that `wanted` accepts.
    pub fn state(&mut self, what: &str, wanted: impl Fn(&KanataState) -> bool) -> KanataState {
        self.until(what, |event| match event {
            Event::Kanata(state) if wanted(state) => Some(state.clone()),
            _ => None,
        })
    }
}
