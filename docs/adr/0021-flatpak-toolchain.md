# 0021: The Flatpak builds with the SDK's rust-stable extension

Status: accepted, 2026-12-09. Amends [ADR 0015](0015-packaging.md) (which of its lines said the Flatpak's compiler is at the version of `RUST_TOOLCHAIN` and that `rust-version` equals it: neither holds). Builds on [ADR 0016](0016-reproducible-offline-builds.md). #74 asked for the Flatpak and found it.

## Context
ADR 0015 pinned one `RUST_TOOLCHAIN` for every package build and said the workspace's `rust-version` equals it and equals what the Flatpak SDK extension provides, with a script check to keep the values equal. The tree has no `rust-version` in any `Cargo.toml` and no such script. The extension, `org.freedesktop.Sdk.Extension.rust-stable` on the freedesktop branch the KDE runtime names (25.08 for KDE 6.11), is rebuilt by Flathub and floats: its compiler was 1.98.1 when the Flatpak was written, while `RUST_TOOLCHAIN` was 1.100.0. The Flatpak cannot take the distro's compiler or rustup (the build has no network), and the extension is the one Rust that the SDK has.

## Decision
- The Flatpak is built with the compiler of the `rust-stable` extension, whatever its version. `RUST_TOOLCHAIN` is the toolchain of the native package builds only.
- The compiler's version is recorded, not pinned: the build writes `rustc --version` and `cargo --version` into the Flatpak (`/app/share/doc/<app id>/build-info`), and `scripts/package/flatpak.sh` publishes them in the build record beside the bundle (`<app id>-<version>-<arch>.buildinfo`) with the commits of the runtime, the SDK and the extension and the versions of flatpak and flatpak-builder. The reproduction check (`scripts/package/flatpak-compare.sh`) prints the two records when two builds of one commit differ, since Flathub moves those commits under one ref.
- The compiler must be at or above the workspace's minimum, which is what cargo enforces: a crate that sets a `rust-version` makes a build with an older compiler fail, and the Flatpak build in the release is the test that the extension's compiler is enough. The workspace sets no `rust-version` of its own, and none is added here.

## Consequences
- Two builds of one commit on different days can use different compilers, so their programs can differ; the record says so, and the comparison names it.
- A new release of the extension can break the Flatpak build without a change in this repository; the release's dry run finds it.
- ADR 0015's line on `rust-version` is replaced by the text of this record.

## Alternatives
- Pin the extension's commit: a manifest names the extension's branch, not a commit, and an old commit may leave Flathub.
- Install the pinned toolchain in the build from a source listed in `cargo-sources.json`: a second Rust distribution to keep in step, for a compiler the SDK already has.
- Add `rust-version` to the workspace at `RUST_TOOLCHAIN`: the Flatpak's compiler would be refused by it.
