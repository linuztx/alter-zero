//! All of the TUI's styling and live-region geometry, in one place.
//!
//! Bullets, prompts, colours, the tool-cell and overlay chrome, the status
//! indicator's spinner/shimmer, the band and footer metrics — retheme or
//! re-size here, never inline at a call site. That rule is a project convention
//! (AGENTS.md); the consts each feature owns are described in its own doc, e.g.
//! `docs/screen/status-indicator.md`, `docs/screen/footer.md`, `docs/screen/toast.md`,
//! `docs/input/shortcuts.md`. Which of them a new page, cell or band reaches
//! for — the glyphs that mean one thing everywhere, the colour roles, the
//! insets and windows, each family's hint — is `docs/architecture/tui-design.md`.
//!
//! The **colours** are accessor functions rather than consts: each names a
//! *role* (`tool_ok_color()` — a finished tool's bullet; `menu_selected_color()`
//! — what every picker selects with) and reads the active theme's
//! [`Palette`](super::palette::Palette), so a `/theme` switch recolours every
//! call site with no call site knowing (`docs/rendering/theme.md`). A colour word in a
//! role's doc comment — "cyan", "green", "dim grey" — describes the role as
//! the palettes paint it (the original One Dark chrome's words, kept because
//! every other theme paints the same role with the same *kind* of colour);
//! the exact value is the palette's. A new colour is a new role on the
//! palette plus its accessor here, never a literal `Color::Rgb` at a call
//! site.

use super::palette::{bright, palette};
use super::wrap::lerp_color;
use super::*;

// --- Claude-Code-ish styling. Centralised so it's trivial to retheme. ---

/// Prompt shown at the start of the input field.
pub(super) const PROMPT: &str = "❯ ";

/// Bullet prefixing a user message.
pub(super) const USER_BULLET: &str = "❯ ";

/// Bullet prefixing an assistant message.
pub(super) const AI_BULLET: &str = "● ";

/// Bullet prefixing a backend-error notice — same glyph as the assistant, but
/// coloured red (see [`error_color`]) so a failure reads as a red bullet point.
pub(super) const ERROR_BULLET: &str = "● ";

/// Bullet prefixing a system notice (slash-command output) — same glyph, coloured
/// cyan (see [`system_color`]) so it reads as meta rather than an AI reply.
pub(super) const SYSTEM_BULLET: &str = "● ";

/// Indent for wrapped continuation lines (matches a bullet's width).
pub(super) const INDENT: &str = "  ";

/// Columns a bullet/indent occupies, subtracted from the content width.
pub(super) const BULLET_WIDTH: u16 = 2;

/// The column every text field keeps past its text for the caret — the cell
/// the cursor sits in at the end of a row the wrap left exactly full
/// (`layout::text_field_width`, `docs/input/textarea.md`).
pub(super) const CURSOR_COLUMN: u16 = 1;

/// The column every text field leaves empty past the caret's own
/// ([`CURSOR_COLUMN`]), so the caret is never in the terminal's last one: a
/// draft that filled the box read as text run into the window's edge, with
/// its caret still on the row though nothing more fits there
/// (`docs/input/textarea.md`).
pub(super) const FIELD_EDGE: u16 = 1;

// --- Assistant markdown rendering (fenced code blocks + ATX headings;
// `docs/rendering/markdown.md`). Code sits under the bullet (no gutter, no language
// label), rendered VERBATIM (indentation preserved, no word-wrap) — the fix
// for code losing its indentation — and **syntax-highlighted** by the `highlight`
// module (syntect + two_face grammars, Catppuccin Mocha theme — codex parity;
// the theme owns the code palette now, so there are no `CODE_*_COLOR` consts).
// Headings keep their `#` markers and style the line per level, matching codex
// (`heading_style`); their text is inline markdown like any other. ---
/// A tab inside a code block expands to this many spaces **for display**. A tab
/// is zero display columns (unicode-width treats it as a control char), so code
/// rendered verbatim would lose all its tab indentation (Go, Makefiles, …
/// collapse flush-left). A fixed substitution — not tab-stop alignment — keeps
/// it simple and prefix-stable, matching codex's `expand_tabs`. Copy is
/// unaffected: `/copy` reads the raw message text, not the rendered rows.
pub(super) const CODE_TAB_WIDTH: usize = crate::columns::TAB_COLS;

/// A markdown thematic break (`---` / `***` / `___`) renders as this em-dash rule,
/// a direct port of codex's `Event::Rule` (`Line::from("———")` — three U+2014 EM
/// DASH, unstyled/default foreground). See `docs/rendering/markdown.md`.
pub(super) const THEMATIC_BREAK: &str = "———";

// --- Markdown table styling (docs/rendering/markdown.md, docs/rendering/table-streaming.md). A GFM
// pipe table renders as a box-drawing grid: dim borders, bold header cells.
// Column widths are locked from the header + first data row (fit to the width),
// so once the first row streams the block is prefix-stable and its rows commit
// to scrollback one at a time; every cell **word-wraps** into its column (taller
// rows) instead of truncating with `…` when the grid is narrow, matching codex.
// See `AssistantRenderer`/`StreamRender`. ---
/// Dim colour of a table's box-drawing borders (`│ ─ ┌┬┐ ├┼┤ └┴┘`).
pub(super) fn table_border_color() -> Color {
    tool_dim_color()
}

/// The floor a table column shrinks to before its cells word-wrap (codex uses 3):
/// a narrow column keeps at least this many display columns, and cells wrap into
/// it across multiple rows rather than losing text to a `…`.
pub(super) const TABLE_MIN_COL: usize = 3;

/// Records fallback (`docs/rendering/table-streaming.md`, Claude Code's key/value transpose):
/// a column at least this wide is considered scannable, so it never triggers the
/// fallback even if its content wraps (it's a legitimately wide narrative column).
pub(super) const TABLE_SCANNABLE_COL: usize = 12;

/// A cell that wraps into at least this many rows *in a narrow column* means the
/// grid is growing tall because columns are starved — flip to vertical records.
pub(super) const TABLE_RECORDS_MIN_LINES: usize = 3;

/// The narrowest value column the inline `label: value` record form keeps; below
/// this the field stacks (label on its own line, value indented beneath).
pub(super) const TABLE_RECORD_MIN_VALUE: usize = 12;

/// A stacked record value's indent under its label line.
pub(super) const TABLE_RECORD_STACK_INDENT: usize = 2;

/// The `─` rule between records caps at this many columns instead of spanning the
/// full content width — Claude Code's shorter separator reads cleaner for the
/// short key/value fields (a wide records table's full-width rule looked heavy).
pub(super) const TABLE_RECORD_SEPARATOR_WIDTH: usize = 40;

// --- Inline markdown styling (docs/rendering/markdown.md). A prose line's `**bold**`,
// `*italic*`, `~~strike~~`, `` `code` `` and `[text](url)` render with these;
// emphasis is modifier-only (bold/italic/crossed-out), code and links carry a
// colour. Parsing lives in `markdown::parse_inline`; `ui` owns the styling. ---
/// Inline `` `code` `` — a distinct cyan so it reads as code within prose.
pub(super) fn inline_code_color() -> Color {
    palette().accent
}

/// The link colour — a bare URL, a link's ` (url)` target, and a label
/// standing in for its target (`docs/rendering/links.md`) — always underlined.
pub(super) fn link_url_color() -> Color {
    palette().link
}

// --- List and blockquote styling (docs/rendering/markdown.md). Lists take codex's
// look: every bullet renders `•` whatever its source marker, a task item a
// ballot box, an ordered item `N.` in an accent colour, renumbered from the
// list's start; each nesting level sits `LIST_NEST_WIDTH` columns deeper and
// continuation rows hang under the item's text. A blockquote takes Claude
// Code's: a dim `QUOTE_BAR` down its left edge, one per level, over italic
// text in the reply's own ink — where codex shows the source's `>` in green. ---
/// The glyph an unordered list item renders with, at every depth (codex's
/// `"• "`), whether the model wrote `-`, `*` or `+`.
pub(super) const LIST_BULLET: &str = "•";

/// A task item's open checkbox (`- [ ]`), replacing its bullet (codex).
pub(super) const LIST_TASK_OPEN: &str = "☐";

/// A task item's ticked checkbox (`- [x]` / `- [X]`), replacing its bullet.
pub(super) const LIST_TASK_DONE: &str = "☑";

/// Columns each list nesting level adds — codex's `depth * 4 - 3` geometry: a
/// level's bullet sits this much deeper than its parent's, whatever indent the
/// source nested it by.
pub(super) const LIST_NEST_WIDTH: usize = 4;

/// The accent colour of an ordered list's `N.` marker.
pub(super) fn list_marker_color() -> Color {
    palette().link
}

/// The bar a blockquote draws down its left edge, and the column of padding
/// after it — Claude Code's quote border (`▎`, U+258E), drawn once per
/// nesting level on every row the quote takes, the blank row between two of
/// its paragraphs included, so it reads as one border: a block element,
/// which most terminals draw edge to edge, so its rows join into one line.
/// Two columns, as the source's `> ` is, so a quote wraps where it always
/// did.
pub(super) const QUOTE_BAR: &str = "▎ ";

/// The quote bar's colour: the `dim` role a reply's table borders wear
/// ([`table_border_color`]) — structure, not content.
pub(super) fn quote_bar_color() -> Color {
    tool_dim_color()
}

/// A blockquote's text: italic, over the reply's own ink — Claude Code's
/// quote. A fenced block inside the quote stays upright.
pub(super) const QUOTE_TEXT_MODIFIER: Modifier = Modifier::ITALIC;

// Code syntax-highlight colours now come from the `highlight` module's theme
// (syntect + two_face, Catppuccin Mocha — codex parity), baked into each
// `highlight::Seg`'s `Style`. `ui` no longer owns a code palette or maps token
// kinds to colours; it just renders the segments the grammar produced. See
// `docs/rendering/markdown.md`.

pub(super) fn user_color() -> Color {
    palette().user_fg
}

pub(super) fn user_bg_color() -> Color {
    palette().user_bg
}

pub(super) fn ai_color() -> Color {
    palette().text
}

pub(super) fn error_color() -> Color {
    palette().error
}

/// Cyan — a system notice's bullet (slash-command output).
pub(super) fn system_color() -> Color {
    palette().accent
}

pub(super) fn prompt_color() -> Color {
    palette().text
}

/// The message suggested in the empty input box
/// (`docs/input/prompt-suggestion.md`): dim, as a field's placeholder is,
/// until Tab makes it the user's own words, in the terminal's own ink.
pub(super) fn prompt_suggestion_color() -> Color {
    tool_dim_color()
}

pub(super) fn border_color() -> Color {
    palette().border
}

// --- Tool-call styling. A tool renders as a coloured bullet header
// `● name(args)` plus a collapsed `⎿` peek of its output; the bullet colour is
// the tool's lifecycle (a blinking grey while it runs, green ok, red fail —
// `docs/rendering/tool-pulse.md`). The full output is
// only shown in the Ctrl+O tool-output view, never inline. ---

/// Bullet prefixing a tool call (same glyph as the assistant, recoloured by
/// status — see [`tool_status_color`]).
pub(super) const TOOL_BULLET: &str = "● ";

/// Prefix for the first result line: indent + a turnstile glyph + two spaces
/// (Claude-Code's two-space corner). Continuation lines are indented by its
/// display width so a multi-line result aligns under the content (see
/// [`result_row`]).
pub(super) const TOOL_RESULT_PREFIX: &str = "  ⎿  ";

/// Prefix for the "+N lines" hint line under a capped peek — the `…` aligns
/// under the corner content (the [`TOOL_RESULT_PREFIX`] width of leading
/// spaces).
pub(super) const TOOL_MORE_PREFIX: &str = "     … ";

/// Hint telling the user how to see the full output.
pub(super) const EXPAND_HINT: &str = " (ctrl+o to expand)";

/// The hook-run cell's words (`docs/extensions/hooks.md` *The hook-run cell*): the
/// header's `Ran 1 Stop hook` around the count and the event, and the
/// expanded cell's file row under a hook's command — a refusal's `Config:`
/// line. Every row under the header is the report's own words.
pub(super) const HOOK_CELL_RAN: &str = "Ran ";
pub(super) const HOOK_CELL_HOOK: &str = " hook";
pub(super) const HOOK_CELL_HOOKS: &str = " hooks";
pub(super) const HOOK_CELL_CONFIG: &str = "Config: ";

/// The collapsed MCP cell's vocabulary (`docs/extensions/mcp.md`): a running call's
/// `● Calling {server}… (ctrl+o to expand)` header and the resolved
/// bullet-less dim `Called {server} (ctrl+o to expand)` line (the settled
/// thinking line's shape — `reasoning_label_color()`). The full
/// `{server} - {tool} (MCP)({args})` story lives in Ctrl+O.
pub(super) const MCP_CALLING_PREFIX: &str = "Calling ";
pub(super) const MCP_CALLING_SUFFIX: &str = "…";
pub(super) const MCP_CALLED_PREFIX: &str = "Called ";

/// The same two states for a prompt (`docs/extensions/mcp-prompts.md`):
/// `● Loading prompt from Vercel…` in the strip, then the settled
/// `Loaded prompt · 12 lines (ctrl+o to expand)`.
pub(super) const MCP_PROMPT_LOADING_PREFIX: &str = "Loading prompt from ";
pub(super) const MCP_PROMPT_LOADED: &str = "Loaded prompt";

/// The recap's cell (`docs/slash-commands/recap.md`): `● Recap · 4s` over the
/// summary in the `⎿` gutter, and what leads the next action's own row — and
/// the strip's row while one the user asked for is being written, `(1s)`
/// behind it for how long that has been.
pub(super) const RECAP_LIVE: &str = "Recapping…";
pub(super) const RECAP_HEADING: &str = "Recap";
pub(super) const RECAP_NEXT_LABEL: &str = "Next:";

/// The strip's row while a `/cd`'s directory is slow to answer
/// (`docs/sessions/cd.md`), the recap's with [`STATUS_INTERRUPT_HINT`] where
/// that one has its clock: the command is still in the box, so no `?` list can
/// say what stops it.
pub(super) const CD_LIVE: &str = "Changing directory…";

/// Italic, over the dim role: a recap is an aside, set as a thought is
/// ([`REASONING_TEXT_MODIFIER`]), so only `Next:` stands out in it.
pub(super) const RECAP_TEXT_MODIFIER: Modifier = Modifier::ITALIC;

/// The collapsed group's glyphs (`docs/tools/tool-groups.md`): the `…`
/// that closes an open group's `● Reading 2 files…` line, and the `$ ` its
/// `⎿` hint row puts in front of a command (a read's hint is its path).
pub(super) const TOOL_GROUP_ACTIVE_SUFFIX: &str = "…";
pub(super) const TOOL_GROUP_COMMAND_PROMPT: &str = "$ ";

/// What a session step's `⎿` row puts in front of a session its call could
/// not name by its command — `session b7x2k9m1q ← y⏎`, since `$ b7x2k9m1q`
/// would read as a program (`docs/tools/tool-groups.md` *Session steps*).
pub(super) const TOOL_GROUP_SESSION_PROMPT: &str = "session ";

/// What a failed command's `⎿` row says before its exit code —
/// `$ cargo test (exit 101)` (`docs/tools/tool-groups.md` *What the row says*).
pub(super) const TOOL_GROUP_EXIT_LABEL: &str = "exit ";

/// Between a group's first clause about commands or sessions and how many of
/// them errored — `Ran 3 shell commands · 1 errored` (`docs/tools/tool-groups.md`
/// *Failures*).
pub(super) const TOOL_GROUP_ERRORED_SEPARATOR: &str = " · ";

/// What the collapsed group calls the commands that exited non-zero or died
/// of a signal, `· 1 errored`: such a command still ran and printed what it
/// printed, which the model read, so `failed` overstated it. Drawn in the
/// line's dim like the rest of it — no red on what is a fact about the turn
/// (`docs/tools/tool-groups.md` *Failures*).
pub(super) const TOOL_GROUP_ERRORED: &str = "errored";

/// How long a command in an open collapsed group must have run before the
/// group's `⎿` row wears its clock — `$ grep -rn todo . (12s · 34 lines)` —
/// the reference's two seconds, so a fast command never flashes one and a
/// slow one does not look frozen (`docs/tools/tool-groups.md` *The hint row*).
pub(super) const TOOL_GROUP_CLOCK_DELAY: Duration = Duration::from_secs(2);

/// The most columns that row gives, beside the clock, to what an MCP server
/// says it is doing — `(12s · Rendering page 3 of 12)`, about the longest a
/// progress report runs to. The rest of the row names the call
/// (`docs/extensions/mcp-tasks.md`).
pub(super) const TOOL_GROUP_SAYS_COLS: usize = 40;

/// The window the **running** command tail shows (`running_command_lines`):
/// four wrapped display **rows** of what the command has printed, ending at
/// the lowest row still moving (`LiveTail::anchor` — the last row for every
/// command whose newest output is at its end, `docs/tools/tool-streaming.md`),
/// over the `+N lines (Ns · wait …)` clock row — the unit the user reads
/// the cell in (`docs/rendering/long-lines.md`). It is also the ceiling of the
/// **settled** block,
/// hint included: [`TOOL_FOLD_ROWS`] rows over the `… +N lines` hint, or
/// `TOOL_FOLD_ROWS + 1` rows shown whole — so a `bash` cell never *grows*
/// when it settles, whatever shape its output has; the rest is one `ctrl+o`
/// away.
pub(super) const TOOL_PEEK_ROWS: usize = 4;

/// How long a running command's output must have been coming before its cell
/// opens the tail under it — a thought's rule ([`REASONING_PREVIEW_DELAY`]).
/// A command that prints everything as it exits settles straight from its
/// `⎿ Running…` row, instead of flashing [`TOOL_PEEK_ROWS`] rows it gives
/// back a frame later (`docs/tools/tool-streaming.md` *The tail waits out a
/// burst*).
pub(super) const TOOL_TAIL_DELAY: Duration = REASONING_PREVIEW_DELAY;

/// The marker spliced in (before the closing `)`) when a collapsed header's
/// command is cut at [`TOOL_HEADER_MAX_LINES`] lines,
/// [`TOOL_HEADER_MAX_COLS`] columns or [`TOOL_HEADER_MAX_ROWS`] rows
/// (`tool_header_lines`) — and at the end of the collapsed group's `⎿ $`
/// row, which cuts a command by the same three budgets
/// (`docs/tools/tool-groups.md` *What the row says*).
pub(super) const TOOL_HEADER_ELLIPSIS: &str = "…";

/// How many **lines** of a command the collapsed header — and the collapsed
/// group's `⎿ $` row — shows before the rest is cut — Claude Code's
/// `Bash(…)` header keeps two (`docs/tools/tools.md` *Long headers*). The Ctrl+O
/// transcript shows every line.
pub(super) const TOOL_HEADER_MAX_LINES: usize = 2;

/// How many display **columns** of a command the collapsed header shows
/// before the rest is cut with [`TOOL_HEADER_ELLIPSIS`] — Claude Code's 160,
/// a budget on the *text*, so a terminal wide enough to hold it in
/// [`TOOL_HEADER_MAX_ROWS`] rows cuts the same command at the same character.
pub(super) const TOOL_HEADER_MAX_COLS: usize = 160;

/// How many display **rows** of arguments the collapsed header shows: where
/// [`TOOL_HEADER_MAX_COLS`] columns would wrap onto a third row, the header
/// stops at the end of the second, `…)` on its last word (`docs/tools/tools.md`
/// *Long headers*). A spilled header's name-only first row is not counted.
pub(super) const TOOL_HEADER_MAX_ROWS: usize = 2;

/// How many display **rows** of its output a settled exec cell shows *above
/// the fold* — Claude Code's three — before the rest collapses behind the
/// `… +N lines (ctrl+o to expand)` hint (`docs/rendering/long-lines.md`). An output of
/// exactly `TOOL_FOLD_ROWS + 1` rows shows whole: a hint hiding one row would
/// cost the very row it hides. So the block is at most [`TOOL_PEEK_ROWS`]
/// rows either way, hint included.
pub(super) const TOOL_FOLD_ROWS: usize = 3;

/// The size cap on the display-only JSON reshaping of an exec cell's output
/// (`docs/rendering/long-lines.md` *Pretty JSON*): an output longer than this many
/// bytes is shown as it came — Claude Code's own 10 000-character guard,
/// which bounds the `Value` tree the reshaping parses per render.
pub(super) const TOOL_JSON_PRETTY_MAX_BYTES: usize = 10_000;

/// The parens framing a header's arguments — `● {name}({args})`. The opening
/// one rides the name's row (so an argument too wide for what is left beside
/// the name spills to the continuation row whole), the closing one the last
/// argument row; both wear the arguments' bold white (`tool_header_lines`).
pub(super) const TOOL_HEADER_OPEN: &str = "(";
pub(super) const TOOL_HEADER_CLOSE: &str = ")";

/// The share of the terminal a wrapped header may spend aligning its
/// continuation rows under the opening `(`: at most one part in this many.
/// Past it (an MCP call's `● deepwiki - ask_question (MCP)` is 31 columns —
/// 40% of an 76-column terminal) the header hangs its continuations at the
/// bullet's own two columns instead, so the arguments get the width rather
/// than a ragged column. See `tool_header_lines` and `docs/extensions/mcp.md`.
pub(super) const TOOL_HEADER_ALIGN_SHARE: usize = 3;

/// Dim marker appended at the end of a `!` shell command's **expanded** output
/// (`tool_full_lines`) when it was cut at the in-memory cap (`tool.truncated`),
/// to show that more output was dropped. See `docs/input/shell-command.md`.
pub(super) const TOOL_TRUNCATED_MARKER: &str = "…";

/// Placeholder body for a finished tool that produced no output.
pub(super) const TOOL_NO_OUTPUT: &str = "(no output)";

// ---------------------------------------------------------------------------
// The thinking stream (docs/rendering/thinking-stream.md). It borrows the tool cell's
// shape while it runs — a [`TOOL_BULLET`] `● Thinking…` header (its bullet
// blinking like a running tool's, its label carrying the status line's
// white shimmer sweep) over the chain-of-thought in the
// [`TOOL_RESULT_PREFIX`] `⎿` gutter — and then collapses into a **bullet-less**
// `Thought for … · … tokens (ctrl+o to expand)` line, as dim as the words of
// [`summary_lines`], because a settled thought is turn meta, not a cell —
// a footnote about work already done. The strip is where the weight and the
// motion are: nothing there is ever committed, so it can afford both.
// ---------------------------------------------------------------------------

/// The chain-of-thought's own colour — dim, and italic
/// ([`REASONING_TEXT_MODIFIER`]), so it reads as the model thinking aloud
/// rather than as a tool's output in the same `⎿` gutter.
pub(super) fn reasoning_text_color() -> Color {
    tool_dim_color()
}

/// Italic: the one cue separating a thought's `⎿` body from a tool's.
pub(super) const REASONING_TEXT_MODIFIER: Modifier = Modifier::ITALIC;

/// Wait one short burst before showing either compact thinking indicator.
/// The phase clock is independent of how long the turn has been running.
pub(super) const REASONING_PREVIEW_DELAY: Duration = Duration::from_millis(150);

/// The live block's header, under which the thought tails.
pub(super) const REASONING_RUNNING: &str = "Thinking…";

/// The **resting** colour of the live header's shimmer — what `Thinking…`
/// reads as between crests, which is most of the sweep (the band is
/// [`SHIMMER_BAND_HALF_WIDTH`] wide inside a period of the text plus twice
/// [`SHIMMER_PADDING`]).
///
/// Deliberately *not* codex's grey: that makes a verb read as grey text with
/// a white wave, which is right for a metric and wrong for a header — at rest
/// it is indistinguishable from the dim body under it. This near-white floor reads as **bold white**, with the wave a
/// brightening on top rather than the only thing making it visible — the one
/// place in the feature that draws the eye, because it is the one place
/// something is still happening.
pub(super) fn reasoning_shimmer_base() -> Color {
    model_id_color()
}

/// The settled line's opener — `Thought for 1m 5s · 1.5k tokens`.
pub(super) const REASONING_DONE: &str = "Thought for ";

/// The settled line's colour: [`status_done_color`], the dim the words of the
/// committed `Done for Ns` summary wear. The two are the same kind of line —
/// turn meta — and they bracket a turn, so they read as a pair; only the one
/// that ends it opens on a mark ([`SUMMARY_MARK`]).
///
/// One tone across the whole line and both surfaces: a settled thought is a
/// footnote about work already done, not a heading. What is *happening* — the
/// live `● Thinking…` block — is what carries weight and motion.
pub(super) fn reasoning_label_color() -> Color {
    status_done_color()
}

/// How many **wrapped display rows** of the thought the live block tails —
/// three, so with its header the block is at most four rows tall. Rows, not
/// source lines: a line that wraps onto two rows spends two of them. The
/// window is small on purpose: it grows the live region upward (invariant 3),
/// and what the user wants is the frontier — what the model is thinking
/// *now*. The whole thing is in the Ctrl+O transcript.
pub(super) const REASONING_PEEK_LINES: usize = 3;

// ---------------------------------------------------------------------------
// Background shells (docs/tools/background.md): the backgrounded cell's fixed row,
// the running-command Ctrl+B hint, the ↓ manager band, and the footer count.
// ---------------------------------------------------------------------------

/// The fixed `⎿` body of a call resolved as [`ToolStatus::Backgrounded`] —
/// the stored output (the model-facing launch text) is never shown.
pub(super) const TOOL_BACKGROUNDED: &str = "Running in the background (↓ to manage)";

/// The dim live-only hint on a running command's last preview row (or below
/// a foreground agent group's cell): Ctrl+B moves it to the background.
/// Never committed to scrollback.
pub(super) const TOOL_BACKGROUND_HINT: &str = "(ctrl+b to run in background)";

/// The same hint for a call waiting on a session or agent that already runs
/// in the background: Ctrl+B ends the wait, not the work.
pub(super) const TOOL_STOP_WAITING_HINT: &str = "(ctrl+b to stop waiting)";

/// How long a command must have been running before its preview shows the
/// `(ctrl+b to run in background)` hint — Claude-Code-style, so a command that
/// finishes right away never flashes it (Ctrl+B itself still works the whole
/// time; only the discoverability hint waits). Gated on the boundary-injected
/// [`App::background_hint_elapsed`]. See `docs/tools/background.md`.
pub(super) const TOOL_BACKGROUND_HINT_DELAY: Duration = Duration::from_secs(3);

/// The separator inside a running command's clock clause, between the
/// command's own elapsed and how long its call waits for it:
/// `(22s · wait 1m 50s)` — the footer's [`FOOTER_SEPARATOR`], the one
/// dot the whole chrome joins facts with (`docs/tools/tool-streaming.md`).
pub(super) const TOOL_CLOCK_SEPARATOR: &str = " · ";

/// The label in front of the wait in that clause — `wait 1m 50s`. A limit
/// needs naming where an elapsed does not: bare, the two numbers would read
/// as a range. A *wait*, not a timeout: the command is not stopped when it
/// passes, it goes on as a session (`docs/tools/bash-tools.md`).
pub(super) const TOOL_TIMEOUT_LABEL: &str = "wait ";

// --- the ↓ background-shell manager (docs/tools/background.md): the /hooks
// menu's `❯`, window and gap, the picker family's inks and overflow rows, and
// the /worktree list's ladder on a short terminal. Only its own words and the
// output box's sizes live here. ---

/// The list page's title: of the shells…
pub(super) const BG_TITLE: &str = "Background shells";

/// …of the calls MCP servers keep as tasks (`docs/extensions/mcp-tasks.md`),
/// and of a list with some of each.
pub(super) const BG_TASKS_TITLE: &str = "MCP tasks";
pub(super) const BG_MIXED_TITLE: &str = "Shells and MCP tasks";

/// What the footer, a turn's receipt and the finished ones' page count, and
/// what goes between two counts in a sentence: `2 shells and 1 MCP task`.
pub(super) const BG_SHELL_NOUN: &str = "shell";
pub(super) const BG_TASK_NOUN: &str = "MCP task";
pub(super) const BG_COUNTS_AND: &str = " and ";

/// The title of the finished shells' page, and the list's last row, which
/// opens it and counts them: `Earlier in this session (3)`.
pub(super) const BG_EARLIER_TITLE: &str = "Earlier in this session";

/// The details page's title, for a shell and for a task.
pub(super) const BG_DETAILS_TITLE: &str = "Shell details";
pub(super) const BG_TASK_DETAILS_TITLE: &str = "MCP task details";

/// The list with no shell on it: the renderer's fallback, since the footer
/// indicator that opens the band has one to count.
pub(super) const BG_EMPTY: &str = "No background shells";

/// The list's subtitle: `2 running`, or that none is…
pub(super) const BG_RUNNING_SUFFIX: &str = " running";
pub(super) const BG_NONE_RUNNING: &str = "None running";

/// …and the finished shells' page's, `3 shells finished`.
pub(super) const BG_FINISHED_SUFFIX: &str = " finished";

/// Under the list with the finished shells' row highlighted, the one that
/// ended last: `Last: Run the unit tests · exit 101 · 3:58 PM`.
pub(super) const BG_LAST: &str = "Last: ";

/// How a finished shell ended, `✔ exit 0`, `✘ exit 101`, `✘ stopped` or, by a
/// signal, `✘ terminated`: the status columns' marks, the only part in
/// colour, and a collapsed command group's word for an exit code.
pub(super) const BG_OK_MARK: &str = LOGIN_CONFIGURED_MARK;
pub(super) const BG_FAILED_MARK: &str = PLUGINS_BROKEN_MARK;
pub(super) const BG_EXIT_LABEL: &str = TOOL_GROUP_EXIT_LABEL;
pub(super) const BG_STOPPED: &str = "stopped";
pub(super) const BG_TERMINATED: &str = "terminated";

/// The most of what a task's call was given that stands under the list,
/// where it tells the task from another of its tool: two rows of it at most
/// on an 80-column terminal. Its page has the whole.
pub(super) const BG_TASK_GIVEN_MAX_COLS: usize = 100;

/// How a finished task did, which has no exit code: `✔ completed`,
/// `✘ failed`, `✘ stopped` or, its server gone or no longer knowing it,
/// `✘ outcome unknown`.
pub(super) const BG_TASK_DONE: &str = "completed";
pub(super) const BG_TASK_FAILED: &str = "failed";
pub(super) const BG_TASK_UNKNOWN: &str = "outcome unknown";

/// When it ended, under the list: `finished 3:58 PM`.
pub(super) const BG_FINISHED_AT: &str = "finished ";

/// The details page's subtitle, before the shell's runtime…
pub(super) const BG_RUNTIME_LABEL: &str = "Running for ";

/// …and once it has finished, between how it ended and how long it ran:
/// `Exit 101 after 1m 30s`.
pub(super) const BG_AFTER: &str = " after ";

/// Who started a shell, beside its runtime and under the list: the user, with
/// a `!` command…
pub(super) const BG_STARTED_BY_YOU: &str = "started by you";

/// …or `started by the {type} agent`, the main one ([`AGENT_MAIN_LABEL`])
/// or a subagent.
pub(super) const BG_STARTED_BY_AGENT: &str = "started by the ";
pub(super) const BG_AGENT_SUFFIX: &str = PERMISSION_AGENT_SUFFIX;

/// The output box's label, set in its top border…
pub(super) const BG_OUTPUT_LABEL: &str = "Output";

/// …and what goes at the border's far end, before how many lines there are,
/// when the shell has printed more than the box shows: `last 10 lines`.
pub(super) const BG_OUTPUT_LAST: &str = "last ";

/// What the box says until the shell prints something, and once it has ended
/// without.
pub(super) const BG_NO_OUTPUT_YET: &str = "No output yet";
pub(super) const BG_NO_OUTPUT: &str = "No output";

/// The hints' clauses, each with the order it gives way in on a narrow
/// terminal (`model_view::fitted_hint`). `x` and ← outlast the other two: ↑/↓
/// and Enter are what any list takes, while only the hint names these.
pub(super) const BG_MOVE_HINT: (&str, u8) = MODEL_MOVE_HINT;
pub(super) const BG_VIEW_HINT: (&str, u8) = ("Enter to view", 2);
pub(super) const BG_BACK_HINT: (&str, u8) = ("← to go back", 1);
pub(super) const BG_STOP_HINT: (&str, u8) = ("x to stop", 1);
pub(super) const BG_CLOSE_HINT: (&str, u8) = MODEL_CLOSE_HINT;

/// The most shells a list shows at once, the menu family's window.
pub(super) const BG_MENU_MAX_ROWS: usize = HOOKS_MENU_MAX_ROWS;

/// Columns between the longest command and the runtimes beside it, and
/// between those and how the finished shells ended.
pub(super) const BG_RUNTIME_GAP: usize = HOOKS_DESC_GAP;

/// Columns of a command a narrow list keeps before it drops the words beside
/// the outcomes' marks.
pub(super) const BG_MIN_COMMAND_COLS: usize = SKILLS_MIN_NAME_COLS;

/// The columns every row keeps for a runtime that ticks: `59m 59s`, the
/// widest one reads in a shell's first four days, so a long command's cut
/// holds still as the seconds pass.
pub(super) const BG_RUNTIME_COLS: usize = 7;

/// The most rows of output the details page's box shows, one a line…
pub(super) const BG_OUTPUT_ROWS: usize = crate::app::BG_OUTPUT_LINES;

/// …and the fewest it gives up to on a short terminal, before the page flows.
pub(super) const BG_OUTPUT_MIN_ROWS: usize = 3;

/// The notice bullet colours: green success, red failure/stop — and the
/// caution amber for a session waiting for input (`docs/tools/bash-tools.md`),
/// which has not ended either way.
pub(super) fn bg_notice_ok_color() -> Color {
    tool_ok_color()
}

pub(super) fn bg_notice_fail_color() -> Color {
    tool_fail_color()
}

pub(super) fn bg_notice_waiting_color() -> Color {
    palette().warning
}

/// A subagent the user's message started again (`docs/agents/agent-tools.md` *A
/// resume is news when it starts*): running, so neither an outcome's green
/// nor its red — the accent a system notice wears.
pub(super) fn agent_notice_resumed_color() -> Color {
    system_color()
}

/// Placeholder body for a still-executing tool — the `⎿ Running…` row, shown
/// under a backend tool's `● name(args)` header (req 2: a running cell shows the
/// header *and* this row, previewed live) and as the whole `!` shell cell.
pub(super) const TOOL_RUNNING: &str = "Running…";
/// A running `imagegen` call's corner row, before its `(Ns)` clock — a
/// generation takes minutes, and a bare `Running…` that long reads as stuck
/// (`docs/tools/imagegen.md`).
pub(super) const IMAGEGEN_RUNNING: &str = "Generating image…";
/// What a finished `imagegen` cell's second row opens with, before the file
/// it names (`docs/tools/imagegen.md`).
pub(super) const IMAGEGEN_SAVED_TO: &str = "Saved to";

/// Placeholder body for a tool queued in a **parallel batch** but not yet
/// started — the dim `⎿ Waiting…` row shown under a not-yet-running sibling's
/// `● name(args)` header while another call in the batch executes. See
/// `docs/tools/parallel-tools.md`.
pub(super) const TOOL_WAITING: &str = "Waiting…";

/// The **resting** colour of a tool that is still executing: the same grey the
/// permission prompt shows over the call it is asking about, so everything
/// in flight reads muted and only the green/red *resolution* lands as colour.
/// (It was a blue `#61AFEF`; the blue survives as [`context_user_color`], which
/// is a role tag, not a running state.)
///
/// In the **live region** the bullet does not sit still — it **blinks**
/// ([`bullet_span`](super::tool::bullet_span)), Claude-Code's running dot:
/// shown in this one grey for half of every [`TOOL_PULSE_PERIOD`], then
/// hidden behind blanks of its own width for the other half. It is the only
/// colour a running bullet ever wears — there is no dimmer second shade for
/// it to ease toward — so a frozen render (a scrollback commit, the Ctrl+O
/// transcript's pager) shows exactly this, and the strip shows this or
/// nothing.
pub(super) fn tool_running_color() -> Color {
    tool_dim_color()
}

/// One full blink of the running bullet (`tool::tool_pulse_visible`,
/// `docs/rendering/tool-pulse.md`) — shown for the first half, hidden for the
/// second. Slow enough to read as a pulse rather than a flicker, brisk enough
/// to say "something is happening" — and comfortably coarser than the
/// [`STATUS_FRAME_INTERVAL`] the loop re-arms while a turn's status line is
/// up.
pub(super) const TOOL_PULSE_PERIOD: Duration = Duration::from_millis(1000);

/// The frame cadence of the live region's **continuous** animation (~30 fps —
/// codex's status-widget cadence): the status line's spinner, its verb's
/// shimmer sweep and its timer while a turn runs, and the `/spinner` picker's
/// preview. Everything else that moves with the clock alone — a blinking
/// bullet, a seconds counter — is woken exactly when it next changes instead
/// ([`animation_frame_in`](super::animation_frame_in),
/// `docs/performance/idle-cpu.md`).
pub const STATUS_FRAME_INTERVAL: Duration = Duration::from_millis(32);

/// Dim grey — a tool queued in a batch but not yet started (its `● name(args)`
/// bullet and `⎿ Waiting…` row read muted; it is the running head's *resting*
/// grey too, the difference being that a running bullet **moves**,
/// since it hasn't begun). Shares the argument/peek dim grey.
pub(super) fn tool_waiting_color() -> Color {
    tool_dim_color()
}

/// Green — a tool that finished successfully. A vivid, saturated green (rather
/// than the old muted `#98C379`) so the `●` success bullet clearly stands out,
/// Claude-Code style. Shared by the `+`-line diff colour, the active-model tick
/// and the context view's assistant tag ([`tool_diff_add_color`] etc.).
pub(super) fn tool_ok_color() -> Color {
    palette().success
}

/// Red — a tool that failed (shares the backend-error red).
pub(super) fn tool_fail_color() -> Color {
    error_color()
}

/// White — the tool's name.
pub(super) fn tool_name_color() -> Color {
    ai_color()
}

/// White (the normal assistant reply colour) + bold — the whole `(...)` header
/// body: the command/args text **and** its framing `(`/`)` (and a truncation
/// `…`) alike, so a `bash` command and its brackets read as prominently as a
/// normal reply rather than the old dim grey. Claude-Code's noticeable tool
/// header; shared by every tool via [`tool_header_lines`].
pub(super) fn tool_args_color() -> Color {
    ai_color()
}

/// White (the normal reply colour) — a finished tool's **output** under the `⎿`
/// gutter (command/shell output), so it's as legible as a normal message rather
/// than dim grey. The `⎿` corner, the `Running…`/`Waiting…`/`(no output)`
/// placeholders and the `… +N lines` hint all stay [`tool_dim_color`].
pub(super) fn tool_output_color() -> Color {
    ai_color()
}

/// Dim grey — a tool's `⎿` gutter corner, its `Running…`/`Waiting…`/`(no output)`
/// placeholders and the `… +N lines` hint.
pub(super) fn tool_dim_color() -> Color {
    palette().dim
}

// ===== The task tools' live checklist (docs/tools/task-tools.md) =====

/// The checklist's status glyphs — Claude Code's `figures` trio: pending's
/// empty square, in-progress's filled square, completed's tick.
pub(super) const TASK_PENDING_GLYPH: &str = "◻";
pub(super) const TASK_IN_PROGRESS_GLYPH: &str = "◼";
pub(super) const TASK_COMPLETED_GLYPH: &str = "✔";

/// The in-progress glyph's colour — the system cyan (Claude Code paints its
/// filled square in the brand colour; cyan is this TUI's accent). The
/// subject beside it renders bold in the normal reply colour.
pub(super) fn task_in_progress_color() -> Color {
    system_color()
}

/// The completed glyph's green ([`tool_ok_color`]); the subject beside it is
/// dim and struck through — Claude Code's done row.
pub(super) fn task_completed_color() -> Color {
    tool_ok_color()
}

/// The dim `› blocked by #1, #2` suffix's marker (Claude Code's
/// `figures.pointerSmall`).
pub(super) const TASK_BLOCKED_MARKER: &str = "›";

/// The inset the **idle** task block sits at — the count line and its rows
/// (`docs/tools/task-tools.md`). Two spaces, the same inset the footer and the
/// queued messages use, so the resting screen reads as one column; in a turn
/// the rows take [`TOOL_RESULT_PREFIX`]'s `⎿` gutter instead.
pub(super) const TASK_IDLE_INDENT: &str = "  ";

/// The most checklist rows shown in the strip before the tail folds into a
/// dim `… +N pending` summary row (Claude Code caps at ten and prioritises
/// what is actionable — see `ui::tasks`).
pub(super) const TASK_MAX_ROWS: usize = 10;

// ===== The spinner tip (docs/screen/tips.md) =====

/// The label opening the tip row, after the `⎿` gutter
/// ([`TOOL_RESULT_PREFIX`]) — Claude Code's `Tip: `.
pub(super) const TIP_LABEL: &str = "Tip: ";

/// Dim grey — the whole tip row, gutter, label and text alike: Claude Code
/// dims it throughout, a hint beside the work rather than a line that
/// competes with it.
pub(super) fn tip_color() -> Color {
    tool_dim_color()
}

/// Green — an added (`+`) line in an `edit`/`write` diff cell (codex's diff
/// look, adapted to the `⎿` gutter; see `docs/tools/tools.md`).
pub(super) fn tool_diff_add_color() -> Color {
    tool_ok_color()
}

/// Red — a removed (`-`) line in an `edit`/`write` diff cell.
pub(super) fn tool_diff_del_color() -> Color {
    tool_fail_color()
}

/// Dark-green background tint of an added row in a numbered `edit`/`write`
/// cell (codex's dark-theme add tint): the syntax-coloured text reads over it
/// and the row pads to the full width, like the user-message block.
pub(super) fn tool_diff_add_bg() -> Color {
    palette().diff_add_bg
}

/// Dark-red background tint of a removed row (codex's dark-theme delete
/// tint); the removed text is additionally dimmed, codex-style.
pub(super) fn tool_diff_del_bg() -> Color {
    palette().diff_del_bg
}

/// Background tint of the **characters that changed** on an added row — the
/// character-level refinement's own colour (`docs/rendering/inline-diff.md`). A clearly
/// brighter green than the row's [`tool_diff_add_bg`], because the two are
/// read together: the muted row tint says *this line changed*, the bright mark
/// says *here*. Bright enough to find at a glance — which puts it at a middle
/// brightness, where a theme's dimmer syntax colours (a comment's grey above
/// all) can match it and vanish, so a changed run's ink is held to
/// [`INLINE_DIFF_MARK_MIN_CONTRAST`] against it.
pub(super) fn tool_diff_add_mark_bg() -> Color {
    palette().diff_add_mark_bg
}

/// Background tint of the characters that changed on a removed row — the
/// [`tool_diff_add_mark_bg`] twin over [`tool_diff_del_bg`].
pub(super) fn tool_diff_del_mark_bg() -> Color {
    palette().diff_del_mark_bg
}

/// The contrast every changed run's ink keeps against its mark, as a WCAG
/// ratio (`docs/rendering/inline-diff.md`). A syntax colour that already reads keeps
/// its colour. One that doesn't is lifted toward [`tool_diff_mark_ink`]
/// until it does. In Dracula a doc comment's grey sat on the added-text mark
/// at 1.0:1, the two the same brightness, so the words the edit changed
/// disappeared into their own highlight. 3:1 is how Dracula and Monokai set
/// a comment against their own backgrounds, and more than One Dark, Nord or
/// Solarized give theirs, so it is a contrast these themes already treat as
/// readable. WCAG's 4.5:1 for body text is out of reach on a mark this
/// bright for any ink but near-white.
pub(super) const INLINE_DIFF_MARK_MIN_CONTRAST: f32 = 3.0;

/// The ink a changed run is lifted toward when its syntax colour won't read
/// on its mark ([`INLINE_DIFF_MARK_MIN_CONTRAST`]): the theme's own text
/// colour, so a lifted run moves toward the ink the theme reads in.
pub(super) fn tool_diff_mark_ink() -> Color {
    ai_color()
}

/// How much of a `-`/`+` line pair must be **common** for the character-level
/// refinement to run at all, as a percentage of the longer line's
/// non-whitespace display columns (`docs/rendering/inline-diff.md`). Below it the two
/// lines are a replacement rather than an edit: there is no "what changed" to
/// point at, and marking most of the line is noisier than marking none of it,
/// so the row keeps its flat tint. Whitespace is excluded from the count so a
/// shared indent alone never reads as similarity.
pub(super) const INLINE_DIFF_MIN_COMMON_PCT: usize = 30;

/// The most token-LCS cells one refined pair will fill. The common prefix and
/// suffix are trimmed first, so a typical edit's changed middle is a token or
/// two however long the line; past this bound (a minified bundle line) the
/// whole middle is marked changed instead — the trimmed ends are still real
/// common context, so the answer stays honest and the live cell keeps
/// re-rendering inside its 32 ms frame.
pub(super) const INLINE_DIFF_MAX_CELLS: usize = 40_000;

/// The corner row of a `write` still being generated, before its first line
/// arrives — and, around the count, once lines do: `Writing 17 lines…`
/// (`docs/tools/write-streaming.md`). The count grows as the lines stream in; the
/// committed cell's `Wrote 17 lines to {path}` takes the row's place.
pub(super) const TOOL_WRITING: &str = "Writing…";
pub(super) const TOOL_WRITING_PREFIX: &str = "Writing ";
pub(super) const TOOL_WRITING_SUFFIX: &str = "…";

/// The dim note a `write` still being generated shows **in its path's
/// place**, `● Write(waiting for path…)`, until the path has closed
/// (`docs/tools/write-streaming.md` *Waiting for the path*). Some models write the
/// `content` first, so a whole file can stream while nothing names it, and a
/// bare `● Write` read like a call that takes no arguments. On a row too
/// narrow for it the note gives way to [`TOOL_HEADER_ELLIPSIS`].
pub(super) const TOOL_PATH_PENDING: &str = "waiting for path…";

/// The display-row budget — and ceiling — of a `read`/`write`/`edit` cell's
/// inline peek before the `… +N lines (ctrl+o to expand)` hint (Claude-Code's
/// ~10-row Write preview): the peek starts numbered lines while it has rows
/// of this budget left and shows each one whole when the rows left hold it;
/// the one line that needs more is cut on the last row with
/// [`FILE_PEEK_CUT_MARKER`], so no line, however long, carries the peek past
/// this many rows (`docs/rendering/long-lines.md` §8). A streaming `write`'s tail is
/// exactly this many rows (`docs/tools/write-streaming.md`).
pub(super) const FILE_PEEK_LINES: usize = 10;

/// The dim marker closing the last row the file peek keeps of a line it cuts
/// at [`FILE_PEEK_LINES`] — in the row's last column, on its tint — so a cut
/// line never reads as a line that ended (`docs/rendering/long-lines.md` §8).
pub(super) const FILE_PEEK_CUT_MARKER: &str = "…";

/// The model tools whose output is a file change — rendered as the numbered,
/// syntax-highlighted codex-style cell when the output is in the
/// `llm::tools` gutter format ([`file_cell_lines`]), or with the legacy
/// first-char `+`/`-` colouring when it isn't (old sessions, error bodies).
/// A `!` shell command is never one (its output is command output).
pub(super) const DIFF_TOOL_NAMES: [&str; 2] = ["Edit", "Write"];
/// The model tools whose output is **command output** — a shell run, streamed
/// and framed with an `Exit code: N` line. They render like the `!` shell cell
/// (a multi-line `⎿` peek, the frame stripped for display) and **tail** their
/// output live while running (`docs/tools/tool-streaming.md`): `bash`, and the
/// companions that are the same command's later steps — `bashsend`,
/// `bashwait`, `bashkill` (`docs/tools/bash-tools.md`) — and the legacy
/// `bash_session`. `bashlist`'s list is no command output: a generic tool
/// keeps the single collapsed peek line. The captured PowerShell launcher,
/// wait and kill share this rendering (`docs/architecture/windows.md`).
/// `agentoutput` joins them for the
/// same reason the companions do: a wait on it streams the agent's calls as
/// they start, and the cell tails them (`docs/agents/agent-tools.md`) — and so
/// does `mcptaskoutput`, whose cell shows what the server says its task is
/// doing (`docs/extensions/mcp-tasks.md`).
pub(super) const COMMAND_TOOL_NAMES: [&str; 10] = [
    "Bash",
    "BashSend",
    "BashWait",
    "BashKill",
    "BashSession",
    crate::llm::tools::POWERSHELL_DISPLAY,
    crate::llm::tools::POWERSHELL_WAIT_DISPLAY,
    crate::llm::tools::POWERSHELL_KILL_DISPLAY,
    "AgentOutput",
    crate::llm::mcp::TASK_OUTPUT_DISPLAY,
];

/// The dim closing row of a command cell whose session is still alive
/// (`docs/tools/interactive-shell.md`) — `{state} · session {id}`, in place of the
/// report's frame line, which is the model's: the program sits at a prompt,
/// sits at a password prompt, is still busy, or was ended by the call.
pub(super) const SESSION_WAITING_ROW: &str = "Waiting for input";
/// See [`SESSION_WAITING_ROW`] — a prompt reading a line with echo off.
pub(super) const SESSION_PASSWORD_ROW: &str = "Waiting for a password";
/// See [`SESSION_WAITING_ROW`].
pub(super) const SESSION_RUNNING_ROW: &str = "Still running";
/// See [`SESSION_WAITING_ROW`].
pub(super) const SESSION_STOPPED_ROW: &str = "Stopped";
/// The separator between a session row's state and its id.
pub(super) const SESSION_ROW_ID: &str = " · session ";

// --- Tool-output view (the Ctrl+O full-screen overlay) — codex's Ctrl+T
// transcript pager: a slash-tiled dim title row over a scrolling body (the
// full conversation transcript — every message plus every tool call's
// *complete* (expanded) output — with vi-style `~` filler rows past its end),
// closed by a `─` separator carrying the scroll percentage and two dim
// key-hint rows above a final blank row. ---

/// The pager's spaced-caps title, overlaid on the slash tiling as
/// `/ T R A N S C R I P T` (codex's transcript overlay header).
pub(super) const TOOL_VIEW_TITLE: &str = "T R A N S C R I P T";

/// Rows of chrome above the scrolling body (the slash-tiled title row).
pub(super) const TOOL_VIEW_TITLE_ROWS: u16 = 1;

/// Rows of chrome below the body: the `─` separator carrying the scroll
/// percentage, two key-hint rows, and the final blank row (codex's pager).
pub(super) const TOOL_VIEW_FOOTER_ROWS: u16 = 4;

/// First key-hint row under the separator (codex's pager hints, all dim),
/// with Ctrl+D's entry step: ←/→ open the previous or next entry — a
/// message, a tool call, a thought — at the window's top
/// (`docs/rendering/transcript-navigation.md`).
pub(super) const TOOL_VIEW_HINT_KEYS: &str =
    " ↑/↓ to scroll   ←/→ prev/next entry   pgup/pgdn to page   home/end to jump";

/// The first key-hint row while a backtrack preview highlights a user
/// message: ← and → step the highlight then ([`TOOL_VIEW_HINT_BACKTRACK`]
/// says so on the row under it), so this one names only the scroll keys.
pub(super) const TOOL_VIEW_HINT_SCROLL_KEYS: &str =
    " ↑/↓ to scroll   pgup/pgdn to page   home/end to jump";

/// The most header rows the transcript pins over a window that opens inside
/// a cell — the inline cell's own ceiling ([`TOOL_HEADER_MAX_ROWS`]), so a
/// wrapped command pins as the two rows the conversation showed it in, and a
/// taller header pins its first two, the second ending on
/// [`TOOL_HEADER_ELLIPSIS`] (`docs/rendering/transcript-navigation.md`).
pub(super) const TRANSCRIPT_PIN_MAX_ROWS: usize = TOOL_HEADER_MAX_ROWS;

/// Second key-hint row: every key that closes the overlay.
pub(super) const TOOL_VIEW_HINT_QUIT: &str = " q/esc/ctrl+o to quit";

/// Second key-hint row when idle Esc would instead **begin** the backtrack
/// preview (`App::overlay_esc_backtracks` — `docs/input/backtrack.md`): Esc is not
/// a quit key in that state, and promising it was ("I pressed Esc to exit
/// and got edit-previous-message") is the reported surprise this hint fixes.
/// Same three-space entry separator as [`TOOL_VIEW_HINT_KEYS`].
pub(super) const TOOL_VIEW_HINT_QUIT_EDIT: &str = " q/ctrl+o to quit   esc to edit prev";

/// Second key-hint row while a backtrack preview highlights a user message —
/// codex's highlighted-pager footer (`docs/input/backtrack.md`); it replaces
/// [`TOOL_VIEW_HINT_QUIT`], whose Esc meaning the preview takes over.
pub(super) const TOOL_VIEW_HINT_BACKTRACK: &str =
    " esc/← to edit prev   → to edit next   enter to edit message   q to cancel";

/// The vi-style filler marking body rows below the transcript's end.
pub(super) const TOOL_VIEW_FILL: &str = "~";

/// The dim placeholder shown when the transcript has nothing to list yet.
pub(super) const TOOL_VIEW_EMPTY: &str = "Nothing here yet.";

// --- Ctrl+D context-debug view (the third alternate-screen overlay) — the
// raw LLM context window (docs/context/context.md): the transcript pager's chrome
// (slash-tiled title, `~` filler, percentage separator, dim key hints) over
// a body listing exactly what the model is sent — the system prompt, then
// every derived context message, each opening on a lit role chip over its
// text hung on the tool cell's `⎿` gutter, the text **verbatim** (image
// placeholders and bracketed tool/shell/notice formats unrendered) with the
// attachment paths dim beneath. ---

/// The view's spaced-caps title, overlaid on the slash tiling.
pub(super) const CONTEXT_VIEW_TITLE: &str = "C O N T E X T";

/// Inside an agent session view the title goes on to name whose window it
/// is — `C O N T E X T · explore agent · Fetch the weather` — the type
/// before [`CONTEXT_VIEW_AGENT_SUFFIX`], then the task, the roster's own
/// naming. Nothing else on the page tells the lead's window from an agent's.
pub(super) const CONTEXT_VIEW_AGENT_SEPARATOR: &str = " · ";

/// See [`CONTEXT_VIEW_AGENT_SEPARATOR`].
pub(super) const CONTEXT_VIEW_AGENT_SUFFIX: &str = " agent";

/// First key-hint row — the transcript pager's ([`TOOL_VIEW_HINT_KEYS`]),
/// its step naming what every entry here is: a window of a few dozen
/// messages is thousands of rows, and ←/→ open the previous or next one at
/// the top.
pub(super) const CONTEXT_VIEW_HINT_KEYS: &str =
    " ↑/↓ to scroll   ←/→ prev/next message   pgup/pgdn to page   home/end to jump";

/// Second key-hint row: every key that closes the view.
pub(super) const CONTEXT_VIEW_HINT_QUIT: &str = " q/esc/ctrl+d to quit";

/// The dim placeholder when the context window is empty (no system prompt —
/// the dummy sends none — and nothing said yet).
pub(super) const CONTEXT_VIEW_EMPTY: &str = "Context is empty — send a message to fill it.";

/// Each entry's role chip label, by wire role — upper-case, so the row the
/// eye hunts for reads as a heading and never as a word of the text under
/// it (the lower-case `user:` tags it replaced did).
pub(super) const CONTEXT_ROLE_SYSTEM: &str = "SYSTEM";
pub(super) const CONTEXT_ROLE_USER: &str = "USER";
pub(super) const CONTEXT_ROLE_ASSISTANT: &str = "ASSISTANT";
pub(super) const CONTEXT_ROLE_TOOL: &str = "TOOL";

/// The padding inside a role chip's fill, either side of its label — the
/// agent label's own, so the chip reads as a tab rather than a smudge.
pub(super) const CONTEXT_CHIP_PAD: &str = " ";

/// Between a role chip and the dim facts beside it — one bare cell, the
/// chip's own padding already standing inside its fill.
pub(super) const CONTEXT_HEADER_GAP: &str = " ";

/// Between the facts of an entry header (`#4 · read · ≈120 tokens`) and of
/// the bottom rule's summary.
pub(super) const CONTEXT_DETAIL_SEPARATOR: &str = " · ";

/// The mark before an entry's position in the request.
pub(super) const CONTEXT_INDEX_MARK: &str = "#";

/// What the gutter shows for an entry with no text, no calls and no
/// attachments — an empty tool result still went over the wire, and a
/// header over nothing would read as a rendering bug.
pub(super) const CONTEXT_EMPTY_BODY: &str = "(empty)";

/// The fewest columns an entry's text keeps beside the [`TOOL_RESULT_PREFIX`]
/// gutter — room for one wide glyph. A terminal narrower than the gutter
/// plus this gives the gutter's columns back to the text.
pub(super) const CONTEXT_BODY_MIN_COLS: usize = 2;

/// The fewest body rows that may give their top one up to a **pinned
/// header** — the entry the window opens inside, named on its top row while
/// its own header is scrolled off (`docs/context/context.md`). Fewer, and the pin
/// would cost the very text it names.
pub(super) const CONTEXT_PIN_MIN_ROWS: usize = 3;

// --- The Ctrl+D view's classifier page (`docs/tools/permissions.md`) — Tab's
// other half: the same pager chrome over the bounded task context auto
// mode's classifier reads before every command and MCP call. ---

/// The view's spaced-caps title, overlaid on the slash tiling.
pub(super) const CLASSIFIER_VIEW_TITLE: &str = "C L A S S I F I E R";

/// The page-flip hint appended to the second key-hint row, naming the page
/// Tab would show — the view's only discovery affordance for its other half.
pub(super) const CONTEXT_VIEW_HINT_TAB_CLASSIFIER: &str = "   tab for classifier context";

/// …and the way back.
pub(super) const CONTEXT_VIEW_HINT_TAB_LLM: &str = "   tab for llm context";

/// The dim placeholder before anything is recorded (a fresh session, or a
/// backend that keeps no log — the dummy).
pub(super) const CLASSIFIER_VIEW_EMPTY: &str =
    "No classifier context yet — send a message to fill it.";

/// The dim note above the block in **auto** mode: the log is live, and this
/// is what the next verdict reads.
pub(super) const CLASSIFIER_VIEW_NOTE_AUTO: &str =
    "Auto mode — the classifier reads this before each command or MCP call.";

/// The same note in every other mode. The log is recorded in all of them (the
/// boundary feeds it per call, not per verdict), so a view that stayed silent
/// here would read as "the classifier is deciding this" when it is not.
pub(super) const CLASSIFIER_VIEW_NOTE_INACTIVE: &str =
    "Recorded every turn; consulted only in auto mode (shift+tab to switch).";

/// …and with the gate off entirely (`ALTER_ZERO_PERMISSIONS=0`), where no
/// verdict is ever asked for.
pub(super) const CLASSIFIER_VIEW_NOTE_OFF: &str =
    "Tool permissions are disabled — no classifier runs.";

/// The display-column budget for each section's opening paragraph in the
/// page's **abridged system prompt** (`ui::classifier_view::abridge_prompt`)
/// — three rows of an 80-column terminal, enough to read what a section is
/// about. The overflowing line is cut and closed with `…`; the section's
/// remaining lines fold into the counted row under it. Shown whole, the
/// rubric would push the live block the page exists for a hundred rows down
/// (`docs/tools/permissions.md`).
pub(super) const CLASSIFIER_PROMPT_PEEK_COLS: usize = 240;

/// The lead of the dim `… +N lines` row that counts a section's folded
/// lines — the tool cell's [`TOOL_MORE_PREFIX`] idiom at the page's own
/// indent and without its `(ctrl+o to expand)`, there being nothing to
/// expand it into.
pub(super) const CLASSIFIER_PROMPT_MORE_PREFIX: &str = "… ";

/// The classifier page's system prompt header fact: the page shows the
/// rubric's structure, not all of it, and the header says so where the
/// sibling page's says what an entry costs.
pub(super) const CLASSIFIER_PROMPT_ABRIDGED: &str = "abridged";

/// The classifier page's header facts naming what each entry holds — the
/// rubric every verdict is judged by, and the bounded task context it reads.
pub(super) const CLASSIFIER_PROMPT_META: &str = "classifier prompt";
pub(super) const CLASSIFIER_CONTEXT_META: &str = "task context";

/// The dim placeholder under the `## Action to review` header that closes
/// the page's `user:` message: the request's real shape ends on the one
/// action being judged, which is only known when a verdict is asked.
pub(super) const CLASSIFIER_ACTION_PLACEHOLDER: &str =
    "(the command or MCP call being judged — filled in when a verdict is asked)";

/// The label of an attachment row under a user entry's text.
pub(super) const CONTEXT_IMAGE_LABEL: &str = "image: ";

/// The prefix of a native tool-call row under an assistant entry —
/// `→ name(arguments)`, the model's request in the raw wire form.
pub(super) const CONTEXT_TOOL_CALL_PREFIX: &str = "→ ";

/// Between a tool call's closing `)` and its dim id — the id its `TOOL`
/// entry names too, so a parallel batch's results pair with their calls.
pub(super) const CONTEXT_CALL_ID_GAP: &str = "  ";

/// A role chip's ink — `on_accent`, the pair the agent session view's label
/// and the ask countdown already stand on ([`agent_view_label_fg`]), over
/// every role's fill: near-black on a dark theme's hues, Latte's pale `base`
/// on its darker ones, black on ANSI's named colours.
pub(super) fn context_chip_fg() -> Color {
    palette().on_accent
}

/// The ink of an entry's text, its call arguments included — the reply's
/// own ([`ai_color`]), so the raw window reads like the conversation it was
/// derived from rather than in the terminal's default foreground.
pub(super) fn context_text_color() -> Color {
    ai_color()
}

/// Role-chip fills — the tool palette's hues (user blue, assistant green,
/// system amber, tool-result purple) so the roles scan apart at a glance. The
/// blue was the running tool's until that went grey ([`tool_running_color`]);
/// a role chip is not a running state, so it keeps the hue as its own value.
pub(super) fn context_user_color() -> Color {
    palette().link
}

pub(super) fn context_assistant_color() -> Color {
    tool_ok_color()
}

pub(super) fn context_system_color() -> Color {
    palette().warning
}

/// The TOOL result chip's fill and the `→ name` head of a call row under an
/// assistant entry — a distinct purple so the native tool round-trip reads
/// apart from plain assistant text.
pub(super) fn context_tool_color() -> Color {
    palette().purple
}

// --- /resume session picker (the other alternate-screen overlay,
// docs/sessions/resume.md): the page title, the Filter/Status/Sort toolbar on
// its own row, the type-to-search line, one-line session rows (the age, then
// the title; Ctrl+O: the title over its age, directory and branch) in an
// inset list, and the bottom rule
// counting the selection over two rows of key hints — or, in the same frame,
// a session's whole transcript under its title (Ctrl+T). ---

/// The picker's title, in the page-title dress.
pub(super) const RESUME_TITLE: &str = "Resume a previous session";

/// The dim search-line placeholder while the query is empty.
pub(super) const RESUME_SEARCH_PLACEHOLDER: &str = "Type to search";

/// The search line's prefix once a query is typed.
pub(super) const RESUME_SEARCH_PROMPT: &str = "Search: ";

/// The dim list placeholder when nothing was ever saved.
pub(super) const RESUME_NO_SESSIONS: &str = "No sessions yet";

/// The dim list placeholder when the query matches nothing.
pub(super) const RESUME_NO_MATCH: &str = "No results for your search";

/// The dim list placeholder when sessions were saved, just none in this
/// directory, and nothing is typed: the `Cwd` filter hid them, not a search.
pub(super) const RESUME_NO_CWD_SESSIONS: &str = "No sessions in this directory";

/// The `Repo` filter's empty list: sessions saved, none of this repository.
pub(super) const RESUME_NO_REPO_SESSIONS: &str = "No sessions in this repository";

/// The `Archived` list when no session was ever put away.
pub(super) const RESUME_NO_ARCHIVED: &str = "No archived sessions";

/// The `Archived` list when sessions were put away, none from this directory.
pub(super) const RESUME_NO_ARCHIVED_CWD: &str = "No archived sessions in this directory";

/// The `Archived` list when sessions were put away, none of this repository.
pub(super) const RESUME_NO_ARCHIVED_REPO: &str = "No archived sessions in this repository";

/// The age column's width on a row's second line.
pub(super) const RESUME_AGE_WIDTH: usize = 12;

/// The inset of the title, toolbar and search rows, and of the list on each
/// side of the page.
pub(super) const RESUME_INDENT: &str = "  ";

/// The selected row's marker; unselected rows get spaces the same width.
pub(super) const RESUME_MARKER: &str = "› ";

/// What a row's second line prints before the branch its session began on.
pub(super) const RESUME_BRANCH_GLYPH: &str = "⎇ ";

/// The marker of the highlighted session while Ctrl+E has it expanded.
pub(super) const RESUME_EXPANDED_MARKER: &str = "⌄ ";

/// The expanded session's gutter down its details and messages…
pub(super) const RESUME_DETAIL_PIPE: &str = "│ ";

/// …and on its last line.
pub(super) const RESUME_DETAIL_LAST: &str = "└ ";

/// How wide a detail's label column is (`Directory:` and two spaces), so the
/// values line up.
pub(super) const RESUME_DETAIL_LABEL_WIDTH: usize = 12;

/// The expanded session's branch, when its file recorded none.
pub(super) const RESUME_NO_BRANCH: &str = "not recorded";

/// The expanded session's last line while its latest messages are read…
pub(super) const RESUME_EXCERPT_LOADING: &str = "Reading the latest messages…";

/// …when its tail holds no message to show…
pub(super) const RESUME_EXCERPT_EMPTY: &str = "No messages to show";

/// …and when its file could not be read.
pub(super) const RESUME_EXCERPT_UNREADABLE: &str = "Couldn't read this session's file";

/// The directory column's width bounds on a row's second line; between them
/// it takes half of what the age leaves, so the branches line up after it.
pub(super) const RESUME_CWD_MIN_WIDTH: usize = 16;
pub(super) const RESUME_CWD_MAX_WIDTH: usize = 72;

/// The gap after the directory column, before the branch (or, in a dense
/// row, the title).
pub(super) const RESUME_CWD_GAP: usize = 2;

/// The narrowest dense `/resume` row that gives a column to the directory;
/// a narrower one keeps every column past the age for the title.
pub(super) const RESUME_DENSE_CWD_MIN_ROW: usize = 60;

/// The most rows the page spends on anything but its list and its fixed
/// rows: the second hint row, the gap over the list, the blank row closing
/// the page, the gap over the search line and the gap under the title,
/// given in that order as the screen grows once the list keeps
/// [`RESUME_MIN_LIST_ROWS`]. Short of the second hint row, the first holds
/// the most needed keys of both.
pub(super) const RESUME_SPARE_ROWS: u16 = 5;

/// The page's rows that are never list nor spare: the title, toolbar and
/// search rows, the rule and the first hint row.
pub(super) const RESUME_CHROME_ROWS: u16 = 5;

/// The transcript preview's rows that are never transcript: the title, the
/// session's own line, the rule, the two hint rows and the closing blank.
pub(super) const RESUME_PREVIEW_CHROME_ROWS: u16 = 6;

/// The most blank rows the preview spends under its title and its session's
/// line; a short screen gives them to the transcript first.
pub(super) const RESUME_PREVIEW_MAX_GAPS: u16 = 2;

/// The preview's body while the conversation is read and rendered.
pub(super) const RESUME_PREVIEW_LOADING: &str = "Reading the conversation…";

/// The fewest list rows the page keeps before it spends a row on anything
/// else: two two-line sessions, the blank between them and an overflow row
/// at each end.
pub(super) const RESUME_MIN_LIST_ROWS: u16 = 7;

/// The fewest transcript rows the preview keeps before it spends a row on a
/// gap.
pub(super) const RESUME_PREVIEW_MIN_BODY_ROWS: u16 = 6;

/// The gap between the toolbar's controls: two columns, so all three, with
/// the Filter's `Repo`, fit an 80-column screen.
pub(super) const RESUME_TOOLBAR_GAP: &str = "  ";

/// The gap between the chosen values of the compact toolbar.
pub(super) const RESUME_TOOLBAR_COMPACT_GAP: &str = "  ";

/// What joins two key hints on a hint row.
pub(super) const RESUME_HINT_SEPARATOR: &str = " · ";

/// The selected row's background, under both its lines.
pub(super) fn resume_selected_bg() -> Color {
    palette().selection_bg
}

/// What Ctrl+A just did, in the search line's place: the success green.
pub(super) fn resume_notice_color() -> Color {
    palette().success
}

/// The Tab-focused toolbar control's chosen value: the accent chip, the
/// ↓-focused footer segment's pair.
pub(super) fn resume_focus_bg() -> Color {
    footer_focus_bg()
}

pub(super) fn resume_focus_fg() -> Color {
    footer_focus_fg()
}

/// The other control's chosen value: a quieter chip on the user bubble's
/// ground.
pub(super) fn resume_choice_bg() -> Color {
    user_bg_color()
}

pub(super) fn resume_choice_fg() -> Color {
    ai_color()
}

// --- Inline `/model` picker (docs/llm/llm.md). Unlike `/resume`, this one is
// **inline** — it replaces the composer in the bottom live region with its own
// `❯` search prompt over a scrolling model list, framed by top/bottom rules
// like the input box. The picker family's page (docs/architecture/view-flow.md *A
// picker's page*): a title over a dim subtitle, the search line, the rows
// with their `→` under the `❯`, the palette's cyan selection accent, a dim
// `[provider]` column, and a green ✓ on the active model. Below the list,
// the count, capabilities and key guide follow the /settings layout. ---

/// The two-space inset shared by every picker row (title, search, list rows,
/// hint) so the content sits off the frame's left edge.
pub(super) const MODEL_INDENT: &str = "  ";

/// What joins a terse hint's clauses (`↑↓ navigate  enter select  esc
/// close`): two spaces, which `model_view::terse_hint_row` gives up whole
/// clauses at on a narrow terminal.
pub(super) const TERSE_HINT_SEPARATOR: &str = "  ";

/// The column a list's **detail** hangs at — past [`MODEL_INDENT`] and the
/// [`MODEL_MARKER`]'s width, so the `(n/total)` counter, the highlighted
/// row's description and `/model`'s capability summary line up under the
/// row names they speak for, while the title, the search line and the hint
/// keep the frame's own inset.
pub(super) const MODEL_DETAIL_INDENT: &str = "    ";

/// The `/model` page's title, in the pages' title dress
/// (`header::page_title_line`).
pub(super) const MODEL_TITLE: &str = "Select model";

/// The dim line under the title: what a pick changes. A switch moves this
/// session's model and the directory's own entry, which a new session here
/// starts on (`docs/config/per-directory-state.md`, `docs/sessions/session-model.md`).
pub(super) const MODEL_SUBTITLE: &str = "Applies to this session and new ones in this directory";

/// The glyph a framed view's top and bottom rules repeat across the width
/// (`model_rule`). Named so the hidden-cursor seat can tell a rule row from
/// text: a page with no `❯` seats after its last text row and skips the
/// rule under it (`layout::menu_marker_seat`, `docs/architecture/view-flow.md`).
pub(super) const VIEW_RULE: &str = "─";

/// The search line's prompt glyph (cyan), the `❯` the query types after.
pub(super) const MODEL_PROMPT: &str = "❯ ";

/// Cyan — the `❯` prompt and the selected row (the palette-selection accent).
pub(super) fn model_selected_color() -> Color {
    menu_selected_color()
}

/// The selected row's marker in every picker's list — `/model`, `/login`,
/// `/settings`, `/skills`, `/theme`, `/mascot`, `/spinner` — at the frame's
/// inset, so it sits straight under the search line's `❯`, which stays the
/// only `❯` on the page. Unselected rows get spaces the same width
/// (`model_view::marked_row_head`).
pub(super) const MODEL_MARKER: &str = "→ ";

/// Light grey — an unselected model id (readable but quieter than the selection).
pub(super) fn model_id_color() -> Color {
    palette().text_muted
}

/// Dim — the `[provider]` tag, the counter, capability facts and hints.
pub(super) fn model_meta_color() -> Color {
    tool_dim_color()
}

/// Green — the ✓ marking the currently-active model (shares the tool-ok green).
pub(super) fn model_active_color() -> Color {
    tool_ok_color()
}

/// The mark appended to the active model's row.
pub(super) const MODEL_ACTIVE_MARK: &str = " ✓";

/// Maximum gap between the longest visible model id and the provider column.
pub(super) const MODEL_PROVIDER_GAP: usize = 4;
pub(super) const MODEL_PROVIDER_OPEN: &str = "[";
pub(super) const MODEL_PROVIDER_CLOSE: &str = "]";
pub(super) const MODEL_FAILURE_SEP: &str = " — ";
pub(super) const MODEL_ERROR_PREFIX: &str = "Error: ";
pub(super) const MODEL_SEARCH_PLACEHOLDER: &str = "Search by model or provider";

/// Facts after the highlighted model's name, in display order.
pub(super) const MODEL_CONTEXT_SUFFIX: &str = " context";
pub(super) const MODEL_REASONING: &str = "Reasoning";
pub(super) const MODEL_IMAGES: &str = "Image input";
pub(super) const MODEL_NO_IMAGES: &str = "No image input";
pub(super) const MODEL_FAST: &str = "Fast mode";

/// The most model rows shown at once; longer lists scroll to keep the selection
/// **centered** (`centered_window`) so the user sees the models above and below
/// it, not just up to the edge it last crossed. Seven: enough of a long
/// catalog to read the neighbourhood of a search, few enough that the page
/// leaves the conversation above it most of the terminal.
pub(super) const MODEL_MENU_MAX_ROWS: u16 = 7;

/// The list placeholder while the fetch is in flight.
pub(super) const MODEL_LOADING: &str = "Loading models…";

/// The list placeholder when the provider returned no models.
pub(super) const MODEL_NONE: &str = "No models available";

/// The list placeholder when the query matches nothing.
pub(super) const MODEL_NO_MATCH: &str = "No matching models";

/// The list placeholder when no provider is set up yet ([`ModelLoad::NeedsLogin`])
/// — shown cyan (an actionable hint, not a red error) pointing at `/login`.
/// It names no API key: `/login` also signs in to a subscription or connects
/// a local server, which has none (`docs/providers/local-models.md`).
pub(super) const MODEL_LOGIN_HINT: &str = "No provider set up yet — run /login to add one";

/// The counter's dim suffix while other providers are still being fetched (the
/// list shows what's landed so far and keeps growing). See `docs/llm/llm.md`.
pub(super) const MODEL_LOADING_MORE: &str = "loading more…";

/// The counter's dim note while the lists on screen — kept from an earlier
/// open — are being fetched again behind them: the `/usage` page's word
/// (`docs/llm/model-cache.md`).
pub(super) const MODEL_REFRESHING: &str = "refreshing…";

/// What leads the note saying how old the lists on screen are
/// (`updated 2h ago`).
pub(super) const MODEL_UPDATED: &str = "updated ";

/// How old, in seconds, the oldest list on screen must be before the page
/// says so — and offers Ctrl+R. A list listed a moment ago has no age worth
/// reading, and asking for it again would bring back the same rows, so a
/// page fresh off the network stays the page it always was.
pub(super) const MODEL_AGE_SHOWN_SECS: i64 = 60;

/// The key guide sheds movement first, then refresh, then selection.
/// Esc always describes its current action when the words fit.
pub(super) const MODEL_MOVE_HINT: (&str, u8) = ("↑/↓ to navigate", 3);
pub(super) const MODEL_SELECT_HINT: (&str, u8) = ("Enter to select", 1);
pub(super) const MODEL_REFRESH_HINT: (&str, u8) = ("Ctrl+R to refresh", 2);
pub(super) const MODEL_RETRY_HINT: (&str, u8) = ("Ctrl+R to try again", 2);
pub(super) const MODEL_CLEAR_HINT: (&str, u8) = ("Esc to clear", 0);
pub(super) const MODEL_CLOSE_HINT: (&str, u8) = ("Esc to close", 0);

/// What a provider whose fetch failed with nothing of it to show is noted
/// as, in red — `GitHub Copilot unavailable`.
pub(super) const MODEL_UNAVAILABLE: &str = "unavailable";

/// What a provider whose kept list could not be refreshed is noted as —
/// `OpenRouter not refreshed`, beside the rows it still shows.
pub(super) const MODEL_NOT_REFRESHED: &str = "not refreshed";

/// Use the `/usage` page's amber for a failed refresh with usable rows.
pub(super) fn model_stale_color() -> Color {
    usage_warn_color()
}

/// Cap diagnostics below usable models so a long server response cannot
/// push the choices off screen.
pub(super) const MODEL_ERROR_MAX_ROWS: u16 = 3;

// --- The `/login` onboarding flow (docs/llm/llm.md). An inline flow sharing the
// model picker's framed look and colours: the root asks how you sign in under
// a title (no filter — three rows are a question), the lists below it are the
// `/skills` page over accounts, keys and servers, and the key step collects
// the key masked. All styling reuses the `MODEL_*` consts (indent, `❯` prompt,
// cyan selection, dim meta, green ✓, `→` marker) and the status list's
// geometry (`SETTINGS_VALUE_GAP`, `SKILLS_PREVIEW_*`) plus the `LOGIN_*`
// strings below. ---

/// What a provider / subscription row says about itself: whether this session
/// can actually reach it. Both states are **spelled out**, where a bare row
/// used to mean "no key yet" — a fact the reader could only take from the
/// *absence* of a mark two columns further right, which is a poor way to
/// answer the one question a sign-in list is opened to answer.
///
/// Split into a **mark** and a **label** because they are coloured
/// differently. The `✔` keeps the green the `/model` picker's ✓ wears
/// ([`model_active_color`]) — it is the thing worth finding down a list of
/// names — while its word and the `◯` stay dim ([`model_meta_color`]): a
/// status is a fact about a row rather than an alert, and colouring the whole
/// tail made a list of facts read as a column of them.
pub(super) const LOGIN_CONFIGURED_MARK: &str = "✔";
pub(super) const LOGIN_CONFIGURED_LABEL: &str = "configured";
pub(super) const LOGIN_UNCONFIGURED_MARK: &str = "◯";
pub(super) const LOGIN_UNCONFIGURED_LABEL: &str = "unconfigured";

/// The lists' titles, each a picker's `Select {thing}`.
pub(super) const LOGIN_ACCOUNT_TITLE: &str = "Select account";
pub(super) const LOGIN_PROVIDER_TITLE: &str = "Select provider";
pub(super) const LOGIN_LOCAL_TITLE: &str = "Select local server";

/// The dim line under a list's title, around the real `.env` path
/// (`onboarding.env_path`): what a choice saves, where, and how far it
/// reaches — `Keys are saved to ~/.alter-zero/.env for all directories`.
pub(super) const LOGIN_ACCOUNT_SAVED: &str = "Sign-ins are saved to";
pub(super) const LOGIN_PROVIDER_SAVED: &str = "Keys are saved to";
pub(super) const LOGIN_LOCAL_SAVED: &str = "Addresses are saved to";
pub(super) const LOGIN_SAVED_REACH: &str = "for all directories";

/// What an empty search line says typing searches — `/skills`' words, over
/// the same two parts of a row.
pub(super) const LOGIN_SEARCH_PLACEHOLDER: &str = SKILLS_SEARCH_PLACEHOLDER;

/// What Esc does in a list being searched, in place of the hint's last
/// clause: it clears the search before it leaves.
pub(super) const LOGIN_CLEAR_HINT: &str = "esc clear search";

/// The method step's title — the root's question, over its three ways in —
/// and the dim line under it. "Login" is the command's own word and the
/// sign-in method choice's (`Select ChatGPT Codex login method`), so the two
/// questions read alike.
pub(super) const LOGIN_METHOD_TITLE: &str = "Select login method";
pub(super) const LOGIN_METHOD_SUBTITLE: &str = "Connect a model provider for all directories";

/// The dim hint under the method step (the root: Esc closes).
pub(super) const LOGIN_METHOD_HINT: &str = EXPORT_HINT;

/// What stands for a way in the provider file declares nothing for — a file
/// that stands alone may (`docs/providers/user-providers.md`): under the root's
/// rows while it is highlighted, and in the place of its list.
pub(super) const LOGIN_NONE_DECLARED: &str = "None in your provider file";

/// The dim hint under the account list.
pub(super) const LOGIN_SUBSCRIPTION_HINT: &str = "↑↓ navigate  enter sign in  esc back";

/// The dim hint under the API-key provider list.
pub(super) const LOGIN_PROVIDER_HINT: &str = "↑↓ navigate  enter select  esc back";

/// The dim hint under the local server list (`docs/providers/local-models.md`).
pub(super) const LOGIN_LOCAL_HINT: &str = "↑↓ navigate  enter connect  esc back";

/// The list placeholder when the local server filter matches nothing.
pub(super) const LOGIN_NO_LOCAL_MATCH: &str = "No matching servers";

/// The list placeholder when the account filter matches nothing.
pub(super) const LOGIN_NO_ACCOUNT_MATCH: &str = "No matching accounts";

// --- The sign-in method choice (docs/providers/chatgpt.md). A subscription offering two
// ways in — ChatGPT Codex's browser flow, or a device code for a headless
// machine — asks which before opening a page: a title naming the account over
// its description and two rows in the root's own dress, and no filter, since
// a question with two answers is not searched. ---

/// The choice's title, around the account's name:
/// `Select ChatGPT Codex login method`.
pub(super) const LOGIN_SIGNIN_METHOD_TITLE_PREFIX: &str = "Select ";
pub(super) const LOGIN_SIGNIN_METHOD_TITLE_SUFFIX: &str = " login method";

/// What each way in will ask for, under the rows while it is highlighted:
/// "headless" is a word, and this is what it means.
pub(super) const LOGIN_BROWSER_DETAIL: &str = "Open a link in a browser on this machine.";
pub(super) const LOGIN_DEVICE_DETAIL: &str = "Enter a one-time code in a browser on any device.";

/// The dim hint under the choice: Esc steps back to the account list.
pub(super) const LOGIN_SIGNIN_METHOD_HINT: &str = LOGIN_PROVIDER_HINT;

// --- The device-code page (docs/providers/copilot.md). A subscription sign-in shows the
// provider's one-time code in the boxed pages' box (`donate_view::value_box`)
// under the URL to enter it at, and waits. No browser is launched — the URL is
// text the user opens themselves. ---

/// The device page's title prefix — `Sign in to {provider}`.
pub(super) const DEVICE_TITLE_PREFIX: &str = "Sign in to ";

/// The device page's instruction, in two rows: `Visit {uri}` then this.
pub(super) const DEVICE_VISIT_PREFIX: &str = "Visit ";
pub(super) const DEVICE_ENTER_LINE: &str = "and enter this one-time code";
/// The same row when the link already carries the code (xAI's prefilled
/// page, `docs/providers/xai.md`): the user lands on it typed, and only confirms it.
pub(super) const DEVICE_CONFIRM_LINE: &str = "and confirm this one-time code";

/// A **browser** sign-in's twin of the pair above (`docs/providers/chatgpt.md`): there
/// is no code to follow the link, because the browser redirects back to this
/// process on its own. The URL takes the row **bare** — it is an OSC 8
/// hyperlink (`docs/rendering/links.md`), and a verb in front of a clickable link is a
/// word doing nothing but pushing the target off the start of its own row —
/// so only the row beneath it is needed, saying what happens next instead of
/// pointing at a box that isn't there.
pub(super) const DEVICE_RETURN_LINE: &str = "Sign in there — this window continues by itself";

/// The boxed pages' box, and the code's: its extra indent past
/// [`MODEL_INDENT`], and its rounded corners.
pub(super) const DEVICE_BOX_INDENT: &str = "   ";
pub(super) const DEVICE_BOX_TOP_LEFT: &str = "╭";
pub(super) const DEVICE_BOX_TOP_RIGHT: &str = "╮";
pub(super) const DEVICE_BOX_BOTTOM_LEFT: &str = "╰";
pub(super) const DEVICE_BOX_BOTTOM_RIGHT: &str = "╯";
pub(super) const DEVICE_BOX_HORIZONTAL: &str = "─";
pub(super) const DEVICE_BOX_VERTICAL: &str = "│";
/// The padding inside the box, each side of the value.
pub(super) const DEVICE_BOX_PAD: &str = "  ";

/// The code in its box and a browser page's bare link — bright, the one thing
/// on the page to transcribe or open.
pub(super) fn device_code_color() -> Color {
    ai_color()
}

/// The verification URL — **dim**, like the sentence under it. The one thing
/// on this page the eye should land on is the code in its box; an accented URL
/// competed with it, and the URL is an instruction rather than a choice. It is
/// still a clickable hyperlink; the underline is what says so, which is why
/// linking it does not repaint it (`docs/rendering/links.md`).
pub(super) fn device_uri_color() -> Color {
    model_meta_color()
}

/// The status line's two states, and the countdown clause appended to the wait.
pub(super) const DEVICE_STARTING: &str = "Requesting a code…";
pub(super) const DEVICE_WAITING: &str = "Waiting for approval…";
pub(super) const DEVICE_EXPIRES_PREFIX: &str = " · expires in ";
pub(super) const DEVICE_EXPIRED: &str = " · code expired";

/// A browser sign-in's twin of the two states above: nothing is requested
/// from a provider first (the link is built locally), and what is waited on
/// is the browser coming back, not a code being approved.
pub(super) const DEVICE_LINK_STARTING: &str = "Opening the sign-in…";
pub(super) const DEVICE_LINK_WAITING: &str = "Waiting for the browser…";
pub(super) const DEVICE_LINK_EXPIRED: &str = " · timed out";

/// The dim hint under the sign-in page — the code page's, and the browser
/// page's, which copies the link instead.
pub(super) const DEVICE_HINT: &str = "c copy code  esc cancel";
pub(super) const DEVICE_LINK_HINT: &str = "c copy link  esc cancel";
/// …before there is either, when `c` would do nothing…
pub(super) const DEVICE_STARTING_HINT: &str = "esc cancel";
/// …and once the sign-in has failed: nothing is left to copy or to cancel.
pub(super) const DEVICE_FAILED_HINT: &str = "esc back";

/// Where the device page's **hidden** cursor parks — the frame's first content
/// row, the title, straight under the top rule (`docs/architecture/view-flow.md`).
///
/// The caret is invisible here ([`cursor_visible`]), but a terminal with a
/// cursor-trail animation (kitty and kin) still animates toward wherever it is
/// *seated*, and this page re-arms a frame every second to tick its countdown.
/// So the seat must be somewhere harmless and somewhere **still**: the code
/// box is neither — anything the emulator paints at the cursor lands on the
/// one thing the page exists to be read from, and the box's row moves when the
/// page grows from the waiting shape to the full one.
pub(super) const DEVICE_CURSOR_ROW: u16 = 1;

/// The dim line under a form's title, around the variable its answer is
/// saved under and the real `.env` path: `Saved as OPENROUTER_API_KEY in
/// ~/.alter-zero/.env`. `/logout` says it of the highlighted credential.
pub(super) const LOGIN_SAVED_AS: &str = "Saved as";
pub(super) const LOGIN_SAVED_IN: &str = "in";

/// The dim hint under the key-entry field.
pub(super) const LOGIN_KEY_HINT: &str = "Enter to save · Esc to go back";

/// What the key step's link is introduced by: the page a **key** is created
/// on.
pub(super) const LOGIN_KEY_URL_PREFIX: &str = "Create a key at ";

// --- The local server page (docs/providers/local-models.md): `/login` → Use a local
// model → a server. The key step's frame around an address field shown as
// typed, a connection test whose verdict lands under the field, and — for a
// server that wants one — a masked token field. ---

/// What a local server's link is introduced by: there is no key to create,
/// so it points at where the server itself comes from.
pub(super) const LOGIN_INSTALL_URL_PREFIX: &str = "Install it from ";

/// The hint under an address or token field: Enter tests the connection,
/// and saves only what passes.
pub(super) const LOGIN_SERVER_HINT: &str = "Enter to test and save · Esc to go back";

/// The hint under an address the provider block fixes — there is nothing to
/// save, only the connection to test.
pub(super) const LOGIN_FIXED_SERVER_HINT: &str = "Enter to test · Esc to go back";

/// The hint while a connection test runs: the page waits, Esc stops it.
pub(super) const LOGIN_TESTING_HINT: &str = "Esc to stop the test";

/// The dim row under the field while a connection test runs.
pub(super) const LOGIN_TESTING: &str = "Testing the connection…";

/// The dim placeholder in an empty token field.
pub(super) const LOGIN_TOKEN_PLACEHOLDER: &str = "Paste the token, then press Enter";

/// The dim placeholder shown in the key field before anything is entered.
pub(super) const LOGIN_KEY_PLACEHOLDER: &str = "Paste your API key, then press Enter";

/// The glyph each entered key character is masked to.
pub(super) const LOGIN_MASK_CHAR: char = '•';

/// The list placeholder when the provider filter matches nothing.
pub(super) const LOGIN_NO_MATCH: &str = "No matching providers";

/// The most rows a list shows at once (longer lists scroll to keep the
/// selection **centered**, like the `/model` list — `centered_window`): one
/// more than `providers.toml` ships of keyed providers or accounts, so a
/// provider of the user's own scrolls none of them away.
pub(super) const LOGIN_MENU_MAX_ROWS: u16 = 8;

// /logout uses /login's list and /archive's safe confirmation (docs/providers/logout.md).
pub(super) const LOGOUT_TITLE: &str = "Sign out";
pub(super) const LOGOUT_SUBTITLE: &str =
    "Remove a saved API key or OAuth sign-in for all directories";
/// What typing searches there: a credential's name, or the variable it is in.
pub(super) const LOGOUT_SEARCH_PLACEHOLDER: &str = "Search by name or variable";
pub(super) const LOGOUT_API_KEY: &str = "API key";
pub(super) const LOGOUT_OAUTH: &str = "OAuth";
pub(super) const LOGOUT_SHELL: &str = "shell";
pub(super) const LOGOUT_HINT: &str = EXPORT_HINT;
pub(super) const LOGOUT_CONFIRM_HINT: &str = LOGIN_PROVIDER_HINT;
pub(super) const LOGOUT_CANCEL: &str = ASK_CANCEL_LABEL;
pub(super) const LOGOUT_CANCEL_DESC: &str = "Keep the saved credential and return to the list.";
pub(super) const LOGOUT_SIGN_OUT: &str = "Sign out";
pub(super) const LOGOUT_DESC: &str = "Remove the local copy. Access at the provider stays valid.";
pub(super) const LOGOUT_QUESTION: &str = "Sign out of ";
pub(super) const LOGOUT_REMOVE: &str = "Remove";
pub(super) const LOGOUT_FROM: &str = "from";
pub(super) const LOGOUT_UNSET: &str = "To sign out, unset";
pub(super) const LOGOUT_RESTART: &str = "in your shell and restart.";
pub(super) const LOGOUT_OVERRIDE: &str = "Your shell still supplies";
/// The fact after a row's kind when the session's model runs on it.
pub(super) const LOGOUT_IN_USE: &str = "in use";
/// The question's warning when Sign out leaves the session's model with no
/// credential, so the session switches to the offline demo.
pub(super) const LOGOUT_TO_DEMO: &str =
    "The session runs on it, so it switches to the offline demo.";

// --- The inline `/settings` menu (docs/config/settings.md): the page `/skills`
// and `/login` share (`model_view::StatusListPage`), with the settings under
// their groups' headings and, under the highlighted one's name, the values it
// offers as the ask modal's chips. Every mark and colour is the family's. ---

/// The `/settings` page's title, in the pages' title dress.
pub(super) const SETTINGS_TITLE: &str = "Settings";

/// The dim line under the title: what a change does and how far it reaches.
/// Most rows are the directory's; the tips, the update check and telemetry
/// are the user's (`docs/config/per-directory-state.md`), and the line says
/// so while one of them is highlighted.
pub(super) const SETTINGS_SUBTITLE: &str = "Changes apply at once and are saved for this directory";
pub(super) const SETTINGS_SUBTITLE_PER_USER: &str =
    "Changes apply at once and are saved for every directory";

/// What the empty search field says a search finds a setting by.
pub(super) const SETTINGS_SEARCH_PLACEHOLDER: &str = SKILLS_SEARCH_PLACEHOLDER;

/// The most setting rows shown at once over a preview stacked under them; a
/// longer (or unfiltered) list scrolls to keep the selection **centered**,
/// like the `/model` list. Five: the counter under them says how many more
/// there are, and a search finds any of them by its label or its description.
pub(super) const SETTINGS_MENU_MAX_ROWS: u16 = 5;

/// …and with the preview beside them, where a list half its height would
/// leave a hole under itself: with the counter, as tall as the tallest
/// preview there is, so the page keeps one height at every setting. It is
/// also the first group whole under its heading, which the page opens on.
pub(super) const SETTINGS_BESIDE_MAX_ROWS: u16 = 9;

/// The narrowest preview laid beside the list: with the list's 43 columns
/// and the gap, a terminal of 80.
pub(super) const SETTINGS_PREVIEW_MIN_COLS: usize = 33;

/// The value column: a mark, its gap, and the longest value there is
/// (`thread + project`), so no change, search or scroll moves the preview
/// beside it. A longer value is `…`-cut there and whole in the preview.
pub(super) const SETTINGS_VALUE_COLS: usize = 2 + 16;

/// The list rows a **compact** page shows — the page a picker builds instead
/// of its whole one on a terminal too short for that. codex's minimum result
/// rows (`selection_picker_layout.rs`): what is optional yields first — a
/// description, a preview, the counter, then a header — so the search line,
/// these rows and the hint stay on screen. One size for the whole family, so
/// every short page reads the same (`docs/architecture/view-flow.md`).
pub(super) const COMPACT_LIST_ROWS: u16 = 3;

/// The fewest list rows that have room for the groups' headings among them
/// (`/settings`). A shorter window lists its rows bare.
pub(super) const GROUPED_LIST_MIN_ROWS: u16 = 5;

/// Columns between the longest visible label and the value column, so the
/// values line up in a block (the palette's `MENU_DESC_COL` idea, sized to the
/// visible rows rather than pinned).
pub(super) const SETTINGS_VALUE_GAP: usize = 3;

/// The marks a value stands behind, `/skills`' for one that is on or off and
/// `/plugins`' for one this session can't have. Any other value has a blank,
/// so its words line up under theirs.
pub(super) const SETTINGS_ON_MARK: &str = SKILLS_ON_MARK;
pub(super) const SETTINGS_OFF_MARK: &str = SKILLS_OFF_MARK;
pub(super) const SETTINGS_UNAVAILABLE_MARK: &str = PLUGINS_UNAVAILABLE_MARK;
pub(super) const SETTINGS_BLANK_MARK: &str = " ";

/// Light grey — a value that is doing something (`on`, a retry count, a
/// temperature): readable, and the same weight an unselected model id
/// carries.
pub(super) fn settings_value_color() -> Color {
    model_id_color()
}

/// Dim — a value that is *off*, unset (`default`) or unavailable, so a
/// glance down the column shows what is actually doing something.
pub(super) fn settings_value_off_color() -> Color {
    model_meta_color()
}

/// The values rendered in the dim "off" colour — `never` being the **Ask
/// timeout** and **Auto recap** rows' (no clock runs, `docs/tools/ask.md`,
/// `docs/slash-commands/recap.md`), `0` **Error retry**'s and `no limit`
/// **Max tool calls**'.
pub(super) const SETTINGS_OFF_VALUES: &[&str] = &[
    crate::settings::OFF_LABEL,
    SETTINGS_DEFAULT_VALUE,
    "0",
    crate::settings::NO_LIMIT_LABEL,
    crate::settings::ASK_TIMEOUT_NEVER_LABEL,
];

/// The value that is itself called `default` (**Temperature**'s), which the
/// tag would only say twice.
pub(super) const SETTINGS_DEFAULT_VALUE: &str = "default";

/// The dim tag on the chip of the value a fresh directory starts on.
pub(super) const SETTINGS_DEFAULT_TAG: &str = "(default)";

/// What stands where the chips would, before why there are none
/// (`SettingKey::unavailable_reason`).
pub(super) const SETTINGS_UNAVAILABLE_LEAD: &str = "Unavailable — ";

/// What the keys do to the highlighted setting, and the shorter form a
/// narrow terminal has room for beside the key that closes.
pub(super) const SETTINGS_CHANGE_HINT: (&str, u8) = ("←/→ or Enter/Space to change", 1);
pub(super) const SETTINGS_CHANGE_HINT_SHORT: (&str, u8) = ("Enter/Space to change", 1);

/// The list placeholder when the search matches no setting.
pub(super) const SETTINGS_NO_MATCH: &str = "No matching settings";

// --- the inline /skills menu (docs/extensions/skills.md) ---

/// Name columns to preserve before a narrow list drops the status words.
pub(super) const SKILLS_MIN_NAME_COLS: usize = 8;
/// A long skill name may take this many columns beside the preview. Its
/// complete composer mention wraps in the preview itself.
pub(super) const SKILLS_PREVIEW_NAME_MAX: usize = 22;
/// Room for a readable description alongside the list.
pub(super) const SKILLS_PREVIEW_MIN_COLS: usize = 36;

/// The page's title, in the pages' one title dress
/// (`header::page_title_line`) — the headline `/hooks` and `/mcp` open on.
pub(super) const SKILLS_TITLE: &str = "Skills";

/// The value column's two states, the second dim as a setting's `off` is —
/// one look down the column shows what is live.
pub(super) const SKILLS_ON_VALUE: &str = "enabled";
pub(super) const SKILLS_OFF_VALUE: &str = "disabled";

/// The mark leading each value — `✔ enabled`, `◯ disabled` — the `/login`
/// rows' own pair, so the two lists that answer "is this on?" answer it with
/// one glyph. The check alone is green ([`model_active_color`]): it is what
/// the eye hunts for down a column of names, while the circle stays dim.
pub(super) const SKILLS_ON_MARK: &str = LOGIN_CONFIGURED_MARK;
pub(super) const SKILLS_OFF_MARK: &str = LOGIN_UNCONFIGURED_MARK;

/// The empty search field advertises both searchable parts of a skill.
pub(super) const SKILLS_SEARCH_PLACEHOLDER: &str = "Search by name or description";

/// Actions offered in the footer, chosen for the search and available width.
pub(super) const SKILLS_HINT_MOVE: &str = "↑↓ move";
pub(super) const SKILLS_HINT_TOGGLE: &str = "Space/Enter toggle";
pub(super) const SKILLS_HINT_TOGGLE_SHORT: &str = "Enter toggle";
pub(super) const SKILLS_HINT_CLEAR: &str = "Esc clear search";
pub(super) const SKILLS_HINT_CLOSE: &str = "Esc close";
pub(super) const SKILLS_HINT_ESC: &str = "Esc";

/// The list placeholder when the search matches no skill.
pub(super) const SKILLS_NO_MATCH: &str = "No matching skills";

/// The list placeholder when **nothing was discovered** — an empty list's only
/// real question is "where should I put one?", so the answer is the row.
pub(super) const SKILLS_NONE_FOUND: &str = "No skills found. Add one at:";
pub(super) const SKILLS_NO_ROOTS: &str = "No skills found";

/// The note under the search line when skills are off for the whole session
/// (the `/settings` **Skills** row): the rows still browse and toggle, but
/// nothing here reaches the model until that row goes back on. The `/hooks`
/// menu's disabled-note rule.
pub(super) const SKILLS_SESSION_OFF: &str =
    "Skills are off for this session — turn them on in /settings";

/// What stands before the name of the MCP server a skill is from, under its
/// title (`docs/extensions/mcp-skills.md`). The prompt that asks about
/// loading one says it in the same words (`llm::skill::SkillRun`).
pub(super) const MCP_ORIGIN_LABEL: &str = "From the MCP server ";

// --- the inline /mascot picker (docs/screen/mascot.md). The /theme picker's
// layout over the mascot catalog: the family's header, frame and `❯` search
// line, the rows with the family's `→`, and the live banner preview, drawn by
// the header's own builder so it can never disagree with the real thing,
// laid BESIDE the list once the terminal has the room and stacked under it
// when it doesn't. ---

/// The page's title, in the pages' title dress.
pub(super) const MASCOT_TITLE: &str = "Select mascot";

/// The dim line under the title: what a mascot is and where the choice is
/// kept (`docs/config/per-directory-state.md`).
pub(super) const MASCOT_SUBTITLE: &str = "The startup banner's art — saved for this directory";

/// What the empty search field matches, the `/theme` picker's words.
pub(super) const MASCOT_SEARCH_PLACEHOLDER: &str = THEME_SEARCH_PLACEHOLDER;

/// The list placeholder when the search matches no mascot.
pub(super) const MASCOT_NO_MATCH: &str = "No matching mascots";

/// The cap on the picker's visible list rows — the settings window's size,
/// so the six-mascot catalog windows by one row, which the counter under it
/// names.
pub(super) const MASCOT_MENU_MAX_ROWS: u16 = SETTINGS_MENU_MAX_ROWS;

/// Columns between the list column and the preview beside it — the
/// `/theme` picker's gap.
pub(super) const MASCOT_PREVIEW_GAP: usize = THEME_PREVIEW_GAP;

/// The narrowest preview column the side-by-side page lays out: the banner
/// keeps its art beside its title and its
/// `/ commands  @ files  ? shortcuts` hint whole (43 columns beside the
/// widest art, the banner's widest row) and every caption reads whole
/// (37), the cwd row `…`-cut past that as the banner always cuts it. A
/// terminal with less than the list, the gap and this stacks the preview
/// under the list.
pub(super) const MASCOT_PREVIEW_MIN_COLS: usize = 43;

// --- the inline /spinner picker (docs/screen/spinner.md). The /theme picker's
// layout over the spinner-style catalog: the family's header, frame and `❯`
// search line, the rows with the family's `→` and a name column that leaves
// room for each row's live spinner, and the live status-line preview laid
// BESIDE the list once the terminal has the room and stacked under it when
// it doesn't. The styles' own glyphs, sizes and times sit with the status
// indicator's consts below (`SPINNER_TIDE_*` … `SPINNER_BARS_*`). ---

/// The page's title, in the pages' title dress.
pub(super) const SPINNER_TITLE: &str = "Select spinner";

/// The dim line under the title: what a spinner is and where the choice is
/// kept (`docs/config/per-directory-state.md`).
pub(super) const SPINNER_SUBTITLE: &str = "The status line's animation — saved for this directory";

/// What the empty search field matches, the `/theme` picker's words.
pub(super) const SPINNER_SEARCH_PLACEHOLDER: &str = THEME_SEARCH_PLACEHOLDER;

/// The list placeholder when the search matches no style.
pub(super) const SPINNER_NO_MATCH: &str = "No matching spinners";

/// The cap on the picker's visible list rows — the settings window's size,
/// so the catalog windows around the highlighted style, the counter under it
/// naming where it stands.
pub(super) const SPINNER_MENU_MAX_ROWS: u16 = SETTINGS_MENU_MAX_ROWS;

/// Columns between the widest style name in the catalog and the spinner
/// column, so the live spinners line up down the list.
pub(super) const SPINNER_MENU_GAP: usize = 3;

/// Columns between the list column and the preview beside it — the
/// `/theme` picker's gap.
pub(super) const SPINNER_PREVIEW_GAP: usize = THEME_PREVIEW_GAP;

/// The narrowest preview column the side-by-side page lays out: the sample
/// status line reads whole as the page opens (`Hatching… (0s · esc to
/// interrupt)` behind the eight-cell track), the `/theme` sample's width. A terminal with less than the list, the gap and this stacks the
/// preview under the list.
pub(super) const SPINNER_PREVIEW_MIN_COLS: usize = THEME_PREVIEW_MIN_COLS;

// --- The `/effort` slider (docs/slash-commands/effort.md): the active model's thinking
// levels on one track, the family's frame, header and dim chrome around
// it. No list and no search line — a slider is adjusted, not searched. ---

/// The page's title, in the pages' title dress.
pub(super) const EFFORT_TITLE: &str = "Thinking effort";

/// The dim line under the title, around the model's name: `How much gpt-5.5
/// thinks before it answers`.
pub(super) const EFFORT_SUBTITLE_LEAD: &str = "How much ";
pub(super) const EFFORT_SUBTITLE_TAIL: &str = " thinks before it answers";

/// What the subtitle adds while a turn runs: a confirmed level rides the
/// *next* request, and the turn already streaming keeps the one it started
/// with (`docs/llm/reasoning.md`).
pub(super) const EFFORT_SUBTITLE_MID_TURN: &str = ", from the next message on";

/// The subtitle's subject before the boundary has named the model.
pub(super) const EFFORT_MODEL_FALLBACK: &str = "the model";

/// The key hint closing the page, `d` taking the knob to the default.
pub(super) const EFFORT_HINT: &str =
    "←/→ to adjust · d for default · Enter to confirm · Esc to cancel";

/// The hint where [`EFFORT_HINT`] does not fit: the `d` clause goes, so the
/// three the page cannot be used without stay whole.
pub(super) const EFFORT_HINT_SHORT: &str = "←/→ to adjust · Enter to confirm · Esc to cancel";

/// The hint on a model that takes exactly one level: no key moves a knob
/// with nowhere to go, so the page does not offer one.
pub(super) const EFFORT_HINT_SINGLE: &str = "The only level this model offers · Esc to close";

/// The dim words over the track's two ends: left is a quicker reply, right
/// a more thorough one.
pub(super) const EFFORT_AXIS_LOW: &str = "faster";
pub(super) const EFFORT_AXIS_HIGH: &str = "deeper";

/// The knob — the stop the keys move. A glyph of its own (and bold, in
/// [`effort_knob_color`]) rather than a brighter `●`, so it reads apart from
/// the stops behind it under a theme whose inks sit close together. Its
/// span is also what the hidden cursor's seat is found by.
pub(super) const EFFORT_KNOB: &str = "◉";

/// A stop the knob has passed, and one still ahead of it.
pub(super) const EFFORT_STOP_PASSED: &str = "●";
pub(super) const EFFORT_STOP_AHEAD: &str = "○";

/// The track between two stops: filled behind the knob, thin ahead of it.
pub(super) const EFFORT_TRACK_FILLED: &str = "━";
pub(super) const EFFORT_TRACK_AHEAD: &str = VIEW_RULE;

/// The track length the page aims for, whatever the ladder's: the columns
/// from one stop to the next are this over the steps, so a four-level
/// ladder and an eight-level one draw about the same slider. Sixty-four,
/// since the longest ladder there is — off and seven levels — then stands
/// nine columns a step, the least that seats `max ✓` beside `ultra`.
pub(super) const EFFORT_TRACK_COLS: usize = 64;

/// The most columns from one stop to the next — what keeps a two-level
/// `off ━━ on` toggle from stretching across the screen.
pub(super) const EFFORT_PITCH_MAX: usize = 20;

/// The dim word under the default stop, and the caption's two tags.
pub(super) const EFFORT_DEFAULT_TAG: &str = "default";
pub(super) const EFFORT_CURRENT_TAG: &str = "current";

/// The most rows the description under the caption takes; a provider's
/// line past them is cut with a `…`.
pub(super) const EFFORT_DESCRIPTION_MAX_ROWS: usize = 3;

/// The filled track's colour at column `col` of a `total`-column track: the
/// accent at its left end running to the reasoning purple at its right —
/// the picker family's selection colour into the one hue that means
/// *thinking* ([`status_thinking_color`], the footer's mode). Keyed on the
/// **track's** columns, never the fill's, so a cell keeps its colour as the
/// knob passes it.
pub(super) fn effort_track_color(col: usize, total: usize) -> Color {
    let t = if total <= 1 {
        0.0
    } else {
        col as f32 / (total - 1) as f32
    };
    lerp_color(model_selected_color(), status_thinking_color(), t)
}

/// The knob's ink — the brightest there is, bold on top.
pub(super) fn effort_knob_color() -> Color {
    palette().text
}

/// The track and the stops ahead of the knob — the frame's dim.
pub(super) fn effort_ahead_color() -> Color {
    model_meta_color()
}

// --- The inline `/theme` picker (docs/rendering/theme.md). codex's theme picker in
// this TUI's dress: the family's header, frame and `❯` search line over one
// row per colour theme (the family's `→` on the selection, a `(n/total)`
// counter under the window), each row wearing a swatch of its own accents,
// and a preview built from REAL cells (a user bubble, an `Edit` diff cell, an
// assistant reply with a code block) rendered under the highlighted theme
// through the conversation's own builders — laid BESIDE the list once the
// terminal has the room, stacked under it when it doesn't. The palettes
// themselves live in `ui::palette`; only the picker's words and geometry are
// here. ---

/// The page's title, in the pages' title dress.
pub(super) const THEME_TITLE: &str = "Select theme";

/// The dim line under the title: what a theme changes and where the choice
/// is kept — one `theme.json` per user, where `/mascot` and `/spinner` keep
/// theirs per directory (`docs/rendering/theme.md`).
pub(super) const THEME_SUBTITLE: &str = "The interface's colours — applies in every directory";

/// What the empty search field matches, the `/skills` menu's words.
pub(super) const THEME_SEARCH_PLACEHOLDER: &str = SKILLS_SEARCH_PLACEHOLDER;

/// The hint's clauses of its own (`model_view::choosing_hint`), which the
/// `/mascot` and `/spinner` pickers share: Enter chooses the highlighted row
/// and closes, and Esc leaves things as they were.
pub(super) const THEME_CHOOSE_HINT: (&str, u8) = ("Enter to choose", 1);
pub(super) const THEME_CANCEL_HINT: (&str, u8) = ("Esc to cancel", 0);

/// The list placeholder when the search matches no theme.
pub(super) const THEME_NO_MATCH: &str = "No matching themes";

/// The cap on the picker's visible list rows. Ten, where the other previewed
/// pickers show five: the eleven-theme catalog windows by one row, which the
/// counter under it names. The ten rows and the counter stand about as tall
/// as the preview beside them, so the side-by-side page is no taller for
/// showing nearly the whole catalog at once.
pub(super) const THEME_MENU_MAX_ROWS: u16 = 10;

/// Columns between the widest theme name in the catalog and the swatch
/// column, so the swatches line up down the list.
pub(super) const THEME_MENU_GAP: usize = 3;

/// Columns between the list column and the preview beside it — codex's
/// side gap plus its panel inset.
pub(super) const THEME_PREVIEW_GAP: usize = 4;

/// The narrowest preview column the side-by-side page lays out (codex's
/// `WIDE_PREVIEW_MIN_WIDTH`): the room the sample needs unwrapped, so the
/// block keeps its height at every width that gets it. A terminal with less
/// than the list, the gap and this stacks the preview under the list.
pub(super) const THEME_PREVIEW_MIN_COLS: usize = 44;

/// One swatch cell — a row wears five, in its own theme's accent, link,
/// success, warning and error colours, so the palettes compare at a glance
/// the way the `/spinner` rows' live spinners do.
pub(super) const THEME_SWATCH: &str = "●";

/// The preview's sample conversation: the user asks for a change, an `Edit`
/// call makes it (a real numbered diff cell — the code theme, the diff tints,
/// the inline-diff marks and the success bullet in one cell), and the reply
/// names the file in inline code over a fenced code line. Rendered by the
/// conversation's own builders under the highlighted theme, so the preview
/// and the conversation can never disagree.
pub(super) const THEME_PREVIEW_USER: &str = "Rename the greeting in greet.py";
pub(super) const THEME_PREVIEW_TOOL: &str = "Edit";
pub(super) const THEME_PREVIEW_PATH: &str = "greet.py";
pub(super) const THEME_PREVIEW_OLD: &str = "def greet(name):\n    print(\"Hello, world\")\n";
pub(super) const THEME_PREVIEW_NEW: &str = "def greet(name):\n    print(f\"Hello, {name}\")\n";
pub(super) const THEME_PREVIEW_REPLY: &str = "Done — `greet.py` greets by name now:\n```python\ngreet(\"Alter Zero\")  # Hello, Alter Zero\n```";

// --- the read-only /donate page (docs/slash-commands/donate.md). The /hooks menu's frame —
// the family's indent, its `❯` marker, the dim meta ink — over the const
// donation-address catalog, each address inside the /login device page's
// rounded box (the `DEVICE_BOX_*` glyphs). Only its own words and the three
// colours below live here; the title borrows the banner's gradient. ---

/// The heart leading the title — the glyph of the pages about the people
/// behind the project (`/donate`, `/sponsor`, `/discord`), in a span of its
/// own so it keeps a colour of its own beside the gradient-washed name.
pub(super) const DONATE_HEART: &str = "♥ ";

/// The title's verb; the app's name ([`HEADER_NAME`]) follows it, so the
/// page reads `Support Alter Zero` from the one place the name lives.
pub(super) const DONATE_TITLE_PREFIX: &str = "Support ";

/// The dim rows under the title: what the project is, what a donation does.
/// Wrapped, never cut (`docs/architecture/view-flow.md`).
pub(super) const DONATE_BLURB: &str = "Free and open source, developed in the open. \
If it earns a place in your terminal, a donation keeps the work going — thank you.";

/// The amber caution over the hint — the one irreversible mistake the page
/// can lead to. It points at the rows rather than restating them, so a
/// catalog entry (or a network) added later is covered without touching
/// it: the entries say where their address is reachable, and this says
/// nowhere else is.
pub(super) const DONATE_CAUTION: &str = "Send each coin only over a network listed under \
its address — a transfer on any other network cannot be recovered.";

/// The dim key hint — the page's whole grammar.
pub(super) const DONATE_HINT: &str = "↑↓ navigate  enter/c copy address  esc close";

/// Columns between a row's ticker and its coin name.
pub(super) const DONATE_LABEL_GAP: &str = "  ";

/// The networks caption's lead-in when the address is reachable on exactly
/// one network, and when it is reachable on several. Two constants rather
/// than one plus an `s`: the label agrees with what it introduces, and a
/// `Network(s):` hedge would read as generated text on the one page a
/// reader is checking character by character.
pub(super) const DONATE_NETWORK_LABEL: &str = "Network: ";
pub(super) const DONATE_NETWORKS_LABEL: &str = "Networks: ";

/// What joins the network names in that caption.
pub(super) const DONATE_NETWORK_SEPARATOR: &str = ", ";

/// The heart's colour — the palette's red, the one place that hue means
/// affection rather than failure.
pub(super) fn donate_heart_color() -> Color {
    error_color()
}

/// An address — bright and bold like the device page's one-time code
/// ([`device_code_color`]): the one thing on the page to transcribe.
pub(super) fn donate_address_color() -> Color {
    device_code_color()
}

/// The caution's amber — the ask review's warning hue
/// ([`ask_warning_color`]), on a page where everything else is dim or
/// bright, so the eye lands on the one line that can go wrong first.
pub(super) fn donate_caution_color() -> Color {
    ask_warning_color()
}

// --- the read-only /sponsor page (docs/slash-commands/sponsor.md). The /donate page's
// twin: its heart, gradient title, label rows and rounded boxes over the
// const sponsor catalog. Only its own words live here. ---

/// The title's verb; the app's name follows it: `Sponsor Alter Zero`.
pub(super) const SPONSOR_TITLE_PREFIX: &str = "Sponsor ";

/// The dim row under the title: who is being sponsored and what it buys.
pub(super) const SPONSOR_BLURB: &str = "Alter Zero is built and maintained by one developer. \
A sponsorship pays for the time that goes into it — thank you.";

/// The dim key hint — the page's whole grammar.
pub(super) const SPONSOR_HINT: &str = "↑↓ navigate  enter/c copy  esc close";

// --- the read-only /discord page (docs/slash-commands/discord.md). The /sponsor page's
// twin: its heart, gradient title, label row and rounded box over the const
// invite. Only its own words live here. ---

/// The words on either side of the app's name in the title: `Join the Alter
/// Zero Discord`.
pub(super) const DISCORD_TITLE_PREFIX: &str = "Join the ";
pub(super) const DISCORD_TITLE_SUFFIX: &str = " Discord";

/// The dim rows under the title: what the server is for.
pub(super) const DISCORD_BLURB: &str = "Ask for help, share what you have built, and hear \
about new releases first. Ideas for new features are welcome too.";

/// The row's bold label, and the dim note beside it saying what the boxed
/// value is.
pub(super) const DISCORD_LABEL: &str = "Discord";
pub(super) const DISCORD_NOTE: &str = "invite to the community server";

/// The dim key hint — the page's whole grammar. One row leaves nothing to
/// navigate, so it names no arrows.
pub(super) const DISCORD_HINT: &str = "enter/c copy invite link  esc close";

// --- Announcements (docs/distribution/announcements.md): the line in the
// toast's seat and the /announcements page. The pages' frame and title dress,
// the /archive page's `❯` answers, the ask modal's checkboxes and its `✔`.
// The website draws both as their writer types (telemetry/src/site-client.js),
// so a word changed here is changed there. ---

/// What follows the app's name on the line: who is talking, and whether an
/// answer is wanted.
pub(super) const ANNOUNCE_ASKS: &str = " asks: ";
pub(super) const ANNOUNCE_SAYS: &str = " says: ";

/// The line's end: the command in the accent, as a hint's key is, and what
/// it is for.
pub(super) const ANNOUNCE_COMMAND: &str = "/announcements";
pub(super) const ANNOUNCE_COMMAND_GAP: &str = "  ";
pub(super) const ANNOUNCE_TO_ANSWER: &str = " to answer";
pub(super) const ANNOUNCE_TO_READ: &str = " to read";

/// The dim row under the title, the app's name between its halves: `A
/// question from the Alter Zero team · closes Jan 9`.
pub(super) const ANNOUNCE_FROM_ASKING: &str = "A question from the ";
pub(super) const ANNOUNCE_FROM_TELLING: &str = "From the ";
pub(super) const ANNOUNCE_FROM_TEAM: &str = " team";
pub(super) const ANNOUNCE_CLOSES: &str = "closes ";

/// A yes or no's rows, named by the letter that answers.
pub(super) const ANNOUNCE_YES_NO_KEYS: [&str; 2] = ["y  ", "n  "];

/// The last row of a poll that takes an answer of the user's own.
pub(super) const ANNOUNCE_OTHER_LABEL: &str = "Something else, in my own words";

/// What the empty field is for, dim: the answer itself, words beside one, or
/// a reply to a note.
pub(super) const ANNOUNCE_ANSWER_PLACEHOLDER: &str = "Type your answer";
pub(super) const ANNOUNCE_COMMENT_PLACEHOLDER: &str = "Add a comment";
pub(super) const ANNOUNCE_REPLY_PLACEHOLDER: &str = "Type your reply";

/// The most rows the field takes before it scrolls.
pub(super) const ANNOUNCE_FIELD_MAX_ROWS: usize = 6;

/// What an answer sends besides itself, around the system, the architecture
/// and the version this machine would name. It is on the page before anything
/// is sent, and it is all there is (`TELEMETRY.md` *Announcements*).
pub(super) const ANNOUNCE_SENT_WITH: &str = "Sent with your answer: your country, ";
pub(super) const ANNOUNCE_SENT_WITH_REPLY: &str = "Sent with your reply: your country, ";
pub(super) const ANNOUNCE_NOT_SENT: &str = "No name, no install id.";
/// After it once an answer was given.
pub(super) const ANNOUNCE_SENT_AGAIN: &str = " Sending again changes your answer.";

/// The answer is on its way.
pub(super) const ANNOUNCE_SENDING: &str = "Sending…";

/// The page with nothing on it: its title, and what it is waiting for.
pub(super) const ANNOUNCE_TITLE: &str = "Announcements";
pub(super) const ANNOUNCE_CHECKING: &str = "Checking for announcements…";
pub(super) const ANNOUNCE_NONE: &str = "No announcements";
pub(super) const ANNOUNCE_CHECK_FAILED: &str = "Couldn't check for announcements";

/// The hint's clauses, a modal's words in the spoken dialect
/// (`Enter to select · ↑/↓ to navigate · Esc to cancel`).
pub(super) const ANNOUNCE_HINT_SEND: &str = "Enter to send";
pub(super) const ANNOUNCE_HINT_READ: &str = "Enter to close";
pub(super) const ANNOUNCE_HINT_LETTERS: &str = "y or n to answer";
/// …on a poll with no row highlighted yet, where Enter has nothing to send.
pub(super) const ANNOUNCE_HINT_CHOOSE: &str = "↑/↓ to choose";
pub(super) const ANNOUNCE_HINT_MOVE: &str = "↑/↓ to navigate";
pub(super) const ANNOUNCE_HINT_TICK: &str = "Space to choose";
pub(super) const ANNOUNCE_HINT_COMMENT: &str = "Tab to comment";
pub(super) const ANNOUNCE_HINT_REPLY: &str = "Tab to reply";
pub(super) const ANNOUNCE_HINT_LINK: &str = "c to copy link";
pub(super) const ANNOUNCE_HINT_OTHERS: &str = "←/→ for the others";
pub(super) const ANNOUNCE_HINT_NEWLINE: &str = "Shift+Enter for a new line";
pub(super) const ANNOUNCE_HINT_SKIP: &str = "Esc to skip";
pub(super) const ANNOUNCE_HINT_CLOSE: &str = "Esc to close";
pub(super) const ANNOUNCE_HINT_BACK: &str = "Esc to go back";

// --- the open-elsewhere notice (docs/sessions/session-lock.md): the page in
// the composer's seat while the conversation on screen is another
// alter-zero's — codex's read-only card in the house frame. The title's
// words are `app::OPEN_ELSEWHERE_TITLE`, which herdr reports too; only the
// page's own words and geometry live here, its colours being the family's. ---

/// The glyph before the title, and the gap after it: the title's wrapped
/// rows, the message and a retry on its own row hang under the title's text,
/// this far in from the frame's inset.
pub(super) const OPEN_ELSEWHERE_MARK: &str = "🔒  ";

/// The dim row under the title.
pub(super) const OPEN_ELSEWHERE_MESSAGE: &str = "Close it there and press R to continue here.";

/// The key (in the accent) and its dim label, flush right on the title's row,
/// the frame's inset in from the edge.
pub(super) const OPEN_ELSEWHERE_RETRY: (&str, &str) = ("r", " to retry");

/// The fewest columns between the title and its retry: with less, the retry
/// takes a row of its own under the title.
pub(super) const OPEN_ELSEWHERE_RETRY_GAP: usize = 2;

/// The key hint: each key in the accent beside its dim label, joined by
/// [`OPEN_ELSEWHERE_HINT_SEPARATOR`] and broken between entries where the
/// row is too narrow for them all.
pub(super) const OPEN_ELSEWHERE_HINTS: &[(&str, &str)] = &[
    ("r", " retry"),
    ("f", " fork"),
    ("n", " new chat"),
    ("esc", " other chats"),
    ("q", " quit"),
];

pub(super) const OPEN_ELSEWHERE_HINT_SEPARATOR: &str = " · ";

// --- the /secrets page (docs/slash-commands/secrets.md). The list is the /skills page's —
// the names in one column, the highlighted one described beside them — behind
// a menu's `❯`, with no search line above it to have one; the form is the
// /mcp client form's, a field a row. Every value is masked **in the builder**:
// a flowed row is committed to real scrollback as text, so a mask applied at
// paint time would come too late. ---

/// The list page's title, and the dim line under it: what a secret is.
pub(super) const SECRETS_TITLE: &str = "Secrets";
pub(super) const SECRETS_SUBTITLE: &str = "Credentials the agent uses but never sees";

/// The list's last row: add a secret.
pub(super) const SECRETS_ADD_ROW: &str = "+ Add a secret";

/// A long name may take this many columns beside its preview, which has the
/// whole of it: few enough that the two stand side by side on eighty.
pub(super) const SECRETS_PREVIEW_NAME_MAX: usize = 30;

/// The mask after the highlighted secret's placeholder — **fixed** at eight
/// dots whatever the value's length, so the page says a value is there and
/// never how long it is — and the columns between the two.
pub(super) const SECRETS_LIST_MASK: &str = "••••••••";
pub(super) const SECRETS_MASK_GAP: &str = "  ";

/// Where the highlighted secret's context goes when it has none, dim.
pub(super) const SECRETS_NO_CONTEXT: &str = "No context, so the agent is told only the name";

/// What the add row is described by, under the form's own title
/// ([`SECRETS_NEW_TITLE`]); and on an empty store, where it is the only row,
/// a title and what a secret is for.
pub(super) const SECRETS_NEW_DETAIL: &str = "Give the agent a password, token or key to use.";
pub(super) const SECRETS_NONE_TITLE: &str = "No secrets yet";
pub(super) const SECRETS_NONE_DETAIL: &str = "Add one, and the agent can use it as <secret:NAME> in \
any command, file or input.";

/// The dim key hint on a secret, on the add row, and on the add row of an
/// empty store, with nowhere to move to.
pub(super) const SECRETS_LIST_HINT: &str =
    "↑↓ navigate  enter edit  n new  c copy placeholder  d delete  esc close";
pub(super) const SECRETS_ADD_HINT: &str = "↑↓ navigate  enter add a secret  esc close";
pub(super) const SECRETS_FIRST_HINT: &str = "enter add a secret  esc close";

/// The red question a first `d` asks in the hint's place.
pub(super) fn secrets_delete_question(name: &str) -> String {
    format!("Delete {name}?")
}

/// What a second `d` costs, after the question where the row has room, and
/// the dim keys that answer it.
pub(super) const SECRETS_DELETE_WARNING: &str = "Its value can't be recovered";
pub(super) const SECRETS_DELETE_HINT: &str = "d delete  esc keep";

/// The form's titles: a new secret, or `Edit {NAME}`.
pub(super) const SECRETS_NEW_TITLE: &str = "New secret";
pub(super) const SECRETS_EDIT_TITLE: &str = "Edit ";

/// The dim line under the form's title: who sees what.
pub(super) const SECRETS_FORM_SUBTITLE: &str =
    "The agent is told the name and the context, never the value";

/// The form's field labels, padded to one column ([`SECRETS_LABEL_WIDTH`]).
pub(super) const SECRETS_NAME_LABEL: &str = "Name";
pub(super) const SECRETS_VALUE_LABEL: &str = "Value";
pub(super) const SECRETS_CONTEXT_LABEL: &str = "Context";

/// The label column's width: the longest label and a two-column gap.
pub(super) const SECRETS_LABEL_WIDTH: usize = 9;

/// The column every field's text starts at — the indent, the focus marker
/// and the label column. The form's caret is seated from it.
pub(super) const SECRETS_FIELD_COL: u16 = 2 + 2 + SECRETS_LABEL_WIDTH as u16;

/// What an empty field shows, dim, where its text will go.
pub(super) const SECRETS_NAME_EMPTY: &str = "e.g. ROOT_PASSWORD";
pub(super) const SECRETS_VALUE_EMPTY: &str = "Type or paste the value";
pub(super) const SECRETS_VALUE_KEEP: &str = "Leave empty to keep the current value";
pub(super) const SECRETS_CONTEXT_EMPTY: &str = "Optional: what it is for";

/// The dim line under the fields, saying what becomes of the focused one: the
/// name's leads in to the placeholder it makes — an example's
/// ([`SECRETS_NAME_EXAMPLE`]) until one is typed.
pub(super) const SECRETS_NAME_NOTE: &str = "The agent uses it as ";
pub(super) const SECRETS_NAME_EXAMPLE: &str = "NAME";
pub(super) const SECRETS_VALUE_NOTE: &str = "Saved on this machine and never shown again";
pub(super) const SECRETS_CONTEXT_NOTE: &str = "Tells the agent what it is for and when to use it";

/// The form's dim key hints: on the name and the value, then on the last
/// field, where Enter saves.
pub(super) const SECRETS_FORM_HINT_NEXT: &str = "tab/↑↓ move  enter next  esc back";
pub(super) const SECRETS_FORM_HINT_SAVE: &str = "tab/↑↓ move  enter save  esc back";

// --- the read-only /export page (docs/slash-commands/export.md). The /donate page's frame
// — the family's indent, its `❯` marker, the dim meta ink — over the two
// export targets, the highlighted row's description under the list (the
// /settings shape).

/// The page's title.
pub(super) const EXPORT_TITLE: &str = "Export conversation";

/// The dim rows under the title: what the export *is*. Wrapped, never cut
/// (`docs/architecture/view-flow.md`).
pub(super) const EXPORT_BLURB: &str = "The whole transcript as plain text — every message and \
every tool call's full output, as Ctrl+O shows it.";

/// The clipboard row's description.
pub(super) const EXPORT_CLIPBOARD_DESC: &str = "Copies the transcript to the system clipboard.";

/// The file row's description: the file's shape, then `into {cwd}.` — the
/// directory as the footer shows it ([`EXPORT_FILE_DESC_DIR_FALLBACK`] before
/// the boundary has injected one).
pub(super) const EXPORT_FILE_DESC_PREFIX: &str = "Writes conversation-YYYY-MM-DD-HHMMSS.txt into ";

/// The directory the file row names when no session info has been injected
/// yet (the pure core never reads the environment).
pub(super) const EXPORT_FILE_DESC_DIR_FALLBACK: &str = "the working directory";

/// The dim key hint — the page's whole grammar.
pub(super) const EXPORT_HINT: &str = "↑↓ navigate  enter select  esc close";

// --- the /archive confirmation (docs/sessions/archive.md). The /export page's
// frame over the two answers, the warning as its blurb, the highlighted
// answer's description under the list.

/// The page's title: the question the two rows answer.
pub(super) const ARCHIVE_TITLE: &str = "Archive this conversation?";

/// The dim warning under the title while no turn runs. Wrapped, never cut
/// (`docs/architecture/view-flow.md`).
pub(super) const ARCHIVE_WARNING_IDLE: &str =
    "Are you sure? This will archive the current conversation.";

/// The warning while a turn runs: Yes stops it, as `/clear` would.
pub(super) const ARCHIVE_WARNING_TURN: &str =
    "This will stop the current turn and archive the conversation.";

/// The No row's description.
pub(super) const ARCHIVE_KEEP_DESC: &str = "Return to the current conversation.";

/// The Yes row's description: what happens, and where the conversation can
/// be found again.
pub(super) const ARCHIVE_DESC: &str =
    "Archive it now and start a new one; /resume lists it under Archived.";

/// The dim key hint — the `/export` page's grammar.
pub(super) const ARCHIVE_HINT: &str = EXPORT_HINT;

// --- The /goal confirmations and editor (docs/slash-commands/goal.md).
// Each confirmation uses the /archive frame, with the safer answer first.

/// Cap an objective's preview without splitting a grapheme.
pub(super) const GOAL_PREVIEW_GRAPHEMES: usize = 200;
pub(super) const GOAL_REPLACE_TITLE: &str = "Replace goal?";
pub(super) const GOAL_REPLACE_ANSWERS: [(&str, &str); 2] = [
    (ASK_CANCEL_LABEL, "Keep the current goal."),
    (
        "Replace current goal",
        "Set the new objective and start it now.",
    ),
];
pub(super) const GOAL_RESUME_TITLE: &str = "Resume paused goal?";
pub(super) const GOAL_RESUME_ANSWERS: [(&str, &str); 2] = [
    ("Leave paused", "Continue later with /goal resume."),
    ("Resume goal", "Mark it active and continue when idle."),
];

/// A stall or usage limit remains in effect until the user resumes.
pub(super) const GOAL_STOPPED_TITLE: &str = "Resume goal?";
pub(super) const GOAL_STOPPED_ANSWERS: [(&str, &str); 2] = [
    ("Leave stopped", GOAL_RESUME_ANSWERS[0].1),
    GOAL_RESUME_ANSWERS[1],
];

/// The editor takes the composer's label and the model row.
pub(super) const GOAL_EDIT_LABEL: &str = "Edit goal";
pub(super) const GOAL_EDIT_HINTS: [&str; 2] = [
    "Enter to save · Ctrl+J for newline · Esc to cancel",
    "Enter to save · Esc to cancel",
];
pub(super) const GOAL_EDIT_CANCEL: &str = "Esc to cancel";

/// The workspace row points paused and stalled goals back to the composer.
pub(super) const GOAL_RESUME_HINT: &str = "/goal resume";

// --- the /worktree page (docs/sessions/worktree.md). The /export page's
// frame — the family's indent, its `❯` marker, the dim meta ink — over each
// of the page's screens: the read, the menu, the checkouts, a checkout's
// actions, the removal's confirmation, and the waits while git works.

/// The page's title.
pub(super) const WORKTREE_TITLE: &str = "Worktrees";

/// The wait while the loop reads the repository.
pub(super) const WORKTREE_READING: &str = "Reading the repository…";

/// The confirmation's title.
pub(super) const WORKTREE_CONFIRM_TITLE: &str = "Remove this worktree?";

/// What a removal takes with it besides the files git tracks.
pub(super) const WORKTREE_REMOVE_WARNING: &str =
    "Its ignored files, such as build output and .env files, go with it.";

/// What removing a checkout whose directory is gone does.
pub(super) const WORKTREE_FORGET_NOTE: &str =
    "Its directory is gone already: git forgets the checkout.";

/// The confirmation's two answers, Cancel first: the default.
pub(super) const WORKTREE_CONFIRM_ROWS: [&str; 2] = ["Cancel", "Remove this worktree"];

/// Between a checkout's facts on its row (`main · this checkout`).
pub(super) const WORKTREE_FACT_SEPARATOR: &str = " · ";

/// The hints, one per screen: each screen's whole grammar.
pub(super) const WORKTREE_READING_HINT: &str = "esc close";
pub(super) const WORKTREE_MENU_HINT: &str = "↑↓ navigate  enter select  esc close";
pub(super) const WORKTREE_CREATING_HINT: &str = "esc cancel";
pub(super) const WORKTREE_BROWSE_HINT: &str = "↑↓ navigate  enter open  esc back";
pub(super) const WORKTREE_ACTIONS_HINT: &str = "↑↓ navigate  enter select  esc back";
pub(super) const WORKTREE_CONFIRM_HINT: &str = "↑↓ navigate  enter select  esc cancel";
pub(super) const WORKTREE_REMOVING_HINT: &str = "ctrl+c close";

// --- the read-only /context page (docs/context/context-usage.md). The /donate
// page's frame — the family's indent, its `❯` marker, the dim meta ink, the
// pages' title dress — over the context window: a bar standing for the
// whole window, a legend of what fills it with the highlighted row's detail
// beside or under it, and what the provider reported about the cache. ---

/// The page's title.
pub(super) const CONTEXT_USAGE_TITLE: &str = "Context usage";

/// The dim key hint — the page's whole grammar.
pub(super) const CONTEXT_USAGE_HINT: &str = "↑↓ select  ctrl+d raw context  esc close";

/// Marks the subtitle's total as an estimate — the categories
/// are counted app-side, the usage rows are the provider's own.
pub(super) const CONTEXT_USAGE_ESTIMATE_MARK: &str = "≈";

/// What the subtitle says when the model's window is unknown.
pub(super) const CONTEXT_USAGE_WINDOW_UNKNOWN: &str = "window unknown";

/// The window bar's cells: a category's, the free space's, and the hatched
/// headroom auto-compact keeps.
pub(super) const CONTEXT_USAGE_BAR_USED: &str = "█";
pub(super) const CONTEXT_USAGE_BAR_FREE: &str = "░";
pub(super) const CONTEXT_USAGE_BAR_RESERVED: &str = "╱";

/// The legend's swatches, echoing the bar's cells.
pub(super) const CONTEXT_USAGE_SWATCH: &str = "■";
pub(super) const CONTEXT_USAGE_FREE_SWATCH: &str = "□";
pub(super) const CONTEXT_USAGE_RESERVED_SWATCH: &str = "╱";

/// The two legend rows for the room that is left.
pub(super) const CONTEXT_USAGE_FREE_LABEL: &str = "Free space";
pub(super) const CONTEXT_USAGE_RESERVED_LABEL: &str = "Auto-compact";

/// The gap between the legend's columns, and between a detail row's.
pub(super) const CONTEXT_USAGE_COLUMN_GAP: &str = "  ";

/// The gap between the legend and the detail beside it.
pub(super) const CONTEXT_USAGE_PANEL_GAP: &str = "   ";

/// The narrowest terminal the detail sits **beside** the legend on; under
/// it, the detail stacks under the legend.
pub(super) const CONTEXT_USAGE_SIDE_BY_SIDE_MIN_COLS: u16 = 76;

/// The narrowest the detail beside the legend may be; a terminal that
/// leaves it less stacks the detail under the legend instead.
pub(super) const CONTEXT_USAGE_DETAIL_MIN_COLS: usize = 24;

/// The most parts a whole page's detail lists (more fold into one `… N
/// more` row), and the most a compact page's stacked detail does.
pub(super) const CONTEXT_USAGE_DETAIL_PARTS: usize = 6;
pub(super) const CONTEXT_USAGE_DETAIL_COMPACT_PARTS: usize = 3;

/// The **Messages** detail of an empty conversation — a fact worth
/// stating, rather than an empty panel.
pub(super) const CONTEXT_USAGE_NOTHING_YET: &str =
    "Nothing yet — the conversation starts with your first message.";

/// The **Free space** detail: how far the conversation is from where it
/// compacts itself — or, with no threshold, from the window's end. `free`,
/// `threshold` are humanized token counts; `settings_hint` adds where auto
/// compact is turned back on, for the main session that turned it off.
pub(super) fn context_usage_free_text(
    free: &str,
    threshold: Option<&str>,
    past_threshold: bool,
    settings_hint: bool,
) -> String {
    match threshold {
        Some(threshold) if past_threshold => {
            format!("Past the auto-compact threshold of {threshold}. /compact frees room now.")
        }
        Some(threshold) => format!("{free} until auto-compact runs at {threshold}."),
        None if settings_hint => {
            format!("{free} until the window is full. Auto compact is off — /settings turns it on.")
        }
        None => format!("{free} until the window is full."),
    }
}

/// The **Auto-compact** detail: the headroom it keeps, and what runs there.
pub(super) fn context_usage_headroom_text(headroom: &str, threshold: &str) -> String {
    format!(
        "The last {headroom} of the window stays free: past {threshold} the session \
         summarizes itself. /compact does it now."
    )
}

/// A detail part's bar — measured against the slice's largest part — and
/// its longest run.
pub(super) const CONTEXT_USAGE_PART_BAR: &str = "━";
pub(super) const CONTEXT_USAGE_PART_BAR_MAX: usize = 12;

/// The usage section's row labels — the provider's own numbers.
pub(super) const CONTEXT_USAGE_LAST_REQUEST: &str = "Last request";
pub(super) const CONTEXT_USAGE_CACHE_HIT: &str = "Cache hit";
pub(super) const CONTEXT_USAGE_SINCE_LAUNCH: &str = "Since launch";
pub(super) const CONTEXT_USAGE_THIS_AGENT: &str = "This agent";

/// The gap after the usage section's labels.
pub(super) const CONTEXT_USAGE_LABEL_GAP: &str = "   ";

/// The usage section before any frame arrived (the offline dummy never
/// sends one).
pub(super) const CONTEXT_USAGE_NO_USAGE: &str = "no usage reported yet";

/// The cache meter's cells, and its shortest and longest run.
pub(super) const CONTEXT_USAGE_METER_FILL: &str = "█";
pub(super) const CONTEXT_USAGE_METER_EMPTY: &str = "░";
pub(super) const CONTEXT_USAGE_METER_MIN: usize = 8;
pub(super) const CONTEXT_USAGE_METER_MAX: usize = 24;

/// The window's fill past which the subtitle's share turns amber; past the
/// auto-compact threshold (or, with none, 90%) it turns red.
pub(super) const CONTEXT_USAGE_WARN_SHARE: f64 = 0.75;
pub(super) const CONTEXT_USAGE_FULL_SHARE: f64 = 0.9;

/// A category's colour — the bar's cells, the legend's swatch, the detail's
/// bars. The system prompt and the tools wear the Ctrl+D view's system and
/// tool tags (amber, purple), the conversation the brand accent, and the
/// reminder's sections the other hues — three of them blends, so nine
/// categories read apart on a palette of six. They are chosen in bar order,
/// so every pair of neighbours on the bar differs in hue: amber, purple,
/// peach (amber into red), blue, green, orchid (purple into red), red, teal
/// (green into blue), cyan. Under the `ansi` theme the three blends are
/// bright yellow, bright magenta and bright green ([`category_blend`]), so
/// no two categories share a colour in any theme.
pub(super) fn context_usage_color(category: crate::context_usage::Category) -> Color {
    use crate::context_usage::Category;
    match category {
        Category::SystemPrompt => context_system_color(),
        Category::SystemTools => context_tool_color(),
        Category::McpTools => category_blend(palette().warning, palette().error),
        Category::ProjectDocs => palette().link,
        Category::Skills => palette().success,
        Category::AgentTypes => category_blend(palette().purple, palette().error),
        Category::Secrets => palette().error,
        Category::McpInstructions => category_blend(palette().success, palette().link),
        Category::Messages => palette().accent,
    }
}

/// Halfway between two hues: the colour of a category no role covers. A
/// theme of named colours cannot mix one — [`lerp_color`] steps to an end,
/// and both blends landed on the red the secrets wear — so there it is the
/// first end's bright twin instead, every category still its own colour.
fn category_blend(a: Color, b: Color) -> Color {
    match (a, b) {
        (Color::Rgb(..), Color::Rgb(..)) => lerp_color(a, b, 0.5),
        _ => bright(a),
    }
}

/// The free space's cells and swatch — the dim everything empty wears.
pub(super) fn context_usage_free_color() -> Color {
    tool_dim_color()
}

/// The auto-compact headroom's hatching — the frame's rule colour, a shade
/// apart from the free space.
pub(super) fn context_usage_reserved_color() -> Color {
    border_color()
}

/// The cache meter's filled cells — the success green.
pub(super) fn context_usage_meter_color() -> Color {
    tool_ok_color()
}

/// The subtitle's share past [`CONTEXT_USAGE_WARN_SHARE`] — the caution
/// amber the ask review warns in.
pub(super) fn context_usage_warn_color() -> Color {
    ask_warning_color()
}

/// The subtitle's share past the auto-compact threshold — the error red.
pub(super) fn context_usage_full_color() -> Color {
    error_color()
}

/// How full a context window reads wherever its share is shown — the
/// `/context` page's subtitle and the footer's gauge, one rule so the two can
/// never disagree: `None` while there is room (the caller's own dim), amber
/// ([`context_usage_warn_color`]) from [`CONTEXT_USAGE_WARN_SHARE`], red
/// ([`context_usage_full_color`]) from the auto-compact `threshold` — or,
/// with none, [`CONTEXT_USAGE_FULL_SHARE`]. An empty window has no share.
pub(super) fn context_fill_color(used: u64, window: u64, threshold: Option<u64>) -> Option<Color> {
    if window == 0 {
        return None;
    }
    let fill = used as f64 / window as f64;
    let full = threshold.map_or(CONTEXT_USAGE_FULL_SHARE, |threshold| {
        threshold as f64 / window as f64
    });
    if fill >= full {
        Some(context_usage_full_color())
    } else if fill >= CONTEXT_USAGE_WARN_SHARE {
        Some(context_usage_warn_color())
    } else {
        None
    }
}

// --- the read-only /usage page (docs/slash-commands/usage.md). The /context page's frame
// and meter language over every signed-in subscription: a section each, its
// head naming the provider and plan, a bar per limit filling as it is spent
// — green, amber, red at the /context thresholds — and when it resets. ---

/// The page's title.
pub(super) const USAGE_TITLE: &str = "Usage limits";

/// The dim key hint's parts — the page's whole grammar — joined by
/// [`USAGE_LABEL_GAP`]: `↑↓ select` only with more than one subscription to
/// move between, `c copy link` only with a link to copy.
pub(super) const USAGE_HINT_SELECT: &str = "↑↓ select";
pub(super) const USAGE_HINT_REFRESH: &str = "r refresh";
pub(super) const USAGE_HINT_COPY: &str = "c copy link";
pub(super) const USAGE_HINT_CLOSE: &str = "esc close";

/// The subtitle's word for a read in flight: over numbers already shown,
/// and before any are.
pub(super) const USAGE_REFRESHING: &str = "refreshing…";
pub(super) const USAGE_LOADING_ALL: &str = "loading…";

/// What a spent limit's row says first, in red.
pub(super) const USAGE_REACHED: &str = "limit reached";

/// A section whose first read is in flight.
pub(super) const USAGE_LOADING: &str = "Loading usage…";

/// The page with no subscription signed in — advice, in `/model`'s accent.
pub(super) const USAGE_NO_SUBSCRIPTION: &str = "No subscription is signed in — run /login and \
     choose Sign in with an account to see its plan limits here. An API key bills per token \
     and has no plan to measure.";

/// The tag on the subscription the session is running on.
pub(super) const USAGE_IN_USE: &str = "in use";

/// A meter with no limit.
pub(super) const USAGE_UNLIMITED: &str = "Unlimited";

/// What leads the link to the highlighted subscription's own usage page,
/// over the hint.
pub(super) const USAGE_DETAILS_PREFIX: &str = "Details at ";

/// What leads a failed read's reason: before anything was shown, and over a
/// report kept from the last good read.
pub(super) const USAGE_LOAD_FAILED: &str = "Couldn't load usage: ";
pub(super) const USAGE_REFRESH_FAILED: &str = "Couldn't refresh: ";

/// The mark a warning or error note opens with.
pub(super) const USAGE_NOTE_MARK: &str = "⚠ ";

/// What a section's rows sit under: the marker's width and two columns
/// more, so they read as one block under the provider's name.
pub(super) const USAGE_SECTION_INDENT: &str = "    ";

/// The extra inset of a per-model limit's rows under its sub-heading.
pub(super) const USAGE_GROUP_INDENT: &str = "  ";

/// Between a label and its value, and between a bar's parts.
pub(super) const USAGE_LABEL_GAP: &str = "  ";

/// Between the parts of a meter's trailer (`420 of 1,000 credits · resets
/// in 6d`), a balance and its detail, and the parts of a section's head.
pub(super) const USAGE_SEPARATOR: &str = " · ";

/// A limit's bar: the `/context` meter's cells, the longest on any terminal
/// with room for it and a countdown beside it, shorter only on a narrower
/// one, and never below the shortest — the text beside it giving way first.
pub(super) const USAGE_BAR_MIN: usize = 8;
pub(super) const USAGE_BAR_MAX: usize = 20;

/// The share used at which a bar turns amber, and red — the `/context`
/// meter's thresholds, as percentages.
pub(super) const USAGE_WARN_PERCENT: f64 = 75.0;
pub(super) const USAGE_FULL_PERCENT: f64 = 90.0;

/// A bar's spent cells while the limit is healthy — the success green.
pub(super) fn usage_meter_color() -> Color {
    context_usage_meter_color()
}

/// A bar's remaining cells.
pub(super) fn usage_empty_color() -> Color {
    context_usage_free_color()
}

/// A bar past [`USAGE_WARN_PERCENT`], and a warning note — the amber.
pub(super) fn usage_warn_color() -> Color {
    context_usage_warn_color()
}

/// A bar past [`USAGE_FULL_PERCENT`], an error note, a failed read — the red.
pub(super) fn usage_full_color() -> Color {
    context_usage_full_color()
}

/// The `in use` tag and `Unlimited` — the success green.
pub(super) fn usage_ok_color() -> Color {
    tool_ok_color()
}

// --- the read-only /hooks menu (docs/extensions/hooks-menu.md). It reuses the picker
// family's accents — model_selected_color() for the selection, model_id_color()
// for unselected labels, model_meta_color() for everything dim,
// the pages' title dress (`header::page_title_line`) for the titles,
// border_color() for the frame and the detail page's command box. ---

/// The events-level title.
pub(super) const HOOKS_TITLE: &str = "Hooks";

/// The detail page's title.
pub(super) const HOOKS_DETAIL_TITLE: &str = "Hook details";

/// The most list rows shown at once — the reference `Select`'s visible-option
/// count; a longer list scrolls to keep the selection **centered**
/// (`centered_window`, the `/model` list's), the window's edge rows wearing
/// the [`HOOKS_UP_MARKER`]/[`HOOKS_DOWN_MARKER`] overflow arrows.
pub(super) const HOOKS_MENU_MAX_ROWS: usize = 5;

/// The selected row's marker (the permission prompt's `❯`); unselected rows
/// get spaces the same width.
pub(super) const HOOKS_MARKER: &str = "❯ ";

/// The scrolled window's edge markers — more rows above / below.
pub(super) const HOOKS_UP_MARKER: &str = "↑ ";
pub(super) const HOOKS_DOWN_MARKER: &str = "↓ ";

/// Columns between the widest visible label and the description column, so
/// the summaries line up in a block (the `/settings` value column's idea).
pub(super) const HOOKS_DESC_GAP: usize = 3;

/// The label of the detail page's command box, set in its top border.
pub(super) const HOOKS_COMMAND_LABEL: &str = "Command";

/// The read-only banner under the count (events level only) — the reference's
/// info line with our file and assistant names, its docs link swapped for the
/// format's own doc.
pub(super) const HOOKS_INFO: &str = "ℹ Open a hook to trust it, or to stop trusting it. To \
add or modify hooks, edit hooks.json directly or ask alter-zero. See docs/extensions/hooks.md";

/// The note when the file holds hooks but the session has them off
/// (`/settings`, `ALTER_ZERO_HOOKS=0`) — the reference's restricted-by-policy
/// slot, red because every listed guard is currently not running.
pub(super) const HOOKS_DISABLED_NOTE: &str =
    "Hooks are disabled this session — enable them in /settings";

/// The empty state (an event with nothing configured), two dim lines.
pub(super) const HOOKS_EMPTY: &str = "No hooks configured for this event.";
pub(super) const HOOKS_EMPTY_HINT: &str =
    "To add hooks, edit hooks.json directly or ask alter-zero.";

/// The list levels' key hint, and the detail/empty pages' Esc-only one.
pub(super) const HOOKS_HINT: &str = "Enter to confirm · Esc to cancel";
pub(super) const HOOKS_DETAIL_HINT: &str = "Esc to go back";

/// Trust in the `/hooks` menu (`docs/config/config-review.md`): the amber badge an
/// untrusted hook's row wears, the detail page's `Trust:` values, and its
/// hint — Enter toggles.
pub(super) const HOOKS_UNTRUSTED_BADGE: &str = "⚠ not trusted";
pub(super) const HOOKS_TRUSTED_VALUE: &str = "✔ trusted";
pub(super) const HOOKS_UNTRUSTED_VALUE: &str = "⚠ not trusted — it does not run";
pub(super) const HOOKS_TRUST_HINT: &str = "Enter to trust · Esc to go back";
pub(super) const HOOKS_DISTRUST_HINT: &str = "Enter to stop trusting · Esc to go back";

/// The single-source tags — one `hooks.json`, one origin (the reference has
/// user/project/local/plugin layers; ours is user-level only,
/// `docs/extensions/hooks.md`): the `[User]` matcher-row prefix, the hook rows'
/// `User Settings` description, and the detail page's `Source:` label.
pub(super) const HOOKS_SOURCE_INLINE: &str = "User";
pub(super) const HOOKS_SOURCE_HEADER: &str = "User Settings";
pub(super) const HOOKS_SOURCE_LABEL: &str = "User settings";

/// The detail page's field-name column: `Source:` (the widest) plus its pad,
/// so the values line up (`Event:    PreToolUse`).
pub(super) const HOOKS_FIELD_COL: usize = 10;

/// The startup review (`docs/config/config-review.md`) — the hooks menu's sibling,
/// borrowing the `HOOKS_*` marker and frame and the ask modal's checkboxes;
/// only its own vocabulary lives here.
///
/// The explanation under each page's title.
pub(super) const REVIEW_HOOKS_INFO: &str = "Hooks run shell commands on their own whenever their \
event fires, outside the permission prompt. Only hooks you trust will run.";
pub(super) const REVIEW_MCP_INFO: &str = "An enabled server runs its command, or connects to its \
URL, whenever a session starts here. Its tool calls still follow your permission mode.";

pub(super) const REVIEW_PERSONAL_SCOPE: &str = "User";
pub(super) const REVIEW_PERSONAL_ORIGIN: &str = "your personal file";
pub(super) const REVIEW_MIXED_ORIGIN: &str = "your configuration";
pub(super) const REVIEW_PERSONAL_INFO: &str = "Each selected server starts now. Others are \
disabled in this directory. Tool calls still follow your permission mode.";

/// The servers page's question, under its title on every rung that keeps
/// the title.
pub(super) const REVIEW_MCP_QUESTION: &str = "Select any you wish to enable.";
pub(super) const REVIEW_PERSONAL_QUESTION: &str =
    "Press Space to select servers, then Enter to enable them.";

/// The two action rows on each page — what Enter on them answers.
pub(super) const REVIEW_TRUST_LABEL: &str = "Trust selected and continue";
pub(super) const REVIEW_SKIP_LABEL: &str = "Continue without trusting";
pub(super) const REVIEW_ENABLE_LABEL: &str = "Enable selected";
pub(super) const REVIEW_DISABLE_LABEL: &str = "Disable all";

/// The key hints, led by the navigation the `/mcp` list's hint leads with,
/// and saying what Esc means on each page.
pub(super) const REVIEW_HOOKS_HINT: &str =
    "↑/↓ to navigate · Space to select · Enter to confirm · Esc to continue without trusting";
pub(super) const REVIEW_MCP_HINT: &str =
    "↑/↓ to navigate · Space to select · Enter to confirm · Esc to disable all";

/// Between a key hint's entries — where a hint too wide for one row breaks.
pub(super) const REVIEW_HINT_SEPARATOR: &str = " · ";

/// A changed item's amber badge, and the line saying what it was: a hook's
/// old command, or what changed in a server's entry.
pub(super) const REVIEW_CHANGED_BADGE: &str = "changed";
pub(super) const REVIEW_WAS_PREFIX: &str = "was: ";
pub(super) const REVIEW_CHANGED_PREFIX: &str = "changed: ";

/// The gap before a badge (and a folded item's first detail row), and
/// before the title's `1/2` page counter.
pub(super) const REVIEW_BADGE_GAP: &str = "  ";
pub(super) const REVIEW_COUNTER_GAP: &str = "  ";

/// Between a file heading's scope word and its path: `User · ~/…`.
pub(super) const REVIEW_SCOPE_SEPARATOR: &str = " · ";

/// The line a windowed page's highlighted item names its file on, the file
/// headings being gone.
pub(super) const REVIEW_FROM_PREFIX: &str = "from ";

/// How many detail rows the highlighted item keeps on the rung that first
/// cuts it.
pub(super) const REVIEW_CAPPED_DETAIL_ROWS: usize = 3;

/// The `/mcp` manager (`docs/extensions/mcp.md`) — the hooks menu's twin, so it borrows
/// the whole `HOOKS_*` frame (marker, overflow arrows, window size, hints)
/// and adds only its own vocabulary.
///
/// The list page's title + hint.
pub(super) const MCP_TITLE: &str = "Manage MCP servers";
pub(super) const MCP_LIST_HINT: &str = "↑/↓ to navigate · Enter to confirm · Esc to cancel";
pub(super) const MCP_SERVER_HINT: &str = "↑/↓ to navigate · Enter to select · Esc to go back";
/// The empty list names both config files — "why isn't my server here?" is
/// its only question (the skills empty-state posture).
pub(super) const MCP_NONE_FOUND: &str = "No MCP servers configured. Add one at:";
/// The note under the list's count when MCP is off for the whole session
/// (the `/settings` **MCP** row): the rows still browse and toggle, but no
/// server connects until that row is back on — the `/hooks` and `/skills`
/// menus' disabled-note rule, red like the hooks one.
pub(super) const MCP_SESSION_OFF: &str = "MCP is off for this session — turn it on in /settings";
/// The detail page's field column (`Config location:  ` is the widest).
pub(super) const MCP_FIELD_COL: usize = 18;

/// The separator between a server row's name, status and tool count. It is
/// **chrome, not status**, so it stays [`model_meta_color`] dim at every
/// state — only the glyph carries the status colour. Painting it with the
/// glyph made a connected row's first `·` green while its second stayed dim.
pub(super) const MCP_ROW_SEPARATOR: &str = " · ";

/// Both detail pages' two-tone: **every field label is bright** (`Status:`,
/// `Tool name:`, `Description:`, `Parameters:`, a parameter's `● name`), and
/// the values they introduce are quiet by default — an address, a path, a
/// protocol revision, a count. The label is the column the eye runs down;
/// the value is what it stops on once it has found the row.
pub(super) fn mcp_detail_label_color() -> Color {
    ai_color()
}
pub(super) fn mcp_detail_value_color() -> Color {
    model_meta_color()
}

/// The exception: a value that is itself the answer to "is this server
/// working, and what can it do?" — the `Status:`/`Auth:` words and the
/// capability list — keeps the light the addresses around it give up.
pub(super) fn mcp_detail_state_color() -> Color {
    ai_color()
}

/// The tool's own description — **half white**: a step down from the label
/// announcing it, a clear step up from the schema prose below it. It is the
/// one paragraph on the page written *for* a reader rather than derived from
/// a schema, so it must not read as boilerplate; full white made it shout
/// over the labels that organise the page.
pub(super) fn mcp_description_color() -> Color {
    model_id_color()
}

/// The tool page's compact field spacing: one space after the label, not the
/// server page's [`MCP_FIELD_COL`] pad. Its two labels (`Tool name:`,
/// `Full name:`) are the same width, so they line up on their own and the
/// value sits where the eye already is instead of across a gulf.
pub(super) const MCP_TOOL_FIELD_GAP: &str = " ";

/// A prompt page's two labels, padded to one width for the same reason.
pub(super) const MCP_PROMPT_COMMAND_LABEL: &str = "Command:";
pub(super) const MCP_PROMPT_TITLE_LABEL: &str = "Title:  ";
/// The server page's row for a kind of thing that could not be listed, its
/// reason after it.
pub(super) const MCP_LISTING_FAILED: &str = "Couldn't load: ";
/// The server page's `Capabilities:` row beside its counts: a server that
/// takes on long jobs, and one that offers nothing at all.
pub(super) const MCP_OFFERS_TASKS: &str = "tasks";
pub(super) const MCP_OFFERS_NOTHING: &str = "none";

/// What stands between an entry's name and what a listing says beside it,
/// and the least room worth saying it in.
pub(super) const MCP_LISTING_GAP: &str = "  ";
pub(super) const MCP_LISTING_BESIDE_MIN: usize = 8;

/// A resource page's labels, padded to one width like a tool page's.
pub(super) const MCP_RESOURCE_URI_LABEL: &str = "URI:     ";
pub(super) const MCP_RESOURCE_TEMPLATE_LABEL: &str = "Template:";
pub(super) const MCP_RESOURCE_NAME_LABEL: &str = "Name:    ";
pub(super) const MCP_RESOURCE_TYPE_LABEL: &str = "Type:    ";
pub(super) const MCP_RESOURCE_SIZE_LABEL: &str = "Size:    ";

/// A skill's address, padded to its `Command:` label's width.
pub(super) const MCP_SKILL_URI_LABEL: &str = "URI:    ";
/// What a listing says beside a skill that can't be loaded, and what its
/// own page puts before the reason.
pub(super) const MCP_SKILL_REFUSED: &str = "can't be loaded";
pub(super) const MCP_SKILL_PROBLEM: &str = "Can't be loaded: ";
/// What its page says in the command's place of one the session has by no
/// name, before the reason: the **Skills** row is off, the user turned it
/// off, another skill has its name, or nothing tells it from another of its
/// server's.
pub(super) const MCP_SKILL_NOT_OFFERED: &str = "Not offered: ";
pub(super) const MCP_SKILLS_OFF: &str = "Skills are off in /settings";
pub(super) const MCP_SKILL_TURNED_OFF: &str = "turned off in /skills";
pub(super) const MCP_SKILL_NAME_TAKEN: &str = "another skill is called ";
pub(super) const MCP_SKILL_UNNAMED: &str = "another of the server's skills has its name";
/// A skill whose server keeps no list of its files.
pub(super) const MCP_SKILL_UNLISTED: &str = "The server doesn't say which files belong to it, so what is \
     loaded can't be checked. Every load asks first.";
/// How many of a skill's files its page names.
pub(super) const MCP_SKILL_FILES_SHOWN: usize = 10;

/// The bullet of the `Parameters:` and `Arguments:` listings and their
/// continuation-row indent (the same width, so a wrapped row hangs under its
/// own name).
pub(super) const MCP_PARAM_BULLET: &str = "  ● ";
pub(super) const MCP_PARAM_INDENT: &str = "    ";
/// The auth page's fixed lines.
pub(super) const MCP_AUTH_COPY_NOTE: &str =
    "Open this URL in your browser to authenticate (c to copy)";
pub(super) const MCP_AUTH_PASTE_NOTE: &str =
    "If the redirect page shows a connection error, paste the URL from your browser's address bar:";
pub(super) const MCP_AUTH_PROMPT: &str = "URL > ";
pub(super) const MCP_AUTH_RETURN_NOTE: &str =
    "Return here after authenticating in your browser. Press Esc to go back.";
pub(super) const MCP_AUTH_WAITING: &str = "Preparing the authorization request…";
pub(super) const MCP_AUTH_SUBMITTED: &str = "Checking the pasted URL…";
/// A failed sign-in's page: its title leads the server's name, and the
/// reason stays on screen, whole, over this hint (`docs/extensions/mcp.md`).
pub(super) const MCP_AUTH_FAILED_TITLE: &str = "Couldn't authenticate with ";
pub(super) const MCP_AUTH_FAILED_HINT: &str = "Enter to try again · Esc to go back";
/// The auth page's client form, shown when the authorization server
/// registers no client for this app or turned the user's own away
/// (`docs/extensions/mcp.md` *Pre-registered clients*). The title leads the server's
/// name. The page states facts and asks for fields — MCP describes no
/// provider, so it describes none.
pub(super) const MCP_CLIENT_TITLE: &str = "OAuth client for ";
/// What the auth page says while `Change OAuth client` looks the server's
/// authorization server up for the form — one status line, nothing to type.
pub(super) const MCP_CLIENT_LOOKUP: &str = "Looking up the authorization server…";
/// The issuer row's label — the authorization server as discovery named it
/// — padded to the redirect URI label's width so the two values line up.
pub(super) const MCP_CLIENT_ISSUER_LABEL: &str = "Issuer:        ";
/// The documentation row's label: the link the server's metadata gives,
/// the same width as the other two.
pub(super) const MCP_CLIENT_DOCS_LABEL: &str = "Docs:          ";
/// The redirect URI row: its label, and what stands in for the address
/// while the port typed is no port.
pub(super) const MCP_CLIENT_REDIRECT_LABEL: &str = "Redirect URI:  ";
pub(super) const MCP_CLIENT_REDIRECT_UNSET: &str = "set the callback port";
/// The form's three prompts, padded to one width so the values line up —
/// each a span of its own, which is how the caret finds its field's row.
pub(super) const MCP_CLIENT_PORT_PROMPT: &str = "Callback port > ";
pub(super) const MCP_CLIENT_ID_PROMPT: &str = "Client ID     > ";
pub(super) const MCP_CLIENT_SECRET_PROMPT: &str = "Client secret > ";
/// What an empty secret field means: the kept secret stays, or the client
/// is a public one.
pub(super) const MCP_CLIENT_SECRET_KEPT: &str = "unchanged — type to replace it";
pub(super) const MCP_CLIENT_SECRET_OPTIONAL: &str = "optional — leave empty if the client has none";
/// The form's keys: all three fields, or the secret alone.
pub(super) const MCP_CLIENT_HINT: &str =
    "Tab to switch fields · Enter to continue · Esc to go back";
pub(super) const MCP_CLIENT_SECRET_HINT: &str = "Enter to continue · Esc to go back";

/// The closing direction on the detail page.
pub(super) const HOOKS_MODIFY_NOTE: &str =
    "To modify or remove this hook, edit hooks.json directly or ask alter-zero to help.";

// --- The inline `/plugins` page (docs/extensions/plugins.md): the `/skills` menu's list
// — names and states, the highlighted one described beside them — under a tab
// strip, and the `/mcp` manager's detail pages — so it borrows both frames
// (the picker family's rows, `/settings`' headings, the fact rows, `/archive`'s
// numbered answers, the ask modal's chips) and adds only its own vocabulary. ---

/// The scope word a plugin's files are shown under on the startup review —
/// `Plugin hello@demo · …/hooks/hooks.json` — and what tells its servers
/// from a project's there.
pub const REVIEW_PLUGIN_SCOPE: &str = "Plugin";

/// The list page's title.
pub(super) const PLUGINS_TITLE: &str = "Plugins";

/// The tab strip's fixed tabs (`app::PluginsTab`): every plugin, the
/// installed ones and — last, after a tab per marketplace — the add tab.
pub(super) const PLUGINS_TAB_ALL: &str = "All";
pub(super) const PLUGINS_TAB_INSTALLED: &str = "Installed";
pub(super) const PLUGINS_TAB_ADD: &str = "+ Add";

/// What the empty search field matches on every tab but the add tab, whose
/// field takes a source instead and says which.
pub(super) const PLUGINS_SEARCH_PLACEHOLDER: &str = SKILLS_SEARCH_PLACEHOLDER;
pub(super) const PLUGINS_SOURCE_PLACEHOLDER: &str = "Type owner/repo, a git URL or a path";

/// The marks a strip too wide for the terminal shows where tabs are hidden
/// (codex's): `‹` at its left, `›` at its right.
pub(super) const PLUGINS_STRIP_MORE_LEFT: &str = "‹";
pub(super) const PLUGINS_STRIP_MORE_RIGHT: &str = "›";

/// The dim line under the title where a tab has nothing to count: what a
/// plugin is, while there is none, and on the add tab what a marketplace is.
pub(super) const PLUGINS_ABOUT: &str = "Plugins add skills, agents, hooks and MCP servers";
pub(super) const PLUGINS_ADD_ABOUT: &str =
    "A marketplace is a git repository or a directory that lists plugins";

/// The clauses of that line where there is something to count: on every plugin
/// and on a marketplace's how many are installed, on the installed ones how
/// many are on and how many have an update, then how long ago a marketplace
/// was read.
pub(super) fn plugins_installed_count(installed: usize, total: usize) -> String {
    if total == 0 {
        return "No plugins".to_string();
    }
    format!("{installed} of {total} installed")
}
pub(super) fn plugins_on_count(on: usize, installed: usize) -> String {
    format!("{on} of {installed} on in this directory")
}
pub(super) fn plugins_available(what: &str) -> String {
    format!("{what} available")
}
pub(super) fn plugins_updated(age: &str) -> String {
    format!("updated {age}")
}
/// …and of a marketplace found and never added, where (`in this project`).
pub(super) fn plugins_found(place: &str) -> String {
    format!("Found {place}, not added")
}

/// The headings a list of both stands under, installed ones first. They say it
/// once: a row that is not installed has no status of its own.
pub(super) const PLUGINS_GROUP_INSTALLED: &str = PLUGINS_TAB_INSTALLED;
pub(super) const PLUGINS_GROUP_AVAILABLE: &str = "Not installed";

/// The list rows shown at once: `/settings`' two sizes, with the headings
/// among them.
pub(super) const PLUGINS_BESIDE_MAX_ROWS: u16 = SETTINGS_BESIDE_MAX_ROWS;
pub(super) const PLUGINS_MENU_MAX_ROWS: u16 = SETTINGS_MENU_MAX_ROWS;

/// The name column: the widest name there is, up to a quarter of the page,
/// held between these two so that a narrow page still tells names apart and a
/// wide one leaves the description more than half of itself.
pub(super) const PLUGINS_NAME_COLS: (usize, usize) = (24, 34);

/// The narrowest a plugin is described beside the list: with the list's 44
/// columns at the narrowest name column and the gap, a terminal of 80.
pub(super) const PLUGINS_PREVIEW_MIN_COLS: usize = 32;

/// …and the narrowest the add tab describes a source beside its rows: how to
/// pin one ([`PLUGINS_ADD_PIN`]) on one row.
pub(super) const PLUGINS_ADD_PREVIEW_MIN_COLS: usize = 65;

/// The rows the highlighted plugin is described in, at every plugin, so ↑/↓
/// never resize the page: its title, the facts under it, a gap, what it does,
/// a gap and what it adds. Beside a longer list it has the list's rows. A
/// short terminal takes it down to the second size, the title over its facts
/// and one row more.
pub(super) const PLUGINS_CARD_ROWS: u16 = 6;
pub(super) const PLUGINS_CARD_MIN_ROWS: u16 = 3;

/// The add tab's last row while nothing is typed — it opens the add page.
pub(super) const PLUGINS_ADD_ROW: &str = "Add a marketplace…";

/// The add page: its title, what a marketplace is, and the field's dim
/// placeholder.
pub(super) const PLUGINS_ADD_TITLE: &str = "Add a marketplace";
pub(super) const PLUGINS_ADD_BLURB: &str = "A git repository or a directory holding a plugin marketplace — or a single plugin, read as a marketplace of one.";
pub(super) const PLUGINS_ADD_PLACEHOLDER: &str = "owner/repo";

/// The status column's marks: the `/skills` rows' `✔`/`◯` for an installed
/// plugin on or off here, the amber `▲` for one that is on with a newer copy
/// in its marketplace, `/mcp`'s `✘` for an installed copy a session does not
/// load, and `–` for one whose source this app cannot fetch. The dim ones are
/// what is off: the eye hunts down the column for the rest. `+` is a plugin
/// that can be installed, on its own page.
pub(super) const PLUGINS_ENABLED_MARK: &str = LOGIN_CONFIGURED_MARK;
pub(super) const PLUGINS_DISABLED_MARK: &str = LOGIN_UNCONFIGURED_MARK;
pub(super) const PLUGINS_UPDATE_MARK: &str = "▲";
pub(super) const PLUGINS_AVAILABLE_MARK: &str = "+";
pub(super) const PLUGINS_UNAVAILABLE_MARK: &str = "–";
pub(super) const PLUGINS_BROKEN_MARK: &str = "✘";

/// The status column's words, beside those marks — and the add tab's for an
/// official catalog already added.
pub(super) const PLUGINS_ENABLED: &str = "enabled";
pub(super) const PLUGINS_DISABLED: &str = "disabled";
pub(super) const PLUGINS_UPDATE: &str = "update";
pub(super) const PLUGINS_UNAVAILABLE: &str = "unavailable";
pub(super) const PLUGINS_BROKEN: &str = "not loaded";
pub(super) const PLUGINS_ADDED: &str = "added";
/// The column those marks and words take, sized for the longest of them
/// (`– unavailable`), so nothing toggled, typed or scrolled moves what is
/// beside it; and the add tab's (`✔ added`).
pub(super) const PLUGINS_STATUS_COLS: usize = 2 + 11;
pub(super) const PLUGINS_ADD_STATUS_COLS: usize = 2 + 5;

/// What a plugin's update is called: its version, or a newer copy where its
/// catalog names none.
pub(super) fn plugins_offered(version: &str) -> String {
    format!("{version} is available")
}
pub(super) const PLUGINS_UPDATE_UNNAMED: &str = "a newer copy is available";

/// The list's key hints, each clause with the order it gives way in on a
/// narrow terminal — highest first, `0` never — so a hint drops whole clauses
/// rather than ending on a cut word. A marketplace's tab has two keys of its
/// own, which the way there and the row's own keys give way to; one reads its
/// list again, in `/model`'s word, for `update` is what a plugin has.
pub(super) const PLUGINS_HINT_MOVE: (&str, u8) = (MODEL_MOVE_HINT.0, 7);
pub(super) const PLUGINS_HINT_TABS: (&str, u8) = ("←/→ to switch tabs", 4);
pub(super) const PLUGINS_HINT_TABS_MARKET: (&str, u8) = (PLUGINS_HINT_TABS.0, 6);
pub(super) const PLUGINS_HINT_OPEN: (&str, u8) = ("Enter to open", 3);
pub(super) const PLUGINS_HINT_ADD: (&str, u8) = ("Enter to add", 3);
pub(super) const PLUGINS_HINT_ENABLE: (&str, u8) = ("Space to enable", 5);
pub(super) const PLUGINS_HINT_DISABLE: (&str, u8) = ("Space to disable", 5);
pub(super) const PLUGINS_HINT_REFRESH: (&str, u8) = ("Ctrl+U to refresh", 2);
pub(super) const PLUGINS_HINT_REMOVE: (&str, u8) = ("Ctrl+R to remove", 1);

/// A detail page's hint and the confirmation's, clause by clause in the
/// order they give way (the list's rule): the way back is never left out.
pub(super) const PLUGINS_PAGE_HINT: [(&str, u8); 3] = [
    (MODEL_MOVE_HINT.0, 2),
    MODEL_SELECT_HINT,
    ("Esc to go back", 0),
];
pub(super) const PLUGINS_CONFIRM_HINT: [(&str, u8); 2] =
    [("Enter to confirm", 1), ("Esc to go back", 0)];
pub(super) const PLUGINS_ADD_HINT: [(&str, u8); 2] = [("Enter to add", 1), ("Esc to go back", 0)];

/// The list's placeholders: a search matching nothing, and the two empty
/// tabs, each naming where to go next…
pub(super) const PLUGINS_NO_MATCH: &str = "No matching plugins";
pub(super) const PLUGINS_NONE_INSTALLED: &str =
    "No plugins installed yet — find one under All, or add a marketplace under + Add";
pub(super) const PLUGINS_NONE_LISTED: &str =
    "No plugins listed yet — add a marketplace under + Add";
/// …and a marketplace that lists none, or would not read.
pub(super) const PLUGINS_NONE_HERE: &str = "No plugins listed";

/// The line over a marketplace's list when something is wrong with it: red,
/// before the reason, when its catalog would not read; amber for the `entries`
/// it skipped (`2 entries`), with the first one's reason.
pub(super) const PLUGINS_MARKET_BROKEN: &str = "Couldn't list its plugins: ";
pub(super) fn plugins_skipped(entries: &str, reason: &str) -> String {
    format!("{entries} skipped — {reason}")
}
/// …in as many rows as this: it is the fix, and the list is what the tab is for.
pub(super) const PLUGINS_NOTE_MAX_ROWS: usize = 3;

/// The note under the title when the session loads no plugin
/// (`ALTER_ZERO_PLUGINS=0`): the page still installs and toggles, red like
/// the `/skills` and `/mcp` session-off notes.
pub(super) const PLUGINS_SESSION_OFF: &str =
    "Plugins are off for this session (ALTER_ZERO_PLUGINS) — nothing installed is loaded";

/// What the add tab says of the highlighted row: of a typed source, how to add
/// it; of an official catalog, what adding it does and does not do.
pub(super) const PLUGINS_ADD_TYPED: &str = "Press Enter to add it";
pub(super) fn plugins_adds_tab(marketplace: &str) -> String {
    format!("Adds the {marketplace} tab, which lists its plugins")
}
pub(super) const PLUGINS_ADD_NOTHING_YET: &str = "Nothing is installed until you pick a plugin";
pub(super) fn plugins_listed_on(marketplace: &str) -> String {
    format!("Listed on the {marketplace} tab")
}
/// How to pin a source — `@ref` on the shorthand, `#ref` on any git source
/// (`plugins::source`) — said on the add tab under the typed source and the
/// row for any other, and on the add page.
pub(super) const PLUGINS_ADD_PIN: &str =
    "Pin a branch, tag or commit: owner/repo@ref, or #ref on a git URL";

/// What the list says of the highlighted plugin: who wrote it, that nothing
/// describes it, and what it adds (`1 skill · 2 hooks`) — or, of one that only
/// an install reads, when that is known.
pub(super) fn plugins_author(author: &str) -> String {
    format!("by {author}")
}
pub(super) const PLUGINS_NO_DESCRIPTION: &str = "No description";
pub(super) fn plugins_adds(contents: &str) -> String {
    format!("Adds {contents}")
}
pub(super) const PLUGINS_CONTENTS_LATER: &str = "Contents read once installed";

/// A plugin page's warning for one not yet installed that brings something
/// that runs — or whose contents are read only once it is installed — the
/// risk in Claude Code's opening words, then this app's own guard
/// (`docs/extensions/plugins.md` *Trust*).
pub(super) const PLUGINS_TRUST_NOTE: &str = "Plugins can run code on your computer — install only plugins you trust. Any hooks or MCP servers it brings wait for your review before they run.";

/// The two questions, each over what a yes costs and its answers.
pub(super) fn plugins_uninstall_question(plugin: &str) -> String {
    format!("Uninstall {plugin}?")
}
pub(super) fn plugins_remove_question(marketplace: &str) -> String {
    format!("Remove the {marketplace} marketplace?")
}
pub(super) fn plugins_remove_warning(plugins: &str) -> String {
    format!("It uninstalls the plugins installed from it: {plugins}.")
}
pub(super) const PLUGINS_UNINSTALL: &str = "Uninstall";
pub(super) const PLUGINS_UNINSTALL_WARNING: &str =
    "Its files and the data it kept are deleted. It can be installed again from its marketplace.";
pub(super) const PLUGINS_REMOVE: &str = "Remove";
pub(super) const PLUGINS_REMOVE_NONE: &str = "No plugin is installed from it.";
pub(super) const PLUGINS_CANCEL: &str = "Cancel";

/// The job line's closing clause: `Installing deploy… (4s · esc to cancel)`.
pub(super) const PLUGINS_JOB_CANCEL: &str = "esc to cancel";

// --- Transcript timestamps (Ctrl+O view only). Only the *user* message shows
// its wall-clock stamp: dim, right-aligned on its own line below the message
// (`hh:mm AM/PM`). AI replies, tools, and turn summaries record a stamp too but
// never display it; the inline view never shows any. See docs/rendering/timestamps.md. ---

/// Dim grey — the user message's right-aligned timestamp in the Ctrl+O transcript.
pub(super) fn timestamp_color() -> Color {
    tool_dim_color()
}

// --- Live status indicator (codex / Claude-Code style). While a turn is in
// flight a status line sits in the strip above the box (with a blank gap row
// between it and the box's top rule):
// `⣤⣀⣀⣀⣀⣀⣀⣀ {verb}… ({elapsed} · {↓|↑} {n} tokens · Thinking for {m})`. The
// line opens with the session's **spinner style** — by default `gravity`, a
// ball hopping along a braille track (`ui::spinner`, docs/screen/spinner.md; its
// consts are the `SPINNER_*` below). The working verb is picked
// per-turn (in `App`) and rests in the page titles' gradient
// ([`status_verb_color`]) under a codex-style **shimmer**: a bright band
// sweeps across it (see [`shimmer_spans`], ported from openai/codex
// `tui/src/shimmer.rs`). The elapsed / thinking / done
// times are humanized by [`format_elapsed`] (`45s`, `1m 30s`, `1h 1m`). On
// finish a dim `{done verb} for {n}` summary commits to scrollback behind its
// [`SUMMARY_MARK`] (a `HistoryItem::Summary`). See
// docs/screen/status-indicator.md. ---

/// Dim grey — the parenthesised metrics (`elapsed · tokens · esc to interrupt`)
/// and every ` · ` between them, the one before a coloured clause included.
pub(super) fn status_detail_color() -> Color {
    tool_dim_color()
}

/// The `Thinking for {m}` clause — the palette's purple, the one hue on the
/// line that means *reasoning*: the footer's thinking mode wears it too
/// ([`footer_qualifier_color`]), so the effort and the thinking it buys read
/// as one fact. Apart from the dim metrics and the amber retry clause in
/// every theme (`docs/screen/status-indicator.md`).
pub(super) fn status_thinking_color() -> Color {
    palette().purple
}

/// Amber — the `retrying {n}/{max}` clause. A warning hue (One-Dark yellow),
/// distinct from the dim metrics and the error red: the request hasn't failed,
/// it's recovering. See `docs/llm/llm.md`.
pub(super) fn status_retry_color() -> Color {
    palette().warning
}

/// Trailing ellipsis after the working verb (`Hatching…`).
pub(super) const STATUS_ELLIPSIS: &str = "…";

/// Arrow for output tokens while the reply streams.
pub(super) const STATUS_ARROW_DOWN: &str = "↓";

/// Arrow once a tool result is folded back in.
pub(super) const STATUS_ARROW_UP: &str = "↑";

/// The interrupt hint, the detail's final clause while a turn is in flight —
/// codex's `Esc to interrupt` discoverability hint, lowercased to match this
/// codebase's hint convention (`(ctrl+o to expand)`, `esc return`).
pub(super) const STATUS_INTERRUPT_HINT: &str = "esc to interrupt";

// --- Waiting for a lost connection (docs/llm/offline.md): the status line's
// verb and clause while no connection can be made to the provider, and the
// ripple row hanging under it. ---

/// The verb the status line wears while the backend waits for a connection it
/// cannot make — in place of the turn's own verb and of any task's
/// activeForm, since waiting is all the turn is doing.
pub(super) const OFFLINE_VERB: &str = "Waiting for internet";

/// The clause naming how long the host has been gone, in the retry clause's
/// slot: `offline for 45s`.
pub(super) const OFFLINE_CLAUSE: &str = "offline for ";

/// Amber — the spinner's light, the offline verb's resting colour under its
/// shimmer, the `offline for` clause, the ripple's dot and the host in the row
/// under the line. The retry clause's own caution tone: the request has not
/// failed, it is waiting.
pub(super) fn status_offline_color() -> Color {
    palette().warning
}

/// The ripple's frames — a dot sending rings out and drawing them back in,
/// the shape of a signal being sent to a host that does not answer. Every
/// frame is the same width, so the text after it never jitters.
pub(super) const OFFLINE_FRAMES: &[&str] = &[
    "   ·   ", "  (·)  ", " ((·)) ", "(((·)))", " ((·)) ", "  (·)  ",
];

/// How long each ripple frame shows — a sub-second cycle, calm beside the
/// spinner.
pub(super) const OFFLINE_FRAME_INTERVAL: Duration = Duration::from_millis(160);

/// How much of the dot's amber each ring out loses toward the dim, so the
/// widest frame fades with distance instead of reading as a bracket soup.
pub(super) const OFFLINE_RING_FADE: f32 = 0.25;

/// The gap between the ripple and the row's text.
pub(super) const OFFLINE_RIPPLE_GAP: &str = "  ";

/// The row's text around the host: `No connection to {host} — trying again ·
/// {n} attempts`. Short on purpose — the status line's verb already says the
/// turn is waiting — so the row fits one 80-column line beside an ordinary
/// host and leaves the reassurance to the count ticking.
pub(super) const OFFLINE_ROW_LEAD: &str = "No connection to ";

/// The background compaction row while its summary is being written
/// (`docs/context/background-compaction.md` *What the user sees*) — the elapsed
/// follows after ` · `.
pub(super) const COMPACTION_WRITING_ROW: &str = "Compacting in the background";

/// The background compaction row once its summary is written and held — the
/// ceiling's share of the window follows, with its `%`.
pub(super) const COMPACTION_HELD_ROW: &str = "Summary ready · swaps in at ";
pub(super) const OFFLINE_ROW_TAIL: &str = " — trying again · ";

/// Dim grey — the words of the committed `"{done verb} for {n}"` turn summary.
pub(super) fn status_done_color() -> Color {
    tool_dim_color()
}

/// What a finished turn's line opens on: an asterisk, the sign of the footnote
/// that line is, as dim as the words after it ([`status_done_color`]). The
/// steps' own settled lines have no mark, so it tells the end of the turn from
/// one more of them. The `sparkle` spinner passes through the same star, but
/// lit, so a turn that has ended can't be taken for one still running
/// (`docs/screen/status-indicator.md` *The mark*).
pub(super) const SUMMARY_MARK: &str = "✻ ";

/// Marks a summary's token total as partly the app's estimate: an
/// interrupted turn's receipt, whose cut round never reported its usage
/// (`docs/input/interrupt.md`). The `/context` page's mark for a count it made
/// itself, so a bare number on a receipt is always the provider's own.
pub(super) const SUMMARY_ESTIMATE_MARK: &str = CONTEXT_USAGE_ESTIMATE_MARK;

/// The status line's row in the streaming strip.
pub(super) const STATUS_ROWS: u16 = 1;

/// A blank row between the status line and the box's top rule, so the status
/// never butts up against the box (mirrors the gap above, under the preview).
pub(super) const STATUS_GAP_ROWS: u16 = 1;

// --- The verb's shimmer wave (ported from openai/codex `shimmer_spans`): each
// char's colour blends from its resting colour toward the bright text colour
// by a raised-cosine band that sweeps the text once per `SHIMMER_SWEEP`. The wave's
// phase derives from the boundary-supplied `TurnStatus::elapsed`, keeping the
// renderer pure (codex reads a process clock instead). ---

/// The status verb's **resting** colour at display column `col` of its
/// `total`-column text (`Hatching…`, a task's activeForm): the page titles'
/// dress (`/mcp`, `/skills` — [`header_gradient_at`]), so the one word in
/// motion on the line follows `/theme` the way the headlines do. Codex rests
/// its verb on grey; the crest's sweep toward [`shimmer_highlight`] is
/// unchanged over the gradient (`docs/screen/status-indicator.md`).
pub(super) fn status_verb_color(col: usize, total: usize) -> Color {
    header_gradient_at(col, total)
}

/// The bright white the band's crest blends toward.
pub(super) fn shimmer_highlight() -> Color {
    ai_color()
}

/// One full sweep of the band across the text (codex's `sweep_seconds`).
pub(super) const SHIMMER_SWEEP: Duration = Duration::from_secs(2);

/// Off-text run-in/out, in chars, so the band slides on and off the ends
/// instead of wrapping abruptly (codex's `padding`).
pub(super) const SHIMMER_PADDING: usize = 10;

/// The band's half-width in chars (codex's `band_half_width`).
pub(super) const SHIMMER_BAND_HALF_WIDTH: f32 = 5.0;

/// The crest's blend toward the highlight (codex blends `t * 0.9`).
pub(super) const SHIMMER_MAX_BLEND: f32 = 0.9;

// --- The spinner **styles** (docs/screen/spinner.md): what the status line opens
// with, `/spinner` choosing one and `gravity` the default. The catalog's
// *identity* — names, order, descriptions — is `app::Spinner`; its *look* is
// here, beside every other styling decision, and `ui::spinner` draws the one
// from the other. A style is a picture of one thing that really moves, and
// its times below are that thing's own, so the catalog runs from a swell
// more than three seconds long to a level meter's beats, two a second. Every
// style keeps the same rules, pinned by `ui::tests::spinner`:
//
// - every frame is one width, `SPINNER_TRACK_CELLS` at most, in single-width
//   glyphs (docs/rendering/table-streaming.md "Wide glyphs"), so the verb after it
//   never jitters;
// - it is drawn in braille dots or in the lower block bars, the sparkle alone
//   in stars, never in a glyph that means something elsewhere on screen;
// - what rests is dim, what moves wears the banner's wash (the warning amber
//   while the turn waits for its connection, docs/llm/offline.md), and a light
//   going out fades to an ember first;
// - it moves by shape and not by colour alone, so it still moves under a
//   theme that can't blend. ---

/// The cells of a wide style's picture: sixteen dot columns by four dot rows
/// in braille, the resolution that lets a ball visibly hop and a ring visibly
/// spread where a table of glyphs could only step. The most a style may
/// take, too, so the `/spinner` page's sample line reads whole beside its
/// list on an 80-column terminal.
pub(super) const SPINNER_TRACK_CELLS: usize = 8;

/// What a spinner's light fades toward before it goes out — the palette's
/// `ember`, fainter than the dim that resting things wear, so a dying light
/// is never taken for one of them.
pub(super) fn spinner_ember_color() -> Color {
    palette().ember
}

/// The share of the wash a moving part keeps at its dimmest: a bar at its
/// lowest, a strand where it crosses the other. Well under the crest, and
/// still in sight in the themes with the faintest ember.
pub(super) const SPINNER_LOW_LIGHT: f32 = 0.3;

/// The block bars `tide` and `bars` stand up, an eighth of a cell a step.
/// The full block is left out, so a bar always stands clear of the row
/// above it.
pub(super) const SPINNER_BLOCK_BARS: [char; 7] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇'];

/// `tide` — how long the swell takes to roll its own length, which is the
/// whole line's.
pub(super) const SPINNER_TIDE_PERIOD: Duration = Duration::from_millis(3400);

/// The `tide`'s height at its crest, in [`SPINNER_BLOCK_BARS`] steps: low enough
/// that a row of it lies beside the verb rather than walling it off.
pub(super) const SPINNER_TIDE_CREST: usize = 6;

/// `helix` — one whole turn of its strands, which reads as a twist rolling
/// along the line. Slow enough to follow one strand by eye.
pub(super) const SPINNER_HELIX_PERIOD: Duration = Duration::from_millis(4000);

/// `ripple` — from one drop to the next.
pub(super) const SPINNER_RIPPLE_PERIOD: Duration = Duration::from_millis(2800);

/// How long the drop takes to reach the water, gathering speed.
pub(super) const SPINNER_RIPPLE_FALL: Duration = Duration::from_millis(380);

/// How far out the ring has run by the time the next drop lands, in dot
/// columns from the middle. The walls are 7.5 away, so it leaves the line
/// rather than stopping at them.
pub(super) const SPINNER_RIPPLE_REACH: f32 = 9.5;

/// Half the ring's width, in dot columns.
pub(super) const SPINNER_RIPPLE_HALF_WIDTH: f32 = 2.25;

/// The ring's height as it leaves the drop, in dot rows: a splash as high as
/// the drop fell from. It sinks to nothing as it runs.
pub(super) const SPINNER_RIPPLE_HEIGHT: f32 = 3.0;

/// `sparkle` — a star from a point to full bloom, all of them single-width.
/// `✲` and not `✳`, which some terminals draw as an emoji two columns wide.
/// A finished turn's line opens on the fifth, dim ([`SUMMARY_MARK`]).
pub(super) const SPINNER_SPARKLE_STARS: [char; 6] = ['·', '✢', '✲', '✶', '✻', '✽'];

/// One twinkle: 120 ms a size, out and back.
pub(super) const SPINNER_SPARKLE_PERIOD: Duration = Duration::from_millis(1440);

/// `gravity` — one round trip of the ball along the track (left wall → right
/// wall → left) at constant speed, reversing hard at each wall.
pub(super) const SPINNER_GRAVITY_SWEEP: Duration = Duration::from_millis(2400);

/// One hop of the `gravity` ball, floor to floor — four per round trip, so it
/// touches down exactly as it meets each wall.
pub(super) const SPINNER_GRAVITY_HOP: Duration = Duration::from_millis(600);

/// `heartbeat` — one sweep of the pen, and so one beat: fifty a minute, a
/// heart at rest.
pub(super) const SPINNER_HEARTBEAT_SWEEP: Duration = Duration::from_millis(1200);

/// The trace the pen draws, as the top and bottom dot row of each column:
/// the small bump before the beat, the dip, the spike, one dot wide, and its
/// fall below the line, and the rounder bump after it.
pub(super) const SPINNER_HEARTBEAT_TRACE: [(usize, usize); 16] = [
    (2, 2),
    (2, 2),
    (2, 2),
    (1, 1),
    (2, 2),
    (2, 2),
    (3, 3),
    (0, 2),
    (2, 3),
    (2, 2),
    (2, 2),
    (1, 1),
    (1, 1),
    (2, 2),
    (2, 2),
    (2, 2),
];

/// The dot columns kept clear ahead of the pen.
pub(super) const SPINNER_HEARTBEAT_GAP: usize = 3;

/// `comet` — from one comet to the next.
pub(super) const SPINNER_COMET_PERIOD: Duration = Duration::from_millis(1056);

/// How long the `comet`'s head takes over a dot column: across the line in
/// three quarters of a second.
pub(super) const SPINNER_COMET_STEP: Duration = Duration::from_millis(48);

/// How long a column glows once the head has reached it. That is the tail,
/// ten dot columns of it.
pub(super) const SPINNER_COMET_BURN: Duration = Duration::from_millis(480);

/// How long a column stays two dots deep. That is the head, three dot
/// columns of it.
pub(super) const SPINNER_COMET_HEAD: Duration = Duration::from_millis(144);

/// How many dot rows the `comet` falls on its way across: as many as its
/// head leaves it in a cell of four.
pub(super) const SPINNER_COMET_FALL: f32 = 2.0;

/// `whirl` — the cells of its ring.
pub(super) const SPINNER_WHIRL_CELLS: usize = 2;

/// One lap of the `whirl`.
pub(super) const SPINNER_WHIRL_LAP: Duration = Duration::from_millis(720);

/// The ring's dots (column, row), clockwise from the top.
pub(super) const SPINNER_WHIRL_RING: [(usize, usize); 8] = [
    (1, 0),
    (2, 0),
    (3, 1),
    (3, 2),
    (2, 3),
    (1, 3),
    (0, 2),
    (0, 1),
];

/// The `whirl`'s arc at its shortest and its longest, in dots: a head and a
/// tail at least, and always a gap in the ring for it to chase across.
pub(super) const SPINNER_WHIRL_ARC: (usize, usize) = (2, 6);

/// `bars` — each bar's own beat. No two share a multiple short enough to
/// notice, so the bars never fall into step.
pub(super) const SPINNER_BARS_BEATS: [Duration; 5] = [
    Duration::from_millis(430),
    Duration::from_millis(560),
    Duration::from_millis(370),
    Duration::from_millis(640),
    Duration::from_millis(490),
];

/// The `bars`' height at their loudest, in [`SPINNER_BLOCK_BARS`] steps.
pub(super) const SPINNER_BARS_CREST: usize = 7;

/// How much of its beat a bar spends jumping up; the rest is its fall, as a
/// level meter's needle does.
pub(super) const SPINNER_BARS_ATTACK: f32 = 0.22;

/// The swell under the beats, from loud to quiet and back.
pub(super) const SPINNER_BARS_MEASURE: Duration = Duration::from_millis(1700);

/// How high a bar still jumps at the measure's quietest, of its full height.
pub(super) const SPINNER_BARS_QUIET: f32 = 0.4;

/// How far apart, in turns, each bar starts from the one before it, in its
/// beat and in the measure.
pub(super) const SPINNER_BARS_STAGGER: f32 = 0.4;

// --- Slash-command palette. A scrolling, single-line-per-command list pinned
// **below the input box** (a third live-region band) whenever the input is a bare
// command token. Each row is the `→ ` marker (on the selection) or its two-space
// inset, `/name` padded to a column, then its description — the marker the `@`
// and `$` pickers below share. The highlighted row also lights up cyan whole —
// name *and* description the same colour — while the others are dimmed grey.
// At most `MENU_MAX_COMMANDS` commands show at once, over a dim `(n/total)`
// counter; longer lists scroll to keep the selection centered
// (`centered_window_rows`, the `/model` list's rule), and the band never takes
// more than `MENU_MAX_ROWS`. ---

/// The most commands the palette lists at once — the `/settings` picker's
/// five; longer match lists scroll within this (`centered_window_rows` keeps
/// the selection on the middle row, like the `/model` and `/resume` lists, so
/// the commands above and below it stay in view), the `(n/total)` counter
/// under them saying where the highlight is and how many commands match. The
/// registry has outgrown the window — a bare `/` shows `/clear` through
/// `/compact` and ↓ scrolls the rest in (the
/// `the_palette_shows_five_commands_over_a_counter` /
/// `the_palette_keeps_the_highlight_centered_as_it_scrolls` tests pin both
/// halves).
pub(super) const MENU_MAX_COMMANDS: usize = 5;

/// The most rows the palette band takes, its counter's row included — a
/// ceiling only a narrow terminal reaches. Where a description *wraps*
/// (`menu_row_lines` continues it on rows indented to the description column
/// instead of clipping it) each command takes more than one row, and the
/// window shows fewer whole commands rather than a band taller than this,
/// centering the selection by rows. At widths where every description fits
/// its row, the five commands and the counter take six.
pub(super) const MENU_MAX_ROWS: u16 = 8;

/// The column descriptions start at, in the palette and in the `$` skill
/// picker — the [`MENU_MARKER`] (or its inset) and the name are padded out to
/// here so the descriptions line up in a tidy column regardless of
/// command-name length. Two past the 25 it was before the
/// rows wore the marker, so the name keeps the room it had; 80 columns still
/// leave every description (≤ 53 columns) its own row.
pub(super) const MENU_DESC_COL: usize = 27;

/// What the band under a prompt's command says of each argument it names
/// (`docs/extensions/mcp-prompts.md`), before its description.
pub(super) const MENU_ARGUMENT_REQUIRED: &str = "required";
pub(super) const MENU_ARGUMENT_OPTIONAL: &str = "optional";

/// The selected row's arrow marker, in every band below the box that lists
/// something to pick — the palette, the `@` file picker, the `$` skill
/// picker. Unselected rows open on [`MENU_INDENT`] instead.
pub(super) const MENU_MARKER: &str = "→ ";

/// The unselected rows' inset — the marker's width in spaces, so the names
/// start at the same column on every row.
pub(super) const MENU_INDENT: &str = "  ";

/// Cyan — the **selected** row: its `/name` *and* description share this colour
/// (for consistency); the name is additionally bold.
pub(super) fn menu_selected_color() -> Color {
    palette().accent
}

/// Dim grey — an unselected row (name and description alike).
pub(super) fn menu_dim_color() -> Color {
    tool_dim_color()
}

/// What a skill's row in the palette says ahead of its description. Enter runs
/// a command and only fills in a skill's name, and nothing else on the row
/// tells them apart (`docs/input/slash-skills.md` *The `/` menu*). In brackets,
/// so it doesn't read as the description's first word.
pub(super) const MENU_SKILL_LABEL: &str = "[Skill] ";

/// What an MCP prompt's row says there. What it sends is its server's words,
/// and a plugin's skill may have a name just like it
/// (`docs/extensions/mcp-prompts.md` *Names*).
pub(super) const MENU_PROMPT_LABEL: &str = "[MCP] ";

/// What the row of a skill an MCP server offers says there: Enter fills in
/// its name, as it does a skill's, and what it says is its server's, as a
/// prompt's is (`docs/extensions/mcp-skills.md`). The `$` picker, all of
/// whose rows are skills, says [`MENU_PROMPT_LABEL`].
pub(super) const MENU_MCP_SKILL_LABEL: &str = "[MCP skill] ";

/// The palette's single placeholder row when the `/token` matches no command.
pub(super) const MENU_NO_MATCH: &str = "No matching commands";

// --- The `@` file picker. A file list pinned **below the input box** (the
// palette's slot — the bands never show together), opened by an `@token` under
// the cursor — a port of codex's file-search popup. Each row is columned —
// `→ name  parent/  …  File|Dir` — reusing the palette's `→` marker and its
// cyan-selected / dim-unselected colours, additionally **bolding the
// characters the query matched** (worked out for the rows drawn), over the
// palette's dim `(n/total)` counter. See docs/input/file-search.md. ---

/// The most file rows shown at once — the `/` palette's five, as in the `$`
/// picker; the rest of the matches (every one the search found) scroll under
/// a highlight kept on the middle row (`centered_window`), and the
/// `(n/total)` counter under them is a row of its own.
pub(super) const FILE_MENU_MAX_ROWS: u16 = 5;

/// The picker's single placeholder row while a search is in flight.
pub(super) const FILE_MENU_SEARCHING: &str = "Searching…";

/// The picker's single placeholder row when the query matched nothing.
pub(super) const FILE_MENU_NO_MATCH: &str = "No matching files";

/// Closes the `(n/total)` counter's total when the walk stopped at its cap
/// — `(1/10000+)` — since the list it counts is then only part of the
/// workspace, and the total a floor.
pub(super) const FILE_MENU_PARTIAL_MARK: &str = "+";

/// Gap between the name column and the parent-dir column (the name column is
/// the widest visible name plus this).
pub(super) const FILE_MENU_GAP: usize = 2;

/// Columns reserved at the right edge for the kind label — `File`/`Dir`
/// left-aligned in this slot, so both start at `width − FILE_MENU_TYPE_WIDTH`.
pub(super) const FILE_MENU_TYPE_WIDTH: usize = 6;

/// The parent-dir cell of a root-level entry (its parent is the cwd itself).
pub(super) const FILE_MENU_ROOT_DIR: &str = "./";

/// The kind-column label for a directory match.
pub(super) const FILE_MENU_DIR_LABEL: &str = "Dir";

/// The kind-column label for a file match.
pub(super) const FILE_MENU_FILE_LABEL: &str = "File";

/// The kind-column label for an MCP server's resource.
pub(super) const FILE_MENU_RESOURCE_LABEL: &str = "MCP";

// --- The `$` skill picker. A fourth band in the same slot, opened while the
// cursor sits in a usable `$mention`: one row per matching skill — `$name`,
// matched characters bolded, then the skill's own description, `…`-cut at the
// width — over the palette's dim `(n/total)` counter. The rows are the
// palette's own for a skill (`clipped_row`): its marker, inset and colours, and
// its `MENU_DESC_COL`. See docs/input/skill-mentions.md. ---

/// The most skill rows shown at once — the `/` palette's five, a row each,
/// since a description is `…`-cut rather than wrapped; longer lists scroll
/// under a highlight kept on the middle row (`centered_window`, the palette's
/// window), and the `(n/total)` counter under them is a row of its own.
pub(super) const SKILL_MENU_MAX_ROWS: u16 = 5;

/// The band's single placeholder row when the query matched no skill.
pub(super) const SKILL_MENU_NO_MATCH: &str = "No matching skills";

// --- The `?` shortcuts band. A keyboard-shortcuts overview pinned **below the
// input box** (the palette's slot — the two never show together), toggled by
// `?` from an empty composer — a port of codex's footer shortcut overlay
// (`footer.rs::shortcut_overlay_lines`): `{key} for {thing}` entries, keys
// cyan, labels dim, inset by `MENU_INDENT` like the footer rows whose slot it
// takes (codex's overlay, a footer mode, wears its footer's indent too). The
// entries run down **as many columns as the terminal holds whole** — up to
// six on a wide one; two with each label's `for`/`to` dropped on a narrow
// pane, then one — so a wider terminal spends its width on columns rather
// than leaving the row empty and spending rows below the box. See
// docs/input/shortcuts.md. ---

/// The bindings listed in the band, as `(key, label)` pairs **in reading
/// order**: the band fills its columns top to bottom (column-major, like
/// `ls`), so neighbours here are neighbours in a column. Grouped so that
/// whatever the column count, each column reads as a run of related keys —
/// the composer's sigils and history, then editing and the running turn,
/// then the views, the modes and the way out (at three columns, the 80-column
/// layout, those are exactly the three columns). The `esc` entry is
/// context-sensitive — [`shortcuts_lines`] swaps it for
/// [`SHORTCUTS_INTERRUPT`] while a turn runs (codex's quit entry does the
/// same) and for the [`SHORTCUTS_BACKTRACK`] edit hint when idle with a
/// previous user message to edit (docs/input/backtrack.md).
///
/// Every label leads with ` for ` or ` to `, which a pane too narrow for two
/// columns in the full wording drops to keep two (`terse_label`). An entry is
/// a column's width wherever it lands, so a long one widens whichever column
/// the layout puts it in and can cost a column at the width it used to fit:
/// `the_band_spends_a_wider_terminal_on_columns_not_rows` pins where the
/// column counts change.
pub(super) const SHORTCUTS: &[(&str, &str)] = &[
    ("/", " for commands"),
    ("!", " for shell command"),
    ("@", " for file paths"),
    ("$", " to mention skills"),
    ("↑", " for input history"),
    ("ctrl+r", " to search history"),
    ("shift+enter", " for newline"),
    ("ctrl+v", " for image paste"),
    ("ctrl+w/u/k", " to kill text"),
    ("tab", " to queue next turn"),
    ("alt+↑", " to edit queue"),
    ("ctrl+b", " to background"),
    ("ctrl+o", " for transcript"),
    ("ctrl+d", " for llm context"),
    ("ctrl+t", " to cycle thinking"),
    ("shift+tab", " for permissions"),
    ("esc", " to quit"),
    ("ctrl+c", " to quit"),
];

/// The `tab` entry while the empty box shows a suggestion, which Tab takes
/// (`docs/input/prompt-suggestion.md`): there is no running turn to queue
/// behind then. Shorter than the entry it stands in for, so no column moves.
pub(super) const SHORTCUTS_SUGGESTION: (&str, &str) = ("tab", " to use suggestion");

/// The `esc` entry while a turn is in flight, where Esc interrupts it (see
/// [`shortcuts_lines`]; the idle edit hint is [`SHORTCUTS_BACKTRACK`]).
pub(super) const SHORTCUTS_INTERRUPT: (&str, &str) = ("esc", " to interrupt");

/// The fewest rows the band packs its entries into, however wide the
/// terminal: past three rows of six columns a wider terminal adds no more
/// columns, since a two-row ribbon across an ultra-wide pane reads as a
/// toolbar to scan rather than a list to read.
pub(super) const SHORTCUTS_MIN_ROWS: usize = 3;

/// The narrowest gap between two columns — a layout fits a width only with
/// at least this many blank columns after each column's widest entry. Any
/// fewer and two entries read as one run-on line, as they did when a fixed
/// column once left a single space between them.
pub(super) const SHORTCUTS_MIN_GUTTER: usize = 2;

/// The widest gap between two columns. The width a layout does not need is
/// shared out between its gaps, so the band reaches across the row rather
/// than bunching at its left with the right side empty — but no further
/// apart than this, or an ultra-wide terminal would scatter a three-row band
/// across the screen.
pub(super) const SHORTCUTS_MAX_GUTTER: usize = 6;

/// What opens the dim last row of a band cut short by a terminal without
/// the rows for it — `… +12 more`, the permission prompt's `… +N more
/// waiting` idiom. A static overview has no window to scroll, so the row
/// names what is hidden rather than pointing at it.
pub(super) const SHORTCUTS_MORE_MARKER: &str = "…";

/// Cyan — an entry's key (the palette-selection accent).
pub(super) fn shortcuts_key_color() -> Color {
    menu_selected_color()
}

/// Dim grey — an entry's label (codex dims the whole overlay), and the
/// `… +N more` row of a band cut short.
pub(super) fn shortcuts_text_color() -> Color {
    tool_dim_color()
}

// --- Esc-Esc backtrack (docs/input/backtrack.md). A primed first Esc takes the
// footer slot with a hint naming the second (codex's `esc_backtrack_hint`
// footer); the transcript overlay then highlights the selected user message
// by *reversing* its rows (codex's `user_message_style().reversed()`). ---

/// The primed hint's key, bold-cyan like the search-line hint keys.
pub(super) const BACKTRACK_HINT_KEY: &str = "esc";

/// The primed hint's dim label — codex's "esc again to edit previous message"
/// wording, minus the key it highlights separately.
pub(super) const BACKTRACK_HINT_LABEL: &str = " again to edit previous message";

/// The shortcuts-band `esc` entry while idle with a backtrack target: the
/// gesture replaces quit as Esc's idle meaning (see [`shortcuts_lines`]).
pub(super) const SHORTCUTS_BACKTRACK: (&str, &str) = ("esc esc", " to edit previous");

// --- Queued messages. While a turn streams, messages submitted with Enter (or
// Tab) join `App::queued` and are shown **above the box** (in the strip, just
// under the status line's gap) styled exactly like a sent user message — the
// `❯ ` bullet, the dark background, wrapped — so a queued follow-up reads like
// it is already on its way. The queue is a sequence of turn-batches: Enter
// appends to the current batch, **Tab opens a new one**, and the loop sends one
// batch per turn-end (a blank row divides the batches). See docs/input/queue.md. ---

/// Indent prefixed to every queued row, insetting the queue from the strip's
/// left edge; the dark user-message block starts after it.
pub(super) const QUEUED_INDENT: &str = "  ";

// --- The session-context footer: two rows pinned under the input box (codex's
// footer status line, grown a row). The model row names what the session
// talks to — the model, its modes, the running shells — with the context
// gauge pinned at its right edge; the workspace row under it names where the
// work happens — the cwd and the branch checked out there — with the
// permission mode pinned under the gauge. See docs/screen/footer.md. ---

/// How many rows the session footer takes: the model row over the
/// workspace row. An occupant (the Ctrl+R line, the `Shell mode` hint, the
/// Esc-Esc hint, the roster's hints) takes the model row's place, so the
/// slot keeps this height whoever is in it.
pub(super) const FOOTER_ROWS: u16 = 2;

/// Indent prefixed to the footer rows (codex's `FOOTER_INDENT_COLS`).
pub(super) const FOOTER_INDENT: &str = "  ";

/// Separator between the footer's segments (codex's dim ` · `).
pub(super) const FOOTER_SEPARATOR: &str = " · ";

/// Between the cwd and the branch checked out there — `~/repo ⎇ main`. The
/// `⎇` (alternative key) is the prompts' and editors' branch mark, and on
/// this row it means exactly that: what follows is a git branch. Dim, like
/// the ` · ` punctuation.
pub(super) const FOOTER_BRANCH_SEPARATOR: &str = " ⎇ ";

/// The context gauge's bar: its cells, filled for the share of the window
/// the conversation holds ([`super::meter::filled_cells`]) and hollow for
/// the rest — `▰▰▱▱▱▱▱▱`, a shape that reads without colour.
pub(super) const FOOTER_GAUGE_CELLS: usize = 8;
pub(super) const FOOTER_GAUGE_FILLED: &str = "▰";
pub(super) const FOOTER_GAUGE_EMPTY: &str = "▱";

/// The footer's text colour — every segment dim, codex's no-theme-colours
/// status-line style.
pub(super) fn footer_color() -> Color {
    tool_dim_color()
}

/// The model's name — the accent, codex's cyan model (its status line with
/// theme colours on): what the session talks to is the row's first fact.
/// The separators stay [`footer_color`], so the named things stand out from
/// the punctuation between them (`docs/screen/footer.md`).
pub(super) fn footer_model_color() -> Color {
    menu_selected_color()
}

/// The model's qualifiers beside its name — the Ctrl+T thinking mode and a
/// selected speed tier (`medium fast`) — in the status line's thinking
/// colour ([`status_thinking_color`]), one colour for what those keys turn.
pub(super) fn footer_qualifier_color() -> Color {
    status_thinking_color()
}

/// After the speed tier's name while it is being refused, in the footer's dim
/// (`fast paused`): requests go at standard speed until the pause is over
/// (`docs/llm/fast-mode.md`), so nothing there claims the tier's colour.
pub(super) const FOOTER_TIER_PAUSED: &str = "paused";

/// The working directory's own name, bold, and the `▸` before it — the
/// link blue, as GNU `ls` paints a directory bold blue. Not codex's green:
/// green says how something ended (a finished tool, a diff's `+`), and a
/// green path read as one more of them. The banner's cwd row wears the
/// same dress (`footer::cwd_spans`), so the path reads the same wherever
/// the app names it.
pub(super) fn footer_cwd_color() -> Color {
    palette().link
}

/// The folders above the working directory (`~/src/`) — the row's dim
/// ([`footer_color`]): context the eye skips on its way to the name.
pub(super) fn footer_cwd_parent_color() -> Color {
    footer_color()
}

/// The branch checked out in the cwd — the row's dim, like the `⎇` before
/// it: a fact read off the checkout, quiet beside the bold name it follows.
/// Codex's branch is magenta, which here means *reasoning*.
pub(super) fn footer_branch_color() -> Color {
    footer_color()
}

/// The context gauge's words for `used` of a `window`-token window that
/// compacts at `threshold` — the `/context` page's share rule
/// ([`context_fill_color`]), resting on the row's dim while there is room.
pub(super) fn footer_gauge_color(used: u64, window: u64, threshold: Option<u64>) -> Color {
    context_fill_color(used, window, threshold).unwrap_or_else(footer_color)
}

/// The gauge bar's filled cells — the words' amber and red as the window
/// fills, and while there is room the muted ink rather than a hue, so the
/// fill stands out from the dim hollow cells without a resting gauge
/// looking like a warning.
pub(super) fn footer_gauge_fill_color(used: u64, window: u64, threshold: Option<u64>) -> Color {
    context_fill_color(used, window, threshold).unwrap_or_else(model_id_color)
}

/// The permission mode pinned at the workspace row's right edge, warming
/// with what the mode lets the agent do unasked (`docs/tools/permissions.md`):
/// `manual` asks before everything and stays dim with the rest of the row,
/// `edit` (file changes unasked) takes the link blue, `auto` (the classifier
/// approves commands) the caution amber, and `master` (asks nothing) the
/// error red, Claude Code's bypass-permissions dress. Four hues every theme
/// paints apart.
pub(super) fn footer_mode_color(mode: crate::permission::PermissionMode) -> Color {
    use crate::permission::PermissionMode;
    match mode {
        PermissionMode::Manual => footer_color(),
        PermissionMode::Edit => palette().link,
        PermissionMode::Auto => palette().warning,
        PermissionMode::Master => error_color(),
    }
}

/// Before the permission mode's name — `⏵⏵ auto` — in the mode's own colour,
/// one space between: what follows is the permission mode, as what follows
/// [`FOOTER_BRANCH_SEPARATOR`] is a branch. The mark Claude Code puts before
/// its own modes (`⏵⏵ accept edits on`), worn by every mode here, manual
/// included, so the segment reads as the mode whichever it is.
pub(super) const FOOTER_MODE_MARK: &str = "⏵⏵";

/// Before the model on the footer's model row — `◆ gpt-5.5` — in the
/// model's accent, one space between: the row's bullet, saying what follows
/// is the model the session talks to, as a cell's `●` wears the colour of
/// what it is. Never shed or cut: a row too narrow cuts the names behind it.
pub(super) const FOOTER_MODEL_MARK: &str = "◆";

/// Around the provider behind the model and its modes on the footer's model
/// row — `gpt-5.5 high (chatgpt-codex)` — dim with it, the leading space part
/// of the clause so that a row with no room for it sheds the whole.
pub(super) const FOOTER_PROVIDER_OPEN: &str = " (";
pub(super) const FOOTER_PROVIDER_CLOSE: &str = ")";

/// Before the working directory on the footer's workspace row —
/// `▸ ~/repo ⎇ main` — in the cwd's green, one space between: the row's
/// bullet, saying what follows is where the work happens, as
/// [`FOOTER_MODEL_MARK`] says what it talks to. Never shed or cut.
pub(super) const FOOTER_CWD_MARK: &str = "▸";

/// The least gap kept between a footer row's left chain and what is pinned
/// at its right edge — the gauge, the permission mode. The pinned segment's
/// reservation is its own columns plus this, so the left content's `…` cut
/// can never run into it (`docs/tools/permissions.md`).
pub(super) const FOOTER_EDGE_GAP: usize = 2;

/// The **focused** shell indicator's fill: ↓ lights the footer's `{n} shell(s)`
/// segment on the palette-selection cyan and waits for the Enter that opens the
/// ↓ manager band (Claude-Code-style — see `docs/tools/background.md`). Only that one
/// segment changes; the model / cwd / context-gauge segments stay dim.
pub(super) fn footer_focus_bg() -> Color {
    menu_selected_color()
}

/// The focused indicator's ink on that cyan fill — near-black, so the lit
/// segment reads as a chip rather than a smudge.
pub(super) fn footer_focus_fg() -> Color {
    palette().on_accent
}

// --- The transient toast: a one-line, self-clearing status message pinned just
// above the box (`Copied last message to clipboard`, `/resume is disabled …`).
// It occupies the bottom of the strip, directly above the box's top rule, and
// fades after a few seconds (the expiry timed at the I/O boundary). See
// docs/screen/toast.md. ---

/// Indent prefixed to the toast row — the two-space inset shared with the
/// footer and the queued messages.
pub(super) const TOAST_INDENT: &str = "  ";

/// An info toast's colour (a confirmation / soft rejection) — dim, like the footer.
pub(super) fn toast_color() -> Color {
    tool_dim_color()
}

/// How far an error toast's red is mixed toward the info toast's dim — 0 the
/// full error red, 1 the dim. A third of the way keeps a failure red at a
/// glance without the four-second line outshouting the error bullet. See
/// docs/screen/toast.md.
pub(super) const TOAST_ERROR_DIM_MIX: f32 = 0.35;

/// An error toast's colour (a failure — a `Copy failed`, a refused model
/// switch): the theme's error red mixed [`TOAST_ERROR_DIM_MIX`] of the way
/// toward [`toast_color`], a softer red than the error bullet's. A named
/// terminal red (the `ansi` theme) has nothing to mix and stays itself.
pub(super) fn toast_error_color() -> Color {
    lerp_color(error_color(), toast_color(), TOAST_ERROR_DIM_MIX)
}

// --- The Ctrl+R reverse history search line (codex's reverse-i-search footer,
// `chat_composer/history_search.rs::history_search_footer_line`). It takes the
// session footer's model row while a search is open, and the previewed match in
// the composer highlights the query occurrences. See
// docs/input/history-search.md. ---

/// The dim prompt opening the search line.
pub(super) const SEARCH_PROMPT: &str = "reverse-i-search: ";

/// Cyan — the query text and the accept/cancel hint keys (codex's `.cyan()`;
/// the palette-selection accent).
pub(super) fn search_query_color() -> Color {
    menu_selected_color()
}

/// The notice appended to the line when the query matches nothing — red, like
/// codex's `"  no match"`.
pub(super) const SEARCH_NO_MATCH: &str = "  no match";

/// How a previewed match's query occurrences light up in the input box
/// (codex's `REVERSED | BOLD` textarea highlight).
pub(super) const SEARCH_HIGHLIGHT: Modifier = Modifier::REVERSED.union(Modifier::BOLD);

// --- The `!` shell-mode footer hint. While the composer holds a `!command`
// the footer's model row reads `Shell mode` in red (codex's light-red
// `shell_mode_footer_line`), the cwd the command runs in staying under it.
// See docs/input/shell-command.md. ---

/// The shell-mode hint text.
pub(super) const SHELL_MODE_LABEL: &str = "Shell mode";

/// The hint's colour — red, like codex's `light_red()` (reuses our error red).
/// Also colours the `! ` bullet/prompt everywhere shell mode shows.
pub(super) fn shell_mode_color() -> Color {
    error_color()
}

/// The bullet opening a committed shell command's header (`! pwd` on the dark
/// user-style line) — and the composer prompt while shell mode is on (the
/// absorbed bang rendered back; same two columns as [`PROMPT`]).
pub(super) const SHELL_BULLET: &str = "! ";

// --- The startup header banner (docs/screen/header.md, docs/screen/mascot.md): the
// gradient mascot beside the title + cwd + hint, committed to scrollback at
// launch and re-emitted atop every full repaint (resize, `/clear`, a /mascot
// switch) so it survives the scrollback purge. Pure chrome, like the footer —
// never in `history`, so it never reaches the model or the `/resume` rollout.
// Borderless (no `─` rule row, no bare prompt, no model name) so the smoke
// resize counters don't see it. The art itself lives on `app::Mascot`. ---

/// The product name — bold in the banner's title row, gradient-washed in the
/// narrow one-line badge. Also the smoke suite's tier-independent banner
/// marker (`scripts/smoke.sh` Phase 45), so every tier must carry it. Read
/// from [`crate::APP_NAME`], the one place the agent's name lives, so the
/// banner and every sentence the app speaks its name in can't drift apart.
pub(super) const HEADER_NAME: &str = crate::APP_NAME;

/// The hint beside the mascot: the composer's three keys as `(key, label)`
/// pairs — `/` opens the command palette, `@` the file picker, `?` the
/// shortcuts band — drawn `/ commands  @ files  ? shortcuts`, each key in
/// the accent one space from its label in the dim, the `?` band's dress for
/// its own entries ([`shortcuts_key_color`], [`shortcuts_text_color`]), and
/// the pairs [`HEADER_HINT_GAP`] columns apart. The labels drop the band's
/// `for`, which keeps the row clear of the smoke suite's `for commands`
/// marker.
pub(super) const HEADER_HINT: &[(&str, &str)] =
    &[("/", "commands"), ("@", "files"), ("?", "shortcuts")];

/// Blank columns between the hint's pairs: the `?` band's own narrowest
/// gutter ([`SHORTCUTS_MIN_GUTTER`]), so spacing alone groups each key with
/// its label — one space inside a pair, two between pairs — and the keys
/// stay the only symbols on the row.
pub(super) const HEADER_HINT_GAP: usize = SHORTCUTS_MIN_GUTTER;

/// Columns between the mascot art's right edge and the metadata column —
/// two, per the user's spec (a wider gap read as detached).
pub(super) const HEADER_ART_GAP: usize = 2;

/// Indent shared with the footer and messages — the badge tier's rows sit
/// two columns in. The mascot art is drawn flush-left.
pub(super) const HEADER_INDENT: &str = "  ";

/// The logo gradient's left endpoint — the inline-code cyan ([`inline_code_color`]).
pub(super) fn header_gradient_start() -> Color {
    menu_selected_color()
}

/// The logo gradient's right endpoint — the link blue ([`link_url_color`]).
pub(super) fn header_gradient_end() -> Color {
    link_url_color()
}

/// The banner gradient at display column `col` of a `total`-column run:
/// [`header_gradient_start`] at the first column, [`header_gradient_end`] at
/// the last — the one wash the mascot, every page title and the status verb
/// wear (`docs/screen/header.md`).
pub(super) fn header_gradient_at(col: usize, total: usize) -> Color {
    let t = if total <= 1 {
        0.0
    } else {
        col as f32 / (total - 1) as f32
    };
    lerp_color(header_gradient_start(), header_gradient_end(), t)
}

// --- The mascot's sweep of light (docs/screen/mascot-animation.md): the status
// verb's shimmer, sized for an art block nine columns wide. ---

/// The sweep's half-width in columns: the band lights five or six of the
/// art's nine at its widest — three of them well past half its strength —
/// so the eye follows a band across the mascot, where one that lit three
/// lit too little to be seen, and never the whole mascot flashing.
pub(super) const MASCOT_SHINE_HALF_WIDTH: f32 = 3.0;

/// How many columns further along the sweep each art row sits than the row
/// above it — the band's lean. Half a column a row draws it as a slanted
/// streak, the way light catches a surface.
pub(super) const MASCOT_SHINE_LEAN: f32 = 0.5;

/// A glint's half-width in columns: the band lights three or four cells of
/// a row, a narrow catch of the light rather than the sweep's broad wash.
pub(super) const MASCOT_GLINT_HALF_WIDTH: f32 = 2.0;

/// A glint's lean — a column a row, steeper than the sweep's, so the quick
/// streak reads as light glancing off the mascot.
pub(super) const MASCOT_GLINT_LEAN: f32 = 1.0;

/// The share of the art's cells a glitter sets twinkling at its thickest —
/// about one in three, so it reads as scattered sparkles rather than the
/// whole mascot flashing.
pub(super) const MASCOT_GLITTER_DENSITY: f32 = 0.32;

/// How much of a twinkle's light a cell keeps for the step after it — the
/// afterglow that lets a twinkle fade instead of snapping off.
pub(super) const MASCOT_GLITTER_AFTERGLOW: f32 = 0.35;

/// The crest's blend toward [`mascot_shine_color`] — the verb's own
/// ([`SHIMMER_MAX_BLEND`]). It was held a little under it while the light
/// was the reply text's, as bright as the cyan it lit: a blend that could
/// barely be seen. Toward the theme's `shine` a lit cell stands clear of
/// its own colour, under every theme.
pub(super) const MASCOT_SHINE_MAX_BLEND: f32 = SHIMMER_MAX_BLEND;

/// What the banner's light lifts the mascot toward — a sweep, a glint, a
/// glow — and what a spark beside it is drawn in: the theme's `shine`, the
/// brightest it can lay on its ink. The status verb's shimmer lifts toward
/// the reply text, which is bright beside the dim of the line it rides
/// in; beside the cyan the mascot wears that text is no brighter, and the
/// light read as a change of hue nobody noticed
/// (`docs/screen/mascot-animation.md` *Light*).
pub(super) fn mascot_shine_color() -> Color {
    palette().shine
}

/// The narrow badge's version, the hint's keys and a notice card's title —
/// the cyan accent, so they pop.
pub(super) fn header_accent_color() -> Color {
    inline_code_color()
}

/// The tagline / cwd / separator colour — dim, like the footer.
pub(super) fn header_meta_color() -> Color {
    footer_color()
}

/// Keep a startup notice card — the first-run telemetry disclosure, the
/// update notice — readable on wide terminals, with room for a rounded
/// frame; very narrow panes use the same content without the box.
pub(super) const NOTICE_CARD_MAX_WIDTH: usize = 76;
pub(super) const NOTICE_CARD_MIN_WIDTH: usize = 24;
pub(super) const TELEMETRY_CARD_TITLE: &str = "Telemetry";
/// The update card's title (`docs/distribution/update.md`).
pub(super) const UPDATE_CARD_TITLE: &str = "Update available";

/// Notice prose needs more contrast than the banner's cwd metadata.
pub(super) fn telemetry_text_color() -> Color {
    palette().text_muted
}

// --- Live-region geometry. The bottom region's height is dynamic: it grows with
// the wrapped input (see `live_height`). `render_live` and `cursor_position` both
// derive their layout from `input_box` so the drawn text and cursor never drift;
// `main.rs`/`term.rs` size the viewport from `live_height`/`LIVE_MIN_HEIGHT`. ---

/// A blank gap row between the streaming preview and the box, so the live reply
/// never butts up against the box's top rule. Present only while streaming.
pub(super) const GAP_ROWS: u16 = 1;

/// How long the strip keeps the rows a settled cell gave back while nothing
/// lands on them ([`StripFloor`]). They are there for the next cell, so this
/// is long enough for a command that prints as it starts to open its tail
/// ([`TOOL_TAIL_DELAY`] later), and for a quick model's next step; past it
/// they are only blank lines over the status line
/// (`docs/architecture/slow-stream.md` *One blank row is all that stays*).
pub(super) const STRIP_HOLD: Duration = Duration::from_millis(250);

/// [`STRIP_HOLD`] while the collapsed group's row has a call left to step to.
/// It names each for [`GROUP_HINT_HOLD`](crate::app::GROUP_HINT_HOLD): past
/// that, so stepping through long commands and short ones never bobs the box.
pub(super) const GROUP_STRIP_HOLD: Duration = Duration::from_millis(750);

/// [`STRIP_HOLD`] while the model is writing what lands on the rows, a line of
/// its reply or the calls whose cells come next: long enough to fill a row of
/// 140 columns, or to write a short call or two, at the pace most models
/// write. One slower than that isn't waited for.
pub(super) const WRITING_STRIP_HOLD: Duration = Duration::from_secs(1);

/// The input box's non-text rows: a top rule and a bottom rule.
pub(super) const INPUT_CHROME_ROWS: u16 = 2;

/// The smallest the live region ever gets: a one-text-row box framed by two
/// rules (idle has no preview strip). `main.rs` sizes the initial viewport from this.
pub const LIVE_MIN_HEIGHT: u16 = INPUT_CHROME_ROWS + 1;

/// The `/compact` marker cell's text — codex's "Context compacted" info cell,
/// verbatim. See `docs/context/compact.md`.
pub const COMPACTED_NOTICE: &str = "Context compacted";

// --- The `Agent` tool (docs/agents/agent-tool.md) ---

/// The tree connectors of a group cell's per-agent rows: `   ├ {description}`
/// for every agent but the last, `   └ {description}` for the last, with the
/// status row's gutter continuing the rail (`   │ ⎿  Done` / `     ⎿  Done`).
pub(super) const AGENT_TREE_INDENT: &str = "   ";

pub(super) const AGENT_TREE_MID: &str = "├ ";

pub(super) const AGENT_TREE_LAST: &str = "└ ";

pub(super) const AGENT_TREE_PIPE: &str = "│ ";

pub(super) const AGENT_TREE_BLANK: &str = "  ";

/// The status row's corner inside the tree (`⎿  Done`).
pub(super) const AGENT_TREE_CORNER: &str = "⎿  ";

/// The committed background-launch header's hint: the ↓ manager plus the
/// Ctrl+O transcript, where the launch cell expands to each agent's prompt
/// and tool headers (the user-requested pairing).
pub(super) const AGENT_MANAGE_HINT: &str = " (↓ to manage · ctrl+o to expand)";

/// The fixed `⎿` body of a **lone** agent cell resolved by a background
/// launch — [`TOOL_BACKGROUNDED`]'s agent twin with the transcript hint
/// added, since the cell expands in Ctrl+O to the agent's prompt, nested
/// tool headers, and response.
pub(super) const AGENT_BACKGROUNDED: &str =
    "Running in the background (↓ to manage · ctrl+o to expand)";

/// The Ctrl+O cell's `Prompt:` / `Response:` section labels (green bold,
/// Claude Code's transcript look).
pub(super) const AGENT_PROMPT_LABEL: &str = "Prompt:";
/// What sets the dim agent id off the Ctrl+O agent cell's header —
/// `● Agent(Fetch Warsaw) · a7k2m9x4q` (`docs/agents/agent-tools.md`).
pub(super) const AGENT_ID_SEPARATOR: &str = " · ";

pub(super) const AGENT_RESPONSE_LABEL: &str = "Response:";

pub(super) fn agent_section_color() -> Color {
    tool_ok_color()
}

/// The rule cell painted **after** the agent session view's composer label —
/// `── {description} ─` instead of `── {description} ` — so the label sits
/// embedded in the top rule rather than dangling off its right end
/// (`docs/agents/agent-tool.md`). One border glyph, [`border_color`]-styled at the
/// render site.
pub(super) const AGENT_VIEW_RULE_TAIL: &str = "─";

/// The most of that top rule the label may take: **half** its width, the rest
/// staying rule. A `description` is the model's own sentence and can run the
/// width of the terminal, and ratatui skids an over-wide right-aligned title
/// off its **left** end — so an unclipped label ate the whole frame *and* lost
/// the head of the very text it was showing. Past this budget the description
/// is cut with [`TOOL_HEADER_ELLIPSIS`] instead (`docs/agents/agent-tool.md`).
pub(super) const AGENT_VIEW_LABEL_DIVISOR: usize = 2;

/// That label's ground: the agent session view's composer label rides its
/// top rule as a **lit chip** — the theme's accent under the on-accent ink,
/// the ↓-focused footer chip's dress ([`footer_focus_bg`]/[`footer_focus_fg`]),
/// since it answers the same kind of question (*which* thing the keys act
/// on: here, which conversation the composer feeds). Dim text embedded in a
/// dim rule was the one row saying the screen was not the main session, and
/// the eye passed over it (the user-requested fill, `docs/agents/agent-tool.md`).
/// The label's own padding spaces sit inside the fill, the
/// [`AGENT_VIEW_RULE_TAIL`] outside it, so the chip reads as a tab set into
/// the rule rather than a smudge on it.
pub(super) fn agent_view_label_bg() -> Color {
    menu_selected_color()
}

/// The chip's ink — `on_accent`, the pair the ↓-focused footer chip and the
/// current ask-question chip already stand on: near-black on a dark theme's
/// accent, black on ANSI's cyan, and Latte's pale `base` on its blue —
/// Catppuccin's own text-on-accent rule, and the catalog's weakest contrast
/// at about 2.5:1 — so a theme that reads at the footer chip reads here.
pub(super) fn agent_view_label_fg() -> Color {
    palette().on_accent
}

/// Indent of a Ctrl+O agent cell's section bodies (under the `⎿  ` corner's
/// label, one level further in) and of its nested tool-header lines.
pub(super) const AGENT_BODY_INDENT: &str = "       ";

pub(super) const AGENT_NESTED_INDENT: &str = "     ";

/// The footer roster (the persistent agent list under the footer): the
/// selection marker, the main row's bullet, and an agent row's circle.
pub(super) const AGENT_LIST_MARKER: &str = "❯ ";

pub(super) const AGENT_LIST_INDENT: &str = "  ";

pub(super) const AGENT_MAIN_BULLET: &str = "● ";

pub(super) const AGENT_ROW_BULLET: &str = "◯ ";

pub(super) const AGENT_MAIN_LABEL: &str = "main";

/// The roster selection's footer hints (they take the footer line's slot).
pub(super) const AGENT_HINT_MAIN: &[(&str, &str)] = &[("↑/↓", " to select"), ("Enter", " to view")];

pub(super) const AGENT_HINT_AGENT: &[(&str, &str)] = &[("Enter", " to view"), ("x", " to stop")];

/// The same hint on a **settled** row (a user stop, or a finished agent still
/// lingering): the key is the same, its job isn't — `x` clears the row it
/// stopped rather than stopping it twice (`docs/agents/agent-tool.md`).
pub(super) const AGENT_HINT_AGENT_DONE: &[(&str, &str)] =
    &[("Enter", " to view"), ("x", " to clear")];

// --- the inline tool-permission prompt (docs/tools/permissions.md) ---

/// The prompt's outer frame: a full-width rule above and below, in the input
/// box's border colour so the modal reads as the same surface.
pub(super) const PERMISSION_RULE: &str = "─";

/// The dashed rules framing a file change's numbered body, dim so the outer
/// frame stays the stronger line.
pub(super) const PERMISSION_BODY_RULE: &str = "╌";

pub(super) fn permission_body_rule_color() -> Color {
    tool_dim_color()
}

/// One-space inset on every text row (the body's numbers land here too).
pub(super) const PERMISSION_INDENT: &str = " ";

/// The extra inset on a `bash` prompt's command and description rows.
pub(super) const PERMISSION_COMMAND_INDENT: &str = "   ";

/// The action title (`Create file` / `Edit file` / `Bash command`) — the
/// palette accent, bold.
pub(super) fn permission_title_color() -> Color {
    menu_selected_color()
}

/// ` · from the {type} agent`, appended to the title when a subagent asked.
pub(super) const PERMISSION_AGENT_SEPARATOR: &str = " · from the ";

pub(super) const PERMISSION_AGENT_SUFFIX: &str = " agent";

pub(super) fn permission_agent_color() -> Color {
    tool_dim_color()
}

/// The file path under the title, and the command on a `bash` prompt.
pub(super) fn permission_target_color() -> Color {
    tool_output_color()
}

/// The model's own description of a `bash` call, under the command.
pub(super) fn permission_detail_color() -> Color {
    tool_dim_color()
}

/// The standing notice above a `bash` prompt's question.
pub(super) const PERMISSION_NOTICE: &str = "This command requires approval";

pub(super) fn permission_notice_color() -> Color {
    tool_dim_color()
}

/// The row that takes the standing notice's place when auto mode's classifier
/// left the call to the user (`permission::why_asked_notice`) — the caution
/// amber: the check that should have answered for the call couldn't, or keeps
/// saying no.
pub(super) fn permission_why_asked_color() -> Color {
    ask_warning_color()
}

/// The standing notice above a server's skill's question
/// (`docs/extensions/mcp-skills.md`): what a yes lets it lead to. In the
/// caution amber, since the words the model will follow are somebody
/// else's.
pub(super) const PERMISSION_SKILL_NOTICE: &str =
    "Its instructions are the server's, and may have commands run on this machine";

/// What leads that notice when the user's kept yes was to other files than
/// these.
pub(super) const PERMISSION_SKILL_CHANGED: &str = "Its files have changed since you allowed it";

/// The most rows that notice wraps to. A provider's own message is cut to a
/// few hundred characters where it is read; a transport's is not, and an
/// unbounded one would push the question and its options off the page.
pub(super) const PERMISSION_WHY_ASKED_MAX_ROWS: usize = 6;

/// The `❯ ` on the highlighted option row (the unselected rows indent by its
/// width so the list stays aligned).
pub(super) const PERMISSION_MARKER: &str = "❯ ";

/// The highlighted option row lights up whole — marker, number, and label —
/// like the slash-command palette's selection.
pub(super) fn permission_selected_color() -> Color {
    menu_selected_color()
}

/// The hint row under the options, `{key}{label}` pairs joined by ` · `.
pub(super) const PERMISSION_HINT_SEPARATOR: &str = " · ";

pub(super) fn permission_hint_key_color() -> Color {
    menu_selected_color()
}

pub(super) fn permission_hint_text_color() -> Color {
    tool_dim_color()
}

/// Tab's amend field: the hints that replace the option row's set.
pub(super) const PERMISSION_AMEND_HINTS: &[(&str, &str)] = &[
    ("Enter", " to reject with this feedback"),
    ("Esc", " to go back"),
];

/// Rows between the last option/amend row and the bottom of the prompt (gap,
/// hint, rule — no blank row hugs the rule, `docs/architecture/view-flow.md`) — how
/// [`cursor_position`] seats the cursor on the highlighted option (or in the
/// amend field) from the region's bottom edge without re-deriving the body.
/// `permission_lines` pads a capped prompt *above* the question to keep that
/// block flush against this tail.
pub(super) const PERMISSION_TAIL_ROWS: u16 = 3;

/// The most rows one option label may wrap to before it caps with a `…` —
/// a long "don't ask again" rule (an exact command) wraps instead of hiding
/// its tail, but a *pathological* one (kilobytes on a line) must not stack
/// the option block taller than the terminal and push `3. No` and the hints
/// off the bottom (the region clamps to the screen and paints top-down).
/// Four ~100-column rows show any realistic command whole — and any path or
/// file name, which wrap under the same cap.
pub(super) const PERMISSION_OPTION_MAX_ROWS: usize = 4;

/// The body rows a permission prompt is guaranteed even when a big parallel
/// batch queues a screenful of `⎿ Waiting…` siblings above it. The body is
/// the point of the prompt — you read what you approve — so the *context*
/// gives way first: excess sibling cells collapse into the dim
/// `… +N more waiting` summary row rather than squeezing the body's budget
/// to nothing (the "prompt with no content" bug). Sized like the inline
/// cell's [`FILE_PEEK_LINES`] peek, which is what a squeezed body degrades
/// to (numbered rows + the `… +N lines` tail). A body naturally shorter
/// reserves only what it needs.
pub(super) const PERMISSION_MIN_BODY_ROWS: usize = 10;

/// The prompt body's safety ceiling. The body is shown **whole** — a page
/// taller than the terminal flows into scrollback rather than capping
/// (`docs/architecture/view-flow.md`) — but the page is rebuilt (and its body
/// syntax-highlighted) every draw tick while the prompt is open, so a
/// pathological multi-megabyte write must not turn each frame into an
/// unbounded build. Past this many body rows the familiar `… +N lines` tail
/// returns — far beyond anything a human reviews, bounded for the loop.
pub const PERMISSION_BODY_MAX_ROWS: usize = 2_000;

// --- the inline AskUserQuestion modal (docs/tools/ask.md) ---

/// One-space inset on every text row — the permission prompt's, so the two
/// modals read as the same surface (both share [`PERMISSION_RULE`] frames,
/// [`PERMISSION_MARKER`], and the hint-row colours).
pub(super) const ASK_INDENT: &str = " ";

/// The chip-strip glyphs: an unanswered question's box, an answered one's
/// checked box, and the Submit tab's check.
pub(super) const ASK_CHIP_UNANSWERED: &str = "☐";

pub(super) const ASK_CHIP_ANSWERED: &str = "☒";

pub(super) const ASK_CHIP_SUBMIT: &str = "✔";

/// The dim `←`/`→` bookends of a multi-question chip strip — the reminder
/// that ←/→ move between the tabs.
pub(super) const ASK_ARROW_LEFT: &str = "←";

pub(super) const ASK_ARROW_RIGHT: &str = "→";

/// The gap between chips.
pub(super) const ASK_CHIP_GAP: &str = "  ";

/// The **current** chip lights on the selection background — the cyan block
/// that says which section the keys act on (the user-requested highlight).
pub(super) fn ask_chip_current_bg() -> Color {
    menu_selected_color()
}

pub(super) fn ask_chip_current_fg() -> Color {
    footer_focus_fg()
}

/// The idle chips, dim so the current one carries the eye.
pub(super) fn ask_chip_color() -> Color {
    tool_dim_color()
}

/// A multi-select option's checkbox, checked and not.
pub(super) const ASK_CHECKED: &str = "[✔] ";

pub(super) const ASK_UNCHECKED: &str = "[ ] ";

/// The green check after a single-select question's chosen label
/// (`1. Black ✔`).
pub(super) const ASK_PICKED_MARK: &str = " ✔";

pub(super) fn ask_picked_color() -> Color {
    tool_ok_color()
}

/// An option's description, dim under its label.
pub(super) fn ask_desc_color() -> Color {
    tool_dim_color()
}

/// The auto-added free-text row's label.
pub(super) const ASK_OTHER_LABEL: &str = "Type something.";

/// A multi-select question's own confirm row (unnumbered, per the reference).
pub(super) const ASK_CONFIRM_LABEL: &str = "Submit";

/// What the hint says while the highlighted option isn't whole on the screen,
/// and so can't be picked (`docs/tools/ask.md`).
pub(super) const ASK_UNREAD_HINT: &str = "Make the terminal larger to read this choice";

/// The row that resolves the whole call as "let's talk instead".
pub(super) const ASK_CHAT_LABEL: &str = "Chat about this";

/// The notes line under a preview panel: the label, the dim placeholder
/// before any notes exist, and the hint key that opens the field.
pub(super) const ASK_NOTES_LABEL: &str = "Notes: ";

pub(super) const ASK_NOTES_PLACEHOLDER: &str = "press n to add notes";

/// The preview panel's box-drawing corners and edges, dim like the body
/// rules so the content carries the eye.
pub(super) fn ask_preview_color() -> Color {
    tool_dim_color()
}

/// The widest the option column may grow in the side-by-side layout, as a
/// share of the region width — the preview box keeps the rest.
pub(super) const ASK_LEFT_MAX_SHARE: f32 = 0.45;

/// The most rows the preview box shows of an option's preview content before
/// clipping (the box is a peek, not a pager).
pub(super) const ASK_PREVIEW_MAX_ROWS: usize = 12;

/// The Submit page's texts.
pub(super) const ASK_REVIEW_TITLE: &str = "Review your answers";

pub(super) const ASK_REVIEW_QUESTION: &str = "Ready to submit your answers?";

pub(super) const ASK_SUBMIT_LABEL: &str = "Submit answers";

pub(super) const ASK_CANCEL_LABEL: &str = "Cancel";

/// The review page's warning when any question is still unanswered — the
/// submission would be partial, and the list below shows only what was
/// answered.
pub(super) const ASK_WARNING: &str = "⚠ You have not answered all questions";

/// The warning's colour — the retry/system amber, the one "caution" tone the
/// theme already speaks.
pub(super) fn ask_warning_color() -> Color {
    status_retry_color()
}

/// The review page's `→ {answer}` text — green, so the recorded answer is
/// the row that carries the eye.
pub(super) fn ask_answer_color() -> Color {
    tool_ok_color()
}

/// The most wrapped rows one review answer shows before capping with a dim
/// `…` row — an expanded multi-kilobyte paste must not flood the page (the
/// committed cell and the answers JSON still carry it whole).
pub(super) const ASK_REVIEW_ANSWER_MAX_ROWS: usize = 4;

/// The idle clock's countdown, right-aligned in the modal's closing rule
/// while it runs (`docs/tools/ask.md`): `── Timeout: 9:41 ─`. The rule is the one
/// row a bottom-anchored page always paints, so a ticking label there never
/// re-signs the flow and never costs the page a row.
pub(super) const ASK_TIMEOUT_PREFIX: &str = "Timeout: ";

/// The fewest rule cells left of the countdown — below this the closing rule
/// stays plain rather than reading as a chip with a stub of a frame.
pub(super) const ASK_TIMEOUT_MIN_LEAD: usize = 2;

/// Inside its last minute the countdown takes [`ask_timeout_warn_bg`].
pub(super) const ASK_TIMEOUT_WARN: std::time::Duration = std::time::Duration::from_secs(60);

/// The countdown's ground: it rides the closing rule as a **lit chip**, the
/// agent session view's label dress ([`agent_view_label_bg`]) — the theme's
/// accent, so the one row saying the question will not wait forever reads at
/// a glance rather than as dim text in a dim rule (the user-requested fill).
/// The label's padding sits inside the fill, one bare rule cell after it.
pub(super) fn ask_timeout_bg() -> Color {
    agent_view_label_bg()
}

/// The chip's ink — `on_accent`, the agent label's own
/// ([`agent_view_label_fg`]), over the calm and the last-minute ground alike.
pub(super) fn ask_timeout_fg() -> Color {
    agent_view_label_fg()
}

/// The chip's last-minute ground — the caution amber the review page's
/// warning already speaks, the cue that a user who is here should say so.
pub(super) fn ask_timeout_warn_bg() -> Color {
    ask_warning_color()
}

/// The review page's `● {question}` bullet and the `→ {answer}` arrow.
pub(super) const ASK_REVIEW_BULLET: &str = "● ";

pub(super) const ASK_ANSWER_ARROW: &str = "→ ";

// --- what an MCP server asks (docs/extensions/mcp-elicitation.md) ---
// The `AskUserQuestion` modal's rows, chips and review ([`ASK_INDENT`]) under
// the permission prompt's title ([`permission_title_color`]): it asks like the
// one, for someone other than the agent like the other.

/// The title, around the server's quoted name: what it wants of the user.
pub(super) const ELICIT_TITLE: &str = "MCP server ";
pub(super) const ELICIT_ASKS_INPUT: &str = " asks for input";
pub(super) const ELICIT_ASKS_APPROVAL: &str = " asks for your approval";
pub(super) const ELICIT_ASKS_VISIT: &str = " asks you to open a page";

/// Before what to look twice at about a page's address.
pub(super) const ELICIT_CAUTION_MARK: &str = USAGE_NOTE_MARK;

/// After a field's title, where the server can do without it.
pub(super) const ELICIT_OPTIONAL: &str = "optional";

/// The most of a field's title its chip shows; its page has it whole.
pub(super) const ELICIT_CHIP_MAX: usize = 24;

/// The most options of a pick that show at once — the ones a digit picks.
pub(super) const ELICIT_LIST_MAX_ROWS: usize = 9;

/// The rows of a page: a plain yes or no, what ends a form, and what a page
/// to visit is answered with.
pub(super) const ELICIT_ACCEPT_LABEL: &str = "Accept";
pub(super) const ELICIT_DECLINE_LABEL: &str = "Decline";
pub(super) const ELICIT_DECLINE_FORM_LABEL: &str = "Decline the request";
pub(super) const ELICIT_EMPTY_LABEL: &str = "Leave empty";
/// What the review says of an answer that is sent with nothing in it, unlike
/// anything typed.
pub(super) const ELICIT_NONE: &str = "(none)";
pub(super) const ELICIT_VISITED_LABEL: &str = "I've finished there";

/// The hints, each clause with the rank it gives way by on a narrow row
/// (`0` never): over a page of answers, one of several such pages, a page to
/// visit, a lone text and one of several fields.
pub(super) const ELICIT_ANSWER_HINTS: &[(&str, &str, u8)] = &[
    ("Enter", " to select", 1),
    ("↑/↓", " to navigate", 2),
    ("Esc", " to cancel", 0),
];
pub(super) const ELICIT_PAGES_HINTS: &[(&str, &str, u8)] = &[
    ("Enter", " to select", 1),
    ("Tab/Arrow keys", " to navigate", 2),
    ("Esc", " to cancel", 0),
];
pub(super) const ELICIT_VISIT_HINTS: &[(&str, &str, u8)] = &[
    ("Enter", " to select", 1),
    ("↑/↓", " to navigate", 3),
    ("c", " to copy the link", 2),
    ("Esc", " to cancel", 0),
];
pub(super) const ELICIT_TEXT_HINTS: &[(&str, &str, u8)] = &[
    ("Enter", " to submit", 1),
    ("Shift+Enter", ELICIT_NEWLINE_HINT, 2),
    ("Esc", " to cancel", 0),
];
pub(super) const ELICIT_FIELD_HINTS: &[(&str, &str, u8)] = &[
    ("Enter", " to continue", 1),
    ("Shift+Enter", ELICIT_NEWLINE_HINT, 3),
    ("Tab", " to switch fields", 2),
    ("Esc", " to cancel", 0),
];
/// Left out over a field that is one line.
pub(super) const ELICIT_NEWLINE_HINT: &str = " for newline";

// --- Full-screen Git review (/diff). Geometry is shared with paging. ---
pub(super) const DIFF_MARGIN: u16 = 1;
pub(super) const DIFF_HEADER_ROWS: u16 = 4;
pub(super) const DIFF_FOOTER_ROWS: u16 = 2;
pub(super) const DIFF_PANE_HEADER_ROWS: u16 = 1;
pub(super) const DIFF_SPLIT_MIN_WIDTH: u16 = 76;
pub(super) const DIFF_SIDEBAR_MIN: u16 = 26;
pub(super) const DIFF_SIDEBAR_MAX: u16 = 42;
pub(super) const DIFF_PANE_GAP: u16 = 1;
pub(super) const DIFF_FILE_ROWS: usize = 2;
pub(super) const DIFF_MIN_GUTTER: usize = 3;
pub(super) const DIFF_COMPACT_FILTER_WIDTH: u16 = 58;
pub(super) const DIFF_BADGE: &str = " DIFF ";
pub(super) const DIFF_SELECTED: &str = "▎";
pub(super) const DIFF_SEPARATOR: &str = " · ";
pub(super) const DIFF_GUTTER_SEPARATOR: &str = "│";
pub(super) const DIFF_SCROLL_TRACK: &str = "│";
pub(super) const DIFF_SCROLL_THUMB: &str = "┃";
pub(super) const DIFF_CARET: &str = "▏";

pub(super) fn diff_pane_bg() -> Color {
    palette().user_bg
}

pub(super) fn diff_border_color(focused: bool) -> Color {
    if focused {
        menu_selected_color()
    } else {
        tool_dim_color()
    }
}
