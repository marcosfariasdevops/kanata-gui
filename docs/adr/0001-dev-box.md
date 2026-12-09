# 0001: One image for CI and the dev box

Status: accepted, 2026-12-01. Amended by [ADR 0018](0018-ci-on-github.md): on GitHub's runners the images are built in a job and pulled from ghcr.io. Partly superseded by [ADR 0019](0019-github-only.md): the Containerfile is `containers/ci.Containerfile`, no workflow names a tag, and no runner's host builds the images.

## Context
The repo's tools (compilers, libraries, linters) differ by version between machines and between a machine and CI, and installing them on the host mixes them with other projects' versions.

## Decision
- `.forgejo/ci.Containerfile` describes every tool the repo needs. `scripts/ci/image.sh` builds it on the runner's host under the tag `.forgejo/workflows/ci.yml` names, and the CI job runs in it. The tag is the first 12 hex digits of the Containerfile's sha256, so branches that change it in parallel on one runner's host never build different images under one tag.
- `scripts/dev/setup.sh` creates a toolbox from the same image; `scripts/dev/box <command>` runs a command in it. Builds, tests and checks run there, not on the host.
- A change to the Containerfile changes the tag (`scripts/ci/image.sh --pin` writes it into the workflows); the next `scripts/dev/box` rebuilds the image and recreates the box.

## Consequences
- What passes in the box passes in CI, and a new machine needs only podman, toolbox and `sh scripts/dev/setup.sh`.
- The first setup builds the image (minutes); a box is recreated, not upgraded in place, so nothing installed by hand inside it survives a change of the tag.

## Alternatives
- Tools on the host: drift between machines and CI, and conflicts with other projects.
- distrobox: works with the same image; toolbox ships with Fedora, so it needs nothing extra.
