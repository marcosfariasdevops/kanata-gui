#!/bin/sh
# Lints the install layout (packaging/install.manifest, #58): stages it with scripts/package/stage.sh --placeholders (the programs are
# empty files: nothing is built) for every packaged frontend and NAME-common, then checks what the packages would install:
#   a frontend   desktop-file-validate on its desktop file (translated: Comment[pt_BR] is there, so is the metainfo's pt-BR text), appstreamcli validate-tree on its root (the metainfo, and that
#                its launchable desktop file is there), and that the desktop file, metainfo and icon carry the frontend's app id
#                (docs/adr/0009-frontend-identity.md)
#   common       udevadm verify on the udev rules, systemd-sysusers on the sysusers entries (any warning fails), that every line of a
#                modules-load entry is a module name, and on the polkit policies xmllint against polkit's own DTD, that the catalog's
#                translation reaches the setup action (scripts/package/translate.sh, #153), and what
#                docs/adr/0014-privileged-setup.md asks of each action: auth_admin for any, inactive and active callers (never yes or
#                auth_admin_keep), a description and a message, and a program to run that the package installs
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
  # why: both come out of msgfmt with the catalog's words (scripts/package/translate.sh, #132), so a translated one shows in each
  grep -q '^Comment\[pt_BR\]=' "$desktop" || fail "${desktop#"$root"} has no Comment in pt_BR from the catalog"
  grep -q 'xml:lang="pt-BR"' "$metainfo" || fail "${metainfo#"$root"} has no text in pt-BR from the catalog"
  grep -q "<id>$APP_ID</id>" "$metainfo" || fail "${metainfo#"$root"} does not carry the id $APP_ID"
  grep -q "<binary>$PACKAGE</binary>" "$metainfo" || fail "${metainfo#"$root"} does not provide the binary $PACKAGE"
done

common=$tmp/stage/$NAME-common
# why: each loop below lints what it finds, so a manifest that lost a line would pass unchecked without this
for f in /usr/libexec/$NAME/kanata /usr/libexec/$NAME/$NAME-ctl /usr/libexec/$NAME/$NAME-setup /usr/share/polkit-1/actions/dev.marcosfarias.KanataGui.policy \
  /usr/lib/udev/rules.d/60-$NAME-uinput.rules /usr/lib/sysusers.d/$NAME.conf /usr/lib/modules-load.d/$NAME.conf; do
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
# xpath <file> <expression>: the expression's value in the policy; --nonet, so the DTD the DOCTYPE names is never fetched
xpath() { xmllint --nonet --xpath "$2" "$1" 2>/dev/null || true; }
# why: polkit ignores an element it does not know, and with it what the policy meant to say, so each policy is validated against the DTD
# polkit installs (the image has polkit for it), not the one its DOCTYPE names on the network
dtd=/usr/share/polkit-1/policyconfig-1.dtd
[ -f "$dtd" ] || fail "no $dtd to validate the polkit policies against (the polkit package)"
for f in "$common"/usr/share/polkit-1/actions/*.policy; do
  [ -f "$f" ] || continue
  name=${f#"$common"}
  if ! out=$(xmllint --noout --nonet --dtdvalid "$dtd" "$f" 2>&1); then printf '%s\n' "$out" >&2; fail "xmllint --dtdvalid $name"; continue; fi
  n=$(xpath "$f" 'count(//action)')
  [ "$n" -gt 0 ] || fail "$name holds no action"
  i=1
  while [ "$i" -le "$n" ]; do
    a="//action[$i]"
    id=$(xpath "$f" "string($a/@id)")
    # why: polkit lets a later element of the same name override an earlier one, so each must be there once for the value read to be
    # the one polkit uses
    [ "$(xpath "$f" "count($a/defaults)")" = 1 ] || fail "$name: the action $id has not exactly one defaults"
    for d in allow_any allow_inactive allow_active; do
      [ "$(xpath "$f" "count($a/defaults/$d)")" = 1 ] || fail "$name: the action $id has not exactly one $d"
      v=$(xpath "$f" "normalize-space($a/defaults/$d)")
      [ "$v" = auth_admin ] || fail "$name: the action $id has $d '$v'; ADR 0014 asks for auth_admin, every time"
    done
    [ -n "$(xpath "$f" "normalize-space($a/description)")" ] || fail "$name: the action $id has no description"
    [ -n "$(xpath "$f" "normalize-space($a/message)")" ] || fail "$name: the action $id has no message"
    [ "$(xpath "$f" "count($a/annotate[@key='org.freedesktop.policykit.exec.path'])")" = 1 ] ||
      fail "$name: the action $id has not exactly one org.freedesktop.policykit.exec.path"
    exec=$(xpath "$f" "normalize-space($a/annotate[@key='org.freedesktop.policykit.exec.path'])")
    case $exec in
      /*) [ -f "$common$exec" ] || fail "$name: the action $id runs $exec, which $NAME-common does not install" ;;
      *) fail "$name: the action $id names no absolute program to run (org.freedesktop.policykit.exec.path)" ;;
    esac
    i=$((i + 1))
  done
done
policy=$common/usr/share/polkit-1/actions/dev.marcosfarias.KanataGui.policy
[ "$(xpath "$policy" "count(//action[@id='dev.marcosfarias.KanataGui.setup'])")" = 1 ] ||
  fail "the policy holds no action dev.marcosfarias.KanataGui.setup, which the app asks pkexec for"
# why: polkit picks a translated element by the locale's name, pt_BR, not the BCP 47 tag msgfmt writes (scripts/package/translate.sh)
for e in description message; do
  [ -n "$(xpath "$policy" "normalize-space(//action[@id='dev.marcosfarias.KanataGui.setup']/${e}[@xml:lang='pt_BR'])")" ] ||
    fail "the action dev.marcosfarias.KanataGui.setup has no $e in pt_BR from the catalog"
done
setup=$(xpath "$policy" "normalize-space(//action[@id='dev.marcosfarias.KanataGui.setup']/annotate[@key='org.freedesktop.policykit.exec.path'])")
[ "$setup" = "/usr/libexec/$NAME/$NAME-setup" ] || fail "the action dev.marcosfarias.KanataGui.setup runs $setup, not /usr/libexec/$NAME/$NAME-setup"
# why: a helper root runs that its group or others could write would be a way to root
[ ! -f "$common/usr/libexec/$NAME/$NAME-setup" ] || [ "$(stat -c %a "$common/usr/libexec/$NAME/$NAME-setup")" = 755 ] ||
  fail "$NAME-common installs /usr/libexec/$NAME/$NAME-setup with mode $(stat -c %a "$common/usr/libexec/$NAME/$NAME-setup"), not 755"
[ "$fails" = 0 ] || { echo "$fails failure(s)" >&2; exit 1; }
echo "the install layout is clean"
