//! The agent command center page. See `docs/agents/command-center.md`.
//!
//! A menu built from its siblings: the ↓ manager's list
//! ([`super::background_view`]) — running things to view and stop, the `❯`
//! on the highlighted row, the spoken hint — in `/worktree`'s frame and
//! shedding ([`super::worktree_view`]), under `/plugins`' tab strip
//! ([`chip_strip`]). Two blocks of rows: the conversation on screen and the
//! agents it started, then the other conversations of this directory, live
//! and saved (`docs/sessions/live-conversations.md`).
//! [`agent_center_view_lines`] builds the whole framed body line by line, so
//! the height is content-driven and falls out as `lines.len()`; on a
//! terminal too short for it the details yield first, then the rows window
//! round the highlight (`first_page_that_fits`,
//! `docs/architecture/view-flow.md`).

use super::model_view::{
    chip_strip, compact_page, first_page_that_fits, list_window, model_compact_list,
    model_placeholder_row, model_rule, model_wrapped_rows, picker_header, placeholder_window,
};
use super::theme::*;
use super::tool::shown_args;
use super::wrap::{clamp_spans, cols, ellipsize};
use super::*;

use crate::app::{AgentCenterRow, AgentCenterStatus, AgentCenterTab, CenterSession};

/// A page's blocks, joined by [`framed`].
type Blocks = Vec<Vec<Line<'static>>>;

/// The rows a windowed list spends on everything but its rows: the two
/// rules, the title, the tab strip, the two overflow slots and the hint.
const WINDOW_CHROME: usize = 7;

/// Every status word, for the status column's width.
const STATUSES: [AgentCenterStatus; 7] = [
    AgentCenterStatus::NeedsInput,
    AgentCenterStatus::Working,
    AgentCenterStatus::Ready,
    AgentCenterStatus::Done,
    AgentCenterStatus::Failed,
    AgentCenterStatus::Stopped,
    AgentCenterStatus::Inactive,
];

/// Join `blocks` between the family's rules with exactly one blank row
/// between two of them, so none ever stacks and none hugs a rule
/// (`docs/architecture/view-flow.md` *The frame hugs its content*). An
/// empty block takes no row.
fn framed(blocks: Blocks, width: u16) -> Vec<Line<'static>> {
    let mut lines = vec![model_rule(width)];
    for (i, block) in blocks.into_iter().filter(|b| !b.is_empty()).enumerate() {
        if i > 0 {
            lines.push(Line::default());
        }
        lines.extend(block);
    }
    lines.push(model_rule(width));
    lines
}

/// Which of a row's optional columns show at a width, and how wide each is
/// — the same for every row, so no column moves. A shed column is `None`.
#[derive(Debug, Clone, Copy)]
struct Columns {
    kind: Option<usize>,
    status: Option<usize>,
    time: Option<usize>,
}

impl Columns {
    /// The columns every row spends before and around its title.
    fn fixed(self) -> usize {
        let gap = cols(AGENT_CENTER_COLUMN_GAP);
        let mut fixed = cols(MODEL_INDENT) + cols(HOOKS_MARKER) + cols(AGENT_MAIN_BULLET);
        if let Some(kind) = self.kind {
            fixed += kind + gap;
        }
        if let Some(status) = self.status {
            fixed += gap + status;
        }
        if let Some(time) = self.time {
            fixed += gap + time;
        }
        fixed
    }

    /// The columns at `width`, sized from `all` — every row the page could
    /// list, whatever its tab — shedding the kind, then the time, then the
    /// status while the title would be narrower than its minimum.
    fn fit(app: &App, all: &[AgentCenterRow<'_>], width: u16) -> Self {
        let kind = all
            .iter()
            .map(|row| cols(row_kind(row)).min(AGENT_CENTER_KIND_MAX_COLS))
            .max()
            .unwrap_or(0);
        let time = all
            .iter()
            .map(|row| cols(&row_time(app, row)))
            .fold(AGENT_CENTER_TIME_COLS, usize::max);
        let mut columns = Self {
            kind: Some(kind),
            status: Some(status_cols(all)),
            time: Some(time),
        };
        let fits =
            |columns: Self| usize::from(width) >= columns.fixed() + AGENT_CENTER_TITLE_MIN_COLS;
        if fits(columns) {
            return columns;
        }
        columns.kind = None;
        if fits(columns) {
            return columns;
        }
        columns.time = None;
        if fits(columns) {
            return columns;
        }
        columns.status = None;
        columns
    }
}

/// The status column's width: the widest status word any row of `all`
/// could come to show — `Needs input` only beside another live
/// conversation, `Inactive` only beside a saved one — so a row changing
/// state never moves the column.
fn status_cols(all: &[AgentCenterRow<'_>]) -> usize {
    let listed = |pick: fn(&CenterSession<'_>) -> bool| all.iter().any(|row| pick(&row.session));
    let live = listed(|session| matches!(session, CenterSession::Conversation(_)));
    let saved = listed(|session| matches!(session, CenterSession::Saved(_)));
    STATUSES
        .iter()
        .filter(|status| match status {
            AgentCenterStatus::NeedsInput => live,
            AgentCenterStatus::Inactive => saved,
            _ => true,
        })
        .map(|status| cols(status.label()))
        .max()
        .unwrap_or(0)
}

/// What the kind column says: `main`, the agent's type, or `conversation`.
fn row_kind<'a>(row: &AgentCenterRow<'a>) -> &'a str {
    match row.session {
        CenterSession::Main => AGENT_CENTER_MAIN_KIND,
        CenterSession::Agent(run) => run.agent_type.as_str(),
        CenterSession::Conversation(_) | CenterSession::Saved(_) => AGENT_CENTER_CONVERSATION_KIND,
    }
}

/// The main conversation's first message, flattened to one line.
fn first_message(app: &App) -> String {
    crate::session::preview_of(&app.history).unwrap_or_default()
}

/// What the title column says: the thread's title or its first message for
/// main, the description for an agent, the title the boundary or the
/// listing gave another conversation.
fn row_title(app: &App, row: &AgentCenterRow<'_>) -> String {
    match row.session {
        CenterSession::Main => app
            .thread_title()
            .map_or_else(|| first_message(app), str::to_string),
        CenterSession::Agent(run) => run.description.clone(),
        CenterSession::Conversation(live) => live.title.clone(),
        CenterSession::Saved(saved) => saved.title.clone(),
    }
}

/// What the time column says: how long main's or another conversation's
/// turn has run, blank while it is idle; how long an agent ran, live until
/// it settles; how long ago a saved conversation was written, as `/resume`
/// says it (`session::relative_age`).
fn row_time(app: &App, row: &AgentCenterRow<'_>) -> String {
    match row.session {
        CenterSession::Main => app
            .status()
            .map(|status| format_elapsed(status.elapsed.as_secs()))
            .unwrap_or_default(),
        CenterSession::Agent(run) => format_elapsed(run.runtime.as_secs()),
        CenterSession::Conversation(live) => live
            .elapsed
            .map(|elapsed| format_elapsed(elapsed.as_secs()))
            .unwrap_or_default(),
        CenterSession::Saved(saved) => crate::session::relative_age(saved.age_secs),
    }
}

/// Is the row the session on screen? Another conversation never is.
fn in_view(app: &App, row: &AgentCenterRow<'_>) -> bool {
    match row.session {
        CenterSession::Main => app.agent_view.is_none(),
        CenterSession::Agent(run) => app.agent_view.as_deref() == Some(run.id.as_str()),
        CenterSession::Conversation(_) | CenterSession::Saved(_) => false,
    }
}

/// One row: `❯ ● general-purpose  Fetch Warsaw weather   Working  1m 5s` —
/// the marker, kind and title in the accent on the highlighted row, the
/// title bold; the bullet in the roster's colours, amber while a
/// conversation waits for the user; the status and the time dim; an
/// inactive row's title dim.
fn row_line(
    app: &App,
    row: &AgentCenterRow<'_>,
    selected: bool,
    columns: Columns,
    width: u16,
) -> Line<'static> {
    let accent = Style::new().fg(model_selected_color());
    let dim = Style::new().fg(model_meta_color());
    let viewed = in_view(app, row);
    let marker = if selected { HOOKS_MARKER } else { "  " };
    let bullet = if viewed {
        AGENT_MAIN_BULLET
    } else {
        AGENT_ROW_BULLET
    };
    let bullet_style = match row.status {
        AgentCenterStatus::Done => Style::new().fg(tool_ok_color()),
        AgentCenterStatus::Failed | AgentCenterStatus::Stopped => {
            Style::new().fg(tool_fail_color())
        }
        AgentCenterStatus::NeedsInput => Style::new().fg(status_retry_color()),
        _ if viewed => Style::new()
            .fg(tool_output_color())
            .add_modifier(Modifier::BOLD),
        _ => dim,
    };
    let mut spans = vec![
        Span::raw(MODEL_INDENT),
        Span::styled(marker.to_string(), accent),
        Span::styled(bullet.to_string(), bullet_style),
    ];
    if let Some(kind_cols) = columns.kind {
        let kind = ellipsize(row_kind(row), kind_cols);
        let pad = kind_cols.saturating_sub(cols(&kind));
        spans.push(Span::styled(
            format!("{kind}{}{AGENT_CENTER_COLUMN_GAP}", " ".repeat(pad)),
            if selected { accent } else { dim },
        ));
    }
    let room = usize::from(width).saturating_sub(columns.fixed()).max(1);
    let title = ellipsize(&row_title(app, row), room);
    let title_style = if selected {
        accent.add_modifier(Modifier::BOLD)
    } else if row.tab == AgentCenterTab::Inactive {
        dim
    } else {
        Style::new().fg(model_id_color())
    };
    let pad = room.saturating_sub(cols(&title));
    spans.push(Span::styled(title, title_style));
    if columns.status.is_some() || columns.time.is_some() {
        spans.push(Span::raw(" ".repeat(pad)));
    }
    if let Some(width) = columns.status {
        spans.push(Span::styled(
            format!("{AGENT_CENTER_COLUMN_GAP}{:<width$}", row.status.label()),
            dim,
        ));
    }
    if let Some(width) = columns.time {
        spans.push(Span::styled(
            format!("{AGENT_CENTER_COLUMN_GAP}{:>width$}", row_time(app, row)),
            dim,
        ));
    }
    clamp_spans(spans, usize::from(width))
}

/// What an empty tab says in the rows' place.
const fn no_rows(tab: AgentCenterTab) -> &'static str {
    match tab {
        AgentCenterTab::NeedsYou => AGENT_CENTER_NO_NEEDS_YOU,
        AgentCenterTab::Working => AGENT_CENTER_NO_WORKING,
        AgentCenterTab::Inactive => AGENT_CENTER_NO_INACTIVE,
        // `All` always lists main, so it is never empty.
        AgentCenterTab::All | AgentCenterTab::Ready => AGENT_CENTER_NO_READY,
    }
}

/// The tab strip: a chip per tab, each with its count.
fn tab_strip(current: AgentCenterTab, all: &[AgentCenterRow<'_>], width: u16) -> Line<'static> {
    let labels: Vec<String> = AgentCenterTab::ALL
        .iter()
        .map(|tab| {
            let count = all.iter().filter(|row| tab.holds(row.tab)).count();
            format!(" {} ({count}) ", tab.label())
        })
        .collect();
    let index = AgentCenterTab::ALL
        .iter()
        .position(|tab| *tab == current)
        .unwrap_or(0);
    chip_strip(&labels, index, width)
}

/// `text` wrapped dim, at most [`AGENT_CENTER_DETAIL_ROWS`] rows, the last
/// `…`-marked when more was cut — no rows at all for no text.
fn capped_rows(text: &str, width: u16) -> Vec<Line<'static>> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let mut rows = model_wrapped_rows(text, model_meta_color(), width);
    if rows.len() > AGENT_CENTER_DETAIL_ROWS {
        rows.truncate(AGENT_CENTER_DETAIL_ROWS);
        if let Some(last) = rows.last_mut() {
            let shown: String = last
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect();
            *last = model_placeholder_row(
                &format!("{}{TOOL_HEADER_ELLIPSIS}", shown.trim()),
                model_meta_color(),
                width,
            );
        }
    }
    rows
}

/// An agent's facts: its id — named as what it is, `Agent a7k2m9x4q`, so a
/// row with nothing counted yet never reads as a stray word — then its tool
/// uses and its tokens, the counts left out while still at 0.
fn facts(run: &crate::agents::AgentRun) -> String {
    let mut parts = vec![format!("{AGENT_CENTER_ID_LABEL}{}", run.id)];
    if run.tool_uses > 0 {
        let plural = if run.tool_uses == 1 { "" } else { "s" };
        parts.push(format!("{} tool use{plural}", run.tool_uses));
    }
    if run.tokens > 0 {
        let noun = if run.tokens == 1 { "token" } else { "tokens" };
        parts.push(format!(
            "{} {noun}",
            format_token_count(usize::try_from(run.tokens).unwrap_or(usize::MAX))
        ));
    }
    parts.join(FOOTER_SEPARATOR)
}

/// How main's last reply opens: the first line of the newest assistant
/// message on the **main** conversation, whichever session is in view —
/// main's counterpart of a settled agent's answer. Empty until main has
/// said something.
fn last_reply_opening(app: &App) -> String {
    app.history
        .iter()
        .rev()
        .find_map(|item| match item {
            HistoryItem::Message(message)
                if message.role == Role::Assistant && !message.text.trim().is_empty() =>
            {
                Some(rendered_opening(&message.text))
            }
            _ => None,
        })
        .unwrap_or_default()
}

/// `text`'s first line with something on it **as the transcript renders
/// it**, read back as plain text: a reply is markdown, and its markup
/// (`**`, `` ` ``, `#`) styles the text — it is never text to read. Only
/// that line is rendered, so the page's every frame costs one line's render
/// however long the reply ([`AGENT_CENTER_OPENING_COLS`] wide, wider than
/// the two rows the details show).
fn rendered_opening(text: &str) -> String {
    let Some(line) = text.lines().map(str::trim).find(|line| !line.is_empty()) else {
        return String::new();
    };
    super::assistant::assistant_lines(line, AGENT_CENTER_OPENING_COLS, "", model_meta_color())
        .first()
        .map(|row| {
            let text: String = row.spans.iter().map(|span| span.content.as_ref()).collect();
            text.trim().to_string()
        })
        .unwrap_or_default()
}

/// The highlighted row's details: what main said last — its row already
/// names it, so never its title again; for an agent what it is doing, or
/// how it ended, over its facts; for another live conversation what the
/// boundary says it is doing, or how its last reply opens, rendered as
/// main's is; nothing for a saved one.
fn details(app: &App, row: &AgentCenterRow<'_>, width: u16) -> Vec<Line<'static>> {
    let run = match row.session {
        CenterSession::Main => return capped_rows(&last_reply_opening(app), width),
        CenterSession::Conversation(live) if row.status == AgentCenterStatus::Ready => {
            return capped_rows(&rendered_opening(&live.detail), width);
        }
        CenterSession::Conversation(live) => return capped_rows(&live.detail, width),
        CenterSession::Saved(_) => return Vec::new(),
        CenterSession::Agent(run) => run,
    };
    let latest = match row.status {
        AgentCenterStatus::Working => {
            run.activity_shown(|name, args| shown_args(name, args, app.path_display()))
        }
        AgentCenterStatus::Done => run
            .result
            .as_deref()
            .map(rendered_opening)
            .unwrap_or_default(),
        AgentCenterStatus::Failed => run.error.clone().unwrap_or_default(),
        AgentCenterStatus::Stopped => AGENT_CENTER_STOPPED.to_string(),
        AgentCenterStatus::Ready | AgentCenterStatus::NeedsInput | AgentCenterStatus::Inactive => {
            String::new()
        }
    };
    let mut lines = capped_rows(&latest, width);
    lines.push(model_placeholder_row(
        &facts(run),
        model_meta_color(),
        width,
    ));
    lines
}

/// The hint, its clauses saying what each key does on the highlighted row
/// now, whole clauses dropped least needed first until it fits — `Esc to
/// close` always stays. A tab with no rows offers only its tabs and Esc.
fn hint_line(row: Option<&AgentCenterRow<'_>>, width: u16) -> Line<'static> {
    let enter = row.map(|row| match row.session {
        CenterSession::Main | CenterSession::Agent(_) => AGENT_CENTER_HINT_VIEW,
        CenterSession::Conversation(_) => AGENT_CENTER_HINT_SWITCH,
        CenterSession::Saved(_) => AGENT_CENTER_HINT_OPEN,
    });
    // The key arm's own predicate (`AgentCenterRow::stoppable`), so the hint
    // never offers what `x` won't do.
    let x = row.and_then(|row| match row.session {
        _ if row.stoppable() => Some(AGENT_CENTER_HINT_STOP),
        CenterSession::Agent(_) => Some(AGENT_CENTER_HINT_CLEAR),
        CenterSession::Conversation(_) => Some(AGENT_CENTER_HINT_CLOSE_ROW),
        CenterSession::Main | CenterSession::Saved(_) => None,
    });
    let on_a_row = row.is_some();
    // (clause, drop rank — lowest goes first; `None` never goes)
    let clauses: [(Option<&str>, Option<u8>); 5] = [
        (on_a_row.then_some(AGENT_CENTER_HINT_MOVE), Some(1)),
        (enter, Some(3)),
        (x, Some(2)),
        (Some(AGENT_CENTER_HINT_FILTER), Some(0)),
        (Some(AGENT_CENTER_HINT_CLOSE), None),
    ];
    let room = usize::from(width).saturating_sub(cols(MODEL_INDENT));
    let mut dropped = 0u8;
    loop {
        let text = clauses
            .iter()
            .filter(|(clause, rank)| clause.is_some() && rank.is_none_or(|rank| rank >= dropped))
            .filter_map(|(clause, _)| *clause)
            .collect::<Vec<_>>()
            .join(FOOTER_SEPARATOR);
        if cols(&text) <= room || dropped > 3 {
            return model_placeholder_row(&text, model_meta_color(), width);
        }
        dropped += 1;
    }
}

/// The framed page as lines — on a terminal `height` rows tall, the first
/// of its pages that fits (`first_page_that_fits`): the whole page; without
/// the details; the title, the strip and a window of the rows between the
/// `↑`/`↓` slots; then the compact ladder with the title in the search
/// line's seat. What [`render_agent_center`] paints (bottom-anchored) and
/// [`agent_center_height`] reserves, so the two never disagree. Empty when
/// the page is closed.
#[must_use]
pub fn agent_center_view_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    let Some(center) = app.agent_center.as_ref() else {
        return Vec::new();
    };
    let all = app.agent_center_rows(AgentCenterTab::All);
    let rows = app.agent_center_rows(center.tab);
    let selected = app.agent_center_selected();
    let columns = Columns::fit(app, &all, width);
    let row = |i: usize| row_line(app, &rows[i], Some(i) == selected, columns, width);
    let placeholder = || model_placeholder_row(no_rows(center.tab), model_meta_color(), width);
    let header = || picker_header(AGENT_CENTER_TITLE, AGENT_CENTER_BLURB, width);
    let strip = || vec![tab_strip(center.tab, &all, width)];
    // This conversation's rows, then the others' (`framed` drops an empty
    // block, so a page of one block has no blank between).
    let others = rows
        .iter()
        .position(|row| {
            matches!(
                row.session,
                CenterSession::Conversation(_) | CenterSession::Saved(_)
            )
        })
        .unwrap_or(rows.len());
    let row_blocks = || {
        if rows.is_empty() {
            vec![vec![placeholder()], Vec::new()]
        } else {
            vec![
                (0..others).map(row).collect(),
                (others..rows.len()).map(row).collect(),
            ]
        }
    };

    let highlighted = selected.and_then(|i| rows.get(i));
    let details = || highlighted.map_or_else(Vec::new, |row| details(app, row, width));
    let hint = || vec![hint_line(highlighted, width)];
    let page = |detail_rows: Vec<Line<'static>>| {
        let mut blocks = vec![header(), strip()];
        blocks.extend(row_blocks());
        blocks.extend([detail_rows, hint()]);
        framed(blocks, width)
    };
    let window = |max: usize| {
        if rows.is_empty() {
            return placeholder_window(&[placeholder()], max);
        }
        let (above, range, below) = list_window(rows.len(), selected.unwrap_or(0), max);
        (above, range.map(row).collect::<Vec<_>>(), below)
    };
    let windowed = || {
        let max = usize::from(height).saturating_sub(WINDOW_CHROME).max(1);
        let (above, rows, below) = window(max);
        let mut lines = vec![model_rule(width)];
        lines.push(super::header::page_title_line(AGENT_CENTER_TITLE, width));
        lines.extend(strip());
        lines.extend(model_compact_list(above, rows, below, width));
        lines.extend(hint());
        lines.push(model_rule(width));
        lines
    };
    let title_line = super::header::page_title_line(AGENT_CENTER_TITLE, width);
    let tail = hint();
    first_page_that_fits(
        height,
        &[
            &|| page(details()),
            &|| page(Vec::new()),
            &windowed,
            &|| compact_page(height, &title_line, &window, &tail, width),
        ],
    )
}

/// The rows the page's own frame occupies on a terminal `height` rows tall
/// — the built page's line count ([`agent_center_view_lines`]). What
/// [`agent_center_height`] reserves under the strip, and what `render_live`
/// hands [`render_agent_center`].
pub(super) fn agent_center_menu_rows(app: &App, width: u16, height: u16) -> u16 {
    u16::try_from(agent_center_view_lines(app, width, height).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height while the page is open, or `None` when it
/// isn't. Like every sibling page it replaces the composer — and only the
/// composer: the strip keeps its rows above it. Clamped to the terminal
/// height.
#[must_use]
pub fn agent_center_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.agent_center.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        agent_center_menu_rows(app, width, term_height),
        term_height,
    ))
}

/// Render the page into the live region, in place of the composer —
/// bottom-anchored, so a squeezed area keeps the rows, the hint and the
/// closing rule on screen while the skipped top flows into scrollback
/// (`docs/architecture/view-flow.md`). Pure — `render_live` paints this.
pub fn render_agent_center(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        agent_center_view_lines(app, area.width, area.height),
    );
}
