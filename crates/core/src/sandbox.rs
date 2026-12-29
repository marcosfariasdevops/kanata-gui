//! Whether the app runs in a Flatpak, and what changes there ([ADR 0006](../../../docs/adr/0006-flatpak-sandbox.md)).
//!
//! The caller reads `/.flatpak-info` and passes its text in; nothing here reads the environment. In a Flatpak the
//! host's user unit runs the kanata shipped in the Flatpak's files, so the unit's `ExecStart` names the host's path
//! to those files; the unit is rewritten at every start, so a reinstall between user and system (a new path) is
//! fixed by the next start. The journal and the uinput setup cannot be reached from the sandbox, so the app shows
//! the host command instead.

use std::path::{Path, PathBuf};

use crate::revert::CTL_PATH;
use crate::service::UNIT_PREFIX;
use crate::text::Message;

/// Where a Flatpak finds its own info file.
pub const FLATPAK_INFO: &str = "/.flatpak-info";

/// Where the app's own files are inside a Flatpak.
const APP_PREFIX: &str = "/app";

/// Where the Flatpak installs `kanata-gui-ctl` (packaging/flatpak), as the app sees it.
const FLATPAK_CTL: &str = "/app/libexec/kanata-gui/kanata-gui-ctl";

/// What the app runs in.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Sandbox {
    /// An ordinary process.
    #[default]
    None,
    /// A Flatpak.
    Flatpak {
        /// The host's path to the Flatpak's files: `<installation>/app/<id>/current/active/files`.
        files: PathBuf,
    },
}

impl Sandbox {
    /// Decides from the text of `/.flatpak-info`, `None` meaning the file does not exist.
    ///
    /// The files path comes from `[Instance] app-path`, which names one deployment
    /// (`<installation>/app/<id>/<arch>/<branch>/<commit>/files`) that the next update replaces; the unit points at
    /// `<installation>/app/<id>/current/active/files` instead, which follows the update. An info file that does not
    /// have that shape keeps the deployment's path.
    #[must_use]
    pub fn detect(flatpak_info: Option<&str>) -> Self {
        let Some(info) = flatpak_info else {
            return Self::None;
        };
        let value = |section: &str, key: &str| {
            let mut in_section = false;
            for line in info.lines().map(str::trim) {
                if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                    in_section = name == section;
                } else if in_section
                    && let Some((k, v)) = line.split_once('=')
                    && k.trim() == key
                {
                    return Some(v.trim().to_owned());
                }
            }
            None
        };
        let app_path = value("Instance", "app-path").unwrap_or_default();
        let id = value("Application", "name").unwrap_or_default();
        let files = app_path
            .rsplit_once(&format!("/app/{id}/"))
            .filter(|_| !id.is_empty())
            .map_or_else(
                || PathBuf::from(&app_path),
                |(root, _)| PathBuf::from(format!("{root}/app/{id}/current/active/files")),
            );
        Self::Flatpak { files }
    }

    /// Whether this is a Flatpak.
    #[must_use]
    pub fn is_flatpak(&self) -> bool {
        matches!(self, Self::Flatpak { .. })
    }

    /// The path the host's systemd must run for a file the app sees at `path`: a path under `/app` in a Flatpak
    /// becomes the same path under the Flatpak's files on the host; any other path, and every path outside a
    /// Flatpak, stays as it is.
    #[must_use]
    pub fn host_path(&self, path: &Path) -> PathBuf {
        match self {
            // an info file without the app's path leaves nothing to map to
            Self::Flatpak { files } if !files.as_os_str().is_empty() => path
                .strip_prefix(APP_PREFIX)
                .map_or_else(|_| path.to_path_buf(), |rest| files.join(rest)),
            Self::Flatpak { .. } | Self::None => path.to_path_buf(),
        }
    }

    /// `kanata-gui-ctl`, which the revert timer runs on the host ([ADR 0012](../../../docs/adr/0012-revert-outlives-the-app.md)): the
    /// package's path, or in a Flatpak the host's path to the one in its files ([`Self::host_path`]; with no files path to map
    /// to, the one in the sandbox).
    #[must_use]
    pub fn ctl_path(&self) -> PathBuf {
        match self {
            Self::None => PathBuf::from(CTL_PATH),
            Self::Flatpak { .. } => self.host_path(Path::new(FLATPAK_CTL)),
        }
    }

    /// The command that shows our units' journal on the host, every instance's (ADR 0029), for where the app cannot read it
    /// itself.
    #[must_use]
    pub fn journal_command() -> String {
        format!("journalctl --user -u '{UNIT_PREFIX}*'")
    }

    /// The commands that take the user out of the groups, for where the app cannot ask polkit: [`None`] where it can.
    #[must_use]
    pub fn uinput_removal_on_host(&self) -> Option<Vec<String>> {
        match self {
            Self::None => None,
            Self::Flatpak { .. } => Some(HOST_REMOVAL.map(str::to_owned).to_vec()),
        }
    }

    /// How the keyboard access is set up from here ([ADR 0014](../../../docs/adr/0014-privileged-setup.md)).
    #[must_use]
    pub fn uinput_setup(&self) -> UinputSetup {
        match self {
            Self::None => UinputSetup::Polkit,
            Self::Flatpak { .. } => {
                UinputSetup::HostCommands(HOST_SETUP.map(str::to_owned).to_vec())
            }
        }
    }
}

/// How the uinput access is set up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UinputSetup {
    /// The app's helper through pkexec.
    Polkit,
    /// The app cannot ask polkit: the user runs these on the host, then logs out and back in.
    HostCommands(Vec<String>),
}

/// Upstream's manual setup ([setup-linux.md at the pinned tag](https://github.com/jtroo/kanata/blob/v1.12.0/docs/setup-linux.md)).
const HOST_SETUP: [&str; 5] = [
    "sudo groupadd --force --system uinput",
    "sudo usermod -aG input,uinput $USER",
    "echo 'KERNEL==\"uinput\", MODE=\"0660\", GROUP=\"uinput\", OPTIONS+=\"static_node=uinput\"' | sudo tee /etc/udev/rules.d/99-kanata-gui.rules",
    "sudo udevadm control --reload-rules && sudo udevadm trigger",
    "echo uinput | sudo tee /etc/modules-load.d/kanata-gui.conf && sudo modprobe uinput",
];

/// What undoes the membership of [`HOST_SETUP`]; the groups, the udev rule and the module entry stay, which the package owns
/// ([ADR 0014](../../../docs/adr/0014-privileged-setup.md)).
const HOST_REMOVAL: [&str; 2] = [
    "sudo gpasswd -d $USER input",
    "sudo gpasswd -d $USER uinput",
];

impl UinputSetup {
    /// What the user is told in place of a prompt: the commands to run on the host, or nothing where polkit is asked.
    #[must_use]
    pub fn message(&self) -> Option<Message> {
        match self {
            Self::Polkit => None,
            Self::HostCommands(commands) => Some(Message::SetupOnHost {
                commands: commands.join("\n"),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = "[Application]\nname=dev.marcosfarias.KanataGui.Kde\nruntime=runtime/org.kde.Platform/x86_64/6.11\n\n[Instance]\ninstance-id=1\napp-path=/home/u/.local/share/flatpak/app/dev.marcosfarias.KanataGui.Kde/x86_64/stable/abc123/files\nflatpak-version=1.18.6\n";

    #[test]
    fn no_info_file_is_no_sandbox() {
        assert_eq!(Sandbox::detect(None), Sandbox::None);
        assert!(!Sandbox::None.is_flatpak());
    }

    #[test]
    fn the_files_follow_the_current_deployment_in_a_user_and_a_system_install() {
        let user = Sandbox::detect(Some(INFO));
        assert_eq!(
            user,
            Sandbox::Flatpak {
                files: "/home/u/.local/share/flatpak/app/dev.marcosfarias.KanataGui.Kde/current/active/files".into()
            }
        );
        let system = INFO.replace("/home/u/.local/share/flatpak", "/var/lib/flatpak");
        assert_eq!(
            Sandbox::detect(Some(&system)),
            Sandbox::Flatpak {
                files: "/var/lib/flatpak/app/dev.marcosfarias.KanataGui.Kde/current/active/files"
                    .into()
            }
        );
    }

    #[test]
    fn an_info_file_of_another_shape_keeps_the_deployment_path() {
        let odd = "[Instance]\napp-path=/odd/place/files\n";
        assert_eq!(
            Sandbox::detect(Some(odd)),
            Sandbox::Flatpak {
                files: "/odd/place/files".into()
            }
        );
    }

    #[test]
    fn a_path_under_app_moves_to_the_hosts_files_and_others_stay() {
        let flatpak = Sandbox::detect(Some(INFO));
        assert_eq!(
            flatpak.host_path(Path::new("/app/bin/kanata")),
            Path::new(
                "/home/u/.local/share/flatpak/app/dev.marcosfarias.KanataGui.Kde/current/active/files/bin/kanata"
            )
        );
        assert_eq!(
            flatpak.host_path(Path::new("/usr/bin/kanata")),
            Path::new("/usr/bin/kanata")
        );
        assert_eq!(
            Sandbox::None.host_path(Path::new("/app/bin/kanata")),
            Path::new("/app/bin/kanata")
        );
    }

    #[test]
    fn the_revert_program_is_the_packages_or_the_flatpaks_on_the_host() {
        assert_eq!(
            Sandbox::None.ctl_path(),
            Path::new("/usr/libexec/kanata-gui/kanata-gui-ctl")
        );
        assert_eq!(
            Sandbox::detect(Some(INFO)).ctl_path(),
            Path::new(
                "/home/u/.local/share/flatpak/app/dev.marcosfarias.KanataGui.Kde/current/active/files/libexec/kanata-gui/kanata-gui-ctl"
            )
        );
        // an info file with no path to the files: the program in the sandbox
        let empty = Sandbox::Flatpak {
            files: PathBuf::new(),
        };
        assert_eq!(
            empty.ctl_path(),
            Path::new("/app/libexec/kanata-gui/kanata-gui-ctl")
        );
    }

    #[test]
    fn a_flatpak_gets_host_commands_and_a_native_app_polkit() {
        assert_eq!(Sandbox::None.uinput_setup(), UinputSetup::Polkit);
        let UinputSetup::HostCommands(commands) = Sandbox::detect(Some(INFO)).uinput_setup() else {
            panic!("a Flatpak shows host commands");
        };
        assert!(commands.iter().all(|c| !c.contains("pkexec")));
        assert!(
            commands
                .iter()
                .any(|c| c.contains("usermod -aG input,uinput"))
        );
        assert_eq!(Sandbox::None.uinput_setup().message(), None);
        let Some(Message::SetupOnHost { commands }) =
            Sandbox::detect(Some(INFO)).uinput_setup().message()
        else {
            panic!("the host commands are a message");
        };
        assert_eq!(commands.lines().count(), 5);
        assert_eq!(
            Sandbox::journal_command(),
            "journalctl --user -u 'kanata-gui-kanata@*'"
        );
    }
}
