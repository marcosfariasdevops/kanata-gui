#!/bin/sh
# Inside a container of the target distro, with the network: installs what scripts/package/deps.sh lists for building a part (a
# frontend, default kde, or common) and, on Debian and Ubuntu, RUST_TOOLCHAIN through rustup, then records the list in
# /usr/local/share/NAME/build-deps so scripts/package/build.sh can tell an image made from another list. It is the fetch step's
# system half (docs/adr/0016-reproducible-offline-builds.md): containers/package-build.Containerfile runs it once per image, and
# build.sh runs it itself in a bare image (a release job).
# sh scripts/package/setup.sh [frontend|common]
set -eu
part=${1:-kde}
cd "$(dirname "$0")/../.."
. packaging/package.env
format=$(sh scripts/package/family.sh)
build=$(sh scripts/package/deps.sh build "$format" "$part")
# why: $build is a list of packages, one argument each, so it is split on purpose
# shellcheck disable=SC2086
case $format in
  # why: one command per line: set -e does not stop on a failure before the last command of an AND list
  deb)
    # why: a mirror mid-sync serves an index of the wrong size for a moment (apt: "Mirror sync in progress?"), so the update is retried
    for try in 1 2 3; do apt-get update -qq && break; [ "$try" = 3 ] && exit 1; sleep 30; done
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends $build >/dev/null ;;
  # why: rpm-build pulls selinux-policy-targeted, whose %posttrans loads the policy and fails (`Permission denied`, which fails the
  # whole transaction) in an unprivileged container. Its closure installs first without scriptlets; the rest installs normally
  rpm)
    dnf install -y -q --setopt=install_weak_deps=False --setopt=tsflags=noscripts rpm-build
    dnf install -y -q --setopt=install_weak_deps=False $build
    dnf clean all >/dev/null ;;
  # why: a mirror that stalls for 10 s otherwise aborts the whole transaction
  arch) pacman -Syu --noconfirm --needed --disable-download-timeout $build ;;
esac
if [ "$format" = deb ]; then
  rustup toolchain install "$RUST_TOOLCHAIN" --profile minimal
  rustup default "$RUST_TOOLCHAIN"
fi
mkdir -p "/usr/local/share/$NAME"
echo "$build" > "/usr/local/share/$NAME/build-deps"
