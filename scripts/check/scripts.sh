#!/bin/sh
# Tests of the checks in scripts/check that CI runs without a build: boundary.sh, i18n.sh (the QML, the Blueprint and the Rust), install.sh, flatpak.sh and scripts/ci/image.sh --check pass on the tree, and fail, with the right
# message, on a copy of the tree with one breach injected, one kind at a time; and scripts/release/tag.test.sh, scripts/release/from-github.test.sh and scripts/ci/foreign-matrix.test.sh.
# The tests are the files of scripts/check/scripts/, each on copies of its own, so they run at the same time; one alone: sh scripts/check/scripts/i18n.sh. Run it in the dev box:
# sh scripts/dev/box sh scripts/check/scripts.sh
set -eu
cd "$(dirname "$0")/../.."
logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT
pids=''
for part in boundary i18n packaging; do
  sh "scripts/check/scripts/$part.sh" > "$logs/$part" 2>&1 &
  pids="$pids $part:$!"
done
fails=0
for p in $pids; do
  # why: a bare wait drops the exit code
  wait "${p#*:}" || { fails=$((fails + 1)); echo "scripts/check/scripts/${p%%:*}.sh failed:" >&2; }
  cat "$logs/${p%%:*}" >&2
done
[ "$fails" = 0 ] || exit 1
echo "script checks passed"
