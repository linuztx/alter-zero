//! The live region's geometry: how tall it is, where it re-pins on a resize,
//! and where the cursor sits inside it.
//!
//! Pure policy — `term.rs` calls these and does the terminal I/O itself
//! (`docs/architecture/design.md`). The rows it sizes are the streaming strip
//! (`docs/screen/status-indicator.md`), the bands (`docs/input/shortcuts.md`,
//! `docs/input/file-search.md`) and the footer (`docs/screen/footer.md`).

use super::theme::*;
use super::wrap::cols;
use super::*;

/// Rows of the streaming strip above the box. The strip has two independent
/// slots, each with a trailing gap:
///
/// - the **status line** (`has_status`: a turn is active *and* it is not a `!`
///   shell turn — a shell run hides the spinner status entirely, showing its
///   elapsed in the `⎿ Running… (Ns)` preview instead, see [`strip_has_status`]
///   and `docs/input/shell-command.md`);
/// - the **preview** (`preview_rows` content rows: a reply previews the rows
///   scrollback doesn't hold yet, from its first letter on
///   ([`App::preview_text`]); a running backend tool previews its *whole*
///   collapsed cell — the wrapped `● name(args)` header **plus** its `⎿ Running…`
///   row, so a long command isn't clipped and the running state is visible; a
///   running `!` shell command previews one `⎿ Running… (Ns)` row — see
///   [`preview_rows`]).
///
/// So a normal streaming turn is preview + gap + status + gap; the pre-stream
/// pause is status + gap only (no empty preview line, codex parity); a shell run
/// is one preview row + gap only (no status); and idle it collapses to nothing.
/// The **hanging rows** (`hang_rows` — [`hang_rows`]: the task checklist,
/// `docs/tools/task-tools.md`, else the spinner tip, `docs/screen/tips.md`) sit inside the
/// status slot, directly under the status line and above its trailing gap, so
/// their `⎿` rows visually hang off the spinner the way tool output hangs off
/// its header (0 when no turn is active and no list is left — the checklist
/// gates on the same `has_status`). The **queued messages** (`queued_rows`)
/// stack below all of this, between the strip and the box's top rule — added
/// separately by [`live_height`]/[`live_layout`] since their height depends on
/// the queue.
pub(super) const fn strip_rows(has_status: bool, preview_rows: u16, hang_rows: u16) -> u16 {
    let preview = slot_rows(preview_rows);
    // The status slot carries the checklist — or the tip — under the
    // spinner; with no status line the same slot holds the **idle** task
    // block alone (its count line + rows), keeping its trailing gap so the
    // box never sits flush against it. Both collapse to nothing when there
    // is neither.
    let status = if has_status {
        STATUS_ROWS + hang_rows + STATUS_GAP_ROWS
    } else if hang_rows > 0 {
        hang_rows + STATUS_GAP_ROWS
    } else {
        0
    };
    preview + status
}

/// The preview slot's height over `preview_rows` rows: theirs and the gap
/// under them, or nothing at all.
const fn slot_rows(preview_rows: u16) -> u16 {
    if preview_rows > 0 {
        preview_rows + GAP_ROWS
    } else {
        0
    }
}

/// The preview slot's height for its **content** alone, the gap included. A
/// reply with nothing left to preview keeps the gap: its last row is in
/// scrollback with no spacer under it yet, and it is the one blank row
/// between them and the status line ([`held_gap_rows`]).
pub(super) fn content_slot_rows(app: &App, width: u16) -> u16 {
    match content_preview_rows(app, width) {
        0 if app.preview_text().is_some() => GAP_ROWS,
        rows => slot_rows(rows),
    }
}

/// The rows a live region of `height` has for the preview slot, its gap
/// included: what everything else it owes leaves over.
pub(super) fn slot_room(app: &App, width: u16, height: u16) -> u16 {
    height.saturating_sub(non_preview_rows(app, width))
}

/// The number of **preview** rows the streaming strip *wants* for `app` at
/// `width`: its content's (`content_preview_rows`), and never fewer than the
/// rows held open for the next cell (`held_preview_rows`).
///
/// This is what the strip asks for, which on a small terminal is more than
/// the region can give: the conversation view sizes itself from
/// [`fitted_preview_rows`] instead, which is this clamped to
/// [`preview_budget`]. Must match exactly what `preview_lines` builds before
/// its own trim (they share these walks, so they agree by construction).
#[must_use]
pub fn preview_rows(app: &App, width: u16) -> u16 {
    content_preview_rows(app, width).max(held_preview_rows(app))
}

/// The rows the preview slot keeps open under its content while a turn runs
/// ([`StripFloor`]), its gap left out, so a cell that settles shorter than it
/// ran leaves the composer where it was. They are held for the turn's next
/// cell, so there are none without a status line — the frame that ends the
/// turn lets go of them whatever the last one held.
pub(super) fn held_preview_rows(app: &App) -> u16 {
    held_slot_rows(app).saturating_sub(GAP_ROWS)
}

/// [`held_preview_rows`] with the slot's gap: what the floor counts.
fn held_slot_rows(app: &App) -> u16 {
    if strip_has_status(app) {
        app.strip_floor()
    } else {
        0
    }
}

/// The gap of a preview slot held open with **nothing in it**: 1 when the
/// floor is that one row, else 0. A slot of two rows or more is rows and the
/// gap under them; one row has no content to hang the gap from, so it rides
/// in the status slot, over the line ([`hang_rows`]).
pub(super) fn held_gap_rows(app: &App, width: u16) -> u16 {
    u16::from(held_slot_rows(app) == GAP_ROWS && content_preview_rows(app, width) == 0)
}

/// The preview rows the strip's **content** fills (0 during the pre-stream
/// pause, while a reply is only whitespace and when idle, so the strip drops
/// the preview slot and its gap rather than leaving a stray blank — codex's
/// behaviour). A running backend tool
/// previews its *whole* collapsed cell (the wrapped header + `⎿ Running…`) so
/// a long command isn't clipped live and the running state shows; a running
/// `!` shell command and a streaming reply preview a single row.
pub(super) fn content_preview_rows(app: &App, width: u16) -> u16 {
    // Live cells — a running or queued call, a live agent group, a `write`
    // still being generated, the open collapsed group, an open thinking
    // phase, in the main conversation or the viewed agent's — preview whole:
    // sized from the very rows the strip draws ([`live_cell_lines`], built
    // once a frame), so the count and the paint agree by construction.
    if let Some(cells) = super::live::live_cell_lines(app, width) {
        return u16::try_from(cells.len()).unwrap_or(u16::MAX);
    }
    // A streaming reply previews the rows scrollback does not hold yet — its
    // last row for ordinary prose, every wrapped row of a withheld source
    // line, the whole forming table, and none at all once a closing ``` has
    // committed its block. Only the
    // boundary's `StreamRender` knows that height, so it injects the count each
    // frame via [`App::set_stream_preview_rows`] (the `set_status_times`
    // pattern; docs/rendering/table-streaming.md) and this reports it verbatim — a floor
    // here would reserve a row [`preview_lines`] does not draw, tripping its
    // `debug_assert`. 1 until a draw injects one (`App::begin_stream`'s
    // default), which is also what the `None` render fallback draws. The
    // pre-stream pause / idle reserve none. An agent session view previews
    // the *viewed agent's* reply the same way, through the render its
    // commits go through (docs/agents/agent-view-streaming.md).
    if app.preview_text().is_some() {
        app.stream_preview_rows()
    } else {
        0
    }
}

/// Rows the streaming strip's **preview slot** may take inside a live region
/// of `height` — the one budget the whole pipeline spends
/// (docs/rendering/table-streaming.md *The preview slot is budgeted*).
///
/// The preview is the region's only elastic row: everything else it holds is
/// decided by state the frame cannot negotiate with — the status line and the
/// task checklist, the queued messages, the toast, the composer's two rules
/// and its wrapped rows, the band below it, the footer, the agent roster. So
/// the budget is what is left once all of that is paid, minus the slot's own
/// trailing gap; 0 when nothing is left, which drops the slot whole.
///
/// A **fixed** allowance was the reported bug: the cap counted the box, the
/// status line and a footer and spent the region's entire slack on the forming
/// table, so opening the `/` palette mid-table asked for rows the terminal did
/// not have and the composer was squeezed off the screen until the turn ended.
///
/// `height` is the rows the live region may occupy — the screen height at the
/// boundary, the region's own `area.height` inside a render, which agree by
/// construction: an unclamped region is exactly the sum of its parts, so the
/// budget comes back as the content's full ask; a clamped one is the terminal.
///
/// A composer-replacing view (`/model`, `/settings`, the ↓ manager band …)
/// pays for the composer's chrome here rather than its own frame's rows — it
/// keeps that frame by `view_split`, which pins the body and squeezes the
/// strip, so the box-eviction this budget prevents cannot arise there.
#[must_use]
pub fn preview_budget(app: &App, width: u16, height: u16) -> u16 {
    slot_budget(height, non_preview_rows(app, width))
}

/// Every row the conversation view's live region owes **besides** the preview
/// slot: the status line and its hanging rows with their gap, the queued
/// messages, the toast, the composer's two rules and its wrapped rows, the
/// band below it, the footer, and the agent roster. What [`live_height`] adds
/// the preview slot to, spelled once so the budget cannot drift from the sum
/// it is subtracted from.
///
/// Saturating throughout: the queue and the input are both uncapped (a
/// recalled multi-megabyte paste wraps to tens of thousands of rows), and a
/// saturated total simply means no budget at all.
///
/// It re-derives rows its callers often have in hand rather than taking ten
/// arguments, because a second spelling of this sum is a sum that can drift.
/// Measured: 53 ns on an ordinary frame, and 13 µs on one whose palette is
/// open over a four-message queue (`queued_lines` renders each message) —
/// against a 8.3 ms frame budget, and beside the three calls the draw already
/// makes to the same helpers. If it ever matters, memoize `queued_lines`,
/// which every one of those call sites would gain from too.
fn non_preview_rows(app: &App, width: u16) -> u16 {
    let band = band_rows(app, width);
    strip_other_rows(app, width)
        .saturating_add(INPUT_CHROME_ROWS)
        .saturating_add(
            u16::try_from(app.composer().row_count(field_width(width))).unwrap_or(u16::MAX),
        )
        .saturating_add(band)
        .saturating_add(footer_rows(app, band))
        .saturating_add(agent_list_rows(app))
}

/// The strip's own rows **besides** the preview slot: the status line and its
/// hanging rows (the checklist, else the tip) with their trailing gap, the
/// queued messages, and the toast. [`strip_above_rows`] is this plus the
/// preview slot, a gap held open alone included; `render_strip_above`
/// subtracts it from the rows [`view_split`] left the strip.
pub(super) fn strip_other_rows(app: &App, width: u16) -> u16 {
    strip_rows(strip_has_status(app), 0, status_hang_rows(app, width))
        .saturating_add(queued_rows(app, width))
        .saturating_add(toast_rows(app))
}

/// Rows left for the preview slot inside `height` once `other` — every row
/// beside it — is paid, the slot's own trailing gap included.
const fn slot_budget(height: u16, other: u16) -> u16 {
    height.saturating_sub(other.saturating_add(GAP_ROWS))
}

/// `want` clamped to [`slot_budget`]: the preview's fit inside a region whose
/// other rows are already spoken for. [`fitted_preview_rows`] is this over the
/// conversation view's chrome; `render_strip_above` is this over the rows
/// [`view_split`] left a composer-replacing view's strip.
pub(super) const fn fit_preview_rows(height: u16, want: u16, other: u16) -> u16 {
    let room = slot_budget(height, other);
    if want < room { want } else { room }
}

/// [`preview_rows`] clamped to [`preview_budget`]: the rows the strip actually
/// reserves *and* draws in a live region of `height`. The single source of
/// truth the conversation view's geometry sizes by — [`live_height`],
/// `live_layout`, `input_box`, [`cursor_position`] and the strip's own
/// paint all read it, so a squeezed region trims the preview instead of the
/// composer.
#[must_use]
pub fn fitted_preview_rows(app: &App, width: u16, height: u16) -> u16 {
    fit_preview_rows(
        height,
        preview_rows(app, width),
        non_preview_rows(app, width),
    )
}

/// The cap the boundary passes to [`StreamRender::preview`]: how many strip
/// rows a multi-row (forming-table) preview may take at this terminal height
/// before it tail-follows its newest rows — [`preview_budget`] exactly, so the
/// renderer never spends a row the strip cannot reserve (docs/rendering/table-streaming.md).
#[must_use]
pub fn stream_preview_max_rows(app: &App, width: u16, term_height: u16) -> usize {
    usize::from(preview_budget(app, width, term_height))
}

/// Whether the streaming strip shows the **status line** (the spinner + timer +
/// `esc to interrupt`): true while a turn is active, **except a `!` shell
/// turn**, which suppresses the whole status row and shows its elapsed in the
/// `⎿ Running… (Ns)` preview instead (docs/input/shell-command.md). Idle → false
/// (no turn). Used by [`render_live`]/[`cursor_position`]/`main.rs` to feed
/// `strip_rows` (and to gate the status render in [`render_live`]).
#[must_use]
pub fn strip_has_status(app: &App) -> bool {
    // An agent session view shows the *viewed agent's* status while it runs
    // — the main turn's spinner belongs to the main screen
    // (docs/agents/agent-tool.md).
    if let Some(run) = app.viewed_agent() {
        return !run.status.is_final();
    }
    app.status().is_some_and(|status| !status.shell)
}

/// The status slot's rows besides the line and its trailing gap: what hangs
/// off the line — the lost-connection row while the backend waits for the
/// network (`docs/llm/offline.md`), the task checklist (`docs/tools/task-tools.md`),
/// and, with neither to show, the spinner tip (`docs/screen/tips.md`) — and, over
/// it, the gap of a preview slot with nothing in it (`held_gap_rows`). They
/// share one slot, so they share this one count, and every caller hands it to
/// `strip_rows` / [`live_height`] / `live_layout` / `input_box` where the
/// checklist's alone used to go — the sum spelled once, so the rows the
/// region reserves and the rows `strip_lines` paints cannot disagree.
#[must_use]
pub fn hang_rows(app: &App, width: u16) -> u16 {
    status_hang_rows(app, width).saturating_add(held_gap_rows(app, width))
}

/// The rows **hanging off the status line** themselves, which is all the
/// strip has besides its preview slot ([`strip_other_rows`]).
///
/// A plain sum is exact: a tip hides while any task is listed or the
/// connection is gone (`App::tip`), a wait and a checklist may hang
/// together (a plan's rows and the network's state are both worth a row),
/// and at rest — where the checklist becomes the standalone block — there is
/// no turn to draw a tip or to wait on. The announcement waits for that rest
/// and for no tasks to be left over (`App::announcement_line`), so it has the
/// slot to itself.
pub(super) fn status_hang_rows(app: &App, width: u16) -> u16 {
    super::tasks::task_rows(app, width)
        .saturating_add(super::announcements_view::announcement_rows(app, width))
        .saturating_add(super::tips::tip_rows(app, width))
        .saturating_add(super::offline::offline_rows(app, width))
        .saturating_add(super::compaction_row::compaction_rows(app, width))
}

/// Columns the input field's text occupies: the box spans the full width (no side
/// borders) minus the prompt/indent that prefixes every text row, minus what
/// is kept for the caret ([`text_field_width`]).
fn field_width(width: u16) -> u16 {
    text_field_width(width.saturating_sub(BULLET_WIDTH))
}

/// Which way the banner mascot looks to see the caret at `width` — what its
/// eyes do while the user types the first message
/// (`docs/screen/mascot-animation.md` *Watching the user type*). The caret's
/// screen column on its own wrapped row — the composer's inset plus its
/// column in the field — read from where the mascot stands: the banner's
/// art sits at the screen's left edge, over the composer's first columns,
/// so nearly every caret is to its right and a row that wraps brings its
/// eyes back ahead with it.
pub(super) fn caret_gaze(app: &App, width: u16) -> crate::app::Gaze {
    let (_, col) = app.input.cursor_row_col(field_width(width));
    let caret = usize::from(BULLET_WIDTH) + col;
    crate::app::Gaze::toward(caret, 0..app.mascot().art_width())
}

/// The text width of a field painted into `cells` columns: two less, the
/// caret's own ([`CURSOR_COLUMN`]) and an empty one past it ([`FIELD_EDGE`]).
/// The textarea lets a row fill every column it is given, and the caret at
/// the end of a full row sits one past it — so that seat exists, it is never
/// the terminal's last column, and the character that would have taken it
/// moves to the next row with the caret after it. The alternatives were a
/// draft run up to the terminal's edge with the caret wedged in the last
/// cell, and the caret alone on an empty row below a full one, which read as
/// a newline the user never typed (`docs/input/textarea.md`). Every field
/// that renders the textarea sizes itself through here — the composer, the
/// ask modal's entries, Tab's amend field, `/secrets`' form, `/plugins`' add
/// page — so none can disagree.
pub(super) fn text_field_width(cells: u16) -> u16 {
    cells.saturating_sub(CURSOR_COLUMN + FIELD_EDGE).max(1)
}

/// The end of a one-line field's `text` that shows on a row `width` columns
/// wide, past the `lead` columns of its inset and prompt: all of it while it
/// fits [`text_field_width`], so the last character typed is always in sight
/// with the caret in a cell of its own after it. The paint and the caret's
/// seat read this one slice.
pub(super) fn field_tail(text: &str, lead: usize, width: u16) -> &str {
    let lead = u16::try_from(lead).unwrap_or(u16::MAX);
    let room = usize::from(text_field_width(width.saturating_sub(lead)));
    let (shown, _) = super::mcp_view::field_window(text, text.len(), room);
    &text[shown]
}

/// What a page's text field shows of the draft in it: its rows, and the
/// caret's `(row, column)` among them.
pub(super) struct FieldRows {
    pub(super) rows: Vec<String>,
    pub(super) caret: (usize, usize),
}

/// `input` wrapped at `width` in a field at most `max` rows tall: the whole
/// draft while it fits, else the window the composer keeps over a draft
/// taller than its box (`docs/input/textarea.md` *A draft taller than its
/// field*). The rows and the caret come from one place, so a page can't paint
/// one and seat the other.
pub(super) fn field_rows(input: &TextArea, width: u16, max: usize) -> FieldRows {
    let max = max.max(1);
    let mut rows = input.display_rows(width);
    let (row, column) = input.cursor_row_col(width);
    // A page is built at several heights a frame (`ask_build`'s ladder): only
    // the one that has to scroll may move the window.
    let first = if rows.len() > max {
        input.scroll(width, max)
    } else {
        0
    };
    rows.drain(..first);
    rows.truncate(max);
    FieldRows {
        rows,
        caret: (row - first, column),
    }
}

/// Height of the bottom live region for the current `input` at this terminal
/// size: the streaming strip (the status and/or preview slots, and the
/// `hang_rows` under the status line — see `strip_rows` for how they size
/// it) plus the
/// `queued_rows` queued-message lines stacked under it (the strip's
/// [`queued_rows`]), the `toast_rows` transient toast row just above the box
/// ([`toast_rows`], 0 or 1), two framing rules, one row per wrapped input line —
/// so the box **grows** as the message wraps — the band below it (`band_rows`:
/// the command palette's [`menu_rows`] plus the shortcuts band's
/// [`shortcuts_rows`] — both sized by `width` — 0 when both are closed), and
/// the session-context footer
/// under that (`footer_rows`: [`footer_rows`], 0 when a band displaces it) —
/// clamped to the terminal height (after which the box scrolls internally; see
/// [`render_live`]).
// A flat list of irreducible geometry measurements — bundling them into a
// struct would only obscure the positional layout the tests assert directly.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn live_height(
    input: &TextArea,
    width: u16,
    term_height: u16,
    has_status: bool,
    preview_rows: u16,
    hang_rows: u16,
    queued_rows: u16,
    toast_rows: u16,
    band_rows: u16,
    footer_rows: u16,
    agent_rows: u16,
) -> u16 {
    // Summed in usize: `rows` and `queued_rows` are both unbounded (a recalled
    // multi-megabyte paste wraps to tens of thousands of rows, and the queue
    // is deliberately uncapped), so a u16 sum can overflow-panic long before
    // the clamp. The result is ≤ term_height, so the final cast is exact.
    let rows = input.row_count(field_width(width));
    (usize::from(strip_rows(has_status, preview_rows, hang_rows))
        + usize::from(queued_rows)
        + usize::from(toast_rows)
        + usize::from(INPUT_CHROME_ROWS)
        + rows
        + usize::from(band_rows)
        + usize::from(footer_rows)
        + usize::from(agent_rows))
    .min(usize::from(term_height.max(1))) as u16
}

/// Every row count the conversation view's live region is built from, taken
/// once for a given `(app, width, height)` so nothing downstream can hand
/// [`live_height`] and [`live_layout`] different numbers. `render_live`
/// builds one to lay the region out; [`strip_paint_rows`] builds the same one
/// to learn how tall the strip will be (`docs/architecture/strip-flow.md`).
pub(super) struct LiveRows {
    pub(super) has_status: bool,
    pub(super) preview: u16,
    pub(super) hang: u16,
    pub(super) queued: u16,
    pub(super) toast: u16,
    pub(super) band: u16,
    pub(super) footer: u16,
    pub(super) agent: u16,
}

/// [`LiveRows`] for `app` at `width` inside a region of `height` rows — the
/// one place these eight counts are derived.
pub(super) fn live_rows(app: &App, width: u16, height: u16) -> LiveRows {
    let band = band_rows(app, width);
    LiveRows {
        has_status: strip_has_status(app),
        preview: fitted_preview_rows(app, width, height),
        hang: hang_rows(app, width),
        queued: queued_rows(app, width),
        toast: toast_rows(app),
        band,
        footer: footer_rows(app, band),
        agent: agent_list_rows(app),
    }
}

/// [`live_height`] over a [`LiveRows`].
pub(super) fn live_height_for(
    input: &TextArea,
    width: u16,
    term_height: u16,
    rows: &LiveRows,
) -> u16 {
    live_height(
        input,
        width,
        term_height,
        rows.has_status,
        rows.preview,
        rows.hang,
        rows.queued,
        rows.toast,
        rows.band,
        rows.footer,
        rows.agent,
    )
}

/// [`live_layout`] over a [`LiveRows`].
pub(super) fn live_layout_for(area: Rect, rows: &LiveRows) -> [Rect; 5] {
    live_layout(
        area,
        rows.has_status,
        rows.preview,
        rows.hang,
        rows.queued,
        rows.toast,
        rows.band,
        rows.footer,
        rows.agent,
    )
}

/// The rows the streaming strip actually gets in the **conversation view's**
/// live region at this terminal size — [`live_layout`]'s strip slice, from
/// the very numbers `render_live` passes it, so the strip flow and the strip
/// paint can never disagree about how tall the strip is
/// (`docs/architecture/strip-flow.md`).
///
/// Only the composer path: a composer-replacing view splits the region with
/// [`view_split`] instead, and there the view's own page is what flows.
#[must_use]
pub fn strip_paint_rows(app: &App, width: u16, term_height: u16) -> u16 {
    let rows = live_rows(app, width, term_height);
    let height = live_height_for(app.composer(), width, term_height, &rows);
    live_layout_for(
        Rect {
            x: 0,
            y: 0,
            width,
            height,
        },
        &rows,
    )[0]
    .height
}

/// The rows a **composer-replacing inline view** keeps *above* itself: the
/// streaming strip ([`strip_rows`] — the preview, the status line and its
/// hanging rows with their gaps), the queued messages, and the toast row.
///
/// The `/model` picker, the `/login` flow, the `/settings` menu and the ↓
/// background manager band all replace the **composer** — never the running
/// turn (they open mid-turn precisely because the turn streams on its own
/// thread, `docs/llm/llm.md`). So what is executing stays on screen above them:
/// the running tool's live cell, the spinner status line, the queued
/// follow-ups, the toast. Taking the whole region instead hid exactly the turn
/// the user opened the view beside — the reported bug, first for the band
/// (`docs/tools/background.md`) and then for the pickers.
///
/// Saturating: the queue is uncapped, and the callers clamp the sum to the
/// terminal height anyway.
pub(super) fn strip_above_rows(app: &App, width: u16) -> u16 {
    strip_rows(
        strip_has_status(app),
        preview_rows(app, width),
        hang_rows(app, width),
    )
    .saturating_add(queued_rows(app, width))
    .saturating_add(toast_rows(app))
}

/// A composer-replacing view's live-region height: its own `body` rows under
/// the [`strip_above_rows`] strip, clamped to the terminal. Shared by the four
/// `*_height` helpers so they agree by construction.
pub(super) fn view_height(app: &App, width: u16, body: u16, term_height: u16) -> u16 {
    strip_above_rows(app, width)
        .saturating_add(body)
        .min(term_height.max(1))
}

/// Split the live region into `[strip, body]` — the streaming strip above a
/// composer-replacing view's own `body_rows`-tall frame below it (the sum is
/// what [`view_height`] reserved). The body is a `Length`, so a region the
/// terminal squeezed keeps the view whole and drops strip rows first; the
/// paint ([`render_live_with_preview`]) and the cursor seat
/// ([`cursor_position`]) share this split, so they can never drift.
pub(super) fn view_split(area: Rect, body_rows: u16) -> [Rect; 2] {
    Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(body_rows.min(area.height)),
    ])
    .areas(area)
}

/// Seat the hardware cursor `row` rows into a composer-replacing view's own
/// frame, clamped inside the live region (a short terminal can squeeze the
/// view's top rows off, and a collapsed body has no rows at all).
fn view_cursor_y(area: Rect, body: Rect, row: u16) -> u16 {
    body.y
        .saturating_add(row)
        .min(area.y + area.height.saturating_sub(1))
}

/// A framed view page row's **on-screen** row under the bottom anchor: a page
/// taller than its body paints from `view_body_skip` down, so every page row
/// shifts up by the skip — clamped at the body top when the row itself is
/// scrolled off (the flow holds it in scrollback then, where a hardware
/// cursor cannot sit — `docs/architecture/view-flow.md`).
fn anchored_view_row(page_rows: u16, body: Rect, row: u16) -> u16 {
    let skip = super::view_flow::view_body_skip(usize::from(page_rows), body.height);
    row.saturating_sub(u16::try_from(skip).unwrap_or(u16::MAX))
}

/// The rows the `/model` picker's own frame occupies — the built page's line
/// count (`model_view_lines`), so the height and the paint agree by
/// construction (`docs/architecture/view-flow.md`). What [`model_picker_height`] reserves
/// under the strip, and what [`render_live`] hands [`render_model_picker`].
pub(super) fn model_picker_rows(picker: &ModelPicker, width: u16, height: u16) -> u16 {
    u16::try_from(super::model_view::model_view_lines(picker, width, height).len())
        .unwrap_or(u16::MAX)
}

/// The inline live-region height when the `/model` picker is open, or `None`
/// when it isn't (the caller then falls back to [`live_height`]). The picker
/// **replaces** the composer — and *only* the composer: the streaming strip
/// keeps its rows above it (`strip_above_rows`), so opening `/model`
/// mid-turn never hides the running turn's status line or its live tool cell.
/// Clamped to the terminal height. Shared by `tui::view`'s
/// `live_region_height`, [`render_live`], and [`cursor_position`] so all three
/// agree.
#[must_use]
pub fn model_picker_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    let picker = app.model_picker.as_ref()?;
    Some(view_height(
        app,
        width,
        model_picker_rows(picker, width, term_height),
        term_height,
    ))
}

/// The inline live-region height when a tool-permission prompt is open, or
/// `None` when none is (the caller falls back to [`live_height`]). Like the
/// `/model` picker it **replaces** the composer — and the streaming strip with
/// it, since the turn is blocked on the answer. Exactly the rows
/// [`permission_lines`] builds, clamped to the terminal. See
/// `docs/tools/permissions.md`.
#[must_use]
pub fn permission_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.permission()?;
    let rows = permission_lines(app, width, term_height).len() as u16;
    Some(rows.min(term_height.max(1)))
}

/// The inline live-region height when the ↓ background manager band is open,
/// or `None` when it isn't (the caller falls back to [`live_height`]). Like
/// the `/model` picker it **replaces** the composer — but *only* the
/// composer: the streaming strip (a running tool's live cell, the status
/// line, the queued messages, the toast) keeps its rows **above** the band,
/// so opening the manager mid-turn never hides what is executing (the
/// user-reported fix, `docs/tools/background.md`). The band's own height is the
/// built line count ([`background_view_lines`]) at the terminal's own size —
/// the details page wraps its command and its output box fits the height — the
/// sum clamped to the terminal.
#[must_use]
pub fn background_view_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.background_view.as_ref()?;
    let band =
        u16::try_from(background_view_lines(app, width, term_height).len()).unwrap_or(u16::MAX);
    Some(view_height(app, width, band, term_height))
}

/// The rows the `/login` flow's own frame occupies — the built page's line
/// count (`key_onboarding_lines`): the provider step grows with its list, the
/// key step is a fixed height. What [`key_onboarding_height`] reserves under
/// the strip, and what [`render_live`] hands [`render_key_onboarding`].
pub(super) fn key_onboarding_rows(onboarding: &KeyOnboarding, width: u16, height: u16) -> u16 {
    u16::try_from(super::login_view::key_onboarding_lines(onboarding, width, height).len())
        .unwrap_or(u16::MAX)
}

/// The inline live-region height when the `/login` flow is open, or `None` when
/// it isn't (the caller falls back to [`live_height`]). Like the `/model`
/// picker it **replaces** the composer only, the streaming strip keeping its
/// rows above it (`strip_above_rows`). Shared by `tui::view`'s
/// `live_region_height`, [`render_live`], and [`cursor_position`].
#[must_use]
pub fn key_onboarding_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    let onboarding = app.key_onboarding.as_ref()?;
    Some(view_height(
        app,
        width,
        key_onboarding_rows(onboarding, width, term_height),
        term_height,
    ))
}

/// How to re-pin the live region when its height changes between draws, keeping
/// it **content-anchored** — its top fixed, like Claude Code / codex. The box
/// grows *downward* in place; the screen only scrolls up when the box would run
/// past the bottom (i.e. it has reached the bottom), and a shrink vacates rows
/// just below it. The pure decision behind `term::InlineViewport::draw`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Repin {
    /// Scroll the whole screen up this many rows first (0 unless the grown box
    /// overflows the bottom — only then does the chat scroll into scrollback).
    pub scroll_up: u16,
    /// The live region's new top row (unchanged unless it overflowed the bottom).
    pub top: u16,
    /// Rows to blank just below the new region (a shrink vacates them).
    pub clear_below: u16,
}

/// The terminal row the cursor should land on when the app exits: the row just
/// **below** the live region, so the shell prompt resumes directly under it.
///
/// Returns `None` when the box already occupies the last screen row (no room
/// below — the caller scrolls up one line and lands at the bottom instead).
/// Landing here, rather than at the screen bottom, is what avoids the big blank
/// gap on exit when the box is content-anchored near the top.
#[must_use]
pub fn restore_cursor_row(view_top: u16, view_height: u16, screen_height: u16) -> Option<u16> {
    let below = view_top.saturating_add(view_height);
    (below < screen_height).then_some(below)
}

/// Whether the live region is an **inline modal** — the tool-permission
/// prompt or the `AskUserQuestion` modal, the inline views that can be as
/// tall as the whole terminal and whose close needs special care
/// (`docs/tools/permissions.md`, `docs/tools/ask.md`).
///
/// The prompt grows through the ordinary [`repin`] like every other region —
/// the chat above it scrolls into the terminal's *real* scrollback, so the
/// user can scroll up and read while it asks. What makes it modal is the
/// collapse: the growth's scroll is one-way, so a plain shrink back to the
/// composer would strand the box above the rows it vacates. `term.rs` reads
/// this predicate to note any one-way move under an open prompt
/// (`InlineViewport::modal_scrolled`), and the loop answers the prompt's
/// close with a purge rebuild.
///
/// The sibling of [`strip_has_status`]: a pure predicate over `App`, keeping
/// the policy here and the I/O there. It is `ui`'s name for
/// [`App::modal_open`], which the key routing and the backtrack guard read
/// too — one definition, so the three cannot drift.
#[must_use]
pub fn region_is_modal(app: &App) -> bool {
    app.modal_open()
}

/// Whether this draw must **purge-rebuild** the conversation instead of
/// painting the live region in place — the pure decision behind the loop's
/// rebuild arm, the sibling of [`region_is_modal`] (`docs/tools/permissions.md`).
/// Both cases answer the same problem: the modal prompt's scrolls are
/// one-way, so a plain shrink strands the region above rows it cannot refill.
///
/// - **The prompt just closed** (`modal` false): rebuild iff a one-way move
///   was noted while it was open (`modal_scrolled`,
///   `term::InlineViewport::modal_scrolled`) — the behaviour the close has
///   always had; the geometry is irrelevant, the note stands for what already
///   moved.
/// - **The prompt is open** (`modal` true), the last painted frame reached
///   the screen bottom (`painted_bottom`), **and this frame would seat the
///   region short of it**: rebuild *now*. The coming frame's bottom is what
///   the paint will produce — the flush seats the region below the
///   `pending_rows` queued lines and the repin never moves the top down, so
///   it ends at `view_top + pending_rows + new_height` (capped by the screen,
///   which the paint reaches by scrolling). A batch's back-to-back prompts
///   differ in height (a tall body-capped prompt answered, a short one
///   opening as the resolved cell commits out of the live region — or a
///   subagent's tree-topped prompt giving way to a main-turn one), and every
///   short-of-the-bottom seat leaves a blank band under the open prompt for
///   as long as it asks: [`repin`] blanks the vacated rows in place, and the
///   flush's trailing clear blanks everything below the shorter seat. Neither
///   can refill the bottom — only the rebuild reseats the prompt flush there.
///   The comparison is against the **painted** bottom, not the tracked
///   height: `set_view_height` re-syncs the tracked height between paints
///   (the turn-end flush plan), and the one-way note is deliberately not
///   consulted — the separate-frame shrink is a pure repin (no flush, no
///   scroll), which never set it. A region floating above the bottom shrinks
///   over rows that are already blank — no visible gap, and skipping the
///   rebuild keeps the user's own terminal scrollback unpurged.
#[must_use]
pub fn modal_needs_rebuild(
    modal: bool,
    modal_scrolled: bool,
    painted_bottom: u16,
    view_top: u16,
    pending_rows: usize,
    new_height: u16,
    screen_height: u16,
) -> bool {
    if modal {
        let planned = usize::from(view_top) + pending_rows + usize::from(new_height);
        painted_bottom >= screen_height && planned < usize::from(screen_height)
    } else {
        modal_scrolled
    }
}

/// Decide how to re-pin a live region currently at `top` with `old_height` to
/// `new_height` on a `screen_height`-row screen, keeping its top anchored.
#[must_use]
pub fn repin(top: u16, old_height: u16, new_height: u16, screen_height: u16) -> Repin {
    let bottom = u32::from(top) + u32::from(new_height);
    let scroll_up = bottom.saturating_sub(u32::from(screen_height)) as u16;
    let new_top = top.saturating_sub(scroll_up);
    let clear_below = top
        .saturating_add(old_height)
        .saturating_sub(new_top.saturating_add(new_height));
    Repin {
        scroll_up,
        top: new_top,
        clear_below,
    }
}

/// Split `area` into the live region's four stacked sub-areas
/// `[strip, input, band, footer]`. The strip holds the streaming preview, gap,
/// status, gap, **the `queued_rows` queued-message lines below them, and the
/// `toast_rows` transient toast row at its very bottom (just above the box)**
/// (height 0 when idle and no toast); the band — the command palette *or* the
/// `?` shortcuts overview — takes its fixed `band_rows` below the box (0 when
/// closed); the session-context footer sits on the very last `footer_rows` (0
/// when unset or displaced by the band); the input box takes whatever rows
/// remain in between, so it **grows** as `area` grows (see [`live_height`]).
/// Reserving the band and footer below rather than between keeps the box's top —
/// and the cursor — put when they appear. The only place the split is expressed.
#[allow(clippy::too_many_arguments)]
pub(super) fn live_layout(
    area: Rect,
    has_status: bool,
    preview_rows: u16,
    hang_rows: u16,
    queued_rows: u16,
    toast_rows: u16,
    band_rows: u16,
    footer_rows: u16,
    agent_rows: u16,
) -> [Rect; 5] {
    // Hand-split rather than solved, because when the asks overflow the area
    // *which* slot gives way is the whole point. The box's floor is held back
    // first: a region that has `LIVE_MIN_HEIGHT` rows at all keeps a composer
    // you can see and type into, whatever the strip and the band asked for
    // (a constraint solver spent the rows in constraint order instead and
    // returned `Min(0)` == 0 — the textarea gone from the screen, the reported
    // bug's last mile). The rest take their ask in priority order from what is
    // left — the band the user just opened and is typing into, then the
    // bottom-pinned footer and agent roster, then the strip, whose preview is
    // the one row-count that is *supposed* to yield (`preview_budget`
    // normally spends it before we get here) — and every row nobody claimed
    // grows the box, so a region that fits lands exactly where the solver put
    // it. (The band and the footer never actually compete: `footer_rows`
    // reports 0 while a band is open, `docs/screen/footer.md`.)
    let mut spare = area.height;
    let floor = LIVE_MIN_HEIGHT.min(spare);
    spare -= floor;
    let mut take = |ask: u16| {
        let got = ask.min(spare);
        spare -= got;
        got
    };
    let band = take(band_rows);
    let footer = take(footer_rows);
    let agent = take(agent_rows);
    // Saturating: `queued_rows` is uncapped, and `take` is what bounds it.
    let strip = take(
        strip_rows(has_status, preview_rows, hang_rows)
            .saturating_add(queued_rows)
            .saturating_add(toast_rows),
    );
    let input = floor + spare;
    let mut y = area.y;
    let mut slice = |height: u16| {
        let rect = Rect { y, height, ..area };
        y += height;
        rect
    };
    [
        slice(strip),
        slice(input),
        slice(band),
        slice(footer),
        slice(agent),
    ]
}

/// The geometry shared by [`render_live`] and [`cursor_position`] so the drawn
/// text and the hardware cursor can never drift apart: where the input text rows
/// live, the input wrapped to the field width, the cursor's wrapped row/column,
/// and how far it's scrolled so the **cursor** stays visible when the box is full.
pub(super) struct InputBox {
    /// The rule-framed box area (below the preview); borders are drawn here.
    pub(super) frame: Rect,
    /// The inner area that holds the text rows (the box minus its two rules).
    pub(super) text: Rect,
    /// Every wrapped input row's byte range into the input text (always at
    /// least one, possibly empty) — what maps the Ctrl+R search-highlight
    /// byte ranges onto rows.
    pub(super) rows: Vec<Range<usize>>,
    /// The cursor's wrapped-row index and display column (from the [`TextArea`]).
    cursor_row: usize,
    cursor_col: usize,
    /// Index of the first wrapped row shown ([`TextArea::scroll`]).
    pub(super) scroll: usize,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn input_box(
    area: Rect,
    input: &TextArea,
    has_status: bool,
    preview_rows: u16,
    hang_rows: u16,
    queued_rows: u16,
    toast_rows: u16,
    band_rows: u16,
    footer_rows: u16,
    agent_rows: u16,
) -> InputBox {
    let [_, frame, _, _, _] = live_layout(
        area,
        has_status,
        preview_rows,
        hang_rows,
        queued_rows,
        toast_rows,
        band_rows,
        footer_rows,
        agent_rows,
    );
    let text = frame.inner(Margin::new(0, 1)); // inset past the top & bottom rules
    let field = field_width(area.width);
    let (cursor_row, cursor_col) = input.cursor_row_col(field);
    InputBox {
        frame,
        text,
        rows: input.wrapped_rows(field),
        cursor_row,
        cursor_col,
        scroll: input.scroll(field, usize::from(text.height)),
    }
}

/// Whether this frame shows a hardware cursor at all.
///
/// Almost always yes — the composer, the pickers and the bands all take typing,
/// and codex keeps the cursor on the prompt row even mid-turn. The exception is
/// a permission prompt's **option list**: it is a menu, not a text field, so
/// there is nothing for a cursor to point at, and the terminal cursor is the
/// one thing on screen that moves by itself — a terminal with a cursor-trail
/// animation (kitty) draws every jump it makes, which turned opening a prompt
/// and stepping through its options into so much flying punctuation. Tab's
/// amend field *is* typed into, so the caret comes back with it.
///
/// The `term.rs` sibling of [`strip_has_status`]: pure policy the boundary
/// acts on, by skipping the frame-closing `Show` (the frame already opened with
/// a `Hide`, so the cursor simply never reappears). [`cursor_position`] still
/// seats it either way, so a terminal that ignores the hide — and the cursor's
/// return when the prompt closes — starts from somewhere meaningful.
///
/// The ask modal follows the same rule (`docs/tools/ask.md`): its option pages are
/// menus (no cursor), and the caret comes back for the free-text Other entry
/// and the notes field. So does an MCP server's question, whose typed fields
/// take the caret (`docs/extensions/mcp-elicitation.md`).
#[must_use]
pub fn cursor_visible(app: &App) -> bool {
    if let Some(ask) = app.ask() {
        return ask.editing();
    }
    if let Some(prompt) = app.elicit() {
        return prompt.typing();
    }
    if let Some(prompt) = app.permission() {
        return prompt.amend;
    }
    // The no-text-entry pickers (`/hooks`, the startup review, `/mcp`) and
    // the ↓ manager band are menus too — same rule
    // (`docs/config/config-review.md`, `docs/extensions/mcp.md`). The `/mcp` Auth page's
    // `URL >` field *is* typed into, so its caret stays, the amend-field
    // exception again.
    if app.hooks_menu.is_some()
        || app.config_review.is_some()
        || app.open_elsewhere.is_some()
        || app.donate_picker.is_some()
        || app.sponsor_page.is_some()
        || app.discord_page.is_some()
        || app.export_picker.is_some()
        || app.archive_confirm.is_some()
        || (app.goal_page.is_some() && !super::goal_view::editing(app))
        || app.worktree_page_shown()
        || app.effort_picker.is_some()
        || app.context_usage.is_some()
        || app.usage_page.is_some()
        || app.background_view.is_some()
    {
        return false;
    }
    // The `/login` device page is a wait, not a field — the same menu rule: a
    // kitty cursor trail would streak across it on every countdown tick. The
    // sign-in method choice above it has nothing to type into either
    // (`docs/providers/chatgpt.md`), nor has the method root, a titled question.
    if let Some(onboarding) = &app.key_onboarding
        && matches!(
            onboarding.step,
            KeyStep::Device
                | KeyStep::SigninMethod
                | KeyStep::Method
                | KeyStep::ConfirmLogout { .. }
        )
    {
        return false;
    }
    // A local server page waiting on its connection test, or showing an
    // address its provider block fixes, has no field to type into either
    // (`docs/providers/local-models.md`).
    if let Some(onboarding) = &app.key_onboarding
        && onboarding.step == KeyStep::Server
        && !onboarding.server_takes_typing()
    {
        return false;
    }
    // The auth page's fields are typed into — its `URL >` paste field, its
    // client form — unless the sign-in failed, when the page is a reason to
    // read, or the form's authorization server is still being looked up:
    // nothing to type on either.
    if let Some(menu) = &app.mcp_menu {
        return menu.page == crate::app::McpPage::Auth
            && menu.auth.failed.is_none()
            && !menu.auth.lookup;
    }
    // The `/plugins` list's search line — the add tab's field too — and its
    // add page's field are typed into; its other pages are menus
    // (`docs/extensions/plugins.md`).
    if let Some(menu) = &app.plugins_menu {
        return matches!(
            menu.page,
            crate::app::PluginsPage::List | crate::app::PluginsPage::Add
        );
    }
    // An announcement's choices are a menu; its reply is typed into
    // (`docs/distribution/announcements.md`).
    if let Some(page) = &app.announcements_page {
        return page
            .form
            .as_ref()
            .is_some_and(crate::app::AnnouncementForm::writing);
    }
    // The `/secrets` list is a menu; its form is typed into
    // (`docs/slash-commands/secrets.md`).
    if let Some(page) = &app.secrets_page {
        return page.form.is_some();
    }
    true
}

/// The hidden cursor's seat after a full-screen overlay paint (the Ctrl+O
/// transcript, the Ctrl+D context view, the `/resume` picker): the cell just
/// past the frame's **last non-blank glyph** — the end of the closing
/// `q/esc/… to quit` hint — clamped inside the frame, or the origin of an
/// empty one.
///
/// The overlay never *shows* the cursor (`term.rs` re-asserts the hide on
/// every overlay frame), but the seat still matters: a terminal with a
/// cursor-move animation (kitty's trail and kin) animates toward wherever
/// the cursor sits, and a full-screen cell paint used to leave it at the
/// blank bottom-right corner — the reported "the cursor animation jumps to
/// nowhere" on Ctrl+O/Ctrl+D. Seating it after the last text keeps the jump
/// on something readable — the same hidden-but-seated rule
/// [`cursor_visible`] documents for the inline menus. A wide glyph's shadow
/// cells are blank, so the scan lands on the glyph itself and steps past its
/// full width.
#[must_use]
pub fn overlay_cursor_seat(buf: &Buffer) -> (u16, u16) {
    let area = buf.area;
    for y in (area.top()..area.bottom()).rev() {
        for x in (area.left()..area.right()).rev() {
            let Some(cell) = buf.cell((x, y)) else {
                continue;
            };
            let symbol = cell.symbol();
            if symbol.trim().is_empty() {
                continue;
            }
            let after = x.saturating_add(cols(symbol).max(1) as u16);
            return (after.min(area.right().saturating_sub(1)), y);
        }
    }
    (area.left(), area.top())
}

/// Whether a built page line shows **text** rather than chrome: a glyph that
/// is not the [`VIEW_RULE`] a framing rule is made of. Blank rows and the
/// rules are what the seat skips on its way to a page's closing hint.
fn is_text_row(line: &ratatui::text::Line<'_>) -> bool {
    line.spans
        .iter()
        .flat_map(|span| span.content.chars())
        .any(|c| !c.is_whitespace() && !VIEW_RULE.contains(c))
}

/// The hidden cursor's seat inside a no-text-entry menu: the highlighted
/// `❯` row's marker column, found by scanning the built lines for the
/// selection marker span — the views are content-driven, so the row is
/// wherever the content put it. The [`view_split`] the paint uses seats the
/// body under any streaming strip, and a body taller than its area is
/// painted **bottom-anchored** ([`view_body_skip`], `docs/architecture/view-flow.md`), so
/// the marker's page row is shifted by the same skipped top rows.
///
/// A page with no painted marker — a detail view, an empty `/mcp` or
/// `/hooks` list, a highlight the anchor scrolled off — seats the way the
/// full-screen overlays do ([`overlay_cursor_seat`]): the cell just past the
/// page's last **text**, its closing hint. Never the framing rule under it:
/// that is chrome, and a seat at its far end is where a terminal's cursor
/// animation flew to nowhere on every open of an unconfigured `/mcp` (the
/// reported artifact). The far corner stays the last resort, for a region
/// too short to paint even the hint.
fn menu_marker_seat(lines: &[ratatui::text::Line<'_>], area: Rect) -> (u16, u16) {
    glyph_seat(lines, area, HOOKS_MARKER)
}

/// The seat of a page whose builder says where its field's caret is: there,
/// or on the page's `❯` while nothing is typed into ([`menu_marker_seat`]).
fn built_caret_seat(
    lines: &[ratatui::text::Line<'_>],
    caret: Option<(u16, u16)>,
    area: Rect,
) -> (u16, u16) {
    let Some((col, row)) = caret else {
        return menu_marker_seat(lines, area);
    };
    let rows = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    let [_, body] = view_split(area, rows);
    let x = area.x + col.min(area.width.saturating_sub(1));
    let row = anchored_view_row(rows, body, row);
    (x, view_cursor_y(area, body, row))
}

/// [`menu_marker_seat`] for a page whose selection is some other span than
/// the `❯` marker — the `/effort` slider's knob: the seat is the first span
/// whose text is exactly `marker`, with the same fallbacks for a page that
/// paints none.
fn glyph_seat(lines: &[ratatui::text::Line<'_>], area: Rect, marker: &str) -> (u16, u16) {
    let corner = (
        area.x + area.width.saturating_sub(1),
        area.y + area.height.saturating_sub(1),
    );
    let body_h = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    let [_, body] = view_split(area, body_h);
    let skip = super::view_flow::view_body_skip(lines.len(), body.height);
    // The bottom anchor paints `lines[skip..]`: a page row above the skip has
    // no on-screen row.
    let painted_y = |page_row: usize| -> Option<u16> {
        let row = u16::try_from(page_row.checked_sub(skip)?).ok()?;
        (row < body.height).then(|| body.y + row)
    };
    let seat_x = |col: usize| area.x + (col.min(usize::from(area.width.saturating_sub(1))) as u16);
    let marker = lines.iter().enumerate().find_map(|(i, line)| {
        let mut before = 0usize;
        for span in &line.spans {
            if span.content.as_ref() == marker {
                return Some((i, before));
            }
            before += cols(&span.content);
        }
        None
    });
    if let Some((page_row, col)) = marker
        && let Some(y) = painted_y(page_row)
    {
        return (seat_x(col), y);
    }
    if let Some((page_row, line)) = lines
        .iter()
        .enumerate()
        .rev()
        .find(|(_, line)| is_text_row(line))
        && let Some(y) = painted_y(page_row)
    {
        let text: String = line
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        return (seat_x(cols(text.trim_end())), y);
    }
    corner
}

/// Absolute `(x, y)` where the terminal's hardware cursor should sit for the
/// current input — its resting seat, which [`cursor_visible`] decides whether
/// to actually show. Shares `input_box` with [`render_live`] so the cursor lands
/// exactly where the editor's cursor is — on its wrapped row, at its column —
/// wherever the user has moved it, not just at the end.
#[must_use]
pub fn cursor_position(area: Rect, app: &App) -> (u16, u16) {
    // The ask modal seats the cursor in whichever entry field is live (the
    // Other row, the notes line), else on the highlighted `❯` row — the
    // permission prompt's rule, so a terminal's cursor animation lands on
    // the option being chosen while `cursor_visible` hides the cursor over
    // the menu. The builder computed the seat with the rows, so the two can
    // never drift (`docs/tools/ask.md`); the far corner is only the fallback for
    // a seat the height clamp dropped off the page.
    if app.ask().is_some() || app.elicit().is_some() {
        let seat = if app.ask().is_some() {
            super::ask_view::ask_cursor(app, area.width, area.height)
        } else {
            super::elicit_view::elicit_cursor(app, area.width, area.height)
        };
        if let Some((x, y)) = seat {
            return (area.x + x, area.y + y);
        }
        let x = area.x + area.width.saturating_sub(1);
        let y = area.y + area.height.saturating_sub(1);
        return (x, y);
    }
    // A permission prompt seats the cursor on the row it is asking about: the
    // **highlighted option**, or Tab's amend field when that has replaced the
    // options. Both blocks sit a fixed [`PERMISSION_TAIL_ROWS`] above the
    // region's bottom (gap, hint, rule) — `permission_lines` pads a capped
    // prompt above the question to keep them there — so the cursor is found
    // from that edge without re-deriving the body. The column is the same for
    // both (past the inset and the `❯ ` marker), so ↑/↓ walk the cursor
    // **straight** down the options and Tab never slides it sideways: the
    // terminal cursor is the one thing on screen that moves by itself, and a
    // kitty cursor-trail animation draws every jump it makes.
    if let Some(prompt) = app.permission() {
        let (row, ccol) = if prompt.amend {
            let field = super::permission_view::amend_field(
                &app.input,
                &prompt.request,
                area.width,
                area.height,
            );
            let (crow, ccol) = field.caret;
            let rows = field.rows.len() as u16;
            (
                area.height
                    .saturating_sub(PERMISSION_TAIL_ROWS.saturating_add(rows))
                    + crow as u16,
                ccol,
            )
        } else {
            // Options wrap (a long remember rule spans rows), so the block's
            // height and the highlighted option's first row come from the
            // renderer's own per-option heights — the seat lands on the `❯`
            // row however tall the labels are.
            let heights = super::permission_view::option_heights(
                &prompt.request,
                app.project_dir(),
                area.width,
            );
            let selected = prompt.selected.min(heights.len().saturating_sub(1));
            let total: usize = heights.iter().sum();
            let before: usize = heights[..selected].iter().sum();
            (
                area.height
                    .saturating_sub(PERMISSION_TAIL_ROWS.saturating_add(total as u16))
                    + before as u16,
                0,
            )
        };
        let y = area.y + row.min(area.height.saturating_sub(1));
        let x = area.x
            + ((cols(PERMISSION_INDENT) + cols(PERMISSION_MARKER) + ccol)
                .min(usize::from(area.width.saturating_sub(1))) as u16);
        return (x, y);
    }
    // The startup review, next in the render order: a menu, so the hidden
    // cursor seats on its highlighted `❯` the `/hooks` way
    // (`docs/config/config-review.md`).
    if app.config_review.is_some() {
        let lines = super::config_review_view::config_review_lines(app, area.width, area.height);
        return menu_marker_seat(&lines, area);
    }
    // The open-elsewhere notice, next in the render order, has no `❯` row:
    // the hidden cursor seats after its last text row, the hint, so its
    // return when the composer comes back starts from there
    // (`docs/sessions/session-lock.md`).
    if app.open_elsewhere.is_some() {
        let lines = super::open_elsewhere_view::open_elsewhere_lines(app, area.width, area.height);
        return menu_marker_seat(&lines, area);
    }
    // The search-line pickers park the cursor at the end of their `❯` search
    // line — inside the picker's own frame, which the streaming strip above
    // it has pushed down ([`view_split`], the same split the paint uses).
    // The line's row is found in the very page the paint builds
    // (`view_prompt_row`, `/login`'s rule), never pinned: a short terminal's
    // compact page drops the rule above it (`compact_page`), and the
    // `/skills` header over it wraps with the width. Built once, read twice:
    // the page's height and that row.
    let search_line = if let Some(picker) = &app.model_picker {
        Some((
            super::model_view::model_view_lines(picker, area.width, area.height),
            &picker.query,
        ))
    } else if let Some(picker) = &app.settings_picker {
        Some((
            super::settings_view::settings_view_lines(app, area.width, area.height),
            &picker.query,
        ))
    } else if let Some(picker) = &app.mascot_picker {
        Some((
            super::mascot_view::mascot_view_lines(app, area.width, area.height),
            &picker.query,
        ))
    } else if let Some(picker) = &app.spinner_picker {
        Some((
            super::spinner_view::spinner_view_lines(app, area.width, area.height),
            &picker.query,
        ))
    } else if let Some(picker) = &app.theme_picker {
        Some((
            super::theme_view::theme_view_lines(app, area.width, area.height),
            &picker.query,
        ))
    } else {
        app.skills_menu.as_ref().map(|menu| {
            (
                super::skills_view::skills_view_lines(app, area.width, area.height),
                &menu.query,
            )
        })
    };
    if let Some((lines, query)) = search_line {
        let rows = u16::try_from(lines.len()).unwrap_or(u16::MAX);
        let [_, body] = view_split(area, rows);
        let query = super::model_view::visible_query(query, area.width);
        let x = cols(MODEL_INDENT) + cols(MODEL_PROMPT) + cols(query);
        let x = area.x + (x.min(usize::from(area.width.saturating_sub(1))) as u16);
        let search = super::model_view::view_prompt_row(&lines).unwrap_or(0);
        let row = anchored_view_row(rows, body, search);
        return (x, view_cursor_y(area, body, row));
    }
    // The read-only `/hooks` menu has no text entry at all — the permission
    // prompt's rule: [`cursor_visible`] shows no hardware cursor over a menu
    // (a kitty cursor animation blinks at whatever seat one picks), while
    // the *seat* tracks the highlighted `❯` row, so the cursor's return
    // when the menu closes starts somewhere sensible. A marker-less page
    // (the hook detail, a hookless list) seats after its closing hint, the
    // overlays' rule.
    if app.hooks_menu.is_some() {
        let lines = super::hooks_view::hooks_view_lines(app, area.width);
        return menu_marker_seat(&lines, area);
    }
    // The read-only `/donate` page seats on its highlighted `❯` the same way
    // (docs/slash-commands/donate.md).
    if app.donate_picker.is_some() {
        let lines = super::donate_view::donate_view_lines(app, area.width, area.height);
        return menu_marker_seat(&lines, area);
    }
    // …and the read-only `/sponsor` page, its twin (docs/slash-commands/sponsor.md).
    if app.sponsor_page.is_some() {
        let lines = super::sponsor_view::sponsor_view_lines(app, area.width, area.height);
        return menu_marker_seat(&lines, area);
    }
    // …and the read-only `/discord` page, on its one row (docs/slash-commands/discord.md).
    if app.discord_page.is_some() {
        let lines = super::discord_view::discord_view_lines(app, area.width, area.height);
        return menu_marker_seat(&lines, area);
    }
    // …and the read-only `/export` page, its sibling (docs/slash-commands/export.md).
    if app.export_picker.is_some() {
        let lines = super::export_view::export_view_lines(app, area.width);
        return menu_marker_seat(&lines, area);
    }
    // …and the `/archive` confirmation, its sibling (docs/sessions/archive.md).
    if app.archive_confirm.is_some() {
        let lines = super::archive_view::archive_view_lines(app, area.width);
        return menu_marker_seat(&lines, area);
    }
    if let Some(lines) = super::goal_view::goal_view_lines(app, area.width, area.height) {
        return menu_marker_seat(&lines, area);
    }
    // …and the `/worktree` page, on its highlighted `❯` — or after its hint
    // while git works and nothing is highlighted (docs/sessions/worktree.md).
    if app.worktree_page_shown() {
        let lines = super::worktree_view::worktree_view_lines(app, area.width, area.height);
        return menu_marker_seat(&lines, area);
    }
    // The `/effort` slider has no `❯` row: what its keys move is the knob,
    // so that is where the hidden cursor sits (docs/slash-commands/effort.md).
    if app.effort_picker.is_some() {
        let lines = super::effort_view::effort_view_lines(app, area.width, area.height);
        return glyph_seat(&lines, area, EFFORT_KNOB);
    }
    // …and the read-only `/context` page, on its highlighted legend row
    // (docs/context/context-usage.md).
    if app.context_usage.is_some() {
        let lines = super::context_usage_view::context_usage_lines(app, area.width, area.height);
        return menu_marker_seat(&lines, area);
    }
    // …and the read-only `/usage` page, on its highlighted section's head
    // (docs/slash-commands/usage.md).
    if app.usage_page.is_some() {
        let lines = super::usage_view::usage_view_lines(app, area.width, area.height);
        return menu_marker_seat(&lines, area);
    }
    // The announcements page: its choices and its list seat on the `❯`, its
    // reply on the caret the builder reports with the lines
    // (docs/distribution/announcements.md).
    if app.announcements_page.is_some() {
        let build = super::announcements_view::announcements_build(app, area.width, area.height);
        return built_caret_seat(&build.lines, build.cursor, area);
    }
    // The `/secrets` page: its list seats on the highlighted `❯` like
    // `/donate`; its form puts the caret in the focused field's text, at the
    // seat the builder reports with the lines (docs/slash-commands/secrets.md).
    if app.secrets_page.is_some() {
        let build = super::secrets_view::secrets_build(app, area.width, area.height);
        return built_caret_seat(&build.lines, build.cursor, area);
    }
    // The `/mcp` manager seats on its `❯` too — except its auth page,
    // whose field — the `URL >` paste field, or the client form's focused
    // one — seats the caret at the typed text's end, on the field's row
    // **found** in the page the paint builds (`view_prompt_row`'s rule): the
    // notes around the field wrap with the width, so a row counted up from
    // the region's bottom landed under the field on a narrow terminal. See
    // `docs/extensions/mcp.md`.
    if let Some(menu) = &app.mcp_menu {
        let lines = super::mcp_view::mcp_view_lines(app, area.width);
        // A failed sign-in's page has no field, nor has a lookup's: the
        // hidden cursor seats as on any page without a marker.
        if menu.page == crate::app::McpPage::Auth && menu.auth.failed.is_none() && !menu.auth.lookup
        {
            // The field taking keys: the client form's focused one, at the
            // column its builder reports, else the `URL >` paste field.
            let (prompt, x) = match &menu.auth.client {
                Some(form) => super::mcp_view::client_caret(form, area.width),
                None => {
                    let prompt = super::theme::MCP_AUTH_PROMPT;
                    let shown = super::mcp_view::shown_redirect(&menu.auth.input, area.width);
                    (prompt, cols(MODEL_INDENT) + cols(prompt) + cols(shown))
                }
            };
            let x = area.x + (x.min(usize::from(area.width.saturating_sub(1))) as u16);
            let rows = u16::try_from(lines.len()).unwrap_or(u16::MAX);
            let [_, body] = view_split(area, rows);
            let field = super::model_view::view_row_of(&lines, prompt).unwrap_or(0);
            let row = anchored_view_row(rows, body, field);
            return (x, view_cursor_y(area, body, row));
        }
        return menu_marker_seat(&lines, area);
    }
    // The `/plugins` page: the caret at the end of its search line or in its
    // add page's field, at the seat the builder reports; on a detail page,
    // the hidden cursor on the highlighted `❯` (docs/extensions/plugins.md).
    if app.plugins_menu.is_some() {
        let build = super::plugins_view::plugins_build(app, area.width, area.height);
        let Some((col, row)) = build.cursor else {
            return menu_marker_seat(&build.lines, area);
        };
        let rows = u16::try_from(build.lines.len()).unwrap_or(u16::MAX);
        let [_, body] = view_split(area, rows);
        let x = area.x + col.min(area.width.saturating_sub(1));
        let row = anchored_view_row(rows, body, u16::try_from(row).unwrap_or(u16::MAX));
        return (x, view_cursor_y(area, body, row));
    }
    // The ↓ background manager: the hidden cursor on its list's highlighted
    // `❯`, or just past the hint of a shell's details
    // (docs/tools/background.md).
    if app.background_view.is_some() {
        let lines = background_view_lines(app, area.width, area.height);
        return menu_marker_seat(&lines, area);
    }
    // The inline `/login` flow parks the cursor at the end of its active `❯`
    // line — a list's filter, the masked key field, a server's address — or,
    // on a question or a wait, where the hidden caret rests; again inside its
    // own frame, below the strip, shifted by the anchor.
    if let Some(onboarding) = &app.key_onboarding {
        // Built once and read twice — the page's height *and* the row its `❯`
        // landed on. The key step's field has no fixed row any more (the
        // provider's description block above it is as tall as the terminal is
        // narrow), so the seat is found in the very page the paint builds
        // rather than counted alongside it (`view_prompt_row`).
        let lines = super::login_view::key_onboarding_lines(onboarding, area.width, area.height);
        let prompt = super::model_view::view_prompt_row(&lines);
        let (query_cols, row) = match onboarding.step {
            // Questions, not fields: the (hidden — see `cursor_visible`)
            // caret sits on the highlighted answer, every menu's rule.
            KeyStep::Method | KeyStep::SigninMethod | KeyStep::ConfirmLogout { .. } => {
                return menu_marker_seat(&lines, area);
            }
            // The device page has no field at all; the caret parks at the
            // frame's top, off the code and out of the way of the countdown's
            // redraws.
            KeyStep::Device => (0, DEVICE_CURSOR_ROW),
            // The mask glyphs the field shows sit after the prompt.
            KeyStep::Key => (
                cols(&super::login_view::masked(
                    &onboarding.key_input,
                    area.width,
                )),
                prompt.unwrap_or(DEVICE_CURSOR_ROW),
            ),
            // After what the search line shows: a long query scrolls there.
            KeyStep::Subscription | KeyStep::Provider | KeyStep::Local | KeyStep::Logout => {
                let shown = super::model_view::visible_query(&onboarding.query, area.width);
                (cols(shown), prompt.unwrap_or(DEVICE_CURSOR_ROW))
            }
            // After what the field shows: the address as typed, or the
            // token's mask.
            KeyStep::Server => {
                let typed = onboarding.server.as_ref().map_or(0, |page| {
                    if page.asks_for_token() {
                        cols(&super::login_view::masked(&page.token, area.width))
                    } else {
                        cols(super::model_view::visible_query(&page.address, area.width))
                    }
                });
                (typed, prompt.unwrap_or(DEVICE_CURSOR_ROW))
            }
        };
        let rows = u16::try_from(lines.len()).unwrap_or(u16::MAX);
        let [_, body] = view_split(area, rows);
        let x = cols(MODEL_INDENT) + cols(MODEL_PROMPT) + query_cols;
        let x = area.x + (x.min(usize::from(area.width.saturating_sub(1))) as u16);
        let row = anchored_view_row(rows, body, row);
        return (x, view_cursor_y(area, body, row));
    }
    // Laid out exactly as render_live lays the box out — the streaming strip
    // and queued rows above, the band and footer below — so the cursor sits on
    // the prompt row even mid-turn (codex keeps the composer focused while a
    // task runs: typing edits the draft, Enter queues it).
    let band = band_rows(app, area.width);
    let footer = footer_rows(app, band);
    // The same fit `render_live_with_preview` lays the box out with, off the
    // same region rect — the two must agree or the caret leaves the prompt.
    let preview = fitted_preview_rows(app, area.width, area.height);
    let has_status = strip_has_status(app);
    let toast = toast_rows(app);
    let hang = hang_rows(app, area.width);
    // While a Ctrl+R search is open the hardware cursor tracks the end of the
    // *footer query*, not the textarea preview — the shell reverse-i-search
    // feel (codex's history_search_cursor_pos), clamped inside the row.
    let agent_rows = agent_list_rows(app);
    if let Some(search) = &app.history_search {
        let [_, _, _, footer_area, _] = live_layout(
            area,
            has_status,
            preview,
            hang,
            queued_rows(app, area.width),
            toast,
            band,
            footer,
            agent_rows,
        );
        if footer_area.height > 0 && footer_area.width > 0 {
            let query = super::footer::shown_search(search, footer_area.width);
            let x = (cols(FOOTER_INDENT) + cols(SEARCH_PROMPT) + cols(query))
                .min(usize::from(footer_area.width.saturating_sub(1))) as u16;
            return (footer_area.x.saturating_add(x), footer_area.y);
        }
    }
    let bx = input_box(
        area,
        app.composer(),
        has_status,
        preview,
        hang,
        queued_rows(app, area.width),
        toast,
        band,
        footer,
        agent_rows,
    );
    // The frame can collapse below its two rules (a tall strip/queue on a
    // short terminal): `Rect::inner` then returns `Rect::ZERO`, whose origin
    // says nothing about where the box is. Park the cursor on the region's
    // last row instead of teleporting it to the screen's top-left, over the
    // scrollback.
    if bx.text.height == 0 || bx.text.width == 0 {
        let x = area.x + BULLET_WIDTH.min(area.width.saturating_sub(1));
        let y = area.y + area.height.saturating_sub(1);
        return (x, y);
    }
    // A window too narrow for the prompt, a wide character and the caret's own
    // column holds the caret at its edge, as every field above does.
    let row = bx.cursor_row.saturating_sub(bx.scroll) as u16;
    let col = usize::from(BULLET_WIDTH) + bx.cursor_col;
    let x = bx.text.x + col.min(usize::from(bx.text.width.saturating_sub(1))) as u16;
    (x, bx.text.y + row)
}
