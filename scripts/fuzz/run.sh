#!/bin/sh
# Runs every cargo-fuzz target (fuzz/fuzz_targets) for a bounded time, from the versioned seed corpus in fuzz/corpus. cargo-fuzz needs a
# nightly toolchain, which the dev box's image does not carry: the script installs rustup, the nightly toolchain and cargo-fuzz under
# FUZZ_HOME (default /ci-cache/fuzz in CI, a directory in the user's cache elsewhere), once, and reuses them after that.
#   sh scripts/dev/box sh scripts/fuzz/run.sh [seconds per target, default 60] [target ...]
# A crash leaves its input in fuzz/artifacts/<target>/ (not versioned): copy it into a regression test in crates/core.
set -eu
cd "$(dirname "$0")/../.."
seconds=${1:-60}
[ $# -gt 0 ] && shift
if [ -z "${FUZZ_HOME:-}" ]; then
  if [ -d /ci-cache ]; then FUZZ_HOME=/ci-cache/fuzz; else FUZZ_HOME=${XDG_CACHE_HOME:-$HOME/.cache}/kanata-gui-fuzz; fi
fi
export RUSTUP_HOME="$FUZZ_HOME/rustup" CARGO_HOME="$FUZZ_HOME/cargo"
export PATH="$CARGO_HOME/bin:$PATH"
if ! command -v rustup >/dev/null 2>&1; then
  mkdir -p "$FUZZ_HOME"
  curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none --no-modify-path
fi
# why: a nightly is the toolchain cargo-fuzz needs (sanitizer flags); stable keeps building the workspace
rustup toolchain install nightly --profile minimal --no-self-update
command -v cargo-fuzz >/dev/null 2>&1 || cargo +nightly install cargo-fuzz --locked
if [ $# -gt 0 ]; then targets="$*"; else targets=$(cd fuzz/fuzz_targets && for f in *.rs; do echo "${f%.rs}"; done); fi
status=0
for target in $targets; do
  echo "== $target ($seconds s)"
  # why: -max_total_time bounds the run; the corpus directory is read and added to, so a run in the tree leaves new inputs
  # (untracked) next to the seeds: only the seeds are versioned
  cargo +nightly fuzz run "$target" -- -max_total_time="$seconds" -rss_limit_mb=2048 || status=1
done
exit $status
