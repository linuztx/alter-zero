//! The inline background-shell manager band reached with ↓.
//! See `docs/tools/background.md`.
//!
//! The `/hooks` menu's page, a `❯` list and one entry's details behind it, on
//! the pages' kit (`super::model_view`): the pickers' overflow rows and
//! fitted hints, `/skills`' marked status for how a finished shell ended,
//! `/hooks`' box for the output, the `/worktree` list's ladder on a short
//! terminal. What the family has no other page for is that both
//! pages move on their own, a clock on each and live output on one, so
//! everything here holds still around what ticks: the runtimes' column, the
//! commands' cuts, the details page's subtitle, the output box's height.

use std::time::Duration;

use super::assistant::expand_code_tabs;
use super::mcp_view::count_noun;
use super::model_view::{
    Description, RowStatus, capitalized, compact_page, first_page_that_fits, fitted_hint,
    framed_page, list_window, marked_row_head_with, model_compact_list, model_description_rows,
    model_placeholder_row, model_wrapped_rows, picker_header, titled_box, titled_box_cols,
};
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize, ellipsize_middle, wrap_output};
use super::*;

/// The model's description of `shell`, when it says anything.
fn description(shell: &BackgroundShell) -> Option<&str> {
    let text = shell.description.as_deref()?.trim();
    (!text.is_empty()).then_some(text)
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

/// How `shell` ended, as both pages say it: `✔ exit 0`, `✘ exit 101`. `None`
/// while it runs.
fn outcome(shell: &BackgroundShell) -> Option<RowStatus> {
    let end = shell.ended?;
    let words = match end.code {
        _ if end.killed => BG_STOPPED.to_string(),
        Some(code) => format!("{BG_EXIT_LABEL}{code}"),
        None => BG_TERMINATED.to_string(),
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

// ===== the list =====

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
        let words: Vec<&str> = shell.command.split_whitespace().collect();
        Self {
            command: words.join(" "),
            runtime: format_elapsed(shell.runtime.as_secs()),
            outcome: outcome(shell),
        }
    }
}

/// The columns the list's rows share.
struct ListColumns {
    command: usize,
    runtime: usize,
    /// Whether the outcomes' words fit beside their marks.
    words: bool,
}

impl ListColumns {
    /// Sized from every shell, the hidden ones too, so no column and no cut
    /// moves as the window scrolls and the clocks tick. On a narrow terminal
    /// the commands give way first, down to [`BG_MIN_COMMAND_COLS`], then the
    /// outcomes' words: the mark says enough on its own.
    fn of(rows: &[ListRow], width: u16) -> Self {
        let command = rows.iter().map(|row| cols(&row.command)).max().unwrap_or(0);
        let runtime = rows.iter().map(|row| cols(&row.runtime)).max().unwrap_or(0);
        let runtime = runtime.max(BG_RUNTIME_COLS);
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

/// What there is to say about the highlighted shell beside its row, under the
/// list: the model's description of it, if it gave one, and who started it,
/// or when it ended. Every shell has that much, so the page keeps the row
/// wherever the highlight goes.
fn list_detail(app: &App, shell: &BackgroundShell, width: u16) -> Vec<Line<'static>> {
    let fact = match ended_at(app, shell) {
        Some(at) => format!("{BG_FINISHED_AT}{at}"),
        None => started_by(shell),
    };
    let text = match description(shell) {
        Some(description) => format!("{description}{FOOTER_SEPARATOR}{fact}"),
        None => capitalized(&fact),
    };
    model_description_rows(&text, Description::Wrapped, width)
}

/// How many shells the list has.
fn listed(app: &App) -> usize {
    app.background().len() + app.finished_shells().len()
}

/// The list's row holding the highlight, clamped to the shells there are.
/// The first for a details view with no shell behind it, which the app never
/// leaves open ([`App::bg_exited`]).
fn selected_row(app: &App) -> usize {
    let last = listed(app).saturating_sub(1);
    match app.background_view {
        Some(BackgroundView::List { selected }) => selected.min(last),
        _ => 0,
    }
}

/// The list's subtitle, `2 running · 3 finished`, without the half there is
/// none of.
fn list_state(app: &App) -> String {
    let counts = [
        (app.background().len(), BG_RUNNING_SUFFIX),
        (app.finished_shells().len(), BG_FINISHED_SUFFIX),
    ];
    let some = counts.iter().filter(|(count, _)| *count > 0);
    some.map(|(count, suffix)| format!("{count}{suffix}"))
        .collect::<Vec<_>>()
        .join(FOOTER_SEPARATOR)
}

/// The **list** page: how many shells run and how many have finished, a
/// window of them round the highlight between the rows that count what it
/// hides, the highlighted one's detail and the hint. On a short terminal the
/// detail goes first, then the count and rows of the window, down to the
/// title (`compact_page`): a page that ticks must not leave rows in
/// scrollback to go stale.
fn list_page(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    let shells: Vec<&BackgroundShell> = app.listed_shells().collect();
    let title = super::header::page_title_line(BG_TITLE, width);
    if shells.is_empty() {
        return framed_page(
            vec![
                vec![title],
                vec![model_placeholder_row(BG_EMPTY, model_meta_color(), width)],
                vec![fitted_hint(&[BG_CLOSE_HINT], width)],
            ],
            width,
        );
    }
    let selected = selected_row(app);
    let rows: Vec<ListRow> = shells.iter().map(|shell| ListRow::of(shell)).collect();
    let columns = ListColumns::of(&rows, width);
    let window = |max: usize| {
        let (above, range, below) = list_window(shells.len(), selected, max);
        let lines = range
            .map(|i| columns.row(&rows[i], i == selected, width))
            .collect();
        (above, lines, below)
    };
    // What each key does now: nothing to move to, or nothing to stop.
    let mut clauses = Vec::with_capacity(4);
    if shells.len() > 1 {
        clauses.push(BG_MOVE_HINT);
    }
    clauses.push(BG_VIEW_HINT);
    if shells[selected].ended.is_none() {
        clauses.push(BG_STOP_HINT);
    }
    clauses.push(BG_CLOSE_HINT);
    let tail = [fitted_hint(&clauses, width)];
    let page = |detail: Vec<Line<'static>>| {
        let (above, rows, below) = window(BG_MENU_MAX_ROWS);
        let mut lines = picker_header(BG_TITLE, &list_state(app), width);
        // Its overflow slots are the blank rows either side of the list.
        lines.extend(model_compact_list(above, rows, below, width));
        if !detail.is_empty() {
            lines.extend(detail);
            lines.push(Line::default());
        }
        lines.extend_from_slice(&tail);
        framed_page(vec![lines], width)
    };
    first_page_that_fits(
        height,
        &[
            &|| page(list_detail(app, shells[selected], width)),
            &|| page(Vec::new()),
            &|| compact_page(height, &title, &window, &tail, width),
        ],
    )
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
/// command whole over its description, and its output in the box, live while
/// it runs. On a short terminal the box gives up rows first, so the page's
/// top stays on screen; one still too tall flows it
/// (`docs/architecture/view-flow.md`).
fn details_page(app: &App, shell: &BackgroundShell, width: u16, height: u16) -> Vec<Line<'static>> {
    let mut header = vec![super::header::page_title_line(BG_DETAILS_TITLE, width)];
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
    if let Some(description) = description(shell) {
        about.extend(model_wrapped_rows(description, model_meta_color(), width));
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
    if app.background_view.is_none() {
        return Vec::new();
    }
    match app.watched_background_shell() {
        Some(shell) => details_page(app, shell, width, height),
        None => list_page(app, width, height),
    }
}

/// The runtimes that tick on the open band: the watched shell's, or those of
/// the list's window, for the shells still running. What `animation_frame_in`
/// books the band's next frame for.
pub(super) fn ticking_runtimes(app: &App) -> impl Iterator<Item = Duration> {
    let shells: &[BackgroundShell] = match (&app.background_view, app.watched_background_shell()) {
        (None, _) => &[],
        (Some(_), Some(shell)) => std::slice::from_ref(shell),
        (Some(_), None) => {
            let (_, shown, _) = list_window(listed(app), selected_row(app), BG_MENU_MAX_ROWS);
            // The running ones come first.
            let running = app.background();
            let end = shown.end.min(running.len());
            &running[shown.start.min(end)..end]
        }
    };
    let running = shells.iter().filter(|shell| shell.ended.is_none());
    running.map(|shell| shell.runtime)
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
