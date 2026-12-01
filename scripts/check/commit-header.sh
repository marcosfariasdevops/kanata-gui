#!/bin/sh
# Exits 0 when the line on stdin is a Conventional Commits header, or one git writes itself (merge, revert, fixup).
# echo 'feat(ui): device list (#12)' | sh scripts/check/commit-header.sh
IFS= read -r header || true
case $header in
  'Merge '* | 'Revert "'* | 'fixup! '* | 'squash! '* | 'amend! '*) exit 0 ;;
esac
printf '%s\n' "$header" | grep -Eq '^(feat|fix|chore|docs|refactor|test|perf|build|ci|style|revert)(\([^()]+\))?!?: [^ ]' && exit 0
echo "not a Conventional Commits header: $header" >&2
echo "e.g. feat(ui): device list (#12); types: feat fix chore docs refactor test perf build ci style revert" >&2
exit 1
