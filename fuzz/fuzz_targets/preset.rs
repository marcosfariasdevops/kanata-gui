//! The bytes of an app preset file, as the store loads them: any input is a preset or an error, never a panic.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let _ = kanata_gui_core::store::parse_app("fuzz", bytes);
});
