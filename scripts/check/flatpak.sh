#!/bin/sh
# The Flatpak's checks that need no build: cargo-sources.json is what the two lockfiles yield (scripts/package/cargo-sources.sh, #96), and each
# packaged frontend's manifest (packaging/flatpak/<app id>.yml) holds what docs/adr/0006-flatpak-sandbox.md and docs/adr/0015-packaging.md
# ask of it: its id, the KDE runtime, `separate-locales: false`, the finish-args of the ADRs and not `--talk-name=org.freedesktop.Flatpak`.
# Run it in the dev box: sh scripts/dev/box sh scripts/check/flatpak.sh
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
fails=0
fail() { echo "FAIL: $1" >&2; fails=$((fails + 1)); }
sh scripts/package/cargo-sources.sh --check || fails=$((fails + 1))
for part in $(printf '%s' "$PACKAGED_FRONTENDS" | xargs); do
  . scripts/package/frontend.sh
  m=packaging/flatpak/$APP_ID.yml
  [ -f "$m" ] || { fail "$APP_ID has no manifest $m"; continue; }
  grep -qx "id: $APP_ID" "$m" || fail "$m: id is not $APP_ID"
  grep -qx "separate-locales: false" "$m" || fail "$m: separate-locales is not false (the catalog stays in /app/share/locale)"
  grep -qx "command: $PACKAGE" "$m" || fail "$m: command is not $PACKAGE"
  grep -qx "runtime: org.kde.Platform" "$m" || fail "$m: the runtime is not org.kde.Platform"
  grep -qx "  - org.freedesktop.Sdk.Extension.rust-stable" "$m" || fail "$m: no rust-stable SDK extension"
  for arg in --share=network --talk-name=org.freedesktop.systemd1 --filesystem=xdg-config/systemd:create --talk-name=org.kde.keyboard \
    --filesystem=xdg-config/kxkbrc:ro --filesystem=xdg-config/kanata-gui:create --filesystem=~/.local/state/kanata-gui:create \
    --own-name=$SHARED_ID.Background; do
    grep -qxF "  - $arg" "$m" || fail "$m: finish-arg $arg is missing (docs/adr/0006-flatpak-sandbox.md, 0009)"
  done
  ! grep -q "org.freedesktop.Flatpak" "$m" || fail "$m: talks to org.freedesktop.Flatpak, a full sandbox escape (docs/adr/0006-flatpak-sandbox.md)"
  ! grep -Eq -- "--filesystem=(host|home)" "$m" || fail "$m: a filesystem permission wider than the ADRs'"
  # why: the program the unit runs sits where the build installs it, and the program is told so
  grep -q "KANATA_GUI_BUNDLED_KANATA: /app/libexec/$NAME/kanata" "$m" || fail "$m: the bundled kanata's path is not set"
done
[ "$fails" = 0 ] || exit 1
echo "flatpak: ok"
