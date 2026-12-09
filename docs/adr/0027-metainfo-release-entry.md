# 0027: The metainfo's release entry is written at build time

Status: accepted, 2026-12-09. #109 asked for it.

## Context
AppStream wants a `<releases>` entry per release in the metainfo: software centres show it, and `appstreamcli validate` warns without one. Written by hand in `packaging/<frontend>/`, it is one more line to edit at each release, and one that can disagree with the tag. The packages and the Flatpak are built offline and reproducibly ([ADR 0016](0016-reproducible-offline-builds.md)): the version comes from the tag (`scripts/release/version.sh`) and the time from the commit (`scripts/package/epoch.sh`), and inside the Flatpak's sandbox, which has no git, both come in as the build's inputs.

## Decision
- **The metainfo in `packaging/` holds no `<releases>`.** `scripts/package/releases.sh` adds it to the translated metainfo that `scripts/package/translate.sh` writes, for the packages and the Flatpak alike.
- **The entry is the build's own.** Its version is `APP_VERSION` (else the tag), its date is the day of `SOURCE_DATE_EPOCH` (else the commit's), and its details link is the tag's GitHub release. Two builds of a commit write the same entry.
- **A pre-release is typed `development`.** `1.2.3-alpha.1` is written as AppStream's `1.2.3~alpha.1`, which sorts before `1.2.3`.

## Consequences
- A release edits nothing in the metainfo, and the entry cannot name another version than the package.
- The metainfo carries the current release only, not a history: the release notes are on GitHub, where the entry links.
- A build of a commit past a tag carries that tag's entry, as its version does: only tagged builds are published, so no released metainfo names another release.
- A build outside git and without `APP_VERSION` fails as the version script does.
