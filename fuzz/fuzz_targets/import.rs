//! The bytes of a file the user imports as a preset, JSON or .kbd: any input is a preset or an error, never a panic.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let _ = kanata_gui_core::transfer::parse(bytes);
    let _ = kanata_gui_core::transfer::parse_kbd(bytes.to_vec());
});
