# scripts

Shell for what the build tool does not do: the dev box, checks, CI and git hooks. Every script runs from any directory (`sh scripts/<dir>/<name>.sh`); its header says what it takes.

<!-- standard:begin table -->
| Folder | What | Scripts |
| --- | --- | --- |
| `scripts/dev` | A dev machine | `setup.sh` (tea and its login, the hooks, the image and the toolbox), `box` (runs a command in the toolbox) |
| `scripts/check` | Checks CI runs | `commits.sh` and `commit-header.sh` (Conventional Commits), `docs.sh` (links and paths in the docs), `adr-index.sh` (prints `docs/adr/README.md`), `rust.sh` (fmt, clippy, tests, qmllint) |
| `scripts/ci` | The CI runner's host | `image.sh` (builds the image the CI job and the toolbox share) |
| `scripts/hooks` | Git hooks (`core.hooksPath`) | `commit-msg`, `pre-commit` |
<!-- standard:end table -->
