//! When the live region next changes with the clock alone: the frame the draw
//! tick re-arms. See `docs/performance/idle-cpu.md`.
//!
//! The loop draws when something happens — a key, a streamed chunk, a
//! worker's answer, each booking its own frame — and at the frames booked
//! here, for what moves with no event at all. Only the status line moves all
//! the time (its spinner, the verb's shimmer, the timer), so only it, and the
//! `/spinner` picker's preview of it, keeps the ~30 fps chain. Everything else
//! moves rarely — a bullet blinks twice a second, a counter turns once a
//! second — and books the one frame at which it next changes; a region with
//! nothing moving books none. A permission prompt left waiting while its user
//! is away costs nothing until they are back.

use super::model_view::model_age_change_in;
use super::theme::{STATUS_FRAME_INTERVAL, TOOL_BACKGROUND_HINT_DELAY};
use super::tool::tool_pulse_edge_in;
use super::*;
use crate::app::elapsed_change_in;

/// How long until what the inline live region shows next changes **with the
/// clock alone** — the frame the draw tick re-arms — or `None` when nothing
/// on screen moves until an event arrives.
///
/// Asked after a draw, of the clocks that draw injected ([`App::set_pulse`],
/// [`App::set_command_elapsed`], the roster's and the shells' runtimes), so
/// the frame lands on the change or just past it, never short of it.
///
/// - **None** under an overlay, or with nothing that animates
///   ([`App::wants_animation_frames`]).
/// - **The question modal** books none: its countdown books its own frames
///   (`docs/tools/ask.md`).
/// - **The permission prompt** is a still frame, its context drawn at rest:
///   it books only the live agent group's next blink above it, and the open
///   group's row stepping on through the calls it holds.
/// - **The status cadence**, [`STATUS_FRAME_INTERVAL`], while a turn's status
///   line is on screen, and for the `/spinner` picker's preview of it.
/// - **Otherwise the soonest change on screen**: the next blink of a bullet,
///   the next turn of a running command's `(Ns)`, of a running agent's roster
///   counter or of the watched shell's runtime, the moment the Ctrl+B hint
///   joins a running command, and the second an open `/model` picker's lists
///   read older (`updated 2h ago`).
#[must_use]
pub fn animation_frame_in(app: &App) -> Option<Duration> {
    if !app.wants_animation_frames() || app.ask().is_some() {
        return None;
    }
    if app.permission().is_some() {
        return permission_frame_in(app);
    }
    if app.spinner_picker.is_some() || strip_has_status(app) {
        return Some(STATUS_FRAME_INTERVAL);
    }
    let blink = strip_blinks(app).then(|| tool_pulse_edge_in(app.pulse()));
    [
        blink,
        command_tick_in(app),
        hint_in(app),
        roster_tick_in(app),
        center_tick_in(app),
        shell_tick_in(app),
        app.model_picker.as_ref().and_then(model_age_change_in),
    ]
    .into_iter()
    .flatten()
    .min()
}

/// The permission prompt's frames. Its context is drawn at rest
/// (`docs/rendering/tool-pulse.md`) — an agent view's is that agent's own queue,
/// nothing more — but for two things in the main view's: the live agent
/// group, whose bullet blinks while its agents work, and the open group's
/// `⎿` row, which steps on through the calls it holds on the frame clock
/// the pulse is (`docs/tools/tool-groups.md` *The hint row*).
fn permission_frame_in(app: &App) -> Option<Duration> {
    if app.viewed_agent().is_some() {
        return None;
    }
    let blink = live_agent_group_shown(app).then(|| tool_pulse_edge_in(app.pulse()));
    let step = app.group_hint_step_in(false, app.pulse());
    blink.into_iter().chain(step).min()
}

/// Whether the round's live agent group draws its cell: it names an agent
/// still on the roster (`agent::live_agent_group_lines`).
fn live_agent_group_shown(app: &App) -> bool {
    app.agent_group()
        .is_some_and(|live| live.ids.iter().any(|id| app.agent(id).is_some()))
}

/// Whether a bullet blinks in a strip with no status line — a running
/// call's, the live agent group's, the open group's, a thought's, a `write`
/// still being generated's — read off what the strip's live cells are built
/// from (`live::build_live_cells`). A `!` command's one `⎿ Running… (Ns)` row
/// has no bullet.
fn strip_blinks(app: &App) -> bool {
    let running = |mut queue: std::collections::vec_deque::Iter<'_, ToolCall>| {
        queue.any(|tool| tool.status == ToolStatus::Running && !tool.shell)
    };
    if let Some(run) = app.viewed_agent() {
        return running(run.tool_queue.iter())
            || run.drafts().previews().next().is_some()
            || run.live_thought().is_some();
    }
    live_agent_group_shown(app)
        || running(app.tool_queue().iter())
        || app.tool_drafts().previews().next().is_some()
        || app.tool_group_range().is_some()
        || app.live_thought().is_some()
}

/// The next turn of a running command's own `(Ns)` — the `!` command's row,
/// or the clock row of a call running in the viewed agent's strip.
fn command_tick_in(app: &App) -> Option<Duration> {
    let elapsed = match app.viewed_agent() {
        Some(run) => run.command_elapsed,
        None => app.command_elapsed(),
    }?;
    Some(elapsed_change_in(elapsed))
}

/// The moment the `(ctrl+b to run in background)` hint joins the main
/// strip's running command, [`TOOL_BACKGROUND_HINT_DELAY`] into its run
/// (`docs/tools/background.md`). An agent's view shows that agent's strip.
fn hint_in(app: &App) -> Option<Duration> {
    if app.viewed_agent().is_some() {
        return None;
    }
    let elapsed = app.background_hint_elapsed()?;
    TOOL_BACKGROUND_HINT_DELAY
        .checked_sub(elapsed)
        .filter(|wait| !wait.is_zero())
}

/// The next turn of a running agent's roster counter, its row's
/// `{elapsed}` (`docs/agents/agent-tool.md`). A settled row's counter is
/// stopped. A composer-replacing page hides the roster, and the frames it
/// books then are spare ones — a page open over agents at work is rare, and
/// the counters are back the moment it closes.
fn roster_tick_in(app: &App) -> Option<Duration> {
    app.visible_agents()
        .into_iter()
        .filter(|run| !run.status.is_final())
        .map(|run| elapsed_change_in(run.runtime))
        .min()
}

/// The next turn of an elapsed on the agent command center: main's row,
/// and each other conversation's whose turn runs. The page's agents tick
/// with the roster ([`roster_tick_in`]), and on the main screen the status
/// line above it animates anyway; main's is for a page opened over an
/// agent's session view, where nothing else counts main's clock
/// (`docs/agents/command-center.md`). Another conversation's elapsed is the
/// boundary's, refreshed before each draw
/// (`docs/sessions/live-conversations.md`).
fn center_tick_in(app: &App) -> Option<Duration> {
    app.agent_center.as_ref()?;
    let main = app.status().map(|status| elapsed_change_in(status.elapsed));
    let others = app
        .other_conversations()
        .iter()
        .filter_map(|live| live.elapsed)
        .map(elapsed_change_in);
    main.into_iter().chain(others).min()
}

/// The next turn of the Runtime the ↓ manager's details page shows for the
/// shell it watches (`docs/tools/background.md`). The list page is still.
fn shell_tick_in(app: &App) -> Option<Duration> {
    let Some(BackgroundView::Details { id }) = &app.background_view else {
        return None;
    };
    app.background_shell(id)
        .map(|shell| elapsed_change_in(shell.runtime))
}
