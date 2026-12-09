#!/bin/sh
# Writes a frontend's desktop file and metainfo with the words of the one catalog (docs/adr/0011-user-facing-text-in-core.md) in every
# language of po/*.po: a Name[<lang>] line per entry of the desktop file (msgfmt --desktop), a translated element per language in the
# metainfo (msgfmt --xml). The English stays as it is in packaging/<frontend>/. scripts/i18n/extract.sh puts the words in the template.
# For the frontend's package (scripts/package/stage.sh, the {GEN}/<frontend>/ sources of packaging/install.manifest).
# sh scripts/package/translate.sh <frontend> <outdir>
set -eu
[ $# -eq 2 ] || { echo "usage: sh scripts/package/translate.sh <frontend> <outdir>" >&2; exit 2; }
frontend=$1
out=$2
cd "$(dirname "$0")/../.."
. packaging/package.env
. scripts/package/frontend.sh
mkdir -p "$out"
# why: msgfmt reads the languages from a LINGUAS file beside the catalogs, and the template (po/*.pot) is none
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for po in po/*.po; do
  [ -e "$po" ] || continue
  cp "$po" "$tmp/"
  basename "$po" .po >> "$tmp/LINGUAS"
done
# why: --keyword with no word drops msgfmt's default keywords, which include Icon (a file name, no message): the four left are the ones
# scripts/i18n/extract.sh takes from the file
msgfmt --desktop --keyword --keyword=Name --keyword=GenericName --keyword=Comment --keyword=Keywords \
  --template="packaging/$frontend/$APP_ID.desktop" -d "$tmp" -o "$out/$APP_ID.desktop"
msgfmt --xml --template="packaging/$frontend/$APP_ID.metainfo.xml" -d "$tmp" -o "$out/$APP_ID.metainfo.xml"
