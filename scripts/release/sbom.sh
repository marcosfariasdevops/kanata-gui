#!/bin/sh
# Writes the CycloneDX SBOMs of the programs a release ships into a directory, named after their package and the version: one for
# each packaged frontend (kanata-gui-kde-<version>.cdx.json, from crates/frontend-<frontend>) and one for the bundled kanata
# (kanata-gui-common-kanata-<version>.cdx.json, from third_party/kanata, the program kanata-gui-common carries). cargo cyclonedx
# (which the image of release.yml's sbom job must hold) lists the crates of each Cargo.lock the program builds from. Run from the repository root.
# sh scripts/release/sbom.sh <version> <out-dir>
set -eu
version=$1 out=$2
cd "$(dirname "$0")/../.."
# shellcheck disable=SC2034 # why: scripts/package/frontend.sh reads it
part=kde
. packaging/package.env
. scripts/package/frontend.sh
mkdir -p "$out"
# why: cargo cyclonedx writes one bom.json beside each crate's Cargo.toml; they are moved out so the tree stays clean
cleanup() { rm -f crates/*/bom.json "$KANATA_DIR"/bom.json; }
trap cleanup EXIT
cleanup
cargo cyclonedx --format json --override-filename bom
for frontend in $FRONTENDS; do
  [ -s "crates/frontend-$frontend/bom.json" ] || { echo "cargo cyclonedx wrote no crates/frontend-$frontend/bom.json" >&2; exit 1; }
  mv "crates/frontend-$frontend/bom.json" "$out/$NAME-$frontend-$version.cdx.json"
  echo "$out/$NAME-$frontend-$version.cdx.json"
done
# why: kanata is its own workspace with its own Cargo.lock, so the app's run above does not list it
cargo cyclonedx --manifest-path "$KANATA_DIR/Cargo.toml" --format json --override-filename bom
[ -s "$KANATA_DIR/bom.json" ] || { echo "cargo cyclonedx wrote no $KANATA_DIR/bom.json" >&2; exit 1; }
mv "$KANATA_DIR/bom.json" "$out/$NAME-common-kanata-$version.cdx.json"
echo "$out/$NAME-common-kanata-$version.cdx.json"
