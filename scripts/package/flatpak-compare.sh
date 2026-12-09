#!/bin/sh
# Compares two builds of one commit's Flatpak by the programs inside: the bundles are imported into a repository of their own and checked out,
# and the bundled kanata and kanata-gui-ctl must be byte for byte alike; the frontend's binary is compared and its difference printed, but does
# not fail, as for the packages (docs/adr/0016-reproducible-offline-builds.md, #103). Needs flatpak and ostree.
# sh scripts/package/flatpak-compare.sh <bundle-a> <bundle-b> [frontend]
set -eu
a=$(cd "$(dirname "$1")" && pwd)/$(basename "$1") b=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
part=${3:-kde}
cd "$(dirname "$0")/../.."
. packaging/package.env
. scripts/package/frontend.sh
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# sums <bundle> <name>: the checksums of the programs of that bundle
sums() {
  ostree init --repo="$tmp/$2.repo" --mode=bare-user
  flatpak build-import-bundle "$tmp/$2.repo" "$1" >/dev/null
  ref=$(ostree refs --repo="$tmp/$2.repo" | grep "^app/$APP_ID/")
  ostree checkout --repo="$tmp/$2.repo" -U "$ref" "$tmp/$2"
  (cd "$tmp/$2/files" && sha256sum libexec/$NAME/kanata libexec/$NAME/$NAME-ctl > "$tmp/$2.shared" && sha256sum bin/"$PACKAGE" > "$tmp/$2.frontend")
}
sums "$a" a
sums "$b" b
cmp -s "$tmp/a.frontend" "$tmp/b.frontend" || {
  echo "known difference, not checked (docs/adr/0016-reproducible-offline-builds.md, #103): the frontend's program differs" >&2
  diff -u "$tmp/a.frontend" "$tmp/b.frontend" >&2 || true
}
if cmp -s "$tmp/a.shared" "$tmp/b.shared"; then echo reproducible; exit 0; fi
echo "the two builds differ:" >&2
diff -u "$tmp/a.shared" "$tmp/b.shared" >&2 || true
exit 1
