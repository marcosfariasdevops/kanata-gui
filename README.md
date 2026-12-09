# kanata-gui

A KDE (Kirigami) GUI for kanata: manage keyboard remapping configs and the kanata service.

Built with Rust, [CXX-Qt](https://github.com/KDAB/cxx-qt) and [Kirigami](https://develop.kde.org/frameworks/kirigami/).

## Run

```sh
sh scripts/dev/setup.sh            # once: builds the dev image and its toolbox
sh scripts/dev/box cargo run -p kanata-gui-kde
```

## Development

`sh scripts/dev/setup.sh` once, then run everything in the dev box: `sh scripts/dev/box <command>`. See `AGENTS.md` for the workflow and `docs/` for the decisions behind the project.

## Licence

GPL-3.0-or-later: see [LICENSE](LICENSE). The bundled kanata is LGPL-3.0-only ([ADR 0015](docs/adr/0015-packaging.md)).
