#!/bin/sh
# Prints the file of the highest version among the package files it is given (version order, so 0.10.0 comes after 0.9.0),
# for scripts/package/try.sh. Fails when there is none.
# sh scripts/package/newest.sh <file>...
set -eu
for f in "$@"; do [ -e "$f" ] || { echo "no package file: $f" >&2; exit 1; }; done
[ $# -gt 0 ] || { echo "no package file" >&2; exit 1; }
printf '%s\n' "$@" | sort -V | tail -n 1
