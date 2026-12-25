# 0005: Keyboard layout format and the key-name table

Status: accepted, 2026-12-01.

## Context
The app draws a keyboard and generates kanata configs from it. Both need to know each physical key: where it sits, how big it is, which evdev code the kernel reports for it, and what kanata calls it. Kanata's names come from its parser (third_party/kanata/parser/src/keys/mod.rs), which accepts several aliases per key and is not exposed as a table.

## Decision
- A layout is a JSON file in crates/core/layouts, embedded in `core` with include_str!, so `core` needs no install path. `name` and `keys`, each key `{code, x, y, w, h}` with an optional `extra` rectangle. Unknown fields are an error.
- Positions and sizes are in units, floats; 1 is the width of a standard key, the origin is the top left. The key is keyed by its Linux evdev code (the KEY_* number of linux/input-event-codes.h), the code kanata reads on Linux. Labels are not in the file: `xkb::Labels` computes them from the user's XKB layout with libxkbcommon (#56, [ADR 0013](0013-desktop-integrations.md)), and the session publishes them.
- An L-shaped key (the ISO Enter) is two rectangles: the main one, `x y w h`, and `extra` for the other, both in absolute units and both part of the same key. Overlap checks cover every rectangle.
- `Layout::parse` refuses a layout whose rectangles are not positive, whose codes repeat, that has a code without a kanata name or whose keys overlap, and returns the keys in row-major order (by y, then x), so a generator sees the same order on every run. `Layout::builtin(LayoutId)` gives ANSI (104 keys), ISO (105) or ABNT2 (107). TKL and 60% variants are #55.
- The geometry follows the usual full-size shapes of QMK's layouts/default; the files are our own and are not generated from QMK. The function row sits 0.5 above the number row, the nav block 0.25 right of the main block and the numpad 0.25 right of that. ABNT2's numpad has + (1 unit tall) over the extra comma key KEY_KPCOMMA in its right column, and a bottom row of 0 (2 units wide) and the dot.
- `keys::kanata_name(code)` reads a table of evdev code and kanata name, checked in as Rust source (crates/core/src/keys.rs). It holds the keys the three layouts use, including KEY_102ND, KEY_RO and KEY_KPCOMMA, and the keys only an output can be: F13 to F24 and the media, brightness, power and application keys.
- The name is the canonical one: the first name of the key, in upstream's order (the arms of `str_to_oscode` that apply on Linux, then its default mappings), that is ASCII and has no capital letter. That skips the DOM-style names (Backquote, ShiftLeft) and the unicode symbols, and takes `grv`, `bspc`, `lshift`, `.`. One exception, listed in `keys::EXCEPTIONS`: KEY_COMPOSE is `menu`, not `comp`, because kanata warns that `comp` is not a compose key and recommends `menu`, which resolves to the same key; a generated file must not warn. The test still checks that the name resolves to the key.
- A test parses the pinned submodule's mod.rs and fails when an entry's code is no longer a key upstream, its name is no longer the canonical one for it, or upstream resolves that name to another key. A submodule bump that breaks the table fails the test and the table is fixed in the same change.

## Consequences
- The names live in the repo and can be read in review; the generator for .kbd files (#10) calls one function.
- A new upstream alias that sorts before the canonical name changes the canonical name and fails the test, which is the point, though it needs a hand edit.
- The test reads upstream's source text, so a reshaped mod.rs breaks the test's parser and not the app.
- Linux only: macOS and Windows codes differ, and the app is for Linux.

## Alternatives
- Generate the table at build time from the submodule: the build would need the submodule and a parser for Rust source in build.rs, the table could change under a bump unseen, and a release build from a tarball would fail. A checked-in table with a test gives the same guarantee at test time.
- Depend on kanata's parser crate: it pulls in kanata's whole dependency tree and its config language, which the app does not reimplement (AGENTS.md).
- Take KLE or QMK info.json as the format: they key by matrix position or leave out the evdev code, and neither has an L-shaped key in absolute units without conversion.
