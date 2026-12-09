#!/bin/sh
# Installs a Flatpak bundle as a user Flatpak and tries it: the bundled kanata prints the pinned version (scripts/package/kanata.sh), the
# frontend's --version names it as the kanata a start would run, and the frontend starts offscreen and keeps running a few seconds without a
# missing library or QML module. Needs a session bus (dbus-run-session on a runner) and the network: the runtime comes from Flathub.
# sh scripts/package/flatpak-try.sh <bundle> [frontend]
set -eu
bundle=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
part=${2:-kde}
cd "$(dirname "$0")/../.."
. packaging/package.env
. scripts/package/frontend.sh
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install --user --noninteractive --bundle "$bundle"
want="kanata $(sh scripts/package/kanata.sh version)"
got=$(flatpak run --user --command=/app/libexec/$NAME/kanata "$APP_ID" --version)
[ "$got" = "$want" ] || { echo "the bundled kanata --version prints '$got', not '$want'" >&2; exit 1; }
echo "$got"
version=$(flatpak run --user "$APP_ID" --version)
echo "$version"
app=${APP_VERSION:-$(sh scripts/release/version.sh)}
[ "$(printf '%s\n' "$version" | head -n 1)" = "$PACKAGE $app" ] || { echo "$PACKAGE --version does not start with '$PACKAGE $app'" >&2; exit 1; }
printf '%s\n' "$version" | grep -qxF "$want /app/libexec/$NAME/kanata" || { echo "$PACKAGE --version does not locate the bundled kanata" >&2; exit 1; }
log=$(mktemp)
code=0
timeout 20 flatpak run --user --env=QT_QPA_PLATFORM=offscreen "$APP_ID" > "$log" 2>&1 || code=$?
cat "$log"
if grep -Eq 'is not installed|failed to load|Cannot load library|error while loading shared libraries' "$log"; then
  echo "the Flatpak is missing a library or QML module" >&2
  exit 1
fi
[ "$code" = 124 ] || { echo "the app exited with $code before the timeout" >&2; exit 1; }
echo "the Flatpak starts"
