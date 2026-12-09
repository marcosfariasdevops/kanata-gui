//! A line from kanata's TCP server, as the link reads it: any input is sorted or ignored, never a panic.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|line: &str| {
    let _ = kanata_gui_core::kanata::tcp::protocol::parse(line);
});
