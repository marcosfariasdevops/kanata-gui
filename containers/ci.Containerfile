# why: one file, one stage per image (ADR 0008), so the CI jobs and the dev toolbox (scripts/dev/box) run the same tools:
# - base: no Qt, no KDE and no GTK. The shared crates and the headless frontend build and are tested here, and every check that needs
#   no toolkit runs here, so the image itself holds the frontend boundary.
# - kde: base with Qt and Kirigami, where the KDE frontend's job runs. A new frontend is a stage FROM base.
# - gnome: base with GTK 4, libadwaita and blueprint-compiler, where the GNOME frontend's job runs.
# - box: the last stage, built from every frontend's stage, the dev toolbox's; it keeps running everything.
# scripts/ci/image.sh builds each on the runner's host as localhost/kanata-gui-ci-<stage>:<hash>, the box localhost/kanata-gui-ci:<hash>,
# <hash> being this file's; after a change here, sh scripts/ci/image.sh --pin writes the new tag into the workflows.
FROM registry.fedoraproject.org/fedora-toolbox:45 AS base
# why: a pipe in a RUN fails when any command in it fails, not only the last (hadolint DL4006)
SHELL ["/bin/bash", "-o", "pipefail", "-c"]
# why: gitleaks, and the lint of scripts/check/lint.sh: ShellCheck, hadolint and codespell from the distro. zstd is for actions/cache, which
# packs the jobs' caches with it when the container has it and with gzip, four times slower to unpack, when not
RUN dnf install -y --setopt=install_weak_deps=False git zstd gitleaks ShellCheck hadolint codespell python3-pip curl && dnf clean all
# why: actionlint (a release binary, checked against its sha256) and zizmor (a wheel, pinned with its hash) are not packaged
RUN curl -fsSL -o /tmp/actionlint.tar.gz https://github.com/rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_linux_amd64.tar.gz \
 && echo '8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8  /tmp/actionlint.tar.gz' | sha256sum -c - \
 && tar -xzf /tmp/actionlint.tar.gz -C /usr/local/bin actionlint && rm /tmp/actionlint.tar.gz \
 && echo 'zizmor==1.33.1 --hash=sha256:49eb92a95347e7da58c3123e4d5b297dbb6fe8ecc328e9db68df14c08e25e151' \
      | pip install --quiet --no-cache-dir --no-deps --break-system-packages --require-hashes -r /dev/stdin
# why: dbus-daemon is the private bus the D-Bus seam's tests run against (crates/core/src/service/dbus/tests.rs)
RUN dnf install -y --setopt=install_weak_deps=False rust cargo clippy rustfmt gcc mold dbus-daemon && dnf clean all
# kanata at the tag third_party/kanata pins (docs/kanata.md), for the tests that run the real binary. Default features,
# so the TCP server is in and cmd is not. Beside it kanata_simulated_input, upstream's input simulator, which runs a config
# against a script of key events and prints what kanata would send (the tap-hold tests of #33).
RUN git clone -q --depth 1 --branch v1.12.0 https://github.com/jtroo/kanata /tmp/kanata \
 && CARGO_HOME=/tmp/cargo cargo install -q --locked --root /usr/local --path /tmp/kanata \
 && CARGO_HOME=/tmp/cargo cargo install -q --locked --root /usr/local --path /tmp/kanata/simulated_input \
 && rm -rf /tmp/kanata /tmp/cargo /usr/local/.crates.toml /usr/local/.crates2.json
# why: the text catalog's tools (xgettext, msgfmt, msgmerge, msgfilter: scripts/i18n and scripts/check/i18n.sh, ADR 0011), Python for
# the check, and Portuguese's locale so the pt_BR test can setlocale; gettext-rs reads the catalog through glibc's own libintl
RUN dnf install -y --setopt=install_weak_deps=False gettext python3 perl-interpreter glibc-langpack-pt && dnf clean all
# why: the key labels (ADR 0005, #56): core's xkbcommon crate links libxkbcommon through pkg-config and compiles keymaps from
# xkeyboard-config's data, so the base image, where core is built and tested, has both
RUN dnf install -y --setopt=install_weak_deps=False libxkbcommon-devel xkeyboard-config && dnf clean all
# why: the lints of the install layout (scripts/check/install.sh, #58): desktop-file-validate, appstreamcli, and udevadm verify and
# systemd-sysusers for the udev rule and the sysusers entry of ADR 0014 (systemd-udev brings systemd, which replaces the image's
# standalone sysusers), and polkit for the DTD its policies are validated against (policyconfig-1.dtd)
RUN dnf install -y --setopt=install_weak_deps=False desktop-file-utils appstream systemd-udev polkit && dnf clean all
# why: reuse lints the licensing of every tracked file against REUSE.toml (scripts/check/reuse.sh), pinned since a newer release can
# change what it reports; cargo deny audits the crates for advisories, licences and sources (deny.toml)
RUN dnf install -y --setopt=install_weak_deps=False reuse-6.3.0 cargo-deny && dnf clean all
# why: line coverage of crates/core (scripts/check/coverage.sh, docs/testing.md). cargo-llvm-cov is not packaged: a release binary,
# checked against its sha256; llvm gives it llvm-cov and llvm-profdata (LLVM_COV and LLVM_PROFDATA point it at them)
RUN dnf install -y --setopt=install_weak_deps=False llvm \
 && curl -fsSL -o /tmp/llvm-cov.tar.gz https://github.com/taiki-e/cargo-llvm-cov/releases/download/v0.9.2/cargo-llvm-cov-x86_64-unknown-linux-gnu.tar.gz \
 && echo '1e0ed5c64f11e9217f7b9d7c776b3125eab26f27d49313919c909881a2fc7cff  /tmp/llvm-cov.tar.gz' | sha256sum -c - \
 && tar -xzf /tmp/llvm-cov.tar.gz -C /usr/local/bin cargo-llvm-cov && rm /tmp/llvm-cov.tar.gz && dnf clean all
ENV LLVM_COV=/usr/bin/llvm-cov LLVM_PROFDATA=/usr/bin/llvm-profdata
# why: the SBOMs of a release (scripts/release/sbom.sh, run by .forgejo/workflows/release.yml's sbom job in this image)
RUN dnf install -y --setopt=install_weak_deps=False cargo-cyclonedx && dnf clean all
# why: the Flatpak's cargo-sources.json is made from the two lockfiles by flatpak-cargo-generator (scripts/package/cargo-sources.sh) and
# checked against them (scripts/check/flatpak.sh, ADR 0016); not packaged, so a pinned flatpak-builder-tools commit, checked against its hash
RUN dnf install -y --setopt=install_weak_deps=False python3-aiohttp python3-tomlkit \
 && curl -fsSL -o /usr/local/bin/flatpak-cargo-generator \
      https://raw.githubusercontent.com/flatpak/flatpak-builder-tools/9d86d336a39b9af38b86f114b6ce5820fe260f91/cargo/flatpak-cargo-generator.py \
 && echo '0a2db6be87d75910facef28ab46d4d6460802e8419ab850d0caa6a364d26b380  /usr/local/bin/flatpak-cargo-generator' | sha256sum -c - \
 && chmod +x /usr/local/bin/flatpak-cargo-generator && dnf clean all

FROM base AS kde
# why: ccache keeps the C++ objects of cxx-qt's build script between CI runs (the kde job's CC/CXX, ADR 0021)
RUN dnf install -y --setopt=install_weak_deps=False gcc-c++ ccache \
      qt6-qtbase-devel qt6-qtdeclarative-devel kf6-kirigami-devel kf6-qqc2-desktop-style mesa-dri-drivers \
 && dnf clean all
# Qt Widgets comes with qt6-qtbase-devel; Plasma's platform theme draws the KDE frontend's QApplication in the
# org.kde.desktop style when the box runs on a Plasma session (ADR 0008).
RUN dnf install -y --setopt=install_weak_deps=False plasma-integration qt6-qtwayland && dnf clean all

FROM base AS gnome
# why: the GNOME frontend (ADR 0031): GTK 4 and libadwaita to link, blueprint-compiler for its .blp files (its build script and
# scripts/check/blueprint.sh), glib2-devel for glib-compile-resources; Xvfb, xauth (xvfb-run's) and Mesa so its tests open its windows
# under a display
RUN dnf install -y --setopt=install_weak_deps=False gtk4-devel libadwaita-devel blueprint-compiler glib2-devel \
      xorg-x11-server-Xvfb xorg-x11-xauth mesa-dri-drivers \
 && dnf clean all

# why: the dev toolbox, built from every frontend's stage: each new frontend's toolkit is installed here too
FROM kde AS box
# why: the screenshots show the app in Breeze with its icons (scripts/dev/screenshots.sh, ADR 0035)
RUN dnf install -y --setopt=install_weak_deps=False plasma-breeze-qt6 plasma-breeze-common breeze-icon-theme && dnf clean all
# why: the gnome stage's packages, the GNOME frontend's toolkit
RUN dnf install -y --setopt=install_weak_deps=False gtk4-devel libadwaita-devel blueprint-compiler glib2-devel \
      xorg-x11-server-Xvfb xorg-x11-xauth mesa-dri-drivers \
 && dnf clean all
