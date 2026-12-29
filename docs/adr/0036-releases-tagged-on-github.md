# 0036: Releases are tagged on GitHub after an approval

Status: accepted, 2026-12-24. Amends [ADR 0015](0015-packaging.md) and [ADR 0017](0017-release-builds-on-github.md) (who pushes the tag).

## Context
A release started with `scripts/release/tag.sh --push` on a computer with a clone, a login that may push tags and `master` checked out. Nobody saw the version and the notes again before the tag was public, and a release could not be started from anywhere else. Tyba, a sibling project, tags on GitHub's runner behind an environment that asks for its owner's approval.

## Decision
- **`.github/workflows/tag-release.yml` makes the tag.** Started by hand on `master` with a channel (alpha, beta or stable), it puts the next version and its notes in the run's summary, waits, then tags the commit and starts `release.yml` for the tag. `scripts/release/tag.sh` still picks the version and writes the notes; `scripts/release/from-github.sh` holds the two steps.
- **The `release` environment holds the approval.** Its required reviewer is the owner, with "Prevent self-review" off, since the owner's account also starts the run. Both steps stop when the environment has no required reviewer, because GitHub would then not wait for anyone.
- **What was approved is what is tagged.** The second step stops when `master` or the next version changed since the preview.
- **`release.yml` publishes for a tag, however it was started.** A dispatch on a tag is a release and a dispatch on a branch is still the dry run.
- A tag pushed from a computer still releases, as before.

## Consequences
- A release needs no clone, only a browser.
- The environment is a setting of the repository, not a file: a fork or a new repository has to make it (Settings > Environments > release).

## Alternatives considered
- The approval on `release.yml`'s publish job: the tag would already be public, and a refusal would leave it without a release.
- A personal token that pushes the tag, so that the push starts the release: one more secret to keep and renew.
