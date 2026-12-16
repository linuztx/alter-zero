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
  priority over activity; a failed turn or subagent needs attention too.
  Running and starting agents are working, others ready. A saved path with a
  live status subscription looks like a **Live chat** but still opens by path.
  **Inactive** means no live status, not proof that a lock is free.
- **Search** checks titles, prompt previews, directories, branches, agent
  types and IDs. A rollout ID matches a prefix of at least four characters,
  like `/resume`. Preview text is limited to 4 KiB at a character boundary;
  opening a conversation still reads the whole file. The current directory
  comes first, with sessions newest first inside each directory.
- **The worker** shares `/resume`'s round and read channel (`SessionRead`).
  It leaves out both the active path and the live conversation ID in case a
  first recording appears during the scan. An answer for a closed picker, a
  previous opening or the other picker cannot change the screen.
  Enter on a saved row takes the lock and parses the rollout on a worker
  too. Esc cancels the switch. Give opens their own counter within a picker
  round: retrying must not invalidate an outstanding status scan. Only the
  latest attempt can land. On contention, recheck the selected recording ID
  before joining; a refresh can replace a row at the same path. A discarded
  result drops its lock.

## Reading the rows

Borrow Codex's fixed marker slot between `›` and the task title. Selection
moves the chevron and highlights the name, never the status mark. A short
row drops Updated, then Status, before losing the mark. Use words as well
as colour in the status column and the selected task's details:

- **● Needs input** (warning) for a question or approval. It takes priority
  over a failure, which in turn takes priority over ordinary activity.
- **! Error** (error) for a failed reply, shell command or subagent. Both
  errors and requests count under **Needs you**, but a change between them
  must still repaint an open list. When the main turn is idle, check only
  the last history item: an error message or failed `!` cell, excluding
  `INTERRUPT_NOTICE` and `ToolErrorKind::Interrupted`. A tool failing inside
  a reply is not a failed turn. Don't carry the error into a new turn.
- **● Working** (accent) while running, **○ Ready** (success) when available,
  **○ Inactive** (dim) for a saved chat. Keep the more specific **Done** and
  **Interrupted** labels on settled subagents; a stop has a dim ring.

These static marks use the active theme, not a new animation. In both sizes
of the details pane, use dim text for the directory and `⎇` and brighter
neutral text for the branch. A long path should keep its final components
and leave room for the branch, like the footer. Neither is a link here.

## Interaction and safety

The `App` owns the selection, filter, grouping and query. Select by identity
(Main, agent id, live chat id, rollout path), never an index that can come to name a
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

Enter returns to the lead, opens a subagent or switches conversations. `n`
starts a new conversation here. Like Codex's root views, switching changes
which chat owns the screen, not which chat is allowed to make progress.
Each busy chat keeps its whole interactive `Session`: the backend, gates,
queues, workers, partial output, recorder and writer lock stay together.
The same loop drains them all. Only the focused chat has the real viewport,
stdin reader and pane reporter. Returning rebuilds the screen from that
chat, including any partial answer. A background row summarizes the whole
chat (including subagents), not a second copy of its history. It stays live
through completion until visited. Leaving an idle, recorded conversation
can release it to the saved list instead. Keep it live for an attached viewer,
an unsent draft, or a pending Ctrl+V or plugin operation, including a queued result.
Check worker senders before queued results: each worker sends before dropping
its sender. Closing `/plugins` requests cancellation, not rollback. The chat
that started the operation must still receive the result and reload changes.
If an explicit `/resume` replaced that chat with a read-only notice, don't
keep a phantom writer. When leaving the notice, drain the pending results
into the surviving session without a page round: a completion must not finish
an unrelated job just because both pages used the same round number.

**Changes reach parked chats at the event, not on focus.** All resident
sessions in this loop share one project key and checkout. Apply a plugin
change to their loaded plugins, registries, hook runners and MCP managers
before taking more input, including when a parked chat initiated it. Keep
page results, notices and new private reviews with the initiating chat.
Serialize package changes with the registry commit, not the download.
Keep the old package and data until the registry write succeeds. A reload
reads only committed packages. While a writer is busy, check each resident
copy against the latest published install record and project setting. Never
retire by name alone. When that registry can't be read, withdraw only
affected copies, not unrelated plugins. A project disable can temporarily
suspend a copy re-enabled elsewhere until the registry is readable again.
A new local chat waits at **Opening chat…** for a coherent read. On a
registry or package read failure, keep the center open for retry before
assembly. Existing chats keep only their own copies of unreadable packages
still enabled at the same installation. Keep the review pending until the
package is readable, while applying other changes immediately. Never run
startup with inherited definitions: a previous copy may be gone or a new
hook missing. Each managed installation gets its own executable paths, so
a stale hook or server cannot launch its successor. Build the chat under a
shared store lock, with the full set of committed hooks and servers. Existing
live chats and joins don't need a new backend and skip that wait.
A pending read follows a retiring chat to a surviving one, but a private
review never does. Even when a catalog refresh and plugin changes share a
read, the initiating chat gets its own review. Match the installation,
not result order. Track actual offers separately from pending definitions.
Repairing the lock or registry, or reopening `/plugins`, retries the read,
not the operation.
Check the install identity on joined input and at commit. A queued removal
also checks the installation or
the marketplace and its full membership, not just the names.
Propagate saved project and plugin server decisions only to matching files
and entries. Drop queued calls and pending sign-ins for retired connections.
A review or tool prompt awaiting input must not approve a replacement under
the same name. Use **Review** in `/mcp` to decide on a pending entry from a
sibling chat. A focus switch alone never repeats a dismissed review.
Apply saved hook decisions by source file and exact hook identity, without
re-reading configuration or copying unrelated trust records. Grants apply to
new turns. Revocations also stop future launches in a turn already underway
(`docs/extensions/hooks.md`). Don't poll a healthy store.
Quitting stops the chats this process runs; viewers elsewhere lose the live
connection, not the saved conversation.

A switch through the center **never restores a checkpoint**. Local chats
share this checkout. A running chat keeps its host's checkout. Keep
`/resume` as the explicit, between-turn restore route, but don't restore
files or switch worktrees while another chat **in this process** is busy.
This doesn't protect edits in other processes using the same checkout.
Initialize and check the checkpoint store for each new peer, even when the
original launch had it off. Saved chats and forks keep their existing chain;
only a fresh chat needs a baseline (`docs/sessions/checkpoint.md`).
Never open a live writer twice or archive its file. `x` stops a running
subagent via the roster's cancellation path; it cannot clear a finished row.
`a` then `y` puts a saved session away via `/resume`'s locked archive move.
Any other key cancels the confirmation. The archive is recoverable in
`/resume`. Stop and archive are not attachment commands.

## Shared live sessions

One interactive `Session`, several equal keyboards. On Linux and macOS,
Enter on a running chat joins its writer directly, even mid-turn. Don't
promote the saved-file follower or take a control lease automatically: both
would still show a different transcript and keep a second editor. Instead,
the writer continues to own the model, checkout, lock, queue, recorder,
**including unsent input** and the only question and permission gates. The
same OS account can see and edit the draft, press Enter, steer, interrupt
with Esc, or answer a prompt from either terminal without a handoff.
This is a trust boundary around the account, not the first keyboard. Both
can change the permission mode and remember approvals for the project.
Detaching does not undo either. Bind a key to the permission mode its
keyboard saw, including in `/settings` and over an outstanding request:
two terminals cycling from edit must not accidentally advance to master.
New chats use the run's explicit mode or the directory's latest saved mode,
not the live gate of a sibling. Returning to an existing chat keeps its gate.

- **Display.** Render from the writer's `App` at the joining screen's size
  using the normal conversation, Markdown stream, live region, cursor,
  Ctrl+O and Ctrl+D builders. Send styled rows, never executable terminal
  output, a serialized model request, login fields or image bytes. Keep
  committed rows and the still-changing region ordered. Do not stitch a
  file reader's independent view of history to an excerpt of the current
  turn. Normal frames must not re-render history or wait on a slow socket.
- **Context.** Ctrl+D opens the writer's ordinary context pager in just
  this terminal. Tab reads the live classifier for the same lead or viewed
  agent. Use the same builders as a local open, including over prompts.
  Keep the page, moves, scroll positions, follow flags and context cache per
  screen. Release the cached body on close. Mask stored values before text
  wraps and send only the visible rows, not a second history or request.
- **Pictures.** Negotiate the joining terminal's cell size and graphics
  availability. Lay out the writer's pictures for that screen only, under
  the chat's Show images and Image width settings. Replace each reserved
  block's process-local markers with a frame-local reference to its absolute
  path, cell dimensions and slice offset. The receiver validates the file
  and geometry, interns its own placement and stamps it with its own graphics
  protocol, including in Ctrl+O. Never relay terminal escapes or pixels.
  Uploads use the owning chat's Auto-resize images setting, even for a
  parked chat's subagents. Snapshot the switch per encode or tool call
  (`docs/rendering/images.md`).
- **Navigation.** Each terminal keeps its own geometry, pager scroll,
  command center, query, grouping and selection. Left on an empty composer
  or `/agents` returns to that terminal's list; in an editor Left moves the
  cursor. Ctrl+G detaches locally, even inside a prompt or pager, or when
  the writer can't answer. Opening a pager, resizing or leaving must not
  take other terminals out of the chat. On disconnect return to the list, never
  replay keys into the local chat or take over an abandoned writer. Start a
  saved-file follower only if no compatible writer could be joined.
- **Input.** Deliver typed keys and bracketed pastes in order through the
  owning event loop and normal chat handlers, not a second submission path.
  Bind each batch to the draft revision (edits and cursor), shell mode and
  the visible target, never the raw draft or a hash of a stored value. A
  delayed Enter cannot submit someone else's edit or become shell input.
  A queued Enter must never answer an unseen approval. Don't dispatch keys
  to the host's command center or quit it on a visitor's behalf. A keyboard
  queues bursts behind one unacknowledged batch. Only a change of highlight
  caused by that batch can retarget a queued Enter. Changing turn, history,
  request, question tab, input field or menu page clears the burst, as does
  a rejected key. A rejection retires its own burst, **not** a never-sent
  answer typed after a different prompt appeared and still on that exact
  choice. Echo compact page and choice signatures, not the full query.
  Include the selected command, file, skill or provider/model identity: a
  refresh can change the choice without changing the row number. A checkbox
  toggle advances the answer revision without changing the question page.
  One keyboard can still move and confirm or check several options. Only a
  frame painted at the current size can release queued input. Closing either
  pager ends the burst on both sides, so `q` then Enter cannot confirm a hidden
  command or approval.
  Count consumed presses separately from whether the result still matches
  this frame. Keep unsent plain composer text locally on a conflict, never
  retry a submission or an approval. Ctrl+Y restores held text as a paste
  into the same chat only. Drop it on clear or detach. Allow up to 2 MiB of
  paste data across the outstanding batch, queued and held text, plus room
  for 2,048 queued keys and one batch of 128. A refused paste isn't a
  disconnect. Only its sender sees the toast (`docs/screen/toast.md`).
  On that keyboard keep Enter and Tab behind a refused paste until a
  replacement paste or a subsequent edit. Compare the active field, not
  the hidden draft: typing into a picker filter or recalling a different
  same-length draft counts. Moving a highlight, stepping through Ctrl+R
  previews, moving a cursor, a no-op deletion and receipts for earlier keys
  don't. The writer reports the last press that edited the field, not its
  length or contents. Temporarily covering the composer with a search,
  menu or prompt doesn't release it. Cancelling Ctrl+R restores the guard;
  accepting a match replaces the draft. A new question or permission prompt
  still takes its own answers. The guard never owns Ctrl+D's Tab.
- **Commands.** Use the normal palette and inline pages, including their
  Enter, Tab, search, paste and Esc handling. A keyboard can open `/model`,
  `/settings`, `/context` or `/theme` and another can finish the choice.
  Keep credentials (`/login`, `/secrets`, `/mcp`), session or checkout
  changes (`/resume`, `/fork`, `/archive`, `/worktree`) and the full-screen
  `/diff` on the original terminal. Consume the command and say where to run
  it instead of silently ignoring the key. Never send input into a private
  form, rewind or quit the writer from another terminal.
  When a settings change opens a private hook or server review, show the
  other screens where to finish it, not the settings picker behind it.
  Keep `/hooks` and `/plugins` browsable. Only the original keyboard can
  change a hook's trust or write to the account-wide plugin store: install,
  update or uninstall a plugin, or add, update or remove a marketplace.
  Check the source of the **acting key**, not the keyboard that opened the
  page, before changing the trust snapshot or starting a job. A refused
  confirmation leaves the page open. Project enablement stays shared.
- **`/clear` resets the conversation, not the keyboards.** Run the writer's
  normal cancellation, hooks, recorder reset and scrollback purge once.
  Unlink the old offer before releasing the lock and drop its status
  subscriptions, but keep established screens connected across the blank
  slate. Only advertise the new file after the writer actually locks it. A
  pending handshake for the old file must not join the new conversation.
  Reject keys and rewind selections for the pre-clear history, even on an
  idle clear. Defer a hidden writer's inline rebuild until its local overlay
  closes. Replace a parked chat's row, not its place in the list. Refresh
  the saved inventory and status subscriptions on return from a visit.
- **Discovery.** `src/tui/attachment/socket.rs` names the socket
  `/tmp/alter-zero-mirror-<uid>/v6-<digest>.sock`, using the first 32 hex
  digits of SHA-256 over the canonical rollout path bytes. A rewrite may
  replace the file's inode. Open the private directory without following a
  symlink, check owner and mode (0700), require an owned socket and check
  the kernel peer UID at both ends. Only the lock holder can publish. On a
  collision, reclaim only a refused socket, checking device and inode again
  before unlinking. A crash can leave a name; a name is never authority.
  Access is scoped to the OS account, **not** proof of a particular binary.
  Withdraw the offer before dropping the lock, including on fork and resume.
  A failed bind isn't a published offer. Retry while still the writer, and
  retry transient accept failures without dropping the listener. Both back
  off from 100 ms to 2 s (`docs/sessions/session-lock.md`).
- **Join.** The scan worker checks for candidates; the open picker subscribes
  to statuses only. Opening a contended path connects separately with the
  viewer size and optional pixel cell size. Both sides check the protocol
  version and recorded session ID.
  Inventory connections cannot send commands or keep a host resident.
  `src/tui/attachment/wire.rs` uses a big-endian u32 length and JSON: 4 KiB
  hello, 128 KiB input parts and 512 KiB output parts. Only live connections
  accept multiple parts: the high bit promises a continuation after a full
  part. Deliver the whole paste (up to 1 MiB before JSON escaping) or paint
  (16 MiB on the wire) atomically. Per writer, allow up to 32 pending
  handshakes, 32 status subscriptions and 32 interactive screens, counted
  separately. Give handshakes and writes five seconds. Independent futures
  avoid cancelling half a frame. Each producer waits for its last
  `SessionRead` delivery. Reserve the single output slot **before** advancing
  a terminal's commit frontier, so a blocked write coalesces draws without
  losing rows. Dropping a job aborts it, and token identity rejects deliveries
  left in the channel.
- **Scrollback.** `src/tui/attachment/screen.rs` holds a `StreamRender` at
  each terminal's width and only emits new stable rows. On join, resize or
  withdrawal, rebuild from the same committed history as local reflow. The
  screen is bounded at 320 columns by 160 rows. A page flowing into scrollback
  defers commits until its closing rebuild. Mask stored values before wrapping
  editor, history, pager, question and live reasoning text. Invalidate
  cached rows when the registry changes (`docs/rendering/transcript-navigation.md`).
  Omit paths containing stored values. Strip link and image handles from the styled
  rows, and strip control characters on receipt.
  `src/tui/attachment/viewer.rs` paints the ordinary inline viewport and
  hardware cursor. Returning to the source chat rebuilds its own history,
  never flushing the source's pending rows into the joined conversation.

### Terminal coverage

`196-followchat` withdraws just the test socket to exercise older writers.
`197-attachchat` checks a real permission, resize, shared drafts, the full
transcript, Ctrl+D over the prompt, a multipart bracketed paste and one
recording. `198-attachhandoff` exercises three terminals, a parked host, a
multipart question, abrupt disconnect and host exit.
`199-attachstream` checks a parked command clock, a Markdown reply visible
before its first save and interrupts of both turns on the original writer.
`200-attachcommands` checks shared menus, pastes and the original-terminal
hint, then clears from both sides, during a reply under Ctrl+O and while
parked. The new chat stays writable and discoverable; the old one stays saved.
`201-attachviews` compares both Ctrl+D screens, switches pages with Tab
and checks inline and Ctrl+O pictures across different directories and cell
sizes, including a change of Show images. `202-attachinput` exercises
Ctrl+G over a pager and a draft, a refused paste through a writer redraw,
cursor movement, a cancelled history search, filtering and equal-length recall.
`203-pluginjob` checks cancellation while a package is moved aside,
opening after a CLI change, and an uninstall across a locked `/resume`.
It also checks that a busy reload retires only the removed skill and adopts
the next committed set when the writer releases the lock.
`204-attachtrust` checks original-keyboard decisions on shared hook and
plugin pages after a writer redraw. `205-chatconfig` verifies revocation on
a still-parked turn, plugin disablement in both directions, a project server
disabled from another chat, an explicit Enable over a legacy disable and a
pending plugin server replaced while another entry stays unchanged. It also
checks the package, plugin data and both live managers after an uninstall
that couldn't save the registry.
`206-chatmode` covers new chats after a sibling changes the saved mode,
including a launch override and a worktree switch.
`134-hooknotify` pauses the only viewer of a parked chat and checks for one
notification after it draws.

## Following a chat open in another terminal (fallback)

If a live join fails before the first frame, stay inside the center and
borrow `/resume`'s Ctrl+T transcript layout. Don't replace the current
conversation with an inline lock notice: that ended an idle local chat, swallowed ← without
other peers and sent Esc to the wrong picker.
The source chat keeps its own input, work and pending approvals. In the
follower, ← or Esc goes back to the very same selection, grouping, filter
and search. ↑/↓, Page Up/Down and Home scroll; End follows the bottom again.
Typing and pastes never reach either conversation.

Only the original terminal may write, answer or interrupt. `r` retries:
require the lock **before** re-reading, still without a checkpoint restore.
An inaccessible lock is not proof that a known writer let go; keep the
reader in place. `f` explicitly forks from a fresh read into a new chat
with its own recording and pictures. `n` starts fresh. Don't promote a
reader when the writer exits or start hooks for a preview.

Follow **saved** progress, not partial tokens, live command output or
approval prompts. Watch the selected file's directory for appends and
atomic replacements, not the lock or a timer. Install the watch before the
first read. One cancellable worker coalesces notifications and renders
complete newline-terminated records off the loop. A replacement or shrink
starts over after checking the conversation ID; a resize renders at the new
width. Drop stale replies, even after revisiting the same row. Keep a usable
snapshot if watching isn't supported and say it's not live. No automatic
retry, ownership transfer or change to `--continue` and `/resume`.

## Runtime ownership

`src/tui/chats.rs` hands the real viewport, reader, input recall, clipboard
lease, update and telemetry checks and herdr reporter to the new owner.
The original session keeps its own `App`, stream, scratchpad, permission
and ask gates, and live subagents. A parked viewport is a sink, not `-p`:
a command still waits for approval. Answer by focusing its chat or by
answering directly in any attached terminal. For the Notification hook,
the viewer acknowledges a permission ID after a successful inline draw at
its current size, before sending any answer. Publication, a discarded frame,
a status subscription or a pager covering the prompt doesn't count. Accept
the acknowledgement only for the still-open request. The same gate as the
writer's own display deduplicates it across repaints and keyboards.
The shared secret registry keeps redaction current across chats.

`src/tui/event_loop.rs` prioritizes keys and the visible draw tick. Among
other events it chooses fairly between the foreground and the remaining
chats, rotating the starting peer after each background wake. The original
receivers wake the loop directly. A hidden frame tick services the roster
and question deadlines. When a terminal actually shows the chat, ask the
normal animation scheduler when its next frame is due, even when the writer
is parked or under an overlay. A status-only subscription or idle chat
never starts an animation chain. Normal turn-end and loop-bottom work still
runs for the owner, including draining its queue
and writing its own recording. The focused `App` gets only a row per peer;
a status or title change can repaint an open center, not the transcript.
Live ids and paths are removed from both disk lists. An idle chat with no
recording and a non-empty history cannot be reloaded, so it stays resident.

Like `/resume`, this is an alternate-screen picker. Share its chip, selection
and keyed-hint dress; shrink from side-by-side details to a single list with
compact details before dropping them. A short screen must still show the
selection. No polling for status. While the overlay is up the
normal commits queue. Esc returns by the ordinary catch-up draw, except for
resize and an open agent view; switching transcripts rebuilds from the chosen
one (`docs/architecture/overlay-repaint.md`, `docs/agents/agent-view-streaming.md`).
