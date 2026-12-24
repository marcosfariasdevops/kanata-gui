# 0028: The screenshots are made by a program and kept in the tree

Status: accepted, 2026-12-09. #64 and #109 asked for them.

## Context
The metainfo needs screenshots for software centres and Flathub's quality guidelines, and the user guide shows the main pages. Screenshots taken by hand drift from the app, show the machine's own keyboard, theme and kanata, and are rarely taken again. The smoke test already runs the window offscreen on the session's fakes and presses its actions by name.

## Decision
- **A program takes them.** `crates/frontend-kde/examples/screenshots.rs` runs the window offscreen on the fakes, as the smoke test does, with a fixed language, scale and style, walks the main pages (Getting started, Keyboard, the key edit panel, the keep-or-revert prompt, Presets) and writes each as a PNG of what the window drew. `scripts/dev/screenshots.sh` runs it into `docs/screenshots/`.
- **The PNGs are kept in the tree.** The metainfo's `<screenshots>` point at them on `master` through `raw.githubusercontent.com`, and the user guide links them.
- **They are taken again by hand** when a page's look changes: run the script in the box and commit the files.

## Consequences
- Nothing of the machine shows in them, and they need no display or desktop session.
- The metainfo's URLs work once the files are on `master`; a release of `dev` before then points at files that do not exist yet.
- They show Qt's offscreen platform with the fallback style, not Breeze: what a user sees has the desktop's style.
- The PNGs make the repository larger at each new take; they are kept small by the window's fixed size.
