#!/bin/sh
# The result of GitHub's CI (.github/workflows/ci.yml) for a commit, read from GitHub's API (docs/adr/0018-ci-on-github.md). Prints
# success, failure or pending; on failure also each failed job's name, link and the end of its log. Success needs the run's check and
# kde jobs to have passed, not only skipped. Exits 0 on success, 1 on failure
# (a cancelled or timed-out run too), 3 while pending: no run yet (the push mirror has not brought the commit, or GitHub has not
# started it) or one queued or running. With --wait it asks every minute until the run ends, for at most <minutes> (55 by default),
# and exits 3 if it has not ended. A request that fails (GitHub's limit, the network) counts as pending, and says so.
# The repository is VCS_URL's in packaging/package.env. GitHub allows 60 anonymous requests an hour per address: GH_TOKEN (any token,
# no scope needed for a public repository), else gh's login when gh is installed, raises it.
#   sh scripts/ci/status.sh [--wait [<minutes>]] <sha>
set -eu
cd "$(dirname "$0")/../.."
usage() { echo "usage: sh scripts/ci/status.sh [--wait [<minutes>]] <sha>" >&2; exit 2; }
wait=
if [ "${1:-}" = --wait ]; then
  shift
  wait=55
  # why: a short sha can be all digits, so a number is the minutes only when a sha follows it
  if [ $# -ge 2 ]; then case $1 in '' | *[!0-9]*) ;; *) wait=$1; shift ;; esac; fi
fi
[ $# = 1 ] || usage
sha=$1
printf '%s\n' "$sha" | grep -Eq '^[0-9a-f]{7,40}$' || usage
. packaging/package.env
repo=${VCS_URL#https://github.com/}
[ -n "$repo" ] && [ "$repo" != "${VCS_URL:-}" ] || { echo "VCS_URL in packaging/package.env is not a GitHub repository" >&2; exit 2; }
if [ -z "${GH_TOKEN:-}" ] && command -v gh >/dev/null 2>&1; then GH_TOKEN=$(gh auth token 2>/dev/null || true); fi

# why: the token goes to curl on its standard input, never in an argument (readable in /proc/<pid>/cmdline)
api() {
  {
    printf 'header = "Accept: application/vnd.github+json"\n'
    [ -z "${GH_TOKEN:-}" ] || printf 'header = "Authorization: Bearer %s"\n' "$GH_TOKEN"
  } | curl -fsSL --max-time 60 --config - "https://api.github.com/repos/$repo/$1"
}

# prints the status, conclusion and id of the commit's newest run of ci.yml, or none
newest() {
  runs=$(api "actions/runs?head_sha=$sha&per_page=100") || return 1
  printf '%s' "$runs" | python3 -c '
import json, sys
runs = [r for r in json.load(sys.stdin)["workflow_runs"] if r["path"] == ".github/workflows/ci.yml"]
run = max(runs, key=lambda r: (r["run_number"], r["run_attempt"]), default=None)
print(" ".join([run["status"], run["conclusion"] or "-", str(run["id"])]) if run else "none")'
}

deadline=$(($(date +%s) + ${wait:-0} * 60))
while :; do
  if run=$(newest); then
    # why: the three words of newest, split on purpose
    # shellcheck disable=SC2086
    set -- $run
    case $1 in
      completed)
        if [ "$2" = success ]; then
          # why: a run whose jobs were all skipped (CI_ON is forgejo) also ends in success, so the gate's two jobs must have
          gate=$(api "actions/runs/$3/jobs?per_page=100" | python3 -c '
import json, sys
done = {j["name"] for j in json.load(sys.stdin)["jobs"] if j["conclusion"] == "success"}
print("yes" if {"check", "kde"} <= done else "no")') || gate=unknown
          case $gate in
            yes) echo success; exit 0 ;;
            no) echo failure; echo "run: https://github.com/$repo/actions/runs/$3 (its check and kde jobs did not both run and pass)"; exit 1 ;;
          esac
          echo "could not read the run's jobs" >&2
        else
          echo failure
          echo "run: https://github.com/$repo/actions/runs/$3 ($2)"
          jobs=$(api "actions/runs/$3/jobs?per_page=100" 2>/dev/null | python3 -c '
import json, sys
for job in json.load(sys.stdin)["jobs"]:
    if job["conclusion"] not in ("success", "skipped"):
        print(job["id"], job["html_url"], job["name"])') || jobs=
          printf '%s\n' "$jobs" | while read -r id url name; do
            [ -n "$id" ] || continue
            echo "--- job $name: $url"
            if log=$(api "actions/jobs/$id/logs" 2>/dev/null); then printf '%s\n' "$log" | tail -n 100; else echo "(its log needs a login: open the link)"; fi
          done
          exit 1
        fi
        ;;
    esac
  else
    echo "could not read GitHub's API" >&2
  fi
  if [ -z "$wait" ] || [ "$(date +%s)" -ge "$deadline" ]; then echo pending; exit 3; fi
  sleep 60
done
