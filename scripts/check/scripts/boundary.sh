#!/bin/sh
# Tests of scripts/check/boundary.sh, on copies of the workspace with one breach each (scripts/check/scripts.sh runs them).
set -eu
# shellcheck source=lib.sh
. "$(dirname "$0")/lib.sh"
# why: the copies add path crates only, and cargo tree downloads only the crates of the packages it is asked about, which the build has fetched
export CARGO_NET_OFFLINE=true

# a copy of the workspace (the tracked and the new files, not the ignored), the one boundary.sh reads
fresh() {
  rm -rf "$ws"
  mkdir -p "$ws"
  git ls-files -co --exclude-standard -z -- Cargo.toml Cargo.lock crates | tar --null -T - -cf - | tar -xf - -C "$ws"
  # why: crates/convert's path dependencies are in the submodule (ADR 0030), which the copy reaches through the real one
  ln -s "$root/third_party" "$ws/third_party"
}
# a crate named <name> in the copy, no code and no dependencies, and a dependency on it in <manifest>: a toolkit crate without the
# toolkit, so the tree names it with no network, and the copy's lock file updated
stub() {
  mkdir -p "$ws/stubs/$1/src"
  printf '[package]\nname = "%s"\nversion = "0.0.0"\nedition = "2024"\n' "$1" > "$ws/stubs/$1/Cargo.toml"
  : > "$ws/stubs/$1/src/lib.rs"
  printf '%s = { path = "%s" }\n' "$1" "$ws/stubs/$1" > "$tmp/dep.toml"
  sed -i "/^\[dependencies\]\$/r $tmp/dep.toml" "$ws/$2"
  # why: boundary.sh reads the tree with --locked, so the copy's lock file takes the crate first; offline, the path crate needs no registry
  (cd "$ws" && cargo update --offline --workspace > /dev/null 2>&1)
}
boundary() { sh "$root/scripts/check/boundary.sh" "$ws"; }

fresh
expect 'boundary: the tree holds it' ok '' boundary

# a breach in a frontend's Rust sources, one per kind: <what>|<the line>|<the message>
fe=crates/frontend-kde/src/main.rs
for row in \
  'a thread|pub fn f() { std::thread::spawn(|| {}); }|a thread; the session owns the threads' \
  'a spawned process|pub fn f() { let _ = std::process::Command::new("kanata"); }|a spawned process' \
  'a file read|pub fn f() { let _ = std::fs::read_to_string("x"); }|file I/O' \
  'an XDG directory|pub fn f() { let _ = std::env::var("XDG_CONFIG_HOME"); }|file I/O' \
  'a socket|pub fn f() { let _ = std::net::TcpStream::connect("x"); }|a socket' \
  'a D-Bus call|pub fn f() { let _ = zbus::blocking::Connection::session(); }|a D-Bus call' \
  'a timer|pub fn f() { let _ = std::time::Instant::now(); }|a timer' \
  'a sleep|pub fn f() { sleep(d); }|a timer' \
  'a GLib timeout|pub fn f() { glib::timeout_add_local(d, || glib::ControlFlow::Break); }|a timer' \
  'a GLib future|pub fn f() { glib::spawn_future_local(async {}); }|a future on the main loop' \
  'a GIO thread|pub fn f() { gio::spawn_blocking(|| {}); }|a thread; the session owns the threads' \
  'a GIO subprocess|pub fn f() { let _ = gio::Subprocess::newv(&[], f); }|a spawned process' \
  'a GIO file|pub fn f() { let _ = gio::File::for_path("x"); }|file I/O' \
  'a GIO setting|pub fn f() { let _ = gio::Settings::new("x"); }|file I/O' \
  'a GIO D-Bus connection|pub fn f() { let _ = gio::DBusConnection::for_address_sync(a); }|a D-Bus call'; do
  what=${row%%|*}
  rest=${row#*|}
  line=${rest%|*}
  text=${rest##*|}
  fresh
  append "$fe" "$line"
  expect "boundary: $what in a frontend" fail "$text" boundary
done
# a gio::File a file chooser hands over is a path, which a frontend passes on
fresh
append "$fe" 'pub fn f(file: &gio::File) -> Option<std::path::PathBuf> { file.path() }'
expect 'boundary: a chosen gio::File in a frontend' ok '' boundary
# the C++ and the QML of a frontend are read too
fresh
printf 'void f() { QThread t; }\n' > "$ws/crates/frontend-kde/src/x.cpp"
expect 'boundary: a QThread in a frontend' fail 'a thread; the session owns the threads' boundary
fresh
printf 'void f() { QTimer t; }\n' > "$ws/crates/frontend-kde/src/x.cpp"
expect 'boundary: a QTimer in a frontend' fail 'a timer; the session owns the clocks' boundary
fresh
printf 'import QtQuick\nItem {\n    Timer {\n        interval: 1\n    }\n}\n' > "$ws/crates/frontend-kde/qml/Zz.qml"
expect 'boundary: a Timer in a frontend QML' fail 'a QML Timer' boundary
printf 'void f() { QProcess p; }\n' > "$ws/crates/frontend-kde/src/x.cpp"
expect 'boundary: a QProcess in a frontend' fail 'a spawned process' boundary
printf 'void f() { QDBusConnection::sessionBus(); }\n' > "$ws/crates/frontend-kde/src/x.cpp"
expect 'boundary: a QDBus call in a frontend' fail 'a D-Bus call' boundary
# a comment may name what a frontend does not do
fresh
append "$fe" '// it never calls std::thread::spawn, std::fs or zbus'
expect 'boundary: a comment is not read' ok '' boundary

# a D-Bus or executor crate among a frontend's dependencies
for crate in zbus tokio futures; do
  fresh
  stub "$crate" crates/frontend-kde/Cargo.toml
  expect "boundary: $crate in a frontend's dependencies" fail "kanata-gui-kde depends on $crate" boundary
done

# kanata's parser in a crate other than crates/convert
fresh
stub kanata-parser crates/ctl/Cargo.toml
expect "boundary: the parser in a helper" fail 'kanata-gui-ctl depends on kanata-parser' boundary

# a toolkit crate in the tree of core and of the session
fresh
stub cxx-qt crates/core/Cargo.toml
expect 'boundary: a toolkit crate in core' fail 'kanata-gui-core has the toolkit crate cxx-qt' boundary
fresh
stub gtk4 crates/session/Cargo.toml
expect 'boundary: a toolkit crate in the session' fail 'kanata-gui-session has the toolkit crate gtk4' boundary
fresh
stub gdk4 crates/session/Cargo.toml
expect 'boundary: a GDK crate in the session' fail 'kanata-gui-session has the toolkit crate gdk4' boundary
fresh
stub libadwaita crates/core/Cargo.toml
expect 'boundary: libadwaita in core' fail 'kanata-gui-core has the toolkit crate libadwaita' boundary
# a crate in core's tree is in the session's too
fresh
stub glib crates/core/Cargo.toml
expect 'boundary: a toolkit crate in core is in the session' fail 'kanata-gui-session has the toolkit crate glib' boundary

# a command of the session's that a frontend calls and no headless step takes (once the headless frontend is there)
fresh
append "$fe" 'pub fn unheard(session: &kanata_gui_session::Session) { session.unheard(); }'
append crates/session/src/lib.rs 'impl Session {
    pub fn unheard(&self) {}
}'
# why: with the headless crate in the tree, its scenario has no step for the new command yet; without it, the copy gets an empty one
if [ ! -d "$ws/crates/frontend-headless" ]; then
  mkdir -p "$ws/crates/frontend-headless/src"
  printf '[package]\nname = "kanata-gui-headless"\nversion = "0.0.0"\nedition = "2024"\n' > "$ws/crates/frontend-headless/Cargo.toml"
  : > "$ws/crates/frontend-headless/src/lib.rs"
fi
mkdir -p "$ws/crates/frontend-headless/tests"
expect 'boundary: a command no headless step takes' fail 'a frontend calls Session::unheard' boundary
# every command of the session's, as a headless step that calls it (rustfmt breaks a chain over lines, and the check reads it as one)
{
  echo 'fn scenario(app: &App) {'
  find "$ws/crates/session/src" -type f -name '*.rs' -print0 | xargs -0 sed -n '/^impl Session {/,/^}/s/.*pub \(const \)\{0,1\}fn \([a-z0-9_]*\).*/\2/p' |
    sort -u | while read -r name; do printf '    app.ui\n        .session()\n        .%s();\n' "$name"; done
  echo '}'
} > "$ws/crates/frontend-headless/tests/scenario.rs"
expect 'boundary: the headless scenario takes the step' ok '' boundary
# the headless frontend's sources are held to the same rules
printf 'pub fn f() { std::thread::spawn(|| {}); }\n' >> "$ws/crates/frontend-headless/src/lib.rs"
expect 'boundary: a thread in the headless frontend' fail 'a thread; the session owns the threads' boundary

# only the deadline of its UI thread (Instant::now) is allowed there, not a sleep
sed -i '$d' "$ws/crates/frontend-headless/src/lib.rs"
printf 'pub fn f() { let _ = std::time::Instant::now(); }\n' >> "$ws/crates/frontend-headless/src/lib.rs"
expect 'boundary: Instant::now in the headless frontend' ok '' boundary
printf 'pub fn f() { std::thread::sleep(d); }\n' >> "$ws/crates/frontend-headless/src/lib.rs"
expect 'boundary: a sleep in the headless frontend' fail 'a timer; the session owns the clocks' boundary

finish
