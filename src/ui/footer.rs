//! The live region's last rows: the session footer — the model row over the
//! workspace row — and everything that takes the model row's place (the
//! Ctrl+R search line, the `!` shell hint, the backtrack hint, the roster's
//! hints and the goal editor), plus the toast above the box and the
//! queued-message rows.
//! See `docs/screen/footer.md`, `docs/screen/toast.md`, `docs/input/queue.md`.
//! Goal controls and status follow `docs/slash-commands/goal.md`.

use super::layout::field_tail;
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize_middle, ellipsize_path, truncate_cols};
use super::*;
use crate::goal::{Goal, GoalStatus};
use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

/// How many rows the pending messages occupy in the strip at `width`: the total
/// wrapped height of every one of them (each styled like a user message),
/// uncapped — the whole backlog shows, codex-style; 0 when nothing is pending.
/// [`live_height`] reserves this and [`render_live`] paints exactly this many —
/// the two must agree (both go through [`queued_lines`], so they can't drift).
/// `live_height`'s terminal-height clamp still bounds the region as a whole.
#[must_use]
pub fn queued_rows(app: &App, width: u16) -> u16 {
    // Saturating: the queue is uncapped, and a plain `as` cast would silently
    // wrap a >65,535-row backlog into a tiny (wrong) height.
    with_queued_lines(app, width, |lines| {
        lines.len().min(usize::from(u16::MAX)) as u16
    })
}

/// The frame's memoized pending rows: `queued_lines`'s build, kept until
/// something it reads changes.
struct QueuedMemo {
    /// A fingerprint of every input [`build_queued_lines`] reads — the width,
    /// which conversation is on screen, and the exact text of both its pending
    /// sets. Content-derived rather than a mutation counter on purpose: the
    /// queues are plain fields several modules (and the whole test tree) write
    /// directly, so a counter would be one forgotten bump away from painting
    /// rows that are no longer there.
    signature: u64,
    lines: Vec<Line<'static>>,
}

thread_local! {
    /// One memo per thread: the loop draws on one, and each test thread gets
    /// its own (a fingerprint match means the *inputs* match, so a shared
    /// entry could only ever serve identical rows anyway).
    static QUEUED_MEMO: RefCell<Option<QueuedMemo>> = const { RefCell::new(None) };
    /// How many times the rows have actually been **built** on this thread —
    /// the memo's own test hook (see [`queued_builds`]).
    static QUEUED_BUILDS: Cell<u64> = const { Cell::new(0) };
}

/// How many times [`queued_lines`] has built its rows on this thread, as
/// opposed to answering from the memo. The property the memo exists for is a
/// *cost*, and a cost is only pinned by counting it.
#[cfg(test)]
#[must_use]
pub(crate) fn queued_builds() -> u64 {
    QUEUED_BUILDS.with(Cell::get)
}

/// Run `f` over the pending rows, building them only when the memo's
/// fingerprint has moved.
///
/// **Why this is memoized at all.** `queued_lines` is reached six or seven
/// times per draw — [`live_height`] and [`preview_budget`]'s row sums,
/// [`cursor_position`]'s seat, `render_live`'s layout, and its paint — and
/// each build word-wraps and styles the *whole* backlog. While a turn runs the
/// draw tick re-arms every 32 ms, so a growing queue re-rendered rows that had
/// not changed since the last keystroke about two hundred times a second.
/// Measured on a stalled turn with fifty ~530-character messages queued: **75
/// CPU ticks per five idle seconds against a 6-tick empty-queue baseline** —
/// 15% of a core spent on a screen holding still, which is what "pressing Tab
/// with a message again and again lags the TUI" was. One build now serves the
/// whole frame: **13 ticks** on the same workload, the queue's own cost down
/// from 69 to 7.
fn with_queued_lines<T>(app: &App, width: u16, f: impl FnOnce(&[Line<'static>]) -> T) -> T {
    let signature = queued_signature(app, width);
    let stale = QUEUED_MEMO.with(|memo| {
        memo.borrow()
            .as_ref()
            .is_none_or(|entry| entry.signature != signature)
    });
    if stale {
        // Built outside the cell's borrow: nothing in the builder may re-enter
        // it, and not holding it is how that stays true rather than a promise.
        let lines = build_queued_lines(app, width);
        QUEUED_BUILDS.with(|builds| builds.set(builds.get().saturating_add(1)));
        QUEUED_MEMO.with(|memo| *memo.borrow_mut() = Some(QueuedMemo { signature, lines }));
    }
    QUEUED_MEMO.with(|memo| {
        f(memo
            .borrow()
            .as_ref()
            .map_or(&[][..], |entry| entry.lines.as_slice()))
    })
}

/// The fingerprint the memo turns on: the width, the active theme, **which**
/// conversation's rows these are, and the exact texts of that conversation's
/// two pending sets — precisely what [`build_queued_lines`] reads and nothing
/// else.
fn queued_signature(app: &App, width: u16) -> u64 {
    let mut hasher = DefaultHasher::new();
    width.hash(&mut hasher);
    // The rows' colours come from the active theme, so a `/theme` switch
    // must rebuild them too (`docs/rendering/theme.md`).
    super::palette::active_theme().hash(&mut hasher);
    if let Some(agent) = app.viewed_agent() {
        // The branch itself is part of the key: the same texts render as a
        // different page depending on whose session is on screen.
        0u8.hash(&mut hasher);
        agent.queued.hash(&mut hasher);
        agent.followups.hash(&mut hasher);
    } else {
        1u8.hash(&mut hasher);
        app.steered.hash(&mut hasher);
        app.queued.hash(&mut hasher);
    }
    hasher.finish()
}

/// The styled lines for the messages waiting above the box: each rendered like
/// a sent user message ([`message_lines`] — the `❯ ` bullet, dark background,
/// wrapped to `width` minus the `QUEUED_INDENT` every row is inset by),
/// concatenated — every pending message shows (no display cap). A **blank row
/// divides each turn** from the next, so Tab-opened follow-ups read as separate
/// turns from what is going into the one running (`docs/input/queue.md`).
///
/// Whose messages depends on which conversation is on screen — the same rows
/// either way, because a pending message is a pending message:
///
/// - the **main** view shows what the running turn is about to read
///   ([`App::steered`], first — it happens next) over the follow-up turns
///   ([`App::queued`]);
/// - an **agent session view** shows that agent's own two sets — what its
///   running loop is about to read
///   ([`AgentRun::queued`](crate::agents::AgentRun::queued)) over its Tab
///   follow-up turns ([`AgentRun::followups`](crate::agents::AgentRun::followups))
///   — and nothing else: the view is the agent's world, and the main
///   session's rows re-appear on return.
///
/// Empty when nothing is pending.
#[must_use]
pub fn queued_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    with_queued_lines(app, width, <[Line<'static>]>::to_vec)
}

/// [`queued_lines`]' actual build — the one the memo caches.
fn build_queued_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    let inner = width.saturating_sub(cols(QUEUED_INDENT) as u16);
    let mut lines = Vec::new();
    // A blank row divides each pending turn from the next, so Tab-opened
    // follow-ups (and standalone shell commands) read as separate turns.
    let divide = |lines: &mut Vec<Line<'static>>| {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
    };
    let user_rows = |text: &str| {
        message_lines(Role::User, text, inner)
            .into_iter()
            .map(indent_queued_line)
    };
    if let Some(agent) = app.viewed_agent() {
        // The main branch's shape exactly: what the running loop reads next
        // leads as one undivided block, its Tab follow-up turns come after,
        // a blank row dividing each of them (`docs/input/queue.md`).
        for text in &agent.queued {
            lines.extend(user_rows(text));
        }
        for text in &agent.followups {
            divide(&mut lines);
            lines.extend(user_rows(text));
        }
        return lines;
    }
    // What the *running* turn is about to read comes first — it is what
    // happens next. They share one undivided block: the model reads them
    // together at its next round boundary.
    for text in &app.steered {
        lines.extend(user_rows(text));
    }
    for entry in &app.queued {
        divide(&mut lines);
        match entry {
            QueuedTurn::Messages { texts, .. } => {
                for msg in texts {
                    lines.extend(user_rows(msg));
                }
            }
            // A queued `!` command renders like the exec cell it becomes: the
            // red `! command` Role::Shell header (docs/input/shell-command.md).
            QueuedTurn::Shell(cmd) => lines.extend(
                message_lines(Role::Shell, cmd, inner)
                    .into_iter()
                    .map(indent_queued_line),
            ),
        }
    }
    lines
}

/// Prefix one queued-message row with the [`QUEUED_INDENT`], keeping the indent
/// *outside* the message's styling (the dark user-message block starts after it):
/// the line-level style is folded into each span so the rebuilt line — and with
/// it the indent — can stay unstyled.
fn indent_queued_line(line: Line<'static>) -> Line<'static> {
    let base = line.style;
    let mut spans = vec![Span::raw(QUEUED_INDENT)];
    spans.extend(
        line.spans
            .into_iter()
            .map(|span| Span::styled(span.content, base.patch(span.style))),
    );
    Line::from(spans)
}

/// What takes the model row's place under the box, in the order they win.
/// Each holds the slot even with no session info injected, and no band can
/// be open beside any of them: the goal editor's hint, the Ctrl+R search line
/// (`docs/input/history-search.md`), the `!` shell-mode hint
/// (`docs/input/shell-command.md`), a primed backtrack's hint — priming
/// requires an empty composer (`docs/input/backtrack.md`) — and the roster
/// selection's hints (`docs/agents/agent-tool.md`).
enum Occupant<'a> {
    GoalEditor,
    Search(&'a HistorySearch),
    Shell,
    Backtrack,
    Roster,
}

impl Occupant<'_> {
    /// Whoever holds the model row's place now, if anyone.
    fn of(app: &App) -> Option<Occupant<'_>> {
        if super::goal_view::editing(app) {
            Some(Occupant::GoalEditor)
        } else if let Some(search) = &app.history_search {
            Some(Occupant::Search(search))
        } else if app.shell_mode {
            Some(Occupant::Shell)
        } else if app.backtrack.primed {
            Some(Occupant::Backtrack)
        } else if app.agent_selection().is_some() {
            Some(Occupant::Roster)
        } else {
            None
        }
    }

    fn line(&self, app: &App, width: u16) -> Line<'static> {
        match self {
            Occupant::GoalEditor => super::goal_view::editor_hint(width),
            Occupant::Search(search) => search_line(search, width),
            Occupant::Shell => shell_mode_line(),
            Occupant::Backtrack => backtrack_hint_line(),
            Occupant::Roster => agent_hint_line(app),
        }
    }
}

/// Rows the footer slot under the box occupies: `FOOTER_ROWS` — the model
/// row over the workspace row — once `main.rs` has injected the session info
/// ([`crate::app::App::set_session_info`]) and no band is open; the palette /
/// `?` shortcuts band **displaces** both (codex's popups and shortcut overlay
/// take its place the same way). An occupant takes the model row's place and
/// leaves the workspace row, so it adds a row of its own only where there is
/// no session info. [`live_height`] adds this and [`render_live`] paints
/// [`footer_lines`], as many — the two must agree, like [`menu_rows`].
#[must_use]
pub fn footer_rows(app: &App, band_rows: u16) -> u16 {
    let session = u16::from(app.session.is_some() && band_rows == 0);
    if Occupant::of(app).is_some() {
        1 + session
    } else {
        session * FOOTER_ROWS
    }
}

/// The footer slot's rows, top to bottom — as many as [`footer_rows`]
/// reserves while no band is open: the occupant's line ([`search_line`],
/// [`shell_mode_line`], [`backtrack_hint_line`], the roster's
/// [`agent_hint_line`] or the goal editor's hint) or else the
/// [`footer_model_line`], then the [`footer_workspace_line`]. The session's
/// rows need its info injected. An occupant shows whenever it is up.
/// See `docs/screen/footer.md`.
#[must_use]
pub fn footer_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    let mut lines = Vec::with_capacity(usize::from(FOOTER_ROWS));
    if let Some(occupant) = Occupant::of(app) {
        lines.push(occupant.line(app, width));
    } else if app.session.is_some() {
        lines.push(footer_model_line(app, width));
    }
    if app.session.is_some() {
        lines.push(footer_workspace_line(app, width));
    }
    lines
}

/// The primed-backtrack footer line (codex's `esc_backtrack_hint`): the
/// `FOOTER_INDENT`, the `esc` key bold-cyan like the search-line hint keys,
/// then the dim ` again to edit previous message` label. Takes the model
/// row's place while [`crate::app::Backtrack::primed`]. See
/// `docs/input/backtrack.md`.
#[must_use]
pub fn backtrack_hint_line() -> Line<'static> {
    Line::from(vec![
        Span::raw(FOOTER_INDENT),
        Span::styled(
            BACKTRACK_HINT_KEY,
            Style::new()
                .fg(search_query_color())
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(BACKTRACK_HINT_LABEL, Style::new().fg(footer_color())),
    ])
}

/// The footer's model row — what the session talks to: the
/// `FOOTER_INDENT`, `◆` (`FOOTER_MODEL_MARK`) and the model in the accent
/// (codex's status line with theme colours on), a reasoning-capable model's
/// thinking mode (Ctrl+T, `docs/llm/reasoning.md`) and a selected speed tier
/// (`docs/llm/fast-mode.md`) beside it in the status line's thinking colour,
/// the provider serving it dim in parentheses,
/// then ` · {n} shell(s)` while background shells run, ` · {n} MCP task(s)`
/// while a server's tasks do, then ` · ⚠ {n} warnings` in amber while
/// anything isn't working (`docs/screen/warnings.md`) — and the context
/// gauge pinned at the right edge, over the permission mode. Too narrow, the
/// provider goes, then the count's word, then the gauge sheds its counts, then
/// its bar, and only then is the chain behind the mark cut with a trailing
/// `…`; the mark never is, nor the warnings' number
/// (`docs/screen/footer.md`). Empty when no session info has been injected.
#[must_use]
pub fn footer_model_line(app: &App, width: u16) -> Line<'static> {
    let Some(session) = &app.session else {
        return Line::default();
    };
    let dim = Style::new().fg(footer_color());
    let model_style = Style::new().fg(footer_model_color());
    let qualifier = Style::new().fg(footer_qualifier_color());
    // The row names the conversation on screen: inside a subagent's session
    // view, a type pinned to another model shows that model — and no
    // thinking mode, which the launch dropped along with the session's model
    // (`docs/agents/subagents.md`) — while an inheriting type keeps the
    // session's pair (`docs/agents/agent-context-gauge.md`).
    let mut chain = match app.viewed_agent_model() {
        Some(pinned) => vec![Span::styled(pinned.to_string(), model_style)],
        None => {
            let mut model = vec![Span::styled(session.model.clone(), model_style)];
            if let Some(thinking) = &app.thinking {
                model.push(Span::styled(
                    format!(" {}", thinking.mode.label()),
                    qualifier,
                ));
            }
            // The selected speed tier follows the thinking mode — `fast` —
            // and standard shows nothing. One being refused for now says so
            // in dim, since nothing goes out at it (docs/llm/fast-mode.md).
            if let Some(speed) = &app.speed
                && let Some(tier) = speed.selected()
            {
                let label = tier.label();
                model.push(if speed.paused {
                    Span::styled(format!(" {label} {FOOTER_TIER_PAUSED}"), dim)
                } else {
                    Span::styled(format!(" {label}"), qualifier)
                });
            }
            model
        }
    };
    let named = chain.len();
    // Running background shells append a `· {n} shell(s)` count — the ↓
    // manager's ambient reminder (docs/tools/background.md) — and the calls
    // MCP servers keep as tasks an `· {n} MCP task(s)` one
    // (docs/extensions/mcp-tasks.md). ↓ *focuses* them, one indicator for
    // the one list: it lights up on cyan and waits for the Enter that opens
    // the manager band, while everything else on the row keeps its own
    // styling.
    let running = super::background_view::counted_each(
        app.running_count(BgKind::Shell),
        app.running_count(BgKind::McpTask),
    );
    if !running.is_empty() {
        let style = if app.background_focused() {
            Style::new().fg(footer_focus_fg()).bg(footer_focus_bg())
        } else {
            dim
        };
        chain.push(Span::styled(FOOTER_SEPARATOR.to_string(), dim));
        chain.push(Span::styled(running.join(FOOTER_SEPARATOR), style));
    }
    // The context gauge of the conversation ON SCREEN — the main session's
    // pair, or a subagent's own context against its model's window inside
    // its session view (`App::context_gauge`,
    // docs/agents/agent-context-gauge.md) — against the threshold `/context`
    // reads for it, so the row says when auto-compact is near
    // (docs/context/compact.md).
    let gauge = app
        .context_gauge()
        .map(|(used, window)| gauge_forms(used, window, app.context_usage_threshold()));
    let forms = gauge.as_ref().map_or(&[][..], |forms| &forms[..]);
    // `◆` leads the row in the model's accent, one space before the chain:
    // the row's bullet, never shed or cut, so it counts toward the room the
    // gauge's form is chosen in, and the names behind it take any cut.
    let mut left = vec![Span::styled(FOOTER_MODEL_MARK, model_style), Span::raw(" ")];
    let mark_cols = spans_cols(&left);
    // What isn't working, last in the chain: whole beside the whole gauge,
    // else its number alone. It keeps its place when the names before it are
    // cut, since a count that a long model name could push off the row would
    // be no reminder (docs/screen/warnings.md).
    let warnings = [true, false].map(|worded| warnings_chip(app, worded));
    let warnings_fit = |chain: &[Span<'static>], chip: &[Span<'static>]| {
        fits_beside(
            mark_cols + spans_cols(chain) + spans_cols(chip),
            forms.first(),
            width,
        )
    };
    // The provider, spelled as `/model`'s tags spell it, behind the model
    // and its modes and ahead of what runs — a pinned agent model runs on the
    // session's too. It takes only columns nothing else wants: whole, beside
    // the whole gauge, or not at all.
    if let Some(provider) = &session.provider {
        let provider = ModelPicker::provider_label(provider);
        let provider = format!("{FOOTER_PROVIDER_OPEN}{provider}{FOOTER_PROVIDER_CLOSE}");
        let provider = Span::styled(provider, dim);
        let mut with_provider = chain.clone();
        with_provider.insert(named, provider);
        if warnings_fit(&with_provider, &warnings[0]) {
            chain = with_provider;
        }
    }
    let [worded, number] = warnings;
    let chip = if warnings_fit(&chain, &worded) {
        worded
    } else {
        number
    };
    let chip_cols = spans_cols(&chip);
    let (form, budget) = pin(mark_cols + spans_cols(&chain) + chip_cols, forms, width);
    left.extend(cut_chain(
        chain,
        budget.saturating_sub(mark_cols + chip_cols),
    ));
    left.extend(chip);
    seat(left, form, width)
}

/// The count of what isn't working behind its ` · ` — `⚠ 3 warnings`, or
/// `⚠ 3` without its word — amber, or lit like the shells' while ↓ is on it.
/// Nothing while everything works.
fn warnings_chip(app: &App, worded: bool) -> Vec<Span<'static>> {
    let count = app.warnings().count();
    if count == 0 {
        return Vec::new();
    }
    let word = match (worded, count) {
        (false, _) => "",
        (true, 1) => " warning",
        (true, _) => " warnings",
    };
    let style = if app.warnings_focused() {
        Style::new().fg(footer_focus_fg()).bg(footer_focus_bg())
    } else {
        Style::new().fg(ask_warning_color())
    };
    vec![
        Span::styled(FOOTER_SEPARATOR, Style::new().fg(footer_color())),
        Span::styled(format!("{WARNINGS_ATTENTION_MARK} {count}{word}"), style),
    ]
}

/// The footer's workspace row shows `▸` (`FOOTER_CWD_MARK`) and the cwd,
/// then ` ⎇ {branch}` on a branch ([`App::git_branch`]). The goal's status
/// sits before the permission mode pinned at the right edge, under the
/// gauge. The mode keeps its room on narrow rows and disappears when
/// permissions are disabled (`docs/tools/permissions.md`). A child agent
/// shares the checkout and permission mode but has no goal of its own.
/// Empty when no session info has been injected.
#[must_use]
pub fn footer_workspace_line(app: &App, width: u16) -> Line<'static> {
    let Some(session) = &app.session else {
        return Line::default();
    };
    let branch = app.git_branch().filter(|branch| !branch.is_empty());
    let chain_cols = cols(&session.cwd)
        + branch.map_or(0, |branch| cols(FOOTER_BRANCH_SEPARATOR) + cols(branch));
    // `⏵⏵` and the mode's name, in a colour that warms with what the mode
    // runs unasked — manual dim, edit blue, auto amber, master red
    // (`footer_mode_color`). Pinned whole, mark and all.
    let mut pinned = app.permission_mode().map(|mode| {
        let style = Style::new().fg(footer_mode_color(mode));
        [vec![
            Span::styled(format!("{FOOTER_MODE_MARK} "), style),
            Span::styled(mode.label().to_string(), style),
        ]]
    });
    // `▸` leads the row in the colour of the cwd's name, as `◆` leads the
    // model row: never shed or cut, so the path and branch share what it
    // leaves.
    let mut left = vec![
        Span::styled(FOOTER_CWD_MARK, Style::new().fg(footer_cwd_color())),
        Span::raw(" "),
    ];
    let mark_cols = spans_cols(&left);
    // The mode keeps its place. Split the rest between the goal and the
    // path/branch, giving the goal any columns a short checkout leaves free.
    if let Some(goal) = app.goal().filter(|_| app.viewed_agent().is_none()) {
        let mode_cols = pinned
            .as_ref()
            .map_or(0, |[spans]| spans_cols(spans) + cols(FOOTER_SEPARATOR));
        let room = usize::from(width)
            .saturating_sub(cols(FOOTER_INDENT) + mark_cols + FOOTER_EDGE_GAP + mode_cols);
        if let Some(label) = goal_label(app, goal, room - chain_cols.min(room / 2)) {
            let dim = Style::new().fg(footer_color());
            let mut spans = vec![Span::styled(label, dim)];
            if let Some([mode]) = pinned {
                spans.push(Span::styled(FOOTER_SEPARATOR, dim));
                spans.extend(mode);
            }
            pinned = Some([spans]);
        }
    }
    let forms = pinned.as_ref().map_or(&[][..], |forms| &forms[..]);
    let (form, budget) = pin(mark_cols + chain_cols, forms, width);
    left.extend(workspace_chain(
        &session.cwd,
        branch,
        budget.saturating_sub(mark_cols),
    ));
    seat(left, form, width)
}

/// The goal's status is useful even when the usage or recovery hint won't
/// fit. Never cut the command or a count in half.
fn goal_label(app: &App, goal: &Goal, room: usize) -> Option<String> {
    let elapsed = || crate::goal::format_elapsed(app.goal_elapsed().as_secs());
    let tokens = |n| format_token_count(usize::try_from(n).unwrap_or(usize::MAX));
    let budget = |limit| format!("{} / {}", tokens(goal.tokens_used), tokens(limit));
    let (label, detail) = match goal.status {
        GoalStatus::Active => (
            "Pursuing goal",
            goal.token_budget.map_or_else(elapsed, budget),
        ),
        GoalStatus::Paused => ("Goal paused", GOAL_RESUME_HINT.to_owned()),
        GoalStatus::Blocked => ("Goal stalled", GOAL_RESUME_HINT.to_owned()),
        GoalStatus::UsageLimited => ("Goal hit usage limits", GOAL_RESUME_HINT.to_owned()),
        GoalStatus::BudgetLimited => match goal.token_budget {
            Some(limit) => ("Goal unmet", format!("{} tokens", budget(limit))),
            None => ("Goal abandoned", String::new()),
        },
        GoalStatus::Complete => (
            "Goal achieved",
            goal.token_budget
                .map_or_else(elapsed, |_| format!("{} tokens", tokens(goal.tokens_used))),
        ),
    };
    if cols(label) > room {
        return None;
    }
    if !detail.is_empty() && cols(label) + cols(&detail) + cols(" ()") <= room {
        Some(format!("{label} ({detail})"))
    } else {
        Some(label.to_owned())
    }
}

/// The context gauge's forms, widest first, for `used` of a `window`-token
/// window that compacts at `threshold` — the order a narrowing row sheds
/// them in: the bar, the humanized counts and the whole percent
/// (`▰▱▱▱▱▱▱▱ 18k/300k (6%)`); the bar and the percent (`▰▱▱▱▱▱▱▱ 6%`); the
/// percent alone (`6%`). The share is `ui::meter`'s, `/usage`'s rule; the
/// bar's filled cells wear [`footer_gauge_fill_color`] and its hollow ones
/// the row's dim, the words [`footer_gauge_color`] — dim, then amber, then
/// red as the window fills.
fn gauge_forms(used: u64, window: u64, threshold: Option<u64>) -> [Vec<Span<'static>>; 3] {
    let percent = used as f64 * 100.0 / window.max(1) as f64;
    let filled = meter::filled_cells(percent, FOOTER_GAUGE_CELLS);
    let words = Style::new().fg(footer_gauge_color(used, window, threshold));
    let mut bar = Vec::with_capacity(3);
    if filled > 0 {
        bar.push(Span::styled(
            FOOTER_GAUGE_FILLED.repeat(filled),
            Style::new().fg(footer_gauge_fill_color(used, window, threshold)),
        ));
    }
    if filled < FOOTER_GAUGE_CELLS {
        bar.push(Span::styled(
            FOOTER_GAUGE_EMPTY.repeat(FOOTER_GAUGE_CELLS - filled),
            Style::new().fg(footer_color()),
        ));
    }
    let percent = meter::percent_text(percent);
    let mut full = bar.clone();
    full.push(Span::styled(
        format!(" {}/{} ({percent})", gauge_count(used), gauge_count(window)),
        words,
    ));
    let mut compact = bar;
    compact.push(Span::styled(format!(" {percent}"), words));
    [full, compact, vec![Span::styled(percent, words)]]
}

/// One of the gauge's counts: [`format_token_count`] (`850`, `4.5k`), in
/// whole thousands from ten thousand (`258k` of a 258,400-token window),
/// where the bar and the percent beside it carry the grain. A million keeps
/// its tenth (`1.2M`), since the whole number would misstate a window by up
/// to half of one. What rounds up to a thousand thousands is `1M`.
fn gauge_count(tokens: u64) -> String {
    let shown = match tokens {
        10_000..1_000_000 => (tokens + 500) / 1_000 * 1_000,
        _ => tokens,
    };
    format_token_count(usize::try_from(shown).unwrap_or(usize::MAX))
}

/// The workspace row's left chain in `budget` columns: the cwd in its dress
/// ([`cwd_spans`]) and, behind a dim `⎇`, the branch, dim too. When the two
/// don't both fit they share the room: each may take half of what the mark
/// leaves, and the shorter keeps all of itself and hands the rest to the
/// other. Both are cut in the middle: the path keeps its root and its name
/// ([`ellipsize_path`]), the branch its kind of work and the suffix that
/// sets it apart ([`ellipsize_middle`]). Where there is no room for a `…` of
/// each, the path goes alone.
fn workspace_chain(cwd: &str, branch: Option<&str>, budget: usize) -> Vec<Span<'static>> {
    let Some(branch) = branch else {
        return cwd_spans(cwd, budget);
    };
    let (path_cols, branch_cols) = (cols(cwd), cols(branch));
    let room = budget.saturating_sub(cols(FOOTER_BRANCH_SEPARATOR));
    let (path_room, branch_room) = if path_cols + branch_cols <= room {
        (path_cols, branch_cols)
    } else {
        let branch_share = room / 2;
        let path_share = room - branch_share;
        if path_cols <= path_share {
            (path_cols, room - path_cols)
        } else if branch_cols <= branch_share {
            (room - branch_cols, branch_cols)
        } else {
            (path_share, branch_share)
        }
    };
    if path_room == 0 || branch_room == 0 {
        return cwd_spans(cwd, budget);
    }
    let mut chain = cwd_spans(cwd, path_room);
    chain.push(Span::styled(
        FOOTER_BRANCH_SEPARATOR,
        Style::new().fg(footer_color()),
    ));
    chain.push(Span::styled(
        ellipsize_middle(branch, branch_room),
        Style::new().fg(footer_branch_color()),
    ));
    chain
}

/// The working directory as both ends of the screen dress it — the
/// footer's workspace row and the banner's cwd row: the folders above it dim
/// ([`footer_cwd_parent_color`]), context the eye skips, and its own name,
/// the part the eye looks for, bold in [`footer_cwd_color`]. Cut in its
/// middle to `room` columns ([`ellipsize_path`]), a cut's `…` goes with the
/// folders, even when it reaches into the name; a path with no folder above
/// it (`~`, `/`) is all name.
pub(super) fn cwd_spans(cwd: &str, room: usize) -> Vec<Span<'static>> {
    let shown = ellipsize_path(cwd, room);
    // A path cut into its name starts on the `…`, which goes with the
    // folders; one cut in its middle splits at its last separator below.
    let cut = if shown == cwd {
        0
    } else {
        shown.chars().next().map_or(0, char::len_utf8)
    };
    // After the last separator (`\` as well as `/` on Windows), and after
    // any mark that combines with it, so the split never parts a grapheme.
    let split = shown
        .grapheme_indices(true)
        .rfind(|(_, grapheme)| grapheme.starts_with(std::path::is_separator))
        .map(|(start, grapheme)| start + grapheme.len())
        .filter(|&end| end < shown.len())
        .unwrap_or(cut);
    let (folders, name) = shown.split_at(split);
    let mut spans = Vec::with_capacity(2);
    if !folders.is_empty() {
        spans.push(Span::styled(
            folders.to_string(),
            Style::new().fg(footer_cwd_parent_color()),
        ));
    }
    if !name.is_empty() {
        spans.push(Span::styled(
            name.to_string(),
            Style::new()
                .fg(footer_cwd_color())
                .add_modifier(Modifier::BOLD),
        ));
    }
    spans
}

/// Choose what a footer row pins at its right edge: the widest of `forms`
/// (widest first) beside which a left chain `chain_cols` wide fits whole
/// after the `FOOTER_INDENT` and [`FOOTER_EDGE_GAP`], else the narrowest —
/// and the columns that leaves the chain. No forms, no reservation.
fn pin<'a>(
    chain_cols: usize,
    forms: &'a [Vec<Span<'static>>],
    width: u16,
) -> (Option<&'a [Span<'static>]>, usize) {
    let form = forms
        .iter()
        .find(|form| fits_beside(chain_cols, Some(form), width))
        .or(forms.last());
    let room = usize::from(width).saturating_sub(cols(FOOTER_INDENT));
    let budget = room.saturating_sub(pinned_cols(form));
    (form.map(Vec::as_slice), budget)
}

/// Whether a left chain `chain_cols` wide fits whole between the
/// `FOOTER_INDENT` and `form` pinned at the right edge — or, with none, the
/// edge itself.
fn fits_beside(chain_cols: usize, form: Option<&Vec<Span<'static>>>, width: u16) -> bool {
    cols(FOOTER_INDENT) + chain_cols + pinned_cols(form) <= usize::from(width)
}

/// The columns a pinned form takes off its row, the gap before it included.
fn pinned_cols(form: Option<&Vec<Span<'static>>>) -> usize {
    form.map_or(0, |form| spans_cols(form) + FOOTER_EDGE_GAP)
}

/// A footer row: the `FOOTER_INDENT`, the `left` chain, and the pinned
/// `right` segment seated flush at the right edge. Never wider than `width`:
/// where even the pinned segment can't fit, the row is cut with a `…`.
fn seat(left: Vec<Span<'static>>, right: Option<&[Span<'static>]>, width: u16) -> Line<'static> {
    let mut spans = Vec::with_capacity(left.len() + 3);
    spans.push(Span::raw(FOOTER_INDENT));
    spans.extend(left);
    if let Some(right) = right {
        let pad = usize::from(width).saturating_sub(spans_cols(&spans) + spans_cols(right));
        if pad > 0 {
            spans.push(Span::raw(" ".repeat(pad)));
        }
        spans.extend(right.iter().cloned());
    }
    clamp_spans(spans, usize::from(width))
}

/// `chain` in `budget` columns: whole when it fits; else whole leading
/// segments while they fit, the first that doesn't cut, and a dim `…`
/// against the last word kept — never after a space or a dangling ` · `.
/// Nothing at all in no room.
fn cut_chain(chain: Vec<Span<'static>>, budget: usize) -> Vec<Span<'static>> {
    if spans_cols(&chain) <= budget {
        return chain;
    }
    if budget == 0 {
        return Vec::new();
    }
    let mut room = budget.saturating_sub(cols(STATUS_ELLIPSIS));
    let mut kept: Vec<Span<'static>> = Vec::new();
    for span in chain {
        let w = cols(&span.content);
        if w <= room {
            room -= w;
            kept.push(span);
        } else {
            kept.push(Span::styled(truncate_cols(&span.content, room), span.style));
            break;
        }
    }
    // The `…` sits against its word: shed what would leave it floating.
    while let Some(last) = kept.pop() {
        let trimmed = last.content.trim_end();
        if trimmed.is_empty() || trimmed == FOOTER_SEPARATOR.trim() {
            continue;
        }
        kept.push(Span::styled(trimmed.to_string(), last.style));
        break;
    }
    kept.push(Span::styled(
        STATUS_ELLIPSIS.to_string(),
        Style::new().fg(footer_color()),
    ));
    kept
}

/// Display columns a run of spans takes.
fn spans_cols(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|span| cols(&span.content)).sum()
}

/// How many rows the transient toast reserves above the box: 0 when none is
/// live, else 1 (a single row, truncated to the width). Added to the strip by
/// [`live_height`]/`live_layout`, between the queued messages and the box's
/// top rule. See `docs/screen/toast.md`.
#[must_use]
pub fn toast_rows(app: &App) -> u16 {
    u16::from(app.toast().is_some())
}

/// The transient toast's single line: the `TOAST_INDENT` then the message,
/// dim for an info toast (`toast_color()`) or a softened red for a failure
/// (`toast_error_color()`), cut with a trailing `…` when it overflows `width`
/// (like the footer). Empty when no toast is live. See `docs/screen/toast.md`.
#[must_use]
pub fn toast_line(app: &App, width: u16) -> Line<'static> {
    let Some(toast) = app.toast() else {
        return Line::default();
    };
    let color = match toast.kind {
        ToastKind::Info => toast_color(),
        ToastKind::Error => toast_error_color(),
    };
    let style = Style::new().fg(color);
    let budget = (width as usize).saturating_sub(cols(TOAST_INDENT));
    let text = if cols(&toast.text) <= budget {
        toast.text.clone()
    } else {
        let mut cut = truncate_cols(&toast.text, budget.saturating_sub(cols(STATUS_ELLIPSIS)));
        cut.push_str(STATUS_ELLIPSIS);
        cut
    };
    Line::from(vec![Span::raw(TOAST_INDENT), Span::styled(text, style)])
}

/// The `!` shell-mode footer line: the `FOOTER_INDENT` then `Shell mode` in
/// red (`shell_mode_color()`) — codex's `shell_mode_footer_line`. Shown in the
/// footer slot whenever the composer holds a `!command` (see
/// `docs/input/shell-command.md`).
#[must_use]
pub fn shell_mode_line() -> Line<'static> {
    Line::from(vec![
        Span::raw(FOOTER_INDENT),
        Span::styled(SHELL_MODE_LABEL, Style::new().fg(shell_mode_color())),
    ])
}

/// What the Ctrl+R line shows of the query at `width`: the end of one too
/// long for the row ([`field_tail`]). The caret's seat reads it too.
pub(super) fn shown_search(search: &HistorySearch, width: u16) -> &str {
    field_tail(
        &search.query,
        cols(FOOTER_INDENT) + cols(SEARCH_PROMPT),
        width,
    )
}

/// The Ctrl+R search's footer-slot line at `width` — codex's
/// `history_search_footer_line`: the dim `reverse-i-search: ` prompt behind
/// the `FOOTER_INDENT`, the query cyan, then per state the accept/cancel
/// hints (keys cyan **bold**, labels dim) or the red no-match notice. The
/// hardware cursor sits at the end of the query ([`cursor_position`]).
#[must_use]
pub fn search_line(search: &HistorySearch, width: u16) -> Line<'static> {
    let dim = Style::new().fg(footer_color());
    let key = Style::new()
        .fg(search_query_color())
        .add_modifier(Modifier::BOLD);
    let mut spans = vec![
        Span::raw(FOOTER_INDENT),
        Span::styled(SEARCH_PROMPT, dim),
        Span::styled(
            shown_search(search, width).to_string(),
            Style::new().fg(search_query_color()),
        ),
    ];
    match search.state {
        SearchState::Idle => {}
        SearchState::Match { .. } => {
            spans.push(Span::styled("  ", dim));
            spans.push(Span::styled("enter", key));
            spans.push(Span::styled(" accept", dim));
            spans.push(Span::styled(" · ", dim));
            spans.push(Span::styled("esc", key));
            spans.push(Span::styled(" cancel", dim));
        }
        SearchState::NoMatch => {
            spans.push(Span::styled(
                SEARCH_NO_MATCH,
                Style::new().fg(error_color()),
            ));
        }
    }
    Line::from(spans)
}

/// Format a working directory for the footer, codex-style
/// (`format_directory_display`): `~` for the home directory itself, `~/rel`
/// for paths under it (component-wise, so `/home/userx` is *not* under
/// `/home/user`), and the absolute path as-is otherwise — or when no home is
/// known, or the one given is not absolute (`$HOME` set but empty, whose
/// empty prefix would strip from every path into `~//…`). Pure: `main.rs`
/// reads the environment and passes both paths in.
#[must_use]
pub fn display_cwd(cwd: &Path, home: Option<&Path>) -> String {
    if let Some(rel) = home
        .filter(|home| home.is_absolute())
        .and_then(|home| cwd.strip_prefix(home).ok())
    {
        if rel.as_os_str().is_empty() {
            return "~".to_string();
        }
        return format!("~{}{}", std::path::MAIN_SEPARATOR, rel.display());
    }
    cwd.display().to_string()
}
