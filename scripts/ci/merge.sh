#!/bin/sh
# Merges a pull request on Forgejo once GitHub's CI is green on its head commit (docs/adr/0018-ci-on-github.md). Reads the head with
# tea, asks scripts/ci/status.sh about it, and only on success merges (a merge commit, as tea pulls merge --style merge does) through
# Forgejo's API naming that head, so a push in between makes Forgejo refuse rather than merge a commit GitHub has not checked.
# Refuses with status.sh's report and its exit (1 on a failure, 3 while pending), or 1 when the pull request is not open or Forgejo
# does not merge it (its branch protection, a conflict). The repository is origin's.
#   sh scripts/ci/merge.sh <pr>
set -eu
cd "$(dirname "$0")/../.."
pr=${1:-}
case $pr in '' | *[!0-9]*) echo "usage: sh scripts/ci/merge.sh <pr>" >&2; exit 2 ;; esac
repo=$(git remote get-url origin | sed -E 's#\.git$##; s#^[a-z]+://[^/]+/##; s#^[^@]+@[^:]+:##')
pull() { tea api "repos/$repo/pulls/$pr" | python3 -c "import json, sys; p = json.load(sys.stdin); print(p.get('$1'))"; }
head=$(tea api "repos/$repo/pulls/$pr" | python3 -c '
import json, sys
p = json.load(sys.stdin)
print(p["head"]["sha"] if p.get("state") == "open" else "")')
[ -n "$head" ] || { echo "pull request #$pr of $repo is not open" >&2; exit 1; }
code=0
sh scripts/ci/status.sh "$head" || code=$?
[ "$code" = 0 ] || { echo "not merging #$pr: GitHub's CI on $head is not green" >&2; exit "$code"; }
answer=$(tea api -X POST -d "{\"Do\":\"merge\",\"head_commit_id\":\"$head\"}" "repos/$repo/pulls/$pr/merge" 2>&1) || true
if [ "$(pull merged)" != True ]; then
  echo "Forgejo did not merge #$pr: $answer" >&2
  exit 1
fi
echo "merged #$pr at $head"
