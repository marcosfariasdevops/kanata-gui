#!/bin/sh
# Builds a frontend's Flatpak (default kde; its manifest is packaging/flatpak/<app id>.yml, on that frontend's runtime) into build/repo, offline:
# flatpak-builder fetches the sources first (the crates of scripts/package/cargo-sources.sh among them) and runs the build with no network
# (docs/adr/0016-reproducible-offline-builds.md). It bundles the same kanata as the packages, built from the submodule with its default
# features, and no polkit helper: the Flatpak shows the host commands of the uinput setup (docs/adr/0006-flatpak-sandbox.md).
#   sh scripts/package/flatpak.sh [frontend]             build, install user-level and run it
#   sh scripts/package/flatpak.sh --no-run [frontend]    build and install
#   sh scripts/package/flatpak.sh --bundle [frontend]    build and write dist/<app id>-<version>-<arch>.flatpak (no install)
# On the host it uses the Flathub app org.flatpak.Builder; a CI runner sets FLATPAK_BUILDER=flatpak-builder (with the options it needs, such as
# --disable-rofiles-fuse), since that app reaches flatpak through a portal a runner lacks. FLATPAK_STATE moves the builder's cache (default
# ~/.cache/<name>/flatpak-builder). APP_VERSION, when set, is the version the Flatpak carries (scripts/release/version.sh), as in
# scripts/package/run.sh. The rust-stable extension of the SDK is the toolchain: its version, not RUST_TOOLCHAIN's, builds the Flatpak.
set -eu
mode=
case ${1:-} in --no-run | --bundle) mode=$1; shift ;; esac
part=${1:-kde}
cd "$(dirname "$0")/../.."
. packaging/package.env
. scripts/package/frontend.sh
[ -n "$FRONTEND" ] || { echo "a Flatpak is a frontend's: $part is not one" >&2; exit 2; }
state=${FLATPAK_STATE:-${XDG_CACHE_HOME:-$HOME/.cache}/$NAME/flatpak-builder}
version=${APP_VERSION:-$(sh scripts/release/version.sh)}
# why: the build is the pinned kanata, and the source offer names its commit (scripts/package/kanata.sh fails on another checkout)
sh scripts/package/kanata.sh commit >/dev/null
rm -rf build/flatpak-input && mkdir -p build/flatpak-input "$state"
echo "$version" > build/flatpak-input/version
# why: the build sandbox does not see the host's environment, so the job count of a shared machine goes in as a file
echo "${CARGO_BUILD_JOBS:-4}" > build/flatpak-input/jobs
sh scripts/package/epoch.sh > build/flatpak-input/epoch
sh scripts/package/kanata.sh offer "/app/libexec/$NAME" > build/flatpak-input/kanata-SOURCE
install=--install
[ "$mode" = --bundle ] && install=
# why: the builder and its options are words, split on purpose
# shellcheck disable=SC2086
${FLATPAK_BUILDER:-flatpak run --user org.flatpak.Builder} --user --install-deps-from=flathub --force-clean $install \
  --repo=build/repo --state-dir="$state" build/flatpak-app "packaging/flatpak/$APP_ID.yml"
case $mode in
  --bundle)
    mkdir -p dist
    out=dist/$APP_ID-$version-$(uname -m)
    flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo build/repo "$out.flatpak" "$APP_ID"
    # why: the build's record, published beside the bundle (as the packages' .buildinfo): the commit, the epoch, the tools and the commits of the
    # runtime, the SDK and the rust-stable extension the build used, which Flathub moves under one ref, and the compiler it ran. A rebuild
    # whose programs differ starts from this file's difference (scripts/package/flatpak-compare.sh)
    {
      echo "commit $(git rev-parse HEAD)"
      echo "source-date-epoch $(cat build/flatpak-input/epoch)"
      echo "flatpak $(flatpak --version)"
      # why: the builder and its options are words, split on purpose
      # shellcheck disable=SC2086
      echo "builder $(${FLATPAK_BUILDER:-flatpak run --user org.flatpak.Builder} --version)"
      flatpak list --user --runtime --columns=ref,origin,active | grep -E '^(org\.(kde|gnome)\.(Platform|Sdk)|org\.freedesktop\.(Platform|Sdk)(\.Extension\.rust-stable)?)/' | sort | sed 's/^/runtime /'
      sed 's/^/toolchain /' "build/flatpak-app/files/share/doc/$APP_ID/build-info"
    } > "$out.buildinfo" ;;
  --no-run) ;;
  *) flatpak run --user "$APP_ID" ;;
esac
