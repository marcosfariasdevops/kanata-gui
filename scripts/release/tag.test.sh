#!/bin/sh
# Tests scripts/release/tag.sh (scripts/check/scripts.sh runs it) in a scratch repository with its own origin: the version a fix, a
# feature and a breaking change give, below and from 1.0, the channels and their counting, the notes, and what it refuses.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "tag.test: $*" >&2; exit 1; }
# why: the user's and the system's git settings (a hooks path, signed tags) must not reach the scratch repository
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.org GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test@example.org
git init -q --bare -b master "$tmp/origin.git"
git init -q -b master "$tmp/repo"
cd "$tmp/repo"
mkdir -p scripts/release
cp "$root/scripts/release/tag.sh" scripts/release/
git add scripts && git commit -q -m 'chore: the tag script'
git remote add origin "$tmp/origin.git"
git push -q origin master
# commit <message>: an empty commit on master, pushed
commit() { git commit -q --allow-empty -m "$1" && git push -q origin master; }
# next [<tag.sh option>...]: the tag a dry run would make
next() { sh scripts/release/tag.sh --dry-run "$@" | sed -n 's/^next release \(v[^ ]*\) .*/\1/p'; }
# expect <what> <want> [<tag.sh option>...]
expect() {
  what=$1 want=$2
  shift 2
  got=$(next "$@")
  [ "$got" = "$want" ] || fail "$what: wanted $want, got ${got:-nothing}: $(sh scripts/release/tag.sh --dry-run "$@" 2>&1)"
}
# tag <tag>: an annotated tag on HEAD, pushed
tag() { git tag -a -m "$1" "$1" && git push -q origin "$1"; }

commit 'feat: the first feature'
expect 'the first release' v0.1.0-alpha.1
expect 'the first stable release' v0.1.0 --channel stable

# a real run tags HEAD with the notes, and refuses what it must
sh scripts/release/tag.sh --channel stable >/dev/null
git rev-parse -q --verify 'refs/tags/v0.1.0^{tag}' >/dev/null || fail "the run must make the annotated tag v0.1.0"
case $(git tag -l v0.1.0 --format='%(contents)') in *'## Features'*'the first feature'*) ;; *) fail "the tag's message must hold the notes" ;; esac
git push -q origin v0.1.0
case $(sh scripts/release/tag.sh 2>&1 || true) in *'nothing to release'*) ;; *) fail "no new commit since v0.1.0 must be nothing to release" ;; esac
commit 'chore: tidy'
case $(sh scripts/release/tag.sh --dry-run) in *'nothing to release'*) ;; *) fail "a chore alone must be nothing to release" ;; esac
git switch -q -c other
sh scripts/release/tag.sh >/dev/null 2>&1 && fail "a release must be made from master only"
git switch -q master
echo dirty > scripts/release/tag.sh.extra && git add scripts/release/tag.sh.extra
sh scripts/release/tag.sh >/dev/null 2>&1 && fail "a working tree with changes must be refused"
git rm -q -f scripts/release/tag.sh.extra
git commit -q --allow-empty -m 'fix: only here'
sh scripts/release/tag.sh >/dev/null 2>&1 && fail "a HEAD that is not origin/master must be refused"
git reset -q --hard origin/master

# below 1.0: a fix bumps the patch, a feature the minor, and a breaking change the minor too
commit 'fix(core): a fix (#12)'
expect 'a fix' v0.1.1 --channel stable
expect 'a fix, as an alpha' v0.1.1-alpha.1
commit 'perf: faster'
expect 'a fix and a perf' v0.1.1 --channel stable
commit 'feat(kde): a feature'
expect 'a feature' v0.2.0 --channel stable
commit 'refactor!: a breaking change'
expect 'a breaking change below 1.0' v0.2.0 --channel stable
case $(sh scripts/release/tag.sh --dry-run --channel stable) in
  *'## Breaking changes'*'a breaking change'*'## Features'*'**kde:** a feature'*'## Fixes'*'**core:** a fix (#12)'*'## Performance'*'faster'*) ;;
  *) fail "the notes must list the sections in order, with scopes and references: $(sh scripts/release/tag.sh --dry-run --channel stable)" ;;
esac

# the channels: alpha counts up, beta starts its own count, and a promotion with no new commit goes up a channel only
tag v0.2.0-alpha.1
commit 'fix: another fix'
expect 'the next alpha' v0.2.0-alpha.2
tag v0.2.0-alpha.2
expect 'a promotion to beta' v0.2.0-beta.1 --channel beta
case $(sh scripts/release/tag.sh --dry-run --channel alpha) in *'nothing to release'*) ;; *) fail "the same channel with no new commit must be nothing to release" ;; esac
tag v0.2.0-beta.1
commit 'fix: after the beta'
case $(sh scripts/release/tag.sh --dry-run --channel alpha 2>&1 || true) in *'sorts below'*) ;; *) fail "an alpha below the newest beta must be refused: $(sh scripts/release/tag.sh --dry-run --channel alpha 2>&1)" ;; esac
expect 'the next beta' v0.2.0-beta.2 --channel beta
expect 'the stable release after a beta' v0.2.0 --channel stable

# from 1.0: a breaking change bumps the major, by a ! or a BREAKING CHANGE footer
tag v1.0.0
commit 'fix: a fix after 1.0'
expect 'a fix after 1.0' v1.0.1 --channel stable
commit 'feat: a feature after 1.0'
expect 'a feature after 1.0' v1.1.0 --channel stable
git commit -q --allow-empty -m 'feat: a new format' -m 'BREAKING CHANGE: the old one is gone' && git push -q origin master
expect 'a breaking change after 1.0' v2.0.0 --channel stable
sh scripts/release/tag.sh --channel nightly >/dev/null 2>&1 && fail "an unknown channel must be refused"
echo "tag.test: ok"
