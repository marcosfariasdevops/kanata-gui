# 0011: User-facing text lives in core, in one gettext catalog read with gettext-rs

Status: accepted, 2026-12-08. Amends [ADR 0002](0002-stack.md) (the QML holds no words: the UI shows finished strings from `crates/core`). Builds on [ADR 0008](0008-session-and-frontends.md) (frontends are thin) and [ADR 0009](0009-frontend-identity.md) (each frontend is its own application and shares kanata's data). #94 asked for it.

## Context
[ADR 0002](0002-stack.md) fixes QML with Kirigami for the UI and says nothing about where the words come from. The usual KDE answer is ki18n in the QML.

usbguard-gui, the sibling project, took that answer. Its ADR 0006 put about 750 `i18n()` calls in QML. Its ADR 0026 moved every one into the shared Rust crates within a day, and ki18n was removed (#238, #247, #259 and #268 there). The reasons carry over:
- A second frontend would write, and translators translate, every sentence again.
- Security-relevant and error text must not differ between frontends.
- Page titles, labels and help text say the same thing in every frontend.
- The glossary wants its words the same everywhere.

Here the text starts in core. kanata-gui has several frontends by design ([ADR 0008](0008-session-and-frontends.md)): KDE and a headless one first, GNOME later.

The KDE and GNOME guidelines differ in the form of the same words: the mnemonic mark (`&` in Qt, `_` in GTK), where a form label takes a colon, and which roles are capitalized as a title. That difference is not a reason for a second message.

## Decision

### Where text lives
- Every user-facing string is a variant of one typed `Message` enum in the text module of `crates/core` (crates/core/src/text). Its values are fields of the variant. There is no lookup by a free string.
- Each message has a `msgctxt` that names its role: Title, Button, MenuItem, FormLabel, Tooltip, and so on. Where the words are ambiguous it also says what they stand for, so "Block" the button and "Block" the verb can differ in a language that needs it.
- Placeholders are named, as in `{port}`, never `%1`. A literal brace is doubled. Core fills them after translation from the typed values it holds. A filled value is inserted as it is and is never read again for placeholders.
- Plurals are gettext's (`msgid_plural` and the catalog's `Plural-Forms`). A sentence with a count or a name is one message, never assembled from parts in a frontend.
- A message is plain text, with no markup.
- Frontends get finished strings. Results that core hands out carry their messages already formed. For the fixed text of a page a frontend names the variant. A frontend holds no string that reads like words: a toolkit's own stock text (standard buttons, its About page labels) is the toolkit's.
- Strings that decide something other than words (an icon name, a colour, which dialog) are keys of the frontend, made at its edge from enums core hands out. They are not messages.

### Never translated
- Layer names, which the user's config defines.
- kanata key names, which are kanata's own language ([kanata.md](../kanata.md)).
- Preset names.
- kanata's own diagnostics (the output of `kanata --check`, the journal), which are shown as text.

### The catalog
- One gettext domain, `kanata-gui`: one `po/kanata-gui.pot` and one `po/<lang>.po` per language, compiled with `msgfmt` when a package is built.
- `kanata-gui-common` installs the compiled catalog as `locale/<lang>/LC_MESSAGES/kanata-gui.mo` under the data directory. Each frontend package depends on it, and each Flatpak bundles its own copy ([ADR 0006](0006-flatpak-sandbox.md), [ADR 0009](0009-frontend-identity.md)).
- The words of a frontend's desktop file and metainfo (`packaging/<frontend>/`) and of the polkit policy's action (`packaging/common/`, its description and message) are in the same template, with no context (`msgfmt` looks them up by the words alone): `scripts/i18n/extract.sh` reads them with `xgettext` (the policy through the ITS rules in `scripts/i18n/its`, which gettext lacks), and `scripts/package/translate.sh` writes the files a package installs with `msgfmt --desktop` and `--xml` (#132, #153). The policy is translated in the file rather than through polkit's `gettext-domain`, which reads the catalog from the system's locale directory, not from the data directory where the catalog is installed. The English stays in the files in `packaging/`; `scripts/check/install.sh` holds that the translation reaches each.
- `scripts/check/i18n.sh` holds that a translation keeps its mnemonic (`msgfmt --check-accelerators` takes one mark for a whole file, and the mark depends on the role).

### The reader
- The reader is gettext-rs 0.9 with the `gettext-system` feature. It binds glibc's own libintl, so no GNU gettext is built from source. This matters for offline, reproducible builds ([ADR 0016](0016-reproducible-offline-builds.md)). Without the feature, gettext-sys compiles GNU gettext from its bundled source.
- Checked in the crate's source (gettext-rs 0.9.0 and gettext-sys 0.27.1): both are MIT, `gettext-system` is a plain feature of gettext-sys, and the API has `pgettext` and `npgettext`, so `msgctxt` and plurals work. It depends only on `libc` and `locale_config`.
- The reader sits behind one small function in core (message in, string out; and one call at start-up that sets the domain and its directory). Changing the reader touches that one place.
- Why not usbguard-gui's own reader of `.mo` files (about 760 lines): it exists because a root helper there must run from a tree without the catalog, and the app has several processes. Here there is no root helper and the app is one process, so the C library's reader is enough and costs no code to maintain.

Accepted costs:
- **The locale is global to the process.** `setlocale` and the text domain are process-wide. The language is picked once at start-up from the environment in gettext's order (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`) and does not change while the app runs.
- **A translation shows only where its locale is installed.** glibc's `setlocale` fails for a locale the system lacks, and gettext then answers with the English. On a native install that is the distribution's langpack. In a Flatpak it is the Locale extension of the runtime. The app does not work around this.
- **A test of a translated language runs in its own test binary**, because the locale is global and tests in one binary share it. Tests of the English text and of the placeholder logic need no locale.

### Roles and the frontend's adapter
Each message has a semantic role, from its `msgctxt`: window or page title, heading, button, menu item, form label, option, placeholder, tooltip, notification title, or sentence.

- A message whose role takes a mnemonic marks it with `_` before the letter. The translator moves it. Core strips the mark and reports its position. In other roles `_` is a plain character.
- Each frontend has an adapter that applies form by role alone: the mnemonic mark (`&` in Qt, `_` in GTK, a literal one escaped), the ellipsis on an action that asks for more before it acts, the colon on a form label where its guidelines put one, and title capitalization where its guidelines ask for it for that role.
- The colon and the ellipsis are themselves messages with one placeholder, so a language sets its own spacing and mark.
- Messages are written in sentence capitalization, with the glossary's terms as it spells them. Title capitalization is applied to the untranslated English only, through one function of the text module. A translation is shown as the translator wrote it.
- A difference between HIGs is never a reason for a frontend to have a message of its own.

### The check
scripts/check/i18n.sh fails when:
- the committed template is not what extraction gives now (`xgettext --language=Rust`, with the text module's constructors as keywords, no creation date in the header);
- a message has no context;
- a translation lost a placeholder, or uses one the message does not have (a plural form may leave `{count}` out), or lost its mnemonic;
- a glossary term is spelled otherwise than the glossary spells it;
- a QML file (later a Blueprint file) contains a translation call, or a string literal that reaches a user-visible property or reads like words;
- Rust has a sentence literal outside the text module that is not marked as not shown.

The glossary is docs/glossary.md and arrives with #18. The script, the text module, the extraction script and the pseudo-translation used in tests are #18's work.

## Consequences
- A sentence is written and translated once, and reads the same in every frontend, including the headless one.
- A new string is a variant and a regenerated template. Forgetting the template fails CI. A frontend cannot show words of its own without the check failing.
- ki18n, KUIT markup and KDE's per-app language override are not used. A translator sees gettext contexts and brace placeholders.
- The package build needs `msgfmt`, and the dev box image needs gettext for `xgettext` and `msgfmt`.
- The language cannot change while the app runs.
- A language is shown only where its locale is installed. Documentation for packagers and Flatpak users says so.
- The core crate links libintl, which is part of glibc. A build on a libc without it (musl) is not supported by this record.
- Title capitalization by rule exists for English only. A language that needs another form per role would need a second message, which this record does not add.

## Alternatives considered
- ki18n in the QML: the 750-call route usbguard-gui had to undo, and a KDE-only catalog the next frontend cannot read.
- usbguard-gui's own `.mo` reader: about 760 lines to maintain for a need (a tree without the catalog, several processes) this app does not have.
- gettext-rs without `gettext-system`: builds GNU gettext from source, which does not suit offline builds.
- Fluent: another format beside the gettext tools that translation platforms and both desktops' translators use.
- Keys in core and a catalog per frontend: the duplication this record removes.
- Positional placeholders (`%1`): a translator reorders them blind and a check cannot tell a dropped one from a renamed one.
- A message per guideline (one with `&`, one with `_`): twice the catalog for a difference a role and an adapter express.
- Changing the language at run time: every shown string would be made again, for a setting people change once.
