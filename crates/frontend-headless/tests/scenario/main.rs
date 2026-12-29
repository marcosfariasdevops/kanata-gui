//! The scenarios: the headless frontend driving the session from start-up to quit on the fakes. Every feature adds its
//! scenario here before a frontend shows it ([docs/testing.md](../../../../docs/testing.md)).

// why: the helpers below fail the test the way a #[test] does (clippy holds unwrap, expect and panic to that)
#![cfg(test)]

mod access;
mod autostart;
mod changes;
mod checks;
mod chords;
mod common;
mod convert;
mod diagnostics;
mod geometry;
mod installation;
mod instance;
mod kanata;
mod keyboard;
mod keyboards;
mod notify;
mod preset_settings;
mod presets;
mod record;
mod sequences;
mod settings;
mod shortcuts;
mod text_presets;
mod tray;
mod undo;
mod window;
