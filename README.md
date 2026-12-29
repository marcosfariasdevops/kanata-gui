# Kanata GUI

[![CI](https://github.com/marcosfariasdevops/kanata-gui/actions/workflows/ci.yml/badge.svg)](https://github.com/marcosfariasdevops/kanata-gui/actions/workflows/ci.yml)
[![release](https://github.com/marcosfariasdevops/kanata-gui/actions/workflows/release.yml/badge.svg)](https://github.com/marcosfariasdevops/kanata-gui/actions/workflows/release.yml)

A KDE (Kirigami) GUI for [kanata](https://github.com/jtroo/kanata), the keyboard remapper: see your keyboard and its layers, change what a key does, and run kanata as a systemd user service, without writing the config by hand. The app drives the `kanata` program and never reimplements its config language; it validates every config with `kanata --check` before it runs it. Built with Rust, [CXX-Qt](https://github.com/KDAB/cxx-qt) and [Kirigami](https://develop.kde.org/frameworks/kirigami/).

Home: <https://marcosfarias.dev/projects/kanata-gui>

## Features

- A keyboard view of the active preset, with the key labels of your own layout (read from XKB), and a tab per layer.
- A key edit panel: pick a key, change its action, with the output key searched by name or picked from categories.
- Pending changes: an applied change runs on trial, and the app asks you to Keep or Revert it. If you do nothing, an auto-revert timer restores the previous preset, even if the app is closed ([ADR 0012](docs/adr/0012-revert-outlives-the-app.md)).
- A list of presets.
- The active layer, highlighted live on the keyboard, from kanata's TCP server.
- First-run checks and a guided setup of the access kanata needs (the `uinput` and `input` groups), through polkit, never by running the app as root ([ADR 0014](docs/adr/0014-privileged-setup.md)).
- Diagnostics when kanata does not start: its state and the last lines of the journal.
- Settings.
- The text is translated: English and Portuguese (Brazil).

## Status

Pre-release: there is no 1.0 yet and the interface still changes. What is planned and in progress is in the [issues](https://github.com/marcosfariasdevops/kanata-gui/issues) and its [milestones](https://github.com/marcosfariasdevops/kanata-gui/milestones).

## Install

Add the [package repository](https://marcosfariasdevops.github.io/linux-packages/) for Fedora, Debian, Ubuntu or Arch once, then install `kanata-gui-kde` (KDE Plasma) or `kanata-gui-gnome` (GNOME) with `dnf`, `apt` or `pacman`. Updates then come with the rest of the system. The page has the commands for each distro.

To install by hand instead: packages for Fedora 45, Debian 13, Ubuntu 26.04 and Arch, for x86_64, and for aarch64 except Arch, come with each [release](https://github.com/marcosfariasdevops/kanata-gui/releases). A frontend package (`kanata-gui-kde` for KDE Plasma, `kanata-gui-gnome` for GNOME) needs the shared one (`kanata-gui-common`), which holds a kanata built from the pinned upstream source, so no other kanata is needed ([ADR 0015](docs/adr/0015-packaging.md)).

Each release has `SHA256SUMS`, signed with [minisign](https://jedisct1.github.io/minisign/). Check the signature with the key in the repository (`packaging/release/minisign.pub`), then the files:

```sh
minisign -Vm SHA256SUMS -x SHA256SUMS.sig -p minisign.pub
sha256sum --ignore-missing -c SHA256SUMS
```

Then install with your distro's tool, for example `sudo dnf install ./kanata-gui-*.rpm` on Fedora. The first time the app starts, its setup page asks for an administrator's password once to put you in the groups kanata needs; log out and back in afterwards.

### KDE appearance

The KDE frontend follows Qt Quick Controls styling. On a desktop with [KDE Union](https://github.com/KDE/union) installed, select it in Plasma's Application Style settings or test it for just this app after closing any running instance:

```sh
QT_QUICK_CONTROLS_STYLE=org.kde.union kanata-gui-kde
```

Union is optional (`plasma-union` on Fedora, `union` on Arch). On older distributions, or if its QML plugin is not available inside the app's runtime (including Flatpak), the app falls back to the desktop style if installed, then Basic. The GNOME frontend is unchanged.

## Using it

The [user guide](docs/user-guide.md) covers the setup, editing, applying with Keep or Revert, the emergency exit (press Left Ctrl, Space and Esc together and kanata stops) and undoing the setup.

**Read this before you set it up:** kanata needs your account in the `input` group, and a member of `input` lets every program that runs as you read every keystroke you type. See [ADR 0014](docs/adr/0014-privileged-setup.md).

## Build from source

Everything builds in a toolbox made from the CI image, so the host needs only podman and toolbox:

```sh
git clone --recurse-submodules https://github.com/marcosfariasdevops/kanata-gui.git && cd kanata-gui
sh scripts/dev/setup.sh                        # once: the image, its toolbox and the git hooks
sh scripts/dev/box cargo run -p kanata-gui-kde
```

## Documentation

- [docs/user-guide.md](docs/user-guide.md): setup, editing, apply and revert, undoing the setup.
- [docs/adr/](docs/adr/README.md): why things are as they are.
- [docs/testing.md](docs/testing.md): what is tested and how.
- [docs/frontends.md](docs/frontends.md): the session every frontend talks to.
- [docs/kanata.md](docs/kanata.md): the pinned kanata and where to read its protocol.
- [docs/glossary.md](docs/glossary.md): the words of the UI.
- [AGENTS.md](AGENTS.md): the working rules and the tooling.

## Contributing and security

See [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md). Report a vulnerability privately, as [SECURITY.md](SECURITY.md) says.

## Licence

GPL-3.0-or-later: see [LICENSE](LICENSE). The bundled kanata is LGPL-3.0-only ([ADR 0015](docs/adr/0015-packaging.md)), and so is its parser, which the frontends link to convert a text preset to an app preset: a frontend's binary is GPL-3.0-or-later AND LGPL-3.0-only ([ADR 0030](docs/adr/0030-convert-text-presets-with-kanata-parser.md)).

Kanata GUI exists because of [kanata](https://github.com/jtroo/kanata), by jtroo and its contributors.
