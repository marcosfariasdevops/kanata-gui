#!/bin/sh
# On the runner host, before dispatching release-foreign.yml: pulls the image of each job for its architecture and tags it with the
# name the workflow's matrix uses (scripts/release/foreign-matrix.sh). The runner starts a job container from the image it holds
# under a name and ignores --platform in container.options (forgejo-runner v13), and the upstream names (debian:trixie) are the
# amd64 images the x86_64 jobs use: pulling by the digest of the architecture's manifest leaves those tags alone.
# sh scripts/release/foreign-images.sh <aarch64|riscv64|both> [<target>...|all]
set -eu
cd "$(dirname "$0")/../.."
matrix=$(sh scripts/release/foreign-matrix.sh "$@")
# why: the matrix has an entry per frontend; each image is pulled once
printf '%s' "$matrix" | jq -r '.include[] | [.image, .source, .platform] | @tsv' | sort -u | while IFS=$(printf '\t') read -r image source platform; do
  arch=${platform#linux/}
  # why: a pinned source is <repo>:<tag>@sha256:<digest>; the per-architecture manifest is pulled by its own digest from <repo>
  repo=${source%%@*}
  repo=${repo%:*}
  digest=$(podman manifest inspect "$source" | jq -r --arg a "$arch" '[.manifests[] | select(.platform.architecture == $a)][0].digest // empty')
  [ -n "$digest" ] || { echo "$source has no $platform manifest" >&2; exit 1; }
  podman pull -q --platform "$platform" "$repo@$digest" >/dev/null
  podman tag "$repo@$digest" "$image"
  echo "$image <- $source ($platform)"
done
