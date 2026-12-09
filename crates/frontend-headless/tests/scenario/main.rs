//! The scenarios: the headless frontend driving the session from start-up to quit on the fakes. Every feature adds its
//! scenario here before a frontend shows it ([docs/testing.md](../../../../docs/testing.md)).

mod access;
mod changes;
mod checks;
mod common;
mod diagnostics;
mod installation;
mod instance;
mod kanata;
mod keyboard;
mod settings;
mod window;
