#!/bin/sh
# Inside a container of the target distro: installs the newest packages of a part from <dir> with the distro's installer (which pulls
# the declared dependencies), NAME-common always and a frontend's (default kde) with it, then checks them: a .deb packs its root
# directory as 0755, the install leaves the mode of / alone, every file of NAME-common is owned by it alone and the frontend's package
# holds none in its places (so a second frontend installs beside it), the group uinput of its sysusers entry exists, the bundled kanata runs as an unprivileged user and prints the
# pinned version (scripts/package/kanata.sh), the frontend's --version locates that kanata, and the frontend starts offscreen and keeps running for a few seconds without reporting
# a missing QML module or library (an undeclared dependency); the GNOME frontend starts on an X server of its own (xvfb-run).
# On Arch namcap runs over the packages too (scripts/package/namcap.sh).
# The frontend's --version must start with "<package> <APP_VERSION>" (APP_VERSION, else scripts/release/version.sh).
# sh scripts/package/try.sh <dir> [frontend|common]
set -eu
# why: apt reads a relative dist/x.deb as a package name with a /release, so the directory goes absolute
dir=$(cd "$1" && pwd) part=${2:-kde}
cd "$(dirname "$0")/../.."
. packaging/package.env
. scripts/package/frontend.sh
common=$NAME-common
# why: a container's / has whatever mode its image gives it (555 in Fedora's and Arch's), so the install is judged against that
root_mode=$(stat -c %a /)
format=$(sh scripts/package/family.sh)
# newest <name> : the newest package file of one of ours in $dir, for this distro and architecture
newest() {
  case $format in
    deb) sh scripts/package/newest.sh "$dir/$1"_*_"${distro}_$(dpkg --print-architecture)".deb ;;
    rpm) sh scripts/package/newest.sh "$dir/$1"-[0-9]*."$(uname -m)".rpm ;;
    arch) sh scripts/package/newest.sh "$dir/$1"-[0-9]*-"$(uname -m)".pkg.tar.* ;;
  esac
}
# why: os-release is read in a shell of its own: its NAME would shadow package.env's
distro=$(env -i sh -c ". /etc/os-release && echo \"\$ID\$VERSION_ID\"")
pkgs=$(newest "$common")
[ -z "$PACKAGE" ] || pkgs="$(newest "$PACKAGE")
$pkgs"
# why: one path per line, split on purpose
# shellcheck disable=SC2086
case $format in
  deb)
    # why: a root directory packed as 0700 is / on a tool that applies the archive's modes (dpkg itself leaves an existing one alone)
    for pkg in $pkgs; do
      dpkg-deb -c "$pkg" | awk '$6 == "./" { found = 1; if ($1 != "drwxr-xr-x" || $2 != "root/root") bad = $1 " " $2 } END { exit !found || bad != "" }' || {
        echo "the package root ./ of $pkg is not drwxr-xr-x root/root:" >&2
        dpkg-deb -c "$pkg" | awk '$6 == "./"' >&2
        exit 1
      }
    done
    # why: a mirror mid-sync serves an index of the wrong size for a moment (apt: "Mirror sync in progress?"), so the update is retried
    for try in 1 2 3; do apt-get update -qq && break; [ "$try" = 3 ] && exit 1; sleep 30; done
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends $pkgs >/dev/null ;;
  rpm) dnf install -y -q --setopt=install_weak_deps=False $pkgs ;;
  # why: a mirror that stalls for 10 s otherwise aborts the whole transaction
  arch)
    pacman -Syu --noconfirm --disable-download-timeout >/dev/null
    pacman -U --noconfirm --disable-download-timeout $pkgs
    # why: namcap resolves a package's dependencies against what is installed, so it runs after the install
    sh scripts/package/namcap.sh "$dir" ;;
esac
[ "$(stat -c %a /)" = "$root_mode" ] || { echo "the install changed the mode of / from $root_mode to $(stat -c %a /)" >&2; exit 1; }

# why: the shared files are owned once (docs/adr/0009-frontend-identity.md), every file of NAME-common by that package alone and none
# of a frontend's in its places, so a second frontend installs beside the first
listed() { # the paths a package lists
  case $format in
    deb) dpkg -L "$1" ;;
    rpm) rpm -ql "$1" ;;
    arch) pacman -Qlq "$1" ;;
  esac
}
# why: a container image may keep files out on purpose (Arch's NoExtract of usr/share/locale), so ownership is asked of what is there
files() { listed "$1" | while IFS= read -r f; do [ -f "$f" ] && [ ! -L "$f" ] && echo "$f"; done; }
owners() { # every package that owns a path, one per line
  case $format in
    deb) dpkg -S "$1" | sed 's/: .*//' | tr ',' '\n' | sed 's/^ *//' ;;
    rpm) rpm -qf --qf '%{NAME}\n' "$1" ;;
    arch) pacman -Qqo "$1" ;;
  esac | sort -u
}
for f in $(files "$common"); do
  [ "$(owners "$f")" = "$common" ] || { echo "$f is owned by $(owners "$f" | paste -sd' ' -), not by $common alone" >&2; exit 1; }
done
kanata=/usr/libexec/$NAME/kanata
[ "$(owners "$kanata")" = "$common" ] || { echo "$kanata is not installed by $common" >&2; exit 1; }
if [ -n "$PACKAGE" ]; then
  shared=$(files "$PACKAGE" | grep -E "^/usr/(libexec|share)/$NAME/" || true)
  [ -z "$shared" ] || { echo "$PACKAGE holds files of $common:" >&2; echo "$shared" >&2; exit 1; }
fi
# why: the sysusers entry's group, which the udev rule gives /dev/uinput to (docs/adr/0014-privileged-setup.md): rpm and pacman's hook
# create it from the entry, a .deb's postinst runs systemd-sysusers
getent group uinput >/dev/null || { echo "the install did not create the group uinput (/usr/lib/sysusers.d/$NAME.conf)" >&2; exit 1; }
catalog=$(listed "$common" | grep -c "/LC_MESSAGES/$NAME\.mo\$" || true)
echo "$common owns its files ($catalog languages in the catalog)"

# why: the programs run as a user below, which needs to read and cross /
perm=$(stat -c %A /)
case ${perm#???????} in r-x | rwx | r-t | rwt) ;; *) echo "/ ($perm) is not readable and searchable by every user" >&2; exit 1 ;; esac
# why: the app never runs as root, and root would hide a file the package leaves unreadable
id tester >/dev/null 2>&1 || useradd -m tester
# why: Fedora's base image has no runuser (util-linux has); a test tool, not a dependency of the app
command -v runuser >/dev/null || dnf install -y -q util-linux
want="kanata $(sh scripts/package/kanata.sh version)"
got=$(cd / && runuser -u tester -- "$kanata" --version)
[ "$got" = "$want" ] || { echo "$kanata --version prints '$got', not '$want'" >&2; exit 1; }
echo "$got"
# why: the revert program (docs/adr/0012-revert-outlives-the-app.md) with no pending record does nothing and needs no bus, which the
# container has none of; it must run and exit 0
ctl=/usr/libexec/$NAME/$NAME-ctl
[ "$(owners "$ctl")" = "$common" ] || { echo "$ctl is not installed by $common" >&2; exit 1; }
(cd / && runuser -u tester -- "$ctl" revert --state-dir /home/tester/.local/state/$NAME) ||
  { echo "$ctl revert with no pending record exited $?" >&2; exit 1; }
[ -n "$PACKAGE" ] || exit 0
# why: the app finds the bundled kanata itself (#106): --version names the kanata a start would run, which here, with no settings and
# nothing on PATH, must be the bundled one
version=$(cd / && runuser -u tester -- env HOME=/home/tester "$PACKAGE" --version)
echo "$version"
# why: the first line is the frontend and the release's version (#143), not the crates' 0.0.0
app=${APP_VERSION:-$(sh scripts/release/version.sh)}
[ "$(printf '%s\n' "$version" | head -n 1)" = "$PACKAGE $app" ] || { echo "$PACKAGE --version does not start with '$PACKAGE $app'" >&2; exit 1; }
printf '%s\n' "$version" | grep -qxF "$want $kanata" || { echo "$PACKAGE --version does not locate the bundled $kanata" >&2; exit 1; }
log=$(mktemp)
code=0
case $part in
  gnome)
    # why: GTK has no offscreen backend, so the window opens on an X server of the test's own (xvfb-run), drawn by the cairo renderer as the
    # smoke test does. The server is installed only now, after the packages were judged, so what it pulls in cannot stand in for a dependency
    # the packages forgot during their install; timeout runs inside xvfb-run, so its 124 is xvfb-run's status
    case $format in
      deb) DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends xvfb xauth >/dev/null ;;
      rpm) dnf install -y -q --setopt=install_weak_deps=False xorg-x11-server-Xvfb xorg-x11-xauth ;;
      arch) pacman -S --noconfirm --needed --disable-download-timeout xorg-server-xvfb xorg-xauth >/dev/null ;;
    esac
    (cd / && runuser -u tester -- env HOME=/home/tester GDK_BACKEND=x11 GSK_RENDERER=cairo \
      xvfb-run -a -s '-nolisten tcp' timeout 10 "$PACKAGE") > "$log" 2>&1 || code=$? ;;
  # why: Qt draws offscreen without a display server. An app whose QML fails to load exits non-zero at once (it must not keep running
  # windowless), which the check below reports as an early exit; the grep names the likely cause
  *) (cd / && runuser -u tester -- env HOME=/home/tester QT_QPA_PLATFORM=offscreen timeout 10 "$PACKAGE") > "$log" 2>&1 || code=$? ;;
esac
cat "$log"
if grep -Eq 'is not installed|failed to load|Cannot load library|error while loading shared libraries' "$log"; then
  echo "the app is missing a runtime dependency" >&2
  exit 1
fi
[ "$code" = 124 ] || { echo "the app exited with $code before the timeout" >&2; exit 1; }
echo "the app starts"
