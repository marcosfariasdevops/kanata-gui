#!/bin/sh
# Tests of scripts/check/i18n.sh, on copies of what it reads with one breach each (scripts/check/scripts.sh runs them).
set -eu
# shellcheck source=lib.sh
. "$(dirname "$0")/lib.sh"

# scripts/check/i18n.sh, on a copy of what it reads: it passes on the tree, and fails, with the right message, on each breach
i18n_fresh() {
  rm -rf "$ws"
  mkdir -p "$ws/docs"
  git ls-files -co --exclude-standard -z -- Cargo.toml scripts po crates packaging | tar --null -T - -cf - | tar -xf - -C "$ws"
  cp docs/glossary.md "$ws/docs/"
}
i18n() { sh "$ws/scripts/check/i18n.sh"; }
message=crates/core/src/text/message.rs
# edit <file> <sed expression>: the copy's file, changed
change() { sed -i "$2" "$ws/$1"; }
i18n_fresh
expect 'i18n: the tree holds it' ok 'untranslated' i18n
i18n_fresh
append crates/frontend-kde/qml/Main.qml 'Controls.Label { text: "Start now" }'
expect 'i18n: a word in a user-visible property of the QML' fail 'a string in a user-visible property' i18n
i18n_fresh
append crates/frontend-kde/qml/Main.qml 'QtObject { property var key: "two words" }'
expect 'i18n: a string that reads like words in the QML' fail 'a string that reads like words' i18n
i18n_fresh
append crates/frontend-kde/qml/Main.qml 'Controls.Label { text: qsTr("x") }'
expect 'i18n: a translation call in the QML' fail 'a translation call in QML' i18n
i18n_fresh
append crates/frontend-kde/qml/Main.qml 'Controls.Label { text: Words.appTitle; icon.name: "view-refresh" }'
expect 'i18n: a message and an icon name in the QML' ok '' i18n
blp=crates/frontend-gnome/ui/window.blp
i18n_fresh
append "$blp" 'Label { label: "Start now"; }'
expect 'i18n: a word in a user-visible property of a Blueprint file' fail 'a string in a user-visible property' i18n
i18n_fresh
append "$blp" 'Label { label: _("Start"); }'
expect 'i18n: a translation call in a Blueprint file' fail 'a translation call in Blueprint' i18n
i18n_fresh
append "$blp" 'Label { name: "two words"; }'
expect 'i18n: a string that reads like words in a Blueprint file' fail 'a string that reads like words' i18n
i18n_fresh
append "$blp" 'Image { name: "startIcon"; icon-name: "view-refresh-symbolic"; }'
expect 'i18n: a widget name and an icon name in a Blueprint file' ok '' i18n
i18n_fresh
append crates/core/src/lib.rs 'pub fn shown() -> &'"'"'static str { "Hello there my friend" }'
expect 'i18n: a sentence literal in the Rust' fail 'words for the user outside the text module' i18n
i18n_fresh
append crates/core/src/lib.rs '// i18n: not shown, a test of the check'
append crates/core/src/lib.rs 'pub fn shown() -> &'"'"'static str { "Hello there my friend" }'
expect 'i18n: a sentence literal marked as not shown' ok '' i18n
i18n_fresh
change "$message" 's/"_Restart"/"_Restart it"/'
expect 'i18n: a stale template' fail 'out of date' i18n
i18n_fresh
change po/pt_BR.po 's/porta {port}; escolha/porta; escolha/'
expect 'i18n: a translation that lost a placeholder' fail 'lost placeholders' i18n
i18n_fresh
change po/pt_BR.po 's/^msgstr "_Iniciar"/msgstr "Iniciar"/'
expect 'i18n: a translation that lost its mnemonic' fail 'lost its mnemonic' i18n
i18n_fresh
change po/pt_BR.po 's/porta {port}; escolha/porta {porta}; escolha/'
expect 'i18n: a translation with a placeholder the message lacks' fail 'placeholders the message lacks' i18n
i18n_fresh
change "$message" 's/"No preset can be read"/"No PRESET can be read"/'
expect 'i18n: a glossary term spelled otherwise' fail 'is spelled "Preset"' i18n
i18n_fresh
change po/pt_BR.po 's/^msgid "Never started"/msgid "Never began"/'
expect 'i18n: a translation of a message the template lacks' fail 'this message is used but not defined' i18n
i18n_fresh
printf '\n#~ msgid "Gone"\n#~ msgstr "Foi"\n' >> "$ws/po/pt_BR.po"
expect 'i18n: an obsolete entry' fail 'obsolete entries' i18n
i18n_fresh
change po/pt_BR.po 's/^"Language: pt_BR/"Language: pt/'
expect 'i18n: a header whose Language is not the file' fail 'the header'"'"'s Language is not pt_BR' i18n
i18n_fresh
change "$message" 's/tr("@title:window the name of the app", "Kanata")/tr("", "Kanata")/'
expect 'i18n: a message without a context' fail 'a message without a context' i18n
i18n_fresh
change "$message" 's/tr("@action:button start kanata", "_Start")/tr(CONTEXT, "_Start")/'
expect 'i18n: a message whose context is not a literal' fail 'takes its context and words as literals' i18n

finish
