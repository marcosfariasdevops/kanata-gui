//! Finding a kanata that is not ours, which would fight ours for the keyboard (#54).
//!
//! Three places are looked at: user units, system units, and bare processes. For each finding the result says what
//! the app can do: stop and disable a user unit that surely runs kanata; for a system unit or a process it cannot
//! stop (root's, or another user's), explain and give the exact command, since stopping it needs root and the app
//! never runs as root; for a unit that might run kanata, only an explanation.
//! See [ADR 0007](../../../docs/adr/0007-user-unit-and-foreign-kanata.md).

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::service::{Action, Scope, Systemd, SystemdError, UNIT_NAME, UnitProperties};

/// A running process, as read from `/proc/<pid>`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Process {
    pub pid: u32,
    /// `/proc/<pid>/comm`: the name, cut to 15 bytes by the kernel.
    pub comm: String,
    /// The target of `/proc/<pid>/exe`; absent when unreadable (another user's process, or gone).
    pub exe: Option<PathBuf>,
    /// The real uid from `/proc/<pid>/status`.
    pub uid: Option<u32>,
    /// `State: Z` in `/proc/<pid>/status`: dead, waiting to be reaped; holds no keyboard.
    pub zombie: bool,
    /// The text of `/proc/<pid>/cgroup` (empty when unreadable): a process of our unit has its name in it.
    pub cgroup: String,
}

/// Lists the running processes. [`ProcFs`] is the real one; tests point it at a temp dir.
pub trait ProcessLister {
    /// # Errors
    /// When the process table cannot be read.
    fn processes(&self) -> io::Result<Vec<Process>>;
}

/// A `/proc`-like directory.
#[derive(Debug, Clone)]
pub struct ProcFs {
    root: PathBuf,
}

impl ProcFs {
    /// `root` is `/proc`, or a directory laid out like it.
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }
}

fn status_field<'a>(status: &'a str, key: &str) -> Option<&'a str> {
    status.lines().find_map(|l| l.strip_prefix(key))
}

fn read_process(dir: &Path, pid: u32) -> Option<Process> {
    let comm = fs::read_to_string(dir.join("comm")).ok()?.trim().to_owned();
    let status = fs::read_to_string(dir.join("status")).unwrap_or_default();
    Some(Process {
        pid,
        comm,
        exe: fs::read_link(dir.join("exe")).ok(),
        uid: status_field(&status, "Uid:").and_then(|r| r.split_whitespace().next()?.parse().ok()),
        zombie: status_field(&status, "State:").is_some_and(|s| s.trim_start().starts_with('Z')),
        cgroup: fs::read_to_string(dir.join("cgroup")).unwrap_or_default(),
    })
}

impl ProcessLister for ProcFs {
    fn processes(&self) -> io::Result<Vec<Process>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(&self.root)?.flatten() {
            let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse().ok()) else {
                continue;
            };
            // a process can exit while we read it: skip what cannot be read
            out.extend(read_process(&entry.path(), pid));
        }
        out.sort_by_key(|p| p.pid);
        Ok(out)
    }
}

/// What a finding is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    UserUnit {
        unit: String,
        active: bool,
        enabled: bool,
    },
    SystemUnit {
        unit: String,
        active: bool,
        enabled: bool,
    },
    /// A unit whose name says kanata but whose `ExecStart` could not be read: it may run one.
    PossibleUnit { scope: Scope, unit: String },
    Process {
        pid: u32,
        exe: Option<PathBuf>,
        uid: Option<u32>,
    },
}

/// What can be done about a finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Remedy {
    /// The app can do it: [`stop_and_disable`] on this user unit.
    StopAndDisable { unit: String },
    /// The app cannot (it needs root, or the process is not under the app's control): show the user why and the
    /// command to run in a terminal.
    Command {
        explanation: String,
        command: String,
    },
    /// Not sure enough to offer an action: tell the user.
    Explain { explanation: String },
}

/// One other kanata and what to do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub kind: Kind,
    pub remedy: Remedy,
}

/// The result of [`detect`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detection {
    pub findings: Vec<Finding>,
    /// Places that could not be searched (no system bus, unreadable process table), as messages. A finding may
    /// hide behind one of them.
    pub skipped: Vec<String>,
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// A binary name that is kanata: `kanata` (what cargo and the distributions install), `kanata_cmd_allowed`, or a
/// Linux release artifact of upstream, `kanata_linux_*` (`kanata_linux_x64`, `kanata_linux_cmd_allowed_x64`; the
/// kernel's 15-byte `comm` cuts the longer ones, which the prefix still matches). Not any other `kanata_*`, and
/// never `kanata-gui` or `kanata_gui`.
fn is_kanata_binary(name: &str) -> bool {
    let name = name.trim_end_matches(" (deleted)");
    name == "kanata" || name == "kanata_cmd_allowed" || name.starts_with("kanata_linux_")
}

/// The executable of the raw `ExecStart` property: its `path=` field, which runs to the next ` ;` and so may
/// hold spaces. The `argv[]=` field is not used: it is the arguments joined by single spaces, so a word with a
/// space in it cannot be told from two.
fn exec_path(exec_start: &str) -> Option<&str> {
    let rest = exec_start.split_once("path=")?.1;
    let path = rest.split(" ;").next().unwrap_or(rest).trim();
    (!path.is_empty()).then_some(path)
}

fn name_looks_like_kanata(unit: &str) -> bool {
    let lower = unit.to_lowercase();
    lower.contains("kanata") && !lower.starts_with("kanata-gui") && !lower.starts_with("kanata_gui")
}

fn shell_word(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_.@:/".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

fn is_active(state: &str) -> bool {
    matches!(state, "active" | "activating" | "reloading")
}

fn unit_finding(scope: Scope, unit: &str, p: &UnitProperties, sure: bool) -> Finding {
    let active = is_active(&p.active_state);
    let enabled = p.enabled();
    if !sure {
        return Finding {
            kind: Kind::PossibleUnit {
                scope,
                unit: unit.to_owned(),
            },
            remedy: Remedy::Explain {
                explanation: format!(
                    "The service {unit} has kanata in its name but its command could not be read, so it may run another kanata. Check it with systemctl{} cat {}.",
                    if scope == Scope::User { " --user" } else { "" },
                    shell_word(unit)
                ),
            },
        };
    }
    match scope {
        Scope::User => Finding {
            kind: Kind::UserUnit {
                unit: unit.to_owned(),
                active,
                enabled,
            },
            remedy: Remedy::StopAndDisable {
                unit: unit.to_owned(),
            },
        },
        Scope::System => {
            let verb = if enabled { "disable --now" } else { "stop" };
            Finding {
                kind: Kind::SystemUnit {
                    unit: unit.to_owned(),
                    active,
                    enabled,
                },
                remedy: Remedy::Command {
                    explanation: format!(
                        "The system service {unit} runs another kanata. Stopping a system service needs root, and this app never runs as root: run the command in a terminal."
                    ),
                    command: format!("sudo systemctl {verb} {}", shell_word(unit)),
                },
            }
        }
    }
}

fn process_finding(p: &Process, own_uid: u32) -> Finding {
    let (explanation, command) = if p.uid == Some(own_uid) {
        (
            format!(
                "A kanata (process {}) runs under your user outside systemd. Close it where it was started, or end it with this command.",
                p.pid
            ),
            format!("kill {}", p.pid),
        )
    } else {
        let who = if p.uid == Some(0) {
            "root"
        } else {
            "another user"
        };
        (
            format!(
                "A kanata (process {}) runs as {who}. Ending it needs root, and this app never runs as root: run the command in a terminal.",
                p.pid
            ),
            format!("sudo kill {}", p.pid),
        )
    };
    Finding {
        kind: Kind::Process {
            pid: p.pid,
            exe: p.exe.clone(),
            uid: p.uid,
        },
        remedy: Remedy::Command {
            explanation,
            command,
        },
    }
}

fn is_kanata_process(p: &Process) -> bool {
    is_kanata_binary(&p.comm)
        || p.exe
            .as_ref()
            .and_then(|e| e.file_name())
            .and_then(|n| n.to_str())
            .is_some_and(is_kanata_binary)
}

/// Looks for another kanata.
///
/// - A service unit that is active, activating or enabled is looked at (one `list-units` and one
///   `list-unit-files` per scope, then one `systemctl show` for all candidates). It counts when its `ExecStart`
///   binary is kanata ([`is_kanata_binary`]); a unit with kanata in its name whose `ExecStart` cannot be read is
///   reported as possible, with an explanation and no action. A name alone never counts when the binary is known
///   not to be kanata.
/// - A process counts when its `comm` or the name of its `exe` is such a binary. Never reported: zombies,
///   every pid in `own_pids` (the caller passes our unit's main pid and its helpers, such as a running
///   `kanata --check`; our unit's main pid is added here too), a process whose cgroup names our unit, and the
///   main process of a unit already found (it is reported once, as the unit).
///
/// `own_uid` tells a process of the user from someone else's.
pub fn detect(
    systemd: &impl Systemd,
    procs: &impl ProcessLister,
    own_uid: u32,
    own_pids: &[u32],
) -> Detection {
    let mut findings = Vec::new();
    let mut skipped = Vec::new();
    let mut known: HashSet<u32> = own_pids.iter().copied().collect();
    match systemd.properties(Scope::User, UNIT_NAME) {
        Ok(p) => {
            known.insert(p.main_pid);
        }
        // the cgroup check below still keeps our kanata out of the findings
        Err(e) => skipped.push(format!("our unit: {e}")),
    }
    for scope in [Scope::User, Scope::System] {
        let candidates: Vec<String> = match systemd.list_services(scope) {
            Ok(units) => units
                .into_iter()
                .filter(|u| u.name != UNIT_NAME && (u.active || u.enabled))
                .map(|u| u.name)
                .collect(),
            Err(e) => {
                skipped.push(format!("{scope:?} units: {e}"));
                continue;
            }
        };
        let shown = match systemd.properties_many(scope, &candidates) {
            Ok(shown) => shown,
            Err(e) => {
                skipped.push(format!("{scope:?} units: {e}"));
                continue;
            }
        };
        for p in shown {
            if p.id == UNIT_NAME || !(is_active(&p.active_state) || p.enabled()) {
                continue;
            }
            let sure = match exec_path(&p.exec_start) {
                Some(path) if is_kanata_binary(basename(path)) => true,
                None if name_looks_like_kanata(&p.id) => false,
                Some(_) | None => continue,
            };
            known.insert(p.main_pid);
            findings.push(unit_finding(scope, &p.id, &p, sure));
        }
    }
    match procs.processes() {
        Ok(list) => findings.extend(
            list.iter()
                .filter(|p| {
                    !p.zombie
                        && !known.contains(&p.pid)
                        && !p.cgroup.contains(UNIT_NAME)
                        && is_kanata_process(p)
                })
                .map(|p| process_finding(p, own_uid)),
        ),
        Err(e) => skipped.push(format!("processes: {e}")),
    }
    Detection { findings, skipped }
}

/// Stops a foreign user unit and keeps it from starting at login.
///
/// # Errors
/// The first failing `systemctl` call.
pub fn stop_and_disable(systemd: &impl Systemd, unit: &str) -> Result<(), SystemdError> {
    systemd.action(Scope::User, Action::Stop, unit)?;
    systemd.action(Scope::User, Action::Disable, unit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::fake::{FakeSystemd, props};

    const KANATA_EXEC: &str = "{ path=/usr/bin/kanata ; argv[]=/usr/bin/kanata --cfg /home/u/kanata/k.kbd ; ignore_errors=no }";

    struct Procs(io::Result<Vec<Process>>);
    impl ProcessLister for Procs {
        fn processes(&self) -> io::Result<Vec<Process>> {
            match &self.0 {
                Ok(v) => Ok(v.clone()),
                Err(e) => Err(io::Error::new(e.kind(), e.to_string())),
            }
        }
    }

    fn none() -> Procs {
        Procs(Ok(vec![]))
    }

    fn proc(pid: u32, comm: &str, uid: u32) -> Process {
        Process {
            pid,
            comm: comm.into(),
            uid: Some(uid),
            ..Process::default()
        }
    }

    fn running(pid: u32, file_state: &str, exec: &str) -> UnitProperties {
        props("active", "running", "success", pid, file_state, exec)
    }

    #[test]
    fn nothing_else_running_finds_nothing() {
        let fake = FakeSystemd::default();
        fake.add(
            Scope::User,
            "pipewire.service",
            running(
                5,
                "enabled",
                "{ path=/usr/bin/pipewire ; argv[]=/usr/bin/pipewire }",
            ),
        );
        let d = detect(
            &fake,
            &Procs(Ok(vec![proc(5, "pipewire", 1000)])),
            1000,
            &[],
        );
        assert_eq!(
            d,
            Detection {
                findings: vec![],
                skipped: vec![]
            }
        );
    }

    #[test]
    fn a_user_unit_can_be_stopped_and_disabled_by_the_app() {
        let fake = FakeSystemd::default();
        fake.add(
            Scope::User,
            "kanata.service",
            running(77, "enabled", KANATA_EXEC),
        );
        let d = detect(&fake, &none(), 1000, &[]);
        assert_eq!(
            d.findings,
            [Finding {
                kind: Kind::UserUnit {
                    unit: "kanata.service".into(),
                    active: true,
                    enabled: true
                },
                remedy: Remedy::StopAndDisable {
                    unit: "kanata.service".into()
                },
            }]
        );
        stop_and_disable(&fake, "kanata.service").unwrap();
        let p = fake.properties(Scope::User, "kanata.service").unwrap();
        assert_eq!(
            (p.active_state.as_str(), p.unit_file_state.as_str()),
            ("inactive", "disabled")
        );
        assert_eq!(detect(&fake, &none(), 1000, &[]).findings, Vec::new());
    }

    #[test]
    fn enabled_runtime_counts_as_enabled_and_linked_does_not() {
        let fake = FakeSystemd::default();
        let off = |state: &str| props("inactive", "dead", "success", 0, state, KANATA_EXEC);
        fake.add(Scope::User, "a.service", off("enabled-runtime"));
        fake.add(Scope::User, "b.service", off("linked"));
        let d = detect(&fake, &none(), 1000, &[]);
        assert_eq!(d.findings.len(), 1);
        assert!(
            matches!(&d.findings[0].kind, Kind::UserUnit { unit, enabled: true, active: false } if unit == "a.service")
        );
    }

    #[test]
    fn a_system_unit_gets_the_command_to_run() {
        let fake = FakeSystemd::default();
        fake.add(
            Scope::System,
            "kanata.service",
            running(900, "enabled", KANATA_EXEC),
        );
        let d = detect(&fake, &Procs(Ok(vec![proc(900, "kanata", 0)])), 1000, &[]);
        assert_eq!(
            d.findings.len(),
            1,
            "the unit's main process is not reported twice"
        );
        let Remedy::Command {
            explanation,
            command,
        } = &d.findings[0].remedy
        else {
            panic!()
        };
        assert_eq!(command, "sudo systemctl disable --now kanata.service");
        assert!(explanation.contains("needs root"));
        assert!(matches!(d.findings[0].kind, Kind::SystemUnit { .. }));
    }

    #[test]
    fn an_active_system_unit_that_is_not_enabled_is_only_stopped() {
        let fake = FakeSystemd::default();
        fake.add(
            Scope::System,
            "kanata.service",
            running(900, "disabled", KANATA_EXEC),
        );
        let d = detect(&fake, &none(), 1000, &[]);
        let Remedy::Command { command, .. } = &d.findings[0].remedy else {
            panic!()
        };
        assert_eq!(command, "sudo systemctl stop kanata.service");
    }

    #[test]
    fn a_unit_is_found_by_its_binary_not_by_its_name_alone() {
        let fake = FakeSystemd::default();
        fake.add(
            Scope::User,
            "keys.service",
            running(5, "enabled", KANATA_EXEC),
        );
        // a kanata name around another program, and a path that only mentions kanata, are not kanata
        fake.add(
            Scope::User,
            "kanata-viewer.service",
            running(
                6,
                "enabled",
                "{ path=/usr/bin/viewer ; argv[]=/usr/bin/viewer }",
            ),
        );
        fake.add(
            Scope::User,
            "edit.service",
            running(
                7,
                "enabled",
                "{ path=/usr/bin/vim ; argv[]=/usr/bin/vim /home/u/kanata }",
            ),
        );
        let d = detect(&fake, &none(), 1000, &[]);
        let kinds: Vec<_> = d.findings.iter().map(|f| f.kind.clone()).collect();
        assert_eq!(
            kinds,
            [Kind::UserUnit {
                unit: "keys.service".into(),
                active: true,
                enabled: true
            }]
        );
    }

    #[test]
    fn a_kanata_name_with_an_unreadable_exec_start_is_only_possible() {
        let fake = FakeSystemd::default();
        fake.add(
            Scope::User,
            "kanata-extra.service",
            running(5, "enabled", ""),
        );
        fake.add(
            Scope::System,
            "my-kanata.service",
            running(6, "enabled", "garbage"),
        );
        fake.add(Scope::User, "unrelated.service", running(7, "enabled", ""));
        let d = detect(&fake, &none(), 1000, &[]);
        assert_eq!(d.findings.len(), 2);
        for f in &d.findings {
            assert!(matches!(f.kind, Kind::PossibleUnit { .. }));
            let Remedy::Explain { explanation } = &f.remedy else {
                panic!("{f:?}")
            };
            assert!(explanation.contains("may run another kanata"));
        }
    }

    #[test]
    fn a_path_with_spaces_is_read_from_the_path_field() {
        assert_eq!(
            exec_path(
                "{ path=/opt/my apps/kanata ; argv[]=/opt/my apps/kanata -c x ; ignore_errors=no }"
            ),
            Some("/opt/my apps/kanata")
        );
        assert_eq!(exec_path(""), None);
        let fake = FakeSystemd::default();
        fake.add(
            Scope::User,
            "k.service",
            running(
                5,
                "enabled",
                "{ path=/opt/my apps/kanata ; argv[]=/opt/my apps/kanata }",
            ),
        );
        assert_eq!(detect(&fake, &none(), 1000, &[]).findings.len(), 1);
    }

    #[test]
    fn units_are_read_with_one_show_per_scope() {
        let fake = FakeSystemd::default();
        for i in 0..20 {
            fake.add(
                Scope::User,
                &format!("u{i}.service"),
                running(i + 10, "enabled", "{ path=/bin/x }"),
            );
            fake.add(
                Scope::System,
                &format!("s{i}.service"),
                running(i + 100, "enabled", "{ path=/bin/x }"),
            );
        }
        // inactive and not enabled: not even looked at
        fake.add(
            Scope::User,
            "idle.service",
            props("inactive", "dead", "success", 0, "disabled", KANATA_EXEC),
        );
        let d = detect(&fake, &none(), 1000, &[]);
        assert_eq!(d.findings, Vec::new());
        assert_eq!(fake.batches(), 2);
    }

    #[test]
    fn our_own_unit_and_process_are_never_reported() {
        let fake = FakeSystemd::default();
        fake.add(Scope::User, UNIT_NAME, running(42, "enabled", KANATA_EXEC));
        fake.add(
            Scope::User,
            "kanata-gui-other.service",
            running(43, "enabled", "{ path=/usr/bin/kanata-gui }"),
        );
        let d = detect(
            &fake,
            &Procs(Ok(vec![
                proc(42, "kanata", 1000),
                proc(50, "kanata-gui", 1000),
            ])),
            1000,
            &[],
        );
        assert_eq!(d.findings, Vec::new(), "{d:?}");
    }

    #[test]
    fn pids_the_caller_passes_in_are_never_reported() {
        let fake = FakeSystemd::default();
        let d = detect(
            &fake,
            &Procs(Ok(vec![proc(60, "kanata", 1000), proc(61, "kanata", 1000)])),
            1000,
            &[60],
        );
        assert_eq!(d.findings.len(), 1);
        assert!(matches!(d.findings[0].kind, Kind::Process { pid: 61, .. }));
    }

    #[test]
    fn our_kanata_is_found_by_its_cgroup_when_systemd_cannot_be_asked() {
        let fake = FakeSystemd::default();
        fake.set_unreachable(true);
        let ours = Process {
            cgroup: "0::/user.slice/user-1000.slice/user@1000.service/app.slice/kanata-gui-kanata.service\n".into(),
            ..proc(70, "kanata", 1000)
        };
        let theirs = Process {
            cgroup: "0::/user.slice/user-1000.slice/user@1000.service/app.slice/kanata.service\n"
                .into(),
            ..proc(71, "kanata", 1000)
        };
        let d = detect(&fake, &Procs(Ok(vec![ours, theirs])), 1000, &[]);
        assert_eq!(d.findings.len(), 1);
        assert!(matches!(d.findings[0].kind, Kind::Process { pid: 71, .. }));
        assert_eq!(d.skipped.len(), 3, "{:?}", d.skipped);
    }

    #[test]
    fn zombies_are_skipped() {
        let fake = FakeSystemd::default();
        let z = Process {
            zombie: true,
            ..proc(80, "kanata", 1000)
        };
        assert_eq!(
            detect(&fake, &Procs(Ok(vec![z])), 1000, &[]).findings,
            Vec::new()
        );
    }

    #[test]
    fn a_bare_process_of_the_user_and_of_root() {
        let fake = FakeSystemd::default();
        let procs = Procs(Ok(vec![
            proc(100, "kanata", 1000),
            proc(200, "kanata_linux_cm", 0),
            proc(300, "kanata", 1001),
        ]));
        let d = detect(&fake, &procs, 1000, &[]);
        let commands: Vec<_> = d
            .findings
            .iter()
            .map(|f| match &f.remedy {
                Remedy::Command { command, .. } => command.clone(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(commands, ["kill 100", "sudo kill 200", "sudo kill 300"]);
        let Remedy::Command { explanation, .. } = &d.findings[1].remedy else {
            panic!()
        };
        assert!(explanation.contains("as root"));
    }

    #[test]
    fn only_known_kanata_binary_names_match() {
        for name in [
            "kanata",
            "kanata_cmd_allowed",
            "kanata_linux_x64",
            "kanata_linux_cmd_allowed_x64",
            "kanata (deleted)",
        ] {
            assert!(is_kanata_binary(name), "{name}");
        }
        for name in [
            "kanata-gui",
            "kanata_gui",
            "kanata_gui_helper",
            "kanata_foo",
            "kanata_windows_x64.exe",
            "kanatax",
            "xkanata",
        ] {
            assert!(!is_kanata_binary(name), "{name}");
        }
    }

    #[test]
    fn a_process_is_matched_by_its_exe_when_comm_differs() {
        let fake = FakeSystemd::default();
        let p = Process {
            exe: Some("/opt/k/kanata".into()),
            ..proc(9, "wrapper", 1000)
        };
        assert_eq!(
            detect(&fake, &Procs(Ok(vec![p])), 1000, &[]).findings.len(),
            1
        );
    }

    #[test]
    fn what_cannot_be_searched_is_reported() {
        let fake = FakeSystemd::default();
        fake.set_unreachable(true);
        let d = detect(&fake, &Procs(Err(io::Error::other("denied"))), 1000, &[]);
        assert_eq!(d.findings, Vec::new());
        assert_eq!(d.skipped.len(), 4, "{:?}", d.skipped);
        assert!(d.skipped.iter().any(|s| s.contains("denied")));
    }

    #[test]
    fn proc_fs_reads_a_proc_like_directory() {
        let root = std::env::temp_dir().join(format!("kanata-gui-proc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("123")).unwrap();
        fs::write(root.join("123/comm"), "kanata\n").unwrap();
        fs::write(
            root.join("123/status"),
            "Name:\tkanata\nState:\tS (sleeping)\nUid:\t0\t0\t0\t0\n",
        )
        .unwrap();
        fs::write(root.join("123/cgroup"), "0::/system.slice/kanata.service\n").unwrap();
        std::os::unix::fs::symlink("/usr/bin/kanata", root.join("123/exe")).unwrap();
        fs::create_dir_all(root.join("125")).unwrap();
        fs::write(root.join("125/comm"), "kanata\n").unwrap();
        fs::write(
            root.join("125/status"),
            "State:\tZ (zombie)\nUid:\t1000\t1000\t1000\t1000\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("124")).unwrap(); // gone: no comm
        fs::create_dir_all(root.join("self")).unwrap(); // not a pid
        fs::write(root.join("uptime"), "1").unwrap();
        let list = ProcFs::new(root.clone()).processes().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(
            list[0],
            Process {
                pid: 123,
                comm: "kanata".into(),
                exe: Some("/usr/bin/kanata".into()),
                uid: Some(0),
                zombie: false,
                cgroup: "0::/system.slice/kanata.service\n".into(),
            }
        );
        assert!(list[1].zombie);
        let d = detect(
            &FakeSystemd::default(),
            &ProcFs::new(root.clone()),
            1000,
            &[],
        );
        assert_eq!(d.findings.len(), 1, "the zombie is skipped");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn shell_words_are_quoted_when_needed() {
        assert_eq!(shell_word("kanata@x.service"), "kanata@x.service");
        assert_eq!(shell_word("a b'c"), "'a b'\\''c'");
    }
}
