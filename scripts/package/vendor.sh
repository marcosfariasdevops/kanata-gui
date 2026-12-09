#!/bin/sh
# The fetch step of a package build, the only one with the network (docs/adr/0016-reproducible-offline-builds.md): vendors the
# crates of both lockfiles, the workspace's Cargo.lock and the bundled kanata's (KANATA_DIR of packaging/package.env), into <dir>
# with cargo vendor. scripts/package/stage.sh then builds each tree against its own lock with --offline from that directory.
# The directory is the build's input and is never committed. Run where cargo is, from any directory.
# sh scripts/package/vendor.sh <dir>
set -eu
dir=${1:?usage: sh scripts/package/vendor.sh <dir>}
cd "$(dirname "$0")/../.."
. packaging/package.env
[ -f "$KANATA_DIR/Cargo.lock" ] || { echo "$KANATA_DIR is empty: git submodule update --init $KANATA_DIR" >&2; exit 1; }
# why: cargo vendor prints the source replacement for .cargo/config.toml; stage.sh passes its own
cargo vendor --quiet --locked --versioned-dirs --manifest-path Cargo.toml --sync "$KANATA_DIR/Cargo.toml" "$dir" >/dev/null
