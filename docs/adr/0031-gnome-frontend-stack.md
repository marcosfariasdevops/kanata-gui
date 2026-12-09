# 0031: The GNOME frontend is gtk4-rs and libadwaita-rs, with its UI in Blueprint, on the same session

Status: accepted, 2026-12-09. Builds on [ADR 0008](0008-session-and-frontends.md) (the session and thin frontends; crates/frontend-gnome was planned there), [ADR 0009](0009-frontend-identity.md) (its app id, its binary and a non-unique application), [ADR 0011](0011-user-facing-text-in-core.md) (the text and each frontend's adapter), [ADR 0013](0013-desktop-integrations.md) (the GNOME layout source) and [ADR 0015](0015-packaging.md) (a package and a Flatpak per frontend). Follows usbguard-gui's ADR 0030 (its GNOME stack) and ADR 0032 (a non-unique application). #105 asked for it.

## Context
[ADR 0008](0008-session-and-frontends.md) put every rule in the shared crates so that a second frontend would only draw: crates/frontend-gnome, a GTK 4 and libadwaita frontend, after the first release. [ADR 0002](0002-stack.md)'s stack is the KDE frontend's; the GNOME one needs its own.

usbguard-gui, the sibling app on the same design, chose its GNOME stack in its ADR 0030: plain gtk4-rs and libadwaita-rs, the UI in Blueprint, no relm4. Its ADR 0032 found that a unique `GApplication` takes the app id's bus name, makes the first run its primary instance and ends the real one without a window; [ADR 0009](0009-frontend-identity.md) already took that lesson. #105 asks to follow both.

What is already there: the session's `ui` closure was named for "a glib invoke in the GNOME one" ([ADR 0008](0008-session-and-frontends.md)); the layout source of #50 for GNOME, `org.gnome.desktop.input-sources` through the Settings portal, is a session seam ([ADR 0013](0013-desktop-integrations.md), crates/session/src/layout); `scripts/check/boundary.sh` already fails on GTK, GLib, GIO, GDK or libadwaita in the shared crates' tree; and [ADR 0011](0011-user-facing-text-in-core.md)'s check already names Blueprint files.

## Decision

### The crate
- crates/frontend-gnome, the package and binary `kanata-gui-gnome` ([ADR 0009](0009-frontend-identity.md)), a library with a `main`, as crates/frontend-kde is: the library's `App` runs on the session's fakes for the tests.
- It depends on the session and on gtk4, libadwaita, glib and gio from one gtk-rs release, and on glib-build-tools at build time. Their version features go no higher than what the oldest distro of [ADR 0015](0015-packaging.md) ships. Read in each distro's pinned build image (scripts/package/image.sh) on 2026-12-09: Debian 13 has GTK 4.18.6, libadwaita 1.7.6 and blueprint-compiler 0.16.0; Ubuntu 26.04 has 4.22.4, 1.9.1 and 0.19.0; Fedora 45 and Arch have 4.24.2, 1.10.0 and 0.22.2. So the bindings' features stop at `v4_18` for gtk4 and `v1_7` for libadwaita, and the Blueprint files use nothing newer than blueprint-compiler 0.16 compiles; each distro's package build is the check.
- No relm4 and no other framework over gtk-rs. relm4's components own a model and an update loop, a second state machine beside the session's, and its messages would repeat the session's events; it also trails gtk-rs's releases. The session already is the model ([ADR 0008](0008-session-and-frontends.md)); the frontend binds its events to widgets.
- No async on the GTK side beyond the main loop: no `spawn_future` doing work, no gio D-Bus, `GSettings`, `GFile` or subprocess. They are the session's ([docs/frontends.md](../frontends.md)), and `scripts/check/boundary.sh` gains GLib's forms of each breach (`timeout_add`, `spawn`, `gio::File`, `gio::Subprocess`, `gio::DBusConnection`, `gio::Settings`).

### The application
- `main` calls `init_logging`, claims the session's single instance with `claim_session` before anything else ([ADR 0009](0009-frontend-identity.md)), then creates an `adw::Application` with the app id `dev.marcosfarias.KanataGui.Gnome` and `gio::ApplicationFlags::NON_UNIQUE`, and runs it with no arguments, so GApplication neither owns the name nor parses the command line: the arguments are the session's. The id still names the desktop file, the icon and the resource path.
- The `ui` closure is `glib::MainContext::default().invoke`, which runs the job on the thread that runs the default main context, the UI thread.
- An order to raise the window with an activation token sets it on the window (`gtk::Window::set_startup_id`) and presents it.
- The frontend's own state directory is `kanata-gui-gnome/` ([ADR 0009](0009-frontend-identity.md), [ADR 0010](0010-settings-and-state.md)).

### The UI in Blueprint
- Windows, pages, dialogs and rows are Blueprint files in crates/frontend-gnome/ui, compiled to GtkBuilder XML at build time by `blueprint-compiler batch-compile` from the crate's build.rs, bundled into a GResource with glib-build-tools, and loaded as composite templates (`#[template(resource = ...)]`). The binary needs no Blueprint at run time; blueprint-compiler is a build dependency of the box, of each distro's build and of the Flatpak.
- A Blueprint file holds structure and no words: no `_()` or `C_()`, and no string literal in a property a user sees. The words are set from Rust, through the adapter below; `scripts/check/i18n.sh` reads only QML and Rust today; the change that adds the frontend teaches it Blueprint files, as [ADR 0011](0011-user-facing-text-in-core.md) said it would.
- scripts/check/blueprint.sh, new, fails on a Blueprint file that `blueprint-compiler format` would change or that compiles with a warning. It runs in the `gnome` scope of `scripts/check/rust.sh`, as `qmlformat` and `qmllint` run in the `kde` one.
- Widgets follow the GNOME Human Interface Guidelines with libadwaita's: `AdwApplicationWindow`, `AdwNavigationView`, `AdwToolbarView`, `AdwHeaderBar`, preference rows, `AdwAlertDialog`, `AdwAboutDialog`, toasts, and breakpoints for a narrow window; no deprecated widget and no hard-coded colour.

### The text adapter
crates/frontend-gnome's adapter does for GNOME what crates/frontend-kde/src/text.rs does for KDE ([ADR 0011](0011-user-facing-text-in-core.md), #94), from the role alone:
- The mnemonic is `_`, on widgets with `use-underline`; a literal `_` in a role that takes a mnemonic is written twice.
- Header capitalization of the untranslated English, through core's one function, for the roles GNOME's guidelines give it: titles, headings, buttons and menu items. Options, form labels, placeholders, tooltips and sentences keep sentence capitalization; a translation is shown as the translator wrote it.
- No colon after a form label: libadwaita's rows put the label in the row's title, which takes none. The ellipsis on an action that asks for more is the same message as KDE's.

### The tests
- The headless frontend's scenarios are copied first ([ADR 0008](0008-session-and-frontends.md)); anything the GNOME frontend would have to decide for itself goes into the session first, with its scenario, and never into crates/frontend-gnome.
- A test per window and dialog, on the session's fakes, as the KDE smoke test is ([docs/testing.md](../testing.md)): under Xvfb, with GDK's X11 backend and GSK's cairo renderer, so no GPU and no Wayland compositor are needed. Each opens its window or dialog, presses its actions by their widget names, asks GTK's accessibility for every visible control and fails on one without a name, and fails on a GTK critical or warning that is not on a list of the toolkit's own, each with why.

### The image and CI
- containers/ci.Containerfile gains a `gnome` stage `FROM base`, with the GTK 4 and libadwaita development packages, blueprint-compiler and Xvfb. A stage has one parent, so the `box` stage, built from `kde`, installs the same packages too, as the file's comment asks of a new frontend.
- `scripts/check/rust.sh gnome` checks crates/frontend-gnome and its Blueprint files; the `shared` scope leaves it out, as it leaves out crates/frontend-kde.
- `.github/workflows/ci.yml` gains a `gnome` job like `kde`, in the `gnome` image, made a required check once it exists. `scripts/ci/changes.sh` learns the `gnome` scope: a change to the KDE frontend alone skips the GNOME job's build, and the reverse.

### Packaging
- packaging/gnome holds the desktop file, the metainfo and the icon named by the app id; `packaging/install.manifest` lists them and the binary; `kanata-gui-gnome` depends on `kanata-gui-common` at its own version ([ADR 0009](0009-frontend-identity.md)) for the four distros of [ADR 0015](0015-packaging.md), with what the binary does not reveal in scripts/package/deps.sh. Their words go through the catalog as the KDE frontend's do ([ADR 0011](0011-user-facing-text-in-core.md)).
- Its Flatpak, packaging/flatpak/dev.marcosfarias.KanataGui.Gnome.yml, runs on `org.gnome.Platform` with the SDK's rust-stable extension ([ADR 0024](0024-flatpak-toolchain.md)), built offline from the same cargo sources ([ADR 0016](0016-reproducible-offline-builds.md)), with kanata from the submodule. Its finish-args are the KDE Flatpak's shared ones (the session's systemd, the unit directory, the shared `kanata-gui` directories, the background name, the tray watcher and notifications: [ADR 0006](0006-flatpak-sandbox.md), [ADR 0009](0009-frontend-identity.md), [ADR 0020](0020-tray-and-desktop-seams.md)) without KDE's layout source (`org.kde.keyboard`, kxkbrc). The GNOME layout comes through the Settings portal, which needs no permission. `scripts/check/flatpak.sh` holds each frontend's manifest to its list.
- blueprint-compiler builds as a pinned module of the manifest when the SDK does not ship it.

### What the session already gives it
- The GNOME keyboard-layout source of #50 is the session's ([ADR 0013](0013-desktop-integrations.md)) and serves every frontend; on GNOME it is the source that answers. The frontend adds nothing for it.
- The tray, notifications, autostart and shortcuts are session seams ([ADR 0020](0020-tray-and-desktop-seams.md)). GNOME Shell shows no status icon without an extension; the seam then finds no watcher, and the session's rules for an app without one apply. The frontend adds nothing for that either.

## Consequences
- The GNOME frontend is widgets, templates and bindings; every rule it shows comes from the session, and a gap it finds is filled there and in the headless scenario.
- A second toolkit's packages enter the box and a second frontend job enters CI; the shared crates still build with neither.
- Blueprint is a build dependency on every distro and in the Flatpak; its syntax is held to the oldest distro's blueprint-compiler, 0.16 in Debian 13.
- GTK's widgets are tested under Xvfb on X11; a fault of GTK's Wayland backend is outside those tests.
- What the GNOME frontend shows is in the same words as KDE's, in GNOME's form.

## Alternatives considered
- **relm4:** a second model and update loop beside the session, and a dependency that follows gtk-rs late; usbguard-gui's ADR 0030 rejected it for the same reasons.
- **GtkBuilder XML by hand:** what Blueprint compiles to, harder to read and review, with no format check.
- **Widgets built in Rust code:** layout mixed with bindings, and no template a designer or a reviewer reads on its own.
- **Blueprint at run time** (compiling .blp when the app starts): a run-time dependency on blueprint-compiler for no gain.
- **GTK 4 without libadwaita:** the GNOME guidelines' widgets, adaptive layouts and dialogs are libadwaita's.
- **A unique `AdwApplication`:** takes the single instance from the session, the failure usbguard-gui's ADR 0032 records.
- **Translations in Blueprint (`_()`):** a second catalog and a second place for words, which [ADR 0011](0011-user-facing-text-in-core.md) forbids.
