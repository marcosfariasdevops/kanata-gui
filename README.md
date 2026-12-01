# kanata-gui

A KDE desktop GUI for [kanata](https://github.com/jtroo/kanata), built with Rust, [CXX-Qt](https://github.com/KDAB/cxx-qt) and [Kirigami](https://develop.kde.org/frameworks/kirigami/).

Manage kanata configuration files (`.kbd`), validate them, and start, stop and reload kanata (a systemd user service), with its log in view.

## Build

Fedora:

```sh
sudo dnf install qt6-qtbase-devel qt6-qtdeclarative-devel kf6-kirigami-devel kanata
cargo run
```

CXX-Qt finds Qt through `qmake6`; set `QMAKE=/path/to/qmake6` if it is not on `PATH`.
