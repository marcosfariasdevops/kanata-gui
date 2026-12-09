#!/bin/sh
# Inside a container of the target distro (scripts/package/run.sh, or a release job): builds and stages a part, a frontend (default
# kde) with NAME-common or common alone, and writes its native packages and the build's record (.buildinfo) to <outdir>.
# The system packages come from the image when scripts/package/setup.sh made it (containers/package-build.Containerfile), else
# setup.sh installs them here; the crates come from PACKAGE_VENDOR when set (run.sh vendors them beforehand, so this runs with
# the network off), else scripts/package/vendor.sh fetches them first. Either way the build itself is offline
# (docs/adr/0016-reproducible-offline-builds.md). APP_VERSION is the version the packages carry (scripts/release/version.sh).
# sh scripts/package/build.sh <outdir> [frontend|common]
set -eu
out=$1 part=${2:-kde}
cd "$(dirname "$0")/../.."
. packaging/package.env
. scripts/package/frontend.sh
format=$(sh scripts/package/family.sh)
build=$(sh scripts/package/deps.sh build "$format" "$part")
# why: an image made from another list is stale, and installing here would hide it
preinstalled=/usr/local/share/$NAME/build-deps
if [ -f "$preinstalled" ]; then
  [ "$(cat "$preinstalled")" = "$build" ] || { echo "the image's build dependencies are not scripts/package/deps.sh's for $part: rebuild it (scripts/package/run.sh does)" >&2; exit 1; }
else
  sh scripts/package/setup.sh "$part"
fi
# why: build scripts probe the system (cxx-qt-build picks the linker it finds) and cargo keeps what they found in the target directory,
# so a target directory kept from a build with other build dependencies starts over
if [ -n "${CARGO_TARGET_DIR:-}" ] && [ "$(cat "$CARGO_TARGET_DIR/build-deps" 2>/dev/null)" != "$build" ]; then
  rm -rf "$CARGO_TARGET_DIR"
  mkdir -p "$CARGO_TARGET_DIR"
  echo "$build" > "$CARGO_TARGET_DIR/build-deps"
fi
if [ -z "${PACKAGE_VENDOR:-}" ]; then
  PACKAGE_VENDOR=$(mktemp -d)
  sh scripts/package/vendor.sh "$PACKAGE_VENDOR"
fi
export PACKAGE_VENDOR
# why: one date for everything the build stamps in; cargo, rcc, rpmbuild, dpkg-deb and makepkg read it
SOURCE_DATE_EPOCH=$(sh scripts/package/epoch.sh)
export SOURCE_DATE_EPOCH
stage=$(mktemp -d)
# why: mktemp makes it 0700, and the package would carry that as the mode of its root directory, / on the installed system
chmod 755 "$stage"
sh scripts/package/stage.sh "$stage" "$part"
sh scripts/package/native.sh "$stage" "$out"
# why: the packages' build record, named like them by version, distro and architecture (os-release in a shell of its own: its NAME
# would shadow package.env's)
distro=$(env -i sh -c ". /etc/os-release && echo \"\$ID\$VERSION_ID\"")
sh scripts/package/buildinfo.sh > "$out/${PACKAGE:-$NAME-common}-${APP_VERSION:-0.0.0}-$distro-$(uname -m).buildinfo"
