#!/bin/sh
# Compares the packages of two builds of one commit by checksum. The shared package (NAME-common: the catalog, the licences and the
# bundled kanata) must be byte for byte alike; a frontend's package is compared and its difference printed, but does not fail
# (docs/adr/0016-reproducible-offline-builds.md: cxx-qt-build links Qt's modules in an order that changes from build to build, #103). The build records (*.buildinfo) are left out: they list what was installed and
# differ when a distro's repository moved between the builds, which then explains a difference in the packages.
# Prints "reproducible" and succeeds when the shared packages are alike; otherwise prints what differs, then the records' difference, and
# fails.
# sh scripts/package/compare.sh <dir-a> <dir-b>
set -eu
a=$(cd "$1" && pwd) b=$(cd "$2" && pwd)
cd "$(dirname "$0")/../.."
. packaging/package.env
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# sums <dir> shared|frontend: the checksums of that kind of package
sums() {
  (cd "$1" && for f in *; do
    [ -f "$f" ] || continue
    case $f in
      *.buildinfo) ;;
      "$NAME-common"[-_]*) [ "$2" != shared ] || sha256sum "$f" ;;
      *) [ "$2" != frontend ] || sha256sum "$f" ;;
    esac
  done)
}
for kind in shared frontend; do
  sums "$a" $kind > "$tmp/a-$kind"
  sums "$b" $kind > "$tmp/b-$kind"
done
[ -s "$tmp/a-shared" ] || { echo "no shared package in $a" >&2; exit 1; }
cmp -s "$tmp/a-frontend" "$tmp/b-frontend" || {
  echo "known difference, not checked (docs/adr/0016-reproducible-offline-builds.md, #103): the frontend's packages differ" >&2
  diff -u "$tmp/a-frontend" "$tmp/b-frontend" >&2 || true
}
if cmp -s "$tmp/a-shared" "$tmp/b-shared"; then echo reproducible; exit 0; fi
echo "the two builds differ ($a, $b):" >&2
diff -u "$tmp/a-shared" "$tmp/b-shared" >&2 || true
for r in "$a"/*.buildinfo; do
  [ -f "$r" ] || continue
  other=$b/$(basename "$r")
  [ -f "$other" ] || { echo "$(basename "$r") has no counterpart in $b" >&2; continue; }
  diff -u "$r" "$other" >&2 || echo "the build records differ: the build environment moved between the two builds" >&2
done
exit 1
