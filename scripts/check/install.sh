#!/bin/sh
# Lints the install layout (packaging/install.manifest, #58): stages it with scripts/package/stage.sh --placeholders (the programs are
# empty files: nothing is built) for every packaged frontend and NAME-common, then checks what the packages would install:
#   a frontend   desktop-file-validate on its desktop file, appstreamcli validate-tree on its root (the metainfo, and that
#                its launchable desktop file is there), and that the desktop file, metainfo and icon carry the frontend's app id
#                (docs/adr/0009-frontend-identity.md)
#   common       udevadm verify on the udev rules, systemd-sysusers on the sysusers entries (any warning fails), and that every line of a
#                modules-load entry is a module name (docs/adr/0014-privileged-setup.md)
# Run it in the dev box: sh scripts/dev/box sh scripts/check/install.sh
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fails=0
fail() { echo "FAIL: $1" >&2; fails=$((fails + 1)); }
# run <what> <command...>: the command, its output shown and its failure counted
run() {
  what=$1
  shift
  out=$("$@" 2>&1) && return 0
  printf '%s\n' "$out" >&2
  fail "$what"
}

for part in $(printf '%s' "$PACKAGED_FRONTENDS" | xargs); do
  sh scripts/package/stage.sh --placeholders "$tmp/stage" "$part"
  . scripts/package/frontend.sh
  root=$tmp/stage/$PACKAGE
  desktop=$root/usr/share/applications/$APP_ID.desktop
  metainfo=$root/usr/share/metainfo/$APP_ID.metainfo.xml
  icon=$root/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg
  for f in "$desktop" "$metainfo" "$icon"; do [ -f "$f" ] || fail "$PACKAGE installs no ${f#"$root"}"; done
  [ -f "$desktop" ] && [ -f "$metainfo" ] || continue
  # why: desktop-file-validate prints hints and still exits 0; the tree holds none, so any output fails
  out=$(desktop-file-validate "$desktop" 2>&1 || echo "exit $?")
  [ -z "$out" ] || { printf '%s\n' "$out" >&2; fail "desktop-file-validate ${desktop#"$root"}"; }
  run "appstreamcli validate-tree $PACKAGE" appstreamcli validate-tree --no-net --explain "$root"
  grep -qx "Icon=$APP_ID" "$desktop" || fail "${desktop#"$root"} does not name the icon $APP_ID"
  grep -qx "Exec=$PACKAGE" "$desktop" || fail "${desktop#"$root"} does not run $PACKAGE"
  grep -q "<id>$APP_ID</id>" "$metainfo" || fail "${metainfo#"$root"} does not carry the id $APP_ID"
  grep -q "<binary>$PACKAGE</binary>" "$metainfo" || fail "${metainfo#"$root"} does not provide the binary $PACKAGE"
done

common=$tmp/stage/$NAME-common
# why: each loop below lints what it finds, so a manifest that lost a line would pass unchecked without this
for f in /usr/libexec/$NAME/kanata /usr/lib/udev/rules.d/60-$NAME-uinput.rules /usr/lib/sysusers.d/$NAME.conf /usr/lib/modules-load.d/$NAME.conf; do
  [ -f "$common$f" ] || fail "$NAME-common installs no $f"
done
for f in "$common"/usr/lib/udev/rules.d/*.rules; do
  [ -f "$f" ] || continue
  # why: the group is the sysusers entry's, which this machine need not have: names are checked as written, not looked up
  run "udevadm verify ${f#"$common"}" udevadm verify --resolve-names=never "$f"
done
for f in "$common"/usr/lib/sysusers.d/*.conf; do
  [ -f "$f" ] || continue
  # why: systemd-sysusers reports a bad line as a warning and still exits 0; an empty root shows what it would create, and nothing else
  mkdir -p "$tmp/sysroot"
  out=$(systemd-sysusers --dry-run --root="$tmp/sysroot" "$f" 2>&1) || { printf '%s\n' "$out" >&2; fail "systemd-sysusers ${f#"$common"}"; continue; }
  bad=$(printf '%s\n' "$out" | grep -Ev '^(Creating (group|user) |Would write |$)' || true)
  [ -z "$bad" ] || { printf '%s\n' "$bad" >&2; fail "systemd-sysusers warns on ${f#"$common"}"; }
done
for f in "$common"/usr/lib/modules-load.d/*.conf; do
  [ -f "$f" ] || continue
  bad=$(grep -Ev '^([#;].*|[A-Za-z0-9_-]+|)$' "$f" || true)
  [ -z "$bad" ] || fail "${f#"$common"} holds a line that is not a module name: $bad"
done
[ "$fails" = 0 ] || { echo "$fails failure(s)" >&2; exit 1; }
echo "the install layout is clean"
