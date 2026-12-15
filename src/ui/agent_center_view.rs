//! The agent command center uses the `/resume` picker's frame, status chips,
//! row highlight and keyed hints. The page belongs to the terminal viewing
//! the session. See `docs/sessions/agent-center.md`.

use super::header::page_title_line;
use super::menu::centered_window_rows;
use super::model_view::{model_overflow_row_at, model_placeholder_row};
use super::resume_view::{Hint, chip, hint_line, padded, rule_label, session_row};
use super::theme::*;
use super::transcript::rule_with_label;
use super::wrap::{clamp_spans, cols, ellipsize, ellipsize_start, spans_cols};
use super::*;
use crate::app::{AgentCenter, CenterGroup, LiveSession, LiveStatus};

fn accent() -> Style {
    Style::new().fg(menu_selected_color())
}

fn dim() -> Style {
    Style::new().fg(menu_dim_color())
}

/// Peer-supplied labels, paths and snippets can contain terminal controls.
/// Keep each label on one line even for unusual directory names.
fn clean(text: &str) -> String {
    text.replace(char::is_control, " ")
}

fn name(session: &LiveSession, duplicate: bool, width: usize) -> String {
    let title = clean(&session.title);
    let title = match title.trim() {
        "" => CENTER_NEW_CHAT,
        text => text,
    };
    if duplicate || title == CENTER_NEW_CHAT {
        let id = session
            .id
            .chars()
            .filter(|c| !c.is_control())
            .take(CENTER_ID_PREFIX)
            .collect::<String>();
        let suffix = format!("{FOOTER_SEPARATOR}{id}");
        let room = width.saturating_sub(cols(&suffix));
        if room == 0 {
            ellipsize(&id, width)
        } else {
            format!("{}{suffix}", ellipsize(title, room))
        }
    } else {
        ellipsize(title, width)
    }
}

/// The shared chat's top row. Reserve the local way back before fitting
/// the title and project so it survives even a long title or a pager.
#[must_use]
pub fn agent_mirror_header(session: &LiveSession, width: u16) -> Line<'static> {
    let width = usize::from(width);
    if width == 0 {
        return Line::default();
    }
    let strong = accent().add_modifier(Modifier::BOLD);
    let mut row = vec![
        Span::raw(RESUME_INDENT),
        Span::styled(CENTER_BUSY_MARK, strong),
        Span::styled(CENTER_LIVE, strong),
    ];
    let key = CENTER_GROUP_HINT.0;
    let room = width.saturating_sub(spans_cols(&row) + FOOTER_EDGE_GAP);
    if room < cols(key) {
        return clamp_spans(row, width);
    }
    let hint = if room >= cols(key) + cols(CENTER_MIRROR_HINT) {
        CENTER_MIRROR_HINT
    } else {
        ""
    };
    let right = cols(key) + cols(hint);
    let available = room.saturating_sub(right + cols(FOOTER_SEPARATOR));
    if available > 0 {
        let title = name(session, false, available);
        row.push(Span::styled(FOOTER_SEPARATOR, dim()));
        let project_room = available.saturating_sub(cols(&title) + cols(FOOTER_SEPARATOR));
        row.push(Span::styled(title, Style::new().fg(ai_color())));
        let project = clean(&session.project);
        if !project.is_empty() && cols(&project) <= project_room {
            row.push(Span::styled(FOOTER_SEPARATOR, dim()));
            row.push(Span::styled(project, dim()));
        }
    }
    row.push(Span::raw(
        " ".repeat(width.saturating_sub(right + spans_cols(&row))),
    ));
    row.push(Span::styled(key, accent()));
    row.push(Span::styled(hint, dim()));
    Line::from(row)
}

fn status_name(status: LiveStatus) -> &'static str {
    match status {
        LiveStatus::NeedsInput => CENTER_NEEDS_INPUT,
        LiveStatus::Working => CENTER_WORKING,
        LiveStatus::Ready => CENTER_READY,
    }
}

fn bullet(status: LiveStatus) -> Span<'static> {
    let (mark, color) = match status {
        LiveStatus::NeedsInput => (CENTER_BUSY_MARK, status_retry_color()),
        LiveStatus::Working => (CENTER_BUSY_MARK, tool_dim_color()),
        LiveStatus::Ready => (CENTER_READY_MARK, menu_dim_color()),
    };
    Span::styled(mark, Style::new().fg(color).add_modifier(Modifier::BOLD))
}

fn group_name(group: CenterGroup, session: &LiveSession) -> &str {
    match group {
        CenterGroup::Project => &session.project,
        CenterGroup::Directory => &session.cwd,
        CenterGroup::Status => status_name(session.status),
        CenterGroup::Model => &session.model,
    }
}

fn title(group: CenterGroup, width: u16) -> Line<'static> {
    let label = match group {
        CenterGroup::Project => CENTER_PROJECT,
        CenterGroup::Directory => CENTER_DIRECTORY,
        CenterGroup::Status => CENTER_STATUS,
        CenterGroup::Model => CENTER_MODEL,
    };
    let mut row = page_title_line(CENTER_TITLE, width);
    let meta = format!("{RESUME_TOOLBAR_GAP}{CENTER_GROUP}{label}");
    if row.width() + cols(&meta) <= usize::from(width) {
        row.push_span(Span::styled(meta, dim()));
    }
    row
}

fn tabs(counts: [usize; 4], selected: usize, width: u16) -> Line<'static> {
    let chips: Vec<_> = CENTER_TABS
        .iter()
        .zip(counts)
        .enumerate()
        .map(|(index, (name, count))| chip(&format!("{name} {count}"), index == selected, true))
        .collect();
    let room = usize::from(width).saturating_sub(cols(RESUME_INDENT));
    let mut row = vec![Span::raw(RESUME_INDENT)];
    let widths: Vec<_> = chips.iter().map(Span::width).collect();
    let (start, end) = centered_window_rows(&widths, selected, room, chips.len());
    row.extend(chips.into_iter().take(end).skip(start));
    clamp_spans(row, usize::from(width))
}

/// The error temporarily occupies the search row. This is an overlay,
/// so the search line paints its own caret.
fn search_line(center: &AgentCenter, width: u16) -> Line<'static> {
    if center.connecting {
        return model_placeholder_row(CENTER_CONNECTING, menu_dim_color(), width);
    }
    if let Some(message) = &center.notice {
        return model_placeholder_row(&clean(message), error_color(), width);
    }
    let Some(field) = &center.search else {
        return Line::default();
    };
    let mut spans = vec![
        Span::raw(RESUME_INDENT),
        Span::styled(RESUME_SEARCH_PROMPT, dim()),
    ];
    let room = layout::text_field_width(width.saturating_sub(spans_cols(&spans) as u16));
    let text = field.text();
    let cursor = field.cursor();
    let (visible, _) = mcp_view::field_window(text, cursor, usize::from(room));
    spans.push(Span::styled(
        text[visible.start..cursor].to_owned(),
        accent(),
    ));
    let mut tail = text[cursor..visible.end].graphemes(true);
    spans.push(Span::styled(
        tail.next().unwrap_or(" ").to_owned(),
        Style::new().fg(resume_focus_fg()).bg(resume_focus_bg()),
    ));
    spans.push(Span::styled(tail.as_str().to_owned(), accent()));
    clamp_spans(spans, usize::from(width))
}

fn hints(center: &AgentCenter, count: usize, area: Rect) -> Vec<Line<'static>> {
    let hint = |(key, label), rank| Hint { key, label, rank };
    if center.connecting {
        let actions = [hint(CENTER_CANCEL_HINT, 0), hint(CENTER_CLOSE_HINT, 1)];
        return vec![hint_line(&actions, area.width)];
    }
    let notice = center.notice.is_some();
    let editing = center.search.is_some() && !notice;
    let escape = if notice {
        CENTER_DISMISS_HINT
    } else if center.search.is_some() {
        CENTER_SEARCH_BACK_HINT
    } else {
        CENTER_BACK_HINT
    };
    let mut main = Vec::new();
    if count > 1 {
        main.push(hint(CENTER_MOVE_HINT, 3));
    }
    if count > 0 && !notice {
        main.push(hint(CENTER_OPEN_HINT, 1));
    }
    main.push(hint(escape, 0));
    if notice {
        main.push(hint(CENTER_CLOSE_HINT, 2));
    } else if !editing {
        main.push(hint(CENTER_HOME_HINT, 2));
        main.push(hint(CENTER_SEARCH_HINT, 3));
    }
    let mut extra = vec![hint(CENTER_FILTER_HINT, 3), hint(CENTER_GROUP_HINT, 4)];
    if notice {
        extra.push(hint(CENTER_RETRY_HINT, 2));
    } else if !editing {
        extra.push(hint(CENTER_REFRESH_HINT, 5));
    }
    if count > 1 {
        extra.push(hint(CENTER_PAGE_HINT, 6));
    }
    if area.height > 1 {
        return vec![hint_line(&main, area.width), hint_line(&extra, area.width)];
    }
    main.extend(extra);
    vec![hint_line(&main, area.width)]
}

/// Leave a session visible down to a one-line terminal. The list's
/// headings and status line are real rows, counted for paging as well.
struct Frame {
    title: Rect,
    tabs: Rect,
    separator: Rect,
    query: Rect,
    list: Rect,
    details: Rect,
    rule: Rect,
    hints: Rect,
}

impl Frame {
    fn new(area: Rect, center: &AgentCenter) -> Self {
        let edit =
            u16::from(center.connecting || center.notice.is_some() || center.search.is_some());
        let spare = area.height.saturating_sub(1 + edit);
        let show = |at| Constraint::Length(u16::from(spare >= at));
        let [title, tabs, separator, query, body, rule, hints] = Layout::vertical([
            show(2),
            show(3),
            show(5),
            Constraint::Length(edit),
            Constraint::Min(0),
            show(4),
            Constraint::Length(
                u16::from(spare >= 1) + u16::from(spare >= 10 && !center.connecting),
            ),
        ])
        .areas(area);
        let body = body.inner(Margin::new(cols(RESUME_INDENT) as u16, 0));
        let (list, details) = if body.width >= CENTER_WIDE_COLS && body.height >= 5 {
            let pipe = cols(RESUME_DETAIL_PIPE) as u16;
            let [list, _, details] = Layout::horizontal([
                Constraint::Min(0),
                Constraint::Length(CENTER_DETAIL_GAP - pipe),
                Constraint::Length(CENTER_DETAIL_COLS + pipe),
            ])
            .areas(body);
            (list, details)
        } else {
            (body, Rect::default())
        };
        Self {
            title,
            tabs,
            separator,
            query,
            list,
            details,
            rule,
            hints,
        }
    }
}

struct Window {
    start: usize,
    end: usize,
    headings: bool,
    stacked: bool,
    columns: bool,
    overflow: bool,
}

impl Window {
    fn new(area: Rect, center: &AgentCenter, rows: &[&LiveSession]) -> Self {
        let columns = area.height >= RESUME_MIN_LIST_ROWS;
        let height = usize::from(area.height) - usize::from(columns);
        let stacked = area.width < CENTER_SINGLE_ROW_COLS && height >= 2;
        let per = 1 + usize::from(stacked);
        let headings = height > per;
        // The first visible session always gets its group heading, even if
        // the window starts halfway down a group. Other headings take a
        // row at each group transition.
        let mut heights = vec![per; rows.len()];
        if headings {
            for (index, pair) in rows.windows(2).enumerate() {
                if group_name(center.group, pair[0]) != group_name(center.group, pair[1]) {
                    heights[index + 1] += 1;
                }
            }
        }
        let budget = height.saturating_sub(usize::from(headings));
        let overflow = heights.iter().sum::<usize>() > budget && budget >= per + 2;
        let budget = if overflow { budget - 2 } else { budget };
        let (start, end) = centered_window_rows(&heights, center.selected, budget, usize::MAX);
        Self {
            start,
            end,
            headings,
            stacked,
            columns,
            overflow,
        }
    }
}

/// The number of complete session entries in this window. A page key
/// always makes progress, including on the smallest screens.
#[must_use]
pub fn agent_center_page(area: Rect, center: &AgentCenter) -> usize {
    let (rows, _) = center.listed();
    let window = Window::new(Frame::new(area, center).list, center, &rows);
    (window.end - window.start).max(1)
}

fn tag(center: &AgentCenter, row: &LiveSession) -> String {
    match (center.home == row.id, center.current == row.id) {
        (true, true) => format!("{CENTER_HOME}{FOOTER_SEPARATOR}{CENTER_CURRENT}"),
        (true, false) => CENTER_HOME.to_string(),
        (false, true) => CENTER_CURRENT.to_string(),
        (false, false) => String::new(),
    }
}

fn session_lines(
    center: &AgentCenter,
    session: &LiveSession,
    selected: bool,
    duplicate: bool,
    stacked: bool,
    width: usize,
) -> Vec<Line<'static>> {
    let status = status_name(session.status);
    let tag = tag(center, session);
    let meta = if selected {
        Style::new().fg(model_id_color())
    } else {
        dim()
    };
    let (marker, ink) = if selected {
        (RESUME_MARKER, accent().add_modifier(Modifier::BOLD))
    } else {
        (RESUME_INDENT, Style::new().fg(ai_color()))
    };
    let mut spans = vec![Span::styled(marker, accent()), bullet(session.status)];
    let room = width.saturating_sub(spans_cols(&spans));
    if stacked || width < usize::from(CENTER_SINGLE_ROW_COLS) {
        spans.push(Span::styled(name(session, duplicate, room), ink));
        let mut lines = vec![session_row(spans, width, selected)];
        if stacked {
            let mut facts = vec![Span::raw(MODEL_DETAIL_INDENT), Span::styled(status, meta)];
            if !tag.is_empty() {
                facts.push(Span::styled(FOOTER_SEPARATOR, meta));
                facts.push(Span::styled(tag, meta));
            }
            if let Some(branch) = &session.branch {
                let prefix = format!("{FOOTER_SEPARATOR}{RESUME_BRANCH_GLYPH}");
                if spans_cols(&facts) + cols(&prefix) < width {
                    facts.push(Span::styled(prefix, meta));
                    facts.push(Span::styled(clean(branch), meta));
                }
            }
            lines.push(session_row(facts, width, selected));
        }
        lines
    } else {
        let rest = room
            .saturating_sub(cols(CENTER_NEEDS_INPUT) + 2 * cols(RESUME_TOOLBAR_GAP) + cols(&tag));
        spans.push(Span::styled(
            padded(name(session, duplicate, rest), rest),
            ink,
        ));
        spans.push(Span::styled(
            format!("{RESUME_TOOLBAR_GAP}{tag}{RESUME_TOOLBAR_GAP}"),
            meta,
        ));
        spans.push(Span::styled(status, meta));
        vec![session_row(spans, width, selected)]
    }
}

fn list_lines(
    area: Rect,
    center: &AgentCenter,
    rows: &[&LiveSession],
    window: &Window,
) -> Vec<Line<'static>> {
    let width = usize::from(area.width);
    let mut lines = Vec::new();
    if window.columns {
        let heading = format!("{MODEL_DETAIL_INDENT}{CENTER_SESSIONS}");
        let row = if window.stacked {
            heading
        } else {
            padded(heading, width.saturating_sub(cols(CENTER_NEEDS_INPUT))) + CENTER_STATUS
        };
        lines.push(Line::styled(ellipsize(&row, width), dim()));
    }
    if window.overflow && window.start > 0 {
        lines.push(model_overflow_row_at(
            "",
            HOOKS_UP_MARKER,
            window.start,
            "above",
            area.width,
        ));
    }
    for index in window.start..window.end {
        let session = rows[index];
        let group = group_name(center.group, session);
        if window.headings
            && (index == window.start || group_name(center.group, rows[index - 1]) != group)
        {
            let count = rows
                .iter()
                .filter(|row| group_name(center.group, row) == group)
                .count();
            let suffix = format!("{RESUME_TOOLBAR_GAP}{count}");
            let label = ellipsize_start(&clean(group), width.saturating_sub(cols(&suffix)));
            lines.push(clamp_spans(
                vec![
                    Span::styled(
                        label,
                        Style::new()
                            .fg(model_id_color())
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(suffix, dim()),
                ],
                width,
            ));
        }
        let duplicate = rows
            .iter()
            .any(|row| row.title == session.title && row.id != session.id);
        lines.extend(session_lines(
            center,
            session,
            index == center.selected,
            duplicate,
            window.stacked,
            width,
        ));
    }
    if window.overflow && window.end < rows.len() {
        lines.resize(usize::from(area.height).saturating_sub(1), Line::default());
        lines.push(model_overflow_row_at(
            "",
            HOOKS_DOWN_MARKER,
            rows.len() - window.end,
            "below",
            area.width,
        ));
    }
    lines
}

fn detail_lines(area: Rect, session: &LiveSession, beside: bool) -> Vec<Line<'static>> {
    let pipe = if beside { RESUME_DETAIL_PIPE } else { "" };
    let width = usize::from(area.width).saturating_sub(cols(pipe));
    let height = usize::from(area.height);
    let heading = Style::new()
        .fg(model_id_color())
        .add_modifier(Modifier::BOLD);
    let text = Style::new().fg(ai_color());
    let mut lines = Vec::new();
    if beside {
        lines.extend([
            Line::styled(CENTER_SESSION_DETAILS, heading),
            Line::default(),
            Line::styled(
                name(session, false, width),
                text.add_modifier(Modifier::BOLD),
            ),
            Line::from(vec![
                bullet(session.status),
                Span::styled(status_name(session.status), text),
            ]),
        ]);
    }
    lines.push(Line::default());
    for (label, value) in [
        (CENTER_MODEL, session.model.as_str()),
        (CENTER_DIRECTORY, session.cwd.as_str()),
        (CENTER_BRANCH, session.branch.as_deref().unwrap_or_default()),
    ] {
        if !value.is_empty() && lines.len() < height {
            let prefix = padded(label.into(), RESUME_DETAIL_LABEL_WIDTH);
            let budget = width.saturating_sub(cols(&prefix));
            let value = if label == CENTER_DIRECTORY {
                ellipsize_start(&clean(value), budget)
            } else {
                ellipsize(&clean(value), budget)
            };
            lines.push(Line::from(vec![
                Span::styled(prefix, dim()),
                Span::styled(value, text),
            ]));
        }
    }
    for (label, value) in [
        (CENTER_ACTIVITY, &session.activity),
        (CENTER_PROMPT, &session.prompt),
    ] {
        // A heading always stays with at least one line of its snippet.
        if !value.is_empty() && lines.len() + 3 <= height {
            lines.push(Line::default());
            lines.push(Line::styled(label, heading));
            let snippets = wrap_text(&clean(value), width as u16);
            for line in snippets.iter().take(3) {
                lines.push(Line::styled(line.clone(), text));
            }
            if snippets.len() > 3 {
                lines.push(Line::styled(STATUS_ELLIPSIS, dim()));
            }
        }
    }
    lines.resize(height, Line::default());
    if beside {
        for line in &mut lines {
            line.spans.insert(0, Span::styled(pipe, dim()));
        }
    }
    lines
}

/// Paint the live session picker, including the selected session's facts
/// beside the list or, when the whole list fits, in the spare rows below.
pub fn render_agent_center(area: Rect, buf: &mut Buffer, center: &AgentCenter) {
    if area.is_empty() {
        return;
    }
    let frame = Frame::new(area, center);
    let (rows, counts) = center.listed();
    Paragraph::new(title(center.group, area.width)).render(frame.title, buf);
    Paragraph::new(tabs(counts, center.filter, area.width)).render(frame.tabs, buf);
    Paragraph::new(rule_with_label(area.width, "")).render(frame.separator, buf);
    Paragraph::new(search_line(center, area.width)).render(frame.query, buf);
    let label = if let Some(session) = rows.get(center.selected) {
        let window = Window::new(frame.list, center, &rows);
        let mut list = list_lines(frame.list, center, &rows, &window);
        if !frame.details.is_empty() {
            Paragraph::new(detail_lines(frame.details, session, true)).render(frame.details, buf);
        } else if window.start == 0 && window.end == rows.len() {
            let spare = frame.list.height.saturating_sub(list.len() as u16);
            if spare > 1 && usize::from(frame.list.width) > RESUME_DETAIL_LABEL_WIDTH {
                let below = Rect::new(0, 0, frame.list.width, spare);
                list.extend(detail_lines(below, session, false));
            }
        }
        Paragraph::new(list).render(frame.list, buf);
        rule_label(
            center.selected,
            rows.len(),
            (window.start, window.end),
            area.width,
        )
    } else {
        let empty = if center.search.is_some() || center.filter != 0 {
            CENTER_NO_MATCH
        } else if center.discovered {
            CENTER_NO_LIVE
        } else {
            CENTER_LOADING
        };
        Paragraph::new(model_placeholder_row(
            empty,
            menu_dim_color(),
            frame.list.width,
        ))
        .render(frame.list, buf);
        String::new()
    };
    Paragraph::new(rule_with_label(area.width, &label)).render(frame.rule, buf);
    Paragraph::new(hints(center, rows.len(), frame.hints)).render(frame.hints, buf);
}
