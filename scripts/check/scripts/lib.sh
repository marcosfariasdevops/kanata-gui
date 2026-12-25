# shellcheck shell=sh
# Sourced by the tests beside it: the tree's root (the working directory), a scratch directory, the copy of the tree a test breaks
# ($ws), and the bookkeeping of what failed.
root=$(cd "$(dirname "$0")/../../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$root" || exit 1
# shellcheck disable=SC2034 # why: the tests that source this file use it
ws=$tmp/ws
fails=0
fail() { echo "FAIL: $1" >&2; fails=$((fails + 1)); }
# expect <description> <ok|fail> <expected text in the output, or empty> <command...>
expect() {
  desc=$1 want=$2 text=$3
  shift 3
  code=0
  out=$("$@" 2>&1) || code=$?
  if [ "$want" = ok ] && [ "$code" != 0 ]; then fail "$desc: exit $code, wanted 0: $out"; return; fi
  if [ "$want" = fail ] && [ "$code" = 0 ]; then fail "$desc: exit 0, wanted a failure: $out"; return; fi
  case $out in *"$text"*) ;; *) fail "$desc: wanted \"$text\" in: $out" ;; esac
}
# the copy with <text> appended to <file>
append() { printf '%s\n' "$2" >> "$ws/$1"; }
# finish: the end of a test, which fails when a check in it did
finish() { [ "$fails" = 0 ] || { echo "$fails script checks failed" >&2; exit 1; }; }
