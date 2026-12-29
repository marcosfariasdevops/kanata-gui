#!/bin/sh
# Tests scripts/release/from-github.sh (scripts/check/scripts.sh runs it) in a scratch repository with its own origin and a gh that
# only records its calls: it refuses whenever GitHub would not wait for the owner's approval, and tags only the approved version.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "from-github.test: $*: $(cat "$tmp/log")" >&2; exit 1; }
# why: the user's and the system's git settings (a hooks path, signed tags) must not reach the scratch repository
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.org GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test@example.org
export GITHUB_REPOSITORY=o/r GITHUB_REF=refs/heads/master GITHUB_STEP_SUMMARY="$tmp/summary" GITHUB_OUTPUT="$tmp/output"
mkdir "$tmp/bin"
cat > "$tmp/bin/gh" <<'GH'
#!/bin/sh
case $1 in api) cat "$FAKE_GH/reviewers" ;; *) echo "$*" >> "$FAKE_GH/calls" ;; esac
GH
chmod +x "$tmp/bin/gh"
export FAKE_GH="$tmp" PATH="$tmp/bin:$PATH"
git init -q --bare -b master "$tmp/origin.git"
git init -q -b master "$tmp/repo"
cd "$tmp/repo"
mkdir -p scripts/release
cp "$root/scripts/release/tag.sh" "$root/scripts/release/from-github.sh" scripts/release/
git add scripts && git commit -q -m 'chore: the release scripts'
git tag -a v0.1.0 -m v0.1.0
git commit -q --allow-empty -m 'feat: resume where you stopped'
git remote add origin "$tmp/origin.git"
git push -q origin master v0.1.0
: > "$tmp/calls"; : > "$tmp/output"; : > "$tmp/summary"

run() { sh scripts/release/from-github.sh "$@" > "$tmp/log" 2>&1; }
pushed() { git ls-remote --exit-code --tags origin "$1" >/dev/null; }
tag=v0.2.0-alpha.1

echo 0 > "$tmp/reviewers"
run preview alpha && fail "an environment with no required reviewer must stop the preview"
run tag alpha "$tag" && fail "it must stop a rerun of the tag step alone"
echo 1 > "$tmp/reviewers"
(GITHUB_REF=refs/heads/dev; run preview alpha) && fail "a run on another branch must stop"
[ ! -s "$tmp/output" ] || fail "a refused preview must name no tag"
run preview alpha || fail "the preview must pass"
grep -qx "tag=$tag" "$tmp/output" || fail "the preview must name the tag for the next job"
grep -q 'resume where you stopped' "$tmp/summary" || fail "the preview must show the notes"
run tag alpha v0.3.0-alpha.1 && fail "a version other than the next one must be refused"
run tag beta "$tag" && fail "another channel than the approved version's must be refused"
pushed 'v0.*-*' && fail "nothing may be tagged before the approved version"
[ ! -s "$tmp/calls" ] || fail "nothing may be released before the approved version"
run tag alpha "$tag" || fail "the approved version must be tagged"
pushed "$tag" || fail "the tag must be on origin"
git tag -l "$tag" --format='%(contents:body)' | grep -q '^## Features' || fail "the tag must hold the notes"
grep -qx 'workflow run release.yml --ref v0.2.0-alpha.1' "$tmp/calls" || fail "the release must start for the tag"
: > "$tmp/calls"
run tag alpha "$tag" || fail "a rerun after the push must pass"
[ -s "$tmp/calls" ] || fail "a rerun must start the release again"
run preview alpha && fail "nothing to release must stop the preview"
git commit -q --allow-empty -m 'fix: later' && git push -q origin master
: > "$tmp/calls"
run tag alpha "$tag" && fail "a tag on another commit must be refused"
[ ! -s "$tmp/calls" ] || fail "it must start no release"
echo "from-github.test: ok"
