//! Turns a text preset into an app preset (#47, [ADR 0030](../../../docs/adr/0030-convert-text-presets-with-kanata-parser.md)).
//!
//! The only crate that links upstream's `kanata-parser`, from the submodule. The text is read by kanata's own code in two
//! passes: its reader lists the top-level forms (`forms`), then its parser compiles the whole config and what it compiled is
//! mapped to the model (`actions`). Nothing the model lacks is approximated or kept as text: the whole conversion is refused,
//! with every construct that blocks it ([`Refusal`]). No `kanata-parser` type crosses this interface: it takes text and gives a
//! [`Preset`] or the refusal.

mod actions;
mod forms;
mod hands;
mod reason;

use kanata_gui_core::devices;
use kanata_gui_core::kbd;
use kanata_gui_core::layout::{Layout, LayoutId};
use kanata_gui_core::preset::{Preset, SequenceInputMode};
use kanata_parser::cfg::{Cfg, new_from_str};

pub use reason::{Reason, Refusal};

/// The stack of the thread that reads a text: the parser builds a layout of every key of every layer, and a thread of the
/// session has less than that to spare.
const STACK_BYTES: usize = 16 << 20;

/// The app preset that has the meaning of `text`, a kanata config, on the physical layout `layout`.
///
/// The preset is the model's alone: the names of aliases, the comments and the layout of the text are not in it. Its generated
/// config does what the text does ([`kbd::generate`]).
///
/// # Errors
/// [`Refusal`]: the text is not one kanata accepts, or something in it has no place in the model.
pub fn convert(text: &str, layout: LayoutId) -> Result<Preset, Refusal> {
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name("convert".to_owned())
            .stack_size(STACK_BYTES)
            .spawn_scoped(scope, || run(text, layout));
        match worker {
            // a text the parser stops on is no reason to stop the session with it
            Ok(handle) => handle.join().unwrap_or_else(|_| {
                Err(Refusal::one(Reason::Invalid(
                    "the parser stopped on the text".to_owned(),
                )))
            }),
            Err(e) => Err(Refusal::one(Reason::Invalid(e.to_string()))),
        }
    })
}

fn run(text: &str, layout_id: LayoutId) -> Result<Preset, Refusal> {
    let scan = forms::scan(text).map_err(|message| Refusal::one(Reason::Invalid(message)))?;
    let mut reasons = scan.reasons;
    if scan.includes {
        // no file is known here, so kanata could only say the include fails
        return Err(Refusal::new(reasons));
    }
    let cfg = match new_from_str(text, std::iter::empty().collect()) {
        Ok(cfg) => cfg,
        Err(report) => {
            forms::push(&mut reasons, Reason::Invalid(message_of(&report)));
            return Err(Refusal::new(reasons));
        }
    };
    let mut preset = Preset::new(layout_id);
    preset.defcfg = scan.defcfg;
    settings(&cfg, &mut preset, &mut reasons);
    actions::read(
        &cfg,
        &Layout::builtin(layout_id),
        (&scan.hands.variants, &scan.hands.named),
        &mut preset,
        &mut reasons,
    );
    if preset.needs_hands() {
        check_hands(&scan.hands, &preset, &mut reasons);
    }
    if let Err(e) = kbd::generate(&preset) {
        forms::push(&mut reasons, Reason::Invalid(e.to_string()));
    }
    if reasons.is_empty() {
        Ok(preset)
    } else {
        Err(Refusal::new(reasons))
    }
}

/// The opposite-hand tap-holds go by the `defhands` the generator writes from the layout, so the text's own must say the
/// same.
fn check_hands(hands: &hands::Hands, preset: &Preset, reasons: &mut Vec<Reason>) {
    let own = kbd::generate(preset)
        .ok()
        .and_then(|text| kanata_parser::cfg::sexpr::parse(&text, "preset").ok())
        .and_then(|tops| hands::split(&tops));
    if own != hands.split {
        forms::push(
            reasons,
            Reason::Form("a defhands other than the keyboard layout's".to_owned()),
        );
    }
}

/// kanata's message of a report: the help text of its diagnostic, without the line that points to its guide.
fn message_of(report: &miette::Report) -> String {
    let help = report
        .help()
        .map_or_else(|| report.to_string(), |help| help.to_string());
    help.split("\n\nFor more info")
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned()
}

/// The `defcfg` options read from the compiled config: `process-unmapped-keys` and the keyboards to leave alone (the others
/// come from the text, `forms`).
/// (`delegate-to-first-layer` is the generator's own; `actions` reads it for the transparent keys.)
fn settings(cfg: &Cfg, preset: &mut Preset, reasons: &mut Vec<Reason>) {
    let options = &cfg.options;
    preset.sequence_timeout = options.sequence_timeout;
    preset.chords_min_idle = options.chords_v2_min_idle;
    preset.sequence_input_mode = match options.sequence_input_mode {
        kanata_parser::custom_action::SequenceInputMode::HiddenSuppressed => {
            SequenceInputMode::HiddenSuppressed
        }
        kanata_parser::custom_action::SequenceInputMode::HiddenDelayType => {
            SequenceInputMode::HiddenDelayType
        }
        kanata_parser::custom_action::SequenceInputMode::VisibleBackspaced => {
            SequenceInputMode::VisibleBackspaced
        }
    };
    if options.process_unmapped_keys_exceptions.is_some() {
        forms::push(reasons, Reason::Option("process-unmapped-keys".to_owned()));
    } else {
        preset.process_unmapped_keys = options.process_unmapped_keys;
    }
    for name in options.linux_opts.linux_dev_names_exclude.iter().flatten() {
        if devices::writable(name) {
            preset.set_device_excluded(name, true);
        } else {
            forms::push(
                reasons,
                Reason::Option("linux-dev-names-exclude".to_owned()),
            );
            break;
        }
    }
}
