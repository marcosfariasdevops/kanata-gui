# scripts

Shell for what the build tool does not do: the dev box, checks, CI and git hooks. Every script runs from any directory (`sh scripts/<dir>/<name>.sh`); its header says what it takes.

<!-- standard:begin table -->
| Folder | What | Scripts |
| --- | --- | --- |
| `scripts/dev` | A dev machine | `setup.sh` (tea and its login, the hooks, the image and the toolbox), `box` (runs a command in the toolbox) |
| `scripts/check` | Checks CI runs | `commits.sh` and `commit-header.sh` (Conventional Commits), `docs.sh` (links and paths in the docs), `adr-index.sh` (prints `docs/adr/README.md`), `rust.sh` (fmt, clippy, tests, qmllint) |
| `scripts/ci` | The CI runner's host and its jobs | `image.sh` (builds the image the CI job and the toolbox share), `changes.sh` (whether a pull request's change needs a job's build), `target.sh` (a job's own build directory on the cache volume) |
| `scripts/hooks` | Git hooks (`core.hooksPath`) | `commit-msg`, `pre-commit` |
<!-- standard:end table -->

Beside the standard's: `scripts/check/boundary.sh` (the frontend boundary, [frontends](../docs/frontends.md)), `scripts/check/scripts.sh` (tests of it, of `i18n.sh` and of `install.sh`), `scripts/check/i18n.sh` (the text catalog, [ADR 0011](../docs/adr/0011-user-facing-text-in-core.md)), `scripts/check/install.sh` (lints the install layout, staged without a build) and `scripts/i18n` (`extract.sh` refreshes `po/kanata-gui.pot`, `words.sh` the KDE frontend's `Words`, `pseudo.sh` builds the pseudo-language of [testing](../docs/testing.md)).

Packaging and releases ([ADR 0015](../docs/adr/0015-packaging.md), [ADR 0016](../docs/adr/0016-reproducible-offline-builds.md)), all parameterised by `packaging/package.env` (the name, the packaged frontends, the targets, the toolchain, where kanata's submodule is):

| Folder | What | Scripts |
| --- | --- | --- |
| `scripts/package` | Packages | On the host, with podman: `run.sh <target> [arch] [frontend\|common]` (the packages of a frontend, default `kde`, with `kanata-gui-common`, or common alone, into `dist/`: builds the image, vendors the crates with the network, then builds with the network off), `repro.sh <target> [arch] [frontend\|common]` (builds a clone of `HEAD` twice apart and compares the packages), `smoke.sh <target> [arch] [frontend\|common]` (installs them in a bare container of the distro and runs them). Inside the container: `setup.sh` (the build dependencies, and Rust through rustup on Debian and Ubuntu), `vendor.sh <dir>` (the crates of both lockfiles, `cargo vendor`), `build.sh`, `stage.sh` (builds offline, then lays out one root per package from `packaging/install.manifest`, the one list of what each package installs; `--built <dir>` or `--placeholders` lay it out without a build), `native.sh` (a .deb, .rpm or Arch package per root), `try.sh`, `buildinfo.sh` (the build's record of its toolchain and installed packages). Helpers: `image.sh` (the distro images, pinned by digest), `family.sh`, `deps.sh` (each distro's build and runtime dependencies), `frontend.sh` (sourced: a frontend's package, app id and summary), `kanata.sh` (kanata's version, tag, commit and source offer, from the submodule), `epoch.sh` (`SOURCE_DATE_EPOCH`: the commit date), `catalog.sh` (compiles `po/*.po`), `compare.sh` (two directories of packages, byte for byte), `newest.sh` (the highest version among package files). The image `run.sh` builds in is `.forgejo/package-build.Containerfile` |
| `scripts/release` | Releases | `tag.sh` (tags the next version on `master`, or promotes the newest pre-release), `version.sh` (the version a build carries, which it validates), `assets.sh` (the files of a release, per target, the shared package once), `sbom.sh` (an SBOM per program), `kanata-source.sh` (the bundled kanata's source archive, which the release attaches for its source offer), `checksums.sh` (`SHA256SUMS`, signed with minisign), `upload.sh` and `fetch.sh` (the Forgejo release's assets), `github.sh` (the GitHub mirror's release), `foreign-matrix.sh` and `foreign-images.sh` (aarch64 and riscv64 by dispatch, `.forgejo/workflows/release-foreign.yml`); `.forgejo/workflows/release.yml` runs them on a `v*` tag |
