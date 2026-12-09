#!/bin/sh
# Prints the build matrix of the foreign-architecture release (.forgejo/workflows/release-foreign.yml) as one line of JSON, an entry
# per target, architecture and frontend (the packaged ones, PACKAGED_FRONTENDS), and with --targets the space-separated
# <target>-<arch>-<frontend> names scripts/release/assets.sh takes. The upstream images and platforms come from scripts/package/image.sh,
# so there is one list. A pair with no image (Fedora has no riscv64) is left out; an empty result
# fails (1), an unknown architecture or target fails (2).
# why: "image" is a local tag, not the upstream name: the runner starts a job container from the image it holds under that name,
# and the same name on the host is the amd64 image. scripts/release/foreign-images.sh pulls each "source" for its platform and
# makes the tag (one per target and architecture), so a job can never start the wrong architecture.
# sh scripts/release/foreign-matrix.sh [--targets] <aarch64|riscv64|both> [<target>...|all]
set -eu
cd "$(dirname "$0")/../.."
# shellcheck disable=SC2034 # why: scripts/package/frontend.sh reads it
part=kde
. packaging/package.env
. scripts/package/frontend.sh
mode=json
if [ "${1:-}" = --targets ]; then mode=targets; shift; fi
arches=${1:?usage: sh scripts/release/foreign-matrix.sh [--targets] <aarch64|riscv64|both> [targets|all]}
distros=${2:-all}
case $arches in
  both) arches="aarch64 riscv64" ;;
  aarch64 | riscv64) ;;
  *) echo "unknown architectures $arches (aarch64, riscv64 or both)" >&2; exit 2 ;;
esac
distros=$(printf '%s' "$distros" | tr ',' ' ')
case $distros in "" | all) distros="fedora-45 debian-13 ubuntu-26.04 arch" ;; esac
json="" names="" seen=" "
for arch in $arches; do
  for target in $distros; do
    # why: an unknown target is a mistake to report, a known one with no image for this architecture is just left out
    case $target in fedora-45 | debian-13 | ubuntu-26.04 | arch) ;; *) echo "unknown target $target" >&2; exit 2 ;; esac
    # why: a target given twice would build, and upload, twice
    case $seen in *" $target-$arch "*) continue ;; esac
    seen="$seen$target-$arch "
    source=$(sh scripts/package/image.sh "$target" "$arch" 2>/dev/null) || continue
    platform=$(sh scripts/package/image.sh --platform "$arch")
    for frontend in $FRONTENDS; do
      json="${json:+$json,}{\"target\":\"$target\",\"arch\":\"$arch\",\"frontend\":\"$frontend\",\"image\":\"localhost/$NAME-foreign:$target-$arch\",\"source\":\"$source\",\"platform\":\"$platform\"}"
      names="${names:+$names }$target-$arch-$frontend"
    done
  done
done
[ -n "$json" ] || { echo "no package to build for $arches and $distros" >&2; exit 1; }
if [ "$mode" = targets ]; then echo "$names"; else echo "{\"include\":[$json]}"; fi
