# 0013: Desktop and system integrations are session seams over one zbus, each scored against a crate

Status: accepted, 2026-12-08. Amends [ADR 0003](0003-drive-kanata.md) (the user unit is driven over `org.freedesktop.systemd1` with typed proxies, not the `systemctl` CLI; `journalctl --user` stays for the journal lines natively), [ADR 0007](0007-user-unit-and-foreign-kanata.md) (the unit's properties and the search for another kanata are read over D-Bus) and [ADR 0006](0006-flatpak-sandbox.md) (the keyboard layout comes from every source the desktop serves). Builds on [ADR 0008](0008-session-and-frontends.md), [ADR 0009](0009-frontend-identity.md), [ADR 0010](0010-settings-and-state.md) and [ADR 0011](0011-user-facing-text-in-core.md); serves [ADR 0012](0012-revert-outlives-the-app.md) (its timer). #50 asked for it.

## Context
The first question of #50 was how to reach KDE Frameworks' C++ APIs from Rust: KConfig, ki18n, KAboutData, KStatusNotifierItem, KDBusService, KGlobalAccel and KNotification. After [ADR 0010](0010-settings-and-state.md) (settings in TOML), [ADR 0011](0011-user-facing-text-in-core.md) (text in core) and [ADR 0009](0009-frontend-identity.md) (single instance in the session), the app does not reach them. What it still needs from the desktop and the system goes over D-Bus, from the shared crates, so the KDE, the headless and the later GNOME frontend ([ADR 0008](0008-session-and-frontends.md)) get the same behaviour.

Three integrations are needed before the UI is built: one instance per session (#67), the systemd user manager that runs kanata ([ADR 0003](0003-drive-kanata.md), implemented by #108, also used by the revert timer of [ADR 0012](0012-revert-outlives-the-app.md)) and the source of the active keyboard layout (#56). The status icon, notifications, autostart and global shortcuts come in M4 and are decided by #110 with the rules and criteria of this record.

Lesson from usbguard-gui. Its own integrations were written first and scored against the standard crates later (its ADR 0028, "Standard libraries against our own desktop and system integrations"), after one of them had already been turned down for a second zbus major and tokio (its ADR 0008). Its screen lock was read from one source that only Plasma serves, and had to be read from every source the desktop serves (its ADR 0029, "The screen lock is read from every source the desktop serves"). Here the criteria come first and the layout is read from every source from the start.

Evidence is marked **run** (on this machine: Fedora 45, Plasma 6.8.4 on Wayland, kwin 6.8.4, systemd 262, xdg-desktop-portal 1.22.1 with the kde and gtk backends) or **read** (upstream source or crates.io, 2026-12-08, not run). Crate weights were measured in a scratch project outside the tree with `cargo tree -e normal --prefix none`, counting each crate and version once.

## Decision

### The rules
- **One zbus major.** The shared crates use zbus 6 (6.6.0, **read**). A crate on another major is not adopted: systemd-zbus 5.3.2 and logind-zbus 5.3.2 are on zbus ^5.7.0.
- **No tokio in the shared crates.** zbus runs on its own runtime (its default features; the `tokio` feature is not enabled). With zbus 6.6.0 and its default features, `cargo tree -e normal -i tokio` prints nothing (**run**). A crate whose default is tokio (ashpd) is only taken with its default features off.
- **Typed proxies.** Every interface is a zbus `#[proxy]` trait, from the service's introspection XML, which is kept beside the proxy so a new version shows as a diff. The systemd proxies (#108) are the subset of members the app calls, written by hand against that XML: `zbus-xmlgen` writes every member of the interface, about 9,900 lines for systemd's. No member names as strings outside tests.
- **Signals only from the owner of the name.** A signal counts only when it comes from the current owner of the service's well-known name. On a change of owner (`NameOwnerChanged`) the source is asked afresh. A test per source sends the same signal from another connection on a private bus and expects it ignored. zbus 6.6's typed signal streams drop such signals (usbguard-gui measured this on a private bus, its ADR 0028); where a seam needs the change of owner in order with the signals, it keeps a guard of its own, as usbguard-gui's `owner.rs` does.
- **Threads.** zbus 6 has no blocking API (6.0 removed it, and the proxies it generates are async only). Each call of a seam's synchronous trait is one `zbus::block_on`, made on the session's std threads ([ADR 0008](0008-session-and-frontends.md)), never inside a task; the connection's work runs on the thread inside `block_on`, and on a helper thread of zbus's runtime (zruntime, no tokio) while no thread is. The seams' traits are synchronous.
- **Seams.** Each integration is a trait in crates/session with a D-Bus implementation in the shared crates and a fake, injected through the session's parts. The systemd seam stays core's `Systemd` trait in `crates/core/src/service.rs`, since core owns the unit.

### The criteria
The five criteria of usbguard-gui's ADR 0028, each scored 0, 1 or 2:

| Criterion | 2 | 1 | 0 |
|---|---|---|---|
| **Maintenance**: lines we keep and protocol we follow | under about 100 lines of ours, or none | 100 to 400 lines | over 400 lines, or a format or specification we track by hand |
| **Toolkit neutrality**: usable from the shared crates by the KDE, the headless and the GNOME frontend | no toolkit, no main loop or runtime to drive | works with a feature choice of ours, or needs something a frontend has | ties to one toolkit, or to a runtime or loop a frontend must run |
| **Flatpak and portals** against [ADR 0006](0006-flatpak-sandbox.md) | works natively and in the Flatpak with no permission beyond that record's | works with one extra permission, or only natively | fails in the Flatpak |
| **Parity**: what the behaviour must be (this record and the issue's tests) | all of it, or the rest is a thin adapter | some of it needs code around the crate | lost |
| **Weight**: crates, a second zbus major, tokio, licences | adds nothing beyond zbus 6 | adds a crate | a second zbus major, tokio, an advisory or a licence to decide |

The total is `maintenance + 3 x neutrality + Flatpak + parity + weight`, at most 14. An option with 0 on neutrality is not adopted, whatever its total. A tie keeps our own code. The total informs; the decision says where it goes against it.

### The table

| Integration | Option | Maint. | Neutr. | Flatpak | Parity | Weight | Total | Decision |
|---|---|---|---|---|---|---|---|---|
| Single instance (#67) | Our own: own the app id on the session bus and serve `org.freedesktop.Application` over zbus | 1 | 2 | 2 | 2 | 2 | 13 | **Adopted** |
| | single-instance 0.3.3 (an abstract Unix socket) | 2 | 2 | 1 | 0 | 1 | 10 | No |
| | KDBusService, or a unique QApplication or GApplication | | 0 | | | | | Excluded |
| systemd user manager (#108) | Our own typed proxies of `org.freedesktop.systemd1` over zbus | 1 | 2 | 2 | 2 | 2 | 13 | **Adopted**, everywhere |
| | The `systemctl --user` CLI of [ADR 0003](0003-drive-kanata.md) (today) | 1 | 2 | 0 | 2 | 2 | 11 | Replaced |
| | zbus_systemd 0.26201.0, feature `systemd1` | 1 | 2 | 2 | 2 | 1 | 12 | No |
| Keyboard layout source (#56) | Our own proxies of `org.kde.KeyboardLayouts`, the Settings portal and `org.freedesktop.locale1`, plus the KDE layout file | 1 | 2 | 2 | 2 | 2 | 13 | **Adopted** |
| | ashpd 0.14.3 (Settings portal) and zbus_systemd (`locale1`) for two of the three sources, ours for KDE | 1 | 1 | 2 | 2 | 1 | 9 | No |

**Single instance.**
- Ours: usbguard-gui's equivalent (its crates/core/src/desktop/instance.rs) is 211 lines with its tests' helpers outside; the claim, the `Activate` call and the wait are protocol we follow, so maintenance 1. A Flatpak may own names under its own app id with no permission, so Flatpak 2.
- single-instance 0.3.3 (**read**): last release 2021-12-16, it brings nix 0.23 and thiserror 1 (13 crates in its tree). It answers only "am I first"; a second launch cannot hand the first its activation token, so the window cannot be raised on Wayland: parity 0. Its abstract socket lives in the network namespace, which the Flatpak shares only through `--share=network`: Flatpak 1.
- KDBusService, a unique QApplication or GApplication: tied to one toolkit, and usbguard-gui's ADR 0032 records a unique GApplication stealing activation.

**systemd user manager.**
- The CLI implementation (276 lines, and the parsing of `systemctl show` text in `crates/core/src/service.rs`; both gone with #108) fails in the Flatpak: the sandbox has no `systemctl` ([ADR 0006](0006-flatpak-sandbox.md), point 1). Keeping it natively would mean two implementations of one seam.
- Our proxies: the manager, unit and service interfaces (the timer's comes with #107), plus the job wait and the decoding into the model, which stay ours whatever generates the proxies: maintenance 1. zbus enters the workspace for the single instance anyway, so weight 2. `--talk-name=org.freedesktop.systemd1` is already in [ADR 0006](0006-flatpak-sandbox.md), where `StartUnit`, `Reload` and `EnableUnitFiles` were run from the sandbox.
- zbus_systemd 0.26201.0 (**read**): MIT or Apache-2.0, on zbus ^6, released 2026-10-21 and versioned after systemd 262; no runtime of its own (its `zbus-async-tokio` feature is not taken); it generates blocking proxies. It adds one crate (33 crates against 32 for zbus alone, **run**) and about 9,900 generated lines across its modules, of which we would use a handful of methods. The job wait and the decoding stay ours, so it saves less than the crate weighs: 12 against 13.

**Keyboard layout source.**
- No crate serves `org.kde.KeyboardLayouts`. ashpd covers only the portal, is async only (core would drive its futures itself; neutrality 1) and adds 8 crates (40 against 32, with `default-features = false` and `async-io`, `settings`; no tokio, **run**). zbus_systemd's `locale1` module is 65 generated lines, no more than our own proxy of four properties.

### The systemd user manager over D-Bus
One implementation serves the native app and the Flatpak. #108 writes it and removes the CLI implementation once the seam's existing tests pass against the D-Bus one.
- **The bus.** The user manager on the session bus, not its private socket (`$XDG_RUNTIME_DIR/systemd/private`), which the Flatpak cannot reach. With no session bus the seam reports the manager unreachable.
- **Calls.** `LoadUnit` gives the unit's object path, also for a unit never loaded (**run**: `LoadState` is `not-found`), so the app does not escape unit names itself. `StartUnit`, `StopUnit`, `RestartUnit`, `ResetFailedUnit`, `Reload` (daemon-reload), `EnableUnitFiles` and `DisableUnitFiles` replace the `systemctl` verbs. The unit file is still written by the app ([ADR 0007](0007-user-unit-and-foreign-kanata.md)).
- **Jobs.** `systemctl` waits for a start job and turns its result into an exit code; here the app calls `Subscribe` once per connection, listens to `JobRemoved` before it makes the call, and waits for the job it got back. A result other than `done` is the failure `systemctl` reported.
- **State.** `LoadState`, `ActiveState`, `SubState`, `Result`, `NeedDaemonReload` and `UnitFileState` are the same properties `systemctl show` printed, now typed. `DbusSystemd::watch` follows them from `PropertiesChanged` on the unit's object, from the manager's owner; the session still polls until it takes that up. `ExecStart` only emits an invalidation and is read again with `Get` (**run**, introspection).
- **Another kanata** ([ADR 0007](0007-user-unit-and-foreign-kanata.md)). `ListUnits`, `ListUnitFiles` and the units' properties, on the session bus for user units and on the system bus for system units; an unprivileged caller may list the system manager's units and unit files (**run**). `ExecStart` is typed `a(sasbttttuii)`: the path and each argument are separate strings (**run**), so the ambiguity of `argv[]=` that ADR 0007 avoids is gone; the test stays on the path. In the Flatpak, which has no `--system-talk-name=org.freedesktop.systemd1`, the system scope is reported as skipped, as ADR 0007 says for a place that cannot be searched. No permission is added.
- **The journal.** systemd has no D-Bus interface for the journal. Natively the last lines still come from `journalctl --user` behind the same trait. In the Flatpak there is no `journalctl` and the journal files are not in the sandbox, so the lines are reported as unavailable, with the host command `journalctl --user -u kanata-gui-kanata.service`. Why a start failed is still told from `Result` and `ExecMainStatus`, which the bus gives.
- **The revert timer** ([ADR 0012](0012-revert-outlives-the-app.md)). `StartTransientUnit` on the same proxy, with the timer and its service as one call (the auxiliary unit). The Flatpak has no `systemd-run` but has the bus, so this is the one path. The countdown reads the timer's `NextElapseUSecMonotonic`. The rest is that record's.

### The keyboard layout source
The labels are computed in core from what the source says (#56). The seam reports the active layout (layout, variant, model and options as XKB names), the list it comes from, and which source gave it, so a frontend can say "the system default" in core's words ([ADR 0011](0011-user-facing-text-in-core.md)).

Layouts cannot be combined as the lock states of usbguard-gui's ADR 0029 were: one source belongs to the running desktop. Every source the desktop serves is read, and the first in this order that has an answer wins:

1. **KDE: `org.kde.keyboard` and the KDE layout file.** The bus name at `/Layouts`, interface `org.kde.KeyboardLayouts`, gives `getLayout` (the active index), `getLayoutsList` (`a(sss)`), `layoutChanged(u)` and `layoutListChanged` (**run**, introspected). It does not give the variant. **Run**: with `LayoutList=pt,br` and `VariantList=,thinkpad` in `~/.config/kxkbrc`, `getLayoutsList` returned `("pt", "", "Portuguese")` and `("br", "", "Portuguese (Brazil, IBM/Lenovo ThinkPad)")`: a short name, the display name the user set (empty here) and a translated description. The variant, model and options are therefore read from the `[Layout]` group of kxkbrc (`LayoutList`, `VariantList`, `Model`, `Options`, `Use`) as plain `key=value` text, with no KConfig ([ADR 0010](0010-settings-and-state.md)), and matched by position to the bus's short names. The file is read again on `layoutListChanged`. When the file is missing, `Use` is not `true`, or its `LayoutList` differs from the bus's short names, the bus's layouts are used with no variant, and the seam says so. KDE counts while `org.kde.keyboard` has an owner. #50 expected this source to replace `org.kde.keyboard` and kxkbrc; since the bus lacks the variant, both stay.
2. **GNOME: `org.gnome.desktop.input-sources` through the Settings portal.** `org.freedesktop.portal.Settings` `ReadAll` of that namespace, and its `SettingChanged` signal. Both GNOME-side backends list the namespace in their fixed table of schemas (**read**: src/settings.c of xdg-desktop-portal-gnome and of xdg-desktop-portal-gtk); on Plasma the gtk backend answered with `sources`, `mru-sources`, `xkb-options`, `xkb-model`, `per-window` and `current` (**run**). The active source is the first entry of `mru-sources` that is also in `sources`, else the first of `sources`. An `xkb` id is `layout` or `layout+variant`. GNOME counts while `sources` is not empty. The portal costs no permission in the Flatpak and needs no GSettings (gio and a main loop) natively.
3. **Neutral: `org.freedesktop.locale1`** on the system bus: `X11Layout`, `X11Variant`, `X11Model` and `X11Options`, comma-separated, with `PropertiesChanged` (**run**: `br`, `thinkpad`, `pc105`, empty). It is the system's default keymap, not the session's active layout; the first entry is used. Natively only: the Flatpak has no `--system-talk-name=org.freedesktop.locale1` and this record does not add it, as usbguard-gui's ADR 0029 kept logind out of its Flatpak.
4. **None of them:** core's fallback layout, reported as such (#56).

The choice is made at the start and again when `org.kde.keyboard` changes owner, on `SettingChanged` for the GNOME namespace and on `PropertiesChanged` from locale1. A source that fails to answer within two seconds counts as absent until its next change.

Known limits (**read**, js/ui/status/keyboard.js of gnome-shell): gnome-shell writes `mru-sources` only on a switch the user makes, and not while IBus is not ready; with `per-window` on, the focused window's source can differ from the first entry. An `ibus` input source has no XKB layout to label; its entry falls back. A desktop that serves none of the first two (COSMIC, sway) gets locale1's default, which may not be what its compositor uses.

### About
The application's name, version, licence and credits come from core. Each frontend's own About page shows them: Kirigami's `AboutPage` takes the data in the KDE frontend. No KAboutData.

### Later rows
The status icon (#25), notifications (#28), autostart (#26) and global shortcuts (#27) are decided by #110 at the start of M4, with these rules and criteria, a spike per row, and the finish-args each one adds. With two frontends installed, the owner of the background name of [ADR 0009](0009-frontend-identity.md) runs them.

## Consequences
- zbus 6 enters the workspace: 32 crates in its normal tree with its default features, no tokio (**run**). No other crate is added by this record.
- The `Systemd` seam has one implementation, over D-Bus (#108, `crates/core/src/service/dbus.rs`); the CLI one is gone. Its tests run against a private `dbus-daemon` (in the CI image) that serves a fake manager over the state machine of `FakeSystemd`; one test sends a forged `JobRemoved` from another connection and expects it ignored.
- In the Flatpak the journal lines are not shown, only the host command, and the system scope of the search for another kanata is skipped.
- On KDE the variant depends on kxkbrc agreeing with the bus; a disagreement is reported, not guessed.
- On GNOME the layout follows the last interactive switch, not a per-window one.
- On desktops other than Plasma and GNOME, and in a Flatpak on them, the labels follow the system default or core's fallback.
- [ADR 0006](0006-flatpak-sandbox.md)'s finish-args do not change: `org.freedesktop.systemd1`, `org.kde.keyboard` and `xdg-config/kxkbrc:ro` are used as that record found them, and the portal needs nothing.

## Alternatives considered
- **KDE Frameworks through a C++ shim** (KDBusService, KAboutData, KConfig and the rest): ties the shared behaviour to one toolkit (neutrality 0); the GNOME and headless frontends would each reimplement it.
- **Keep the `systemctl` CLI natively and use D-Bus only in the Flatpak:** two implementations of one seam, each with its own failures, and the revert timer needs the bus anyway.
- **`systemd-run --user` for the revert timer:** not in the Flatpak.
- **zbus_systemd:** scored 12 against 13 above; adopting it later is a row change, not a new seam.
- **libsystemd's journal API in the Flatpak:** C bindings and a filesystem permission on the journal files for a few lines of log.
- **The single-instance crate:** no way to pass the activation token.
- **The variant from the long name of `getLayoutsList`:** the name is translated, so a reverse lookup through xkeyboard-config's descriptions would depend on the locale.
- **GNOME's settings through GSettings or dconf directly:** gio and a main loop natively, and dconf's database is not visible in the Flatpak.
- **locale1 alone:** one source, but it is the system default and does not follow a switch in the session.
- **Adding `--system-talk-name=org.freedesktop.locale1` to the Flatpak:** a permission to justify for the case where neither desktop source exists.
