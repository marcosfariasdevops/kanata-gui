# Glossary

The words the UI uses, spelled as this table spells them: in a message ([ADR 0011](adr/0011-user-facing-text-in-core.md)), in the docs and in an issue. `scripts/check/i18n.sh` fails on a message that spells a term otherwise (the case of its first letter is free). A word under *Avoid* is not used for the thing, in the UI or in the docs.

## The words of the UI

| Term | Means | Avoid | pt_BR |
|---|---|---|---|
| **kanata** | The program that remaps the keyboard, which the app drives. Always lower case in a sentence, as upstream writes it; the app is Kanata (capitalized) only as the name of the window. | Daemon, Backend, Engine | kanata |
| **Preset** | A named set of remappings the app keeps and the user picks, one at a time. The app turns it into a config for kanata. | Profile, Setup, Scheme, Keymap | predefinição |
| **Active preset** | The preset kanata runs. It cannot be deleted. | Current preset, Running preset | predefinição ativa |
| **Preset of its own** | The preset a keyboard runs on a kanata of its own while every other keyboard runs the active preset ([ADR 0029](adr/0029-a-preset-per-keyboard.md)). The keyboard is the system's name of it; giving it one is a *claim* in the code, never in the UI. | Profile per device, Per-keyboard profile, Claim (in the UI) | predefinição própria |
| **Shown preset** | The preset the Keyboard page shows. The user picks it on the Presets page; it may be another than the active one, and picking it does not change what kanata runs. | Selected preset, Open preset | predefinição exibida |
| **Config** | The text kanata reads: a file in its own language ([kanata](kanata.md)). A preset made by the app generates one; a preset written as text is one. | Script, Settings file | configuração |
| **Layer** | A set of keys that is active at a time; kanata holds one active layer and the app shows its name. A preset's layers are tabs above the keyboard, the base layer first: the one kanata starts in. The name is the user's own and is shown as it is. | Mode, Page, Level | camada |
| **Action** | What a key does when pressed: a key code, a layer change, a tap-hold, a macro, a Unicode character, a mouse button, the wheel or the pointer. | Function, Command, Binding | ação |
| **Tap** | A press that is released before the hold time: the first of the two actions of a tap-hold. | Click, Press (alone), Short press | toque |
| **Hold** | A press kept down past the hold time: the second action of a tap-hold. | Long press, Press and hold | manter pressionada |
| **One-shot** | A key that gives the next key press a modifier, or puts it on a layer, without being held; it ends after that press or its timeout. | Sticky key | só na próxima tecla |
| **Tap dance** | A key that does a different thing for each count of taps in a row: one tap, two taps, and so on, within a short wait. | Multi-tap, Double tap | dança de toques |
| **Caps word** | An action that capitalises the letters of the word being typed, and ends at a key that is no part of a word or after a pause. | Caps lock (it ends by itself) | maiúsculas na palavra |
| **Chord** | Keys pressed together that do an action of their own; pressed apart, each does what its layer says. A chord is the preset's, not a layer's, and it can be off on some layers. Not a key with modifiers held, which the key edit panel shows as Ctrl+A. | Combo, Key combination | acorde |
| **Leader key** | A key whose action starts a leader sequence (kanata's `sldr`): the keys typed next, within the sequence timeout, are matched against the preset's leader sequences. | Prefix key, Sequence key | tecla líder |
| **Leader sequence** | Keys typed one after another after the leader key that do an action of their own. No sequence starts with another's keys. | Macro (a macro types keys), Shortcut | sequência da tecla líder |
| **Transparent** | A key of a layer that does nothing there, so the key of the layer below acts. | Empty, Blank, Passthrough, Inherit | transparente |
| **Apply** | Make kanata run a preset: write its config, check it and start or restart kanata. It is the Keyboard page's action for the changed preset and the Presets page's action for another preset; after the second, Keep saves nothing, since the preset that runs is the stored one. | Activate, Load, Deploy, Switch to | aplicar |
| **Revert** | Go back to the preset that ran before an Apply, which the app does by itself when the user does not confirm the new one in time. | Undo, Rollback, Cancel (a cancel stops a dialog) | reverter |
| **Journal** | What systemd's journal holds of kanata: the last lines of its output, which the window shows when the unit fails. The lines are shown as they are. | Log, Output, Console | diário |
| **Unit** | The systemd user unit that runs kanata, which the app writes, starts and stops: one instance of it for every keyboard without a preset of its own, and one for each keyboard with one ([ADR 0029](adr/0029-a-preset-per-keyboard.md)). | Service (a unit is one kind), Daemon, Job | unidade |
| **Connection** | The app's link to kanata's TCP server, which says which layer is active. | Link (in the UI), Socket, Session | conexão |

## Kanata's own words

The language of a config belongs to kanata ([upstream's guide](https://github.com/jtroo/kanata/blob/v1.12.0/docs/config.adoc)) and stays as upstream writes it, in every language, shown as code: `defsrc`, `deflayer`, `tap-hold`, `layer-switch`, `\_` and `trans` for a transparent key, and the names of keys. The UI's prose names the same ideas with the words of the table above, which a translation renders in its own language: *layer*, *tap*, *hold* and *transparent* are kanata's words that the table translates, and a config the user reads still has the originals.

## Never translated

- A layer's name, which the user's config defines.
- A preset's name.
- A key name, as kanata spells it.
- What kanata prints (the output of `kanata --check`) and what systemd and the journal say: shown as text.

## Translations

The last column gives the Portuguese (Brazil) word for each term, which `po/pt_BR.po` uses. A translation of a message writes a term as its language's column does.
