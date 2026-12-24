#!/bin/sh
# Prints the build matrix of .github/workflows/release-foreign.yml as one line of JSON, an entry per requested <target>-<arch> and
# packaged frontend: {"include":[{"target","arch","frontend","runner"}]}. The targets are words (spaces or commas) such as
# debian-13-riscv64 or arch-aarch64; the architecture is the part after the last -. aarch64 runs natively on an arm64 runner and
# riscv64 under qemu-user-static on an x86_64 one. A pair with no image (Fedora has no riscv64) fails (1), as does an empty list; an
# unknown target or architecture fails (2). The images come from scripts/package/image.sh, so there is one list.
# sh scripts/ci/foreign-matrix.sh "<target>-<arch> ..."
set -eu
cd "$(dirname "$0")/../.."
# shellcheck disable=SC2034 # why: scripts/package/frontend.sh reads it
part=kde
. packaging/package.env
. scripts/package/frontend.sh
list=$(printf '%s' "${1:?usage: sh scripts/ci/foreign-matrix.sh \"<target>-<arch> ...\"}" | tr ',' ' ')
json="" seen=" "
for t in $list; do
  arch=${t##*-} target=${t%-*}
  case $arch in
    aarch64) runner=ubuntu-24.04-arm ;;
    riscv64) runner=ubuntu-24.04 ;;
    *) echo "unknown architecture in $t (aarch64 or riscv64)" >&2; exit 2 ;;
  esac
  case $target in fedora-45 | debian-13 | ubuntu-26.04 | arch) ;; *) echo "unknown target in $t (fedora-45, debian-13, ubuntu-26.04 or arch)" >&2; exit 2 ;; esac
  # why: a pair with no image is a mistake to report before any runner starts
  sh scripts/package/image.sh "$target" "$arch" >/dev/null 2>&1 || { echo "no image for $t" >&2; exit 1; }
  # why: a target given twice would build, and upload, twice
  case $seen in *" $t "*) continue ;; esac
  seen="$seen$t "
  for frontend in $FRONTENDS; do
    json="${json:+$json,}{\"target\":\"$target\",\"arch\":\"$arch\",\"frontend\":\"$frontend\",\"runner\":\"$runner\"}"
  done
done
[ -n "$json" ] || { echo "no target given" >&2; exit 1; }
echo "{\"include\":[$json]}"
