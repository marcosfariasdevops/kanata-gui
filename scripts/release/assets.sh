#!/bin/sh
# Prints the package files of the release, one per line, from the per-target directories of the build jobs (<target>-<arch>-<frontend>
# for the packages, sbom for the SBOMs): each target holds exactly the files of the version being released (the name carries it, as the
# package format writes it), and a target with no file, or with a file of another version (a stale one in the cache volume), fails.
# Every frontend's job also builds the shared kanata-gui-common (docs/adr/0009-frontend-identity.md), which holds the bundled kanata and so is built per
# architecture like the frontend: a file name printed for one frontend is not printed again for another, so each is published once.
# sh scripts/release/assets.sh <root> <version> <target>...
set -eu
root=$1 version=$2
shift 2
# why: .deb and .rpm write a - of the version as ~, and Arch drops it
tilde=$(printf '%s' "$version" | sed 's/-/~/')
plain=$(printf '%s' "$version" | sed 's/-//')
seen=" "
for t; do
  dir=$root/$t/dist
  found=0
  for f in "$dir"/*; do
    [ -f "$f" ] || continue
    name=$(basename "$f")
    case $name in
      *"-$version"[-.]* | *"_$version"[-_.]* | *"-$tilde"[-.]* | *"_$tilde"[-_.]* | *"-$plain"[-.]* | *"_$plain"[-_.]*) ;;
      *) echo "$f is not a file of version $version" >&2; exit 1 ;;
    esac
    found=$((found + 1))
    case $seen in *" $name "*) continue ;; esac
    seen="$seen$name "
    echo "$f"
  done
  [ "$found" -gt 0 ] || { echo "no package for $t in $dir" >&2; exit 1; }
done
