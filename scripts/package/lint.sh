#!/bin/sh
# Inside a Debian or Ubuntu container, with the network: lints the newest .deb of NAME-common and of a frontend (default kde) in <dir>
# with lintian, failing on an error or a warning (the build job runs it after the build; the try job's container must stay bare, so it is
# not there). An override of ours is in the package itself, with its reason (scripts/package/native.sh).
# sh scripts/package/lint.sh <dir> [frontend|common]
set -eu
dir=$(cd "$1" && pwd) part=${2:-kde}
cd "$(dirname "$0")/../.."
. packaging/package.env
. scripts/package/frontend.sh
# why: os-release is read in a shell of its own: its NAME would shadow package.env's
distro=$(env -i sh -c ". /etc/os-release && echo \"\$ID\$VERSION_ID\"")
arch=$(dpkg --print-architecture)
# why: a mirror mid-sync serves an index of the wrong size for a moment (apt: "Mirror sync in progress?"), so the update is retried
for try in 1 2 3; do apt-get update -qq && break; [ "$try" = 3 ] && exit 1; sleep 30; done
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends lintian >/dev/null
for name in "$NAME-common" ${PACKAGE:+"$PACKAGE"}; do
  deb=$(sh scripts/package/newest.sh "$dir/$name"_*_"${distro}_$arch".deb)
  lintian --fail-on error,warning --tag-display-limit 0 "$deb"
done
echo "lintian passes"
