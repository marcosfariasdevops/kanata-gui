#!/bin/sh
# Installs Ubuntu packages on a GitHub runner with every apt-get call bounded in time: a mirror that stalls fails the try instead of
# holding the job (one release spent 15 to 17 minutes silent in apt-get update, #241). Each try runs update and install under a
# timeout, with apt's own retries and connection timeout; three tries, then the step fails. The bounds are a few times what a try
# takes on a healthy mirror (seconds): one that trickled for 577 s stayed under a 600 s bound and cost a release 10 min (#247).
# An apt-get option may come before the packages: the Flatpak jobs pass --no-install-recommends, without which flatpak brings a desktop's worth
# of packages (a speech model of 27 MB among them), and a slow mirror failed the release of v0.1.0-alpha.6 on them.
# sh scripts/ci/apt.sh [<option>...] <package>...
set -eu
[ "$#" -gt 0 ] || { echo "usage: sh scripts/ci/apt.sh <package>..." >&2; exit 2; }
try=1
while :; do
  # why: Acquire::Retries retries a failed download, Acquire::http(s)::Timeout ends a connection that sends nothing; timeout(1) ends
  # the rest (a mirror that trickles). sudo keeps DEBIAN_FRONTEND as an assignment on its command line. -q, not -qq, on both: each
  # fetch is a line in the log, so a stall shows where it is
  if timeout 90 sudo apt-get -o Acquire::Retries=3 -o Acquire::http::Timeout=30 -o Acquire::https::Timeout=30 update -q &&
    timeout 180 sudo DEBIAN_FRONTEND=noninteractive apt-get -o Acquire::Retries=3 -o Acquire::http::Timeout=30 \
      -o Acquire::https::Timeout=30 install -y -q "$@"; then
    exit 0
  fi
  [ "$try" -lt 3 ] || { echo "apt-get failed or stalled three times" >&2; exit 1; }
  echo "apt-get failed or stalled (try $try of 3); trying again" >&2
  try=$((try + 1))
  sleep 10
  # why: an install the timeout stopped can leave dpkg half-configured, which would fail every later try with "dpkg was interrupted"
  sudo dpkg --configure -a || true
done
