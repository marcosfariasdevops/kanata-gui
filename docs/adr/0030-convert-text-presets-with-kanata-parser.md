# 0030: A text preset converts to an app preset through upstream's kanata-parser, linked from the submodule

Status: accepted, 2026-12-09. Supersedes the part of [ADR 0004](0004-config-ownership.md) that says the app never parses a .kbd back into the model: one conversion may, through upstream's parser and nothing else. Builds on [ADR 0003](0003-drive-kanata.md) (kanata judges a config), [ADR 0015](0015-packaging.md) and [ADR 0016](0016-reproducible-offline-builds.md) (kanata is built from the submodule, offline) and [ADR 0023](0023-text-presets.md) (what a text preset is). #47 asked for it.

## Context
An app preset is a JSON model the app turns into a .kbd; a text preset is a .kbd the app stores, checks with `kanata --check` and runs, but never reads ([ADR 0004](0004-config-ownership.md), [ADR 0023](0023-text-presets.md)). A user who wrote or imported a config cannot move it to the visual editor, and since [ADR 0029](0029-a-preset-per-keyboard.md) a text preset cannot run while a keyboard has a preset of its own. #47 asks to turn a text preset into an app preset when everything in it fits the model.

The app does not reimplement kanata's config language ([AGENTS.md](../../AGENTS.md)); a second grammar would drift with every release ([ADR 0004](0004-config-ownership.md), Alternatives). Upstream's own parser is a library: the crate `kanata-parser` in the submodule (parser/ in `third_party/kanata`), which kanata itself builds on. Checked at the pinned v1.12.0:
- **Its manifest** (parser/Cargo.toml): version 0.1120.2, edition 2021, `license = "LGPL-3.0-only"`. Dependencies: anyhow, bitflags, bytemuck, log, miette (with `fancy`), once_cell, ordered-float, parking_lot, patricia_tree, rustc-hash, thiserror, and `kanata-keyberon` by path (keyberon/ beside it, MIT). Its features (`cmd`, `zippychord`, `lsp`, `gui`, `interception_driver` and two of Windows) are all off by default, and it builds without any: it needs nothing of kanata's binary, no TCP server and no OS input code.
- **Its API**: `cfg::new_from_str` parses a whole config, with a map for included files and no environment, into `Cfg` (the layers' names, the compiled layout, the `defcfg` options, sequences, overrides, fake keys, input devices); `cfg::sexpr::parse` reads a config into its top-level s-expressions with their spans. Neither is a stable API: the crate's version follows kanata's, and its types change with it.
- **crates.io** has 0.1110.0, 0.1121.0 and 1.1130.0 of it, not 0.1120.2 (its index, read 2026-12-09): the parser of the pinned tag is published nowhere but the tag.

## Decision

### The conversion
- `Session::convert_preset(name)` turns a text preset into a new app preset. The text preset stays as it was. The new one takes the text preset's name with the first free suffix, as an import on the first-run page names a clash ([ADR 0023](0023-text-presets.md)); the user renames it as any preset. Running it is a switch on trial like any other ([ADR 0012](0012-revert-outlives-the-app.md)).
- It reads the text with upstream's code only, in two passes:
  1. `cfg::sexpr::parse` lists the top-level forms. The forms whose meaning the model can hold are `defcfg`, `defsrc`, `deflayer`, `deflayermap`, `defalias`, `defvar` and `deftemplate`; any other (`defoverrides`, `defseq`, `defchordsv2`, `deffakekeys`, `defvirtualkeys`, `definputdevices`, `defzippy`, `deflocalkeys`, `include` and the rest) refuses the conversion.
  2. `cfg::new_from_str` parses it, with no included files and no environment, so kanata decides what the text means. A text it does not accept is refused with kanata's own message ([ADR 0011](0011-user-facing-text-in-core.md): kanata's diagnostics are shown as text). The parser is built without `cmd` and `zippychord`, so a text that uses them is refused here as well.
- Then each layer's action on each `defsrc` key, from the compiled layout, maps to the model's action: a key, a key with modifiers, nothing, transparent, `layer-while-held`, `layer-switch`, tap-hold, a macro, a one-shot (crates/core/src/preset.rs). Aliases, variables and templates are resolved by the parse, so the model gets the action an alias names on every key that uses it, and the alias's name is not kept. The `defcfg` options map where the model has them (`process-unmapped-keys`, `linux-dev-names-exclude` as the keyboards to leave alone); any other option set to anything but kanata's default refuses.
- The `defcfg` options a preset holds as written, added by #48 (#256: named options and a raw list of option and value that the generator writes as given), are part of the model: an option the text sets that the model holds there, as a named one or as a raw entry that list accepts, converts into it; one the list refuses (a `danger-*` option, one the generator owns) refuses the conversion. "Any other option" above means one outside both. These entries are option and value pairs the model holds and checks, not text carried past it.
- The keys must be in the physical layout of the settings (`layout`, [ADR 0005](0005-keyboard-layouts.md)); a `defsrc` key outside it refuses.

### A refusal names what blocks it
- Anything the model lacks refuses the whole conversion. The refusal lists every construct that blocks it, not only the first: the form, the option, or the action with its layer and key (`a chord on key f of layer nav`). The names of constructs are kanata's words, shown as they are; the sentence around them is core's.
- Nothing is kept as raw text. An app preset holds only the model, so a part the model cannot hold is never carried inside one, hidden from the editor and the generator. The user who needs that part keeps the text preset.

### Linking the crate
- The conversion is its own crate, crates/convert (the package `kanata-gui-convert`, a library). It depends on `kanata-parser` by path, from the submodule, with no features, and on `crates/core` for the model. The session depends on it. `crates/core`, `kanata-gui-ctl` and `kanata-gui-setup` do not, so the two helpers never link the parser.
- Only crates/convert uses the parser: no `kanata-parser` type crosses its public interface, which takes text and gives a `Preset` or the refusal. `scripts/check/boundary.sh` fails when any other crate's Cargo.toml names `kanata-parser`.
- A path, not crates.io: the version the pinned tag builds is not published, and the submodule is already in every build that packages kanata ([ADR 0015](0015-packaging.md), [ADR 0016](0016-reproducible-offline-builds.md)). The parser's API is therefore always the pinned tag's: moving the pin ([docs/kanata.md](../kanata.md)) moves the parser in the same change, and an API that moved is a compile error in crates/convert alone, fixed there. docs/kanata.md gains that step.
- The root Cargo.toml's `[workspace]` gains `exclude = ["third_party"]`. Today it has only `members = ["crates/*"]`, and Cargo makes a path dependency under the workspace's root a member, so without it `--workspace` would run our fmt, clippy with `-D warnings` and tests on upstream's code. Excluded, the parser is a dependency, not a member, and upstream's own workspace is left as it is.
- The parser's crates.io dependencies join the workspace's `Cargo.lock`, so the fetch step of [ADR 0016](0016-reproducible-offline-builds.md) vendors them and the Flatpak's cargo-sources.json lists them; `cargo deny` checks them like any other crate.
- Every CI job that builds the session initialises the submodule, as the `check` job already does; the `kde` job gains that step.

### The licence
- `kanata-parser` is LGPL-3.0-only; the workspace is GPL-3.0-or-later. The LGPL-3.0 is the GPL-3.0 with additional permissions, so its code may be combined with GPL code. A frontend's binary, which links it statically, is therefore `GPL-3.0-or-later AND LGPL-3.0-only`: our sources under theirs, the parser under its own. That expression is what every licence field of a frontend says.
- The LGPL's condition on a combined work, that the user can relink it with a modified library, is met by the GPL's own: the whole program's source is public at the tag, with the submodule's commit, and every build is reproducible from it ([ADR 0016](0016-reproducible-offline-builds.md)).
- What changes with it, in the change that adds the crate:
  - packaging/package.env: `LICENSE`, the frontends' licence, becomes `GPL-3.0-or-later AND LGPL-3.0-only`, as `COMMON_LICENSE` already is; scripts/package/native.sh writes it into each format's field.
  - The copyright file scripts/package/native.sh writes for a .deb: a stanza for the frontend's binary in usr/bin naming the kanata authors and LGPL-3, and the LGPL-3 licence paragraph, which today only the common package has.
  - packaging/kde's metainfo (`project_license`), and the GNOME one's when it exists ([ADR 0031](0031-gnome-frontend-stack.md)).
  - The Flatpak manifests: they install the LGPL's text already for the bundled kanata; the licence directory names it for the frontend too.
  - README.md's Licence section: the frontends link the parser, not only bundle kanata.
- The parser's copyright notice is kept in the source offer, which names the same tag and commit.
- The licences the parser's tree brings, read with `cargo tree -p kanata-parser` in the submodule at the pin: MIT, Apache-2.0 and Zlib, which `deny.toml` allows already; `LGPL-3.0-only` (`kanata-parser`); `ISC` (`is_ci`, through miette's `fancy`); and, in kanata's own lock, `Unicode-DFS-2016` (an older `unicode-ident`, which our lock resolves to the version under `Unicode-3.0` we already allow). `deny.toml` allows `LGPL-3.0-only` as an exception for `kanata-parser` alone and `ISC` as an exception for `is_ci` alone, each with a `why:`, not in the list for every crate: a new licence of the same kind stays a decision. Whatever else `cargo deny` finds when our lock resolves the tree is decided the same way in that change.
- The parser's dependencies join the advisories check too: `cargo deny` runs in CI's `check` job and daily in `.github/workflows/schedule.yml`.

### Tests
- A text preset within the model converts, and its generated config passes `--check` and behaves as the text did under upstream's input simulator (`kanata_simulated_input`, in the base image) on a fixed input.
- A text outside the model is refused with every reason, one test per kind of construct.

## Consequences
- A hand-written config that fits the model can move to the visual editor once; the text preset stays, and the two are separate presets after that.
- The meaning of a config is still kanata's: the conversion runs kanata's own parser and maps only what it compiled. A text the parser accepts and the model cannot hold is refused, never approximated.
- A converted preset loses its aliases' names, its comments and its layout on the page: the model has none of them.
- The frontends' binaries are `GPL-3.0-or-later AND LGPL-3.0-only`, as the decision says, and every build that links the session needs the submodule.
- Moving the kanata pin can break the conversion's build; the break shows in one crate.

## Alternatives considered
- **A grammar of our own for the subset the model holds:** the second implementation [ADR 0004](0004-config-ownership.md) rejected, and it would accept texts kanata refuses or read them otherwise.
- **`kanata-parser` from crates.io:** simpler for builds without the submodule, but no published version is the pinned tag's; pinning another version would convert by a parser other than the kanata that runs.
- **Keep what does not fit as raw text inside the app preset:** the editor would show a preset that does more than it shows, and the generator would emit text it cannot check against the model.
- **Run `kanata` itself to dump the parsed config:** kanata has no such command ([ADR 0004](0004-config-ownership.md)).
- **The conversion in `crates/core`:** every binary built on core, `kanata-gui-ctl` among them, would carry the parser and its licence; a crate of its own keeps both where they are used.
