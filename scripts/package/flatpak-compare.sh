#!/bin/sh
# Compares two builds of one commit's Flatpak by the programs inside: the bundles are imported into a repository of their own and checked out,
# and every file under files/ must be byte for byte alike (the bundled kanata and kanata-gui-ctl, the catalog, the metadata) except the frontend's
# program, whose difference is printed but does not fail, as for the packages (docs/adr/0016-reproducible-offline-builds.md, #103). The builds'
# records (<bundle>.buildinfo: the runtime, SDK and extension commits and the compiler) are printed when the builds differ, since Flathub moves
# those under one ref. files/manifest.json is left out: it is flatpak-builder's copy of the manifest, which names the checkout the build ran from
# (the second build runs from another path), not what the build made. Needs flatpak and ostree.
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
  (cd "$tmp/$2/files" && sha256sum bin/"$PACKAGE" > "$tmp/$2.frontend" && find . -type f ! -path "./bin/$PACKAGE" ! -path ./manifest.json | sort | xargs sha256sum > "$tmp/$2.shared")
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
if [ -f "${a%.flatpak}.buildinfo" ] && [ -f "${b%.flatpak}.buildinfo" ]; then
  diff -u "${a%.flatpak}.buildinfo" "${b%.flatpak}.buildinfo" >&2 || echo "the build records differ: the runtime, the SDK or the extension moved between the two builds" >&2
fi
exit 1
