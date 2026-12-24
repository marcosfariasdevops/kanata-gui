# 0035: The screenshots show Breeze

Status: accepted, 2026-12-24. #263 asked for it. It replaces the style and the pages of [ADR 0028](0028-screenshots-in-the-tree.md); the rest of that decision stands.

## Context
ADR 0028 takes the screenshots in Qt's fallback style. The pages now have buttons that are only an icon, and icons in the sidebar and the menus ([ADR 0034](0034-kanata-state-in-the-top-bar.md)). The fallback style has no icon theme, so those buttons are blank in it, and a software centre would show an app that looks unlike what its user gets.

## Decision
- **The program asks for Breeze.** `crates/frontend-kde/examples/screenshots.rs` still runs offscreen on the session's fakes, with the KDE platform theme and the `org.kde.desktop` style.
- **The box has Breeze.** `containers/ci.Containerfile` installs the style and its icons in the box's stage only; no CI job needs them.
- **The home directory is empty.** `scripts/dev/screenshots.sh` gives the run a configuration directory of its own, so the developer's colours stay out, and puts the app's icon where an install would.
- **The pages** are Setup, Keyboard, the key edit dialog, the keep-or-revert banner and Presets.

## Consequences
- The screenshots look like the app on a Plasma desktop with its default theme.
- A new Breeze release changes them a little at the next take.
