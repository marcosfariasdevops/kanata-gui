#!/bin/sh
# Prints the package format of the distro it runs on: deb, rpm or arch (from /etc/os-release).
set -eu
. /etc/os-release
for id in ${ID:-} ${ID_LIKE:-}; do
  case $id in
    debian | ubuntu) echo deb; exit 0 ;;
    fedora | rhel | centos) echo rpm; exit 0 ;;
    arch | archarm) echo arch; exit 0 ;;
  esac
done
echo "no package format for this distro (ID=${ID:-} ID_LIKE=${ID_LIKE:-})" >&2
exit 1
