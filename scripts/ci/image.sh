#!/bin/sh
# Builds .forgejo/ci.Containerfile under the tag .forgejo/workflows/ci.yml names. The one image is the CI job's (the
# local runner takes it from this host's podman, no registry) and the dev toolbox's (scripts/dev/box).
# Change the Containerfile, bump the tag in ci.yml, then run this (or scripts/dev/setup.sh, which also rebuilds the box).
#   sh scripts/ci/image.sh          build
#   sh scripts/ci/image.sh --tag    print the tag only
set -eu
cd "$(dirname "$0")/../.."
tag=$(sed -n 's/^ *image: *\(localhost\/[^ ]*\).*/\1/p' .forgejo/workflows/ci.yml | head -n 1)
[ -n "$tag" ] || { echo "no localhost/ image in .forgejo/workflows/ci.yml" >&2; exit 1; }
if [ "${1:-}" = --tag ]; then
  echo "$tag"
  exit 0
fi
podman build -t "$tag" -f .forgejo/ci.Containerfile .forgejo
