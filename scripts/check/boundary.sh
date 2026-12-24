#!/bin/sh
# The frontend boundary of ADR 0008 (docs/frontends.md), held in both directions:
# - the shared crates (core, session) and the headless frontend have no toolkit crate (CXX-Qt, Qt, GTK, GLib, GIO, GDK,
#   libadwaita) anywhere in their dependency tree, their tests' included;
# - a frontend crate (crates/frontend-*) lists no D-Bus, executor or async crate among its direct dependencies, and its
#   sources (src/, Rust and C++, and a QML Timer) start no thread, spawn no process, read no file, open no socket, make no
#   D-Bus call and run no timer: those are the session's. GLib's forms of them count too (ADR 0031): glib's timeout_add and
#   spawn_future_local, gio's spawn_blocking, Subprocess, DBusConnection, Settings and a gio::File opened or read. A gio::File a
#   file chooser hands over is only a path: naming its type is no breach;
# - kanata's parser (the crate `kanata-parser`) is a dependency of crates/convert alone, and core and the two helpers do not have it in their trees;
# - every command of the session's that a frontend with a toolkit calls is called by the headless frontend or its
#   scenario too (crates/frontend-headless/src and tests), once that crate exists.
# Prints one line per breach and exits 1 if there is any. Run it in the dev box: sh scripts/dev/box sh scripts/check/boundary.sh
# [workspace root] (default: this repository; scripts/check/scripts.sh runs it on copies with a breach injected).
set -eu
cd "${1:-$(dirname "$0")/../..}"
misses=$(mktemp)
trap 'rm -f "$misses"' EXIT
miss() { echo "boundary: $*" >> "$misses"; }

# a crate's package name, from its manifest
pkg_name() { sed -n 's/^name *= *"\(.*\)"$/\1/p' "$1/Cargo.toml" | head -n 1; }
# the crate names in a dependency tree, one per line
tree() {
  cargo tree --locked --prefix none --format '{p}' "$@" | sed 's/ .*//' | sort -u
}
toolkit='^(cxx-qt.*|qt.*|gtk.*|gdk.*|glib.*|gio.*|libadwaita.*|relm4.*)$'

shared=crates/core
[ -d crates/session ] && shared="$shared crates/session"
[ -d crates/frontend-headless ] && shared="$shared crates/frontend-headless"
for dir in $shared; do
  pkg=$(pkg_name "$dir")
  for crate in $(tree -p "$pkg" -e normal,build,dev | grep -E "$toolkit" || true); do
    miss "$pkg has the toolkit crate $crate in its dependency tree"
  done
done

# the names a manifest lists under any [*dependencies] table, one per line
deps() {
  awk '
    /^\[/ {
      in_deps = ($0 ~ /dependencies\]$/)
      if ($0 ~ /dependencies\.[A-Za-z0-9_-]+\]$/) { name = $0; sub(/.*dependencies\./, "", name); sub(/\].*/, "", name); print name }
      next
    }
    in_deps && /^[A-Za-z0-9_-]+[ \t]*[=.]/ { name = $0; sub(/[ \t.=].*/, "", name); print name }
  ' "$1"
}

for dir in crates/frontend-*; do
  [ -d "$dir/src" ] || continue
  pkg=$(pkg_name "$dir")
  for crate in $(deps "$dir/Cargo.toml" | grep -E '^(zbus.*|zvariant.*|tokio.*|futures.*|async-.*)$' || true); do
    miss "$pkg depends on $crate: D-Bus and the executor are the session's"
  done
  # why: a comment may name what it does not do; only a line that starts with //, * or /* (after blanks) is skipped
  find "$dir/src" -type f \( -name '*.rs' -o -name '*.cpp' -o -name '*.h' \) | LC_ALL=C sort | while IFS= read -r file; do
    # why: the headless frontend's UI thread waits for the session's events with a deadline (Instant::now), which is no clock that
    # carries a rule; every other timer there, a sleep included, is still read
    awk -v file="$file" -v headless="$([ "$dir" = crates/frontend-headless ] && echo 1 || echo 0)" '
      /^[ \t]*(\/\/|\*|\/\*)/ { next }
      /zbus|QDBus|sd_bus/ { print "boundary: " file ":" NR ": a D-Bus call; the session and its desktop seam make them" }
      /std::thread|(^|[^A-Za-z_])thread::|QThread|QtConcurrent|std::jthread/ { print "boundary: " file ":" NR ": a thread; the session owns the threads" }
      /process::Command|(^|[^A-Za-z_])Command::|QProcess/ { print "boundary: " file ":" NR ": a spawned process; core and the session run programs" }
      /std::fs|(^|[^A-Za-z_])fs::|(^|[^A-Za-z_])File::|read_to_string|XDG_[A-Z]+_HOME|QFile|QStandardPaths|QSettings/ { print "boundary: " file ":" NR ": file I/O; the session reads and writes the app'"'"'s files" }
      /TcpStream|TcpListener|UdpSocket|UnixStream|std::net|QTcpSocket|QLocalSocket|QUdpSocket/ { print "boundary: " file ":" NR ": a socket; the session owns kanata'"'"'s TCP link" }
      /gio::(DBus[A-Za-z]*|bus_[a-z_]+)|g_dbus_/ { print "boundary: " file ":" NR ": a D-Bus call; the session and its desktop seam make them" }
      /gio::spawn_blocking|ThreadPool/ { print "boundary: " file ":" NR ": a thread; the session owns the threads" }
      /gio::Subprocess|SubprocessLauncher|spawn_command_line|spawn_async/ { print "boundary: " file ":" NR ": a spawned process; core and the session run programs" }
      /(^|[^A-Za-z_])(glib::)?spawn_(future|local|future_local)[(]|[.]spawn(_local)?[(]/ { print "boundary: " file ":" NR ": a future on the main loop; the session does the work and sends its events" }
      /gio::File::|(^|[^A-Za-z_])(load|replace)_contents|load_bytes|FileMonitor|gio::Settings|GSettings/ { print "boundary: " file ":" NR ": file I/O; the session reads and writes the app'"'"'s files" }
      /QTimer|(^|[^A-Za-z_:])sleep[(]|::sleep|timeout_add|timeout_future|interval_stream|SourceId/ || (/(^|[^A-Za-z_])Instant::/ && !(headless && /Instant::now/)) { print "boundary: " file ":" NR ": a timer; the session owns the clocks" }
    ' "$file"
  done >> "$misses"
  find "$dir" -type f -name '*.qml' -not -path '*/target/*' | LC_ALL=C sort | while IFS= read -r file; do
    awk -v file="$file" '
      /^[ \t]*(\/\/|\*|\/\*)/ { next }
      /(^|[^A-Za-z_])Timer[ \t]*[{]/ { print "boundary: " file ":" NR ": a QML Timer; the session owns the clocks" }
    ' "$file"
  done >> "$misses"
done

# kanata's parser (ADR 0030) is linked by crates/convert alone, and through the session by the frontends: no other manifest names it
# or keyberon, and neither helper (the revert program, the setup helper) nor core has it in its tree
for manifest in crates/*/Cargo.toml; do
  [ "$manifest" = crates/convert/Cargo.toml ] && continue
  for crate in $(deps "$manifest" | grep -E '^kanata-(parser|keyberon)$' || true); do
    miss "$(pkg_name "$(dirname "$manifest")") depends on $crate: only crates/convert links kanata's parser (ADR 0030)"
  done
done
for dir in crates/core crates/ctl crates/setup; do
  [ -d "$dir" ] || continue
  pkg=$(pkg_name "$dir")
  if tree -p "$pkg" -e normal,build | grep -qx 'kanata-parser'; then
    miss "$pkg has kanata-parser in its dependency tree: only the frontends link it, through the session (ADR 0030)"
  fi
done

# The session's commands: each pub fn of an `impl Session` block in crates/session/src.
if [ -d crates/session/src ]; then
  commands=$(find crates/session/src -type f -name '*.rs' | LC_ALL=C sort |
    xargs sed -n '/^impl Session {/,/^}/s/.*pub \(const \)\{0,1\}fn \([a-z0-9_]*\).*/\2/p' | sort -u)
  [ -n "$commands" ] || miss "no command of the session's found in crates/session/src (impl Session)"
  # the Rust sources under the given directories as one line with no comment lines and no blanks, so that a call rustfmt broke
  # over lines reads as one
  flat() { find "$@" -type f -name '*.rs' | LC_ALL=C sort | xargs awk '!/^[ \t]*\/\//' | tr -d ' \t\n'; }
  toolkit_src=$(find crates -mindepth 2 -maxdepth 2 -path 'crates/frontend-*/src' ! -path 'crates/frontend-headless/*' | LC_ALL=C sort)
  if [ -n "$toolkit_src" ] && [ -d crates/frontend-headless ]; then
    called=$(mktemp)
    taken=$(mktemp)
    trap 'rm -f "$misses" "$called" "$taken"' EXIT
    # why: $toolkit_src is a list of directories, one word each
    # shellcheck disable=SC2086
    flat $toolkit_src > "$called"
    flat crates/frontend-headless/src crates/frontend-headless/tests > "$taken"
    for name in $commands; do
      # a frontend calls it on any value, or hands it on as a path; the headless frontend calls it on its session
      grep -Eq "\.$name\(|Session::$name([^A-Za-z0-9_]|\$)" "$called" || continue
      grep -Eq "session(\(\))?\.$name\(|Session::$name([^A-Za-z0-9_]|\$)" "$taken" \
        || miss "a frontend calls Session::$name, and no step of the headless scenario does: add one to crates/frontend-headless/tests"
    done
  fi
fi

if [ -s "$misses" ]; then
  cat "$misses" >&2
  echo "$(wc -l < "$misses" | tr -d ' ') breaches of the frontend boundary (docs/frontends.md)" >&2
  exit 1
fi
