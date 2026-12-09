#!/bin/sh
# On the host: runs scripts/package/try.sh in a fresh podman container of the distro and architecture, where the build dependencies were
# never installed, so the packages run.sh wrote to dist/ (a frontend's, default kde, with NAME-common, or common alone) install and
# run with only what they declare. It needs the network: the installer fetches the declared dependencies.
# sh scripts/package/smoke.sh <target> [arch] [frontend|common]
set -eu
cd "$(dirname "$0")/../.."
target=${1:?usage: sh scripts/package/smoke.sh <target> [arch] [frontend|common]}
arch=${2:-$(uname -m)} part=${3:-kde}
. packaging/package.env
. scripts/package/frontend.sh
image=$(sh scripts/package/image.sh "$target" "$arch")
# why: try.sh reads the kanata pin from git, and a worktree's .git is a file pointing at the main repository's .git
common=$(git rev-parse --path-format=absolute --git-common-dir)
set -- --rm --platform "$(sh scripts/package/image.sh --platform "$arch")" -v "$PWD:/src:ro,z" -w /src
[ "$common" = "$PWD/.git" ] || set -- "$@" -v "$common:$common:ro,z"
podman run "$@" "$image" sh scripts/package/try.sh dist "$part"
