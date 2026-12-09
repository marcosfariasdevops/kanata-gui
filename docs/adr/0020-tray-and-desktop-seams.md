# 0020: Tray, notifications, autostart and global shortcuts are our own zbus code behind four session seams

Status: accepted, 2026-12-09. Applies [ADR 0013](0013-desktop-integrations.md)'s rules and criteria to the rows it left to #110, and amends [ADR 0006](0006-flatpak-sandbox.md) (the finish-args the tray adds) and [ADR 0008](0008-session-and-frontends.md) (the desktop's parts are four more). Builds on [ADR 0009](0009-frontend-identity.md) (the owner of the background name runs them). #110 asked for it; #25, #26, #27 and #28 build on it.

## Context
M4 adds a status icon with a menu (#25), start at login and close to tray (#26), global shortcuts (#27) and a notification when kanata fails (#28). [ADR 0013](0013-desktop-integrations.md) fixed the rules (one zbus major, no tokio in the shared crates, typed `#[proxy]` definitions, signals only from the owner of the name, synchronous traits driven by `zbus::block_on` on the session's threads) and the five criteria with their scoring; this record applies them and does not repeat them. The total is `maintenance + 3 x neutrality + Flatpak + parity + weight`, at most 14, and an option with 0 on neutrality is not adopted.

Evidence is marked **run** (this machine: Fedora 45, Plasma 6.8.4 on Wayland, xdg-desktop-portal 1.22.1 with the kde and gtk backends, probed over D-Bus with `gdbus`; nothing was built) or **read** (crates.io metadata, 2026-12-09, not run). The owner asked that nothing be built locally, so the weights of the crates are counted from their declared normal dependencies and not from `cargo tree`. The build spikes the issue asked for are deferred to #25 to #28, which each start with one (the lines of our own code, a run in a Flatpak); the D-Bus probes below stand in for them here, and the checks at the end say what each issue confirms.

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
| Status icon (#25) | Our own: `org.kde.StatusNotifierItem` and `com.canonical.dbusmenu` over zbus 6 | 0 | 2 | 1 | 2 | 2 | 11 | **Adopted** |
| | ksni 0.3.8 | 2 | 1 | 2 | 1 | 0 | 8 | No |
| | tray-icon 0.28.0 (Linux: libappindicator, GTK) | 2 | 0 | | | | | Excluded |
| | system-tray 0.8.9 | 2 | 1 | 2 | 1 | 0 | 8 | No |
| | KStatusNotifierItem through a C++ shim | | 0 | | | | | Excluded |
| Notifications (#28) | Our own proxy of `org.freedesktop.Notifications` | 1 | 2 | 2 | 2 | 2 | 13 | **Adopted** |
| | notify-rust 4.19.0, feature `z` (zbus 6) | 2 | 1 | 2 | 1 | 1 | 9 | No |
| | The portal `org.freedesktop.portal.Notification` | 1 | 2 | 2 | 1 | 2 | 12 | No |
| | KNotification through a C++ shim | | 0 | | | | | Excluded |
| Autostart (#26) | Our own: the XDG autostart file natively, the Background portal in a Flatpak | 1 | 2 | 2 | 2 | 2 | 13 | **Adopted** |
| | ashpd 0.14.3 (Background portal) | 2 | 1 | 2 | 1 | 1 | 9 | No |
| | The portal everywhere | 1 | 2 | 2 | 1 | 2 | 12 | No |
| Global shortcuts (#27) | Our own proxies of `org.freedesktop.portal.GlobalShortcuts` | 1 | 2 | 2 | 2 | 2 | 13 | **Adopted** |
| | ashpd 0.14.3 (GlobalShortcuts) | 2 | 1 | 2 | 2 | 1 | 10 | No |
| | `org.kde.kglobalaccel` over D-Bus | 1 | 1 | 0 | 1 | 2 | 7 | No |

**Status icon.**
- ksni 0.3.8 (**read**) depends on zbus ^5: a second zbus major, weight 0, and not adopted whatever its total ([ADR 0013](0013-desktop-integrations.md), first rule). system-tray 0.8.9 is on zbus ^5 and has tokio as a required dependency, and its GTK menu is optional: the same verdict.
- tray-icon 0.28.0 (**read**) takes libappindicator and GTK on Linux (and ksni with a feature): a toolkit and a loop a frontend would have to run, neutrality 0. The KDE frontend is Qt and the headless one has no toolkit.
- Our own: the item is an object serving `org.kde.StatusNotifierItem` (the properties `Category`, `Id`, `Title`, `Status`, `IconName`, `ToolTip` and `Menu`, the methods `Activate`, `SecondaryActivate` and `ContextMenu`, the `New*` signals) and a menu object serving `com.canonical.dbusmenu` (`GetLayout`, `Event`, `AboutToShow`, `LayoutUpdated`, with radio items for the presets). Both are written by hand against the specifications, so maintenance is scored 0: our estimate is over 400 lines, which the first PR of #25 confirms or corrects, and the total (11, with Flatpak scored 1 because the registration below is unverified) leads the alternatives by three points either way. It registers with `RegisterStatusNotifierItem` under its unique name, as the items above do (**run**). The icon names, tooltip and menu entries come from core's tray state (#25), so the seam carries values and no words ([ADR 0011](0011-user-facing-text-in-core.md)).

**Notifications.**
- notify-rust 4.19.0 (**read**) has zbus 6 behind its `z` feature (its default is the `dbus` crate, a C library binding, which is not used), but it opens its own connection, waits for an action by blocking a thread per notification and does not check the owner of the signal: parity 1.
- The portal's `AddNotification` takes actions and gives `ActionInvoked` through the app's `org.freedesktop.Application` ([ADR 0013](0013-desktop-integrations.md), the single instance), but Plasma's backend does not serve it (**run**): the notification would depend on the gtk backend being installed.
- Our own: `Notify` (with `replaces_id`), `CloseNotification`, `GetCapabilities` and the signals `ActionInvoked` and `NotificationClosed`, accepted only from the current owner of `org.freedesktop.Notifications`. It gives #28 its one notification per failure burst: the next failure of the burst replaces the id. A server without the `actions` capability gets the notification with no button. About 100 lines, maintenance 1.

**Autostart.**
- Natively the file `~/.config/autostart/<frontend app id>.desktop` is written and removed by the seam (XDG Autostart specification, about 60 lines with the `Exec` line quoted). The app owns the file, so `Hidden=true` and the user's own edit of it are read as disabled and as set.
- In a Flatpak the autostart directory is not reachable without a permission, so the seam calls the Background portal: `RequestBackground` with `autostart` and `commandline`, and reads `autostart` back from the `Response`. This is the one place with two implementations, which [ADR 0013](0013-desktop-integrations.md) avoided for systemd; here the portal is the only way in the sandbox and an unproven one natively (below). `core`'s `Sandbox` (`sandbox.rs`) already says which applies.
- ashpd 0.14.3 (**read**) is on zbus ^6 and takes tokio only through a default feature; tokio is one of its optional dependencies, it is async only, and it has five required direct dependencies (bitflags, futures-util, getrandom, serde, zbus; their own trees are not counted), for two methods whose `Request`/`Response` handshake we write once for autostart and the shortcuts anyway.
- The portal everywhere is not taken: whether it starts an app that is not a Flatpak, and under which app id, is not shown by the portal's interface, and a desktop without `xdg-desktop-portal` would then have no autostart.
- The flag is `--autostart`, as [ADR 0009](0009-frontend-identity.md) has it: the desktop file's `Exec` (and the portal's `commandline`) is the frontend's own command with `--autostart`, which exits with code 0 when the background name is already owned and also starts with the tray only (as #26 asks of `--minimized`). `--minimized` stays a flag for a manual launch with the same start. `Launch` carries the frontend's executable (or, in a Flatpak, the app id) and that one flag, `autostart: true`; the seam builds the `Exec` line from it. #26 uses the one name.

**Global shortcuts.**
- The GlobalShortcuts portal is the one source that is toolkit neutral, works in the Flatpak with no permission and is served by Plasma (the kde backend implements it, **run**; other desktops are not checked here). The seam does `CreateSession`, `BindShortcuts` for the three actions of #27 with no preferred trigger (they are unassigned), `ListShortcuts` to show what the user assigned, and listens to `Activated` and `ShortcutsChanged`, only from the portal's owner. `CreateSession` and `BindShortcuts` answer on a `Request` object, whose `Response` signal is subscribed before the call, with a `handle_token` we choose, as the portal's documentation asks.
- ashpd would save that handshake but has five direct dependencies and is async only, so core would drive its futures: neutrality 1, total 10 against 13.
- `org.kde.kglobalaccel` is KDE only, needs a registered component and the desktop file's id, and a Flatpak would need `--talk-name=org.kde.kglobalaccel`; on Plasma 6 the portal already does it. Not taken, and not a fallback: a desktop with no portal has no global shortcuts, and the settings page says so.

### The seams
They live in `crates/session`, beside the instance and layout seams. Values that cross are Rust types (no strings as keys, [ADR 0008](0008-session-and-frontends.md)); the traits are synchronous and each call is one `zbus::block_on` on a session thread.

- **`Tray`.** `available() -> bool` (a watcher with a registered host exists); `show(&TrayState)` registers on first call and updates the item after; `hide()`. `TrayState` is core's (#25): the icon (on, off, failed), the attention flag, the tooltip and the menu entries, each with the id of the preset it names. A click comes back as `TrayEvent`: `Activate`, `Toggle`, `Preset(id)`, `Open` or `Quit`; the session turns it into a command or an order (`Order::Raise` for Open). When the watcher disappears or has no host, the seam reports it and the session decides what closing the window does (#26); when it comes back, the item is registered again.
- **`Notifier`.** `notify(&Notification) -> NotificationId` (a title, a body and actions as values, plus the id it replaces) and `close(NotificationId)`; events `Action(NotificationId, ActionId)` and `Closed(NotificationId)`. The rule that a burst gives one notification, and that a clean stop gives none, is the session's and is tested against the fake (#28).
- **`Autostart`.** `state() -> AutostartState` (enabled, disabled, or unavailable with a reason) and `set(enabled, &Launch)`, where `Launch` is the arguments of an autostarted run. The file or the portal behind it is chosen once, from the sandbox.
- **`Shortcuts`.** `bind(&[ShortcutAction])` and `assigned() -> Vec<(ShortcutAction, String)>` (the trigger text the desktop shows); events `Activated(ShortcutAction)` and `Changed`; `Unavailable` when there is no portal. The actions are toggle, next preset and previous preset, and the choice of next or previous is core's (#27).
- **How events reach the session.** Each seam is built with a `Sender` of its own event type (`TrayEvent`, notification `Action` and `Closed`, shortcut `Activated` and `Changed`), as the instance seam hands activations to `Session::serve`. A helper thread of the seam, started at construction, holds the connection, the signal streams and the owner guard of [ADR 0013](0013-desktop-integrations.md) inside one `zbus::block_on`, and forwards only events from the current owner of the name. The session's own thread drains the receivers in its loop beside its other inputs and turns each event into a command, an order or a state change; no seam calls into the session, and a frontend never sees a seam's event. The `Parts` entries are `Option<Arc<dyn Tray + Send + Sync>>` and likewise for the other three: `None` is "this desktop does not serve it", and the `Option` is a new convention (the existing parts are never absent).
- **Calls that can prompt.** `Autostart::set` through the portal and `Shortcuts::bind` can open a desktop dialog and answer only when the user does. They run on a thread of their own, never the session's tick thread, with a timeout (a minute, as a user may take that long), and the call returns at once. While one is pending the seam's state is `Pending` (autostart: `AutostartState::Pending`; shortcuts: no actions assigned yet and `Changed` when the answer arrives); the settings page shows the toggle as unchanged and busy. A timeout or a refusal becomes `Unavailable` or `Disabled` with its reason, in core's words.
- **Text and trust.** The notification's title, body and buttons, the tray's tooltip and menu entries and the shortcuts' descriptions are core `Message`s ([ADR 0011](0011-user-facing-text-in-core.md)); a seam carries the translated text and never composes any. The StatusNotifierItem and dbusmenu objects are served on the user's session bus, so they trust any process of the same user, as the background name does ([ADR 0009](0009-frontend-identity.md)): such a process can already end the app or edit its files, and calling `Activate` or an entry gains it nothing over kanata.
- **Fakes** record the calls and let a test raise each event, including the one from a foreign sender, which a test per real seam on a private bus sends and expects ignored ([ADR 0013](0013-desktop-integrations.md)). The headless frontend takes the fakes, so the scenarios of #25, #26, #27 and #28 need no desktop.

### Flatpak finish-args
Added to [ADR 0006](0006-flatpak-sandbox.md)'s list, per frontend ([ADR 0009](0009-frontend-identity.md)):
- Tray: `--talk-name=org.kde.StatusNotifierWatcher`. Plasma lists items registered by unique name (**run**, natively), but a registration from inside a sandbox, with the item's reads and calls going through the bus proxy, is **unverified**. #25's first Flatpak run decides; if the item is not shown, the fallback is `--own-name=org.kde.StatusNotifierItem-*` added beside the talk-name, and this record's tray row stays scored 1 for Flatpak.
- Notifications: `--talk-name=org.freedesktop.Notifications`, unless #28's run in a Flatpak shows the sandbox's default policy already allows it, when it is dropped. Not verified here.
- Autostart: none. The portal is reachable by every Flatpak.
- Shortcuts: none, for the same reason. `--talk-name=org.kde.kglobalaccel` is not added.

## Consequences
- No crate is added: the seams use the zbus 6 that [ADR 0013](0013-desktop-integrations.md) put in the workspace. Two things are written by hand and tracked against their specifications: the StatusNotifierItem with dbusmenu, and the portal's `Request` handshake (shared by autostart and shortcuts, so written once).
- The tray is the largest piece of our own code in M4. If it grows past what the first PR estimates, adopting ksni is a row change once it is on zbus 6, not a new seam.
- A desktop with no StatusNotifierWatcher has no tray and closing quits (#25, #26); with no GlobalShortcuts portal there are no global shortcuts; with no notification server, a failure shows in the window and the tray only.
- [ADR 0006](0006-flatpak-sandbox.md)'s finish-args gain one or two entries (the tray's watcher, and the notification name until #28 shows it is not needed). [ADR 0015](0015-packaging.md)'s list of finish-args follows it when #25 lands.
- Checks left to the issues, each marked on its issue as the thing a spike would have shown: #25 counts the lines of the item and the menu and reads the Flatpak run; #28 confirms the notification access in a Flatpak; #26 reads the Background portal's answer in a Flatpak; #27 reads `Activated` on Plasma with the window closed.

## Alternatives considered
- **ksni or tray-icon behind the seam:** ksni is on zbus 5; tray-icon takes GTK. Revisit ksni when it moves to zbus 6.
- **KDE Frameworks through a C++ shim** (KStatusNotifierItem, KNotification, KGlobalAccel): ties the behaviour to one toolkit, as [ADR 0013](0013-desktop-integrations.md) found; the headless and GNOME frontends would each rewrite it.
- **The Notification portal:** served only by the gtk backend on Plasma (**run**).
- **The Background portal everywhere:** unproven for an app that is not a Flatpak.
- **ashpd for the two portals:** five more direct dependencies and futures that core would drive, to save one handshake we write once.
- **A tray owned by whichever frontend is open:** [ADR 0009](0009-frontend-identity.md) rejected it; one owner of the background name runs the seams.
