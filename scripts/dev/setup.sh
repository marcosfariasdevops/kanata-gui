#!/bin/sh
# Sets this machine up for the repo, idempotently: checks that gh (GitHub's CLI, from the distro) is installed and logged in, sets
# the git hooks, then builds the dev image containers/ci.Containerfile describes (scripts/ci/image.sh, when it is missing) and a
# toolbox from it, named <name>-<hash> after its tag, so each version of the Containerfile has its own box. The repo's tools live in
# the box (scripts/dev/box), not on the host.
#   sh scripts/dev/setup.sh
set -eu
cd "$(dirname "$0")/../.."
name=$(sed -n '/^\[workspace\.metadata\.repo\]/,/^\[/s/^name *= *"\(.*\)"$/\1/p' Cargo.toml)
[ -n "$name" ] || { echo "no name under [workspace.metadata.repo] in Cargo.toml" >&2; exit 1; }

# gh: issues, pull requests, CI results and merges (AGENTS.md). Its login lives on the host, so it is not in the box
if ! command -v gh >/dev/null 2>&1; then
  echo "gh: not installed; install it from your distro (dnf install gh) and run gh auth login" >&2
elif gh auth status >/dev/null 2>&1; then
  echo "gh: logged in"
else
  echo "gh: not logged in; run gh auth login" >&2
fi

# hooks
git config core.hooksPath scripts/hooks
echo "hooks: scripts/hooks"

# the dev and CI image, and the toolbox
tag=$(sh scripts/ci/image.sh --tag)
box=$name-${tag##*:}
sh scripts/ci/image.sh
# why: compare image ids, not tags, so a box made before the image was rebuilt is made again
id=$(podman image inspect "$tag" --format '{{.Id}}')
current=$(podman container inspect "$box" --format '{{.Image}}' 2>/dev/null || true)
if [ "$current" = "$id" ]; then
  echo "toolbox $box is on $tag"
else
  [ -z "$current" ] || toolbox rm -f "$box" >/dev/null
  toolbox create -y -c "$box" -i "$tag" >/dev/null
  echo "toolbox $box created from $tag"
fi
