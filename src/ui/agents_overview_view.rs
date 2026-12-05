//! The ← agents overview page: every conversation the screen can show — the
//! lead's and each subagent's — over what each is doing right now, with the
//! highlight Enter switches to. See `docs/agents/agents-overview.md`.

use super::agent::{agent_activity_row, agent_status_color, roster_session_row};
use super::model_view::model_rule;
use super::theme::*;
use super::tool::shown_args;
use super::wrap::{cols, truncate_cols};
use super::*;
use crate::app::SessionRef;

/// A dim line at the page's inset, cut to the width.
fn inset_dim_line(text: &str, width: u16) -> Line<'static> {
    let room = (width as usize)
        .saturating_sub(cols(AGENTS_OVERVIEW_INDENT))
        .max(1);
    Line::from(vec![
        Span::raw(AGENTS_OVERVIEW_INDENT),
        Span::styled(truncate_cols(text, room), Style::new().fg(tool_dim_color())),
    ])
}

/// How many sessions the page lists at once on a `height`-row terminal: as
/// many as fit under its frame, two rows each, at most
/// [`AGENTS_OVERVIEW_MAX_SESSIONS`] — and always one, so a terminal too
/// short for even that still shows the highlight (the page then flows).
///
/// Monotone in `height` on purpose: the region is sized from the page built
/// at the terminal's height, and the paint rebuilds it at the region's, so
/// the page that fit the one must be the page the other builds.
fn sessions_that_fit(height: u16) -> usize {
    (usize::from(height).saturating_sub(AGENTS_OVERVIEW_CHROME_ROWS) / 2)
        .clamp(1, AGENTS_OVERVIEW_MAX_SESSIONS)
}

/// Every line of the open overview, top rule to bottom rule — the single
/// source the height counts ([`agents_overview_height`]), the paint draws
/// ([`render_agents_overview`]) and the flow commits. Empty while the page
/// is closed.
///
/// Under the title, the roster's counts; then each session as the footer
/// roster draws it ([`roster_session_row`] — the `❯` on the highlight, the
/// filled `●` on the session on screen) over a `⎿` row saying what it is
/// doing: the lead's `Working…` or `Idle`, an agent's live activity or how
/// it settled. A roster longer than the terminal allows is windowed round
/// the highlight. Last, the key hints for the highlighted row.
pub(super) fn agents_overview_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    let Some(overview) = app.agents_overview() else {
        return Vec::new();
    };
    let sessions = app.sessions();
    let selected = sessions
        .iter()
        .position(|session| session == overview.selected())
        .unwrap_or(0);
    let agents = app.visible_agents();
    let running = agents.iter().filter(|run| !run.status.is_final()).count();
    let plural = if agents.len() == 1 { "" } else { "s" };
    let mut counts = format!("{} agent{plural}", agents.len());
    if running > 0 {
        counts.push_str(&format!("{FOOTER_SEPARATOR}{running} running"));
    }
    let mut lines = vec![
        model_rule(width),
        super::header::page_title_line(AGENTS_OVERVIEW_TITLE, width),
        inset_dim_line(&counts, width),
        Line::default(),
    ];
    let viewed = app.viewed_session();
    let row_width = width.saturating_sub(u16::try_from(cols(AGENTS_OVERVIEW_INDENT)).unwrap_or(0));
    let activity_prefix =
        format!("{AGENTS_OVERVIEW_INDENT}{AGENT_LIST_INDENT}{TOOL_RESULT_PREFIX}");
    let fit = sessions_that_fit(height);
    for (i, session) in sessions
        .iter()
        .enumerate()
        .skip(menu_window(sessions.len(), selected, fit))
        .take(fit)
    {
        let run = match session {
            SessionRef::Main => None,
            SessionRef::Agent(id) => match app.agent(id) {
                Some(run) => Some(run),
                None => continue,
            },
        };
        let mut name = roster_session_row(run, i == selected, *session == viewed, row_width);
        name.spans.insert(0, Span::raw(AGENTS_OVERVIEW_INDENT));
        lines.push(name);
        let (activity, color) = match run {
            None if app.turn_active() => {
                (AGENTS_OVERVIEW_MAIN_WORKING.to_string(), tool_dim_color())
            }
            None => (AGENTS_OVERVIEW_MAIN_IDLE.to_string(), tool_dim_color()),
            Some(run) => (
                run.activity_shown(|name, args| shown_args(name, args, app.path_display())),
                agent_status_color(run.status),
            ),
        };
        lines.push(agent_activity_row(
            &activity_prefix,
            &activity,
            color,
            width,
        ));
    }
    let hint = match &sessions[selected] {
        SessionRef::Main => AGENTS_OVERVIEW_HINT_MAIN,
        SessionRef::Agent(id) if app.agent(id).is_some_and(|run| run.status.is_final()) => {
            AGENTS_OVERVIEW_HINT_AGENT_DONE
        }
        SessionRef::Agent(_) => AGENTS_OVERVIEW_HINT_AGENT,
    };
    lines.push(Line::default());
    lines.push(inset_dim_line(hint, width));
    lines.push(model_rule(width));
    lines
}

/// The rows the overview's own frame occupies at `height` — the built page's
/// line count, so the height and the paint agree by construction.
pub(super) fn agents_overview_rows(app: &App, width: u16, height: u16) -> u16 {
    u16::try_from(agents_overview_lines(app, width, height).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height while the ← agents overview is open, or
/// `None` while it isn't (the caller then falls back to [`live_height`]). Like
/// the ↓ manager band it **replaces** the composer — and only the composer:
/// the streaming strip keeps its rows above it, so opening the overview
/// mid-turn never hides the lead's running turn. Clamped to the terminal.
#[must_use]
pub fn agents_overview_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.agents_overview()?;
    Some(super::layout::view_height(
        app,
        width,
        agents_overview_rows(app, width, term_height),
        term_height,
    ))
}

/// Paint the ← agents overview into its body of the live region,
/// bottom-anchored like every framed page, so a squeezed terminal keeps the
/// highlight and the key hints on screen while the top flows into
/// scrollback (`docs/architecture/view-flow.md`).
pub fn render_agents_overview(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        agents_overview_lines(app, area.width, area.height),
    );
}
