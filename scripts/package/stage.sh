#!/bin/sh
# Lays out one root per package under <destdir>, each as its package installs it, from packaging/install.manifest, the one list of
# what goes where (docs/adr/0009-frontend-identity.md, docs/adr/0015-packaging.md): <destdir>/NAME-<frontend> for a frontend part (its
# program, desktop file, metainfo, icon and licence) and <destdir>/NAME-common whichever part builds (the bundled kanata with its
# LGPL-3.0 text and source offer from scripts/package/kanata.sh, the setup helper and its polkit policy, the uinput setup's udev rule, sysusers and modules-load entries of
# docs/adr/0014-privileged-setup.md, the catalog from scripts/package/catalog.sh, the app's licence).
# It builds first, in release mode and offline: the crates come from PACKAGE_VENDOR (scripts/package/vendor.sh) and cargo runs
# --offline (docs/adr/0016-reproducible-offline-builds.md). Without a build:
#   --built <dir>    the programs come from that cargo target directory, built beforehand (kanata in <dir>/kanata/release)
#   --placeholders   each program is an empty file: the layout alone, which scripts/check/install.sh lints
# PACKAGE_MANIFEST names another manifest than packaging/install.manifest (scripts/check/scripts.sh's tests of install.sh).
# APP_VERSION (scripts/release/version.sh), when set, is the version the program reports (KANATA_GUI_VERSION at build time).
# sh scripts/package/stage.sh [--built <dir> | --placeholders] <destdir> [frontend|common]
set -eu
usage() { echo "usage: sh scripts/package/stage.sh [--built <dir> | --placeholders] <destdir> [frontend|common]" >&2; exit 2; }
built=
case ${1:-} in
  --built) [ $# -ge 3 ] || usage; built=$(cd "$2" && pwd); shift 2 ;;
  --placeholders) built=placeholders; shift ;;
esac
[ $# -ge 1 ] || usage
part=${2:-kde}
dest=$(mkdir -p "$1" && cd "$1" && pwd)
cd "$(dirname "$0")/../.."
. packaging/package.env
. scripts/package/frontend.sh
# why: the build is the pinned kanata, and the source offer names its commit (scripts/package/kanata.sh fails on another checkout)
sh scripts/package/kanata.sh commit >/dev/null

# build: the release build of the frontend's program, the setup helper and kanata, offline; sets CARGO_TARGET_DIR
build() {
  vendor=$(cd "${PACKAGE_VENDOR:?PACKAGE_VENDOR is not set: the crates scripts/package/vendor.sh fetched}" && pwd)
  # why: the build runs from a fixed directory, a copy of the tracked and new files: the cc crate names the objects of the bridge's C++ by a
  # hash of the source's path, and their order in the library, so in the binary, follows from the names; a build from another directory
  # (a checkout is wherever the job puts it) would link in another order
  build=/usr/src/$NAME
  rm -rf "$build" && mkdir -p "$build/$KANATA_DIR"
  git -c safe.directory='*' ls-files -z --cached --others --exclude-standard | tar --exclude="$KANATA_DIR" --ignore-failed-read --null -T - -cf - | tar -xf - -C "$build"
  # why: the submodule is a tree of its own, which the superproject lists as one entry: its files are copied as its own git lists them
  git -c safe.directory='*' -C "$KANATA_DIR" ls-files -z | (cd "$KANATA_DIR" && tar --null -T - -cf -) | tar -xf - -C "$build/$KANATA_DIR"
  # why: cargo puts the C++ the bridge generates in its target directory, and the cc crate names (so orders) its objects by a hash of their
  # directory: the target directory is reached through a fixed path, a link to wherever the job keeps it (cargo does not resolve the link)
  ln -sfn "$(mkdir -p "${CARGO_TARGET_DIR:=$build/target}" && cd "$CARGO_TARGET_DIR" && pwd)" /usr/src/target
  CARGO_TARGET_DIR=/usr/src/target
  # why: rustc and the C compiler cc runs for a crate keep the paths they read from (panic messages, debug info, __FILE__), and the cargo and
  # rustup homes and the vendored crates are wherever the job puts them: a fixed prefix in their place keeps the binaries the same
  RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/usr/src/cargo --remap-path-prefix=${RUSTUP_HOME:-$HOME/.rustup}=/usr/src/rustup --remap-path-prefix=$vendor=/usr/src/vendor"
  CFLAGS="${CFLAGS:-} -ffile-prefix-map=${CARGO_HOME:-$HOME/.cargo}=/usr/src/cargo -ffile-prefix-map=$vendor=/usr/src/vendor"
  CXXFLAGS="${CXXFLAGS:-} -ffile-prefix-map=${CARGO_HOME:-$HOME/.cargo}=/usr/src/cargo -ffile-prefix-map=$vendor=/usr/src/vendor"
  # why: rcc embeds each resource's modification time unless SOURCE_DATE_EPOCH is set, and cxx-qt runs it with an empty environment. QMAKE
  # points cxx-qt at a qmake whose libexec directory holds Qt's tools as they are and an rcc that sets the variable first. Only a frontend
  # built with Qt needs one
  real=$(command -v qmake6 || command -v qmake || true)
  if [ -n "$FRONTEND" ] && [ -n "$real" ]; then
    qt=/usr/src/qt-tools
    libexec=$("$real" -query QT_HOST_LIBEXECS/get)
    rm -rf "$qt" && mkdir -p "$qt/libexec"
    for f in "$libexec"/*; do ln -s "$f" "$qt/libexec/"; done
    rm "$qt/libexec/rcc"
    printf '#!/bin/sh\nSOURCE_DATE_EPOCH=%s exec %s "$@"\n' "${SOURCE_DATE_EPOCH:-$(sh scripts/package/epoch.sh)}" "$libexec/rcc" > "$qt/libexec/rcc"
    printf '#!/bin/sh\ncase "$*" in "-query QT_HOST_LIBEXECS"*) echo %s ;; *) exec %s "$@" ;; esac\n' "$qt/libexec" "$real" > "$qt/qmake"
    chmod 755 "$qt/qmake" "$qt/libexec/rcc"
    QMAKE=$qt/qmake
    export QMAKE
  fi
  export RUSTFLAGS CFLAGS CXXFLAGS CARGO_TARGET_DIR
  # why: the crates' version is 0.0.0; the program (--version, the About page) carries the release's, the same for every build of a commit
  # (it is an input like APP_VERSION, which names the package files); unset, the build keeps the crate's
  if [ -n "${APP_VERSION:-}" ]; then KANATA_GUI_VERSION=$APP_VERSION; export KANATA_GUI_VERSION; else unset KANATA_GUI_VERSION; fi
  # why: the crates come from the vendored directory and nothing else; a crate missing there fails the build instead of being fetched
  set -- --config "source.crates-io.replace-with='vendored-sources'" --config "source.vendored-sources.directory='$vendor'"
  (
    cd "$build"
    # why: kanata is a workspace of its own and builds against its own lock, with its default features (tcp_server in, cmd out:
    # docs/adr/0015-packaging.md). It builds beside the app, in a target directory of its own: a cxx-qt build spends a good part of its time
    # on one C++ file or on Qt's tools, with the other cores idle (docs/adr/0038-shorter-release.md). Its output is printed when it is done
    (cd "$KANATA_DIR" && cargo "$@" build --release --locked --offline --bin kanata --target-dir "$CARGO_TARGET_DIR/kanata") > "$build/kanata.log" 2>&1 &
    kanata=$!
    # why: a build names its package (ADR 0009), so a distro build of one frontend never needs another toolkit
    # why: cxx-qt-build keeps the system's ld when it is gold (it is in Fedora's build image, binutils installed without scriptlets) and gold
    # resolves cxx-qt's initializers before the library that defines them (undefined cxx_qt_init_*); mold links them, as in the dev box.
    # The GNOME frontend has no cxx-qt and links with the system's linker. The linker is an argument of the program alone (cargo rustc),
    # not of RUSTFLAGS: cargo builds every crate again when RUSTFLAGS change, and the build below shares most of them
    case $FRONTEND in
      '') ;;
      kde) cargo "$@" rustc --release --locked --offline -p "$PACKAGE" --bin "$PACKAGE" -- -C link-arg=-fuse-ld=mold ;;
      *) cargo "$@" build --release --locked --offline -p "$PACKAGE" ;;
    esac
    # why: the revert program (ADR 0012) and the setup helper (ADR 0014) are NAME-common's, built whichever part is staged
    cargo "$@" build --release --locked --offline -p "$NAME-ctl" -p "$NAME-setup"
    code=0
    wait "$kanata" || code=$?
    cat "$build/kanata.log"
    [ "$code" = 0 ] || { echo "the build of kanata failed" >&2; exit "$code"; }
  )
}

case $built in
  '') build; target=$CARGO_TARGET_DIR ;;
  placeholders) target= ;;
  *) target=$built ;;
esac
# why: Debian keeps a package's licence in /usr/share/doc/<package>, the others in /usr/share/licenses/<package>
case $(sh scripts/package/family.sh) in deb) licenses=/usr/share/doc ;; *) licenses=/usr/share/licenses ;; esac
gen=$(mktemp -d)
trap 'rm -rf "$gen"' EXIT
sh scripts/package/kanata.sh offer > "$gen/kanata-SOURCE"
mkdir -p "$gen/locale"
sh scripts/package/catalog.sh "$gen/locale" >/dev/null
# why: the frontend's desktop file and metainfo, and the polkit policy, carry the words of the catalog in every language (#132, #153)
[ -z "$FRONTEND" ] || sh scripts/package/translate.sh "$FRONTEND" "$gen/$FRONTEND"
sh scripts/package/translate.sh common "$gen/common"

# expand <text>: the text with the manifest's names replaced; none of the values holds a |
expand() {
  printf '%s\n' "$1" | sed -e "s|{NAME}|$NAME|g" -e "s|{PACKAGE}|$PACKAGE|g" -e "s|{APP_ID}|$APP_ID|g" -e "s|{FRONTEND}|$FRONTEND|g" \
    -e "s|{LICENSES}|$licenses|g" -e "s|{KANATA_DIR}|$KANATA_DIR|g" -e "s|{GEN}|$gen|g" -e "s|{TARGET}|${target:-{TARGET\}}|g"
}
# put <mode> <source file> <root> <installed path>
put() {
  case $2 in
    "{TARGET}"/*)
      # why: a placeholder stands for a program the layout check does not build; it is empty, so nothing mistakes it for one
      mkdir -p "$(dirname "$3$4")" && : > "$3$4" && chmod "$1" "$3$4" ;;
    *) install -Dm"$1" "$2" "$3$4" ;;
  esac
}
manifest=${PACKAGE_MANIFEST:-packaging/install.manifest}
n=0
while IFS= read -r line || [ -n "$line" ]; do
  n=$((n + 1))
  case $line in '' | '#'*) continue ;; esac
  # why: the four fields are split on purpose (none holds a space), with globbing off
  set -f
  # shellcheck disable=SC2086
  set -- $line
  set +f
  [ $# = 4 ] || { echo "$manifest:$n: four fields wanted (<package> <mode> <installed path> <source>): $line" >&2; exit 1; }
  case $1 in
    frontend) [ -n "$FRONTEND" ] || continue; root=$dest/$PACKAGE ;;
    common) root=$dest/$NAME-common ;;
    *) echo "$manifest:$n: no package $1 (frontend or common)" >&2; exit 1 ;;
  esac
  case $2 in [0-7][0-7][0-7]) ;; *) echo "$manifest:$n: the mode $2 is not three octal digits" >&2; exit 1 ;; esac
  path=$(expand "$3") src=$(expand "$4")
  # why: a name expand does not know stays as {it} in the path; only a placeholder program keeps its {TARGET}
  case $path${src#"{TARGET}/"} in *"{"*) echo "$manifest:$n: an unknown name in: $3 $4" >&2; exit 1 ;; esac
  case $path in /*) ;; *) echo "$manifest:$n: $path is not an absolute path" >&2; exit 1 ;; esac
  case $src in
    */)
      [ -d "$src" ] || { echo "$manifest:$n: no directory $src" >&2; exit 1; }
      mkdir -p "$root$path"
      (cd "$src" && find . -type f | sort) | while IFS= read -r f; do put "$2" "${src%/}${f#.}" "$root" "${path%/}${f#.}"; done ;;
    "{TARGET}"/*) put "$2" "$src" "$root" "$path" ;;
    *)
      [ -f "$src" ] || { echo "$manifest:$n: no file $src" >&2; exit 1; }
      put "$2" "$src" "$root" "$path" ;;
  esac
done < "$manifest"
