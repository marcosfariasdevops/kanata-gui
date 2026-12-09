#!/bin/sh
# The tests of the shared crates (every crate but the toolkit frontends, the scope of rust.sh shared), run once under cargo-llvm-cov,
# and the line coverage of crates/core they reach (the logic; the session, the frontends and the helpers are left out of the count),
# then their doctests, which cargo-llvm-cov does not run (it would need a nightly toolchain). Fails when a test fails or the coverage
# is below the floor. CI's check job runs the tests here alone (rust.sh with NO_TESTS=1), so they are built and run once. The report
# goes to stdout. Run it in the dev box: sh scripts/dev/box sh scripts/check/coverage.sh
set -eu
cd "$(dirname "$0")/../.."
# why: the floor is the line coverage measured when it was added (92.8%) minus about three points, so a change that leaves new logic
# untested fails but noise does not; raise it when coverage grows, never lower it to make a change pass
FLOOR=90
name_of() { sed -n 's/^name *= *"\(.*\)"$/\1/p' "$1/Cargo.toml" | head -n 1; }
set --
others='' libs=''
for dir in crates/*/; do
  dir=${dir%/}
  case $dir in crates/frontend-headless) ;; crates/frontend-*) continue ;; esac
  set -- "$@" -p "$(name_of "$dir")"
  [ ! -f "$dir/src/lib.rs" ] || libs="$libs -p $(name_of "$dir")"
  [ "$dir" = crates/core ] || others="$others|${dir#crates/}"
done
# why: cargo-llvm-cov finds the LLVM tools through LLVM_COV and LLVM_PROFDATA (the image points them at the distro's llvm). The
# report counts crates/core's files alone: the other crates' are left out by name
cargo llvm-cov "$@" --locked --summary-only --fail-under-lines "$FLOOR" --ignore-filename-regex "crates/(${others#|})/"
# why: cargo test --doc fails on a package without a library, so only the libraries are named; one argument per word, split on purpose
# shellcheck disable=SC2086
cargo test $libs --doc --locked
