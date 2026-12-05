//! The agents overview (`←` for agents): a page in place of the composer
//! that lists every session this process runs — the main session, then each
//! subagent in launch order — with what each one is doing, for
//! [`App::switch_session`](crate::app::App::switch_session) to switch
//! between. See `docs/agents/agents-overview.md`.
//!
//! The `/export` frame (rules, the title, blocks joined by single blank
//! rows) around one entry per session: the footer roster's own row
//! ([`roster_session_row`] — the `❯` on the selection, the filled `●` on the
//! session in view, a settled agent's bullet in green or red, its clock and
//! its tokens) over the live tree's `⎿` row saying what that session is
//! doing ([`agent_activity_row`]). On a short terminal the page sheds rows
//! before it would flow ([`RUNGS`]), the selection and the hint going last,
//! so the row Enter acts on stays on screen.

use super::agent::{
    agent_activity_row, agent_count_phrase, agent_status_color, roster_session_row,
};
use super::model_view::{
    first_page_that_fits, model_placeholder_row, model_rule, model_wrapped_rows,
};
use super::theme::*;
use super::tool::shown_args;
use super::wrap::{clamp_spans, cols};
use super::*;

use crate::agents::AgentRun;
use crate::app::SessionTarget;

/// What one rung of the page keeps (`docs/architecture/view-flow.md` *A page
/// that sheds rows before it flows*).
#[derive(Clone, Copy)]
struct Rung {
    /// The title over the count.
    header: bool,
    /// Each entry's second row: what that session is doing.
    activity: bool,
    /// How many entries, windowed around the selection.
    entries: usize,
    /// The line naming Alt+← / Alt+→.
    cycle: bool,
}

/// The page's rungs, most complete first. What a switch does not need
/// yields first: the Alt+←/→ line, then the activity rows, then every entry
/// but the selection, then the title. The selection and the hint stay on
/// every rung.
const RUNGS: [Rung; 5] = [
    Rung {
        header: true,
        activity: true,
        entries: AGENTS_OVERVIEW_MAX_SESSIONS,
        cycle: true,
    },
    Rung {
        header: true,
        activity: true,
        entries: AGENTS_OVERVIEW_MAX_SESSIONS,
        cycle: false,
    },
    Rung {
        header: true,
        activity: false,
        entries: AGENTS_OVERVIEW_MAX_SESSIONS,
        cycle: false,
    },
    Rung {
        header: true,
        activity: false,
        entries: 1,
        cycle: false,
    },
    Rung {
        header: false,
        activity: false,
        entries: 1,
        cycle: false,
    },
];

/// One session's first row: the footer roster's own row
/// ([`roster_session_row`]) at the page's inset, cut to the width. `run` is
/// `None` for the main session.
fn entry_title(run: Option<&AgentRun>, selected: bool, viewed: bool, width: u16) -> Line<'static> {
    let inset = u16::try_from(cols(MODEL_INDENT)).unwrap_or(u16::MAX);
    let row = roster_session_row(run, selected, viewed, width.saturating_sub(inset));
    let mut spans = vec![Span::raw(MODEL_INDENT)];
    spans.extend(row.spans);
    clamp_spans(spans, width as usize)
}

/// One session's second row, under its label: what it is doing, drawn as
/// the live tree draws an agent's state ([`agent_activity_row`]). Main says
/// `Working…` while its turn runs — an agent's own word for the same state
/// — else `Ready`. An agent says what its tree row says
/// ([`AgentRun::activity_shown`]: its newest call or update,
/// `Initializing…`, or the status it settled on), in red once it failed or
/// was stopped ([`agent_status_color`]).
fn entry_activity(app: &App, run: Option<&AgentRun>, width: u16) -> Line<'static> {
    let (activity, color) = match run {
        None if app.turn_active() => (AGENTS_OVERVIEW_MAIN_WORKING.to_string(), tool_dim_color()),
        None => (AGENTS_OVERVIEW_MAIN_READY.to_string(), tool_dim_color()),
        Some(run) => (
            run.activity_shown(|name, args| shown_args(name, args, app.path_display())),
            agent_status_color(run.status),
        ),
    };
    let prefix = format!("{MODEL_INDENT}{AGENT_LIST_INDENT}{TOOL_RESULT_PREFIX}");
    clamp_spans(
        agent_activity_row(&prefix, &activity, color, width).spans,
        width as usize,
    )
}

/// The dim count under the title: `2 agents · 1 running`, the running
/// clause left off once every agent has settled.
fn count_line(agents: &[&AgentRun], width: u16) -> Line<'static> {
    let mut text = agent_count_phrase(agents.len());
    let running = agents.iter().filter(|run| !run.status.is_final()).count();
    if running > 0 {
        text.push_str(&format!("{FOOTER_SEPARATOR}{running} running"));
    }
    model_placeholder_row(&text, model_meta_color(), width)
}

/// The hint for what the selection is: the main session, a running agent
/// (`x to stop`), or a settled one (`x to clear`).
fn hint(selected: Option<&AgentRun>) -> &'static str {
    match selected {
        None => AGENTS_OVERVIEW_HINT_MAIN,
        Some(run) if run.status.is_final() => AGENTS_OVERVIEW_HINT_SETTLED,
        Some(_) => AGENTS_OVERVIEW_HINT_RUNNING,
    }
}

/// Whether `run` — `None` for the main session — is the session `target`
/// names.
fn names(target: &SessionTarget, run: Option<&AgentRun>) -> bool {
    match (target, run) {
        (SessionTarget::Main, None) => true,
        (SessionTarget::Agent(id), Some(run)) => run.id == *id,
        _ => false,
    }
}

/// The page at one rung: the blocks it keeps, joined by exactly one blank
/// row between the family's rules (`docs/architecture/view-flow.md` *The
/// frame hugs its content*).
fn page(app: &App, selected: &SessionTarget, width: u16, rung: Rung) -> Vec<Line<'static>> {
    let agents = app.visible_agents();
    // The sessions in `App::session_targets` order: main, then the roster.
    let sessions: Vec<Option<&AgentRun>> = std::iter::once(None)
        .chain(agents.iter().copied().map(Some))
        .collect();
    let index = sessions
        .iter()
        .position(|run| names(selected, *run))
        .unwrap_or(0);
    let in_view = app.session_in_view();
    let offset = menu_window(sessions.len(), index, rung.entries);
    let mut entries = Vec::new();
    for (i, run) in sessions.iter().enumerate().skip(offset).take(rung.entries) {
        entries.push(entry_title(*run, i == index, names(&in_view, *run), width));
        if rung.activity {
            entries.push(entry_activity(app, *run, width));
        }
    }

    let mut blocks: Vec<Vec<Line<'static>>> = Vec::new();
    if rung.header {
        blocks.push(vec![
            super::header::page_title_line(AGENTS_OVERVIEW_TITLE, width),
            count_line(&agents, width),
        ]);
    }
    blocks.push(entries);
    if rung.cycle {
        blocks.push(model_wrapped_rows(
            AGENTS_OVERVIEW_CYCLE,
            model_meta_color(),
            width,
        ));
    }
    blocks.push(vec![model_placeholder_row(
        hint(sessions.get(index).copied().flatten()),
        model_meta_color(),
        width,
    )]);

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

/// The whole framed page as lines — the first of the page's rungs (`RUNGS`)
/// whose rows fit `term_height`, the last one when none does (it then
/// bottom-anchors and flows its top like any framed page). What
/// [`render_agents_overview`] paints, what [`agents_overview_height`]
/// reserves and what the cursor seat reads, so the reserved height and the
/// painted rows never disagree. Empty when the page is closed.
#[must_use]
pub fn agents_overview_lines(app: &App, width: u16, term_height: u16) -> Vec<Line<'static>> {
    let Some(overview) = app.agents_overview.as_ref() else {
        return Vec::new();
    };
    let builds = RUNGS.map(|rung| move || page(app, &overview.selected, width, rung));
    let pages: Vec<&dyn Fn() -> Vec<Line<'static>>> = builds
        .iter()
        .map(|build| build as &dyn Fn() -> Vec<Line<'static>>)
        .collect();
    first_page_that_fits(term_height, &pages)
}

/// The rows the page's own frame occupies: the built page's line count
/// ([`agents_overview_lines`]).
pub(super) fn agents_overview_rows(app: &App, width: u16, term_height: u16) -> u16 {
    u16::try_from(agents_overview_lines(app, width, term_height).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height while the overview is open, or `None` when
/// it isn't (the caller then falls back to [`live_height`]). Like every
/// composer-replacing page it replaces the composer and only the composer:
/// the streaming strip keeps its rows above it, so opening the page mid-turn
/// hides nothing that is running. Clamped to the terminal height.
#[must_use]
pub fn agents_overview_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.agents_overview.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        agents_overview_rows(app, width, term_height),
        term_height,
    ))
}

/// Render the **inline** agents overview into the live region, in place of
/// the composer — bottom-anchored, so a terminal too short even for the
/// last rung keeps the selection and the hint on screen while the skipped
/// top flows into scrollback (`docs/architecture/view-flow.md`). Pure —
/// `render_live` paints this.
pub fn render_agents_overview(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        agents_overview_lines(app, area.width, area.height),
    );
}
