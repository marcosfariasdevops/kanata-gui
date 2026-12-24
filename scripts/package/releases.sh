#!/bin/sh
# Adds the release's <releases> entry to a metainfo file, in place: the version is the git tag's (APP_VERSION, else
# scripts/release/version.sh) and the date is the commit's (SOURCE_DATE_EPOCH, else scripts/package/epoch.sh), so the entry is an
# input of the build like the version the program reports and two builds of a commit agree (docs/adr/0016-reproducible-offline-builds.md,
# docs/adr/0027-metainfo-release-entry.md). The metainfo in packaging/ holds no <releases>, so a release edits nothing by hand.
# A pre-release (1.2.3-alpha.1) is written as AppStream's 1.2.3~alpha.1, which sorts before 1.2.3, and typed "development".
# For scripts/package/translate.sh.
# sh scripts/package/releases.sh <metainfo file>
set -eu
[ $# -eq 1 ] || { echo "usage: sh scripts/package/releases.sh <metainfo file>" >&2; exit 2; }
file=$1
cd "$(dirname "$0")/.."/..
. packaging/package.env
version=${APP_VERSION:-$(sh scripts/release/version.sh)}
epoch=${SOURCE_DATE_EPOCH:-$(sh scripts/package/epoch.sh)}
date=$(date -u -d "@$epoch" +%Y-%m-%d)
case $version in
  *-*) type=development stream=$(printf '%s' "$version" | sed 's/-/~/') ;;
  *) type=stable stream=$version ;;
esac
grep -q '<releases>' "$file" && { echo "$file already has <releases>" >&2; exit 1; }
# why: the file's last line closes the component; the entry goes before it, indented as its siblings
entry="  <releases>\n    <release version=\"$stream\" date=\"$date\" type=\"$type\">\n      <url type=\"details\">$VCS_URL/releases/tag/v$version</url>\n    </release>\n  </releases>"
sed -i "s|^</component>\$|$entry\n</component>|" "$file"
grep -q '<releases>' "$file" || { echo "$file has no closing </component> line" >&2; exit 1; }
