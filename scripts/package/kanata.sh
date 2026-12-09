#!/bin/sh
# Prints what the packages say about the bundled kanata, all read from the submodule KANATA_DIR of packaging/package.env (the pin,
# docs/kanata.md), so moving the pin needs no other edit:
#   version   the version of the pinned release (its Cargo.toml)
#   tag       its tag, v<version>
#   commit    the commit the superproject pins; fails when the submodule's checkout is another (a build must be the pinned source)
#   offer     the source offer the common package installs beside kanata's licence (docs/adr/0015-packaging.md, LGPL-3.0 obligations);
#             with a directory, as the Flatpak does (/app/libexec/NAME), where the program is installed in place of /usr/libexec/NAME
# sh scripts/package/kanata.sh version|tag|commit|offer [dir]
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
version() { sed -n 's/^version *= *"\(.*\)"$/\1/p' "$KANATA_DIR/Cargo.toml" | head -n 1; }
# why: the source is mounted into a container as another owner than the one running in it, which git refuses without this
commit() {
  pinned=$(git -c safe.directory='*' ls-tree HEAD "$KANATA_DIR" | awk '$2 == "commit" { print $3 }')
  [ -n "$pinned" ] || { echo "$KANATA_DIR is not a submodule of HEAD" >&2; exit 1; }
  here=$(git -c safe.directory='*' -C "$KANATA_DIR" rev-parse HEAD 2>/dev/null || true)
  [ "$here" = "$pinned" ] || { echo "$KANATA_DIR is at ${here:-no commit}, HEAD pins $pinned: git submodule update --init $KANATA_DIR" >&2; exit 1; }
  echo "$pinned"
}
case ${1:-} in
  version) version ;;
  tag) echo "v$(version)" ;;
  commit) commit ;;
  offer)
    v=$(version) c=$(commit) dir=${2:-/usr/libexec/$NAME}
    cat <<EOF
Source offer for $dir/kanata

The program $dir/kanata is kanata $v, built from unmodified upstream source. It is licensed under the
GNU Lesser General Public License version 3 (kanata-LICENSE in this directory), which builds on the GNU General Public
License version 3 (LICENSE in this directory).

Source: $KANATA_URL, tag v$v, commit $c. Every release of $NAME also attaches the source archive of that tag.
Features: kanata's default features (tcp_server in, cmd out). No patch is applied.

To rebuild the same program and use it instead of this one:
  git clone --branch v$v $KANATA_URL kanata
  cd kanata && cargo build --release --locked
The app runs kanata as a separate program: choose the rebuilt one in its settings, or put it on PATH.
EOF
    ;;
  *) echo "usage: sh scripts/package/kanata.sh version|tag|commit|offer" >&2; exit 2 ;;
esac
