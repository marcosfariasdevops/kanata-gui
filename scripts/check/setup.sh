#!/bin/sh
# The setup helper (crates/setup, docs/adr/0014-privileged-setup.md) run for real. It changes /etc/group, so it runs only as root in a
# throwaway container: CI's check job (the base image), or by hand on the host after a build in the dev box:
#   sh scripts/dev/box cargo build -p kanata-gui-setup
#   podman run --rm --security-opt label=disable -v "$PWD:/src:ro" -w /src localhost/kanata-gui-ci-base:<n> sh scripts/check/setup.sh target/debug/kanata-gui-setup
# It makes a user and, from the package's own sysusers entry, the uinput group, then checks that: every refused call (a wrong verb, an
# extra argument, no PKEXEC_UID, root's or an unknown uid, not root, a missing group) exits with its code and leaves /etc/group as it
# was; no PATH is searched; add twice gives the same groups; remove takes the user out of both and leaves both groups.
#   sh scripts/check/setup.sh <the helper binary>
set -eu
[ $# = 1 ] || { echo "usage: sh scripts/check/setup.sh <the helper binary>" >&2; exit 2; }
helper=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
cd "$(dirname "$0")/../.."
[ "$(id -u)" = 0 ] || { echo "setup.sh changes /etc/group: run it as root in a throwaway container" >&2; exit 2; }
[ -f /run/.containerenv ] || [ -f /.dockerenv ] || { echo "setup.sh changes /etc/group: run it in a throwaway container" >&2; exit 2; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fails=0
fail() { echo "FAIL: $1" >&2; fails=$((fails + 1)); }
user=kgsetup uid=4242
# members <group>: the group's member list in /etc/group
members() { awk -F: -v g="$1" '$1 == g { print $4; exit }' /etc/group; }
# member_of <group>: whether the user is listed in the group
member_of() { members "$1" | tr ',' '\n' | grep -qx "$user"; }
# run <code> <what> <command...>: the helper's call exits with <code>
run() {
  want=$1 what=$2
  shift 2
  code=0
  out=$("$@" 2>&1) || code=$?
  [ "$code" = "$want" ] || fail "$what: exit $code, wanted $want: $out"
}
# refused <code> <what> <command...>: the call exits with <code> and /etc/group is as it was
refused() {
  cp /etc/group "$tmp/before"
  run "$@"
  cmp -s /etc/group "$tmp/before" || fail "$2: /etc/group changed"
}

grep -q '^input:' /etc/group || groupadd --system input
grep -q '^uinput:' /etc/group && groupdel uinput
id "$user" >/dev/null 2>&1 || useradd --no-create-home --uid "$uid" "$user"

# what pkexec gives the helper: root, an empty environment but for PKEXEC_UID
refused 5 'add without the uinput group' env -i PKEXEC_UID=$uid "$helper" add
member_of input && fail 'add without the uinput group: the user is in input'
systemd-sysusers packaging/common/sysusers.conf
grep -q '^uinput:' /etc/group || fail 'the sysusers entry made no uinput group'

refused 2 'no verb' env -i PKEXEC_UID=$uid "$helper"
refused 2 'an unknown verb' env -i PKEXEC_UID=$uid "$helper" grant
refused 2 'an extra argument' env -i PKEXEC_UID=$uid "$helper" add root
refused 2 'two verbs' env -i PKEXEC_UID=$uid "$helper" add remove
refused 3 'no PKEXEC_UID' env -i "$helper" add
refused 3 'not root' setpriv --reuid=$uid --regid=$uid --clear-groups env -i PKEXEC_UID=$uid "$helper" add
refused 4 "root's uid" env -i PKEXEC_UID=0 "$helper" add
refused 4 'a uid that is no number' env -i PKEXEC_UID=$user "$helper" add
refused 4 'a uid of no account' env -i PKEXEC_UID=4243 "$helper" add

# a gpasswd on PATH and a working directory of the caller's are never used
mkdir -p "$tmp/bin"
printf '#!/bin/sh\ntouch %s/ran\n' "$tmp" > "$tmp/bin/gpasswd"
chmod 755 "$tmp/bin/gpasswd"
(cd "$tmp" && run 0 'add' env -i PATH="$tmp/bin" PKEXEC_UID=$uid "$helper" add)
[ ! -e "$tmp/ran" ] || fail 'add ran the gpasswd on PATH'
member_of input || fail "add: $user is not in input"
member_of uinput || fail "add: $user is not in uinput"
cp /etc/group "$tmp/added"
run 0 'add again' env -i PKEXEC_UID=$uid "$helper" add
cmp -s /etc/group "$tmp/added" || fail 'add again changed /etc/group'

run 0 'remove' env -i PKEXEC_UID=$uid "$helper" remove
member_of input && fail "remove: $user is still in input"
member_of uinput && fail "remove: $user is still in uinput"
for g in input uinput; do grep -q "^$g:" /etc/group || fail "remove deleted the group $g"; done
cp /etc/group "$tmp/removed"
run 0 'remove again' env -i PKEXEC_UID=$uid "$helper" remove
cmp -s /etc/group "$tmp/removed" || fail 'remove again changed /etc/group'

[ "$fails" = 0 ] || { echo "$fails failure(s)" >&2; exit 1; }
echo "the setup helper holds"
