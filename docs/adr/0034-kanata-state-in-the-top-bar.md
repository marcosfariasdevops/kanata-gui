# 0034: kanata's state is a menu in the top bar; the sidebar holds pages only

Status: accepted, 2026-12-24. Builds on [ADR 0008](0008-session-and-frontends.md) and [ADR 0031](0031-gnome-frontend-stack.md).

## Context
kanata's state, Start and Stop stood in a second toolbar over the whole window, above the sidebar and the page's own toolbar, and the Keyboard page said the connection and the layer again (#263). The sidebar mixed pages with commands, what kanata needs was split over two pages, Getting started and Setup, and a preset's row carried up to seven buttons. Neither desktop's guidelines have such a window: a page has one top bar, a sidebar goes to places, and a row has one or two controls.

## Decision
- **kanata's state is a button at the end of the top bar, on every page.** It says the unit's state with its icon; its menu says the link to kanata and has Start, or Restart, and Stop. What is wrong with kanata is a banner under the top bar. The words and what is offered are the session's (`KanataWords`, `Offer`).
- **The sidebar holds pages only**: Keyboard, Presets and Preset settings, with Setup, Settings and About at its foot where the desktop has them as pages. On GNOME, Preferences and About are dialogs that the main menu opens, with Copy diagnostics. Quit has its key (Ctrl+Q) and the tray menu's item.
- **One Setup page** holds the checks, a row each, the keyboard access and, in its menu, the undo and Copy diagnostics. The window opens on it while a check fails, and only then does it offer Continue.
- **A row has at most two controls**: a preset's Apply, or the word Active for the one kanata runs, and a menu for the rest. The layers are tabs, with a button that adds one and a menu for the shown one.
- **The action of a key is chosen from a list**, not from a radio button for each of the fourteen.
- **The changes of the preset stay in one place of the window**, the same on the Keyboard page and the Preset settings page: a banner under the top bar on KDE, a bar at the bottom on GNOME, where a banner has one button.

## Consequences
- The state and the way to stop kanata are in sight on every page, in the place the desktop keeps for a page's actions, and take no row of their own.
- A page that is added has to put the state's button and the banners in its top bar (`KanataAction` and `KanataBanners` on KDE); GNOME's window has one top bar for every page.
- The active layer is read on its tab. While another preset is shown than the one kanata runs, no tab is marked.
- An action that left the row for its menu takes one more click.

## Alternatives considered
- Keeping the toolbar over the window: two toolbars, one over the other, and Kirigami moves the window's header with the sidebar, which had to be undone by hand.
- The state at the foot of the sidebar: a narrow window hides the sidebar, and with it the way to stop kanata.
- A page of its own for kanata: two more clicks for what matters when the keyboard misbehaves.
