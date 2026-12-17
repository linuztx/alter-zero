#!/usr/bin/env bash
# Phase 197 — native web tools show summaries inline and sources in Ctrl+O
#
# The research demo makes two scripted calls in separate rounds through
# the native formatters. It never contacts a provider (docs/tools/web.md).

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S197="${S}_web"
launch "$S197" 100 50
submit "$S197" "Research a Rust library and summarize its documentation"
turn="$(wait_settled 24 "$S197" -S -80 -- -F "$SETTLED_REPLY")" || fail "the research demo never settled"
dump "web summaries" "$turn"
expect_has "$turn" -F '● WebSearch("Rust async runtime documentation")' "missing search header"
expect_has "$turn" -F "⎿  Found 2 results (ctrl+o to expand)" "missing result count"
expect_has "$turn" -F "● WebFetch(https://tokio.rs/tokio/tutorial)" "missing fetch header"
expect_has "$turn" -F "⎿  Read 1 page · 43 characters (ctrl+o to expand)" "missing page summary"
expect_lacks "$turn" -F "URL: https://tokio.rs/tokio/tutorial" "source text leaked into the inline cell"

keys "$S197" C-o
transcript="$(wait_pane 5 "$S197" -F "URL: https://tokio.rs/tokio/tutorial")" || fail "missing source in Ctrl+O"
dump "web sources in Ctrl+O" "$transcript"
expect_has "$transcript" -F "● WebSearch(" "the transcript lost the search"
expect_has "$transcript" -F "● WebFetch(" "the transcript lost the page read"
expect_has "$transcript" -F "Build an async Rust client" "the transcript lost the fetched text"
keys "$S197" q
wait_for 5 "$S197" -E "$FOOTER_RE" || fail "the composer did not come back after Ctrl+O"

keys "$S197" C-d
context="$(wait_pane 5 "$S197" -F "URL: https://tokio.rs/tokio/tutorial")" || fail "missing source in Ctrl+D"
dump "web sources in Ctrl+D" "$context"
expect_has "$context" -F "webfetch" "the model context lost the fetch call"
expect_has "$context" -F "Build an async Rust client" "the model context lost the fetched text"
keys "$S197" q
wait_for 5 "$S197" -E "$FOOTER_RE" || fail "the composer did not come back after Ctrl+D"
