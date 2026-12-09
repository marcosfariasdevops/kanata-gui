# Contributing

Thanks for helping with Kanata GUI. Bugs and ideas go in the [issues](https://github.com/marcosfariasdevops/kanata-gui/issues); security problems go through [SECURITY.md](SECURITY.md). Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md).

## Before you start

For anything beyond a small fix, open an issue first and say what you plan, so we can agree on the approach before you spend time on it. Read the [ADRs](docs/adr/README.md) behind the part you change: a change that goes against one needs a new ADR (then `sh scripts/check/adr-index.sh > docs/adr/README.md`). The project drives kanata and never reimplements its config language ([ADR 0003](docs/adr/0003-drive-kanata.md)). The UI follows the [KDE Human Interface Guidelines](https://develop.kde.org/hig/). [AGENTS.md](AGENTS.md) holds the full rules; this page is the short version.

## Building and checking

Everything runs in a toolbox made from the CI image, so the host needs only podman and toolbox:

```sh
git submodule update --init --depth 1 third_party/kanata   # the pinned kanata
sh scripts/dev/setup.sh                                    # once: the image, its toolbox and the git hooks
sh scripts/dev/box cargo run -p kanata-gui-kde             # run the app
sh scripts/dev/box cargo fmt --all                         # format before committing
sh scripts/dev/box sh scripts/check/rust.sh                # the checks CI runs
```

[`docs/testing.md`](docs/testing.md) says what to test and where; the logic and its tests live in `crates/core`, which has no Qt. Every tool runs with its full rule set and the tree holds zero findings: fix a finding rather than suppress it.

## Text and translations

Every string the user reads is a message of the shared code's gettext catalog ([ADR 0011](docs/adr/0011-user-facing-text-in-core.md)); the QML shows those messages and holds no words of its own. Use the terms of the [glossary](docs/glossary.md). After adding or changing a message, run `sh scripts/dev/box sh scripts/i18n/extract.sh` and fill in `po/pt_BR.po`; `sh scripts/dev/box sh scripts/check/i18n.sh` checks it, and CI runs it.

## Commits and pull requests

- Branch from `dev` as `<type>/<n>-<slug>` (`feat/3-device-list`), and open the pull request into `dev`, not `master`.
- Commit headers follow [Conventional Commits](https://www.conventionalcommits.org/): `fix(core): keep comments when a layer moves`. The hooks `setup.sh` enables check them, and so does CI.
- Keep a pull request to one change, and say in its description which issue it closes (`Closes #12`).
- CI runs on the pull request and has to pass before it is merged. Don't rebase a branch after review starts; to catch up with `dev`, merge `dev` into it.

## Licence

The project is GPL-3.0-or-later and follows [REUSE](https://reuse.software/): `REUSE.toml` licenses every file, so a new file needs no header, and a file under another licence gets its own annotation there and its text in `LICENSES/` (`sh scripts/dev/box sh scripts/check/reuse.sh` checks it). By contributing you agree that your contribution is licensed under the [GPL v3 or later](LICENSE), like the rest of the project.
