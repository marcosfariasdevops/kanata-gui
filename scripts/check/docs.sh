#!/bin/sh
# Checks every tracked Markdown file: each relative link, and each `path` in backticks that starts with a top-level
# directory of the repo (or that sits next to the Markdown file, as in a skill), must name a file or directory that
# exists. CHANGELOG.md is history and is left out, and so are paths a build writes (any `build/` or `target/`
# directory). Also fails while docs/adr/README.md is not what scripts/check/adr-index.sh prints. Prints one line per
# miss and exits 1 if there is any.
set -eu
cd "$(git rev-parse --show-toplevel)"

misses=$(mktemp)
trap 'rm -f "$misses"' EXIT

tops=$(git ls-files | sed -n 's|^\([^/]*\)/.*|\1|p' | sort -u | tr '\n' ' ')

git ls-files '*.md' | grep -v -e '^CHANGELOG\.md$' | while IFS= read -r file; do
    awk -v tops=" $tops" '
        /^[ \t]*(```|~~~)/ { fenced = !fenced; next }
        fenced { next }
        {
            line = $0
            while (match(line, /\]\([^)]+\)/)) {
                target = substr(line, RSTART + 2, RLENGTH - 3)
                line = substr(line, RSTART + RLENGTH)
                sub(/^</, "", target); sub(/>$/, "", target)
                sub(/[ \t].*$/, "", target)
                if (target ~ /^(https?:|mailto:|#)/) continue
                sub(/#.*$/, "", target)
                if (target != "") print NR "\tlink\t" target
            }
            line = $0
            while (match(line, /`[^`]+`/)) {
                span = substr(line, RSTART + 1, RLENGTH - 2)
                line = substr(line, RSTART + RLENGTH)
                if (span !~ /\// || span ~ /[ *?<>{}$|\\]/ || span ~ /\.\.\./) continue
                if (("/" span "/") ~ /\/(build|target)\//) continue
                first = span; sub(/\/.*$/, "", first)
                if (index(tops, " " first " ") == 0) continue
                sub(/:[0-9].*$/, "", span); sub(/#.*$/, "", span); sub(/\/$/, "", span)
                # a path inside the submodule belongs to upstream; a clone without it has the directory empty
                if (span ~ /^third_party\/kanata\//) span = "third_party/kanata"
                print NR "\tpath\t" span
            }
        }
    ' "$file" | while IFS="$(printf '\t')" read -r n kind target; do
        case "$kind" in
            link) resolved="$(dirname "$file")/$target" ;;
            path) resolved="$target"; [ -e "$resolved" ] || resolved="$(dirname "$file")/$target" ;;
        esac
        [ -e "$resolved" ] || echo "$file:$n: $kind to a missing $target"
    done
done | sort -t: -k1,1 -k2,2n > "$misses"

sh scripts/check/adr-index.sh | cmp -s - docs/adr/README.md || echo "docs/adr/README.md: out of date, run sh scripts/check/adr-index.sh > docs/adr/README.md" >> "$misses"

if [ -s "$misses" ]; then
    cat "$misses"
    echo "$(wc -l < "$misses" | tr -d ' ') problems in the docs" >&2
    exit 1
fi
