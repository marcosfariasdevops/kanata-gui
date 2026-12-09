#!/bin/sh
# Builds .forgejo/ci.Containerfile, one image per stage, under the tags .forgejo/workflows/ci.yml names; the local runner takes
# them from this host's podman, no registry. ci.yml names each job's stage as localhost/<name>-ci-<stage>:<n>, built with
# --target, and the last stage (box) is the dev toolbox's, localhost/<name>-ci:<n> (scripts/dev/box). Every tag carries the one <n>:
# change the Containerfile, bump <n> in ci.yml, then run this (or scripts/dev/setup.sh, which also rebuilds the box).
#   sh scripts/ci/image.sh          build
#   sh scripts/ci/image.sh --tag    print the box's tag only
set -eu
cd "$(dirname "$0")/../.."
name=$(sed -n '/^\[workspace\.metadata\.repo\]/,/^\[/s/^name *= *"\(.*\)"$/\1/p' Cargo.toml)
tags=$(sed -n "s/^ *image: *\(localhost\/$name-ci-[a-z0-9-]*:[0-9][0-9]*\).*/\1/p" .forgejo/workflows/ci.yml | sort -u)
[ -n "$tags" ] || { echo "no localhost/$name-ci-<stage>:<n> image in .forgejo/workflows/ci.yml" >&2; exit 1; }
n=$(printf '%s\n' "$tags" | sed 's/.*://' | sort -u)
[ "$(printf '%s\n' "$n" | wc -l)" -eq 1 ] || { echo "the CI images of .forgejo/workflows/ci.yml carry different tags ($(printf '%s\n' "$n" | paste -sd' ' -)): bump them together" >&2; exit 1; }
tag=localhost/$name-ci:$n
if [ "${1:-}" = --tag ]; then
  echo "$tag"
  exit 0
fi
for t in $tags; do
  stage=${t#"localhost/$name-ci-"}
  podman build --target "${stage%:*}" -t "$t" -f .forgejo/ci.Containerfile .forgejo
done
podman build -t "$tag" -f .forgejo/ci.Containerfile .forgejo
