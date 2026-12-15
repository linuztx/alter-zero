//! Live sessions, a sibling to the full-screen /resume picker. Its accents,
//! toolbar, window and hints carry over to live selection. The attached
//! terminal also keeps a one-line way back above the host's own screen.
//! See `docs/sessions/command-center.md`.

use super::diff_view::joined_row;
use super::footer::cwd_spans;
use super::header::page_title_line;
use super::menu::centered_window_rows;
use super::resume_view::{Hint, chip, hint_line, padded, rule_label};
use super::theme::*;
use super::transcript::rule_with_label;
use super::wrap::{clamp_spans, cols, ellipsize, ellipsize_start, spans_cols};
use super::*;
use crate::command_center::{
    CommandCenter, FILTERS, Grouping, LiveSession, LiveStatus, single_line,
};

fn dim() -> Style {
    Style::new().fg(menu_dim_color())
}

fn accent() -> Style {
    Style::new().fg(menu_selected_color())
}

fn heading() -> Style {
    Style::new().fg(ai_color()).add_modifier(Modifier::BOLD)
}

fn status_label(status: LiveStatus) -> &'static str {
    match status {
        LiveStatus::NeedsInput => CENTER_NEEDS_INPUT,
        LiveStatus::Working => CENTER_WORKING,
        LiveStatus::Ready => CENTER_READY,
    }
}

fn bullet(status: LiveStatus) -> Span<'static> {
    match status {
        LiveStatus::Ready => Span::styled(AGENT_ROW_BULLET, dim()),
        LiveStatus::Working => Span::styled(AGENT_MAIN_BULLET, dim()),
        LiveStatus::NeedsInput => {
            Span::styled(AGENT_MAIN_BULLET, Style::new().fg(status_retry_color()))
        }
    }
}

/// The live title belongs to a different process. Keep the way back on
/// the right even if only the key itself fits.
pub fn render_live_header(
    area: Rect,
    buf: &mut Buffer,
    session: &LiveSession,
    inline_offset: Option<usize>,
) {
    if area.is_empty() {
        return;
    }
    let width = usize::from(area.width);
    let mut right = vec![Span::styled(CENTER_RETURN_KEY, accent())];
    let mut left = vec![
        Span::raw(RESUME_INDENT),
        Span::styled(AGENT_MAIN_BULLET, accent()),
        Span::styled(CENTER_LIVE, accent().add_modifier(Modifier::BOLD)),
    ];
    // Shed the inset, then the bullet, then the label ahead of the key.
    while !left.is_empty() && spans_cols(&left) + spans_cols(&right) >= width {
        left.remove(0);
    }
    if left.is_empty() {
        Line::from(right).render(area, buf);
        return;
    }
    let pid = format!("{FOOTER_SEPARATOR}#{}", session.pid);
    if spans_cols(&left) + spans_cols(&right) + cols(&pid) + cols(CENTER_RETURN_LABEL) < width {
        right.push(Span::styled(CENTER_RETURN_LABEL, dim()));
    }
    if let Some(offset) = inline_offset {
        let label = if offset == 0 {
            CENTER_SCROLL_LABEL.to_owned()
        } else {
            format!(" {STATUS_ARROW_UP}{offset}")
        };
        let room = width.saturating_sub(spans_cols(&left) + spans_cols(&right) + cols(&pid) + 1);
        if cols(CENTER_SCROLL_KEY) + cols(FOOTER_SEPARATOR) <= room {
            let mut hint = vec![Span::styled(CENTER_SCROLL_KEY, accent())];
            if cols(CENTER_SCROLL_KEY) + cols(&label) + cols(FOOTER_SEPARATOR) <= room {
                hint.push(Span::styled(label, dim()));
            }
            hint.push(Span::styled(FOOTER_SEPARATOR, dim()));
            hint.append(&mut right);
            right = hint;
        }
    }
    let room = width.saturating_sub(spans_cols(&left) + spans_cols(&right) + 1);
    let name_room = room.saturating_sub(cols(&pid) + cols(FOOTER_SEPARATOR));
    if name_room > 0 {
        left.push(Span::styled(FOOTER_SEPARATOR, dim()));
        left.push(Span::styled(
            ellipsize(&single_line(&session.title), name_room),
            heading(),
        ));
    }
    if room >= cols(&pid) {
        left.push(Span::styled(pid, dim()));
    }
    Line::from(joined_row(left, right, area.width)).render(area, buf);
}

fn toolbar(center: &CommandCenter, matches: &[&LiveSession], width: u16) -> Line<'static> {
    let tab = |filter| {
        let label = match filter {
            None => CENTER_ALL,
            Some(LiveStatus::NeedsInput) => CENTER_ATTENTION,
            Some(status) => status_label(status),
        };
        let count = matches
            .iter()
            .filter(|s| filter.is_none_or(|f| f == s.status))
            .count();
        chip(&format!("{label} {count}"), center.filter == filter, true)
    };
    let all = FILTERS.map(tab);
    let tabs = if spans_cols(&all) > usize::from(width) {
        vec![tab(center.filter)]
    } else {
        Vec::from(all)
    };
    let room = width.saturating_sub(spans_cols(&tabs) as u16 + 1);
    let keys = hint_line(
        &[
            Hint {
                key: "tab",
                label: "filter",
                rank: 1,
            },
            Hint {
                key: "ctrl+g",
                label: "group",
                rank: 2,
            },
        ],
        room,
    );
    Line::from(joined_row(tabs, keys.spans, width))
}

fn hints(center: &CommandCenter, has_rows: bool, width: u16) -> Line<'static> {
    let search = center.search.is_some();
    let hints: Vec<_> = [
        has_rows.then_some(Hint {
            key: "↑/↓",
            label: "move",
            rank: 4,
        }),
        has_rows.then_some(Hint {
            key: "enter",
            label: "open",
            rank: 2,
        }),
        (!search).then_some(Hint {
            key: "/",
            label: "search",
            rank: 3,
        }),
        Some(Hint {
            key: "ctrl+r",
            label: "refresh",
            rank: 5,
        }),
        (!search && center.home != center.current).then_some(Hint {
            key: "h",
            label: CENTER_HOME,
            rank: 1,
        }),
        Some(Hint {
            key: "esc",
            label: if search { "clear search" } else { "back" },
            rank: 0,
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    hint_line(&hints, width)
}

fn notice(center: &CommandCenter, width: u16) -> Line<'static> {
    if let Some(text) = &center.message {
        return Line::styled(
            ellipsize(text, usize::from(width)),
            Style::new().fg(resume_notice_color()),
        );
    }
    let Some(search) = &center.search else {
        return Line::default();
    };
    let prompt = if usize::from(width) > cols(RESUME_SEARCH_PROMPT) {
        RESUME_SEARCH_PROMPT
    } else {
        ""
    };
    let field = width.saturating_sub(cols(prompt) as u16);
    let room = if field <= CURSOR_COLUMN {
        0
    } else {
        usize::from(super::layout::text_field_width(field))
    };
    let (before, after) = search.text().split_at(search.cursor());
    let before = ellipsize_start(before, room);
    let after = ellipsize(after, room.saturating_sub(cols(&before)));
    let text = Style::new().fg(search_query_color());
    Line::from(vec![
        Span::styled(prompt, dim()),
        Span::styled(before, text),
        Span::styled(DIFF_CARET, accent()),
        Span::styled(after, text),
    ])
}

/// The first row of every group buys its heading too. If the window starts
/// inside the group, make room to repeat the heading above the first visible
/// session. PageUp and PageDown use this exact same measurement.
fn window(rows: &[&LiveSession], selected: usize, group: Grouping, height: u16) -> (usize, usize) {
    let heights: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| 1 + usize::from(i == 0 || !same_group(rows[i - 1], row, group)))
        .collect();
    let room = usize::from(height);
    let range = centered_window_rows(&heights, selected, room, usize::MAX);
    if room > 1 && heights.get(range.0) == Some(&1) {
        centered_window_rows(&heights, selected, room - 1, usize::MAX)
    } else {
        range
    }
}

fn same_group(a: &LiveSession, b: &LiveSession, grouping: Grouping) -> bool {
    match grouping {
        Grouping::Project => a.cwd == b.cwd,
        Grouping::Status => a.status == b.status,
        Grouping::Model => a.model == b.model,
    }
}

fn group_line(rows: &[&LiveSession], group: Grouping, width: usize) -> Line<'static> {
    let count = format!("{RESUME_TOOLBAR_GAP}{}", rows.len());
    let room = width.saturating_sub(cols(&count));
    let session = rows[0];
    let mut spans = match group {
        Grouping::Project => cwd_spans(&session.cwd, room),
        Grouping::Status => vec![Span::styled(status_label(session.status), heading())],
        Grouping::Model => vec![Span::styled(ellipsize(&session.model, room), heading())],
    };
    spans.push(Span::styled(count, dim()));
    Line::from(spans)
}

/// Decide once for every row and the header. Two identically named
/// sessions must keep their process numbers even in a narrow split.
fn status_column(rows: &[&LiveSession], width: u16) -> bool {
    rows.iter().map(|row| row.pid).max().is_some_and(|pid| {
        cols(RESUME_MARKER)
            + cols(AGENT_MAIN_BULLET)
            + CENTER_MIN_TITLE
            + 2 * cols(RESUME_TOOLBAR_GAP)
            + cols(&format!("#{pid}"))
            + cols(CENTER_NEEDS_INPUT)
            <= usize::from(width)
    })
}

fn session_line(
    center: &CommandCenter,
    row: &LiveSession,
    selected: bool,
    width: usize,
    show_status: bool,
) -> Line<'static> {
    let (marker, title, style) = if selected {
        (
            Span::styled(RESUME_MARKER, accent()),
            accent().add_modifier(Modifier::BOLD),
            Style::new().bg(resume_selected_bg()),
        )
    } else {
        (
            Span::raw(RESUME_INDENT),
            Style::new().fg(ai_color()),
            Style::new(),
        )
    };
    let mut spans = vec![marker, bullet(row.status)];
    let mut room = width.saturating_sub(spans_cols(&spans));
    let pid = format!("{RESUME_TOOLBAR_GAP}#{}", row.pid);
    let roles = [
        (center.home == row.id).then_some(CENTER_HOME),
        (center.current == row.id).then_some(CENTER_CURRENT),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(FOOTER_SEPARATOR);
    let mut suffix = Vec::new();
    if show_status {
        let label = padded(status_label(row.status).into(), cols(CENTER_NEEDS_INPUT));
        let status = format!("{RESUME_TOOLBAR_GAP}{label}");
        room -= cols(&status);
        suffix.push(Span::styled(status, dim()));
    }
    for fact in [pid, format!("{RESUME_TOOLBAR_GAP}{roles}")] {
        if !fact.trim().is_empty() && cols(&fact) + CENTER_MIN_TITLE <= room {
            room -= cols(&fact);
            suffix.push(Span::styled(fact, dim()));
        }
    }
    spans.push(Span::styled(
        padded(ellipsize(&row.title, room), room),
        title,
    ));
    spans.extend(suffix.into_iter().rev());
    Line::from(spans).style(style)
}

fn render_list(
    area: Rect,
    buf: &mut Buffer,
    center: &CommandCenter,
    rows: &[&LiveSession],
    selected: usize,
    (start, end): (usize, usize),
    show_status: bool,
) {
    let width = usize::from(area.width);
    let mut lines = Vec::new();
    let mut base = 0;
    for group in rows.chunk_by(|a, b| same_group(a, b, center.grouping)) {
        let stop = base + group.len();
        if stop > start && base < end {
            if area.height > 1 {
                lines.push(group_line(group, center.grouping, width));
            }
            let first = base.max(start);
            for (offset, row) in rows[first..stop.min(end)].iter().enumerate() {
                lines.push(session_line(
                    center,
                    row,
                    first + offset == selected,
                    width,
                    show_status,
                ));
            }
        }
        base = stop;
    }
    if rows.is_empty() {
        lines.push(Line::styled(CENTER_NO_MATCH, dim()));
        if area.height > 1 {
            let fix = if center.search.is_some() {
                "Press Esc to clear search"
            } else {
                "Press Tab to change the filter"
            };
            lines.push(Line::styled(fix, dim()));
        }
    } else if center.sessions.len() == 1 && center.message.is_none() {
        if area.height as usize > lines.len() + 2 {
            lines.push(Line::default());
        }
        lines.push(Line::styled(CENTER_ALONE, heading()));
        let invite = format!(
            "Open {} in another terminal, then press Ctrl+R",
            crate::APP_NAME
        );
        lines.extend(
            wrap_text(&invite, area.width)
                .into_iter()
                .map(|s| Line::styled(s, dim())),
        );
    }
    Paragraph::new(lines).render(area, buf);
}

fn details(area: Rect, buf: &mut Buffer, session: &LiveSession, split: bool, group: Grouping) {
    let width = usize::from(area.width);
    let mut lines = Vec::new();
    let gap = Line::default();
    let pid = format!("{FOOTER_SEPARATOR}#{}", session.pid);
    let mut status = vec![
        bullet(session.status),
        Span::styled(status_label(session.status), dim()),
        Span::styled(pid, dim()),
    ];
    if split {
        lines.push(Line::styled(CENTER_DETAILS, heading()));
        lines.push(gap.clone());
        lines.push(Line::styled(ellipsize(&session.title, width), heading()));
        lines.push(Line::from(status));
        lines.push(gap.clone());
        lines.push(clamp_spans(
            vec![
                Span::styled("Model  ", dim()),
                Span::styled(session.model.clone(), Style::new().fg(ai_color())),
            ],
            width,
        ));
        lines.push(Line::styled("Project", dim()));
        lines.push(Line::from(cwd_spans(&session.cwd, width)));
    } else {
        status.push(Span::styled(FOOTER_SEPARATOR, dim()));
        status.push(Span::styled(
            session.model.clone(),
            Style::new().fg(ai_color()),
        ));
        lines.push(clamp_spans(status, width));
        // A search can match the path even when the list is grouped by
        // status or model. In those modes the group heading no longer
        // identifies the project, so keep it in the stacked preview.
        if group != Grouping::Project {
            lines.push(Line::from(cwd_spans(&session.cwd, width)));
        }
    }
    let prompt = if !split && session.prompt == session.title {
        ""
    } else {
        session.prompt.as_str()
    };
    for (label, value) in [
        ("Waiting for input", session.detail.as_str()),
        ("Prompt", prompt),
    ] {
        if value.is_empty() {
            continue;
        }
        if split {
            lines.push(gap.clone());
            lines.push(Line::styled(label, dim()));
            lines.extend(
                wrap_text(value, area.width)
                    .into_iter()
                    .map(|line| Line::styled(line, Style::new().fg(ai_color()))),
            );
        } else {
            lines.push(clamp_spans(
                vec![
                    Span::styled(format!("{label}  "), dim()),
                    Span::raw(value.to_string()),
                ],
                width,
            ));
        }
    }
    Paragraph::new(lines).render(area, buf);
}

/// The list gets the last row on a short terminal. A search or connection
/// notice keeps one row even if it is the only row.
fn regions(area: Rect, center: &CommandCenter) -> [Rect; 7] {
    let notice = u16::from(center.search.is_some() || center.message.is_some());
    let spare = area.height.saturating_sub(notice);
    let show = |min| Constraint::Length(u16::from(spare >= min));
    Layout::vertical([
        show(3),
        show(5),
        Constraint::Length(notice),
        show(8),
        Constraint::Min(0),
        show(7),
        show(2),
    ])
    .areas(area)
}

struct Panes {
    column: Rect,
    list: Rect,
    divider: Rect,
    detail: Rect,
}

fn panes(body: Rect, has_selection: bool, group: Grouping) -> Panes {
    let split =
        has_selection && body.width >= CENTER_SPLIT_WIDTH && body.height >= RESUME_MIN_LIST_ROWS;
    let inner = inset(body);
    let [left, divider, side] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(if split { CENTER_PANE_GAP } else { 0 }),
        Constraint::Length(if split { CENTER_DETAIL_WIDTH } else { 0 }),
    ])
    .areas(inner);
    let spare = body.height.saturating_sub(RESUME_MIN_LIST_ROWS);
    let below = if !split && has_selection && spare >= CENTER_STACK_ROWS {
        spare.min(CENTER_STACK_ROWS + u16::from(group != Grouping::Project))
    } else {
        0
    };
    let [column, list, _, stacked] = Layout::vertical([
        Constraint::Length(u16::from(body.height >= RESUME_MIN_LIST_ROWS)),
        Constraint::Min(0),
        Constraint::Length(u16::from(below > 0)),
        Constraint::Length(below.saturating_sub(1)),
    ])
    .areas(left);
    Panes {
        column,
        list,
        divider,
        detail: if split { side } else { stacked },
    }
}

fn inset(area: Rect) -> Rect {
    if area.width > 2 * BULLET_WIDTH {
        area.inner(Margin::new(BULLET_WIDTH, 0))
    } else {
        area
    }
}

/// How many actual sessions the centered window currently shows.
#[must_use]
pub fn command_center_page(area: Rect, center: &CommandCenter) -> usize {
    let (rows, selected) = center.visible(center.matches());
    let list = panes(regions(area, center)[4], !rows.is_empty(), center.grouping).list;
    let (start, end) = window(&rows, selected, center.grouping, list.height);
    end - start
}

/// Paint this terminal's session selector onto the alternate screen.
pub fn render_command_center(area: Rect, buf: &mut Buffer, center: &CommandCenter) {
    if area.is_empty() {
        return;
    }
    let [title, tabs, search, top, body, bottom, keys] = regions(area, center);
    page_title_line(CENTER_TITLE, title.width).render(title, buf);
    let matches = center.matches();
    let tabs = inset(tabs);
    toolbar(center, &matches, tabs.width).render(tabs, buf);
    let search = inset(search);
    notice(center, search.width).render(search, buf);
    rule_with_label(top.width, "").render(top, buf);

    let (rows, selected) = center.visible(matches);
    let Panes {
        column,
        list,
        divider,
        detail,
    } = panes(body, !rows.is_empty(), center.grouping);
    let section = match center.grouping {
        Grouping::Project => "Sessions by project",
        Grouping::Status => "Sessions by status",
        Grouping::Model => "Sessions by model",
    };
    let show_status = status_column(&rows, column.width);
    let status = if show_status {
        vec![Span::styled(
            padded("Status".into(), cols(CENTER_NEEDS_INPUT)),
            dim(),
        )]
    } else {
        Vec::new()
    };
    Line::from(joined_row(
        vec![Span::styled(section, heading())],
        status,
        column.width,
    ))
    .render(column, buf);
    let range = window(&rows, selected, center.grouping, list.height);
    render_list(list, buf, center, &rows, selected, range, show_status);
    if let Some(session) = rows.get(selected)
        && !detail.is_empty()
    {
        if !divider.is_empty() {
            for row in divider.rows() {
                Line::styled(DIFF_GUTTER_SEPARATOR, Style::new().fg(border_color()))
                    .centered()
                    .render(row, buf);
            }
        }
        details(detail, buf, session, !divider.is_empty(), center.grouping);
    }
    let label = if rows.is_empty() {
        String::new()
    } else {
        rule_label(selected, rows.len(), range, bottom.width)
    };
    rule_with_label(bottom.width, &label).render(bottom, buf);
    hints(center, !rows.is_empty(), keys.width).render(keys, buf);
}
