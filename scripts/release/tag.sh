#!/bin/sh
# Tags the next release from the Conventional Commits since the last tags, on master, as an annotated tag whose message
# holds the release notes (scripts/release/github.sh makes them the GitHub release's text). Pushing the tag runs
# .github/workflows/release.yml.
#   sh scripts/release/tag.sh [--dry-run] [--push] [--channel alpha|beta|stable]
# The version: feat bumps the minor, fix and perf the patch, a breaking change the major (the minor while below 1.0),
# from the last stable tag; alpha and beta add -<channel>.N, counting up from the tags of that version. With no new commit,
# the newest pre-release of that version is promoted to a higher channel (alpha, beta, stable), or the script says there is
# nothing to release.
# It fetches master and the tags from origin first, and tags only a clean HEAD that is origin/master. --dry-run fetches
# nothing (it works offline): it reads the tags and branches this clone already has, and says so.
# .github/workflows/tag-release.yml runs it on GitHub (scripts/release/from-github.sh).
set -eu
cd "$(dirname "$0")/../.."
dry=0 push=0 channel=alpha
while [ $# -gt 0 ]; do
  case $1 in
    --dry-run) dry=1 ;;
    --push) push=1 ;;
    --channel) channel=$2; shift ;;
    *) echo "usage: sh scripts/release/tag.sh [--dry-run] [--push] [--channel alpha|beta|stable]" >&2; exit 2 ;;
  esac
  shift
done
case $channel in alpha | beta | stable) ;; *) echo "channel must be alpha, beta or stable" >&2; exit 2 ;; esac

if [ "$dry" = 0 ]; then
  branch=$(git symbolic-ref --short -q HEAD || true)
  [ "$branch" = master ] || { echo "release from master (on ${branch:-a detached HEAD})" >&2; exit 1; }
  [ -z "$(git status --porcelain --untracked-files=no)" ] || { echo "the working tree has uncommitted changes" >&2; exit 1; }
  # why: a stale or diverged local master must not be tagged, and a tag that exists only on the remote counts for the next version
  git fetch --quiet --tags origin master || { echo "cannot fetch origin master: release needs the remote's state" >&2; exit 1; }
  [ "$(git rev-parse HEAD)" = "$(git rev-parse origin/master)" ] || {
    echo "HEAD is not origin/master (fetched just now): pull or push master first, then tag" >&2
    exit 1
  }
fi

# why: the order of the channels, for promoting a pre-release (alpha < beta < stable)
rank() { case $1 in alpha) echo 1 ;; beta) echo 2 ;; *) echo 3 ;; esac; }

tags() { git -c versionsort.suffix=- tag -l 'v[0-9]*' --sort=-v:refname; }
newest=$(tags | head -n 1)
stable=$(tags | grep -v -- - | head -n 1 || true)

# why: one record per commit (\036 between, \037 between hash, subject and body), so bodies with blank lines stay whole
log() { git log --no-merges --format='%h%x1f%s%x1f%b%x1e' ${1:+"$1..HEAD"}; }

# Reads log records; prints the bump (0 none, 1 patch, 2 minor, 3 major) in "bump" mode, the notes in "notes" mode.
summarize() {
  awk -v mode="$1" 'BEGIN { RS = "\036"; FS = "\037"; n = split("Breaking changes|Features|Fixes|Performance", titles, "|") }
    {
      sub(/^\n+/, "")
      if ($1 == "") next
      sha = $1; subject = $2; body = $3
      if (!match(subject, /^[a-z]+(\([^()]+\))?!?: /)) next
      prefix = substr(subject, 1, RLENGTH - 2); text = substr(subject, RLENGTH + 1)
      breaking = (prefix ~ /!$/) || (("\n" body) ~ /\nBREAKING[ -]CHANGE:/)
      sub(/!$/, "", prefix)
      kind = prefix; scope = ""
      if (match(prefix, /\(.*\)$/)) { kind = substr(prefix, 1, RSTART - 1); scope = substr(prefix, RSTART + 1, RLENGTH - 2) }
      section = breaking ? 1 : kind == "feat" ? 2 : kind == "fix" ? 3 : kind == "perf" ? 4 : 0
      level = breaking ? 3 : kind == "feat" ? 2 : (kind == "fix" || kind == "perf") ? 1 : 0
      if (level > bump) bump = level
      if (!section) next
      while (match(text, / \(#[0-9]+\)$/)) text = substr(text, 1, RSTART - 1)
      refs = ""; delete seen; all = subject "\n" body
      while (match(all, /#[0-9]+/)) {
        before = RSTART > 1 ? substr(all, RSTART - 1, 1) : ""
        after = substr(all, RSTART + RLENGTH, 1)
        num = substr(all, RSTART + 1, RLENGTH - 1)
        if (before !~ /[[:alnum:]]/ && after !~ /[[:alnum:]_]/ && !(num in seen)) { seen[num] = 1; refs = refs (refs ? ", " : "") "#" num }
        all = substr(all, RSTART + RLENGTH)
      }
      line = "- " (scope ? "**" scope ":** " : "") text (refs ? " (" refs ")" : "") " (" sha ")"
      entries[section] = entries[section] line "\n"
    }
    END {
      if (mode == "bump") { print bump + 0; exit }
      for (i = 1; i <= n; i++) if (entries[i] != "") { printf "%s## %s\n\n%s", (out ? "\n" : ""), titles[i], entries[i]; out = 1 }
    }'
}

bump=$(log "$stable" | summarize bump)
base=${stable#v}
base=${base:-0.0.0}
major=${base%%.*} rest=${base#*.}
minor=${rest%%.*} patch=${rest#*.}
if [ -z "$stable" ]; then
  core=0.1.0
else
  case $bump in
    3) if [ "$major" = 0 ]; then core=0.$((minor + 1)).0; else core=$((major + 1)).0.0; fi ;;
    2) core=$major.$((minor + 1)).0 ;;
    1) core=$major.$minor.$((patch + 1)) ;;
    *) echo "nothing to release: no feat, fix, perf or breaking commits since $stable"; exit 0 ;;
  esac
fi
# why: nothing new since the newest tag is a release only as a promotion: the newest tag is a pre-release of this very version
# and the channel asked for is higher than its own
if [ -n "$newest" ] && [ "$(log "$newest" | summarize bump)" = 0 ]; then
  current=$(printf '%s\n' "$newest" | sed -n -E "s/^v$(printf '%s' "$core" | sed 's/\./\\./g')-(alpha|beta)\.[0-9]+$/\1/p")
  if [ -z "$current" ] || [ "$(rank "$channel")" -le "$(rank "$current")" ]; then
    echo "nothing to release: no feat, fix, perf or breaking commits since $newest"
    exit 0
  fi
fi
if [ "$channel" = stable ]; then
  version=$core
else
  last=$(tags | sed -n "s/^v$(printf '%s' "$core" | sed 's/\./\\./g')-$channel\.\([0-9][0-9]*\)$/\1/p" | sort -n | tail -n 1)
  version=$core-$channel.$((${last:-0} + 1))
fi
tag=v$version
if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
  echo "$tag already exists" >&2
  exit 1
fi
highest=$(printf '%s\n%s\n' "$newest" "$tag" | sed 's/^v//' | sed '/^$/d' | awk -F- '{ print $1 (NF > 1 ? "~" $2 : "") "\t" $0 }' | sort -V | tail -n 1 | cut -f 2)
if [ -n "$newest" ] && [ "v$highest" != "$tag" ]; then
  echo "$tag sorts below the existing tag $newest; release on that channel or tag by hand" >&2
  exit 1
fi

notes=$(log "$stable" | summarize notes)
[ -n "$notes" ] || notes="Release $version contains maintenance changes only."
if [ "$channel" != stable ]; then notes="$channel release: a preview, not yet stable

$notes"; fi
echo "next release $tag (channel $channel, previous ${newest:-none})"
echo
printf '%s\n' "$notes"
if [ "$dry" = 1 ]; then
  echo
  echo "dry run: nothing fetched, nothing tagged; the tags and origin/master are as this clone last saw them"
  exit 0
fi
printf '%s\n\n%s\n' "$tag" "$notes" | git tag -a --cleanup=whitespace "$tag" -F -
if [ "$push" = 1 ]; then git push origin "$tag"; else echo "tagged $tag; push it with git push origin $tag"; fi
