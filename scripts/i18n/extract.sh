#!/bin/sh
# Extracts the translatable strings into the one template po/<name>.pot (ADR 0011): the messages of the shared code's text
# module (xgettext --language=Rust, the constructors tr and trn), and the words of each frontend's desktop file and metainfo
# (packaging/<frontend>/) and of the polkit policy (packaging/common/), which scripts/package/translate.sh merges back at staging
# (#132, #153). No QML is read: the pages show the shared code's messages.
# Merges the new template into every po/<lang>.po that exists and drops the entries that left it. The template has no creation
# date, so it only changes with the strings.
# Run it in the dev box after adding or changing a string: sh scripts/dev/box sh scripts/i18n/extract.sh [outfile]
# With an outfile, writes the template there and merges nothing (scripts/check/i18n.sh uses it). Without one, it also writes
# the KDE frontend's Words bridge again (scripts/i18n/words.sh).
set -eu
cd "$(dirname "$0")/../.."
name=$(sed -n '/^\[workspace\.metadata\.repo\]/,/^\[/s/^name *= *"\(.*\)"$/\1/p' Cargo.toml)
out=${1:-po/$name.pot}
mkdir -p "$(dirname "$out")"
err=$(mktemp)
trap 'rm -f "$err"' EXIT

# why: the constructors of crates/core/src/text: tr(context, id) and trn(context, singular, plural, count)
# a test's own messages (tests.rs) are not the app's
find crates/core/src/text -name '*.rs' -not -name 'tests.rs' | LC_ALL=C sort | xargs xgettext \
    --language=Rust --from-code=UTF-8 --add-location=file --sort-by-file --force-po \
    --no-git --package-name="$name" --msgid-bugs-address=none --copyright-holder= \
    -ktr:1c,2 -ktrn:1c,2,3 \
    --files-from=- --output="$out" 2> "$err" || { cat "$err" >&2; exit 1; }
# why: xgettext exits 0 on a warning and may leave the message out of the template
if [ -s "$err" ]; then
    cat "$err" >&2
    echo "xgettext warned: fix the call above, or the message is missing from the template" >&2
    exit 1
fi
# why: --msgid-bugs-address must not be empty (xgettext warns that it was not specified), and the template has none
sed -i -e '/^"POT-Creation-Date:/d' -e 's/charset=CHARSET/charset=UTF-8/' -e 's/^"Report-Msgid-Bugs-To: none\\n"$/"Report-Msgid-Bugs-To: \\n"/' "$out"

# why: the words of the desktop entries and the metainfo (its ITS rules ship with gettext) follow the Rust messages in the same template,
# with no context, because msgfmt looks them up by the words alone. -k with no word drops xgettext's default keywords, Icon (a file
# name) among them; the four left are the ones scripts/package/translate.sh gives msgfmt
desk=$(mktemp) meta=$(mktemp) pol=$(mktemp)
trap 'rm -f "$err" "$desk" "$meta" "$pol"' EXIT
# shellcheck disable=SC2046
xgettext --language=Desktop --from-code=UTF-8 --add-location=file --sort-by-file --force-po --no-git --copyright-holder= \
    -k -kName -kGenericName -kComment -kKeywords --output="$desk" $(find packaging -name '*.desktop' | LC_ALL=C sort) 2> "$err" || { cat "$err" >&2; exit 1; }
# shellcheck disable=SC2046
xgettext --from-code=UTF-8 --add-location=file --sort-by-file --force-po --no-git --copyright-holder= \
    --output="$meta" $(find packaging -name '*.metainfo.xml' | LC_ALL=C sort) 2> "$err" || { cat "$err" >&2; exit 1; }
# why: gettext has no ITS rules for a polkit policy; scripts/i18n/its has them (each action's description and message), found through
# GETTEXTDATADIRS, which must be absolute
# shellcheck disable=SC2046
GETTEXTDATADIRS=$PWD/scripts/i18n xgettext --from-code=UTF-8 --add-location=file --sort-by-file --force-po --no-git --copyright-holder= \
    --output="$pol" $(find packaging -name '*.policy' | LC_ALL=C sort) 2> "$err" || { cat "$err" >&2; exit 1; }
sed -i 's/charset=CHARSET/charset=UTF-8/' "$desk" "$meta" "$pol"
msgcat --use-first --output-file="$out" "$out" "$desk" "$meta" "$pol"

[ $# -eq 0 ] || exit 0
sh scripts/i18n/words.sh
for po in po/*.po; do
    [ -e "$po" ] || continue
    msgmerge --quiet --update --backup=none "$po" "$out"
    # why: a message that left the template stays in the po as an obsolete entry (#~) unless it is dropped here
    msgattrib --no-obsolete --output-file="$po" "$po"
done