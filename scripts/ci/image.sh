#!/bin/sh
# Builds .forgejo/ci.Containerfile, one image per stage, under the tags the workflows (.forgejo/workflows/*.yml) name; the local
# runner takes them from this host's podman, no registry. A workflow names a job's stage as localhost/<name>-ci-<stage>:<tag>, built
# with --target, and the last stage (box) is the dev toolbox's, localhost/<name>-ci:<tag> (scripts/dev/box). The tag is the first 12
# hex digits of the Containerfile's sha256: the same file gives the same tag on every branch, a changed one a new tag, so branches
# that build their images on the one host never overwrite each other's. An image whose tag is already there is not built again.
#   sh scripts/ci/image.sh          build the images that are missing
#   sh scripts/ci/image.sh --tag    print the box's tag only
#   sh scripts/ci/image.sh --check  fail while a workflow names a tag other than the Containerfile's (scripts/check/lint.sh runs it)
#   sh scripts/ci/image.sh --pin    rewrite the workflows' tags to the Containerfile's, after a change to it or a merge
set -eu
cd "$(dirname "$0")/../.."
name=$(sed -n '/^\[workspace\.metadata\.repo\]/,/^\[/s/^name *= *"\(.*\)"$/\1/p' Cargo.toml)
file=.forgejo/ci.Containerfile
hash=$(sha256sum "$file" | cut -c1-12)
box=localhost/$name-ci:$hash
# why: the hash covers the Containerfile alone, so a file it copied from the build context could change the image under the same tag
if grep -Eiq '^(COPY|ADD)[[:space:]]' "$file" && grep -Ei '^(COPY|ADD)[[:space:]]' "$file" | grep -Eivq -- '--from='; then
  echo "$file copies from the build context, which its tag (the file's hash) does not cover: hash those files in scripts/ci/image.sh too" >&2
  exit 1
fi
case ${1:-} in
  --tag)
    echo "$box"
    exit 0
    ;;
  --pin)
    sed -i -E "s#^( *image: *localhost/$name-ci-[a-z0-9-]+:)[0-9a-z]+#\\1$hash#" .forgejo/workflows/*.yml
    ;;
esac
images=$(sed -n -E "s#^ *image: *(localhost/$name-ci-[a-z0-9-]+:[0-9a-z]+).*#\\1#p" .forgejo/workflows/*.yml | sort -u)
[ -n "$images" ] || { echo "no localhost/$name-ci-<stage>:<tag> image in .forgejo/workflows" >&2; exit 1; }
stale=$(printf '%s\n' "$images" | grep -v ":$hash\$" || true)
if [ -n "$stale" ]; then
  echo "the workflows name CI images whose tag is not $hash, the hash of $file: $(printf '%s\n' "$stale" | paste -sd' ' -). Run sh scripts/ci/image.sh --pin" >&2
  exit 1
fi
case ${1:-} in --check | --pin) exit 0 ;; esac
for t in $images $box; do
  if podman image exists "$t"; then
    echo "$t is there"
    continue
  fi
  stage=${t#"localhost/$name-ci-"}
  if [ "$t" = "$box" ]; then
    podman build -t "$t" -f "$file" .forgejo
  else
    podman build --target "${stage%:*}" -t "$t" -f "$file" .forgejo
  fi
done
