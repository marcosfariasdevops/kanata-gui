# 0038: A shorter release: fewer second builds, and no job held by a slow mirror

Status: accepted, 2026-12-25. Amends [ADR 0016](0016-reproducible-offline-builds.md) and [ADR 0026](0026-release-rebuilds-beside-the-build.md) (which native packages are built a second time, and which job's `kanata-gui-common` is published).

## Context
The release of `v0.1.0-alpha.5` took 21 minutes from its tag to its publication. GitHub runs 20 of an account's jobs at a time, and the release started 37 at once, so 22 of them waited for a runner, up to 12 minutes. A KDE package job took 5 to 8 minutes, and a GNOME one 4 to 6. Besides the wait:

- `src/core/init.cpp` of cxx-qt-lib, the registration of Qt's types, compiled for 28 s alone at `-O3`, and nothing else could run meanwhile.
- The publish job uploaded about 50 files one after the other, for two minutes.
- The Flatpak jobs installed flatpak with every package it recommends, down to a speech model of 27 MB. On a slow mirror that step took 252 s once, and it failed the release of `v0.1.0-alpha.6`.

Seven of the jobs built the KDE packages a second time. Their comparison can fail on `kanata-gui-common` alone, since a KDE program differs from build to build until cxx-qt links Qt's modules in a fixed order (#103), and the GNOME jobs build the same `kanata-gui-common`.

## Decision
- **The native second build is the GNOME part's alone.** `reproduce` builds each target's GNOME frontend and `kanata-gui-common` again, and `compare` judges `kanata-gui-common` as before. The release publishes the GNOME jobs' `kanata-gui-common`, the one that was built twice: `RELEASE_TARGETS` lists them first, and `scripts/release/assets.sh` takes a file from the first target that has it. The Flatpaks are still built twice for both frontends, since each bundles its own kanata.
- **The long jobs start first.** GitHub starts waiting jobs in the order it likes, and in a dry run with the other changes three KDE jobs of ten minutes waited six to eight for the short ones. `reproduce` needs the `sbom` job, for its place in line alone.
- **cxx-qt-lib and cxx-qt-lib-extras are built at `opt-level = 1`** in the release profile. Their C++ registers types and wraps Qt's calls one by one. A KDE package's build goes from 317 s to 286 s on four idle cores.
- **The Flatpak jobs install flatpak without the packages it recommends** (`--no-install-recommends`), so a slow mirror has far less to stall on. The download goes from 100 MB to 6 MB. Two of them are named, because flatpak-builder fails without them: `elfutils` (`eu-strip`) and `librsvg2-common` (the SVG icon).
- **dnf is bounded in time** (`scripts/package/dnf.sh`: five minutes, three tries), as apt already is. In a dry run of this change, the Fedora KDE package's try stood silent at its first install for 15 minutes; in another, the GNOME one failed on an error of the mirror list.
- **The assets are uploaded eight at a time** (`scripts/release/github.sh`). The release stays a draft unless every upload succeeded.

## Consequences
- A release takes 174 minutes of runners in a dry run, against 209 and 229 for `v0.1.0-alpha.5` and `v0.1.0-alpha.6`. How long that lasts depends on how many of the account's 20 runners are free: a dry run took 18 minutes to its last comparison, as `v0.1.0-alpha.5` did, with the long jobs last. A simulation of the measured jobs on 20 free runners gives 13 minutes with the long jobs first, against 16 and 18 for the two releases. Neither counts the publish job, which took two more.
- The release no longer prints how two builds of a KDE package differ. `scripts/package/repro.sh <target> <arch> kde` does, on a host. When a cxx-qt release fixes #103, the KDE entries go back into `reproduce` and `compare`, which then fail on a difference.
- A target joins the build matrix with both frontends, and `reproduce` with its GNOME entry.

## Alternatives considered
- Build kanata beside the app, and give mold to the KDE program's link alone so that the helpers reuse its crates: a build that takes 286 s went to 267 s on an idle machine, and nothing showed on GitHub's runners, for a longer `stage.sh` and two mixed logs.
- One job per target for both frontends: it saves building kanata and the image twice, but it puts the two frontends in a row, and that job would be longer than any is now.
- Keep crates or C++ objects between releases (a cargo cache, ccache): the second build proves something because it starts from nothing, and the first is what users install.
- Publish first and compare later: a release would hold packages nobody compared ([ADR 0016](0016-reproducible-offline-builds.md)).
