#!/bin/sh
# Says whether a forge runs the gate: CI_ON in packaging/package.env names the one, github or forgejo
# (docs/adr/0018-ci-on-github.md). Prints true when it is <forge>, false when it is the other one, and fails (2) on any other value
# or forge; a package.env without it (a commit from before the switch) means forgejo. .github/workflows/ci.yml runs it and skips its
# jobs when it prints false; .forgejo/workflows/ci.yml runs it and, when it prints false, waits for GitHub's result instead
# (scripts/ci/status.sh).
# sh scripts/ci/ci-on.sh <github|forgejo>
set -eu
cd "$(dirname "$0")/../.."
forge=${1:-}
case $forge in github | forgejo) ;; *) echo "usage: sh scripts/ci/ci-on.sh <github|forgejo>" >&2; exit 2 ;; esac
. packaging/package.env
# why: a commit from before the switch has no CI_ON, and its gate ran on Forgejo
CI_ON=${CI_ON:-forgejo}
case $CI_ON in
  github | forgejo) ;;
  *) echo "CI_ON in packaging/package.env is '$CI_ON', not github or forgejo" >&2; exit 2 ;;
esac
if [ "$CI_ON" = "$forge" ]; then echo true; else echo false; fi
