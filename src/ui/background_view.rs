//! The ↓ background-shell manager. The list uses the `/hooks` window and
//! the `/model` row styles. Details put the transcript's labels in the
//! rounded device box. See `docs/tools/background.md`.

use super::assistant::expand_code_tabs;
use super::mcp_view::count_noun;
use super::model_view::{
    capitalized, fitted_hint, framed_page, list_counter_line, list_window, marked_row_head_with,
    model_placeholder_row, picker_header,
};
use super::theme::*;
use super::wrap::{cols, ellipsize_middle, wrap_output};
use super::*;

/// The launcher is independent of who sent the command to the background.
/// Ctrl+B can hand off a model command as well as the user's own `!` shell.
fn launcher(shell: &BackgroundShell) -> String {
    match &shell.origin {
        Some(origin) => format!("{}{CONTEXT_VIEW_AGENT_SUFFIX}", origin.agent_type),
        None if shell.from_model => format!("{AGENT_MAIN_LABEL}{CONTEXT_VIEW_AGENT_SUFFIX}"),
        None => BG_USER.into(),
    }
}

/// Align the launcher column across the roster, even when its longest
/// command scrolls off. Give it up if it would crowd out the command.
fn shell_rows(shells: &[BackgroundShell], selected: usize, width: u16) -> Vec<Line<'static>> {
    let room = usize::from(width).saturating_sub(cols(MODEL_INDENT) + cols(HOOKS_MARKER));
    let widest = shells.iter().map(|s| cols(&s.command)).max().unwrap_or(0);
    let source = shells.iter().map(|s| cols(&launcher(s))).max().unwrap_or(0);
    let available = room.saturating_sub(HOOKS_DESC_GAP + source);
    let show_source = available >= widest.min(BG_COMMAND_MIN);
    let command_cols = if show_source {
        available.min(widest)
    } else {
        room
    };
    let (_, window, _) = list_window(shells.len(), selected, HOOKS_MENU_MAX_ROWS);
    let mut rows = Vec::new();
    for i in window {
        let shell = &shells[i];
        let command = shell.command.replace(char::is_control, " ");
        let name = ellipsize_middle(&command, command_cols);
        let mut spans = marked_row_head_with(&name, i == selected, HOOKS_MARKER);
        if show_source {
            spans.push(Span::raw(
                " ".repeat(command_cols - cols(&name) + HOOKS_DESC_GAP),
            ));
            let mut source = launcher(shell);
            if shell.origin.is_none() {
                source = capitalized(&source);
            }
            spans.push(Span::styled(source, Style::new().fg(model_meta_color())));
        }
        rows.push(Line::from(spans));
    }
    if shells.len() > HOOKS_MENU_MAX_ROWS {
        rows.push(list_counter_line(selected, shells.len()));
    }
    rows
}

fn bg_list_lines(app: &App, selected: usize, width: u16) -> Vec<Line<'static>> {
    let shells = app.background();
    let (header, rows, hints) = if shells.is_empty() {
        (
            vec![super::header::page_title_line(BG_TITLE, width)],
            vec![model_placeholder_row(BG_EMPTY, model_meta_color(), width)],
            &[MODEL_CLOSE_HINT][..],
        )
    } else {
        let hints = if shells.len() == 1 {
            &BG_LIST_HINTS[1..]
        } else {
            &BG_LIST_HINTS[..]
        };
        (
            picker_header(BG_TITLE, &count_noun(shells.len(), BG_ACTIVE_SHELL), width),
            shell_rows(shells, selected.min(shells.len() - 1), width),
            hints,
        )
    };
    framed_page(vec![header, rows, vec![fitted_hint(hints, width)]], width)
}

/// Keep the full command, including its whitespace. Continuations hang
/// under the first word, just past the shell prompt.
fn command_lines(command: &str, width: u16) -> Vec<Line<'static>> {
    let room = usize::from(width).saturating_sub(cols(MODEL_INDENT) + cols(SHELL_BULLET));
    wrap_output(&expand_code_tabs(command), room.max(1) as u16)
        .into_iter()
        .enumerate()
        .map(|(i, row)| {
            let prefix = if i == 0 {
                Span::styled(SHELL_BULLET, Style::new().fg(shell_mode_color()))
            } else {
                Span::raw(" ".repeat(cols(SHELL_BULLET)))
            };
            Line::from(vec![
                Span::raw(MODEL_INDENT),
                prefix,
                Span::styled(row, Style::new().fg(ai_color())),
            ])
        })
        .collect()
}

/// Read one line past the window to distinguish `10 lines` from
/// `last 10 lines` without collecting the whole retained log on every draw.
fn output_box(output: &str, width: u16) -> Vec<Line<'static>> {
    let mut tail = output.trim_end_matches('\n').lines().rev();
    let mut rows: Vec<_> = tail.by_ref().take(BG_OUTPUT_ROWS).collect();
    let waiting = rows.is_empty();
    let count = count_noun(rows.len(), BG_LINE);
    let caption = if waiting {
        rows.push(BG_WAITING);
        String::new()
    } else if tail.next().is_some() {
        format!(" {BG_LAST} {count} ")
    } else {
        format!(" {count} ")
    };
    let inner =
        usize::from(width).saturating_sub(2 * (cols(MODEL_INDENT) + cols(DEVICE_BOX_VERTICAL)));
    let room = inner.saturating_sub(2 * cols(BG_OUTPUT_PAD));
    // The title needs two spaces around it and three strokes of rule
    // (one at either end and one between the labels). Shed the count first.
    let caption = if cols(BG_OUTPUT_LABEL) + cols(&caption) + 5 <= inner {
        &caption
    } else {
        ""
    };
    let top = super::transcript::rule_with_labels(inner as u16, Some(BG_OUTPUT_LABEL), caption);
    let dim = Style::new().fg(model_meta_color());
    let mut lines = vec![Line::from(vec![
        Span::raw(MODEL_INDENT),
        Span::styled(DEVICE_BOX_TOP_LEFT, dim),
    ])];
    lines[0].spans.extend(top.spans);
    lines[0].spans.push(Span::styled(DEVICE_BOX_TOP_RIGHT, dim));
    for row in rows.into_iter().rev() {
        let text = ellipsize_middle(&expand_code_tabs(row), room);
        let fill = " ".repeat(room.saturating_sub(cols(&text)));
        let style = if waiting {
            dim
        } else {
            Style::new().fg(tool_output_color())
        };
        lines.push(Line::from(vec![
            Span::raw(MODEL_INDENT),
            Span::styled(DEVICE_BOX_VERTICAL, dim),
            Span::raw(BG_OUTPUT_PAD),
            Span::styled(text, style),
            Span::raw(fill),
            Span::raw(BG_OUTPUT_PAD),
            Span::styled(DEVICE_BOX_VERTICAL, dim),
        ]));
    }
    let bar = DEVICE_BOX_HORIZONTAL.repeat(inner);
    lines.push(Line::from(vec![
        Span::raw(MODEL_INDENT),
        Span::styled(
            format!("{DEVICE_BOX_BOTTOM_LEFT}{bar}{DEVICE_BOX_BOTTOM_RIGHT}"),
            dim,
        ),
    ]));
    lines
}

fn bg_details_lines(shell: &BackgroundShell, width: u16) -> Vec<Line<'static>> {
    let by = if shell.origin.is_some() || shell.from_model {
        BG_STARTED_BY_AGENT
    } else {
        BG_STARTED_BY
    };
    let started = format!("{by}{}", launcher(shell));
    let elapsed = format_elapsed(shell.runtime.as_secs());
    let summary = format!("{TOOL_RUNNING}{FOOTER_SEPARATOR}{elapsed}{FOOTER_SEPARATOR}{started}");
    let mut hints = BG_DETAILS_HINTS;
    let full = hints.iter().map(|(text, _)| cols(text)).sum::<usize>()
        + (hints.len() - 1) * cols(FOOTER_SEPARATOR);
    if cols(MODEL_INDENT) + full > usize::from(width) {
        hints[2] = MODEL_CLOSE_HINT;
    }
    framed_page(
        vec![
            picker_header(BG_DETAILS_TITLE, &summary, width),
            command_lines(&shell.command, width),
            output_box(&shell.output, width),
            vec![fitted_hint(&hints, width)],
        ],
        width,
    )
}

/// Every line of the open ↓ manager band, top rule to bottom rule — the
/// single source [`render_background_view`] paints and
/// [`background_view_height`] counts at the terminal width. Empty when the band is closed. See
/// `docs/tools/background.md`.
#[must_use]
pub fn background_view_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    match &app.background_view {
        None => Vec::new(),
        Some(BackgroundView::List { selected }) => bg_list_lines(app, *selected, width),
        Some(BackgroundView::Details { id }) => match app.background_shell(id) {
            Some(shell) => bg_details_lines(shell, width),
            // The watched shell is gone (bg_exited retargets the view, so
            // this is a defensive fallback): show the list.
            None => bg_list_lines(app, 0, width),
        },
    }
}

/// Render the **inline** ↓ background manager band into the live region, in
/// place of the composer — the `/model` picker pattern (see
/// `docs/tools/background.md`). Pure — `render_live` paints this.
pub fn render_background_view(area: Rect, buf: &mut Buffer, app: &App) {
    // Bottom-anchored so a squeezed terminal keeps the band's interactive
    // tail on screen, and the rows that anchoring skips **flow** into real
    // scrollback like every other framed view — the details page's top rule,
    // its title and its fields used to be dropped into no buffer at all, so
    // the conversation ran straight into a headless box (`docs/architecture/view-flow.md`).
    // Because that page live-tails a running shell, its flow is signed on the
    // shell rather than on its rows (`FlowSign::Frozen`): the flowed top
    // freezes in scrollback instead of purge-rebuilding the screen every tick.
    super::view_flow::render_framed_tail(area, buf, background_view_lines(app, area.width));
}
