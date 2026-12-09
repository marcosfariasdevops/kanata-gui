#!/bin/sh
# The GNOME frontend's UI lint, the counterpart of qmlformat and qmllint (ADR 0031): every Blueprint file under crates/ is
# formatted as blueprint-compiler formats it, and compiles with no warning (a deprecated widget or property among them), which
# checks each class, property and signal against the installed GTK and libadwaita typelibs. Run it in the dev box: sh scripts/dev/box sh scripts/check/blueprint.sh
# (fix the formatting with: blueprint-compiler format --fix <file>). Passes with nothing to check when there is no .blp file.
set -eu
cd "$(dirname "$0")/../.."
blp=$(find crates -name '*.blp' -not -path '*/target/*' | LC_ALL=C sort)
[ -n "$blp" ] || exit 0
# shellcheck disable=SC2086 # why: $blp is a list of paths with no spaces (the tree's own files), split on purpose
blueprint-compiler format $blp
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
# why: batch-compile wants one input directory; each file is compiled from its own directory into a scratch one, so a file in
# any crate is checked and nothing is written into the tree
for dir in $(printf '%s\n' "$blp" | xargs -n 1 dirname | sort -u); do
  # shellcheck disable=SC2046 # why: the file list of one directory, as above
  log=$(blueprint-compiler batch-compile "$out/$dir" "$dir" $(printf '%s\n' "$blp" | grep "^$dir/[^/]*\.blp\$") 2>&1) || {
    printf '%s\n' "$log" >&2
    exit 1
  }
  # why: blueprint-compiler exits 0 on a warning, which ADR 0031 counts as a failure
  if printf '%s\n' "$log" | grep -qi 'warning'; then
    printf '%s\n' "$log" >&2
    echo "blueprint-compiler warned on the files under $dir" >&2
    exit 1
  fi
done
