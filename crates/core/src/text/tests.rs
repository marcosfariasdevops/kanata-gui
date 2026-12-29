//! The words, in English and with their placeholders; a translated language runs in its own test binary
//! (`crates/core/tests/text_pt_br.rs`), since the locale is the process's.

use super::*;

/// The messages of the diagnostic report.
fn diagnostic() -> Vec<Message> {
    let s = |text: &str| text.to_owned();
    vec![
        Message::DiagTitle,
        Message::DiagApp {
            version: s("1.0.0"),
        },
        Message::DiagFlatpak,
        Message::DiagNoSandbox,
        Message::DiagKanata { state: s("ok") },
        Message::DiagKanataFound {
            path: s("/k"),
            version: s("1.12.0"),
        },
        Message::DiagKanataSearching,
        Message::DiagUnit {
            state: s("Running"),
        },
        Message::DiagFailure { reason: s("exit") },
        Message::DiagLink { state: s("Lost") },
        Message::DiagLayer { layer: s("base") },
        Message::DiagAccess { state: s("ready") },
        Message::DiagAccessReady,
        Message::DiagPreset { name: s("main") },
        Message::DiagNone,
        Message::DiagDefault,
        Message::DiagSettings {
            port: s("5829"),
            kanata: s("/k"),
            layout: s("ansi"),
        },
        Message::DiagLayoutSource { source: s("KDE") },
        Message::DiagSourceKde,
        Message::DiagSourceGnome,
        Message::DiagSourceSystem,
        Message::DiagSourceFallback,
    ]
}

/// What the preset list says (#23) beside its fixed words.
fn the_presets() -> Vec<Message> {
    let mut all = the_presets_and_their_files();
    all.extend(the_presets_converted_and_geometry());
    all
}

fn the_presets_and_their_files() -> Vec<Message> {
    let s = |text: &str| text.to_owned();
    vec![
        Message::PresetNewName,
        Message::TextPresetNewName,
        Message::TextEditorTitle { name: s("work") },
        Message::TextSaved { name: s("work") },
        Message::TextDanger {
            words: s("danger-enable-cmd, cmd"),
        },
        Message::TextUnchecked {
            detail: s("no kanata"),
        },
        Message::PresetNotText { name: s("work") },
        Message::TextTooBig,
        Message::LayerTextTitle { name: s("nav") },
        Message::TextDangerQuestion {
            name: s("text"),
            words: s("cmd"),
        },
        Message::TemplateCapsEscCtrl,
        Message::TemplateCapsEscCtrlAbout,
        Message::TemplateHomeRowMods,
        Message::TemplateHomeRowModsAbout,
        Message::TemplateSwapCapsEsc,
        Message::TemplateSwapCapsEscAbout,
        Message::TemplateCapsWord,
        Message::TemplateCapsWordAbout,
        Message::TemplateOneShotShift,
        Message::TemplateOneShotShiftAbout,
        Message::TemplateNavigationLayer,
        Message::TemplateNavigationLayerAbout,
        Message::TemplateSpaceLayer,
        Message::TemplateSpaceLayerAbout,
        Message::TemplateNumbersLayer,
        Message::TemplateNumbersLayerAbout,
        Message::PresetCopyName { name: s("work") },
        Message::PresetTooNew,
        Message::PresetUnreadable {
            reason: s("expected value"),
        },
        Message::DeleteQuestion { name: s("work") },
        Message::SelectQuestion { name: s("work") },
        Message::PresetNotFound { name: s("work") },
        Message::PresetNameInvalid { name: s(".work") },
        Message::PresetNameTaken { name: s("work") },
        Message::PresetDeleteActive { name: s("work") },
        Message::PresetDeleteLast,
        Message::PresetUnusable { name: s("work") },
        Message::PresetNotKept { name: s("work") },
        Message::PresetsLocked,
        Message::ImportClashQuestion { name: s("work") },
        Message::PresetImported { name: s("work") },
        Message::PresetExported {
            name: s("work"),
            path: s("/home/u/work.json"),
        },
        Message::ImportTooBig,
        Message::ImportTooNew { found: s("99") },
        Message::ImportInvalid {
            reason: s("expected value"),
        },
        Message::ImportInclude,
        Message::ExportKind { name: s("work") },
        Message::ExportInStore,
    ]
}

/// Converting a text preset (#47) and importing a keyboard geometry (#46).
fn the_presets_converted_and_geometry() -> Vec<Message> {
    let s = |text: &str| text.to_owned();
    vec![
        Message::ConvertQuestion { name: s("work") },
        Message::PresetConverted {
            from: s("work"),
            name: s("work 2"),
        },
        Message::ConvertRefusedIntro { name: s("work") },
        Message::ConvertInvalid {
            reason: s("unknown key"),
        },
        Message::ConvertForm { form: s("defseq") },
        Message::ConvertOption {
            option: s("sequence-timeout"),
        },
        Message::ConvertKey { key: s("kp5") },
        Message::ConvertAction {
            what: s("tap-dance"),
            layer: s("nav"),
            key: s("f"),
        },
        Message::GeometryUnreadable {
            reason: s("expected value"),
        },
        Message::GeometryNoKeys,
        Message::GeometryChooseLayout {
            available: s("A, B"),
        },
        Message::GeometryNoSuchLayout {
            name: s("C"),
            available: s("A, B"),
        },
        Message::GeometryNameEmpty,
        Message::GeometryUnassigned {
            keys: s("#1 \"Q\""),
        },
        Message::GeometryDoubled {
            keys: s("w: #1, #2"),
        },
        Message::GeometryNoName {
            key: s("#1"),
            code: 0,
        },
        Message::GeometryBadSize { key: s("#1") },
        Message::GeometryOverlap {
            a: s("#1"),
            b: s("#2"),
        },
        Message::GeometryInvalid { reason: s("x") },
        Message::GeometryUnwritable {
            reason: s("denied"),
        },
        Message::GeometryNameTaken { name: s("Corne") },
        Message::GeometryTemplateKeys {
            keys: s("caps, esc"),
        },
    ]
}

/// Every message the app has, one of each variant, with values that exercise its placeholders.
fn every() -> Vec<Message> {
    let s = |text: &str| text.to_owned();
    let mut all = Message::fixed();
    all.extend(diagnostic());
    all.extend([
        Message::JournalTitle { count: 1 },
        Message::JournalTitle { count: 7 },
        Message::QuitKeepsRunning,
        Message::QuitMayKeepRunning,
        Message::AppDescription,
        Message::AboutAuthor,
        Message::AboutKanataCredit,
        Message::NoLayer,
        Message::UnitUnknown,
        Message::UnitUnreachable,
        Message::UnitNotInstalled,
        Message::UnitBroken,
        Message::UnitStarting,
        Message::UnitRunning,
        Message::UnitStopping,
        Message::UnitStopped,
        Message::UnitFailed,
        Message::LinkOff,
        Message::LinkConnecting,
        Message::LinkConnected {
            version: s("1.12.0"),
        },
        Message::LinkLost,
        Message::LinkTooOld {
            version: s("1.9.0"),
        },
        Message::LinkForeign,
        Message::FailStartLimit,
        Message::FailExit,
        Message::FailSignal,
        Message::FailTimeout,
        Message::FailResources,
        Message::FailOther,
        Message::NoPreset,
        Message::CheckRefused {
            diagnostics: s("bad config"),
        },
        Message::PortTaken { port: 5829 },
        Message::AutostartFailed { detail: s("no") },
        Message::LoginUnitFailed { detail: s("no") },
        Message::TooOld {
            version: s("1.9.0"),
        },
        Message::TooOldUnknown,
        Message::NoAnswer {
            status: s("Stopped"),
        },
        Message::ReloadRefused {
            detail: s("bad key"),
        },
        Message::StoreFailed {
            detail: s("denied"),
        },
        Message::GenerateFailed {
            detail: s("no layers"),
        },
        Message::IoFailed {
            detail: s("denied"),
        },
        Message::SystemdFailed {
            detail: s("denied"),
        },
        Message::SystemdUnreachable {
            detail: s("systemctl: No such file or directory (os error 2)"),
        },
        Message::LayerName { name: s("base") },
        Message::UnitFileNotWritten {
            detail: s("denied"),
        },
        Message::LogOutAndBackIn { group: s("uinput") },
        Message::StartFailed {
            message: s("job failed"),
        },
        Message::StartInterrupted,
        Message::StopInterrupted,
        Message::ConflictPossibleUnit {
            unit: s("x.service"),
            command: s("systemctl cat x"),
        },
        Message::ConflictSystemUnit {
            unit: s("x.service"),
        },
        Message::ConflictProcessOwn { pid: 7 },
        Message::ConflictProcessRoot { pid: 7 },
        Message::ConflictProcessOtherUser { pid: 7 },
        Message::Colon { label: s("Layer") },
    ]);
    all.extend(the_presets());
    all.extend(the_layers());
    all.extend(about_the_kanata_program());
    all.extend(the_settings());
    all.extend(outside_the_window());
    all.extend(the_gnome_frontend());
    all.extend(the_chords());
    all
}

/// What the keyboard page and the preset settings say of the chords (#43).
fn the_chords() -> Vec<Message> {
    let s = |text: &str| text.to_owned();
    vec![
        Message::Chords,
        Message::ChordsIntro,
        Message::ChordsEmpty,
        Message::AddChord,
        Message::ChordPickIntro,
        Message::ChordPickNext,
        Message::CancelPick,
        Message::NoKeysPicked,
        Message::ChordEditTitle,
        Message::EditChord,
        Message::RemoveChord,
        Message::LabelChordTimeout,
        Message::LabelChordRelease,
        Message::LabelChordLayers,
        Message::ChordReleaseFirst,
        Message::ChordReleaseAll,
        Message::ChordKeys {
            keys: s("J"),
            key: s("K"),
        },
        Message::ChordTapHold { key: s("J") },
        Message::ChordNotChanged,
        Message::ChordKeysTaken,
        Message::ChordKeyCount { min: 2, max: 6 },
        Message::ChordInvalid { number: 2 },
        Message::LabelChordsMinIdle,
        Message::ChordsMinIdleHint,
        Message::ConcurrentTapHold,
        Message::ConcurrentTapHoldHint,
        Message::KindLeader,
        Message::ActionLeader,
        Message::Sequences,
        Message::SequencesIntro,
        Message::SequencesEmpty,
        Message::AddSequence,
        Message::SequencePickIntro,
        Message::SequenceEditTitle,
        Message::SequencesNoLeader,
        Message::SequenceKeys {
            keys: s("J"),
            key: s("K"),
        },
        Message::SequenceNotChanged,
        Message::SequenceKeysTaken,
        Message::SequenceKeyCount { max: 8 },
        Message::SequenceInvalid { number: 2 },
        Message::LabelSequenceTimeout,
        Message::LabelSequenceInputMode,
        Message::SequenceModeHidden,
        Message::SequenceModeVisible,
        Message::SequenceModeDelay,
        Message::RecordKeys,
        Message::StopRecording,
        Message::RecordingPausing,
        Message::RecordingOn,
    ]
}

/// The words only the GNOME frontend shows: its menus and its dialogs' own buttons.
const fn the_gnome_frontend() -> [Message; 3] {
    [Message::PresetMenu, Message::Cancel, Message::MainMenu]
}

/// What the keyboard says of the layers (#20).
fn the_layers() -> Vec<Message> {
    let s = |text: &str| text.to_owned();
    vec![
        Message::KeyEditOnLayer { layer: s("base") },
        Message::KeyFoundBy {
            category: s("Media"),
            word: s("volume"),
        },
        Message::KeyName(Cap::VolumeUp),
        Message::KeyWords(Cap::VolumeUp),
        Message::KeypadKey { key: s("7") },
        Message::KeyTransparent {
            key: s("Caps Lock"),
        },
        Message::LayerNameTaken { name: s("nav") },
        Message::DeleteLayerQuestion {
            layer: s("nav"),
            count: 1,
        },
        Message::DeleteLayerQuestion {
            layer: s("nav"),
            count: 3,
        },
    ]
}

/// What the settings page says: the port, and why a settings file is not trusted or was not written.
fn the_settings() -> Vec<Message> {
    let s = |text: &str| text.to_owned();
    vec![
        Message::PortHint { port: 5829 },
        Message::RawOptionOwned {
            name: s("linux-dev"),
        },
        Message::RawOptionDanger {
            name: s("danger-enable-cmd"),
        },
        Message::RawOptionNamed {
            name: s("rapid-event-delay"),
        },
        Message::RawOptionName { name: s("a b") },
        Message::RawOptionValue { name: s("x") },
        Message::RawOptionTwice { name: s("x") },
        Message::SettingsUnreadable {
            path: s("/home/u/.config/kanata-gui/settings.toml"),
            reason: s("denied"),
        },
        Message::SettingsNotToml {
            path: s("/home/u/.config/kanata-gui/settings.toml"),
            reason: s("expected a value"),
        },
        Message::SettingsBadVersion {
            path: s("/home/u/.config/kanata-gui/settings.toml"),
        },
        Message::SettingsNewer {
            path: s("/home/u/.config/kanata-gui/settings.toml"),
            found: 2,
            known: 1,
        },
        Message::SettingsInvalid {
            path: s("/home/u/.config/kanata-gui/settings.toml"),
            reason: s("port 0 is not a port"),
        },
        Message::SettingsUnwritable {
            path: s("/home/u/.config/kanata-gui/settings.toml"),
            reason: s("denied"),
        },
    ]
}

/// What the app says of the kanata program it found: why a start cannot use it, and of the one that comes with the app.
fn about_the_kanata_program() -> Vec<Message> {
    let s = |text: &str| text.to_owned();
    vec![
        Message::KanataNotFound,
        Message::KanataNoTcpServer {
            path: s("/usr/bin/kanata"),
        },
        Message::KanataTooOld {
            path: s("/usr/bin/kanata"),
            version: s("1.9.0"),
            minimum: s("1.12.0"),
        },
        Message::KanataBroken {
            path: s("/usr/bin/kanata"),
            reason: s("timed out"),
        },
        Message::InstallBroken,
        Message::KanataInstead {
            path: s("/usr/bin/kanata"),
        },
        Message::BundledMissing {
            path: s("/usr/libexec/kanata-gui/kanata"),
        },
        Message::BundledTooOld {
            path: s("/usr/libexec/kanata-gui/kanata"),
            version: s("1.9.0"),
            minimum: s("1.12.0"),
        },
        Message::BundledBroken {
            path: s("/usr/libexec/kanata-gui/kanata"),
            reason: s("timed out"),
        },
    ]
}

/// What the app says of where the key labels come from, of the keyboard access, and where it runs in a Flatpak.
fn outside_the_window() -> Vec<Message> {
    let mut all = in_a_flatpak().to_vec();
    all.extend([Message::LayoutSystemDefault, Message::LayoutFallback]);
    all.extend([
        Message::TrayRun,
        Message::TrayOpen,
        Message::ShortcutToggle,
        Message::ShortcutNextPreset,
        Message::ShortcutPreviousPreset,
        Message::ShortcutsRefused,
        Message::ShortcutsTimedOut,
        Message::ShortcutsNoPortal,
        Message::ShortcutsLabel,
        Message::ShortcutsPending,
        Message::ShortcutAssigned {
            action: "a".to_owned(),
            trigger: "b".to_owned(),
        },
        Message::ShortcutUnassigned {
            action: "a".to_owned(),
        },
        Message::ShortcutsFailed {
            detail: "no".to_owned(),
        },
        Message::TrayTooltip {
            preset: "work".to_owned(),
            layer: "nav".to_owned(),
        },
        Message::TrayTooltipPreset {
            preset: "work".to_owned(),
        },
        Message::NotifyFailedTitle,
        Message::NotifyShow,
        Message::NodeKeyboard,
        Message::NodeMouse,
        Message::NodeOther,
        Message::ClaimNodes {
            count: 1,
            kinds: "keyboard".to_owned(),
        },
        Message::ClaimNodes {
            count: 3,
            kinds: "keyboard, mouse".to_owned(),
        },
        Message::ClaimTwice {
            name: "K2".to_owned(),
        },
        Message::DeviceClash {
            name: "K2".to_owned(),
        },
        Message::ClaimFailed {
            detail: "no".to_owned(),
        },
        Message::InstancePort { port: 21_001 },
        Message::InstanceDefault,
        Message::TextPresetClaimed,
        Message::ClaimPending,
        Message::ClaimBusy,
        Message::ClaimTextPreset,
        Message::InstanceChanges,
        Message::ListSeparator,
        Message::KeyboardInterrupted,
        Message::InstanceStartFailed {
            detail: "no".to_owned(),
        },
        Message::NoFreePort { first: 21_001 },
        Message::PortMoved {
            name: "K2".to_owned(),
            port: 21_002,
        },
        Message::PortClaimed { port: 21_001 },
        Message::PresetRunsOnKeyboard {
            name: "work".to_owned(),
        },
    ]);
    all.extend(the_setup());
    all
}

/// What the app says of the keyboard access and of a run of the setup helper.
fn the_setup() -> [Message; 20] {
    [
        Message::PageSetup,
        Message::GoSetup,
        Message::UndoButton,
        Message::UndoTitle,
        Message::UndoQuestion,
        Message::UndoConfirm,
        Message::UndoDeleteData,
        Message::UndoUnitRemoved,
        Message::UndoDataKept,
        Message::UndoDataDeleted,
        Message::UndoDataFailed {
            detail: "denied".to_owned(),
        },
        Message::AccessNeeded,
        Message::AccessNeedsRelogin,
        Message::SetupAdded,
        Message::SetupRemoved,
        Message::SetupDismissed,
        Message::SetupNotAuthorized,
        Message::SetupNotInstalled,
        Message::SetupNoGroup,
        Message::SetupFailed {
            detail: "gpasswd failed".to_owned(),
        },
    ]
}

/// What the app says where it runs in a Flatpak.
fn in_a_flatpak() -> [Message; 3] {
    [
        Message::JournalOnHost {
            command: "journalctl --user -u x".to_owned(),
        },
        Message::SetupOnHost {
            commands: "sudo a\nsudo b".to_owned(),
        },
        Message::SetupRemovalOnHost {
            commands: "sudo a\nsudo b".to_owned(),
        },
    ]
}

#[test]
fn every_message_has_a_context_that_names_a_role() {
    for message in every() {
        let entry = message.entry();
        assert!(
            Role::of_context(entry.context).is_some(),
            "{message:?}: {}",
            entry.context
        );
    }
}

#[test]
fn every_placeholder_of_a_message_is_filled() {
    for message in every() {
        let entry = message.entry();
        for name in entry.names() {
            assert!(
                entry.values.iter().any(|(n, _)| *n == name),
                "{message:?} has no value for {{{name}}}"
            );
        }
    }
}

#[test]
fn a_message_without_values_is_listed_as_fixed() {
    for message in Message::fixed() {
        assert!(message.entry().values.is_empty(), "{message:?}");
    }
}

#[test]
fn english_fills_a_placeholder() {
    assert_eq!(
        english(&Message::PortTaken { port: 5829 }),
        "Another program listens on port 5829; choose another port"
    );
    assert_eq!(
        english(&Message::LinkConnected {
            version: "1.12.0".into()
        }),
        "Connected to kanata 1.12.0"
    );
}

#[test]
fn english_picks_the_plural_form() {
    assert_eq!(
        english(&Message::JournalTitle { count: 1 }),
        "Last journal line"
    );
    assert_eq!(
        english(&Message::JournalTitle { count: 10 }),
        "Last 10 journal lines"
    );
    assert_eq!(
        english(&Message::JournalTitle { count: 0 }),
        "Last 0 journal lines"
    );
}

#[test]
fn a_value_is_inserted_as_it_is_and_never_read_again() {
    let shown = english(&Message::LayerName {
        name: "{name} {{x}} _a".into(),
    });
    assert_eq!(shown, "{name} {{x}} _a");
    let shown = show(&Message::CheckRefused {
        diagnostics: "{diagnostics}".into(),
    });
    assert_eq!(shown.text, "kanata refused the config:\n{diagnostics}");
}

#[test]
fn a_brace_is_literal_when_doubled() {
    let (text, _, _) = render("a {{b}} {c}", &[("c", "1".into())], false);
    assert_eq!(text, "a {b} 1");
}

#[test]
fn the_mnemonic_is_reported_and_its_mark_taken_out() {
    let shown = show(&Message::Start);
    assert_eq!(shown.text, "Start");
    assert_eq!(shown.mnemonic, Some(0));
    assert_eq!(show(&Message::Stop).mnemonic, Some(1));
    // in a role that takes no mnemonic, the underscore is a character
    let (text, at, _) = render("a_b", &[], false);
    assert_eq!((text.as_str(), at), ("a_b", None));
    let (text, at, _) = render("a__b", &[], true);
    assert_eq!((text.as_str(), at), ("a_b", None));
}

#[test]
fn the_role_comes_from_the_context() {
    assert_eq!(show(&Message::AppTitle).role, Role::Title);
    assert_eq!(show(&Message::Start).role, Role::Button);
    assert_eq!(show(&Message::LabelLayer).role, Role::FormLabel);
    assert_eq!(
        show(&Message::JournalTitle { count: 2 }).role,
        Role::Heading
    );
    assert_eq!(show(&Message::UnitRunning).role, Role::Sentence);
}

#[test]
fn title_case_leaves_minor_words_and_filled_values() {
    assert_eq!(
        title_case("quit the app to the end"),
        "Quit the App to the End"
    );
    assert_eq!(title_case("Last 10 journal lines"), "Last 10 Journal Lines");
    let shown = Shown {
        text: "Open nav".into(),
        role: Role::Button,
        mnemonic: None,
        translated: false,
        filled: std::iter::once(5..8).collect(),
    };
    assert_eq!(shown.title_case(), "Open nav");
}

#[test]
fn a_translation_that_lost_a_placeholder_does_not_stand_for_the_message() {
    let entry = Message::PortTaken { port: 1 }.entry();
    assert!(entry.fits("Outro programa usa a porta {port}", Role::Sentence));
    assert!(!entry.fits("Outro programa usa a porta", Role::Sentence));
    assert!(!entry.fits("Outro programa usa a porta {porta}", Role::Sentence));
    let plural = Message::JournalTitle { count: 3 }.entry();
    assert!(plural.fits("Última linha do diário", Role::Heading));
    let button = Message::Start.entry();
    assert!(!button.fits("Iniciar", Role::Button));
    assert!(button.fits("_Iniciar", Role::Button));
}

#[test]
fn a_display_of_an_error_is_its_english() {
    use crate::activate::Error;
    assert_eq!(
        Error::PortTaken(5829).to_string(),
        "Another program listens on port 5829; choose another port"
    );
    assert_eq!(
        Error::TooOld {
            version: Some("1.9.0".into())
        }
        .to_string(),
        "kanata 1.9.0 is not supported; kanata was stopped"
    );
    assert_eq!(
        Error::Check {
            diagnostics: "bad".into()
        }
        .to_string(),
        "kanata refused the config:\nbad"
    );
}

/// The tags the check script's Python holds as taking a mnemonic and as taking none (`scripts/check/i18n.sh`): the same
/// judgment as `Role::takes_mnemonic`.
#[test]
fn the_check_script_and_the_role_agree_on_which_tags_take_a_mnemonic() {
    let script = include_str!("../../../../scripts/check/i18n.sh");
    let tags = |name: &str| -> Vec<String> {
        let line = script
            .lines()
            .find(|l| l.starts_with(name))
            .unwrap_or_else(|| panic!("{name} is not in i18n.sh"));
        line.split('"')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect()
    };
    let with = tags("MNEMONIC_TAGS");
    let without = tags("NO_MNEMONIC_TAGS");
    assert!(with.len() > 3 && without.len() > 3);
    for tag in with {
        assert!(
            Role::of_context(&tag).is_some_and(Role::takes_mnemonic),
            "{tag}"
        );
    }
    for tag in without {
        assert!(
            Role::of_context(&tag).is_some_and(|r| !r.takes_mnemonic()),
            "{tag}"
        );
    }
}

#[test]
fn a_one_shot_says_what_it_gives_the_next_key() {
    assert_eq!(
        english(&Message::ActionOneShot {
            effect: "Shift".to_owned(),
        }),
        "Shift on the next key"
    );
}

#[test]
fn the_unicode_and_mouse_actions_say_what_they_do() {
    let say = |message: Message| english(&message);
    assert_eq!(
        say(Message::ActionUnicode {
            character: "🚆".to_owned()
        }),
        "Types 🚆"
    );
    assert_eq!(
        say(Message::ActionMouseButton {
            button: english(&Message::MouseButtonLeft)
        }),
        "Mouse: Left button"
    );
    assert_eq!(
        say(Message::ActionMouseWheel {
            direction: english(&Message::DirectionDown)
        }),
        "Scroll: Down"
    );
    assert_eq!(
        say(Message::ActionMouseMove {
            direction: english(&Message::DirectionLeft)
        }),
        "Move pointer: Left"
    );
}

#[test]
fn a_tap_hold_says_its_tap_and_its_hold() {
    assert_eq!(
        english(&Message::ActionTapHold {
            tap: "A".to_owned(),
            hold: "Ctrl".to_owned(),
        }),
        "A on tap, Ctrl on hold"
    );
}

#[test]
fn a_macro_says_its_steps_and_its_limits() {
    assert_eq!(
        english(&Message::ActionMacro { count: 1 }),
        "Macro of 1 step"
    );
    assert_eq!(
        english(&Message::ActionMacro { count: 3 }),
        "Macro of 3 steps"
    );
    assert_eq!(english(&Message::MacroDelayStep { ms: 250 }), "Wait 250 ms");
    assert_eq!(
        english(&Message::MacroLimits {
            steps: 32,
            delay: 5000
        }),
        "A macro has 1 to 32 steps; a delay is 1 to 5000 ms."
    );
}

#[test]
fn a_tap_dance_and_a_caps_word_say_what_they_do_and_their_limits() {
    assert_eq!(
        english(&Message::ActionTapDance { count: 3 }),
        "Tap dance of 3 taps"
    );
    assert_eq!(english(&Message::ActionCapsWord), "Caps word");
    assert_eq!(
        english(&Message::TapDanceLimits { min: 2, max: 8 }),
        "A tap dance has 2 to 8 taps, each a key, and waits at least 1 ms."
    );
}
