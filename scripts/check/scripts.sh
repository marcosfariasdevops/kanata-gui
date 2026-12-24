#!/bin/sh
# Tests of the checks in scripts/check that CI runs without a build: boundary.sh, i18n.sh (the QML, the Blueprint and the Rust), install.sh and scripts/ci/image.sh --check pass on the tree, and fails, with the right
# message, on a copy of the tree with one breach injected, one kind at a time; and scripts/release/tag.test.sh, scripts/release/from-github.test.sh and scripts/ci/foreign-matrix.test.sh. Run it in the dev box:
# sh scripts/dev/box sh scripts/check/scripts.sh
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# why: the copies add path crates only, and cargo tree downloads only the crates of the packages it is asked about, which the build has fetched
export CARGO_NET_OFFLINE=true
fails=0
fail() { echo "FAIL: $1" >&2; fails=$((fails + 1)); }
# expect <description> <ok|fail> <expected text in the output, or empty> <command...>
expect() {
  desc=$1 want=$2 text=$3
  shift 3
  code=0
  out=$("$@" 2>&1) || code=$?
  if [ "$want" = ok ] && [ "$code" != 0 ]; then fail "$desc: exit $code, wanted 0: $out"; return; fi
  if [ "$want" = fail ] && [ "$code" = 0 ]; then fail "$desc: exit 0, wanted a failure: $out"; return; fi
  case $out in *"$text"*) ;; *) fail "$desc: wanted \"$text\" in: $out" ;; esac
}

cd "$root"
ws=$tmp/ws
# a copy of the workspace (the tracked and the new files, not the ignored), the one boundary.sh reads
fresh() {
  rm -rf "$ws"
  mkdir -p "$ws"
  git ls-files -co --exclude-standard -z -- Cargo.toml Cargo.lock crates | tar --null -T - -cf - | tar -xf - -C "$ws"
  # why: crates/convert's path dependencies are in the submodule (ADR 0030), which the copy reaches through the real one
  ln -s "$root/third_party" "$ws/third_party"
}
# the copy with <text> appended to <file>
append() { printf '%s\n' "$2" >> "$ws/$1"; }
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

# scripts/check/i18n.sh, on a copy of what it reads: it passes on the tree, and fails, with the right message, on each breach
i18n_fresh() {
  rm -rf "$ws"
  mkdir -p "$ws/docs"
  git ls-files -co --exclude-standard -z -- Cargo.toml scripts po crates packaging | tar --null -T - -cf - | tar -xf - -C "$ws"
  cp docs/glossary.md "$ws/docs/"
}
i18n() { sh "$ws/scripts/check/i18n.sh"; }
message=crates/core/src/text/message.rs
# edit <file> <sed expression>: the copy's file, changed
change() { sed -i "$2" "$ws/$1"; }
i18n_fresh
expect 'i18n: the tree holds it' ok 'untranslated' i18n
i18n_fresh
append crates/frontend-kde/qml/Main.qml 'Controls.Label { text: "Start now" }'
expect 'i18n: a word in a user-visible property of the QML' fail 'a string in a user-visible property' i18n
i18n_fresh
append crates/frontend-kde/qml/Main.qml 'QtObject { property var key: "two words" }'
expect 'i18n: a string that reads like words in the QML' fail 'a string that reads like words' i18n
i18n_fresh
append crates/frontend-kde/qml/Main.qml 'Controls.Label { text: qsTr("x") }'
expect 'i18n: a translation call in the QML' fail 'a translation call in QML' i18n
i18n_fresh
append crates/frontend-kde/qml/Main.qml 'Controls.Label { text: Words.appTitle; icon.name: "view-refresh" }'
expect 'i18n: a message and an icon name in the QML' ok '' i18n
blp=crates/frontend-gnome/ui/window.blp
i18n_fresh
append "$blp" 'Label { label: "Start now"; }'
expect 'i18n: a word in a user-visible property of a Blueprint file' fail 'a string in a user-visible property' i18n
i18n_fresh
append "$blp" 'Label { label: _("Start"); }'
expect 'i18n: a translation call in a Blueprint file' fail 'a translation call in Blueprint' i18n
i18n_fresh
append "$blp" 'Label { name: "two words"; }'
expect 'i18n: a string that reads like words in a Blueprint file' fail 'a string that reads like words' i18n
i18n_fresh
append "$blp" 'Image { name: "startIcon"; icon-name: "view-refresh-symbolic"; }'
expect 'i18n: a widget name and an icon name in a Blueprint file' ok '' i18n
i18n_fresh
append crates/core/src/lib.rs 'pub fn shown() -> &'"'"'static str { "Hello there my friend" }'
expect 'i18n: a sentence literal in the Rust' fail 'words for the user outside the text module' i18n
i18n_fresh
append crates/core/src/lib.rs '// i18n: not shown, a test of the check'
append crates/core/src/lib.rs 'pub fn shown() -> &'"'"'static str { "Hello there my friend" }'
expect 'i18n: a sentence literal marked as not shown' ok '' i18n
i18n_fresh
change "$message" 's/"_Restart"/"_Restart it"/'
expect 'i18n: a stale template' fail 'out of date' i18n
i18n_fresh
change po/pt_BR.po 's/porta {port}; escolha/porta; escolha/'
expect 'i18n: a translation that lost a placeholder' fail 'lost placeholders' i18n
i18n_fresh
change po/pt_BR.po 's/^msgstr "_Iniciar"/msgstr "Iniciar"/'
expect 'i18n: a translation that lost its mnemonic' fail 'lost its mnemonic' i18n
i18n_fresh
change po/pt_BR.po 's/porta {port}; escolha/porta {porta}; escolha/'
expect 'i18n: a translation with a placeholder the message lacks' fail 'placeholders the message lacks' i18n
i18n_fresh
change "$message" 's/"No preset can be read"/"No PRESET can be read"/'
expect 'i18n: a glossary term spelled otherwise' fail 'is spelled "Preset"' i18n
i18n_fresh
change po/pt_BR.po 's/^msgid "Never started"/msgid "Never began"/'
expect 'i18n: a translation of a message the template lacks' fail 'this message is used but not defined' i18n
i18n_fresh
printf '\n#~ msgid "Gone"\n#~ msgstr "Foi"\n' >> "$ws/po/pt_BR.po"
expect 'i18n: an obsolete entry' fail 'obsolete entries' i18n
i18n_fresh
change po/pt_BR.po 's/^"Language: pt_BR/"Language: pt/'
expect 'i18n: a header whose Language is not the file' fail 'the header'"'"'s Language is not pt_BR' i18n
i18n_fresh
change "$message" 's/tr("@title:window the name of the app", "Kanata")/tr("", "Kanata")/'
expect 'i18n: a message without a context' fail 'a message without a context' i18n
i18n_fresh
change "$message" 's/tr("@action:button start kanata", "_Start")/tr(CONTEXT, "_Start")/'
expect 'i18n: a message whose context is not a literal' fail 'takes its context and words as literals' i18n

# flatpak.sh: the manifest as it is, then a copy with one breach (FLATPAK_DIR)
fl=$tmp/flatpak
flatpak_check() { FLATPAK_DIR=$fl sh scripts/check/flatpak.sh; }
manifest=dev.marcosfarias.KanataGui.Kde.yml
fresh_flatpak() { rm -rf "$fl" && mkdir -p "$fl" && cp packaging/flatpak/*.yml "$fl/"; }
fresh_flatpak
expect 'flatpak: the tree passes' ok 'flatpak: ok' flatpak_check
fresh_flatpak
sed -i 's|^  - --share=network$|  - --share=network\n  - --talk-name=org.freedesktop.Flatpak|' "$fl/$manifest"
expect 'flatpak: a permission outside the ADRs' fail 'finish-arg --talk-name=org.freedesktop.Flatpak is not in the ADRs' flatpak_check
fresh_flatpak
sed -i 's|^  - --device=dri$|  - --filesystem=host|' "$fl/$manifest"
expect 'flatpak: a wide filesystem permission' fail 'finish-arg --filesystem=host is not in the ADRs' flatpak_check
fresh_flatpak
sed -i '/^  - --talk-name=org.kde.keyboard$/d' "$fl/$manifest"
expect 'flatpak: a permission the ADRs ask for, missing' fail 'finish-arg --talk-name=org.kde.keyboard is missing' flatpak_check
fresh_flatpak
sed -i 's|^separate-locales: false$|separate-locales: true|' "$fl/$manifest"
expect 'flatpak: locales split off' fail 'separate-locales is not false' flatpak_check
# the GNOME Flatpak is held to its own list: GNOME's runtime, and no KDE layout source
gnome_manifest=dev.marcosfarias.KanataGui.Gnome.yml
fresh_flatpak
sed -i 's|^  - --share=network$|  - --share=network\n  - --talk-name=org.kde.keyboard|' "$fl/$gnome_manifest"
expect 'flatpak: the KDE layout source in the GNOME Flatpak' fail 'finish-arg --talk-name=org.kde.keyboard is not in the ADRs' flatpak_check
fresh_flatpak
sed -i 's|^runtime: org.gnome.Platform$|runtime: org.kde.Platform|' "$fl/$gnome_manifest"
expect 'flatpak: the GNOME Flatpak on the KDE runtime' fail 'the runtime is not org.gnome.Platform' flatpak_check

# install.sh: the layout of packaging/install.manifest as it is, then a copy of the manifest with one breach, whose source may be a broken
# copy of a file in $tmp/files (stage.sh takes the copy from PACKAGE_MANIFEST)
layout() { sh scripts/check/install.sh; }
expect 'install: the tree passes' ok 'the install layout is clean' layout
mkdir -p "$tmp/files"
export PACKAGE_MANIFEST="$tmp/install.manifest"
# install_with <file> <sed script> [<the file's source as the manifest writes it>]: the copy of the manifest whose line installs the file
# from a copy of it that the sed script broke
install_with() {
  cp "$1" "$tmp/files/$(basename "$1")"
  sed -i "$2" "$tmp/files/$(basename "$1")"
  sed "s| ${3:-$1}$| $tmp/files/$(basename "$1")|" packaging/install.manifest > "$PACKAGE_MANIFEST"
  grep -q "$tmp/files/" "$PACKAGE_MANIFEST" || fail "install: no manifest line installs ${3:-$1}"
}
layout_desktop=packaging/kde/dev.marcosfarias.KanataGui.Kde.desktop
layout_desktop_src='{GEN}/{FRONTEND}/{APP_ID}.desktop'
layout_metainfo=packaging/kde/dev.marcosfarias.KanataGui.Kde.metainfo.xml
layout_metainfo_src='{GEN}/{FRONTEND}/{APP_ID}.metainfo.xml'
sed 's/^common   644 \([^ ]*kanata-SOURCE\).*/common 644 \1/' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a manifest line without its source' fail 'four fields wanted' layout
sed 's|packaging/common/uinput.rules|packaging/common/gone.rules|' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a source that is not there' fail 'no file packaging/common/gone.rules' layout
sed 's|^common   644 /usr/lib/sysusers.d/{NAME}.conf|common 644 usr/lib/sysusers.d/{NAME}.conf|' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: an installed path that is not absolute' fail 'is not an absolute path' layout
sed 's|^common   755 /usr/libexec|common   75 /usr/libexec|' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a mode that is not three octal digits' fail 'is not three octal digits' layout
sed 's|^common   644 /usr/lib/modules-load.d|shared   644 /usr/lib/modules-load.d|' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a package that is neither frontend nor common' fail 'no package shared' layout
sed 's|{GEN}/locale/|{GEN}/gone/|' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a source directory that is not there' fail 'no directory' layout
sed 's|/usr/lib/sysusers.d/{NAME}.conf|/usr/lib/sysusers.d/{NAMES}.conf|' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a name the manifest does not know' fail 'unknown name' layout
grep -v '^common   644 /usr/lib/udev/rules.d/' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a manifest without the udev rule' fail 'installs no /usr/lib/udev/rules.d/60-kanata-gui-uinput.rules' layout
install_with "$layout_desktop" 's/^Type=Application$/Type=Program/' "$layout_desktop_src"
expect 'install: a desktop file desktop-file-validate refuses' fail 'desktop-file-validate' layout
install_with "$layout_desktop" 's/^Icon=.*/Icon=kanata/' "$layout_desktop_src"
expect 'install: a desktop file that names another icon' fail 'does not name the icon' layout
install_with "$layout_metainfo" 's|<id>.*</id>|<id>dev.marcosfarias.KanataGui.Other</id>|' "$layout_metainfo_src"
expect 'install: a metainfo with another id' fail 'appstreamcli validate-tree' layout
install_with "$layout_metainfo" '/<url type="homepage">/d' "$layout_metainfo_src"
expect 'install: a metainfo appstreamcli warns on' fail 'url-homepage-missing' layout
install_with packaging/common/uinput.rules 's/", GROUP=/" GROUP=/'
expect 'install: a udev rule udevadm verify refuses' fail 'udevadm verify' layout
install_with packaging/common/sysusers.conf 's/^g uinput - -$/g uinput name/'
expect 'install: a sysusers entry systemd-sysusers refuses' fail 'systemd-sysusers' layout
install_with packaging/common/modules-load.conf 's/^uinput$/uinput evdev/'
expect 'install: a modules-load line that is not a module name' fail 'not a module name' layout
layout_policy=packaging/common/dev.marcosfarias.KanataGui.policy
layout_policy_src='{GEN}/common/dev.marcosfarias.KanataGui.policy'
install_with "$layout_policy" '' "$layout_policy_src"
expect "install: a polkit policy without the catalog's translation" fail 'has no description in pt_BR' layout
install_with "$layout_policy" 's|</policyconfig>|<policyconfig>|' "$layout_policy_src"
expect 'install: a polkit policy that is not well formed' fail 'xmllint' layout
install_with "$layout_policy" 's|<vendor>|<vendr>|; s|</vendor>|</vendr>|' "$layout_policy_src"
expect "install: a polkit policy with an element polkit's DTD does not have" fail 'xmllint --dtdvalid' layout
install_with "$layout_policy" 's|<allow_active>auth_admin<|<allow_active>yes<|' "$layout_policy_src"
expect 'install: a polkit action the active session runs without a password' fail "allow_active 'yes'" layout
install_with "$layout_policy" 's|<allow_inactive>auth_admin<|<allow_inactive>auth_admin_keep<|' "$layout_policy_src"
expect 'install: a polkit action that keeps the authentication' fail "allow_inactive 'auth_admin_keep'" layout
install_with "$layout_policy" 's|</defaults>|</defaults><defaults><allow_any>auth_admin</allow_any><allow_inactive>auth_admin</allow_inactive><allow_active>yes</allow_active></defaults>|' "$layout_policy_src"
expect 'install: a polkit action with a second defaults that overrides the first' fail 'xmllint --dtdvalid' layout
install_with "$layout_policy" 's|</action>|<annotate key="org.freedesktop.policykit.exec.path">/usr/libexec/kanata-gui/kanata</annotate></action>|' "$layout_policy_src"
expect 'install: a polkit action with a second program to run' fail 'not exactly one org.freedesktop.policykit.exec.path' layout
install_with "$layout_policy" 's|kanata-gui-setup</annotate>|kanata</annotate>|' "$layout_policy_src"
expect 'install: the setup action bound to another program the package installs' fail 'not /usr/libexec/kanata-gui/kanata-gui-setup' layout
sed 's|^common   755 \(/usr/libexec/{NAME}/{NAME}-setup\)|common   775 \1|' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a setup helper its group may write' fail 'not 755' layout
install_with "$layout_policy" 's|<message>.*</message>|<message> </message>|' "$layout_policy_src"
expect 'install: a polkit action without a message' fail 'has no message' layout
install_with "$layout_policy" 's|kanata-gui-setup</annotate>|kanata-gui-helper</annotate>|' "$layout_policy_src"
expect 'install: a polkit action that runs a program the package does not install' fail 'does not install' layout
install_with "$layout_policy" 's|KanataGui.setup"|KanataGui.other"|' "$layout_policy_src"
expect 'install: a policy without the setup action' fail 'holds no action dev.marcosfarias.KanataGui.setup' layout
grep -v 'polkit-1/actions/' packaging/install.manifest > "$PACKAGE_MANIFEST"
expect 'install: a manifest without the polkit policy' fail 'installs no /usr/share/polkit-1/actions/dev.marcosfarias.KanataGui.policy' layout
unset PACKAGE_MANIFEST

# the CI image's build context (scripts/ci/image.sh --check), in a copy of the files image.sh reads
mkdir -p "$tmp/img/scripts/ci" "$tmp/img/containers"
cp scripts/ci/image.sh "$tmp/img/scripts/ci/"
cp Cargo.toml "$tmp/img/"
cp containers/ci.Containerfile "$tmp/img/containers/"
expect 'image: the Containerfile copies nothing from the build context' ok '' sh "$tmp/img/scripts/ci/image.sh" --check
echo 'COPY x /x' >> "$tmp/img/containers/ci.Containerfile"
expect 'image: a COPY from the build context' fail 'copies from the build context' sh "$tmp/img/scripts/ci/image.sh" --check

expect 'release: the next tag' ok 'tag.test: ok' sh scripts/release/tag.test.sh
expect 'release: the approved tag' ok 'from-github.test: ok' sh scripts/release/from-github.test.sh
expect 'ci: the foreign matrix' ok 'foreign-matrix.test: ok' sh scripts/ci/foreign-matrix.test.sh

[ "$fails" = 0 ] || { echo "$fails script checks failed" >&2; exit 1; }
echo "script checks passed"
