//! The settings of an app preset as its page shows them (#31): `process-unmapped-keys`, the keyboards to leave alone and
//! the tap-hold timings. The page only draws this; what each setting does to the config is [`crate::kbd`]'s, and
//! whether a change needs a restart is [`crate::apply`]'s (ADR 0003).

use crate::defcfg_options::DefcfgOptions;
use crate::devices::{self, Row};
use crate::preset::{MouseTimings, Preset, TapHoldTimings};

/// What the settings page shows of the preset being edited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// The generated config has `process-unmapped-keys yes`: the setting, or a key that needs it.
    pub process_unmapped_keys: bool,
    /// A key needs `process-unmapped-keys yes`, or `block-unmapped-keys` is on, so the setting cannot be turned off.
    pub unmapped_keys_forced: bool,
    /// The timings a tap-hold takes that has none of its own.
    pub tap_hold: TapHoldTimings,
    /// How long a one-shot waits for the next press, in milliseconds (#34).
    pub one_shot_timeout: u16,
    /// The interval and the distance of the wheel and the pointer keys that have none of their own (#42).
    pub mouse: MouseTimings,
    /// The other `defcfg` options (#48): the named ones and the raw list.
    pub defcfg: DefcfgOptions,
    /// The keyboards connected now and the ones to leave alone, by name.
    pub keyboards: Vec<Row>,
    /// The list of connected keyboards could not be read; the rows then hold only the ones to leave alone.
    pub keyboards_unreadable: bool,
    /// The chords' `chords-v2-min-idle`, in milliseconds (#43).
    pub chords_min_idle: u16,
    /// The preset has chords, so the config has `concurrent-tap-hold yes`, which the page shows on and locked.
    pub chord_count: usize,
    /// The leader sequences' `sequence-timeout`, in milliseconds (#70).
    pub sequence_timeout: u16,
    /// The leader sequences' `sequence-input-mode`.
    pub sequence_input_mode: crate::preset::SequenceInputMode,
}

impl View {
    /// A chord forces concurrent tap-hold in the generated config.
    #[must_use]
    pub const fn concurrent_tap_hold(&self) -> bool {
        self.chord_count != 0
    }

    /// The view of `preset` with the keyboards `connected` now, `None` when the list could not be read.
    #[must_use]
    pub fn new(preset: &Preset, connected: Option<&[String]>) -> Self {
        Self {
            process_unmapped_keys: preset.processes_unmapped_keys(),
            unmapped_keys_forced: preset.forces_unmapped_keys(),
            tap_hold: preset.tap_hold,
            one_shot_timeout: preset.one_shot_timeout,
            mouse: preset.mouse,
            defcfg: preset.defcfg.clone(),
            keyboards: devices::rows(connected.unwrap_or_default(), &preset.excluded_devices),
            keyboards_unreadable: connected.is_none(),
            chords_min_idle: preset.chords_min_idle,
            chord_count: preset.chords.len(),
            sequence_timeout: preset.sequence_timeout,
            sequence_input_mode: preset.sequence_input_mode,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::LayoutId;
    use crate::preset::{Action, Hold, Modifier, TapHoldVariant};

    #[test]
    fn the_view_has_the_settings_and_the_keyboards() {
        let mut p = Preset::new(LayoutId::Iso);
        p.set_device_excluded("Gone kbd", true);
        let connected = ["Here kbd".to_owned()];
        let view = View::new(&p, Some(&connected));
        assert!(!view.process_unmapped_keys && !view.unmapped_keys_forced);
        assert_eq!(view.tap_hold, TapHoldTimings::default());
        assert_eq!(view.one_shot_timeout, crate::preset::ONE_SHOT_TIMEOUT);
        assert_eq!(view.mouse, MouseTimings::default());
        assert!(!view.keyboards_unreadable);
        let names: Vec<_> = view.keyboards.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Gone kbd", "Here kbd"]);
        assert!(view.keyboards[0].excluded && !view.keyboards[0].connected);
        assert_eq!(view.chords_min_idle, crate::preset::CHORDS_MIN_IDLE);
        assert!(!view.concurrent_tap_hold());
        assert_eq!(view.sequence_timeout, crate::preset::SEQUENCE_TIMEOUT);
        assert_eq!(
            view.sequence_input_mode,
            crate::preset::SequenceInputMode::HiddenSuppressed
        );
    }

    #[test]
    fn chords_lock_concurrent_tap_hold_on() {
        let mut p = Preset::new(LayoutId::Iso);
        p.chords = vec![crate::preset::Chord::new([36, 37].into(), Action::NoOp)];
        p.chords_min_idle = 30;
        let view = View::new(&p, Some(&[]));
        assert!(view.concurrent_tap_hold());
        assert_eq!(view.chords_min_idle, 30);
    }

    #[test]
    fn the_view_has_the_defcfg_options_and_blocking_forces_unmapped_keys() {
        let mut p = Preset::new(LayoutId::Iso);
        let view = View::new(&p, Some(&[]));
        assert!(view.defcfg.is_default() && !view.unmapped_keys_forced);
        let options = DefcfgOptions {
            block_unmapped_keys: true,
            rapid_event_delay: 9,
            ..DefcfgOptions::default()
        };
        assert!(p.set_defcfg_options(options.clone()));
        let view = View::new(&p, Some(&[]));
        assert_eq!(view.defcfg, options);
        assert!(view.process_unmapped_keys && view.unmapped_keys_forced);
    }

    #[test]
    fn an_unreadable_list_keeps_the_excluded_keyboards() {
        let mut p = Preset::new(LayoutId::Iso);
        p.set_device_excluded("Gone kbd", true);
        let view = View::new(&p, None);
        assert!(view.keyboards_unreadable);
        assert_eq!(view.keyboards.len(), 1);
    }

    #[test]
    fn a_tap_hold_that_needs_unmapped_keys_forces_the_setting_on() {
        let mut p = Preset::new(LayoutId::Iso);
        p.layers[0].keys.insert(
            30,
            Action::TapHold {
                variant: TapHoldVariant::TapHoldPress,
                tap: 31,
                hold: Hold::Modifier {
                    modifier: Modifier::LeftCtrl,
                },
                tap_timeout: None,
                hold_timeout: None,
                prior_idle: None,
            },
        );
        let view = View::new(&p, Some(&[]));
        assert!(view.process_unmapped_keys && view.unmapped_keys_forced);
    }
}
