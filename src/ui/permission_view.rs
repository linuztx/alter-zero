//! The inline tool-permission prompt: a modal that replaces the whole live
//! region while a tool call waits on the user.
//! See `docs/tools/permissions.md`.
//!
//! One builder ([`permission_lines`]) produces the rows; the renderer paints
//! them and [`permission_height`](super::layout::permission_height) reserves
//! exactly that many, so the two can never drift.

use crate::permission::{
    PermissionKind, PermissionRequest, command_scope, hints, options, question, title,
    why_asked_notice,
};

use super::agent::live_agent_group_lines;
use super::file_cell::numbered_body_lines;
use super::layout::{FieldRows, field_rows};
use super::theme::*;
use super::wrap::{cols, ellipsize, ellipsize_middle, ellipsize_path, truncate_cols, wrap_output};
use super::*;

/// A full-width rule in the input box's border colour — the prompt's frame.
fn rule(width: u16) -> Line<'static> {
    Line::from(Span::styled(
        PERMISSION_RULE.repeat(width as usize),
        Style::new().fg(border_color()),
    ))
}

/// The dim dashed rule that frames a file change's numbered body.
fn body_rule(width: u16) -> Line<'static> {
    Line::from(Span::styled(
        PERMISSION_BODY_RULE.repeat(width as usize),
        Style::new().fg(permission_body_rule_color()),
    ))
}

/// The columns a row of the prompt has past its one-space inset.
fn text_room(width: u16) -> usize {
    (width as usize)
        .saturating_sub(cols(PERMISSION_INDENT))
        .max(1)
}

/// A one-space-inset row of `text` in `color`, cut with a `…` at the width.
fn text_row(text: &str, color: Color, width: u16) -> Line<'static> {
    Line::from(vec![
        Span::raw(PERMISSION_INDENT),
        Span::styled(ellipsize(text, text_room(width)), Style::new().fg(color)),
    ])
}

/// `text` on as many one-space-inset rows as it takes, whole: the file asked
/// about, and the question that names it. Only past
/// [`PERMISSION_OPTION_MAX_ROWS`], a length a file system allows and nobody
/// reads, does `cut` shorten it, keeping both its ends.
fn whole_rows(text: &str, width: u16, cut: fn(&str, usize) -> String) -> Vec<String> {
    let room = text_room(width);
    let mut budget = room * PERMISSION_OPTION_MAX_ROWS;
    loop {
        let rows = wrap_output(&cut(text, budget), room as u16);
        // A row broken at a space holds less than its room.
        if rows.len() <= PERMISSION_OPTION_MAX_ROWS || budget <= room {
            return rows;
        }
        budget -= room;
    }
}

/// The question's rows: one, but for a file's name too long to fit beside it.
fn question_rows(request: &PermissionRequest, width: u16) -> Vec<String> {
    whole_rows(&question(request), width, ellipsize_middle)
}

/// Wrapped `rows` behind the prompt's inset, in `color`.
fn inset_rows(rows: Vec<String>, color: Color) -> impl Iterator<Item = Line<'static>> {
    rows.into_iter().map(move |text| {
        Line::from(vec![
            Span::raw(PERMISSION_INDENT),
            Span::styled(text, Style::new().fg(color)),
        ])
    })
}

/// The title row: the coloured action, plus a dim ` · from the {type} agent`
/// when a subagent raised the request.
fn title_row(request: &PermissionRequest, width: u16) -> Line<'static> {
    let mut spans = vec![
        Span::raw(PERMISSION_INDENT),
        Span::styled(
            title(request.kind).to_string(),
            Style::new()
                .fg(permission_title_color())
                .add_modifier(Modifier::BOLD),
        ),
    ];
    if let Some(agent) = &request.agent {
        let text = format!("{PERMISSION_AGENT_SEPARATOR}{agent}{PERMISSION_AGENT_SUFFIX}");
        let room = (width as usize)
            .saturating_sub(cols(PERMISSION_INDENT) + cols(title(request.kind)))
            .max(1);
        spans.push(Span::styled(
            ellipsize(&text, room),
            Style::new().fg(permission_agent_color()),
        ));
    }
    Line::from(spans)
}

/// One option's rows: `❯ 1. Yes` when highlighted (the whole block in the
/// accent colour), `  1. Yes` otherwise — the label **word-wrapped** to the
/// width. A long remember rule (an exact command's whole text) used to be cut
/// with a `…`, hiding exactly the text being approved; it now wraps like the
/// command body (`wrap_output`, spaces preserved), the continuation rows
/// aligned under the label past the marker and number, only the first row
/// carrying the `❯`.
fn option_rows(index: usize, label: &str, selected: bool, width: u16) -> Vec<Line<'static>> {
    let marker = if selected {
        PERMISSION_MARKER.to_string()
    } else {
        " ".repeat(cols(PERMISSION_MARKER))
    };
    let number = format!("{}. ", index + 1);
    let room = (width as usize)
        .saturating_sub(cols(PERMISSION_INDENT) + cols(PERMISSION_MARKER) + cols(&number))
        .max(1);
    let style = if selected {
        Style::new().fg(permission_selected_color())
    } else {
        Style::default()
    };
    let mut rows = wrap_output(label, room as u16);
    if rows.is_empty() {
        rows.push(String::new());
    }
    // A pathological label (a kilobytes-long exact command) caps with the
    // familiar `…` instead of stacking the option block off the screen bottom
    // — the region clamps to the terminal and paints top-down, so an
    // unbounded wrap would push `3. No` and the hints out of reach.
    if rows.len() > PERMISSION_OPTION_MAX_ROWS {
        rows.truncate(PERMISSION_OPTION_MAX_ROWS);
        let last = rows.last_mut().expect("the cap is nonzero");
        *last = format!("{}…", truncate_cols(last, room.saturating_sub(1)));
    }
    let continuation = " ".repeat(cols(PERMISSION_MARKER) + cols(&number));
    rows.into_iter()
        .enumerate()
        .map(|(i, text)| {
            let lead = if i == 0 {
                format!("{marker}{number}")
            } else {
                continuation.clone()
            };
            Line::from(vec![
                Span::raw(PERMISSION_INDENT),
                Span::styled(lead, style),
                Span::styled(text, style),
            ])
        })
        .collect()
}

/// Per-option wrapped heights at `width` — the seat's map: shared with
/// [`cursor_position`](super::layout::cursor_position) so the `❯` row the
/// renderer paints and the row the cursor rests on can never drift. The
/// selection changes an option's colour, never its height. `project` is the
/// directory an MCP rule's row names ([`options`]).
pub(super) fn option_heights(
    request: &PermissionRequest,
    project: Option<&str>,
    width: u16,
) -> Vec<usize> {
    options(request, project)
        .iter()
        .enumerate()
        .map(|(i, label)| option_rows(i, label, false, width).len())
        .collect()
}

/// The hint row under the options — `{key}{label}` pairs joined by ` · `, keys
/// in the accent colour.
fn hint_row(pairs: &[(&str, &str)]) -> Line<'static> {
    let mut spans = vec![Span::raw(PERMISSION_INDENT)];
    for (i, (key, label)) in pairs.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(
                PERMISSION_HINT_SEPARATOR,
                Style::new().fg(permission_hint_text_color()),
            ));
        }
        spans.push(Span::styled(
            (*key).to_string(),
            Style::new().fg(permission_hint_key_color()),
        ));
        spans.push(Span::styled(
            (*label).to_string(),
            Style::new().fg(permission_hint_text_color()),
        ));
    }
    Line::from(spans)
}

/// What Tab's amend field shows on a terminal `height` rows tall: as tall as
/// the feedback, up to the rows `request`'s question over it and the tail
/// under it leave, and from there a window on it. Shared with
/// [`cursor_position`], so the caret is on the row that is painted.
pub(super) fn amend_field(
    input: &TextArea,
    request: &PermissionRequest,
    width: u16,
    height: u16,
) -> FieldRows {
    let inset = (cols(PERMISSION_INDENT) + cols(PERMISSION_MARKER)) as u16;
    let around = PERMISSION_TAIL_ROWS + question_rows(request, width).len() as u16;
    field_rows(
        input,
        super::layout::text_field_width(width.saturating_sub(inset)),
        usize::from(height.saturating_sub(around)),
    )
}

/// Tab's amend field in place of the option rows: the composer's wrapped rows
/// behind a cyan `❯ ` prompt (continuations indented under it).
fn amend_rows(field: FieldRows) -> Vec<Line<'static>> {
    field
        .rows
        .into_iter()
        .enumerate()
        .map(|(i, text)| {
            let prefix = if i == 0 {
                PERMISSION_MARKER.to_string()
            } else {
                " ".repeat(cols(PERMISSION_MARKER))
            };
            Line::from(vec![
                Span::raw(PERMISSION_INDENT),
                Span::styled(prefix, Style::new().fg(permission_selected_color())),
                Span::raw(text),
            ])
        })
        .collect()
}

/// A shell prompt's body: the command (word-wrapped, spaces preserved) over
/// the model's own description, both extra-indented. A server's skill, and a
/// resource, are named the same way, with a dim row between the two saying
/// whose they are.
fn command_rows(
    request: &PermissionRequest,
    width: u16,
    budget: usize,
) -> (Vec<Line<'static>>, usize) {
    let indent = PERMISSION_COMMAND_INDENT;
    let room = width.saturating_sub(cols(indent) as u16).max(1);
    let mut source: Vec<(String, Color)> = wrap_output(&request.target, room)
        .into_iter()
        .map(|row| (row, permission_target_color()))
        .collect();
    if !request.body.is_empty() {
        let whose = wrap_output(&request.body, room);
        source.extend(
            whose
                .into_iter()
                .map(|row| (row, permission_detail_color())),
        );
    }
    source.extend(detail_rows(request, room));
    let hidden = source.len().saturating_sub(budget.max(1));
    let shown = source.len() - hidden;
    let lines = source
        .into_iter()
        .take(shown)
        .map(|(text, color)| {
            Line::from(vec![
                Span::raw(indent),
                Span::styled(text, Style::new().fg(color)),
            ])
        })
        .collect();
    (lines, hidden)
}

/// A session-input prompt's body (`docs/tools/interactive-shell.md`) — the `bash`
/// body's shape, since it answers the same question (*what exactly is about
/// to run?*): what will be typed, on one line as the cell will show it
/// (`print(2 + 2)⏎`), over a dim row naming where it goes — `into {command} ·
/// session {id}`.
fn session_rows(
    request: &PermissionRequest,
    width: u16,
    budget: usize,
) -> (Vec<Line<'static>>, usize) {
    let indent = PERMISSION_COMMAND_INDENT;
    let room = width.saturating_sub(cols(indent) as u16).max(1);
    let mut source: Vec<(String, Color)> = wrap_output(&request.body, room)
        .into_iter()
        .map(|row| (row, permission_target_color()))
        .collect();
    let program = request
        .detail
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty());
    let place = match program {
        Some(program) => format!("into {program} · session {}", request.target),
        None => format!("into session {}", request.target),
    };
    source.extend(
        wrap_output(&place, room)
            .into_iter()
            .map(|row| (row, permission_detail_color())),
    );
    let hidden = source.len().saturating_sub(budget.max(1));
    let shown = source.len() - hidden;
    let lines = source
        .into_iter()
        .take(shown)
        .map(|(text, color)| {
            Line::from(vec![
                Span::raw(indent),
                Span::styled(text, Style::new().fg(color)),
            ])
        })
        .collect();
    (lines, hidden)
}

/// The words over the question, in the caution amber: why auto mode left the
/// call to the user ([`why_asked_notice`]), or whose instructions a skill is.
/// **Wrapped**, never cut at the width — the tail is the part that says what
/// to do (`… pick another with /model`) — and capped like an option's label,
/// so a transport's pathological message cannot stack the question off the
/// page.
fn notice_rows(notice: &str, width: u16) -> Vec<Line<'static>> {
    let room = (width as usize)
        .saturating_sub(cols(PERMISSION_INDENT))
        .max(1);
    let mut rows = wrap_output(notice, room as u16);
    if rows.len() > PERMISSION_WHY_ASKED_MAX_ROWS {
        rows.truncate(PERMISSION_WHY_ASKED_MAX_ROWS);
        let last = rows.last_mut().expect("the cap is nonzero");
        *last = format!("{}…", truncate_cols(last, room.saturating_sub(1)));
    }
    rows.into_iter()
        .map(|text| {
            Line::from(vec![
                Span::raw(PERMISSION_INDENT),
                Span::styled(text, Style::new().fg(permission_why_asked_color())),
            ])
        })
        .collect()
}

/// The dim one-line description under a `bash` command / an MCP call, wrapped
/// to `room` — empty when the request carries none.
fn detail_rows(request: &PermissionRequest, room: u16) -> Vec<(String, Color)> {
    request
        .detail
        .as_ref()
        .map(|d| d.trim())
        .filter(|d| !d.is_empty())
        .map(|detail| {
            wrap_output(detail, room)
                .into_iter()
                .map(|row| (row, permission_detail_color()))
                .collect()
        })
        .unwrap_or_default()
}

/// An MCP prompt's body (`docs/extensions/mcp.md`) — the `bash` body's shape, because it
/// answers the same question (*what exactly is about to run?*):
///
/// ```text
///   Deepwiki - read_wiki_structure(repoName: "linuztx/flaredantic") (MCP)
///   Get a list of documentation topics for a GitHub repository.
/// ```
///
/// The call reads as the cell header will — the display label with the
/// arguments in the `key: "value"` form, in the model's own key order — and
/// the ` (MCP)` marker closes it dim, riding the call's last row when it fits
/// so the eye lands on the tool and not on the badge. The server's own
/// description follows, dim. (The framed pretty-printed JSON this replaced
/// spent five rows re-punctuating two arguments.)
///
/// A call of the app's own that a hook asks about reads the same way, without
/// the marker.
fn call_rows(
    request: &PermissionRequest,
    width: u16,
    budget: usize,
) -> (Vec<Line<'static>>, usize) {
    let indent = PERMISSION_COMMAND_INDENT;
    let room = width.saturating_sub(cols(indent) as u16).max(1);
    let is_servers = request.kind == PermissionKind::Mcp;
    let label = if is_servers {
        crate::permission::mcp_display_label(&request.target)
    } else {
        request.target.clone()
    };
    let args = request.body.trim();
    let call = if args.is_empty() {
        label
    } else {
        format!("{label}({args})")
    };
    let dim = Style::new().fg(permission_detail_color());
    let mut rows: Vec<Vec<Span<'static>>> = wrap_output(&call, room)
        .into_iter()
        .map(|row| {
            vec![Span::styled(
                row,
                Style::new().fg(permission_target_color()),
            )]
        })
        .collect();
    let suffix = crate::mcp::MCP_DISPLAY_SUFFIX;
    let fits = rows.last().is_some_and(|last| {
        last.iter().map(|s| cols(&s.content)).sum::<usize>() + cols(suffix) <= room as usize
    });
    match rows.last_mut() {
        _ if !is_servers => {}
        Some(last) if fits => last.push(Span::styled(suffix.to_string(), dim)),
        _ => rows.push(vec![Span::styled(suffix.trim_start().to_string(), dim)]),
    }
    rows.extend(
        detail_rows(request, room)
            .into_iter()
            .map(|(text, color)| vec![Span::styled(text, Style::new().fg(color))]),
    );
    let hidden = rows.len().saturating_sub(budget.max(1));
    let shown = rows.len() - hidden;
    let lines = rows
        .into_iter()
        .take(shown)
        .map(|spans| {
            let mut row = vec![Span::raw(indent)];
            row.extend(spans);
            Line::from(row)
        })
        .collect();
    (lines, hidden)
}

/// The context cells above the prompt as separable chunks, in priority order:
/// the round's live agent group (when a subagent asked), then one chunk per
/// queued call — the asked-about front call first, its batch siblings behind
/// it. [`context_lines`] joins them blank-separated and caps the tail.
///
/// **Inside an agent session view the screen is a different conversation**,
/// so the chunks come from [`queue_chunks`] over that agent's own queue —
/// its `● Bash(ls -la)` over `⎿ Waiting…`, every parallel sibling behind it,
/// exactly as the main view shows the main turn's batch. The lead's
/// `● Agent({description})` cell and the main turn's queue belong to the
/// screen the user is *not* looking at; showing them here was the reported
/// "the subagent TUI shows the Agent cell" bug
/// (`docs/agents/agent-view-streaming.md`).
fn context_chunks(app: &App, width: u16) -> Vec<Vec<Line<'static>>> {
    if let Some(run) = app.viewed_agent() {
        // Only the agent whose view is up has its cells on this screen. A
        // request from anywhere else — the main turn, a sibling agent — is a
        // question about a conversation that is not painted here, and a
        // context cell out of nowhere is exactly what the context is for
        // *not* being (the prompt then opens with its own rule, the idle
        // shape).
        if app.permission().and_then(|p| p.request.agent_id.as_deref()) != app.agent_view.as_deref()
        {
            return Vec::new();
        }
        return queue_chunks(run.tool_queue.iter(), width, app.path_display());
    }
    let mut chunks = Vec::new();
    let agents = live_agent_group_lines(app, width);
    if !agents.is_empty() {
        chunks.push(agents);
    }
    // An all-MCP batch is one act and reads as one line here too — the
    // aggregated cell, drawn at rest (`docs/extensions/mcp.md`). A prompt raised while
    // three `⎿ Waiting…` copies of it stacked up said the same thing three
    // times, in the rows the question needed. Under Verbose output it counts
    // the whole batch, as the strip's cell does. In the default view the
    // calls that ran are the open group's, merged in above it, so the cell
    // counts the ones still waiting — under a subagent's tree too, where the
    // strip's group cell counts them as one (docs/tools/tool-groups.md *MCP calls*).
    if chunks.is_empty()
        && let Some(batch) = super::tool::mcp_batch_lines(app, None, width)
    {
        return vec![batch];
    }
    let queued =
        super::tool::mcp_queue_lines(app.tool_queue(), width).filter(|_| !app.settings().verbose);
    let mut queue = match queued {
        Some(cell) => vec![cell],
        None => queue_chunks(app.tool_queue().iter(), width, app.path_display()),
    };
    // The open collapsed group the asked-about call follows, at rest
    // (docs/tools/tool-groups.md) — merged into that call's chunk, so the budget
    // that may collapse the siblings never drops the call being asked about.
    let group = super::tool_group::live_group_lines(app, width, None, false);
    if !group.is_empty() {
        match queue.first_mut() {
            Some(first) => {
                let mut merged = group;
                merged.push(Line::default());
                merged.append(first);
                *first = merged;
            }
            None => queue.push(group),
        }
    }
    chunks.extend(queue);
    chunks
}

/// One chunk per queued call — each call's ordinary collapsed cell, drawn at
/// rest (the prompt is a still frame, `docs/rendering/tool-pulse.md`). The one walk the
/// main turn's queue and a viewed agent's share, so a subagent's parallel
/// batch shows every `⎿ Waiting…` sibling exactly as the main view's does.
fn queue_chunks<'a>(
    queue: impl Iterator<Item = &'a ToolCall>,
    width: u16,
    paths: &PathDisplay,
) -> Vec<Vec<Line<'static>>> {
    queue.map(|tool| tool_lines(tool, width, paths)).collect()
}

/// The dim summary row standing in for the sibling cells the cap collapsed —
/// each of them a `⎿ Waiting…` call, so the row wears their colour.
fn waiting_summary_row(hidden: usize) -> Line<'static> {
    Line::from(Span::styled(
        format!("… +{hidden} more waiting"),
        Style::new().fg(tool_waiting_color()),
    ))
}

/// The live cells that sit **above** the prompt: the call being asked about
/// (and any batch siblings behind it), led by the round's live agent group
/// when there is one — at most `budget` rows.
///
/// A permission prompt must never be a box out of nowhere — it is a question
/// *about something on screen*, so the strip's context survives the modal even
/// though the rest of the live region (the status line, the composer, the
/// bands, the footer) gives way to it. Every queued call renders its ordinary
/// collapsed cell — Claude Code's look: the one under the prompt shows the
/// same dim `⎿ Waiting…` its batch siblings do (it genuinely *is* waiting —
/// the approve seam runs before its `ToolStart`, so nothing has started), and
/// a call that is truly executing (the main turn's, under a subagent's
/// request) keeps its running row. No pulse: the prompt is a still frame
/// ([`tool_lines`] renders a running bullet at rest, `docs/rendering/tool-pulse.md`).
///
/// The context must not crowd out the prompt itself, though: a model's big
/// parallel batch queues a screenful of `⎿ Waiting…` siblings, which used to
/// eat the whole terminal — the body's budget saturated to zero (the prompt
/// showed no content at all) and the options ran off the screen bottom. So
/// the cells are kept **whole, in queue order, while they fit the budget**,
/// and the excess collapses into the dim [`waiting_summary_row`]. The first
/// chunk — the agent tree that asked, else the asked-about call itself — is
/// never dropped: the prompt stays a question about something on screen.
///
/// Empty when nothing raised the prompt on screen (a resumed session, the
/// dummy's scripted turn), so the prompt simply opens with its own rule.
fn context_lines(app: &App, width: u16, budget: usize) -> Vec<Line<'static>> {
    let chunks = context_chunks(app, width);
    if chunks.is_empty() {
        return Vec::new();
    }
    // Rows the first `keep` chunks occupy: their cells, the blank separators
    // between them, and — when anything is left over — the blank + summary
    // row standing in for the rest.
    let rows_for = |keep: usize| -> usize {
        let cells: usize = chunks[..keep].iter().map(Vec::len).sum();
        let summary = if keep < chunks.len() { 2 } else { 0 };
        cells + keep.saturating_sub(1) + summary
    };
    let mut keep = chunks.len();
    while keep > 1 && rows_for(keep) > budget {
        keep -= 1;
    }
    let hidden = chunks.len() - keep;
    let mut out = Vec::new();
    for chunk in chunks.into_iter().take(keep) {
        if !out.is_empty() {
            out.push(Line::default()); // blank row between cells
        }
        out.extend(chunk);
    }
    if hidden > 0 {
        out.push(Line::default());
        out.push(waiting_summary_row(hidden));
    }
    out
}

/// The dim `… +N lines` tail appended when the body did not fit the terminal.
fn more_row(hidden: usize, width: u16) -> Line<'static> {
    text_row(
        &format!("… +{hidden} line{}", if hidden == 1 { "" } else { "s" }),
        tool_dim_color(),
        width,
    )
}

/// Every row of the open permission prompt, top rule to bottom rule, at
/// `width` on a `term_height`-row terminal.
///
/// The body — a `write`'s numbered contents, an `edit`'s numbered diff hunks,
/// a `bash` command and its description — is shown **whole**: the point of
/// the prompt is that you read what you are approving, all of it. The prompt
/// is a framed view like the menus and pickers (`docs/architecture/view-flow.md`): a page
/// taller than the terminal is painted bottom-anchored — the question, the
/// options and the hints close the page, so the anchor keeps them on screen
/// — and the skipped top flows into the terminal's real scrollback, where
/// the terminal's own scrolling reads the whole diff. (The retired
/// cap-and-pad layout hid the body's middle behind a `… +N lines` tail; the
/// tail survives only past `PERMISSION_BODY_MAX_ROWS`, the safety ceiling
/// for a pathological body rebuilt every draw tick.)
///
/// The context cells above the frame — the asked-about call, a live agent
/// tree — are kept only while the **whole page fits** the terminal: a live
/// tree's counters tick, and a flowed row is frozen in scrollback, so
/// ticking content must never flow. When even the collapsed context cannot
/// make the page fit, it drops whole and only the static frame flows.
///
/// The builder is a **fixpoint at its own height**:
/// [`permission_height`](super::layout::permission_height) sizes the region
/// from the terminal, [`render_permission`] rebuilds from the sized region,
/// and both produce the same rows — the keep-context decision re-derives
/// identically at either height (pinned by
/// `the_reserved_height_equals_the_painted_rows`).
///
/// Returns an empty vec when no prompt is open, so the callers can treat "no
/// prompt" and "no rows" alike.
#[must_use]
pub fn permission_lines(app: &App, width: u16, term_height: u16) -> Vec<Line<'static>> {
    let Some(prompt) = app.permission() else {
        return Vec::new();
    };
    let request = &prompt.request;
    let file_change = matches!(request.kind, PermissionKind::Write | PermissionKind::Edit);

    // Everything below the body, built FIRST so the context budget can see
    // its height: the standing notice (commands only), the question, the
    // options — or Tab's amend field, which is as tall as the feedback typed
    // — the hint row, and the closing frame.
    let mut below = Vec::new();
    match &request.why_asked {
        // Auto mode's classifier left this one to the user: why takes the
        // standing notice's place — it answers the same question, *why am I
        // being asked?* — on every kind the classifier reviews.
        Some(why) => {
            below.push(Line::default());
            below.extend(notice_rows(&why_asked_notice(why), width));
            below.push(Line::default());
        }
        None if request.kind.is_shell() => {
            below.push(Line::default());
            below.push(text_row(
                PERMISSION_NOTICE,
                permission_notice_color(),
                width,
            ));
            below.push(Line::default());
        }
        None if request.kind == PermissionKind::Skill => {
            let changed = request.skill.as_ref().is_some_and(|skill| skill.changed);
            let mut notice = PERMISSION_SKILL_NOTICE.to_string();
            if changed {
                notice = format!("{PERMISSION_SKILL_CHANGED}. {notice}");
            }
            below.push(Line::default());
            below.extend(notice_rows(&notice, width));
            below.push(Line::default());
        }
        None if !file_change => below.push(Line::default()),
        None => {}
    }
    below.extend(inset_rows(question_rows(request, width), Color::Reset));
    if prompt.amend {
        below.extend(amend_rows(amend_field(
            &app.input,
            request,
            width,
            term_height,
        )));
        below.push(Line::default());
        below.push(hint_row(PERMISSION_AMEND_HINTS));
    } else {
        for (i, label) in options(request, app.project_dir()).iter().enumerate() {
            below.extend(option_rows(i, label, i == prompt.selected, width));
        }
        below.push(Line::default());
        below.push(hint_row(&hints(request)));
    }
    let below_len = below.len();

    // The prompt's own frame, rule to rule, with the body whole (up to the
    // `PERMISSION_BODY_MAX_ROWS` ceiling). A framed body (a file change's
    // numbered rows) carries its two dashed rules; a command's — and an MCP
    // call's, which reads like one — does not.
    let framed = file_change;
    let framing = if framed { 2 } else { 0 };
    let mut frame = vec![rule(width), title_row(request, width)];
    if file_change {
        // The file named the way the cell it becomes will name it —
        // relative under the cwd, `~`-relative under home, absolute elsewhere
        // (`docs/tools/tools.md` *Path display*). The request's own `target` stays
        // verbatim: it is what the rule engine and the model see.
        let path = app.path_display().display(&request.target);
        frame.extend(inset_rows(
            whole_rows(&path, width, ellipsize_path),
            permission_target_color(),
        ));
    } else {
        // A command — and an MCP call, whose body names the tool the same way
        // (`docs/extensions/mcp.md`) — gaps here instead: its target *is* the body.
        frame.push(Line::default());
    }
    // …after which the frame has opened, the blank above it included.
    let head_len = 1 + frame.len();
    let (body, hidden) = if file_change {
        numbered_body_lines(
            &request.body,
            file_lang(&request.target),
            request.kind == PermissionKind::Edit,
            cols(PERMISSION_INDENT),
            width,
            PERMISSION_BODY_MAX_ROWS,
        )
    } else if matches!(request.kind, PermissionKind::Mcp | PermissionKind::Tool) {
        call_rows(request, width, PERMISSION_BODY_MAX_ROWS)
    } else if request.kind == PermissionKind::Session {
        session_rows(request, width, PERMISSION_BODY_MAX_ROWS)
    } else {
        command_rows(request, width, PERMISSION_BODY_MAX_ROWS)
    };
    if framed {
        frame.push(body_rule(width));
    }
    frame.extend(body);
    if hidden > 0 {
        frame.push(more_row(hidden, width));
    }
    if framed {
        frame.push(body_rule(width));
    }
    frame.extend(below);
    frame.push(rule(width));

    // The live cells that raised this — kept visible above the modal so the
    // question reads as being *about* something on screen. Their budget is
    // whatever the terminal has left once the prompt's fixed rows AND a floor
    // for the body are set aside — the head is the rows the frame opens
    // with (the blank after the cells, the rule, the title, the target's or
    // the gap) — so a big parallel batch collapses its excess `⎿ Waiting…`
    // siblings into the summary row instead of squeezing the body out (see
    // [`context_lines`]).
    let context_budget = usize::from(term_height).saturating_sub(
        head_len
            + below_len
            + framing
            + 1 /* the closing rule */
            + body_reserve(request, file_change),
    );
    let budgeted = context_lines(app, width, context_budget);
    let context = if budgeted.is_empty() {
        Vec::new()
    } else if budgeted.len() + 1 + frame.len() <= usize::from(term_height) {
        // The page fits with the (possibly collapsed) context above it.
        budgeted
    } else if context_is_stable(app) {
        // The page flows. A queued cell is static text while the prompt
        // blocks — nothing has started, the approve seam runs *before*
        // `ToolStart` — so it rides the flow into scrollback safely, and
        // dropping it instead is pure loss: the prompt becomes a box out of
        // nowhere (the reported bug). It rides **whole**, uncollapsed: there
        // is no screenful left to compete for once the page flows, so hiding
        // siblings behind a summary row would lose them for nothing. Building
        // it without the budget also keeps the page independent of
        // `term_height` here, which is what keeps the builder a fixpoint at
        // the region's own height (`docs/architecture/view-flow.md`).
        context_lines(app, width, usize::MAX)
    } else {
        // …unless it **ticks**: a live agent group's bullet blinks at the
        // frame pulse and its counters advance as the agents work. A flowed
        // row is frozen in scrollback, so ticking content would either go
        // stale there or re-sign the flow into a purge rebuild per tick. It
        // gives way, and only the static frame flows.
        Vec::new()
    };
    if context.is_empty() {
        return frame;
    }
    let mut out = context;
    out.push(Line::default());
    out.extend(frame);
    out
}

/// Whether the context cells above the prompt are **static** for as long as
/// it is open — the test for whether they may ride a flowing page into the
/// terminal's frozen scrollback (`docs/architecture/view-flow.md`).
///
/// A queued call is: the approve seam runs before its `ToolStart`, so a
/// `⎿ Waiting…` cell cannot change while the answer is pending. Two things
/// are not, and both are about something still *moving*: a **live agent
/// group** (its bullet blinks at the frame pulse, its `{n} tool uses ·
/// {tokens} tokens` counters advance) and a **running call** — the main
/// turn's own, under a subagent's request — whose streamed output grows the
/// cell's peek. Either one is enough to hold the whole context back.
fn context_is_stable(app: &App) -> bool {
    // An agent view's context is that agent's own queue and nothing else
    // ([`context_chunks`]), so its stability is that queue's alone — the
    // lead's tree is not on this screen to tick.
    if let Some(run) = app.viewed_agent() {
        return run
            .tool_queue
            .iter()
            .all(|tool| tool.status != ToolStatus::Running);
    }
    app.agent_group().is_none()
        && app
            .tool_queue()
            .iter()
            .all(|tool| tool.status != ToolStatus::Running)
}

/// The body rows the context cap must leave free: the body's own natural
/// height when it is short, else the [`PERMISSION_MIN_BODY_ROWS`] floor — so
/// a big batch's siblings can take everything a short body doesn't need, but
/// can never squeeze a tall body below its guaranteed peek. Counts *source*
/// rows like [`body_fits`] (wrapping only ever makes the shown body cap
/// earlier, never pushes the options off).
fn body_reserve(request: &PermissionRequest, file_change: bool) -> usize {
    let natural = if file_change {
        request.body.lines().count()
    } else if request.kind == PermissionKind::Session {
        // The input's row(s) and the dim row saying where it goes.
        request.body.lines().count() + 1
    } else {
        // A command's target is its body; an MCP call's is its one call row
        // (plus the ` (MCP)` marker's, when it doesn't fit beside it); a
        // skill's and a resource's is named over whose it is.
        let whose = matches!(
            request.kind,
            PermissionKind::Skill | PermissionKind::Resource
        );
        request.target.lines().count()
            + usize::from(whose)
            + request
                .detail
                .as_ref()
                .map_or(0, |d| d.trim().lines().count())
    };
    natural.min(PERMISSION_MIN_BODY_ROWS)
}

/// The highlight language for the preview — the target path's extension.
fn file_lang(path: &str) -> Option<&str> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty() && !ext.is_empty() && !ext.contains(' ')).then_some(ext)
}

/// Paint the open permission prompt over the whole live region —
/// bottom-anchored, so a page taller than the region keeps its tail (the
/// question, the options, the hints, the closing rule) on screen while the
/// skipped top flows into scrollback (`docs/architecture/view-flow.md`). Pure —
/// [`render_live`] calls this in place of the composer. The region is sized
/// from the same builder
/// ([`permission_height`](super::layout::permission_height), the fixpoint),
/// and the conversation above a fitting prompt is the *real* screen — the
/// prompt grew by scrolling like any other region, so what the user just
/// read stays put (`docs/tools/permissions.md`).
pub fn render_permission(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(area, buf, permission_lines(app, area.width, area.height));
}

/// The stored rule as the option showed it (`{prefix} *` for a Bash prefix,
/// the exact text for a PowerShell script) — for the toast after an
/// [`crate::permission::PermissionDecision::ApproveAlways`].
#[must_use]
pub fn permission_remember_label(request: &PermissionRequest) -> String {
    match request.kind {
        PermissionKind::Bash => command_scope(&request.target).display(),
        // The MCP rule is the exact wire name (`docs/extensions/mcp.md`).
        PermissionKind::Mcp
        | PermissionKind::PowerShell
        | PermissionKind::Skill
        | PermissionKind::Resource
        | PermissionKind::Tool => request.target.clone(),
        PermissionKind::Session => "this session".to_string(),
        PermissionKind::Write | PermissionKind::Edit => "all edits".to_string(),
    }
}
