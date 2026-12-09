#!/bin/sh
# Downloads the assets of a Forgejo release into a directory, except SHA256SUMS, its signature and the public key (checksums.sh makes those
# again over what is there). The token is read from RELEASE_TOKEN, never taken as an argument.
# RELEASE_TOKEN=<token> sh scripts/release/fetch.sh <api-url> <tag> <dir>
set -eu
: "${RELEASE_TOKEN:?RELEASE_TOKEN is not set}"
api=$1 tag=$2 dir=$3
# why: an argument is readable in /proc/<pid>/cmdline and shows in a trace, so curl gets the header from a private file
hdr=$(umask 077 && mktemp)
trap 'rm -f "$hdr"' EXIT
printf 'Authorization: token %s\n' "$RELEASE_TOKEN" > "$hdr"
mkdir -p "$dir"
assets=$(curl -sf -H "@$hdr" "$api/releases/tags/$tag" | jq -r '.assets[] | [.name, .browser_download_url] | @tsv')
[ -n "$assets" ] || { echo "release $tag has no assets" >&2; exit 1; }
printf '%s\n' "$assets" | while IFS=$(printf '\t') read -r name url; do
  # why: the name becomes a path under $dir
  case $name in */* | SHA256SUMS | SHA256SUMS.sig | minisign.pub) continue ;; esac
  curl -sfL -H "@$hdr" -o "$dir/$name" "$url"
  echo "fetched $name"
done
