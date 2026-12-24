#!/bin/sh
# Inside a container of Arch, with the packages installed (scripts/package/try.sh runs it): namcap over every package file of a
# directory, with the tags below filtered out, each justified. Any other line fails, so a new finding is looked at, not skipped.
# sh scripts/package/namcap.sh <dir>
set -eu
dir=${1:?usage: sh scripts/package/namcap.sh <dir>}
command -v namcap >/dev/null || pacman -S --noconfirm --needed --disable-download-timeout namcap >/dev/null
# why each tag is allowed:
# - ELF file / File outside a standard directory under usr/libexec/: the bundled kanata and the two helpers sit in /usr/libexec/NAME/ on
#   purpose, out of the user's PATH (docs/adr/0015-packaging.md), the same path on every distro
# - Unused shared library ld-linux-x86-64.so.2: the loader is a NEEDED entry of every binary, and glibc is a dependency anyway
# - Dependency included, but may not be needed: polkit (pkexec) and shadow (gpasswd) are run by kanata-gui-setup, systemd by the app
#   through systemctl, kirigami is imported by QML (namcap reads no QML), adwaita-icon-theme and librsvg are loaded by GTK at run time
#   (icons, the SVG loader), not linked, and kanata-gui-common is the package's pinned partner
# - Referenced QML module ... uninstalled dependency: the QML modules are in kirigami and qt6-declarative, which are declared
allowed="E: ELF file \('usr/libexec/|W: File \(usr/libexec/|W: Unused shared library '/usr/lib(64)?/ld-linux|W: Dependency included, but may not be needed \('(polkit|shadow|systemd|kirigami|adwaita-icon-theme|librsvg|kanata-gui-common)'\)|W: Referenced QML module '(org\.kde\.kirigami[a-z.]*|dev\.marcosfarias\.kanatagui)' is an uninstalled"
found=0 bad=0
for pkg in "$dir"/*.pkg.tar.zst; do
  [ -f "$pkg" ] || continue
  found=1
  # why: a namcap that fails must not read as a clean package, so its output is taken before the filter
  all=$(namcap "$pkg")
  out=$(printf '%s\n' "$all" | grep -Ev -e "$allowed" || true)
  [ -z "$out" ] || { printf '%s\n' "$out" >&2; bad=1; }
done
[ "$found" = 1 ] || { echo "no package in $dir" >&2; exit 1; }
[ "$bad" = 0 ] || { echo "namcap reports findings that are not listed with a reason in scripts/package/namcap.sh" >&2; exit 1; }
echo "namcap: clean"
