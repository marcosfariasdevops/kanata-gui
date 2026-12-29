#!/bin/sh
# Tells marcosfariasdevops/linux-packages, the dnf, apt and pacman repository, that a release is out, so that it publishes it right away
# (marcosfariasdevops/linux-packages#3). GH_TOKEN is the secret LINUX_PACKAGES_TOKEN: a fine-grained token that may only write that
# repository's Actions. Run by .github/workflows/release.yml after it published and by .github/workflows/package-repo.yml.
set -eu
[ -n "${GH_TOKEN:-}" ] || { echo "LINUX_PACKAGES_TOKEN is not set" >&2; exit 1; }
gh api -X POST repos/marcosfariasdevops/linux-packages/actions/workflows/publish.yml/dispatches -f ref=main ||
  { echo "LINUX_PACKAGES_TOKEN may not start publish.yml, or it has expired" >&2; exit 1; }
echo "linux-packages is publishing: https://github.com/marcosfariasdevops/linux-packages/actions"
