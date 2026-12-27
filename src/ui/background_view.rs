//! The inline background-shell manager band reached with ↓.
//! See `docs/tools/background.md`.
//!
//! The `/hooks` menu's walk, `❯` lists with one entry's details behind them, on
//! the pages' kit (`super::model_view`): the pickers' overflow rows and
//! fitted hints, `/hooks`' row with a count for the finished shells and its
//! box for the output, `/skills`' marked status for how one ended, the
//! `/worktree` list's ladder on a short terminal. What the family has no other
//! page for is that these move on their own, by a clock and by live output, so
//! everything here holds still around what ticks: the runtimes' column, the
//! commands' cuts, the details page's subtitle, the output box's height.
//!
//! A call an MCP server keeps as a task (`docs/extensions/mcp-tasks.md`) is a
//! row like any other, in its own words: its call where a shell's command
//! is, how it ended where a shell's exit code is.

use std::ops::Range;
use std::time::Duration;

use super::assistant::expand_code_tabs;
use super::mcp_view::count_noun;
use super::model_view::{
    Description, RowStatus, capitalized, compact_page, first_page_that_fits, fitted_hint,
    framed_page, list_window, marked_row_head_with, model_compact_list, model_description_rows,
    model_placeholder_row, model_wrapped_rows, picker_header, titled_box, titled_box_cols,
};
use super::plugins_view::flat;
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize, ellipsize_middle, wrap_output};
use super::*;

/// The model's description of `shell`, when it says anything.
fn description(shell: &BackgroundShell) -> Option<&str> {
    let text = shell.description.as_deref()?.trim();
    (!text.is_empty()).then_some(text)
}

/// `2 shells and 1 MCP task`: how many there are of each, of those there are
/// any of, for the counts that name them ([`counted_each`] apart).
pub(super) fn counted(shells: usize, tasks: usize) -> String {
    counted_each(shells, tasks).join(BG_COUNTS_AND)
}

/// The same, a clause each: `2 shells`, `1 MCP task`.
pub(super) fn counted_each(shells: usize, tasks: usize) -> Vec<String> {
    [(shells, BG_SHELL_NOUN), (tasks, BG_TASK_NOUN)]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, noun)| count_noun(count, noun))
        .collect()
}

/// The title of the list: what it holds, the finished ones among it, so it
/// stays as the last of a kind that ran goes to those.
fn list_title(app: &App) -> &'static str {
    let mut jobs = app.background().iter().chain(app.finished_shells());
    let tasks = jobs.clone().any(|job| job.kind == BgKind::McpTask);
    let shells = jobs.any(|job| job.kind == BgKind::Shell);
    match (shells, tasks) {
        (true, true) => BG_MIXED_TITLE,
        (false, true) => BG_TASKS_TITLE,
        (_, false) => BG_TITLE,
    }
}

/// Who started `shell`, as a clause: `started by you` for a `!` command,
/// else `started by the main agent`, or by the subagent of that type.
fn started_by(shell: &BackgroundShell) -> String {
    let agent = match &shell.origin {
        Some(origin) => origin.agent_type.as_str(),
        None if shell.from_model => AGENT_MAIN_LABEL,
        None => return BG_STARTED_BY_YOU.to_string(),
    };
    format!("{BG_STARTED_BY_AGENT}{agent}{BG_AGENT_SUFFIX}")
}

/// How `shell` ended, as both pages say it: `✔ exit 0`, `✘ exit 101`, and of
/// a task `✔ completed`, `✘ failed`. `None` while it runs.
fn outcome(shell: &BackgroundShell) -> Option<RowStatus> {
    let end = shell.ended?;
    let words = match (shell.kind, end.code) {
        _ if end.killed => BG_STOPPED.to_string(),
        (BgKind::Shell, Some(code)) => format!("{BG_EXIT_LABEL}{code}"),
        (BgKind::Shell, None) => BG_TERMINATED.to_string(),
        (BgKind::McpTask, Some(0)) => BG_TASK_DONE.to_string(),
        (BgKind::McpTask, Some(_)) => BG_TASK_FAILED.to_string(),
        (BgKind::McpTask, None) => BG_TASK_UNKNOWN.to_string(),
    };
    let (mark, mark_color) = if end.ok() {
        (BG_OK_MARK, bg_notice_ok_color())
    } else {
        (BG_FAILED_MARK, bg_notice_fail_color())
    };
    Some(RowStatus {
        mark,
        mark_color,
        words,
        words_color: model_meta_color(),
    })
}

/// When `shell` ended, read against the clock as a turn's receipt is:
/// `3:58 PM`, or `Dec 18 at 3:58 PM` once that is no longer today. `None`
/// while it runs, and without a clock.
fn ended_at(app: &App, shell: &BackgroundShell) -> Option<String> {
    let at = shell.ended?.at?;
    app.finish_clock().map(|clock| clock.label(at))
}

// ===== the lists =====

/// One shell's row before it is laid out.
struct ListRow {
    /// On one line, a script's line breaks read as spaces.
    command: String,
    runtime: String,
    /// How it ended, once it has.
    outcome: Option<RowStatus>,
}

impl ListRow {
    fn of(shell: &BackgroundShell) -> Self {
        Self {
            command: flat(&shell.command),
            runtime: format_elapsed(shell.runtime.as_secs()),
            outcome: outcome(shell),
        }
    }
}

/// The columns a list's rows share.
struct ListColumns {
    command: usize,
    runtime: usize,
    /// Whether the outcomes' words fit beside their marks.
    words: bool,
}

impl ListColumns {
    /// Sized from every shell, the hidden ones too, and with room for what a
    /// clock that ticks will read, so no column and no cut moves as the window
    /// scrolls and the seconds pass. On a narrow terminal the commands give
    /// way first, down to [`BG_MIN_COMMAND_COLS`], then the outcomes' words:
    /// the mark says enough on its own.
    fn of(rows: &[ListRow], width: u16) -> Self {
        let command = rows.iter().map(|row| cols(&row.command)).max().unwrap_or(0);
        let ticks = rows.iter().any(|row| row.outcome.is_none());
        let clock = if ticks { BG_RUNTIME_COLS } else { 0 };
        let runtimes = rows.iter().map(|row| cols(&row.runtime));
        let runtime = runtimes.fold(clock, usize::max);
        let head = cols(MODEL_INDENT) + cols(HOOKS_MARKER);
        let room = usize::from(width).saturating_sub(head + BG_RUNTIME_GAP + runtime);
        let outcomes = || rows.iter().filter_map(|row| row.outcome.as_ref());
        let whole = outcomes().map(RowStatus::cols).max();
        let words = whole
            .is_some_and(|whole| room >= command.min(BG_MIN_COMMAND_COLS) + BG_RUNTIME_GAP + whole);
        let beside = match whole {
            None => 0,
            Some(whole) if words => BG_RUNTIME_GAP + whole,
            Some(_) => 1 + cols(BG_OK_MARK),
        };
        Self {
            command: command.min(room.saturating_sub(beside).max(1)),
            runtime,
            words,
        }
    }

    /// `❯ npm run dev   2m 5s`, the command in the accent when highlighted,
    /// its runtime dim beside it and, for one that has finished, how it
    /// ended: `cargo test   1m 30s    ✘ exit 101`.
    fn row(&self, row: &ListRow, selected: bool, width: u16) -> Line<'static> {
        let command = ellipsize(&row.command, self.command);
        let gap = self.command.saturating_sub(cols(&command)) + BG_RUNTIME_GAP;
        let mut spans = marked_row_head_with(HOOKS_MARKER, &command, selected);
        spans.push(Span::raw(" ".repeat(gap)));
        spans.push(Span::styled(
            row.runtime.clone(),
            Style::new().fg(model_meta_color()),
        ));
        if let Some(outcome) = &row.outcome {
            let gap = if self.words { BG_RUNTIME_GAP } else { 1 };
            let gap = self.runtime.saturating_sub(cols(&row.runtime)) + gap;
            spans.push(Span::raw(" ".repeat(gap)));
            spans.extend(outcome.spans(self.words));
        }
        clamp_spans(spans, usize::from(width))
    }
}

/// The list's last row, `Earlier in this session (3)`, which opens the page of
/// the finished shells: an event's on `/hooks`, its count in the accent. A
/// narrow terminal cuts the name and never the count. With none finished it
/// is dim, and the highlight passes it by.
fn earlier_row(finished: usize, selected: bool, width: u16) -> Line<'static> {
    let count = format!(" ({finished})");
    let head = cols(MODEL_INDENT) + cols(HOOKS_MARKER) + cols(&count);
    let room = usize::from(width).saturating_sub(head).max(1);
    let name = ellipsize(BG_EARLIER_TITLE, room);
    if finished == 0 {
        let text = Span::styled(
            format!("{name}{count}"),
            Style::new().fg(model_meta_color()),
        );
        return clamp_spans(
            vec![Span::raw(MODEL_DETAIL_INDENT), text],
            usize::from(width),
        );
    }
    let mut spans = marked_row_head_with(HOOKS_MARKER, &name, selected);
    spans.push(Span::styled(count, Style::new().fg(model_selected_color())));
    clamp_spans(spans, usize::from(width))
}

/// What that row has to say while it is highlighted, `Last: Run the unit
/// tests · exit 101 · 3:58 PM`: the shell that ended last, and how. On one row
/// whatever it is called, so the page holds its height as the highlight comes
/// and goes: the name is cut, and where that would leave little of it the time
/// goes, then the rest.
fn last_finished(app: &App, shell: &BackgroundShell, width: u16) -> Vec<Line<'static>> {
    let name = flat(description(shell).unwrap_or(&shell.command));
    let mut row: Vec<String> = outcome(shell).map(|end| end.words).into_iter().collect();
    row.extend(ended_at(app, shell));
    let whole = usize::from(width).saturating_sub(cols(MODEL_DETAIL_INDENT) + cols(BG_LAST));
    let beside = |row: &[String]| -> usize {
        let facts = row.iter().map(|fact| cols(FOOTER_SEPARATOR) + cols(fact));
        whole.saturating_sub(facts.sum())
    };
    while beside(&row) < cols(&name).min(BG_MIN_COMMAND_COLS) && row.pop().is_some() {}
    row.insert(0, ellipsize(&name, beside(&row)));
    let text = format!("{BG_LAST}{}", row.join(FOOTER_SEPARATOR));
    model_description_rows(&text, Description::OneRow, width)
}

/// What there is to say about the highlighted shell beside its row, under the
/// list: the model's description of it, if it gave one, and who started it,
/// or when it ended. Every shell has that much, so the page keeps the row
/// wherever the highlight goes. A task says that it is one, and the start of
/// what its call was given: what it is doing changes as it runs, and is its
/// page's to show.
fn shell_detail(app: &App, shell: &BackgroundShell, width: u16) -> Vec<Line<'static>> {
    let fact = match ended_at(app, shell) {
        Some(at) => format!("{BG_FINISHED_AT}{at}"),
        None => started_by(shell),
    };
    let text = match (shell.kind, description(shell)) {
        (BgKind::McpTask, _) => {
            let given = app.mcp_task_arguments(&shell.id);
            let given = given.map(|given| ellipsize(&given, BG_TASK_GIVEN_MAX_COLS));
            [Some(BG_TASK_NOUN.to_string()), given, Some(fact)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(FOOTER_SEPARATOR)
        }
        (BgKind::Shell, Some(description)) => format!("{description}{FOOTER_SEPARATOR}{fact}"),
        (BgKind::Shell, None) => capitalized(&fact),
    };
    model_description_rows(&text, Description::Wrapped, width)
}

/// The window of `max` rows a list of `len` shows round its highlight, or its
/// last rows while the highlight is on the row under them.
fn window_rows(len: usize, selected: usize, max: usize) -> (usize, Range<usize>, usize) {
    list_window(len, selected.min(len.saturating_sub(1)), max)
}

/// A page that lists shells, before it is laid out.
struct ShellsPage<'a> {
    title: &'static str,
    /// How many are on it, under the title.
    state: String,
    shells: Vec<&'a BackgroundShell>,
    /// How many have finished, on the page with the row that opens theirs.
    finished: Option<usize>,
    /// The highlighted row: a shell's, or one past the last for that row.
    selected: usize,
    /// What there is to say about it, under the rows.
    detail: Vec<Line<'static>>,
    hint: Vec<(&'static str, u8)>,
}

impl ShellsPage<'_> {
    /// The page: a window of the shells round the highlight between the rows
    /// that count what it hides, the finished ones' row, the highlighted
    /// row's detail and the hint. On a short terminal a row that counts none
    /// goes first, then the detail, then the count under the title and rows
    /// of the window, down to the title (`compact_page`): a page that ticks
    /// must not leave rows in scrollback to go stale.
    fn lines(&self, width: u16, height: u16) -> Vec<Line<'static>> {
        let rows: Vec<ListRow> = self.shells.iter().map(|shell| ListRow::of(shell)).collect();
        let columns = ListColumns::of(&rows, width);
        let row = |i: usize| match rows.get(i) {
            Some(row) => columns.row(row, i == self.selected, width),
            None => earlier_row(self.finished.unwrap_or(0), i == self.selected, width),
        };
        let window = |len: usize, max: usize| {
            let (above, range, below) = window_rows(len, self.selected, max);
            (above, range.map(row).collect::<Vec<_>>(), below)
        };
        let title = super::header::page_title_line(self.title, width);
        let tail = [fitted_hint(&self.hint, width)];
        let page = |finished: bool, detail: &[Line<'static>]| {
            let mut lines = picker_header(self.title, &self.state, width);
            if rows.is_empty() {
                lines.push(Line::default());
            } else {
                // Its overflow slots are the blank rows either side of it.
                let (above, shown, below) = window(rows.len(), BG_MENU_MAX_ROWS);
                lines.extend(model_compact_list(above, shown, below, width));
            }
            if finished {
                lines.extend([row(rows.len()), Line::default()]);
            }
            if !detail.is_empty() {
                lines.extend_from_slice(detail);
                lines.push(Line::default());
            }
            lines.extend_from_slice(&tail);
            framed_page(vec![lines], width)
        };
        // A stop like any other once it counts some: on the last rungs, the
        // list's last row.
        let opens = self.finished.is_some_and(|finished| finished > 0);
        let compact = |max: usize| window(rows.len() + usize::from(opens), max);
        first_page_that_fits(
            height,
            &[
                &|| page(self.finished.is_some(), &self.detail),
                &|| page(opens, &self.detail),
                &|| page(opens, &[]),
                &|| compact_page(height, &title, &compact, &tail, width),
            ],
        )
    }
}

/// The **list** page: the shells that run, over the row that opens the
/// finished ones, which counts none until there are any.
fn list_page(app: &App, selected: usize, width: u16, height: u16) -> Vec<Line<'static>> {
    let (running, finished) = (app.background(), app.finished_shells());
    let stops = running.len() + usize::from(!finished.is_empty());
    let selected = selected.min(stops.saturating_sub(1));
    let shell = running.get(selected);
    let detail = match (shell, finished.front()) {
        (Some(shell), _) => shell_detail(app, shell, width),
        (None, Some(last)) => last_finished(app, last, width),
        (None, None) => {
            return framed_page(
                vec![
                    vec![super::header::page_title_line(BG_TITLE, width)],
                    vec![model_placeholder_row(BG_EMPTY, model_meta_color(), width)],
                    vec![fitted_hint(&[BG_CLOSE_HINT], width)],
                ],
                width,
            );
        }
    };
    // What each key does now: there may be nothing to move to, or to stop.
    let hint = [
        (stops > 1).then_some(BG_MOVE_HINT),
        Some(BG_VIEW_HINT),
        shell.map(|_| BG_STOP_HINT),
        Some(BG_CLOSE_HINT),
    ];
    let page = ShellsPage {
        title: list_title(app),
        state: match running.len() {
            0 => BG_NONE_RUNNING.to_string(),
            count => format!("{count}{BG_RUNNING_SUFFIX}"),
        },
        shells: running.iter().collect(),
        finished: Some(finished.len()),
        selected,
        detail,
        hint: hint.into_iter().flatten().collect(),
    };
    page.lines(width, height)
}

/// The **Earlier in this session** page: the shells that have finished, newest
/// first, each with how it ended.
fn earlier_page(app: &App, selected: usize, width: u16, height: u16) -> Vec<Line<'static>> {
    let shells: Vec<&BackgroundShell> = app.finished_shells().iter().collect();
    let selected = selected.min(shells.len().saturating_sub(1));
    let detail = shells.get(selected).copied();
    let hint = [
        (shells.len() > 1).then_some(BG_MOVE_HINT),
        Some(BG_VIEW_HINT),
        Some(BG_BACK_HINT),
        Some(BG_CLOSE_HINT),
    ];
    let tasks = shells
        .iter()
        .filter(|job| job.kind == BgKind::McpTask)
        .count();
    let page = ShellsPage {
        title: BG_EARLIER_TITLE,
        state: counted(shells.len() - tasks, tasks) + BG_FINISHED_SUFFIX,
        detail: detail.map_or_else(Vec::new, |shell| shell_detail(app, shell, width)),
        shells,
        finished: None,
        selected,
        hint: hint.into_iter().flatten().collect(),
    };
    page.lines(width, height)
}

// ===== one shell's details =====

/// The box of `shell`'s output, with `room` rows to spare for what it holds:
/// the newest lines, a row each, as many as there have been up to
/// [`BG_OUTPUT_ROWS`]. Its top border says so when there are more.
///
/// A line too wide for the box is cut, never wrapped: ten lines stay ten rows
/// and scan as a log does. The cut keeps both ends, since the last words are
/// often the ones worth reading (a ping's `time=36.7 ms`), but a terminal
/// session's screen is cut at its right edge, or its columns would no longer
/// line up.
///
/// The box holds still under what moves. It never gives back a row it has
/// needed ([`BackgroundShell::most_lines`]); and with less than
/// [`BG_OUTPUT_MIN_ROWS`] to spare it stands at that many whatever has been
/// printed, since the page flows from there and each change of its height
/// would cost a purge rebuild (`docs/architecture/view-flow.md`).
fn output_box(shell: &BackgroundShell, room: usize, width: u16) -> Vec<Line<'static>> {
    let inner = usize::from(titled_box_cols(width));
    let wanted = shell.most_lines.clamp(1, BG_OUTPUT_ROWS);
    let shown = if room >= wanted {
        wanted
    } else {
        room.max(BG_OUTPUT_MIN_ROWS)
    };
    let cut = if shell.is_screen {
        ellipsize
    } else {
        ellipsize_middle
    };
    // One line past the box tells whether it holds them all. A tab paints as
    // nothing, so each is expanded.
    let mut rows: Vec<String> = shell
        .output_lines()
        .rev()
        .take(shown + 1)
        .map(|line| cut(&expand_code_tabs(line), inner))
        .collect();
    let more = rows.len() > shown || shell.output_trimmed;
    rows.truncate(shown);
    rows.reverse();
    let note = more.then(|| format!("{BG_OUTPUT_LAST}{}", count_noun(rows.len(), "line")));
    let style = if shell.most_lines == 0 {
        let nothing = if shell.ended.is_none() {
            BG_NO_OUTPUT_YET
        } else {
            BG_NO_OUTPUT
        };
        rows.push(ellipsize(nothing, inner));
        Style::new().fg(model_meta_color())
    } else {
        Style::new().fg(tool_output_color())
    };
    rows.resize(shown, String::new());
    titled_box(BG_OUTPUT_LABEL, note.as_deref(), rows, style, width)
}

/// How `shell` stands, in `state`, and who started it: on one row where both
/// fit `room`, `state` taking `widest` columns, else a row each.
fn state_and_who(state: &str, widest: usize, shell: &BackgroundShell, room: usize) -> String {
    let by = started_by(shell);
    if widest + cols(FOOTER_SEPARATOR) + cols(&by) <= room {
        format!("{state}{FOOTER_SEPARATOR}{by}")
    } else {
        format!("{state}\n{}", capitalized(&by))
    }
}

/// The details page's subtitle. While `shell` runs, for how long and who
/// started it, laid out for the widest runtime ([`BG_RUNTIME_COLS`]):
/// measured with the one at hand, a row that just fitted would wrap and
/// unwrap as the clock ticks, moving the page under it. Once it has finished,
/// how it ended, after how long and when, its rows hanging beside the mark:
/// `✘ Exit 101 after 1m 30s · 3:58 PM · started by you`.
fn details_state(app: &App, shell: &BackgroundShell, width: u16) -> Vec<Line<'static>> {
    let runtime = format_elapsed(shell.runtime.as_secs());
    let room = |indent: &str| usize::from(width).saturating_sub(cols(indent));
    let Some(outcome) = outcome(shell) else {
        let state = format!("{BG_RUNTIME_LABEL}{runtime}");
        let widest = cols(BG_RUNTIME_LABEL) + BG_RUNTIME_COLS;
        let text = state_and_who(&state, widest, shell, room(MODEL_INDENT));
        return model_wrapped_rows(&text, model_meta_color(), width);
    };
    let mut state = format!("{}{BG_AFTER}{runtime}", capitalized(&outcome.words));
    if let Some(at) = ended_at(app, shell) {
        state.push_str(FOOTER_SEPARATOR);
        state.push_str(&at);
    }
    let text = state_and_who(&state, cols(&state), shell, room(MODEL_DETAIL_INDENT));
    let mut rows = model_description_rows(&text, Description::Wrapped, width);
    if let Some(first) = rows.first_mut() {
        let mut marked = vec![Span::raw(MODEL_INDENT)];
        marked.extend(outcome.spans(false));
        marked.push(Span::raw(" "));
        first.spans.splice(..1, marked);
    }
    rows
}

/// The **details** page for one shell: how it stands and who started it, the
/// command whole over its description — or a task's call over what it was
/// given — and its output in the box, live while it runs. On a short terminal
/// the box gives up rows first, so the page's
/// top stays on screen; one still too tall flows it
/// (`docs/architecture/view-flow.md`).
fn details_page(app: &App, shell: &BackgroundShell, width: u16, height: u16) -> Vec<Line<'static>> {
    let title = match shell.kind {
        BgKind::Shell => BG_DETAILS_TITLE,
        BgKind::McpTask => BG_TASK_DETAILS_TITLE,
    };
    let mut header = vec![super::header::page_title_line(title, width)];
    header.extend(details_state(app, shell, width));
    let mut clauses = vec![BG_BACK_HINT, BG_CLOSE_HINT];
    if shell.ended.is_none() {
        clauses.insert(0, BG_STOP_HINT);
    }
    let room = width.saturating_sub(cols(MODEL_INDENT) as u16).max(1);
    let mut about: Vec<Line<'static>> = wrap_output(&expand_code_tabs(&shell.command), room)
        .into_iter()
        .map(|row| {
            Line::from(vec![
                Span::raw(MODEL_INDENT),
                Span::styled(row, Style::new().fg(ai_color())),
            ])
        })
        .collect();
    let beside = match shell.kind {
        BgKind::Shell => description(shell).map(str::to_string),
        BgKind::McpTask => app.mcp_task_arguments(&shell.id),
    };
    if let Some(beside) = beside {
        about.extend(model_wrapped_rows(&beside, model_meta_color(), width));
    }
    let page = |output: Vec<Line<'static>>| {
        framed_page(
            vec![
                header.clone(),
                about.clone(),
                output,
                vec![fitted_hint(&clauses, width)],
            ],
            width,
        )
    };
    let empty = titled_box(BG_OUTPUT_LABEL, None, Vec::new(), Style::new(), width);
    let room = usize::from(height).saturating_sub(page(empty).len());
    page(output_box(shell, room, width))
}

// ===== the band =====

/// Every line of the open ↓ manager band, top rule to bottom rule, on a
/// terminal `height` rows tall — the single source
/// [`render_background_view`] paints and [`background_view_height`] counts.
/// `height` is the terminal's, or that of the region already reserved for the
/// band, which builds the same page. Empty when the band is closed. See
/// `docs/tools/background.md`.
#[must_use]
pub fn background_view_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    match &app.background_view {
        None => Vec::new(),
        Some(BackgroundView::List { selected }) => list_page(app, *selected, width, height),
        Some(BackgroundView::Earlier { selected }) => earlier_page(app, *selected, width, height),
        Some(BackgroundView::Details { id }) => match app.background_shell(id) {
            Some(shell) => details_page(app, shell, width, height),
            // The app never leaves one open with no shell behind it
            // ([`App::bg_exited`]).
            None => list_page(app, 0, width, height),
        },
    }
}

/// The runtimes that tick on the open band: those in the list's window, or
/// the watched shell's while it runs. What `animation_frame_in` books the
/// band's next frame for.
pub(super) fn ticking_runtimes(app: &App) -> impl Iterator<Item = Duration> {
    let running = app.background();
    let shown = match &app.background_view {
        Some(BackgroundView::List { selected }) => {
            window_rows(running.len(), *selected, BG_MENU_MAX_ROWS).1
        }
        Some(BackgroundView::Details { id }) => {
            let watched = running.iter().position(|shell| shell.id == *id);
            watched.map_or(0..0, |at| at..at + 1)
        }
        Some(BackgroundView::Earlier { .. }) | None => 0..0,
    };
    running[shown].iter().map(|shell| shell.runtime)
}

/// Render the **inline** ↓ background manager band into the live region, in
/// place of the composer — the `/model` picker pattern (see
/// `docs/tools/background.md`). Bottom-anchored like every framed view: a
/// details page taller than the terminal keeps its box and hint on screen
/// and flows its top into scrollback (`docs/architecture/view-flow.md`).
/// Pure — `render_live` paints this.
pub fn render_background_view(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        background_view_lines(app, area.width, area.height),
    );
}
