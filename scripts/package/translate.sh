#!/bin/sh
# Writes a frontend's desktop file and metainfo, or with common the polkit policies of packaging/common, with the words of the one
# catalog (docs/adr/0011-user-facing-text-in-core.md) in every language of po/*.po: a Name[<lang>] line per entry of the desktop file
# (msgfmt --desktop), a translated element per language in the metainfo and in each policy's description and message (msgfmt --xml).
# The English stays as it is in packaging/<frontend>/ and packaging/common/.
# A frontend's metainfo also gets its <releases> entry (scripts/package/releases.sh). scripts/i18n/extract.sh puts the words in the template.
# For the packages (scripts/package/stage.sh, the {GEN}/<frontend>/ and {GEN}/common/ sources of packaging/install.manifest).
# sh scripts/package/translate.sh <frontend|common> <outdir>
set -eu
[ $# -eq 2 ] || { echo "usage: sh scripts/package/translate.sh <frontend|common> <outdir>" >&2; exit 2; }
frontend=$1
out=$2
cd "$(dirname "$0")/../.."
. packaging/package.env
mkdir -p "$out"
# why: msgfmt reads the languages from a LINGUAS file beside the catalogs, and the template (po/*.pot) is none
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for po in po/*.po; do
  [ -e "$po" ] || continue
  cp "$po" "$tmp/"
  basename "$po" .po >> "$tmp/LINGUAS"
done
if [ "$frontend" = common ]; then
  for policy in packaging/common/*.policy; do
    [ -e "$policy" ] || continue
    # why: gettext has no ITS rules for a polkit policy, scripts/i18n/its has them (GETTEXTDATADIRS must be absolute). msgfmt writes
    # xml:lang as a BCP 47 tag (pt-BR), while polkit looks an element up by the locale's name (pt_BR, then pt), so the tag goes back to it
    GETTEXTDATADIRS=$PWD/scripts/i18n msgfmt --xml --template="$policy" -d "$tmp" -o "$tmp/policy"
    sed -E 's/xml:lang="([a-z]+)-([A-Z]{2})"/xml:lang="\1_\2"/g' "$tmp/policy" > "$out/${policy##*/}"
  done
  exit 0
fi
# why: scripts/package/frontend.sh reads the frontend from $part, and without it takes kde's identity
part=$frontend
. scripts/package/frontend.sh
# why: --keyword with no word drops msgfmt's default keywords, which include Icon (a file name, no message): the four left are the ones
# scripts/i18n/extract.sh takes from the file
msgfmt --desktop --keyword --keyword=Name --keyword=GenericName --keyword=Comment --keyword=Keywords \
  --template="packaging/$frontend/$APP_ID.desktop" -d "$tmp" -o "$out/$APP_ID.desktop"
msgfmt --xml --template="packaging/$frontend/$APP_ID.metainfo.xml" -d "$tmp" -o "$out/$APP_ID.metainfo.xml"
# why: the release entry is the tag's and the commit's date, not a line to edit at each release (docs/adr/0027-metainfo-release-entry.md)
sh scripts/package/releases.sh "$out/$APP_ID.metainfo.xml"
