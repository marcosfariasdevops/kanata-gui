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

Beside the standard's: `scripts/check/boundary.sh` (the frontend boundary, [frontends](../docs/frontends.md)), `scripts/check/scripts.sh` (tests of it and of `i18n.sh`), `scripts/check/i18n.sh` (the text catalog, [ADR 0011](../docs/adr/0011-user-facing-text-in-core.md)) and `scripts/i18n` (`extract.sh` refreshes `po/kanata-gui.pot`, `words.sh` the KDE frontend's `Words`, `pseudo.sh` builds the pseudo-language of [testing](../docs/testing.md)).
