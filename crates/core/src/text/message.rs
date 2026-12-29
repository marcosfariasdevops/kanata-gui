//! Every message of the app: its context, its English and the values it is filled with. The words are the glossary's
//! (`docs/glossary.md`); `scripts/i18n/extract.sh` reads them from the calls of [`tr`] and [`trn`] here.

use super::{Entry, tr, trn};
use crate::layout::LayoutId;

/// What a frontend shows, by a typed id: a variant per message, its values as fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    // The words of the window.
    AppTitle,
    Start,
    Restart,
    Stop,
    LabelKanata,
    LabelLayer,
    LabelWorking,
    /// The heading of the journal's last `count` lines.
    JournalTitle {
        count: u32,
    },
    QuitTitle,
    /// The button that confirms the Quit question.
    QuitButton,
    QuitKeepsRunning,
    QuitMayKeepRunning,
    // GNOME presets
    /// The tooltip of a preset row's menu button, whose menu copies, exports, renames and deletes the preset.
    PresetMenu,
    // The words of a toolkit that has no catalog of its own for them: GNOME's dialogs (ADR 0031).
    /// The response that closes a question and changes nothing.
    Cancel,
    /// The button that closes a dialog that asks nothing.
    Close,
    /// The tooltip of the window's main menu button.
    MainMenu,
    /// The Quit question while the preset has changes that are not applied.
    QuitUnapplied,
    // Changing a preset and applying it with a revert countdown (#65, ADR 0012).
    /// The preset has changes kanata does not run yet.
    ChangesUnapplied,
    ApplyChanges,
    DiscardChanges,
    KeepChanges,
    RevertChanges,
    /// The question while a change runs on trial, `count` seconds before it is reverted.
    KeepQuestion {
        count: u32,
    },
    /// kanata's way out when the keyboard no longer works.
    EmergencyExit,
    /// The change was reverted: by Revert, or by the countdown.
    ChangesReverted,
    /// Keep found a revert under way.
    ChangesReverting,
    ApplyPending,
    ApplyReverted {
        detail: String,
    },
    ApplyRevertFailed {
        detail: String,
    },
    KeepFailed {
        detail: String,
    },
    KeepRefused {
        detail: String,
    },
    // The preset list (#23).
    PagePresets,
    GoPresets,
    /// The button that opens the choice of what a new preset starts from.
    AddPreset,
    NewPreset,
    /// The name a new preset is given, made unique with a number.
    PresetNewName,
    /// Make a new preset from a template (#36).
    NewFromTemplate,
    /// The title of the dialog that lists the templates.
    TemplatesTitle,
    /// The caps template's name, which is also the name a preset made from it is given.
    TemplateCapsEscCtrl,
    /// What the caps template does.
    TemplateCapsEscCtrlAbout,
    /// The home row template's name, which is also the name a preset made from it is given.
    TemplateHomeRowMods,
    /// What the home row template does, and what it costs.
    TemplateHomeRowModsAbout,
    /// The swapped Caps Lock and Esc template's name, which is also the name a preset made from it is given.
    TemplateSwapCapsEsc,
    /// What the swapped Caps Lock and Esc template does.
    TemplateSwapCapsEscAbout,
    /// The caps word template's name, which is also the name a preset made from it is given.
    TemplateCapsWord,
    /// What the caps word template does.
    TemplateCapsWordAbout,
    /// The one-shot Shift template's name, which is also the name a preset made from it is given.
    TemplateOneShotShift,
    /// What the one-shot Shift template does.
    TemplateOneShotShiftAbout,
    /// The navigation template's name, which is also the name a preset made from it is given.
    TemplateNavigationLayer,
    /// What the navigation template does.
    TemplateNavigationLayerAbout,
    /// The space layer template's name, which is also the name a preset made from it is given.
    TemplateSpaceLayer,
    /// What the space layer template does.
    TemplateSpaceLayerAbout,
    /// The numbers layer template's name, which is also the name a preset made from it is given.
    TemplateNumbersLayer,
    /// What the numbers layer template does.
    TemplateNumbersLayerAbout,
    /// The name a copy of the preset `name` is given, made unique with a number.
    PresetCopyName {
        name: String,
    },
    /// Make the preset the one kanata runs, on trial behind the revert countdown.
    ApplyPreset,
    DuplicatePreset,
    RenamePreset,
    DeletePreset,
    /// The mark of the preset kanata runs.
    PresetActive,
    /// What a preset is, under its name in the list.
    PresetKindApp,
    PresetKindText,
    PresetShown,
    /// The button that opens the menu of what a row or a tab offers less often.
    MoreActions,
    PresetTooNew,
    PresetUnreadable {
        reason: String,
    },
    RenameTitle,
    LabelPresetName,
    RenameButton,
    DeleteTitle,
    DeleteQuestion {
        name: String,
    },
    DeleteButton,
    /// The question before another preset is shown while the shown one has changes that are not applied.
    SelectTitle,
    SelectQuestion {
        name: String,
    },
    SelectDiscard,
    PresetNotFound {
        name: String,
    },
    PresetNameInvalid {
        name: String,
    },
    PresetNameTaken {
        name: String,
    },
    PresetDeleteActive {
        name: String,
    },
    PresetDeleteLast,
    PresetNotKept {
        name: String,
    },
    PresetUnusable {
        name: String,
    },
    PresetsLocked,
    ImportPreset,
    ExportPreset,
    ImportTitle,
    ExportTitle,
    FilterPresetFile,
    FilterKbdFile,
    ImportClashTitle,
    ImportClashQuestion {
        name: String,
    },
    ImportButton,
    /// The import of a keyboard geometry (#46): the button, the dialog and its words.
    ImportKeyboard,
    ImportKeyboardTitle,
    ChooseKeyboardFile,
    KeyboardFileTitle,
    FilterKeyboardFile,
    LabelKeyboardName,
    LabelKeyboardLayout,
    KeyboardChooseIntro,
    KeyboardAssignIntro,
    NoKeyCode,
    SaveKeyboard,
    KeyboardSaved,
    PresetImported {
        name: String,
    },
    PresetExported {
        name: String,
        path: String,
    },
    ImportTooBig,
    ImportTooNew {
        found: String,
    },
    ImportInvalid {
        reason: String,
    },
    ImportInclude,
    ExportKind {
        name: String,
    },
    ExportInStore,
    // Converting a text preset to an app preset (#47, ADR 0030).
    /// The action on a text preset: turn it into an app preset the visual editor opens.
    ConvertPreset,
    ConvertTitle,
    ConvertQuestion {
        name: String,
    },
    ConvertButton,
    PresetConverted {
        from: String,
        name: String,
    },
    ConvertRefusedTitle,
    /// Over the list of what blocks a conversion; `name` is the text preset.
    ConvertRefusedIntro {
        name: String,
    },
    /// kanata does not accept the text; `reason` is its own message.
    ConvertInvalid {
        reason: String,
    },
    /// The text has a form the model has no place for; `form` is kanata's word for it.
    ConvertForm {
        form: String,
    },
    /// The text sets a `defcfg` option the model has no place for; `option` is kanata's word for it.
    ConvertOption {
        option: String,
    },
    /// The text maps a key the physical layout has not; `key` is kanata's name of it.
    ConvertKey {
        key: String,
    },
    /// A key's action has no place in the model; `what` is kanata's word for it, `layer` and `key` where it is.
    ConvertAction {
        what: String,
        layer: String,
        key: String,
    },
    /// Why importing a keyboard geometry (#46) was refused; the values are what the file or the user gave.
    GeometryUnreadable {
        reason: String,
    },
    GeometryNoKeys,
    GeometryChooseLayout {
        available: String,
    },
    GeometryNoSuchLayout {
        name: String,
        available: String,
    },
    GeometryNameEmpty,
    GeometryUnassigned {
        keys: String,
    },
    GeometryDoubled {
        keys: String,
    },
    GeometryNoName {
        key: String,
        code: u32,
    },
    GeometryBadSize {
        key: String,
    },
    GeometryOverlap {
        a: String,
        b: String,
    },
    GeometryInvalid {
        reason: String,
    },
    GeometryUnwritable {
        reason: String,
    },
    GeometryNameTaken {
        name: String,
    },
    GeometryTemplateKeys {
        keys: String,
    },
    /// The page of the presets while the store has none.
    PresetsEmpty,
    // The text presets (#29).
    NewTextPreset,
    EditText,
    TextEditorLabel,
    TextCheck,
    TextSave,
    TextValid,
    TextInvalid,
    /// The name a new text preset is given, made unique with a number.
    TextPresetNewName,
    TextEditorTitle {
        name: String,
    },
    TextSaved {
        name: String,
    },
    /// The text uses what only a kanata built with `cmd` runs; `words` names it.
    TextDanger {
        words: String,
    },
    TextUnchecked {
        detail: String,
    },
    PresetNotText {
        name: String,
    },
    TextTooBig,
    /// The heading over the source of the layer kanata is on, for a text preset.
    LayerTextTitle {
        name: String,
    },
    TextDangerTitle,
    TextDangerConfirm,
    /// The question before a text that uses cmd runs on a kanata of the user's own.
    TextDangerQuestion {
        name: String,
        words: String,
    },
    /// The button that shows the journal's last lines of a failed unit.
    ShowJournal,
    // The tray (#25).
    /// The tray menu's item that starts kanata, or stops it; checked while it runs.
    TrayRun,
    /// The tray menu's item that shows the window.
    TrayOpen,
    /// The tray's tooltip while kanata runs: the active preset and the active layer.
    TrayTooltip {
        preset: String,
        layer: String,
    },
    /// The tray's tooltip while kanata runs and no layer is known yet.
    TrayTooltipPreset {
        preset: String,
    },
    // The notification when kanata fails (#28).
    /// The title of the notification that says kanata failed; its body is the reason.
    NotifyFailedTitle,
    /// The notification's button that shows the window, whose main page has the journal's last lines.
    NotifyShow,
    // A preset per keyboard: claims and instances (#45, ADR 0029).
    /// The settings' section of the keyboards that may have a preset of their own.
    ClaimsTitle,
    ClaimsIntro,
    /// The switch that gives a keyboard a preset of its own.
    ClaimKeyboard,
    /// The default instance, in a list of the instances: every keyboard without a preset of its own.
    InstanceDefault,
    /// The label of the list of a keyboard's own preset.
    LabelKeyboardPreset,
    /// A text preset cannot run while a keyboard is claimed.
    TextPresetClaimed,
    /// A claim or a release waits for the change on trial to be answered.
    ClaimPending,
    /// A claim or a release waits for a start or stop under way.
    ClaimBusy,
    /// A claim waits for the default instance's text preset to be converted.
    ClaimTextPreset,
    /// The kinds of input node a claimed name stands for, listed in [`Message::ClaimNodes`].
    NodeKeyboard,
    NodeMouse,
    NodeOther,
    /// What a claim of a name takes: `count` nodes, of the `kinds` listed.
    ClaimNodes {
        count: u32,
        kinds: String,
    },
    /// The keyboard already has a preset of its own.
    ClaimTwice {
        name: String,
    },
    /// The configs of two instances would read one keyboard: nothing was started.
    DeviceClash {
        name: String,
    },
    /// A claim's instance did not start and the claim was released.
    ClaimFailed {
        detail: String,
    },
    /// The port of an instance.
    InstancePort {
        port: u16,
    },
    /// Another instance cannot be shown while the shown one has changes not applied or on trial.
    InstanceChanges,
    /// The label of the selector of the instance the window shows.
    LabelShownInstance,
    /// What stands between the items of a list in a sentence.
    ListSeparator,
    /// A claim's or a release's thread ended without an answer.
    KeyboardInterrupted,
    /// The action that starts a keyboard's own kanata again after it failed.
    InstanceStartAgain,
    /// A keyboard's own kanata did not start.
    InstanceStartFailed {
        detail: String,
    },
    /// No port is free for a keyboard's own kanata, from `first` up.
    NoFreePort {
        first: u16,
    },
    /// The port of a keyboard's own kanata was taken by another program, so it moved to `port`.
    PortMoved {
        name: String,
        port: u16,
    },
    /// The port is a keyboard's own kanata's, so the default one cannot take it.
    PortClaimed {
        port: u16,
    },
    /// The preset runs on a keyboard with a preset of its own, so it cannot be deleted.
    PresetRunsOnKeyboard {
        name: String,
    },
    // The pages and the navigation between them.
    PageKeyboard,
    PageAbout,
    GoKeyboard,
    GoAbout,
    Quit,
    // The About page.
    AppDescription,
    AboutAuthor,
    AboutKanataCredit,
    /// What shows for the active layer while there is none.
    NoLayer,
    /// The active layer, by the name the user's config gives it.
    LayerName {
        name: String,
    },
    /// The menu item that copies the diagnostic report.
    CopyDiagnostics,
    /// What the window says once the report is on the clipboard.
    DiagnosticsCopied,
    // The diagnostic report (crates/core/src/diagnostics.rs); each line is one message, filled with finished words.
    DiagTitle,
    DiagApp {
        version: String,
    },
    DiagFlatpak,
    DiagNoSandbox,
    DiagKanata {
        state: String,
    },
    DiagKanataFound {
        path: String,
        version: String,
    },
    DiagKanataSearching,
    DiagUnit {
        state: String,
    },
    DiagFailure {
        reason: String,
    },
    DiagLink {
        state: String,
    },
    DiagLayer {
        layer: String,
    },
    DiagAccess {
        state: String,
    },
    DiagAccessReady,
    DiagPreset {
        name: String,
    },
    DiagNone,
    DiagDefault,
    DiagSettings {
        port: String,
        kanata: String,
        layout: String,
    },
    DiagLayoutSource {
        source: String,
    },
    DiagSourceKde,
    DiagSourceGnome,
    DiagSourceSystem,
    DiagSourceFallback,
    // The state of kanata's unit.
    UnitUnknown,
    UnitUnreachable,
    UnitNotInstalled,
    UnitBroken,
    UnitStarting,
    UnitRunning,
    UnitStopping,
    UnitStopped,
    UnitFailed,
    // The app's link to kanata.
    LinkOff,
    LinkConnecting,
    LinkConnected {
        version: String,
    },
    LinkLost,
    /// What answers on kanata's port is a kanata of this version, which the app does not support.
    LinkTooOld {
        version: String,
    },
    LinkForeign,
    // Why a unit failed, from systemd's result.
    FailStartLimit,
    FailExit,
    FailSignal,
    FailTimeout,
    FailResources,
    FailOther,
    // Why a start or a stop failed.
    NoPreset,
    CheckRefused {
        diagnostics: String,
    },
    PortTaken {
        port: u16,
    },
    TooOld {
        version: String,
    },
    TooOldUnknown,
    NoAnswer {
        status: String,
    },
    ReloadRefused {
        detail: String,
    },
    StoreFailed {
        detail: String,
    },
    GenerateFailed {
        detail: String,
    },
    IoFailed {
        detail: String,
    },
    SystemdFailed {
        detail: String,
    },
    SystemdUnreachable {
        detail: String,
    },
    UnitFileNotWritten {
        detail: String,
    },
    LogOutAndBackIn {
        group: String,
    },
    StartFailed {
        message: String,
    },
    KanataNotFound,
    KanataNoTcpServer {
        path: String,
    },
    KanataTooOld {
        path: String,
        version: String,
        minimum: String,
    },
    KanataBroken {
        path: String,
        reason: String,
    },
    // The bundled kanata, which the package installs.
    /// The installation is broken: the bundled kanata cannot be used and nothing else was found.
    InstallBroken,
    /// Another kanata is used because the bundled one cannot be.
    KanataInstead {
        path: String,
    },
    BundledMissing {
        path: String,
    },
    BundledTooOld {
        path: String,
        version: String,
        minimum: String,
    },
    BundledBroken {
        path: String,
        reason: String,
    },
    JournalOnHost {
        command: String,
    },
    SetupOnHost {
        commands: String,
    },
    SetupRemovalOnHost {
        commands: String,
    },
    // The keyboard access (ADR 0014): what the setup asks for, and how a run of the helper ended.
    /// The account is not in the groups: what the setup does, said plainly.
    AccessNeeded,
    /// The account is in the groups, but this session started before that.
    AccessNeedsRelogin,
    SetupAdded,
    SetupRemoved,
    // Undoing the setup (#63): the page, its question and what each step did.
    PageSetup,
    GoSetup,
    UndoButton,
    UndoTitle,
    UndoQuestion,
    UndoConfirm,
    UndoDeleteData,
    UndoUnitRemoved,
    UndoDataKept,
    UndoDataDeleted,
    UndoDataFailed {
        detail: String,
    },
    SetupDismissed,
    SetupNotAuthorized,
    SetupNotInstalled,
    SetupNoGroup,
    /// The helper or pkexec failed; `detail` is what it printed.
    SetupFailed {
        detail: String,
    },
    StartInterrupted,
    StopInterrupted,
    // Another kanata that would fight ours for the keyboard.
    ConflictPossibleUnit {
        unit: String,
        command: String,
    },
    ConflictSystemUnit {
        unit: String,
    },
    ConflictProcessOwn {
        pid: u32,
    },
    ConflictProcessRoot {
        pid: u32,
    },
    ConflictProcessOtherUser {
        pid: u32,
    },
    /// A user unit runs another kanata, which the app can stop and disable.
    ConflictUserUnit {
        unit: String,
    },
    // The first-run checks (#15).
    ChecksIntro,
    LabelPhysicalLayout,
    /// The heads of the Setup page's rows.
    CheckKanata,
    CheckAccess,
    CheckOthers,
    CheckLayout,
    CheckConfig,
    ImportConfig,
    UseBundledKanata,
    SetUpAccess,
    StopAndDisable,
    UseThisLayout,
    CheckAgain,
    ChecksContinue,
    CheckKanataReady {
        version: String,
    },
    CheckAccessReady,
    CheckNoOthers,
    /// No other kanata was found, but a place could not be searched.
    CheckOthersPartial,
    /// Stopping another kanata's user unit failed; `detail` is systemd's own message.
    CheckStopFailed {
        unit: String,
        detail: String,
    },
    /// The physical layout was guessed from the desktop's and is not picked yet.
    CheckLayoutGuessed,
    // The settings page (#32).
    PageSettings,
    /// The app's settings where the desktop calls them preferences and shows them in a dialog (GNOME).
    PagePreferences,
    GoPreferences,
    LabelPort,
    /// What a screen reader calls the port's field.
    PortName,
    /// The setting that has the keyboard view switch to kanata's active layer when it changes.
    FollowLayer,
    /// What a layer's tab says of itself while it is the layer kanata is on.
    LayerActive,
    UseDefaultPort,
    /// Under the port: what it is, and the one used while the settings name none.
    PortHint {
        port: u16,
    },
    LabelKanataProgram,
    /// Where the kanata program field shows nothing chosen.
    BundledKanataChosen,
    ChooseKanata,
    ChooseKanataTitle,
    // Starting at login, and what closing the window does (#26, ADR 0020).
    /// The setting that starts the app when the user logs in.
    StartAtLogin,
    /// Under it: what an autostarted run looks like.
    StartAtLoginHint,
    /// While the desktop is asked whether the app may start at login.
    AutostartPending,
    /// The desktop answered no.
    AutostartRefused,
    /// The desktop has nothing that starts apps at login for the app.
    AutostartNoPortal,
    /// The desktop did not answer in time.
    AutostartTimedOut,
    /// The autostart file could not be written or removed.
    AutostartFailed {
        detail: String,
    },
    /// What the desktop's dialog says when it asks whether the app may start at login.
    AutostartReason,
    // The global shortcuts (#27, ADR 0020).
    /// What the desktop lists beside the shortcut that turns kanata on or off.
    ShortcutToggle,
    /// What it lists beside the shortcut that applies the next preset.
    ShortcutNextPreset,
    /// What it lists beside the shortcut that applies the previous preset.
    ShortcutPreviousPreset,
    /// The desktop did not register the shortcuts.
    ShortcutsRefused,
    /// The desktop did not answer in time.
    ShortcutsTimedOut,
    /// The desktop has no global shortcuts.
    ShortcutsNoPortal,
    /// The shortcuts could not be set up; the system says why.
    ShortcutsFailed {
        detail: String,
    },
    /// The settings' heading for the shortcuts.
    ShortcutsLabel,
    /// While the desktop is asked to register the shortcuts.
    ShortcutsPending,
    /// An action with the shortcut the user assigned to it.
    ShortcutAssigned {
        action: String,
        trigger: String,
    },
    /// An action the user has not assigned a shortcut to.
    ShortcutUnassigned {
        action: String,
    },
    /// The setting that has kanata's unit start at login.
    StartKanataAtLogin,
    /// Under it: kanata does not depend on the window.
    StartKanataAtLoginHint,
    /// The unit cannot be enabled while the app has found no kanata for it to run.
    LoginUnitNoKanata,
    /// The unit could not be enabled or disabled.
    LoginUnitFailed {
        detail: String,
    },
    // Why a settings or state file is not trusted, or was not written (ADR 0010); `reason` is the system's or the parser's.
    SettingsUnreadable {
        path: String,
        reason: String,
    },
    SettingsNotToml {
        path: String,
        reason: String,
    },
    SettingsBadVersion {
        path: String,
    },
    SettingsNewer {
        path: String,
        found: i64,
        known: i64,
    },
    SettingsInvalid {
        path: String,
        reason: String,
    },
    SettingsUnwritable {
        path: String,
        reason: String,
    },
    /// A config of kanata's own exists at `path`.
    CheckKanataConfig {
        path: String,
    },
    /// A physical layout, by its name in a list.
    PhysicalLayout(LayoutId),
    /// The keys are labeled for the system's default layout, since the desktop does not say its own.
    LayoutSystemDefault,
    /// The keys are labeled for the fallback layout, since no source said which layout is active.
    LayoutFallback,
    /// A form label with the colon after it, which an adapter adds where its guidelines put one.
    Colon {
        label: String,
    },
    // The keyboard view.
    /// A key that types no text, by what its cap says.
    Key(Cap),
    /// What a key types, as the user's layout has it, or kanata's name of a key that has no cap of its own.
    KeyText {
        text: String,
    },
    /// A key pressed with a modifier held: both already in words.
    Chord {
        modifier: String,
        key: String,
    },
    /// The action of a key that does nothing.
    ActionNothing,
    /// The action of a key that keeps a layer active while it is held.
    ActionLayerWhileHeld {
        layer: String,
    },
    /// The action of a key that makes a layer the active one.
    ActionLayerSwitch {
        layer: String,
    },
    /// The action of a key that is one key when tapped and another thing when held: both already in words.
    ActionTapHold {
        tap: String,
        hold: String,
    },
    /// The action of a key that taps a list of keys and waits: the number of its steps.
    ActionMacro {
        count: u32,
    },
    /// The action of a key that gives the next key press a modifier or a layer (#34): what it gives, already in words.
    ActionOneShot {
        effect: String,
    },
    /// The action of a key that is a different key for each count of taps in a row (#71): the number of taps it has.
    ActionTapDance {
        count: u32,
    },
    /// The action of a key that capitalises the word being typed (#71).
    ActionCapsWord,
    /// What a screen reader says of a remapped key: the key and its action, both already in words.
    KeyRemapped {
        key: String,
        action: String,
    },
    /// The active preset is a config written as text, whose actions the keyboard does not show.
    KeyboardTextPreset,
    /// What a screen reader says of a key that is transparent on the shown layer: the key, already in words.
    KeyTransparent {
        key: String,
    },
    // The layers of a preset (#20).
    /// The tabs of the preset's layers, as a screen reader names them.
    Layers,
    AddLayer,
    RenameLayer,
    MoveLayerLeft,
    MoveLayerRight,
    DeleteLayer,
    AddLayerTitle,
    RenameLayerTitle,
    /// The field of a layer's name, as a screen reader names it.
    LayerNameField,
    /// The buttons that confirm the name of a new or renamed layer.
    AddLayerConfirm,
    RenameLayerConfirm,
    DeleteLayerTitle,
    /// The button that confirms deleting a layer that keys point at.
    DeleteLayerConfirm,
    LayerNameEmpty,
    /// A rename to the name the layer has.
    LayerNameUnchanged,
    /// Another layer has the name.
    LayerNameTaken {
        name: String,
    },
    /// A change to the layers that the preset refused: the base layer's place, or a layer that is gone.
    LayerNotChanged,
    /// The question before deleting the layer `layer` that `count` keys point at.
    DeleteLayerQuestion {
        layer: String,
        count: u32,
    },
    // The key edit panel (#19).
    KeyEditTitleOf {
        key: String,
    },
    /// The layer the panel changes the key on, after the key's name.
    KeyEditOnLayer {
        layer: String,
    },
    /// The button that gives the key its default action, in full and where there is little room.
    ResetToDefault,
    ResetShort,
    LabelAction,
    LabelOutputKey,
    LabelModifiers,
    /// The layer a layer action points at.
    LabelTargetLayer,
    /// No output key picked yet.
    NoOutputKey,
    /// The field that searches the keys, and what it says when none is found.
    SearchKeys,
    NoKeyFound,
    /// Why the search found a key its name does not tell: its category and the word it was found by.
    KeyFoundBy {
        category: String,
        word: String,
    },
    /// The categories of keys, and what a screen reader calls the row of them.
    LabelKeyCategories,
    CategoryTyping,
    CategoryEditing,
    CategoryFunction,
    CategoryMedia,
    CategorySystem,
    /// A key's name in full, as the list of keys has it.
    KeyName(Cap),
    /// The words a search also finds the key by.
    KeyWords(Cap),
    /// A key of the numeric keypad.
    KeypadKey {
        key: String,
    },
    /// What the choice still misses before it changes the key.
    MissingKey,
    MissingModifier,
    MissingStep,
    MissingTaps,
    MissingCharacter,
    /// The sections of the list of actions.
    SectionKeys,
    SectionMoreUses,
    SectionLayers,
    SectionMouse,
    SectionOff,
    /// What each action does, under its name.
    ExplainKey,
    ExplainKeyWithMods,
    ExplainMacro,
    ExplainUnicode,
    ExplainTapHold,
    ExplainTapDance,
    ExplainOneShot,
    ExplainCapsWord,
    ExplainLayerWhileHeld,
    ExplainLayerSwitch,
    ExplainDisable,
    /// The button that picks the output key by pressing it.
    PressIt,
    /// The panel waits for a key to be pressed.
    PressItWaiting,
    /// What a pressed key is while kanata runs.
    PressItNote,
    /// The kinds of action the panel offers (#10's words).
    KindKey,
    KindKeyWithMods,
    KindDisable,
    KindLayerWhileHeld,
    KindLayerSwitch,
    KindReset,
    /// What the reset does on the base layer.
    ResetBase,
    /// What the reset does on another layer.
    ResetLayer,
    /// The kind of action that taps one key and holds a modifier or a layer (#33), and the words of its fields.
    KindTapHold,
    LabelVariant,
    VariantTapHold,
    VariantTapHoldPress,
    VariantTapHoldRelease,
    /// The tap-hold variants that look at which hand the other key is typed with (#68), and the field of a tap-hold's
    /// prior-idle time.
    VariantTapHoldOppositeHand,
    VariantTapHoldOppositeHandRelease,
    LabelPriorIdle,
    LabelTapKey,
    LabelHold,
    HoldModifier,
    HoldLayer,
    LabelHoldModifier,
    LabelTapTimeout,
    LabelHoldTimeout,
    ResetTimings,
    /// A tap-hold's hold timeout is 0, which kanata does not take (#33).
    HoldTimeoutZero,
    /// The preset's settings page (#31): its title and its entry in the menu, what it is for, the `process-unmapped-keys`
    /// option and why a tap-hold keeps it on, the keyboards to leave alone with the words of their rows, and the tap-hold
    /// timings.
    PagePresetSettings,
    GoPresetSettings,
    PresetSettingsIntro,
    ProcessUnmappedKeys,
    UnmappedKeysNeeded,
    DevicesTitle,
    DevicesIntro,
    DeviceNotConnected,
    DeviceNameUnwritable,
    NoKeyboards,
    DevicesUnreadable,
    RefreshDevices,
    TimingsTitle,
    TimingsIntro,
    NoPresetSettings,
    /// The other `defcfg` options of the preset settings page (#48).
    DefcfgTitle,
    DefcfgIntro,
    LabelContinueNoDevs,
    LabelDetectMode,
    DetectModeDefault,
    DetectKeyboardOnly,
    DetectKeyboardMice,
    DetectAny,
    LabelBlockUnmapped,
    LabelRapidEventDelay,
    LabelHardwareRepeat,
    LabelX11Repeat,
    LabelX11Delay,
    LabelX11Rate,
    /// The raw list of option and value, and why an entry of it is refused.
    RawOptionsTitle,
    RawOptionsIntro,
    RawOptionsSet,
    RawOptionsUnset,
    X11RepeatNote,
    RawOptionOwned {
        name: String,
    },
    RawOptionDanger {
        name: String,
    },
    RawOptionNamed {
        name: String,
    },
    RawOptionName {
        name: String,
    },
    RawOptionValue {
        name: String,
    },
    RawOptionTwice {
        name: String,
    },
    /// The kind of action that taps a list of keys and delays (#35), and the words of its editor.
    KindMacro,
    LabelMacroSteps,
    MacroNoSteps,
    /// A step that waits `ms` milliseconds.
    MacroDelayStep {
        ms: u16,
    },
    MacroAddKey,
    MacroAddDelay,
    LabelMacroDelay,
    MacroMoveUp,
    MacroMoveDown,
    MacroChangeStep,
    MacroRemoveStep,
    /// What a macro is limited to: `steps` at most, a delay of 1 to `delay` ms; also why a start failed with a macro
    /// outside them.
    MacroLimits {
        steps: u32,
        delay: u16,
    },
    /// The kind of action that applies a modifier or a layer to the next key press only (#34), and the words of its fields.
    KindOneShot,
    LabelOneShotEffect,
    LabelOneShotTimeout,
    /// A one-shot's timeout is 0, which this app does not write (#34).
    OneShotTimeoutZero,
    /// The kind of action that is a key for each count of taps (#71), and the words of its fields.
    KindTapDance,
    LabelTapDanceTimeout,
    /// What a tap-dance is limited to: `min` to `max` taps, a timeout of at least 1 ms; also why a start failed with one
    /// outside them.
    TapDanceLimits {
        min: u32,
        max: u32,
    },
    /// The kind of action that capitalises a word (#71), and the words of its fields.
    KindCapsWord,
    LabelCapsWordTimeout,
    CapsWordToggle,
    /// A caps-word's timeout is 0, which this app does not write (#71).
    CapsWordTimeoutZero,
    // The Unicode and the mouse actions (#41, #42).
    /// The action of a key that types one Unicode character: the character, already in words.
    ActionUnicode {
        character: String,
    },
    /// The action of a key that holds a mouse button: its name, already in words.
    ActionMouseButton {
        button: String,
    },
    /// The action of a key that scrolls the wheel: the direction, already in words.
    ActionMouseWheel {
        direction: String,
    },
    /// The action of a key that moves the pointer: the direction, already in words.
    ActionMouseMove {
        direction: String,
    },
    /// The kinds of action of the Unicode and the mouse, and the words of their fields.
    KindUnicode,
    KindMouseButton,
    KindMouseWheel,
    KindMouseMove,
    LabelUnicodeCharacter,
    /// What a Unicode action needs from the application that gets the character.
    UnicodeLimitation,
    LabelMouseButton,
    LabelMouseDirection,
    MouseButtonLeft,
    MouseButtonRight,
    MouseButtonMiddle,
    MouseButtonForward,
    MouseButtonBack,
    DirectionUp,
    DirectionDown,
    DirectionLeft,
    DirectionRight,
    LabelWheelInterval,
    LabelWheelDistance,
    LabelMoveInterval,
    LabelMoveDistance,
    /// A Unicode action's character cannot be typed, which this app does not write.
    UnicodeInvalid,
    /// A mouse interval is 0 or a distance is out of range, which this app does not write.
    MouseTimingInvalid,
    MouseTitle,
    MouseIntro,
    // The chords of a preset (#43).
    Chords,
    ChordsIntro,
    ChordsEmpty,
    AddChord,
    /// What to do while the keys of a new chord are picked on the keyboard.
    ChordPickIntro,
    /// The button that goes on from the keys picked to the chord's action.
    ChordPickNext,
    /// The button that stops picking keys and adds nothing.
    CancelPick,
    /// No key is picked yet.
    NoKeysPicked,
    ChordEditTitle,
    EditChord,
    RemoveChord,
    LabelChordTimeout,
    LabelChordRelease,
    LabelChordLayers,
    ChordReleaseFirst,
    ChordReleaseAll,
    /// Keys pressed together: the keys before, and one more, both already in words.
    ChordKeys {
        keys: String,
        key: String,
    },
    /// A key of a chord is a tap-hold on a layer: the key, already in words.
    ChordTapHold {
        key: String,
    },
    /// A change to the chords that the preset refused.
    ChordNotChanged,
    ChordKeysTaken,
    /// A chord has too few or too many keys, or one the keyboard does not have.
    ChordKeyCount {
        min: u32,
        max: u32,
    },
    /// The generator refused the chord with this number, counted from 1.
    ChordInvalid {
        number: u32,
    },
    LabelChordsMinIdle,
    ChordsMinIdleHint,
    /// kanata's `concurrent-tap-hold`, which the preset's chords turn on.
    ConcurrentTapHold,
    ConcurrentTapHoldHint,
    // The leader key and the leader sequences of a preset (#70).
    KindLeader,
    ActionLeader,
    Sequences,
    SequencesIntro,
    SequencesEmpty,
    AddSequence,
    /// What to do while the keys of a new leader sequence are picked on the keyboard.
    SequencePickIntro,
    SequenceEditTitle,
    /// There are leader sequences, but no key is the leader key.
    SequencesNoLeader,
    /// Keys typed in order: the keys before, and one more, both already in words.
    SequenceKeys {
        keys: String,
        key: String,
    },
    /// A change to the leader sequences that the preset refused.
    SequenceNotChanged,
    SequenceKeysTaken,
    /// A sequence has no key, or more than `max`.
    SequenceKeyCount {
        max: u32,
    },
    /// The generator refused the leader sequence with this number, counted from 1.
    SequenceInvalid {
        number: u32,
    },
    LabelSequenceTimeout,
    LabelSequenceInputMode,
    SequenceModeHidden,
    SequenceModeVisible,
    SequenceModeDelay,
    // Recording a macro by typing it (#69).
    RecordKeys,
    StopRecording,
    /// kanata is being stopped so that the keys can be read.
    RecordingPausing,
    /// The keys typed are read, and kanata is stopped.
    RecordingOn,
}

/// A key that types no text, by what its cap says: the left and right keys of a pair share a cap, and a modifier held
/// in a chord says its side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    Escape,
    /// F1 to F24.
    Function(u8),
    Backspace,
    Tab,
    CapsLock,
    Enter,
    Shift,
    RightShift,
    Ctrl,
    RightCtrl,
    Alt,
    AltGr,
    Super,
    RightSuper,
    Menu,
    Space,
    PrintScreen,
    ScrollLock,
    Pause,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    NumLock,
    Mute,
    VolumeDown,
    VolumeUp,
    NextTrack,
    PlayPause,
    PreviousTrack,
    Eject,
    MediaPlayer,
    BrightnessDown,
    BrightnessUp,
    KeyLightDown,
    KeyLightUp,
    Power,
    Sleep,
    WakeUp,
    Calculator,
    Mail,
    BrowserHome,
    BrowserBack,
    BrowserForward,
}

impl Cap {
    /// The cap's words, before translation.
    #[must_use]
    pub fn entry(self) -> Entry {
        match self {
            Self::Escape => tr("@item:keycap the Escape key", "Esc"),
            Self::Function(number) => tr(
                "@item:keycap a function key; {number} is its number",
                "F{number}",
            )
            .with("number", &number),
            Self::Backspace => tr("@item:keycap the Backspace key", "Backspace"),
            Self::Tab => tr("@item:keycap the Tab key", "Tab"),
            Self::CapsLock => tr("@item:keycap the Caps Lock key", "Caps Lock"),
            Self::Enter => tr("@item:keycap the Enter key", "Enter"),
            Self::Shift => tr("@item:keycap the Shift key", "Shift"),
            Self::RightShift => tr(
                "@item:keycap the right Shift key, held in a chord",
                "Right Shift",
            ),
            Self::Ctrl => tr("@item:keycap the Control key", "Ctrl"),
            Self::RightCtrl => tr(
                "@item:keycap the right Control key, held in a chord",
                "Right Ctrl",
            ),
            Self::Alt => tr("@item:keycap the Alt key", "Alt"),
            Self::AltGr => tr("@item:keycap the right Alt key, held in a chord", "AltGr"),
            Self::Super => tr("@item:keycap the Super (Meta, Windows) key", "Super"),
            Self::RightSuper => tr(
                "@item:keycap the right Super key, held in a chord",
                "Right Super",
            ),
            Self::Menu => tr("@item:keycap the Menu key", "Menu"),
            Self::Space => tr("@item:keycap the space bar", "Space"),
            Self::PrintScreen => tr("@item:keycap the Print Screen key", "PrtSc"),
            Self::ScrollLock => tr("@item:keycap the Scroll Lock key", "ScrLk"),
            Self::Pause => tr("@item:keycap the Pause key", "Pause"),
            Self::Insert => tr("@item:keycap the Insert key", "Ins"),
            Self::Delete => tr("@item:keycap the Delete key", "Del"),
            Self::Home => tr("@item:keycap the Home key", "Home"),
            Self::End => tr("@item:keycap the End key", "End"),
            Self::PageUp => tr("@item:keycap the Page Up key", "PgUp"),
            Self::PageDown => tr("@item:keycap the Page Down key", "PgDn"),
            Self::Up => tr("@item:keycap the Up arrow key", "↑"),
            Self::Down => tr("@item:keycap the Down arrow key", "↓"),
            Self::Left => tr("@item:keycap the Left arrow key", "←"),
            Self::Right => tr("@item:keycap the Right arrow key", "→"),
            Self::NumLock => tr("@item:keycap the Num Lock key", "Num Lock"),
            Self::Mute => tr("@item:keycap the key that turns the sound off", "Mute"),
            Self::VolumeDown => tr("@item:keycap the Volume down key", "Vol −"),
            Self::VolumeUp => tr("@item:keycap the Volume up key", "Vol +"),
            Self::NextTrack => tr("@item:keycap the Next track key", "Next"),
            Self::PlayPause => tr("@item:keycap the Play and pause key", "Play"),
            Self::PreviousTrack => tr("@item:keycap the Previous track key", "Prev"),
            Self::Eject => tr("@item:keycap the Eject key", "Eject"),
            Self::MediaPlayer => tr("@item:keycap the key that opens the media player", "Player"),
            Self::BrightnessDown => tr("@item:keycap the key that dims the screen", "Bright −"),
            Self::BrightnessUp => tr("@item:keycap the key that brightens the screen", "Bright +"),
            Self::KeyLightDown => tr(
                "@item:keycap the key that dims the light of the keyboard",
                "Light −",
            ),
            Self::KeyLightUp => tr(
                "@item:keycap the key that brightens the light of the keyboard",
                "Light +",
            ),
            Self::Power => tr("@item:keycap the Power key", "Power"),
            Self::Sleep => tr("@item:keycap the Sleep key", "Sleep"),
            Self::WakeUp => tr("@item:keycap the Wake up key", "Wake"),
            Self::Calculator => tr("@item:keycap the key that opens the calculator", "Calc"),
            Self::Mail => tr("@item:keycap the key that opens the mail program", "Mail"),
            Self::BrowserHome => tr(
                "@item:keycap the key that opens the browser on its home page",
                "Web",
            ),
            Self::BrowserBack => tr("@item:keycap the Back key of a browser", "Back"),
            Self::BrowserForward => tr("@item:keycap the Forward key of a browser", "Fwd"),
        }
    }

    /// The key's name in full, where a list has the room a cap has not; the cap's words where they say it all.
    #[must_use]
    pub fn full_name(self) -> Entry {
        match self {
            Self::PrintScreen => tr(
                "@item:inlistbox the Print Screen key, in full",
                "Print Screen",
            ),
            Self::ScrollLock => tr(
                "@item:inlistbox the Scroll Lock key, in full",
                "Scroll Lock",
            ),
            Self::Insert => tr("@item:inlistbox the Insert key, in full", "Insert"),
            Self::Delete => tr("@item:inlistbox the Delete key, in full", "Delete"),
            Self::PageUp => tr("@item:inlistbox the Page Up key, in full", "Page Up"),
            Self::PageDown => tr("@item:inlistbox the Page Down key, in full", "Page Down"),
            Self::Mute => tr(
                "@item:inlistbox the key that turns the sound off, in full",
                "Mute the sound",
            ),
            Self::VolumeDown => tr(
                "@item:inlistbox the Volume down key, in full",
                "Volume down",
            ),
            Self::VolumeUp => tr("@item:inlistbox the Volume up key, in full", "Volume up"),
            Self::NextTrack => tr("@item:inlistbox the Next track key, in full", "Next track"),
            Self::PlayPause => tr(
                "@item:inlistbox the Play and pause key, in full",
                "Play or pause",
            ),
            Self::PreviousTrack => tr(
                "@item:inlistbox the Previous track key, in full",
                "Previous track",
            ),
            Self::Eject => tr("@item:inlistbox the Eject key, in full", "Eject the disc"),
            Self::MediaPlayer => tr(
                "@item:inlistbox the key that opens the media player, in full",
                "Media player",
            ),
            Self::BrightnessDown => tr(
                "@item:inlistbox the key that dims the screen, in full",
                "Screen brightness down",
            ),
            Self::BrightnessUp => tr(
                "@item:inlistbox the key that brightens the screen, in full",
                "Screen brightness up",
            ),
            Self::KeyLightDown => tr(
                "@item:inlistbox the key that dims the light of the keyboard, in full",
                "Keyboard light down",
            ),
            Self::KeyLightUp => tr(
                "@item:inlistbox the key that brightens the light of the keyboard, in full",
                "Keyboard light up",
            ),
            Self::Power => tr("@item:inlistbox the Power key, in full", "Power"),
            Self::Sleep => tr("@item:inlistbox the Sleep key, in full", "Sleep"),
            Self::WakeUp => tr("@item:inlistbox the Wake up key, in full", "Wake up"),
            Self::Calculator => tr(
                "@item:inlistbox the key that opens the calculator, in full",
                "Calculator",
            ),
            Self::Mail => tr(
                "@item:inlistbox the key that opens the mail program, in full",
                "Mail",
            ),
            Self::BrowserHome => tr(
                "@item:inlistbox the key that opens the browser on its home page, in full",
                "Browser home page",
            ),
            Self::BrowserBack => tr(
                "@item:inlistbox the Back key of a browser, in full",
                "Browser back",
            ),
            Self::BrowserForward => tr(
                "@item:inlistbox the Forward key of a browser, in full",
                "Browser forward",
            ),
            _ => self.entry(),
        }
    }

    /// Other words a search finds the key by, with spaces between; `None` for a key its name says enough of.
    #[must_use]
    pub fn search_words(self) -> Option<Entry> {
        Some(match self {
            Self::PrintScreen => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "screenshot capture",
            ),
            Self::Delete => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "erase remove",
            ),
            Self::Escape => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "escape cancel",
            ),
            Self::Backspace => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "erase delete",
            ),
            Self::Enter => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "return",
            ),
            Self::Super => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "windows meta",
            ),
            Self::Menu => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "context",
            ),
            Self::Up => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "up arrow cursor",
            ),
            Self::Down => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "down arrow cursor",
            ),
            Self::Left => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "left arrow cursor",
            ),
            Self::Right => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "right arrow cursor",
            ),
            _ => return self.command_search_words(),
        })
    }

    /// [`Self::search_words`] of the media keys and of those that give the machine or an application a command.
    fn command_search_words(self) -> Option<Entry> {
        Some(match self {
            Self::Mute => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "volume audio silence speaker",
            ),
            Self::VolumeDown => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "sound audio quieter speaker",
            ),
            Self::VolumeUp => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "sound audio louder speaker",
            ),
            Self::NextTrack | Self::PreviousTrack => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "media song music skip",
            ),
            Self::PlayPause => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "media song music stop",
            ),
            Self::Eject => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "media cd dvd",
            ),
            Self::MediaPlayer => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "music video open",
            ),
            Self::BrightnessDown => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "display dim darker",
            ),
            Self::BrightnessUp => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "display brighter",
            ),
            Self::KeyLightDown => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "backlight brightness dim",
            ),
            Self::KeyLightUp => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "backlight brightness",
            ),
            Self::Power => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "shut down turn off",
            ),
            Self::Sleep => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "suspend standby",
            ),
            Self::WakeUp => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "resume",
            ),
            Self::Calculator => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "math open",
            ),
            Self::Mail => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "email message open",
            ),
            Self::BrowserHome => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "internet open",
            ),
            Self::BrowserBack => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "internet previous page",
            ),
            Self::BrowserForward => tr(
                "@info:whatsthis words a search for this key also finds it by, with spaces between",
                "internet next page",
            ),
            _ => return None,
        })
    }
}

/// A physical layout's name in a list.
fn layout_entry(id: LayoutId) -> Entry {
    match id {
        LayoutId::Ansi => tr(
            "@item:inlistbox a physical keyboard layout",
            "ANSI, full size",
        ),
        LayoutId::Iso => tr(
            "@item:inlistbox a physical keyboard layout",
            "ISO, full size",
        ),
        LayoutId::Abnt2 => tr(
            "@item:inlistbox a physical keyboard layout",
            "ABNT2, full size",
        ),
        LayoutId::AnsiTkl => tr(
            "@item:inlistbox a physical keyboard layout",
            "ANSI, no numpad",
        ),
        LayoutId::IsoTkl => tr(
            "@item:inlistbox a physical keyboard layout",
            "ISO, no numpad",
        ),
        LayoutId::Abnt2Tkl => tr(
            "@item:inlistbox a physical keyboard layout",
            "ABNT2, no numpad",
        ),
        LayoutId::Ansi60 => tr(
            "@item:inlistbox a physical keyboard layout",
            "ANSI, compact, no function row",
        ),
        LayoutId::Iso60 => tr(
            "@item:inlistbox a physical keyboard layout",
            "ISO, compact, no function row",
        ),
        LayoutId::Abnt260 => tr(
            "@item:inlistbox a physical keyboard layout",
            "ABNT2, compact, no function row",
        ),
    }
}

impl Message {
    /// The messages that carry no value, which a frontend's page names by variant (the KDE frontend's `Words`).
    #[must_use]
    pub fn fixed() -> Vec<Self> {
        let mut fixed = vec![
            Self::AppTitle,
            Self::QuitUnapplied,
            Self::ChangesUnapplied,
            Self::ApplyChanges,
            Self::DiscardChanges,
            Self::KeepChanges,
            Self::RevertChanges,
            Self::EmergencyExit,
            Self::ChangesReverted,
            Self::ChangesReverting,
            Self::ApplyPending,
            Self::PagePresets,
            Self::GoPresets,
            Self::AddPreset,
            Self::NewPreset,
            Self::NewFromTemplate,
            Self::TemplatesTitle,
            Self::ApplyPreset,
            Self::DuplicatePreset,
            Self::RenamePreset,
            Self::DeletePreset,
            Self::PresetActive,
            Self::PresetKindApp,
            Self::PresetKindText,
            Self::PresetShown,
            Self::MoreActions,
            Self::RenameTitle,
            Self::LabelPresetName,
            Self::RenameButton,
            Self::DeleteTitle,
            Self::DeleteButton,
            Self::SelectTitle,
            Self::SelectDiscard,
            Self::PresetsEmpty,
            Self::NewTextPreset,
            Self::EditText,
            Self::TextEditorLabel,
            Self::TextCheck,
            Self::TextSave,
            Self::TextValid,
            Self::TextInvalid,
            Self::TextDangerTitle,
            Self::TextDangerConfirm,
            Self::ImportPreset,
            Self::ExportPreset,
            Self::ImportTitle,
            Self::ExportTitle,
            Self::FilterPresetFile,
            Self::FilterKbdFile,
            Self::ImportClashTitle,
            Self::ImportButton,
            Self::ConvertPreset,
            Self::ConvertTitle,
            Self::ConvertButton,
            Self::ConvertRefusedTitle,
            Self::ImportKeyboard,
            Self::ImportKeyboardTitle,
            Self::ChooseKeyboardFile,
            Self::KeyboardFileTitle,
            Self::FilterKeyboardFile,
            Self::LabelKeyboardName,
            Self::LabelKeyboardLayout,
            Self::KeyboardChooseIntro,
            Self::KeyboardAssignIntro,
            Self::NoKeyCode,
            Self::SaveKeyboard,
            Self::KeyboardSaved,
            Self::Start,
            Self::Restart,
            Self::Stop,
            Self::LabelKanata,
            Self::LabelLayer,
            Self::LabelWorking,
            Self::QuitTitle,
            Self::QuitButton,
            Self::ShowJournal,
            Self::PageKeyboard,
            Self::PageAbout,
            Self::PageSetup,
            Self::GoKeyboard,
            Self::GoAbout,
            Self::GoSetup,
            Self::UndoButton,
            Self::UndoTitle,
            Self::UndoQuestion,
            Self::UndoConfirm,
            Self::UndoDeleteData,
            Self::Quit,
            Self::CopyDiagnostics,
            Self::DiagnosticsCopied,
        ];
        fixed.extend(Self::fixed_from_layers());
        fixed.extend(Self::fixed_settings());
        fixed
    }

    /// The second part of [`Message::fixed`], from the layers of a preset on, in the same order.
    fn fixed_from_layers() -> Vec<Self> {
        vec![
            Self::Layers,
            Self::AddLayer,
            Self::RenameLayer,
            Self::MoveLayerLeft,
            Self::MoveLayerRight,
            Self::DeleteLayer,
            Self::AddLayerTitle,
            Self::RenameLayerTitle,
            Self::LayerNameField,
            Self::AddLayerConfirm,
            Self::RenameLayerConfirm,
            Self::DeleteLayerTitle,
            Self::DeleteLayerConfirm,
            Self::LayerNameEmpty,
            Self::LayerNotChanged,
            Self::ResetToDefault,
            Self::Close,
            Self::ResetShort,
            Self::SearchKeys,
            Self::NoKeyFound,
            Self::LabelKeyCategories,
            Self::CategoryTyping,
            Self::CategoryEditing,
            Self::CategoryFunction,
            Self::CategoryMedia,
            Self::CategorySystem,
            Self::MissingKey,
            Self::MissingModifier,
            Self::MissingStep,
            Self::MissingTaps,
            Self::MissingCharacter,
            Self::SectionKeys,
            Self::SectionMoreUses,
            Self::SectionLayers,
            Self::SectionMouse,
            Self::SectionOff,
            Self::ExplainKey,
            Self::ExplainKeyWithMods,
            Self::ExplainMacro,
            Self::ExplainUnicode,
            Self::ExplainTapHold,
            Self::ExplainTapDance,
            Self::ExplainOneShot,
            Self::ExplainCapsWord,
            Self::ExplainLayerWhileHeld,
            Self::ExplainLayerSwitch,
            Self::ExplainDisable,
            Self::LabelAction,
            Self::LabelOutputKey,
            Self::LabelModifiers,
            Self::LabelTargetLayer,
            Self::NoOutputKey,
            Self::PressIt,
            Self::PressItWaiting,
            Self::PressItNote,
            Self::ChecksIntro,
            Self::LabelPhysicalLayout,
            Self::CheckKanata,
            Self::CheckAccess,
            Self::CheckOthers,
            Self::CheckLayout,
            Self::CheckConfig,
            Self::ImportConfig,
            Self::UseBundledKanata,
            Self::SetUpAccess,
            Self::StopAndDisable,
            Self::UseThisLayout,
            Self::CheckAgain,
            Self::ChecksContinue,
            Self::CheckAccessReady,
            Self::CheckNoOthers,
            Self::CheckOthersPartial,
            Self::CheckLayoutGuessed,
        ]
    }

    fn fixed_settings() -> Vec<Self> {
        vec![
            Self::PageSettings,
            Self::PagePreferences,
            Self::GoPreferences,
            Self::LabelPort,
            Self::PortName,
            Self::FollowLayer,
            Self::LayerActive,
            Self::UseDefaultPort,
            Self::LabelKanataProgram,
            Self::BundledKanataChosen,
            Self::ChooseKanata,
            Self::ChooseKanataTitle,
            Self::StartAtLogin,
            Self::StartAtLoginHint,
            Self::AutostartPending,
            Self::AutostartRefused,
            Self::AutostartNoPortal,
            Self::AutostartTimedOut,
            Self::AutostartReason,
            Self::StartKanataAtLogin,
            Self::StartKanataAtLoginHint,
            Self::LoginUnitNoKanata,
            Self::ClaimsTitle,
            Self::ClaimsIntro,
            Self::ClaimKeyboard,
            Self::LabelKeyboardPreset,
            Self::LabelShownInstance,
            Self::InstanceStartAgain,
        ]
    }

    /// The message's words, before translation.
    #[must_use]
    // why: the catalog's source is one line per message, which scripts/i18n/extract.sh reads; splitting the table would only move it
    #[expect(
        clippy::too_many_lines,
        reason = "a table of the messages, one arm each"
    )]
    pub fn entry(&self) -> Entry {
        match self {
            Self::AppTitle => tr("@title:window the name of the app", "Kanata"),
            Self::Start => tr("@action:button start kanata", "_Start"),
            Self::Restart => tr("@action:button start kanata again, it already runs", "_Restart"),
            Self::Stop => tr("@action:button stop kanata", "S_top"),
            Self::LabelKanata => tr("@label:state the state of kanata", "kanata"),
            Self::LabelLayer => tr("@label:state the layer kanata is on", "Layer"),
            Self::LabelWorking => tr("@label:state a start or stop is under way", "Working"),
            Self::JournalTitle { count } => trn(
                "@title:group the last lines of kanata's journal",
                "Last journal line",
                "Last {count} journal lines",
                *count,
            ),
            Self::QuitTitle => tr("@title:window the question before quitting", "Quit Kanata?"),
            Self::QuitButton => tr("@action:button quit the app, kanata stays as it is", "_Quit"),
            Self::Cancel => tr("@action:button close the question and change nothing", "_Cancel"),
            Self::Close => tr("@action:button close the dialog", "_Close"),
            Self::MainMenu => tr("@info:tooltip the button that opens the window's main menu", "Main menu"),
            Self::PresetMenu => tr("@info:tooltip the button that opens a preset's menu: copy, export, rename, delete", "Preset menu"),
            Self::ShowJournal => tr("@action:button show the last lines of kanata's journal", "Show _journal"),
            Self::PageKeyboard => tr("@title the main page: kanata's layer and keyboard", "Keyboard"),
            Self::PageAbout => tr("@title the page about the app", "About Kanata"),
            Self::GoKeyboard => tr("@action:inmenu go to the main page", "_Keyboard"),
            Self::GoAbout => tr("@action:inmenu go to the page about the app", "_About Kanata"),
            Self::Quit => tr("@action:inmenu quit the app", "_Quit"),
            Self::AppDescription => tr("@info what the app does, under its name", "Remap the keyboard with kanata"),
            Self::AboutAuthor => tr("@item what a person did for the app", "Author"),
            Self::AboutKanataCredit => tr("@item what kanata's author did for the app", "Author of kanata, which the app drives"),
            Self::QuitKeepsRunning => tr(
                "@info the app quits and kanata keeps running",
                "kanata keeps remapping the keyboard after the app quits. Stop it first to get the keyboard back as it was.",
            ),
            Self::QuitMayKeepRunning => tr(
                "@info the app quits and kanata may keep running",
                "kanata may keep remapping the keyboard after the app quits.",
            ),
            Self::QuitUnapplied => tr(
                "@info the app quits while the preset has changes that are not applied",
                "The changes that are not applied are lost when the app quits.",
            ),
            Self::ChangesUnapplied => tr("@info:status the preset has changes kanata does not run yet", "The preset has changes that are not applied."),
            Self::ApplyChanges => tr("@action:button make kanata run the changed preset", "_Apply"),
            Self::DiscardChanges => tr("@action:button drop the changes that are not applied", "_Discard"),
            Self::KeepChanges => tr("@action:button keep the change kanata runs on trial", "_Keep"),
            Self::RevertChanges => tr("@action:button go back to the config that ran before the change", "_Revert"),
            Self::KeepQuestion { count } => trn(
                "@info the question while a change runs on trial; {count} is the number of seconds left",
                "Keep these changes? Reverting in {count} second.",
                "Keep these changes? Reverting in {count} seconds.",
                *count,
            ),
            Self::EmergencyExit => tr(
                "@info kanata's way out when the keyboard does not work; the key names are the physical keys",
                "If the keyboard does not work, press Left Ctrl, Space and Esc together: kanata stops.",
            ),
            Self::ChangesReverted => tr("@info:status the change was taken back", "The changes were reverted."),
            Self::ChangesReverting => tr("@info:status Keep came too late", "The changes are being reverted."),
            Self::ApplyPending => tr(
                "@info:status why an apply was refused",
                "Keep or revert the last changes before applying again.",
            ),
            Self::ApplyReverted { detail } => tr(
                "@info:status kanata did not run the changes; {detail} says why",
                "kanata did not run the changes, so they were reverted: {detail}",
            )
            .with("detail", detail),
            Self::ApplyRevertFailed { detail } => tr(
                "@info:status the revert countdown failed; {detail} is the system's own message",
                "The revert failed: {detail}",
            )
            .with("detail", detail),
            Self::KeepFailed { detail } => tr(
                "@info:status the changes could not be kept; {detail} is the system's own message",
                "The changes could not be kept: {detail}",
            )
            .with("detail", detail),
            Self::KeepRefused { detail } => tr(
                "@info:status Keep was refused; {detail} says why",
                "The changes stay on trial: {detail}",
            )
            .with("detail", detail),
            Self::PagePresets => tr("@title the page of the list of presets", "Presets"),
            Self::GoPresets => tr("@action:inmenu go to the page of the list of presets", "_Presets"),
            Self::AddPreset => tr("@action:button open the choice of what a new preset starts from", "_Add preset"),
            Self::NewPreset => tr("@action:button make a new preset that passes every key through", "_New preset"),
            Self::PresetNewName => tr("@item the name a new preset is given; a number is added when it is taken", "New preset"),
            Self::NewFromTemplate => tr("@action:button make a new preset from a template, which asks which", "New from _template…"),
            Self::TemplatesTitle => tr("@title:window the dialog that lists the templates a new preset can start from", "New preset from a template"),
            Self::TemplateCapsEscCtrl => tr("@item a template of a new preset, and the name the preset is given; Esc and Ctrl are keys", "Caps as Esc and Ctrl"),
            Self::TemplateCapsEscCtrlAbout => tr(
                "@info what the template of Caps as Esc and Ctrl does; Esc and Ctrl are keys",
                "Caps Lock is Esc when tapped and Ctrl when held.",
            ),
            Self::TemplateHomeRowMods => tr("@item a template of a new preset, and the name the preset is given; the keys of the home row are modifiers when held", "Home-row mods"),
            Self::TemplateHomeRowModsAbout => tr(
                "@info what the template of the home row modifiers does and what it costs; Meta, Alt, Ctrl and Shift are keys",
                "A S D F and J K L ; are Meta, Alt, Ctrl and Shift when held, mirrored on both hands. Fast typing can misfire with this variant.",
            ),
            Self::TemplateSwapCapsEsc => tr("@item a template of a new preset, and the name the preset is given; Esc and Caps are keys", "Caps and Esc swapped"),
            Self::TemplateSwapCapsEscAbout => tr(
                "@info what the template of the swapped Caps Lock and Esc does; the capital letters are keys",
                "Caps Lock is Esc, and Esc is Caps Lock.",
            ),
            Self::TemplateCapsWord => tr("@item a template of a new preset, and the name the preset is given; Caps Lock is a key; caps word is the action of the same name", "Caps word on Caps Lock"),
            Self::TemplateCapsWordAbout => tr(
                "@info what the template of the caps word does; the capital letters are keys",
                "Caps Lock puts only the word you type next in capitals. Press it again to stop earlier.",
            ),
            Self::TemplateOneShotShift => tr("@item a template of a new preset, and the name the preset is given; Shift is a key; one-shot is the action of the same name", "One-shot Shift"),
            Self::TemplateOneShotShiftAbout => tr(
                "@info what the template of the one-shot Shift does; the capital letters are keys",
                "Tap Shift and it applies to the next key only. Held, it is Shift as usual.",
            ),
            Self::TemplateNavigationLayer => tr("@item a template of a new preset, and the name the preset is given; the layer has the arrows", "Navigation layer"),
            Self::TemplateNavigationLayerAbout => tr(
                "@info what the template of the navigation layer does; H J K L and Caps Lock are keys",
                "Hold Caps Lock for the arrows on H J K L.",
            ),
            Self::TemplateSpaceLayer => tr("@item a template of a new preset, and the name the preset is given; Space is the space bar", "Space layer"),
            Self::TemplateSpaceLayerAbout => tr(
                "@info what the template of the space layer does; the capital letters are keys",
                "Hold Space for the arrows on I J K L, Home, End, Page Up and Page Down around them, and F1 to F12 on the number row.",
            ),
            Self::TemplateNumbersLayer => tr("@item a template of a new preset, and the name the preset is given; the layer has the digits", "Numbers layer"),
            Self::TemplateNumbersLayerAbout => tr(
                "@info what the template of the numbers layer does; the capital letters are keys",
                "Hold Tab for a numpad under the right hand: 7 8 9 on U I O, 4 5 6 on J K L, 1 2 3 below them and 0 on Space.",
            ),
            Self::PresetCopyName { name } => tr(
                "@item the name a copy of a preset is given; {name} is the preset's name, a number is added when it is taken",
                "Copy of {name}",
            )
            .with("name", name),
            Self::ApplyPreset => tr("@action:button make this preset the one kanata runs", "_Apply"),
            Self::DuplicatePreset => tr("@action:button make a copy of the preset", "D_uplicate"),
            Self::RenamePreset => tr("@action:button give the preset another name", "_Rename…"),
            Self::DeletePreset => tr("@action:button delete the preset; asks first", "_Delete…"),
            Self::PresetActive => tr("@info:status the mark of the preset kanata runs", "Active"),
            Self::PresetKindApp => tr("@info:status a preset made in the app, key by key", "App preset"),
            Self::PresetKindText => tr("@info:status a preset written as a kanata config", "Text preset"),
            Self::PresetShown => tr("@info:status the preset the Keyboard page shows", "Shown on the Keyboard page"),
            Self::MoreActions => tr("@info:tooltip the button that opens the menu of a row's or a layer's other actions", "More actions"),
            Self::PresetTooNew => tr(
                "@info:status a preset this app cannot read, made by a newer one",
                "Made by a newer version of the app",
            ),
            Self::PresetUnreadable { reason } => tr(
                "@info:status a preset this app cannot read; {reason} is the parser's or the system's message",
                "Cannot be read: {reason}",
            )
            .with("reason", reason),
            Self::RenameTitle => tr("@title:window the dialog that renames a preset", "Rename preset"),
            Self::LabelPresetName => tr("@label:textbox a preset's name", "_Name"),
            Self::RenameButton => tr("@action:button confirm the new name of the preset", "_Rename"),
            Self::DeleteTitle => tr("@title:window the question before a preset is deleted", "Delete preset?"),
            Self::DeleteQuestion { name } => tr(
                "@info the question before a preset is deleted; {name} is the preset's name",
                "{name} is deleted with its file. This cannot be undone.",
            )
            .with("name", name),
            Self::DeleteButton => tr("@action:button confirm that the preset is deleted", "_Delete"),
            Self::SelectTitle => tr(
                "@title:window the question before another preset is shown while this one has changes that are not applied",
                "Discard changes?",
            ),
            Self::SelectQuestion { name } => tr(
                "@info the question before another preset is shown; {name} is that preset's name",
                "The changes that are not applied are lost when {name} is shown.",
            )
            .with("name", name),
            Self::SelectDiscard => tr("@action:button drop the changes and show the other preset", "_Discard and show"),
            Self::PresetNotFound { name } => tr(
                "@info:status a preset is not there any more; {name} is its name",
                "There is no preset named {name}.",
            )
            .with("name", name),
            Self::PresetNameInvalid { name } => tr(
                "@info:status a name a preset cannot have; {name} is the name typed",
                "{name} cannot be a preset's name: it must not be empty, start with a dot, start or end with a space, or hold a slash.",
            )
            .with("name", name),
            Self::PresetNameTaken { name } => tr(
                "@info:status the name is another preset's; {name} is the name",
                "A preset named {name} already exists.",
            )
            .with("name", name),
            Self::PresetDeleteActive { name } => tr(
                "@info:status why the preset was not deleted; {name} is its name",
                "{name} is the active preset, so it cannot be deleted.",
            )
            .with("name", name),
            Self::PresetDeleteLast => tr("@info:status why the preset was not deleted", "The last preset cannot be deleted."),
            Self::PresetUnusable { name } => tr(
                "@info:status why the preset cannot be shown or copied; {name} is its name",
                "This app cannot read {name}.",
            )
            .with("name", name),
            Self::PresetNotKept { name } => tr(
                "@info:status why the tray cannot run the preset; {name} is its name",
                "{name} was never kept, so run it from the window first.",
            )
            .with("name", name),
            Self::PresetsLocked => tr(
                "@info:status why the list of presets cannot change now",
                "Keep or revert the last changes first.",
            ),
            Self::ImportPreset => tr(
                "@action:button choose a file to make a preset of",
                "_Import…",
            ),
            Self::ExportPreset => tr(
                "@action:button write the preset to a file",
                "E_xport…",
            ),
            Self::ImportTitle => tr(
                "@title:window the dialog that picks the file to import",
                "Import preset",
            ),
            Self::ExportTitle => tr(
                "@title:window the dialog that picks where a preset is written",
                "Export preset",
            ),
            Self::FilterPresetFile => tr(
                "@item file filter of the import and export dialogs: a preset",
                "Preset (*.json)",
            ),
            Self::FilterKbdFile => tr(
                "@item file filter of the import and export dialogs: kanata's config",
                "kanata config (*.kbd)",
            ),
            Self::ImportClashTitle => tr(
                "@title:window the name of an imported preset is already used",
                "Name already used",
            ),
            Self::ImportClashQuestion { name } => tr(
                "@info an imported preset has another's name; {name} is that name",
                "A preset named {name} already exists. Choose another name:",
            )
            .with("name", name),
            Self::ImportKeyboard => tr(
                "@action:button choose a keyboard layout file to add to the physical layouts",
                "Import keyboard…",
            ),
            Self::ImportKeyboardTitle => tr(
                "@title:window the dialog that imports a keyboard geometry",
                "Import a keyboard",
            ),
            Self::ChooseKeyboardFile => tr(
                "@action:button choose the file to import a keyboard from",
                "Choose file…",
            ),
            Self::KeyboardFileTitle => tr(
                "@title:window the dialog that picks the keyboard file",
                "Choose a keyboard layout file",
            ),
            Self::FilterKeyboardFile => tr(
                "@item file filter of the keyboard import dialog",
                "Keyboard layout (*.json)",
            ),
            Self::LabelKeyboardName => tr(
                "@label:textbox the name of an imported keyboard",
                "Name",
            ),
            Self::LabelKeyboardLayout => tr(
                "@label:listbox the layout of a QMK file that has several",
                "Layout in the file",
            ),
            Self::KeyboardChooseIntro => tr(
                "@info the first step of the keyboard import",
                "Choose a keyboard-layout-editor file or a QMK info.json. It has the keys' positions; the next step gives each key its code.",
            ),
            Self::KeyboardAssignIntro => tr(
                "@info the second step of the keyboard import",
                "Pick the key code each key sends. Keys whose legend names the key are filled in; check them and pick the rest. Every key needs a different code.",
            ),
            Self::NoKeyCode => tr(
                "@item:inlistbox no key code is picked for a key",
                "None",
            ),
            Self::SaveKeyboard => tr(
                "@action:button save the imported keyboard",
                "Save",
            ),
            Self::KeyboardSaved => tr(
                "@info:status the imported keyboard was saved",
                "Saved. Pick it as the physical layout in the settings.",
            ),
            Self::ImportButton => tr(
                "@action:button import the preset under the name typed",
                "_Import",
            ),
            Self::PresetImported { name } => tr(
                "@info:status a preset was imported; {name} is its name",
                "Imported {name}.",
            )
            .with("name", name),
            Self::PresetExported { name, path } => tr(
                "@info:status preset exported; {name} is its name, {path} the file",
                "Exported {name} to {path}.",
            )
            .with("name", name).with("path", path),
            Self::ImportTooBig => tr(
                "@info:status why a file was not imported",
                "The file is too large to be a preset.",
            ),
            Self::ImportTooNew { found } => tr(
                "@info:status why a file was not imported; {found} is its format",
                "A newer app made this preset (format {found}); it cannot be imported.",
            )
            .with("found", found),
            Self::ImportInvalid { reason } => tr(
                "@info:status why a file was not imported; {reason} says why",
                "The file is not a preset this app can read: {reason}",
            )
            .with("reason", reason),
            Self::ImportInclude => tr(
                "@info:status why a file was not imported",
                "The file includes other files; paste their text into it first.",
            ),
            Self::ExportKind { name } => tr(
                "@info:status why a preset was not exported; {name} is its name",
                "{name} is a text preset: it exports only as a .kbd file.",
            )
            .with("name", name),
            Self::ExportInStore => tr(
                "@info:status why a preset was not exported",
                "Choose a place outside the presets folder.",
            ),
            Self::ConvertPreset => tr(
                "@action:button turn a text preset into an app preset",
                "_Convert to app preset…",
            ),
            Self::ConvertTitle => tr(
                "@title:window the dialog that asks before a text preset is converted",
                "Convert to app preset",
            ),
            Self::ConvertQuestion { name } => tr(
                "@info the question before a text preset is converted; {name} is its name",
                "Make an app preset from the text preset {name}? The text preset stays as it is. The app preset keeps only what the visual editor can hold: names of aliases, comments and the layout of the text are lost.",
            )
            .with("name", name),
            Self::ConvertButton => tr(
                "@action:button convert the text preset to an app preset",
                "_Convert",
            ),
            Self::PresetConverted { from, name } => tr(
                "@info:status a text preset was converted; {from} is its name, {name} the new app preset's",
                "Converted {from} to the app preset {name}.",
            )
            .with("from", from)
            .with("name", name),
            Self::ConvertRefusedTitle => tr(
                "@title:window the dialog that says why a text preset cannot be converted",
                "Cannot convert",
            ),
            Self::ConvertRefusedIntro { name } => tr(
                "@info over the list of what blocks a conversion; {name} is the text preset",
                "{name} cannot become an app preset: the visual editor has no place for what follows. Keep it as a text preset.",
            )
            .with("name", name),
            Self::ConvertInvalid { reason } => tr(
                "@info one reason a text cannot be converted; {reason} is kanata's own message",
                "kanata does not accept the text: {reason}",
            )
            .with("reason", reason),
            Self::ConvertForm { form } => tr(
                "@info one reason a text cannot be converted; {form} is kanata's word for a part of a config",
                "It has {form}, which an app preset cannot hold.",
            )
            .with("form", form),
            Self::ConvertOption { option } => tr(
                "@info one reason a text cannot be converted; {option} is kanata's name of a defcfg option",
                "It sets the option {option}, which an app preset cannot hold.",
            )
            .with("option", option),
            Self::ConvertKey { key } => tr(
                "@info one reason a text cannot be converted; {key} is kanata's name of a key",
                "It maps the key {key}, which the keyboard layout does not have.",
            )
            .with("key", key),
            Self::ConvertAction { what, layer, key } => tr(
                "@info one reason a text cannot be converted; {what} is kanata's word for an action, {layer} a layer's name and {key} kanata's name of a key",
                "It has {what} on the key {key} of the layer {layer}, which an app preset cannot hold.",
            )
            .with("what", what)
            .with("layer", layer)
            .with("key", key),
            Self::GeometryUnreadable { reason } => tr(
                "@info:status why a keyboard geometry was not imported; {reason} says what is wrong with the file",
                "This is not a keyboard-layout-editor file or a QMK info.json: {reason}.",
            )
            .with("reason", reason),
            Self::GeometryNoKeys => tr(
                "@info:status why a keyboard geometry was not imported",
                "The file has no keys.",
            ),
            Self::GeometryChooseLayout { available } => tr(
                "@info:status a QMK file holds several layouts; {available} lists their names",
                "The file has several layouts: {available}. Pick one.",
            )
            .with("available", available),
            Self::GeometryNoSuchLayout { name, available } => tr(
                "@info:status a QMK file has no layout of the chosen name; {name} is it, {available} lists the names it has",
                "The file has no layout called {name}; it has {available}.",
            )
            .with("name", name)
            .with("available", available),
            Self::GeometryNameEmpty => tr(
                "@info:status why a keyboard geometry was not saved",
                "Give the keyboard a name with at least one letter or digit.",
            ),
            Self::GeometryUnassigned { keys } => tr(
                "@info:status why a keyboard geometry was not saved; {keys} lists the keys with no key code, by their place in the file and their legend",
                "These keys have no key code yet: {keys}.",
            )
            .with("keys", keys),
            Self::GeometryDoubled { keys } => tr(
                "@info:status why a keyboard geometry was not saved; {keys} lists each kanata key name used twice with the keys that share it",
                "A key code is on more than one key: {keys}.",
            )
            .with("keys", keys),
            Self::GeometryNoName { key, code } => tr(
                "@info:status why a keyboard geometry was not saved; {key} is a key, {code} its key code",
                "{key} has key code {code}, which kanata has no name for.",
            )
            .with("key", key)
            .with("code", code),
            Self::GeometryBadSize { key } => tr(
                "@info:status why a keyboard geometry was not saved; {key} is a key",
                "{key} has no width or no height.",
            )
            .with("key", key),
            Self::GeometryOverlap { a, b } => tr(
                "@info:status why a keyboard geometry was not saved; {a} and {b} are two keys",
                "{a} and {b} overlap.",
            )
            .with("a", a)
            .with("b", b),
            Self::GeometryNameTaken { name } => tr(
                "@info:status why a keyboard geometry was not saved; {name} is the name given",
                "A keyboard named {name} is already saved. Give this one another name.",
            )
            .with("name", name),
            Self::GeometryTemplateKeys { keys } => tr(
                "@info:status why a preset was not made from a template on an imported keyboard; {keys} lists the kanata names of the keys the keyboard lacks",
                "The template needs keys this keyboard does not have: {keys}.",
            )
            .with("keys", keys),
            Self::GeometryUnwritable { reason } => tr(
                "@info:status why a keyboard geometry was not saved; {reason} is the system's message",
                "The keyboard cannot be saved: {reason}.",
            )
            .with("reason", reason),
            Self::GeometryInvalid { reason } => tr(
                "@info:status why a keyboard geometry was not saved; {reason} is the check's message",
                "The layout is not valid: {reason}.",
            )
            .with("reason", reason),
            Self::PresetsEmpty => tr(
                "@info the page of the presets while there is none; New preset is the page's button",
                "No presets yet. The first start of kanata makes the default one, and New preset makes another.",
            ),
            Self::NewTextPreset => tr("@action:button make a new preset written as text", "New _text preset"),
            Self::EditText => tr("@action:button edit the text of a text preset", "_Edit text…"),
            Self::TextEditorLabel => tr("@label:textbox the config of a text preset", "Config text"),
            Self::TextCheck => tr("@action:button check the text with kanata", "_Check"),
            Self::TextSave => tr("@action:button save the text of a text preset", "_Save"),
            Self::TextValid => tr("@info:status the text passed kanata's check", "kanata accepts this config."),
            Self::TextInvalid => tr("@info:status kanata refused the text; its words follow", "kanata does not accept this config:"),
            Self::TextPresetNewName => tr("@item the name a new text preset is given", "New text preset"),
            Self::TextEditorTitle { name } => tr("@title:window editing a text preset; {name} is its name", "Edit {name}")
                .with("name", name),
            Self::TextSaved { name } => tr("@info:status a text preset was saved; {name} is its name", "Saved {name}.")
                .with("name", name),
            Self::TextDanger { words } => tr(
                "@info the text runs programs; {words} is what it uses",
                "This text uses {words}. The bundled kanata is built without cmd, so it runs only with a kanata of your own, chosen in the settings.",
            )
            .with("words", words),
            Self::TextUnchecked { detail } => tr("@info:status kanata could not check; {detail} says why", "kanata could not check the text: {detail}")
                .with("detail", detail),
            Self::PresetNotText { name } => tr("@info:status why a preset has no text; {name} is its name", "{name} is not a text preset.")
                .with("name", name),
            Self::TextTooBig => tr("@info:status why a text was not opened or saved", "The text is too large for a preset."),
            Self::LayerTextTitle { name } => tr("@title:group the config of the active layer; {name} is its name", "Config of layer {name}")
                .with("name", name),
            Self::TextDangerTitle => tr("@title:window the question before a text that runs programs", "Run a text that uses cmd?"),
            Self::TextDangerConfirm => tr("@action:button run the text that uses cmd", "_Run anyway"),
            Self::TextDangerQuestion { name, words } => tr(
                "@info the question before a text runs programs; {name} is the preset, {words} what it uses",
                "{name} uses {words}, which can run programs as you on the kanata you chose. Run it?",
            )
            .with("name", name)
            .with("words", words),
            Self::NoLayer => tr("@item no layer is active", "—"),
            Self::LayerName { name } => tr("@item the active layer, named by the user's config", "{name}").with("name", name),
            Self::CopyDiagnostics => tr("@action:inmenu copy the diagnostic report to the clipboard", "Copy _diagnostics"),
            Self::DiagnosticsCopied => tr("@info the diagnostic report is on the clipboard", "Diagnostic information copied"),
            Self::DiagTitle => tr("@info the first line of the diagnostic report", "kanata-gui diagnostic information"),
            Self::DiagApp { version } => tr("@info a line of the diagnostic report: the app's version", "App: kanata-gui {version}")
                .with("version", version),
            Self::DiagFlatpak => tr("@info a line of the diagnostic report: the app runs in a Flatpak", "Runs in: a Flatpak"),
            Self::DiagNoSandbox => tr("@info a line of the diagnostic report: the app runs in no sandbox", "Runs in: no sandbox"),
            Self::DiagKanata { state } => tr(
                "@info a line of the diagnostic report: the kanata program the app found; {state} says which",
                "kanata: {state}",
            )
            .with("state", state),
            Self::DiagKanataFound { path, version } => tr(
                "@info the kanata program the app found, in the diagnostic report; {path} is a file, {version} its version",
                "{path}, version {version}",
            )
            .with("path", path)
            .with("version", version),
            Self::DiagKanataSearching => tr("@info the search for the kanata program has not ended, in the diagnostic report", "still looking"),
            Self::DiagUnit { state } => tr("@info a line of the diagnostic report: the state of kanata's unit", "Unit: {state}")
                .with("state", state),
            Self::DiagFailure { reason } => tr("@info a line of the diagnostic report: why the unit failed", "Why it failed: {reason}")
                .with("reason", reason),
            Self::DiagLink { state } => tr("@info a line of the diagnostic report: the app's link to kanata", "Connection: {state}")
                .with("state", state),
            Self::DiagLayer { layer } => tr("@info a line of the diagnostic report: the active layer", "Layer: {layer}")
                .with("layer", layer),
            Self::DiagAccess { state } => tr(
                "@info a line of the diagnostic report: whether this login session can use the keyboards for kanata",
                "Keyboard access: {state}",
            )
            .with("state", state),
            Self::DiagAccessReady => tr("@info the keyboard access is in order, in the diagnostic report", "ready"),
            Self::DiagPreset { name } => tr("@info a line of the diagnostic report: the active preset", "Active preset: {name}")
                .with("name", name),
            Self::DiagNone => tr("@info there is none, in the diagnostic report", "none"),
            Self::DiagDefault => tr("@info the setting is not set and the default applies, in the diagnostic report", "default"),
            Self::DiagSettings { port, kanata, layout } => tr(
                "@info a line of the diagnostic report: the settings; {port} is a TCP port, {kanata} a file and {layout} a physical keyboard layout",
                "Settings: port {port}, kanata {kanata}, keyboard layout {layout}",
            )
            .with("port", port)
            .with("kanata", kanata)
            .with("layout", layout),
            Self::DiagLayoutSource { source } => tr(
                "@info a line of the diagnostic report: where the key labels come from",
                "Key labels from: {source}",
            )
            .with("source", source),
            Self::DiagSourceKde => tr("@info where the key labels come from: KDE's keyboard layout", "KDE"),
            Self::DiagSourceGnome => tr("@info where the key labels come from: GNOME's input sources", "GNOME"),
            Self::DiagSourceSystem => tr("@info where the key labels come from: the system's default keymap", "the system's default keymap"),
            Self::DiagSourceFallback => tr("@info where the key labels come from: nothing answered", "nothing, the US layout"),
            Self::UnitUnknown => tr("@info:status kanata's unit is not known yet", "Checking…"),
            Self::UnitUnreachable => tr("@info:status systemd does not answer", "systemd cannot be reached"),
            Self::UnitNotInstalled => tr("@info:status kanata's unit does not exist yet", "Never started"),
            Self::UnitBroken => tr("@info:status systemd cannot use kanata's unit", "The unit cannot be used"),
            Self::UnitStarting => tr("@info:status kanata's unit is starting", "Starting"),
            Self::UnitRunning => tr("@info:status kanata's unit runs", "Running"),
            Self::UnitStopping => tr("@info:status kanata's unit is stopping", "Stopping"),
            Self::UnitStopped => tr("@info:status kanata's unit does not run", "Stopped"),
            Self::UnitFailed => tr("@info:status kanata's unit failed", "Failed"),
            Self::LinkOff => tr("@info:status the app has no link to kanata", "Not connected"),
            Self::LinkConnecting => tr("@info:status the app is making its link to kanata", "Connecting…"),
            Self::LinkConnected { version } => tr(
                "@info:status the app is linked to kanata; {version} is kanata's version",
                "Connected to kanata {version}",
            )
            .with("version", version),
            Self::LinkLost => tr("@info:status the link to kanata broke", "Lost, reconnecting…"),
            Self::LinkTooOld { version } => tr(
                "@info:status a kanata the app does not support answers; {version} is its version",
                "kanata {version} is not supported",
            )
            .with("version", version),
            Self::LinkForeign => tr(
                "@info:status something else than kanata answers on kanata's port",
                "Another program uses kanata's port",
            ),
            Self::FailStartLimit => tr(
                "@info:status why the unit failed",
                "kanata failed repeatedly and systemd stopped restarting it",
            ),
            Self::FailExit => tr("@info:status why the unit failed", "kanata exited with an error"),
            Self::FailSignal => tr("@info:status why the unit failed", "kanata was killed by a signal"),
            Self::FailTimeout => tr("@info:status why the unit failed", "kanata did not become ready in time"),
            Self::FailResources => tr("@info:status why the unit failed", "systemd could not start kanata (resources)"),
            Self::FailOther => tr("@info:status why the unit failed", "kanata failed"),
            Self::NoPreset => tr("@info:status why a start failed", "No preset can be read"),
            Self::CheckRefused { diagnostics } => tr(
                "@info:status why a start failed; {diagnostics} is what kanata printed",
                "kanata refused the config:\n{diagnostics}",
            )
            .with("diagnostics", diagnostics),
            Self::PortTaken { port } => tr(
                "@info:status why a start failed; {port} is a TCP port",
                "Another program listens on port {port}; choose another port",
            )
            .with("port", port),
            Self::TooOld { version } => tr(
                "@info:status why a start failed; {version} is kanata's version",
                "kanata {version} is not supported; kanata was stopped",
            )
            .with("version", version),
            Self::TooOldUnknown => tr(
                "@info:status why a start failed",
                "What listens on kanata's port is not a supported kanata; kanata was stopped",
            ),
            Self::ReloadRefused { detail } => tr(
                "@info:status why an apply failed; {detail} is kanata's own message",
                "kanata kept its previous configuration: {detail}",
            )
            .with("detail", detail),
            Self::NoAnswer { status } => tr(
                "@info:status why a start failed; {status} is the state of kanata's unit",
                "kanata did not answer on its port (unit: {status})",
            )
            .with("status", status),
            Self::StoreFailed { detail } => tr(
                "@info:status why a start failed; {detail} is the system's own message",
                "The presets cannot be used: {detail}",
            )
            .with("detail", detail),
            Self::GenerateFailed { detail } => tr(
                "@info:status why a start failed; {detail} says what in the preset is wrong",
                "The preset cannot be turned into a config: {detail}",
            )
            .with("detail", detail),
            Self::IoFailed { detail } => tr(
                "@info:status why a start failed; {detail} is the system's own message",
                "A file or a program failed: {detail}",
            )
            .with("detail", detail),
            Self::SystemdFailed { detail } => tr(
                "@info:status why a start or a stop failed; {detail} is systemd's own message",
                "systemd failed: {detail}",
            )
            .with("detail", detail),
            Self::SystemdUnreachable { detail } => tr(
                "@info:status systemd does not answer; {detail} is the system's own message",
                "systemd cannot be reached: {detail}",
            )
            .with("detail", detail),
            Self::UnitFileNotWritten { detail } => tr(
                "@info:status why a start failed; {detail} is the system's own message",
                "The unit file cannot be written: {detail}",
            )
            .with("detail", detail),
            Self::LogOutAndBackIn { group } => tr(
                "@info:status why a start failed; {group} is a group of the system",
                "You were added to the {group} group, but this session started before that: log out and back in, then start kanata",
            )
            .with("group", group),
            Self::StartFailed { message } => tr(
                "@info:status why a start failed; {message} is systemd's own message",
                "kanata did not start: {message}",
            )
            .with("message", message),
            Self::KanataNotFound => tr(
                "@info:status why a start failed",
                "kanata was not found on PATH or in ~/.cargo/bin",
            ),
            Self::KanataNoTcpServer { path } => tr(
                "@info:status why a start failed; {path} is a file",
                "{path} was built without its TCP server, which the app needs",
            )
            .with("path", path),
            Self::KanataTooOld { path, version, minimum } => tr(
                "@info:status why a start failed; {path} is a file, the others kanata versions",
                "{path} is kanata {version}; the app needs {minimum} or newer",
            )
            .with("path", path)
            .with("version", version)
            .with("minimum", minimum),
            Self::KanataBroken { path, reason } => tr(
                "@info:status why a start failed; {path} is a file, {reason} the system's own message",
                "{path} does not run: {reason}",
            )
            .with("path", path)
            .with("reason", reason),
            Self::InstallBroken => tr(
                "@info:status the package's own kanata cannot be used and no other was found",
                "The installation is broken: the kanata that comes with the app cannot be used. Reinstall the app's package.",
            ),
            Self::KanataInstead { path } => tr(
                "@info:status a notice; {path} is a file; the kanata that comes with the app cannot be used",
                "The kanata that comes with the app cannot be used, so the app uses the one at {path}. Reinstall the app's package to use its own.",
            )
            .with("path", path),
            Self::BundledMissing { path } => tr(
                "@info:status why the kanata that comes with the app cannot be used; {path} is a file",
                "{path} is missing or cannot be run",
            )
            .with("path", path),
            Self::BundledTooOld { path, version, minimum } => tr(
                "@info:status why the kanata that comes with the app cannot be used; {path} is a file, the others kanata versions",
                "{path} is kanata {version}; the app needs {minimum} or newer",
            )
            .with("path", path)
            .with("version", version)
            .with("minimum", minimum),
            Self::BundledBroken { path, reason } => tr(
                "@info:status why the kanata that comes with the app cannot be used; {path} is a file, {reason} the system's own message",
                "{path} does not run: {reason}",
            )
            .with("path", path)
            .with("reason", reason),
            Self::LayoutSystemDefault => tr(
                "@info:status where the key labels come from: the desktop does not report its keyboard layout",
                "Your desktop does not report its keyboard layout, so the keys are labeled with the system's default layout.",
            ),
            Self::LayoutFallback => tr(
                "@info:status where the key labels come from: no keyboard layout was found",
                "No keyboard layout was found, so the keys are labeled for the US layout.",
            ),
            Self::JournalOnHost { command } => tr(
                "@info:status the journal cannot be read from a Flatpak; {command} is a command to run on the host",
                "The journal is not available in a Flatpak. On the host, run: {command}",
            )
            .with("command", command),
            Self::SetupOnHost { commands } => tr(
                "@info:status a Flatpak cannot set up keyboard access; {commands} are shell commands, one per line",
                "A Flatpak cannot set up keyboard access. Run these commands on the host, then log out and back in:\n{commands}",
            )
            .with("commands", commands),
            Self::AccessNeeded => tr(
                "@info what the keyboard access is, before the user asks for it",
                "kanata needs your account in the input and uinput groups. A member of input can read every keystroke, and a member of uinput can type as a keyboard. Setting this up asks for an administrator's password",
            ),
            Self::AccessNeedsRelogin => tr(
                "@info:status the user is in the groups, but the session predates it",
                "Your account is in the input and uinput groups. Log out and back in for this session to use them",
            ),
            Self::SetupAdded => tr(
                "@info:status the setup added the user to the groups",
                "Your account is in the input and uinput groups now. Log out and back in, then start kanata",
            ),
            Self::PageSetup => tr("@title the page of what kanata needs to run: the checks, the keyboard access and its undo", "Setup"),
            Self::GoSetup => tr("@action:inmenu go to the page of what kanata needs to run", "_Setup"),
            Self::UndoButton => tr("@action:button open the question before undoing the setup", "_Undo the setup…"),
            Self::UndoTitle => tr("@title:window the question before undoing the setup", "Undo the setup?"),
            Self::UndoQuestion => tr(
                "@info what undoing the setup does, in the question before it",
                "This stops kanata and removes its service from your account, then takes your account out of the input and uinput groups, which asks for an administrator's password. The groups apply until you log out, so log out and back in afterwards. The program files, the udev rule and the uinput group belong to the package kanata-gui-common, and uninstalling it removes them. Your presets and settings are kept unless you choose to delete them.",
            ),
            Self::UndoConfirm => tr("@action:button confirm undoing the setup", "_Undo the setup"),
            Self::UndoDeleteData => tr("@option:check also delete the user's presets and settings when undoing the setup", "Also delete my presets and settings"),
            Self::UndoUnitRemoved => tr("@info:status the setup's undo removed kanata's service", "kanata's service is removed from your account"),
            Self::UndoDataKept => tr("@info:status the setup's undo kept the presets and settings", "Your presets and settings are kept"),
            Self::UndoDataDeleted => tr("@info:status the setup's undo deleted the presets and settings", "Your presets and settings are deleted"),
            Self::UndoDataFailed { detail } => tr(
                "@info:status deleting the presets and settings failed; {detail} is the system's reason, in English",
                "Your presets and settings could not be deleted: {detail}",
            )
            .with("detail", detail),
            Self::SetupRemovalOnHost { commands } => tr(
                "@info:status a Flatpak cannot take the keyboard access back; {commands} are shell commands, one per line",
                "A Flatpak cannot take the keyboard access back. Run these commands on the host, then log out and back in:\n{commands}",
            )
            .with("commands", commands),
            Self::SetupRemoved => tr(
                "@info:status the setup took the user out of the groups",
                "Your account is out of the input and uinput groups. This session keeps them until you log out",
            ),
            Self::SetupDismissed => tr(
                "@info:status the user closed the password prompt of the setup",
                "The authentication was dismissed; nothing was changed",
            ),
            Self::SetupNotAuthorized => tr(
                "@info:status the system did not allow the setup",
                "The setup was not authorized; nothing was changed",
            ),
            Self::SetupNotInstalled => tr(
                "@info:status the setup's helper or pkexec is not installed",
                "The setup needs pkexec and the package kanata-gui-common, which are not installed",
            ),
            Self::SetupNoGroup => tr(
                "@info:status a group the setup needs does not exist",
                "The uinput or input group does not exist; reinstall the package kanata-gui-common. Nothing was changed",
            ),
            Self::SetupFailed { detail } => tr(
                "@info:status the setup failed; {detail} is what the helper printed, in English",
                "The setup failed: {detail}",
            )
            .with("detail", detail),
            Self::StartInterrupted => tr(
                "@info:status why a start failed",
                "The start ended without an answer; look at kanata's state",
            ),
            Self::StopInterrupted => tr(
                "@info:status why a stop failed",
                "The stop ended without an answer; look at kanata's state",
            ),
            Self::ConflictPossibleUnit { unit, command } => tr(
                "@info:status another kanata may run; {unit} is a systemd unit, {command} a shell command",
                "The service {unit} has kanata in its name but its command could not be read, so it may run another kanata. Check it with {command}.",
            )
            .with("unit", unit)
            .with("command", command),
            Self::ConflictSystemUnit { unit } => tr(
                "@info:status another kanata runs; {unit} is a systemd unit",
                "The system service {unit} runs another kanata. Stopping a system service needs root, and this app never runs as root: run the command in a terminal.",
            )
            .with("unit", unit),
            Self::ConflictProcessOwn { pid } => tr(
                "@info:status another kanata runs; {pid} is a process id",
                "A kanata (process {pid}) runs under your user outside systemd. Close it where it was started, or end it with this command.",
            )
            .with("pid", pid),
            Self::ConflictProcessRoot { pid } => tr(
                "@info:status another kanata runs as root; {pid} is a process id",
                "A kanata (process {pid}) runs as root. Ending it needs root, and this app never runs as root: run the command in a terminal.",
            )
            .with("pid", pid),
            Self::ConflictProcessOtherUser { pid } => tr(
                "@info:status another kanata runs as another user; {pid} is a process id",
                "A kanata (process {pid}) runs as another user. Ending it needs root, and this app never runs as root: run the command in a terminal.",
            )
            .with("pid", pid),
            Self::ConflictUserUnit { unit } => tr(
                "@info:status another kanata runs; {unit} is a systemd unit of the user's",
                "Your user unit {unit} runs another kanata, or starts one at login. Stop and disable it so it does not fight this one for the keyboard.",
            )
            .with("unit", unit),
            Self::ChecksIntro => tr(
                "@info what the page of the checks is for",
                "kanata needs these before it can remap the keyboard. Each one says what is missing and how to fix it.",
            ),
            Self::LabelPhysicalLayout => tr("@label:listbox the physical keyboard layout", "_Physical layout"),
            Self::CheckKanata => tr("@item a row of the Setup page: kanata itself", "kanata"),
            Self::CheckAccess => tr("@item a row of the Setup page: whether kanata can use the keyboards", "Keyboard access"),
            Self::CheckOthers => tr("@item a row of the Setup page: other kanata programs that would fight this one", "Other kanata"),
            Self::CheckLayout => tr("@item a row of the Setup page: the physical keyboard layout", "Physical layout"),
            Self::CheckConfig => tr("@item a row of the Setup page: a config of kanata's own, not the app's", "kanata's own config"),
            Self::ImportConfig => tr(
                "@action:button make a text preset of the kanata config found",
                "Make a _preset of it",
            ),
            Self::UseBundledKanata => tr("@action:button use the kanata the package brings", "Use the _bundled kanata"),
            Self::SetUpAccess => tr(
                "@action:button add the user to the input and uinput groups; asks for a password",
                "_Set up access…",
            ),
            Self::StopAndDisable => tr(
                "@action:button stop another kanata's unit and keep it from starting at login",
                "Stop and _disable",
            ),
            Self::UseThisLayout => tr("@action:button keep the physical layout that was guessed", "_Use this layout"),
            Self::CheckAgain => tr("@action:button run the checks again", "Check _again"),
            Self::ChecksContinue => tr("@action:button go on to the main page; the checks passed", "_Continue"),
            Self::CheckKanataReady { version } => tr(
                "@info:status kanata can run; {version} is its version",
                "kanata {version} is ready",
            )
            .with("version", version),
            Self::CheckAccessReady => tr("@info:status this session can use the keyboards", "This session can use the keyboards"),
            Self::CheckNoOthers => tr("@info:status no other kanata runs or starts at login", "No other kanata runs"),
            Self::CheckOthersPartial => tr(
                "@info:status no other kanata was found, but systemd or the process list could not all be read",
                "No other kanata found, but some places could not be searched, so one may run unseen",
            ),
            Self::CheckStopFailed { unit, detail } => tr(
                "@info:status stopping another kanata's unit failed; {unit} is the unit, {detail} systemd's own message",
                "{unit} could not be stopped: {detail}",
            )
            .with("unit", unit)
            .with("detail", detail),
            Self::CheckLayoutGuessed => tr(
                "@info the physical layout was guessed and is not picked yet",
                "Guessed from the desktop's keyboard layout. Pick the keyboard you type on.",
            ),
            Self::CheckKanataConfig { path } => tr(
                "@info:status a config of kanata's own exists; {path} is the file",
                "Found at {path}. The app keeps its presets apart and leaves this file as it is.",
            )
            .with("path", path),
            Self::PageSettings => tr("@title the page of the app's settings", "Settings"),
            Self::PagePreferences => tr("@title:window the dialog of the app's settings", "Preferences"),
            Self::GoPreferences => tr("@action:inmenu open the dialog of the app's settings", "_Preferences"),
            Self::LabelPort => tr("@label:textbox the TCP port kanata listens on", "TCP _port"),
            Self::FollowLayer => tr("@option:check keyboard view switches to the layer kanata is on", "Follow the active layer"),
            Self::LayerActive => tr("@info:tooltip a layer's tab while kanata is on that layer", "Active in kanata"),
            Self::PortName => tr("@label the TCP port's field, as a screen reader names it", "TCP port"),
            Self::UseDefaultPort => tr("@action:button use the TCP port the app picks", "Use the _default port"),
            Self::PortHint { port } => tr(
                "@info under the TCP port; {port} is the port used while none is set",
                "The app reads kanata's layer through this port, on this computer only. The default is {port}. kanata restarts when it changes.",
            )
            .with("port", port),
            Self::LabelKanataProgram => tr("@label the kanata program the app runs", "kanata program"),
            Self::BundledKanataChosen => tr("@info:status no kanata program is chosen, so the bundled one runs", "The bundled kanata"),
            Self::ChooseKanata => tr("@action:button pick another kanata program in a file chooser", "_Choose…"),
            Self::ChooseKanataTitle => tr("@title:window the file chooser of the kanata program", "Choose the kanata program"),
            Self::StartAtLogin => tr("@option:check start the app when the user logs in", "Start at login"),
            Self::StartAtLoginHint => tr("@info under the option that starts the app at login", "The app opens hidden in the tray, or with its window when the desktop has no tray."),
            Self::AutostartPending => tr("@info:status the desktop is asked if the app may start at login", "Waiting for the desktop's answer…"),
            Self::AutostartRefused => tr("@info:status the desktop did not let the app start at login", "The desktop did not allow the app to start at login."),
            Self::AutostartNoPortal => tr("@info:status the desktop cannot start the app at login", "This desktop cannot start the app at login."),
            Self::AutostartTimedOut => tr("@info:status the desktop did not answer in time", "The desktop did not answer."),
            Self::AutostartFailed { detail } => tr(
                "@info:status the start at login could not change; {detail} says why",
                "The start at login could not be changed: {detail}",
            )
            .with("detail", detail),
            Self::AutostartReason => tr("@info the desktop's own dialog asks if the app may start at login", "Start the app when you log in, so its tray icon is there."),
            Self::ShortcutToggle => tr("@info the desktop lists the shortcut that turns kanata on or off", "Turn kanata on or off"),
            Self::ShortcutNextPreset => tr("@info the desktop lists the shortcut for the next preset", "Apply the next preset"),
            Self::ShortcutPreviousPreset => tr("@info the desktop lists the shortcut for the previous preset", "Apply the previous preset"),
            Self::ShortcutsRefused => tr("@info:status the desktop did not register the global shortcuts", "The desktop did not register the shortcuts."),
            Self::ShortcutsTimedOut => tr("@info:status the desktop did not answer about the shortcuts", "The desktop did not answer."),
            Self::ShortcutsNoPortal => tr("@info:status the desktop has no global shortcuts", "This desktop has no global shortcuts."),
            Self::ShortcutsFailed { detail } => tr(
                "@info:status the shortcuts could not be set; {detail} says why",
                "The shortcuts could not be set: {detail}",
            )
            .with("detail", detail),
            Self::ShortcutsLabel => tr("@label the settings' heading for the global shortcuts", "Global shortcuts"),
            Self::ShortcutsPending => tr("@info:status the desktop is asked to register the shortcuts", "Waiting for the desktop's answer…"),
            Self::ShortcutAssigned { action, trigger } => tr(
                "@info an action and its shortcut; both are values shown as they are",
                "{action}: {trigger}",
            )
            .with("action", action)
            .with("trigger", trigger),
            Self::ShortcutUnassigned { action } => tr(
                "@info an action that has no shortcut yet; {action} is its name",
                "{action}: not assigned",
            )
            .with("action", action),
            Self::StartKanataAtLogin => tr("@option:check start kanata when the user logs in", "Start kanata at login"),
            Self::StartKanataAtLoginHint => tr("@info under the option that starts kanata at login", "kanata runs from its user unit, whether this app is open or not."),
            Self::LoginUnitNoKanata => tr("@info:status kanata cannot start at login while none is found", "The app found no kanata, so there is nothing to start at login."),
            Self::LoginUnitFailed { detail } => tr(
                "@info:status kanata's start at login could not change; {detail} says why",
                "kanata's start at login could not be changed: {detail}",
            )
            .with("detail", detail),
            Self::SettingsUnreadable { path, reason } => tr(
                "@info:status a settings file cannot be read; {path} is the file, {reason} the system's message",
                "{path} cannot be read: {reason}. The app runs on the default settings and leaves the file as it is.",
            )
            .with("path", path)
            .with("reason", reason),
            Self::SettingsNotToml { path, reason } => tr(
                "@info:status a settings file is damaged; {path} is the file, {reason} the parser's message",
                "{path} is not valid TOML: {reason}. The app runs on the default settings and leaves the file as it is.",
            )
            .with("path", path)
            .with("reason", reason),
            Self::SettingsBadVersion { path } => tr(
                "@info:status a settings file has no valid version; {path} is the file",
                "{path} has no valid version. The app runs on the default settings and leaves the file as it is.",
            )
            .with("path", path),
            Self::SettingsNewer { path, found, known } => tr(
                "@info:status a settings file comes from a newer app; {path} is the file, {found} and {known} versions",
                "{path} is version {found}, from a newer app; this one knows version {known}. The app runs on the default settings and leaves the file as it is.",
            )
            .with("path", path)
            .with("found", found)
            .with("known", known),
            Self::SettingsInvalid { path, reason } => tr(
                "@info:status a settings file holds a value out of range; {path} is the file, {reason} what is wrong",
                "{path} holds an invalid value: {reason}. The app runs on the default settings and leaves the file as it is.",
            )
            .with("path", path)
            .with("reason", reason),
            Self::SettingsUnwritable { path, reason } => tr(
                "@info:status a settings file could not be saved; {path} is the file, {reason} the system's message",
                "{path} cannot be written: {reason}. The change lasts until the app quits.",
            )
            .with("path", path)
            .with("reason", reason),
            Self::PhysicalLayout(id) => layout_entry(*id),
            Self::Colon { label } => tr("@item a form label followed by its mark", "{label}:").with("label", label),
            Self::Key(cap) => cap.entry(),
            Self::KeyText { text } => tr("@item:keycap what a key types, or kanata's name for it", "{text}").with("text", text),
            Self::Chord { modifier, key } => tr(
                "@item:keycap a key pressed with a modifier held; {modifier} and {key} are keys",
                "{modifier}+{key}",
            )
            .with("modifier", modifier)
            .with("key", key),
            Self::ActionNothing => tr("@item the action of a key that does nothing", "Nothing"),
            Self::ActionLayerWhileHeld { layer } => tr(
                "@item the action of a key: {layer}, a layer's name, is active while the key is held",
                "{layer} while held",
            )
            .with("layer", layer),
            Self::ActionLayerSwitch { layer } => tr(
                "@item the action of a key: it makes {layer}, a layer's name, the active layer",
                "To layer {layer}",
            )
            .with("layer", layer),
            Self::ActionTapHold { tap, hold } => tr(
                "@item the action of a key: {tap} when tapped, {hold} when held",
                "{tap} on tap, {hold} on hold",
            )
            .with("tap", tap)
            .with("hold", hold),
            Self::ActionMacro { count } => trn(
                "@item the action of a key: a macro; {count} is its steps",
                "Macro of {count} step",
                "Macro of {count} steps",
                *count,
            ),
            Self::ActionOneShot { effect } => tr(
                "@item the action of a key: {effect} for the next key",
                "{effect} on the next key",
            )
            .with("effect", effect),
            Self::ActionTapDance { count } => tr(
                "@item the action of a key: a tap dance; {count} is the taps it tells apart",
                "Tap dance of {count} taps",
            )
            .with("count", count),
            Self::ActionCapsWord => tr("@item the action of a key: it capitalises the word typed next", "Caps word"),
            Self::ActionUnicode { character } => tr(
                "@item the action of a key: it types the character {character}",
                "Types {character}",
            )
            .with("character", character),
            Self::ActionMouseButton { button } => tr(
                "@item the action of a key: it presses the mouse button {button}, a button's name",
                "Mouse: {button}",
            )
            .with("button", button),
            Self::ActionMouseWheel { direction } => tr(
                "@item the action of a key: it scrolls the mouse wheel; {direction} is up, down, left or right",
                "Scroll: {direction}",
            )
            .with("direction", direction),
            Self::ActionMouseMove { direction } => tr(
                "@item the action of a key: it moves the pointer; {direction} is up, down, left or right",
                "Move pointer: {direction}",
            )
            .with("direction", direction),
            Self::KeyRemapped { key, action } => tr(
                "@info what a screen reader says of a remapped key; {key} is the key, {action} its action",
                "{key}, remapped to {action}",
            )
            .with("key", key)
            .with("action", action),
            Self::KeyTransparent { key } => tr(
                "@info what a screen reader says of a key that is transparent on the shown layer; {key} is the key",
                "{key}, transparent",
            )
            .with("key", key),
            Self::Layers => tr("@label the tabs of the preset's layers, as a screen reader names them", "Layers"),
            Self::AddLayer => tr("@action:button add a layer to the preset", "_Add layer…"),
            Self::RenameLayer => tr("@action:button rename the shown layer", "Re_name layer…"),
            Self::MoveLayerLeft => tr("@action:button move the shown layer one tab to the left", "Move _left"),
            Self::MoveLayerRight => tr("@action:button move the shown layer one tab to the right", "Move _right"),
            Self::DeleteLayer => tr("@action:button delete the shown layer", "_Delete layer"),
            Self::AddLayerTitle => tr("@title:window the dialog that names a new layer", "Add a layer"),
            Self::RenameLayerTitle => tr("@title:window the dialog that renames a layer", "Rename the layer"),
            Self::LayerNameField => tr("@label a layer's name field, as a screen reader names it", "Layer name"),
            Self::AddLayerConfirm => tr("@action:button add the layer with the name typed", "_Add"),
            Self::RenameLayerConfirm => tr("@action:button give the layer the name typed", "_Rename"),
            Self::DeleteLayerTitle => tr("@title:window the question before deleting a layer", "Delete the layer?"),
            Self::DeleteLayerConfirm => tr("@action:button delete the layer and reset the keys that point at it", "_Delete and reset the keys"),
            Self::LayerNameEmpty => tr("@info:status a layer was not named", "A layer needs a name."),
            Self::LayerNameTaken { name } => tr(
                "@info:status a layer's name is another layer's; {name} is the name",
                "Another layer is named {name}.",
            )
            .with("name", name),
            Self::LayerNameUnchanged => tr("@info:status a rename to the layer's own name", "The layer already has this name."),
            Self::LayerNotChanged => tr(
                "@info:status a change to the layers was refused",
                "The base layer stays first and cannot be deleted.",
            ),
            Self::DeleteLayerQuestion { layer, count } => trn(
                "@info the question before deleting a layer; {layer} is its name, {count} the number of keys that point at it",
                "{count} key points at {layer}. Deleting the layer resets it.",
                "{count} keys point at {layer}. Deleting the layer resets them.",
                *count,
            )
            .with("layer", layer),
            Self::KeyEditTitleOf { key } => tr(
                "@title:window the panel that sets what a key does; {key} is the key's label",
                "Change the key: {key}",
            )
            .with("key", key),
            Self::KeyEditOnLayer { layer } => tr(
                "@info after the name of the key being changed; {layer} is the name of a layer",
                "on layer {layer}",
            )
            .with("layer", layer),
            Self::ResetToDefault => tr("@action:button give the key its default action", "_Reset to default"),
            Self::ResetShort => tr("@action:button give the key its default action; there is little room", "_Reset"),
            Self::LabelAction => tr("@label:listbox what the key does", "_Action"),
            Self::LabelOutputKey => tr("@label the key the changed key sends", "Output key"),
            Self::LabelModifiers => tr("@label the modifiers held with the output key", "Modifiers"),
            Self::LabelTargetLayer => tr("@label:listbox the layer a layer action points at", "_Layer"),
            Self::NoOutputKey => tr("@info no output key is picked yet", "None yet"),
            Self::SearchKeys => tr("@info:placeholder the field that searches the keys", "Search keys"),
            Self::NoKeyFound => tr("@info:status no key has the name searched for", "No key found"),
            Self::LabelKeyCategories => tr("@label the row of the categories of keys", "Categories of keys"),
            Self::CategoryTyping => tr("@title:tab the keys that type a character, and the modifiers", "Typing"),
            Self::CategoryEditing => tr("@title:tab the keys that move in and change a text", "Editing"),
            Self::CategoryFunction => tr("@title:tab the function keys", "F1–F24"),
            Self::CategoryMedia => tr("@title:tab the keys for sound and music", "Media"),
            Self::CategorySystem => tr("@title:tab the keys for the screen, the power and programs", "System"),
            Self::MissingKey => tr("@info what the panel still waits for", "Pick a key to make the change."),
            Self::MissingModifier => tr("@info what the panel still waits for", "Pick a modifier to make the change."),
            Self::MissingStep => tr("@info what the panel still waits for: a macro has no step", "Add a step to make the change."),
            Self::MissingTaps => tr("@info what the panel still waits for: a tap dance has too few keys", "Add a key for each count of taps to make the change."),
            Self::MissingCharacter => tr("@info what the panel still waits for", "Type a character to make the change."),
            Self::SectionKeys => tr("@title:group actions that send keys", "Keys"),
            Self::SectionMoreUses => tr("@title:group actions that give a key more than one use", "More than one use"),
            Self::SectionLayers => tr("@title:group actions that change the layer", "Layers"),
            Self::SectionMouse => tr("@title:group actions of the mouse", "Mouse"),
            Self::SectionOff => tr("@title:group the action that turns a key off", "Off"),
            Self::ExplainKey => tr("@info what an action does, under its name", "Sends another key"),
            Self::ExplainKeyWithMods => tr("@info what an action does, under its name", "Sends a shortcut, such as Ctrl+C"),
            Self::ExplainMacro => tr("@info what an action does, under its name", "Sends several keys in a row"),
            Self::ExplainUnicode => tr("@info what an action does, under its name", "Types one character or emoji"),
            Self::ExplainTapHold => tr("@info what an action does, under its name", "Another key when held"),
            Self::ExplainTapDance => tr("@info what an action does, under its name", "A key for one tap, another for two"),
            Self::ExplainOneShot => tr("@info what an action does, under its name", "A modifier or layer for one key press"),
            Self::ExplainCapsWord => tr("@info what an action does, under its name", "Capitals for one word"),
            Self::ExplainLayerWhileHeld => tr("@info what an action does, under its name", "On while you hold the key"),
            Self::ExplainLayerSwitch => tr("@info what an action does, under its name", "Stays on after you let go"),
            Self::ExplainDisable => tr("@info what an action does, under its name", "The key does nothing"),
            Self::KeyFoundBy { category, word } => tr(
                "@info why a search found a key; {category} is its category, {word} the word that found it",
                "{category} · also found by “{word}”",
            )
            .with("category", category)
            .with("word", word),
            Self::KeyName(cap) => cap.full_name(),
            Self::KeyWords(cap) => cap.search_words().unwrap_or_else(|| cap.entry()),
            Self::KeypadKey { key } => tr(
                "@item:inlistbox a key of the numeric keypad; {key} is what its cap says",
                "Keypad {key}",
            )
            .with("key", key),
            Self::PressIt => tr("@action:button pick the output key by pressing it", "_Press it"),
            Self::PressItWaiting => tr("@info:status the panel waits for a key to be pressed", "Press a key…"),
            Self::PressItNote => tr(
                "@info what a pressed key is picked as while kanata runs",
                "While kanata runs it holds the keyboard: a key pressed here is what kanata sends for it, not the physical key.",
            ),
            Self::KindKey => tr("@item:inlistbox an action: the key sends another key", "Remap to a key"),
            Self::KindKeyWithMods => tr(
                "@item:inlistbox an action: the key sends another key with modifiers held",
                "Key with modifiers",
            ),
            Self::KindDisable => tr("@item:inlistbox an action: the key does nothing", "Disable"),
            Self::KindLayerWhileHeld => tr(
                "@item:inlistbox an action: another layer is active while the key is held",
                "Layer while held",
            ),
            Self::KindLayerSwitch => tr(
                "@item:inlistbox an action: another layer becomes the active one",
                "Switch to layer",
            ),
            Self::KindReset => tr("@item:inlistbox an action: what the key does by default", "Default"),
            Self::ResetBase => tr("@info what the reset does on the base layer", "The key does what its cap says."),
            Self::ResetLayer => tr(
                "@info what the reset does on a layer other than the base layer",
                "The key does what it does on the base layer.",
            ),
            Self::KindTapHold => tr("@item:inlistbox an action: a key when tapped, another when held", "Tap and hold"),
            Self::LabelVariant => tr("@label:listbox how a tap-hold decides between its tap and its hold", "Decides by"),
            Self::VariantTapHold => tr("@item:inlistbox a tap-hold variant: it decides by time alone", "Time alone"),
            Self::VariantTapHoldPress => tr("@item:inlistbox a tap-hold variant: decides on another key's press", "When another key is pressed"),
            Self::VariantTapHoldRelease => tr("@item:inlistbox a tap-hold variant: decides on another key's release", "When another key is released"),
            Self::VariantTapHoldOppositeHand => tr("@item:inlistbox a tap-hold variant: decides on a press of a key typed with the other hand", "When a key of the other hand is pressed"),
            Self::VariantTapHoldOppositeHandRelease => tr("@item:inlistbox a tap-hold variant: decides on a release of a key typed with the other hand", "When a key of the other hand is released"),
            Self::LabelPriorIdle => tr("@label a time in ms; a key pressed within it before this one makes it a tap; 0 is off", "Tap if another key came within (ms, 0 is off)"),
            Self::LabelTapKey => tr("@label the key a tap-hold sends when tapped", "Tap key"),
            Self::LabelHold => tr("@label:listbox what a tap-hold does when held", "Hold"),
            Self::HoldModifier => tr("@item:inlistbox what a tap-hold does when held: a modifier", "A modifier"),
            Self::HoldLayer => tr("@item:inlistbox what a tap-hold does when held: a layer", "A layer"),
            Self::LabelHoldModifier => tr("@label:listbox the modifier a tap-hold holds", "Modifier"),
            Self::LabelTapTimeout => tr("@label the tap-hold timeout that repeats a tap, in ms", "Tap repeat timeout (ms)"),
            Self::LabelHoldTimeout => tr("@label the time after which a tap-hold is a hold, in ms", "Hold timeout (ms)"),
            Self::ResetTimings => tr("@action:button give the tap-hold the preset's timings", "Use the preset's timings"),
            Self::HoldTimeoutZero => tr("@info:status why a start failed: a hold timeout is 0", "A tap-hold needs a hold timeout of at least 1 ms."),
            Self::PagePresetSettings => tr("@title the page of the settings of the active preset", "Preset settings"),
            Self::GoPresetSettings => tr("@action:inmenu go to the page of the active preset's settings", "Preset settings"),
            Self::PresetSettingsIntro => tr("@info what the page of the preset's settings is for", "These settings belong to the preset and apply with it."),
            Self::ProcessUnmappedKeys => tr("@option:check also process the keys the layout does not have", "Also process keys the layout does not have"),
            Self::UnmappedKeysNeeded => tr("@info:status why process-unmapped-keys cannot be turned off", "A tap-hold that decides on another key, or blocking those keys, needs it."),
            Self::DevicesTitle => tr("@title:group the keyboards kanata leaves alone", "Keyboards to leave alone"),
            Self::DevicesIntro => tr("@info what leaving a keyboard alone does", "kanata ignores the keyboards checked here. A change restarts kanata."),
            Self::DeviceNotConnected => tr("@info:status a keyboard on the list that is not plugged in", "Not connected"),
            Self::DeviceNameUnwritable => tr("@info:status a keyboard whose name a config cannot hold", "Its name cannot be written in a config."),
            Self::NoKeyboards => tr("@info:status the list of keyboards is empty", "No keyboards found."),
            Self::DevicesUnreadable => tr("@info:status the list of keyboards could not be read", "The list of keyboards could not be read."),
            Self::RefreshDevices => tr("@action:button read the list of keyboards again", "Read the list again"),
            Self::TimingsTitle => tr("@title:group the tap-hold timings of the preset", "Tap-hold timings"),
            Self::TimingsIntro => tr("@info what the tap-hold timings of the preset are for", "Each tap-hold uses these unless it has timings of its own."),
            Self::DefcfgTitle => tr("@title:group more options of the config's defcfg", "More options"),
            Self::DefcfgIntro => tr("@info what the more options do", "kanata reads some of these only when it starts, so a change to them restarts it."),
            Self::LabelContinueNoDevs => tr("@option:check keep kanata running when it finds no keyboard", "Keep running when no keyboard is found"),
            Self::LabelDetectMode => tr("@label:listbox which devices kanata grabs when none is named", "Devices to grab"),
            Self::DetectModeDefault => tr("@item:inlistbox kanata picks the devices to grab by its own rule", "kanata decides"),
            Self::DetectKeyboardOnly => tr("@item:inlistbox grab keyboards only", "Keyboards only"),
            Self::DetectKeyboardMice => tr("@item:inlistbox grab keyboards and devices that are both keyboard and mouse", "Keyboards and keyboard-mouse devices"),
            Self::DetectAny => tr("@item:inlistbox grab every keyboard-like and mouse-like device", "Every keyboard and mouse"),
            Self::LabelBlockUnmapped => tr("@option:check keys the layout does not have do nothing", "Keys the layout does not have do nothing"),
            Self::LabelRapidEventDelay => tr("@label the pause after a rapid event, in ms", "Pause after rapid events (ms)"),
            Self::LabelHardwareRepeat => tr("@option:check pass on the key repeat the keyboard or system makes", "Pass on the keyboard's own key repeat"),
            Self::LabelX11Repeat => tr("@option:check set the X11 key repeat when kanata starts", "Set the X11 key repeat"),
            Self::LabelX11Delay => tr("@label the X11 key repeat delay, in ms", "X11 repeat delay (ms)"),
            Self::LabelX11Rate => tr("@label the X11 key repeat rate, repeats per second", "X11 repeat rate (per second)"),
            Self::RawOptionsTitle => tr("@title:group any other option of the config's defcfg", "Other options of kanata"),
            Self::RawOptionsIntro => tr("@info how the other options are written", "One option and its value per line, written as given. kanata checks them when you apply."),
            Self::RawOptionsSet => tr("@action:button take the options written in the box", "Set the options"),
            Self::RawOptionsUnset => tr("@info the raw options box holds text that is not set yet", "These lines are not set yet, and Apply leaves them out. Press Set the options first."),
            Self::X11RepeatNote => tr("@info what the X11 key repeat option needs and does", "Needs xset. Turning this off leaves the X server's key repeat as it was."),
            Self::RawOptionOwned { name } => tr("@info:status why an option is refused; {name} is its name", "{name} is set by this app and cannot be set here.").with("name", name),
            Self::RawOptionDanger { name } => tr("@info:status why an option is refused; {name} is its name", "{name} is dangerous and this app does not write it.").with("name", name),
            Self::RawOptionNamed { name } => tr("@info:status why an option is refused; {name} is its name", "{name} has a setting of its own above.").with("name", name),
            Self::RawOptionName { name } => tr("@info:status why a line is refused; {name} is what was written", "{name} is not the name of an option.").with("name", name),
            Self::RawOptionValue { name } => tr("@info:status why an option is refused; {name} is its name", "{name} needs one value: a word, a quoted text or a list in parentheses.").with("name", name),
            Self::RawOptionTwice { name } => tr("@info:status why an option is refused; {name} is its name", "{name} is listed twice.").with("name", name),
            Self::NoPresetSettings => tr("@info:status why the page of a preset's settings is empty", "A config written as text has no settings here."),
            Self::KindMacro => tr("@item:inlistbox an action: a sequence of keys and delays", "Macro"),
            Self::LabelMacroSteps => tr("@label the steps of a macro", "Steps"),
            Self::MacroNoSteps => tr("@info a macro with no step yet", "No steps yet"),
            Self::MacroDelayStep { ms } => tr("@item a macro step that waits; {ms} is in milliseconds", "Wait {ms} ms").with("ms", ms),
            Self::MacroAddKey => tr("@action:button add the output key to the macro as a step", "Add the key as a step"),
            Self::MacroAddDelay => tr("@action:button add the delay to the macro as a step", "Add the delay as a step"),
            Self::LabelMacroDelay => tr("@label the wait of a macro step, in ms", "Delay (ms)"),
            Self::MacroMoveUp => tr("@action:button move a macro step earlier", "Move up"),
            Self::MacroMoveDown => tr("@action:button move a macro step later", "Move down"),
            Self::MacroChangeStep => tr("@action:button put the key or delay set above in a step", "Change"),
            Self::MacroRemoveStep => tr("@action:button take a step out of the macro", "Remove"),
            Self::MacroLimits { steps, delay } => tr(
                "@info macro limits; {steps} and {delay} are numbers",
                "A macro has 1 to {steps} steps; a delay is 1 to {delay} ms.",
            )
            .with("steps", steps)
            .with("delay", delay),
            Self::KindOneShot => tr("@item:inlistbox an action: for the next key press only", "Next key only"),
            Self::LabelOneShotEffect => tr("@label:listbox what a one-shot gives the next key", "Next key gets"),
            Self::LabelOneShotTimeout => tr("@label the time a one-shot waits for the next key, in ms", "Waits for next key (ms)"),
            Self::OneShotTimeoutZero => tr("@info:status why a start failed: a one-shot timeout is 0", "A one-shot needs a timeout of at least 1 ms."),
            Self::KindTapDance => tr("@item:inlistbox an action: a different key for each count of taps in a row", "Tap dance"),
            Self::LabelTapDanceTimeout => tr("@label the time a tap dance waits for the next tap, in ms", "Waits for next tap (ms)"),
            Self::TapDanceLimits { min, max } => tr(
                "@info tap dance limits; {min} and {max} are numbers",
                "A tap dance has {min} to {max} taps, each a key, and waits at least 1 ms.",
            )
            .with("min", min)
            .with("max", max),
            Self::KindCapsWord => tr("@item:inlistbox an action: capitals for the word typed next", "Caps word"),
            Self::LabelCapsWordTimeout => tr("@label the idle time after which caps word ends, in ms", "Ends after no key for (ms)"),
            Self::CapsWordToggle => tr("@option:check pressing the key again ends caps word", "Pressing it again ends it"),
            Self::CapsWordTimeoutZero => tr("@info:status why a start failed: a caps word timeout is 0", "A caps word needs a timeout of at least 1 ms."),
            Self::KindUnicode => tr("@item:inlistbox an action: types one Unicode character", "Unicode character"),
            Self::KindMouseButton => tr("@item:inlistbox an action: presses a mouse button", "Mouse button"),
            Self::KindMouseWheel => tr("@item:inlistbox an action: scrolls the mouse wheel", "Mouse wheel"),
            Self::KindMouseMove => tr("@item:inlistbox an action: moves the pointer", "Move the pointer"),
            Self::LabelUnicodeCharacter => tr("@label:textbox the character a key types, or its code", "Character or code (U+1F686)"),
            Self::UnicodeLimitation => tr(
                "@info what a Unicode action needs; it is typed with the Ctrl+Shift+U input method",
                "kanata types it with the Ctrl+Shift+U input method, which the focused application must support. On Wayland it may not work at all.",
            ),
            Self::LabelMouseButton => tr("@label:listbox which mouse button a key presses", "Button"),
            Self::LabelMouseDirection => tr("@label:listbox the direction of the wheel or the pointer", "Direction"),
            Self::MouseButtonLeft => tr("@item:inlistbox the left mouse button", "Left button"),
            Self::MouseButtonRight => tr("@item:inlistbox the right mouse button", "Right button"),
            Self::MouseButtonMiddle => tr("@item:inlistbox the middle mouse button", "Middle button"),
            Self::MouseButtonForward => tr("@item:inlistbox the forward mouse button", "Forward button"),
            Self::MouseButtonBack => tr("@item:inlistbox the back mouse button", "Back button"),
            Self::DirectionUp => tr("@item:inlistbox a direction", "Up"),
            Self::DirectionDown => tr("@item:inlistbox a direction", "Down"),
            Self::DirectionLeft => tr("@item:inlistbox a direction", "Left"),
            Self::DirectionRight => tr("@item:inlistbox a direction", "Right"),
            Self::LabelWheelInterval => tr("@label the time between wheel steps, in ms", "Wheel interval (ms)"),
            Self::LabelWheelDistance => tr("@label how far the wheel goes in each step; 120 is one notch", "Wheel distance (120 is a notch)"),
            Self::LabelMoveInterval => tr("@label the time between pointer steps, in ms", "Pointer interval (ms)"),
            Self::LabelMoveDistance => tr("@label how far the pointer goes in each step, in pixels", "Pointer distance (pixels)"),
            Self::UnicodeInvalid => tr("@info:status why a start failed: a Unicode action holds a character that cannot be typed", "A Unicode action needs a character that can be typed."),
            Self::MouseTimingInvalid => tr("@info:status why a start failed: a mouse interval or distance is out of range", "A mouse interval is at least 1 ms and a distance is 1 to 30000."),
            Self::MouseTitle => tr("@title:group the mouse wheel and pointer values of the preset", "Mouse wheel and pointer"),
            Self::MouseIntro => tr("@info what the mouse values of the preset are for", "Each key that scrolls or moves the pointer uses these unless it has values of its own."),
            Self::KeyboardTextPreset => tr(
                "@info the active preset is a config written as text",
                "The active preset is a config written as text, so the keyboard shows no actions.",
            ),
            Self::TrayRun => tr("@action:inmenu turn kanata on or off in the tray's menu", "Run kanata"),
            Self::TrayOpen => tr("@action:inmenu show the window from the tray's menu", "Open"),
            Self::TrayTooltip { preset, layer } => tr(
                "@info:tooltip the tray's tooltip; both values are names",
                "Active preset {preset}, layer {layer}",
            )
            .with("preset", preset)
            .with("layer", layer),
            Self::TrayTooltipPreset { preset } => tr(
                "@info:tooltip the tray's tooltip; the value is a name",
                "Active preset {preset}",
            )
            .with("preset", preset),
            Self::NotifyFailedTitle => tr("@title:notification kanata stopped because of an error", "kanata failed"),
            Self::NotifyShow => tr("@action:button on a notification: show the window with the journal", "Show"),
            Self::Chords => tr("@title:group the preset's chords: keys pressed together", "Chords"),
            Self::ChordsIntro => tr("@info what a chord is", "Keys pressed together that do something of their own. Pressed apart, each key does what its layer says."),
            Self::ChordsEmpty => tr("@info the preset has no chords", "No chords yet."),
            Self::AddChord => tr("@action:button add a chord to the preset", "Add _chord…"),
            Self::ChordPickIntro => tr("@info how the keys of a new chord are picked", "Click the keys of the chord on the keyboard, then choose what it does."),
            Self::ChordPickNext => tr("@action:button go on from the chord's keys to its action", "C_hoose action…"),
            Self::CancelPick => tr("@action:button stop picking keys, add nothing", "_Cancel"),
            Self::NoKeysPicked => tr("@info no key is picked yet", "No keys yet"),
            Self::ChordEditTitle => tr("@title:window the panel that sets what a chord does", "Change the chord"),
            Self::EditChord => tr("@action:button change what the chord does", "Change _action…"),
            Self::RemoveChord => tr("@action:button remove the chord from the preset", "_Remove"),
            Self::LabelChordTimeout => tr("@label:spinbox the time within which all keys of a chord are pressed", "Press _within (ms)"),
            Self::LabelChordRelease => tr("@label:listbox when the chord's action is released", "Release _when"),
            Self::LabelChordLayers => tr("@label the layers the chord is on", "On layers"),
            Self::ChordReleaseFirst => tr("@item:inlistbox the chord's action is released with its first key", "The first key is released"),
            Self::ChordReleaseAll => tr("@item:inlistbox the chord's action is released with its last key", "All keys are released"),
            Self::ChordKeys { keys, key } => tr(
                "@item keys pressed together; {keys} are the keys before, {key} one more",
                "{keys} + {key}",
            )
            .with("keys", keys)
            .with("key", key),
            Self::ChordTapHold { key } => tr(
                "@info:status a key of a chord is a tap-hold; {key} is the key",
                "{key} is also a tap-hold: pressed with the chord's other keys it gives the chord, not its hold.",
            )
            .with("key", key),
            Self::ChordNotChanged => tr("@info:status a change to the chords was refused", "The chord was not changed."),
            Self::ChordKeysTaken => tr("@info:status another chord has the same keys", "Another chord has these keys."),
            Self::ChordKeyCount { min, max } => tr(
                "@info:status how many keys a chord has; {min} and {max} are numbers",
                "A chord is {min} to {max} keys of the keyboard.",
            )
            .with("min", min)
            .with("max", max),
            Self::ChordInvalid { number } => tr(
                "@info:status why a start failed: a chord kanata does not take; {number} is its place in the list",
                "Chord {number} cannot run: check its keys and its action.",
            )
            .with("number", number),
            Self::LabelChordsMinIdle => tr("@label:spinbox the chords' idle time of the preset", "Chord _idle time (ms)"),
            Self::ChordsMinIdleHint => tr("@info what the chords' idle time does", "After a key that is no part of a chord, chords wait this long before they can fire, so fast typing sets none off."),
            Self::ConcurrentTapHold => tr("@option:check kanata's concurrent-tap-hold, locked on by the chords", "Tap-holds decide _together"),
            Self::ConcurrentTapHoldHint => tr("@info why concurrent-tap-hold is on and locked", "On while the preset has chords, which need it."),
            Self::KindLeader => tr("@item:inlistbox an action: the leader key, which starts a leader sequence", "Leader key"),
            Self::ActionLeader => tr("@item the action of a key: the leader key, which starts a leader sequence", "Leader key"),
            Self::Sequences => tr("@title:group the preset's leader sequences", "Leader sequences"),
            Self::SequencesIntro => tr("@info what a leader sequence is", "After the leader key, keys typed one after another that do something of their own."),
            Self::SequencesEmpty => tr("@info the preset has no leader sequences", "No leader sequences yet."),
            Self::AddSequence => tr("@action:button add a leader sequence to the preset", "Add _sequence…"),
            Self::SequencePickIntro => tr("@info how the keys of a new leader sequence are picked", "Click the keys of the sequence on the keyboard in order, then choose what it does."),
            Self::SequenceEditTitle => tr("@title:window the panel that sets what a leader sequence does", "Change the leader sequence"),
            Self::SequencesNoLeader => tr("@info:status no key starts the leader sequences", "No key is the leader key yet: make one a leader key to type these sequences."),
            Self::SequenceKeys { keys, key } => tr(
                "@item keys typed in order; {keys} are the keys before, {key} the next one",
                "{keys}, {key}",
            )
            .with("keys", keys)
            .with("key", key),
            Self::SequenceNotChanged => tr("@info:status a change to the leader sequences was refused", "The leader sequence was not changed."),
            Self::SequenceKeysTaken => tr("@info:status another leader sequence starts with the same keys", "Another leader sequence starts with these keys, or these keys start it."),
            Self::SequenceKeyCount { max } => tr(
                "@info:status how many keys a leader sequence has; {max} is a number",
                "A leader sequence is 1 to {max} keys.",
            )
            .with("max", max),
            Self::SequenceInvalid { number } => tr(
                "@info:status why a start failed: a leader sequence kanata does not take; {number} is its place in the list",
                "Leader sequence {number} cannot run: check its keys and its action.",
            )
            .with("number", number),
            Self::LabelSequenceTimeout => tr("@label:spinbox the time within which the next key of a leader sequence is typed", "Leader sequence _timeout (ms)"),
            Self::LabelSequenceInputMode => tr("@label:listbox what a leader sequence does with the keys typed into it", "Keys typed in a _sequence"),
            Self::SequenceModeHidden => tr("@item:inlistbox the keys typed into a leader sequence are not typed", "Not typed"),
            Self::SequenceModeVisible => tr("@item:inlistbox the keys typed into a leader sequence are typed, then erased", "Typed, then erased when it matches"),
            Self::SequenceModeDelay => tr("@item:inlistbox the keys typed into a leader sequence are typed only when none matches", "Typed when no sequence matches"),
            Self::RecordKeys => tr("@action:button record the steps of a macro by typing them", "Re_cord keys"),
            Self::StopRecording => tr("@action:button stop recording the steps of a macro", "Stop recordin_g"),
            Self::RecordingPausing => tr("@info:status kanata is being stopped before a macro is recorded", "Stopping kanata to read the keys…"),
            Self::RecordingOn => tr(
                "@info what to do while a macro is recorded",
                "Type the keys: each one is a step, with the modifiers held. kanata is stopped until the recording ends, then runs again.",
            ),
            Self::ClaimsTitle => tr("@title:group the keyboards that may run a preset of their own", "Keyboards with a preset of their own"),
            Self::ClaimsIntro => tr("@info what giving a keyboard a preset of its own does", "A keyboard with a preset of its own runs its own kanata. Every other keyboard runs the default preset."),
            Self::ClaimKeyboard => tr("@option:check give this keyboard a preset of its own", "Own preset"),
            Self::InstanceDefault => tr("@item:inlistbox the kanata of every keyboard without a preset of its own", "Every other keyboard"),
            Self::LabelKeyboardPreset => tr("@label:listbox the preset a keyboard with a preset of its own runs", "Preset"),
            Self::TextPresetClaimed => tr("@info:status why a config written as text cannot run", "A config written as text cannot run while a keyboard has a preset of its own. Convert it first."),
            Self::ClaimPending => tr("@info:status why a keyboard cannot get or lose a preset of its own now", "Keep or revert the change on trial first."),
            Self::ClaimBusy => tr("@info:status why a keyboard cannot get or lose a preset of its own now", "kanata is starting or stopping. Try again in a moment."),
            Self::ClaimTextPreset => tr("@info:status why a keyboard cannot get a preset of its own", "The default preset is a config written as text, which cannot leave a keyboard to another kanata. Convert it first."),
            Self::NodeKeyboard => tr("@item a kind of input device, in a list", "keyboard"),
            Self::NodeMouse => tr("@item a kind of input device, in a list", "mouse"),
            Self::NodeOther => tr("@item a kind of input device, in a list", "other device"),
            Self::ClaimNodes { count, kinds } => trn(
                "@info what a preset of its own takes; {kinds} lists kinds of input device",
                "This name stands for {count} device ({kinds}). A preset of its own takes it to the keyboard's own kanata.",
                "This name stands for {count} devices ({kinds}). A preset of its own takes each to the keyboard's own kanata.",
                *count,
            )
            .with("kinds", kinds),
            Self::ClaimTwice { name } => tr("@info:status a keyboard already has a preset of its own; the value is its name", "{name} already has a preset of its own.").with("name", name),
            Self::DeviceClash { name } => tr("@info:status why a start failed: two kanata would read one keyboard; the value is its name", "Two kanata would read {name}, so nothing was started.").with("name", name),
            Self::ClaimFailed { detail } => tr("@info:status a keyboard's own kanata did not start, so the claim was undone", "The keyboard's own kanata did not start, so it runs the default preset again: {detail}").with("detail", detail),
            Self::InstancePort { port } => tr("@info:status the port a keyboard's own kanata listens on", "Port {port}").with("port", port),
            Self::InstanceChanges => tr("@info:status why the window cannot show another keyboard's preset now", "Apply or discard the changes, or keep or revert the change on trial, first."),
            Self::LabelShownInstance => tr("@label:listbox which keyboard's preset the window shows", "Keyboard"),
            Self::ListSeparator => tr("@item:intext what stands between the items of a list in a sentence", ", "),
            Self::KeyboardInterrupted => tr("@info:status a change of a keyboard's own preset stopped without an answer", "The change of the keyboard's own kanata ended without an answer."),
            Self::InstanceStartAgain => tr("@action:button start a keyboard's own kanata again after it failed", "Start Again"),
            Self::InstanceStartFailed { detail } => tr("@info:status a keyboard's own kanata did not start", "Its kanata did not start: {detail}").with("detail", detail),
            Self::NoFreePort { first } => tr("@info:status no port is free for a keyboard's own kanata; the value is a port number", "No port from {first} to 32767 is free for the keyboard's own kanata.").with("first", first),
            Self::PortMoved { name, port } => tr("@info:status a keyboard's own kanata moved to another port; the values are its name and the port", "Another program took the port of {name}'s kanata, so it listens on {port} now.").with("name", name).with("port", port),
            Self::PortClaimed { port } => tr("@info:status the default port cannot be one a keyboard's own kanata has", "Port {port} is the port of a keyboard's own kanata.").with("port", port),
            Self::PresetRunsOnKeyboard { name } => tr("@info:status a preset another keyboard's kanata runs cannot be deleted; the value is its name", "{name} runs on another keyboard, so it cannot be deleted.").with("name", name),
        }
    }
}
