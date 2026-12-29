# 0016: Package builds are reproducible and build offline

Status: accepted, 2026-12-08. Builds on [ADR 0001](0001-dev-box.md) (the build runs in an image pinned like the dev box's), [ADR 0003](0003-drive-kanata.md) and [ADR 0015](0015-packaging.md) (what is packaged, and kanata built from source). Names the packages of [ADR 0009](0009-frontend-identity.md). #96 asked for it. Amended by [ADR 0026](0026-release-rebuilds-beside-the-build.md): the second build runs beside the first, and a comparison job judges the two. Amended by [ADR 0038](0038-shorter-release.md): of the native packages, the release builds the GNOME part a second time, not the KDE one.

## Context
A package that two builds of one commit make byte for byte alike lets anyone check that the file on a release is what the commit builds. Fedora asks the packages it builds to be reproducible, and Debian and Arch test their archives the same way. A build that fetches crates while it runs is not repeatable either: the network decides what goes in.

usbguard-gui learned this late. Its reproducible builds came on day three of packaging (its ADR 0031, reproducible package builds, with its issues #311 and #312), and each cause was a separate fix: the files' modification times, the build directory in the Arch package, the order of the bridge's C++ objects (the `cc` crate hashes the source's path), the modification times `rcc` embeds, and the order of Qt's libraries on the link line. Its native packages still need the network. Here every item holds from the first package, and the build is offline from the start.

kanata-gui builds two Rust trees: its own workspace and kanata, pinned as the submodule `third_party/kanata` ([ADR 0015](0015-packaging.md) builds it from source and bundles it). Each has its own `Cargo.lock`. Both locks were read for this record: kanata's [Cargo.lock](https://github.com/jtroo/kanata/blob/v1.12.0/Cargo.lock) lists only crates.io packages (no git source, no patch), and so does the workspace's `Cargo.lock`. Both can therefore be vendored with `cargo vendor`, and no build needs a git fetch.

## Decision

### The claim
Two builds of one commit give byte-identical packages. The proof is made in two places:
- The release rebuilds each target (fedora-45, debian-13, ubuntu-26.04, arch, and the Flatpak) from a fresh clone, at another path and with empty caches, and compares the second build with the first. The release publishes nothing while a gated package differs.
- Locally, a script (scripts/package/repro.sh, written in #101) builds a target twice the same way and compares the two with diffoscope; a difference goes to a file per package.

### What every build sets
- **One date.** `SOURCE_DATE_EPOCH` is the one in the environment, or else the commit date of `HEAD`. Cargo, `dpkg-deb` and `makepkg` read it. The staged files' modification times are set to it.
- **One source path.** The build runs from a copy of the files git lists at `/usr/src/kanata-gui`, wherever the checkout is. Cargo's target directory is reached through a fixed link, because cxx-qt generates the bridge's C++ there and the `cc` crate orders the objects of a library by a hash of their directory.
- **Remapped home paths.** The cargo and rustup homes are remapped to fixed names in `RUSTFLAGS` (`--remap-path-prefix`) and in `CFLAGS` and `CXXFLAGS` (`-ffile-prefix-map`), so panic messages, debug info and `__FILE__` do not carry the job's paths.
- **An rcc wrapper.** `rcc` embeds each resource's modification time unless `SOURCE_DATE_EPOCH` is set, and cxx-qt runs it with an empty environment. The build points cxx-qt (`QMAKE`) at a qmake whose libexec directory holds Qt's tools as they are and an `rcc` that sets the variable first.
- **The packagers' own inputs.** `rpmbuild` gets the macros that take the build time and the files' mtimes from the epoch, and a fixed build host. `makepkg` runs in a directory of a fixed name, not a random one, because the directory and the PKGBUILD's checksum go into `.BUILDINFO`.
- **A published record.** Each build writes a `.buildinfo`: the commit, the epoch, the toolchain and every installed package with its version, sorted. It is published with the packages and covered by the checksums file. Fedora and Arch install the day's packages, so a later rebuild starts from the versions this file lists.
- **Pinned inputs.** Base images are pinned by digest and the Rust toolchain by version, as the dev box is ([ADR 0001](0001-dev-box.md)). The version comes from one clone, not from the newest tag of a checkout, so a tag that arrives between two builds cannot change it.

### Offline
- A fetch step runs first and is the only step with the network. It vendors the crates of both lockfiles with `cargo vendor` into one directory (the workspace manifest, and kanata's with `--sync`), which is the build's input and is not committed. Each tree still builds against its own `Cargo.lock`.
- The build then runs `cargo build --release --locked --offline` with the network off: `podman run --network=none` on a host (scripts/package/run.sh), `unshare --net` in a release job, whose container is the target distro itself. A crate missing from the vendor directory fails the build instead of being fetched.
- The Flatpak's `cargo-sources.json` is generated from the same two lockfiles (flatpak-cargo-generator), and a check fails when the committed file differs from what the lockfiles give. A Flatpak build has no network by design, so it consumes that file the way the native builds consume the vendor directory.
- The system packages of the build (compiler, Qt development files) come from the pinned image, or from the distro's repositories in the fetch step; they are recorded in the `.buildinfo`.

### What the gate covers
- The gate fails on a difference in `kanata-gui-common` (the catalog, the licences, `kanata-gui-ctl`, `kanata-gui-setup` and the bundled kanata), which is pure Rust and data with no Qt.
- A frontend binary's difference is printed and does not fail yet. cxx-qt-build 0.10.0, the latest release, keeps the Qt modules in a `HashSet`, so the order of Qt's libraries on the link line changes with every process. The fix, KDAB/cxx-qt#1506 ("link the Qt modules in a sorted order"), was merged on main on 2026-11-13 and is in no release. The first cxx-qt release that carries it makes the frontend a failure again; #103 tracks that.
- `.buildinfo` files are left out of the comparison, and their difference is printed after a failure.

## Consequences
- Until a cxx-qt-build release carries #1506, the release proves the shared package and kanata, not the frontend's binary. The frontend is still built from fixed paths and a fixed date, so the known cause is the only one expected.
- A release builds every target twice from empty caches, so it takes about as long again. The second build runs in its own job, after the first.
- Fedora and Arch install the day's packages in both builds. A repository that moves between them fails the check; the `.buildinfo` difference says so, and the job runs again.
- The vendor directory holds crates for every platform in both lockfiles (kanata's lock includes its Windows and macOS dependencies), so the fetch is larger than the build needs. Only the build reads it.
- A build reads only what git lists, plus the vendor directory and the submodule's tree for kanata. An ignored file never reaches a package.
- Moving the kanata pin ([upstream kanata](../kanata.md)) or a dependency changes a lockfile; the fetch step and the Flatpak source check pick it up with no other edit.
- The scripts are written in #101 and the pipeline in #58 and #37; this record fixes what they must guarantee.

## Alternatives considered
- Build from the checkout and normalise the packages afterwards (`strip-nondeterminism`, `add-determinism`): it fixes times but not the order of objects in a binary, which follows from a path. usbguard-gui measured this.
- `-ffile-prefix-map` or `--remap-path-prefix` for the checkout alone: neither changes the hash the `cc` crate takes of a source's path, hence the fixed path.
- Compare only in a scheduled job: a release would publish what has not been compared.
- Let native builds use the network and make only the Flatpak offline: the build would depend on crates.io being up and unchanged on the day, and the vendor directory is cheap to make from lockfiles that exist anyway.
- Gate the frontend binary now with a local patch to cxx-qt-build: carrying a fork of the build crate costs more than printing the difference for a release or two.
