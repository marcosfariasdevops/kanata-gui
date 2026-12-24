#!/bin/sh
# Prints the distro packages a package format needs, one kind at a time; each distro's list is here and nowhere else
# (docs/adr/0015-packaging.md):
#   build <format> [frontend|common]     what scripts/package/stage.sh needs: for common the Rust toolchain (the app's crates and the
#                                        bundled kanata), gettext for the catalog, git and the package tool; a frontend adds its toolkit
#   runtime <format> <frontend|common>   what a package needs to start that linking does not reveal (the QML modules a frontend
#                                        imports, systemd for kanata's user unit, pkexec and gpasswd for the setup helper); the shared libraries are found from the binaries and the frontend's dependency on
#                                        NAME-common is added by scripts/package/native.sh. One entry per line
#   recommends <format> <frontend|common>  what makes it look right but is not needed to start (the desktop QtQuick Controls style)
# A new frontend is a line in each case below.
# sh scripts/package/deps.sh build|runtime|recommends deb|rpm|arch [frontend|common]
set -eu
lines() { printf '%s\n' "$1" | tr -s ' ' '\n' | sed '/^$/d'; }
usage() { echo "usage: sh scripts/package/deps.sh build|runtime|recommends deb|rpm|arch [frontend|common]" >&2; exit 2; }
kind=${1:-} format=${2:-} part=${3:-kde}
case $format in deb | rpm | arch) ;; *) usage ;; esac
case $kind in
  build)
    case $format in
      # why: Debian 13's rustc is older than CXX-Qt needs, so rustup installs RUST_TOOLCHAIN (scripts/package/setup.sh)
      deb) common="ca-certificates git rustup gcc make pkgconf gettext dpkg-dev" ;;
      rpm) common="git-core cargo rust gcc make gettext rpm-build" ;;
      arch) common="git rust gcc make pkgconf gettext base-devel" ;;
    esac
    case $part-$format in
      common-*) toolkit= ;;
      # why: mold, which scripts/package/stage.sh links the frontend with: gold and GNU ld fail on cxx-qt's initializers (undefined
      # cxx_qt_init_*) once the frontend is a library and a binary
      # why: the xkbcommon crate links libxkbcommon, which Debian's qt6-base-dev does not pull in (Fedora's and Arch's Qt packages do)
      kde-deb) toolkit="g++ mold libxkbcommon-dev qt6-base-dev qt6-declarative-dev qt6-declarative-dev-tools" ;;
      kde-rpm) toolkit="gcc-c++ mold qt6-qtbase-devel qt6-qtdeclarative-devel" ;;
      kde-arch) toolkit="mold qt6-base qt6-declarative" ;;
      # why: the GNOME frontend (ADR 0031) links GTK 4 and libadwaita (no older than gtk v4_18 and libadwaita v1_7, the bindings' features),
      # and its build script runs blueprint-compiler and glib-compile-resources (libglib2.0-dev-bin, glib2-devel); neither Debian's nor
      # Fedora's GTK pulls in libxkbcommon's headers, which core's xkbcommon crate links
      gnome-deb) toolkit="libxkbcommon-dev libgtk-4-dev libadwaita-1-dev libglib2.0-dev libglib2.0-dev-bin blueprint-compiler" ;;
      gnome-rpm) toolkit="libxkbcommon-devel gtk4-devel libadwaita-devel glib2-devel blueprint-compiler" ;;
      gnome-arch) toolkit="libxkbcommon gtk4 libadwaita blueprint-compiler" ;;
      *) echo "no build dependencies for $part" >&2; exit 2 ;;
    esac
    echo "$common${toolkit:+ $toolkit}" ;;
  runtime)
    case $part-$format in
      kde-deb) lines "systemd qml6-module-org-kde-kirigami qml6-module-qtcore qml6-module-qtquick qml6-module-qtquick-controls qml6-module-qtquick-dialogs qml6-module-qtquick-layouts \
        qml6-module-qtquick-templates qml6-module-qtquick-window qml6-module-qtqml-workerscript" ;;
      kde-rpm) lines "systemd kf6-kirigami qt6-qtdeclarative" ;;
      # why: the app's icon is in the hicolor theme, whose directories namcap asks the package to depend on
      kde-arch) lines "systemd kirigami qt6-declarative hicolor-icon-theme" ;;
      # why: GTK 4 and libadwaita are shared libraries, found from the binary; the unit is systemd's. What they load at run time is not
      # linked: the symbolic icons the window draws (the Adwaita icon theme) and the SVG loader of gdk-pixbuf for the app's own icon
      gnome-deb) lines "systemd adwaita-icon-theme librsvg2-common" ;;
      gnome-rpm) lines "systemd adwaita-icon-theme librsvg2" ;;
      gnome-arch) lines "systemd hicolor-icon-theme adwaita-icon-theme librsvg" ;;
      # why: the .deb's postinst runs systemd-sysusers for the uinput group (scripts/package/native.sh), an alternative on one line, so not
      # through lines; the setup helper (ADR 0014) runs under pkexec and calls gpasswd
      common-deb) printf '%s\n' 'systemd | systemd-sysusers' pkexec passwd ;;
      common-rpm) lines "polkit shadow-utils" ;;
      common-arch) lines "polkit shadow" ;;
      *) usage ;;
    esac ;;
  recommends)
    case $part-$format in
      kde-deb) echo qml6-module-org-kde-desktop ;;
      kde-rpm) echo kf6-qqc2-desktop-style ;;
      kde-arch) echo qqc2-desktop-style ;;
      gnome-* | common-*) ;;
      *) usage ;;
    esac ;;
  *) usage ;;
esac
