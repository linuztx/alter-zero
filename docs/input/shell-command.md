# `!` for shell commands — run a local command from the composer

Date: 2026-06-13

## Goal

Typing **`!command` and pressing Enter runs that command locally** — a shell
escape hatch in the composer, the way openai/codex's `!` shell mode works. The
command and its output land in the conversation like a tool call (green on
success, red on failure, expandable in the Ctrl+O view), and a long command is
interruptible with Esc. In a live chat shared through `/agents`, “locally”
means in the writer's checkout, whichever keyboard submitted the command.
The shared composer handles `!` as usual (`docs/agents/agent-center.md`).

## What codex does (from `/tmp/codex/codex-rs`)

- **Trigger**: typing `!` as the first char flips `DraftState::is_bash_mode`
  and *absorbs* the `!` out of the textarea (`chat_composer.rs:3349`,
  `sync_bash_mode_from_text`). The footer hint becomes `Shell mode` in
  **light red** (`shell_mode_footer_line`, `chat_composer.rs:3152`). Esc on the
  now-empty composer exits the mode.
- **Submit**: Enter strips the `!` and runs the rest
  (`input_submission.rs:24` `submit_queued_shell_prompt`). An empty `!` instead
  posts a help notice (`Prefix a command with ! to run it locally`).
- **Execution** (`core/src/tasks/user_shell.rs`): the user's login shell
  (`-lc`), **no sandbox**, a 1-hour timeout, spawned async so the model turn
  isn't blocked; multiple may run concurrently. Output streams back via
  `ExecCommandBegin`/`ExecCommandEnd`.
- **Rendering** (`exec_cell/render.rs:375`): a `You ran` exec cell, command
  syntax-highlighted, stdout+stderr aggregated, up to 50 lines, exit code shown.
- **Interrupt**: Esc/Ctrl+C aborts — exit code `-1`, `command aborted by user`.
- **Context / history**: the output is injected into the *model's* context for
  the next turn (`user_shell.rs:399`), and the full `!command` text is recorded
  in the input history for ↑ recall (`slash_commands.rs:214`).
- **Mid-turn**: allowed — Tab queues a `!command` while the model streams, and
  it dispatches after the turn (as an auxiliary task).

## The mapping onto this codebase

We have no real model, so "inject the output into the model's context" is moot
— a `!command` is **purely local**. Everything else maps cleanly onto the
existing turn + tool machinery, so a shell run reuses the streaming strip, the
`⎿` peek/expand cell, the resize repaint, and the queue — almost no new
rendering. It **diverges** from an AI turn in two rendered ways, both matching
the user's spec:

- the spinner **status line is hidden** — no `Running… (Ns · esc to interrupt)`
  row. Its elapsed instead rides the preview as `⎿ Running… (Ns)`
  (`strip_has_status` is false for a shell turn; see *The running preview*).
- an Esc interrupt commits **no** `Conversation interrupted` notice — the
  resolved `⎿ Interrupted by user` cell is the whole record (see *Interrupt*).

### The absorbed prefix — `App::shell_mode` (codex's `is_bash_mode`)

Typing `!` as the first character of an empty composer is **absorbed**: the
bang lives in the `App::shell_mode` flag, never in the textarea, and renders
back as the composer's prompt — the box reads `! pwd`, not `❯ !pwd`
(`SHELL_BULLET`, red). `sync_shell_mode` (codex's `sync_bash_mode_from_text`)
runs after every edit/recall, so any text gaining a leading `!` — typed,
recalled, or accepted from a Ctrl+R search — is absorbed the same way.
Backspace or Esc on the **empty** shell composer deletes the absorbed bang
(exits the mode; the Esc arm sits with the palette-dismiss precedence, before
interrupt/quit). While the mode is on, the palette never opens (`/` is a path
character) and `?` types instead of toggling the band. A Ctrl+R search
*suspends* the mode (`HistorySearch::snapshot_shell` — previews show entries
raw) and cancel restores it with the snapshot. `shell_query` (mirroring
`command_query`) is the one place the leading-`!` test lives.

### Submit routing — `Action::RunShell(String)`

In `on_key_conversation`'s Enter arm, in shell mode:

- empty/whitespace draft → `Action::Notice(SHELL_EMPTY_NOTICE)`, staying in the
  mode (codex's empty-bang help).
- mid-turn → **queues as a standalone `QueuedTurn::Shell` entry** (`queue_shell`),
  run locally when its turn comes — codex's action-tagged `RunShell` dispatch
  (`submit_queued_shell_prompt`) — exiting the mode and recording the full
  `!command` for ↑ recall. **Never merged** into a text batch; see `docs/input/queue.md`.
- idle → `Action::RunShell(draft.trim())`, recording the full `!command` in
  `input_history` (codex records the whole text; recall re-absorbs the bang).

### Running it — the exec cell (`App::begin_shell` + the boundary runner)

The committed result is one Claude-Code-style **exec cell** — the `! command`
dark header, then the **whole** output as a `⎿` block (the first line under
the corner, the rest aligned beneath it), **never folded**: the user ran the
command to read its output, so every display line shows inline, blank lines
included, and nothing waits behind a `… +N lines (ctrl+o to expand)` hint —
that fold is the backend `bash` cell's alone (`docs/tools/tool-streaming.md`),
where the reader is the model and the peek is a courtesy. A line wider than
the terminal **word-wraps, spaces preserved** (`wrap_output`, the same
wrapper the Ctrl+O view uses — prose like a `sudo` error breaks at words,
`ls -l` columns that fit stay byte-exact) instead of clipping at the edge,
so no output text disappears, and a line that is a JSON document is reshaped
for display like the `bash` cell's (`exec_display_lines`). The rows are
exactly the ones the Ctrl+O view paints (`result_full_block`, the inline
twin of `tool_full_body`'s row pipeline), so the two views agree row for
row and Ctrl+O is never *needed* to read a `!` command's output — it is
still there, as the scrolling pager over the whole conversation:

```
! ls                           ← Role::Shell header: dark user-style line
  ⎿  index.html                ← first output line, under the ⎿ corner
     script.js                 ← continuation lines aligned beneath it
     styles.css

! tree .
  ⎿  .
     ├── index.html
     ├── script.js
     ├── styles.css            ← every line, however many — no fold, no hint
     └── vendor
         └── lib.js
```

The bound is the **in-memory cap** (`SHELL_OUTPUT_MAX_BYTES`, below), not a
row budget: a `! seq 1 50000` commits its retained head — thousands of rows
— into the terminal's own scrollback, where the terminal's scrolling reads
it, and closes on the `…` marker where the cap cut it.

`begin_shell(command)` (pure) sets up the turn so the existing paths produce
exactly that:

- records the **`Role::Shell` header message** up front (so a mid-run resize
  repaints it) — `message_lines` renders it like a user message (dark
  full-width block) with the red `! ` bullet;
- `streaming = Some(String::new())` — an **empty** buffer: `is_streaming()` is
  true (the strip shows, a mid-run Enter queues) but `finish_stream` records no
  phantom message;
- a `shell`-flagged `TurnStatus`: the flag makes `end_turn` skip the `Ran for
  Ns` summary (**the cell is its own record**) *and* makes `strip_has_status`
  false, so the spinner status **line is not rendered** — the status object
  still lives (it carries the boundary-supplied `elapsed` and keeps the turn
  machinery running), but `SHELL_VERB`/`↑ tokens`/`esc to interrupt` never show;
- the command as the running **shell-flagged tool**: `tool_lines` renders it
  **headerless** (no `● name(args)` — the Shell message above is the header).
  While it runs the strip's preview row is `  ⎿ Running… (Ns)` —
  `render_live`'s `shell_running_line(elapsed)`, the elapsed the hidden status
  would have carried — sitting flush under the committed header; on `ToolEnd`
  the committed `⎿` block (every row, aligned, unfolded) replaces it
  (`result_row` does the corner/
  continuation alignment). `conversation_lines` skips the blank spacer after a
  Shell message so the repaint keeps the cell flush.

The **Ctrl+O view** renders the same shell cell **headerless** too
(`tool_full_lines` skips `tool_header` for a shell tool), so the overlay shows
the `! command` dark header (the `Role::Shell` message) and the **full** output
as an uncapped `⎿` block — never the `● command` bullet that a backend tool
gets.

`tui::turn::Session::run_shell` (the I/O boundary, like `start_turn`): `begin_shell`,
commit the header lines **without** a trailing blank, then spawn
`spawn_shell_command` on a background thread that — reusing the `StreamEvent`
channel and `CancelToken` like `DummyAi` — runs `sh -c {command}` with piped
stdout/stderr drained on reader threads (no pipe-buffer deadlock), and sends
`ToolEnd { output, ok }` then `StreamDone`. The child comes from
`subprocess::spawn_detached_shell` with the registry's detach helper, so it
runs **detached from the controlling terminal** (its own session via the
`setsid` binary, else the `setsid()` helper re-exec — `crate::subprocess`,
the same spawn the model's `bash` tool uses; the full design in
`docs/tools/tty-detach.md`): a command that prompts on
`/dev/tty` (`! sudo …`) errors at once
inside the cell — `sudo: a terminal is required to read the password` —
instead of printing the prompt over the TUI and blocking on the keyboard the
event loop owns (smoke Phase 44; interactive prompts never worked here — raw
mode races every keystroke between the prompt and crossterm — so failing fast
with the real error is strictly better). **Esc** routes to the existing
`Action::Interrupt`: the cancel kills the child (the runner returns at once
*without* joining its reader threads — a reparented grandchild like `sleep`
can hold the pipe open long after `sh` dies), and `interrupt_turn` resolves
the cell as `⎿ Interrupted by user` and commits **no** `Conversation
interrupted` notice (req 2 — that cell is the record; `interrupt_turn` returns
`Kept { notice: None }` for a shell turn, so `commit_turn_failure` writes only
the tool). Output combines stdout and stderr as it arrives; a non-zero exit appends
`[exit status: N]` and resolves the cell red.

A native Windows build runs inbox PowerShell without profiles or a console,
with the same captured output, Esc cancellation and Ctrl+B handoff. A Windows
Job Object replaces the Unix process group to stop descendants when the command
ends or is cancelled (`docs/architecture/windows.md`). There is no interactive
input for a captured `!` command on either platform.

### Output too large — cap it in memory (the peak-memory fix)

A command like `! tree ~/` can emit tens of MB. Reading that whole thing into a
`String` (what `read_to_string` did) spikes **peak** RSS by the output size: a
~10MB `tree ~/` took the process from ~5MB to ~12MB (measured via
`/proc/self/status`'s `VmHWM`, scaling linearly — ~31MB peak for 30MB of output).
It is **not** a leak — RSS returns to baseline and repeated runs don't accumulate
— but it is a real, avoidable peak (a big enough command could OOM a constrained
box). The earlier "save the full output to a file" approach didn't help: it still
read everything into memory *first*, then wrote the file.

So the runner **caps what it keeps as it reads** (`tui::shell::append_capped`, codex's
`read_capped`/`append_capped` pattern). Each pipe reader retains at most
`SHELL_OUTPUT_MAX_BYTES` (100KB) and **drains the rest** — so the child never
blocks on a full pipe (the reason for the two reader threads) — tracking whether
anything was dropped. The combined stdout+stderr is re-capped to the same limit
(cut on a char boundary). Peak RSS is now flat regardless of output size (a
`VmHWM` repro: ~2.5MB for 7/10/30MB outputs, vs 9/12/31MB before). The trade-off
is that a truncated command's *retained* output is up to 100KB (vs the old 2KB
preview) — but it lives only in `App.history`, and the peak is what mattered.

The runner sends `ToolEnd { output: head, ok, truncated }` (`truncated` true when
bytes were dropped; a normal backend tool always sends `false`). The loop calls
`App::set_tool_truncated()` before `end_tool`, so the recorded
`ToolCall.truncated` makes the cell — the inline one and the expanded
(Ctrl+O) one alike — append a dim `…` marker after the last retained line:

```
! tree ~/
  ⎿  /home/me/
     ├── Codes
     ├── Downloads
     ├── Documents
     …                                   ← (thousands of retained rows)
     └── zzz/last-retained-line
     …                                   ← TOOL_TRUNCATED_MARKER: the cap cut here
```

`ui::tool_full_lines` and `ui::tool_lines` both append
`ui::TOOL_TRUNCATED_MARKER` (`…`) when `tool.truncated`: the inline cell shows
the whole retained output and no hint says more followed, so the marker is
the only thing that tells the reader the cap cut it. The dropped bytes are
**not recoverable**: unlike a paged file there is nothing to expand to; the
`…` only says "this is where the cap cut it".

The retained bytes are **folded** the way a terminal would have shown them
(`pty::fold`, `docs/tools/interactive-shell.md`): a `\r`-redrawn progress bar is
one line in its final state and colour escapes vanish, so the cell — and the
model's context, which replays it — reads the text rather than every frame
that drew it; tabs and trailing spaces stay. Non-UTF-8 bytes read as
`U+FFFD` (what `String::from_utf8_lossy` gave before the fold), so non-UTF-8
output never errors (`read_to_string` did), and a cap that splits a
multi-byte char yields a single `U+FFFD`.

### Footer — the `Shell mode` line (`ui/footer.rs`)

Like the Ctrl+R search line, the shell-mode hint takes the **footer's model
row**: `footer_rows` counts its row whenever `app.shell_mode` is on (even with
no session info), and `footer_lines` puts `  Shell mode` (red
`shell_mode_color()`, `FOOTER_INDENT`) where the model row would go. The
workspace row stays under it, so the cwd a `!` command runs in stays in
sight. The cursor stays in the input box (unlike search, which owns the
footer cursor). A band can't be open in shell mode (the palette is
suppressed, the shortcuts band needs a non-shell empty composer), so the slot
is always free.

The `?` shortcuts band gains a `! for shell command` entry.

## Testing

- `app`: typing `!` first absorbs into the mode (mid-text it's a character; an
  edit creating a leading `!` absorbs too); Backspace/Esc on the empty shell
  composer exit the mode (Esc never quits from it); the palette and `?` band
  are suppressed in the mode; Ctrl+C records the re-prefixed draft; idle Enter
  → `RunShell(trimmed)` recording `!cmd` (recall re-enters the mode; a plain
  recall clears it; a Ctrl+R search suspends and restores it, and accepting a
  `!entry` re-enters it); an empty bang → the help `Notice`, staying in the
  mode; **mid-turn Enter queues a standalone `QueuedTurn::Shell` entry** (run
  locally, never merged — two `!` commands make two entries, a text Enter after
  one opens a fresh batch, Alt+Up over it re-enters shell mode; see
  `docs/input/queue.md`); `begin_shell` records the `Role::Shell` header, flags the
  status + tool, and `end_turn` then returns no summary; interrupting resolves
  the command failed and returns `Kept { notice: None }` — no `Conversation
  interrupted` message (req 2).
- `ui`: `strip_has_status` is false for a shell turn, so `render_live` hides the
  status line and shows `⎿ Running… (Ns)` (the elapsed) as the preview, the
  strip being preview + gap only (no `esc to interrupt`, req 3);
  `message_lines(Role::Shell…)` is the dark user-style line with the red
  `! ` bullet, width-padded; a shell tool renders headerless — inline a `⎿`
  block of **every** row (continuation lines aligned under the corner), never
  folded and never hinting at Ctrl+O,
  `⎿ Running…` while running (`tool_lines`; the live preview adds the elapsed);
  the Ctrl+O `tool_full_lines` is headerless too
  (no `● ls` bullet) and shows the retained output uncapped under `⎿`,
  word-wrapped with whitespace preserved (`wrap_output` — `ls -l`/`tree`
  alignment survives, prose breaks at words; `wrap_text` stays for the
  assistant's markdown — the `! command` header itself and a user's bubble
  wrap with `wrap_output` too, `docs/input/textarea.md`); a
  truncated output (`tool.truncated` set) appends a dim `…`
  (`TOOL_TRUNCATED_MARKER`) line after the last retained line, inline and in
  the expanded view alike, while a complete output appends nothing; `conversation_lines` and
  `transcript_lines` keep the
  cell flush (no spacer after the Shell header); shell mode swaps the
  composer prompt to a red `! `; `footer_rows` is 1 in the mode without session
  info; the footer's first row shows the red `Shell mode` in the model row's
  place, the cwd kept under it; the cursor stays in the box; the shortcuts
  band lists `!`;
  `tool_header` still omits `()` for an empty-args backend tool.
- `app`: `set_tool_truncated` flags the running tool and the flag survives
  `end_tool`; it is a no-op when no tool is running.
- `src/tui/` (smoke, Phase 19): typing `!echo …` shows the `! echo …` prompt and
  the `Shell mode` footer (never `❯ !echo`); the run commits the exec cell
  (`! echo …` header + `⎿` output, no `●` header, no `Ran for` summary); a
  failing command reports `[exit status: N]`; a running `!sleep 9` shows the
  `⎿ Running… (Ns)` preview with **no** `esc to interrupt` status (req 3), and
  Esc resolves it `⎿ Interrupted by user` with **no** `Conversation interrupted`
  notice (req 2). **Phase 22**: a `!` command with >100KB output
  (`seq 1 50000`) commits its whole retained head inline — numeric rows on
  screen, no `+N lines (ctrl+o to expand)` hint — closed by the `…`
  truncation marker, writes **no** `/tmp/alter-zero-shell-*.txt` file (the
  output is capped in memory, never saved), and the Ctrl+O view ends with the
  same `…`.

## Known limitations (v1)

- ~~**Mid-turn `!command` is not run**~~ — **resolved** (codex parity): a
  `!command` submitted while a turn streams now queues as a standalone
  `QueuedTurn::Shell` entry and runs locally when its turn comes (never merged
  into a text batch). See `docs/input/queue.md`. Idle dispatch is the same `run_shell`
  path.
- **Output past `SHELL_OUTPUT_MAX_BYTES` (100KB) is dropped**, not saved — only
  the retained head is kept (with a `…` marker). The cap bounds peak memory; the
  trade-off is the tail is unrecoverable. Bump the const (or add head+tail
  retention, codex's `HeadTailBuffer`) if more is needed.
- **Commands are non-interactive by design**: no stdin and no controlling
  terminal (`crate::subprocess`), so anything that prompts (`sudo`, `ssh`)
  fails fast with its own "no terminal" error rather than hanging. Password
  flows need a non-interactive form (`sudo -n`, an askpass helper, ssh keys).
- stdout and stderr are **concatenated**, not truly interleaved.
- ~~The interrupt notice is the shared `Conversation interrupted…` text.~~ —
  **resolved**: a shell interrupt now commits no notice, the resolved
  `⎿ Interrupted by user` cell being the record (req 2; see `docs/input/interrupt.md`).
- No timeout — a hung command runs until Esc (codex caps at 1 hour).
