#!/bin/sh
# Lints the repo's own files, the ones no build exercises: ShellCheck over every shell script, actionlint and zizmor over
# the workflows (.forgejo/workflows and .github/workflows), hadolint over .forgejo/*Containerfile, scripts/ci/image.sh --check (the workflows' image tags), codespell over the tracked text files. Runs every
# tool, prints what each finds and exits 1 if any did (or if a tool is missing).
# Config, read when it exists: .codespell-ignore (words codespell accepts, one per line, lowercase), .codespellrc (codespell's own
# options), .forgejo/actionlint.yaml (the runners' labels), .forgejo/zizmor.yml (zizmor's, for .forgejo/workflows only), .hadolint.yaml.
# Run it in the dev box: sh scripts/dev/box sh scripts/check/lint.sh
set -eu
cd "$(dirname "$0")/../.."

failed=0
# why: a tool that is not installed must fail the gate, not skip its part of it
need() { command -v "$1" >/dev/null 2>&1 || { echo "lint: $1 is not installed (the dev box has it, scripts/dev/box)" >&2; failed=1; return 1; }; }
step() { echo "lint: $1"; }

files=$(git ls-files)

# shell: *.sh and *.bash, and any file whose first line is a sh, bash or dash shebang (scripts/hooks/*, scripts/dev/box)
shells=$(mktemp)
trap 'rm -f "$shells"' EXIT
printf '%s\n' "$files" | while IFS= read -r f; do
  [ -f "$f" ] && [ ! -L "$f" ] || continue
  case $f in
    *.sh | *.bash) echo "$f" ;;
    *) head -n 1 "$f" 2>/dev/null | grep -aEq '^#![[:space:]]*(/usr)?/bin/(env[[:space:]]+)?(ba|da)?sh([[:space:]]|$)' && echo "$f" || true ;;
  esac
done > "$shells"
if [ -s "$shells" ]; then
  step "shellcheck $(wc -l < "$shells" | tr -d ' ') scripts"
  # why: -x follows the sources a script names; SCRIPTDIR is where a relative source path starts
  if need shellcheck; then
    tr '\n' '\0' < "$shells" | xargs -0 shellcheck -x --source-path=SCRIPTDIR || failed=1
  fi
fi

# workflows
forgejo=$(printf '%s\n' "$files" | grep -E '^\.forgejo/workflows/[^/]+\.ya?ml$' || true)
github=$(printf '%s\n' "$files" | grep -E '^\.github/workflows/[^/]+\.ya?ml$' || true)
# why: both lists, one path per line, split on purpose
# shellcheck disable=SC2086
workflows=$(printf '%s\n' $forgejo $github)
if [ -n "$workflows" ]; then
  step "actionlint, zizmor"
  if need actionlint; then
    set --
    [ ! -f .forgejo/actionlint.yaml ] || set -- -config-file .forgejo/actionlint.yaml
    # why: word splitting is the point, one argument per workflow file
    # shellcheck disable=SC2086
    actionlint "$@" $workflows || failed=1
  fi
  if need zizmor; then
    # why: --offline skips the audits that call the GitHub API, which need a token the gate does not have
    if [ -n "$forgejo" ]; then
      set --
      [ ! -f .forgejo/zizmor.yml ] || set -- --config .forgejo/zizmor.yml
      # shellcheck disable=SC2086
      zizmor --offline --no-progress "$@" $forgejo || failed=1
    fi
    # why: GitHub's workflows get zizmor's defaults: .forgejo/zizmor.yml turns off the permissions audit, which GitHub honours
    # shellcheck disable=SC2086
    [ -z "$github" ] || zizmor --offline --no-progress --no-config $github || failed=1
  fi
fi

# Containerfiles
containers=$(printf '%s\n' "$files" | grep -E '^\.forgejo/([^/]*\.)?Containerfile$' || true)
if [ -n "$containers" ]; then
  step "hadolint"
  if need hadolint; then
    # why: DL3041 asks for a version on every dnf package, but the box takes the distro release's current packages (the base is
    # its release tag); a version pinned here would only break the build when the distro drops it
    # shellcheck disable=SC2086
    hadolint --ignore DL3041 $containers || failed=1
  fi
fi

# why: the CI images' tag is the Containerfile's hash (scripts/ci/image.sh), and a workflow naming another tag runs on another image
if [ -f scripts/ci/image.sh ] && [ -f .forgejo/ci.Containerfile ]; then
  step "image tags"
  sh scripts/ci/image.sh --check || failed=1
fi

# spelling, over the tracked text files (codespell skips binaries)
step "codespell"
if need codespell; then
  set --
  [ ! -f .codespell-ignore ] || set -- --ignore-words .codespell-ignore
  printf '%s\n' "$files" | while IFS= read -r f; do [ -f "$f" ] && [ ! -L "$f" ] && printf '%s\0' "$f"; done |
    xargs -0 -r codespell "$@" || failed=1
fi

[ "$failed" = 0 ] || { echo "lint: findings above" >&2; exit 1; }
echo "lint: clean"
