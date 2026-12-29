#!/bin/sh
# On the host: builds the native packages of a part, a frontend (default kde) with NAME-common or common alone, for one distro and
# architecture, into dist/, offline (docs/adr/0016-reproducible-offline-builds.md), in three steps:
#   1. the image: the target's pinned base with the build dependencies (containers/package-build.Containerfile), rebuilt only when
#      the files it is made from change;
#   2. the fetch, the one step with the network: scripts/package/vendor.sh vendors the crates of both lockfiles into the cache;
#   3. the build, with the network off: scripts/package/build.sh.
# A foreign architecture runs under qemu-user-static (binfmt_misc), so it is slow. The cargo registry, the vendored crates and the
# build stay in a volume per target and architecture, so a second run rebuilds only what changed. PACKAGE_VOLUME (default
# NAME-package) prefixes the volume's name: two checkouts that build at once (worktrees) each want their own. PACKAGE_DIST (default
# dist), PACKAGE_SRC (where the source sits in the container, default its path on the host) and PACKAGE_TARGET (cargo's target directory, default
# /cache/target) let scripts/package/repro.sh build twice apart. CARGO_BUILD_JOBS, when set, reaches cargo (a shared machine).
# sh scripts/package/run.sh fedora-45|debian-13|ubuntu-26.04|arch [x86_64|aarch64|riscv64] [frontend|common]
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
target=${1:?usage: sh scripts/package/run.sh <target> [arch] [frontend|common]}
arch=${2:-$(uname -m)} part=${3:-kde}
. scripts/package/frontend.sh
base=$(sh scripts/package/image.sh "$target" "$arch")
platform=$(sh scripts/package/image.sh --platform "$arch")
dist=${PACKAGE_DIST:-$PWD/dist}
# why: at its own path, so the relative gitdir of a worktree's submodule (third_party/kanata/.git) resolves in the container too
src=${PACKAGE_SRC:-$PWD}
volume=${PACKAGE_VOLUME:-$NAME-package}-$target-$arch
mkdir -p "$dist"
sh scripts/package/kanata.sh commit >/dev/null
image=localhost/$NAME-package-build:$target-$arch-$part
ctx=$(mktemp -d)
trap 'rm -rf "$ctx"' EXIT
mkdir -p "$ctx/packaging" "$ctx/scripts/package"
cp packaging/package.env "$ctx/packaging/"
cp scripts/package/family.sh scripts/package/deps.sh scripts/package/dnf.sh scripts/package/setup.sh "$ctx/scripts/package/"
podman build -q --platform "$platform" --build-arg BASE="$base" --build-arg PART="$part" -t "$image" \
  -f containers/package-build.Containerfile "$ctx" >/dev/null
# why: epoch.sh and kanata.sh read git, and a worktree's .git is a file pointing at the main repository's .git, which has to be there at
# the same path
common=$(git rev-parse --path-format=absolute --git-common-dir)
# why: the mounts go in the positional parameters, so a path with a space or a glob character stays one argument
set -- --rm --platform "$platform" -v "$PWD:$src:ro,z" -v "$volume:/cache" -e CARGO_HOME=/cache/cargo -w "$src"
[ "$common" = "$PWD/.git" ] || set -- "$@" -v "$common:$common:ro,z"
[ -z "${CARGO_BUILD_JOBS:-}" ] || set -- "$@" -e CARGO_BUILD_JOBS="$CARGO_BUILD_JOBS"
podman run "$@" "$image" sh scripts/package/vendor.sh /cache/vendor
podman run "$@" --network=none -v "$dist:/dist:z" -e PACKAGE_VENDOR=/cache/vendor -e APP_VERSION="$(sh scripts/release/version.sh)" \
  -e CARGO_TARGET_DIR="${PACKAGE_TARGET:-/cache/target}" "$image" sh scripts/package/build.sh /dist "$part"
