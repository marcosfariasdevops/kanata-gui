# 0026: The release's second builds run beside the first

Status: accepted, 2026-12-09. Amends [ADR 0016](0016-reproducible-offline-builds.md) (its consequence that the second build runs after the first). #240 and #241 asked for it. Amended by [ADR 0038](0038-shorter-release.md): `reproduce` holds the GNOME entries alone.

## Context
[ADR 0016](0016-reproducible-offline-builds.md) proves each release target reproducible by building it twice and comparing the two builds. On GitHub the `reproduce` and `flatpak-reproduce` jobs needed the first build's job: they downloaded its artifact, built again, and compared. That put two full builds in a row on the release's critical chain. Over the last five runs of `release.yml` (tags and dry runs) the wall time had a median of 35m42s, and its chain was plan, a build of 9 to 12 min, then a rebuild of 6 to 11 min. The second build reads nothing from the first: it builds from a clone of the commit at another path, with caches of its own.

The Flatpak jobs install flatpak and flatpak-builder from the runner's Ubuntu archive. In the `v0.1.0-alpha.2` release, `apt-get update` was silent for about 15 minutes in both x86_64 Flatpak jobs, while the step took 18 to 45 s in the other runs. Because the two jobs ran one after the other, the release took 52 minutes.

## Decision
- **The second builds need only the plan.** `reproduce` and `flatpak-reproduce` start beside `build` and `flatpak` and upload their packages as `again-<target>` artifacts, kept for a day.
- **Comparison jobs judge the two.** `compare` runs `scripts/package/compare.sh` over every native target in one job, since the check is checksums. `flatpak-compare` runs `scripts/package/flatpak-compare.sh` per architecture, on a runner of that architecture, since it needs flatpak and ostree. `publish` and `dry-run` need the comparison jobs, so nothing is published while a gated package differs, as before.
- **apt-get is bounded.** Every package the release installs on a runner goes through `scripts/ci/apt.sh`. Each try runs update and install under a timeout, with apt's retries and connection timeout, and the step fails after three tries. A stalled mirror then costs minutes, not a quarter of an hour.

## Consequences
- The release's critical chain holds one build and a comparison of seconds. In the measured runs that saves about one rebuild, 6 to 11 min.
- The second build no longer starts after the first has passed its try. A first build that fails still fails the release; the second build's runner time is then spent for nothing.
- The packages of the second build are uploaded once more, as artifacts kept for a day. The publish job downloads them with the rest and leaves them out, because `scripts/release/assets.sh` reads only the targets of `RELEASE_TARGETS`.
- The Flatpak tools still come from the runner's archive, unpinned, as [ADR 0024](0024-flatpak-toolchain.md) records. Running the Flatpak jobs in an image with the tools installed would remove apt from their path altogether. That needs the builder's sandbox to work in a job container, which no run has tried yet.
