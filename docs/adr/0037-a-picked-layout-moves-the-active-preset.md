# 0037: Picking a physical layout moves the active preset to it

Status: accepted, 2026-12-24. Amends [ADR 0033](0033-custom-keyboard-geometry.md) ("The setting names it": an existing preset kept its geometry). #272 asked for it.

## Context
The keyboard view and the generated config use the preset's own layout. Picking another physical layout wrote only the setting, which new presets start from. The first start makes a preset, so from then on the picker changed nothing the user could see, and no other control changed a preset's layout.

## Decision
- **The active app preset moves to the picked layout, as a change like any other**: the keyboard view shows it at once, Apply runs it on trial, Keep saves it, Discard and a revert take it back. Nothing is written to the preset's file before that ([ADR 0012](0012-revert-outlives-the-app.md)).
- **A key the picked layout does not have loses what it does**, since a config cannot map it. While the change is not kept, picking a layout with the key brings its action back from the applied preset.
- **A pick waits while it cannot be taken**: while a change is on trial, and while a preset other than the active one is shown.
- Other presets keep the layout they are on, so a preset made for another keyboard ([ADR 0029](0029-a-preset-per-keyboard.md)) is left alone. A text preset has no layout; the view shows the picked one.

## Consequences
- After Discard the setting names the picked layout and the active preset is on its own again. Picking another layout moves it.
- A second preset has to be made active before a pick moves it.

## Alternatives
- Draw every preset on the setting's layout: the drawing would differ from the `defsrc` kanata runs.
- Rewrite every stored preset at a pick: it would change files with no trial and no way back, and drop the keys of presets made for other keyboards.
