#!/bin/sh
# Prints the container image for a distro target and architecture, or with --platform the podman platform of an
# architecture. One list, for scripts/package/run.sh, smoke.sh and the release workflows. Each image is pinned by digest (the
# tag stays for the reader), so two builds of one release start from one base (docs/adr/0015-packaging.md); bump the digests
# together when the distro versions move: skopeo inspect --raw docker://<image> | sha256sum
# sh scripts/package/image.sh <target> <arch>  |  sh scripts/package/image.sh --platform <arch>
set -eu
platform() {
  case $1 in
    x86_64) echo linux/amd64 ;;
    aarch64) echo linux/arm64 ;;
    riscv64) echo linux/riscv64 ;;
    *) echo "unknown architecture $1" >&2; exit 2 ;;
  esac
}
if [ "$1" = --platform ]; then platform "$2"; exit 0; fi
platform "$2" >/dev/null
case $1-$2 in
  fedora-45-riscv64) echo "Fedora publishes no riscv64 image" >&2; exit 1 ;;
  fedora-45-*) echo registry.fedoraproject.org/fedora:45@sha256:cb7fd37191c41f7585538a46eb16ebd54b22196bddc02c9820dbcc837578ffc9 ;;
  debian-13-*) echo docker.io/library/debian:trixie@sha256:3cda3ca472ce45507a5109c6a3907093e24d9ae67d55954c9a07a45665dafba2 ;;
  ubuntu-26.04-*) echo docker.io/library/ubuntu:26.04@sha256:2431ef40ba297198424288808116592542a461063c4abe97e2bbe048582b8d49 ;;
  arch-x86_64) echo docker.io/library/archlinux:latest@sha256:2c5ac1ad1892a11f26b77c0de62d15556ab4b11e97c166db9706f13e35ab77a7 ;;
  # why: Arch Linux ARM and Arch RISC-V publish no official image; this one builds both from their repositories
  arch-*) echo docker.io/menci/archlinuxarm:latest@sha256:7910f989547af409a366f0647e805b86229a2ca87fb7a43c973d84980c332507 ;;
  *) echo "unknown target $1 (fedora-45, debian-13, ubuntu-26.04 or arch)" >&2; exit 2 ;;
esac
