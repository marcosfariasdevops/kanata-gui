# 0027: A custom keyboard geometry is imported from KLE or QMK and kept as the app's own layout JSON

Status: accepted, 2026-12-09. Builds on [ADR 0005](0005-keyboard-layouts.md) (the layout format and its checks), [ADR 0010](0010-settings-and-state.md) (the config directory) and [ADR 0011](0011-user-facing-text-in-core.md) (text in core). #46 asked for it.

## Context
The built-in layouts are the usual full-size, TKL and 60% shapes. A split or ergonomic board (a Corne, an Ergodox) has no place there. Its geometry exists as a keyboard-layout-editor (KLE) file or a QMK `info.json`. Both carry positions and legends, not evdev codes, which a layout keys its keys by.

## Decision
- `core::geometry` reads a KLE raw-data array or a QMK `info.json` (a JSON object with `layouts`) with serde into a `Draft`: the keys in the file's order, each with its rectangle, an optional second rectangle and its legend. No dependency is added.
- **KLE** follows kle-serial's cursor rules: a key advances the cursor by its width, a row ends one unit lower, `x` and `y` move the cursor, `w`, `h`, `x2`, `y2`, `w2` and `h2` shape the next key (a stepped key such as the ISO Enter becomes the layout's main rectangle and `extra`), a decal (`d`) takes room and is no key. A rotation (`r`, `rx`, `ry`) turns each key's centre about the point and drops the angle, because the format has axis-aligned rectangles only; rotated keys that then overlap are refused by the overlap check, not repaired. A rotation anywhere but the first item of a row is refused, as kle-serial does.
- **QMK**: one layout of `layouts`; a file with several and none chosen is refused with their names. `x`, `y`, `w`, `h` and `label` are read; `matrix` is not.
- **Key codes** come from the user, since neither file has them: `Draft::suggest` proposes codes from the legends (`Q`, `Esc`, `Enter`, `;`; never a sided key such as Shift, and never a code twice), and the user fixes the rest by picking the key from a list or by pressing it. Pressing works only while kanata is stopped, because a running kanata grabs the keyboard (the same limit as the key edit's "press it", [`Message::PressItNote`]).
- `Draft::build(name, codes)` makes the `Layout`. It first names the faults the user can act on: keys with no code, a code on several keys, a code with no kanata name, a size that is not positive, two keys that overlap; each names its keys by their place in the file and their legend (`#7 "Q"`). Then the result goes through `Layout::parse` as the built-in files do, so an imported layout passes the same checks (positive sizes, no repeated code, a kanata name for each, no overlap). Positions move so the top left is the origin and are rounded to a thousandth of a unit by edges, so keys that touch still touch.
- **Storage**: `<config>/kanata-gui/layouts/<id>.json`, in the app's layout JSON (ADR 0005), private modes and atomic writes as everything the app writes. The id is the name lower-cased, with runs of anything but letters and digits made one dash; a name with none is refused. Saving a name again replaces the file. A file that is not a valid layout is left out of the list and left alone. The layouts are the user's own data and are not shared with other users.
- Refusals are `geometry::Refusal`, with `message()` for the user (ADR 0011).

## Consequences
- The import, the checks and the storage are in core and tested with a Corne-like 3x6+3 board as KLE and as QMK, which give the same layout.
- A preset still names its physical layout by `LayoutId`, the built-in ones. Making a preset use a stored layout needs `Preset.layout` and the settings' layout to name either (a built-in id or a stored one), which is a change to the preset's schema and the store; it is its own change.

## Alternatives
- Take the rotation as a rotated shape: the layout format, the drawing and the overlap check are all axis-aligned; a general polygon is a bigger change for a thumb cluster's few degrees.
- Match legends to codes without asking: a legend says `Shift` or `Fn`, not which key, and a wrong guess types the wrong thing; the guess is a start the user confirms.
