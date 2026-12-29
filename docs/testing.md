# Testing

The gate is `scripts/check/rust.sh`, run by CI in three images built from `containers/ci.Containerfile`: `base` (no Qt, no KDE, no GTK; `rust.sh shared` checks every crate but the toolkit frontends), `kde` (the base with Qt and Kirigami; `rust.sh kde` checks the KDE frontend, runs its [smoke test](#the-smoke-test), `qmlformat` and `qmllint`) and `gnome` (the base with GTK 4, libadwaita, blueprint-compiler and Xvfb; `rust.sh gnome` runs `scripts/check/blueprint.sh`, which fails on a Blueprint file that `blueprint-compiler format` would change or that compiles with a warning, then checks the GNOME frontend and runs its smoke test). Each scope runs fmt, clippy, the tests and `cargo doc` with warnings as errors (a broken or private intra-doc link fails). In CI the `check` job runs the shared crates' tests once, under coverage: `scripts/check/coverage.sh` (`rust.sh shared` with `NO_TESTS=1` before it) fails when a test fails or the line coverage of `crates/core` falls below its floor (90%, the measured 92.8% less about three points; raise it as coverage grows, never lower it to pass), then runs the doctests. Run it in the box with `sh scripts/dev/box sh scripts/check/coverage.sh`. The `check` job also runs `scripts/check/lint.sh` (the repo's own files: shell scripts, workflows, the Containerfile, spelling; actionlint and zizmor with their defaults, codespell with `.codespellrc`), `scripts/check/boundary.sh` ([frontends](frontends.md)), `scripts/check/i18n.sh` (below), `scripts/check/install.sh` (the install layout, [Packages](#packages)), `scripts/check/scripts.sh`, their breach-injection tests, `scripts/check/reuse.sh` (every tracked file's licence, from `REUSE.toml`) and `cargo deny --locked check` (`deny.toml`: advisories, licences and sources of the crates; `.github/workflows/schedule.yml` checks the advisories again every day). The dev box's image has both; run the whole gate there with `sh scripts/dev/box sh scripts/check/rust.sh` (no scope). Every tool runs with its full rule set and the tree holds zero findings.

CI is `.github/workflows/ci.yml` ([ADR 0019](adr/0019-github-only.md)). It runs on every pull request into `dev` or `master`, on GitHub's merge of the pull request into its base, and again on each push to `dev` or `master` (a merge), whose run fills the cache the next pull requests start from. Its `check` and `kde` jobs are the checks branch protection requires on both branches; the `gnome` job ([ADR 0031](adr/0031-gnome-frontend-stack.md)) runs beside them and is not required yet. They run in the `base`, `kde` and `gnome` stages of `containers/ci.Containerfile`, which its `image` job builds once per tag (the file's hash) and pushes to `ghcr.io/<repository>/ci-<stage>:<tag>`; the crates and the build (and, in the `kde` job, ccache's objects of the bridge's C++) are kept in GitHub's cache per job, image and lockfile, written only by a push to `dev` and read by the pull requests into it ([ADR 0021](adr/0021-ci-caches-written-by-dev.md)). A newer push of a pull request cancels its running run. `scripts/ci/changes.sh` decides what a pull request builds: a change to the documentation alone (`docs/` and Markdown files) builds nothing, and the `check` job runs only the checks that read it (commits, secrets, lint, docs, i18n); a change to one frontend's crate alone skips the other frontend jobs' build. Every job still runs and reports, so its check can be required. Follow a pull request's checks with `gh pr checks <pr> --watch`, and read a failed job's log with `gh run view <run> --log-failed`.

### CI on a machine of your own
GitHub's hosted runners are the default. To run the jobs on a machine of your own, register it as a GitHub self-hosted runner (the repository's Settings, Actions, Runners; Linux, with Docker or Podman's Docker socket for the job containers and podman for the release builds) and point the jobs' `runs-on` at its labels in a pull request. Nothing else changes: the jobs pull the same images. On a public repository a self-hosted runner runs whatever a pull request's workflow says, so keep GitHub's approval for outside contributors' runs on. Without any runner, `scripts/dev/box` runs every check and `scripts/package/run.sh`, `smoke.sh` and `repro.sh` every release build by hand ([Packages](#packages)).

| You are testing | Write | Where |
|---|---|---|
| Logic: parsing the tool's output or config, the model, decisions | A unit test (`#[cfg(test)] mod tests`) | next to the code in `crates/core` |
| Calling the tool (a command, D-Bus, a socket) | A test against a fake that behaves like the tool, behind a trait `core` owns; for D-Bus, the fake is an object on a private `dbus-daemon` (`crates/core/src/service/dbus/tests.rs`) | `crates/core` |
| What the session does over time: kanata's state, the link, the window's orders | A test that starts the `Session` on core's fakes (its `fake` feature) and runs the UI thread itself | `crates/session/src/tests.rs` |
| A feature, from start-up to quit, as a frontend shows it | A scenario: the headless frontend drives the session on the fakes of the session's `fake` feature | `crates/frontend-headless/tests/scenario` |
| The words the user reads | A test of the `Message` in `crates/core/src/text/tests.rs` (English, placeholders, plurals); a translated language in a test binary of its own (`crates/core/tests/text_pt_br.rs`), since the locale is the process's | `crates/core` |
| A bridge | Nothing beyond the session's and `core`'s tests while it only converts and forwards; if it holds logic, move the logic to the session or `core` | |
| The QML of the KDE frontend | A step of the smoke test, which runs the window offscreen on the session's fakes and fails on any Qt critical or fatal message and any warning not on its documented upstream list (`KNOWN`, each with why and reported in the log); `qmllint` catches type and import errors before it. What the window shows is the session's and a scenario's to test, not the smoke test's | `crates/frontend-kde/tests/smoke.rs` |
| The Blueprint and widgets of the GNOME frontend | `scripts/check/blueprint.sh` (format, and a compile against the installed GTK and libadwaita), then a step per window and dialog of its smoke test under Xvfb with the cairo renderer, which fails on a GTK warning or critical not on its list (`KNOWN`) and on a visible control without an accessible name | `crates/frontend-gnome/tests/smoke/main.rs` |

No mocking libraries: write a fake that behaves like the real thing.

## Text
Every word the UI shows is a `Message` ([ADR 0011](adr/0011-user-facing-text-in-core.md), [glossary](glossary.md)). Adding one: a variant and its `tr`/`trn` arm in `crates/core/src/text/message.rs`, then `sh scripts/dev/box sh scripts/i18n/extract.sh` (it refreshes `po/kanata-gui.pot`, merges it into each `po/<lang>.po` and rewrites the KDE frontend's `words.rs`), then the translation in `po/pt_BR.po`. `scripts/check/i18n.sh` fails CI on a stale template, a translation that lost a placeholder or its mnemonic, a message without a context, a term spelled otherwise than the glossary, and words in QML or Blueprint (a translation call, or a string in a property a user sees) or a sentence literal in Rust outside the text module (`// i18n: not shown, <why>` marks a literal that is not shown). The test binary of Portuguese compiles `po/pt_BR.po` with `msgfmt` and needs the locale `pt_BR.UTF-8`, which the image has.

To see on screen what comes from the catalog, run the app in a pseudo-language, every message in accented letters between `⟦` and `⟧`; whatever shows without them is not from the catalog:

```sh
sh scripts/dev/box sh scripts/i18n/pseudo.sh
sh scripts/dev/box env LANGUAGE=qps KANATA_GUI_LOCALEDIR=$PWD/target/pseudo-locale cargo run -p kanata-gui-kde
```

The toolbox passes none of the host's variables on, so `LANGUAGE` and `KANATA_GUI_LOCALEDIR` go through `env` inside it; glibc ignores `LANGUAGE` while the locale is `C` or `POSIX`. The app reads `<lang>/LC_MESSAGES/kanata-gui.mo` under `$KANATA_GUI_LOCALEDIR`, or under `/usr/share/kanata-gui/locale` where the package installs it. `LANGUAGE=pt_BR` (through `env` too) shows Portuguese once `po/pt_BR.po` is compiled to a directory in the same layout (`msgfmt -o <dir>/pt_BR/LC_MESSAGES/kanata-gui.mo po/pt_BR.po`) and the host has the locale.

## Scenarios
Every feature adds its scenario to `crates/frontend-headless/tests/scenario` before a frontend shows it: one test binary (`main.rs` and a module per area) in which the headless frontend, with no toolkit, drives the session from start-up to quit. Assert on typed values, never on string keys. A frontend that cannot do what a scenario does shows the session's contract is incomplete; fix the session.

## kanata's input simulator
The image also holds `kanata_simulated_input`, upstream's simulator, built from the same tag as kanata (`containers/ci.Containerfile`). It runs a config against a script of key events (`d:j t:50 u:j`) with no device and prints a table whose `Σout` row is what kanata would send. `crates/core/tests/kanata_check.rs` runs a generated config through it to show what an action does, beside the `--check` that shows kanata accepts it: a tap-hold's tap and hold, for each variant (the opposite-hand ones by the hand of the next key, which the layout's halves give, and a prior-idle time that makes a roll a tap), a tap-dance's key for each count of taps, a caps-word shifting the letters until a space, its timeout or (with the toggle) a second press ends it, and a one-shot's modifier or layer reaching the next key only, within its timeout, the keys of a macro in order with its delays, and a chord's action when its keys are pressed together within its timeout while each key types itself when pressed apart or too late (every chord, with each release behaviour and its layers, passes `--check` on every layout), and a leader sequence's action after the leader key while its keys type themselves without it (every sequence, with each input mode, passes `--check` on every layout); the Unicode and mouse actions pass `--check` only, with the limits of their values and every layout, since the simulator does not show what the desktop would do with them (the manual checks under Plasma Wayland are listed in the pull request that added them). The preset templates (`crates/core/src/templates.rs`) are tested there too: each passes `--check` on every layout, and the simulator shows Caps as Esc on a tap and Ctrl on a hold, each key of the home row as its letter on a tap and its modifier on a hold, the arrows on H J K L while Caps Lock is held, Caps Lock and Esc swapped, a caps-word that ends with the word, a one-shot Shift, and the keys of the space and the numbers layers, whose Space and Tab still type themselves on a tap.

## Device names
A keyboard's name comes from the system and is untrusted when the app writes it into a config (#31, `linux-dev-names-exclude`). `crates/core/src/devices.rs` writes each as one string of kanata's own syntax, which has no escapes: a plain quoted string, or a raw string `r#"..."#` for a name with a quote, and never a name that no string can hold (a control character, `"#`). `crates/core/tests/kanata_check.rs` runs hostile names through `--check` (a name that closes the string and adds an option would fail it), and shows that the same names in a plain string would; `crates/core/src/apply/defcfg.rs` reads the strings as kanata's lexer does, so a changed name is a restart.

## Raw defcfg options
The preset settings page has a raw list of option and value for any `defcfg` option without a control of its own (#48). `crates/core/src/defcfg_options.rs` refuses the options the generator owns, `danger-*` and a value that is not one atom or one balanced list, so no entry can end the `defcfg` and add to the config; whether kanata takes the rest is for `--check` to say when the change is applied, and a refusal there keeps the old config. `crates/core/tests/kanata_check.rs` runs each named option and a raw one through `--check`, and shows it rejecting an unknown option; the scenario `preset_settings.rs` does the same through the session with a fake binary whose `--check` fails on an option named `no-such-option`.

## A preset per keyboard
Each instance of the unit ([ADR 0029](adr/0029-a-preset-per-keyboard.md)) is the template `kanata-gui-kanata@.service` plus the instance's `port.conf` drop-in. Core's `FakeSystemd` reads them as systemd does: an instance of a loaded template is there on demand, its text is the template's followed by its drop-ins, and a `daemon-reload` loads an instance that has a drop-in directory. `crates/core/src/service/migrate.rs` tests the move from the single unit of an older app step by step, a crash between steps included, and a failed start of the new instance that starts the old unit again. The scenario `keyboards.rs` runs two instances on two presets: a claim restarts the default instance without the keyboard and starts the keyboard's own; a switch of the keyboard's preset shows its instance and runs on it alone, on trial, leaving the default's config as it was, and a revert puts its preset and config back; nothing else is claimed, released or given a new port while it is on trial; a second claim of one name is refused and a release gives the keyboard back; Stop, Start and the start at login act on both instances, and the undo takes both out; a claim whose kanata does not start is released again; the default port cannot be a keyboard's; a text preset cannot run on the default instance while a keyboard is claimed; and the start-up moves the old unit and takes out an instance with no claim. `crates/core/src/apply/defcfg.rs` checks that no two configs read one keyboard, which every write of a config holds to.

Real kanata on two keyboards is a manual check, on the host with two keyboards plugged in: give one a preset of its own in the settings, pick another preset for it, and see each keyboard type its own preset; `systemctl --user list-units 'kanata-gui-kanata@*'` shows both instances. Then take the preset away, and see the keyboard type the active preset again and the instance gone.

## Running kanata for real
The tests drive fakes; real kanata cannot run in the dev box (no uinput, no input devices, and the unit runs under the host's systemd). `crates/core/examples/activate.rs` runs the whole path on the host: it activates the active preset (the default one in an empty store), then prints every layer kanata reports until Ctrl+C. Once per machine, give your user uinput access by hand as upstream describes ([setup-linux.md at the pinned tag](https://github.com/jtroo/kanata/blob/v1.12.0/docs/setup-linux.md), then log out and back in) and put the image's kanata on your `PATH`:

```sh
sh scripts/dev/box install -D -m 755 /usr/local/bin/kanata "$HOME/.local/bin/kanata"
```

Then build the example in the box and run it on the host, with the layout of your keyboard (`ansi`, `iso` or `abnt2`) and optionally a preset name:

```sh
sh scripts/dev/box cargo build -p kanata-gui-core --example activate
target/debug/examples/activate iso
systemctl --user stop 'kanata-gui-kanata@*.service'
```

The keyboard should type as before (the default preset passes every key through) while kanata holds it. The files it leaves are the app's: presets in `~/.config/kanata-gui/presets`, `~/.local/state/kanata-gui/active@default.kbd` and the unit's template with its instances' drop-ins in `~/.config/systemd/user`.

## The smoke test
`crates/frontend-kde/tests/smoke.rs` (`cargo test -p kanata-gui-kde --test smoke`) starts itself again with `QT_QPA_PLATFORM=offscreen`, runs the window on the fake world of the session's `fake` feature and presses its actions by their `objectName`: the notice of a kanata used in place of the bundled one, the first-run checks the window opens on (run again, the guessed layout kept, on to the main page), kanata not there, started, stopped, a start that fails and a unit that failed with its journal, every physical layout, the settings page (a port set, put back to the default and one another program listens on, refused; a keyboard given a preset of its own, its kanata shown on the keyboard page by the selector, and given back), the text editor of a new text preset (opened, its text checked and saved, closed with Esc), a .kbd imported as a text preset, the Setup page with its menu and undo question, the About page, the key edit panel opened on a key focused with Tab and Enter alone, an output key searched and picked, then reset, a key set from it and applied on trial then kept, another discarded, and the Quit question with a change that is not applied, then quits through the event loop as `main` does, on the threaded render loop of a desktop session. On each of the app's pages and dialogs it also asks Qt's accessibility for every visible control (a button, a field, a box, a key of the keyboard view) and fails on one a screen reader would find without a name, its own or a label's (`App::unnamed_controls`); Kirigami's About page is Kirigami's and not checked. Then it reads what Qt logged. A QML file that fails to load, a warning not on `KNOWN` or an exit code other than 0 (a crash in Qt's teardown, #158) fails it; a new page or dialog adds its step, and an action it presses gets an `objectName`. A warning of Kirigami's own goes on `KNOWN` with why it is not the app's, never one of the app's.

`crates/frontend-gnome/tests/smoke/main.rs` (`cargo test -p kanata-gui-gnome --test smoke`) is the GNOME frontend's, with the same steps ([ADR 0031](adr/0031-gnome-frontend-stack.md)): it starts itself again under `xvfb-run` with `GDK_BACKEND=x11`, `GSK_RENDERER=cairo` and `GTK_A11Y=test`, so it needs no GPU and no Wayland compositor, and presses the actions by their widget names (the KDE frontend's `objectName`s) or by their `app.`/`win.` action names. On each page and dialog it asks GTK's accessibility for every visible control and fails on one without a name, its own, a label's or its preferences row's title. It fails on a GTK warning or critical not on its `KNOWN` list (each with why it is GTK's or libadwaita's own) and on an exit code other than 0. A fault of GTK's Wayland backend is outside it.

## Desktop accessibility

Run this walkthrough in a Plasma Wayland session with a disposable preset. Use Tab and Shift+Tab to move focus, the arrow keys inside groups, and Enter or Space to activate a control. Use Escape to leave a menu or dismiss a dialog. Check that focus is visible and returns to the originating control when a dialog closes.

1. Start with the first-run checks. Reach each check, run the checks again, and advance to the keyboard page.
2. Open the navigation drawer and visit each page. On the keyboard page, change layers, move between keycaps with the arrow keys, open the focused key's editor, make a change, and return focus to the keyboard.
3. Apply the change on trial and revert it. Apply it again and keep it. Confirm that both actions can be reached before the countdown expires.
4. In Settings, reach each field and change the port in the test profile, then restore it. Visit Setup, open its menu, and cancel the undo confirmation. Open and dismiss About. Make one more pending change and confirm that the Quit prompt is reachable and can be cancelled.
5. Repeat with Orca and confirm that keycaps announce both the key and its action. Verify that fields announce their visible labels, including the port field. Check that the banners, countdown and confirmation dialogs are announced.
6. Repeat with a high-contrast colour scheme, text at 200%, and a right-to-left desktop locale. Check for clipped or unreachable controls and for mirrored forms and toolbar controls. The physical keyboard layout should retain its key positions.

To check window activation, open Kanata GUI, focus another window, and start Kanata GUI again from the desktop launcher. On Plasma Wayland, the existing Kanata GUI window should take keyboard focus and accept Tab immediately. Record the Plasma and Qt versions and whether focus transferred or the taskbar only showed an attention indicator.

## Fuzzing
The parsers of input the app does not control have cargo-fuzz targets in `fuzz/fuzz_targets`: `tcp_line` (a line from kanata's TCP server, `kanata::tcp::protocol::parse`), `preset` (a preset file's bytes, `store::parse_app`) and `import` (a file the user imports as a preset, `transfer::parse`: the same parser, the size limit and the generator's checks, and `transfer::parse_kbd` for a .kbd). `.github/workflows/schedule.yml` runs each for two minutes every day from the seeds in `fuzz/corpus/<target>/seed-*`. cargo-fuzz needs a nightly toolchain, which the image does not carry, so `scripts/fuzz/run.sh` installs rustup, the nightly and cargo-fuzz in a cache directory of its own the first time:

```sh
sh scripts/dev/box sh scripts/fuzz/run.sh 60          # every target, 60 s each
sh scripts/dev/box sh scripts/fuzz/run.sh 300 preset  # one target
```

A crash leaves its input in `fuzz/artifacts/<target>/` (not versioned): turn it into a regression test in `crates/core`, then fix the parser.

## Hunting a bug
1. Reproduce it in a failing test in `crates/core`.
2. Fix the code until it passes, and keep the test.

## Kanata TCP fixtures
`crates/core/tests/fixtures/tcp/*.jsonl` are the lines of kanata's TCP protocol that the fake kanata (`crates/core/src/kanata/tcp/fake.rs`) replays and the client's messages are compared with. They are serialised from upstream's own `tcp_protocol` types at the pinned tag, not captured from a running binary: real kanata cannot run in the dev box (no uinput, no input devices). The generator is a separate package, outside the workspace, because a path dependency on the submodule from `crates/core` would make every build need it. It is not part of CI. After moving the pin ([upstream kanata](kanata.md)), regenerate the fixtures and review the diff:

```sh
M=crates/core/tests/fixtures/tcp/generate/Cargo.toml
sh scripts/dev/box cargo run -q --manifest-path $M --locked --target-dir target/fixtures -- crates/core/tests/fixtures/tcp
```

Format and lint the generator with the same rules as the workspace:

```sh
sh scripts/dev/box cargo fmt --manifest-path $M
sh scripts/dev/box cargo clippy --manifest-path $M --locked --target-dir target/fixtures -- -D warnings -W clippy::pedantic
```

### Optional Union smoke check

With Union installed in the Fedora development box, exercise the same fake-session window and check that Union is active:

```sh
sh scripts/dev/box env KANATA_GUI_SMOKE_STYLE=org.kde.union KANATA_GUI_SMOKE_EXPECT_STYLE=org.kde.union cargo test -p kanata-gui-kde --test smoke
```

In a box without Union but with the desktop style, repeat with `KANATA_GUI_SMOKE_EXPECT_STYLE=org.kde.desktop`; without either KDE style, expect `Basic`. For Union, the child sets the KDE session name required by the offscreen Union platform plugin. The normal smoke check still uses its isolated default style. For an explicit Breeze smoke in the same Fedora box as Union, install `kf6-sonnet-hunspell` and `hunspell-en-US` (the spellchecking plugin and dictionary are optional desktop components, not Kanata's runtime dependencies), and set `XDG_CURRENT_DESKTOP=KDE` along with the explicit style and expectation. Union 6.8.4 also emits an upstream ItemDelegate warning [fixed by KDE](https://github.com/KDE/union/commit/caf5829892b8cfb12eb45a0f72c8f8570f15c5aa); only that exact warning is in the smoke test's known list. The fallback policy also has compile-time checks in `crates/frontend-kde/src/platform.cpp`.

The smoke tests print each documented upstream warning and fail every other warning and every critical or fatal Qt message. Set `KANATA_GUI_SMOKE_STRICT_WARNINGS=1` to fail on **all** Qt warnings, including the listed upstream/toolkit warnings. This mode cannot pass on a toolkit release that still emits them; it is for checking whether the upstream exceptions can be removed. Informational logs and the fake session's intentionally exercised application errors are not Qt warnings.

## Screenshots
`sh scripts/dev/box sh scripts/dev/screenshots.sh` takes the main pages' screenshots into `docs/screenshots/` ([ADR 0028](adr/0028-screenshots-in-the-tree.md)): `crates/frontend-kde/examples/screenshots.rs` runs the window offscreen on the session's fakes, as the smoke test does, with a fixed language and scale in the Breeze style ([ADR 0035](adr/0035-screenshots-in-breeze.md)), and writes the Setup page, the Keyboard page, the key edit panel, the keep-or-revert prompt and the Presets page as PNG files. The metainfo's `<screenshots>` point at these files on `master`. Run it again and commit the files when a page's look changes.

To compare Union against the same fixture, install Fedora's `plasma-union`, `xorg-x11-server-Xvfb` and `xorg-x11-xauth` in a disposable copy of the development box. The optional X11 captures exercise Union with a real window and use Qt's threaded renderer; the committed Breeze baseline still uses offscreen. Write alternate captures outside the committed baseline:

```sh
sh scripts/dev/box sh scripts/dev/screenshots.sh target/screenshots-breeze
sh scripts/dev/box env KANATA_GUI_SCREENSHOT_STYLE=org.kde.union KANATA_GUI_SCREENSHOT_PLATFORM=xcb xvfb-run -a sh scripts/dev/screenshots.sh target/screenshots-union
sh scripts/dev/box env KANATA_GUI_SCREENSHOT_STYLE=org.kde.union KANATA_GUI_SCREENSHOT_PLATFORM=xcb KANATA_GUI_SCREENSHOT_SCHEME=dark xvfb-run -a sh scripts/dev/screenshots.sh target/screenshots-union-dark
```

The dark fixture reads the installed Breeze Dark colors into a disposable configuration directory. Compare the keyboard, key editor, setup, presets and keep-or-revert state. The Union capture fails if the selected style falls back, and alternate captures cannot overwrite the committed screenshots. The package and runtime compatibility checks remain independent of this visual comparison.

The KDE smoke test completes a TapHold choice with the editor open, checks the unapplied state and accessibility, then discards it through the banner and repeats the interaction. The previously hidden-to-visible geometry transition of the pending message could hang with Union; the standard Kirigami message is instantiated already visible and retained when hidden, without changing its actions or theme. The layer tabs are instantiated only when the preset has layers; the smoke adds a layer, switches tabs and discards the change to restore the previous model.

## Packages
The packaging scripts ([scripts](../scripts/README.md), [ADR 0015](adr/0015-packaging.md)) run on the host with podman, not in the box. Build a target's packages, a frontend's with `kanata-gui-common` or `common` alone, into `dist/`, then install and run them in a bare container of the same distro:

```sh
CARGO_BUILD_JOBS=4 sh scripts/package/run.sh fedora-45 x86_64 common
sh scripts/package/smoke.sh fedora-45 x86_64 common
```

`run.sh` makes the target's build image (`containers/package-build.Containerfile`: the pinned distro image with what `scripts/package/deps.sh` lists), vendors the crates of the workspace's and kanata's lockfiles into a cache volume (the only step with the network), then builds with `podman run --network=none` ([ADR 0016](adr/0016-reproducible-offline-builds.md)). kanata is built from `third_party/kanata` and installed at `/usr/libexec/kanata-gui/kanata`; `smoke.sh` checks that it prints the pinned version. On Arch it also runs `namcap` over the packages (`scripts/package/namcap.sh`, which lists each finding it allows with its reason and fails on any other). `sh scripts/package/repro.sh <target> [arch] [frontend|common]` builds a clone of `HEAD` twice apart and compares the packages (`scripts/package/compare.sh`: the common package must be identical, a frontend's difference is printed, #103), with diffoscope's report per package in `dist/repro/` when they differ.

What each package installs is `packaging/install.manifest`, one line per file, and `scripts/package/stage.sh` is the one script that reads it: adding a file to a package is a line there. A frontend's package holds its program and, named by its app id ([ADR 0009](adr/0009-frontend-identity.md)), the desktop file, metainfo and SVG icon in `packaging/<frontend>/` (the first two go through `scripts/package/translate.sh`, which merges the catalog's translations into them with `msgfmt --desktop` and `--xml`: their English is a message of the template like any other, [ADR 0011](adr/0011-user-facing-text-in-core.md); so does the polkit policy's description and message, through the ITS rules in `scripts/i18n/its`); `kanata-gui-common` holds the bundled kanata with its licence and source offer, the catalog, `kanata-gui-ctl` (`crates/ctl`, the revert program of [ADR 0012](adr/0012-revert-outlives-the-app.md); `try.sh` runs it with no pending record, which must exit 0), and from [ADR 0014](adr/0014-privileged-setup.md) the setup helper (`crates/setup`) with its polkit policy, the udev rule, the sysusers entry and the modules-load entry, in `packaging/common/`. `scripts/check/install.sh` stages the layout without a build (`stage.sh --placeholders`: each program an empty file) and lints it: `desktop-file-validate`, `appstreamcli validate-tree`, `udevadm verify`, `systemd-sysusers`, and `xmllint` against polkit's DTD with what ADR 0014 asks of the polkit action (`auth_admin` for every caller, every time); CI runs it in the `check` job. To see the layout, or to stage a release build of your own into a prefix:

```sh
sh scripts/dev/box sh scripts/check/install.sh
sh scripts/dev/box sh scripts/package/stage.sh --placeholders target/stage
sh scripts/dev/box sh -c 'cargo build --release -p kanata-gui-kde -p kanata-gui-ctl -p kanata-gui-setup && cargo build --release --locked --manifest-path third_party/kanata/Cargo.toml --target-dir target/kanata'
sh scripts/dev/box sh scripts/package/stage.sh --built target target/stage
```

On Debian and Ubuntu `sh scripts/package/lint.sh dist` (in a container of the distro, with the network) runs lintian over the two .debs and fails on a warning; the release workflow's build job runs it. The only override is `no-manual-page` on the frontend, with its reason in the package. `smoke.sh` (through `scripts/package/try.sh`) also checks that the frontend's `--version` names the bundled kanata as the one a start would run, and that the install created the group `uinput`: rpm and pacman's hook do it from the sysusers entry, and the .deb has a postinst that runs `systemd-sysusers`, as dpkg has no such hook.

A `v*` tag's release builds and publishes on GitHub's runners (`.github/workflows/release.yml`, x86_64 and aarch64 natively, Arch on x86_64 only, riscv64 and Arch's aarch64 only by `release-foreign.yml` below; [ADR 0017](adr/0017-release-builds-on-github.md)): the jobs run `run.sh`, `smoke.sh` and the second build of `repro.sh` as on a host, the second build beside the first and a `compare` job over the two ([ADR 0026](adr/0026-release-rebuilds-beside-the-build.md)). The second build is of the GNOME part, whose `kanata-gui-common` is the one published ([ADR 0038](adr/0038-shorter-release.md)). `.github/workflows/tag-release.yml` makes the tag once the owner approved the notes in the `release` environment ([ADR 0036](adr/0036-releases-tagged-on-github.md)). The release runs as a dry run when dispatched by hand on a branch: the build, the second build with `scripts/package/compare.sh`, the try in a bare container and the SBOMs, then the release's files and `SHA256SUMS` are listed, signed and verified (with the release key `RELEASE_SIGNING_KEY` only on `master`, else with a key made for the run), and nothing is published. Dispatch one after a change to the packaging or the release workflow:

```sh
gh workflow run release.yml --repo marcosfariasdevops/kanata-gui --ref <branch>
```

riscv64 and Arch's aarch64 are never part of a tag's release ([ADR 0032](adr/0032-foreign-packages-on-demand.md)). `.github/workflows/release-foreign.yml`, dispatched by hand, builds the targets you name with `run.sh`, tries them with `smoke.sh` and lints a .deb, on `ubuntu-24.04-arm` (aarch64, natively) or under qemu-user-static on `ubuntu-24.04` (riscv64, an hour or more per target), with no second build, so these packages are not proved reproducible. The packages are the run's artifacts, not release assets. `scripts/ci/foreign-matrix.sh` builds the matrix from the inputs (`foreign-matrix.test.sh` tests it, through `scripts/check/scripts.sh`):

```sh
gh workflow run release-foreign.yml --repo marcosfariasdevops/kanata-gui --ref <branch or tag> -f targets='debian-13-riscv64 arch-aarch64'
```

### The Flatpak
`sh scripts/package/flatpak.sh [--no-run|--bundle] [frontend]` builds a frontend's Flatpak from `packaging/flatpak/<app id>.yml` (on `org.kde.Platform`, or `org.gnome.Platform` for the GNOME frontend, with the rust-stable SDK extension; the Flathub app `org.flatpak.Builder` on a host, `FLATPAK_BUILDER=flatpak-builder` on a runner) and writes `dist/<app id>-<version>-<arch>.flatpak` with `--bundle`. The builder fetches the sources first, the crates of `packaging/flatpak/cargo-sources.json` among them, then builds with no network: the file comes from the lockfiles of the workspace and of kanata (`sh scripts/dev/box sh scripts/package/cargo-sources.sh`; the same script with `--check` fails when it is stale), and `scripts/check/flatpak.sh`, a step of CI's `check` job, runs that check and holds each frontend's manifest to its runtime and to the finish-args of [ADR 0006](adr/0006-flatpak-sandbox.md) and [ADR 0009](adr/0009-frontend-identity.md) (the GNOME one without KDE's layout source, [ADR 0031](adr/0031-gnome-frontend-stack.md)). kanata is built inside from the submodule, as in the packages, and the app shows the host commands of the uinput setup instead of calling polkit. The release's `flatpak` jobs build the bundle on x86_64 and aarch64 runners, install it as a user Flatpak and try it (`scripts/package/flatpak-try.sh`: the bundled `kanata --version` prints the pin, the frontend names it and starts, KDE's offscreen and GNOME's under `xvfb-run`), and `flatpak-reproduce` builds it again beside it, then `flatpak-compare` compares the bundled kanata and `kanata-gui-ctl` (`scripts/package/flatpak-compare.sh`). The toolchain is the SDK extension's, not `RUST_TOOLCHAIN`'s ([ADR 0024](adr/0024-flatpak-toolchain.md)); each build writes a record of it and of the runtime's commits beside the bundle, and the comparison compares every file of the Flatpak but the frontend's program.

## The setup helper
`kanata-gui-setup` runs as root, so every decision it takes is a function of `crates/setup/src/lib.rs`, tested there on texts and values passed in, and its crate doc says which test holds each item of ADR 0014's threat model. `scripts/check/setup.sh` runs the binary for real: it changes `/etc/group`, so it runs only as root in a throwaway container, which CI's `check` job is. It checks that every refused call exits with its code and changes nothing, that no `PATH` is searched, that `add` twice gives the same groups and that `remove` takes the user out of both and leaves the groups. On the host, after a build in the box:

```sh
sh scripts/dev/box cargo build -p kanata-gui-setup
podman run --rm --security-opt label=disable -v "$PWD:/src:ro" -w /src localhost/kanata-gui-ci-base:<n> sh scripts/check/setup.sh target/debug/kanata-gui-setup
```

`<n>` is the tag `scripts/ci/image.sh` prints after the colon, the first 12 hex digits of `containers/ci.Containerfile`'s sha256; build that stage first with `podman build --target base -t localhost/kanata-gui-ci-base:<n> -f containers/ci.Containerfile containers`. The app never starts pkexec in a test: the session runs the helper through `Parts::setup`, which the fakes replace.
