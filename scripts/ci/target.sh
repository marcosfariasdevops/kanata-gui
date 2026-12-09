#!/bin/sh
# Gives a CI job its own build directory on the runner's cache volume and points /ci-target at it: the cargo steps build with
# CARGO_TARGET_DIR=/ci-target. Every job sees the same path, so sccache's keys, which include CARGO_TARGET_DIR and the paths under
# it, match across pull requests; each directory is one job's of one pull request, so two pull requests never build in
# the same one, and the generated QML module (cxxqt/qml_modules) of one cannot reach another. Runs of the same pull request do
# share it: each cargo step holds <dir>.lock (flock -o, so the sccache server it starts does not keep it) and touches the tracked
# files first, so a cancelled run still compiling cannot leave dep-info newer than the next run's checkout. The directory's time is
# set on every use, and directories beside it unused for two days are removed (by hand: --prune), each under its
# lock taken without waiting and after a second look at its age, so a directory a job holds or has just taken is never removed.
# A new directory starts as a copy (a reflink on the volume's btrfs, so instant and sharing its blocks) of the most recently used
# one of the same job built in the same image, taken under that one's lock shared and without waiting: the first run of a pull
# request then rebuilds only what its change touches instead of every dependency (CXX-Qt's C++ alone is minutes, even from
# sccache). <dir>/.image records the image (its packages' list, hashed): a directory from another image (another compiler, other
# Qt headers, which cargo does not track for the C++) is neither copied nor reused, but emptied.
#   sh scripts/ci/target.sh <dir>             create <dir>, link /ci-target to it, prune its siblings
#   sh scripts/ci/target.sh --prune <parent>  prune <parent>'s directories alone
set -eu
old() { [ -n "$(find "$1" -maxdepth 0 -mmin +2880)" ]; }
prune() {
  [ -d "$1" ] || return 0
  for d in "$1"/*/; do
    d=${d%/}
    if [ ! -d "$d" ] || ! old "$d"; then continue; fi
    # why: flock -n gives up when a job holds the lock; the age is read again once it is held, since a job may have touched the
    # directory (under the same lock) since the first look
    (
      flock -n 9 || exit 0
      if old "$d"; then rm -rf "$d" && echo "pruned $d"; fi
    ) 9>"$d.lock"
  done
}
# why: the packages fix the compilers and the headers and libraries a build reads; rustc's version alone is in cargo's fingerprints
image() { rpm -qa | sort | sha256sum | cut -c1-16; }
# seed <dir> <image>: copies into the empty <dir> the newest sibling of the same job (pr-<n>-<job>) whose .image is <image>
seed() {
  job=${1##*-}
  find "$(dirname "$1")" -mindepth 1 -maxdepth 1 -type d -name "*-$job" -printf '%T@ %p\n' | sort -rn | cut -d' ' -f2- |
    while IFS= read -r src; do
      [ "$src" != "$1" ] && [ -d "$src/debug" ] && [ "$(cat "$src/.image" 2>/dev/null)" = "$2" ] || continue
      # why: shared, so two new directories can copy one source at once, and without waiting: a source a job is building in is
      # skipped for the next one rather than waited for
      if (flock -s -n 9 && cp -a --reflink=auto "$src/." "$1/") 9>"$src.lock"; then
        # why: the KDE frontend's generated QML module, which its build script writes again (its sources are touched before the
        # build), and the docs, which cargo doc writes again: nothing of the other pull request's own is kept
        rm -rf "$1/cxxqt" "$1/doc"
        echo "seeded $1 from $src"
        return 0
      fi
      find "$1" -mindepth 1 -delete
    done
}
if [ "$1" = --prune ]; then
  prune "$2"
  exit 0
fi
dir=$1
mkdir -p "$(dirname "$dir")"
img=$(image)
(
  flock 9
  if [ -d "$dir" ] && [ "$(cat "$dir/.image" 2>/dev/null)" != "$img" ]; then
    rm -rf "$dir"
    echo "emptied $dir: built in another image"
  fi
  if [ ! -d "$dir" ]; then
    mkdir -p "$dir"
    seed "$dir" "$img"
  fi
  echo "$img" > "$dir/.image"
  touch "$dir"
) 9>"$dir.lock"
prune "$(dirname "$dir")"
ln -sfn "$dir" /ci-target
echo "/ci-target -> $dir"
