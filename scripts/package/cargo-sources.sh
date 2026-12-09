#!/bin/sh
# Writes packaging/flatpak/cargo-sources.json from the two lockfiles the Flatpak builds against, the workspace's Cargo.lock and the
# bundled kanata's (KANATA_DIR of packaging/package.env): every crate as a source of its own (flatpak-builder fetches them before the
# build, which then runs with no network, and cargo builds with --offline), the crates both locks share once
# (docs/adr/0016-reproducible-offline-builds.md). The generator is flatpak-cargo-generator, pinned in containers/ci.Containerfile; run
# this in the dev box. A crate of a lock that has none of a registry's checksums would need the network here; the two locks have only
# crates.io packages.
#   sh scripts/package/cargo-sources.sh           regenerate
#   sh scripts/package/cargo-sources.sh --check   fail while the file is not what the lockfiles yield
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
out=packaging/flatpak/cargo-sources.json
[ -f "$KANATA_DIR/Cargo.lock" ] || { echo "$KANATA_DIR is empty: git submodule update --init $KANATA_DIR" >&2; exit 1; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
flatpak-cargo-generator Cargo.lock -o "$tmp/app.json"
flatpak-cargo-generator "$KANATA_DIR/Cargo.lock" -o "$tmp/kanata.json"
# why: an entry both lists (the same crate at the same version, and the cargo config) is the same JSON object, kept once, in the order of
# its first list
python3 - "$tmp/app.json" "$tmp/kanata.json" "$tmp/merged.json" <<'PY'
import json, sys

seen, merged = set(), []
for path in sys.argv[1:3]:
    with open(path) as f:
        for entry in json.load(f):
            key = json.dumps(entry, sort_keys=True)
            if key not in seen:
                seen.add(key)
                merged.append(entry)
with open(sys.argv[3], "w") as f:
    json.dump(merged, f, indent=4)
    f.write("\n")
PY
if [ "${1:-}" = --check ]; then
  cmp -s "$tmp/merged.json" "$out" || { echo "$out is stale: run sh scripts/package/cargo-sources.sh" >&2; exit 1; }
else
  mkdir -p "$(dirname "$out")"
  cp "$tmp/merged.json" "$out"
fi
