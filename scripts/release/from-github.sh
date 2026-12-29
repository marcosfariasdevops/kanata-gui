#!/bin/sh
# The two steps of .github/workflows/tag-release.yml, which tags a release on GitHub's runner once the owner approved its notes.
#   sh scripts/release/from-github.sh preview <channel>     puts the next version and its notes in the run's summary, and tag=<tag> in its outputs
#   sh scripts/release/from-github.sh tag <channel> <tag>   tags the checked-out commit of master, pushes the tag and starts release.yml for it
# gh takes the token from GH_TOKEN and the repository from GH_REPO; git needs a credential that may push the tag.
set -eu
cd "$(dirname "$0")/../.."
usage() { echo "usage: sh scripts/release/from-github.sh preview <channel> | tag <channel> <tag>" >&2; exit 2; }

# why: `next release v1.2.3-alpha.1 (channel alpha, ...)` is the first line tag.sh prints; with nothing to release it prints another line
next() { printf '%s\n' "$1" | sed -n '1s/^next release \(v[^ ]*\) .*/\1/p'; }

# why: GitHub runs a job whose environment has no required reviewer, or does not exist, without waiting for anyone. Both steps check it,
# since the tag job can be rerun alone
needs_reviewer() {
  reviewers=$(gh api "repos/$GITHUB_REPOSITORY/environments/release" \
    --jq '[.protection_rules[] | select(.type == "required_reviewers") | .reviewers[]] | length') || reviewers=0
  [ "$reviewers" -gt 0 ] || { echo "the release environment has no required reviewer (Settings > Environments > release)" >&2; exit 1; }
}

step=${1:-} channel=${2:-}
[ -n "$channel" ] || usage
case $step in
  preview)
    needs_reviewer
    [ "$GITHUB_REF" = refs/heads/master ] || { echo "release from master, not $GITHUB_REF" >&2; exit 1; }
    plan=$(sh scripts/release/tag.sh --dry-run --channel "$channel")
    tag=$(next "$plan")
    [ -n "$tag" ] || { printf '%s\n' "$plan" >&2; exit 1; }
    printf '# %s\n' "$plan" >> "$GITHUB_STEP_SUMMARY"
    echo "tag=$tag" >> "$GITHUB_OUTPUT"
    echo "$tag waits for approval; its notes are in the run's summary"
    ;;
  tag)
    tag=${3:-}
    [ -n "$tag" ] || usage
    needs_reviewer
    if tagged=$(git rev-parse -q --verify "refs/tags/$tag^{commit}"); then
      # why: a rerun after the push, when only starting release.yml failed
      [ "$tagged" = "$(git rev-parse HEAD)" ] || { echo "$tag already points at another commit" >&2; exit 1; }
    else
      now=$(next "$(sh scripts/release/tag.sh --dry-run --channel "$channel")")
      [ "$now" = "$tag" ] || { echo "the next release is ${now:-none} now, not the approved $tag: start again" >&2; exit 1; }
      sh scripts/release/tag.sh --push --channel "$channel"
    fi
    # why: a tag pushed with GITHUB_TOKEN starts no workflow; only a dispatch does
    gh workflow run release.yml --ref "$tag"
    ;;
  *) usage ;;
esac
