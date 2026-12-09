# 0020: Tray, notifications, autostart and global shortcuts are our own zbus code behind four session seams

Status: accepted, 2026-12-09. Applies [ADR 0013](0013-desktop-integrations.md)'s rules and criteria to the rows it left to #110, and amends [ADR 0006](0006-flatpak-sandbox.md) (the finish-args the tray adds) and [ADR 0008](0008-session-and-frontends.md) (the desktop's parts are four more). Builds on [ADR 0009](0009-frontend-identity.md) (the owner of the background name runs them). #110 asked for it; #25, #26, #27 and #28 build on it.

## Context
M4 adds a status icon with a menu (#25), start at login and close to tray (#26), global shortcuts (#27) and a notification when kanata fails (#28). [ADR 0013](0013-desktop-integrations.md) fixed the rules (one zbus major, no tokio in the shared crates, typed `#[proxy]` definitions, signals only from the owner of the name, synchronous traits driven by `zbus::block_on` on the session's threads) and the five criteria with their scoring; this record applies them and does not repeat them. The total is `maintenance + 3 x neutrality + Flatpak + parity + weight`, at most 14, and an option with 0 on neutrality is not adopted.

Evidence is marked **run** (this machine: Fedora 45, Plasma 6.8.4 on Wayland, xdg-desktop-portal 1.22.1 with the kde and gtk backends, probed over D-Bus with `gdbus`; nothing was built) or **read** (crates.io metadata, 2026-12-09, not run). The owner asked that nothing be built locally, so the weights of the crates are counted from their declared normal dependencies and not from `cargo tree`. What a Rust spike would add (the lines of our own code, the first Flatpak run) is left to the first PR of each issue, under the checks at the end.

## What the machine says (run)
- **Tray.** `org.kde.StatusNotifierWatcher` has an owner, `IsStatusNotifierHostRegistered` is `true` and `ProtocolVersion` is 0. Its `RegisteredStatusNotifierItems` lists items by their unique name and path (`:1.55/StatusNotifierItem`), not by a well-known name, so an item need not own a name of its own to be shown: a Flatpak that may only talk to the watcher can register.
- **Notifications.** `org.freedesktop.Notifications` is Plasma's (`GetServerInformation`: Plasma, KDE, 6.8.4, spec 1.2) and answers `actions`, `persistence`, `body`, `body-markup` and `icon-static` among its capabilities. The portal `org.freedesktop.portal.Notification` is version 1, served by the gtk backend only (the kde backend does not implement `impl.portal.Notification`).
- **Autostart.** `~/.config/autostart` is what Plasma reads; `org.freedesktop.portal.Background` is version 2 (`RequestBackground`, `SetStatus`) and both backends list `impl.portal.Background`.
- **Shortcuts.** `org.freedesktop.portal.GlobalShortcuts` is version 2 (`CreateSession`, `BindShortcuts`, `ListShortcuts` and the `Activated` signal) and the kde backend implements `impl.portal.GlobalShortcuts`. `org.kde.kglobalaccel` is also on the bus.

## Decision

### Our own zbus code for all four, behind seams
Each integration is a synchronous trait in `crates/session`, with a zbus 6 implementation in the shared crates and a fake, and a part of `Parts` that is `None` where the desktop does not serve it ([ADR 0008](0008-session-and-frontends.md): a part left out is not there). No new crate enters the workspace. The four are created only by the app that owns `dev.marcosfarias.KanataGui.Background` ([ADR 0009](0009-frontend-identity.md)); an app that does not own it has no tray, notifier or shortcuts, and the autostart setting is written by whichever app the user changed it in (it names the frontend's own command).

| Integration | Option | Maint. | Neutr. | Flatpak | Parity | Weight | Total | Decision |
|---|---|---|---|---|---|---|---|---|
| Status icon (#25) | Our own: `org.kde.StatusNotifierItem` and `com.canonical.dbusmenu` over zbus 6 | 0 | 2 | 2 | 2 | 2 | 12 | **Adopted** |
| | ksni 0.3.8 | 2 | 1 | 2 | 1 | 0 | 8 | No |
| | tray-icon 0.28.0 (Linux: libappindicator, GTK) | 2 | 0 | | | | | Excluded |
| | system-tray 0.8.9 | 2 | 1 | 2 | 1 | 0 | 8 | No |
| | KStatusNotifierItem through a C++ shim | | 0 | | | | | Excluded |
| Notifications (#28) | Our own proxy of `org.freedesktop.Notifications` | 1 | 2 | 2 | 2 | 2 | 13 | **Adopted** |
| | notify-rust 4.19.0, feature `z` (zbus 6) | 2 | 1 | 2 | 1 | 1 | 9 | No |
| | The portal `org.freedesktop.portal.Notification` | 1 | 2 | 2 | 1 | 2 | 12 | No |
| | KNotification through a C++ shim | | 0 | | | | | Excluded |
| Autostart (#26) | Our own: the XDG autostart file natively, the Background portal in a Flatpak | 1 | 2 | 2 | 2 | 2 | 13 | **Adopted** |
| | ashpd 0.14.3 (Background portal) | 2 | 1 | 2 | 1 | 1 | 10 | No |
| | The portal everywhere | 1 | 2 | 2 | 1 | 2 | 12 | No |
| Global shortcuts (#27) | Our own proxies of `org.freedesktop.portal.GlobalShortcuts` | 1 | 2 | 2 | 2 | 2 | 13 | **Adopted** |
| | ashpd 0.14.3 (GlobalShortcuts) | 2 | 1 | 2 | 2 | 1 | 11 | No |
| | `org.kde.kglobalaccel` over D-Bus | 1 | 1 | 0 | 1 | 2 | 8 | No |

**Status icon.**
- ksni 0.3.8 (**read**) depends on zbus ^5: a second zbus major, weight 0, and not adopted whatever its total ([ADR 0013](0013-desktop-integrations.md), first rule). It also does not apply the owner rule to the signals it receives, which a test of ours must (#25's seam keeps its own guard). system-tray 0.8.9 is on zbus ^5 and has tokio as a required dependency, and its GTK menu is optional: the same verdict.
- tray-icon 0.28.0 (**read**) takes libappindicator and GTK on Linux (and ksni with a feature): a toolkit and a loop a frontend would have to run, neutrality 0. The KDE frontend is Qt and the headless one has no toolkit.
- Our own: the item is an object serving `org.kde.StatusNotifierItem` (the properties `Category`, `Id`, `Title`, `Status`, `IconName`, `ToolTip` and `Menu`, the methods `Activate`, `SecondaryActivate` and `ContextMenu`, the `New*` signals) and a menu object serving `com.canonical.dbusmenu` (`GetLayout`, `Event`, `AboutToShow`, `LayoutUpdated`, with radio items for the presets). Both are written by hand against the specifications, so maintenance is scored 0: our estimate is over 400 lines, which the first PR of #25 confirms or corrects, and the total (12) leads the alternatives by four points either way. It registers with `RegisterStatusNotifierItem` under its unique name, as the items above do (**run**). The icon names, tooltip and menu entries come from core's tray state (#25), so the seam carries values and no words ([ADR 0011](0011-user-facing-text-in-core.md)).

**Notifications.**
- notify-rust 4.19.0 (**read**) has zbus 6 behind its `z` feature (its default is the `dbus` crate, a C library binding, which is not used), but it opens its own connection, waits for an action by blocking a thread per notification and does not check the owner of the signal: parity 1.
- The portal's `AddNotification` takes actions and gives `ActionInvoked` through the app's `org.freedesktop.Application` ([ADR 0013](0013-desktop-integrations.md), the single instance), but it has no replace-by-id the same way, no close signal, and Plasma's backend does not serve it (**run**): the notification would depend on the gtk backend being installed.
- Our own: `Notify` (with `replaces_id`), `CloseNotification`, `GetCapabilities` and the signals `ActionInvoked` and `NotificationClosed`, accepted only from the current owner of `org.freedesktop.Notifications`. It gives #28 its one notification per failure burst: the next failure of the burst replaces the id. A server without the `actions` capability gets the notification with no button. About 100 lines, maintenance 1.

**Autostart.**
- Natively the file `~/.config/autostart/<frontend app id>.desktop` is written and removed by the seam (XDG Autostart specification, about 60 lines with the `Exec` line quoted). The app owns the file, so `Hidden=true` and the user's own edit of it are read as disabled and as set.
- In a Flatpak the autostart directory is not reachable without a permission, so the seam calls the Background portal: `RequestBackground` with `autostart` and `commandline`, and reads `autostart` back from the `Response`. This is the one place with two implementations, which [ADR 0013](0013-desktop-integrations.md) avoided for systemd; here the portal is the only way in the sandbox and an unproven one natively (below). `core`'s `Sandbox` (`sandbox.rs`) already says which applies.
- ashpd 0.14.3 (**read**) is on zbus ^6 and takes tokio only through a default feature; with `default-features = false` it is async only and brings 5 crates (bitflags, futures-util, getrandom, serde, zbus), for two methods whose `Request`/`Response` handshake we write once for autostart and the shortcuts anyway.
- The portal everywhere is not taken: whether it starts an app that is not a Flatpak, and under which app id, is not shown by the portal's interface, and a desktop without `xdg-desktop-portal` would then have no autostart.
- The command is the frontend's own with the flag that starts it minimised. #26 says `--minimized` and [ADR 0009](0009-frontend-identity.md) says `--autostart` for the exit-when-owned rule: the seam takes the arguments as a value from the session, and #26 reconciles the two names.

**Global shortcuts.**
- The GlobalShortcuts portal is the one source that is toolkit neutral, works in the Flatpak with no permission and is served by Plasma and by GNOME (the kde backend implements it, **run**). The seam does `CreateSession`, `BindShortcuts` for the three actions of #27 with no preferred trigger (they are unassigned), `ListShortcuts` to show what the user assigned, and listens to `Activated` and `ShortcutsChanged`, only from the portal's owner. `CreateSession` and `BindShortcuts` answer on a `Request` object, whose `Response` signal is subscribed before the call, with a `handle_token` we choose, as the portal's documentation asks.
- ashpd would save that handshake but adds 5 crates and is async only, so core would drive its futures: neutrality 1, total 11 against 13.
- `org.kde.kglobalaccel` is KDE only, needs a registered component and the desktop file's id, and a Flatpak would need `--talk-name=org.kde.kglobalaccel`; on Plasma 6 the portal already does it. Not taken, and not a fallback: a desktop with no portal has no global shortcuts, and the settings page says so.

### The seams
They live in `crates/session`, beside the instance and layout seams. Values that cross are Rust types (no strings as keys, [ADR 0008](0008-session-and-frontends.md)); the traits are synchronous and each call is one `zbus::block_on` on a session thread.

- **`Tray`.** `available() -> bool` (a watcher with a registered host exists); `show(&TrayState)` registers on first call and updates the item after; `hide()`. `TrayState` is core's (#25): the icon (on, off, failed), the attention flag, the tooltip and the menu entries, each with the id of the preset it names. A click comes back as `TrayEvent`: `Activate`, `Toggle`, `Preset(id)`, `Open` or `Quit`; the session turns it into a command or an order (`Order::Raise` for Open). When the watcher disappears or has no host, the seam reports it and the session decides what closing the window does (#26); when it comes back, the item is registered again.
- **`Notifier`.** `notify(&Notification) -> NotificationId` (a title, a body and actions as values, plus the id it replaces) and `close(NotificationId)`; events `Action(NotificationId, ActionId)` and `Closed(NotificationId)`. The rule that a burst gives one notification, and that a clean stop gives none, is the session's and is tested against the fake (#28).
- **`Autostart`.** `state() -> AutostartState` (enabled, disabled, or unavailable with a reason) and `set(enabled, &Launch)`, where `Launch` is the arguments of an autostarted run. The file or the portal behind it is chosen once, from the sandbox.
- **`Shortcuts`.** `bind(&[ShortcutAction])` and `assigned() -> Vec<(ShortcutAction, String)>` (the trigger text the desktop shows); events `Activated(ShortcutAction)` and `Changed`; `Unavailable` when there is no portal. The actions are toggle, next preset and previous preset, and the choice of next or previous is core's (#27).
- **Fakes** record the calls and let a test raise each event, including the one from a foreign sender, which a test per real seam on a private bus sends and expects ignored ([ADR 0013](0013-desktop-integrations.md)). The headless frontend takes the fakes, so the scenarios of #25, #26, #27 and #28 need no desktop.

### Flatpak finish-args
Added to [ADR 0006](0006-flatpak-sandbox.md)'s list, per frontend ([ADR 0009](0009-frontend-identity.md)):
- Tray: `--talk-name=org.kde.StatusNotifierWatcher`. The item registers under its unique name (**run**), so no `--own-name=org.kde.StatusNotifierItem-*` is added.
- Notifications: none. `org.freedesktop.Notifications` is one of the names a Flatpak may talk to by default (**read**, Flatpak's built-in session policy; #28's manual check in the Flatpak confirms it, and if it does not hold, `--talk-name=org.freedesktop.Notifications` is added there).
- Autostart: none. The portal is reachable by every Flatpak.
- Shortcuts: none, for the same reason. `--talk-name=org.kde.kglobalaccel` is not added.

## Consequences
- No crate is added: the seams use the zbus 6 that [ADR 0013](0013-desktop-integrations.md) put in the workspace. Two things are written by hand and tracked against their specifications: the StatusNotifierItem with dbusmenu, and the portal's `Request` handshake (shared by autostart and shortcuts, so written once).
- The tray is the largest piece of our own code in M4. If it grows past what the first PR estimates, adopting ksni is a row change once it is on zbus 6, not a new seam.
- A desktop with no StatusNotifierWatcher has no tray and closing quits (#25, #26); with no GlobalShortcuts portal there are no global shortcuts; with no notification server, a failure shows in the window and the tray only.
- GNOME shows no tray without an extension; the seam reports that no host exists and the app behaves as on any desktop without one.
- [ADR 0006](0006-flatpak-sandbox.md)'s finish-args gain one entry. [ADR 0015](0015-packaging.md)'s list of finish-args follows it when #25 lands.
- Checks left to the issues, each marked on its issue as the thing a spike would have shown: #25 counts the lines of the item and the menu and reads the Flatpak run; #28 confirms the default notification access in a Flatpak; #26 reads the Background portal's answer in a Flatpak; #27 reads `Activated` on Plasma with the window closed.

## Alternatives considered
- **ksni or tray-icon behind the seam:** ksni is on zbus 5; tray-icon takes GTK. Revisit ksni when it moves to zbus 6.
- **KDE Frameworks through a C++ shim** (KStatusNotifierItem, KNotification, KGlobalAccel): ties the behaviour to one toolkit, as [ADR 0013](0013-desktop-integrations.md) found; the headless and GNOME frontends would each rewrite it.
- **The Notification portal:** served only by the gtk backend on Plasma (**run**).
- **The Background portal everywhere:** unproven for an app that is not a Flatpak.
- **ashpd for the two portals:** 5 more crates and futures that core would drive, to save one handshake we write once.
- **A tray owned by whichever frontend is open:** [ADR 0009](0009-frontend-identity.md) rejected it; one owner of the background name runs the seams.
