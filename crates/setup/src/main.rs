//! The helper's input and output: it reads its arguments, `PKEXEC_UID`, `/proc/self/status`, `/etc/passwd` and
//! `/etc/group`, runs `/usr/bin/gpasswd` for each group to change, and prints what it did. Every decision is the
//! library's (`kanata_gui_setup`, which says what the threat model asks of each step).

use std::env;
use std::fs;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::process::{Command, ExitCode, Stdio};

use kanata_gui_setup::{
    RELOGIN, Refusal, Refused, Step, caller, effective_uid, plan, report, verb,
};

/// The only program the helper runs, by its absolute path: a `PATH` is never searched.
const GPASSWD: &str = "/usr/bin/gpasswd";

fn read(path: &str) -> Result<String, Refused> {
    fs::read_to_string(path).map_err(|e| Refused {
        refusal: Refusal::Unreadable,
        detail: format!("cannot read {path}: {e}"),
    })
}

/// Prints a line of the report. println! would panic on a closed pipe after the groups changed, and the exit code
/// would then say the run failed.
fn say(line: &str) {
    // why: the change is made whether or not anyone reads the report; the exit code is what the app reads
    writeln!(io::stdout(), "{line}").ok();
}

fn run() -> Result<(), Refused> {
    // why: the caller chose the working directory; nothing below reads a relative path, and gpasswd should not start in it
    env::set_current_dir("/").map_err(|e| Refused {
        refusal: Refusal::Unreadable,
        detail: format!("cannot change to /: {e}"),
    })?;
    let args: Vec<_> = env::args_os().skip(1).collect();
    let verb = verb(&args.iter().map(|a| a.as_bytes()).collect::<Vec<_>>())?;
    let euid = effective_uid(&read("/proc/self/status")?);
    let pkexec_uid = env::var_os("PKEXEC_UID");
    let caller = caller(
        euid,
        pkexec_uid.as_ref().map(|v| v.as_bytes()),
        &read("/etc/passwd")?,
    )?;
    let steps = plan(verb, &caller.name, &read("/etc/group")?)?;
    let mut changed = false;
    for step in &steps {
        if let Step::Change { group, flag } = step {
            let status = Command::new(GPASSWD)
                .arg(flag)
                .arg(&caller.name)
                .arg(group)
                .env_clear()
                .current_dir("/")
                .stdin(Stdio::null())
                .status()
                .map_err(|e| Refused {
                    refusal: Refusal::Gpasswd,
                    detail: format!("cannot run {GPASSWD}: {e}"),
                })?;
            if !status.success() {
                return Err(Refused {
                    refusal: Refusal::Gpasswd,
                    detail: format!("{GPASSWD} {flag} {} {group} failed: {status}", caller.name),
                });
            }
            changed = true;
        }
        say(&report(verb, &caller.name, step));
    }
    if changed {
        say(RELOGIN);
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(refused) => {
            eprintln!("kanata-gui-setup: {refused}");
            ExitCode::from(refused.refusal.code())
        }
    }
}
