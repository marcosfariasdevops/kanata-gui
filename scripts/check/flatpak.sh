#!/bin/sh
# The Flatpak's checks that need no build: cargo-sources.json is what the two lockfiles yield (scripts/package/cargo-sources.sh, #96), and each
# packaged frontend's manifest (packaging/flatpak/<app id>.yml) holds what docs/adr/0006-flatpak-sandbox.md and docs/adr/0015-packaging.md
# ask of it: its id, its frontend's runtime (KDE's, GNOME's: docs/adr/0031-gnome-frontend-stack.md), `separate-locales: false`, and finish-args
# that are exactly the ADRs' list for that frontend (a permission outside it, `--talk-name=org.freedesktop.Flatpak` or a wide `--filesystem`
# among them, fails; so does one the list asks for and the manifest lacks).
# FLATPAK_DIR names another directory of manifests (scripts/check/scripts.sh's test of a breach).
# Run it in the dev box: sh scripts/dev/box sh scripts/check/flatpak.sh
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
dir=${FLATPAK_DIR:-packaging/flatpak}
fails=0
fail() { echo "FAIL: $1" >&2; fails=$((fails + 1)); }
sh scripts/package/cargo-sources.sh --check || fails=$((fails + 1))
for part in $(printf '%s' "$PACKAGED_FRONTENDS" | xargs); do
  . scripts/package/frontend.sh
  m=$dir/$APP_ID.yml
  [ -f "$m" ] || { fail "$APP_ID has no manifest $m"; continue; }
  grep -qx "id: $APP_ID" "$m" || fail "$m: id is not $APP_ID"
  grep -qx "separate-locales: false" "$m" || fail "$m: separate-locales is not false (the catalog stays in /app/share/locale)"
  grep -qx "command: $PACKAGE" "$m" || fail "$m: command is not $PACKAGE"
  case $FRONTEND in
    kde) runtime=org.kde.Platform ;;
    gnome) runtime=org.gnome.Platform ;;
    *) fail "$m: no runtime known for the frontend $FRONTEND (scripts/check/flatpak.sh)"; continue ;;
  esac
  grep -qx "runtime: $runtime" "$m" || fail "$m: the runtime is not $runtime"
  grep -qx "  - org.freedesktop.Sdk.Extension.rust-stable" "$m" || fail "$m: no rust-stable SDK extension"
  # why: the list of the ADRs (0006 as amended by 0009 and 0013, and the display, IPC and dri grants of a Qt app, 0015); a new permission is
  # an ADR's amendment first and a line here with it
  allowed="--share=ipc --socket=wayland --socket=fallback-x11 --device=dri --share=network
--talk-name=org.freedesktop.systemd1 --filesystem=xdg-config/systemd:create
--filesystem=xdg-config/kanata-gui:create --filesystem=~/.local/state/kanata-gui:create --own-name=$SHARED_ID.Background
--env=KANATA_GUI_LOCALEDIR=/app/share/locale --talk-name=org.freedesktop.Notifications --talk-name=org.kde.StatusNotifierWatcher"
  # why: KDE's layout source (ADR 0013) is the KDE frontend's alone; the GNOME one's comes through the Settings portal, with no permission
  [ "$FRONTEND" != kde ] || allowed="$allowed --talk-name=org.kde.keyboard --filesystem=xdg-config/kxkbrc:ro"
  args=$(awk '/^finish-args:/ { on = 1; next } on && /^[^ ]/ { on = 0 } on && /^  - / { sub(/^  - /, ""); print }' "$m")
  for arg in $args; do
    case " $(printf '%s' "$allowed" | tr '\n' ' ') " in
      *" $arg "*) ;;
      *) fail "$m: finish-arg $arg is not in the ADRs' list (docs/adr/0006-flatpak-sandbox.md, 0009, 0013)" ;;
    esac
  done
  for arg in $allowed; do
    printf '%s\n' "$args" | grep -qxF -- "$arg" || fail "$m: finish-arg $arg is missing (docs/adr/0006-flatpak-sandbox.md, 0009)"
  done
  # why: the program the unit runs sits where the build installs it, and the program is told so
  grep -q "KANATA_GUI_BUNDLED_KANATA: /app/libexec/$NAME/kanata" "$m" || fail "$m: the bundled kanata's path is not set"
done
[ "$fails" = 0 ] || exit 1
echo "flatpak: ok"
