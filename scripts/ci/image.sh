#!/bin/sh
# Builds the dev toolbox's image from containers/ci.Containerfile (its last stage, box) as localhost/<name>-ci:<tag>, unless it is
# there. The tag is the first 12 hex digits of the Containerfile's sha256, as CI's image job tags the base, kde and gnome stages it pushes to
# ghcr.io (.github/workflows/ci.yml): the same file gives the same tag on every branch, a changed one a new tag, so a changed
# Containerfile makes new images and the next scripts/dev/box recreates the box.
#   sh scripts/ci/image.sh          build the box's image when it is missing
#   sh scripts/ci/image.sh --tag    print the box's image name only
#   sh scripts/ci/image.sh --check  fail when the Containerfile copies from the build context (scripts/check/lint.sh runs it)
set -eu
cd "$(dirname "$0")/../.."
name=$(sed -n '/^\[workspace\.metadata\.repo\]/,/^\[/s/^name *= *"\(.*\)"$/\1/p' Cargo.toml)
file=containers/ci.Containerfile
hash=$(sha256sum "$file" | cut -c1-12)
box=localhost/$name-ci:$hash
# why: the hash covers the Containerfile alone, so a file it copied from the build context could change the image under the same tag
if grep -Eiq '^(COPY|ADD)[[:space:]]' "$file" && grep -Ei '^(COPY|ADD)[[:space:]]' "$file" | grep -Eivq -- '--from='; then
  echo "$file copies from the build context, which its tag (the file's hash) does not cover: hash those files in scripts/ci/image.sh and .github/workflows/ci.yml too" >&2
  exit 1
fi
case ${1:-} in
  --tag) echo "$box"; exit 0 ;;
  --check) exit 0 ;;
  '') ;;
  *) echo "usage: sh scripts/ci/image.sh [--tag|--check]" >&2; exit 2 ;;
esac
if podman image exists "$box"; then
  echo "$box is there"
else
  podman build -t "$box" -f "$file" containers
fi
