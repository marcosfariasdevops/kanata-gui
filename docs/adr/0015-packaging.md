# 0015: Native packages for four distros and a Flatpak per frontend, with kanata built from source

Status: accepted, 2026-12-08. Amends [ADR 0006](0006-flatpak-sandbox.md) (native packages for four distros and a Flatpak per frontend are all release artefacts, and the Flatpak is not a Flathub submission) and [ADR 0003](0003-drive-kanata.md) (the packages bundle kanata, and the locate step finds that one first). Builds on [ADR 0002](0002-stack.md), [ADR 0009](0009-frontend-identity.md), [ADR 0014](0014-privileged-setup.md) and [ADR 0016](0016-reproducible-offline-builds.md). #8 asked for it. Amended by [ADR 0017](0017-release-builds-on-github.md): a tag's release builds on GitHub Actions or on the local runners, as `RELEASE_ON` says, and GitHub builds aarch64 natively on every tag. Partly superseded by [ADR 0019](0019-github-only.md): releases are published on GitHub only. Amended by [ADR 0024](0024-flatpak-toolchain.md): the Flatpak's compiler is the SDK extension's, and the workspace has no `rust-version`. Amended by [ADR 0036](0036-releases-tagged-on-github.md): the tag is made on GitHub after an approval.

## Context
The app ships to Linux desktops on Fedora, Debian, Ubuntu and Arch, and to anyone who prefers a Flatpak. It drives kanata, and kanata has to be there at the version the app is tested against ([docs/kanata.md](../kanata.md)). usbguard-gui, the sibling project, settled this in its ADR 0003 (packaging and releases), ADR 0005 (the Flatpak sandbox) and ADR 0027 (CI runs side by side), and then reworked it: its single package became one per frontend (its ADR 0024) and its reproducible builds came on day three (its ADR 0031), after the scripts had grown per repository. This record takes what worked there and settles the parts that cost it a rework before any package exists here.

The kanata facts, checked on 2026-12-08:
- No distro ships a usable kanata. Fedora has no package, only a third-party COPR. Arch has it only in the AUR. Debian sid and Ubuntu 26.04 have 1.9.0, which is below the pin, and Debian 13 (trixie) has none.
- Upstream publishes only x86_64 Linux binaries, with no signature.
- kanata is licensed LGPL-3.0-only (its [Cargo.toml](https://github.com/jtroo/kanata/blob/v1.12.0/Cargo.toml) and [LICENSE](https://github.com/jtroo/kanata/blob/v1.12.0/LICENSE)).

## Decision

### Targets
- Distros: Fedora 45, Debian 13, Ubuntu 26.04 and Arch. Each is built in a rootless Podman container of that distro, so the package links against the distro's own Qt and Kirigami. The images are fully qualified and pinned as `tag@sha256:...` (the digest of the tag's manifest list), so two builds of one release start from the same base. [ADR 0016](0016-reproducible-offline-builds.md) holds the rules for the build itself.
- Architectures: x86_64 on every tag. aarch64 runs natively on a tag for Fedora, Debian and Ubuntu; riscv64 and Arch's aarch64 run only by manual dispatch (ADR 0032); no exit criterion needs them.
- Formats: .rpm, .deb and an Arch package, plus the Flatpak below.

### Packages
- `kanata-gui-kde`, the KDE frontend, and `kanata-gui-common`, what the frontends share: the bundled kanata, `kanata-gui-ctl` ([ADR 0012](0012-revert-outlives-the-app.md)), the gettext catalog ([ADR 0011](0011-user-facing-text-in-core.md)), and from [ADR 0014](0014-privileged-setup.md) `kanata-gui-setup` with its polkit policy (action `dev.marcosfarias.KanataGui.setup`), the udev rule and the sysusers and modules-load entries. The three binaries sit in /usr/libexec/kanata-gui/. `kanata-gui-gnome` joins them later (#105). A frontend package depends on `kanata-gui-common` at exactly its own version. The split follows [ADR 0009](0009-frontend-identity.md), so a second frontend never renames a package, which is what cost usbguard-gui its alpha.1 users.
- There is no `-full` variant and no download of kanata at install time. #38, which asked for one, is closed.
- Library dependencies come from the binary. What the binary does not reveal (the QML modules the app imports, `systemd`, `polkit`) is listed per distro in one file, scripts/package/deps.sh, and nowhere else.
- Each package is tried after the build: installed with the distro's own installer into a bare container of the same image, where the build dependencies were never installed, and started offscreen. A runtime dependency the package did not declare fails there. The release uploads only after every try passed.

### kanata is built from source and bundled
- The build compiles kanata from the pinned submodule tag, `third_party/kanata` ([upstream kanata](../kanata.md)), with its default features: `tcp_server` in, `cmd` out. The other default features (`zippychord`, and two that only affect Windows) stay as upstream has them. It is built in the same container and with the same Rust toolchain as the app, for every target and architecture.
- It is installed at /usr/libexec/kanata-gui/kanata, out of the user's PATH, so it cannot be mistaken for a kanata the user installed. The packages' `kanata::locate` finds this one first (#106).
- `locate` ([ADR 0003](0003-drive-kanata.md), #53) still accepts a kanata on PATH when the user chooses it and it is at or above `PINNED_VERSION` in `crates/core/src/kanata.rs`.
- App presets never run commands. The `cmd` feature and `danger-enable-cmd` stay off in the bundled build, and no preset needs either (closes #44).
- Spike, whether kanata builds with the app's toolchain: kanata sets edition 2024 and no `rust-version`, so it needs Rust 1.85 or later. The toolchain this record pins for CXX-Qt is newer, so one `RUST_TOOLCHAIN` builds both and nothing else is installed. The dev image already builds kanata the same way at the same tag (`.forgejo/ci.Containerfile`).

### LGPL-3.0 obligations
kanata is a separate program the app runs as a process (a systemd unit), not a library linked into the app. The packages and the Flatpak still meet the LGPL as for a redistributed binary:
- The text of the LGPL-3.0 (and the GPL-3.0 it refers to) is installed with the binary, in the licence directory of each package (/usr/share/licenses or /usr/share/doc, by distro) and in the Flatpak.
- A source offer ships beside it, in a plain file in the same directory: the upstream repository, the exact tag, the submodule commit, the build command and the features, so the user can rebuild the same binary. The release also attaches the tag's source archive, so the offer does not depend on upstream staying online.
- The binary is a build of unmodified upstream source. A patch, if one is ever needed, is applied from a file in this repository, listed in the offer, and the user can replace the binary: the unit's path comes from the settings ([ADR 0007](0007-user-unit-and-foreign-kanata.md)), and `locate` takes a user's choice.
- The SBOM of each program (below) lists kanata and its crates with their licences.

### Flatpak
- One bundle per frontend, as a release artefact, on `org.kde.Platform`, with the same bundled kanata built from the same tag and features. It is not submitted to Flathub; #40 stays in the backlog.
- Its finish-args are those of [ADR 0006](0006-flatpak-sandbox.md): `--share=network` (kanata's TCP port is the host's loopback), `--talk-name=org.freedesktop.systemd1` and `--filesystem=xdg-config/systemd:create` (the host unit, whose `ExecStart` points into the Flatpak's files), `--talk-name=org.kde.keyboard` and `--filesystem=xdg-config/kxkbrc:ro` (the KDE layout source, which [ADR 0013](0013-desktop-integrations.md) keeps), and not `--talk-name=org.freedesktop.Flatpak`. [ADR 0009](0009-frontend-identity.md) adds `--filesystem=xdg-config/kanata-gui:create` and `--filesystem=~/.local/state/kanata-gui:create` (the shared data) and `--own-name=dev.marcosfarias.KanataGui.Background`. [ADR 0020](0020-tray-and-desktop-seams.md) adds `--talk-name=org.kde.StatusNotifierWatcher` (the tray) and `--talk-name=org.freedesktop.Notifications` (the notification when kanata fails). Display, IPC and `dri` grants are the usual ones for a Qt app.
- The uinput setup cannot be done from the sandbox ([ADR 0014](0014-privileged-setup.md)); the Flatpak shows the host commands instead.
- It builds offline: the crates of the app and of kanata come from sources listed from each Cargo.lock ([ADR 0016](0016-reproducible-offline-builds.md)). The Rust compiler comes from the Flatpak SDK's `rust-stable` extension, at whatever version it has ([ADR 0024](0024-flatpak-toolchain.md)).
- Because the unit points into the Flatpak's files, the app rewrites the unit on start, as [ADR 0006](0006-flatpak-sandbox.md) requires.

### Toolchain
- One `RUST_TOOLCHAIN` in packaging/package.env. Fedora and Arch take their own Rust when it is at that version; Debian and Ubuntu install it through rustup, because their rustc is too old for CXX-Qt.
- `RUST_TOOLCHAIN` is the toolchain of the native package builds. The workspace sets no `rust-version`; the crates' own make cargo refuse a compiler that is too old, and the Debian and Ubuntu release build is the test that the toolchain is enough. The Flatpak uses the SDK extension's compiler, which need not equal it ([ADR 0024](0024-flatpak-toolchain.md)).

### Release
- Versions come from tags: scripts/release/tag.sh tags `master` with the next version from the Conventional Commits headers. A version is `1.2.3`, `1.2.3-alpha.N` or `1.2.3-beta.N` and nothing else, because it ends up in package files, one of them sourced as shell.
- A `v*` tag runs, in order: the gate on the tagged commit; the build of every package and the Flatpaks; the reproduction check ([ADR 0016](0016-reproducible-offline-builds.md)); the try of each package in a bare distro container; a CycloneDX SBOM per program; and `SHA256SUMS` over every asset, signed with minisign (one small key file, no keyring, a one-line check). The public key is committed and attached to the release.
- It publishes on Forgejo, and on GitHub from the first release on (#104).
- The release token reaches the scripts through the environment, never as an argument.

### Scripts
The packaging scripts live in this repository (scripts/package, scripts/release, #101), each distro's dependency list in the one scripts/package/deps.sh. The project-setup standard is a reference for them, not their owner: usbguard-gui's scripts grew once per repository, and a fix there did not reach the others.

## Consequences
- A package a user installs is the one the release tested, and the kanata it runs is the version the app was tested against, on every distro.
- Every build compiles kanata, which adds its build time to each target; the cost is paid once per release, and a cache holds its crates.
- The project redistributes an LGPL binary and owns the source offer. Moving the pin ([docs/kanata.md](../kanata.md)) changes the offer's tag and commit; a script derives them from the submodule so the two cannot disagree.
- A distro that later ships kanata at or above the pin does not change the packages: the bundled one stays, and the user's PATH one is still a choice.
- No `-full` package and no install-time download means the packages work offline and have nothing to verify at install.
- Flathub's rule against post-install setup for core function ([ADR 0006](0006-flatpak-sandbox.md)) still keeps the Flatpak off Flathub; users who want it install the bundle from the release.
- Emulated aarch64 and riscv64 builds take a long time and run only on demand. The KDE Flatpak runtime has no riscv64 build, so that architecture has no Flatpak.

## Alternatives considered
- Two variants per distro (one with kanata, one without) and a pinned download of upstream's binary: the first doubles the packages, and the download has no signature to verify, only x86_64 builds and an install that needs the network. Rejected; #38 is closed.
- Depending on a distro's or a third party's kanata (COPR, AUR, the 1.9.0 in Debian sid and Ubuntu): not on every target, and below the pin where it exists.
- Enabling `cmd` in the bundled build so presets can run commands: a config would then run programs; presets never do ([ADR 0004](0004-config-ownership.md)).
- One bundled or static build for every distro (AppImage): Qt and Kirigami bundled, out of step with the desktop's theme and updates.
- Distro build services (OBS, Copr, PPA): each its own account and format, and builds away from the runner that tries them.
- Flathub as the Flatpak's home: see [ADR 0006](0006-flatpak-sandbox.md); #40 keeps the option.
