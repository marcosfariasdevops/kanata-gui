//! Finding a kanata that is not ours, which would fight ours for the keyboard (#54).
//!
//! Three places are looked at: user units, system units, and bare processes. For each finding the result says what
//! the app can do: stop and disable a user unit; for a system unit or a process it cannot stop (root's, or another
//! user's), explain and give the exact command, since stopping it needs root and the app never runs as root.
//! See [ADR 0009](../../../docs/adr/0009-user-unit-and-foreign-kanata.md).

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::service::{Action, Scope, Systemd, SystemdError, UNIT_NAME, UnitProperties};

/// A running process, as read from `/proc/<pid>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    /// `/proc/<pid>/comm`: the name, cut to 15 bytes by the kernel.
    pub comm: String,
    /// The target of `/proc/<pid>/exe`; absent when unreadable (another user's process, or gone).
    pub exe: Option<PathBuf>,
    /// The real uid from `/proc/<pid>/status`.
    pub uid: Option<u32>,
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

fn read_process(dir: &Path, pid: u32) -> Option<Process> {
    let comm = fs::read_to_string(dir.join("comm")).ok()?.trim().to_owned();
    let uid = fs::read_to_string(dir.join("status")).ok().and_then(|s| {
        s.lines()
            .find_map(|l| l.strip_prefix("Uid:"))
            .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
    });
    Some(Process {
        pid,
        comm,
        exe: fs::read_link(dir.join("exe")).ok(),
        uid,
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

/// A binary name that is kanata: the release `kanata` or a build such as `kanata_cmd_allowed`; not `kanata-gui`.
fn is_kanata_binary(name: &str) -> bool {
    let name = name.trim_end_matches(" (deleted)");
    name == "kanata" || name.starts_with("kanata_")
}

/// Whether the raw `ExecStart` property runs a kanata: its `path=` or the first word of its `argv[]=`.
fn runs_kanata(exec_start: &str) -> bool {
    let field = |key: &str| {
        let rest = exec_start.split_once(key)?.1;
        Some(rest.split(" ;").next().unwrap_or(rest).trim())
    };
    let path = field("path=").is_some_and(|p| is_kanata_binary(basename(p)));
    let argv0 = field("argv[]=")
        .and_then(|a| a.split_whitespace().next())
        .is_some_and(|w| is_kanata_binary(basename(w)));
    path || argv0
}

fn name_looks_like_kanata(unit: &str) -> bool {
    let lower = unit.to_lowercase();
    lower.contains("kanata") && !lower.starts_with("kanata-gui")
}

fn shell_word(word: &str) -> String {
    if !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.@:/\\".contains(c))
        && !word.contains('\\')
    {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

fn unit_finding(scope: Scope, unit: &str, p: &UnitProperties) -> Finding {
    let active = matches!(
        p.active_state.as_str(),
        "active" | "activating" | "reloading"
    );
    let enabled = p.unit_file_state == "enabled";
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

/// Looks for another kanata: user and system service units that run one (by a name containing `kanata`, or by an
/// `ExecStart` whose binary is kanata) and are active or enabled, and bare processes named kanata. Our unit and
/// our kanata's process are never reported; a process that is a found unit's main process is reported once, as the
/// unit. `own_uid` tells a process of the user from someone else's.
pub fn detect(systemd: &impl Systemd, procs: &impl ProcessLister, own_uid: u32) -> Detection {
    let mut findings = Vec::new();
    let mut skipped = Vec::new();
    let mut known: HashSet<u32> = HashSet::new();
    match systemd.properties(Scope::User, UNIT_NAME) {
        Ok(p) => {
            known.insert(p.main_pid);
        }
        Err(e) => skipped.push(format!("our unit: {e}")),
    }
    for scope in [Scope::User, Scope::System] {
        let units = match systemd.list_services(scope) {
            Ok(units) => units,
            Err(e) => {
                skipped.push(format!("{scope:?} units: {e}"));
                continue;
            }
        };
        for unit in units.iter().filter(|u| u.as_str() != UNIT_NAME) {
            let p = match systemd.properties(scope, unit) {
                Ok(p) => p,
                Err(e) => {
                    skipped.push(format!("{unit}: {e}"));
                    continue;
                }
            };
            let live = matches!(
                p.active_state.as_str(),
                "active" | "activating" | "reloading"
            ) || p.unit_file_state == "enabled";
            if live && (name_looks_like_kanata(unit) || runs_kanata(&p.exec_start)) {
                known.insert(p.main_pid);
                findings.push(unit_finding(scope, unit, &p));
            }
        }
    }
    match procs.processes() {
        Ok(list) => {
            for p in list.iter().filter(|p| {
                !known.contains(&p.pid)
                    && (is_kanata_binary(&p.comm)
                        || p.exe.as_ref().is_some_and(|e| {
                            e.file_name()
                                .and_then(|n| n.to_str())
                                .is_some_and(is_kanata_binary)
                        }))
            }) {
                findings.push(process_finding(p, own_uid));
            }
        }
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
            exe: None,
            uid: Some(uid),
        }
    }

    #[test]
    fn nothing_else_running_finds_nothing() {
        let fake = FakeSystemd::default();
        fake.add(
            Scope::User,
            "pipewire.service",
            props(
                "active",
                "running",
                "success",
                5,
                "enabled",
                "{ path=/usr/bin/pipewire ; argv[]=/usr/bin/pipewire }",
            ),
        );
        let d = detect(&fake, &Procs(Ok(vec![proc(5, "pipewire", 1000)])), 1000);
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
            props("active", "running", "success", 77, "enabled", KANATA_EXEC),
        );
        let d = detect(&fake, &none(), 1000);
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
        // once stopped and disabled it is no longer a conflict
        assert_eq!(detect(&fake, &none(), 1000).findings, Vec::new());
    }

    #[test]
    fn a_system_unit_gets_the_command_to_run() {
        let fake = FakeSystemd::default();
        fake.add(
            Scope::System,
            "kanata.service",
            props("active", "running", "success", 900, "enabled", KANATA_EXEC),
        );
        let d = detect(&fake, &Procs(Ok(vec![proc(900, "kanata", 0)])), 1000);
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
            props("active", "running", "success", 900, "disabled", KANATA_EXEC),
        );
        let d = detect(&fake, &none(), 1000);
        let Remedy::Command { command, .. } = &d.findings[0].remedy else {
            panic!()
        };
        assert_eq!(command, "sudo systemctl stop kanata.service");
    }

    #[test]
    fn a_unit_with_another_name_is_found_by_its_exec_start() {
        let fake = FakeSystemd::default();
        fake.add(
            Scope::User,
            "keys.service",
            props("active", "running", "success", 5, "enabled", KANATA_EXEC),
        );
        fake.add(
            Scope::User,
            "kanata_cmd.service",
            props(
                "inactive",
                "dead",
                "success",
                0,
                "disabled",
                "{ path=/bin/true ; argv[]=/bin/true }",
            ),
        );
        fake.add(
            Scope::User,
            "edit.service",
            props(
                "active",
                "running",
                "success",
                6,
                "enabled",
                "{ path=/usr/bin/vim ; argv[]=/usr/bin/vim /home/u/kanata }",
            ),
        );
        let d = detect(&fake, &none(), 1000);
        let units: Vec<_> = d.findings.iter().map(|f| f.kind.clone()).collect();
        assert_eq!(
            units,
            [Kind::UserUnit {
                unit: "keys.service".into(),
                active: true,
                enabled: true
            }]
        );
    }

    #[test]
    fn our_own_unit_and_process_are_never_reported() {
        let fake = FakeSystemd::default();
        fake.add(
            Scope::User,
            UNIT_NAME,
            props("active", "running", "success", 42, "enabled", KANATA_EXEC),
        );
        fake.add(
            Scope::User,
            "kanata-gui-other.service",
            props(
                "active",
                "running",
                "success",
                43,
                "enabled",
                "{ path=/usr/bin/kanata-gui }",
            ),
        );
        let d = detect(
            &fake,
            &Procs(Ok(vec![
                proc(42, "kanata", 1000),
                proc(50, "kanata-gui", 1000),
            ])),
            1000,
        );
        assert!(d.findings.is_empty(), "{d:?}");
    }

    #[test]
    fn a_bare_process_of_the_user_and_of_root() {
        let fake = FakeSystemd::default();
        let procs = Procs(Ok(vec![
            proc(100, "kanata", 1000),
            proc(200, "kanata_cmd_allo", 0),
            proc(300, "kanata", 1001),
        ]));
        let d = detect(&fake, &procs, 1000);
        let commands: Vec<_> = d
            .findings
            .iter()
            .map(|f| match &f.remedy {
                Remedy::Command { command, .. } => command.clone(),
                Remedy::StopAndDisable { .. } => panic!(),
            })
            .collect();
        assert_eq!(commands, ["kill 100", "sudo kill 200", "sudo kill 300"]);
        let Remedy::Command { explanation, .. } = &d.findings[1].remedy else {
            panic!()
        };
        assert!(explanation.contains("as root"));
    }

    #[test]
    fn a_process_is_matched_by_its_exe_when_comm_differs() {
        let fake = FakeSystemd::default();
        let p = Process {
            pid: 9,
            comm: "wrapper".into(),
            exe: Some("/opt/k/kanata".into()),
            uid: Some(1000),
        };
        assert_eq!(detect(&fake, &Procs(Ok(vec![p])), 1000).findings.len(), 1);
    }

    #[test]
    fn what_cannot_be_searched_is_reported() {
        let fake = FakeSystemd::default();
        fake.set_unreachable(true);
        let d = detect(&fake, &Procs(Err(io::Error::other("denied"))), 1000);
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
        fs::write(root.join("123/status"), "Name:\tkanata\nUid:\t0\t0\t0\t0\n").unwrap();
        std::os::unix::fs::symlink("/usr/bin/kanata", root.join("123/exe")).unwrap();
        fs::create_dir_all(root.join("124")).unwrap(); // gone: no comm
        fs::create_dir_all(root.join("self")).unwrap(); // not a pid
        fs::write(root.join("uptime"), "1").unwrap();
        let list = ProcFs::new(root.clone()).processes().unwrap();
        assert_eq!(
            list,
            [Process {
                pid: 123,
                comm: "kanata".into(),
                exe: Some("/usr/bin/kanata".into()),
                uid: Some(0)
            }]
        );
        let d = detect(&FakeSystemd::default(), &ProcFs::new(root.clone()), 1000);
        assert_eq!(d.findings.len(), 1);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn shell_words_are_quoted_when_needed() {
        assert_eq!(shell_word("kanata@x.service"), "kanata@x.service");
        assert_eq!(shell_word("a b'c"), "'a b'\\''c'");
    }
}
