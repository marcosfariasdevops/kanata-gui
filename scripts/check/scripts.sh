#!/bin/sh
# Tests of the checks in scripts/check that CI runs without a build: boundary.sh, i18n.sh, install.sh and scripts/ci/image.sh --check pass on the tree, and fails, with the right
# message, on a copy of the tree with one breach injected, one kind at a time; and scripts/release/foreign-matrix.test.sh, tag.test.sh, release-on.sh, and scripts/ci/status.sh and merge.sh (against a fake GitHub and Forgejo). Run it in the dev box:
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
  'a sleep|pub fn f() { sleep(d); }|a timer'; do
  what=${row%%|*}
  rest=${row#*|}
  line=${rest%|*}
  text=${rest##*|}
  fresh
  append "$fe" "$line"
  expect "boundary: $what in a frontend" fail "$text" boundary
done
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

# the CI images' tags, in a copy of the files image.sh reads
mkdir -p "$tmp/img/scripts/ci" "$tmp/img/.forgejo/workflows"
cp scripts/ci/image.sh "$tmp/img/scripts/ci/"
cp Cargo.toml "$tmp/img/"
cp .forgejo/ci.Containerfile "$tmp/img/.forgejo/"
cp .forgejo/workflows/*.yml "$tmp/img/.forgejo/workflows/"
expect 'image: the workflows carry the Containerfile hash' ok '' sh "$tmp/img/scripts/ci/image.sh" --check
echo 'RUN true' >> "$tmp/img/.forgejo/ci.Containerfile"
expect 'image: a changed Containerfile' fail 'Run sh scripts/ci/image.sh --pin' sh "$tmp/img/scripts/ci/image.sh" --check
sh "$tmp/img/scripts/ci/image.sh" --pin
expect 'image: --pin writes the new tag' ok '' sh "$tmp/img/scripts/ci/image.sh" --check
echo 'COPY x /x' >> "$tmp/img/.forgejo/ci.Containerfile"
expect 'image: a COPY from the build context' fail 'copies from the build context' sh "$tmp/img/scripts/ci/image.sh" --check

expect 'release: the foreign-architecture matrix' ok '' sh scripts/release/foreign-matrix.test.sh
expect 'release: the next tag' ok 'tag.test: ok' sh scripts/release/tag.test.sh
# the switch of where a tag's release builds (scripts/release/release-on.sh), on a copy holding the script and a package.env
on=$tmp/release-on
mkdir -p "$on/scripts/release" "$on/packaging"
cp scripts/release/release-on.sh "$on/scripts/release/"
printf 'RELEASE_ON=github\n' > "$on/packaging/package.env"
expect 'release-on: the chosen forge builds' ok 'true' sh "$on/scripts/release/release-on.sh" github
expect 'release-on: the other forge skips' ok 'false' sh "$on/scripts/release/release-on.sh" forgejo
expect 'release-on: an unknown forge' fail 'usage' sh "$on/scripts/release/release-on.sh" gitlab
: > "$on/packaging/package.env"
expect 'release-on: a tag from before the switch released on Forgejo' ok 'true' sh "$on/scripts/release/release-on.sh" forgejo
printf 'RELEASE_ON=gitlab\n' > "$on/packaging/package.env"
expect 'release-on: an unknown RELEASE_ON' fail "is 'gitlab', not github or forgejo" sh "$on/scripts/release/release-on.sh" github
expect 'release-on: the tree names a forge' ok '' sh scripts/release/release-on.sh github
expect 'status: a commit that is not a hash' fail 'usage' sh scripts/ci/status.sh 'HEAD;x'
# GitHub's answers to scripts/ci/status.sh, from a curl on PATH that prints $FAKE_RUN for the runs (one ci.yml run and a run of
# another workflow), the jobs (check concluding $FAKE_CHECK, failure by default, kde success) and a line for a log; GH_TOKEN keeps gh out
fake=$tmp/fake-curl
mkdir -p "$fake"
cat > "$fake/curl" <<'EOF'
#!/bin/sh
for url; do :; done
case $url in
  *head_sha=*) printf '{"workflow_runs":[%s,{"path":".github/workflows/release.yml","status":"completed","conclusion":"success","id":9,"run_number":9,"run_attempt":1}]}' "$FAKE_RUN" ;;
  */logs) echo "the failing line" ;;
  */jobs\?*) printf '{"jobs":[{"id":5,"html_url":"https://x/job/5","name":"check","conclusion":"%s"},{"id":6,"html_url":"u","name":"kde","conclusion":"success"}]}' "${FAKE_CHECK:-failure}" ;;
esac
EOF
chmod +x "$fake/curl"
run() { printf '{"path":".github/workflows/ci.yml","status":"%s","conclusion":%s,"id":7,"run_number":7,"run_attempt":1}' "$1" "$2"; }
sha=0123456789abcdef0123456789abcdef01234567
expect 'status: a green run' ok 'success' env PATH="$fake:$PATH" GH_TOKEN=x FAKE_CHECK=success FAKE_RUN="$(run completed '"success"')" sh scripts/ci/status.sh "$sha"
expect 'status: a failed run names the job and its log' fail 'the failing line' env PATH="$fake:$PATH" GH_TOKEN=x FAKE_RUN="$(run completed '"failure"')" sh scripts/ci/status.sh "$sha"
expect 'status: a green run whose jobs were skipped fails' fail 'did not both run and pass' env PATH="$fake:$PATH" GH_TOKEN=x FAKE_CHECK=skipped FAKE_RUN="$(run completed '"success"')" sh scripts/ci/status.sh "$sha"
expect 'status: a cancelled run fails' fail 'failure' env PATH="$fake:$PATH" GH_TOKEN=x FAKE_RUN="$(run completed '"cancelled"')" sh scripts/ci/status.sh "$sha"
expect 'status: a running run is pending' fail 'pending' env PATH="$fake:$PATH" GH_TOKEN=x FAKE_RUN="$(run in_progress null)" sh scripts/ci/status.sh "$sha"
expect 'status: --wait 0 gives up at once' fail 'pending' env PATH="$fake:$PATH" GH_TOKEN=x FAKE_RUN="$(run queued null)" sh scripts/ci/status.sh --wait 0 "$sha"
expect 'status: no run of ci.yml is pending' fail 'pending' env PATH="$fake:$PATH" GH_TOKEN=x FAKE_RUN="$(run completed '"success"' | sed 's/ci.yml/other.yml/')" sh scripts/ci/status.sh "$sha"
# scripts/ci/merge.sh against a tea on PATH that answers for pull request 4 (open at $sha, merged once the merge was posted, which
# it records in $merged) and the fake GitHub above
cat > "$fake/tea" <<'EOF'
#!/bin/sh
case $* in
  *-X\ POST*) echo "$*" > "$FAKE_MERGED" ;;
  *) [ -f "$FAKE_MERGED" ] && m=true || m=false
     printf '{"state":"open","merged":%s,"head":{"sha":"0123456789abcdef0123456789abcdef01234567"}}' "$m" ;;
esac
EOF
chmod +x "$fake/tea"
merged=$tmp/merged
expect 'merge: green on GitHub merges, naming the head' ok "merged #4 at $sha" env PATH="$fake:$PATH" GH_TOKEN=x FAKE_CHECK=success FAKE_MERGED="$merged" FAKE_RUN="$(run completed '"success"')" sh scripts/ci/merge.sh 4
expect 'merge: the merge names the head' ok "\"head_commit_id\":\"$sha\"" cat "$merged"
rm -f "$merged"
expect 'merge: red on GitHub refuses' fail 'not merging #4' env PATH="$fake:$PATH" GH_TOKEN=x FAKE_MERGED="$merged" FAKE_RUN="$(run completed '"failure"')" sh scripts/ci/merge.sh 4
expect 'merge: pending on GitHub refuses' fail 'not merging #4' env PATH="$fake:$PATH" GH_TOKEN=x FAKE_MERGED="$merged" FAKE_RUN="$(run in_progress null)" sh scripts/ci/merge.sh 4
expect 'merge: nothing posted while not green' fail '' test -f "$merged"
expect 'merge: a pull request that is not a number' fail 'usage' sh scripts/ci/merge.sh 'x;y'

[ "$fails" = 0 ] || { echo "$fails script checks failed" >&2; exit 1; }
echo "script checks passed"
