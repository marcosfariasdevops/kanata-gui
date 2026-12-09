#!/bin/sh
# Writes crates/frontend-kde/src/words.rs, the bridge of the KDE frontend's Words object, from the shared code's messages without
# values (Message::fixed in crates/core/src/text/message.rs): the test in crates/frontend-kde/src/words_bridge.rs prints it
# between two marks, since only Rust can list the enum. scripts/i18n/extract.sh runs it; the test fails while the file is out of
# date. Run it in the dev box: sh scripts/dev/box sh scripts/i18n/words.sh
set -eu
cd "$(dirname "$0")/../.."
out=crates/frontend-kde/src/words.rs
tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
UPDATE_WORDS=1 cargo test --quiet -p kanata-gui-kde --bin kanata-gui-kde -- --nocapture --exact \
    words_bridge::words_rs_is_what_the_messages_give |
    sed -n '/^\/\/ BEGIN words.rs$/,/^\/\/ END words.rs$/p' | sed '1d;$d' > "$tmp"
if [ ! -s "$tmp" ]; then
    echo "words.sh: the test printed no bridge" >&2
    exit 1
fi
cmp -s "$tmp" "$out" || cp "$tmp" "$out"
