#!/bin/sh
# Sets this machine up for the repo, idempotently: tea (the Forgejo CLI, pinned) and a login for this forge, the git
# hooks, then the image .forgejo/ci.Containerfile describes and a toolbox from it, rebuilt when the tag in
# .forgejo/workflows/ci.yml changes. The repo's tools live in the box (scripts/dev/box), not on the host.
#   sh scripts/dev/setup.sh
set -eu
cd "$(dirname "$0")/../.."
name=$(sed -n '/^\[workspace\.metadata\.repo\]/,/^\[/s/^name *= *"\(.*\)"$/\1/p' Cargo.toml)
[ -n "$name" ] || { echo "no name under [workspace.metadata.repo] in Cargo.toml" >&2; exit 1; }

TEA_VERSION=0.16.0
TEA_SHA256=9c142c8a0b31485eea2387031c1c404f12b7141075eb4ffbd7ced49441590636
bin=$HOME/.local/bin

# tea
if [ "$(tea --version 2>/dev/null | sed "s/\x1b\[[0-9;]*m//g" | sed -n 's/^Version: \([0-9.]*\).*/\1/p; s/^tea version \([0-9.]*\).*/\1/p' | head -n 1)" != "$TEA_VERSION" ]; then
  tmp=$(mktemp)
  curl -sSfL -o "$tmp" "https://dl.gitea.com/tea/$TEA_VERSION/tea-$TEA_VERSION-linux-amd64"
  echo "$TEA_SHA256  $tmp" | sha256sum -c --quiet -
  mkdir -p "$bin"
  install -m 755 "$tmp" "$bin/tea"
  rm -f "$tmp"
  echo "tea $TEA_VERSION installed in $bin"
fi
command -v tea >/dev/null || { echo "add $bin to PATH" >&2; export PATH="$bin:$PATH"; }

# a tea login for the forge in origin (http://host/owner/repo.git), its token from git's credential helper
if url=$(git remote get-url origin 2>/dev/null); then
  scheme=${url%%://*} rest=${url#*://}
  host=${rest%%/*}
  if tea logins list -o simple 2>/dev/null | grep -q "$scheme://$host"; then
    echo "tea: a login for $host is there"
  else
    token=$(printf 'protocol=%s\nhost=%s\n\n' "$scheme" "$host" |
      GIT_TERMINAL_PROMPT=0 GIT_ASKPASS=true git credential fill 2>/dev/null | sed -n 's/^password=//p')
    if [ -n "$token" ]; then
      tea login add --name "$host" --url "$scheme://$host" --token "$token" >/dev/null
      echo "tea: login $host added"
    else
      echo "tea: no token for $host in git's credential helper; add a login with tea login add" >&2
    fi
  fi
fi

# hooks
git config core.hooksPath scripts/hooks
echo "hooks: scripts/hooks"

# the dev and CI image, and the toolbox
tag=$(sh scripts/ci/image.sh --tag)
if podman image exists "$tag"; then
  echo "image $tag is there"
else
  sh scripts/ci/image.sh
fi
# why: compare image ids, not tags, so a box made before the image was rebuilt is made again
id=$(podman image inspect "$tag" --format '{{.Id}}')
current=$(podman container inspect "$name" --format '{{.Image}}' 2>/dev/null || true)
if [ "$current" = "$id" ]; then
  echo "toolbox $name is on $tag"
else
  [ -z "$current" ] || toolbox rm -f "$name" >/dev/null
  toolbox create -y -c "$name" -i "$tag" >/dev/null
  echo "toolbox $name created from $tag"
fi
