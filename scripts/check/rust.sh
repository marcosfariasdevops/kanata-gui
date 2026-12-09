#!/bin/sh
# The Rust and QML gate, as CI runs it: formatting, clippy with warnings as errors, the tests, then qmllint on every
# QML file. Run it in the dev box: sh scripts/dev/box sh scripts/check/rust.sh
# With a scope it checks only those crates, as each CI job runs it in its own image:
#   sh scripts/check/rust.sh           the whole workspace (the dev box)
#   sh scripts/check/rust.sh shared    every crate but the ones with a toolkit (crates/frontend-* except frontend-headless),
#                                      in the base image, which has no Qt
#   sh scripts/check/rust.sh kde       crates/frontend-kde and the QML, in the kde image
set -eu
cd "$(dirname "$0")/../.."
scope=${1:-}
dirs=
case $scope in
  '') dirs=crates ;;
  shared)
    for dir in crates/*/; do
      dir=${dir%/}
      case $dir in crates/frontend-headless) ;; crates/frontend-*) continue ;; esac
      dirs="$dirs $dir"
    done ;;
  kde) dirs=crates/frontend-kde ;;
  *) echo "usage: rust.sh [shared|kde]" >&2; exit 2 ;;
esac
if [ -z "$scope" ]; then
  set -- --workspace
else
  # why: -p names only these crates, so the toolkit crates of the others are not built (the base image has no Qt)
  set --
  for dir in $dirs; do set -- "$@" -p "$(sed -n 's/^name *= *"\(.*\)"$/\1/p' "$dir/Cargo.toml" | head -n 1)"; done
fi
cargo fmt "$@" --check
cargo clippy "$@" --all-targets --locked -- -D warnings
cargo test "$@" --locked
# why: only the scope's QML files; the shared crates have none, and the base image no Qt tools
# shellcheck disable=SC2086 # why: $dirs is a list of crate directories, split on purpose
qml=$(find $dirs -name '*.qml' -not -path '*/target/*' | sort)
[ -n "$qml" ] || exit 0
# why: qmllint only reads Kirigami's types from the installed module, so it gets the system QML import path
printf '%s\n' "$qml" | tr '\n' '\0' | xargs -0 -r /usr/lib64/qt6/bin/qmllint -I /usr/lib64/qt6/qml \
  -I "${CARGO_TARGET_DIR:-target}/cxxqt/qml_modules"
