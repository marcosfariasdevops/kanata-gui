# 0032: riscv64 and Arch's aarch64 packages are built on demand

Status: accepted, 2026-12-09. Amends [ADR 0017](0017-release-builds-on-github.md) and [ADR 0019](0019-github-only.md) (the packages `release.yml` does not build now have a path). #102 asked for it.

## Context
`release.yml` builds aarch64 natively for Fedora 45, Debian 13 and Ubuntu 26.04 on every tag. Two kinds of package were left with no path since the Forgejo qemu dispatch went away: riscv64, since GitHub has no riscv64 runner, and Arch's aarch64, since Arch has no official aarch64 image and the third-party Arch Linux ARM one that `scripts/package/image.sh` pins is not trusted enough to hold up every tag. No exit criterion needs them.

## Decision
- **A dispatch builds them:** `.github/workflows/release-foreign.yml`, by `workflow_dispatch` only, with the input `targets` (`<target>-<arch>` words). It builds the ref it is dispatched on (`--ref <tag or branch>`), checked out by the workflow itself: a ref taken from an input would let a run build and cache code the dispatcher did not pick as the workflow's ref (CodeQL's cache poisoning alert). On a tag the packages carry that release's version. It is never part of a tag's release.
- **The same build as the release's:** `scripts/package/run.sh`, `smoke.sh` and lintian on a .deb, with the images of `scripts/package/image.sh`. aarch64 runs on `ubuntu-24.04-arm`, natively. riscv64 runs on `ubuntu-24.04` under `qemu-user-static`, which takes an hour or more per target. `scripts/ci/foreign-matrix.sh` turns the inputs into the matrix and rejects a pair with no image (Fedora has no riscv64).
- **No second build:** these packages are not proved reproducible ([ADR 0016](0016-reproducible-offline-builds.md)); under qemu it would double the hour.
- **The packages are workflow artifacts** (14 days), not release assets: a published release is immutable and takes no new asset ([ADR 0017](0017-release-builds-on-github.md)), and the release's `SHA256SUMS` is signed over the files of the tag's run. Someone who wants a riscv64 package takes the artifact.
- **Targets:** Debian 13 and Ubuntu 26.04 on riscv64, and Arch Linux ARM on aarch64. Arch riscv64 is accepted too, from the same pinned image: its manifest list carries linux/riscv64 (checked with skopeo, 2026-12-09), though no build of it has been run. There is no Fedora riscv64 and no riscv64 Flatpak (the KDE runtime has none).

## Consequences
- A change to the packaging that breaks one of these targets shows only when someone dispatches the workflow.
- A new target joins in `scripts/package/image.sh` and `scripts/ci/foreign-matrix.sh`.
