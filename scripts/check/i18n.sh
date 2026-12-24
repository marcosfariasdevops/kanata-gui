#!/bin/sh
# Fails on words in the QML that do not come from the shared code, while po/<name>.pot is not what scripts/i18n/extract.sh
# extracts now, and on a po/<lang>.po that is not in step with it (see "Each translation" below; untranslated and fuzzy
# messages are only counted). For the Rust messages (ADR 0011) it also fails on a message without a context, on a glossary
# term spelled otherwise than docs/glossary.md spells it, on a translation in po/<lang>.po whose placeholders are not the
# message's or that lost the message's mnemonic, on a tr() or trn() whose context or words are not literals (which
# extraction leaves out), and on a string literal in the Rust that reads like a sentence for the user but does not go through
# the text module (see "Rust text" below for how that is told).
#
# The QML (ADR 0011: no QML file holds a translatable string; the pages show the shared code's messages through the Words
# singleton and the bridges' finished properties) fails, line by line, a comment left out, on:
# - a translation call: i18n, i18nc, i18np, i18ncp, the xi18n* and KI18n.* forms, qsTr*, QT_TR_NOOP;
# - a string literal that reaches a user-visible property (one of props below, at the start of a line or after { or ;),
#   directly or through an expression, also as the argument of a call (a sentence picked by a string key); the empty
#   string is no text and passes, and a value that goes on past its line is read on its first line only;
# - anywhere else, a string literal that reads like words: a word of two letters or more, a space, another word. Keys,
#   icon names, separators and markup ("emblem-success", " · ", "<span>") have no such run and pass.
# There is no allowlist for the QML: a word a frontend shows is a message in the text module.
#
# The Blueprint files of the GNOME frontend (ADR 0031: they hold no words; the Rust sets each label from the shared code's messages)
# fail, line by line, a comment left out, on:
# - a translation call: _("..."), C_("...", "...");
# - a string literal in a user-visible property (bprops below), the empty string aside;
# - anywhere else, a string literal that reads like words, as in the QML. Widget names, icon names, action names, style classes and
#   breakpoint conditions have no such run and pass.
# Prints one line per miss and exits 1 if there is any. Run it in the dev box: sh scripts/dev/box sh scripts/check/i18n.sh
set -eu
cd "$(dirname "$0")/../.."
name=$(sed -n '/^\[workspace\.metadata\.repo\]/,/^\[/s/^name *= *"\(.*\)"$/\1/p' Cargo.toml)

props='text|title|subtitle|description|label|placeholderText|toolTip|headerText|displayName|checkedText|summary|helpfulAction|explanation|heading|intro|plainText|Accessible\.name|Accessible\.description|ToolTip\.text|Kirigami\.FormData\.label|Kirigami\.Settings\.[A-Za-z]+Text'
misses=$(mktemp)
pot=$(mktemp)
trap 'rm -f "$misses" "$pot"' EXIT

find crates -name '*.qml' -not -path '*/target/*' | LC_ALL=C sort | while IFS= read -r file; do
    # why: props goes in through the environment, awk -v would read its backslashes as escapes
    PROPS="$props" awk '
        function strip(s,   prev, head, call, rest) {
            # peel calls from the inside: a call becomes X, or keeps a quote when its arguments hold a literal (a
            # sentence picked by a string), so what is left holds a quote only where a literal reaches the property
            do {
                prev = s
                if (match(s, /[A-Za-z0-9_.]*\([^()]*\)/)) {
                    head = substr(s, 1, RSTART - 1)
                    call = substr(s, RSTART, RLENGTH)
                    rest = substr(s, RSTART + RLENGTH)
                    s = head (call ~ /["\x27`]/ ? "\"" : "X") rest
                }
            } while (s != prev)
            return s
        }
        /^[ \t]*(\/\/|import[ \t])/ { next }
        {
            code = $0
            sub(/[ \t]+\/\/.*$/, "", code)
            if (code ~ /(^|[^A-Za-z0-9_.])(KI18n\.)?x?i18n[a-z]*[ \t]*\(|qsTr[a-zA-Z]*[ \t]*\(|QT_TR(ANSLATE)?_NOOP/) {
                print FILENAME ":" FNR ": a translation call in QML; the words are a message of the shared code: " $0
                next
            }
            rest = code
            while (match(rest, "(^|[{;])[ \t]*(" ENVIRON["PROPS"] ")[ \t]*:[ \t]*")) {
                rest = substr(rest, RSTART + RLENGTH)
                value = rest
                sub(/;.*$/, "", value)
                gsub(/""|\x27\x27/, "", value)
                if (strip(value) ~ /["\x27`]/) {
                    print FILENAME ":" FNR ": a string in a user-visible property; show a message of the shared code: " $0
                    next
                }
            }
            line = code
            while (match(line, /"([^"\\]|\\.)*"|\x27([^\x27\\]|\\.)*\x27|`[^`]*`/)) {
                s = substr(line, RSTART + 1, RLENGTH - 2)
                line = substr(line, RSTART + RLENGTH)
                if (s ~ /[A-Za-z][a-z]+[ \t]+[A-Za-z][a-z]*/) {
                    print FILENAME ":" FNR ": a string that reads like words; show a message of the shared code: " $0
                    next
                }
            }
        }
    ' "$file"
done > "$misses"

# why: the properties of GTK and libadwaita widgets that show text; bprops goes in through the environment as props does
bprops='label|title|subtitle|description|text|tooltip-text|tooltip-markup|placeholder-text|heading|body|button-label|label-markup|secondary-text|primary-text|title-markup|subtitle-markup|summary|accessible-label|website-label|comments|application-name|developer-name|translator-credits|copyright|release-notes'
find crates -name '*.blp' -not -path '*/target/*' | LC_ALL=C sort | while IFS= read -r file; do
    PROPS="$bprops" awk '
        /^[ \t]*\/\// { next }
        {
            code = $0
            sub(/[ \t]+\/\/.*$/, "", code)
            if (code ~ /(^|[^A-Za-z0-9_])C?_[ \t]*\(/) {
                print FILENAME ":" FNR ": a translation call in Blueprint; the words are a message of the shared code: " $0
                next
            }
            if (code ~ "(^|[ \t{;])(" ENVIRON["PROPS"] ")[ \t]*:[ \t]*\"[^\"]") {
                print FILENAME ":" FNR ": a string in a user-visible property; set a message of the shared code from the Rust: " $0
                next
            }
            line = code
            while (match(line, /"([^"\\]|\\.)*"|\x27([^\x27\\]|\\.)*\x27/)) {
                s = substr(line, RSTART + 1, RLENGTH - 2)
                line = substr(line, RSTART + RLENGTH)
                if (s ~ /[A-Za-z][a-z]+[ \t]+[A-Za-z][a-z]*/) {
                    print FILENAME ":" FNR ": a string that reads like words; show a message of the shared code: " $0
                    next
                }
            }
        }
    ' "$file"
done >> "$misses"

# Rust text: a string literal outside crates/core/src/text that starts with a capital, has three words or more and is
# not in a log, panic, assert or Display line (nor the macro call such a line opens) reads like words for the user, which
# must be a Message of the text module. A heuristic: a literal that is not shown takes "// i18n: not shown, <why>" on its
# line or the line before. Tests are skipped (tests.rs, *_tests.rs, tests/, everything after an inline #[cfg(test)] or mod tests),
# and the fakes the tests drive (crates/core/src/service/fake.rs, crates/core/src/kanata/tcp/fake.rs, crates/session/src/fake.rs).
find crates/core/src crates/session/src crates/frontend-*/src -name '*.rs' -not -path 'crates/core/src/text/*' \
    -not -name 'tests.rs' -not -name '*_tests.rs' -not -path '*/tests/*' -not -name 'fake.rs' | LC_ALL=C sort |
    while IFS= read -r file; do
        awk '
            # a test module that is a file of its own is skipped, and the code after the declaration is read
            pending { pending = 0; if ($0 ~ /^[ \t]*(pub )?mod [A-Za-z0-9_]+;/) next; exit }
            /^[ \t]*#\[cfg\(test\)\]/ { pending = 1; next }
            /^[ \t]*mod tests/ { exit }
            /^[ \t]*\/\// { marked = ($0 ~ /i18n: not shown/); next }
            skipping { if ($0 ~ /\);|\),?[ \t]*$/) skipping = 0; marked = 0; next }
            /(log::|eprintln!|println!|panic!|unreachable!|assert|expect\(|reason *=|#\[|write!|writeln!|write_str\()/ {
                # an attribute closed on its own line (#[derive(...)]) opens nothing to skip
                if ($0 !~ /\);|\)\)?,?[ \t]*$|\][ \t]*$/) skipping = 1
                marked = 0
                next
            }
            {
                line = $0
                if (line !~ /i18n: not shown/ && !marked) {
                    while (match(line, /"([^"\\]|\\.)*"/)) {
                        s = substr(line, RSTART + 1, RLENGTH - 2)
                        line = substr(line, RSTART + RLENGTH)
                        if (s ~ /^[A-Z][a-z]+ [^ ]+ [^ ]+/) print FILENAME ":" FNR ": words for the user outside the text module: " s
                    }
                }
                marked = 0
            }
        ' "$file"
    done >> "$misses"

sh scripts/i18n/extract.sh "$pot"
cmp -s "$pot" "po/$name.pot" || echo "po/$name.pot: out of date, run sh scripts/i18n/extract.sh" >> "$misses"

# Each translation is in step with the template: msgfmt --check (header, plural forms, format strings), no message the
# template lacks or that it has and the translation lacks, no obsolete entry (#~), and the header's Language is the file's
# name. A message that is untranslated or fuzzy does not fail: it is counted and printed, so a change to an English text
# is not blocked by the translations that follow it (scripts/i18n/extract.sh merges it into every po and drops what is
# obsolete).
find po -name '*.po' | LC_ALL=C sort | while IFS= read -r po; do
    lang=$(basename "$po" .po)
    msgfmt --check --output-file=/dev/null "$po" 2>&1 | sed "s|^|$po: |" >> "$misses" || true
    msgcmp --use-untranslated "$po" "$pot" 2>&1 | sed "s|^|$po: |" >> "$misses" || true
    msgcmp --use-untranslated "$pot" "$po" 2>&1 | sed "s|^|$po: |" >> "$misses" || true
    obsolete=$(grep -c '^#~ msgid ' "$po" || true)
    [ "$obsolete" -eq 0 ] || echo "$po: $obsolete obsolete entries; run sh scripts/i18n/extract.sh" >> "$misses"
    grep -q "^\"Language: $lang\\\\n\"$" "$po" || echo "$po: the header's Language is not $lang" >> "$misses"
    untranslated=$(msgattrib --untranslated --no-obsolete --no-wrap "$po" | grep -c '^msgid ' || true)
    fuzzy=$(msgattrib --only-fuzzy --no-obsolete --no-wrap "$po" | grep -c '^msgid ' || true)
    # why: msgattrib prints the header entry, which has an empty msgid, when there is any message left
    echo "$po: $((untranslated > 0 ? untranslated - 1 : 0)) untranslated, $((fuzzy > 0 ? fuzzy - 1 : 0)) fuzzy"
done

# The catalog's Rust messages: contexts and glossary spelling in the template, placeholders and mnemonics in each language.
# why: python3 (in the box's image) reads the .po format; a message is the Rust's when a reference names a .rs file
# shellcheck disable=SC2046
python3 - "po/$name.pot" "$pot" docs/glossary.md $(find po -name '*.po' | LC_ALL=C sort) >> "$misses" <<'EOF'
import re, sys

def entries(path):
    """The entries of a .po/.pot file as dicts: refs, flags, ctx, id, plural, str (by form); obsolete ones left out."""
    out, cur, key = [], None, None
    new = lambda: {"refs": "", "flags": "", "ctx": None, "id": None, "plural": None, "str": {}}
    for raw in open(path, encoding="utf-8"):
        line = raw.rstrip("\n")
        if line.startswith("#~") or not line.strip():
            continue
        m = re.match(r'(msgctxt|msgid_plural|msgid|msgstr(?:\[(\d+)\])?)\s+"(.*)"$', line)
        starts = line.startswith("#") or (m and m.group(1) in ("msgctxt", "msgid"))
        if starts and cur is not None and cur["id"] is not None and not (m and m.group(1) == "msgid" and cur["id"] is None):
            out.append(cur)
            cur = None
        cur = cur or new()
        if line.startswith("#:"):
            cur["refs"] += line[2:]
            continue
        if line.startswith("#,"):
            cur["flags"] += line[2:]
            continue
        if line.startswith("#"):
            continue
        if m:
            word, text = m.group(1), m.group(3)
            key = ("str", int(m.group(2) or 0)) if word.startswith("msgstr") else ({"msgctxt": "ctx", "msgid": "id", "msgid_plural": "plural"}[word],)
        elif line.startswith('"') and key:
            text = line[1:-1]
        else:
            continue
        text = text.encode("utf-8").decode("unicode_escape").encode("latin-1").decode("utf-8")
        if key[0] == "str":
            cur["str"][key[1]] = cur["str"].get(key[1], "") + text
        else:
            cur[key[0]] = (cur[key[0]] or "") + text
    if cur is not None and cur["id"] is not None:
        out.append(cur)
    return [e for e in out if e["id"]]

def names(text):
    return set(re.findall(r"\{([A-Za-z0-9_]+)\}", text.replace("{{", "").replace("}}", "")))

def mnemonic(text):
    return re.search(r"_\w", text.replace("__", "")) is not None

# The tags of the roles that take a mnemonic and of those that take none, as Role::takes_mnemonic in
# crates/core/src/text/mod.rs has them (the test the_check_script_and_the_role_agree_on_which_tags_take_a_mnemonic reads
# these two lines); every `@label:` with a cue is a form label.
MNEMONIC_TAGS = ("@action", "@action:button", "@action:inmenu", "@option:check", "@option:switch", "@option:radio", "@label:state")
NO_MNEMONIC_TAGS = ("@title", "@title:window", "@title:group", "@title:notification", "@info", "@info:status", "@info:tooltip", "@info:placeholder", "@item", "@label")

def takes_mnemonic(ctx):
    tag = (ctx or "").split(" ")[0]
    return tag in MNEMONIC_TAGS or tag.startswith("@label:")

import pathlib

# A message's context and words are literals, or xgettext leaves the message out of the template.
literal = r'"(?:[^"\\]|\\.)*"'
calls = re.compile(r"(?<![\w])(?<!fn )(tr|trn)\(\s*+(" + literal + r"\s*+,\s*+)?(?!\))(?!" + literal + r")")
for root in ["crates/core/src/text"]:
    for path in sorted(pathlib.Path(root).rglob("*.rs")):
        if path.name == "tests.rs":
            continue
        source = path.read_text(encoding="utf-8")
        for call in calls.finditer(source):
            line = source.count("\n", 0, call.start()) + 1
            print(f"{path}:{line}: {call.group(1)}() takes its context and words as literals, or extraction leaves it out")

rust = lambda e: ".rs" in e["refs"]
template, fresh, glossary, translations = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4:]
terms = re.findall(r"^\| \*\*(.+?)\*\*", open(glossary, encoding="utf-8").read(), re.M)
for e in filter(rust, entries(fresh)):
    where = f'{template}: "{e["id"]}"'
    if not e["ctx"]:
        print(f"{where}: a message without a context")
    for text in filter(None, (e["id"], e["plural"])):
        for term in terms:
            for found in re.findall(r"(?<!\w)" + re.escape(term) + r"(?!\w)", text, re.I):
                if found[1:] != term[1:]:
                    print(f'{where}: "{found}" is spelled "{term}" (docs/glossary.md)')
for po in translations:
    for e in filter(rust, entries(po)):
        if "fuzzy" in e["flags"]:
            continue
        where = f'{po}: "{e["id"]}"'
        wanted = names(e["id"]) | names(e["plural"] or "")
        for text in e["str"].values():
            if not text:
                continue
            used = names(text)
            lost = wanted - used - ({"count"} if e["plural"] else set())
            if used - wanted:
                print(f"{where}: the translation has placeholders the message lacks: {sorted(used - wanted)}")
            if lost:
                print(f"{where}: the translation lost placeholders: {sorted(lost)}")
            if takes_mnemonic(e["ctx"]) and mnemonic(e["id"]) and not mnemonic(text):
                print(f"{where}: the translation lost its mnemonic (_)")
EOF

if [ -s "$misses" ]; then
    cat "$misses"
    echo "$(wc -l < "$misses" | tr -d ' ') problems with the translatable strings" >&2
    exit 1
fi