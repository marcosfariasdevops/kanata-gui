# 0018: The gate runs on GitHub Actions, or on the local runners, by one switch

Status: accepted, 2026-12-09. Amends [ADR 0001](0001-dev-box.md) (on GitHub the CI images are built in a job and kept on ghcr.io) and [ADR 0017](0017-release-builds-on-github.md) (the gate no longer stays on Forgejo). #199 asked for it.

## Context
The local runners share a weak host with Forgejo, and a pull request's gate compiles the workspace, CXX-Qt's C++ and kanata; several pull requests at once queue for hours. GitHub's hosted runners are faster and, for the public repository that Forgejo's push mirror keeps in step ([ADR 0017](0017-release-builds-on-github.md)), free. A more powerful machine may host the runners later, so the local gate must keep working. Issues, branches, pull requests and their merges stay on Forgejo, whose branch protection requires the statuses `ci / check (pull_request)` and `ci / kde (pull_request)`. GitHub cannot reach this Forgejo, but the runners' host reaches GitHub.

## Decision
- **One switch says where the gate runs:** `CI_ON` in `packaging/package.env`, `github` (the default) or `forgejo`, beside `RELEASE_ON` and read the same way, by `scripts/ci/ci-on.sh`. The value in the commit being checked decides.
- **The GitHub path**, `.github/workflows/ci.yml`, runs on every push of a branch the mirror carries (all of them, on each push), except `dev` and `master`, which take only pull requests. Its `check` and `kde` jobs run the steps of Forgejo's jobs of the same names, in the `base` and `kde` stages of `.forgejo/ci.Containerfile`: an `image` job builds each stage once per tag (the file's hash, as `scripts/ci/image.sh` makes it) and pushes it to `ghcr.io/<repository>/ci-<stage>:<tag>`, which the jobs pull. The crates and the build are cached per job, image and lockfile with GitHub's cache. A newer push of a branch cancels its running run; a change to the documentation alone builds nothing (`scripts/ci/changes.sh`, against `origin/dev`). GitHub sees no pull request and so no `WIP:` title: every push runs the whole gate, which costs the local runners nothing. Actions are pinned by commit, the workflow grants nothing by default and each job only what it needs (`packages: write` for the image job alone), and zizmor runs over it with its default rules.
- **Forgejo's statuses carry GitHub's verdict.** With `CI_ON=github`, `.forgejo/workflows/ci.yml` keeps its `check` and `kde` jobs, so the required contexts stay; `check` runs no checks but `scripts/ci/status.sh --wait`, which asks GitHub's public API every minute for the newest run of `ci.yml` on the pull request's head commit and passes or fails with it (up to 55 minutes), and `kde`, which follows `check`, reads the ended result once. A pull request merges on Forgejo as before, once both statuses are green. One light runner slot per pull request waits, holding no build.
- **`scripts/ci/status.sh <sha>`** is also how an agent or a person reads a commit's result: success, failure (with each failed job's link and the end of its log) or pending. It asks anonymously unless `GH_TOKEN` or gh's login gives a token; Forgejo's jobs pass the optional secret `GH_STATUS_TOKEN`.
- **The local path stays whole.** With `CI_ON=forgejo` Forgejo's jobs run the gate as before, and GitHub's workflow stops after its first job.

## Consequences
- A step joins the gate in both workflows.
- GitHub checks the branch's head as pushed, where Forgejo's own run checked its merge into `dev`: a branch behind a `dev` that moved can pass and still break once merged, so merge `dev` into a branch that is far behind before merging it.
- A `WIP:` pull request's Forgejo jobs wait for GitHub's run like any other.
- GitHub allows 60 anonymous requests an hour per address: a few pull requests waiting at once can reach it, and then a wait takes longer (a failed request counts as pending). A token with no scope in `GH_STATUS_TOKEN` lifts it to 5000.
- With `CI_ON=forgejo`, Forgejo's `kde` job starts after `check` ends instead of beside it.
- A run on GitHub needs the mirror to have pushed the commit; a mirror that stops (an expired token, ADR 0017) leaves every pull request pending.
- The images on ghcr.io pile up, one pair per Containerfile change; old tags can be deleted by hand.
