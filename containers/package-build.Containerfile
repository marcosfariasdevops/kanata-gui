# why: the image scripts/package/run.sh builds a target's packages in: the target's pinned base (scripts/package/image.sh) with the
# build dependencies scripts/package/deps.sh lists for one part (a frontend, or common) installed by scripts/package/setup.sh, which
# records the list so scripts/package/build.sh fails on an image made from another one. The image is the system half of the fetch
# step; the build then runs in it with the network off (docs/adr/0016-reproducible-offline-builds.md). run.sh builds it from a
# context of the four files copied below, so a change to them rebuilds it and nothing else does.
ARG BASE
# hadolint ignore=DL3006
FROM $BASE
# why: Debian and Ubuntu install RUST_TOOLCHAIN through rustup (setup.sh); the toolchain stays in the image, where the build finds it
ENV RUSTUP_HOME=/usr/local/rustup
COPY packaging/package.env /usr/src/setup/packaging/package.env
COPY scripts/package/family.sh scripts/package/deps.sh scripts/package/dnf.sh scripts/package/setup.sh /usr/src/setup/scripts/package/
ARG PART=kde
RUN sh /usr/src/setup/scripts/package/setup.sh "$PART" && rm -rf /usr/src/setup
