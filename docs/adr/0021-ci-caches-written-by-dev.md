# 0021: CI caches are written by dev; the bridge's C++ is cached

Status: accepted, 2026-12-09. Amends [ADR 0018](0018-ci-on-github.md) (the crates and the build are cached per job, image and lockfile, now written by `dev` alone). #221 asked for it, after usbguard-gui made the same change.

## Context
GitHub keeps 10 GB of Actions caches per repository and evicts the least recently used past that; on 2026-12-09 the repository held 13.2 GB in 17 caches. Every pull request whose key missed wrote its own `check-*` (about 0.46 GB) and `kde-*` (0.9 to 1.1 GB) caches, which no other ref can read, and they evicted `dev`'s, so later pull requests built from nothing. In the kde job, cxx-qt's build script compiles the bridge's C++ again in each of clippy, test and doc (a checkout's new mtimes rerun it, with an output directory of its own per command), most of the job's time when its cargo cache is found. The base stage still carried sccache for the Forgejo runners' shared volume, which no job uses since the gate moved to GitHub ([ADR 0019](0019-github-only.md)).

## Decision
- **Only a push to `dev` writes the caches.** The `check` and `kde` jobs restore with `actions/cache/restore` and save with `actions/cache/save` after the job, only when `SAVE_CACHE` (a push to `dev`) holds and the key missed. Pull requests and `master` only restore; a pull request into `dev` reads `dev`'s caches. The schedule's `fuzz` cache is unchanged.
- **ccache for the bridge's C++.** The kde stage of `containers/ci.Containerfile` carries ccache; the kde job sets `CC`/`CXX` to `ccache gcc`/`ccache g++` (the cc crate runs the wrapper) with its directory in the job's cache, so a run recompiles only the C++ whose inputs changed. The job container's workspace path is the same from run to run, so ccache's entries match. The dev box does not set the variables.
- **No sccache** in the base stage.

## Consequences
- The caches hold one set per image and `Cargo.lock` from `dev`, well under the limit, so pull requests find them.
- A pull request that changes `Cargo.lock` or the Containerfile builds from the nearest older cache, and so does every later push of it: nothing it builds is kept until it reaches `dev`.
- `master` gets no cache: GitHub lets a ref read only its own, its base branch's and the default branch's (`master`) caches, so a push to `master` and a pull request into it (a release) build from nothing.
- A wrong object from ccache would be a ccache bug; it hashes the compiler, its arguments and every header it reads.
