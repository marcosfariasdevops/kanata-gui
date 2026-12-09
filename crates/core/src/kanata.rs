//! Which kanata the app is built and tested against, and finding the one to run.

use std::io;
use std::process::{Child, Command};
use std::thread;
use std::time::Duration;

pub mod locate;
pub mod tcp;

/// The kanata release `third_party/kanata` pins and the dev image installs: the version the app is tested against and
/// the oldest it supports. `docs/kanata.md` says how to move it.
pub const PINNED_VERSION: &str = "1.12.0";

/// Spawns `command`, retrying briefly while its binary is busy: a binary that was just written (being installed, or a
/// test's fake) fails exec with ETXTBSY while any process forked in the meantime still holds the write descriptor.
pub(crate) fn spawn_retrying(command: &mut Command) -> io::Result<Child> {
    let mut attempts = 0;
    loop {
        match command.spawn() {
            Err(e) if e.kind() == io::ErrorKind::ExecutableFileBusy && attempts < 20 => {
                attempts += 1;
                thread::sleep(Duration::from_millis(10));
            }
            other => return other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PINNED_VERSION;
    use std::fs;
    use std::path::Path;

    fn repo_file(path: &str) -> String {
        let full = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(path);
        fs::read_to_string(&full).unwrap_or_else(|e| {
            panic!(
                "{}: {e} (is the submodule checked out? git submodule update --init)",
                full.display()
            )
        })
    }

    #[test]
    fn submodule_is_at_the_pinned_version() {
        let manifest = repo_file("third_party/kanata/Cargo.toml");
        let package = manifest
            .split("[package]")
            .nth(1)
            .expect("kanata's Cargo.toml has a [package] table");
        let version = package
            .lines()
            .find_map(|line| line.strip_prefix("version = "))
            .expect("kanata's [package] has a version");
        assert_eq!(version.trim_matches('"'), PINNED_VERSION);
    }

    #[test]
    fn dev_image_builds_the_pinned_version() {
        let containerfile = repo_file("containers/ci.Containerfile");
        let tag = format!("--branch v{PINNED_VERSION} ");
        assert!(
            containerfile.contains(&tag),
            "containers/ci.Containerfile does not build kanata {tag}"
        );
    }
}
