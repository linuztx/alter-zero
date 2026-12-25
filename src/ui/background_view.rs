//! The inline background-shell manager band reached with ↓.
//! See `docs/tools/background.md`.
//!
//! The `/hooks` menu's page, a `❯` list and one entry's details behind it, on
//! the pages' kit (`super::model_view`): the pickers' overflow rows and
//! fitted hints, `/hooks`' box for the output, the `/worktree` list's ladder
//! on a short terminal. What the family has no other page for is that both
//! pages move on their own, a clock on each and live output on one, so
//! everything here holds still around what ticks: the runtimes' column, the
//! commands' cuts, the details page's subtitle, the output box's height.

use std::time::Duration;

use super::assistant::expand_code_tabs;
use super::model_view::{
    Description, capitalized, compact_page, first_page_that_fits, fitted_hint, framed_page,
    list_window, marked_row_head_with, model_compact_list, model_description_rows,
    model_placeholder_row, model_wrapped_rows, picker_header, titled_box, titled_box_cols,
};
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize, wrap_output};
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

// ===== the list =====

/// One shell's row: `❯ npm run dev   2m 5s`, the command in the accent when
/// highlighted and cut to the `column` every row shares, its runtime dim
/// beside it.
fn list_row(
    command: &str,
    runtime: &str,
    column: usize,
    selected: bool,
    width: u16,
) -> Line<'static> {
    let command = ellipsize(command, column);
    let gap = column.saturating_sub(cols(&command)) + BG_RUNTIME_GAP;
    let mut spans = marked_row_head_with(HOOKS_MARKER, &command, selected);
    spans.push(Span::raw(" ".repeat(gap)));
    spans.push(Span::styled(
        runtime.to_string(),
        Style::new().fg(model_meta_color()),
    ));
    clamp_spans(spans, usize::from(width))
}

/// What there is to say about the highlighted shell beside its command, under
/// the list: the model's description of it, if it gave one, and who started
/// it. Every shell has that much, so the page keeps the row wherever the
/// highlight goes.
fn list_detail(shell: &BackgroundShell, width: u16) -> Vec<Line<'static>> {
    let by = started_by(shell);
    let text = match description(shell) {
        Some(description) => format!("{description}{FOOTER_SEPARATOR}{by}"),
        None => capitalized(&by),
    };
    model_description_rows(&text, Description::Wrapped, width)
}

/// The list's row holding the highlight, clamped to the shells there are. The
/// first for a details view whose shell is gone (`App::bg_exited` retargets
/// the view, so that is a fallback).
fn selected_row(app: &App) -> usize {
    let last = app.background().len().saturating_sub(1);
    match app.background_view {
        Some(BackgroundView::List { selected }) => selected.min(last),
        _ => 0,
    }
}

/// The **list** page: how many shells run, a window of them round the
/// highlight between the rows that count what it hides, the highlighted one's
/// detail and the hint. On a short terminal the detail goes first, then the
/// count and rows of the window, down to the title (`compact_page`): a page
/// that ticks must not leave rows in scrollback to go stale.
fn list_page(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    let shells = app.background();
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
    // One row each, a script's line breaks read as spaces.
    let commands: Vec<String> = shells
        .iter()
        .map(|shell| {
            shell
                .command
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    let runtimes: Vec<String> = shells
        .iter()
        .map(|shell| format_elapsed(shell.runtime.as_secs()))
        .collect();
    // Sized from every shell, the hidden ones too, so neither the runtimes'
    // column nor a cut moves as the window scrolls and the clocks tick.
    let widest = |texts: &[String]| texts.iter().map(|text| cols(text)).max().unwrap_or(0);
    let beside = cols(MODEL_INDENT)
        + cols(HOOKS_MARKER)
        + BG_RUNTIME_GAP
        + widest(&runtimes).max(BG_RUNTIME_COLS);
    let room = usize::from(width).saturating_sub(beside).max(1);
    let column = widest(&commands).min(room);
    let window = |max: usize| {
        let (above, range, below) = list_window(shells.len(), selected, max);
        let rows = range
            .map(|i| list_row(&commands[i], &runtimes[i], column, i == selected, width))
            .collect();
        (above, rows, below)
    };
    let mut clauses = vec![BG_VIEW_HINT, BG_STOP_HINT, BG_CLOSE_HINT];
    if shells.len() > 1 {
        clauses.insert(0, BG_MOVE_HINT);
    }
    let tail = [fitted_hint(&clauses, width)];
    let page = |detail: Vec<Line<'static>>| {
        let (above, rows, below) = window(BG_MENU_MAX_ROWS);
        let running = format!("{}{BG_RUNNING_SUFFIX}", shells.len());
        let mut lines = picker_header(BG_TITLE, &running, width);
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
            &|| page(list_detail(&shells[selected], width)),
            &|| page(Vec::new()),
            &|| compact_page(height, &title, &window, &tail, width),
        ],
    )
}

// ===== one shell's details =====

/// The newest `max` display rows of `output`, each line wrapped to `width`
/// columns and its tabs expanded (a tab paints as nothing). Read from the end,
/// so a long log costs the rows the box shows.
fn output_rows(output: &str, width: u16, max: usize) -> Vec<String> {
    let output = output.trim_matches('\n');
    if output.is_empty() {
        return Vec::new();
    }
    let mut rows: Vec<String> = output
        .rsplit('\n')
        .flat_map(|line| {
            wrap_output(&expand_code_tabs(line), width)
                .into_iter()
                .rev()
        })
        .take(max)
        .collect();
    rows.reverse();
    rows
}

/// What the output box holds with `room` rows to spare for it: the newest
/// rows of the shell's output, as many as it has up to [`BG_OUTPUT_ROWS`].
///
/// The box holds still under what moves. A terminal session's screen can be
/// cleared and drawn again, so the box keeps the rows of the tallest one so
/// far; and with less than [`BG_OUTPUT_MIN_ROWS`] to spare it stands at that
/// many whatever has been printed, since the page flows from there and each
/// change of its height would cost a purge rebuild
/// (`docs/architecture/view-flow.md`).
fn box_rows(shell: &BackgroundShell, width: u16, room: usize) -> Vec<String> {
    let mut rows = output_rows(&shell.output, width, BG_OUTPUT_ROWS);
    let tallest = output_rows(&shell.tallest_screen, width, BG_OUTPUT_ROWS).len();
    let wanted = rows.len().max(tallest).max(1);
    let shown = if room >= wanted {
        wanted
    } else {
        room.max(BG_OUTPUT_MIN_ROWS)
    };
    rows.drain(..rows.len().saturating_sub(shown));
    rows.resize(shown, String::new());
    rows
}

/// The details page's subtitle: how long `shell` has run and who started it,
/// on one row where the widest runtime leaves room for both
/// ([`BG_RUNTIME_COLS`]), else a row each. Measured with the runtime at hand,
/// a row that just fitted would wrap and unwrap as the clock ticks, moving
/// the page under it.
fn details_state(shell: &BackgroundShell, width: u16) -> String {
    let runtime = format_elapsed(shell.runtime.as_secs());
    let by = started_by(shell);
    let widest = cols(MODEL_INDENT)
        + cols(BG_RUNTIME_LABEL)
        + BG_RUNTIME_COLS
        + cols(FOOTER_SEPARATOR)
        + cols(&by);
    if widest <= usize::from(width) {
        format!("{BG_RUNTIME_LABEL}{runtime}{FOOTER_SEPARATOR}{by}")
    } else {
        format!("{BG_RUNTIME_LABEL}{runtime}\n{}", capitalized(&by))
    }
}

/// The **details** page for one shell: how long it has run and who started
/// it, the command whole over its description, and its live output in the
/// box. On a short terminal the box gives up rows first, so the page's top
/// stays on screen; one still too tall flows it
/// (`docs/architecture/view-flow.md`).
fn details_page(shell: &BackgroundShell, width: u16, height: u16) -> Vec<Line<'static>> {
    let dim = Style::new().fg(model_meta_color());
    let state = details_state(shell, width);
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
    let page = |rows: Vec<String>, style: Style| {
        framed_page(
            vec![
                picker_header(BG_DETAILS_TITLE, &state, width),
                about.clone(),
                titled_box(BG_OUTPUT_LABEL, rows, style, width),
                vec![fitted_hint(
                    &[BG_STOP_HINT, BG_BACK_HINT, BG_CLOSE_HINT],
                    width,
                )],
            ],
            width,
        )
    };
    let around = page(Vec::new(), dim).len();
    let inner = titled_box_cols(width);
    let mut rows = box_rows(shell, inner, usize::from(height).saturating_sub(around));
    if shell.output.trim_matches('\n').is_empty() && shell.tallest_screen.is_empty() {
        rows[0] = ellipsize(BG_NO_OUTPUT, usize::from(inner));
        return page(rows, dim);
    }
    page(rows, Style::new().fg(tool_output_color()))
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
        Some(shell) => details_page(shell, width, height),
        None => list_page(app, width, height),
    }
}

/// The runtimes the open band shows: the watched shell's, or those of the
/// list's window. What `animation_frame_in` books the band's next frame for.
pub(super) fn shown_runtimes(app: &App) -> impl Iterator<Item = Duration> {
    let shells: &[BackgroundShell] = match (&app.background_view, app.watched_background_shell()) {
        (None, _) => &[],
        (Some(_), Some(shell)) => std::slice::from_ref(shell),
        (Some(_), None) => {
            let shells = app.background();
            let (_, shown, _) = list_window(shells.len(), selected_row(app), BG_MENU_MAX_ROWS);
            &shells[shown]
        }
    };
    shells.iter().map(|shell| shell.runtime)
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
