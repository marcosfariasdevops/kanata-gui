#!/bin/sh
# Tests of scripts/check/flatpak.sh, scripts/check/install.sh and scripts/ci/image.sh --check, on copies with one breach each, and of the
# release's and the CI's scripts that have a test of their own (scripts/check/scripts.sh runs them).
set -eu
# shellcheck source=lib.sh
. "$(dirname "$0")/lib.sh"

# flatpak.sh: the manifest as it is, then a copy with one breach (FLATPAK_DIR)
fl=$tmp/flatpak
flatpak_check() { FLATPAK_DIR=$fl sh scripts/check/flatpak.sh; }
manifest=dev.marcosfarias.KanataGui.Kde.yml
fresh_flatpak() { rm -rf "$fl" && mkdir -p "$fl" && cp packaging/flatpak/*.yml "$fl/"; }
fresh_flatpak
expect 'flatpak: the tree passes' ok 'flatpak: ok' flatpak_check
fresh_flatpak
sed -i 's|^  - --share=network$|  - --share=network\n  - --talk-name=org.freedesktop.Flatpak|' "$fl/$manifest"
expect 'flatpak: a permission outside the ADRs' fail 'finish-arg --talk-name=org.freedesktop.Flatpak is not in the ADRs' flatpak_check
fresh_flatpak
sed -i 's|^  - --device=dri$|  - --filesystem=host|' "$fl/$manifest"
expect 'flatpak: a wide filesystem permission' fail 'finish-arg --filesystem=host is not in the ADRs' flatpak_check
fresh_flatpak
sed -i '/^  - --talk-name=org.kde.keyboard$/d' "$fl/$manifest"
expect 'flatpak: a permission the ADRs ask for, missing' fail 'finish-arg --talk-name=org.kde.keyboard is missing' flatpak_check
fresh_flatpak
sed -i 's|^separate-locales: false$|separate-locales: true|' "$fl/$manifest"
expect 'flatpak: locales split off' fail 'separate-locales is not false' flatpak_check
# the GNOME Flatpak is held to its own list: GNOME's runtime, and no KDE layout source
gnome_manifest=dev.marcosfarias.KanataGui.Gnome.yml
fresh_flatpak
sed -i 's|^  - --share=network$|  - --share=network\n  - --talk-name=org.kde.keyboard|' "$fl/$gnome_manifest"
expect 'flatpak: the KDE layout source in the GNOME Flatpak' fail 'finish-arg --talk-name=org.kde.keyboard is not in the ADRs' flatpak_check
fresh_flatpak
sed -i 's|^runtime: org.gnome.Platform$|runtime: org.kde.Platform|' "$fl/$gnome_manifest"
expect 'flatpak: the GNOME Flatpak on the KDE runtime' fail 'the runtime is not org.gnome.Platform' flatpak_check

# install.sh: the layout of packaging/install.manifest as it is, then a copy of the manifest with one breach, whose source may be a broken
# copy of a file in $tmp/files (stage.sh takes the copy from PACKAGE_MANIFEST)
layout() { sh scripts/check/install.sh; }
expect 'install: the tree passes' ok 'the install layout is clean' layout
mkdir -p "$tmp/files"
export PACKAGE_MANIFEST="$tmp/install.manifest"
# install_with <file> <sed script> [<the file's source as the manifest writes it>]: the copy of the manifest whose line installs the file
# from a copy of it that the sed script broke
install_with() {
  cp "$1" "$tmp/files/$(basename "$1")"
  sed -i "$2" "$tmp/files/$(basename "$1")"
  sed "s| ${3:-$1}$| $tmp/files/$(basename "$1")|" packaging/install.manifest > "$PACKAGE_MANIFEST"
  grep -q "$tmp/files/" "$PACKAGE_MANIFEST" || fail "install: no manifest line installs ${3:-$1}"
}
layout_desktop=packaging/kde/dev.marcosfarias.KanataGui.Kde.desktop
layout_desktop_src='{GEN}/{FRONTEND}/{APP_ID}.desktop'
layout_metainfo=packaging/kde/dev.marcosfarias.KanataGui.Kde.metainfo.xml
layout_metainfo_src='{GEN}/{FRONTEND}/{APP_ID}.metainfo.xml'
sed 's/^common   644 \([^ ]*kanata-SOURCE\).*/common 644 \1/' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a manifest line without its source' fail 'four fields wanted' layout
sed 's|packaging/common/uinput.rules|packaging/common/gone.rules|' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a source that is not there' fail 'no file packaging/common/gone.rules' layout
sed 's|^common   644 /usr/lib/sysusers.d/{NAME}.conf|common 644 usr/lib/sysusers.d/{NAME}.conf|' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: an installed path that is not absolute' fail 'is not an absolute path' layout
sed 's|^common   755 /usr/libexec|common   75 /usr/libexec|' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a mode that is not three octal digits' fail 'is not three octal digits' layout
sed 's|^common   644 /usr/lib/modules-load.d|shared   644 /usr/lib/modules-load.d|' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a package that is neither frontend nor common' fail 'no package shared' layout
sed 's|{GEN}/locale/|{GEN}/gone/|' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a source directory that is not there' fail 'no directory' layout
sed 's|/usr/lib/sysusers.d/{NAME}.conf|/usr/lib/sysusers.d/{NAMES}.conf|' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a name the manifest does not know' fail 'unknown name' layout
grep -v '^common   644 /usr/lib/udev/rules.d/' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a manifest without the udev rule' fail 'installs no /usr/lib/udev/rules.d/60-kanata-gui-uinput.rules' layout
install_with "$layout_desktop" 's/^Type=Application$/Type=Program/' "$layout_desktop_src"
expect 'install: a desktop file desktop-file-validate refuses' fail 'desktop-file-validate' layout
install_with "$layout_desktop" 's/^Icon=.*/Icon=kanata/' "$layout_desktop_src"
expect 'install: a desktop file that names another icon' fail 'does not name the icon' layout
install_with "$layout_metainfo" 's|<id>.*</id>|<id>dev.marcosfarias.KanataGui.Other</id>|' "$layout_metainfo_src"
expect 'install: a metainfo with another id' fail 'appstreamcli validate-tree' layout
install_with "$layout_metainfo" '/<url type="homepage">/d' "$layout_metainfo_src"
expect 'install: a metainfo appstreamcli warns on' fail 'url-homepage-missing' layout
install_with packaging/common/uinput.rules 's/", GROUP=/" GROUP=/'
expect 'install: a udev rule udevadm verify refuses' fail 'udevadm verify' layout
install_with packaging/common/sysusers.conf 's/^g uinput - -$/g uinput name/'
expect 'install: a sysusers entry systemd-sysusers refuses' fail 'systemd-sysusers' layout
install_with packaging/common/modules-load.conf 's/^uinput$/uinput evdev/'
expect 'install: a modules-load line that is not a module name' fail 'not a module name' layout
layout_policy=packaging/common/dev.marcosfarias.KanataGui.policy
layout_policy_src='{GEN}/common/dev.marcosfarias.KanataGui.policy'
install_with "$layout_policy" '' "$layout_policy_src"
expect "install: a polkit policy without the catalog's translation" fail 'has no description in pt_BR' layout
install_with "$layout_policy" 's|</policyconfig>|<policyconfig>|' "$layout_policy_src"
expect 'install: a polkit policy that is not well formed' fail 'xmllint' layout
install_with "$layout_policy" 's|<vendor>|<vendr>|; s|</vendor>|</vendr>|' "$layout_policy_src"
expect "install: a polkit policy with an element polkit's DTD does not have" fail 'xmllint --dtdvalid' layout
install_with "$layout_policy" 's|<allow_active>auth_admin<|<allow_active>yes<|' "$layout_policy_src"
expect 'install: a polkit action the active session runs without a password' fail "allow_active 'yes'" layout
install_with "$layout_policy" 's|<allow_inactive>auth_admin<|<allow_inactive>auth_admin_keep<|' "$layout_policy_src"
expect 'install: a polkit action that keeps the authentication' fail "allow_inactive 'auth_admin_keep'" layout
install_with "$layout_policy" 's|</defaults>|</defaults><defaults><allow_any>auth_admin</allow_any><allow_inactive>auth_admin</allow_inactive><allow_active>yes</allow_active></defaults>|' "$layout_policy_src"
expect 'install: a polkit action with a second defaults that overrides the first' fail 'xmllint --dtdvalid' layout
install_with "$layout_policy" 's|</action>|<annotate key="org.freedesktop.policykit.exec.path">/usr/libexec/kanata-gui/kanata</annotate></action>|' "$layout_policy_src"
expect 'install: a polkit action with a second program to run' fail 'not exactly one org.freedesktop.policykit.exec.path' layout
install_with "$layout_policy" 's|kanata-gui-setup</annotate>|kanata</annotate>|' "$layout_policy_src"
expect 'install: the setup action bound to another program the package installs' fail 'not /usr/libexec/kanata-gui/kanata-gui-setup' layout
sed 's|^common   755 \(/usr/libexec/{NAME}/{NAME}-setup\)|common   775 \1|' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a setup helper its group may write' fail 'not 755' layout
install_with "$layout_policy" 's|<message>.*</message>|<message> </message>|' "$layout_policy_src"
expect 'install: a polkit action without a message' fail 'has no message' layout
install_with "$layout_policy" 's|kanata-gui-setup</annotate>|kanata-gui-helper</annotate>|' "$layout_policy_src"
expect 'install: a polkit action that runs a program the package does not install' fail 'does not install' layout
install_with "$layout_policy" 's|KanataGui.setup"|KanataGui.other"|' "$layout_policy_src"
expect 'install: a policy without the setup action' fail 'holds no action dev.marcosfarias.KanataGui.setup' layout
grep -v 'polkit-1/actions/' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a manifest without the polkit policy' fail 'installs no /usr/share/polkit-1/actions/dev.marcosfarias.KanataGui.policy' layout
unset PACKAGE_MANIFEST

# the CI image's build context (scripts/ci/image.sh --check), in a copy of the files image.sh reads
mkdir -p "$tmp/img/scripts/ci" "$tmp/img/containers"
cp scripts/ci/image.sh "$tmp/img/scripts/ci/"
cp Cargo.toml "$tmp/img/"
cp containers/ci.Containerfile "$tmp/img/containers/"
expect 'image: the Containerfile copies nothing from the build context' ok '' sh "$tmp/img/scripts/ci/image.sh" --check
echo 'COPY x /x' >> "$tmp/img/containers/ci.Containerfile"
expect 'image: a COPY from the build context' fail 'copies from the build context' sh "$tmp/img/scripts/ci/image.sh" --check

expect 'release: the next tag' ok 'tag.test: ok' sh scripts/release/tag.test.sh
expect 'release: the approved tag' ok 'from-github.test: ok' sh scripts/release/from-github.test.sh
expect 'ci: the foreign matrix' ok 'foreign-matrix.test: ok' sh scripts/ci/foreign-matrix.test.sh

finish
