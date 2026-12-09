#!/bin/sh
# Tests scripts/ci/foreign-matrix.sh (scripts/check/scripts.sh runs it): the entries of the matrix and the exit codes.
set -eu
cd "$(dirname "$0")/../.."
m=scripts/ci/foreign-matrix.sh
fail() { echo "foreign-matrix.test: $*" >&2; exit 1; }
code() { sh "$m" "$1" >/dev/null 2>&1 && echo 0 || echo $?; }
count() { printf '%s' "$1" | grep -o '"target"' | wc -l; }
out=$(sh "$m" 'debian-13-riscv64,arch-aarch64 debian-13-riscv64')
[ "$(count "$out")" -eq 2 ] || fail "a target given twice must count once"
printf '%s' "$out" | grep -q '"target":"arch","arch":"aarch64","frontend":"kde","runner":"ubuntu-24.04-arm"' || fail "aarch64 must run on the arm runner"
printf '%s' "$out" | grep -q '"target":"debian-13","arch":"riscv64","frontend":"kde","runner":"ubuntu-24.04"' || fail "riscv64 must run on the x86_64 runner"
printf '%s' "$out" | grep -q '^{"include":\[.*\]}$' || fail "the output must be a matrix"
[ "$(code fedora-45-riscv64)" -eq 1 ] || fail "fedora-45 has no riscv64 image: exit 1"
[ "$(code ' ')" -eq 1 ] || fail "an empty list must exit 1"
[ "$(code nope-riscv64)" -eq 2 ] || fail "an unknown target must exit 2"
[ "$(code debian-13-x86_64)" -eq 2 ] || fail "an unknown architecture must exit 2"
echo "foreign-matrix.test: ok"
