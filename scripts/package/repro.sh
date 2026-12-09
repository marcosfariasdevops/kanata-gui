#!/bin/sh
# On the host: builds one target's packages twice, apart, and compares the two (docs/testing.md, Reproducible builds). Both builds
# take a clone of HEAD made once (its tags too, which the version and the metainfo read: a tag made between two builds of a
# checkout would change the version), the second from an empty cache volume and with the source and cargo's target directory at other paths in the container, so
# the build's directory and the state of the cargo cache cannot leak into a package unseen. What is not committed is not built.
# Identical packages print "reproducible"; otherwise the two builds' difference goes to dist/repro/<target>-<arch>/diff-<file>.txt
# (diffoscope) and the script fails.
# sh scripts/package/repro.sh fedora-45|debian-13|ubuntu-26.04|arch [x86_64|aarch64|riscv64] [frontend|common]
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
target=${1:?usage: sh scripts/package/repro.sh <target> [arch] [frontend|common]}
arch=${2:-$(uname -m)} part=${3:-kde}
dir=$PWD/dist/repro/$target-$arch
rm -rf "$dir" && mkdir -p "$dir/a" "$dir/b"
clone=$(mktemp -d)
trap 'rm -rf "$clone"' EXIT
git clone -q --no-hardlinks . "$clone/src"
# why: the clone's submodule comes from the checkout's, so it needs no network either
git -C "$clone/src" config "submodule.$KANATA_DIR.url" "$PWD/$KANATA_DIR"
git -C "$clone/src" -c protocol.file.allow=always submodule -q update --init "$KANATA_DIR"
for side in a b; do
  volume=$NAME-repro-$side
  podman volume rm -f "$volume-$target-$arch" >/dev/null
  case $side in a) src=/src into=/cache/target ;; b) src=/build/elsewhere/$NAME into=/cache/elsewhere/target ;; esac
  (cd "$clone/src" && PACKAGE_DIST=$dir/$side PACKAGE_VOLUME=$volume PACKAGE_SRC=$src PACKAGE_TARGET=$into sh scripts/package/run.sh "$target" "$arch" "$part")
  podman volume rm -f "$volume-$target-$arch" >/dev/null
done
if sh scripts/package/compare.sh "$dir/a" "$dir/b"; then echo "$target-$arch: reproducible"; exit 0; fi
# why: diffoscope is not on the host; Debian's carries it, and the tools that unpack rpm, deb and zstd archives are added
image=$(sh scripts/package/image.sh debian-13 "$(uname -m)")
podman run --rm -v "$dir:/repro:z" "$image" sh -c \
  'apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq diffoscope-minimal rpm zstd binutils xz-utils >/dev/null &&
   cd /repro && for f in a/*; do case $f in *.buildinfo) continue ;; esac; n=${f#a/}; diffoscope --text-color never --max-report-size 200000 "$f" "b/$n" > "diff-$n.txt" 2>&1 || true; done' ||
  echo "diffoscope did not run" >&2
echo "$target-$arch: not reproducible, see $dir/diff-*.txt" >&2
exit 1
