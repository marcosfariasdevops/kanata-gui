#!/bin/sh
# Gives a CI job its own build directory on the runner's cache volume and points /ci-target at it: the cargo steps build with
# CARGO_TARGET_DIR=/ci-target. Every job sees the same path, so sccache's keys, which include CARGO_TARGET_DIR and the paths under
# it, match across pull requests; each directory is one job's of one pull request, so two pull requests never build in
# the same one, and the generated QML module (cxxqt/qml_modules) of one cannot reach another. Runs of the same pull request do
# share it: each cargo step holds <dir>.lock (flock -o, so the sccache server it starts does not keep it) and touches the tracked
# files first, so a cancelled run still compiling cannot leave dep-info newer than the next run's checkout. The directory's time is
# set on every use, and directories beside it unused for two days are removed (by hand: --prune), each under its
# lock taken without waiting and after a second look at its age, so a directory a job holds or has just taken is never removed.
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
if [ "$1" = --prune ]; then
  prune "$2"
  exit 0
fi
dir=$1
mkdir -p "$(dirname "$dir")"
(
  flock 9
  mkdir -p "$dir"
  touch "$dir"
) 9>"$dir.lock"
prune "$(dirname "$dir")"
ln -sfn "$dir" /ci-target
echo "/ci-target -> $dir"
