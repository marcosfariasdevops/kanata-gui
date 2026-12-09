#!/bin/sh
# REUSE compliance: every tracked file has a licence and a copyright holder, from the annotations in REUSE.toml, and every licence it
# names has its text in LICENSES/. Run it in the dev box: sh scripts/dev/box sh scripts/check/reuse.sh
set -eu
cd "$(dirname "$0")/../.."
command -v reuse >/dev/null 2>&1 || { echo "reuse: not installed (the dev box has it, scripts/dev/box)" >&2; exit 1; }
reuse lint
