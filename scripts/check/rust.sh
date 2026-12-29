#!/bin/sh
# The Rust, QML and Blueprint gate, as CI runs it: the Blueprint lint, formatting, clippy with warnings as errors, the tests,
# rustdoc with warnings as errors, then qmlformat and qmllint on every QML file. Run it in the dev box: sh scripts/dev/box sh scripts/check/rust.sh
# With a scope it checks only those crates, as each CI job runs it in its own image:
#   sh scripts/check/rust.sh           the whole workspace (the dev box)
#   sh scripts/check/rust.sh shared    every crate but the ones with a toolkit (crates/frontend-* except frontend-headless),
#                                      in the base image, which has no Qt
#   sh scripts/check/rust.sh kde       crates/frontend-kde and the QML, in the kde image
#   sh scripts/check/rust.sh gnome     crates/frontend-gnome and its Blueprint files (scripts/check/blueprint.sh), in the gnome
#                                      image; its smoke test opens its windows under xvfb-run itself (ADR 0031)
# The Blueprint files are checked first in the gnome scope and the whole workspace's, since the crate's build compiles them.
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
  gnome) dirs=crates/frontend-gnome ;;
  *) echo "usage: rust.sh [shared|kde|gnome]" >&2; exit 2 ;;
esac
if [ -z "$scope" ]; then
  set -- --workspace
else
  # why: -p names only these crates, so the toolkit crates of the others are not built (the base image has no Qt)
  set --
  for dir in $dirs; do set -- "$@" -p "$(sed -n 's/^name *= *"\(.*\)"$/\1/p' "$dir/Cargo.toml" | head -n 1)"; done
fi
# why: a Blueprint file that does not compile fails the crate's build script with less to go on than blueprint-compiler's own output
case $scope in '' | gnome) sh scripts/check/blueprint.sh ;; esac
# why: cargo fmt takes -p but not --workspace; --all is its whole workspace
if [ -z "$scope" ]; then cargo fmt --all --check; else cargo fmt "$@" --check; fi
# why: cargo-clippy run directly, not as the cargo subcommand: through `cargo clippy` the build scripts and proc macros get another rustc
# hash in their fingerprints, so those clippy built (CXX-Qt's C++ among them) are built again for cargo test (#151); run directly, both
# share them
cargo-clippy clippy "$@" --all-targets --locked -- -D warnings
# why: NO_TESTS=1 leaves the tests out, for CI's check job, which runs them once under coverage (scripts/check/coverage.sh)
# why: --profile dev: the test profile has the same settings but another name, and the name is part of cargo's metadata hash, so the
# build scripts clippy built (CXX-Qt's C++ among them) would be built again for the tests (#151). A [profile.test] section in a
# Cargo.toml would be ignored here: put such settings in [profile.dev]
[ -n "${NO_TESTS:-}" ] || cargo test "$@" --profile dev --locked
# why: broken and private intra-doc links are rustdoc warnings, which pass unless they are errors
RUSTDOCFLAGS="-D warnings" cargo doc "$@" --no-deps --locked
# why: only the scope's QML files; the shared crates have none, and the base image no Qt tools
# shellcheck disable=SC2086 # why: $dirs is a list of crate directories, split on purpose
qml=$(find $dirs -name '*.qml' -not -path '*/target/*' | sort)
[ -n "$qml" ] || exit 0
qt=/usr/lib64/qt6/bin
# why: qmlformat prints the formatted file; a file that differs from its own output is unformatted, and the gate names it
# instead of rewriting it (fix with: qmlformat -i <file>)
unformatted=$(printf '%s\n' "$qml" | while read -r f; do
  "$qt/qmlformat" "$f" | cmp -s - "$f" || echo "$f"
done)
if [ -n "$unformatted" ]; then
  echo "qmlformat: these files differ from its output (run qmlformat -i on them):" >&2
  echo "$unformatted" >&2
  exit 1
fi
# why: CXX-Qt runs qmltyperegistrar without Qt's own metatypes, and from Qt 6.12 on that writes each Qt type it does not find (QString,
# QStringList, QSizeF) into the module as opaque, which hides its members from qmllint. It reads a copy without those lines
types=$(mktemp -d)
trap 'rm -rf "$types"' EXIT
cp -R "${CARGO_TARGET_DIR:-target}/cxxqt/qml_modules/." "$types"
find "$types" -name '*.qmltypes' -exec sed -i '/isTypeOpaque: true/d' {} +
# why: qmllint only reads Kirigami's types from the installed module, so it gets the system QML import path, and the app's own
# module (written by build.rs under the real target dir, which CI moves with CARGO_TARGET_DIR; the copy above).
# qmllint 6.11 exits 0 on warnings, so --max-warnings 0 is what makes one fail the gate; unused imports and multiline
# strings are only info by default, so they are raised to warnings
printf '%s\n' "$qml" | tr '\n' '\0' |
  xargs -0 -r "$qt/qmllint" --max-warnings 0 --unused-imports warning --multiline-strings warning \
    -I /usr/lib64/qt6/qml -I "$types"
