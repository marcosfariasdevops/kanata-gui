#!/bin/sh
# Installs a Flatpak bundle as a user Flatpak and tries it: the bundled kanata prints the pinned version (scripts/package/kanata.sh), the
# frontend's --version names it as the kanata a start would run, and the frontend starts (KDE's offscreen, GNOME's on an X server of its own,
# xvfb-run) and keeps running a few seconds without a missing library or QML module. Needs a session bus (dbus-run-session on a runner), the
# network (the runtime comes from Flathub) and, for the GNOME frontend, xvfb-run.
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
# why: the revert program (docs/adr/0012-revert-outlives-the-app.md) with no pending record does nothing and needs no bus; it must run from the
# Flatpak's files and exit 0, as the package's try does. The app starts it on the host through the path its sandbox module maps (ctl_path)
ctl=/app/libexec/$NAME/$NAME-ctl
flatpak run --user --command="$ctl" "$APP_ID" revert --state-dir /tmp/kanata-gui-state ||
  { echo "$ctl revert with no pending record exited $?" >&2; exit 1; }
# why: the settings and the state every frontend shares are the host's (docs/adr/0009-frontend-identity.md), not the sandbox's own XDG
# directories, which point into ~/.var/app/<id>: a settings file the host holds must be read from inside. The one we make names a copy of the bundled
# kanata kept in the host's state directory, which the Flatpak reaches; the frontend's --version names the kanata the settings choose
# why: the variables are the sandbox's, expanded by the shell inside it
# shellcheck disable=SC2016
flatpak run --user --command=sh "$APP_ID" -c 'echo "sandbox XDG_CONFIG_HOME=$XDG_CONFIG_HOME XDG_STATE_HOME=$XDG_STATE_HOME HOST_XDG_CONFIG_HOME=$HOST_XDG_CONFIG_HOME HOST_XDG_STATE_HOME=$HOST_XDG_STATE_HOME"'
cfg=${XDG_CONFIG_HOME:-$HOME/.config}/$NAME state=${XDG_STATE_HOME:-$HOME/.local/state}/$NAME
if [ -e "$cfg/settings.toml" ]; then
  echo "$cfg/settings.toml exists: the shared-directories step is skipped, so as not to touch it"
else
  mkdir -p "$cfg" "$state"
  trap 'rm -f "$cfg/settings.toml" "$state/kanata-copy"; rmdir "$cfg" "$state" 2>/dev/null || true' EXIT
  flatpak run --user --command=cat "$APP_ID" /app/libexec/$NAME/kanata > "$state/kanata-copy"
  chmod 755 "$state/kanata-copy"
  printf 'version = 1\nkanata = "%s"\n' "$state/kanata-copy" > "$cfg/settings.toml"
  chosen=$(flatpak run --user "$APP_ID" --version)
  printf '%s\n' "$chosen" | grep -qxF "$want $state/kanata-copy" || {
    echo "the Flatpak did not read the host's settings ($cfg/settings.toml): --version prints" >&2
    printf '%s\n' "$chosen" >&2
    exit 1
  }
  echo "the Flatpak reads the host's settings and state directories"
fi
log=$(mktemp)
code=0
case $part in
  # why: GTK has no offscreen backend: the window opens on an X server of its own (the sandbox's fallback-x11 socket), drawn by the
  # cairo renderer, as the smoke test does. timeout runs inside xvfb-run, so its 124 is xvfb-run's status
  gnome) xvfb-run -a -s '-nolisten tcp' timeout 20 flatpak run --user --env=GDK_BACKEND=x11 --env=GSK_RENDERER=cairo "$APP_ID" > "$log" 2>&1 ||
    code=$? ;;
  *) timeout 20 flatpak run --user --env=QT_QPA_PLATFORM=offscreen "$APP_ID" > "$log" 2>&1 || code=$? ;;
esac
cat "$log"
if grep -Eq 'is not installed|failed to load|Cannot load library|error while loading shared libraries' "$log"; then
  echo "the Flatpak is missing a library or QML module" >&2
  exit 1
fi
[ "$code" = 124 ] || { echo "the app exited with $code before the timeout" >&2; exit 1; }
echo "the Flatpak starts"
