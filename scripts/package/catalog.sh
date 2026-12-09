#!/bin/sh
# Compiles the one catalog of the shared crates (docs/adr/0011-user-facing-text-in-core.md), po/<lang>.po, into
# <localedir>/<lang>/LC_MESSAGES/<domain>.mo, the layout the app reads (/usr/share/NAME/locale in a package); the domain is NAME of
# packaging/package.env. For the NAME-common package (scripts/package/stage.sh) and each Flatpak, which bundles its own copy.
# Prints each file it writes.
# sh scripts/package/catalog.sh <localedir>
set -eu
dir=$1
cd "$(dirname "$0")/../.."
. packaging/package.env
for po in po/*.po; do
  [ -e "$po" ] || continue
  lang=$(basename "$po" .po)
  mkdir -p "$dir/$lang/LC_MESSAGES"
  msgfmt --check -o "$dir/$lang/LC_MESSAGES/$NAME.mo" "$po"
  echo "$dir/$lang/LC_MESSAGES/$NAME.mo"
done
