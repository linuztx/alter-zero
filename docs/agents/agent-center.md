# Agent command center — ← on an empty composer, or `/agents`

The question is “which task needs me, and how do I get there?” The ↓ roster
answers for one conversation; `/resume` answers for files on disk. Neither
alone can show a busy agent beside work put down yesterday. The center is a
third **view**, not a third store. It keeps both of those routes intact.

## What to borrow

In `openai/codex` (`dbc9fac`), `codex-rs/tui/src/bottom_pane/chat_composer/agents_navigation.rs`
leaves Left to the editor unless the composer is empty. The snapshots beside
`app/agent_center/` show a full-screen task list with counted filters, groups,
search, a detail pane and contextual keys. Adopt that shape, including the
`← for agents` invitation even before the first agent starts. Don't require a
server or infer another process's activity from a file timestamp.

- **Main** and **visible subagents** are live rows, including finished agents
  during their normal linger. Unlike a rolled-up task, each child opens its
  own conversation. Don't resurrect a hidden, retired or historical agent.
- **Saved chats** come from `/resume`'s capped, newest-first scan across
  directories, excluding the current file and the archive. Respect the same
  thread-title setting. Load off the event loop; the user can already pick a
  live row or leave. Only the open round can accept the result.
- **All, Needs you, Working, Ready, Inactive** count the rows matching the
  search, before the status filter. An outstanding question or approval takes
  priority over activity; a failed agent needs attention too. Running and
  starting agents are working, settled ones ready. Inactive means saved,
  not loaded here. The usual lock and read-only notice still apply on open.
- **Search** checks titles, prompt previews, directories, branches, agent
  types and IDs. A rollout ID matches a prefix of at least four characters,
  like `/resume`. Preview text is limited to 4 KiB at a character boundary;
  opening a conversation still reads the whole file. The current directory
  comes first, with sessions newest first inside each directory.
- **The worker** shares `/resume`'s round and read channel (`SessionRead`).
  It leaves out both the active path and the live conversation ID in case a
  first recording appears during the scan. An answer for a closed picker, a
  previous opening or the other picker cannot change the screen.

## Interaction and safety

The `App` owns the selection, filter, grouping and query. Select by identity
(main, agent id, rollout path), never an index that can come to name a
different task while the user reads. The first selection is the conversation
already on screen. ↑/↓ move, Home/End and Page Up/Down travel, Tab/Shift+Tab
filter, Ctrl+G toggles Directory / Status, `/` searches and `?` shows the
keys. In the list, j/k and Ctrl+N/P also move, g/G jump to the ends and →
opens the selected row. On a short help page, ↑/↓ scroll the keys. Search
owns typing and pastes; Esc backs out before leaving. Ctrl+C closes the
center, not the program. A prompt arriving underneath still needs its normal
answer; opening a row never answers it. A clipboard read can finish after
the center opens: if that puts a draft in the composer, return to review it
before switching transcripts.

Enter returns to the lead, opens a subagent or uses the ordinary `/resume`
path (including the checkpoint and session-lock rules). Never replace a
conversation out from under running or queued work. `x` stops a running
subagent via the roster's cancellation path; it cannot clear a finished row.
`a` then `y` puts a saved session away via `/resume`'s locked archive move.
Any other key cancels the confirmation. The archive is recoverable in
`/resume`. No bulk or remote actions.

Like `/resume`, this is an alternate-screen picker. Share its chip, selection
and keyed-hint dress; shrink from side-by-side details to a single list with
compact details before dropping them. A short screen must still show the
selection. No polling or extra animation clock. While the overlay is up the
normal commits queue. Esc returns by the ordinary catch-up draw, except for
resize and an open agent view; switching transcripts rebuilds from the chosen
one (`docs/architecture/overlay-repaint.md`, `docs/agents/agent-view-streaming.md`).
