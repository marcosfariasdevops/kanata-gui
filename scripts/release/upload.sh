#!/bin/sh
# Uploads files to the Forgejo release of a tag, making the release first when there is none: the tag's notes (the
# annotated tag message scripts/release/tag.sh writes) are its text, and a -alpha.N or -beta.N tag is a pre-release.
# The token is read from RELEASE_TOKEN, never taken as an argument.
# DELETE_ASSETS, when set, names assets (space-separated) to delete from the release first.
# RELEASE_TOKEN=<token> sh scripts/release/upload.sh <api-url> <tag> <file>...
set -eu
: "${RELEASE_TOKEN:?RELEASE_TOKEN is not set}"
api=$1 tag=$2
shift 2
# why: an argument is readable in /proc/<pid>/cmdline and shows in a trace, so curl gets the header from a private file
hdr=$(umask 077 && mktemp)
trap 'rm -f "$hdr"' EXIT
printf 'Authorization: token %s\n' "$RELEASE_TOKEN" > "$hdr"
release_id() { curl -sf -H "@$hdr" "$api/releases/tags/$tag" | jq -r .id; }
id=$(release_id || true)
if [ -z "$id" ]; then
  notes=$(git tag -l "$tag" --format='%(contents:body)')
  case $tag in *-*) pre=true ;; *) pre=false ;; esac
  # why: a rerun or a second upload job may have made the release first, the POST fails and the lookup finds it
  jq -n --arg t "$tag" --arg b "$notes" --argjson p "$pre" '{tag_name: $t, name: $t, body: $b, prerelease: $p}' |
    curl -sf -X POST -H "@$hdr" -H 'Content-Type: application/json' -d @- "$api/releases" >/dev/null || true
  for _ in 1 2 3 4 5; do
    id=$(release_id || true)
    [ -n "$id" ] && break
    sleep 5
  done
  [ -n "$id" ] || { echo "no release for $tag and it could not be made" >&2; exit 1; }
fi
# why: a rerun without a signing key must not leave the earlier run's SHA256SUMS.sig beside the new unsigned SHA256SUMS
for n in ${DELETE_ASSETS:-}; do
  old=$(curl -sf -H "@$hdr" "$api/releases/$id/assets" | jq -r --arg n "$n" '.[] | select(.name == $n) | .id')
  for a in $old; do curl -sf -X DELETE -H "@$hdr" "$api/releases/$id/assets/$a" && echo "deleted $n from release $tag"; done
done
for f; do
  # why: a second run for the same tag (a rerun, or another architecture's dispatch after a failed try) must replace its earlier assets, not abort on them
  old=$(curl -sf -H "@$hdr" "$api/releases/$id/assets" | jq -r --arg n "$(basename "$f")" '.[] | select(.name == $n) | .id')
  for a in $old; do curl -sf -X DELETE -H "@$hdr" "$api/releases/$id/assets/$a"; done
  curl -sf -X POST -H "@$hdr" -F "attachment=@$f" "$api/releases/$id/assets?name=$(basename "$f")" >/dev/null
  echo "uploaded $(basename "$f") to release $tag"
done
