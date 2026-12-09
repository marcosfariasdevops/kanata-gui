# why: one image for the CI job and the dev toolbox (scripts/dev/box), so both run the same tools.
# scripts/ci/image.sh builds it on the runner's host; bump the image tag in .forgejo/workflows/ci.yml with any change here.
# standard:begin base
FROM registry.fedoraproject.org/fedora-toolbox:45
RUN dnf install -y --setopt=install_weak_deps=False git gitleaks && dnf clean all
# standard:end base
# standard:begin rust-kirigami
RUN dnf install -y --setopt=install_weak_deps=False rust cargo clippy rustfmt gcc-c++ mold \
      qt6-qtbase-devel qt6-qtdeclarative-devel kf6-kirigami-devel kf6-qqc2-desktop-style mesa-dri-drivers \
 && dnf clean all
# standard:end rust-kirigami
# Qt Widgets comes with qt6-qtbase-devel; Plasma's platform theme draws the KDE frontend's QApplication in the
# org.kde.desktop style when the box runs on a Plasma session (ADR 0008).
RUN dnf install -y --setopt=install_weak_deps=False plasma-integration qt6-qtwayland && dnf clean all
# kanata at the tag third_party/kanata pins (docs/kanata.md), for the tests that run the real binary. Default features,
# so the TCP server is in and cmd is not.
RUN git clone -q --depth 1 --branch v1.12.0 https://github.com/jtroo/kanata /tmp/kanata \
 && CARGO_HOME=/tmp/cargo cargo install -q --locked --root /usr/local --path /tmp/kanata \
 && rm -rf /tmp/kanata /tmp/cargo /usr/local/.crates.toml /usr/local/.crates2.json
