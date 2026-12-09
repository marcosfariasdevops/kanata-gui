# 0021: A text preset is the user's own config, judged by kanata and shown as text

Status: accepted, 2026-12-09. Amends [ADR 0003](0003-drive-kanata.md): the app may also send `RequestCurrentLayerInfo`. #29 asked for it.

## Context
A text preset is a `.kbd` the user writes ([ADR 0004](0004-config-ownership.md)); the app does not parse it ([ADR 0003](0003-drive-kanata.md)). Its content is untrusted: it can hold kanata's `cmd` actions, and the bundled kanata is built without `cmd` ([ADR 0015](0015-packaging.md)). Checked against the pinned kanata (parser/src/cfg/list_actions.rs, parser/src/cfg/switch.rs, parser/src/cfg/defcfg.rs, src/tcp_server.rs): `cmd`, `cmd-log`, `cmd-output-keys`, `cmd-exit`, `clipboard-cmd-set` and `clipboard-save-cmd-set` run programs, and only when the binary has the cmd feature and the config sets `danger-enable-cmd`; a `RequestCurrentLayerInfo` is answered with the active layer's name and its `deflayer` source text.

## Decision
- **The text is data until kanata accepts it.** The editor's check writes the draft to a temp file beside active.kbd and runs `kanata --check --cfg <file>` on it, the check that gates a run ([ADR 0003](0003-drive-kanata.md)); the file is removed after. The draft is never run by the check. A run (`Session::run_text`) checks first: a text kanata refuses is reported with kanata's own words and nothing is saved or run.
- **A save keeps the draft, whether kanata accepts it or not.** The store holds what the user wrote; what kanata runs is active.kbd. Running the edited text of the active preset saves it and runs it on trial like a switch, by a restart ([ADR 0003](0003-drive-kanata.md): the app does not read a text preset's defcfg); a revert puts the earlier config back, and the stored text stays the edited one.
- **`cmd` is flagged, not blocked.** A scan of the text for `danger-enable-cmd` and the actions above (comments and strings skipped; kanata alone decides what the text means) tells the editor's check and a switch or run to flag it before it runs, with the reason: the bundled kanata runs it only with a kanata of the user's own, chosen in the settings. The scan is a hint: a text it misses is still judged by kanata, and a text it flags runs on a kanata that has the feature.
- **The layer's source is shown as text.** While kanata runs a text preset, the session asks `RequestCurrentLayerInfo` on connect and on each layer change, and the keyboard page shows `cfg_text` as read-only monospace plain text, not drawn on keys. It is kanata's answer, which any local process can also read ([ADR 0003](0003-drive-kanata.md), TCP threat model: a text preset's text is whatever the user wrote, so secrets do not belong in a .kbd). The command joins the list of what the app sends.
- A text preset is at most 1 MiB, so a file of another kind cannot fill the editor.

## Consequences
- The app never interprets a text preset; every judgment of it is kanata's, through `--check`.
- `(include …)` in a text is resolved by the check as it will be at run time (relative to active.kbd's directory); how an import treats it is #66's.
- A flagged text can still be run: the flag is the warning, kanata's `--check` and the missing feature are the stop.
