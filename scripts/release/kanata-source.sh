#!/bin/sh
# Writes the source archive of the bundled kanata, the pinned commit of the submodule KANATA_DIR, as
# <dir>/kanata-<version>-source.tar.gz, and prints its path. The release attaches it, so the source offer installed beside kanata
# (scripts/package/kanata.sh offer) does not depend on upstream staying online (docs/adr/0015-packaging.md, LGPL-3.0 obligations).
# git archive takes its times from the commit, so one commit always gives the same archive.
# sh scripts/release/kanata-source.sh <dir>
set -eu
mkdir -p "${1:?usage: sh scripts/release/kanata-source.sh <dir>}"
dir=$(cd "$1" && pwd)
cd "$(dirname "$0")/../.."
. packaging/package.env
commit=$(sh scripts/package/kanata.sh commit)
version=$(sh scripts/package/kanata.sh version)
out=$dir/kanata-$version-source.tar.gz
git -C "$KANATA_DIR" archive --format=tar.gz --prefix="kanata-$version/" -o "$out" "$commit"
echo "$out"
