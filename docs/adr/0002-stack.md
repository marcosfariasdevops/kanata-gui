# 0002: Rust, CXX-Qt and Kirigami

Status: accepted, 2026-12-01; amended by [ADR 0008](0008-session-and-frontends.md): the workspace is shared crates (`crates/core` and the session) and thin frontends, `crates/app` becomes the KDE frontend beside a headless one, the stack is the KDE frontend's, and its `main` creates a `QApplication`; amended by [ADR 0011](0011-user-facing-text-in-core.md): user-facing text lives in core's gettext catalog, not in the QML, and ki18n is not used.

## Context
Kanata is a KDE desktop app. KDE apps use Qt Quick with Kirigami for their UI; the logic needs a language that is safe around parsing untrusted input and running other programs.

## Decision
- The UI is QML with Kirigami, following the KDE Human Interface Guidelines.
- The logic is Rust. CXX-Qt exposes Rust QObjects to QML through `#[cxx_qt::bridge]` modules.
- A Cargo workspace: `crates/core` (plain Rust, no Qt, where the logic and nearly all tests live) and `crates/app` (the bridges, the QML module and `main`). Bridges convert types and forward to `core`.
- clippy runs its `all` and `pedantic` groups with warnings as errors; `qmllint` checks every QML file.

## Consequences
- `core` builds and tests without Qt; `app` needs Qt 6 and Kirigami's development packages, which the dev box has ([ADR 0001](0001-dev-box.md)).
- CXX-Qt's API moves between minor versions; an upgrade is its own change.

## Alternatives
- C++ with Qt and KF6: the KDE default, without Rust's safety for the logic.
- Python with PySide6: quick to start, harder to keep correct as the app grows, and slower to start.
