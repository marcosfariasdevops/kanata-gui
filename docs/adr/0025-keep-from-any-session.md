# 0025: The revert record carries the preset on trial, so any session can Keep it

Status: accepted, 2026-12-09. Amends [ADR 0012](0012-revert-outlives-the-app.md) (the record's keys, and what Keep and Revert do with them). Builds on [ADR 0022](0022-kept-presets.md) (the kept marks), [ADR 0023](0023-text-presets.md) (the text preset's draft) and [ADR 0010](0010-settings-and-state.md) (versioned TOML). #174 asked for it.

## Context
[ADR 0012](0012-revert-outlives-the-app.md) lets the countdown outlive the app: a restarted app, or a second frontend, finds the record and the timer and shows the same countdown. But what Keep must save lived only in the session that applied: an edited app preset in its `Edits`, the draft of a text preset in its memory. A session that did not apply could answer Keep, but had nothing to save: the config ran and the stored preset stayed as before, so the next start ran the old preset again, or the user's edits were lost with the app that held them.

## Decision

### The record carries the preset on trial
The record gets an optional table `[trial]` with three keys: `name` (the preset's name in the store), `kind` (`app` or `text`) and `content` (an app preset's JSON as the store writes it, or a text preset's text). The apply writes it with the rest of the record, before active.kbd is replaced, when the change has a preset to save: an edited app preset, or the draft of a text preset. A switch of the active preset has none: the stored preset is what runs, and Keep only confirms it.

- **Version.** The record stays at `version = 1`. The key is an addition, and a build that does not know it ignores it (the record is not read with `deny_unknown_fields`), so it still reverts; that is why the version is not raised, which would make an older `kanata-gui-ctl` refuse a record it could revert.
- **Size.** `content` is at most 1 MiB, a text preset's limit ([ADR 0023](0023-text-presets.md)); an app preset's JSON is a few KiB. The record is the previous active.kbd, the previous unit text and the trial: a few MiB at the worst, written atomically.
- **Permissions.** As the record already is ([ADR 0012](0012-revert-outlives-the-app.md)): mode 0600 in the private state directory (0700), written atomically, because it holds config text.
- **The revert does not read it.** `kanata-gui-ctl revert` and the session's revert put back what the older keys hold (active.kbd, the unit, the previous preset in `state.toml`) and never parse `[trial]`: a trial this build cannot understand cannot stop a revert.

### Keep
Keep, under the lock, reads the record, and with a trial: stops the timer, saves the trial in the store (an app preset read back through the store's schema steps, so a schema newer than this build's is refused; a text preset byte for byte), then removes the record. Every session does this the same way, the one that applied included: the record is the one place Keep reads the trial from, so the answers cannot differ.
- A save that fails keeps the config running and says so (`KeptUnsaved`, as before): the user's change runs, and the message tells it was not stored.
- A crash between stopping the timer and removing the record leaves a record without a timer, which the next session reverts ([ADR 0012](0012-revert-outlives-the-app.md), "A record without a timer"). Nothing is lost that was not already unconfirmed.

### What a build does with a record it does not understand
- **A record with no `[trial]`** (written by a build before this record, or for a switch): it reverts as before, and Keep keeps without saving.
- **A `[trial]` this build cannot read**, because a newer build wrote a kind, a key or a size it does not know: Keep **refuses**, before touching anything. The timer keeps running, the record stays, and the user can Revert (or the timer will). The config on trial is never kept without its preset being saved, and no stored preset is overwritten with something this build did not understand.
- **A record of a newer `version`** is refused as before ([ADR 0012](0012-revert-outlives-the-app.md), [ADR 0010](0010-settings-and-state.md)): nothing is read.

### Revert in another session
A session that did not apply knows neither what ran before nor the state the revert changed. After a revert it reads `state.toml` again (the revert put the previous active preset back there) and shows the stored preset again, as the applying session does from what it remembered. What kanata runs is unknown to it, as at any start of an app that finds kanata running, so its next apply restarts instead of reloading ([ADR 0003](0003-drive-kanata.md)).

## Consequences
- Quitting during the countdown and answering in the next session loses nothing: Keep there saves the change.
- A second frontend's Keep saves the change the first one made.
- A session that sees the record go cannot tell a Keep from a revert by another session; the preset it shows is read from the store either way, so it shows what is stored.
- The record may now hold a second copy of a preset, for as long as the countdown runs.

## Alternatives considered
- **A new record version.** An older `kanata-gui-ctl` would refuse to revert a record it could revert, which is the one thing the record must always allow.
- **The trial in a separate file.** Two files to write, lock and remove atomically for one fact; the record already has the lock and the lifetime.
- **Saving the trial when the change is applied.** The user has not confirmed it, and a revert would have to undo a stored preset, which is the loss ADR 0012's order (record, then change) exists to avoid.
- **The session that applied alone may Keep.** It is the state of the problem: a killed app leaves a countdown nobody can keep.
