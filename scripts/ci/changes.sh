#!/bin/sh
# Whether a pull request's change, or a pushed branch's against the base it merges into, concerns a CI job's build. Exits 0 when
# the job should build, 1 when it has nothing to build (and says so). Any other event, or a push without a base, builds.
#   shared      the shared crates' build and tests (the check job): build unless every changed file is documentation
#   <frontend>  the frontend's own checks (its job): build unless every changed file is documentation or in another frontend's crate
#               (crates/frontend-headless is one too); a change to the shared crates builds it, since the frontend is built on them
# Documentation is docs/ and every Markdown file; no build reads them (scripts/check/docs.sh and i18n.sh,
# which do, run on every change).
#   sh scripts/ci/changes.sh shared|<frontend> pull_request|push|<event> [<base ref>]
set -eu
[ $# -ge 2 ] || { echo "usage: sh scripts/ci/changes.sh shared|<frontend> <event> [<base ref>]" >&2; exit 2; }
part=$1 event=$2 base=${3:-}
case $event in
  pull_request) ;;
  # why: GitHub's CI runs on the push of a branch (.github/workflows/ci.yml), which has no pull request to name the base
  push) [ -n "$base" ] || exit 0 ;;
  *) exit 0 ;;
esac
changed=$(git diff --name-only "origin/$base...HEAD")
built=$(printf '%s\n' "$changed" | grep -Ev '^docs/|\.md$' || true)
case $part in
  shared)
    [ -z "$built" ] || exit 0
    echo "only documentation changed: nothing to build" ;;
  *)
    [ -f "crates/frontend-$part/Cargo.toml" ] || { echo "no crate crates/frontend-$part" >&2; exit 2; }
    if printf '%s\n' "$built" | grep -v '^crates/frontend-' | grep -q . ||
      printf '%s\n' "$built" | grep -q "^crates/frontend-$part/"; then
      exit 0
    fi
    echo "only documentation or other frontends changed: nothing to check for $part" ;;
esac
exit 1
