#!/bin/sh
# Prints the app version: the tag CI builds, else the newest v* tag, else 0.0.0. Fails unless it is a release version
# (1.2.3, or 1.2.3-alpha.1 and 1.2.3-beta.1): it goes into package files, one of which (PKGBUILD) is sourced as shell, and a
# git tag name may hold anything.
# why: the newest tag, not `git describe`, because release tags sit on master and dev never has them in its history
set -eu
cd "$(dirname "$0")/../.."
tag=${CI_COMMIT_TAG:-}
if [ -z "$tag" ]; then
  tags=$(git -c versionsort.suffix=- tag -l 'v[0-9]*' --sort=-v:refname)
  tag=$(printf '%s\n' "$tags" | head -n 1)
fi
tag=${tag:-v0.0.0}
version=${tag#v}
# why: grep matches line by line, so a second line must not rescue a first one that fails (or the reverse)
case $version in *'
'*) echo "not a release version: $tag" >&2; exit 1 ;; esac
printf '%s\n' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-(alpha|beta)\.[0-9]+)?$' || {
  echo "not a release version: $tag (expected v1.2.3, v1.2.3-alpha.1 or v1.2.3-beta.1)" >&2
  exit 1
}
echo "$version"
