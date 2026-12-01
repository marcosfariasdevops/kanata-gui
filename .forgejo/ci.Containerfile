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
