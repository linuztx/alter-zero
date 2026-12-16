# Inline Conversation TUI — Design

Date: 2026-06-07

## Goal

A minimal, readable, well-documented inline terminal UI (ratatui) for a
user ↔ AI conversation. The AI side is a **dummy** that streams a canned
response chunk-by-chunk, with **tool calls interleaved** in the reply — a
guided demo of the UI that resolves its scripted calls with the *real*
executor's output and closes by pointing at `/login` and `/model`
(`docs/testing/dummy-backend.md`). The
layout must be responsive to terminal width, and the visual style should echo
Claude Code (a bottom-pinned input field framed by a top/bottom rule, messages
and tool calls flowing above it in normal scrollback). Everything that can be
unit-tested must be unit-tested.

The same session also runs with **no screen at all**: `alter-zero -p
"prompt"` answers one prompt for a script, a cron job or a CI step — the
answer on stdout (or JSON), problems on stderr — every step too with
`--verbose` — an exit status to branch on,
nothing asked ([`headless.md`](../cli/headless.md)). It is the TUI's own `Session`
over a viewport that paints nowhere, so the conversation it records is the
one the TUI would have.

The same binary also ships as a **headless Kali Linux container**
([`docker.md`](../distribution/docker.md)): the published release on Kali Rolling with a small
set of command-line tools, for Docker and Podman. It changes nothing about the
app — the container is somewhere to `exec` into — but it is where two things
the app takes from its surroundings have to be handed over on purpose: the
terminal's identity, which picks the image protocol, and the display server,
which Ctrl+V reads the clipboard from.

A [native Windows build](windows.md) runs the same inline and headless
sessions. Its console reads the startup cursor position without consuming
input, and its model and `!` shell use captured PowerShell instead of Bash.
GitHub releases carry native x64 and ARM64 ZIPs. The PowerShell one-liner
selects the machine's native architecture, verifies the matching ZIP, and
adds the installed binary's directory to the user and current shell's `Path`
without changing shell preferences (`docs/distribution/release.md`).
The Windows update notice still points to the release page; it does not run
an installer.

## Behaviour

- The conversation runs in ratatui's **inline viewport**. Only full-screen
  overlays use the alternate screen. Finished messages scroll up into your
  real terminal history, exactly like Claude Code.
- The **live region** stays pinned at the bottom:
  - an **input field framed by a top/bottom rule** (`❯ ...`),
  - and, **only while a turn is in flight**, a strip above the box: a **preview
    row** showing the in-progress AI line (or a running tool's pulsing-grey header), a
    blank **gap row**, a **status line** —
    `(●•·   ) {verb}… ({elapsed}s · {↓|↑} {n} tokens · Thinking for {m}s · esc
    to interrupt)`, a
    codex/Claude-Code-style indicator (see *Status indicator* below) — then
    another blank gap row so the status clears the box's top rule. Idle, that
    strip collapses and the box sits directly under the chat.
- Type a message, press **Enter** to send. The user message is flushed to
  scrollback, then the dummy AI streams a reply.
- **Streaming → scrollback, line by line.** As the reply grows, each wrapped
  line that can no longer change (under greedy word-wrap only the last line
  can still change) is committed to scrollback via `insert_before`. The
  current partial line is shown live in the preview row, held off the box by the
  blank gap row. On completion the final line is committed too, with a blank
  spacer line after it — and as the streaming strip collapses, that committed
  spacer becomes the single blank line between the reply and the box (no double
  blank). A blank spacer is also committed after every user message.
- **Status indicator.** While a turn is in flight, the strip's status line opens
  with the session's **spinner** — by default `gravity`, a ball hopping along
  a braille track and bouncing off both walls; `/spinner` picks among nine
  styles, the comet's Larson-scanner sweep among them (`docs/screen/spinner.md`,
  `ui::spinner_spans`),
  then a per-turn whimsical **verb** (`Hatching`, `Spelunking`, …, walked by
  a turn counter through a sixty-word catalog held to the rules in
  `docs/screen/status-indicator.md` *The verb catalog*, from a start the boundary
  picks at random per session) whose white text
  carries a codex-style **shimmer** — a bright-white raised-cosine band
  sweeping the chars every 2 s
  (`ui::shimmer_spans`, ported from openai/codex) — a
  **timer** in whole seconds, a cumulative **token** estimate (`↑` for uploaded
  tokens — the user's input at turn start and a tool result folded back — `↓`
  while the reply streams; never reset mid-turn),
  `Thinking for Ns` *only* while the model is in a thinking phase, and a closing
  dim **`esc to interrupt`** hint (codex's discoverability hint). The turn opens
  with a deliberate **pre-stream pause** (the backend waits before its first
  chunk — `DummyAi`'s `STARTUP_DELAY`, 3s, overridable via
  `ALTER_ZERO_STARTUP_DELAY_MS`; its per-chunk pace, `CHUNK_DELAY`, is the
  twin knob `ALTER_ZERO_CHUNK_DELAY_MS`, which is how the offline backend
  mimics a model streaming a few tokens a second — `docs/architecture/slow-stream.md`) so
  the indicator is visibly working first: the
  just-sent user message is counted up front (`App::count_user_input`, `↑`), so
  the pause shows `↑ N tokens` and the timer ticks. The strip reserves **no
  preview row** while there is nothing to preview (`preview_rows` 0 —
  the status sits one blank below the user message, no stray empty line, like
  codex); the preview appears only once the reply streams (or a tool runs — a
  running backend tool previews its whole `header + ⎿ Running…` cell, so a long
  command isn't clipped, `docs/tools/tools.md`), and the first chunk flips the arrow
  `↓`. While the
  turn's status line is on screen the draw branch re-arms an animation frame
  every 32 ms (codex's cadence), so the spinner runs, the shimmer waves, and
  the timer moves even with no events; anything else that moves with the clock
  alone — a blinking bullet, a roster counter — books one frame for its next
  change, and a still screen books none (`ui::animation_frame_in`,
  `docs/performance/idle-cpu.md`). On
  finish the line is replaced by a dim, committed **`{done verb} for Ns`** summary
  — the past tense of the verb the line wore last (`Hatched for 12s`), the verb
  moving on every 30 s of a turn (`docs/screen/status-indicator.md`) —
  that flows into scrollback (a `HistoryItem::Summary`, so it survives a resize
  and lists in the Ctrl+O transcript — stamp-free, like every non-user item).
  Time is impure, so — like
  the timestamp clock — the loop owns the `Instant`s and feeds the pure status
  only computed `Duration`s (`App::set_status_times`; the same value drives the
  displayed seconds and both animation phases). See `docs/screen/status-indicator.md`.
- **Responsive:** every draw re-wraps to the current terminal width, measured in
  **display columns** (`unicode-width`) so CJK/emoji wrap and pad correctly.
- **Growing input box.** The input field is multi-line and grows downward as the
  text wraps (or as explicit newlines are added with **Ctrl+J / Alt+Enter /
  Shift+Enter** — `docs/input/shift-enter.md`), so a long message is never lost off the
  right edge. The live region height is
  therefore dynamic: `LIVE_MIN_HEIGHT` (a one-row box, no preview strip) at rest,
  growing one row per wrapped input line up to the terminal height (plus a preview
  + gap row while a reply streams), after which the box scrolls internally to keep
  the cursor's wrapped row in view (`ui::input_scroll` follows the cursor,
  wherever the textarea has it). The box is
  **content-anchored** like Claude Code / codex — its top stays put and it grows
  *downward*, only scrolling the chat up once it reaches the screen bottom (never
  jumping to the bottom). Geometry is pure (`ui::live_height`, `ui::repin`) and
  unit-tested.
- **Resize reflow (both directions, both dimensions).** Any size change must
  re-present the visible chat. A *width* change stales every wrapped line (the
  on-screen lines keep their old wrapping until redrawn). A *height* change is
  subtler: the emulator scrolls or clips the screen contents to fit the new
  height, moving them out from under the tracked viewport row — so repainting at
  the stale row leaves phantom input boxes behind and pushes the chat out of
  view (codex redraws everything from source on every resize and re-clamps its
  insert viewport into the new screen; we follow it). So `App` retains a
  `history` of finished messages and, on **any** dimension change,
  `term::resized` re-clamps the tracked viewport inside the new screen and the
  loop repaints from history: the viewport is seated at the top and the tail
  that fits above the live region is rewritten in place — re-wrapped to the new
  width, wider or narrower (`term::reflow`). Lines that had already scrolled
  into the terminal's own scrollback keep their original wrapping. Guarded by
  `smoke.sh` Phase 17 (a height-only shrink, a grow back, and a mid-stream
  shrink must each leave exactly one input box with the conversation tail in
  view).
- **Tool calls (Claude-Code style).** A reply can interleave tool calls. Each
  renders inline as a **coloured bullet header** `● name(args)` — a **blinking grey** while
  it runs (shown live in the bottom region's preview row), **green** when it
  succeeds, **red** when it fails — plus a **collapsed** one-line `⎿` peek of its
  output with a `(ctrl+o to expand)` hint when more is hidden. The full output is
  never shown inline. A tool call splits the assistant text around it: the run of
  text before a tool is committed as its own message so the scrollback (and the
  resize repaint) keeps text and tools in the exact order they streamed. The dummy
  runs a `Read` (green) then a `Bash` (red) per turn so all three colours show.
  With a **real** backend these tools are driven by the model: it can call
  `bash`/`read`/`write`/`edit`, which run locally in an agentic loop and feed
  their results back until it answers in plain text (`docs/tools/tools.md`) — an
  empty reply, or one cut off at the output cap, is asked to continue rather
  than taken for the answer (`docs/llm/unfinished-replies.md`). An
  `edit`/`write` cell renders its output as a **diff** — green `+` / red `-` rows
  in the `⎿` gutter.
- **Collapsed tool groups.** Unless the `/settings` **Verbose output** row
  is on, a run of reads, searches and listings — `Read` calls and the `bash`
  commands `read_only::read_kind` classifies (`ls`, `grep`, `rg`, `find`,
  `cat`, `head`, …) — and of every other `bash` command, the session
  steps that work what one left running (`bashsend`, `bashwait`,
  `bashkill`, `bashlist`) and the MCP calls (`called Deepwiki 2 times`) is
  one cell instead of a cell per call:
  `● Searching for 1 pattern, reading 2 files, listing 1 directory… (ctrl+o
  to expand)` live — a described command's own words, `● Run the test
  suite…`, while the row shows it — its bullet blinking for as long as the
  group is open, between calls too, then one dim bullet-less `Ran 1 shell
  command · 1 errored, read 2 files, listed 1 directory (ctrl+o to expand)`
  line once something that is not part of it arrives — a call of another
  kind, reply text, an error, the turn's end. The group is derived from the history (`app::group_run`), so
  every rebuild paints the same line; Ctrl+O keeps every call whole
  (`docs/tools/tool-groups.md`). In auto mode the same commands, when they
  *provably* only read (`read_only::is_read_only`), skip the classifier
  (`docs/tools/permissions.md`).
- **Clickable links (OSC 8).** Every URL an assistant reply shows — a bare
  `https://…` in prose, a list item, a table cell, inline/fenced/indented code,
  a heading, or a `[text](url)` target — is painted wrapped in an OSC 8
  hyperlink carrying the **whole** URL, so
  clicking any *fragment* of a wrapped URL opens the full target. (A URL wider
  than its row hard-breaks visually — a narrow terminal, a table column — and
  the terminal's own per-row detection used to open just the first fragment:
  `https://github.com/linuz` off a `…/linuztx` link.) Marking a run moves
  no character; code and headings gain only the invisible target,
  detected across syntax-style boundaries before wrapping, and the dress is
  scoped to the link itself: a `[text](url)` suffix's decoration `(`/`)` keep
  the surrounding prose's colour rather than the target's blue + underline, so
  the run the eye reads as the link is the run a click opens. A terminal
  without OSC 8 consumes the escape and behaves exactly as before. **Where
  the terminal is known to open hyperlinks, a labelled link is its label
  alone** — `Source: FIDE`, in the link dress, the address behind it —
  instead of `Source: FIDE (https://www.fide.com/…)`: decided once at startup
  from the environment and the name the terminal answers the startup read
  with (`links::detect_target_display` — kitty, Ghostty, WezTerm, iTerm2,
  VS Code, Alacritty, foot, the VTE family, Windows Terminal, a herdr pane;
  the answer is what names the terminal over `ssh`; never under a
  multiplexer or in an editor's own terminal, and
  `ALTER_ZERO_LINK_TARGETS=hide` / `show` overrides it), and only for a web
  address a hyperlink can carry whose label spells no other address. On
  every terminal a link with no label is its target, a label that is its
  own target — a file named by its path, an address written out — is
  written once, and a link with no target is its label. A label of several
  words is one
  underlined, clickable run, spaces included; `/export` spells the address
  out whatever the screen shows. The URL
  rides from the renderer (where it is still whole) to the paint boundary in
  `Style::underline_color` as an
  interned 24-bit id, stripped at emission — `docs/rendering/links.md`. A
  `● Read/Write/Edit({path})` header's path links the same way to the
  **file** — `links::file_url`, the absolute `file://` URI behind whatever
  short form the row shows — so a click opens it, while the `⎿ Wrote …`
  corner row beneath stays plain. The sign-in pages link the URL they ask
  the user to open — `/login`'s, and `/mcp`'s **Authenticate** page, whose
  authorize URL is linked verbatim so a click opens exactly what `c` copies
  and the browser was handed (`links::is_whole_url`; the `/mcp` page used
  to print it as plain rows, opening a truncated URL). Gated by
  `ALTER_ZERO_HYPERLINKS` (default on); `smoke.sh` Phases 87, 113, 149 and
  158.
- **The Ctrl+O tool-output view.** Ctrl+O (from either screen, even mid-stream)
  opens a **separate full-screen overlay** — on the terminal's *alternate screen*,
  so the inline conversation is preserved — styled as **codex's Ctrl+T
  transcript pager**: a dim slash-tiled `/ T R A N S C R I P T` title row, the
  scrolling body with vi-style `~` filler rows past its end, a dim `─`
  separator carrying the **scroll percentage** right-aligned (0% top, 100%
  bottom), and two dim key-hint rows above a final blank row. The body is the
  **full conversation transcript**: every user/AI message **and** every tool
  call's **complete** (expanded) output, interleaved in the exact order they
  happened, plus the live tail (in-progress reply / running tool) **plus the
  still-queued backlog** (the inline strip's inset `  ❯ …` rows, so a queued
  message is never hidden — `docs/input/queue.md`), scrollable (↑/↓ PgUp/PgDn,
  Home/End jump, ←/→ to the previous or next entry). While the window opens
  inside a cell whose header has scrolled off, **that header is pinned over
  the body's top rows** — a command's `● Bash(…)`, a `!` command's `! cmd`,
  an agent's `● Agent(…)` — so the output on screen always says what printed
  it, Ctrl+D's pinned entry extended to headers that wrap
  (`docs/rendering/transcript-navigation.md`). It **opens
  pinned to the bottom** and tail-follows new content as it streams in (scroll up
  to read back; scrolling to the bottom re-engages following). Committed rows
  stay pre-warmed in compact storage: one text slab, interned styles and
  encoded spans. A short syntax token's length and style index usually
  share a single byte. Refreshing the live tail releases unused trailing
  styles while preserving the IDs of retained spans. The pager expands only
  its visible rows, preserving instant opens and complete output while
  reducing retained memory
  (`docs/performance/memory.md`, `docs/rendering/tool-view-performance.md`). It is the
  expanded counterpart of the inline view (where tools are collapsed): each tool's
  full output hangs under the same `⎿` gutter as the inline peek — a backend tool
  keeps its `● name(args)` header over it, a `!` shell cell stays headerless — with
  continuation rows aligned under the corner. The
  conversation **keeps streaming and updating underneath**: while the overlay is up
  the event loop still drains reply events into `App` (so the view updates live)
  but holds off committing to scrollback — and a turn that ends there still
  **dispatches the next queued entry immediately** (codex parity: the open
  transcript gains the new user entry and follows the new turn live, the
  deferred user bubbles regenerated from history on return); Ctrl+O (`q`, or
  Esc — unless idle with a previous user message, when Esc instead begins the
  backtrack preview in place, `docs/input/backtrack.md`) returns, and the inline
  view is repainted from `history` to catch up — and **so does quitting** (Ctrl+C)
  from the overlay, which repaints before exiting so a turn that finished while the
  overlay was up restores its `Done for Ns` summary rather than the stale streaming
  strip it left frozen on the main screen. The overlay is read-only (typing is
  ignored). Its frames are **diffed against what is already on the alternate
  screen**, and a frame that changes nothing is not written at all — which is
  what lets you select and copy text out of it *while a turn streams*, since a
  terminal drops a mouse selection the moment the cells under it are rewritten
  (`docs/architecture/overlay-repaint.md`). The draw tick correspondingly stops re-arming the
  status animation's clock chain while an overlay is up: nothing it animates is
  on screen there, and every event source schedules its own frame, so the page
  still repaints the instant its content changes. Only the **user** message shows a **wall-clock timestamp** (12-hour,
  no seconds, e.g. `03:20 AM`): dim, **right-aligned on its own line below the
  message** (after a blank row) — the **only** stamp displayed anywhere (AI
  replies, tools, and turn summaries record one but never show it); the inline
  conversation never shows any. The clock is injected at the I/O boundary
  (`App::set_clock`, a real `chrono::Local` clock in `tui::host`; `None` in unit
  tests → empty stamp) and each item stores the pre-formatted string, so the
  pure library stays clock-free. See `docs/rendering/timestamps.md`.
- **The `/diff` Git review.** A read-only, alternate-screen review of the
  current Git worktree, including staged, unstaged, and untracked files. A
  themed two-pane layout puts a searchable, filterable file list beside the
  selected patch, with change counts, old/new line numbers, hunk navigation,
  and visible pane focus. `1`–`4` select All/Unstaged/Staged/Untracked;
  `/` searches paths, Tab changes focus, `n`/`N` move between hunks, and `r`
  refreshes. Git loads asynchronously. Outside a Git worktree the loading
  screen returns to chat with an explanatory toast; no repository is initialized.
  `q`, Esc, or Ctrl+C return to the preserved conversation. See `docs/slash-commands/diff.md`;
  `smoke.sh` Phase 120 covers the complete review flow in temporary repos.
- **Slash-command palette (Claude-Code style).** When the input is a **bare
  command token** — `/`, `/cl`, `/clear`, but *not* `ask /clear` or anything past
  a space/newline — a scrollable command **palette opens below the input box** (a
  third band in the live region). It lists a registry of `SlashCommand`s
  (`app::COMMANDS`: name + description + effect — currently `/clear`,
  `/copy`, `/export`, `/init`, `/compact`, `/context`, `/usage`, `/archive`, `/resume`, `/agents`, `/model`, `/effort`, `/fork`, `/worktree`, `/diff`, `/login`, `/settings`,
  `/theme`, `/mascot`, `/spinner`, `/hooks`, `/skills`, `/mcp`, `/plugins`, `/donate`, `/sponsor`, `/discord`, `/secrets`, and `/quit`),
  filtered by name-prefix as you type after the `/`; `/` alone matches everything.
  ↑/↓ move the highlight, and the list shows at most `MENU_MAX_COMMANDS` (5)
  commands at a time over a dim `(n/total)` counter in the names' column — which
  match the highlight is on, of how many the query matched, the pickers' counter
  (`docs/architecture/view-flow.md` *A picker's page*), left out only on a terminal too narrow
  to hold it whole, since a count cut at the edge would misread. The registry
  has outgrown the window, so a bare `/` shows `/clear` through `/compact` over
  the count. The window keeps the highlight **centered** like `/model` and
  `/resume` (`centered_window`): ↓ walks it down to the middle row, then
  the list scrolls under it, so the commands above *and* below it stay in view
  and each step scrolls the next one in, sliding to an edge only where the list
  runs out (the first rows anchor at the top, the last flush with the tail — ↑
  from `/clear` wraps to `/quit` on the bottom row). The edge-pinned window it
  replaced (`menu_window_rows`, the variable-height `menu_window` the `@` and `$`
  pickers used too, until they took the centered window as well) only scrolled
  once the highlight crossed the bottom edge and then held it there, hiding
  everything past it;
  descriptions line up in a column (names padded to `MENU_DESC_COL`), **wrap**
  onto continuation rows indented to that same column when the terminal is too
  narrow for them (nothing the palette says is ever silently cut; the
  descriptions themselves stay concise and product-name-free, ≤ 53 columns, so
  the standard 80-column terminal shows one row per command, five rows and the
  counter's), with a second limit for when they do: the band never takes more
  than `MENU_MAX_ROWS` (8) rows, the counter's included — where descriptions
  wrap, the window (`centered_window_rows`, the variable-height
  `centered_window`) shows fewer *whole* commands rather than growing under the
  box or clipping text, centering the highlight by *rows*: each whole entry
  joins whichever side of it holds fewer rows so far (above on a tie,
  `centered_window`'s middle row) until neither side's next entry fits or the
  window holds five, whichever comes first (a bare `/` shows four commands at
  60 columns, two at 44) — and
  the selection wears the **`→ ` marker** the `@` and `$` pickers already did
  (`MENU_MARKER`, every other row opening on `MENU_INDENT`, its width in spaces,
  so the names share one column two in from the edge — the same column the
  footer the band displaces starts at) **and** lights up cyan whole (name *and*
  description the same colour, continuation rows included) while the others
  are dimmed grey. The colour alone used to carry it, which a monochrome
  terminal or a plain capture of the screen cannot see: the marker says which
  row Enter runs in either. A miss's
  `No matching commands` placeholder sits in the names' column too.
  **Tab/Enter run** the highlighted command; **Esc** dismisses the palette (instead
  of quitting) and stays dismissed within the same token (delete the `/` and retype
  to reopen). The box's top is unchanged when the palette opens — it's reserved
  *below* the box — so the cursor never jumps. Running a command **consumes the
  input** and dispatches an `Action`: `/clear` → `Clear` (a full wipe — see
  below), `/quit` → `Quit` (exits — codex's `/quit`/`/exit`, "exit Codex"),
  and `/copy` →
  `Copy(String)` (codex's `/copy` — the last assistant response to the
  system clipboard, the loop doing the write at the boundary (arboard, then
  the user's terminal: tmux's own buffer inside tmux, an OSC 52 escape
  elsewhere) and confirming with a toast; with no response yet the command is
  `Toast(COPY_EMPTY_NOTICE)` instead, `/compact`'s empty rule — see
  `docs/slash-commands/copy.md`), and `/resume` →
  `OpenResumePicker` idle or `Toast(RESUME_BUSY_NOTICE)` mid-turn
  (codex blocks it while a task runs — see `docs/sessions/resume.md` and the /resume
  bullet below), and `/init` → `Submit(INIT_PROMPT.trim_end())` idle
  (codex's `/init`:
  the canned `prompts/init.md` prompt — generate an `AGENTS.md` contributor
  guide, never overwriting an existing one — submitted as a regular user
  turn the model's tool loop answers; mid-turn a `Toast(INIT_BUSY_NOTICE)`
  like codex's `available_during_task = false` — see `docs/slash-commands/init.md`), and
  `/compact` → `Compact` idle (codex's manual context
  compaction — a summarization turn whose invisible reply becomes the
  append-only `HistoryItem::Compaction` marker the context derivation bridges
  from; mid-turn a `Toast(COMPACT_BUSY_NOTICE)`, an empty context a
  `Toast(COMPACT_EMPTY_NOTICE)` — see `docs/context/compact.md`, `smoke.sh`
  Phase 50; with the model's context window known the footer carries a
  `{used}/{window} ({pct}%)` gauge and a running turn **compacts in the
  background** — a summary written while the agent works, swapped in at the
  ceiling (the window less 15%), the cell tagged `· background`, and a
  subagent the same on its own thread —
  `docs/context/background-compaction.md`, Phases 51, 171, 172 and 173), and `/context` →
  `OpenContextUsage` idle or mid-turn (the read-only page that breaks the
  window down by what fills it and reports the provider's tokens in/out and
  cache hit, kept live by the boundary — see `docs/context/context-usage.md`,
  `smoke.sh` Phase 144). A `Notice` is recorded as
  a `Role::System` message and committed to scrollback like any other. Adding a
  command later is a one-line registry edit + an effect arm in
  `run_selected_command` — the palette, filtering, scrolling, and dispatch don't
  change.
  **`/clear` mid-turn is a kill.** `App::clear_conversation` wipes the whole
  conversation state — `history`, the streaming buffer, a running tool, the
  live status, *and the queued backlog* — recording nothing (no partial, no
  interrupt notice, no summary), and the loop's `Clear` arm cancels + detaches
  the in-flight backend and swaps in a fresh reply channel (`abandon_inflight` —
  the Esc-interrupt dance minus the commits; never `join()`ing on the loop, the
  interrupt-lag fix in `docs/input/interrupt.md`) before the blank repaint, so a stale
  chunk or `ToolStart` can't repopulate the cleared state and stream into the
  fresh screen. Codex instead
  *disables* `/new`/`/clear` while a task runs (`available_during_task` → the
  red `'/clear' is disabled while a task is in progress.` notice; Tab can queue
  one for the turn's end — `QueuedInputAction::ParseSlash`); killing is a
  deliberate divergence: `/clear` here means "stop and wipe *now*". The
  ↑-recall input history still survives (drafts aren't part of the
  conversation). Guarded by `smoke.sh` Phase 16: nothing may stream in after a
  mid-turn `/clear`, and the next turn must run normally.
- **`?` shows a shortcuts band** (codex's footer shortcut overlay — see
  `docs/input/shortcuts.md`): pressing `?` (shift-modified or not) in an **empty
  composer** toggles a keyboard-shortcuts overview in the palette's slot below
  the box — `{key} for {thing}` entries (keys cyan, labels dim) inset two
  columns like the footer row whose slot it takes, running down as many
  columns as the terminal holds whole (three at 80 columns, up to six on a
  wide one — the fewest rows the width allows, never fewer than three — and
  on a narrow pane two columns of labels without their `for`/`to`, then one
  entry per row) and, on a terminal too short for the whole band, ending on
  a dim `… +N more` row counting what did not fit; it lists the sigils `/`,
  `!`, `@`, `$`, the history keys `↑` and `ctrl+r`, the editing keys
  `shift+enter`, `ctrl+v` and `ctrl+w/u/k`, the running turn's `tab`, `alt+↑`
  and `ctrl+b`, the views `ctrl+o` and `ctrl+d`, the modes `ctrl+t` and
  `shift+tab`, and `esc` and `ctrl+c`;
  the `esc` entry reads `to interrupt` while a turn runs, `esc esc to edit
  previous` idle with a message to edit, and `to quit` otherwise.
  With a draft in the box `?` is just a character. The band is display-only,
  never modal: any other key closes it and still performs its action — except
  Esc, which only dismisses (the palette's Esc rule; idle Esc would otherwise
  quit). The band and the palette never show together, and the cursor stays
  put when the band opens (it is reserved below the box).
- **Steer or queue while a turn streams** (`docs/input/queue.md`). **Enter**
  hands a message to the running model turn (`App::steered`): the agent
  reads it after the round's tool results, before its next request. **Tab**
  queues a separate follow-up turn (`App::queued`). Both consume the draft,
  record it for ↑ recall and show it **above the box**, inset two columns and
  styled like a sent user message (`❯` bullet, dark background, wrapped).
  A blank row separates batches. Keep the whole backlog visible.
  A `!` command gets its own turn; drafts with images and messages typed
  during shell or compaction turns also go to the follow-up queue. Slash
  commands run through the palette. At turn end, including an Esc interrupt,
  any messages the model didn't read become one batch at the front. Dispatch
  the front entry right away (`App::drain_next_batch`, FIFO). Each message
  commits as its own bubble; the backend gets one joined prompt.
  **Alt+Up** on an empty composer pulls back the last follow-up entry to
  edit, or the last unread steer if there are no follow-ups. A text batch
  comes back newline-joined. All these actions use the same queue and
  composer whichever terminal has the chat open.
- **A session-context footer under the box** (codex's footer status line — see
  `docs/screen/footer.md`): the live region's last two rows. The model row
  shows the backend's `ReplySource::model_name()` with its thinking mode,
  speed tier and running shells, and the context gauge — a bar, the counts,
  the whole percent — pinned at its right edge; the workspace row under it
  the home-relativized working directory (`display_cwd`: `~`, `~/rel`, or
  absolute), the git branch checked out there and the permission mode
  pinned under the gauge — inset two columns, a narrow row shedding the
  gauge's counts and bar before it cuts anything with `…`. `← for agents`
  uses only spare space on the model row when plain ← can open `/agents`.
  A band **displaces** both rows, idle and mid-stream alike
  (codex's popups take its row the same way), and they return when the band
  closes; the Ctrl+R line and the other occupants take the model row's
  place. The strings are injected at the I/O boundary
  (`App::set_session_info`, `App::set_git_branch`, the `set_clock` pattern)
  so the pure core never reads the environment.
- **Backend errors & cancellation.** A reply backend (`ReplySource`) may end with
  `Error(msg)` instead of `StreamDone`; the partial reply (if any) is kept and a
  red error notice is shown below it. The built-in `DummyAi` never errors — this is
  the seam for a real model. Quitting mid-stream trips a `CancelToken` so the
  backend stops promptly and its thread is reaped before exit.
- **Real LLM backend & the dummy toggle** (`docs/llm/llm.md`). The `llm` module is a
  drop-in `ReplySource` for any OpenAI-compatible endpoint: it streams
  `/chat/completions` over blocking `reqwest` + a hand-rolled SSE reader (so it
  stays on the same plain OS thread as `DummyAi`, polling the `CancelToken`
  between frames), splitting `<think>`/native `reasoning` deltas out into the
  `Thinking for Ns` status. `tui::models::ModelSession` holds the backend as a `Box<dyn
  ReplySource>` so it can be swapped live. The **dummy is the default and the
  fallback** — the real backend activates only when a provider, model, and API
  key all resolve and `ALTER_ZERO_DUMMY` isn't set — so the app always runs
  offline and `smoke.sh` (which configures none of that) stays on the dummy.
- **`/model` picker** (`docs/llm/llm.md`). An **inline** picker (it replaces the
  composer in the bottom region, unlike the alternate-screen `/resume`): `/model`
  opens on **every configured provider's** kept `/v1/models` listing
  (`{config_home}/model-cache/`, `docs/llm/model-cache.md`) and fetches in
  parallel (one worker thread each) only what is an hour old, a self-hosted
  server's list, or everything on **Ctrl+R** — a kept list shown at once
  under `refreshing…` while it is fetched again, each fetch outliving the
  picker that started it (kept when it lands, waited on by a reopen,
  retired by a `/login` save) — merging them into one
  provider-tagged list as they land (a provider that fails is noted beside
  the counter, the rest staying put; one whose kept rows stay is `not
  refreshed`, never `unavailable`), lists
  them with type-to-search under a `Select model` title and a dim subtitle
  (`→` marks the selection, `❯` the search prompt, seven rows at a time over
  the `(n/total)` counter — `docs/architecture/view-flow.md` *A picker's page*), and
  `Enter` rebuilds the backend for the chosen model, updates the footer, and
  **persists the choice** to `~/.alter-zero/config.json` (`llm::settings::Settings`)
  so it's the default next run **in this working directory** — a directory
  launched in for the first time takes the last choice made anywhere and pins
  it as its own (`docs/config/per-directory-state.md`) — and into the session's own
  rollout, so a resumed conversation comes back on the model it was on rather
  than the directory's current entry (`docs/sessions/session-model.md`). With no provider configured it shows a cyan
  `run /login` hint instead of a list. **Opens mid-turn** (unlike `/resume`) —
  and replaces the composer *only*: the streaming strip keeps its rows above
  the picker, so the running turn's status line and live tool cell stay
  visible while you browse (the ↓ manager band's geometry —
  `ui::layout`'s `strip_above_rows`/`view_split`; `docs/llm/llm.md`).
- **`/login` onboarding** (`docs/llm/llm.md`). A second **inline** flow, rooted at
  three ways in under a `Select login method` title (no search line: three
  rows are a question, not a list): a subscription's account sign-in, an API
  key — pick a provider
  (headerless list), then paste its key (masked, under an `Enter your … API
  key` title) — or a **local model** server, whose address is **tested before
  it is saved**: the page lists the server's models the way `/model` will, a
  failure stays on the page in red, and a server answering 401 asks for its
  token (`docs/providers/local-models.md`). On save the key, token or address is written
  to `~/.alter-zero/.env` (`llm::keystore::EnvFile`, a pure `.env`
  reader/writer) so it **persists across runs** — key resolution consults the
  real process env first, then this file. Because `std::env::set_var` is
  `unsafe` (forbidden here), the loaded keys live in an in-memory map, never
  the process env. Opens mid-turn — over the same kept streaming strip — like
  `/model`.
- **Your own providers** (`docs/providers/user-providers.md`). The shipped providers are
  embedded; a user's `~/.alter-zero/providers.toml` is laid over them block by
  block — a new id adds a provider, a shipped id is patched key by key — and
  re-read whenever `/login` or `/model` opens. A re-read never takes the
  running model's provider away: a file that can't be used keeps the whole
  table, and one without a usable definition of the provider in use keeps
  that one's, since every rebuild resolves it again. Every problem in it is a
  red toast, raised again at each of those opens, that costs only its own
  block, never a silently missing provider.
  `ALTER_ZERO_PROVIDERS_FILE` names a file that stands alone, and a
  `providers.toml` in the working directory is never read, since a checkout
  must not be able to point a stored key at a host of its choosing.
- **Esc interrupts a streaming turn** (ported from openai/codex — see
  `docs/input/interrupt.md`): a single Esc while a turn is in flight cancels + detaches
  the backend (never `join()`ing it on the loop — joining couples the UI to the
  thread's worst case, the interrupt-lag fix; the real backend's blocking
  network ops live on their own detached transport thread so the streaming
  thread acknowledges the cancel within ~50 ms — `docs/llm/llm.md`), keeps the
  partial reply, resolves every tool call in flight as failed
  (`Interrupted by user`) — a parallel batch's running call **and** each
  `⎿ Waiting…` sibling, every one keeping its red cell and its place in the
  next request's context (`docs/tools/parallel-tools.md` *Interrupting a batch*) —
  and commits the red `Conversation interrupted - tell the model what to do
  differently.` notice. A kept model turn keeps its receipt below the notice.
  Before any output, with nothing pending, Esc instead puts the submission
  back in the composer. The same rules apply from either terminal in a shared
  chat. The palette still wins: Esc with the palette open only dismisses it,
  even mid-turn. The status line advertises `esc to interrupt`.
- **Esc Esc edits a previous message** (codex's backtrack — see
  `docs/input/backtrack.md`): from an idle, empty composer with a previous user
  message, the first Esc **arms** the gesture (the footer's model row shows
  `esc again to edit previous message`; any other key disarms), the second
  opens the Ctrl+O transcript overlay as a **preview** with the newest user
  message highlighted (reversed video, scrolled into view), Esc/← step
  older / → newer (clamped), and **Enter rewinds**: the highlighted message
  and everything after it leave the history, the overlay closes, the truncated
  conversation repaints, and the message's text lands back in the composer to
  edit and resend. `q`/Ctrl+O cancel. Esc quits only when there is nothing to
  backtrack to (a fresh session, or right after `/clear`) — quitting otherwise
  is Ctrl+C or `/quit`.
- **↑/↓ recall submitted messages** (shell-style, ported from codex's
  `ChatComposerHistory` — see `docs/input/input-history.md`): with an **empty
  composer**, ↑ recalls the last submitted message (older with further
  presses, clamping at the oldest), ↓ steps back toward the newest and **past
  it clears the composer**. Recall replaces the draft with the cursor at the
  end; the gate (`InputHistory::should_navigate`) keeps the arrows' day job —
  a typed draft, an edited recall, or an interior cursor falls through to
  normal cursor movement, and the open palette still intercepts ↑/↓ first.
  Adjacent duplicate submissions collapse; the history survives `/clear` and now
  **spans sessions** — `App::input_history` is seeded from a persistent
  `history.jsonl` at startup (read on a thread, so the first frame does not
  wait on it, and seeded before the first key) and each sent input is
  appended at the boundary, so
  ↑/↓ (and Ctrl+R below) reach inputs typed in previous runs
  (`docs/input/history-persistence.md`); recalling a bare `/token` re-derives the
  palette like typing it.
- **Ctrl+R reverse-searches that history** (codex's reverse incremental
  search — see `docs/input/history-search.md`): the footer's model row becomes a
  `reverse-i-search: {query}` line (query cyan; on a match `enter accept ·
  esc cancel` hints; on a miss a red `no match`), the hardware cursor moves to
  the end of the query, and **every key belongs to the search** while it's
  open. Typing filters case-insensitively (substring, newest first, duplicate
  texts collapsed) and previews the newest match in the composer with the
  query occurrences highlighted reversed+bold; Ctrl+R/↑ step older and
  Ctrl+S/↓ step newer (clamping at both ends — the match is kept, codex's
  `AtBoundary`); Backspace/Ctrl+H pop the query, Ctrl+U clears it; a no-match
  query shows the original draft again but keeps the search open. **Enter
  accepts only an actual match** — the search closes, the text stays as an
  editable draft (cursor at the end), ↑/↓ browsing is seated at the accepted
  entry, and a bare `/token` re-opens the palette like a recall. **Esc/Ctrl+C
  cancel**, restoring the pre-search draft *and cursor* (Esc never reaches
  interrupt/quit — the palette-dismiss precedent; Ctrl+C neither clears nor
  quits); Ctrl+O cancels first, then opens the overlay.
- **`!` runs a local shell command** (codex's `!` shell mode — see
  `docs/input/shell-command.md`): typing `!` first **absorbs** into `App::shell_mode`
  (codex's `is_bash_mode`) — the bang becomes the composer's red `! ` prompt
  (`! pwd`, never `❯ !pwd`) and the footer flips to a red `Shell mode` hint;
  Backspace/Esc on the empty shell composer exit the mode, and the palette/`?`
  band are suppressed while it's on. Enter from an **idle** composer runs the
  draft under `sh -c` on a background thread, reusing the turn machinery
  (`App::begin_shell`) to commit a codex-style **exec cell**: the `! command`
  header on the dark user-style line (a `Role::Shell` message, recorded up
  front so a mid-run resize repaints it) with the command's `⎿` output **flush**
  below — `⎿ Running…` while it runs (the headerless shell tool's peek is the
  strip preview), the live `Running…`/`esc to interrupt` status above the box,
  **no** `Ran for Ns` summary (the cell is its own record), full output in the
  Ctrl+O view. Esc interrupts a long one (kills the child; the cell resolves
  `⎿ Interrupted by user`). The full `!command` is recorded for ↑ recall /
  Ctrl+R (recall re-absorbs the bang). A bare `!` posts a help notice; mid-turn
  a `!command` queues as a standalone `QueuedTurn::Shell` entry, run **locally**
  when its turn comes (codex parity — never merged into a text batch; see
  `docs/input/queue.md`).
- **`@` opens a file picker** (codex's `@` mention popup, Claude-Code-style — see
  `docs/input/file-search.md`): whenever the cursor sits in an `@token` (an `@` at
  start-of-line or after whitespace, so `email@host` never triggers), a fuzzy
  file list shows **below the box** (the palette's slot — the bands are mutually
  exclusive). The boundary's background worker walks the cwd **afresh per
  query** and ranks it off-thread — so a file the agent just created appears
  immediately — codex's async `StartFileSearch`/`FileSearchResult`
  round-trip (`App::file_search_query` changes drive a `dispatch_file_search`;
  results return via `App::set_file_matches`, a staleness guard dropping ones the
  token has outrun). Each row is **columned** — `→ name  parent/  File|Dir`:
  the selected row's `→` marker, the name column sized to the widest visible
  name, the parent directory (`./` for root-level entries), and the kind label
  pinned at the right edge, five at a time over the palette's dim `(n/total)`
  counter — every match the walk found, which the worker sends back whole
  rather than the best eight it once kept, `+` closing the count's total when
  the walk stopped at its `FILE_INDEX_CAP` — with the highlight kept centered
  as the list scrolls (`centered_window`, the palette's window); a bare `@`
  lists the workspace like a directory listing, the cwd's own entries first,
  directories before files, then each level down. ↑/↓ move the
  highlight, **Tab/Enter insert the path**
  (replacing the `@token`, a trailing space added, whitespace paths quoted), Esc
  dismisses (sticky within the token, like the palette). The query-matched
  characters are bolded in each row (remapped across the name/parent split);
  `Searching…`/`No matching files`
  placeholders cover the in-flight/empty states. Suppressed in `!` shell mode.
  The path is inserted as **plain text** — it just becomes part of the message
  (codex leaves raw file paths literal too; no on-the-wire encoding).
- **`$` opens a skill picker** (codex's `$` skill mentions — see
  `docs/input/skill-mentions.md`): whenever the cursor sits in a usable `$mention`
  (the `$` opening its whitespace-delimited word, `[A-Za-z0-9_-]` continuing
  the name — so `US$5` and `$dataviz,`'s comma never confuse it — with
  shell-flavored queries like `$1`/`$PATH` and `!` shell mode staying closed),
  the discovered skills show fuzzy-filtered on their names in the same band
  slot: `→ name  description` rows, the description `…`-cut, matched
  characters bolded, at most 5 rows over the palette's dim `(n/total)`
  counter, the highlight kept centered as the list scrolls (`centered_window`,
  the palette's window). Matches derive **synchronously** from the
  registry's enabled snapshot (`App::set_skills`, injected beside every
  listing render) — skills are already discovered, so unlike `@` there is no
  async walk. ↑/↓ move, **Tab/Enter insert `$name `** (the sigil kept, an
  existing following space reused), Esc dismisses sticky-per-mention. A
  submitted message carrying a mention makes the model load that skill via
  the ordinary `skill` tool if its instructions are not already in context —
  its description names the mention syntax and the load-once rule — so
  the green `● Skill(name)` cell, the context replay and the
  rollout round-trip all come for free (deliberately not codex's eager
  `<skill>` injection, which exists because codex has no skill tool).
- **The inline `/skills` browser** (`docs/extensions/skills.md`) puts the
  highlighted skill's `$name` and description beside the list when both
  columns fit. In a narrow terminal the preview sits below the list. On
  short terminals it yields space to the search field and selected skill.
  The search field names what can be searched. The footer follows the
  current results and the action Esc takes. Per-skill toggles save immediately.
- **`.agents/` is read where Codex reads it** (`docs/config/agents-dir.md`): skills
  from `~/.agents/skills` and from `.agents/skills` in every directory from
  the cwd up to the project root, between `.alter-zero/skills` and
  `.claude/skills`, all three (and `.alter-zero/agents`) walking those same
  directories; and plugin marketplaces found without being added, in
  `~/.agents/plugins/marketplace.json` and the project's, listed on tabs of
  their own and never installed until a plugin is, which adds the
  marketplace. Not ported: Codex's six-level skill walk, `agents/openai.yaml`,
  and the read-only `.agents` its sandbox keeps.
- **Built-in skills are editable defaults** (`docs/extensions/skills.md`): `skill-creator`,
  `jina-reader`, `web-search`, `yt-dlp`, `flaredantic`, `alter-zero` and `imagegen` ship embedded and seed absent files
  in the personal root before discovery. An edited file is never overwritten,
  an unedited one an older release wrote is replaced with this release's — the
  shipped history (`prompts/shipped.sha256`) is how a copy nobody edited is
  told from an edit, `docs/extensions/builtin-updates.md` — project skills keep
  precedence, and `ALTER_ZERO_SKILLS_DIR` is never seeded.
  Jina Reader adds curl-based public web/PDF retrieval instructions;
  `web-search` seeds four standard-library Python scripts beside its
  `SKILL.md`, searching keyless through Exa's, Parallel's and Tavily's hosted
  MCP servers and through Jina Reader on DuckDuckGo, Yahoo, Wikipedia,
  GitHub, arXiv and Hacker News; `yt-dlp` guides the external media CLI (not
  bundled); `flaredantic` guides public tunnels through the external `flare`
  CLI, with Cloudflare HTTP by default, deliberate Serveo TCP or Microsoft
  anonymous hosting with port-inventory checks, tracked sessions, verification
  and cleanup; `alter-zero` is the app's knowledge of itself (its maintainer,
  repository and docs, its commands and options, and how to report a bug,
  drafted for the user's approval and never filed unasked), each fact held
  to its source in the code by `llm::skill`'s tests. None of those six adds a
  native tool/dependency or runs on load; shell permissions and
  public-exposure/privacy checks still apply. `imagegen`,
  OpenAI Codex's image skill, drives the native `imagegen` tool and is
  withheld from discovery while the tool is not offered (below).
- **Image generation rides the ChatGPT sign-in, whatever the provider**
  (`docs/tools/imagegen.md`): with ChatGPT Codex signed in, every session is
  offered the `imagegen` tool, Codex's built-in `image_gen.imagegen` as a
  plain function. A Claude or Ollama turn makes images on the ChatGPT plan's
  quota. The tool POSTs an Images 2.6 body (`gpt-image-2.6-sunburst`) to
  the ChatGPT backend's `/images/generations` or `/images/edits` with the
  shared bearer. It streams the answer's base64 straight into
  `~/.alter-zero/generated_images/<session>/N.png`, kilobytes whatever the
  image weighs. The cell names the file and draws it, and the picture rides
  the model's context and is replayed like an image `read`. No size or
  quality parameter: the backend chooses. An edit names its
  images by path or, for a picture with no file, by
  `num_last_images_to_include`, the newest images the request the model
  answered carried, as the conversation's own copies; never both.
- **A release reaches the built-ins it changed** (`docs/extensions/builtin-updates.md`):
  every launch syncs the built-in skills and agent types before the walks
  read them. The sync indexes the files as it reads them, without a bulk
  sort at startup (`docs/performance/text-layout.md`). A copy whose bytes
  `prompts/shipped.sha256` lists — every
  version of every built-in file the binary has carried, appended to by the
  change that makes a new one, a test naming the command — is one nobody
  edited, and is replaced with this release's; any other copy is the user's
  and is never written over. When a release changes a file the user edited,
  its new version goes beside it as `<file>.new`, once, under an `Edited
  built-ins` card — `.alter-zero-builtins.json` in the seeded directory
  recording each file's base so the offer is not repeated, and what was
  offered so only that `.new` is ever replaced or removed, never one the user
  is merging in — made only by a launch that can show the card (not `-p`),
  and committed only once the screen can take it (after a bare `--resume`'s
  pick, not under the picker). A file a release stops shipping is removed
  only from a built-in nobody edited, and never through a link.
- **Skill bodies load once per agent context** (`docs/extensions/skills.md`): the tool
  enforces its short load-once guidance at runtime. `LoadedSkills` is seeded
  from that agent's incoming skill call/result pairs, identifies successful
  body loads by their directory headers, and updates after each successful
  read and parse. Repeated calls return a successful reminder without another
  body or disk read. This covers batches, later turns and resumes, while
  subagents remain independent and removing the body through compaction,
  `/clear` or backtracking permits reloading. Context is the source of truth;
  a session-lifetime cache would outlive the instructions it was protecting.
- **A large paste collapses to a placeholder** (codex's large-paste handling —
  see `docs/input/paste.md`): a bracketed paste (`Event::Paste`) longer than
  `LARGE_PASTE_CHAR_THRESHOLD` (1000 chars) drops a compact
  `[Pasted Content N chars]` placeholder into the composer instead of the text
  (same-count collisions get a ` #2`, ` #3`, … suffix — `next_paste_placeholder`);
  the real text is remembered in `App::pasted` and spliced back in on send
  (`paste::expand_pastes`), and Backspace/Delete removes a placeholder
  **atomically** (`placeholder_to_delete`), dropping its stored text. A small
  paste inserts verbatim, indistinguishable from typing.
- **Ctrl+V pastes a clipboard image** (codex's clipboard image attach — see
  `docs/input/image-paste.md`): Ctrl+V / Ctrl+Alt+V returns the pure
  `Action::PasteImage`; the boundary reads the system clipboard
  (`clipboard::read_clipboard_image` — on Linux the owner's own encoded bytes
  streamed first, then arboard's file list, then raw RGBA), saves it into the
  session's paste folder as `{config_home}/image-cache/{session}/N.{ext}`, and
  `App::attach_image` drops an `[Image #N]` placeholder into the composer. On
  send the paths travel a
  separate typed channel to the backend (`ReplySource::spawn`'s
  `images: Vec<PathBuf>` parameter) — a real vision backend attaches the files,
  the dummy acknowledges the count — and the derived context names each
  picture's path beside its placeholder (`[Image #N: {path}]`,
  `paste::annotate_image_placeholders` in `context_messages`, so Ctrl+D shows
  what the wire carries). A failed read commits a red
  `Failed to paste image: {msg}` notice; a
  discarded attachment's file is deleted at the boundary
  (`App::take_discarded_images`).
- **Images are drawn, not just described** (`docs/rendering/images.md`): a pasted
  screenshot and the `read` tool's image reads show the picture itself in the
  conversation — flush at the left margin under the cell that produced it, one
  blank row apart — in the terminal's real scrollback, in the live region, and
  in the Ctrl+O transcript. Real pixels where the terminal speaks a graphics
  protocol (kitty / iTerm2 / sixel, via `ratatui-image`), unicode half-blocks
  everywhere else. The protocol comes from the environment, and where that
  names none — a herdr pane says `xterm-256color` while its emulator speaks
  kitty's — from the terminal itself, asked inside the startup cursor query's
  one read (`docs/rendering/images.md` *Asking the terminal*). Pure `ui` reserves the
  rows (a block is `rows` `Line`s of `cols` marked spaces, so a picture rides
  every path a `Vec<Line>` already rides) and the boundary's
  `ImageStore::stamp` draws into them in the four paint paths. Three
  `/settings` rows drive it: **Show images**, **Image
  width** (a cap in columns), and **Auto-resize images** — the last one about
  the *request* rather than the screen, downscaling a large picture before it
  is uploaded.
- **`/resume` picks up a saved session** (codex's `/resume` — see
  `docs/sessions/resume.md`). Every conversation records to a rollout JSONL file
  (`{config_home}/sessions/YYYY/MM/DD/rollout-…-{id}.jsonl` —
  `~/.alter-zero/sessions` by default, moving with `ALTER_ZERO_CONFIG_DIR` —
  overridable via `ALTER_ZERO_SESSIONS_DIR`): a `session_meta` line, then one line per
  finished `HistoryItem` — completed items only, never streaming deltas
  (codex's persistence policy). The file is created lazily on the first
  recorded item (empty sessions never touch disk), a backtrack rewind
  rewrites it, and `/clear` starts a fresh one (codex's `/new`). The file is
  also what a cost or reliability analysis reads (`docs/sessions/rollout-records.md`):
  each `tool` line records the call's `exit_code`, `duration_ms` and, on a
  failure, its `error_kind`, and each model request leaves a `usage` line
  with the provider's own counts where the request finished. `/resume`
  (rejected mid-task with a red notice, like codex) opens a **full-screen
  picker** on the alternate screen — the `Resume a previous session` page
  title over a **Filter/Status/Sort toolbar** row (each value a chip, the
  focused control's chosen one the accent chip; Tab moves the focus, ←/→
  toggle; `Cwd`/`Active`/`Updated` default — `Archived` lists the sessions
  Ctrl+A put away in the sessions root's `archived/` folder, where Ctrl+A
  puts one back and Enter puts it back and resumes it, neither while another
  alter-zero has it open) and a type-to-search line (matching the thread
  title, the preview, the branch, the start of the session id, or the part
  of the cwd the listed rows don't all share), then a row a session — the
  active sort key's age, the directory where it tells sessions apart, then
  its name: the conversation's thread title, read from the last 32 KiB of
  its file where the recorder keeps the newest one, or the first user
  message for one never named or while the **Thread title** row is off
  (`docs/screen/thread-title.md`); Ctrl+O makes it two lines, the name over the
  age, the directory and the branch the session began on (the selected
  row tinted across an inset list), newest first by the active sort key —
  a ` {n} / {total} · {pct}% ` bottom rule and two rows of key hints; Ctrl+T
  trades the list for the highlighted session's whole conversation, paged
  like the Ctrl+O transcript (Esc goes back) — and Enter, on either, loads the
  chosen file's history into `App`, repaints it inline (the resize path), and
  **appends the turns that follow to the same file**; Esc clears the query
  first and cancels second, Ctrl+C cancels too (codex's from-a-session
  picker). The pure format/parse/preview logic is `session.rs`; the recorder
  and dir scan live at the boundary (`tui::recorder::SessionRecorder`). The
  **CLI twins** (`docs/cli/cli.md`, Claude-Code-style) resolve before the
  terminal boots: `--continue` reopens the newest session recorded in this
  cwd, `--resume {id}` one by id (the filename segment
  `session::rollout_file_id` extracts; unique prefixes and plain paths work
  too), and bare `--resume` boots into this picker — the loaded transcript
  committed under the banner via `insert_before`, never a startup purge. A
  quoted `[PROMPT]` positional (`alter-zero "fix the failing test"`,
  `alter-zero --resume {id} "…"`) is submitted as the first turn of
  whichever session those open, and `--help` is a titled page — `Alter
  Zero` in the app's bold-cyan heading colour over a description, `Usage:`,
  `Commands:`, `Arguments:` and `Options:` — plain through a pipe or under
  `NO_COLOR`, its grammar errors clap-shaped (`docs/cli/cli.md`). The pages,
  the errors and the hints spell commands with the name the process was
  started as (`docs/cli/cli.md` *The program's name*): `az`, the link the
  install scripts add beside `alter-zero`
  (`docs/distribution/command-name.md`), or `alter-zero`.
  `--system-prompt`/`--system-prompt-file` replace the persona for one run
  and `--append-system-prompt`/`--append-system-prompt-file` add text after
  it, ahead of the environment block, in the TUI and with `-p` alike
  (`docs/context/system-prompt.md`).
- **`/fork` continues in a copy** (codex's `/fork` — see
  `docs/sessions/fork.md`). Idle and with something said, it hands the loop
  `Action::ForkConversation` and changes nothing in the App: the conversation
  on screen *is* the copy, so neither the screen nor the request prefix the
  prompt cache holds moves. The recorder (`SessionRecorder::fork`) syncs the
  original, gives its file pictures of its own (a hard link each, so a rewind
  in either conversation deletes only its own), lets it go, and writes the
  fork's whole file at once under a new id, carrying the checkpoint chain
  over and leaving the usage lines with the original. `SessionEnd(resume)`
  names the original and `SessionStart(resume)` the fork. It lists after
  `/effort`, behind the speed tiers, so `/f` + Enter still toggles `/fast`.
- **`/worktree` moves the session into another checkout**
  (`docs/sessions/worktree.md`). Idle, with no background shell or subagent
  running, it opens a page in the composer's place that reads the repository
  on a worker, then offers to continue this conversation or start a new one in
  a new worktree (detached at HEAD, under `<config home>/worktrees/<bucket>/`),
  or to browse the checkouts git lists, each with its branch, changes and
  newest conversation, to switch to, copy or remove one. A switch ends the
  session the way a quit does (`Session::wind_down`), and `event_loop::run`
  builds the next one in the new directory with `Session::bootstrap`, on the
  same terminal with the same `EventStream` and herdr pane: everything the
  working directory decides is decided again, the way a launch decides it,
  except the key per-directory state is saved under, which stays the
  directory the run started in (`Session::started_in`). A continued
  conversation is a fork whose meta names the new directory, with a
  `[system]` note that tells the model where it is now and which directory
  the conversation so far refers to; the screen is a purge rebuild. Every git
  run starts detached from the terminal (`docs/tools/tty-detach.md`), with a
  time limit and a process group of its own, stopped with SIGTERM then
  SIGKILL on Esc, and a checkout made for a page that has moved on is removed
  again.
- **`/archive` puts the conversation away** (`docs/sessions/archive.md`).
  With something said, it opens a confirmation page — No highlighted, the
  warning saying a running turn will stop — and works mid-turn, as `/clear`
  does. Yes hands the loop `Action::ArchiveConversation` and changes nothing
  else in the App: the recorder (`SessionRecorder::archive`) moves the file
  into the sessions root's `archived/` folder under the lock it already
  holds, names it there and writes it no more; only then is the App wiped
  (`App::conversation_archived`) and `/clear`'s boundary routine run — the
  turn killed, `SessionEnd(clear)` naming the archived file, a new
  conversation, a purge rebuild — under a `Conversation archived — restore
  it from /resume` toast. A move that is refused or fails keeps the
  conversation on screen under an error toast. It lists right before
  `/resume`.
- **One conversation, one writer** (`docs/sessions/session-lock.md`,
  codex's writer lock). The process that records a conversation holds an OS
  lock on a hidden file beside its rollout (`tui::session_lock`). It takes
  the lock before the file is read or created, and lets it go at `/clear`,
  at another resume, or once a quit's last record is written. Joining a live
  chat through `/agents` uses that same writer. An **explicit resume**
  (`--continue`, `--resume {id}`, `/resume`) of a held conversation shows it
  **read-only**: nothing is written, restored, sent or started. The notice
  takes the composer's seat (`🔒 This conversation is open in another app`,
  `r to retry`, `Close it there and press R to continue here.`) and owns
  every key:
  - `r` takes the conversation once it is free, re-read from disk;
  - `f` forks it into a file of its own;
  - `n` leaves it to its holder for a new conversation, as `/clear` does;
  - ← opens `/agents` if another chat is live in this process;
  - Esc opens the `/resume` picker;
  - `q` quits.

  A headless `-p` run refuses a held conversation with exit 1, naming it by
  its id.
- **Quit:** Ctrl+C, the `/quit` command, or Esc in the conversation while
  **idle, with an empty composer and no previous user message to edit** —
  mid-turn Esc interrupts, once a user message exists idle Esc arms the
  **Esc-Esc backtrack** (edit a previous message; `docs/input/backtrack.md`)
  instead of quitting, and with a typed draft Esc is a no-op like codex's
  composer (it never throws typed work away — Ctrl+C is the composer-clear).
  **Ctrl+C first clears a non-empty
  input** (codex's composer-clear step: a first press with a typed draft only
  empties the box — recording the draft so ↑ can bring it back — and closes
  the palette, since the emptied input is no longer a `/token`). With an
  empty composer it quits even mid-stream. Ctrl+C quits from Ctrl+O and
  Ctrl+D, but closes `/resume`, `/diff` and `/agents`. In the tool-output
  view Esc (or `q`) returns to the chat instead of quitting — unless
  idle with a backtrack target, when Esc begins the preview in place. A
  joining terminal cannot quit the writer. A quit that recorded
  a conversation prints the copy-paste way back after the terminal restores —
  `Resume this session with: {bin} --resume {id}` — an empty session prints
  nothing (`docs/cli/cli.md`).
- **Subagents** (`docs/agents/agent-tool.md`): the model's `agent` tool launches
  autonomous side-agents — a live tree cell while a foreground group runs,
  each row naming the agent's newest call or, while it talks, its words
  (`Agent: …`, `docs/agents/agent-progress.md`), a
  persistent `● main` + `◯ …` roster under the footer (↓ selects — resuming on
  the last picked row — Enter opens an agent's own inline session view the
  user can chat in, `x` stops it and a second `x` clears the red row it
  leaves behind),
  background completions noticing + auto-following-up like background shells,
  and per-agent `● Agent(…)` expansions in the Ctrl+O transcript.
- **The agent command center** (`docs/agents/agent-center.md`). Plain ← on an
  empty normal composer or `/agents` (`/ag`; `/a` still selects `/archive`)
  opens an alternate-screen picker even mid-turn. Main and visible subagents
  appear at once. A `tui::resume` worker scans the latest 200 unarchived
  `/resume` records across directories, excluding the current file. Only
  the open picker accepts the result. A separate chat-open counter lets a
  retry supersede an earlier attempt without cancelling status discovery.
  Selection follows Main, agent id, live chat id or rollout path, never row
  number. Enter opens a task and `n` starts a new chat even during a turn.
  `x` stops only a running local subagent; `a` then `y` archives a saved chat
  only after taking its lock.
  A local switch transfers the viewport and sole reader, not the conversation's
  work: the loop keeps servicing every chat's channels, gates, queue and
  recorder. Only the focused chat paints this terminal; returning purge-rebuilds
  its history and in-flight reply. The other chats appear as one row each,
  including those waiting for an answer or finished since the last visit.
  The mark next to each title shows its state even on a narrow terminal.
  Requests for input and errors share the **Needs you** filter, not a row
  label. A chat waiting on a decision shows **Needs input** even if another
  task in it failed. A user interrupt is not a failure.
  Local chats share one checkout. The center never restores files. While
  another chat in this process is busy, `/resume` and backtrack skip checkout
  restores and `/worktree` cannot move the process. Independent processes
  sharing a directory aren't checked. A pending clipboard read, plugin job
  or queued result keeps its chat resident. Closing `/plugins` can cancel a
  fetch, not undo a change. Even if a locked `/resume` replaces the owner,
  drain its outstanding plugin results without handing another page its round.
  A new gate takes the run's explicit override or the latest saved project
  mode, not another chat's live mode. Returning to a chat keeps its gate.
  Commit plugin files and registry changes under one store lock across
  chats and CLI processes. Pin the checkout while staging relative files.
  Let Esc stop a staged job waiting for the lock, not interrupt placement
  or rollback. Keep changes reversible until the registry is saved; unlock
  before deleting retired copies and report any paths left behind.
  Keep the previous managed copy at its root until the registry switches.
  Never place a managed update at an old executable path: each copy has
  its own installation root and review source, but keeps the plugin data.
  Record an absolute root for older readers only if the key and UTF-8 path
  are exact. Recover a missing ID only from this store's path for that key.
  Check queued operations against the installations and marketplace members
  the user saw. Under the writer lock check the project's switch too:
  a duplicate toggle can't claim the first chat's review. Read committed
  packages under the same lock. If busy, keep
  only resident copies that match the published installation and are still
  enabled here. On a registry error, retire confirmed removals and suspend
  a disabled copy until the project decision can be verified. Retry failed
  reads with capped backoff, not just on filesystem events. A new local
  chat needs a shared lock, a readable registry and readable packages.
  On a package I/O error, keep the center open for retry. In resident
  chats apply other changes and keep only each chat's own matching,
  enabled copy. Retry the read with its private review still pending;
  invalid definitions don't trigger retries. Assemble the full
  set of plugins before the startup review and the single SessionStart
  dispatch. Joins and switches to live chats skip this startup entirely.
  Share a pending reload across chats and retry on a lock repair or an
  explicit `/plugins` visit. Keep each private review with the chat that
  made the change, not the reader. Match the exact install, irrespective
  of completion order. Only offering an entry counts as a review. Queue
  new keys without changing the choices on the visible page.
  Never replay a completed job. A delayed
  marketplace tab opens only if the user hasn't moved on.
  Apply plugin changes and saved hook and MCP decisions to other resident
  chats before processing new work, not just on focus. Bind approvals,
  queued calls and sign-ins to the reviewed entry. Recheck the destination
  after a tool approval and retire transport retries with the connection.
  A superseded connect must not renew a grant or retry after a 401.
  Only new or replaced entries need a fresh review. A pending server can
  be reviewed from `/mcp`. Persist trust before clearing an older disable;
  either failure leaves Enable available. Don't broadcast page answers.
  Order hook revocation with spawn, never the child's wait. All SessionEnd
  hooks and their pipe drains share one deadline.
  Initialize each peer's checkpoint store before use; take a new
  baseline only for a fresh peer. Quitting ends the chats hosted here.
- **A live chat across terminals** (`docs/agents/agent-center.md`). On Linux
  and macOS, Enter on a chat held elsewhere joins the interactive writer
  over a private same-user Unix socket. The list subscribes only to status;
  opening the row makes a separate connection. The ordinary chat opens in
  place. The writer keeps the one `Session`, checkout, model, queue, gates,
  lock and recording, even when another chat has focus there. Both keyboards
  edit the same composer, **including unsent drafts and answers**. Either
  can submit, steer, approve, interrupt a turn with Esc, cycle thinking
  with Ctrl+T or run chat commands through the same palette and inline
  pages. Both can change the project's permission mode and remember rules;
  leaving a chat does not revert those changes. `/clear` starts a fresh
  recording without dropping the connected keyboards. Credential forms,
  switching sessions or checkouts and `/diff` stay on the original terminal.
  Share `/hooks` and `/plugins`, but check which keyboard is acting before
  changing hook trust or writing account-wide plugin or marketplace state.
  Only the original can do those; a refusal doesn't change the shared page.
  Either keyboard can still turn an installed plugin on or off here.
  After a paste refusal, require an edit in the active field before that
  keyboard submits. A picker query and a same-length recall count, not a
  cursor move or an ignored paste. Cancelling Ctrl+R restores the draft's
  guard; accepting a history match replaces the draft. Keep prompt answers
  and pager keys independent. Send only the edit's position in the batch.
  Recheck for a running turn when confirming `/resume`: a shared keyboard
  can start one with the picker already open.
  Each terminal owns its size, command center, Ctrl+O transcript and Ctrl+D
  context scroll. Tab shows the writer's live classifier page. Pictures use
  the chat's display settings and each terminal's own graphics support.
  Uploads take the owning chat's resize setting, including inside an
  `imagegen` worker. A joined screen acknowledges a permission ID only
  after drawing it. The writer notifies once for a still-open prompt, even
  when parked. ← on an empty composer or `/agents` returns to the local
  selection, search, grouping and filter.
  In a draft ← moves the cursor. Ctrl+G always detaches a joined keyboard
  locally, even if the writer isn't answering.
  If the writer exits or the connection drops, return to that list without
  taking over the chat or replaying keys into the conversation underneath.
- **Saved updates only** (`docs/sessions/session-lock.md`). Only if no
  compatible writer can be joined before the first frame does `/agents`
  open a separate read-only follower. It shows completed records, not live
  output or prompts. ↑/↓, Page Up/Down and Home scroll; End follows again.
  ←, Esc or `q` returns to the same list. `r` retries opening under the lock,
  `f` forks from a fresh read and `n` starts a new chat. A held lock leaves
  the follower in place, without the explicit resume's notice or retry toast.
- **The agent tools** (`docs/agents/agent-tools.md`): every agent has an id the
  model is handed, and `agent`'s companions work it the way the bash family
  works a session — `agentsend` messages a running agent or resumes a
  finished one's conversation, `agentoutput` reports its tool calls as one
  line each and what it said on its way whole, each where it said it (and
  with `wait` blocks on it, no notice repeating an answer it reported),
  `agentkill` stops it resumably, `agentlist` lists them; settled
  agents stay resumable past their roster rows (the newest 16), and one the
  user's own message starts again is announced to the lead as it starts, so
  the lead never goes on believing it failed or finished — the note dropped
  unread if the lead hears how that run ended first.
- **Subagent definitions** (`docs/agents/subagents.md`): which `subagent_type`s exist
  is authored, not compiled in — `agents/*.md` files of YAML frontmatter
  (`name`, `description`, `model`, `tools`) over a body that replaces the
  persona half of that type's system prompt. The `.alter-zero/agents` of every
  directory from the cwd up to the project root, then `~/.alter-zero/agents`,
  are walked at **every turn start**, so a file the
  agent just wrote for itself is launchable on the next turn; the two built-ins
  are seeded into the user's directory as editable files, kept current until
  edited (`docs/extensions/builtin-updates.md`), and stay compiled in
  as the fallback; the `tools:` allowlist is enforced where a call **runs**,
  not only where the specs are offered; and the model picks a type from the
  `<system-reminder>` that carries the skill listing beside it, under one
  shared budget.
- **The `fork` agent type** (`docs/agents/fork-agent.md`, codex's forked
  spawn): a type whose file says `context: fork` (the seeded `fork.md` does)
  starts its agent from the lead's whole conversation instead of a fresh one,
  its body a standing directive and its model the session's. `run_agent` hands
  its launcher the message list as the round's calls find it, and
  `fork_messages` copies it (shared handles, no text copied), answers every
  call the round left open with one placeholder, and closes with the fork
  note (`prompts/fork.md`) and the directive. The fork runs on the lead's
  model, prompt and exact tool set, so its requests share the lead's cached
  prefix; the executor refuses what stays the lead's (launching or working
  agents, `askuserquestion` and the task tools) and what its type's `tools:`
  leaves out.
- **Mid-turn questions** (`docs/tools/ask.md`): Claude Code's `AskUserQuestion` —
  the model asks one to four multiple-choice questions in an inline modal
  (the permission prompt's sibling) and its turn blocks on the answers. A
  decline or a `Chat about this` tells it to stop and wait; a question nobody
  touches **times out** after ten idle minutes (every key or paste starts the
  wait over, the modal's closing rule counts it down, the pure
  `ask::AskTimer` keeping the rules; `/settings` → **Ask timeout**, where
  `never` waits forever) and the agent keeps working without the user — any
  answers given before they left included — told to use its best judgment
  and state what it assumed. A permission prompt never
  times out: nobody being there to refuse a write is no reason to approve it.
- **Task tools** (`docs/tools/task-tools.md`): Claude Code's structured task list —
  the model plans multi-step work with
  `taskcreate`/`taskget`/`tasklist`/`taskupdate` and the user watches a
  **live checklist** under the status line (`⎿ ◻ subject` rows, `◼` in
  progress, `✔` done, dim `› blocked by #1` suffixes) instead of tool cells:
  the calls render nothing inline (Claude Code hides them too), the spinner
  wears the active task's `activeForm`, and at rest a plan with work left
  keeps a standalone `1 tasks (0 done, 1 open)` block above the composer —
  while a plan whose tasks are all done **retires** at the turn boundary, so
  the next one starts fresh. Ctrl+O keeps the full per-call record, and the
  list survives `/resume`, the Esc-Esc backtrack, and `/clear` via
  per-record snapshots.
- **Spinner tips** (`docs/screen/tips.md`): Claude Code's dim `⎿  Tip: …` row under
  the status line — not at once but once the turn has run three seconds, so a
  quick answer never flashes one; the next tip in a fixed catalog each turn
  and a fresh one every three minutes of a long turn; live only, never
  committed; giving way to the task checklist, which takes the same slot. The
  walk's cursor moves only when a tip is actually seen and persists per user
  in `tips.json` beside the `/settings` **Show tips** switch, so every tip
  comes round before any repeats, across sessions.
- **The banner mascot moves while the conversation is empty**
  (`docs/screen/mascot-animation.md`): a banner that opens a session — the
  launch, a worktree switch, a `/mascot` choice — opens on its **entrance**,
  each mascot arriving its own way in a second or two (the crest rolls in
  as an egg and bursts out of it, the twin comes up ears first, the gem
  falls like a star); then a light sweeps it, it shows its own move (the crest flares its frill, the sprout unfurls a leaf, the
  gem twinkles) and blinks, then works through a **repertoire** of forty
  moves or so — looks (a wink, a stare, crossed eyes, a daydream), its
  whole body moved half a cell (a bounce, a wiggle, a dance, a peek, a
  shake), phrases that close on a blink or a wink (a wave, a cheer, a
  sneeze), tricks (it ducks below the floor of its block and peeks back
  over, or pops up with a boo; it turns a somersault or a cartwheel, upside
  down for an instant), moves of its own (a pump of its limbs, one side and
  then the other, among them), and light (a sweep, a glint from either
  side, a glitter of twinkling cells, and the gem's glow) — and four to six
  **big moves** on the scale of its entrance (the crest marches off and
  back, the twin flies off on its ears, the gem shoots off as a star), each
  once a round. It is all **dealt like a deck** rather than rolled, so a
  round of about three minutes shows everything it knows, never the same
  move twice running; at rest more than three quarters of the time, never
  still for more than about eight seconds.
  And it keeps the user **company**. While the first message is typed it
  **watches**: its eyes turn to the text — right, where the line runs and
  the rest of the screen is, read from where the mascot stands — and a few
  seconds after the last keystroke it goes back to its own moves. Left
  alone for three quarters of a minute it **naps** — its eyes grow heavy
  and close to thin lid lines (a cell drawn in reverse, the line cut out of
  the body), its head goes down once, and it sleeps there, all of it on
  screen and **still**: its snore — a `z` that grows to a `Z` in the corner
  of its block — is all of it that moves
  — for the better part of a minute, twice, and the third time, five
  minutes into being left, until someone is back. **Any key wakes it with
  a start**: a `!` where the snore was, wide awake inside half a second,
  and then its eyes on what is being typed — and a start never takes it
  *down*: caught still nodding off on its feet, it starts where it stands
  (playing the sleeper's start there flashed the crouch for an eighth of a
  second, a flicker of the whole block). A key that types nothing puts the
  nap off and leaves the move under way alone. The committed
  banner's rows are repainted **in place**, only the cells that changed (a
  blink is two), one frame per change of pose, so an idle session still
  sleeps between them. The first cell committed under
  the banner stills it for good — put back to its rest art in the same
  frame — as do a scroll that would carry it off the screen and the quit;
  `/clear` brings the empty conversation back and the mascot greets it
  again, without an entrance; a mascot just chosen in `/mascot` makes its
  entrance and greets. The `/mascot` picker's preview moves too, on a
  clock of its own: each mascot makes its entrance and greets as the
  highlight lands on it. Off with the `/settings`
  **Animate mascot** row or `ALTER_ZERO_MASCOT_ANIMATION=0`.
- **Waiting for a lost connection** (`docs/llm/offline.md`): a request no
  connection can be made for — the name won't resolve, the connect is refused
  or times out, the proxy is gone — is re-sent every few seconds for as long
  as it takes, never counted against the bounded `Error retry`, while the
  status line wears an amber `Waiting for internet…` with `offline for Ns`
  over a ripple row naming the host and counting the attempts; content ends
  it, Esc interrupts it (and hands an unsent message back to the composer),
  a refused local Ollama still says to start the server.
- **A reply that isn't one** (`docs/llm/unfinished-replies.md`): a round that
  ends with no reply and no tool call, or that the provider cut off at its
  output cap (every wire's stop reason read into one `StopReason`), no
  longer ends the turn as though it were the answer — the loop keeps what
  was said and asks the model to continue in a new user message, recorded
  as a cell-less note Ctrl+O and the context carry, two times in a row at
  most before a red error says so; a reply stopped by the context window or
  a content filter ends on a notice naming the cause.
- **Lifecycle hooks** (`docs/extensions/hooks.md`): Claude Code's `hooks.json` contract —
  the user's own shell commands wedged into the agent's lifecycle, fed their
  event as `snake_case` JSON on stdin and answering with `camelCase` JSON on
  stdout (or exit `2` with a reason on stderr). **All fourteen modelled
  events fire**, none on the tokio loop (the references' own placement):
  the tool-path five gate/annotate/rewrite calls (`agent` launches
  included), `PostToolUseFailure` their twin for a call that failed,
  `Notification` (`permission_prompt`) once a prompt reaches the screen —
  the asking thread registers it on the permission gate and the loop runs
  it as it opens the prompt, so one settled while it queued never fires —
  on a lane that runs notifications one at a time in shown order, ahead of
  any later hook event, without ever holding the prompt up,
  `Stop`/`SubagentStop` fire inside `run_agent` where a block
  is a same-turn continuation (`stop_hook_active` the hook's own guard,
  Esc the stop button) and `StopFailure` where a turn ends on an error
  (typed by Claude Code's error kinds), `SessionStart` runs in the
  background as a conversation opens (`startup`/`resume`/`clear`) with
  the first turn waiting for its context, `UserPromptSubmit` can refuse
  the prompt (the submission rolls back out of history, rollout included,
  the text returned to the composer under a red reason-only notice) or
  inject context, `PreCompact`/`PostCompact` ride the summarization spawn
  via the `CompactHooks` wrapper (PreCompact context = extra compact
  instructions; no block, matching both references' real behaviour), and
  `SessionEnd` runs under a 2 s budget at `/clear`, `/resume` and quit,
  only for a conversation whose start fired. Payloads carry the
  conversation's own id as `session_id` — the handle `--resume` takes —
  and `scratchpad_dir`, and a hook's exit ends the wait for its output
  (a background process it left holding the pipes holds nothing). The
  pure half is `hooks/`; the
  runner is `llm/hooks.rs`, behind the one-trait-object `HookSink` seam.
  Verdicts reuse the permission gate's rendering and recording wholesale —
  a refusal's red cell naming the event, the hook and its `hooks.json`
  (`~`-relative), every dim row a hook leaves naming its event;
  the two conversation-level additions are `StreamEvent::HookNote` → the
  `HistoryItem::HookNote` (context-replayed verbatim, `/resume`-safe) and
  the terminal `StreamEvent::PromptBlocked`. What the hooks at a turn's
  edges say — a Stop hook's block, a stop, a hook that broke, a message, a
  SessionStart/UserPromptSubmit hook's context — is the note's report, the
  `● Ran 1 Stop hook` cell committed inline and expanded in Ctrl+O into each
  hook that ran, how long it ran and its `hooks.json`; it changes nothing
  the model reads, and a silent run leaves no cell (`docs/extensions/hooks.md` *The
  hook-run cell*).
- **herdr panes** (`docs/cli/herdr.md`): run inside the herdr multiplexer, the
  app reports its own state to herdr's local socket — `working` while a turn
  or a subagent runs (a settled one with something queued for it included),
  `blocked` while a permission prompt or a question waits on the user (with
  the prompt in one line) and after a turn that failed, until the user moves
  past it, `idle` otherwise — so herdr's sidebar and notifications track it
  with no setup, and herdr can resume the session (`alter-zero --resume {id}`,
  or a fresh `alter-zero` before the first message and after a `/clear`)
  after a restart. The state is derived from the app at every loop bottom,
  after the turn end has dispatched what comes next, so chained turns never
  flash a false "finished"; the library's one worker writes the newest
  report only, re-sends it on a backoff and a 30 s keepalive, and hands the
  pane back last on quit — or on drop — within a bounded wait. Nothing the
  session starts gets `HERDR_PANE_ID` (terminal sessions, `!` commands,
  hooks, MCP servers), so a nested agent cannot take the pane over, while
  `HERDR_ENV` stays for herdr's own CLI and skill. `ALTER_ZERO_HERDR=0` turns
  it off.

## Architecture

Built as a small **library** (`lib.rs`) + a thin **binary** (`main.rs` +
`src/tui/`) so the
logic is unit-testable without a real terminal.

| File        | Responsibility | Tested? |
|-------------|----------------|---------|
| `stream/`   | The backend seam, split one module per area (`docs/architecture/module-layout.md`): `event` — the `StreamEvent` protocol (`Chunk`/`ToolStart`/`ToolEnd`/`ThinkingStart`/`ThinkingChunk`/`ThinkingEnd`/`Error`/`StreamDone`) and its payload types; `source` — the `ReplySource` trait (sends on a **tokio** `UnboundedSender<StreamEvent>`; `model_name()` names the backend for the session footer); `cancel` — the `CancelToken`; `stall` — the wedged-backend double; and `dummy/` — the built-in `DummyAi` (a configurable `STARTUP_DELAY` pre-stream pause — `with_startup_delay`) with the pure `dummy_response`/`chunks`/`turn_events`, the **scenario registry** that picks which canned demo a prompt plays, and the demo replies themselves — each narrating the cells it draws and closing on the `/login` → `/model` hand-off, with every scripted call resolving through the real executor's renderers so the offline cells are the live ones (`docs/testing/dummy-backend.md`). | Pure parts, token & dummy: yes |
| `llm/`      | The **real OpenAI-compatible backend** (`docs/llm/llm.md`): `config` (the `providers.toml` parse, the user's own file laid over the built-ins — `docs/providers/user-providers.md` — + `ModelConfig`/`Selection` resolution), `thinking` (`ThinkingSplitter` — peels `<think>`/native `reasoning` deltas out of the stream), `reasoning` (`ThinkingMode`/`ReasoningSupport` — the thinking levels a model's record lists, which one its provider defaults to and what each is for, cycled by Ctrl+T and laid out on the `/effort` slider, `docs/llm/reasoning.md`, `docs/slash-commands/effort.md`), `service_tier` (`ServiceTier`/`SpeedState` — codex's fast mode: the speed tiers a ChatGPT model lists, each a palette command of its own (`/fast`, `/ultrafast`) that toggles it, `docs/llm/fast-mode.md`), `openai` (`OpenAiClient` — pure endpoint/payload/SSE-parse + the blocking SSE `stream_chat`), `models` (`parse_models` + the `/v1/models` `fetch_models`, the `ModelEntry` picker row), `model_cache` (the `/model` picker's kept listings — their file format, what a kept list is worth when the picker opens, what it was fetched through, and the ledger of fetches still out, `docs/llm/model-cache.md`), `keystore` (`EnvFile` — the pure `.env` parser plus the shared atomic credential updater), `classifier` (the auto mode classifier — the silent bash-safety check auto mode runs in the user's stead, `docs/tools/permissions.md`), `auth` (`request_auth` — the one seam every outbound call resolves through: what a request authenticates with, where it goes, and which header the credential rides), the **sign-in** modules `copilot`/`chatgpt`/`claude`/`cline`/`antigravity`/`xai` (device flows and browser PKCE flows, each storing a long-lived token the request exchanges for a short-lived one — `docs/providers/copilot.md`, `docs/providers/chatgpt.md`, `docs/providers/claude.md`, `docs/providers/cline.md`, `docs/providers/antigravity.md`, `docs/providers/xai.md`, Antigravity's also finding the account's Cloud Code project every request names, and xAI's also deciding what a request to xAI's own API does differently, on the Responses wire and in its tool schemas on Chat Completions too), the four extra **wire formats** `responses`, `anthropic`, `ollama` and `cloud_code` (pure translators between OpenAI's Responses / Anthropic's Messages / Ollama's native chat API / Google's Cloud Code Assist API and the Chat Completions currency the rest of the crate uses, so nothing above `OpenAiClient` learns they exist — `docs/providers/ollama.md` also being the one whose request *sets* the context window, `options.num_ctx`, and `docs/providers/antigravity.md` the one that keeps a memo of the thought signatures a later request must hand back), `agent_tools` (`agent`'s four companions — `agentsend`/`agentoutput`/`agentkill`/`agentlist` — over the shared `AgentRegistry`, a settled agent's continuation spawned through an injected launcher, `docs/agents/agent-tools.md`), `usage` (a subscription's usage against its plan for the `/usage` page — ChatGPT's `wham/usage`, Copilot's `copilot_internal/user`, ClinePass's plan and usage limits, Antigravity's per-model quota off its catalog — each parsed into one provider-neutral `UsageReport`, a Console sign-in's per-token billing and an xAI Grok sign-in's absent usage endpoint stated without a request, each provider's own usage page by sign-in scheme, and the `fetch_usage` that reads it through the same `auth` seam, `docs/slash-commands/usage.md`), and `backend` (`LlmBackend: ReplySource` — bridges the split deltas to `StreamEvent`s). The dummy is the default/fallback; the real backend activates only when a provider+model+key resolve and `ALTER_ZERO_DUMMY` isn't set. | Pure cores: yes (HTTP: manual) |
| `hooks/`    | **Lifecycle hooks**, the pure half (`docs/extensions/hooks.md`): `config` (the `hooks.json` format + `select` — matcher groups → runnable handlers, deduped, with warnings instead of failures for a handler type or event name we don't model), `matcher` (both references' non-regex fast path, then a real regex), `event` (the fourteen `HookEvent`s and their wire names), `payload` (the per-event stdin JSON), `verdict` (one handler's exit code + stdout read into a `ParsedHook`, and several merged). Takes stdout **as a string**, so every rule is testable with no process anywhere; the spawn is `llm/hooks.rs`. | Yes |
| `plugins/`  | **Plugins** (`docs/extensions/plugins.md`): the three manifest formats — the Agent Plugins `plugin.json` read strictly, Codex's and Claude Code's leniently (`manifest`) — the two catalog locations and the entry sources (`marketplace`), what the user types for a marketplace (`source`), `plugins.json` (`registry` — never written over when it will not parse), the paths (`layout`), what a plugin directory adds named `{plugin}:{name}` (`components`, `agents`, and `mcp` — the two MCP file formats onto `mcp::McpServerConfig`), git run detached with a cancel (`git`), the operations (`store`), the marketplaces found without being added in the home folder's and the project's `.agents/plugins/marketplace.json` (`found`, `docs/config/agents-dir.md`), and the snapshot the `/plugins` page shows plus what a session loads (`catalog`). The page is `app::plugins_menu` + `ui::plugins_view`, the worker and the reload `tui::plugins`, the subcommands `tui::plugin_cli`; a plugin's hooks and servers are a third layer of the startup review. | Pure cores: yes (`git`/`store`: local repos in temp dirs) |
| `pty/`      | **Terminal sessions** (`docs/tools/interactive-shell.md`, `docs/tools/bash-tools.md`) — what every `bash` call and its companions (`bashsend`/`bashwait`/`bashkill`/`bashlist`) run on: `keys` (the `<Enter>`/`<C-c>`/`<Up>` input notation, encoded to terminal bytes, and the double-escape undo), `transcript` (the output as lines — `vte`, carriage returns and erases applied), `screen` (the output as a screen — `vt100`, plus the terminal-query replies), `fold` (the output folded one line at a time as a pipe would carry it — `\r` progress bars once, escapes gone, tabs and trailing spaces kept — and `HeadTail`, the head and tail a long output keeps), `probe` (what the session's processes are blocked in, from Linux's `/proc` — a read on the terminal, a wait that may be on it, an epoll wait whose interest list holds nothing on it, or a tree all at work), `settle` (when a waiting call returns: exit, a read the probe saw or a password prompt, prompt, silence the probe cannot account for — or a password's check — the wait), `pace` (when the running cell is sent its next update: every interval, sampled in a pause between two frames of the output — never between a redraw's erase and its text), `report` (the `Running`/`Stopped` frames the model reads — `waiting for input`, or `waiting for a password` — the data view of a finished command, the `bashlist` listing, and the model-only notes), `session` (`SessionIo` — the two views, the wait, the look, the exit handshake, the unseen-prompt check), and the boundary `spawn` (the pseudo-terminal, the controlling-terminal tiers, the line mode). The sessions themselves live in the background registry. | Pure cores: yes (`spawn`: real processes) |
| `app/`      | State + pure update logic, split one module per area (`docs/architecture/module-layout.md`; the `App` struct stays in `mod.rs` so every submodule keeps its private-field access): `App` (its `input` is a `TextArea`), `on_key -> Action` (per `View`; routes editing/cursor keys to the textarea), `push_chunk`/`finish_stream`/`flush_streaming_segment`/`interrupt_turn`, `start_tool`/`end_tool`, the message+tool `history`, **the ↑/↓ input-history recall** (`InputHistory` — record/gate/up/down, plus `seed`/`take_unpersisted` for the boundary's cross-session persistence, `docs/input/input-history.md` + `docs/input/history-persistence.md`), **the Ctrl+R reverse search over it** (`HistorySearch`/`SearchState` + `InputHistory::search`/`entry`/`resume_at`, every key routed to `on_key_search` while open, `docs/input/history-search.md`), **the `!` shell-command mode + dispatch** (`shell_mode`/`sync_shell_mode` — the absorbed bang — `shell_query`, `Action::RunShell`, `begin_shell` + `Role::Shell`, `docs/input/shell-command.md`), **the `?` shortcuts-band toggle** (`shortcuts_open`, `docs/input/shortcuts.md`), **the mid-turn message queue** (`queued` turn-batches/`drain_next_batch`/`drain_last_batch`, Enter-appends + Tab-new-batch + Alt+Up edits the last batch, `docs/input/queue.md`), **the session info** (`session`/`set_session_info`, boundary-injected for the footer, `docs/screen/footer.md`), the tool-view scroll, **the slash-command palette** (`command_query`/`matching_commands`, `COMMANDS`, open/filter/scroll/dispatch), **the `@` file picker** (`FileSearch` state + `refresh_file_search`/`file_search_query`/`set_file_matches`/`move_file_selection`/`accept_file_selection` — matches arrive asynchronously from the boundary; `docs/input/file-search.md`), **the `/resume` picker** (`ResumePicker` state + `open_resume_picker`/`close_resume_picker`/`on_key_resume_picker`/`load_session` — the sessions arrive from the boundary's scan; `docs/sessions/resume.md`), **the inline `/model` picker** (`ModelPicker`/`ModelLoad`/`ProviderList`/`ProviderLoad` state + `open_model_picker`/`close_model_picker`/`begin_model_round`/`finish_model_fetch`/`on_key_model_picker` — each provider's kept list shown at once, the fetches arriving in parallel from the boundary — taken only for a provider the open picker waits on — and replacing their provider's rows, Ctrl+R a forced round; `docs/llm/llm.md`, `docs/llm/model-cache.md`), **the inline `/login` onboarding** (`KeyOnboarding`/`KeyStep`/`ProviderChoice` state + `open_key_onboarding`/`close_key_onboarding`/`on_key_key_onboarding`/`paste_into_key_onboarding` — the provider choices arrive from the boundary; `docs/llm/llm.md`). `Action`/`Role`/`Message`/`StreamError`/`InterruptedTurn`/`ToolStatus`/`ToolCall`/`HistoryItem`/`QueuedTurn`/`View`/`SlashCommand`/`CommandEffect`/`CommandMenu`/`FileSearch`/`ResumePicker`/`ModelPicker`/`InputHistory`/`SessionInfo` types. | Yes |
| `textarea.rs` | The **codex-style editable input** (`TextArea`): `text` + a movable `cursor`, a width-keyed `wrap_cache`, and a `preferred_col` for vertical motion. Insert/delete at the cursor, grapheme ←/→, wrapped ↑/↓ (logical-line fallback when the cache is cold), Home/End, byte-range wrapping (`wrapped_rows`/`display_rows`/`cursor_row_col`/`row_count`), and `replace_range` (swap a span — the `@token` for a path). Focused port of codex's editing core; see `docs/input/textarea.md`. | Yes |
| `file_search.rs` | The **pure core of the `@` file picker** (`docs/input/file-search.md`): `at_token` (the `@token` under the cursor — byte range + query), `fuzzy_match` (ASCII-case-insensitive subsequence + score + matched-char indices), `rank_files` (filter/sort, every match kept; an empty query in a directory-listing order), and the `AtToken`/`FileMatch` types. The filesystem walk + async plumbing are the boundary's (`tui::workers`); this is all pure. | Yes |
| `markdown.rs` | The **pure markdown parser for assistant replies** (`docs/rendering/markdown.md`): `BlockScanner` (the incremental fence/indented-code state machine; `parse_blocks` its test-only batch twin), `fence_lang`, `heading_level` (ATX, closing `#`s dropped), `list_item`/`task_box`/`block_quote` (the container markers the renderer's block layout opens), `expand_prefix_tabs` (a line's block-prefix tabs read at four-column stops), GFM table rows, the streaming withholds (`has_unsettled_block_prefix`, `has_open_inline`), and `parse_inline` — CommonMark's delimiter-run emphasis plus code spans, links, images, autolinks, escapes and entities. `ui::AssistantRenderer` renders these codex's way: `#`s kept, `•` bullets, `☐`/`☑` tasks, renumbered `N.`, one blank row between blocks, code byte-for-byte. | Yes |
| `highlight.rs` | **Syntax highlighting** for code blocks (`docs/rendering/markdown.md`): `syntect` over `two_face`'s grammars with oniguruma regexes, the active theme's code theme resolving scopes to styles; `Highlighter` carries a block's parse state line to line (prefix-stable, `Clone` for the streaming peek), a line over 4 KB stays plain, and an unknown language renders in the theme's plain style. | Yes |
| `links.rs` | **Clickable links** (`docs/rendering/links.md`): `find_urls` (bare `http(s)://` detection with boundary/trim/paren-balance rules, control bytes excluded), the process-global URL **interner** (same URL → same 24-bit id for the process's life), the `Style::underline_color` id **carrier** (`linked` stamps, `carrier_id`/`link_url`/`style_link` decode — nothing else sets an underline colour, id 0 reserved), the OSC 8 **framing** (`osc8_open` percent-encodes every unsafe byte, `OSC8_CLOSE`), `file_url` (a file tool header's `file://` target — cwd-resolved, lexically normalized, percent-encoded), `is_whole_url` (a text that *is* one `http(s)://` URL, linked verbatim — the `/mcp` sign-in page's authorize URL), the `ALTER_ZERO_HYPERLINKS` predicate, and **how a labelled link shows its target** — `TargetDisplay` (`Shown`/`Hidden`), its per-thread cell, and `detect_target_display`, the pure decision over the terminal's own variables and the name it answered the startup read with, with the `ALTER_ZERO_LINK_TARGETS` override. `ui::inline` marks prose and renders a link as its label alone where the target is hidden, `ui::tool` stamps the header's file target, `ui::model_view`'s builders link the sign-in pages' URLs, `term::draw_cells` strips + brackets. | Yes |
| `ui/`       | Pure rendering, split one module per area (`docs/architecture/module-layout.md`; every styling/geometry `const` lives in `ui/theme.rs`, the colours as accessor functions over the active theme's palette in `ui/palette.rs` — `docs/rendering/theme.md`): `wrap_text` (display-width via `cols`, for **messages**), `message_lines`, `tool_lines` (collapsed inline) / `transcript_lines` (full conversation + expanded tools), `stable_commit`/`final_commit`, `conversation_lines`/`repaint_lines`, the growing-input geometry (`live_height`, `repin`, `cursor_position` + `cursor_visible`, `restore_cursor_row`, `input_scroll` — follows the textarea cursor), the **command-palette band** (`menu_rows`, `centered_window_rows`, `command_menu_lines`), the **`?` shortcuts band** sharing its slot (`shortcuts_rows`, `shortcuts_lines`), the **`@` file picker** sharing it too (`file_menu_rows`, `file_menu_lines`, `file_menu_row` — selected row cyan, query-matched chars bolded; `docs/input/file-search.md`), the **queued messages** rendered above the box in user-message style (`queued_rows`, `queued_lines`), the **session footer** on the region's last two rows (`footer_rows`, `footer_lines` — `footer_model_line` over `footer_workspace_line` — and `display_cwd`), the **Ctrl+R search line** taking the model row's place while a search is open (`search_line`, the query-end cursor in `cursor_position`, `highlight_row_spans` for the reversed match preview), the **`!` shell-mode hint** taking the same slot (`shell_mode_line`; the red `SHELL_BULLET` composer prompt; `message_lines(Role::Shell…)` exec-cell headers, headerless shell `tool_lines`, and `conversation_lines`' flush shell cells), `render_live`, `render_tool_view`, the **`/resume` picker overlay** (`render_resume_picker` — the page title, the Filter/Status/Sort toolbar, two-line or one-line session rows, the expanded row's details and latest messages, and the `rule_with_label` count; `docs/sessions/resume.md`), and the **view flow** (`view_flow` — `view_body_skip`'s bottom anchor for every content-driven framed view plus `view_flow`/`view_flow_signature`, the decision that flows a screen-tall `/mcp`/`/hooks` page's top into real scrollback and the signature the boundary tracks; `docs/architecture/view-flow.md`), and the **inline image blocks** (`image_block_lines`/`image_lines` — the rows a picture reserves under the cell that produced it, marked for the boundary to draw into, and `item_image_paths`, the files the boundary looks for again before it lays history out; `docs/rendering/images.md`). | Yes |
| `frame.rs`  | Frame scheduling (codex-style): `FrameRateLimiter` (120 fps floor) + `soonest` request-coalescing (pure), and the async `FrameRequester`/`run_scheduler` task that turns a flood of `schedule_frame` calls into one rate-limited draw tick; `FrameLedger` tells the ticks only the banner mascot asked for, which repaint the banner alone (`docs/screen/mascot-animation.md`). | Pure parts: yes (async task: smoke) |
| `paste.rs`  | Two pure paste jobs (`docs/input/paste.md`): **burst detection** — `PasteBurst`, a pure state machine (a run of characters within `BURST_CHAR_INTERVAL` is a burst once `BURST_MIN_CHARS` pile up, so the loop relaxes the run's redraws) — and the **paste placeholders** — `LARGE_PASTE_CHAR_THRESHOLD` + `next_paste_placeholder` (`[Pasted Content N chars]`, collision-suffixed), `next_image_placeholder` (`[Image #N]`) + `annotate_image_placeholders` (the wire form `[Image #N: {path}]`, `docs/input/image-paste.md`), `expand_pastes` (splice the real text back on send), and `placeholder_to_delete` (Backspace removes a placeholder atomically). | Yes |
| `clipboard.rs` (+ `clipboard/copy.rs`, `clipboard/linux.rs`, `clipboard/macos.rs`) | Clipboard I/O — the boundary for **Ctrl+V image paste** (`read_clipboard_image`: clipboard image or copied image file → the session's paste folder, `{config_home}/image-cache/{session}/N.{ext}`, numbered in paste order and staged + header-checked before it takes its number — the path the backend reads and the model is told, `docs/input/image-paste.md`; on Linux `linux.rs` streams the owner's own encoded bytes into that folder before arboard is constructed — `image/png` then `jpeg`/`gif`/`webp`, a Wayland pipe or 1 MiB X11 property slices with `INCR` segments, capped at 256 MiB — so a paste decodes nothing — `docs/performance/memory.md`; on macOS `macos.rs` is the fallback for the one shape arboard cannot read — a 16-bit floating-point `public.tiff`, i.e. a screenshot copied with ⌃⇧⌘4 — which AppKit coerces to PNG through `osascript` because `objc2-app-kit`'s PNG export is `unsafe` and this crate forbids it, the paste keeping only the chunks that draw the picture (`store_png_without_metadata`, never a decode) — `docs/input/image-paste.md`) and **`/copy`** (`copy_to_clipboard`, `clipboard/copy.rs`: arboard, then the user's terminal — `tmux load-buffer -w` inside tmux, an OSC 52 escape elsewhere — always inside a multiplexer and over SSH, else as the fallback — `docs/slash-commands/copy.md`). The copy's routing and the `base64`/OSC 52 framing are a tested pure core; the clipboard/filesystem I/O is smoke-covered like `term.rs`. | Pure parts: yes (I/O: smoke) |
| `images/` | **Inline pictures** (`docs/rendering/images.md`), split five ways: `geometry` (pure — the cell footprint a picture takes at the terminal's cell size under the **Image width** cap, reproducing `ratatui_image`'s own `Resize::Fit` arithmetic so the reservation and the encoder agree to the cell, plus the per-cell carrier that marks a block's rows and packs `(placement id, row)` into the top half of `links`' `underline_color` channel), `registry` (the process-global render policy and the `(path, cols, rows)` placement interner, so pure line builders can reserve a block without a new argument on every signature, plus what the boundary last found at each picture's path — a paste's size, or no picture at all, which reserves nothing: the look a `--resume` load and every purge rebuild take first, `recheck_pictures`, so a `/tmp` screenshot gone after a reboot is no blank block, `docs/rendering/images.md` *A picture whose file is gone*), `payload` (the boundary that downscales a picture for the **model** — `/settings` **Auto-resize images** — and keeps the result on disk for the session so a re-sent attachment is never decoded twice), `attachment` (the wire's copy of a picture — its base64 `data:` URL — encoded once per session, streamed from the file or the sidecar, and shared by reference by every request that re-sends it, so a turn allocates nothing picture-sized; `docs/performance/memory.md`), `fitted` (pure — a PNG decoded at the size it will be shown or sent, its rows streamed through an area-average shrink so the whole picture is never held; `fit_box` reproduces the encoder's `Resize::Fit` arithmetic — `docs/performance/memory.md`), and `store` (the paint boundary: the env + `TIOCGWINSZ` capability detection, the encoded pictures under a byte budget, and the one `stamp` pass every paint path runs). | Pure parts: yes (I/O: smoke, Phase 107; `tests/clipboard_linux.rs` under Xvfb) |
| `history.rs` | The **pure core of cross-session input-history persistence** (`docs/input/history-persistence.md`): the recall-buffer JSONL format — `history_line` (codex's `{session_id, ts, text}` on a serde'd module-local record, app types stay serde-free) and the forward-compatible reader, `read_history_tail` (a line at a time, each lossy-decoded, the newest kept and every entry counted; malformed / blank / empty-text lines skip) with `parse_history` its view of a string. Opening the file, the append, and the `InputHistoryStore` cap/compaction are the boundary's (`tui::history_store`). | Yes |
| `session.rs` | The **pure core of `/resume`** (`docs/sessions/resume.md`): the rollout JSONL format (`meta_line`/`item_line` on serde'd module-local record types — the app types stay serde-free), the forward-compatible one-pass reader `parse_rollout` (a line at a time over any `BufRead`; malformed/unknown lines skip; `parse_session` its view of a whole text), the four sidecars that ride the file without being history items — `checkpoint_line`/`parse_checkpoints` (`docs/sessions/checkpoint.md`), `model_line`/`parse_model`, the session's own model selection whose newest record a resume runs on (`docs/sessions/session-model.md`), `usage_line`/`parse_usage`, one model request's provider-reported usage placed among the items where it finished by `history_lines` (`docs/sessions/rollout-records.md`), and `thread_title_line`/`parse_thread_title`, the conversation's title whose newest record a resume shows and the picker names a row by, kept within `TITLE_REACH` of the file's end (`docs/screen/thread-title.md`) — the picker's `scan_head` (a listing row's meta and preview from a file's head, only those records parsed, stopping once it has both), `newest_title` (a row's title, from a rollout's tail) and `preview_of` (first user/shell message, flattened) and `relative_age` (`now`/`Ns`/`Nm`/`Nh`/`Nd ago`, one unit each, spelled out by `relative_age_long`), `recent_lines` (the expanded picker row's newest message lines, from a rollout's tail), `rollout_rel_path` (the dated layout) and `rollout_day_dir` (a name's dated folder, where an archived session goes back), and the `SessionMeta`/`SessionSummary` types. The recorder + dir scan are the boundary's (`tui::recorder::SessionRecorder`/`list_sessions`). | Yes |
| `scratchpad.rs` | The **session's own temp layout** (`docs/tools/scratchpad.md`): `session_root` (`{tmp}/alter-zero-{uid}/{session}` — Claude Code's per-user root, one directory per live session), its two leaves `scratchpad_dir` (the agent's temp files, named in its system prompt), `tasks_dir` (the background shells' `{id}.output`, `docs/tools/background.md`) and `images_dir` (the backend's downscaled-payload cache, `docs/rendering/images.md`), and `contains` — the strict lexical containment test behind the permission gate's scratchpad exemption (absolute only, no `..`, component-wise). The temp dir/uid/session id are injected at the boundary, which also creates the directories (`tui::config::prepare_scratchpad`). | Yes |
| `project_doc.rs` | **AGENTS.md project-doc discovery** (`docs/context/project-doc.md`) — codex's `agents_md`: the pure `doc_chain` (project root → cwd, root first), `budget_docs` (the total byte budget, char-boundary truncation, blanks skipped — the docs kept separate, one `ProjectDoc { path, text }` each), `doc_budget` (the `ALTER_ZERO_PROJECT_DOC_MAX_BYTES` override; `0` disables), `doc_heading` (`Contents of {path} (project instructions, checked into the codebase):`, the override captioned `not checked in`) and `instructions_section` (the reference's override paragraph over one heading + text per file — the `<system-reminder>`'s first section, the codex `<INSTRUCTIONS>` fragment retired), over a thin fs probe (`find_project_root` — nearest `.git` dir *or* worktree gitfile; `load_user_instructions` — the first of `AGENTS.override.md`/`AGENTS.md` per directory, read **capped at the budget** and decoded lossily). `App::user_instructions` carries the section; `context::context_messages_full` wraps it into the block the derived context leads with. | Pure core: yes (fs probes: temp dirs) |
| `reminder.rs` | **The `<system-reminder>` the context leads with** (`docs/context/context.md`): `reminder_message` (the tags and the `Use the following contexts and instructions:` preamble over the non-blank sections, blank-line separated; empty when no section says anything, so a session with nothing to remind the model of sends no block) and `join_sections` (the shared join). The sections come from `project_doc::instructions_section`, `skills::skill_section` and `subagents::agent_section` (the latter two joined into `App::listings` by `subagents::listing_sections`, beside the secrets' `secrets::secret_section`, the MCP servers' `mcp::instructions_section` and, last, the deferred tools' `tool_search::listing`); `context::context_messages_full` composes the block at derivation, `skills::listing_message` wraps the skills section alone as a subagent's briefing. | Pure core: yes |
| `context_usage.rs` | **What fills the context window, counted** (`docs/context/context-usage.md`): `breakdown` over `Sources` — the system prompt split at its headings, the tool schemas (`ToolDefinition`: the wire name and the JSON the client sends) with the `mcp__server__tool` ones grouped by server, the `<system-reminder>` split into project docs (the stored instructions, found whole) then skills, agent types, secrets and the MCP servers' instructions by the header each contributor writes, and last the deferred tools' names, cut only where they read back whole (`tool_search::listed_groups`) and counted with the MCP tools, the built-in companions' `builtin` line with the system tools, the derived messages split by kind and their user-role text by origin (`context::context_messages_with_origins`) — into a `Breakdown` of `Slice`s of `Part`s, the counter injected so a test can count bytes; `UsageLedger` sums the provider's usage frames and their cache share. The page over it is `app::context_usage` + `ui::context_usage_view`, kept live by `tui::context_usage`. | Yes |
| `builtins.rs` | **The built-in skills and agent types kept current** (`docs/extensions/builtin-updates.md`): the shipped history (`prompts/shipped.sha256` — every version of every built-in file, `ShippedHistory`), the `.alter-zero-builtins.json` record of each file's base and of the `.new` offered beside it (`Manifest`), the pure `plan_sync` over an injected read of the seeded directory (seed what is missing, replace an unedited copy an older release wrote, offer an edited one this release's version as `<file>.new` when the release changed it — only where the `.new` is missing or the program's own, and only when the launch can show the card — retire a file no longer shipped from a built-in nobody edited, unless it is a link, and tidy a recorded offer once its file is as a release wrote it; `Reach::SeedOnly` for an `ALTER_ZERO_AGENTS_DIR` override, which is only seeded), the executor `sync` (temp file + rename, the mode kept, a symlink written through, the record written last and only when it changed; a copy compared with the binary's own before it is hashed, this release's hashes taken by `build.rs` — `built_hash`) and the toast's and card's wording. | Yes |
| `term.rs`   | The custom inline viewport over `CrosstermBackend`: dynamic content-anchored height, `insert_before` (queues scrollback lines for the next frame — `docs/architecture/flicker.md`), `draw` (pending-flush + re-pin + diff + cursor, one synchronized update; the region is repainted **in place**, never blanked first, and only the rows the previous region left below it are cleared — `docs/architecture/slow-stream.md`), `reflow` (tail rebuild + live-region paint, one frame), the alternate-screen overlay (`enter_overlay`/`exit_overlay`/`draw_overlay`), init/restore (restore flushes leftovers), and the OSC 8 link emitter (`draw_cells` — the choke point every cell write goes through: strips the link-id carrier, brackets marked runs so a wrapped URL opens whole — `docs/rendering/links.md`). | No (I/O boundary) |
| `main.rs`   | The 77-line shell: the detached-exec hook (first statement — `docs/tools/tty-detach.md`), the `--continue`/`--resume` resolution, `InlineViewport::init`, `tui::event_loop::run`, `restore` + the exit hint. | No (I/O boundary) |
| `tui/`      | The terminal shell, area modules over one **`Session`** per live chat (`chats`) (`docs/architecture/module-layout.md`): the single-threaded **async (tokio) `select!`** loop over the shared terminal and each chat’s sources (`event_loop`), shared live chats (`attachment`) and the separate saved-file fallback (`follow`), the `Action` dispatch (`actions`), turn lifecycle (`turn`), the reply and subagent folds (`stream`, `agent`), background shells (`background`), the permission gate's session rules (`permission`), drawing and repaints (`view`, `commit`), the backend selection (`models`, `config`), assembly and teardown (`bootstrap`, `startup`), the on-disk mirrors (`recorder`, `resume`, `history_store`), the `!` runner (`shell`), the off-thread workers (`workers`), and the raw impurities — clocks, dates, ids (`host`). | No (I/O boundary) |

The real backend also retains one bounded request prefix (`llm::wire_history`)
to preserve provider tool IDs and parallel-call grouping across human turns.
It restores that prefix only after matching the rebuilt context; rewinds,
edits and incompatible histories keep the newly derived messages. See
[`prompt-caching.md`](../llm/prompt-caching.md) for its bounds and stress coverage.
Credential refreshes share a per-provider exchange gate, while login and
rotation share `EnvFile::update` for serialized, atomic credential-file updates.

### The four invariants

ratatui's `Viewport::Inline` can't change height after startup, so
`term::InlineViewport` is a *custom* inline viewport over a `CrosstermBackend`
whose height is **dynamic** — the input box grows with the wrapped input, the
streaming strip, the palette band, and the session footer (`ui::live_height`).
Four non-obvious invariants hold the whole thing together — breaking any one
reintroduces a class of bug. Code comments and other pages cite them by number
("invariant 2"), and [`AGENTS.md`](../../AGENTS.md) carries a one-line summary
of each.

1. **One stdin reader, created after the init cursor query.** The async loop reads
   keys from a single crossterm `EventStream`; the reply backend (a
   `stream::ReplySource`, e.g. `DummyAi`) streams on a background thread that *only
   sends* `StreamEvent`s on a tokio channel. `InlineViewport::init` queries the
   cursor position (DSR) over stdin *once, synchronously, before the `EventStream`
   exists*; a second stdin reader would steal that reply and cause "cursor position
   could not be read". So: create the `EventStream` only after init, and never add
   another thread or task that reads stdin (`insert_before` tracks the viewport row
   itself and never queries the cursor). **Any other question for the terminal
   rides in that same read** (`term::query` — today the kitty graphics query and
   XTVERSION, `docs/rendering/images.md` *Asking the terminal*): written ahead of the DSR,
   answered in order, the read stopping on the cursor report's last byte so
   everything typed after it reaches the `EventStream` whole, and the keys typed
   *before* it — which the read took in — replayed through the ordinary key
   handler ahead of the loop's first `select!` (`InlineViewport::take_typeahead`). **Relatedly, the detached-exec hook
   (`subprocess::run_detached_exec_if_requested`) must stay the *first statement*
   of `main()`** — before the tokio runtime and any terminal I/O: in a helper
   re-exec (`{exe} __alter-zero-detached-exec {cmd}`) the process must `setsid`
   away and `exec` `sh` before it ever touches stdin/stdout or spawns a thread, or
   it would boot a TUI into the caller's pipes and the tty detach would silently
   break (`docs/tools/tty-detach.md`). Never move it, and never let anything run above it.

2. **Greedy word-wrap is prefix-stable** (`ui::wrap_text`): appending text only
   ever changes the *last* wrapped line. This is what makes streaming-to-scrollback
   safe — the **incremental** `ui::StreamRender` flushes every completed line to
   scrollback via `term::InlineViewport::insert_before` as the reply grows,
   *caching* the rendered rows of already-complete source lines and only rendering
   the newly-arrived tail (so streaming a reply is **O(reply)**, not O(reply²) — it
   replaced a per-chunk *whole-reply* re-render that starved the status animation on
   long code; see `docs/rendering/markdown.md`). `StreamRender::commit` withholds the
   still-growing last line (and, inside a fenced code block, the **whole**
   in-progress line — a code line's colour isn't final until its closing `(`/`//`
   streams in, and it may span several wrapped rows), plus any **trailing blank
   rows** (a model's `…\n\n` before a tool call — trimmed so they don't stack on
   the boundary's single spacer into three blank rows; the batch `assistant_lines`
   trims them too, both gated on `!in_code` so a blank inside an open fence
   survives), `StreamRender::preview` renders
   just that last line for the strip (cheap enough to redraw every animation frame),
   and `StreamRender::finish` flushes the remainder on `StreamDone`. The tests
   `ui::tests::incremental_commits_reconstruct_the_whole_reply`,
   `stream_render_is_prefix_stable_over_every_prefix`, and
   `streamed_code_never_recolours_a_committed_row` lock this property (committed rows
   + final flush == the fully-rendered message, and no committed row ever changes
   text *or* colour). Don't change the wrap algorithm — or the markdown/highlight
   line renderers (`AssistantRenderer`, driven by `markdown::BlockScanner` +
   `highlight::Highlighter`) — without re-checking those invariants.

3. **The viewport is content-anchored (top fixed), and resize reflows both
   directions** (`tui::view::Session::repaint_conversation`). Like Claude Code / codex, the
   box grows *downward* in place — `term::draw` keeps its top put and only scrolls
   the screen *up* (oldest chat into scrollback) once the box would overflow the
   bottom; a shrink blanks the rows it vacates (the decision is the pure
   `ui::repin`). Never force it to `screen.height - height` — that reintroduces
   the "box jumps to the bottom" bug. **One view closes differently: an inline
   *modal*** — the tool-permission prompt, `ui::region_is_modal`, the one region
   that can be as tall as the terminal. It *grows* by the same `ui::repin` as
   everything else — the chat it displaces scrolls into the terminal's real
   scrollback, staying reachable while it asks (`docs/tools/permissions.md`) — but
   those scrolls are one-way, so a plain shrink at the close would strand the
   box above the rows it vacates. `InlineViewport` notes every one-way move
   under an open prompt (`modal_scrolled`, set by `paint_live`'s scrolls and by
   any `reflow` run while the prompt is open), and the first draw after the
   prompt closes consumes the note with a purge rebuild — box flush at the
   bottom, scrollback rebuilt from history, nothing lost or doubled
   (`smoke.sh` Phases 58/60/62). A shrink **while the prompt is still open**
   gets the same answer *before* the paint (back-to-back prompts of different
   heights): `ui::modal_needs_rebuild` rebuilds when the frame's plan —
   `view_top` + pending rows + the new height — would seat the region short
   of the screen bottom the last frame was *painted* flush against
   (`InlineViewport::painted_bottom`; the tracked height re-syncs between
   paints, so it can't serve), since painted in place it would strand the
   open prompt above that same blank band for as long as it asks (Phase 63).
   The streaming strip (preview + gap + status
   + gap) sits *above* the box, so it grows the region upward; when a reply ends the
   strip's rows become the committed final line + spacer + the `Done for Ns` summary
   and the box must **stay put**, so `StreamDone`/`Error` call `term::set_view_height`
   to reseat the viewport to its idle height *before* the final `insert_before`s —
   the queued lines flush with the *latest* tracked height, so skipping the reseat
   makes the flush over-scroll, the box rise off the bottom, and blank rows appear
   beneath it (guarded by `smoke.sh` Phase 5; and because a strip collapse can now
   coincide with a flush *mid-stream* too — a forming table's whole block commits
   at its close while the multi-row preview drops to one row — `term::paint_live`
   syncs the tracked height to the frame's height before `flush_pending` whenever
   lines are pending, `docs/rendering/table-streaming.md`, guarded by Phase 41). (`insert_before` itself only
   **queues**: the next `term::draw` writes the lines and repaints the live region
   inside one synchronized update, so a commit can never flash a boxless frame —
   `docs/architecture/flicker.md`, guarded by `smoke.sh` Phase 15.) On **any** size change the
   conversation repaints from source — a width change stales every wrapped line, and
   a height-only change moves the screen contents out from under the tracked
   viewport row (the emulator scrolls/clips to fit; repainting at the stale row
   leaves phantom input boxes — `term::resized` re-clamps the viewport like codex,
   and the repaint reseats it; guarded by `smoke.sh` Phase 17). `App` retains a
   `history: Vec<HistoryItem>` of finished messages *and
   tool calls* (kept for two reasons: this repaint, and listing tools in the Ctrl+O
   view) and `term::reflow` **purges scrollback + clears the whole screen** first
   (codex's `clear_scrollback_and_visible_screen_ansi` — `ESC[2J` then the `ESC[3J`
   scrollback purge, emitted as one ANSI write), seats the viewport at the top,
   writes the re-wrapped **full** history (`RESIZE_REFLOW_MAX_ROWS`-capped,
   `ui::repaint_lines`) into the blank screen — `write_above` scrolling the
   overflow back into the now-empty scrollback — and paints the live region below
   it, all in the same synchronized frame (stale queued lines are dropped: the
   tail regenerates them). Every full rebuild goes through it: `/clear` (truly
   wiping scrollback — scrolling up shows nothing, not the old chat), every
   resize (the purge is what stops the emulator's own reflowed copy of the old
   rows surviving — the TUI-text duplication an in-place overwrite showed on a
   width change; guarded by `smoke.sh` Phases 16 and 17), and every history
   rewind (a backtrack, a `/resume` load, an interrupt-undo, a blocked prompt).
   An **ordinary overlay return is deliberately *not* one of them**: everything
   that committed while the overlay was up sits in the viewport's pending queue
   (invariant 4), so the return is one ordinary `draw` — the flush writes the
   backlog above the live region (overwriting the stale strip in place, no tmux
   spill) and the terminal's own scrollback survives untouched
   (`Session::overlay_return_repaint`; a resize that landed *while* the overlay
   was up is the exception that forces the purge rebuild — `overlay_resized`,
   the emulator reflowed the main screen underneath and the queued lines carry
   the stale width). A mid-stream purge rebuild must not lose the in-flight
   partial reply (it lives in the streaming buffer, not `history`): the purge
   dropped its committed rows with everything else, so the render resets and
   the whole partial is re-committed right after via the normal `insert_before`
   pipeline, reaching scrollback exactly once (guarded by `smoke.sh` Phases 35
   and 82).

4. **Tool calls interleave with text, and Ctrl+O opens a separate overlay.** A
   tool call splits the assistant text around it: `App::flush_streaming_segment`
   finalises the run of text before a `ToolStart` as its own history message so the
   tool slots *after* it in order (the scrollback and the resize/return repaint
   must agree). Inline a tool is collapsed (`ui::tool_lines` — coloured bullet +
   one-line peek). When the model requests a **parallel batch** of calls in one
   round, they are announced up front (`StreamEvent::ToolBatch` →
   `App::start_tool_batch`, filling the `App::tool_queue` `VecDeque`) so the live
   region shows *every* call at once — the running one live (blinking grey), the not-yet-run
   siblings as dim `⎿ Waiting…` cells (`ToolStatus::Waiting`), each committing to
   scrollback as its `ToolEnd` arrives. Execution stays **sequential** (only the
   front of the queue is ever `Running`, so the invariant is "at most one running
   tool", not "at most one live tool"); an interrupt/error resolves the **whole
   queue** — the running call and every un-started `Waiting` sibling, each red
   `⎿ Interrupted by user` (`… by a backend error`), recorded in batch order and
   committed above the notice through `ui::resolved_tools_commit_lines`, so the
   screen keeps a cell per call and the next request replays the whole round
   with each call's own arguments (`RoundCall::arguments`) — `docs/input/interrupt.md`,
   `docs/tools/parallel-tools.md`. The
   Ctrl+O overlay (`ui::render_tool_view` on the alternate
   screen) is codex's **Ctrl+T transcript pager** — a slash-tiled dim
   `/ T R A N S C R I P T` title row, the scrolling transcript body with
   vi-style `~` filler past its end, a `─` separator carrying the scroll
   percentage right-aligned, and two dim key-hint rows (↑/↓, ←/→ to the
   previous or next entry — Ctrl+D's step, resolved at the draw against the
   build it paints, `App::resolve_tool_moves` — pgup/pgdn,
   home/end jump; q/esc/ctrl+o close — though Esc when idle with a previous
   user message instead *begins the backtrack preview* in place, the closing
   hint row saying so honestly (`q/ctrl+o to quit   esc to edit prev`, the
   key arm and the row sharing `App::overlay_esc_backtracks`), and while one
   highlights a message the second hint row swaps to the backtrack keys,
   ← and → stepping the highlight and the first row dropping the entry
   step; `docs/input/backtrack.md`) — with the header of the cell the window opens
   inside **pinned over the body's top rows** while it is scrolled off (a
   command's `● Bash(…)` over the middle of its output, a `!` command's
   `! cmd`, an agent's `● Agent(…)`; at most two rows, the last ending on
   `…` when the header goes on — the pure `transcript::pinned_rows` over the
   `ui::TranscriptEntry`s every build records beside its rows, applied at
   paint time only; an agent session view's title naming the agent;
   `docs/rendering/transcript-navigation.md`) — showing the **full conversation
   transcript**: `ui::transcript_lines`
   walks `history` (messages + each tool's *expanded* output) plus the live tail
   (in-progress reply / the running tool **and any `⎿ Waiting…` batch siblings**,
   the whole `tool_queue` in order) plus the still-queued backlog
   (`ui::queued_lines`' inset rows, so Ctrl+O never hides a queued message —
   `docs/input/queue.md`). That walk is **O(history)** and re-runs the markdown +
   syntax highlighter over the whole transcript, so the loop drives it through a
   **`ui::TranscriptCache`** (a `Session`-owned cache, like `StreamRender`) that
   builds **incrementally** (`docs/rendering/tool-view-performance.md`): committed items
   are immutable and history otherwise only grows — every non-append mutation
   (a `/clear`, a `/resume` load, a backtrack truncation, an interrupt-undo
   pop) bumps `App::history_generation` — so the cache keeps a **frozen
   prefix** of per-item rendered rows pinned on `(generation, width, cwd)` and
   each refresh re-renders only the newly committed items + the volatile live
   tail (the Esc-Esc highlight is an in-place style diff on the frozen rows,
   never a re-render). A cheap signature (generation, history length, live-tail
   length, the tool queue's shape — its length + front-call status **+ front
   output length**, so a Waiting→Running flip, a batch call committing, *or a
   running `bash` call streaming its output* invalidates it — the last is what
   makes the overlay show the **live streaming output** (unlike Claude Code,
   which only shows a tool's output once it finishes; the overlay tail-follows
   the frontier, `docs/tools/tool-streaming.md`) — backtrack selection, width)
   short-circuits a refresh entirely, so a scroll keypress is a cache hit
   (O(viewport)) and a streamed chunk costs O(live tail), not O(history).
   `draw_tool_view` refreshes it **once** per draw (shared by the scroll clamp
   and the render); it is **retained across overlay closes** and pre-warmed at
   the loop bottom (`TranscriptCache::warm` — a no-op when nothing committed,
   the whole loaded history on the iteration a `/resume` swaps it in), so
   Ctrl+O never opens cold: the switch itself is atomic (`term::enter_overlay`
   only *queues* hide+switch+clear; the first `draw_overlay` flush delivers
   them **with** the painted frame as one write — no blank alt screen for a
   kitty cursor-trail to streak across, `docs/rendering/tool-view-performance.md`).
   **The overlay paints diffed, like the inline region** — `draw_overlay`
   emits only `overlay_paint`'s cells and an unchanged frame emits *nothing*,
   which is what keeps a mouse selection alive there while a turn streams
   (`docs/architecture/overlay-repaint.md`); the draw tick correspondingly stops re-arming
   the status animation's clock chain under an overlay, where nothing it
   animates is on screen.
   Only the **user** message shows its
   wall-clock `timestamp` (`hh:mm AM/PM`, no seconds): dim, **right-aligned on
   its own line below the message** — the *only* stamp displayed anywhere
   (AI/tool/summary stamps are recorded but never shown; never inline; the
   clock is injected via `App::set_clock`, see `docs/rendering/timestamps.md`). **While
   the overlay is up the loop keeps draining reply events into `App` and keeps
   committing — the commits merely *queue*** (`insert_before` never does I/O,
   and only the inline `draw`/`reflow`/`restore` flush the queue — never
   `draw_overlay` — so nothing can write the alt screen); the return's ordinary
   draw then flushes the whole backlog above the live region, so a turn that
   streamed — or *finished* — under the overlay keeps every row in the
   terminal (`smoke.sh` Phases 81 and 82; the retired regenerate-from-history
   return could re-emit at most one screenful, which silently dropped the rest
   — the scrollback-hole bug). A **background chat**, a flowed page and an
   open **agent session view** truly *defer* commits (the one gate,
   `tui::commit::Session::commits_allowed` — its screen shows a different
   conversation, and its returns purge-rebuild from history; an open
   permission prompt is deliberately *not* on the list — a commit beneath it
   scrolls in above the region, visible at once, and the scroll it causes is
   one of the one-way moves the close's purge rebuild answers —
   `docs/tools/permissions.md`). **Quitting from the overlay is also a return**:
   the `Action::Quit` arm must `exit_overlay` *then* `overlay_return_repaint`
   before breaking — otherwise `restore` lands on the stale streaming strip a turn
   that finished in the overlay left behind, instead of the committed `Done for Ns`
   summary (`smoke.sh` Phase 7).

**One block of committed rows is repainted after it is written** — the
startup banner, while the conversation under it is empty, so its mascot can
blink (`docs/screen/mascot-animation.md`). It bends none of the four: a row above
the live region is an ordinary screen row until a scroll carries it off the
top, and `InlineViewport`'s **anchored block** (`term::anchor`) is repainted
only while every one of its rows is still on screen — inside the frame the
live region paints in, or, when nothing but its mascot asked for the frame,
in **a frame of its own** that writes its cells and nothing else
(`InlineViewport::draw_anchor`; which frames those are is
`frame::FrameLedger`'s to say, and it says so only when no other request
for a frame has been made since the last one began, so a frame anything
else wanted is still a whole `draw`). Three rules are the whole contract, and breaking one
puts a blink in scrollback for good: the block is **put back to the rows it
was committed as before anything scrolls** (`flush_pending`, a `repin`
scroll, `restore`); a block with a row off the top, and every resize or
`reflow`, **drops** it (the rebuild that wrote only the banner declares it
again); and the loop **releases** it the moment `App::banner_is_live` is
false, so the first cell lands under a banner at rest. Anything new that
commits rows or moves the screen goes through `insert_before`/`draw`/
`reflow` and inherits all three — a path that wrote above the region any
other way would not.

### Data flow

The loop is **async** (tokio, single-threaded `current_thread` runtime), built as a
`select!` over five sources — exactly how openai/codex drives its TUI. Terminal
input arrives on a crossterm **`EventStream`**, the reply streams in on a tokio
channel, **draw ticks** come from the frame scheduler, the **`@` file-search
worker** answers on a fourth channel (`docs/input/file-search.md`), and each Ctrl+V
**image-paste worker** delivers its saved file on a fifth
(`docs/input/image-paste.md`) — and, since, a dozen more workers each on a channel
of its own. Input is polled first and the draw tick second, so a key and the
frame that shows it wait behind nothing; the other sources are chosen at
random among themselves, so none of them can starve another
(`docs/performance/input-latency.md`). The async-rewrite design lives in
`docs/architecture/async-rewrite.md`.

The `EventStream` is the **sole** stdin reader, created *after* `InlineViewport::init`
has queried the cursor position over stdin once, synchronously — and any other
question for the terminal rides in that read (today the kitty graphics query and
XTVERSION, written ahead of the cursor query; the keys typed while it waited are
replayed before the loop's first `select!` — `docs/rendering/images.md`). The reply backend
runs on a background thread that only *sends* on its channel — it never reads stdin.
A `/worktree` switch hands the `EventStream` to the next session rather than
making another (`docs/sessions/worktree.md`).
A second stdin reader would steal the cursor-position (DSR) reply — the cause of the
"cursor position could not be read" error. (`insert_before` tracks the viewport row
itself and never queries the cursor.)

A terminal joining through `/agents` reads **its own** stdin. `tui::attachment`
delivers keys and bracketed pastes in order to the writer's event loop and
ordinary chat handlers, not to its command center. Reject stale input across
connections, history resets, turns, gates, checkbox changes, menu and inline
completion choices, draft revisions, shell mode and permission mode. A late
receipt cannot erase a new answer typed against an unchanged prompt.
Receipts identify consumed presses and the last edit. After a paste refusal,
only a subsequent edit or replacement paste re-enables submission on that
field; moving the cursor doesn't. Keep rejected plain text for
explicit Ctrl+Y recovery in the same chat; never replay actions. Bound both
queued bytes and events. Passive subscriptions can't consume interactive
slots. Retry failed binds while locked and transient accept failures with
backoff, without disturbing established screens.
Render from the writer's `App` at the joining terminal's size with the usual
conversation, Markdown, live region, cursor and pager builders. Mask stored
values before laying out history, pagers, live reasoning and question fields.
Defer inline commits while a page flows into scrollback. Send only visible
pager rows.
For pictures, send the file path, placement geometry and visible row offsets;
the receiver renders from disk. Never send terminal escapes, a serialized
model request, login fields or pixels. Keep commits ahead of the live region;
normal frames neither rebuild history nor wait for a slow socket. The saved
file reader is not part of a live chat (`docs/agents/agent-center.md`).

Rendering is **tick-driven**: every state change calls `frame.schedule_frame()`,
and the scheduler coalesces a burst of those into a single draw, rate-limited to
120 fps (`MIN_FRAME_INTERVAL` = 8.33 ms). A paste / fast-type run is recognised by
`PasteBurst`, so its characters request *relaxed* frames (`schedule_frame_in` — no
immediate demand per key); the rate-limit floor is what coalesces the run into a
few repaints (the scheduler keeps the soonest pending deadline, codex's
earliest-wins fold). `insert_before` only
**queues** its lines (codex's `pending_history_lines`): the draw tick writes them
above the viewport and repaints the live region in **one synchronized frame**, so a
scrollback commit can never flash a boxless state — the streaming-flicker fix, see
`docs/architecture/flicker.md` (`reflow` paints the same way; `restore` flushes anything a
quit-before-tick left queued). Guarded by `scripts/smoke.sh` Phase 6 (a 1000-char
burst must finish rendering near-instantly) and Phase 15 (a raw byte recording of a
streaming turn must show every live-region clear inside a sync block) — and,
since a commit repaints the region **in place** rather than blanking it first,
Phase 121 pins that a token-paced 65 s turn records no live-region clear at all
(`docs/architecture/slow-stream.md`). A synchronized update can't hide a
layout change between two complete frames: when a command's delayed Ctrl+B
hint becomes eligible, it shares an existing tool row if it fits instead of
growing the strip for a tick (`docs/tools/background.md` *Ctrl+B*).

```
keyboard / resize ──► EventStream ─┐
joined keyboard ───► attachment ───┤
reply backend ─────► tokio mpsc ───┤─► select! ─► App::on_key / push_chunk / start_tool / set_file_matches / … ─► schedule_frame
frame scheduler ───► draw-tick ────┤                                                          │
file-search worker ► tokio mpsc ───┘                           draw tick ◄── coalesce + 120fps ┘ ─► draw / draw_overlay
```

- On `Submit(text)`: `insert_before` the user message and a blank spacer, then
  `backend.spawn(text, images, tx, cancel)` — the Ctrl+V image paths drained
  from `App::take_submission_images` (`docs/input/image-paste.md`) — a thread that
  sends `Chunk(..)*` with `ToolStart`/`ToolEnd` pairs interleaved, then
  `StreamDone` (or `Error(msg)`). The loop keeps the thread's `JoinHandle` and
  `CancelToken` so quitting mid-stream cancels it (and detaches the thread — it
  finishes on its own; the loop never `join()`s a backend, so a wedged network
  read can't delay the terminal restore — the interrupt-lag fix in
  `docs/input/interrupt.md`).
- On `Chunk`: append to the streaming buffer; commit any newly-stable lines to
  scrollback; redraw (preview row shows the partial last line).
- On `ToolStart{name,args}`: `flush_streaming_segment` finalises the run of text
  before the tool (so it slots ahead of the tool in order) and commits its
  remainder; `start_tool` shows the tool running (blinking grey) in the preview row.
- On `ToolEnd{output,ok,truncated}`: `end_tool` records the finished tool; commit it
  *collapsed* (green/red) to scrollback. The full output is kept for the Ctrl+O
  view.
- On `ThinkingStart`/`ThinkingEnd`: the loop flips its `thinking_start` `Instant`
  so the status line shows/drops `Thinking for Ns`; nothing is committed (thinking
  is live-only). Each `ThinkingChunk` in between is counted into the token tally
  (`App::push_thinking`, which also accumulates it for the thinking stream's
  live block when a phase is open — `docs/rendering/thinking-stream.md`), so the count keeps
  ticking while the model thinks.
- On `ToolCallDelta(piece)`: the model is generating a call. The piece is
  counted into the tally and folded into the round's drafts
  (`App::push_tool_call_fragment`); a `write`'s file streams into a live cell
  — the newest ten rows while it arrives, the first ten once it has, under a
  `● Write(waiting for path…)` header until the path has arrived, since some
  models write the content first — and the
  piece that opens it flushes the text segment first, like a `ToolStart`.
  Nothing is committed: the cell commits when the call resolves
  (`docs/tools/write-streaming.md`).
- On `StreamDone`: clear streaming state and end the turn (record the `Done for Ns`
  summary), then commit the final text segment + spacer + the summary. Because the
  streaming strip (preview + gap + status + gap) is drawn *above* the box, the loop first
  calls `term.set_view_height` to reseat the viewport to its idle height, so the
  final commit replaces the strip's rows in place and the box stays flush at the
  bottom rather than rising and leaving blank rows beneath it (see the
  streaming-strip note under *Known limitations*).
- On `Error(msg)`: `App::fail_stream` records any non-empty partial reply, flushes
  it, resolves every tool call still in flight as failed (`Interrupted by a
  backend error` — the contract allows an error mid-tool, `ToolEnd` still owed;
  a batch's `⎿ Waiting…` siblings included) and flushes them collapsed
  (`ui::resolved_tools_commit_lines`), then commits a red `Role::Error` notice (and records it all in
  `history` so it repaints on resize); clears streaming state. Like `StreamDone`
  it reseats the viewport height first so the box doesn't rise as the strip
  clears.
- On `ToggleToolView` (Ctrl+O / Esc): enter or leave the alternate-screen overlay;
  on leaving, `repaint_conversation` reflows the inline view to catch up.
- On `Notice(text)` (a one-off notice — the empty `!` shell's hint): if a reply is mid-flight,
  `flush_streaming_segment` finalises its current segment first (the same ordering
  trick a tool call uses), then `record_system_message` + an `insert_before` commit
  a `Role::System` notice to scrollback.
- On `Clear` (`/clear`): `App::clear_conversation` already wiped the app state
  (history, streaming buffer, running tool, status, queued backlog). Mid-turn
  the loop also kills the backend — `abandon_inflight` cancels + detaches it and
  swaps in a fresh reply channel, the `Interrupt` dance minus the commits — then
  resets the boundary clocks and `repaint_conversation` reflows the now-blank
  inline view (clears the visible conversation; nothing may stream in afterwards
  — `smoke.sh` Phase 16).
- On `Interrupt` (Esc while a turn is in flight — `docs/input/interrupt.md`):
  `abandon_inflight` cancels the backend, **detaches** its thread (never
  `join()`ing on the loop — joining couples the UI to the thread's worst case:
  the interrupt-lag bug), and **swaps in
  a fresh reply channel** (so any event the dying thread still sends lands on the
  dropped receiver and can't reach the next turn — this is both the old join's
  "thread stopped" guarantee and the old drain, in one). Then `App::interrupt_turn`
  and commit like `StreamDone` does: reseat the viewport to its idle height,
  flush the kept partial, every cancelled call (collapsed, red — a batch's
  running call and each waiting sibling, in order), and the red
  `Conversation interrupted` notice; then settle the held background
  completions and commit the turn's receipt under them — the summary a
  finished turn ends on, over the tally the line last showed (`Hatched for 8s ·
  ≈24.3k tokens`, `docs/input/interrupt.md`).
- **In the tool-output view** every reply event still updates `App` (so the view
  shows tools live), and the commit-to-scrollback steps above still run — the
  lines merely **queue** in `term` (nothing flushes onto the alternate screen).
  The turn-end queue drain runs too, so the open transcript follows the next
  queued turn live. The return's ordinary draw flushes the whole backlog above
  the live region, so nothing an overlay-covered turn produced is lost from
  the terminal (invariant 4).

### Key types

- `Role { User, Assistant, Error, System }` — drives bullet/colour (errors red,
  system notices cyan).
- `Action { None, Submit(String), PasteImage, ToggleToolView, Notice(String),
  Clear, Copy(String), RunShell(String), Interrupt, Quit }` — returned
  by `App::on_key` (`PasteImage` sends the loop to the clipboard for a Ctrl+V
  image — `docs/input/image-paste.md`; `RunShell` carries an idle `!command` to run
  locally — `docs/input/shell-command.md`).
- `View { Conversation, ToolOutput, ResumePicker, ContextDebug, DiffReview,
  AgentCenter }` — the inline conversation or an alternate-screen overlay
  (Ctrl+O, `/resume`, Ctrl+D, `/diff`, `/agents`).
- `SlashCommand { name, description, effect }` + `CommandEffect { Clear, Copy,
  Init, Compact, Resume, Agents, Model, Login, Quit, … }` + the `COMMANDS` registry
  (`/clear`, `/copy`, `/init`, `/compact`, `/resume`, `/agents`, `/model`, `/login`,
  `/quit`, …) — the slash-command palette's data; adding a command is one
  registry entry (+ an effect arm).
- `KeyOnboarding { providers, subscriptions, locals, step, selected, query,
  chosen, chosen_subscription, chosen_local, key_input, device, server, … }` +
  `KeyStep { Method, Subscription, SigninMethod, Device, Provider, Key, Local,
  Server }` + `ProviderChoice` / `SubscriptionChoice` / `LocalChoice` — the open
  inline `/login` flow (`App::key_onboarding`, `None` when closed;
  `docs/llm/llm.md`, `docs/providers/local-models.md`).
- `ResumePicker { sessions, selected, query, cwd, filter, sort, focus }` —
  the open `/resume` picker (`App::resume_picker`, `None` when closed); the
  rows derive on demand (`matches` — filter, query, then the active sort).
  `ResumeFilter { Cwd, All }` / `ResumeSort { Updated, Created }` /
  `ResumeControl { Filter, Sort }` are the toolbar's enums;
  `session::SessionMeta`/`session::SessionSummary` are the file meta and the
  picker-row data (`docs/sessions/resume.md`).
- `CommandMenu { selected }` — the open palette's highlight (`App::command_menu`,
  `None` when closed); the matches are derived from the input on demand.
- `DebugBody { lines, headers, summary }` — one built page of the Ctrl+D
  view: its rows, the row each entry's role chip sits on, and the bottom
  rule's `N messages · ≈tokens` lead (the footer gauge's own estimate,
  `app::message_tokens`). `App::debug_moves` is the queue of pending ←/→
  steps — `PagerMove`s the keys record, with any scroll pressed behind one,
  that the draw replays in order against the page as built
  (`App::resolve_debug_moves`, before the scroll settle; dropped on Tab and
  on a close); the renderer pins the header of the entry
  the window opens inside over its top row (`docs/context/context.md`).
- The Ctrl+D classifier page shows the backend's classifier system prompt
  above its live task context. `ReplySource::classifier_system_prompt` is
  synced into `App` at startup and model switches; the dummy returns `None`.
  The view keeps headings and up to 240 display columns of each opening
  paragraph, with `… +N lines` for omitted detail. Task context remains
  verbatim as the `USER` entry, followed by the shared action-review header
  and a placeholder for the next command or MCP call (`docs/tools/permissions.md`).
- `Message { role, text, timestamp }` — one finished message (the `timestamp` is
  displayed only for **user** messages, in the Ctrl+O transcript).
- `ToolStatus { Running, Ok, Failed }` — a tool's lifecycle (blinking grey while
  it runs — `docs/rendering/tool-pulse.md` — then green/red).
- `ToolCall { name, args, status, output, timestamp, shell, truncated,
  context_output, approval_note }` — one
  tool invocation; `current_tool` while running, then recorded in history
  (stamped when it finishes). `shell` marks a `!` command's headerless exec
  cell, `truncated` a `!` output cut at the in-memory cap (a dim `…` appended
  in the expanded view) — `docs/input/shell-command.md`. `context_output` is the
  **model-facing** result when it differs from the displayed `output` — set
  only by a permission rejection, whose cell is short while the model reads the
  full stop-and-wait instruction with Tab's amend feedback appended; the
  derived context replays it via `ToolCall::context_text()` so a later turn
  carries what was really sent (`docs/tools/permissions.md`). `approval_note` is the
  provenance of a call that ran without a human — the auto mode classifier's
  `Allowed by auto mode classifier`, or the scratchpad's `Allowed in the
  session scratchpad` (`docs/tools/scratchpad.md`) — a
  dim `⎿` row the resolved cell appends, recorded so a `/resume` keeps it
  (`docs/tools/permissions.md`; the quiet resolved MCP cell leaves the row to its
  expanded Ctrl+O form — `docs/extensions/mcp.md`).
- `TokenArrow { Down, Up }` + `TurnStatus { verb, done_verb, rotates_from,
  tokens, arrow, elapsed, thinking }` — the live status of the turn in flight
  (`App::status`; `verb`/`done_verb` are one `StatusVerb`'s two forms, rotated
  together by `set_status_times`);
  the `Duration`s are written by the boundary each frame (one value drives the
  displayed seconds *and* the verb's shimmer phase). See
  `docs/screen/status-indicator.md`.
- `TurnSummary { verb, secs, timestamp }` — the committed `"{verb} for Ns"` turn
  summary recorded at turn end.
- `HistoryItem { Message(Message), Tool(ToolCall), Summary(TurnSummary) }` — one
  ordered history entry; messages, tools, and per-turn summaries share
  `App::history` so they repaint interleaved in order.
- `QueuedTurn { Messages { texts, images }, Shell(String) }` — one typed entry
  in the mid-turn queue (`App::queued`, a `VecDeque` drained one entry per
  turn-end): a follow-up text batch (its Ctrl+V attachments riding along as
  `(placeholder, path)` pairs) dispatched to the model, or a standalone `!`
  command run locally. See `docs/input/queue.md`.
- `StreamError { partial: Option<String>, tools: Vec<ToolCall>, agents, error: String }`
  — what `App::fail_stream` hands the loop to flush after a backend failure (the
  `tools` are every call the error left in flight — the running one and each
  `⎿ Waiting…` sibling — resolved as failed, `InterruptedTurn`'s error-path
  twin).
- `InterruptedTurn { Undone, Kept { partial, tools: Vec<ToolCall>, notice, agents, summary } }`
  — what `App::interrupt_turn` hands the loop to settle an Esc interrupt: the
  rolled-back submission, or what was kept (every call in flight resolved
  `Interrupted by user`; the `INTERRUPT_NOTICE` const is the committed notice
  text).
- `StreamEvent { Chunk(String), ToolStart{name,args}, ToolEnd{output,ok,truncated},
  ThinkingStart, ThinkingChunk(String), ThinkingEnd, Error(String), StreamDone }`
  (in `stream/event.rs`) — what a backend sends to the loop (`ThinkingStart`/`ThinkingEnd`
  drive the live `Thinking for Ns`; the `ThinkingChunk` reasoning deltas between
  them are counted into the token tally and shown by the thinking stream, which
  collapses each phase into a `Thought for …` cell (`docs/rendering/thinking-stream.md`);
  `ToolEnd`'s `truncated`
  flags a `!` output cut at the in-memory cap — a backend tool sends `false`).
- `ReplySource` (trait, `stream/source.rs`) + `DummyAi` (impl, `stream/dummy/`) +
  `CancelToken` (`stream/cancel.rs`) — the
  pluggable backend seam. `spawn(prompt, images, tx, cancel) -> JoinHandle<()>`
  (`images: Vec<PathBuf>` — the Ctrl+V-pasted image paths, codex's typed
  `LocalImage` channel; the dummy only acknowledges the count); a real
  model is a drop-in `ReplySource` (emit `ToolStart`/`ToolEnd` for tool calls) and
  the loop never changes.

## Testing strategy

- `stream`: `dummy_response` deterministic & non-empty; `chunks` concatenates
  back to the original text and yields >1 chunk for multi-word input; `CancelToken`
  latches and is shared across clones; `DummyAi` delivers all chunks then
  `StreamDone`, and sends nothing when pre-cancelled; a custom `ReplySource` can
  report `Error`.
- `stream` (tools): `turn_events` interleaves ≥1 tool call whose `Chunk`s still
  concatenate to the reply, each `ToolStart` immediately resolved by a `ToolEnd`,
  with both a success and a failure; ends with `StreamDone`; `DummyAi` emits the
  tool calls.
- `stream` (thinking): `turn_events` emits exactly one `ThinkingStart`/`ThinkingEnd`
  pair, before the first tool (so tool start/end stay adjacent), with ≥1
  `ThinkingChunk` strictly inside the pair; `DummyAi` emits them.
- `app` (thinking tokens): `push_thinking` grows the tally pointing `↓` (even
  right after a tool's `↑`) without touching the reply buffer; a no-op when idle.
- `app`: typing appends; backspace; idle Enter with text → `Submit` + clears input;
  Ctrl+J / Alt+Enter / Shift+Enter insert a newline (box grows) without submitting
  (`docs/input/shift-enter.md`); Enter on an empty draft → `None`;
  Ctrl+C → `Quit` when idle with an empty composer, and Esc
  too but only on an empty composer with no previous user message to edit
  (otherwise idle Esc arms the Esc-Esc backtrack — `docs/input/backtrack.md` — and
  with a typed draft it is a no-op, codex-style), while
  Esc mid-turn → `Interrupt` (palette-dismiss still wins); Ctrl+C with a
  non-empty input clears the draft instead (closing the palette, leaving a
  streaming turn untouched; from the tool view it still quits), and the next
  Ctrl+C quits;
  `push_chunk`/`finish_stream` transitions; `fail_stream` records partial + error;
  `interrupt_turn` keeps the partial, resolves every call in flight as failed
  (a batch's running call and each waiting sibling, in order), records the
  notice, hands back the turn's receipt for the loop to record under it (its
  estimated share kept apart as `estimated`), and is a no-op when idle.
- `app` (tools & view): `start_tool`/`end_tool` move a tool through running →
  ok/failed and into history; `flush_streaming_segment` records the text before a
  tool and reopens an empty buffer; `finish_stream` records nothing for an empty
  final segment; a turn interleaves text/tool/text in order. Ctrl+O toggles the
  view (even mid-stream, stream keeps running); Esc and `q` close the overlay
  (vs quit in the chat) — except Esc idle with a previous user message, which
  begins the backtrack preview in place (`docs/input/backtrack.md`); the viewer
  scrolls and ignores typing; Home jumps to
  the top and End back to the bottom (re-engaging tail-follow); it opens pinned
  to the bottom and `settle_tool_scroll` tail-follows (scrolling up disengages,
  reaching the bottom re-engages). With an injected stub clock (`set_clock`), every recorded
  message/tool is stamped with the clock's value; with no clock the stamp is empty.
- `app` (status): `begin_stream` opens a `TurnStatus` (the next status verb, 0
  tokens, `↓`); the verb moves on every 30 s, the next turn opens one past the
  last verb shown, and the summary is the past tense of the verb the last frame
  drew; `push_chunk` grows the tally (`↓`); a tool
  *adds* its output to the tally and flips the arrow `↑` without resetting, and
  resuming text flips it back `↓`; `set_status_times` writes the boundary
  durations (no-op when idle); `end_turn` records a `Summary` and clears the status;
  `fail_stream` clears it with no summary; `count_tokens` (→ `tokens::estimate`,
  the vocabulary-free estimate, `docs/context/token-estimate.md`) grows with length.
- `app` (slash palette): `command_query` recognises a bare `/token` (rejecting
  past-a-space/newline and mid-line slashes); `matching_commands` prefix-filters
  case-insensitively; the registry has unique lowercase names. Typing `/` opens
  the palette and filters/clamps the selection; ↑/↓ move, wrapping at the ends
  (`wrap_step` — the shared step of every selection list); Backspace
  past the slash closes it; Esc dismisses (not quits) and is **sticky** within the
  same token (re-entering command mode reopens it); Enter/Tab run the highlighted
  command, returning the right `Action` (`/clear`→`Clear` + history emptied,
  `/copy`→`Copy` with the last assistant text, `/quit`→`Quit`) and consuming
  the input; `/help` is no command (typing it matches nothing); an
  empty-match Enter doesn't submit; with no palette open Enter still submits
  normally.
- `app` (input history): ↑ recalls the newest submission (cursor at the end)
  and steps older, clamping at the oldest; ↓ steps newer and clears past the
  newest; ↓ never *enters* history; a typed draft is never clobbered; editing
  a recall (or an interior cursor) returns the arrows to cursor movement, the
  text edges re-enable recall; submitting restarts browsing at the newest;
  adjacent duplicates collapse; blanks are never recorded; Ctrl+C's cleared
  draft is recallable; a recalled `/token` reopens the palette; `/clear`
  keeps the recall history.
- `app` (Ctrl+R search): `InputHistory::search` lists matches newest-first,
  case-insensitively, duplicates collapsed; Ctrl+R opens Idle with no preview;
  typing previews the newest match and Ctrl+R/↑ / Ctrl+S/↓ step with clamping
  at both ends; Backspace pops the query and recovers from a miss; Ctrl+U
  clears back to Idle; a no-match query restores the draft but stays open;
  Enter accepts only a match (no submit/queue; ↑ browsing seated at it; a
  `/token` reopens the palette) and is swallowed otherwise; Esc/Ctrl+C cancel
  restoring text *and* cursor; Esc mid-turn cancels the search, not the turn;
  Ctrl+O cancels and opens the overlay; opening closes the palette and
  previews never reopen it; the highlight ranges cover the query
  case-insensitively and only while a match previews.
- `ui` (Ctrl+R search): `footer_rows` reserves the slot whenever a search is
  open (session info or not); the search line shows the dim prompt, cyan
  query, bold-cyan accept/cancel hint keys on a match, and a red `no match`;
  `cursor_position` tracks the end of the query on the footer's first row (clamped at
  narrow widths); the previewed match renders the query occurrences reversed
  in the input box; the shortcuts band lists `ctrl+r`.
- `app` (`!` shell): typing `!` first absorbs into the mode (mid-text it's a
  character; an edit creating a leading `!` absorbs too); Backspace/Esc on the
  empty shell composer exit it (Esc never quits from it); the palette and `?`
  band are suppressed in the mode; Ctrl+C records the re-prefixed draft; idle
  Enter → `RunShell(trimmed)` recording `!cmd` (recall re-enters the mode, a
  plain recall clears it, a Ctrl+R search suspends/restores it, accepting a
  `!entry` re-enters it); an empty bang → the help `Notice`, staying in the
  mode; mid-turn Enter queues a standalone `QueuedTurn::Shell` entry (run
  locally at its turn, never merged into a text batch — `docs/input/queue.md`);
  `begin_shell` records
  the `Role::Shell` header and flags the status + tool; `end_turn` returns no
  summary for a shell turn; an interrupt resolves the command failed.
- `ui` (`!` shell): `message_lines(Role::Shell…)` is the dark user-style line
  with a red `! ` bullet, width-padded; a shell tool renders headerless (`⎿`
  lines only, `⎿ Running…` while running, the `+N lines` hint kept);
  `conversation_lines` keeps the cell flush (no spacer after the Shell header);
  shell mode swaps the composer prompt to a red `! `; `footer_rows` reserves
  the slot in the mode without session info; the footer shows a red
  `Shell mode` displacing `{model} · {cwd}`; the cursor stays in the box (not
  the footer); the shortcuts band lists `!`; `tool_header` still omits the
  `()` for an argless backend tool.
- `app` (shortcuts band): `?` toggles it from an empty composer (shift-modified
  too) and types into a non-empty draft; any other key closes it but still
  acts (typing, ↑ recall, `/` palette); Esc only dismisses — no quit idle, no
  interrupt mid-turn (the turn is untouched); `?` is ignored in the tool view.
- `ui` (shortcuts band): `shortcuts_rows` 0 closed / the built line count
  open — the fewest rows whose columns fit the width whole (1×18 at 40, 2×9
  at 50 in the terse wording and at 60 in the full one, 3×6 at 80, 4×5 at
  120, 6×3 at 200), never wider than the terminal, never more rows as it
  widens; `shortcuts_lines` lays the bindings out
  column-major behind the `MENU_INDENT` inset, keys cyan and labels dim, the
  columns sized over every `esc` context state so they hold still as it
  flips, the gutters widening from 2 to 6 with spare width, and a band cut
  by its height ends on `… +N more`; `live_height` grows by the band;
  `render_live` paints it below the box; `cursor_position` stays put when it
  opens.
- `app` (message queue): Enter steers a running model turn, Tab opens a new
  follow-up batch. Both clear the composer and record the draft for ↑ recall.
  Unread steers return as one batch ahead of any follow-ups. `drain_next_batch`
  pops the front entry. Alt+Up pulls the last follow-up into an empty composer
  (text batches newline-joined), then reaches unread steers. A draft blocks it
  (`docs/input/queue.md`).
- `ui` (queued messages): `queued_rows` 0 empty / counts the queue / counts
  wrapped lines (incl. the blank divider between batches) / uncapped (the whole
  backlog shows); `queued_lines` separates each turn-batch with a blank row and
  insets
  every row two columns (the indent outside the dark block) and past it styles
  each message exactly like a user message (`❯` bullet, dark background),
  wrapping long ones; `live_height` grows with the queue; `render_live` draws it
  *above* the box, in its own strip slot independent of the shortcuts band below.
- `stream`/`app`/`ui` (session footer): `DummyAi` reports its `model_name`;
  `App.session` and the branch default unset and their setters store the
  strings; `footer_rows` 0 without session info / `FOOTER_ROWS` with it / 0
  when a band is open, and `footer_lines` as many; `footer_model_line`
  renders `  ◆ {model}` in the accent with its modes and the gauge's bar,
  counts and whole percent pinned right, shedding the counts, then the bar,
  at narrow widths; `footer_workspace_line` renders
  `  ▸ {cwd} ⎇ {branch}` — the `▸` in the link blue and the cwd's name bold
  in it, its folders and the branch dim (`docs/screen/footer.md` *Colour*) —
  with the mode pinned right; `display_cwd` maps home → `~`, under-home →
  `~/sub` (component-wise), else absolute; `live_height` adds the rows;
  `render_live` paints them on the last two rows (idle and mid-stream, never
  with the palette); the cursor stays put when they show.
- `ui`: `wrap_text` (word wrap, hard-break long words, newlines, width 0, **wide
  & zero-width chars**); `message_lines` (bullet on first line, indented
  continuation; user lines carry a dark background padded to the full display
  width; error lines get a red bullet; system notices a cyan one; **assistant
  replies are markdown-rendered** via `assistant_lines` — fenced code blocks
  verbatim (no gutter, no language label) and **syntax-highlighted** (`highlight` +
  `code_content_rows`), ATX headings styled per level with their text
  inline-parsed, lists and quotes in codex's look and spacing,
  `docs/rendering/markdown.md`); `tool_lines`
  (status-coloured bullet header, collapsed peek + `(ctrl+o to expand)` hint,
  width-truncated); `transcript_lines`/`render_tool_view` (full conversation —
  messages interleaved with each tool's complete output, plus the live tail,
  plus the queued backlog's inset rows — status colour, scroll, wrapped in
  codex's pager chrome: the slash-tiled title row via `tool_view_header`, `~`
  filler, the percentage separator via `tool_view_separator`, the dim hint
  rows; the **user** message's **timestamp right-aligned on its
  own line below it** in a dim colour — no stamp on assistant/tool/summary items,
  and **never** any in the inline `conversation_lines`); the
  **status indicator** — `status_line` formats each phase (`(0s)` with the token
  clause dropped at 0; `↓`/`↑` arrows; `Thinking for Ns` only when set; the
  session's spinner, `styled_status_line`'s `Spinner` argument — the default
  `gravity` ball hopping along its braille track, or the comet's white bold
  head with a fading grey tail between dim walls, which steps a frame per
  interval, reverses at the right wall (the tail
  whipping around behind it), and loops; dim metrics but for the purple
  `Thinking for` clause; and a per-char bold shimmering verb resting in the
  page titles' gradient, whose crest lifts its char toward the text colour
  and moves as `elapsed` advances), `summary_lines`
  is one dim bullet-less `"{verb} for
  Ns"` line, `render_live` stacks preview / gap / status / gap in the streaming
  strip, and a committed `Summary` flows through `conversation_lines`/`transcript`
  (stamp-free) like any non-user item; the
  **command palette** — `centered_window_rows` keeps the
  selection centered within its row budget and entry cap, `menu_rows` reserves
  the band (0 closed, at most five commands and their counter, never past
  `MENU_MAX_ROWS` at any width, 1 for no matches), `command_menu_lines` lists
  the matches in aligned columns over the dim `(n/total)` counter (following
  the highlight and counting the query's matches, left out where the width
  cannot hold it whole) and
  **marks the selected row with the `→` marker and lights it whole in one cyan
  colour** (name and description alike, vs dimmed grey; an inset placeholder
  when empty), and `render_live` draws
  it below the box with the cursor unmoved; the
  growing-input geometry — `live_height` grows a row per wrapped line, adds the
  preview + gap + status + gap strip only while streaming, the palette band
  below the box, and the session footer on the last two rows, and clamps to the
  screen; `render_live` grows the box, scrolls the input to
  keep the end visible, stacks the streaming preview (or a running tool's grey
  header), a blank gap, the status line, then another blank gap above the box, and
  shows no strip when
  idle; `cursor_position` follows
  the last wrapped row, stays put when the palette opens, and sits on the
  prompt row mid-stream too — the streaming strip and queue above the box are
  part of its layout, so the always-visible cursor never lands on a strip
  row; and
  `repin` keeps the box top-anchored (scrolling up only on overflow, clearing rows
  on shrink) — an inline modal (a permission prompt, `region_is_modal`) grows by
  the same rule, its one-way scrolls noted for the close's purge rebuild
  (`docs/tools/permissions.md`); `restore_cursor_row` lands the exit cursor just below the box (no
  blank gap on quit when the box is near the top); the `BULLET_WIDTH`
  single-source-of-truth invariants; and `stable_commit`/`final_commit` proven to
  reconstruct a whole streamed reply with no gaps or duplicates, and to clamp
  safely under a mid-stream resize.
- `session` (`/resume`): every role/tool/summary round-trips through
  `parse_session` (multiline + quoted + unicode text; the summary verb
  restored to its `STATUS_VERBS` past tense, a retired verb's past tense or
  legacy static, unknown verbs falling back to `Done`);
  malformed, blank, unknown-type, and unknown-role lines skip without failing
  the file; no meta line parses to `None`; `preview_of` finds the first
  user/shell message (flattened, `! ` for shell) and `None` without one;
  `relative_age` keeps one unit per bucket and `relative_age_long` spells
  them out; `recent_lines` keeps the newest message lines oldest first,
  marking where each message begins and stepping over a mid-file read's
  first fragment; `rollout_rel_path` pads and dashes the stamp. See
  `docs/sessions/resume.md`.
- `app` (`/resume` picker): the palette runs `/resume` to `OpenResumePicker`
  idle and the red busy notice mid-turn; opening disarms a primed backtrack
  and seats the defaults (filter `Cwd`, sort `Updated`, focus `Filter`);
  ↑/↓ and Ctrl+P/Ctrl+N move wrapping at the ends,
  PageUp/PageDown/Home/End jump with clamping; typing filters
  (case-insensitive, over the preview, id, branch and cwd) and reseats the
  selection, Backspace pops, a paste joins the query flattened, Esc clears
  the query first — keeping the session it had highlighted — and closes
  second,
  Ctrl+C closes (never quits), Ctrl+O switches the rows between two lines
  and one (asking for the density to be saved), Ctrl+E expands the
  highlighted session and asks for its latest messages — one read out at a
  time, an answer for anything but that read dropped; the `Cwd` filter hides other
  directories until → steps on, inside a checkout to `Repo` (the sessions
  that recorded this repository, from any directory or worktree, and older
  ones from under the checkout), then `All`; Tab/BackTab swap the toolbar
  focus and ←/→ step the focused control (`Created` re-orders by the start stamp),
  reseating the selection; Enter yields `ResumeSession` with the selected
  *filtered* row's path (nothing on an empty list); `load_session` installs
  the history, returns to the conversation, and wipes dead-turn leftovers.
- `ui` (`/resume` picker): the page title, toolbar, search and list rows
  with their gaps; the search placeholder vs the `Search: {query}` echo; the
  toolbar's chips following the toggles and the focus — `Repo` only inside
  a checkout — compact at narrow widths, the focused control alone at the
  narrowest; two-line rows — the
  title over the active sort key's age, the directory under `All` (folded
  to `~`, front-cut in its column) and the branch — with both lines of the
  selected row on the `resume_selected_bg()` tint; the rule's
  ` n / total · pct% `; the three empty states; the centered window with
  its overflow rows; the hint rows, the Esc hint saying what Esc will do;
  the one-line dense rows; the expanded row — its dated details and latest
  messages, its states, and its oldest lines given up on a short list.
- `/agents`: `app::tests::agent_center` covers keys, selection and action
  guards; `ui::tests::agent_center_view` covers layout. Smoke Phase 193
  covers the alternate-screen picker, 196 the saved-file fallback and
  197–202 shared chats, commands, `/clear`, context, images and input limits
  (`docs/agents/agent-center.md`).
- The session lock (`docs/sessions/session-lock.md`):
  - `tui::session_lock`: a second hold is refused until the first lets go;
    the lock file is hidden; a rewrite keeps the conversation held.
  - `tui::recorder`: a conversation is held from its first record and let go
    at `/clear` or once a quit's last record is written; a read-only one is
    never written; a fork is recorded apart.
  - `app::tests::open_elsewhere`: the notice owns every key.
  - `ui::tests::open_elsewhere_view`: the page, its flush-right retry and its
    shed ladder; it never flows.
  - `tests/headless.rs`: `-p` refuses a held conversation.
  - Smoke Phase 180: two instances on one conversation.

## The custom inline viewport (`term.rs`)

ratatui's `Viewport::Inline(h)` fixes `h` at startup — the field is private and
`Terminal::resize` reuses the stored height, so the live region cannot grow. To
get a **dynamic, content-anchored** live region we drop ratatui's `Terminal` and
own a tiny viewport over a `CrosstermBackend` (`term::InlineViewport`), reusing
the backend's cell→ANSI `draw`, `append_lines` (scroll-up-into-scrollback),
`clear`, and cursor ops:

- `insert_before(lines)` — commit finished lines into real scrollback above the
  viewport. A direct port of ratatui's portable (no-`scrolling-regions`)
  `insert_before` scroll math: it pushes the viewport *down* while there's room
  and scrolls only once the screen is full, including the tmux-safe "don't
  full-clear then scroll" ordering.
- `draw(height, render, cursor)` — repaint the live region at its new `height`,
  keeping its **top anchored** so it grows *downward* in place. It scrolls the
  screen up (via `append_lines`, oldest chat into scrollback) only when the box
  would overflow the bottom, and blanks the rows a shrink vacates just below it.
  The decision (`scroll_up` / new `top` / `clear_below`) comes from the pure
  `ui::repin` helper; the cursor is placed from the final viewport. The region
  buffer is kept in `prev` and, when the geometry didn't move (no scroll, no
  vacated rows, same rect), only the cells that **changed** since the last draw are
  emitted (`Buffer::diff`) — so a keystroke ships a couple of cells (~35 bytes),
  not the whole region (~700 bytes). `prev` is invalidated (full repaint next) by
  anything that moves the screen under it: `insert_before`, `reflow`, the overlay,
  a resize. This is what keeps typing crisp on latency-bound terminals. The whole
  frame (prepare + cells + cursor, factored into `paint_frame`) is bracketed in a
  **synchronized update** (`BeginSynchronizedUpdate`/`EndSynchronizedUpdate`, DEC
  mode 2026), so the terminal swaps it in atomically and a fast keystroke burst
  never shows a half-painted frame or the cursor mid-flight — the same trick codex
  wraps its draws in (terminals without 2026 ignore the markers). `draw_overlay`
  brackets its full-screen paint the same way.
- Every full-cell paint — `insert_before`'s scrollback writes and `reflow`
  (`draw_lines`), `draw`'s live-region blit, `draw_overlay`'s alt-screen frames
  — goes through **`visible_cells`**, the pure emitter that skips the cells
  **shadowed by a wide glyph** (the blank continuation cells the buffer resets
  behind an emoji/CJK cluster). Emitting those sequentially printed their `" "`
  one column *past* the glyph — the terminal's cursor had already advanced the
  glyph's full width — shifting the rest of the row right by one per wide glyph:
  every `│` seam misaligned, and a full-width table row pushed past the terminal
  edge wrapped, "cutting" the grid whenever a cell held an emoji. (ratatui's own
  `Terminal` never emits them: `Buffer::diff` skips shadowed cells, so the
  hand-rolled full paints must too.) With the skip the backend's position check
  issues an absolute `MoveTo` across the gap, so the next glyph lands on its true
  column no matter how wide the terminal drew the cluster. All **three** paints
  matter: covering only `draw_lines`/`blit` left the Ctrl+O transcript tearing on
  its own. One targeted exception, ported from `Buffer::diff`'s VS16 workaround:
  for an emoji **presentation sequence** (`…U+FE0F`) the shadow cells are emitted
  *first*, scrubbing stale content the glyph may not cover on terminals that draw
  it narrow, then the glyph last so it lands whole on the ones that draw it wide.
  `visible_cells` is one of `term.rs`'s pure, unit-tested corners (the emission
  order is asserted directly); the end-to-end rendering is smoke-covered
  (Phase 41, inline pane *and* overlay). See `docs/rendering/table-streaming.md`
  (*Wide glyphs*).
- `set_view_height(height)` — reseat the tracked viewport height *without*
  redrawing. `insert_before` reserves `view.height` rows *below* the lines it
  commits (to keep the box on screen), and the streaming strip (preview + gap +
  status + gap) inflates that height while a reply streams. So at `StreamDone`/`Error`
  `main` calls this first to drop the strip's rows, letting the final commit (the
  reply's last line, then the `Done for Ns` summary) replace them in place —
  otherwise `insert_before` over-scrolls and the box rises off the bottom (see
  *Known limitations*).
- `enter_overlay` / `draw_overlay` / `exit_overlay` — Ctrl+O, Ctrl+D, `/resume`,
  `/diff` and `/agents`. `enter_overlay` switches to the **alternate screen**
  (the inline conversation and its real scrollback stay untouched);
  `draw_overlay` paints the view's full-screen buffer
  and **never flushes the pending queue**, so commits made while the overlay is
  up simply wait; `exit_overlay` switches back, after which one ordinary draw
  flushes that backlog above the live region and repaints the box — the return
  costs O(what happened), keeps the terminal's own scrollback, and loses
  nothing however much streamed or finished under the overlay (a normal return
  *and* a quit-from-overlay both take it; a history-window rebuild here could
  re-emit at most one screenful, which silently dropped the rest of an
  overlay-covered turn — the scrollback-hole bug, `smoke.sh` Phases 81/82).
  A **resize under the overlay** requires a full `reflow` (the queued lines
  use the old width), as does returning to an agent view or switching
  transcripts.
- `reflow` rebuilds the inline view from a re-wrapped `tail` (after a resize,
  `/clear`, or a history rewind — a backtrack, a `/resume` load, an
  interrupt-undo). It **purges the scrollback and clears the whole visible
  screen** up front — a port of codex's
  `clear_scrollback_and_visible_screen_ansi`, one ANSI write of `ESC[r ESC[0m
  ESC[H ESC[2J ESC[3J ESC[H` (reset scroll region + SGR, home, clear screen with
  ED2, purge scrollback with **ED3**, home). Because the purge drops scrollback,
  the caller repaints the **whole** history (bounded by `RESIZE_REFLOW_MAX_ROWS`,
  ~10k rows, mirroring codex's per-terminal resize-reflow cap) and `write_above`
  scrolls the overflow back into the now-empty scrollback. Two things this buys,
  both matching codex: `/clear` genuinely wipes scrollback (scrolling up after it
  shows nothing, not the old chat — a bare `ED2` left it there), and a resize
  can't leave the emulator's *own* reflowed copy of the old rows on screen — the
  TUI-text duplication an in-place overwrite showed on a width change
  (`smoke.sh` Phases 16 and 17).

`term.rs` is, like `src/tui/`, an I/O boundary verified via `scripts/smoke.sh`
rather than unit tests; all the geometry it consumes is pure and tested in `ui`,
and its own pure corners — the `visible_cells` wide-glyph emitter, the
`keyboard_enhancement_disabled` predicate, the anchored block's bookkeeping
(`term::anchor`) — are unit-tested in place.

One block of committed rows is repainted after it is written: the startup
banner, **while the conversation under it is empty**, so its mascot can
blink (`docs/screen/mascot-animation.md`). It is not an exception to "scrollback is
immutable" so much as its fine print: a row above the live region is a
screen row until a scroll carries it off the top, and the viewport repaints
the banner only while every one of its rows is still on screen
(`InlineViewport::anchor_above`), putting it back to the rows it was
committed as before anything scrolls. What reaches scrollback is always the
banner standing still.

### The smoke suite defines its own environment

`scripts/smoke.sh` is a runner over one file per phase (`scripts/smoke/phases/
NNN-slug.sh`, each a self-contained scenario sourcing `scripts/smoke/lib.sh`),
executed on a pool of parallel workers with a log per phase — the layout, the
vocabulary and the phase contract are `docs/testing/smoke.md`. What makes running them
at once *correct* is that the fixture is **per phase**: `smoke_begin` gives each
its own tmux server, config home, skills/agents roots and temp tree, torn down
together at exit, so no phase can see or leave behind another's state.

The suite asserts on rendered bytes, so what it *inherits* is part of its
fixture. It therefore **states the environment rather than borrowing it**, in
two places that have to agree (both now applied by every phase for itself, so
a phase run on its own is as hermetic as one run by the suite):

- **The variables.** The script unsets every `*_API_KEY`, `ALTER_ZERO_*`
  and `GIT_*` variable (so even `git -C` can't use a caller's index or worktree),
  `OLLAMA_HOST`, `LMSTUDIO_HOST` and `LM_API_TOKEN`, `NO_COLOR`, `DISPLAY`/`WAYLAND_DISPLAY`/`XAUTHORITY`, and
  herdr's four `HERDR_*` pane variables (run from a herdr pane, every phase
  would report its turns to the developer's real multiplexer —
  `docs/cli/herdr.md`) before its first launch, then spells out per launch the ones
  it wants —
  exporting five switches off for every phase besides (`ALTER_ZERO_TELEMETRY`,
  `ALTER_ZERO_UPDATE_CHECK`, `ALTER_ZERO_TIPS`, whose row under a turn's
  status line would otherwise land in every strip a phase holds past three
  seconds, `ALTER_ZERO_MASCOT_ANIMATION`, whose blinks would put whatever
  pose the lot fell on in a capture of a fresh screen, and
  `ALTER_ZERO_THREAD_TITLE`, whose title on the box's top rule would change
  the composer row of every phase that sends a message —
  `docs/screen/thread-title.md`; the phases that test each feature turn it
  back on for themselves). Each
  is load-bearing: a resolvable key reaches a live provider instead of the
  dummy; `NO_COLOR` makes crossterm emit no SGR at all, so every colour
  assertion (the `/theme` banner accent, the focused shell indicator, the
  pulsing tool bullet, the `--help` heading) fails while saying nothing about
  the app; and a reachable display makes `clipboard::copy_to_clipboard` succeed
  natively, so the suite would put a demo reply and a donation address on the
  developer's real clipboard on its way past. An SSH login's variables and
  GNU screen's `STY` are unset for the same reason: they change the route a
  copy takes (`docs/slash-commands/copy.md`), and the phases that play either set them on
  their own launches.
- **The tmux server.** A pane inherits the *server's* environment, and a server
  keeps whatever the shell that first started it had, so unsetting a variable
  reaches a pane only when the phase is what started the server. Each phase
  runs its own on a private socket — a one-line shell function routing every
  `tmux` call through `-S $SMOKE_TMP/tmux.sock`, the whole tree taken down
  with the phase (by path rather than `-L {name}`, since `kill-server` leaves
  the socket file behind and a named one would litter tmux's shared directory
  once per run). That also keeps a phase's `set-clipboard on` and its
  `delete-buffer` sweep off the developer's own sessions and off every other
  phase's, and `INT`/`TERM` funnel into an ordinary exit so a Ctrl+C still
  reaches the cleanup. `DISPLAY` needs the unset as well as the private
  socket: tmux's `update-environment` re-imports it from the client into
  every new session.

The same rule holds for *time*: a fixture asserts on a state that stays put
until it is read. Where the state is genuinely transient — the running command's
`+N lines (Ns)` tail footer exists for ~95ms, between the output overflowing the
peek window and the call resolving — the phase records the pane's raw byte
stream with `pipe-pane` and greps the recording, rather than sampling
`capture-pane` on a cadence that is wider than the window and misses it perhaps
one run in ten (Phase 39; Phases 15, 34, 87, 94, 107b and 113 read the raw
stream for their own reasons).

## Known limitations (v1 — iterate later)

- The box is content-anchored, so when it grows past the screen bottom the chat
  scrolls into the terminal's real scrollback; shrinking it again can't pull that
  chat back (terminals can't reverse-scroll their own scrollback), so after a
  grow-past-bottom-then-shrink the box stays where it scrolled to with blank rows
  below. Normal short messages never hit this.
- **Streaming strip collapse.** The streaming strip (preview + gap + status + gap)
  is drawn *above* the box, so it grows the live region *upward*. When a reply finishes,
  that strip's rows are handed back to scrollback as the committed final line +
  spacer + the `Done for Ns` summary, and the box must stay put. The fix is to reseat the viewport to its idle height
  (`term.set_view_height`) *before* the final `insert_before`, so the commit reserves
  only the idle box below it; without it the strip-still-counted height makes
  `insert_before` over-scroll and the box rises off the bottom, leaving blank rows
  beneath. Covered by `scripts/smoke.sh` Phase 5 (a short terminal where one
  exchange overflows the screen, asserting no blank rows below the settled box).
- On resize the on-screen chat is repainted (any dimension — a width change
  re-wraps, a height change reseats the box; `smoke.sh` Phase 17), but lines
  already in the terminal's own scrollback keep their original wrapping (so
  after resizing a long chat, boundary messages can appear twice — once
  old-width above, once new-width below; codex shares this edge — terminal
  scrollback can't be rewritten, only re-emitted below). Guarded against panics
  at every size by `ui::tests::render_pipeline_survives_extreme_terminal_sizes`.
- Resizing *mid-stream* recovers by re-committing the in-progress reply, but the
  partial reply's already-committed lines are absent from the rebuilt screen until
  the next chunk re-commits them (the reflow frame itself is atomic — the box never
  flashes; the reply text just lands a beat later).
- Returning from the tool-output view repaints the inline conversation from
  `history` (the same path as a resize), so it shares the same edge: anything that
  had already scrolled into the terminal's own scrollback before the overlay
  opened keeps its old position, and a reply segment that was *partially* committed
  when the overlay opened is re-committed on return a chunk later (no data loss).
- Terminal sessions (every `bash` call, `docs/tools/bash-tools.md`) decide *waiting for input* first
  by asking Linux's `/proc` what the session's processes are blocked in (a
  `read` on the terminal is waiting, as is a `splice` from it whose wait
  channel identifies a terminal read; a splice waiting for pipe capacity
  is work, and a hidden or unrecognised wait channel stays uncertain;
  a tree all at work is busy — a `poll` or
  `select` over no descriptors being a sleep — and one waiting only in epoll
  sets, or `poll` and `select` sets read out of its memory, that hold nothing
  on the terminal, a network client or an event loop between timers, asks
  nothing, and a wait on no terminal in a process whose descendant's CPU grew
  since the last probe is at work — cargo polling a compiling rustc — as is a
  relay's, while a wait on a terminal never is, so a shell or a REPL at its
  prompt over a busy child is still at its prompt), then by the terminal's
  own mode for a
  password prompt — a line read with echo off, which `sudo` shows even though
  its root process hides from `/proc`, named in the frame and never used to
  mask what is typed — and where the probe is blind — a process run as
  another user (`sudo` and what it runs), a `poll` or `select` wait over
  descriptors or an epoll set holding the terminal, no `/proc` — by
  heuristics: a cursor left mid-line, hidden or visible, the alternate screen
  of a program that took the terminal out of line mode (a display that never does,
  `gh run watch`, takes no keys), or a terminal read key by key (raw input
  with output processing still on, which a relay such as sudo's own pty does
  not leave),
  each after half a second of quiet (three for a pure wait that saw the line
  appear), never on a line redrawn in place like a progress bar. A hidden
  cursor is rejected as a line prompt only with additional display evidence:
  a rewrite above the end of live output (explicitly erased tails do not
  extend it), or a numeric percentage at the cursor with a progress bar or
  transfer cue — including pacman's first 0% frame. Hidden menus and
  questions can still ask; a menu merely parking its cursor above choices
  is not a rewrite. The same progress check keeps launches and input calls
  waiting past their silence cutoff, until exit, another input signal or
  their budget. A stale display can therefore hold that whole budget.
  Kernel-observed reads, password mode, key-reading
  programs and interactive alternate screens remain independent signals.
  So, there, a
  program that prints its question, a newline, and then waits in line mode
  reports `Running` rather than `waiting for input` (its output still shows
  the question), and a busy command that leaves a line open (`Reading package
  lists... `) can read as a prompt for a moment; a
  password prompt that echoes `*` per key, or one behind a relay, is not
  named as one. A wait
  counts what the model has not yet seen, so a question asked between two
  calls ends the next wait; and the call that submits a password waits up to
  10 s for the program's answer, so a command that runs on silently once let
  in holds that call longer than the usual 2 s. Line breaks and terminal
  controls alone do not revive the old prompt or the echo-off password
  signal while that answer is pending; visible text (even a retry printing
  the same prompt) or a terminal read seen by the probe does. A supported
  Node REPL identified in Linux's terminal foreground group also holds one
  submitted line beyond its own echo and ordinary newline-terminated logs,
  until a matching prompt, continuation, editor entry or visible screen
  takeover appears. Raw mode during a top-level `await` does not stand for
  its next prompt. The explicit runtime-option set includes numeric
  memory/stack values, GC/JIT booleans and underscore aliases in native
  option names; operands stay unchanged. Known compiler entry paths retain
  direct matching. Other `ts-node`/`tsx` launcher aliases resolve through
  symlinks using the process's cwd for relative paths; a resolution failure
  declines an alias without disabling direct matching. Relative aliases
  can lose recognition after a cwd change. Unknown options, application
  modes and ordinary scripts do not qualify. Unrecognised invocations, unreadable processes and
  relays retain the ordinary rules; prompt-shaped output remains
  ambiguous, and a silent asynchronous stdin listener can report `Running`
  because its kernel-visible wait also fits a pending promise. Visible
  nested questions and actual terminal reads still count. See
  `docs/tools/interactive-shell.md` *Limits*.
- Tool output shown inline is always collapsed to a one-line peek; the only way to
  read it in full is the Ctrl+O conversation view, which shows the whole transcript
  with every tool expanded (by design — keeps the inline chat compact). Reads,
  searches and shell commands go further by default and fold into one line per
  run (`docs/tools/tool-groups.md`); an agent's session view keeps a cell per call.
- The slash-command palette only matches a **bare** `/token` (a leading slash, no
  whitespace); there's no argument parsing yet. Adding a command is a one-line
  `COMMANDS` entry plus an effect arm in `run_selected_command`. Esc's
  dismissal reopens on the next keystroke only if you leave and re-enter
  command mode. There is no `/help`: the palette itself lists every command
  and what it does. A notice committed mid-stream (the empty `!` shell's hint)
  finalises the reply's current segment first (so the notice never splits the
  reply), the same ordering rule tool calls use.
- Timestamps are shown **only** in the Ctrl+O transcript, and only for the
  **user's** messages (12-hour `hh:mm AM/PM`, no seconds, right-aligned below the
  message); assistant/tool/summary items record a stamp but never display it. The
  inline conversation has none, and there is no per-token/relative time. See
  `docs/rendering/timestamps.md`.
- The status indicator's token counts are an app-side **estimate** between usage
  frames (vocabulary-free, `docs/context/token-estimate.md`); each round's usage frame
  snaps the tally to the provider's own count, and the dummy reports none. The
  context gauge's estimated share is calibrated by those frames, so it is only
  as good as the estimate before the second one. The status verbs walk deterministically (a cursor moved
  every 30 s of a turn and at each turn start), not at random, and the summary
  is the past tense of the verb the line wore. See `docs/screen/status-indicator.md`.
- `!` shell commands (`docs/input/shell-command.md`) run under `sh -c` with **no
  sandbox** and no timeout (codex caps at 1 hour); stdout and stderr are
  concatenated, not interleaved; the interrupt notice is the shared
  `Conversation interrupted…` text. (Mid-turn `!command`s are no longer a
  limitation: they queue as standalone `QueuedTurn::Shell` entries and run
  locally when their turn comes — codex parity, `docs/input/queue.md`.)
- The `@` file picker (`docs/input/file-search.md`) walks the cwd **afresh per
  query** (bounded by `FILE_INDEX_CAP` — 10,000 entries, breadth-first, so a
  bigger tree loses its deepest entries, the counter's `+` saying so —
  requests coalesced), so files created
  mid-session appear as soon as the query next changes — though a picker
  sitting open on an *unchanged* query won't refresh until an edit re-dispatches
  it. It offers every match the walk found, but the cap is breadth-first, so in
  a tree of more than ten thousand entries the deepest are never offered at
  all; the walk is **dependency-free** — it skips hidden entries and a
  small denylist (`target`, `node_modules`) but does **not** parse `.gitignore`
  (codex uses the `ignore` crate + nucleo). Fuzzy ranking is a hand-rolled
  subsequence scorer, not nucleo. The selected path is inserted as plain text
  (no tool/skill mentions, no image attachment, no on-the-wire encoding). Moving
  the cursor out of an `@token` leaves the band open until the next edit (it
  re-derives on edits only, like the palette).
- `/resume` (`docs/sessions/resume.md`) has no pagination, sort/filter toolbar, density
  toggle, or per-row transcript preview (the scan is capped and loaded whole
  at open, always mtime-descending, always dense rows); no `/resume <id>`
  args or CLI subcommands; and no cwd prompt on a cross-directory resume.
- No markdown rendering or scrollback nav keys (YAGNI).
- **Telemetry** (`docs/distribution/telemetry.md`) counts *installs whose ping reached the
  collector*: a launch with no network is uncounted until a later launch that
  day gets through, a config home shared by two machines counts once, and a
  deleted `telemetry.json` counts as a new install. The country is the edge's
  lookup on the connection — a VPN's exit, not the desk — and a self-hosted
  collector without such a lookup records `ZZ`. The default endpoint is a
  constant that must match the deployed worker's URL, so a renamed worker or
  a fork pings nothing until `telemetry::DEFAULT_ENDPOINT` is changed.
