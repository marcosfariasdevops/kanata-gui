#!/bin/sh
# Builds a pseudo-translation of po/<name>.pot, never shipped: every message in accented letters between ⟦ and ⟧, its
# placeholders ({device}, %1), markup and mnemonics left as they are, so text that does not come from the catalog stands
# out on screen. Writes <dir>/qps/LC_MESSAGES/<name>.mo (default dir: target/pseudo-locale) and prints how to run the app
# in it. Run it in the dev box: sh scripts/dev/box sh scripts/i18n/pseudo.sh [dir]
set -eu
cd "$(dirname "$0")/../.."
name=$(sed -n '/^\[workspace\.metadata\.repo\]/,/^\[/s/^name *= *"\(.*\)"$/\1/p' Cargo.toml)
dir=${1:-target/pseudo-locale}
po=$(mktemp)
trap 'rm -f "$po" "$po.en"' EXIT

msgen --no-wrap --output-file="$po.en" "po/$name.pot"
# why: the template's header names no language or plural rule; the pseudo language has English's
sed -i -e 's/^"Language: \\n"$/"Language: qps\\n"/' \
    -e 's/^"Plural-Forms: .*"$/"Plural-Forms: nplurals=2; plural=(n != 1);\\n"/' "$po.en"
# shellcheck disable=SC2016
msgfilter --keep-header --no-wrap --input="$po.en" --output-file="$po" perl -Mutf8 -CSD -0777 -pe '
    my %accent = (a => "á", e => "é", i => "í", o => "ö", u => "ü", A => "Å", E => "É", I => "Í", O => "Ö", U => "Ü");
    s/(\{[A-Za-z0-9_]+\}|\{\{|\}\}|%\d+|<[^>]*>|&[a-z]+;|_\w)|([aeiouAEIOU])/defined $1 ? $1 : $accent{$2}/ge;
    s/\A/⟦/; s/\z/⟧/;
'
mkdir -p "$dir/qps/LC_MESSAGES"
msgfmt --output-file="$dir/qps/LC_MESSAGES/$name.mo" "$po"
echo "pseudo-translation: $dir/qps/LC_MESSAGES/$name.mo"
echo "run: sh scripts/dev/box env LANGUAGE=qps KANATA_GUI_LOCALEDIR=$(cd "$dir" && pwd) cargo run -p kanata-gui-kde"
echo "(the toolbox passes no variable of the host on, so they go through env inside it; glibc ignores LANGUAGE while the locale is C or POSIX)"