# The session-context footer under the input box

Port of openai/codex's footer **status line**, grown to two rows pinned
directly below the input box's bottom rule, giving ambient session context —

```
──────────────────────────────────────── Ping google.com 50 times in background ─
❯
─────────────────────────────────────────────────────────────────────────────────
  ◆ gpt-6.1-terra low fast (chatgpt-codex) · 1 shell      ▰▱▱▱▱▱▱▱ 4.8k/475k (1%)
  ▸ ~/Codes/rust/alter-zero ⎇ feat/two-row-footer                       ⏵⏵ master
```

— the **model row**, behind its `◆`, names what the session talks to: the
model, its thinking mode and speed tier, the provider serving it, the running
background shells, and pinned flush at its **right edge** the **context
gauge**, a bar of how full the window is beside the counts and the percent. The **workspace row** under
it, behind its `▸`, names where the work happens: the working directory, the
git branch checked out there, the current goal's status and the session's
**permission mode** pinned under the gauge (`auto` until a project saves another, the posture
Shift+Tab cycles — `docs/tools/permissions.md`; hidden when permissions are
disabled), behind `⏵⏵`. The right column pairs the two states a glance looks
for: how full, and how much runs unasked. See `docs/architecture/design.md`
for where this sits in the runtime model.

## What codex does (findings)

Codex's bottom pane reserves a footer row under the composer
(`bottom_pane/footer.rs`). It multiplexes many things through it (quit
reminders, the `?` shortcut overlay, queue hints); the piece we port is the
**passive status line** — "the configurable contextual row built from
`/statusline` items such as model, git branch, and context usage":

- **Default content** (`chatwidget.rs`):
  `DEFAULT_STATUS_LINE_ITEMS = ["model-with-reasoning", "current-dir"]` —
  exactly a model name and a cwd.
- **Assembly** (`bottom_pane/status_line_style.rs::status_line_from_segments`):
  segments joined by a **dim ` · ` separator**; with theme colours disabled
  every segment is plain `Style::default().dim()` (with them enabled, items get
  accent colours — cyan model, green path, magenta branch).
- **Branch**: the `git-branch` item is the bare branch name, looked up off
  the render path (`git branch --show-current`) and left out on a detached
  `HEAD`.
- **Context**: the context items are words (`Context 73% left`), no bar.
- **Cwd format** (`status/helpers.rs::format_directory_display`): relativized
  to home — `~` for home itself, `~/rel` under home, the absolute path
  otherwise.
- **Layout**: one row with a two-column indent (`FOOTER_INDENT_COLS = 2`, via
  `prefix_lines`), the assembled line ellipsis-truncated when it overflows
  the width (`truncate_line_with_ellipsis_if_overflow`).
- **Yielding** (`footer.rs::shows_passive_footer_line`): the status line gives
  the row up to instructional content — the command popup, the `?` shortcut
  overlay, quit/Esc reminders, and (with a draft while a task runs) the
  queue hint.

## What we build

Two always-on context rows in the live region, **below the box, below where
the band opens** — present from startup, while idle *and* while a turn
streams — that yield to any open band: the palette, the `?` shortcuts band,
the `@` file picker or the `$` skills (our equivalents of codex's popups and
shortcut overlay). Five occupants **take the model row's place** instead,
codex's footer-mode multiplexing, and leave the workspace row under them:
the Ctrl+R `reverse-i-search: {query}` line (`docs/input/history-search.md`),
the `!` shell mode's red `Shell mode` hint (`docs/input/shell-command.md`),
the primed backtrack's `esc again to edit previous message`
(`docs/input/backtrack.md`), the roster selection's hints
(`docs/agents/agent-tool.md`) and the goal editor's save, newline and
cancel hint (`docs/slash-commands/goal.md`). Opening one never changes the region's
height, and the cwd a `!` command runs in stays in sight under its hint.

Why two rows: the one-row chain — model, modes, cwd, gauge, shell count, and
the mode at its right edge — ate itself as it grew, and on an ordinary
terminal the gauge and the path were what the `…` cut first. Split by what
each half describes, each row has the room its facts need, and the two
things pinned right line up as one column.

### State (`app/`, `stream/`)

- `SessionInfo { model, provider, cwd }` and `App.session:
  Option<SessionInfo>` — display-ready strings, injected **at the I/O
  boundary** via `App::set_session_info(model, cwd)` (the `set_clock` pattern:
  the boundary does the env reads, the pure core only sees strings). Unset —
  the unit-test default — means no footer, so geometry tests without session
  info are unaffected.
- `App::set_model_provider(provider)` — the id of the provider serving the
  model (*The provider*), injected beside it; `None` for the offline demo. A
  new `set_session_info` drops it, so a model is never shown as the last
  one's provider's.
- `App::set_git_branch` / `App::git_branch` — the branch checked out in the
  working directory, injected the same way (*The branch* below); `None`
  outside a checkout, on a detached `HEAD`, and in unit tests.
- `stream::ReplySource::model_name() -> String` — the footer names whatever
  backend is plugged in, so swapping in a real model updates it for free (a
  real backend returns its real model id). `DummyAi` reports
  `"dummy_model_name"`.

### Geometry (`ui/footer.rs`, `ui/layout.rs`)

- `footer_rows(app, band_rows) -> u16` — `FOOTER_ROWS` (2) when session info
  is set **and** no band is open (`band_rows == 0` — every band displaces both
  rows), else `0`; an occupant adds one row of its own only where there is no
  session info (`1`, or `2` beside the workspace row) — it holds the slot
  **even with no session info**, and no band can be open beside one. The
  single place the band-replaces-footer swap is decided: `live_height` adds
  it, `render_live` and `cursor_position` pass it, so reserve and paint can't
  drift.
- `footer_lines(app, width) -> Vec<Line>` — the slot's rows, top to bottom,
  as many as `footer_rows` reserves: the occupant's line or the model row,
  then the workspace row. `render_live` paints exactly these.
- `footer_model_line(app, width)` and `footer_workspace_line(app, width)` —
  each `FOOTER_INDENT` (two spaces, codex's `FOOTER_INDENT_COLS`), the row's
  mark (*The marks*), a left chain, and what it pins flush at the right edge
  with at least `FOOTER_EDGE_GAP` columns between them. The mark's columns,
  the pinned segment's and the gap come off the chain's budget up front, so
  a narrow row cuts the left content and never the mark or what is pinned; a
  row too narrow for even that is cut with a `…` (`wrap::clamp_spans`) and
  is never wider than the terminal.
- `display_cwd(path, home) -> String` — codex's `format_directory_display`
  relativization: `~` for home itself, `~/sub` under home, the absolute path
  otherwise (or when no home is known). Pure — the boundary passes the cwd
  and `$HOME`.
- `live_height`/`live_layout`/`input_box` take `footer_rows`; the layout's
  footer area sits at the very bottom, so the box's top — and the cursor —
  stay put whether or not the footer (or the band that replaces it) shows. A
  Ctrl+R search seats the cursor on the slot's first row.

### The marks

Each row opens on a mark, one space before its first name, the way a
transcript cell opens on its `●`: `FOOTER_MODEL_MARK` (`◆`) before the
model, `FOOTER_CWD_MARK` (`▸`) before the cwd. The rows hold two kinds of
fact — what the session talks to, where the work happens — and the marks
tell them apart before a name is read, as ` ⎇ ` says a branch follows and
`⏵⏵` a mode.

- Each mark wears the colour of the name it leads: `◆` the model's accent,
  `▸` the blue of the cwd's name, without its bold (*Colour*).
- A mark is never shed or cut. Its two columns count toward the room the
  gauge's form is chosen in, so a narrow row sheds the gauge's clauses and
  then cuts the names behind the mark (`◆ dummy_mod…`,
  `▸ …alter-zero ⎇ main`), never the mark.
- Both are one column in `wrap::cols`. `◆` is East Asian *ambiguous* width,
  like the cells' `●`, so a terminal that draws ambiguous glyphs wide draws
  both wide alike; `▸` is narrow everywhere.
- The marks belong to the session's rows: an occupant that takes the model
  row (the Ctrl+R search line, the `!` shell hint, the Esc-Esc hint, the
  roster's hints, the goal editor's hint) keeps its own lead.

### The model row

`◆ {model} {mode} {tier} ({provider}) · {n} shell(s) · {n} MCP task(s)` on the
left — a full row reads `◆ gpt-6.1-terra high fast (chatgpt-codex) · 1 shell`
— and the gauge at the right edge:

- The **thinking mode** follows the model's name on a reasoning-capable
  model (Ctrl+T cycles it, `docs/llm/reasoning.md`), and a selected **speed
  tier** follows the mode — `gpt-5.5 medium fast`, `gpt-5.6-sol ultrafast` —
  wearing whatever name the tier has that its command selected (`/fast`,
  `/ultrafast`, `docs/llm/fast-mode.md`); standard shows nothing. A tier being
  refused for now reads `fast paused`, dim, until requests go at it again. In
  persistent mode `persistent` stands in the thinking mode's place, since the
  request then carries no level (`docs/llm/persistent-mode.md`). An agent's
  session view has the level that agent runs at, which is neither that mode nor
  a ChatGPT model's `ultra` (`docs/llm/ultra.md`).
- The **provider** serving the model closes what the row says of it, dim in
  parentheses (*The provider*).
- The running **background shell** count, ` · 1 shell` (`docs/tools/background.md`),
  is the row's one **focusable** segment: ↓ from an idle composer lights it
  on the palette cyan (`footer_focus_bg()`/`footer_focus_fg()`) and Enter
  opens the ↓ manager band, Claude-Code-style. Only that span's style
  changes, and a cut carries the style through. A shell that has finished
  doesn't count: a conversation keeps those to its end, so a count of them
  would never leave the row. They are on the list this segment opens. The
  calls MCP servers go on with are on that list too
  (`docs/extensions/mcp-tasks.md`), so their count, ` · 1 MCP task`, belongs to
  the segment: ↓ lights both, or the one there is.
- **Inside a subagent's session view the row describes that agent**
  (`docs/agents/agent-context-gauge.md`): the gauge is the viewed agent's own
  context — `AgentRun::context_used`, the last usage frame's `input` plus the
  estimate of what joined after it, the transcript estimate when a settle saw
  no frame (`docs/context/token-estimate.md`) — against the window of the
  model it runs on (`App::context_gauge`), and a type whose definition pins
  another model names it in place of the session's, mode-less
  (`App::viewed_agent_model`), on the provider it shares with the session;
  the lead's pair is back with the main view,
  and it alone drives auto-compact. The workspace row stays the session's:
  the agent works in the session's checkout.

### The provider

The row used to name the model alone, and never said whose it was: a GitHub
Copilot sign-in and a ChatGPT one both serve `gpt-5.5`, on different plans. It
reads `gpt-6.1-terra high fast (chatgpt-codex)` now.

- **It is spelled as `/model`'s tags spell it**: the provider's id with a
  hyphen for each underscore, `chatgpt-codex` for the `chatgpt_codex` of
  `providers.toml`, `config.json` and `ALTER_ZERO_PROVIDER`
  (`ModelPicker::provider_label`, one rule for both). The offline demo has no
  provider and shows none.
- **It sits behind the modes, dim, in parentheses.** The model and what the
  user turns on it (`gpt-6.1-terra high fast`) stay one phrase, as they were,
  and the provider closes it as an aside, ahead of what is running. Dim keeps
  the accent on the model and the purple on the modes.
- **It is the first thing a narrow row gives up**, whole: it shows only where
  it fits beside the full gauge and every count. It changes only when the
  user switches models, while the gauge and the counts move as they work, so
  a row too narrow for it reads exactly as one with no provider would.
- **It is cleaned** (`App::set_model_provider`): it is a key of the user's
  file, so white space folds to one space and control characters go, for the
  reason a branch's do (*The branch*).

The model stays the id a request carries (`gpt-6.1-terra`), not the name its
listing gives it (`GPT-6.1 Terra`): the id is what `/model`'s rows,
`config.json` and the "Switched model to" toast say too.

### The context gauge

Whenever the window of the conversation on screen is known, the model row
pins `▰▱▱▱▱▱▱▱ 18k/300k (6%)` at its right edge (`docs/context/compact.md`):

- **The bar** — `FOOTER_GAUGE_CELLS` (8) cells, `FOOTER_GAUGE_FILLED` (`▰`)
  for the share of the window the conversation holds and
  `FOOTER_GAUGE_EMPTY` (`▱`) for the rest: a shape that reads without
  colour, on every theme and in a monochrome terminal. Its fill is
  `ui::meter::filled_cells`, `/usage`'s bar rule: any use at all keeps one
  cell, so a fresh session's few hundred tokens still show, and a share short
  of the whole never fills the bar.
- **The counts** — `{used}/{window}`, bare under a thousand (`850`), to a
  tenth under ten thousand (`4.5k`) and in whole thousands from there (`28k`,
  `258k`): the status line's `format_token_count`, over a count of ten
  thousand or more rounded first (`gauge_count`). ChatGPT's windows are 95% of
  a round number, so the row read `23.7k/258.4k`, and a tenth of a thousand
  says nothing there that the bar and the percent don't; under ten thousand it
  is how a young conversation is seen to grow. A million keeps its tenth
  (`1.2M`), which is a hundred thousand tokens. `/context` and `/model` still
  give the window to the tenth.
- **The percent** — whole, through `ui::meter::percent_text`, the rule
  `/usage` and `/context`'s cache line read too: `<1%` for a sliver, `>99%`
  short of the whole, never `0%` for something or `100%` for less than all.
  The bar carries the grain a decimal used to; the old `(0.8%)` was noise
  beside it.

A row too narrow gives up whole clauses in a fixed order: the provider first,
then the counts (`▰▱▱▱▱▱▱▱ 6%` — the bar and the percent say the same share),
then the bar (`6%`), and only then are the names behind `◆` cut with a
trailing `…`.
The row takes the widest form beside which the mark and the chain fit whole.

### The workspace row

`▸ {cwd} ⎇ {branch}` on the left, the mode at the right edge:

- The **cwd** is `display_cwd`'s form, its folders dim and its name bold in
  the link blue (*Colour*); cut, it gives way in its middle
  (`~/C…/alter-zero` — `wrap::ellipsize_path`): its root says where it lives
  (`~`, `/tmp`, a worktree under `~/.alter-zero`) and its name which
  directory it is, so the folders between them go first. Where the name, its
  `…` and one column of the root don't fit, it gives way from its start
  (`…-zero`), keeping as much of the name as fits.
- The **branch** follows `FOOTER_BRANCH_SEPARATOR` (` ⎇ `): the alternative
  key symbol, the branch mark of shell prompts and editors, in a font every
  terminal has. No branch — outside a checkout, a detached `HEAD`, a name
  git never allows a branch (*The branch*) — leaves the cwd alone, with no
  dangling mark.
- When `{cwd} ⎇ {branch}` overflows, neither name eats the other: each may
  take half of what `▸` and ` ⎇ ` leave, and the shorter keeps all of itself
  and hands the rest to the other — the path cut in its middle, the branch
  too (`feat/…footer`, `wrap::ellipsize_middle`): its head says what kind of
  work it is and its tail what sets it apart from its siblings, often an
  issue number, which an end cut lost first. Where there is no room for a
  `…` of each, the path goes alone.
- The **permission mode** (`auto`/`manual`/`edit`/`master` —
  `App::permission_mode`, injected by the boundary and `None` while
  permissions are disabled, which drops it; `docs/tools/permissions.md`) is
  pinned flush at the right edge, under the gauge, behind
  `FOOTER_MODE_MARK` (`⏵⏵ auto`, `⏵⏵ manual`): the mark Claude Code puts
  before its own modes (`⏵⏵ accept edits on`). It says what follows is the
  permission mode, as ` ⎇ ` says a branch follows, so every mode wears it,
  manual included, and the colour says how much runs unasked. The mark is
  part of what is pinned: it is never shed or cut, and the path and branch
  give way to it like the name.

### The goal

The main conversation's goal (`docs/slash-commands/goal.md`) shares the
workspace row. Its dim status sits just before the permission mode or at
the right edge if permissions are off. A band displaces the whole footer
and an agent session view hides the main conversation's goal.

An active goal reads `Pursuing goal (1m)`, a completed one `Goal achieved
(1m)`. A budgeted goal shows tokens in place of elapsed time. The active
clock uses the same injected time as the turn, so an idle goal books no
animation frame. Paused, stalled and usage-limited goals point to
`/goal resume`. Declining the resume prompt keeps the prior status,
including a stall or usage limit. A narrow row drops the parenthesized
detail first, then the status, preserving the permission mode and room
for the path.

### The branch

`tui::git_info::branch(cwd)` reads the branch from the checkout's own files —
one `stat` per ancestor to find the `.git` entry (a directory, or a linked
worktree's `gitdir:` file), then its `HEAD` — never by running `git`. It is
the reader the session record and the `/resume` picker already use
(`tui::git_info::checkout`, `docs/sessions/resume.md`), so the footer and a
session's meta line can't disagree about what a checkout is on.

`HEAD` is a file anyone can write — an unpacked archive, a hand edit — so
what it names is a branch only if git could have made it. A name
`git check-ref-format` refuses (a component that begins with a dot or ends
in `.lock`, `..`, `@{`, a space, an ASCII control, any of `~^:?*[\`) names
none, and neither does one holding a C1 control, which git allows but a
terminal may take for an escape. That is how a reftable repository's stub
`refs/heads/.invalid` reads as no branch, and why a crafted `HEAD` puts no
control character on the row: painted as nothing but measured as a column,
it left the row short and the rest of its sequence on show (`[2J`).

The boundary re-reads it (`Session::sync_git_branch`) only when something can
have moved it: at startup — and so after a `/worktree` or `/cd` switch, which
starts a session of its own — as each turn starts, as each tool settles (the model's
`git switch`, a `!git checkout`), and as each turn ends. It asks for a frame
only when the branch changed. Nothing polls: an idle app wakes no thread
(`docs/performance/idle-cpu.md`), so a branch switched in another terminal
shows from the next turn.

### Colour

Codex's status line with its theme colours on — *cyan model, green path* —
read off the active `/theme` palette, so the rows follow every theme the way
the banner does (`docs/rendering/theme.md`); the path parts from codex's
green (below). Colour marks what the rows **name**; the punctuation between
the names stays dim:

- **model** — `footer_model_color()`, the accent: what the session talks to
  is the first fact. A subagent's pinned model wears it too, and so does the
  `◆` before either.
- **provider** — `footer_color()`, the row's dim, parentheses and all: the
  dress of `/model`'s provider tags.
- **thinking mode and speed tier** — `footer_qualifier_color()`, the status
  line's thinking purple (`status_thinking_color()`), one colour for what
  Ctrl+T and a tier's command turn; the `Thinking for Ns` clause above the
  box wears the same hue, so the effort and the thinking it buys read as one
  fact (`docs/screen/status-indicator.md`). A paused tier drops to the row's
  dim, word and all: nothing goes out at it.
- **cwd** — two parts, split by `footer::cwd_spans` after the last
  separator: the platform's own, so a `\` on Windows as well as a `/`, and
  after any mark that combines with it, since a mark left to open a span
  alone is a zero-width grapheme the paint drops. The folders above the
  working directory (`~/Codes/rust/`) take
  `footer_cwd_parent_color()`, the row's dim: context the eye skips. The
  directory's own name (`alter-zero`), the part the eye looks for, is bold in
  `footer_cwd_color()`, the link blue: GNU `ls` paints a directory bold blue
  (`dircolors`' `DIR 01;34`), and the blue is the far end of the banner's
  gradient. The `▸` before it wears the blue without the bold. Not codex's
  green: green says how something ended — a finished tool's `●`, a diff's
  `+` — and once a diff was on screen a green path read as one more line of
  it. A cut path keeps its dress: the `…` goes with the dim folders, even
  where the cut reaches into the name (`▸ …-zero`), and a path with no
  folder above it (`~`, `/`) is all name. The banner's cwd row is built by
  the same helper (`docs/screen/header.md`), so the path reads the same at
  both ends of the screen.
- **branch** — `footer_branch_color()`, the row's dim, like the ` ⎇ ` before
  it: a fact read off the checkout, quiet beside the bold name it follows, so
  the eye lands on the name first. Codex's branch is magenta, which here is
  the thinking purple.
- **context gauge** — the words `footer_gauge_color(used, window,
  threshold)`: the `/context` page's share rule, shared rather than copied
  (`context_fill_color`, which that page's subtitle calls too): dim while
  there is room, amber from 75%, red from the auto-compact threshold that
  page reads for the conversation on screen (`App::context_usage_threshold`,
  90% with none). The bar's filled cells, `footer_gauge_fill_color`, warm
  with the words; at rest they take the muted ink instead of the dim, so the
  fill stands out from the hollow cells without a resting gauge wearing a
  hue. A gauge in colour is a gauge saying compaction is near.
- **permission mode** — `footer_mode_color(mode)`, warming with what the
  mode lets the agent do without asking: `manual`, which asks before
  everything, stays dim; `edit` (file changes unasked) takes the link blue;
  `auto` (the classifier approves commands) the caution amber; and `master`,
  which asks nothing, the error red (Claude Code's bypass-permissions dress).
  Four hues every theme paints apart, so the posture reads at a glance and
  the riskiest one is the loudest. The `⏵⏵` before the name wears the
  mode's colour too. The alternatives were mocked first and lost on the
  same rows' own colours: a purple `edit` (Claude Code's
  accept-edits colour) repeats the thinking mode's purple, a cyan one the
  model's accent, and a green one a finished tool's. The blue it keeps is
  the directory name's too; the two sit at opposite ends of the row, and
  the mode leads with its `⏵⏵`.
- the ` · ` and ` ⎇ ` separators, the bar's hollow cells, the `…` cut and an
  unfocused shell count stay `footer_color()`.

### Wiring (the I/O boundary)

`Session::sync_backend_info` (`src/tui/models.rs`) injects the session info —
the backend's `model_name()` and `display_cwd(cwd, home)` — after any switch
that changes which model answers, with the provider serving it and beside the
window the gauge reads.
`Session::sync_git_branch` (`src/tui/git_info.rs`) injects the branch at the
points above. `live_region_height` adds `ui::footer_rows`, so every
viewport-height decision (draws, the `StreamDone` reseat, resizes) already
accounts for both rows.

## Known divergences from codex

- **Two rows, not one.** Codex keeps one row and lets its ellipsis eat what
  doesn't fit; ours splits what the session talks to from where it works, so
  neither half cuts the other (*What we build*).
- **Not configurable.** Codex's `/statusline` lets users pick items and turn
  its theme colours off; ours is a fixed set — model, modes, provider, shells and gauge
  over cwd, branch, goal and mode — always in theme colour, painted from the active
  `/theme` palette.
- **A mark on each row.** Codex's items stand bare; each of our rows leads
  with a mark, `◆` before the model and `▸` before the path (*The marks*).
- **A bar for the context.** Codex's context items are words (`Context 73%
  left`); ours is a bar beside the counts and the share used, which sheds to
  the share alone on a narrow row.
- **The branch from files.** Codex asks `git branch --show-current` off the
  render path; ours reads `HEAD` (*The branch*), so no process runs per
  tool call, at the cost of polling nothing while idle. It is dim, not
  magenta.
- **A blue name, not a green path.** Codex paints the whole path green;
  ours dims the folders above the working directory and paints its name
  bold in the link blue, since green here says how something ended
  (*Colour*).
- **Fewer footer modes.** Codex multiplexes quit reminders, Esc hints, and
  queue hints through the same row. Five occupants can take the model row
  (*What we build*), plus the bands that displace the whole slot.
  In particular the footer stays visible while a turn streams (codex hides it
  for the queue hint when the composer has a draft mid-run — we have no such
  hint).
- **Names cut in their middle.** Codex's footer cuts the assembled line at
  its end; ours cuts the path and the branch each in its middle, sharing the
  row between them.

## Testing

- `stream`: `DummyAi` reports its model name.
- `app`: session info and the branch are unset by default;
  `set_session_info` stores the display strings, `set_git_branch` the branch.
- `tui::git_info` (`cargo test --bin alter-zero git_info`): `branch` names
  what `checkout` names from any depth of a plain checkout and in a linked
  worktree, and nothing on a detached `HEAD`, outside a checkout, or for a
  name git never allows a branch — a control character, a reftable stub,
  each of `check-ref-format`'s rules — while non-ASCII names git allows
  stay.
- `ui::meter`: the whole percent and the bar's cells at their edges.
- `ui` (`src/ui/tests/goal_view.rs`) checks the goal indicator, its fit
  beside the mode and the editor's replacement hint.
- `ui` (`src/ui/tests/footer.rs`): `footer_rows` is 0 without session info,
  `FOOTER_ROWS` with it, 0 when a band is open, and an occupant's row (plus
  the workspace row with session info); `footer_lines` is as long as
  `footer_rows` in every state; an occupant takes the model row and leaves
  the workspace row; each row leads with its mark, one column wide, in the
  colour of the name behind it, and a narrow row cuts those names, never the
  mark; the model row names the model in the accent with its thinking mode
  and speed tier in the thinking colour, and the provider dim behind them, in
  every theme; a row too narrow for the provider reads at every width as one
  without it; the gauge's counts bare, in tenths, then in whole thousands
  from ten thousand, a million's in tenths; the gauge's bar, counts and whole
  percent, its colours resting and warming, its fill apart from its track
  and from every hue in every theme; a narrow model row sheds the counts,
  then the bar, then cuts the model, never wider than the width; the
  workspace row's cwd with its folders dim and its name bold in the link
  blue in every theme, cut or whole, a path with no folder all name, split
  at the platform's separator and never inside a grapheme, the branch after
  it dim, no mark without a branch,
  the path and branch sharing a narrow row; the running shells counted, never
  the finished ones; the mode pinned at the workspace
  row's right edge, whole beside a long path or branch, in its four colours,
  `⏵⏵` before every mode, manual included, in the mode's colour; a ↓-focused
  shell count lights up on cyan while every other segment keeps its text and
  its own styling; inside an agent session view the gauge is the viewed
  agent's own context and a pinned model is named without the session's
  thinking mode (`docs/agents/agent-context-gauge.md`); `display_cwd` maps
  home → `~`, under-home → `~/sub`, outside or unknown home → absolute;
  `render_live` paints the rows on the region's last two rows (and not while
  the palette is open) and the cursor doesn't move when they show.
- `scripts/smoke.sh`: the startup frame shows the model row and the
  workspace row under the box; opening the palette (`/`) hides them;
  dismissing brings them back, each behind its mark; phase 111 opens a
  subagent's session view under a forced window and reads that agent's
  gauge, not the lead's; phase 192 names the branch, follows a
  `!git switch -c` and a detached `HEAD`, then reads a narrow checkout's
  middle cuts (`~/…/alter-zero ⎇ feat/t…-footer`) and both names whole
  again after a resize.
