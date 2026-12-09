#!/bin/sh
# Says whether a forge builds the release of a v* tag: RELEASE_ON in packaging/package.env names the one, github or forgejo
# (docs/adr/0017-release-builds-on-github.md). Prints true when it is <forge>, false when it is the other one, and fails (2) on any
# other value or forge; a package.env without it (a tag from before the switch) means forgejo. Both release workflows run it on a pushed tag and skip their builds when it prints false; a dispatched dry
# run builds on either forge whatever it says.
# sh scripts/release/release-on.sh <github|forgejo>
set -eu
cd "$(dirname "$0")/../.."
forge=${1:-}
case $forge in github | forgejo) ;; *) echo "usage: sh scripts/release/release-on.sh <github|forgejo>" >&2; exit 2 ;; esac
. packaging/package.env
# why: a tag from before the switch has no RELEASE_ON, and those released on Forgejo
RELEASE_ON=${RELEASE_ON:-forgejo}
case $RELEASE_ON in
  github | forgejo) ;;
  *) echo "RELEASE_ON in packaging/package.env is '$RELEASE_ON', not github or forgejo" >&2; exit 2 ;;
esac
if [ "$RELEASE_ON" = "$forge" ]; then echo true; else echo false; fi
