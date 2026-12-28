#!/bin/sh
# Takes the screenshots of the KDE frontend's main pages into docs/screenshots (or the directory given), as PNG files: the Setup
# page, the Keyboard page, the key edit panel, the keep-or-revert prompt and the Presets page. The window runs offscreen, in Breeze,
# on the session's fakes (crates/frontend-kde/examples/screenshots.rs, docs/testing.md#screenshots), so nothing of the machine's
# keyboard or kanata shows and no display is needed. The metainfo's <screenshots> point at these files on master
# (docs/adr/0035-screenshots-in-breeze.md): run it again and commit the files when a page's look changes.
# Run it in the box: sh scripts/dev/box sh scripts/dev/screenshots.sh [outdir]
set -eu
cd "$(dirname "$0")/../.."
style=${KANATA_GUI_SCREENSHOT_STYLE:-org.kde.desktop}
platform=${KANATA_GUI_SCREENSHOT_PLATFORM:-offscreen}
scheme=${KANATA_GUI_SCREENSHOT_SCHEME:-light}
case "$scheme" in light|dark) ;; *) echo "Unknown screenshot color scheme: $scheme" >&2; exit 2 ;; esac
alternate=false
if [ "$style" != org.kde.desktop ] || [ "$platform" != offscreen ] || [ "$scheme" != light ]; then
  alternate=true
fi
if [ "$alternate" = true ] && [ $# -eq 0 ]; then
  echo 'Alternate captures need a separate output directory.' >&2
  exit 2
fi
out=${1:-docs/screenshots}
if [ "$alternate" = true ] && [ "$(realpath -m "$out")" = "$(realpath -m docs/screenshots)" ]; then
  echo 'Alternate captures must not overwrite the Breeze screenshots.' >&2
  exit 2
fi
mkdir -p "$out"
# why: a stale file of an older run must not stay when a page is dropped from the list
rm -f "$out"/*.png
# why: Breeze's colours and settings come from the home directory, and the app's icon from an installed theme: a home of its own keeps
# the developer's out, and the icon is put where an install would put it
home=$(mktemp -d)
trap 'rm -rf "$home"' EXIT
icons=$home/share/icons/hicolor/scalable/apps
mkdir -p "$icons" "$home/config"
if [ "$scheme" = dark ]; then
  cp /usr/share/color-schemes/BreezeDark.colors "$home/config/kdeglobals"
  printf '\n[General]\nColorScheme=BreezeDark\n' >> "$home/config/kdeglobals"
fi
cp packaging/kde/dev.marcosfarias.KanataGui.Kde.svg "$icons/"
XDG_CONFIG_HOME=$home/config XDG_DATA_DIRS=$home/share:${XDG_DATA_DIRS:-/usr/local/share:/usr/share} \
  cargo run -q -p kanata-gui-kde --example screenshots --locked -- "$out"
