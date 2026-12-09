#!/bin/sh
# Inside the build container, after the build: prints what the build used, like Debian's .buildinfo, so a rebuild later can start
# from the same compilers and libraries: the commit, SOURCE_DATE_EPOCH, the toolchain and every package installed in the container
# with its version. The release publishes it beside the packages (docs/adr/0016-reproducible-offline-builds.md). Everything is sorted: two builds from one image on one
# day print the same text.
# sh scripts/package/buildinfo.sh
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
format=$(sh scripts/package/family.sh)
echo "source: $NAME"
echo "commit: $(git -c safe.directory='*' rev-parse HEAD)"
echo "source-date-epoch: $(sh scripts/package/epoch.sh)"
echo "system: $(env -i sh -c ". /etc/os-release && echo \"\$PRETTY_NAME\"") $(uname -m)"
echo "rustc: $(rustc --version)"
echo "cargo: $(cargo --version)"
echo "installed-packages:"
case $format in
  deb) dpkg-query -W -f='${Package} ${Version} ${Architecture}\n' ;;
  rpm) rpm -qa --qf '%{NAME} %{VERSION}-%{RELEASE} %{ARCH}\n' ;;
  arch) pacman -Q ;;
esac | LC_ALL=C sort | sed 's/^/ /'
