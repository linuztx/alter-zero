//! The agent command center. See `docs/agents/agent-command-center.md`;
//! its other conversations, `docs/sessions/background-conversations.md`.
//!
//! The `/worktree` page's list of checkouts ([`super::worktree_view`])
//! lends the frame: the family's rules and inset, blocks one blank row
//! apart, the `❯` on the highlighted row with its facts dim beside it, the
//! highlighted row's detail under the list, and the shedding ladder. The
//! footer roster ([`super::agent`]) lends the bullets and the counters,
//! `/resume`'s toolbar the lit chip of the chosen tab, and the ↓ manager
//! the spoken hint. [`agents_view_lines`] builds the whole framed body line
//! by line, so its height is its line count; on a short terminal the detail
//! yields first, then the subtitle, then the list windows round its
//! highlight, down to the compact page (`first_page_that_fits`,
//! `docs/architecture/view-flow.md`).

use super::agent::agent_counters_clause;
use super::model_view::{
    Description, compact_page, first_page_that_fits, framed, list_window, model_compact_list,
    model_description_rows, model_placeholder_row, model_rule, picker_header, placeholder_window,
};
use super::plugins_view::counted;
use super::theme::*;
use super::tool::shown_args;
use super::wrap::{clamp_spans, cols, ellipsize, spans_cols, wrap_text};
use super::*;

use crate::agents::{AgentRun, AgentStatus};
use crate::app::{AgentsFilter, AgentsPage, AgentsRow, BackgroundConversation, ConversationState};

/// A tab's name on its chip.
const fn tab_label(filter: AgentsFilter) -> &'static str {
    match filter {
        AgentsFilter::All => AGENTS_TAB_ALL,
        AgentsFilter::NeedsYou => AGENTS_TAB_NEEDS_YOU,
        AgentsFilter::Working => AGENTS_TAB_WORKING,
        AgentsFilter::Ready => AGENTS_TAB_READY,
        AgentsFilter::Inactive => AGENTS_TAB_INACTIVE,
    }
}

/// What a tab that lists nothing says in the list's place.
const fn empty_label(filter: AgentsFilter) -> &'static str {
    match filter {
        AgentsFilter::NeedsYou => AGENTS_NONE_NEEDS_YOU,
        AgentsFilter::Working => AGENTS_NONE_WORKING,
        AgentsFilter::Inactive => AGENTS_NONE_INACTIVE,
        // `All` always lists `main`; this is for completeness.
        AgentsFilter::All | AgentsFilter::Ready => AGENTS_NONE_READY,
    }
}

/// The tabs row: every tab's chip with its count, the chosen one lit
/// (`/resume`'s toolbar chip) — or, too narrow for all five, the chosen
/// one alone.
fn tabs_line(app: &App, page: &AgentsPage, width: u16) -> Line<'static> {
    let chip = |filter: AgentsFilter| {
        super::resume_view::chip(
            &format!("{} {}", tab_label(filter), app.agents_filter_count(filter)),
            filter == page.filter,
            true,
        )
    };
    let mut spans = vec![Span::raw(MODEL_INDENT)];
    for (i, filter) in AgentsFilter::ALL.into_iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw(AGENTS_TAB_GAP));
        }
        spans.push(chip(filter));
    }
    if spans_cols(&spans) <= usize::from(width) {
        return Line::from(spans);
    }
    clamp_spans(
        vec![Span::raw(MODEL_INDENT), chip(page.filter)],
        usize::from(width),
    )
}

/// `text` on one line, its runs of whitespace one space.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A row's label: `main`, the agent's description, or the conversation's
/// name, on one line.
fn label_text(row: &AgentsRow<'_>) -> String {
    match row {
        AgentsRow::Main { .. } => AGENT_MAIN_LABEL.to_string(),
        AgentsRow::Agent { run, .. } => one_line(&run.description),
        AgentsRow::Conversation(conversation) => one_line(&conversation.title),
        AgentsRow::Saved(summary) => one_line(summary.name()),
    }
}

/// What stands before a row's bullet: an agent hangs under `main`.
const fn row_indent(row: &AgentsRow<'_>) -> &'static str {
    match row {
        AgentsRow::Agent { .. } => AGENTS_CHILD_INDENT,
        _ => "",
    }
}

/// The word a row reads beside its label — its tab's, or, for an agent
/// that ended early, why, and for a saved conversation that it is saved.
const fn row_word(row: &AgentsRow<'_>) -> &'static str {
    match row {
        AgentsRow::Main { working: true } => AGENTS_TAB_WORKING,
        AgentsRow::Main { working: false } => AGENTS_TAB_READY,
        AgentsRow::Agent { run, .. } => match run.status {
            AgentStatus::Pending | AgentStatus::Running => AGENTS_TAB_WORKING,
            AgentStatus::Done => AGENTS_TAB_READY,
            AgentStatus::Interrupted => AGENTS_STOPPED,
            AgentStatus::Failed => AGENTS_FAILED,
        },
        AgentsRow::Conversation(conversation) => match conversation.state {
            ConversationState::Working => AGENTS_TAB_WORKING,
            ConversationState::NeedsYou => AGENTS_TAB_NEEDS_YOU,
            ConversationState::Ready => AGENTS_TAB_READY,
        },
        AgentsRow::Saved(_) => AGENTS_SAVED,
    }
}

/// What a row reads in its last column: an agent's runtime, a background
/// conversation's running turn's, a saved conversation's age — or nothing.
fn row_time(row: &AgentsRow<'_>) -> Option<String> {
    match row {
        AgentsRow::Main { .. } => None,
        AgentsRow::Agent { run, .. } => Some(format_elapsed(run.runtime.as_secs())),
        AgentsRow::Conversation(conversation) => conversation
            .turn_running
            .then(|| format_elapsed(conversation.runtime.as_secs())),
        AgentsRow::Saved(summary) => Some(crate::session::relative_age(summary.updated_secs)),
    }
}

/// The word column's width: the widest word any row can read, so a row
/// changing state never moves the runtime beside it.
fn word_cols() -> usize {
    [
        AGENTS_TAB_NEEDS_YOU,
        AGENTS_TAB_WORKING,
        AGENTS_TAB_READY,
        AGENTS_STOPPED,
        AGENTS_FAILED,
        AGENTS_SAVED,
    ]
    .iter()
    .map(|word| cols(word))
    .max()
    .unwrap_or_default()
}

/// The label column's width — an agent's indent included: the widest label
/// of every row the page can list, whatever the tab, so a tab switch or a
/// row leaving never moves the columns — cut to what the row leaves beside
/// its word and runtime.
fn label_cols(app: &App, width: u16) -> usize {
    let widest = app
        .agents_rows()
        .iter()
        .map(|row| cols(row_indent(row)) + cols(&label_text(row)))
        .max()
        .unwrap_or_default();
    let fixed = cols(MODEL_INDENT)
        + cols(HOOKS_MARKER)
        + cols(AGENT_ROW_BULLET)
        + cols(AGENTS_COLUMN_GAP)
        + word_cols()
        + cols(AGENTS_COLUMN_GAP)
        + AGENTS_RUNTIME_COLS;
    widest.min(usize::from(width).saturating_sub(fixed)).max(1)
}

/// Is `row` the conversation on screen — `main`, or the agent whose view
/// is open? Another conversation never is.
fn on_screen(app: &App, row: &AgentsRow<'_>) -> bool {
    match row {
        AgentsRow::Main { .. } => app.agent_view.is_none(),
        AgentsRow::Agent { run, .. } => app.agent_view.as_deref() == Some(run.id.as_str()),
        AgentsRow::Conversation(_) | AgentsRow::Saved(_) => false,
    }
}

/// The roster's bullet dress: green or red once an agent has ended, the
/// accent on the highlighted row, bright for the conversation on screen,
/// dim for the rest.
fn bullet_style(row: &AgentsRow<'_>, selected: bool, viewed: bool) -> Style {
    let ended = match row {
        AgentsRow::Agent { run, .. } if run.status.is_final() => Some(run.status.ok()),
        _ => None,
    };
    match ended {
        Some(true) => Style::new().fg(tool_ok_color()),
        Some(false) => Style::new().fg(tool_fail_color()),
        None if selected => Style::new().fg(model_selected_color()),
        None if viewed => Style::new()
            .fg(tool_output_color())
            .add_modifier(Modifier::BOLD),
        None => Style::new().fg(tool_dim_color()),
    }
}

/// One row: `❯ ● main  Ready`, `◯ Fetch weather in Warsaw  Working  48s`
/// two columns in, or `◯ Rename the config dir  Saved  2d ago` — the marker
/// and the label in the accent on the highlighted row, the label bold; the
/// word and the time dim either way.
fn list_row(
    app: &App,
    row: &AgentsRow<'_>,
    selected: bool,
    label_cols: usize,
    width: u16,
) -> Line<'static> {
    let accent = Style::new().fg(model_selected_color());
    let dim = Style::new().fg(model_meta_color());
    let viewed = on_screen(app, row);
    let (marker, marker_style, label_style) = if selected {
        (HOOKS_MARKER, accent, accent.add_modifier(Modifier::BOLD))
    } else {
        (
            AGENT_LIST_INDENT,
            Style::default(),
            Style::new().fg(model_id_color()),
        )
    };
    let bullet = if viewed {
        AGENT_MAIN_BULLET
    } else {
        AGENT_ROW_BULLET
    };
    let indent = row_indent(row);
    let room = label_cols.saturating_sub(cols(indent)).max(1);
    let label = ellipsize(&label_text(row), room);
    let word = row_word(row);
    let mut spans = vec![Span::raw(MODEL_INDENT), Span::styled(marker, marker_style)];
    if !indent.is_empty() {
        spans.push(Span::raw(indent));
    }
    spans.extend([
        Span::styled(bullet, bullet_style(row, selected, viewed)),
        Span::styled(label.clone(), label_style),
        Span::raw(format!(
            "{}{AGENTS_COLUMN_GAP}",
            " ".repeat(room.saturating_sub(cols(&label)))
        )),
        Span::styled(word, dim),
    ]);
    if let Some(time) = row_time(row) {
        spans.push(Span::raw(format!(
            "{}{AGENTS_COLUMN_GAP}",
            " ".repeat(word_cols().saturating_sub(cols(word)))
        )));
        spans.push(Span::styled(time, dim));
    }
    clamp_spans(spans, usize::from(width))
}

/// What an agent is doing while it works — the roster tree's grammar — or,
/// once it has settled, how it ended: its answer's first line, its error,
/// or who stopped it.
fn doing(app: &App, run: &AgentRun) -> String {
    match run.status {
        AgentStatus::Pending | AgentStatus::Running => {
            run.activity_shown(|name, args| shown_args(name, args, app.path_display()))
        }
        AgentStatus::Done => run
            .result
            .as_deref()
            .and_then(|answer| answer.lines().find(|line| !line.trim().is_empty()))
            .unwrap_or(AgentStatus::Done.label())
            .to_string(),
        AgentStatus::Failed => run
            .error
            .clone()
            .unwrap_or_else(|| AgentStatus::Failed.label().to_string()),
        AgentStatus::Interrupted if run.stopped_by_user => AGENTS_STOPPED_BY_YOU.to_string(),
        AgentStatus::Interrupted => AGENTS_STOPPED.to_string(),
    }
}

/// The prompt an agent was launched with, behind its label, cut to
/// [`AGENTS_TASK_ROWS`] rows: the last row kept ends on a `…` when more was
/// cut.
fn task_rows(prompt: &str, width: u16) -> Vec<Line<'static>> {
    let flat = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.is_empty() {
        return Vec::new();
    }
    let room = usize::from(width)
        .saturating_sub(cols(MODEL_DETAIL_INDENT))
        .max(1);
    let mut rows = wrap_text(
        &format!("{AGENTS_TASK_LABEL}{flat}"),
        u16::try_from(room).unwrap_or(u16::MAX),
    );
    if rows.len() > AGENTS_TASK_ROWS {
        let rest = rows.split_off(AGENTS_TASK_ROWS - 1).join(" ");
        rows.push(ellipsize(&format!("{rest}…"), room));
    }
    rows.into_iter()
        .map(|row| {
            Line::from(vec![
                Span::raw(MODEL_DETAIL_INDENT),
                Span::styled(row, Style::new().fg(model_meta_color())),
            ])
        })
        .collect()
}

/// What a background conversation's detail says under its title: what it
/// waits on, or else what it has running (`2 agents · 1 shell`).
fn conversation_state_row(conversation: &BackgroundConversation) -> Option<String> {
    if let Some(waiting) = &conversation.waiting {
        return Some(one_line(waiting));
    }
    let counts: Vec<String> = [
        (conversation.agents, AGENTS_AGENT_NOUN),
        (conversation.shells, AGENTS_SHELL_NOUN),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, noun)| counted(count, noun))
    .collect();
    (!counts.is_empty()).then(|| counts.join(FOOTER_SEPARATOR))
}

/// The highlighted row's detail, under the list: for an agent its type and
/// counters, what it is doing or how it ended, and its task; for `main` the
/// conversation's title, when it has one; for another conversation its
/// name, wrapped whole, over what it waits on or has running.
fn detail(app: &App, row: Option<&AgentsRow<'_>>, width: u16) -> Vec<Line<'static>> {
    match row {
        None => Vec::new(),
        Some(AgentsRow::Conversation(conversation)) => {
            let mut lines =
                model_description_rows(&one_line(&conversation.title), Description::Wrapped, width);
            if let Some(state) = conversation_state_row(conversation) {
                lines.extend(model_description_rows(&state, Description::OneRow, width));
            }
            lines
        }
        Some(AgentsRow::Saved(summary)) => {
            model_description_rows(&one_line(summary.name()), Description::Wrapped, width)
        }
        Some(AgentsRow::Main { .. }) => app.thread_title().map_or_else(Vec::new, |title| {
            model_description_rows(title, Description::Wrapped, width)
        }),
        Some(AgentsRow::Agent { run, .. }) => {
            let kind = format!(
                "{}{AGENTS_TYPE_SUFFIX}{}",
                run.agent_type,
                agent_counters_clause(run.tool_uses, run.tokens)
            );
            let mut lines = model_description_rows(&kind, Description::OneRow, width);
            let doing = doing(app, run);
            // An error is read whole; the rest is one row, as the roster's
            // activity rows are.
            let layout = if run.status == AgentStatus::Failed {
                Description::Wrapped
            } else {
                Description::OneRow
            };
            lines.extend(model_description_rows(&doing, layout, width));
            lines.extend(task_rows(&run.prompt, width));
            lines
        }
    }
}

/// The hint, in the ↓ manager's spoken dialect: the keys the highlighted
/// row takes, what Enter and `x` do to it now, and, too wide, whole clauses
/// dropped — the filter's, then the move's, then the `n`'s, then the
/// `x`'s, then the open's.
fn hint_line(row: Option<&AgentsRow<'_>>, width: u16) -> Line<'static> {
    let open = match row {
        Some(AgentsRow::Conversation(_)) => AGENTS_HINT_SWITCH,
        Some(AgentsRow::Saved(_)) => AGENTS_HINT_OPEN,
        _ => AGENTS_HINT_VIEW,
    };
    let x = match row {
        Some(AgentsRow::Agent { run, .. }) if run.status.is_final() => Some(AGENTS_HINT_CLEAR),
        Some(AgentsRow::Agent { .. }) => Some(AGENTS_HINT_STOP),
        Some(AgentsRow::Conversation(conversation)) if conversation.turn_running => {
            Some(AGENTS_HINT_STOP)
        }
        _ => None,
    };
    let mut clauses: Vec<&str> = if row.is_some() {
        [
            Some(AGENTS_HINT_SELECT),
            Some(open),
            x,
            Some(AGENTS_HINT_NEW),
            Some(AGENTS_HINT_FILTER),
            Some(AGENTS_HINT_CLOSE),
        ]
        .into_iter()
        .flatten()
        .collect()
    } else {
        vec![AGENTS_HINT_NEW, AGENTS_HINT_FILTER, AGENTS_HINT_CLOSE]
    };
    let room = usize::from(width).saturating_sub(cols(MODEL_INDENT));
    for shed in [
        Some(AGENTS_HINT_FILTER),
        Some(AGENTS_HINT_SELECT),
        Some(AGENTS_HINT_NEW),
        x,
        Some(open),
    ]
    .into_iter()
    .flatten()
    {
        if cols(&clauses.join(FOOTER_SEPARATOR)) <= room {
            break;
        }
        clauses.retain(|clause| *clause != shed);
    }
    model_placeholder_row(&clauses.join(FOOTER_SEPARATOR), model_meta_color(), width)
}

/// The framed page as lines — on a terminal `height` rows tall, the first
/// of its pages that fits (`first_page_that_fits`). What
/// [`render_agents_page`] paints (bottom-anchored) and `agents_menu_rows`
/// counts, so the reserved height and the painted rows can never disagree.
/// `height` is the terminal's, or the region already reserved for the page,
/// which builds the same page. Empty when the page is closed.
#[must_use]
pub fn agents_view_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    let Some(page) = app.agents_page.as_ref() else {
        return Vec::new();
    };
    let rows = app.agents_page_rows();
    let highlight = app.agents_page_highlight();
    let highlighted = highlight.and_then(|i| rows.get(i));
    let label_cols = label_cols(app, width);
    let row_line = |i: usize| list_row(app, &rows[i], Some(i) == highlight, label_cols, width);
    let placeholder = || {
        vec![model_placeholder_row(
            empty_label(page.filter),
            model_meta_color(),
            width,
        )]
    };
    let list = || {
        if rows.is_empty() {
            placeholder()
        } else {
            (0..rows.len()).map(row_line).collect()
        }
    };
    let window = |max: usize| {
        if rows.is_empty() {
            return placeholder_window(&placeholder(), max);
        }
        let (above, range, below) = list_window(rows.len(), highlight.unwrap_or_default(), max);
        (above, range.map(row_line).collect(), below)
    };
    let title = || vec![super::header::page_title_line(AGENTS_TITLE, width)];
    let header = || picker_header(AGENTS_TITLE, AGENTS_SUBTITLE, width);
    let tabs = || vec![tabs_line(app, page, width)];
    let hint = || vec![hint_line(highlighted, width)];
    // As many rows as the terminal leaves, under the title and the tabs.
    let windowed = || {
        let max = usize::from(height)
            .saturating_sub(AGENTS_WINDOW_CHROME)
            .max(1);
        let (above, shown, below) = window(max);
        let mut lines = vec![model_rule(width)];
        lines.extend(title());
        lines.extend(tabs());
        lines.extend(model_compact_list(above, shown, below, width));
        lines.extend(hint());
        lines.push(model_rule(width));
        lines
    };
    let title_line = super::header::page_title_line(AGENTS_TITLE, width);
    let tail = hint();
    first_page_that_fits(
        height,
        &[
            &|| {
                framed(
                    vec![
                        header(),
                        tabs(),
                        list(),
                        detail(app, highlighted, width),
                        hint(),
                    ],
                    width,
                )
            },
            &|| framed(vec![header(), tabs(), list(), hint()], width),
            &|| framed(vec![title(), tabs(), list(), hint()], width),
            &windowed,
            &|| compact_page(height, &title_line, &window, &tail, width),
        ],
    )
}

/// The rows the page's own frame occupies — the built page's line count
/// ([`agents_view_lines`]). What [`agents_page_height`] reserves under the
/// strip, and what `render_live` hands [`render_agents_page`].
pub(super) fn agents_menu_rows(app: &App, width: u16, height: u16) -> u16 {
    u16::try_from(agents_view_lines(app, width, height).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height when the agent command center is open, or
/// `None` when it isn't (the caller then falls back to `live_height`). Like
/// every sibling page it replaces the composer, and only the composer.
/// Clamped to the terminal height.
#[must_use]
pub fn agents_page_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.agents_page.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        agents_menu_rows(app, width, term_height),
        term_height,
    ))
}

/// Render the agent command center into the live region, in place of the
/// composer — bottom-anchored, so a squeezed area keeps the rows, the hint
/// and the closing rule on screen (`docs/architecture/view-flow.md`). Pure —
/// `render_live` paints this. See `docs/agents/agent-command-center.md`.
pub fn render_agents_page(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        agents_view_lines(app, area.width, area.height),
    );
}
