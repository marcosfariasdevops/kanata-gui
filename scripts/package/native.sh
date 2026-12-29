#!/bin/sh
# Wraps each package root of a staging directory (scripts/package/stage.sh: one directory per package, named by it) in the
# native package of the distro it runs on, into <outdir>: .deb (dpkg-deb), .rpm (rpmbuild) or .pkg.tar.zst (makepkg).
# Library dependencies come from the binaries (dpkg-shlibdeps, rpm's own scan, pacman -Qqo); the rest from
# scripts/package/deps.sh. A frontend's package depends on NAME-common at exactly its own version (docs/adr/0009-frontend-identity.md).
# Both hold a binary, so both are built for the architecture. APP_VERSION is the version, mapped to each format's rules for
# pre-releases (0.2.0-alpha.1: 0.2.0~alpha.1 for deb and rpm, 0.2.0alpha.1 for arch).
# sh scripts/package/native.sh <stagedir> <outdir>
set -eu
stage=$(cd "$1" && pwd)
mkdir -p "$2"
out=$(cd "$2" && pwd)
cd "$(dirname "$0")/../.."
. packaging/package.env
version=${APP_VERSION:-0.0.0}
# why: the time every file and header of a package gets (scripts/package/epoch.sh); dpkg-deb, rpmbuild (below) and makepkg clamp to it
SOURCE_DATE_EPOCH=$(sh scripts/package/epoch.sh)
export SOURCE_DATE_EPOCH
format=$(sh scripts/package/family.sh)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
comma() { printf '%s\n' "$1" | sed '/^$/d' | paste -sd, - | sed 's/,/, /g'; }
case $format in
  deb | rpm) pkgver=$(printf '%s' "$version" | sed 's/-/~/') ;;
  arch) pkgver=$(printf '%s' "$version" | sed 's/-//') ;;
esac

# why: a udev rule file is read when udevd sees it, but /dev/uinput keeps the owner and mode it had until udev handles an event for it, which
# is the next boot (docs/adr/0014-privileged-setup.md, #131). After the files are in place the package loads the module (it may not be
# loaded yet) and replays an event for its device, so the group can open it with no reboot. Only where udevd runs: a container has
# none, and a failure never fails the install. `trigger` is the one command all three formats run
trigger='[ -d /run/udev ] && { modprobe -q uinput; udevadm trigger --subsystem-match=misc --sysname-match=uinput; } || :'
# udev_rules <root>: whether the package root holds a udev rule
udev_rules() { (cd "$1" && find usr/lib/udev/rules.d -name '*.rules' 2>/dev/null | grep -q .); }

# package <name> <root>: one package of the staging directory
package() {
  name=$1 root=$2 part=${1#"$NAME"-}
  license=$LICENSE
  case $part in
    common) summary=$COMMON_SUMMARY license=$COMMON_LICENSE description=$COMMON_DESCRIPTION ;;
    *) . scripts/package/frontend.sh; summary=$SUMMARY description="$SUMMARY. Kanata GUI manages keyboard remapping configs and the kanata service." ;;
  esac
  # why: the staged files carry the time the build ran; the archive of each format keeps them
  find "$root" -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +
  runtime=$(sh scripts/package/deps.sh runtime "$format" "$part")
  recommends=$(sh scripts/package/deps.sh recommends "$format" "$part")
  # why: the frontends share one NAME-common, installed once, at the very version the frontend was built with (ADR 0009)
  if [ "$part" != common ]; then
    case $format in
      deb) own="$NAME-common (= $pkgver)" ;;
      rpm) own="$NAME-common = $pkgver" ;;
      arch) own="$NAME-common=$pkgver" ;;
    esac
    runtime=$(printf '%s\n%s\n' "$own" "$runtime")
  fi
  # why: the ELF programs' libraries are dependencies too
  elves=$(cd "$root" && find usr/bin usr/libexec -type f -perm -u+x 2>/dev/null | sort)
  case $format in
    deb) deb "$root" ;;
    rpm) rpm_ "$root" ;;
    arch) arch_ "$root" ;;
  esac
}

deb() {
  arch=$(dpkg --print-architecture)
  rm -rf "$work/root" "$work/src"
  mkdir -p "$work/root/DEBIAN" "$work/src/debian"
  cp -a "$1/." "$work/root/"
  # why: cp -a copies the staging directory's mode onto the package root (./, the installed /); dpkg-deb packs it as it finds it
  chmod 755 "$work/root"
  libs=
  if [ -n "$elves" ]; then
    # why: dpkg-shlibdeps reads debian/control from the directory it runs in, so it gets a minimal one
    printf 'Source: %s\n\nPackage: %s\nArchitecture: any\n' "$name" "$name" > "$work/src/debian/control"
    # why: one path per line, split on purpose
    # shellcheck disable=SC2046
    libs=$(cd "$work/src" && dpkg-shlibdeps -O $(printf '%s\n' "$elves" | sed "s|^|$work/root/|") | sed -n 's/^shlibs:Depends=//p' | tr ',' '\n' | sed 's/^ *//')
  fi
  {
    echo "Package: $name"
    echo "Version: $pkgver"
    echo "Architecture: $arch"
    echo "Maintainer: $MAINTAINER"
    echo "Installed-Size: $(du -sk "$1" | cut -f1)"
    depends=$(comma "$(printf '%s\n%s\n' "$libs" "$runtime")")
    [ -z "$depends" ] || echo "Depends: $depends"
    [ -z "$recommends" ] || echo "Recommends: $(comma "$recommends")"
    echo "Section: utils"
    echo "Priority: optional"
    echo "Description: $summary"
    printf '%s\n' "$description" | fold -s -w 76 | sed 's/ *$//; s/^/ /'
  } > "$work/root/DEBIAN/control"
  doc=$work/root/usr/share/doc/$name
  mkdir -p "$doc"
  # why: lintian wants a changelog and a machine-readable copyright in every package, a native one's changelog being the build's single
  # entry; dated by SOURCE_DATE_EPOCH so the package stays reproducible, and gzip -n keeps the name and time out of the archive
  {
    printf '%s (%s) unstable; urgency=medium\n\n  * Release %s.\n\n' "$name" "$pkgver" "$version"
    printf ' -- %s  %s\n' "$MAINTAINER" "$(LC_ALL=C date -u -d "@$SOURCE_DATE_EPOCH" '+%a, %d %b %Y %H:%M:%S +0000')"
  } | gzip -9n > "$doc/changelog.gz"
  {
    printf 'Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/\nUpstream-Name: %s\n\n' "$NAME"
    printf 'Files: *\nCopyright: %s Marcos Farias\nLicense: GPL-3+\n' "$(LC_ALL=C date -u -d "@$SOURCE_DATE_EPOCH" +%Y)"
    if [ "$part" = common ]; then
      printf '\nFiles: usr/libexec/%s/kanata\nCopyright: the kanata authors, %s\nLicense: LGPL-3\n' "$NAME" "$KANATA_URL"
    else
      # why: the frontend's binary links kanata's parser statically (docs/adr/0030-convert-text-presets-with-kanata-parser.md), so it is
      # the parser's LGPL-3 as well as our GPL-3+
      printf '\nFiles: usr/bin/%s\nCopyright: %s Marcos Farias, and the kanata authors, %s\nLicense: GPL-3+ and LGPL-3\n' "$name" "$(LC_ALL=C date -u -d "@$SOURCE_DATE_EPOCH" +%Y)" "$KANATA_URL"
    fi
    printf '\nLicense: GPL-3+\n The full text is in /usr/share/common-licenses/GPL-3.\n'
    printf '\nLicense: LGPL-3\n The full text is in /usr/share/common-licenses/LGPL-3.\n'
  } > "$doc/copyright"
  # why: a GUI program with no options but --version and --help has nothing a manual page would hold
  if [ "$part" != common ]; then
    mkdir -p "$work/root/usr/share/lintian/overrides"
    printf '# a graphical program whose only options are --version and --help: no manual page\n%s: no-manual-page [usr/bin/%s]\n' "$name" "$name" > "$work/root/usr/share/lintian/overrides/$name"
  fi
  # why: lintian's unstripped-binary-or-object; --strip-unneeded is deterministic, and the mtime is set again after it
  for elf in $elves; do strip --strip-unneeded "$work/root/$elf"; done
  # why: the size of what is installed, measured after the strip and with the docs in place
  size=$(cd "$work/root" && du -sk --exclude=DEBIAN . | cut -f1)
  sed -i "s/^Installed-Size: .*/Installed-Size: $size/" "$work/root/DEBIAN/control"
  find "$work/root" -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +
  # why: dpkg has no hook for sysusers.d (rpm and pacman do), so the package creates its entries' groups itself once configured, as
  # debhelper's dh_installsysusers would; scripts/package/deps.sh makes systemd-sysusers a dependency
  sysusers=$(cd "$1" && find usr/lib/sysusers.d -name '*.conf' 2>/dev/null | sort | xargs -r -n 1 basename)
  if [ -n "$sysusers" ] || udev_rules "$1"; then
    # why: the postinst's own variables, written as they are
    # shellcheck disable=SC2016
    {
      printf '#!/bin/sh\nset -e\nif [ "$1" = configure ]; then\n'
      for f in $sysusers; do printf '  systemd-sysusers ${DPKG_ROOT:+--root="$DPKG_ROOT"} %s\n' "$f"; done
      # why: a chroot install (DPKG_ROOT) has no udevd of its own
      if udev_rules "$1"; then printf '  if [ -z "${DPKG_ROOT:-}" ]; then %s; fi\n' "$trigger"; fi
      printf 'fi\n'
    } > "$work/root/DEBIAN/postinst"
    chmod 755 "$work/root/DEBIAN/postinst"
  fi
  # why: Debian and Ubuntu builds share dist/ and a release's assets, so the file name carries the distro. os-release is read in a shell of
  # its own: its NAME would otherwise shadow package.env's NAME in the subshell
  distro=$(env -i sh -c ". /etc/os-release && echo \"\$ID\$VERSION_ID\"")
  dpkg-deb --root-owner-group --build "$work/root" "$out/${name}_${pkgver}_${distro}_$arch.deb"
}

rpm_() {
  rm -rf "$work/top" "$work/rpms"
  mkdir -p "$work/top"
  {
    echo "%global debug_package %{nil}"
    echo "Name: $name"
    echo "Version: $pkgver"
    echo "Release: 1%{?dist}"
    echo "Summary: $summary"
    echo "License: $license"
    printf '%s\n' "$runtime" | sed '/^$/d' | while read -r p; do echo "Requires: $p"; done
    for p in $recommends; do echo "Recommends: $p"; done
    printf '\n%%description\n%s\n\n%%install\ncp -a %s/. %%{buildroot}/\n\n%%files\n' "$summary" "$1"
    # why: the directories named after the app are the package's own, so an uninstall removes them; the others are the system's
    (cd "$1" && find . -type d -path "*/$NAME*" | sed 's|^\.|%dir |' | sort)
    (cd "$1" && find . -type f -o -type l | sed 's|^\.||' | sort)
    if udev_rules "$1"; then printf '\n%%post\n%s\n' "$trigger"; fi
  } > "$work/$name.spec"
  # why: rpm stamps the build time, the build host and the files' mtimes unless told to take them from SOURCE_DATE_EPOCH (the two policy
  # macros are rpm 4.20's, the older ones rpm 4.14's to 4.19's), and the payload is compressed the same way whatever the host's default
  rpmbuild -bb --define "_topdir $work/top" --define "_rpmdir $work/rpms" --define "_buildhost reproducible" \
    --define "use_source_date_epoch_as_buildtime 1" --define "clamp_mtime_to_source_date_epoch 1" \
    --define "build_mtime_policy clamp_to_source_date_epoch" --define "source_date_epoch_from_changelog 0" "$work/$name.spec"
  find "$work/rpms" -name '*.rpm' -exec cp {} "$out/" \;
}

arch_() {
  libs=$(printf '%s\n' "$elves" | sed '/^$/d' | while read -r elf; do
    readelf -d "$1/$elf" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | while read -r lib; do
      path=$(ldd "$1/$elf" | awk -v l="$lib" '$1 == l { print $3 }')
      # why: the loader's ldd line has no "=> path"; glibc, which owns it, comes in through libc.so.6
      [ -z "$path" ] || pacman -Qqo "$path"
    done
  done | sort -u)
  arch=$(uname -m)
  # why: makepkg refuses to run as root, and a CI job or container runs as root
  id builder >/dev/null 2>&1 || useradd -m builder
  # why: .BUILDINFO records the directory makepkg ran in and the checksum of the PKGBUILD, which names the root it copies from: both are
  # fixed paths here, not mktemp's
  pk=/var/tmp/$NAME-makepkg-$name
  rm -rf "$pk" && mkdir -p "$pk/out" "$pk/root"
  cp -a "$1/." "$pk/root/"
  chmod -R a+rX "$pk/root"
  chmod 755 "$pk"
  cat > "$pk/PKGBUILD" <<EOF
pkgname=$name
pkgver=$pkgver
pkgrel=1
pkgdesc="$summary"
arch=($arch)
license=('$(printf '%s' "$license" | sed "s/ AND /' '/g")')
depends=($({ printf '%s\n' "$libs"; printf '%s\n' "$runtime"; } | sed "/^$/d; s/.*/'&'/" | tr '\n' ' '))
optdepends=($(printf '%s' "$recommends" | tr '\n' ' '))
options=(!debug)
package() { cp -a "$pk/root/." "\$pkgdir/"; }
EOF
  # why: pacman runs the install script's functions after it unpacks the files, on install and on upgrade
  if udev_rules "$1"; then
    echo "install=$name.install" >> "$pk/PKGBUILD"
    printf 'post_install() {\n  %s\n}\npost_upgrade() {\n  post_install\n}\n' "$trigger" > "$pk/$name.install"
  fi
  # why: PKGDEST must not be the pkg directory beside the PKGBUILD, which makepkg uses (and wipes) as its own pkgdir base, and makepkg runs
  # as builder
  chown -R builder "$pk"
  (cd "$pk" && su builder -c "SOURCE_DATE_EPOCH='$SOURCE_DATE_EPOCH' PKGDEST='$pk/out' makepkg --nodeps --force")
  cp "$pk"/out/*.pkg.tar.* "$out/"
  rm -rf "$pk"
}

found=0
for root in "$stage"/*/; do
  [ -d "$root" ] || continue
  package "$(basename "$root")" "${root%/}"
  found=$((found + 1))
done
[ "$found" -gt 0 ] || { echo "no package root in $stage (scripts/package/stage.sh)" >&2; exit 1; }
ls "$out"
