#!/bin/sh
# Uploads files to the GitHub release of a tag on the public mirror (VCS_URL in packaging/package.env), making the release
# first when there is none: the tag's notes are its text, and a -alpha.N or -beta.N tag is a pre-release, as upload.sh does
# on Forgejo. The token is read from GITHUB_RELEASE_TOKEN, never taken as an argument.
# DELETE_ASSETS, when set, names assets (space-separated) to delete from the release first.
# GITHUB_RELEASE_TOKEN=<token> sh scripts/release/github.sh <tag> <file>...
set -eu
: "${GITHUB_RELEASE_TOKEN:?GITHUB_RELEASE_TOKEN is not set}"
tag=$1
shift
. packaging/package.env
# why: the GitHub mirror is optional; without VCS_URL there is no release to make there, and the workflows skip this script
[ -n "${VCS_URL:-}" ] || { echo "VCS_URL is not set in packaging/package.env: there is no GitHub mirror to release on" >&2; exit 1; }
repo=${VCS_URL#https://github.com/}
api=https://api.github.com/repos/$repo
uploads=https://uploads.github.com/repos/$repo
# why: GitHub makes a missing tag on the default branch's head when it makes a release, so the release waits until the push
# mirror has carried the tag there and it names the same commit (Forgejo pushes on each push, but asynchronously)
want=$(git rev-parse "$tag^{commit}")
for attempt in $(seq 1 40); do
  # why: an annotated tag (tag.sh writes them) lists its tag object and, as <tag>^{}, the commit it points at
  got=$(git ls-remote "$VCS_URL" "refs/tags/$tag" "refs/tags/$tag^{}" | awk '$2 ~ /\^\{\}$/ { p = $1 } $2 !~ /\^\{\}$/ { t = $1 } END { print (p != "" ? p : t) }')
  [ "$got" = "$want" ] && break
  [ "$attempt" = 40 ] && { echo "$VCS_URL has no tag $tag at $want (got '$got'): is the push mirror syncing?" >&2; exit 1; }
  sleep 15
done
# why: an argument is readable in /proc/<pid>/cmdline and shows in a trace, so curl gets the headers from a private file
hdr=$(umask 077 && mktemp)
trap 'rm -f "$hdr"' EXIT
printf 'Authorization: Bearer %s\nAccept: application/vnd.github+json\nX-GitHub-Api-Version: 2022-11-28\n' "$GITHUB_RELEASE_TOKEN" > "$hdr"
release_id() { curl -sf -H "@$hdr" "$api/releases/tags/$tag" | jq -r .id; }
id=$(release_id || true)
if [ -z "$id" ]; then
  notes=$(git tag -l "$tag" --format='%(contents:body)')
  case $tag in *-*) pre=true ;; *) pre=false ;; esac
  # why: the upload job and the foreign-architecture dispatch may both make it at once; the POST of the second fails and the lookup finds the first's
  jq -n --arg t "$tag" --arg b "$notes" --argjson p "$pre" '{tag_name: $t, name: $t, body: $b, prerelease: $p}' |
    curl -sf -X POST -H "@$hdr" -H 'Content-Type: application/json' -d @- "$api/releases" >/dev/null || true
  for attempt in 1 2 3 4 5; do
    id=$(release_id || true)
    [ -n "$id" ] && break
    sleep 5
  done
  [ -n "$id" ] || { echo "no GitHub release for $tag and it could not be made" >&2; exit 1; }
fi
# why: a rerun without a signing key must not leave the earlier run's SHA256SUMS.sig beside the new unsigned SHA256SUMS
for n in ${DELETE_ASSETS:-}; do
  old=$(curl -sf -H "@$hdr" "$api/releases/$id/assets?per_page=100" | jq -r --arg n "$n" '.[] | select(.name == $n) | .id')
  for a in $old; do curl -sf -X DELETE -H "@$hdr" "$api/releases/assets/$a" && echo "deleted $n from the GitHub release $tag"; done
done
for f; do
  name=$(basename "$f")
  # why: GitHub stores an asset under its name with each character outside [A-Za-z0-9._+-] made a dot (a .deb's and .rpm's ~ too), so
  # the earlier asset is looked up under that name
  stored=$(printf %s "$name" | sed 's/[^A-Za-z0-9._+-]/./g')
  # why: a rerun, or the foreign architectures' dispatch, replaces its earlier assets rather than failing on the name
  old=$(curl -sf -H "@$hdr" "$api/releases/$id/assets?per_page=100" | jq -r --arg n "$stored" '.[] | select(.name == $n) | .id')
  for a in $old; do curl -sf -X DELETE -H "@$hdr" "$api/releases/assets/$a"; done
  curl -sf -X POST -H "@$hdr" -H 'Content-Type: application/octet-stream' --data-binary "@$f" \
    "$uploads/releases/$id/assets?name=$(printf %s "$name" | jq -sRr @uri)" >/dev/null
  echo "uploaded $name to the GitHub release $tag"
done
