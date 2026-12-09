# 0019: GitHub is the only forge

Status: accepted, 2026-12-09. Supersedes the Forgejo parts of [ADR 0001](0001-dev-box.md) (where the CI images are built), [ADR 0015](0015-packaging.md) (where a release is published), [ADR 0017](0017-release-builds-on-github.md) (Forgejo as the work forge, its push mirror, `RELEASE_ON` and the local release path) and [ADR 0018](0018-ci-on-github.md) (`CI_ON`, the local gate and the merge script). #204 asked for it.

## Context
Since ADR 0017 and 0018 the gate and the releases ran on GitHub's runners, while issues, pull requests and merges stayed on a private Forgejo whose push mirror carried every branch and tag to GitHub. That left two trackers, a mirror token to renew, a merge script standing in for branch protection (Forgejo could not see GitHub's result) and two switches, `CI_ON` and `RELEASE_ON`, each keeping a local path nobody ran. The owner chose to work on GitHub only, in the public repository `VCS_URL` names; issues kept their numbers there.

## Decision
- **GitHub holds everything:** issues, branches, pull requests, CI, merges and releases, worked with `gh`. `origin` is GitHub; there is no mirror and no `.forgejo/`.
- **The gate is `.github/workflows/ci.yml`**, on every pull request into `dev` or `master` and on every push to them. Its `check` and `kde` jobs are required by branch protection on `dev` and `master`, which also takes only pull requests, so a merge (`gh pr merge --merge`) waits for them on the pull request's last push; no script stands in for that. A pull request is checked as GitHub's merge of it into its base. The jobs, the images (built by its `image` job from `containers/ci.Containerfile` and kept on ghcr.io, as ADR 0018 set) and `scripts/ci/changes.sh` stay as they were.
- **The Containerfiles live in `containers/`**: `ci.Containerfile` (the CI images and the dev box, ADR 0001) and `package-build.Containerfile` (the package builds, ADR 0016). No workflow names an image tag: the jobs compute it from the file's hash, so a change to the file needs no pinning step.
- **Releases build on GitHub only**, as ADR 0017's GitHub path: `.github/workflows/release.yml` on a `v*` tag pushed to GitHub, its matrix and `RELEASE_TARGETS` holding every target (Arch on x86_64). The Forgejo release, its qemu dispatch for aarch64 and riscv64, and their scripts are gone; aarch64 builds natively on every tag.
- **A machine of your own runs CI as a GitHub self-hosted runner** ([testing](../testing.md#ci-on-a-machine-of-your-own)), not a second forge. The release builds also run by hand with podman (`scripts/package/run.sh`, `smoke.sh`, `repro.sh`).
- **The scheduled checks** (the advisories and the fuzz targets) run on GitHub (`.github/workflows/schedule.yml`), in the base image the gate uses.

## Consequences
- A draft pull request runs the whole gate: the `WIP:` title that skipped the stack's checks on Forgejo is gone, and `--draft` only marks a pull request not ready.
- A tag's commit is not gated again: it is on `master` (the release's plan job checks it), where every commit came through a pull request the gate passed and the push to `master` ran the gate once more. Forgejo's release ran the gate on the tag itself.
- A step joins the gate in one workflow, and a target joins the release in one matrix and `RELEASE_TARGETS`.
- The required checks are the job names `check` and `kde`: renaming a job needs the branch protection changed with it. Both run even when the `image` job failed, and then fail, since a skipped required check would count as passed.
- A fork's pull request gets a read-only token, so it cannot push a new CI image: one that changes the Containerfile needs a maintainer's branch first.
- riscv64 and Arch's aarch64 packages are built by a manual dispatch, `.github/workflows/release-foreign.yml` ([ADR 0027](0027-foreign-packages-on-demand.md)).
- The Forgejo repository is archived, read-only; no script, workflow or guide refers to it, only the records that decided it.
