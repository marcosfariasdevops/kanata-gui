# 0022: The state remembers which presets were kept

Status: accepted, 2026-12-09. Extends [ADR 0010](0010-settings-and-state.md) (what `state.toml` holds) for #25 and #24.

## Context
[ADR 0012](0012-revert-outlives-the-app.md) puts every switch of the active preset behind a revert countdown the user answers. The tray ([ADR 0020](0020-tray-and-desktop-seams.md), #25) and the shortcuts (#27) cannot show the question, so #24 decided that they offer only presets that were kept at least once: a preset the user has seen working on their keyboard. Nothing remembered that.

## Decision
- `state.toml` of the app gains the key `kept`, a list of preset names. It is left out of the file while empty, and a file without it has an empty list, as every key has a default ([ADR 0010](0010-settings-and-state.md)); the version stays 1, since an older app ignores the key and an older write only drops it, which costs the tray its list.
- A name is added when the user keeps a change or a switch on trial (Keep), and when a start runs the preset (a start has no countdown to answer: the user pressed Start and watched it work). It is removed when the preset is deleted and follows a rename; a name whose preset is gone from the store (removed outside the app) is dropped when the list is next read.
- The tray offers the active preset and the presets in `kept` that the app can read (`kanata_gui_core::tray`). Choosing one from the tray runs it with no countdown the user sees: the session applies it as the window does, so the revert timer of ADR 0012 guards the moment of the apply, and keeps it as soon as the apply ends well. A preset that is not in the list is refused by the session (`Refusal::NotKept`) even when a frontend asks for it. The switch's countdown is not shown to the window either: the session publishes no `Changes` while a switch from the tray is kept at once. If that keep fails, the change stays on trial, the window shows the countdown and Keep as for any switch, and the failure reaches it as `Answered::Failed`; the tray only shows the unit's state.

## Consequences
- The tray never asks a question it cannot show, and a preset that was never confirmed cannot be run from it.
- A user who edits `state.toml` by hand can add a name to `kept`; that is their own keyboard and their own preset, as with `active_preset`.

## Alternatives considered
- **Mark the preset file:** the presets are the user's own files and may be shared ([ADR 0004](0004-config-ownership.md)); a mark about this machine's trust does not belong in them.
- **Offer every preset from the tray:** a preset that breaks the keyboard could be run with no way to answer the countdown.
