#!/bin/sh
# Uploads files to the GitHub release of a tag on the repository VCS_URL names (packaging/package.env), making the release
# first, as a draft, when there is none, and publishing it once every file is on: the tag's notes are its text, and a -alpha.N or -beta.N tag is a pre-release. The token is read from GITHUB_RELEASE_TOKEN, never taken as an argument.
# DELETE_ASSETS, when set, names assets (space-separated) to delete from the release first.
# GITHUB_RELEASE_TOKEN=<token> sh scripts/release/github.sh <tag> <file>...
set -eu
: "${GITHUB_RELEASE_TOKEN:?GITHUB_RELEASE_TOKEN is not set}"
tag=$1
shift
# why: the release is published at the end, and a published release takes no new asset: no file, no release
[ $# -gt 0 ] || { echo "no file to release for $tag" >&2; exit 1; }
. packaging/package.env
[ -n "${VCS_URL:-}" ] || { echo "VCS_URL is not set in packaging/package.env: there is no GitHub repository to release on" >&2; exit 1; }
repo=${VCS_URL#https://github.com/}
api=https://api.github.com/repos/$repo
uploads=https://uploads.github.com/repos/$repo
# why: GitHub makes a missing tag on the default branch's head when it makes a release, so the release checks that the tag is there
# and names the commit this checkout built (a tag moved or deleted since the push fails here instead of being remade elsewhere)
want=$(git rev-parse "$tag^{commit}")
# why: an annotated tag (tag.sh writes them) lists its tag object and, as <tag>^{}, the commit it points at
got=$(git ls-remote "$VCS_URL" "refs/tags/$tag" "refs/tags/$tag^{}" | awk '$2 ~ /\^\{\}$/ { p = $1 } $2 !~ /\^\{\}$/ { t = $1 } END { print (p != "" ? p : t) }')
[ "$got" = "$want" ] || { echo "$VCS_URL has no tag $tag at $want (got '$got'): was it moved or deleted?" >&2; exit 1; }
# why: an argument is readable in /proc/<pid>/cmdline and shows in a trace, so curl gets the headers from a private file
hdr=$(umask 077 && mktemp)
trap 'rm -f "$hdr"' EXIT
printf 'Authorization: Bearer %s\nAccept: application/vnd.github+json\nX-GitHub-Api-Version: 2022-11-28\n' "$GITHUB_RELEASE_TOKEN" > "$hdr"
# why: the repository's releases are immutable, so a published release takes no new asset: the release is made a draft, filled,
# then published. /releases/tags/<tag> does not see a draft, so the release is looked up in the list
# why: sh has no pipefail, so the list is read first: a failed call must not read as "no release" and make a second draft
release() {
  list=$(curl -sf -H "@$hdr" "$api/releases?per_page=100") || return 1
  printf %s "$list" | jq -c --arg t "$tag" 'map(select(.tag_name == $t)) | first // empty'
}
found=$(release || true)
if [ -z "$found" ]; then
  notes=$(git tag -l "$tag" --format='%(contents:body)')
  case $tag in *-*) pre=true ;; *) pre=false ;; esac
  # why: GitHub takes several drafts for one tag, so two runs at once would each make one; the workflow's concurrency group runs one
  # publish per tag at a time. A POST that fails is retried by the lookup below
  jq -n --arg t "$tag" --arg b "$notes" --argjson p "$pre" '{tag_name: $t, name: $t, body: $b, prerelease: $p, draft: true}' |
    curl -sf -X POST -H "@$hdr" -H 'Content-Type: application/json' -d @- "$api/releases" >/dev/null || true
  for _ in 1 2 3 4 5; do
    found=$(release || true)
    [ -n "$found" ] && break
    sleep 5
  done
  [ -n "$found" ] || { echo "no GitHub release for $tag and it could not be made" >&2; exit 1; }
fi
id=$(printf %s "$found" | jq -r .id)
[ "$(printf %s "$found" | jq -r .draft)" = true ] ||
  { echo "the GitHub release $tag is already published, and a published release takes no new asset: release a new tag" >&2; exit 1; }
# why: a rerun without a signing key must not leave the earlier run's SHA256SUMS.sig beside the new unsigned SHA256SUMS
for n in ${DELETE_ASSETS:-}; do
  old=$(curl -sf -H "@$hdr" "$api/releases/$id/assets?per_page=100" | jq -r --arg n "$n" '.[] | select(.name == $n) | .id')
  for a in $old; do curl -sf -X DELETE -H "@$hdr" "$api/releases/assets/$a" && echo "deleted $n from the GitHub release $tag"; done
done
# why: read once, before the first upload: a file's earlier asset is there from the start or not at all
assets=$(curl -sf -H "@$hdr" "$api/releases/$id/assets?per_page=100")
# upload <file>: puts the file on the release in place of its earlier asset
upload() {
  name=$(basename "$1")
  # why: GitHub stores an asset under its name with each character outside [A-Za-z0-9._+-] made a dot (a .deb's and .rpm's ~ too), so
  # the earlier asset is looked up under that name
  stored=$(printf %s "$name" | sed 's/[^A-Za-z0-9._+-]/./g')
  # why: a rerun replaces its earlier assets rather than failing on the name
  old=$(printf %s "$assets" | jq -r --arg n "$stored" '.[] | select(.name == $n) | .id')
  for a in $old; do curl -sf -X DELETE -H "@$hdr" "$api/releases/assets/$a" || return 1; done
  curl -sf -X POST -H "@$hdr" -H 'Content-Type: application/octet-stream' --data-binary "@$1" \
    "$uploads/releases/$id/assets?name=$(printf %s "$name" | jq -sRr @uri)" >/dev/null || { echo "could not upload $name" >&2; return 1; }
  echo "uploaded $name to the GitHub release $tag"
}
# why: an upload waits on GitHub for seconds, and a release has about 50 files, so they go eight at a time. Each one's result is read
# (a bare wait drops it): one that failed leaves the release a draft
pids='' running=0 failed=0
settle() {
  for pid in $pids; do wait "$pid" || failed=$((failed + 1)); done
  pids='' running=0
}
for f; do
  upload "$f" &
  pids="$pids $!" running=$((running + 1))
  [ "$running" -lt 8 ] || settle
done
settle
[ "$failed" = 0 ] || { echo "$failed file(s) are not on the GitHub release $tag, which stays a draft: run the publish job again" >&2; exit 1; }
# why: publishing is the last step, so a release is never seen with only some of its files
curl -sf -X PATCH -H "@$hdr" -H 'Content-Type: application/json' -d '{"draft": false}' "$api/releases/$id" >/dev/null
echo "published the GitHub release $tag"
