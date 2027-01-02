//! Painting the live region: the streaming strip above the input box, the box
//! itself, and the band below it.
//!
//! Every commit clears and repaints this region inside one synchronized frame,
//! so no flushed state ever lacks the box (`docs/architecture/flicker.md`). The strip's
//! preview shows a running tool's whole cell — the parallel batch in
//! `docs/tools/parallel-tools.md`, a streaming command's tail in
//! `docs/tools/tool-streaming.md`.

use super::agent::agent_view_cell_lines;
use super::assistant::expand_code_tabs;
use super::file_cell::draft_cell_lines;
use super::layout::{
    content_preview_rows, fit_preview_rows, held_gap_rows, held_preview_rows, input_box,
    key_onboarding_rows, live_layout, model_picker_rows, strip_other_rows, view_split,
};
use super::prompt_cell::{loading_prompt_line, under_way_line};
use super::reasoning::live_reasoning_lines;
use super::theme::*;
use super::tool::{
    ctrl_b_hint, is_command_tool, live_tool_lines, quiet_command_lines, running_command_lines,
    shell_running_line,
};
use super::wrap::{cols, spans_cols, truncate_cols};
use super::*;

/// The composer's top-rule label — ` {text} ` — clipped to what the rule can
/// spare, or `None` when it can spare nothing. `text` is the agent session
/// view's description of its agent (`docs/agents/agent-tool.md`), or the main
/// conversation's title (`docs/screen/thread-title.md`).
///
/// The label is right-aligned *inside* the rule, and ratatui skids an
/// over-wide right-aligned line off its **left** end rather than cutting its
/// right: a wordy description therefore ate the whole frame and lost its own
/// head, reading as a stray sentence with a `─` after it. So the budget is
/// spent here instead — at most `width / AGENT_VIEW_LABEL_DIVISOR` columns
/// for the label, its two padding spaces and the [`AGENT_VIEW_RULE_TAIL`]
/// included, the text cut with [`TOOL_HEADER_ELLIPSIS`] — which keeps the
/// *head* and always leaves the rest reading as a rule. A cut that lands on
/// a space drops it, so the mark follows the word: `World chess…`, never
/// `World chess …`.
///
/// `None` once the budget cannot hold the mark **and** one real character
/// beside it: a lone ` … ─` names nothing, so a rule that narrow keeps its
/// frame rather than spending it on punctuation — and so does a cut that
/// leaves only space. A text that *fits* still rides there — the mark is
/// what needs the room, and nothing is cut.
pub(super) fn composer_rule_label(text: &str, width: u16) -> Option<String> {
    let chrome = cols(" ") * 2 + cols(AGENT_VIEW_RULE_TAIL);
    let budget = (usize::from(width) / AGENT_VIEW_LABEL_DIVISOR).saturating_sub(chrome);
    if cols(text) <= budget {
        return (budget > 0).then(|| format!(" {text} "));
    }
    let room = budget.saturating_sub(cols(TOOL_HEADER_ELLIPSIS));
    let head = truncate_cols(text, room);
    let head = head.trim_end();
    (!head.is_empty()).then(|| format!(" {head}{TOOL_HEADER_ELLIPSIS} "))
}

/// One wrapped input row — the bytes `range` of the draft `text` — as spans,
/// its tabs drawn, the parts inside `highlights` styled with
/// [`SEARCH_HIGHLIGHT`] — the Ctrl+R match preview (codex highlights its
/// textarea the same way). `highlights` are sorted, non-overlapping byte
/// ranges into that same text ([`App::search_highlight_ranges`]). With no
/// highlights the row comes back as one plain span.
fn highlight_row_spans(
    text: &str,
    range: &Range<usize>,
    highlights: &[Range<usize>],
) -> Vec<Span<'static>> {
    let drawn = |part: Range<usize>| expand_code_tabs(&text[part]).into_owned();
    if highlights.is_empty() {
        return vec![Span::raw(drawn(range.clone()))];
    }
    let style = Style::new().add_modifier(SEARCH_HIGHLIGHT);
    let mut spans = Vec::new();
    let mut pos = range.start;
    for h in highlights {
        // This row's slice of the highlight (a match can span wrapped rows).
        let start = h.start.clamp(pos, range.end);
        let end = h.end.clamp(pos, range.end);
        if start >= end {
            continue;
        }
        if start > pos {
            spans.push(Span::raw(drawn(pos..start)));
        }
        spans.push(Span::styled(drawn(start..end), style));
        pos = end;
    }
    if pos < range.end {
        spans.push(Span::raw(drawn(pos..range.end)));
    }
    spans
}

/// Render the bottom live region into `buf`. While a reply streams, the strip's
/// top row previews the in-progress line and the row below it is a blank gap, so
/// the reply never touches the rule-framed, **growing** input box; idle, the
/// strip collapses and the box sits at the top of the region. The input wraps
/// across as many rows as `area` allows; the prompt marks its first line and
/// continuation lines are indented to align under it. When the input is taller
/// than the box, it scrolls internally to keep the **cursor's wrapped row** in
/// view ([`TextArea::scroll`]).
pub fn render_live(area: Rect, buf: &mut Buffer, app: &App) {
    render_live_with_preview(area, buf, app, None);
}

/// The streaming strip's preview line(s) for `app` at `width` — exactly what the
/// preview slot draws, and whose count is [`preview_rows`] (they must agree, so
/// the box and cursor sit right). A running backend tool previews its **whole**
/// collapsed cell (the wrapped `● name(args)` header + its `⎿ Running…` row) so a
/// long command isn't clipped and the running state shows (req 2); a running `!`
/// shell command previews one `⎿ Running… (Ns)` row (its elapsed rides here since
/// the status line is hidden); a streaming reply previews its last line — or the
/// whole forming table (docs/rendering/table-streaming.md) — `stream_preview` is the
/// boundary's cheap render of it ([`StreamRender::preview`], falling back to
/// re-rendering the last line from the buffer when absent, for unit tests).
/// An **open thinking phase** previews its live block — the blinking
/// `● Thinking…` header over the tail of the chain-of-thought
/// (`docs/rendering/thinking-stream.md`) — after the agent/tool branches (what is
/// genuinely executing is what the user waits on) and before the reply's,
/// which cannot be streaming while the model is still thinking; an open
/// collapsed group's cell outranks it, so a thought between two reads opens
/// no block at all (`docs/tools/tool-groups.md` *Thoughts*).
/// Empty when there is nothing to preview (the pre-stream pause, a reply that
/// is only whitespace so far, idle).
///
/// `rows` is the slot the caller reserved ([`fitted_preview_rows`], or the
/// unclamped [`preview_rows`] where nothing squeezes it): the walk builds what
/// the content wants and this **trims to it**, so the drawn rows can never
/// outrun the reserved ones. Which end survives is what the preview is *of* —
/// a reply's frontier tail-follows (its newest rows are the ones still
/// arriving, `StreamRender::preview`'s own rule), while a queue of live cells
/// or a thinking block keeps its head (the running call, the `● Thinking…`
/// header — the rows that say what is happening).
///
/// Content shorter than the rows held open for it ([`held_preview_rows`])
/// stands on their first ones, the blank rest between it and the status line:
/// where the next cell lands (`docs/architecture/slow-stream.md`).
pub(super) fn preview_lines(
    app: &App,
    width: u16,
    stream_preview: Option<&[Line<'static>]>,
    rows: u16,
) -> Vec<Line<'static>> {
    let mut lines = content_preview_lines(app, width, stream_preview, usize::from(rows));
    let held = usize::from(rows.min(held_preview_rows(app)));
    if lines.len() < held {
        lines.resize(held, Line::default());
    }
    lines
}

/// [`preview_lines`]' content, trimmed to `rows`.
fn content_preview_lines(
    app: &App,
    width: u16,
    stream_preview: Option<&[Line<'static>]>,
    rows: usize,
) -> Vec<Line<'static>> {
    // Live cells keep their head: the running call, the `● Thinking…`
    // header — the rows that say what is happening.
    if let Some(cells) = live_cell_lines(app, width) {
        return trim_preview(cells.to_vec(), rows, false);
    }
    // A reply's frontier tail-follows: its newest rows are the ones still
    // arriving. The boundary's own render of it, when it has one — the
    // viewed agent's inside its session view, fed the same way since its
    // commits go through the same kind of `StreamRender`
    // (`docs/agents/agent-view-streaming.md`).
    if let Some(lines) = stream_preview {
        return trim_preview(lines.to_vec(), rows, true);
    }
    trim_preview(
        app.preview_text()
            .map(|text| {
                message_lines(Role::Assistant, text, width)
                    .pop()
                    .unwrap_or_default()
            })
            .into_iter()
            .collect(),
        rows,
        true,
    )
}

/// The strip's preview when it is **live cells** rather than a reply's
/// frontier — `None` when nothing live is on screen (the reply streams, or
/// the strip previews nothing):
///
/// - an agent session view's own — the viewed agent's queue, the `write` it
///   is generating, its open thinking phase
///   ([`agent_view_cell_lines`](super::agent::agent_view_cell_lines));
/// - a live agent group or tool queue ([`preview_tool_lines`]);
/// - a `write` the model is still generating, its file streaming into the
///   cell (docs/tools/write-streaming.md) — before any batch exists, so it never
///   meets the queue above, and after the backend closed any thinking phase,
///   so it never meets the block below; under the open collapsed group,
///   which a scratchpad write streams into instead of a cell of its own
///   (docs/tools/tool-groups.md *Scratchpad edits*);
/// - the open collapsed group's cell, alone: between rounds — the reads
///   resolved, the model writing its next call — it stays up, its bullet
///   still blinking, and it holds the slot through a thought too, which
///   opens no block while the group is up (docs/tools/tool-groups.md *Thoughts*);
/// - an open thinking phase's live block (docs/rendering/thinking-stream.md);
/// - one row for an MCP prompt still being fetched
///   (docs/extensions/mcp-prompts.md), or for a recap being written
///   (docs/slash-commands/recap.md);
/// - one row for a `/cd` whose directory is slow to answer
///   (docs/sessions/cd.md), in whichever view it was sent from: a session
///   that can move has nothing else live.
///
/// The one walk `preview_rows` sizes by and [`preview_lines`] draws, **built
/// once a frame** ([`frame_memo`](super::frame_memo)): a frame asks for the
/// count some seven times before it paints, and each used to build the cells
/// to count them.
pub(super) fn live_cell_lines(app: &App, width: u16) -> super::frame_memo::Cells {
    super::frame_memo::live_cells(width, || {
        build_live_cells(app, width).or_else(|| changing_directory_lines(app, width))
    })
}

/// The row of a `/cd` whose directory is slow to answer, with the key that
/// stops it.
fn changing_directory_lines(app: &App, width: u16) -> Option<Vec<Line<'static>>> {
    app.cd_is_slow().then(|| {
        vec![under_way_line(
            CD_LIVE,
            Some(STATUS_INTERRUPT_HINT),
            app.blink(),
            width,
        )]
    })
}

/// [`live_cell_lines`]' build — the precedence the strip renders by.
fn build_live_cells(app: &App, width: u16) -> Option<Vec<Line<'static>>> {
    if let Some(run) = app.viewed_agent() {
        return agent_view_cell_lines(run, app.blink(), width, app.path_display());
    }
    if app.agent_group().is_some() || !app.tool_queue().is_empty() {
        return Some(preview_tool_lines(app, width));
    }
    if strip_drafts(app).next().is_some() {
        return Some(drafting_lines(app, width));
    }
    let group = open_group_lines(app, width);
    if !group.is_empty() {
        return Some(group);
    }
    if let Some(server) = app.loading_prompt() {
        return Some(vec![loading_prompt_line(server, app.blink(), width)]);
    }
    if let Some(elapsed) = app.recap_elapsed() {
        let clock = format_elapsed(elapsed.as_secs());
        return Some(vec![under_way_line(
            RECAP_LIVE,
            Some(&clock),
            app.blink(),
            width,
        )]);
    }
    strip_thought(app).map(|thought| live_reasoning_lines(thought, app.blink(), width))
}

/// A short phase settles directly. Only its live indicators wait, so Ctrl+O,
/// the token tally and the reply all advance immediately.
fn thinking_ready(app: &App) -> bool {
    app.settings().verbose
        || app
            .status()
            .and_then(|status| status.thinking)
            .is_some_and(|elapsed| elapsed >= REASONING_PREVIEW_DELAY)
}

/// A group holds the preview through a thought. A hidden block must leave
/// the group's frozen rows alone even when the strip overflows.
pub(super) fn strip_thought(app: &App) -> Option<&crate::app::LiveThought> {
    app.live_thought()
        .filter(|_| app.tool_group_range().is_none() && thinking_ready(app))
}

/// In the compact strip a write can still join the scratchpad group until
/// its path closes. Keep that draft out of both the paint and the scrollback
/// signature. Verbose cells and the agent view show every draft immediately.
pub(super) fn strip_drafts(app: &App) -> impl Iterator<Item = &crate::app::ToolDraft> {
    let agent = app.viewed_agent();
    let drafts = agent.map_or_else(|| app.tool_drafts(), |run| run.drafts());
    let immediate = agent.is_some() || app.settings().verbose;
    drafts
        .previews()
        .filter(move |draft| immediate || !draft.path_pending())
}

/// Scratchpad writes stream into the group. Only the other visible drafts
/// need their own cells and separators (docs/tools/tool-groups.md).
pub(super) fn drafting_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    let mut lines = open_group_lines(app, width);
    for draft in strip_drafts(app).filter(|draft| !app.is_group_draft(draft)) {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.extend(draft_cell_lines(
            draft,
            None,
            Some(app.blink()),
            width,
            app.path_display(),
            false,
        ));
    }
    lines
}

/// The open collapsed group's live cell in the strip — empty when no group is
/// open (or **Verbose output** is on). The one call [`preview_lines`] and
/// `preview_rows` share for the branches the group shows in alone, so the
/// rows reserved and the rows drawn agree (`docs/tools/tool-groups.md`).
pub(super) fn open_group_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    super::tool_group::live_group_lines(app, width, Some(app.blink()), true)
}

/// Trim built preview rows to the `rows` the strip reserved — from the front
/// when the newest rows are the point (`tail`), off the end otherwise. A no-op
/// while the slot is big enough, which is every terminal that isn't cramped.
fn trim_preview(mut lines: Vec<Line<'static>>, rows: usize, tail: bool) -> Vec<Line<'static>> {
    if lines.len() > rows {
        if tail {
            lines.drain(..lines.len() - rows);
        } else {
            lines.truncate(rows);
        }
    }
    lines
}

/// One live call's strip rows: a `!` shell run's single `⎿ Running… (Ns)`
/// row, a running backend command tool (`bash`) **tailing its streamed
/// output** (`running_command_lines` — the header + last lines + a
/// `+N lines (Ns · wait …)` clock row, or `⎿ Running… (Ns · wait …)`
/// before any output, `docs/tools/tool-streaming.md`), else the plain live
/// cell whose running bullet pulses (`docs/rendering/tool-pulse.md`).
///
/// The one renderer for a live cell, shared by the main strip
/// ([`preview_tool_lines`]) and the **agent session view's**
/// ([`super::agent::agent_view_cell_lines`]) — a subagent's running
/// command tails its output exactly like the main turn's, which a second
/// thinner copy of this walk did not (`docs/agents/agent-view-streaming.md`).
/// `clock` is the **running command's own** runtime — what every `(Ns)`
/// here shows: the main strip's boundary-injected [`App::command_elapsed`],
/// the agent view's [`AgentRun::command_elapsed`](crate::agents::AgentRun::command_elapsed)
/// — never the turn's or the agent's elapsed, which the status line counts.
/// `None` until a frame has read it, as in most unit tests. `live` is that
/// session's running call's live rows and when each last
/// changed ([`App::live_tail`], [`AgentRun::live_tail`](crate::agents::AgentRun::live_tail)),
/// which the command tail's window follows (`docs/tools/tool-streaming.md`)
/// once it has opened ([`tail_is_open`]).
///
/// `draft` is the call's adopted draft when it is a previewed call the
/// round streamed (`docs/tools/write-streaming.md`): a queued `Write` keeps the
/// head of the file it streamed under its `Waiting…`/`Running…` corner
/// instead of the bare row, so the cell does not collapse and grow back when
/// it resolves.
pub(super) fn live_call_lines(
    tool: &ToolCall,
    draft: Option<&crate::app::ToolDraft>,
    live: &LiveTail,
    clock: Option<Duration>,
    pulse: Duration,
    width: u16,
    paths: &PathDisplay,
) -> Vec<Line<'static>> {
    let elapsed = clock.unwrap_or(Duration::ZERO);
    if let Some(draft) = draft
        && matches!(tool.status, ToolStatus::Waiting | ToolStatus::Running)
    {
        return draft_cell_lines(draft, Some(tool), Some(pulse), width, paths, false);
    }
    if tool.shell && tool.status == ToolStatus::Running {
        return vec![shell_running_line(elapsed)];
    }
    if is_command_tool(tool) && tool.status == ToolStatus::Running {
        return if tail_is_open(live, clock) {
            running_command_lines(tool, live, elapsed, pulse, width, paths)
        } else {
            quiet_command_lines(tool, elapsed, pulse, width, paths)
        };
    }
    if tool.status == ToolStatus::Running
        && tool
            .name
            .eq_ignore_ascii_case(crate::llm::imagegen::IMAGEGEN_TOOL_NAME)
    {
        return super::tool::imagegen_running_lines(tool, elapsed, pulse, width, paths);
    }
    live_tool_lines(tool, width, pulse, paths)
}

/// Whether a running command shows the tail of its output yet: once the
/// output has been coming for [`TOOL_TAIL_DELAY`] on the command's own
/// `clock`, so one that prints as it exits settles from its `⎿ Running…` row
/// (`docs/tools/tool-streaming.md` *The tail waits out a burst*). With no
/// clock there is nothing to wait on.
fn tail_is_open(live: &LiveTail, clock: Option<Duration>) -> bool {
    match (live.began(), clock) {
        (Some(began), Some(now)) => now.saturating_sub(began) >= TOOL_TAIL_DELAY,
        _ => true,
    }
}

/// The live tool queue rendered as preview rows: each call's collapsed cell,
/// blank-line-separated so a **parallel batch** reads like the committed
/// scrollback (the running call live, each not-yet-started sibling a dim
/// `⎿ Waiting…` cell — `docs/tools/parallel-tools.md`). A running backend `bash` cell
/// that has streamed output **tails** it — the header + last lines + a
/// `+N lines (Ns · wait …)` clock row (`running_command_lines`; the mock,
/// `docs/tools/tool-streaming.md`) — before any output arrives it is the
/// `⎿ Running… (Ns · wait …)` row, the same clock on the corner row. A
/// lone `!` shell run collapses to its single
/// `⎿ Running… (Ns)` row (the elapsed rides the preview since a shell turn hides
/// the status line); the shell is never batched, so it is always the only call.
/// Shared by [`preview_lines`] (drawn) and [`preview_rows`] (sized) so the two
/// agree by construction (the strip's `debug_assert`).
pub(super) fn preview_tool_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    // The `(Ns)` a running command shows is the command's **own** runtime —
    // the boundary's per-command clock (`App::command_elapsed`, started at
    // the call's `ToolStart` / the `!` shell's launch), never the turn's
    // `elapsed` the status line counts: a `bash` call that started a minute
    // into a turn used to open on `+N lines (60s)`, the status indicator's
    // number copied under a cell that had just begun
    // (docs/tools/tool-streaming.md). Never masked — `background_hint_elapsed` is
    // the Ctrl+B hint's *gate*, blanked under a picker that keeps this strip
    // on screen. `None` until the first injection (the boundary injects
    // before every draw; a unit test may not).
    let clock = app.command_elapsed();
    // The shared animation phase every running bullet in this strip blinks
    // against (`docs/rendering/tool-pulse.md`) — distinct from `clock`, which is a
    // measurement and is displayed.
    let pulse = app.blink();
    let mut lines = Vec::new();
    // The round's live agent group leads the strip — its blue tree cell over
    // any ordinary tool cells of a mixed round (docs/agents/agent-tool.md).
    lines.extend(live_agent_group_lines(app, width));
    // Under Verbose output a batch whose calls are ALL MCP collapses to one
    // aggregated `● Calling {servers} {n} times…` cell (`docs/extensions/mcp.md`); a
    // mixed batch keeps the ordinary per-cell strip below. In the default view
    // the calls are the open group's, whose cell below counts them and names
    // each on its row (docs/tools/tool-groups.md *MCP calls*). `preview_rows` sizes
    // from this same walk, so the count and the paint agree.
    if lines.is_empty()
        && let Some(batch) = super::tool::mcp_batch_lines(app, Some(pulse), width)
    {
        return batch;
    }
    // The open collapsed group (docs/tools/tool-groups.md): the members it holds and
    // the ones leading the queue are one live cell; the queue's other calls
    // keep cells of their own below it.
    let group = super::tool_group::live_group_lines(app, width, Some(pulse), true);
    let grouped = if group.is_empty() {
        0
    } else {
        crate::app::leading_group_calls(app.tool_queue(), app.path_display()).count()
    };
    if !group.is_empty() {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.extend(group);
        // A grouped call's cell is the group's, so its hint rides that cell.
        if let Some(front) = app.tool_queue().front().filter(|_| grouped > 0) {
            append_ctrl_b_hint(app, front, lines.last_mut(), width);
        }
    }
    // Each queued previewed call owns the next adopted draft, in queue order
    // (docs/tools/write-streaming.md) — the group's own included: a scratchpad
    // write it counts took its draft along.
    let mut drafts = app.tool_drafts().queued();
    for tool in app.tool_queue().iter().take(grouped) {
        if crate::app::previewed_display(&tool.name) {
            drafts.next();
        }
    }
    for tool in app.tool_queue().iter().skip(grouped) {
        if !lines.is_empty() {
            lines.push(Line::default()); // blank row between batch cells
        }
        let draft = crate::app::previewed_display(&tool.name)
            .then(|| drafts.next())
            .flatten();
        lines.extend(live_call_lines(
            tool,
            draft,
            app.live_tail(),
            clock,
            pulse,
            width,
            app.path_display(),
        ));
        append_ctrl_b_hint(app, tool, lines.last_mut(), width);
    }
    lines
}

/// Show Ctrl+B on an existing live row or not at all. A draw can reach the
/// hint's delay just before the command resolves (`sleep 3`); adding a row
/// there would move the composer for a single frame. The key works even when
/// the hint is delayed, masked by a picker, or too wide (docs/tools/background.md).
fn append_ctrl_b_hint(app: &App, tool: &ToolCall, row: Option<&mut Line<'static>>, width: u16) {
    if tool.status == ToolStatus::Running
        && let Some(hint) = ctrl_b_hint(tool)
        && app
            .background_hint_elapsed()
            .is_some_and(|elapsed| elapsed >= TOOL_BACKGROUND_HINT_DELAY)
        && let Some(row) = row
        && spans_cols(&row.spans) + 1 + cols(hint) <= usize::from(width)
    {
        row.push_span(Span::styled(format!(" {hint}"), tool_dim_color()));
    }
}

/// The previewed calls a round is still generating — a `write` streaming
/// into its cell (`docs/tools/write-streaming.md`) — blank-separated like a batch.
/// The one builder for the main strip ([`preview_lines`], sized by
/// `preview_rows` through the same walk) and the agent session view's
/// ([`super::agent::agent_view_cell_lines`]), so a subagent's file
/// streams exactly as the main turn's does.
pub(super) fn draft_preview_lines(
    drafts: &crate::app::ToolDrafts,
    pulse: Duration,
    width: u16,
    paths: &PathDisplay,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for draft in drafts.previews() {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.extend(draft_cell_lines(
            draft,
            None,
            Some(pulse),
            width,
            paths,
            false,
        ));
    }
    lines
}

/// Every row of the streaming strip for `app` at `width`, in paint order:
/// the preview slot and its trailing gap, the status line with its hanging
/// rows — the task checklist, else the spinner tip (`docs/screen/tips.md`) — and its
/// trailing gap, the queued messages, and the toast on the last row. Exactly
/// `strip_rows(has_status, preview_n, hang_rows) + queued_rows + toast_rows`
/// lines, so the rows `live_height` / `live_layout` reserve and the rows this
/// draws agree by construction.
///
/// `preview_n` is the preview slot's size — `render_live` passes the content's
/// **full ask**, so a squeezed region's strip is taller than its rect and the
/// bottom anchor drops the head (which `ui::view_flow`'s strip branch
/// commits to scrollback instead — `docs/architecture/strip-flow.md`); `render_strip_above` passes the
/// rows its own split left, where nothing flows and the list fits exactly.
pub(super) fn strip_lines(
    app: &App,
    width: u16,
    stream_preview: Option<&[Line<'static>]>,
    preview_n: u16,
) -> Vec<Line<'static>> {
    let mut lines = preview_lines(app, width, stream_preview, preview_n);
    // The blank gap under the preview, so the reply/cell never touches the
    // status line below it — or that gap alone, over a slot with nothing in
    // it (docs/architecture/slow-stream.md).
    let gap = if lines.is_empty() {
        held_gap_rows(app, width)
    } else {
        GAP_ROWS
    };
    lines.resize(lines.len() + usize::from(gap), Line::default());
    // The task checklist directly under the status line (inside the status
    // slot, above its trailing gap — docs/tools/task-tools.md). Built from the same
    // (app, width) as `task_rows` — the checklist's half of `hang_rows` — so
    // the reserved rows and the painted ones agree by construction.
    let tasks = super::tasks::task_lines(app, width);
    let has_status = strip_has_status(app);
    if has_status {
        // The live status line, just above the box while a turn is in flight
        // — suppressed for a `!` shell turn (has_status false), whose elapsed
        // rides the preview above. An agent session view shows the *viewed
        // agent's* synthesized status instead of the main turn's
        // (docs/agents/agent-tool.md). Either opens with the session's chosen
        // spinner style (`/spinner`, docs/screen/spinner.md). A blank row stands
        // in if the status somehow went while `has_status` said otherwise,
        // so the count still matches `strip_rows`' STATUS_ROWS.
        let line = if let Some(run) = app.viewed_agent() {
            // `Compacting…` while its run waits for its summary at its
            // ceiling (docs/context/background-compaction.md *Subagents*).
            Some(styled_status_line(
                &agent_view_status(run),
                run.live_verb(),
                app.spinner(),
                width,
            ))
        } else {
            // While some task is in progress the spinner wears its
            // activeForm instead of the turn's verb (docs/tools/task-tools.md).
            app.status().map(|status| {
                super::status::render_status_line(
                    status,
                    app.live_verb(),
                    app.spinner(),
                    width,
                    thinking_ready(app),
                )
            })
        };
        lines.push(line.unwrap_or_default());
        // The rows hanging off the status line, in `hang_rows`' sum: the
        // lost-connection row first, right under the line whose verb it
        // explains (docs/llm/offline.md); then the checklist's `⎿` rows — Claude
        // Code's live task list (docs/tools/task-tools.md) — or, with no list and
        // no wait, the tip, once the turn has run a few seconds
        // (docs/screen/tips.md).
        lines.extend(super::offline::status_offline_lines(app, width));
        // …then the background compaction's row, while a summary of the
        // conversation is written or held (docs/context/background-compaction.md).
        lines.extend(super::compaction_row::status_compaction_lines(app, width));
        lines.extend(tasks);
        lines.extend(super::tips::status_tip_lines(app, width));
        lines.push(Line::default()); // STATUS_GAP_ROWS
    } else if !tasks.is_empty() {
        // No status line to hang from (the turn is over, or a `!` shell run
        // owns the strip): the standalone block — its count line over the
        // rows — sits at the strip top instead, so a plan with work left
        // stays visible while the user reads and types (docs/tools/task-tools.md).
        lines.extend(tasks);
        lines.push(Line::default());
    } else {
        // The same slot at rest, with no plan left over: what the author has
        // to say or ask (docs/distribution/announcements.md).
        let announcement = super::announcements_view::announcement_lines(app, width);
        if !announcement.is_empty() {
            lines.extend(announcement);
            lines.push(Line::default());
        }
    }
    // The queued messages, styled like sent user messages (❯ bullet, dark
    // background, wrapped), stacked below the status's gap and just above the
    // box's top rule — only while a turn streams (the only time the queue is
    // non-empty). codex's pending-input preview, in our user-message style.
    lines.extend(queued_lines(app, width));
    // The transient toast, on the strip's very last row — directly above the
    // box's top rule, below the status/queue when a turn streams and directly
    // above the box when idle. Self-clears after a few seconds (the expiry is
    // timed at the boundary). See docs/screen/toast.md.
    if toast_rows(app) > 0 {
        lines.push(toast_line(app, width));
    }
    lines
}

/// Paint the streaming strip into `strip`, **bottom-anchored**: a strip whose
/// content outgrew its rows keeps its *last* ones — the newest streamed rows,
/// the `+N lines` footer, the status line — and its head goes to scrollback
/// through `ui::view_flow`'s strip branch rather than nowhere at all
/// (`docs/architecture/strip-flow.md`). A no-op reshuffle while everything fits, which is
/// every terminal with room for the turn.
fn render_strip(
    strip: Rect,
    buf: &mut Buffer,
    app: &App,
    stream_preview: Option<&[Line<'static>]>,
    preview_n: u16,
) {
    super::view_flow::render_framed_tail(
        strip,
        buf,
        strip_lines(app, strip.width, stream_preview, preview_n),
    );
}

/// The preview rows the strip's **content** is built at in the conversation
/// view — the content's full ask ([`preview_rows`]) for the live cells that
/// reach no other buffer until they resolve (a running tool queue, an agent
/// group, a thinking block), so the rows the region cannot paint can flow
/// into scrollback instead of being trimmed away.
///
/// A streaming **reply's** frontier is the exception, and takes the reserved
/// count ([`fitted_preview_rows`]) so it contributes nothing to the flow:
/// `StreamRender` commits every completed line to scrollback as it lands, so
/// the frontier's dropped rows are not lost — they are the rows *about to be*
/// committed — and flowing a frontier that grows on every chunk would re-sign
/// the flow, and purge-rebuild the screen, once per chunk
/// (`docs/architecture/strip-flow.md`). So are the rows **held** open under a
/// cell: they say nothing, so a region without room for them drops them.
pub(super) fn strip_content_preview_rows(app: &App, width: u16, term_height: u16) -> u16 {
    let fitted = fitted_preview_rows(app, width, term_height);
    if strip_preview_is_live_cells(app) {
        content_preview_rows(app, width).max(fitted)
    } else {
        fitted
    }
}

/// Whether the preview slot is showing **live cells** — a running/queued tool
/// call, a live agent group, or an open thinking phase — rather than a
/// streaming reply's frontier. What [`strip_content_preview_rows`] branches
/// on; mirrors [`preview_rows`]' own branch order. An MCP prompt's one loading
/// row is not among them, nor a recap's: gone in a moment, either is squeezed
/// out of a short terminal rather than flowed into its scrollback.
fn strip_preview_is_live_cells(app: &App) -> bool {
    if let Some(run) = app.viewed_agent() {
        return !run.tool_queue.is_empty()
            || run.drafts().previews().next().is_some()
            || run.reasoning().is_some();
    }
    app.agent_group().is_some()
        || !app.tool_queue().is_empty()
        || strip_drafts(app).next().is_some()
        || strip_thought(app).is_some()
        || app.tool_group_range().is_some()
}

/// Whether the strip shows the open collapsed group's cell, whose row names
/// one of its calls after another (`docs/tools/tool-groups.md` *The hint
/// row*).
pub(super) fn group_is_up(app: &App) -> bool {
    app.viewed_agent().is_none() && app.group_hint(true).is_some()
}

/// Whether that row still has a call to step to, which may be as tall as the
/// last one was.
pub(super) fn group_will_step(app: &App) -> bool {
    group_is_up(app) && app.group_hint_step_in(true, app.pulse()).is_some()
}

/// How far the model is into what it is writing for the strip: the reply, an
/// open thought, or the calls whose cells come next, which show nothing until
/// their round is announced. The reading moves with every piece of them, and
/// is 0 while it writes none. A thought under the collapsed group brings the
/// strip nothing, and counts for nothing.
pub(super) fn written_so_far(app: &App) -> u64 {
    let (thought, drafts) = match app.viewed_agent() {
        Some(run) => (run.live_thought(), run.drafts()),
        None => (strip_thought(app), app.tool_drafts()),
    };
    let text =
        app.preview_text().map_or(0, str::len) + thought.map_or(0, |thought| thought.text().len());
    drafts.written() + text as u64
}

/// Whether the running command has begun to print and its tail is still
/// waiting out a burst ([`tail_is_open`]): the rows it opens are a moment
/// away. A command in the collapsed group opens none.
pub(super) fn tail_is_opening(app: &App) -> bool {
    let (queue, live, clock) = match app.viewed_agent() {
        Some(run) => (&run.tool_queue, run.live_tail(), run.command_elapsed),
        None => (app.tool_queue(), app.live_tail(), app.command_elapsed()),
    };
    queue
        .front()
        .is_some_and(|call| call.status == ToolStatus::Running && is_command_tool(call))
        && !tail_is_open(live, clock)
        && !group_is_up(app)
}

/// The rows the strip's content occupies at `preview_n` preview rows —
/// [`strip_lines`]' length, without building it. The cheap early-out the flow
/// check runs on every draw tick: a strip that fits its slice cannot flow, and
/// wrapping every queued message to find that out would cost a build per frame
/// (`docs/architecture/strip-flow.md`).
///
/// An over-estimate at worst, never an under-estimate: for a streaming reply's
/// frontier the caller passes the *reserved* count and the fallback build can
/// come back shorter, so "fits" here always means "fits".
pub(super) fn strip_content_rows(app: &App, width: u16, preview_n: u16) -> u16 {
    super::layout::strip_rows(
        strip_has_status(app),
        preview_n,
        super::layout::hang_rows(app, width),
    )
    .saturating_add(queued_rows(app, width))
    .saturating_add(toast_rows(app))
}

/// The key the strip's scrollback flow is **signed** on
/// (`ui::view_flow`'s `FlowSign::Frozen`, `docs/architecture/strip-flow.md`): what the
/// strip is *of*, with every ticking part left out.
///
/// The strip moves on its own at the turn's 32 ms animation cadence — output
/// streams into the running cell, the elapsed and the token tally advance,
/// the bullet blinks — so signing its rows would purge-rebuild the screen
/// thirty times a second. This hashes only what a **structural** change moves:
/// which conversation is on screen, whether a turn's status line is up, each
/// queued call's name/arguments/status, the live agent group's members,
/// whether a thinking phase is open, and each `write` still being generated
/// — its path and whether it has finished (`docs/tools/write-streaming.md`). A new
/// call, a resolution, a new round or the turn ending re-signs it, and so
/// does a `write` flipping from its tail to its head; a streamed line
/// does not, so the flowed rows freeze where they were committed. (The width
/// and the flowed row count are hashed by the caller, so a resize — and any
/// change to how much overflows — re-signs too.)
pub(super) fn strip_flow_key(app: &App) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    app.agent_view.hash(&mut hasher);
    strip_has_status(app).hash(&mut hasher);
    strip_thought(app).is_some().hash(&mut hasher);
    app.streaming_text().is_some().hash(&mut hasher);
    let queue = app
        .viewed_agent()
        .map_or_else(|| app.tool_queue(), |run| &run.tool_queue);
    queue.len().hash(&mut hasher);
    for call in queue {
        call.name.hash(&mut hasher);
        call.args.hash(&mut hasher);
        // `ToolStatus` is a plain enum with no payload — its debug name is a
        // stable discriminant and needs no `Hash` derive on a public type.
        format!("{:?}", call.status).hash(&mut hasher);
    }
    if let Some(group) = app.agent_group() {
        group.background.hash(&mut hasher);
        group.ids.hash(&mut hasher);
    }
    // The open collapsed group: a read joining it re-signs the strip, a
    // command's output streaming under it does not (docs/tools/tool-groups.md).
    if app.viewed_agent().is_none() {
        app.tool_group_range().hash(&mut hasher);
    }
    // A previewed call is signed on what its cell is *of* — its path or the
    // note waiting for one, and whether it shows the tail it follows while
    // streaming or the head it settles on — never on its rows: a streamed
    // line re-signs nothing, while the flip, which replaces every row, does
    // (docs/tools/write-streaming.md).
    for draft in strip_drafts(app) {
        draft.path().hash(&mut hasher);
        draft.path_pending().hash(&mut hasher);
        draft.finished().hash(&mut hasher);
    }
    hasher.finish()
}

/// Paint the streaming strip above a **composer-replacing** inline view — the
/// `/model` picker, the `/login` flow, the `/settings` menu, the ↓ background
/// manager band. They stand in for the composer only, so what is executing
/// stays on screen above them: the running tool's live cell, the spinner
/// status line, the queued follow-ups, the toast (`docs/llm/llm.md`,
/// `docs/tools/background.md`). `strip` is the top half of [`view_split`], whose
/// bottom half is the view's own frame; `layout::strip_above_rows` reserves
/// exactly these rows.
fn render_strip_above(
    strip: Rect,
    buf: &mut Buffer,
    app: &App,
    stream_preview: Option<&[Line<'static>]>,
) {
    // The strip here is `view_split`'s leftover, so the fit is against the
    // rows it actually got: the view's own frame is pinned and the preview
    // gives way, which is the same order `preview_budget` enforces in the
    // composer's region. Without it a tall forming table clipped the status
    // line off the bottom of its own strip.
    let preview_n = fit_preview_rows(
        strip.height,
        preview_rows(app, strip.width),
        strip_other_rows(app, strip.width),
    );
    debug_assert_eq!(
        usize::from(preview_n),
        preview_lines(app, strip.width, stream_preview, preview_n).len(),
        "preview_rows() must equal the drawn preview_lines()"
    );
    render_strip(strip, buf, app, stream_preview, preview_n);
}

/// [`render_live`], but with the streaming strip's assistant-preview line(s)
/// supplied by the caller (the boundary's cheap [`StreamRender::preview`] —
/// O(one line), or the forming table's rows) instead of re-rendering the whole
/// reply here (which was O(reply) *every animation frame* and starved the
/// status spinner — `docs/rendering/markdown.md`). A `None` `stream_preview` falls back
/// to rendering the last line from the buffer, so unit tests (which don't
/// thread a `StreamRender`) keep their old behaviour; production always passes
/// `Some`, its row count injected via [`App::set_stream_preview_rows`] so
/// [`preview_rows`] sizes the same rows this draws (docs/rendering/table-streaming.md).
pub fn render_live_with_preview(
    area: Rect,
    buf: &mut Buffer,
    app: &App,
    stream_preview: Option<&[Line<'static>]>,
) {
    // The `AskUserQuestion` modal replaces the whole live region — the
    // streaming strip included, since the turn is blocked on the answers.
    // Checked first: the modals queue behind each other, so at most one is
    // ever open. See `docs/tools/ask.md`.
    if app.ask().is_some() {
        render_ask(area, buf, app);
        return;
    }
    // So does what an MCP server asks, whose call waits for it. See
    // `docs/extensions/mcp-elicitation.md`.
    if app.elicit().is_some() {
        render_elicit(area, buf, app);
        return;
    }
    // A pending tool-permission request replaces the whole live region — the
    // streaming strip included, since the turn is blocked on the answer. It
    // wins over every other inline view (it is modal). See
    // `docs/tools/permissions.md`.
    if app.permission().is_some() {
        render_permission(area, buf, app);
        return;
    }
    // The startup review replaces the composer next — only a modal outranks
    // it, the key routing's order (`docs/config/config-review.md`). The strip keeps
    // its rows above it, like every picker's.
    if app.config_review.is_some() {
        let [strip, body] = view_split(
            area,
            u16::try_from(
                super::config_review_view::config_review_lines(app, area.width, area.height).len(),
            )
            .unwrap_or(u16::MAX),
        );
        render_strip_above(strip, buf, app, stream_preview);
        render_config_review(body, buf, app);
        return;
    }
    // The open-elsewhere notice next — the key routing's order again: it
    // owns every key the startup review leaves it (`docs/sessions/session-lock.md`).
    // The strip keeps its rows above it, so a retry's toast shows over it.
    if app.open_elsewhere.is_some() {
        let [strip, body] = view_split(
            area,
            super::open_elsewhere_view::open_elsewhere_rows(app, area.width, area.height),
        );
        render_strip_above(strip, buf, app, stream_preview);
        render_open_elsewhere(body, buf, app);
        return;
    }
    // The inline `/model` picker replaces the **composer** — its own framed
    // body takes the composer's rows plus the band's and the footer's — but
    // never the streaming strip: a running tool's live cell, the status line,
    // the queued messages and the toast keep their rows above it, so opening
    // `/model` mid-turn never hides the turn it was opened beside (the
    // reported bug; the ↓ manager band's rule — `docs/llm/llm.md`,
    // `docs/tools/background.md`). `model_picker_height` reserves the same sum.
    if let Some(picker) = &app.model_picker {
        let [strip, body] = view_split(area, model_picker_rows(picker, area.width, area.height));
        render_strip_above(strip, buf, app, stream_preview);
        render_model_picker(body, buf, picker);
        return;
    }
    // The inline `/login` onboarding flow sits under the same strip.
    if let Some(onboarding) = &app.key_onboarding {
        let [strip, body] = view_split(
            area,
            key_onboarding_rows(onboarding, area.width, area.height),
        );
        render_strip_above(strip, buf, app, stream_preview);
        render_key_onboarding(body, buf, onboarding);
        return;
    }
    // …and so does the inline `/settings` menu. See `docs/config/settings.md`.
    if app.settings_picker.is_some() {
        let [strip, body] = view_split(
            area,
            super::settings_view::settings_rows(app, area.width, area.height),
        );
        render_strip_above(strip, buf, app, stream_preview);
        render_settings(body, buf, app);
        return;
    }
    // …and the inline `/mascot` picker, the `/settings` menu's twin. See
    // `docs/screen/mascot.md`.
    if app.mascot_picker.is_some() {
        let [strip, body] = view_split(
            area,
            super::mascot_view::mascot_menu_rows(app, area.width, area.height),
        );
        render_strip_above(strip, buf, app, stream_preview);
        render_mascot_picker(body, buf, app);
        return;
    }
    // …and the inline `/spinner` picker, the `/mascot` picker's twin — the
    // one picker whose subject is the strip it keeps above itself. See
    // `docs/screen/spinner.md`.
    if app.spinner_picker.is_some() {
        let [strip, body] = view_split(
            area,
            super::spinner_view::spinner_menu_rows(app, area.width, area.height),
        );
        render_strip_above(strip, buf, app, stream_preview);
        render_spinner_picker(body, buf, app);
        return;
    }
    // …and the inline `/theme` picker, codex's theme picker in the family's
    // frame (its preview beside the list on a wide terminal). See
    // `docs/rendering/theme.md`.
    if app.theme_picker.is_some() {
        let [strip, body] = view_split(
            area,
            super::theme_view::theme_menu_rows(app, area.width, area.height),
        );
        render_strip_above(strip, buf, app, stream_preview);
        render_theme_picker(body, buf, app);
        return;
    }
    // …and the inline `/skills` menu, the `/settings` menu's twin (its
    // compact page on a short terminal). See `docs/extensions/skills.md`.
    if app.skills_menu.is_some() {
        let [strip, body] = view_split(
            area,
            super::skills_view::skills_menu_rows(app, area.width, area.height),
        );
        render_strip_above(strip, buf, app, stream_preview);
        render_skills_menu(body, buf, app);
        return;
    }
    // …and the read-only `/hooks` menu — its body is the built line count,
    // the ↓ manager band's rule. See `docs/extensions/hooks-menu.md`.
    if app.hooks_menu.is_some() {
        let body_h = u16::try_from(super::hooks_view::hooks_view_lines(app, area.width).len())
            .unwrap_or(u16::MAX);
        let [strip, body] = view_split(area, body_h);
        render_strip_above(strip, buf, app, stream_preview);
        render_hooks_menu(body, buf, app);
        return;
    }
    // …and the read-only `/donate` page, its sibling — the same built-line
    // body. See `docs/slash-commands/donate.md`.
    if app.donate_picker.is_some() {
        let [strip, body] = view_split(
            area,
            super::donate_view::donate_menu_rows(app, area.width, area.height),
        );
        render_strip_above(strip, buf, app, stream_preview);
        render_donate_picker(body, buf, app);
        return;
    }
    // …and the read-only `/sponsor` page, its twin. See `docs/slash-commands/sponsor.md`.
    if app.sponsor_page.is_some() {
        let [strip, body] = view_split(
            area,
            super::sponsor_view::sponsor_menu_rows(app, area.width, area.height),
        );
        render_strip_above(strip, buf, app, stream_preview);
        render_sponsor_page(body, buf, app);
        return;
    }
    // …and the read-only `/discord` page, the `/sponsor` page's twin. See
    // `docs/slash-commands/discord.md`.
    if app.discord_page.is_some() {
        let [strip, body] = view_split(
            area,
            super::discord_view::discord_menu_rows(app, area.width, area.height),
        );
        render_strip_above(strip, buf, app, stream_preview);
        render_discord_page(body, buf, app);
        return;
    }
    // …and the announcements page, the same built-line body. See
    // `docs/distribution/announcements.md`.
    if app.announcements_page.is_some() {
        let [strip, body] = view_split(
            area,
            super::announcements_view::announcements_page_rows(app, area.width, area.height),
        );
        render_strip_above(strip, buf, app, stream_preview);
        super::announcements_view::render_announcements_page(body, buf, app);
        return;
    }
    // …and the `/secrets` page, the same built-line body — its values
    // masked in the builder. See `docs/slash-commands/secrets.md`.
    if app.secrets_page.is_some() {
        let [strip, body] = view_split(
            area,
            super::secrets_view::secrets_menu_rows(app, area.width, area.height),
        );
        render_strip_above(strip, buf, app, stream_preview);
        render_secrets_picker(body, buf, app);
        return;
    }
    // …and the read-only `/export` page, the `/donate` page's sibling. See
    // `docs/slash-commands/export.md`.
    if app.export_picker.is_some() {
        let [strip, body] = view_split(area, super::export_view::export_menu_rows(app, area.width));
        render_strip_above(strip, buf, app, stream_preview);
        super::export_view::render_export_picker(body, buf, app);
        return;
    }
    // …and the `/archive` confirmation, its sibling. See
    // `docs/sessions/archive.md`.
    if app.archive_confirm.is_some() {
        let [strip, body] = view_split(
            area,
            super::archive_view::archive_menu_rows(app, area.width),
        );
        render_strip_above(strip, buf, app, stream_preview);
        super::archive_view::render_archive_confirm(body, buf, app);
        return;
    }
    if let Some(lines) = super::goal_view::goal_view_lines(app, area.width, area.height) {
        let [strip, body] = view_split(area, u16::try_from(lines.len()).unwrap_or(u16::MAX));
        render_strip_above(strip, buf, app, stream_preview);
        super::view_flow::render_framed_tail(body, buf, lines);
        return;
    }
    // …and the `/worktree` page, the `/export` page's sibling with screens
    // of its own. See `docs/sessions/worktree.md`.
    if app.worktree_page_shown() {
        let [strip, body] = view_split(
            area,
            super::worktree_view::worktree_menu_rows(app, area.width, area.height),
        );
        render_strip_above(strip, buf, app, stream_preview);
        super::worktree_view::render_worktree_page(body, buf, app);
        return;
    }
    // …and the `/effort` slider, whose page is built for the rows it is
    // given. See `docs/slash-commands/effort.md`.
    if app.effort_picker.is_some() {
        let [strip, body] = view_split(
            area,
            super::effort_view::effort_menu_rows(app, area.width, area.height),
        );
        render_strip_above(strip, buf, app, stream_preview);
        super::effort_view::render_effort_picker(body, buf, app);
        return;
    }
    // …and the read-only `/context` page, its sibling too. See
    // `docs/context/context-usage.md`.
    if app.context_usage.is_some() {
        let [strip, body] = view_split(
            area,
            super::context_usage_view::context_usage_menu_rows(app, area.width, area.height),
        );
        render_strip_above(strip, buf, app, stream_preview);
        super::context_usage_view::render_context_usage(body, buf, app);
        return;
    }
    // …and the read-only `/usage` page, its sibling. See `docs/slash-commands/usage.md`.
    if app.usage_page.is_some() {
        let [strip, body] = view_split(
            area,
            super::usage_view::usage_menu_rows(app, area.width, area.height),
        );
        render_strip_above(strip, buf, app, stream_preview);
        super::usage_view::render_usage_page(body, buf, app);
        return;
    }
    // …and the `/mcp` manager, the hooks menu's twin. See `docs/extensions/mcp.md`.
    if app.mcp_menu.is_some() {
        let body_h = u16::try_from(super::mcp_view::mcp_view_lines(app, area.width).len())
            .unwrap_or(u16::MAX);
        let [strip, body] = view_split(area, body_h);
        render_strip_above(strip, buf, app, stream_preview);
        render_mcp_menu(body, buf, app);
        return;
    }
    // …and the `/plugins` page: a search-line picker on its list, the `/mcp`
    // pages' twin on its detail pages. See `docs/extensions/plugins.md`.
    if app.plugins_menu.is_some() {
        let [strip, body] = view_split(
            area,
            super::plugins_view::plugins_menu_rows(app, area.width, area.height),
        );
        render_strip_above(strip, buf, app, stream_preview);
        render_plugins_menu(body, buf, app);
        return;
    }
    // The ↓ background manager band replaces the composer (and the band/footer
    // slots below it) — but **not** the streaming strip: a running tool's live
    // cell, the status line, the queued messages and the toast keep their rows
    // above it, so opening the manager mid-turn never hides what is executing
    // (the user-reported fix). The band is pinned at the bottom with its full
    // height (`Length` wins when the clamped region can't fit both, squeezing
    // the strip first); `background_view_height` reserves the same sum. See
    // `docs/tools/background.md`.
    if app.background_view.is_some() {
        let band_h = u16::try_from(background_view_lines(app, area.width, area.height).len())
            .unwrap_or(u16::MAX);
        let [strip, band] = view_split(area, band_h);
        render_strip_above(strip, buf, app, stream_preview);
        render_background_view(band, buf, app);
        return;
    }
    // The band below the box holds the palette, the shortcuts overview, *or* the
    // `@` file picker (band_rows — mutually exclusive). Queued messages render
    // in the strip *above* the box instead; the session-context footer takes
    // the very last row unless a band displaces it, and the agent roster's
    // rows sit below it (docs/agents/agent-tool.md).
    let band = band_rows(app, area.width);
    let queued = queued_rows(app, area.width);
    let toast = toast_rows(app);
    let footer = footer_rows(app, band);
    let agent_rows = agent_list_rows(app);
    // The preview row + its gap are only reserved when there is something to
    // preview; the pre-stream pause shows status-only (no stray blank line).
    // The status row + its gap are reserved unless this is a `!` shell turn,
    // which hides the spinner status and shows its elapsed in the preview.
    // The preview line(s): a running backend tool's whole cell (wrapped header +
    // `⎿ Running…`), a shell run's `⎿ Running… (Ns)`, or the reply's last line —
    // empty during the pre-stream pause / idle. `preview_rows` is the **single
    // source of truth** the box + cursor geometry size by (`cursor_position`,
    // `main.rs`); the strip layout here uses it too, and the drawn `preview_lines`
    // must match it exactly — same state, same width, so they agree by
    // construction. The `debug_assert` catches any future drift (a desync would
    // reserve one height but paint another, unseating the box/cursor).
    let preview_n = fitted_preview_rows(app, area.width, area.height);
    debug_assert_eq!(
        usize::from(preview_n),
        preview_lines(app, area.width, stream_preview, preview_n).len(),
        "fitted_preview_rows() must equal the drawn preview_lines()"
    );
    let has_status = strip_has_status(app);
    let hang_n = super::layout::hang_rows(app, area.width);
    let [strip, _, band_area, footer_area, agent_area] = live_layout(
        area, has_status, preview_n, hang_n, queued, toast, band, footer, agent_rows,
    );
    // The strip's *content* is built at the preview's full ask, not the rows
    // the region reserved: a squeezed strip then bottom-anchors, keeping its
    // newest rows on screen while its head flows into scrollback frozen
    // (`ui::view_flow`'s strip branch, `docs/architecture/strip-flow.md`). They are the
    // same list when
    // everything fits, which is the ordinary terminal.
    render_strip(
        strip,
        buf,
        app,
        stream_preview,
        strip_content_preview_rows(app, area.width, area.height),
    );

    // The input box: a top/bottom rule framing the wrapped input rows. Its
    // top rule carries a right-aligned label: an agent session view's
    // agent's description (docs/agents/agent-tool.md), the goal editor's
    // label (docs/slash-commands/goal.md), or the main conversation's
    // title (docs/screen/thread-title.md).
    let bx = input_box(
        area,
        app.composer(),
        has_status,
        preview_n,
        hang_n,
        queued,
        toast,
        band,
        footer,
        agent_rows,
    );
    let mut block = Block::new()
        .borders(Borders::TOP | Borders::BOTTOM)
        .border_style(Style::new().fg(border_color()));
    // The title and description can be model-written, so clip to half the
    // rule before it is right-aligned into it: ratatui cuts an over-wide
    // right-aligned title off its LEFT end, which ate the whole frame and
    // lost the head of the description with it.
    let named = match app.viewed_agent() {
        Some(run) => Some(run.description.as_str()),
        None if super::goal_view::editing(app) => Some(GOAL_EDIT_LABEL),
        None => app.thread_title(),
    };
    if let Some(label) = named.and_then(|text| composer_rule_label(text, bx.frame.width)) {
        // The label as a lit chip — the theme's accent under the on-accent
        // ink, its padding spaces inside the fill — with a bare border cell
        // after it, so the rule resumes for one glyph past the text
        // (`── {description} ─`) and the chip reads as set into the frame
        // rather than dangling off its right end.
        block = block.title_top(
            Line::from(vec![
                Span::styled(
                    label,
                    Style::new()
                        .fg(agent_view_label_fg())
                        .bg(agent_view_label_bg()),
                ),
                Span::styled(
                    AGENT_VIEW_RULE_TAIL.to_string(),
                    Style::new().fg(border_color()),
                ),
            ])
            .right_aligned(),
        );
    }
    block.render(bx.frame, buf);

    // While a Ctrl+R search previews a match, the query's occurrences in it
    // light up reversed+bold (codex's textarea highlight); otherwise the rows
    // render as single plain spans.
    let highlights = app.search_highlight_ranges();
    let lines: Vec<Line> = bx
        .rows
        .iter()
        .enumerate()
        .skip(bx.scroll)
        .take(bx.text.height as usize)
        .map(|(i, range)| {
            // The prompt prefixes the real first line; wrapped/continuation lines
            // get a matching-width indent so the text stays aligned under it. In
            // shell mode the absorbed `!` renders back as a red prompt (`! pwd`
            // instead of `❯ pwd` — docs/input/shell-command.md).
            let (prefix, style) = if i != 0 {
                (INDENT, Style::default())
            } else if app.shell_mode {
                (SHELL_BULLET, Style::new().fg(shell_mode_color()))
            } else {
                (PROMPT, Style::new().fg(prompt_color()))
            };
            let mut spans = vec![Span::styled(prefix, style)];
            // The empty box shows the message suggested for it, wrapped as
            // the draft Tab makes of it (docs/input/prompt-suggestion.md).
            if let Some(text) = app.prompt_suggestion() {
                spans.push(Span::styled(
                    text[range.clone()].to_string(),
                    Style::new().fg(prompt_suggestion_color()),
                ));
            } else {
                spans.extend(highlight_row_spans(app.input.text(), range, &highlights));
            }
            Line::from(spans)
        })
        .collect();
    Paragraph::new(lines).render(bx.text, buf);

    // The palette, the shortcuts overview, the file picker, or the skill
    // picker, pinned in the band below the box (at most one is open —
    // band_rows).
    if menu_rows(app, area.width) > 0 {
        Paragraph::new(command_menu_lines(app, band_area.width)).render(band_area, buf);
    } else if shortcuts_rows(app, area.width) > 0 {
        Paragraph::new(super::menu::shortcuts_for_app(
            app,
            band_area.width,
            band_area.height,
        ))
        .render(band_area, buf);
    } else if file_menu_rows(app, area.width) > 0 {
        Paragraph::new(file_menu_lines(app, band_area.width)).render(band_area, buf);
    } else if skill_menu_rows(app, area.width) > 0 {
        Paragraph::new(skill_menu_lines(app, band_area.width)).render(band_area, buf);
    }

    // The session-context footer on the region's last rows — only when no
    // band is open (the band takes its place; see docs/screen/footer.md). An
    // open Ctrl+R search (docs/input/history-search.md), a `!command` shell
    // mode (docs/input/shell-command.md), a primed backtrack
    // (docs/input/backtrack.md), the roster selection's hints
    // (docs/agents/agent-tool.md) or the goal editor's hint take the
    // model row's place. `footer_lines` paints the rows `footer_rows` reserved.
    if footer > 0 {
        Paragraph::new(footer_lines(app, footer_area.width)).render(footer_area, buf);
    }

    // The agent roster below the footer — the persistent `● main` + `◯ …`
    // list while agents exist (docs/agents/agent-tool.md).
    if agent_rows > 0 {
        Paragraph::new(agent_list_lines(app, agent_area.width)).render(agent_area, buf);
    }
}
