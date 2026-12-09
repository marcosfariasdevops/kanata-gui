#!/bin/sh
# Takes the screenshots of the KDE frontend's main pages into docs/screenshots (or the directory given), as PNG files: the Getting
# started page, the Keyboard page, the key edit panel, the keep-or-revert prompt and the Presets page. The window runs offscreen
# on the session's fakes (crates/frontend-kde/examples/screenshots.rs, docs/testing.md#screenshots), so nothing of the machine's
# keyboard or kanata shows and no display is needed. The metainfo's <screenshots> point at these files on master
# (docs/adr/0028-screenshots-in-the-tree.md): run it again and commit the files when a page's look changes.
# Run it in the box: sh scripts/dev/box sh scripts/dev/screenshots.sh [outdir]
set -eu
cd "$(dirname "$0")/../.."
out=${1:-docs/screenshots}
mkdir -p "$out"
# why: a stale file of an older run must not stay when a page is dropped from the list
rm -f "$out"/*.png
cargo run -q -p kanata-gui-kde --example screenshots --locked -- "$out"
