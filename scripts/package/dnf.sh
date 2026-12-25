#!/bin/sh
# Inside a Fedora container: dnf install, bounded in time and tried three times. dnf stays on a mirror
# that only trickles, and with -q it says nothing: a release job's try stood silent at its install for 15 minutes, until the run was
# cancelled (docs/adr/0038-shorter-release.md).
# sh scripts/package/dnf.sh [<option>...] <package>...
set -eu
[ "$#" -gt 0 ] || { echo "usage: sh scripts/package/dnf.sh [<option>...] <package>..." >&2; exit 2; }
for try in 1 2 3; do
  code=0
  # why: a healthy mirror takes under a minute for the largest list, the KDE frontend's build dependencies
  timeout 300 dnf install -y -q --setopt=install_weak_deps=False "$@" || code=$?
  [ "$code" != 0 ] || exit 0
  # why: 124 is timeout's. Any other failure (a package that does not exist, a scriptlet) is dnf's answer, and a second try gives it again
  [ "$code" = 124 ] || exit "$code"
  echo "dnf install stalled (try $try of 3)" >&2
done
exit 1
