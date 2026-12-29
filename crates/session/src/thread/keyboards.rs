//! The keyboards with a preset of their own ([ADR 0029](../../../../docs/adr/0029-a-preset-per-keyboard.md)): a claim gives
//! a keyboard a kanata instance of its own, and a release gives the keyboard back to the default instance. Each runs on a
//! thread of its own, as a start does, and holds the session busy meanwhile, so no start, stop, apply or other claim
//! races it. The window shows one instance at a time ([`Runner::show_instance`]): its unit, its link, its preset and its
//! changes on trial; a switch of a keyboard's preset shows its instance and runs the switch there, on trial. Start, Stop
//! and the start at login act on every instance.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use kanata_gui_core::activate::{self, ACTIVE_FILE, Setup, active_file};
use kanata_gui_core::devices::{self, NodeKind};
use kanata_gui_core::instance::InstanceId;
use kanata_gui_core::kanata::locate::Located;
use kanata_gui_core::kbd::Devices;
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::log;
use kanata_gui_core::revert;
use kanata_gui_core::sandbox::Sandbox;
use kanata_gui_core::service::migrate::{self, Migration};
use kanata_gui_core::service::{
    LEGACY_UNIT_NAME, Service, ServiceError, Status, Systemd, UNIT_PREFIX, UinputAccess,
};
use kanata_gui_core::settings::{Claim, State};
use kanata_gui_core::store::Store;
use kanata_gui_core::text::{self, Message};

use super::{Answer, Input, Runner};
use crate::parts::Connect;
use crate::state::{ClaimRow, Event, KeyboardClaims, OwnKanata, Unit};

/// The highest port a claim takes: the ones above are the kernel's ephemeral ports (ADR 0029).
const LAST_PORT: u16 = 32_767;

/// Why a claim did not happen.
pub(crate) struct ClaimFailure {
    why: Message,
    /// The keyboard is back on the default instance; false when the release after the failure failed too, and the claim
    /// stays so that its instance can still be released.
    released: bool,
}

/// What a start of the instances other than the shown one did.
#[derive(Default)]
pub(crate) struct Others {
    /// The instances it started, or tried to.
    tried: Vec<InstanceId>,
    /// The ones that did not start, and why.
    failed: Vec<(InstanceId, Message)>,
    /// The keyboards' instances whose port another program had taken, with the port each listens on now.
    moved: Vec<(InstanceId, u16)>,
}

/// How a thread about the keyboards ended.
pub(crate) enum KeyboardsDone {
    /// The claim runs, or why it was released again.
    Claimed {
        claim: Claim,
        preset: Option<String>,
        result: Result<(), ClaimFailure>,
    },
    /// The release ended: the claim goes from the settings once its instance is out (`out`), and stays when it is not.
    Released {
        claim: Claim,
        out: bool,
        result: Result<(), Message>,
    },
    /// A start brought up the other instances, before its own end; the session stays busy until that.
    Started(Others),
    /// A failed instance was started again from its row.
    Brought(Others),
    /// The single unit of an older app was moved, and the instances with no claim taken out.
    Migrated {
        migration: Option<Migration>,
        swept: Vec<InstanceId>,
    },
}

/// How an instance other than the shown one runs, at the last poll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OwnRun {
    Up,
    Down,
    Failed,
}

impl OwnRun {
    /// What the instance's status says.
    fn of(status: &Result<Status, ServiceError>) -> Self {
        match status {
            Ok(Status::Running | Status::Starting) => Self::Up,
            Ok(Status::Failed { .. }) => Self::Failed,
            _ => Self::Down,
        }
    }
}

/// What a thread needs to run the instances' kanatas, taken from the session when it starts.
pub(super) struct Kit<S> {
    systemd: Arc<S>,
    units: PathBuf,
    sandbox: Sandbox,
    config: PathBuf,
    state_dir: PathBuf,
    layout: LayoutId,
    wait: Duration,
    connect: Connect,
    /// The default instance's port.
    default_port: u16,
    /// The claims as they are once the change is made.
    claims: Vec<Claim>,
    /// The state file as it was: the preset each instance runs.
    state: State,
}

impl<S: Systemd> Kit<S> {
    /// The service of `instance`.
    pub(super) fn service(&self, instance: InstanceId) -> Service<Arc<S>> {
        Service::new(self.systemd.clone(), self.units.clone())
            .in_sandbox(self.sandbox.clone())
            .for_instance(instance)
    }

    /// Every instance: the default one first, then the claimed keyboards'.
    fn instances(&self) -> Vec<InstanceId> {
        iter::once(InstanceId::Default)
            .chain(self.claims.iter().map(Claim::id))
            .collect()
    }

    /// The setup of `instance` running `kanata`, with the devices and the port `claims` give it.
    fn setup(&self, kanata: &Path, instance: InstanceId, claims: &[Claim]) -> Setup {
        Setup {
            kanata: kanata.to_owned(),
            state_dir: self.state_dir.clone(),
            instance,
            devices: Devices::of(instance, claims),
            port: claims
                .iter()
                .find(|c| c.id() == instance)
                .map_or(self.default_port, |c| c.port),
            layout: self.layout,
            wait: self.wait,
        }
    }

    /// The preset `instance` runs: its own, else the default instance's, which a new claim starts on.
    pub(super) fn wanted(&self, instance: InstanceId) -> Option<String> {
        self.state
            .active(instance)
            .or_else(|| self.state.active(InstanceId::Default))
            .map(str::to_owned)
    }

    /// Runs `setup`'s instance on `wanted` when `up`, restarting it when it runs; else writes its config only, as the start
    /// at login does.
    fn bring(
        &self,
        store: &Store,
        setup: &Setup,
        wanted: Option<&str>,
        up: bool,
        uinput: &UinputAccess,
    ) -> Result<(), activate::Error> {
        if up {
            let port = setup.port;
            let service = self.service(setup.instance);
            activate::activate(
                store,
                &service,
                || (self.connect)(port),
                setup,
                wanted,
                uinput,
            )
            .map(drop)
        } else {
            activate::prepare(store, setup, wanted).map(drop)
        }
    }

    /// Starts `instance` on its preset. A keyboard's port that another program took meanwhile is given up for the next
    /// free one, which `claims` and `others` then hold (ADR 0029, "Ports"); a failure is logged and kept in `others`.
    fn start_one(
        &self,
        store: &Store,
        kanata: &Path,
        instance: InstanceId,
        claims: &mut [Claim],
        uinput: &UinputAccess,
        others: &mut Others,
    ) {
        let wanted = self.wanted(instance);
        others.tried.push(instance);
        let mut result = self.bring(
            store,
            &self.setup(kanata, instance, claims),
            wanted.as_deref(),
            true,
            uinput,
        );
        if matches!(result, Err(activate::Error::PortTaken(_)))
            && instance.is_keyboard()
            && let Some(port) = free_port(self.default_port, claims)
        {
            if let Some(claim) = claims.iter_mut().find(|c| c.id() == instance) {
                claim.port = port;
            }
            others.moved.push((instance, port));
            result = self.bring(
                store,
                &self.setup(kanata, instance, claims),
                wanted.as_deref(),
                true,
                uinput,
            );
        }
        if let Err(e) = result {
            log::error(&format!(
                "the kanata of the instance {instance} did not start: {e}"
            ));
            others.failed.push((instance, e.message()));
        }
    }

    /// Starts every instance but `shown`, which the start itself runs: a failure leaves the others.
    pub(super) fn start_others(
        &self,
        store: &Store,
        kanata: &Path,
        uinput: &UinputAccess,
        shown: InstanceId,
    ) -> Others {
        let mut claims = self.claims.clone();
        let mut others = Others::default();
        for instance in self.instances().into_iter().filter(|i| *i != shown) {
            self.start_one(store, kanata, instance, &mut claims, uinput, &mut others);
        }
        others
    }

    /// Stops every instance, the keyboards' first.
    ///
    /// # Errors
    /// The first systemd failure.
    pub(super) fn stop_all(&self) -> Result<(), ServiceError> {
        for instance in self.instances().into_iter().rev() {
            self.service(instance).stop()?;
        }
        Ok(())
    }

    /// Writes the config of every claimed keyboard's kanata and enables it: the start at login.
    ///
    /// # Errors
    /// The first failure.
    pub(super) fn enable_keyboards(
        &self,
        store: &Store,
        kanata: &Path,
    ) -> Result<(), activate::Error> {
        for claim in &self.claims {
            let setup = self.setup(kanata, claim.id(), &self.claims);
            activate::prepare(store, &setup, self.wanted(claim.id()).as_deref())?;
            self.service(claim.id())
                .enable(&activate::unit_spec(&setup))?;
        }
        Ok(())
    }

    /// Stops starting every claimed keyboard's kanata at login.
    ///
    /// # Errors
    /// The first systemd failure.
    pub(super) fn disable_keyboards(&self) -> Result<(), ServiceError> {
        for claim in &self.claims {
            self.service(claim.id()).disable()?;
        }
        Ok(())
    }

    /// Takes every claimed keyboard's instance out of systemd, before the undo takes the template.
    ///
    /// # Errors
    /// The first failure.
    pub(super) fn remove_keyboards(&self) -> Result<(), ServiceError> {
        for claim in &self.claims {
            self.service(claim.id()).remove_instance()?;
        }
        Ok(())
    }

    /// Moves the single unit of an older app to the default instance (ADR 0029, "Migration from the single unit").
    pub(super) fn migrate(&self, kanata: &Path, uinput: &UinputAccess) -> Option<Migration> {
        let service = self.service(InstanceId::Default);
        let setup = self.setup(kanata, InstanceId::Default, &self.claims);
        match migrate::migrate(
            &service,
            &*self.systemd,
            &activate::unit_spec(&setup),
            uinput,
        ) {
            Ok(done) => Some(done),
            Err(e) => {
                log::error(&format!("the single unit was not moved: {e}"));
                None
            }
        }
    }

    /// Takes out every keyboard's instance that has no claim, the one a release that failed half way or a claim deleted
    /// from the settings by hand left: its drop-in, its unit and its active file (ADR 0029, "Releasing a claim").
    pub(super) fn sweep(&self) -> Vec<InstanceId> {
        let orphans = self.orphans();
        for id in &orphans {
            log::info(&format!("taking out the instance {id}, which has no claim"));
            let service = self.service(*id);
            if let Err(e) = service.remove_instance() {
                // systemd may not know an instance whose template is gone: its files go all the same
                log::warn(&format!("the instance {id} was not taken out: {e}"));
                if let Err(e) = remove_dropin(&service.dropin_path()) {
                    log::error(&format!(
                        "the drop-in of the instance {id} was not deleted: {e}"
                    ));
                }
            }
            if let Err(e) = remove_file(&self.state_dir.join(active_file(*id))) {
                log::error(&format!(
                    "the active file of the instance {id} was not deleted: {e}"
                ));
            }
        }
        orphans
    }

    /// The keyboards' instances that have a drop-in or an active file and no claim.
    fn orphans(&self) -> Vec<InstanceId> {
        let claimed: BTreeSet<InstanceId> = self.claims.iter().map(Claim::id).collect();
        let mut orphans = BTreeSet::new();
        for (dir, prefix, suffix) in [
            (&self.state_dir, "active@", ".kbd"),
            (&self.units, UNIT_PREFIX, ".service.d"),
        ] {
            let Ok(entries) = fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name();
                let found = name
                    .to_str()
                    .and_then(|n| n.strip_prefix(prefix))
                    .and_then(|n| n.strip_suffix(suffix))
                    .and_then(InstanceId::parse);
                if let Some(id) = found
                    && id.is_keyboard()
                    && !claimed.contains(&id)
                {
                    orphans.insert(id);
                }
            }
        }
        orphans.into_iter().collect()
    }

    /// Whether there is anything for [`Kit::migrate`] or [`Kit::sweep`] to do: the old unit or its config, or an
    /// instance with no claim. Only files are read.
    fn has_work(&self) -> bool {
        self.units.join(LEGACY_UNIT_NAME).exists()
            || self.state_dir.join(ACTIVE_FILE).exists()
            || !self.orphans().is_empty()
    }

    /// Gives `claim`'s keyboard back to the default instance: its own instance is stopped and taken out of systemd, its file
    /// deleted, and the default instance's config written without the claim, restarting it when `up`. With no kanata the
    /// default's config is written at the next start. Whether the keyboard's instance is out, and how it all ended: once
    /// the instance is out, a default instance that does not start again is a failure of its own.
    fn release(
        &self,
        claim: &Claim,
        kanata: Option<&Path>,
        remaining: &[Claim],
        up: bool,
        uinput: &UinputAccess,
    ) -> (bool, Result<(), activate::Error>) {
        let out = self
            .service(claim.id())
            .remove_instance()
            .map_err(activate::Error::from)
            .and_then(|()| {
                remove_file(&self.state_dir.join(active_file(claim.id())))
                    .map_err(activate::Error::from)
            });
        if out.is_err() {
            return (false, out);
        }
        (true, self.give_back(kanata, remaining, up, uinput))
    }

    /// Writes the default instance's config with `remaining` claims, restarting it when `up`.
    fn give_back(
        &self,
        kanata: Option<&Path>,
        remaining: &[Claim],
        up: bool,
        uinput: &UinputAccess,
    ) -> Result<(), activate::Error> {
        let Some(kanata) = kanata else {
            return Ok(());
        };
        let store = Store::open(&self.config)?;
        let default = self.setup(kanata, InstanceId::Default, remaining);
        let wanted = self.wanted(InstanceId::Default);
        self.bring(&store, &default, wanted.as_deref(), up, uinput)
    }

    /// Runs `claim`, the last of the claims: both configs pass `kanata --check` before either is written, then the default
    /// instance is restarted without the keyboard and the keyboard's own started on the default's preset, when kanata runs
    /// (`up`); else both configs are written for the next start. A claim whose kanata does not start is released again.
    fn claim(
        &self,
        claim: &Claim,
        kanata: &Path,
        up: bool,
        enabled: bool,
        uinput: &UinputAccess,
    ) -> Result<(), ClaimFailure> {
        let refused = |why| ClaimFailure {
            why,
            released: true,
        };
        let store =
            Store::open(&self.config).map_err(|e| refused(activate::Error::Store(e).message()))?;
        let wanted = self.wanted(InstanceId::Default);
        let default = self.setup(kanata, InstanceId::Default, &self.claims);
        let own = self.setup(kanata, claim.id(), &self.claims);
        activate::verify(&store, &default, wanted.as_deref())
            .and_then(|()| activate::verify(&store, &own, wanted.as_deref()))
            .map_err(|e| refused(claim_message(&e)))?;
        let ran = self
            .bring(&store, &default, wanted.as_deref(), up, uinput)
            .and_then(|()| self.bring(&store, &own, wanted.as_deref(), up, uinput))
            .and_then(|()| {
                if enabled {
                    self.service(claim.id())
                        .enable(&activate::unit_spec(&own))
                        .map_err(activate::Error::from)
                } else {
                    Ok(())
                }
            });
        let Err(e) = ran else {
            return Ok(());
        };
        let before: Vec<Claim> = self
            .claims
            .iter()
            .filter(|c| c.instance != claim.instance)
            .cloned()
            .collect();
        let (released, back) = self.release(claim, Some(kanata), &before, up, uinput);
        if let Err(again) = back {
            log::error(&format!(
                "the failed claim was not given back whole: {again}"
            ));
        }
        Err(ClaimFailure {
            why: Message::ClaimFailed {
                detail: text::show(&e.message()).text,
            },
            released,
        })
    }
}

/// Deletes `path`; one that is not there is already gone.
fn remove_file(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// What the user reads of a claim refused before anything was written.
fn claim_message(e: &activate::Error) -> Message {
    match e {
        activate::Error::TextWhileClaimed => Message::ClaimTextPreset,
        other => other.message(),
    }
}

/// The first port above `default` and up to [`LAST_PORT`] that no claim has and nothing listens on. A default port set
/// at or above [`LAST_PORT`] already chose the ephemeral range, and the search goes on up from it.
fn free_port(default: u16, claims: &[Claim]) -> Option<u16> {
    let last = if default < LAST_PORT {
        LAST_PORT
    } else {
        u16::MAX
    };
    (default.saturating_add(1)..=last)
        .find(|port| !claims.iter().any(|c| c.port == *port) && !activate::port_in_use(*port))
}

/// The kinds of device a claimed name stands for, as the user reads them.
fn kinds_text(kinds: &[NodeKind]) -> String {
    let separator = text::show(&Message::ListSeparator).text;
    kinds
        .iter()
        .map(|kind| {
            text::show(&match kind {
                NodeKind::Keyboard => Message::NodeKeyboard,
                NodeKind::Mouse => Message::NodeMouse,
                NodeKind::Other => Message::NodeOther,
            })
            .text
        })
        .collect::<Vec<_>>()
        .join(&separator)
}

impl<S, E> Runner<S, E>
where
    S: Systemd + Send + Sync + 'static,
    E: Fn(Event),
{
    /// What a thread needs to run the instances, with the claims as the settings hold them now.
    pub(super) fn kit(&self) -> Kit<S> {
        Kit {
            systemd: self.parts.systemd.clone(),
            units: self.parts.dirs.units.clone(),
            sandbox: self.parts.sandbox.clone(),
            config: self.parts.dirs.config.clone(),
            state_dir: self.parts.dirs.state.clone(),
            layout: self.layout_check().current(),
            wait: self.parts.wait,
            connect: self.parts.connect.clone(),
            default_port: self.port(),
            claims: self.settings.value().keyboards.clone(),
            state: self.remembered.value().clone(),
        }
    }

    /// The devices `instance` reads.
    pub(super) fn devices_of(&self, instance: InstanceId) -> Devices {
        Devices::of(instance, &self.settings.value().keyboards)
    }

    /// The kanata program the last search found.
    pub(super) fn found_kanata(&self) -> Option<PathBuf> {
        match &self.looking.found {
            Some(Located::Found { path, .. }) => Some(path.clone()),
            _ => None,
        }
    }

    /// On a thread of its own, moves the single unit of an older app to the default instance once the search found
    /// kanata (unless a change of that unit is still on trial), and takes out the keyboards' instances that have no claim.
    /// The session is busy meanwhile; with nothing to do no thread starts.
    pub(super) fn migrate_unit(&mut self) {
        let kanata = self.found_kanata();
        let kit = self.kit();
        if self.state.busy || self.claim_status.busy || !kit.has_work() {
            return;
        }
        let uinput = self.parts.uinput.clone();
        self.begin_keyboards(true);
        let answer = Answer {
            input: self.input.clone(),
            fallback: Some(Input::KeyboardsDone(KeyboardsDone::Migrated {
                migration: None,
                swept: Vec::new(),
            })),
        };
        thread::spawn(move || {
            let migration = kanata.and_then(|kanata| kit.migrate(&kanata, &uinput()));
            let swept = kit.sweep();
            answer.send(Input::KeyboardsDone(KeyboardsDone::Migrated {
                migration,
                swept,
            }));
        });
    }

    /// Takes an input about the keyboards with a preset of their own.
    pub(super) fn handle_keyboards(&mut self, input: Input) {
        match input {
            Input::ClaimKeyboard(name, true) => self.claim(name),
            Input::ClaimKeyboard(name, false) => self.release(&name),
            Input::SwitchKeyboardPreset(instance, name) => {
                if self.show_instance(instance) {
                    self.handle_presets(Input::SwitchPreset(name));
                }
            }
            Input::ShowInstance(instance) => {
                self.show_instance(instance);
            }
            Input::StartKeyboard(instance) => self.start_keyboard(instance),
            Input::KeyboardsDone(done) => self.keyboards_done(done),
            // why: `handle` routes by area, so an input here that no arm takes was sent to the wrong one; it says so rather than vanish
            _ => log::error("an input reached the keyboards' handler, which does not take it"),
        }
    }

    /// Tells the frontend why a claim, a release, a switch or a show did not happen.
    pub(super) fn keyboards_refused(&self, why: Message) {
        log::info(&text::english(&why));
        (self.emit)(Event::KeyboardRefused(why));
    }

    /// Whether a change is on trial, or a record says one is: one that cannot be read is not taken for none.
    pub(super) fn on_trial(&self) -> bool {
        self.changes.revert_in.is_some()
            || !matches!(revert::read(&self.parts.dirs.state), Ok(None))
    }

    /// Why no claim or release can begin now: one is under way, or a start, a stop or an apply; or a change is on trial,
    /// whose revert puts back the instances as they were (ADR 0029).
    fn keyboards_blocked(&self) -> Option<Message> {
        if self.claim_status.busy || self.state.busy || self.changes.busy {
            return Some(Message::ClaimBusy);
        }
        self.on_trial().then_some(Message::ClaimPending)
    }

    /// Marks a thread about the keyboards under way: the session is busy, so no start, stop, apply or other claim begins
    /// until it ends. One that restarts the shown instance (`drops`) drops its link, which the poll after it makes again.
    fn begin_keyboards(&mut self, drops: bool) {
        self.claim_status.busy = true;
        self.state.busy = true;
        if drops {
            self.journal_stale = true;
            self.drop_link();
        }
        self.publish();
        self.publish_keyboards();
    }

    /// Writes the claims and tells the frontend.
    fn set_claims(&mut self, claims: Vec<Claim>) -> bool {
        let mut settings = self.settings.value().clone();
        settings.keyboards = claims;
        let set = self.settings.set(settings);
        if let Err(problem) = set {
            self.settings_problem(problem);
            return false;
        }
        (self.emit)(Event::Settings(self.settings.value().clone()));
        true
    }

    /// Shows `instance` in the window: its unit, its link, its preset and its changes. Not while the shown one has
    /// changes that are not applied or on trial, nor while a thread runs; refused with [`Event::KeyboardRefused`].
    /// Whether it is shown now.
    pub(super) fn show_instance(&mut self, instance: InstanceId) -> bool {
        if instance == self.shown {
            return true;
        }
        if instance.is_keyboard() && self.settings.value().claim(instance).is_none() {
            log::warn(&format!(
                "the instance {instance} has no claim, so it is not shown"
            ));
            return false;
        }
        if self.claim_status.busy || self.state.busy || self.changes.busy {
            self.keyboards_refused(Message::ClaimBusy);
            return false;
        }
        if self.changes.revert_in.is_some()
            || self
                .edits
                .as_ref()
                .is_some_and(kanata_gui_core::edits::Edits::is_dirty)
        {
            self.keyboards_refused(Message::InstanceChanges);
            return false;
        }
        self.set_shown(instance);
        true
    }

    /// Points the unit, the link and the watch at `instance`; nothing is read.
    pub(super) fn point_at(&mut self, instance: InstanceId) {
        log::info(&format!("showing the instance {instance}"));
        self.shown = instance;
        self.state.shown = instance;
        self.drop_link();
        self.watch = None;
        self.journal_stale = true;
        self.link_port = self.shown_port();
        self.last_reload = None;
        self.config_pid = None;
        self.start_watch();
    }

    /// Makes `instance` the shown one, with nothing of the one shown before kept.
    pub(super) fn set_shown(&mut self, instance: InstanceId) {
        self.point_at(instance);
        self.selected = None;
        self.edits = None;
        self.shown_layer = None;
        self.last_active = None;
        self.followed = None;
        self.listed = None;
        self.poll();
        // what the instance runs is what it ran last: the app wrote it
        self.running_preset = if self.state.unit.is_up() {
            self.active_preset()
        } else {
            None
        };
        self.running_kind = self
            .running_preset
            .as_deref()
            .and_then(|name| self.kind_of(name));
        self.read_preset();
        self.publish();
        self.publish_keyboards();
    }

    /// Gives the keyboard `name` a kanata of its own: the next instance number, and the first free port above the default
    /// instance's.
    fn claim(&mut self, name: String) {
        if let Some(why) = self.keyboards_blocked() {
            return self.keyboards_refused(why);
        }
        let claims = &self.settings.value().keyboards;
        if claims.iter().any(|c| c.name == name) {
            return self.keyboards_refused(Message::ClaimTwice { name });
        }
        let Some(kanata) = self.found_kanata() else {
            return self.keyboards_refused(Message::LoginUnitNoKanata);
        };
        let instance = claims
            .iter()
            .map(|c| c.instance)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let Some(port) = free_port(self.port(), claims) else {
            return self.keyboards_refused(Message::NoFreePort {
                first: self.port().saturating_add(1).min(LAST_PORT),
            });
        };
        let claim = Claim {
            name,
            instance,
            port,
        };
        let mut with = claims.clone();
        with.push(claim.clone());
        if !self.set_claims(with) {
            return;
        }
        let up = self.state.unit.is_up();
        let enabled = self.default_service().is_enabled().unwrap_or(false);
        let kit = self.kit();
        let preset = kit.wanted(InstanceId::Default);
        let uinput = self.parts.uinput.clone();
        self.begin_keyboards(self.shown == InstanceId::Default);
        let answer = Answer {
            input: self.input.clone(),
            fallback: Some(Input::KeyboardsDone(KeyboardsDone::Claimed {
                claim: claim.clone(),
                preset: None,
                result: Err(ClaimFailure {
                    why: Message::KeyboardInterrupted,
                    released: false,
                }),
            })),
        };
        thread::spawn(move || {
            let result = kit.claim(&claim, &kanata, up, enabled, &uinput());
            answer.send(Input::KeyboardsDone(KeyboardsDone::Claimed {
                claim,
                preset,
                result,
            }));
        });
    }

    /// Gives the keyboard `name` back to the default instance; the window shows the default instance first when it showed
    /// the keyboard's. The claim stays in the settings until the release worked.
    fn release(&mut self, name: &str) {
        if let Some(why) = self.keyboards_blocked() {
            return self.keyboards_refused(why);
        }
        let claims = self.settings.value().keyboards.clone();
        let Some(claim) = claims.iter().find(|c| c.name == name).cloned() else {
            return;
        };
        if self.shown == claim.id() && !self.show_instance(InstanceId::Default) {
            return;
        }
        let kit = self.kit();
        let remaining: Vec<Claim> = claims
            .into_iter()
            .filter(|c| c.instance != claim.instance)
            .collect();
        let kanata = self.found_kanata();
        let up = self.state.unit.is_up();
        let uinput = self.parts.uinput.clone();
        self.begin_keyboards(self.shown == InstanceId::Default);
        let answer = Answer {
            input: self.input.clone(),
            fallback: Some(Input::KeyboardsDone(KeyboardsDone::Released {
                claim: claim.clone(),
                out: false,
                result: Err(Message::KeyboardInterrupted),
            })),
        };
        thread::spawn(move || {
            let (out, result) = kit.release(&claim, kanata.as_deref(), &remaining, up, &uinput());
            answer.send(Input::KeyboardsDone(KeyboardsDone::Released {
                claim,
                out,
                result: result.map_err(|e| e.message()),
            }));
        });
    }

    /// Starts the instance of a claimed keyboard again, from its row: the shown one by a start of them all.
    fn start_keyboard(&mut self, instance: InstanceId) {
        if instance == self.shown {
            return self.start();
        }
        if let Some(why) = self.keyboards_blocked() {
            return self.keyboards_refused(why);
        }
        let Some(kanata) = self.found_kanata() else {
            return self.keyboards_refused(Message::LoginUnitNoKanata);
        };
        let kit = self.kit();
        let uinput = self.parts.uinput.clone();
        self.begin_keyboards(false);
        let answer = Answer {
            input: self.input.clone(),
            fallback: Some(Input::KeyboardsDone(KeyboardsDone::Brought(Others {
                tried: vec![instance],
                failed: vec![(instance, Message::KeyboardInterrupted)],
                moved: Vec::new(),
            }))),
        };
        thread::spawn(move || {
            let mut others = Others::default();
            match Store::open(&kit.config) {
                Ok(store) => {
                    let mut claims = kit.claims.clone();
                    kit.start_one(
                        &store,
                        &kanata,
                        instance,
                        &mut claims,
                        &uinput(),
                        &mut others,
                    );
                }
                Err(e) => {
                    others.tried.push(instance);
                    others
                        .failed
                        .push((instance, activate::Error::Store(e).message()));
                }
            }
            answer.send(Input::KeyboardsDone(KeyboardsDone::Brought(others)));
        });
    }

    /// Remembers the preset `instance` runs.
    fn remember_own(&mut self, instance: InstanceId, preset: Option<String>) {
        let mut state = self.remembered.value().clone();
        state.set_active(instance, preset);
        if let Err(problem) = self.remembered.set(state) {
            self.settings_problem(problem);
        }
    }

    /// A thread about the keyboards ended.
    fn keyboards_done(&mut self, done: KeyboardsDone) {
        if !matches!(done, KeyboardsDone::Started(_)) {
            self.claim_status.busy = false;
            self.state.busy = false;
        }
        match done {
            KeyboardsDone::Claimed {
                claim,
                preset,
                result,
            } => self.claimed(&claim, preset, result),
            KeyboardsDone::Released { claim, out, result } => {
                // an instance that is not out may still run: the claim stays, so that a release can be tried again
                if out {
                    let mut claims = self.settings.value().keyboards.clone();
                    claims.retain(|c| c.instance != claim.instance);
                    self.set_claims(claims);
                    self.remember_own(claim.id(), None);
                    self.own_problems.remove(&claim.id());
                }
                return self.keyboards_ended(result.err());
            }
            KeyboardsDone::Started(others) | KeyboardsDone::Brought(others) => {
                self.others_started(others);
            }
            KeyboardsDone::Migrated { migration, swept } => {
                if migration == Some(Migration::Done) {
                    log::info("moved kanata's single unit to the default instance");
                    self.publish_unit_login(None);
                }
                for instance in swept {
                    self.remember_own(instance, None);
                }
            }
        }
        self.keyboards_ended(None);
    }

    /// What follows the end of a thread about the keyboards: the instances are read again, and `why` told.
    fn keyboards_ended(&mut self, why: Option<Message>) {
        if let Some(why) = why {
            self.keyboards_refused(why);
        }
        self.poll();
        self.publish();
        self.publish_keyboards();
        self.restart_pending_change();
    }

    /// A claim ended: the keyboard runs its own kanata, or it is released and why is told.
    fn claimed(&mut self, claim: &Claim, preset: Option<String>, result: Result<(), ClaimFailure>) {
        match result {
            Ok(()) => {
                log::info(&format!("{:?} runs a kanata of its own", claim.name));
                self.remember_own(claim.id(), preset);
            }
            Err(failure) => {
                if failure.released {
                    let mut claims = self.settings.value().keyboards.clone();
                    claims.retain(|c| c.instance != claim.instance);
                    self.set_claims(claims);
                }
                self.keyboards_refused(failure.why);
            }
        }
    }

    /// The other instances were started: the ones that failed show why on their rows, and a keyboard whose port was taken
    /// keeps the one it moved to.
    fn others_started(&mut self, others: Others) {
        for instance in &others.tried {
            self.own_problems.remove(instance);
        }
        for (instance, why) in others.failed {
            self.own_problems.insert(
                instance,
                Message::InstanceStartFailed {
                    detail: text::show(&why).text,
                },
            );
        }
        if others.moved.is_empty() {
            return;
        }
        let mut claims = self.settings.value().keyboards.clone();
        let mut notes = Vec::new();
        for (instance, port) in others.moved {
            if let Some(claim) = claims.iter_mut().find(|c| c.id() == instance) {
                claim.port = port;
                notes.push(Message::PortMoved {
                    name: claim.name.clone(),
                    port,
                });
            }
        }
        if self.set_claims(claims) {
            for note in notes {
                self.keyboards_refused(note);
            }
        }
    }

    /// Reads how every instance but the shown one runs.
    pub(super) fn poll_keyboards(&mut self) {
        let kit = self.kit();
        self.own_runs = kit
            .instances()
            .into_iter()
            .filter(|id| *id != self.shown)
            .map(|id| (id, OwnRun::of(&kit.service(id).status())))
            .collect();
    }

    /// Whether any instance failed: the shown one, or another at the last poll.
    pub(super) fn any_failed(&self) -> bool {
        matches!(self.state.unit, Unit::Failed { .. })
            || self.own_runs.values().any(|run| *run == OwnRun::Failed)
    }

    /// Reads the machine's input devices, for the keyboards' section.
    pub(super) fn read_nodes(&mut self) {
        self.nodes = match self.parts.keyboards.nodes() {
            Ok(nodes) => Some(nodes),
            Err(e) => {
                log::warn(&format!("the input devices cannot be listed: {e}"));
                None
            }
        };
    }

    /// The kanata of `claim`, for its row.
    fn claim_kanata(&self, claim: &Claim) -> OwnKanata {
        let remembered = self.remembered.value();
        let id = claim.id();
        let (running, failed) = if id == self.shown {
            (
                self.state.unit.is_up(),
                matches!(self.state.unit, Unit::Failed { .. }),
            )
        } else {
            let run = self.own_runs.get(&id).copied().unwrap_or(OwnRun::Down);
            (run == OwnRun::Up, run == OwnRun::Failed)
        };
        OwnKanata {
            instance: id,
            port: claim.port,
            preset: remembered
                .active(id)
                .or_else(|| remembered.active(InstanceId::Default))
                .map(str::to_owned),
            running,
            failed,
            problem: if running {
                None
            } else {
                self.own_problems.get(&id).cloned()
            },
        }
    }

    /// Sends the keyboards with a preset of their own when they differ from the ones sent last.
    pub(super) fn publish_keyboards(&mut self) {
        let claims = &self.settings.value().keyboards;
        let nodes = self.nodes.as_deref().unwrap_or_default();
        let rows = devices::claim_rows(nodes, claims)
            .into_iter()
            .map(|row| ClaimRow {
                note: (row.devices > 1 || row.kinds.iter().any(|k| *k != NodeKind::Keyboard)).then(
                    || Message::ClaimNodes {
                        count: row.devices,
                        kinds: kinds_text(&row.kinds),
                    },
                ),
                own: row.claim.as_ref().map(|c| self.claim_kanata(c)),
                name: row.name,
                connected: row.connected,
                claimable: row.claimable,
            })
            .collect();
        let view = KeyboardClaims {
            rows,
            readable: self.nodes.is_some(),
            busy: self.claim_status.busy || self.state.busy,
            shown: self.shown,
        };
        if self.claim_status.sent.as_ref() != Some(&view) {
            self.claim_status.sent = Some(view.clone());
            (self.emit)(Event::Keyboards(Box::new(view)));
        }
    }
}

/// Deletes an instance's drop-in and its directory, which may be gone already.
fn remove_dropin(dropin: &Path) -> io::Result<()> {
    remove_file(dropin)?;
    let Some(dir) = dropin.parent() else {
        return Ok(());
    };
    match fs::remove_dir(dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
