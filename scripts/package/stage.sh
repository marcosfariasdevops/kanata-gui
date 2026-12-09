#!/bin/sh
# Builds a part in release mode, offline, and lays out one root per package under <destdir>, each as its package installs it
# (docs/adr/0009-frontend-identity.md, docs/adr/0015-packaging.md):
#   <destdir>/NAME-<frontend>  /usr/bin/NAME-<frontend> and its licence (a frontend part only)
#   <destdir>/NAME-common      kanata built from the submodule at /usr/libexec/NAME/kanata, with its LGPL-3.0 text and the source
#                              offer (scripts/package/kanata.sh), the catalog under /usr/share/NAME/locale (scripts/package/catalog.sh)
#                              and the app's licence
# The common package is staged whichever part builds. The crates come from PACKAGE_VENDOR (scripts/package/vendor.sh) and cargo
# runs --offline (docs/adr/0016-reproducible-offline-builds.md).
# sh scripts/package/stage.sh <destdir> [frontend|common]
set -eu
part=${2:-kde}
dest=$(mkdir -p "$1" && cd "$1" && pwd)
vendor=$(cd "${PACKAGE_VENDOR:?PACKAGE_VENDOR is not set: the crates scripts/package/vendor.sh fetched}" && pwd)
cd "$(dirname "$0")/../.."
. packaging/package.env
. scripts/package/frontend.sh
common=$dest/$NAME-common
# why: the build is the pinned kanata (scripts/package/kanata.sh fails on another checkout)
sh scripts/package/kanata.sh commit >/dev/null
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
# why: the crates come from the vendored directory and nothing else; a crate missing there fails the build instead of being fetched
set -- --config "source.crates-io.replace-with='vendored-sources'" --config "source.vendored-sources.directory='$vendor'"
(
  cd "$build"
  # why: a build names its package (ADR 0009), so a distro build of one frontend never needs another toolkit
  [ -z "$FRONTEND" ] || cargo "$@" build --release --locked --offline -p "$PACKAGE"
  # why: kanata is a workspace of its own and builds against its own lock, with its default features (tcp_server in, cmd out:
  # docs/adr/0015-packaging.md)
  cd "$KANATA_DIR" && cargo "$@" build --release --locked --offline --bin kanata --target-dir "$CARGO_TARGET_DIR/kanata"
)
# why: Debian keeps a package's licence in /usr/share/doc/<package>, the others in /usr/share/licenses/<package>
case $(sh scripts/package/family.sh) in deb) licenses=usr/share/doc ;; *) licenses=usr/share/licenses ;; esac
if [ -n "$FRONTEND" ]; then
  app=$dest/$PACKAGE
  install -Dm755 "$CARGO_TARGET_DIR/release/$PACKAGE" "$app/usr/bin/$PACKAGE"
  install -Dm644 LICENSE "$app/$licenses/$PACKAGE/LICENSE"
fi
install -Dm755 "$CARGO_TARGET_DIR/kanata/release/kanata" "$common/usr/libexec/$NAME/kanata"
install -Dm644 LICENSE "$common/$licenses/$NAME-common/LICENSE"
install -Dm644 "$KANATA_DIR/LICENSE" "$common/$licenses/$NAME-common/kanata-LICENSE"
sh scripts/package/kanata.sh offer > "$common/$licenses/$NAME-common/kanata-SOURCE"
chmod 644 "$common/$licenses/$NAME-common/kanata-SOURCE"
sh scripts/package/catalog.sh "$common/usr/share/$NAME/locale" >/dev/null
