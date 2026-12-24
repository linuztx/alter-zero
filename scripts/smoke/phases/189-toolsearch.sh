#!/usr/bin/env bash
# Phase 189 — a tool search shows how many tools it loaded, their schemas only in Ctrl+D

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# The offline demo's `tool-search` scenario (docs/testing/dummy-backend.md)
# plays one `toolsearch` call over six deferred tools of a GitHub and a
# Linear server, answered by the real search (docs/tools/tool-search.md *On
# screen*). As with the skill cell (Phase 76), the cell is the whole visible
# surface — `● ToolSearch(github issue)` over `⎿  Loaded 2 tools`, the count
# and no names — while the model reads the two tools' full schemas, closed by
# a line saying they stay loaded:
#   - the schemas never reach the inline conversation;
#   - Ctrl+D shows them, because they are what the model was sent;
#   - Ctrl+O keeps the cell and not the schemas, and the composer comes back.
S189="${S}_toolsearch"
launch "$S189" 100 40
submit "$S189" "show me tool search"
turn="$(wait_settled 24 "$S189" -S -80 -- -F "$SETTLED_REPLY")" || fail "the tool search demo never settled"
dump "the search cell" "$turn"
expect_has "$turn" -F "● ToolSearch(github issue)" "no '● ToolSearch(github issue)' cell header"
expect_has "$turn" -E "⎿  Loaded 2 tools *$" "the cell is missing its 'Loaded 2 tools' row, or the row says more"
expect_lacks "$turn" -F "<function>" "the loaded schemas leaked into the inline conversation"
expect_lacks "$turn" -F "mcp__github__" "a loaded tool's full name leaked into the inline conversation"

# Ctrl+D: the derived context carries the schemas, since they are what the
# model was sent (ToolOutcome::context).
keys "$S189" C-d
wait_pane 5 "$S189" -F "C O N T E X T" >/dev/null || fail "Ctrl+D never opened"
context="$(wait_pane 5 "$S189" -F "mcp__github__get_issue")" || fail "Ctrl+D does not show the loaded schemas"
dump "Ctrl+D" "$context"
expect_has "$context" -F "Call them through toolcall" "Ctrl+D lacks what the search told the model"
expect_has "$context" -F "mcp__github__create_issue" "Ctrl+D lacks the first loaded tool's schema"
expect_has "$context" -F "These tools are now loaded and stay in context." "Ctrl+D lacks the line saying the load lasts"
keys "$S189" q
wait_for 5 "$S189" -F "dummy_model_name" || fail "the composer did not come back after Ctrl+D"

# Ctrl+O: the transcript keeps the cell, not the schemas — the transcript is
# what happened, Ctrl+D what was sent.
keys "$S189" C-o
transcript="$(wait_pane 5 "$S189" -F "● ToolSearch(github issue)")" || fail "the transcript lost the search cell"
dump "Ctrl+O" "$transcript"
expect_has "$transcript" -E "⎿  Loaded 2 tools *$" "the transcript lost the cell's row, or the row says more"
expect_lacks "$transcript" -F "<function>" "the transcript dumped the schemas (they belong to ctrl+d)"
keys "$S189" q
wait_for 5 "$S189" -F "dummy_model_name" || fail "the composer did not come back after Ctrl+O"
