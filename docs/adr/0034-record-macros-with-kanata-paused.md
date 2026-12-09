# 0034: A macro is recorded by typing it, with kanata stopped meanwhile

Status: accepted, 2026-12-09. Builds on [ADR 0008](0008-session-and-frontends.md) (the session runs kanata, the frontend shows it) and [ADR 0011](0011-user-facing-text-in-core.md) (text in core). #69 asked for it.

## Context
A macro's or a tap-dance's steps are added one key at a time in the key edit panel. Typing them would be quicker, but a running kanata grabs the keyboard and sends its own output: the window would read kanata's remapped keys, or none at all, not the keys the user pressed.

## Decision
- **kanata stops while a macro is recorded.** The session's `start_recording` stops kanata's unit when it is up and tells `Recording::Pausing`, then `Recording::On` once the unit stopped; with kanata not running it tells `On` at once. `stop_recording` tells `Off` and starts kanata again when the recording stopped it. A stop that fails ends the recording. A recording ended while kanata is still stopping starts kanata once the stop is done. Quitting ends a recording, so kanata is started again on the way out.
- **The window reads the keys.** While `On`, the frontend hands core's key edit panel the keys pressed and released, by their XKB keycode. A key that is not a modifier is a step, with the modifiers held then; a modifier pressed and released alone is a step of its own. Auto-repeat is ignored, and nothing is recorded into a full list.
- **The recording ends with the panel.** In the KDE frontend the Record keys button records while it has the focus: clicking it again, Esc, moving the focus away, applying or cancelling the panel all end it.

## Consequences
- While recording, the keyboard is the plain one: every remap is off for those seconds, in every window. The note under the button says so.
- Delays are not recorded: the time between keys is not a step. The user adds a delay by hand where one is needed.
- Esc ends the recording, so it cannot be recorded; it is added as a key step by hand.

## Alternatives
- Read the keys from the evdev device beside kanata: kanata holds the device grabbed, so nothing else reads it.
- Read kanata's output and map it back: the output is the remapped keys, and a layer, a tap-hold or a macro on the way changes or hides what was pressed.
