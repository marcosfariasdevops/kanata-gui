//! The keyboards with a preset of their own ([ADR 0029](../../../../docs/adr/0029-a-preset-per-keyboard.md)): a claim gives
//! a keyboard a kanata instance of its own, a release gives the keyboard back to the default instance, and a switch runs
//! another preset on a claimed keyboard's instance. Each runs on a thread of its own, as a start does. Start, Stop and the
//! start at login act on every instance; the window, the tray, the changes and their countdown stay the default
//! instance's.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use kanata_gui_core::activate::{self, Setup, active_file};
use kanata_gui_core::devices::{self, NodeKind};
use kanata_gui_core::instance::InstanceId;
use kanata_gui_core::kanata::locate::Located;
use kanata_gui_core::kbd::Devices;
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::log;
use kanata_gui_core::revert;
use kanata_gui_core::sandbox::Sandbox;
use kanata_gui_core::service::migrate::{self, Migration};
use kanata_gui_core::service::{Service, ServiceError, Status, Systemd, UinputAccess};
use kanata_gui_core::settings::{Claim, State};
use kanata_gui_core::store::Store;
use kanata_gui_core::text::{self, Message};

use super::{Answer, Input, Runner};
use crate::parts::Connect;
use crate::state::{ClaimRow, Event, KeyboardClaims, OwnKanata};

/// The highest port a claim takes: the ones above are the kernel's ephemeral ports (ADR 0029).
const LAST_PORT: u16 = 32_767;

/// How the thread of a claim, a release or a switch ended.
pub(crate) enum KeyboardsDone {
    /// The claim runs, or why it was released again.
    Claimed {
        claim: Claim,
        preset: Option<String>,
        result: Result<(), Message>,
    },
    /// The release ended; the claim is gone from the settings either way.
    Released {
        instance: InstanceId,
        result: Result<(), Message>,
    },
    /// The keyboard's kanata runs `preset`, or why not.
    Switched {
        instance: InstanceId,
        preset: String,
        result: Result<(), Message>,
    },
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

    /// The port `instance` listens on.
    fn port(&self, instance: InstanceId) -> u16 {
        self.claims
            .iter()
            .find(|c| c.id() == instance)
            .map_or(self.default_port, |c| c.port)
    }

    /// The setup of `instance` running `kanata`, with the devices `claims` give it.
    fn setup(&self, kanata: &Path, instance: InstanceId, claims: &[Claim]) -> Setup {
        Setup {
            kanata: kanata.to_owned(),
            state_dir: self.state_dir.clone(),
            instance,
            devices: Devices::of(instance, claims),
            port: self.port(instance),
            layout: self.layout,
            wait: self.wait,
        }
    }

    /// The preset `instance` runs: its own, else the default instance's, which a new claim starts on.
    fn wanted(&self, instance: InstanceId) -> Option<String> {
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

    /// Starts every claimed keyboard's kanata, after the default one: a failure is logged and leaves the others.
    pub(super) fn start_keyboards(&self, store: &Store, kanata: &Path, uinput: &UinputAccess) {
        for claim in &self.claims {
            let setup = self.setup(kanata, claim.id(), &self.claims);
            let wanted = self.wanted(claim.id());
            if let Err(e) = self.bring(store, &setup, wanted.as_deref(), true, uinput) {
                log::error(&format!(
                    "the kanata of {:?} did not start: {e}",
                    claim.name
                ));
            }
        }
    }

    /// Stops every claimed keyboard's kanata.
    ///
    /// # Errors
    /// The first systemd failure.
    pub(super) fn stop_keyboards(&self) -> Result<(), ServiceError> {
        for claim in &self.claims {
            self.service(claim.id()).stop()?;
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

    /// Gives `claim`'s keyboard back to the default instance: its own instance is stopped and taken out of systemd, its file
    /// deleted, and the default instance's config written without the claim, restarting it when `up`. With no kanata the
    /// default's config is written at the next start.
    fn release(
        &self,
        claim: &Claim,
        kanata: Option<&Path>,
        remaining: &[Claim],
        up: bool,
        uinput: &UinputAccess,
    ) -> Result<(), activate::Error> {
        self.service(claim.id()).remove_instance()?;
        match fs::remove_file(self.state_dir.join(active_file(claim.id()))) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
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
    ) -> Result<(), Message> {
        let store = Store::open(&self.config).map_err(|e| activate::Error::Store(e).message())?;
        let wanted = self.wanted(InstanceId::Default);
        let default = self.setup(kanata, InstanceId::Default, &self.claims);
        let own = self.setup(kanata, claim.id(), &self.claims);
        activate::verify(&store, &default, wanted.as_deref())
            .and_then(|()| activate::verify(&store, &own, wanted.as_deref()))
            .map_err(|e| claim_message(&e))?;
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
        if let Err(again) = self.release(claim, Some(kanata), &before, up, uinput) {
            log::error(&format!("the failed claim was not released: {again}"));
        }
        Err(Message::ClaimFailed {
            detail: text::show(&e.message()).text,
        })
    }
}

/// What the user reads of a claim refused before anything was written.
fn claim_message(e: &activate::Error) -> Message {
    match e {
        activate::Error::TextWhileClaimed => Message::ClaimTextPreset,
        other => other.message(),
    }
}

/// The first port above `default` and up to [`LAST_PORT`] that no claim has and nothing listens on.
fn free_port(default: u16, claims: &[Claim]) -> Option<u16> {
    (default.saturating_add(1)..=LAST_PORT)
        .find(|port| !claims.iter().any(|c| c.port == *port) && !activate::port_in_use(*port))
}

/// The kinds of device a claimed name stands for, as the user reads them.
fn kinds_text(kinds: &[NodeKind]) -> String {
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
        .join(", ")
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

    /// The devices the default instance reads.
    pub(super) fn default_devices(&self) -> Devices {
        Devices::of(InstanceId::Default, &self.settings.value().keyboards)
    }

    /// The kanata program the last search found.
    fn found_kanata(&self) -> Option<PathBuf> {
        match &self.looking.found {
            Some(Located::Found { path, .. }) => Some(path.clone()),
            _ => None,
        }
    }

    /// Moves the single unit of an older app to the default instance, once the search found kanata, unless a change of
    /// that unit is still on trial.
    pub(super) fn migrate_unit(&mut self) {
        let Some(kanata) = self.found_kanata() else {
            return;
        };
        if self.kit().migrate(&kanata, &(self.parts.uinput)()) == Some(Migration::Done) {
            log::info("moved kanata's single unit to the default instance");
            self.poll();
            self.publish_unit_login(None);
        }
    }

    /// Takes an input about the keyboards with a preset of their own.
    pub(super) fn handle_keyboards(&mut self, input: Input) {
        match input {
            Input::ClaimKeyboard(name, true) => self.claim(name),
            Input::ClaimKeyboard(name, false) => self.release(&name),
            Input::SwitchKeyboardPreset(instance, name) => self.switch_keyboard(instance, name),
            Input::KeyboardsDone(done) => self.keyboards_done(done),
            // why: `handle` routes by area, so an input here that no arm takes was sent to the wrong one; it says so rather than vanish
            _ => log::error("an input reached the keyboards' handler, which does not take it"),
        }
    }

    /// Tells the frontend why a claim, a release or a switch did not happen.
    fn keyboards_refused(&self, why: Message) {
        log::info(&text::english(&why));
        (self.emit)(Event::KeyboardRefused(why));
    }

    /// Why no claim, release or switch can begin now: one is under way, or a start, a stop or an apply; or a change is on
    /// trial, whose revert puts back the instances as they were (ADR 0029).
    fn keyboards_blocked(&self) -> Option<Message> {
        if self.state.busy || self.changes.busy {
            return Some(Message::ClaimBusy);
        }
        // a record that cannot be read is not taken for none
        if self.changes.revert_in.is_some()
            || !matches!(revert::read(&self.parts.dirs.state), Ok(None))
        {
            return Some(Message::ClaimPending);
        }
        None
    }

    /// Marks a claim, a release or a switch under way; one that restarts the default instance drops its link, which the
    /// poll after it makes again.
    fn begin_keyboards(&mut self, touches_default: bool) {
        self.keyboards_busy = true;
        if touches_default {
            self.state.busy = true;
            self.journal_stale = true;
            self.drop_link();
            self.publish();
        }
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
            return self.keyboards_refused(Message::ClaimFailed {
                detail: text::show(&Message::PortTaken { port: LAST_PORT }).text,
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
        let enabled = self.service().is_enabled().unwrap_or(false);
        let kit = self.kit();
        let preset = kit.wanted(InstanceId::Default);
        let uinput = self.parts.uinput.clone();
        self.begin_keyboards(true);
        let answer = Answer {
            input: self.input.clone(),
            fallback: Some(Input::KeyboardsDone(KeyboardsDone::Claimed {
                claim: claim.clone(),
                preset: None,
                result: Err(interrupted()),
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

    /// Gives the keyboard `name` back to the default instance.
    fn release(&mut self, name: &str) {
        if let Some(why) = self.keyboards_blocked() {
            return self.keyboards_refused(why);
        }
        let claims = self.settings.value().keyboards.clone();
        let Some(claim) = claims.iter().find(|c| c.name == name).cloned() else {
            return;
        };
        let kit = self.kit();
        let remaining: Vec<Claim> = claims
            .into_iter()
            .filter(|c| c.instance != claim.instance)
            .collect();
        if !self.set_claims(remaining.clone()) {
            return;
        }
        let kanata = self.found_kanata();
        let up = self.state.unit.is_up();
        let uinput = self.parts.uinput.clone();
        self.begin_keyboards(true);
        let instance = claim.id();
        let answer = Answer {
            input: self.input.clone(),
            fallback: Some(Input::KeyboardsDone(KeyboardsDone::Released {
                instance,
                result: Err(interrupted()),
            })),
        };
        thread::spawn(move || {
            let result = kit
                .release(&claim, kanata.as_deref(), &remaining, up, &uinput())
                .map_err(|e| e.message());
            answer.send(Input::KeyboardsDone(KeyboardsDone::Released {
                instance,
                result,
            }));
        });
    }

    /// Runs the preset `name` on the claimed keyboard's kanata of `instance`, and on no other: restarted when kanata runs,
    /// else written for the next start.
    fn switch_keyboard(&mut self, instance: InstanceId, name: String) {
        if let Some(why) = self.keyboards_blocked() {
            return self.keyboards_refused(why);
        }
        if self.settings.value().claim(instance).is_none() {
            return;
        }
        let Some(kanata) = self.found_kanata() else {
            return self.keyboards_refused(Message::LoginUnitNoKanata);
        };
        let up = self.state.unit.is_up() || self.own_up.contains(&instance);
        let kit = self.kit();
        let uinput = self.parts.uinput.clone();
        self.begin_keyboards(false);
        let answer = Answer {
            input: self.input.clone(),
            fallback: Some(Input::KeyboardsDone(KeyboardsDone::Switched {
                instance,
                preset: name.clone(),
                result: Err(interrupted()),
            })),
        };
        thread::spawn(move || {
            let result = Store::open(&kit.config)
                .map_err(activate::Error::Store)
                .and_then(|store| {
                    let setup = kit.setup(&kanata, instance, &kit.claims);
                    kit.bring(&store, &setup, Some(&name), up, &uinput())
                })
                .map_err(|e| e.message());
            answer.send(Input::KeyboardsDone(KeyboardsDone::Switched {
                instance,
                preset: name,
                result,
            }));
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

    /// A claim, a release or a switch ended.
    fn keyboards_done(&mut self, done: KeyboardsDone) {
        let touched_default = !matches!(done, KeyboardsDone::Switched { .. });
        self.keyboards_busy = false;
        if touched_default {
            self.state.busy = false;
        }
        match done {
            KeyboardsDone::Claimed {
                claim,
                preset,
                result: Ok(()),
            } => {
                log::info(&format!("{:?} runs a kanata of its own", claim.name));
                self.remember_own(claim.id(), preset);
            }
            KeyboardsDone::Claimed {
                claim,
                result: Err(why),
                ..
            } => {
                let mut claims = self.settings.value().keyboards.clone();
                claims.retain(|c| c.instance != claim.instance);
                self.set_claims(claims);
                self.keyboards_refused(why);
            }
            KeyboardsDone::Released { instance, result } => {
                self.remember_own(instance, None);
                if let Err(why) = result {
                    self.keyboards_refused(why);
                }
            }
            KeyboardsDone::Switched {
                instance,
                preset,
                result,
            } => match result {
                Ok(()) => self.remember_own(instance, Some(preset)),
                Err(why) => self.keyboards_refused(why),
            },
        }
        self.poll();
        self.publish();
        self.publish_keyboards();
    }

    /// Reads which claimed keyboards' kanatas run.
    pub(super) fn poll_keyboards(&mut self) {
        let claims: Vec<InstanceId> = self
            .settings
            .value()
            .keyboards
            .iter()
            .map(Claim::id)
            .collect();
        self.own_up = claims
            .into_iter()
            .filter(|id| {
                self.service()
                    .for_instance(*id)
                    .status()
                    .is_ok_and(|status| matches!(status, Status::Running | Status::Starting))
            })
            .collect();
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

    /// Sends the keyboards with a preset of their own when they differ from the ones sent last.
    pub(super) fn publish_keyboards(&mut self) {
        let claims = &self.settings.value().keyboards;
        let remembered = self.remembered.value();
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
                own: row.claim.as_ref().map(|c| OwnKanata {
                    instance: c.id(),
                    port: c.port,
                    preset: remembered
                        .active(c.id())
                        .or_else(|| remembered.active(InstanceId::Default))
                        .map(str::to_owned),
                    running: self.own_up.contains(&c.id()),
                }),
                name: row.name,
                connected: row.connected,
                claimable: row.claimable,
            })
            .collect();
        let view = KeyboardClaims {
            rows,
            readable: self.nodes.is_some(),
            busy: self.keyboards_busy || self.state.busy,
        };
        if self.keyboards_sent.as_ref() != Some(&view) {
            self.keyboards_sent = Some(view.clone());
            (self.emit)(Event::Keyboards(Box::new(view)));
        }
    }
}

/// The answer of a thread that ended without one.
fn interrupted() -> Message {
    Message::IoFailed {
        detail: "the keyboard's thread ended without an answer".to_owned(),
    }
}
