//! `/agents`: the live sibling of `resume_view` (`docs/agents/agent-center.md`).
//! Reserve the highlighted task first. Spend spare height on group labels,
//! shortcuts, and (when too narrow for a second column) compact details.

use super::agent::agent_counters_clause;
use super::footer::workspace_chain;
use super::header::page_title_line;
use super::menu::centered_window_rows;
use super::model_view::model_placeholder_row;
use super::resume_view::{Hint, chip, hint_line, notice_line, padded, rule_label};
use super::theme::*;
use super::transcript::rule_with_label;
use super::wrap::{clamp_spans, cols, ellipsize, ellipsize_start, spans_cols};
use super::*;
use crate::app::agent_center::{
    AgentCenter, FILTERS, Filter, SHORTCUTS, Source, Task, TaskStatus, Tasks, preview,
};
use crate::session::relative_age;
use ratatui::style::Stylize;

fn label(filter: Filter) -> &'static str {
    match filter {
        Filter::All => "All",
        Filter::NeedsYou => "Needs you",
        Filter::Working => "Working",
        Filter::Ready => "Ready",
        Filter::Inactive => "Inactive",
    }
}

pub(super) fn clean(text: &str) -> String {
    preview(text).replace(char::is_control, " ")
}

fn filters(center: &AgentCenter, tasks: &Tasks<'_>, width: u16) -> Line<'static> {
    let mut spans = vec![Span::raw(RESUME_INDENT)];
    let make = |f| {
        chip(
            &format!("{} {}", label(f), tasks.counts[f as usize]),
            f == center.filter,
            true,
        )
    };
    spans.extend(FILTERS.map(make));
    if spans_cols(&spans) > usize::from(width) {
        spans.truncate(1);
        spans.push(make(center.filter));
    }
    let group = if center.by_status {
        "Status"
    } else {
        "Directory"
    };
    let grouping = format!("  Group: {group}");
    if spans_cols(&spans) + cols(&grouping) <= usize::from(width) {
        spans.push(Span::styled(grouping, Style::new().fg(menu_dim_color())));
    }
    Line::from(spans)
}

/// A one-row field with a painted caret, also the attached controller's
/// composer. Keep the insertion point in view, even in a multi-line paste.
pub(super) fn field_line(
    field: &TextArea,
    prompt: &str,
    color: Color,
    width: u16,
) -> Line<'static> {
    let (before, after) = field.text().split_at(field.cursor());
    let prefix = format!("{RESUME_INDENT}{prompt}");
    let room = usize::from(width).saturating_sub(cols(&prefix) + cols(CENTER_CARET));
    let before = ellipsize_start(&before.replace(char::is_control, " "), room);
    let after = ellipsize(
        &after.replace(char::is_control, " "),
        room.saturating_sub(cols(&before)),
    );
    Line::from(vec![
        Span::styled(prefix, Style::new().fg(color)),
        Span::raw(before),
        Span::styled(CENTER_CARET, Style::new().fg(menu_selected_color())),
        Span::raw(after),
    ])
}

/// Reachable writers open by path like saved sessions, but look and act
/// like live chats. An inactive row immediately regains its age and archive.
fn display_source<'a>(task: &Task<'a>) -> Source<'a> {
    match task.source {
        Source::Saved(s) if task.status != TaskStatus::Inactive => Source::Live(s),
        source => source,
    }
}

fn name(app: &App, task: &Task<'_>) -> String {
    match task.source {
        Source::Main => app
            .thread_title()
            .or_else(|| app.center_prompt())
            .map_or_else(
                || "Main".into(),
                |s| format!("Main{FOOTER_SEPARATOR}{}", clean(s)),
            ),
        Source::Agent(a) => clean(&a.description),
        Source::Live(s) | Source::Saved(s) => clean(s.name()),
    }
}

/// The list and details use the same words. A stopped agent keeps its
/// specific label and a quiet ring, not a success or failure signal.
fn status(task: &Task<'_>) -> (&'static str, &'static str, Color) {
    if let (TaskStatus::Ready, Source::Agent(a)) = (task.status, task.source) {
        let color = if a.status.ok() {
            tool_ok_color()
        } else {
            menu_dim_color()
        };
        return (a.status.label(), CENTER_IDLE_MARK, color);
    }
    chat_status(task.status)
}

/// External chat headers carry the identical status as their live task row.
pub(super) fn chat_status(status: TaskStatus) -> (&'static str, &'static str, Color) {
    match status {
        TaskStatus::NeedsInput => (CENTER_NEEDS_INPUT, CENTER_ACTIVE_MARK, status_retry_color()),
        TaskStatus::Error => (CENTER_ERROR, CENTER_ERROR_MARK, error_color()),
        TaskStatus::Working => (
            label(Filter::Working),
            CENTER_ACTIVE_MARK,
            menu_selected_color(),
        ),
        TaskStatus::Ready => (label(Filter::Ready), CENTER_IDLE_MARK, tool_ok_color()),
        TaskStatus::Inactive => (label(Filter::Inactive), CENTER_IDLE_MARK, menu_dim_color()),
    }
}

/// The header and tasks use the same column widths, dropping Updated and
/// then Status rather than truncating the task down to its marker.
fn columns(app: &App, task: Option<&Task<'_>>, selected: bool, width: u16) -> Line<'static> {
    let dim = Style::new().fg(menu_dim_color());
    let accent = Style::new().fg(menu_selected_color());
    let marker = if selected {
        RESUME_MARKER.to_owned()
    } else {
        " ".repeat(cols(RESUME_MARKER))
    };
    let (status, mark) = match task {
        Some(task) => {
            let (text, symbol, color) = status(task);
            (text, Span::styled(symbol, Style::new().fg(color).bold()))
        }
        None => ("Status", Span::raw(" ".repeat(cols(CENTER_ACTIVE_MARK)))),
    };
    let width =
        usize::from(width).saturating_sub(cols(RESUME_INDENT) * 2 + cols(&marker) + mark.width());
    let show_status = width >= CENTER_MIN_TASK + CENTER_STATUS_WIDTH;
    let show_age = width >= CENTER_MIN_TASK + CENTER_STATUS_WIDTH + RESUME_AGE_WIDTH;
    let task_width = width
        - usize::from(show_status) * CENTER_STATUS_WIDTH
        - usize::from(show_age) * RESUME_AGE_WIDTH;
    let title = task.map_or_else(|| "Task".to_string(), |task| name(app, task));
    let title_style = if selected {
        accent.bold()
    } else if task.is_none() {
        dim
    } else {
        Style::new()
    };
    let mut spans = vec![
        Span::raw(RESUME_INDENT),
        Span::styled(marker, accent),
        mark,
        Span::styled(
            padded(ellipsize(&title, task_width.saturating_sub(1)), task_width),
            title_style,
        ),
    ];
    if show_status {
        spans.push(Span::styled(
            padded(status.into(), CENTER_STATUS_WIDTH),
            dim,
        ));
    }
    if show_age {
        let age = match task.map(display_source) {
            None => "Updated".into(),
            Some(Source::Saved(s)) => relative_age(s.updated_secs),
            Some(Source::Main) if app.viewed_agent().is_none() => "Current".into(),
            Some(Source::Agent(a)) if app.viewed_agent().is_some_and(|run| a.id == run.id) => {
                "Current".into()
            }
            _ => "Live".into(),
        };
        spans.push(Span::styled(ellipsize(&age, RESUME_AGE_WIDTH), dim));
    }
    let line = Line::from(spans);
    if selected {
        line.bg(resume_selected_bg())
    } else {
        line
    }
}

fn details(app: &App, task: &Task<'_>, width: u16, compact: bool) -> Vec<Line<'static>> {
    let dim = Style::new().fg(menu_dim_color());
    let mut lines = Vec::new();
    let source = display_source(task);
    let (kind, branch, id, prompt) = match source {
        Source::Main => (
            "Main",
            app.git_branch(),
            None,
            app.center_prompt().unwrap_or_default(),
        ),
        Source::Agent(a) => (
            a.agent_type.as_str(),
            app.git_branch(),
            Some(a.id.as_str()),
            a.prompt.as_str(),
        ),
        Source::Live(s) | Source::Saved(s) => (
            if matches!(source, Source::Live(_)) {
                CENTER_LIVE_CHAT
            } else {
                "Saved chat"
            },
            s.branch.as_deref(),
            Some(s.id.as_str()),
            s.preview.as_str(),
        ),
    };
    let mut facts = format!("{}{FOOTER_SEPARATOR}{}", clean(kind), status(task).0);
    match source {
        Source::Main => {
            if let Some(s) = &app.session {
                facts.push_str(&format!("{FOOTER_SEPARATOR}{}", clean(&s.model)));
            }
        }
        Source::Agent(a) => facts.push_str(&format!(
            "{FOOTER_SEPARATOR}{}{}",
            format_elapsed(a.runtime.as_secs()),
            agent_counters_clause(a.tool_uses, a.tokens)
        )),
        Source::Live(_) => {}
        Source::Saved(s) => facts.push_str(&format!(
            "{FOOTER_SEPARATOR}{}",
            relative_age(s.updated_secs)
        )),
    }
    if !compact {
        lines.push(page_title_line("Task details", width));
        lines.push(model_placeholder_row(
            &name(app, task),
            menu_selected_color(),
            width,
        ));
    }
    lines.push(model_placeholder_row(&facts, menu_dim_color(), width));
    let dir = display_cwd(Path::new(task.directory), app.path_display().home());
    let branch = branch.map(clean);
    lines.push(Line::from(workspace_chain(
        &clean(&dir),
        branch.as_deref(),
        usize::from(width).saturating_sub(cols(RESUME_INDENT)),
        |path, room| {
            vec![
                Span::raw(RESUME_INDENT),
                Span::styled(ellipsize_start(path, room), dim),
            ]
        },
        model_id_color(),
    )));
    if compact {
        return lines;
    }
    if let Some(id) = id.filter(|s| !s.is_empty()) {
        lines.push(model_placeholder_row(
            &format!("ID: {}", clean(id)),
            menu_dim_color(),
            width,
        ));
    }
    if let Source::Agent(a) = task.source {
        let activity =
            a.activity_shown(|name, args| tool::shown_args(name, args, app.path_display()));
        lines.push(model_placeholder_row(
            &clean(&activity),
            menu_dim_color(),
            width,
        ));
    }
    if !prompt.is_empty() {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            format!("{RESUME_INDENT}Prompt"),
            dim,
        )));
        let room = width.saturating_sub(2 * cols(RESUME_INDENT) as u16);
        lines.extend(
            wrap_text(&clean(prompt), room)
                .into_iter()
                .map(|s| Line::raw(format!("{RESUME_INDENT}{s}"))),
        );
    }
    lines
}

pub(super) fn hint(key: &'static str, label: &'static str, rank: u8) -> Hint {
    Hint { key, label, rank }
}

fn footer(
    center: &AgentCenter,
    selected: Option<&Task<'_>>,
    observing: bool,
    width: u16,
) -> Line<'static> {
    if center.opening {
        return hint_line(&[hint("esc", "cancel", 0)], width);
    }
    if center.confirming {
        return hint_line(&[hint("y", "archive", 0), hint("esc", "cancel", 0)], width);
    }
    let mut keys = vec![hint("↑↓", "move", 3), hint("tab", "filter", 4)];
    if center.search.is_none() {
        keys.push(hint("/", "search", 2));
        keys.push(hint("n", CENTER_NEW_CHAT, 3));
        match selected.map(display_source) {
            Some(Source::Agent(a)) if !observing && !a.status.is_final() => {
                keys.push(hint("x", "stop", 5))
            }
            Some(Source::Saved(_)) => keys.push(hint("a", "archive", 5)),
            _ => {}
        }
        keys.push(hint("ctrl+g", "group", 6));
        keys.push(hint("?", "help", 1));
    }
    if let Some(task) = selected {
        let action = if matches!(display_source(task), Source::Saved(_)) {
            "resume"
        } else {
            "open"
        };
        keys.push(hint("enter", action, 1));
    }
    keys.push(hint(
        "esc",
        if center.search.is_some() {
            "clear"
        } else {
            "close"
        },
        0,
    ));
    hint_line(&keys, width)
}

fn shortcuts(area: Rect, buf: &mut Buffer, selected: usize) {
    let w = area.width;
    let h = usize::from(area.height);
    let mut lines = vec![page_title_line(CENTER_HELP_TITLE, w)];
    if h > SHORTCUTS.len() + 2 {
        lines.push(Line::default());
    }
    let room = h.saturating_sub(lines.len() + 1);
    let first = menu::centered_window(SHORTCUTS.len(), selected, room);
    for (i, &(key, label)) in SHORTCUTS.iter().enumerate().skip(first).take(room) {
        let ink = if i == selected {
            Style::new().bold()
        } else {
            Style::new().fg(menu_dim_color())
        };
        lines.push(clamp_spans(
            vec![
                Span::raw(RESUME_INDENT),
                Span::styled(
                    padded(key.into(), CENTER_HELP_KEY_WIDTH),
                    Style::new().fg(menu_selected_color()),
                ),
                Span::styled(label, ink),
            ],
            usize::from(w),
        ));
    }
    if h > 1 {
        lines.resize(h - 1, Line::default());
        lines.push(hint_line(
            &[hint("↑↓", "move", 1), hint("esc", "back", 0)],
            w,
        ));
    }
    Paragraph::new(lines).render(area, buf);
}

/// A read-only saved transcript over the center. Share the `/resume`
/// pager's geometry and pinned headers, not its entry arrows or Enter.
pub fn render_center_preview(
    area: Rect,
    buf: &mut Buffer,
    app: &App,
    page: Option<&SessionTranscript>,
) {
    let Some(center) = &app.agent_center else {
        return;
    };
    let Some(preview) = &center.preview else {
        return;
    };
    let w = area.width;
    let title = match preview.state {
        ResumePreviewState::Loading => CENTER_READING,
        _ if center.watching => CENTER_FOLLOWING,
        _ => CENTER_SNAPSHOT,
    };
    let line = if center.opening {
        model_placeholder_row(CENTER_OPENING, menu_dim_color(), w)
    } else if let Some(notice) = &center.notice {
        notice_line(notice, w)
    } else {
        session_line(app, w)
    };
    let back = hint(CENTER_BACK, "agents", 0);
    let hints = if center.opening {
        vec![hint_line(&[back], w)]
    } else {
        let actions = [
            back,
            hint("r", "retry", 1),
            hint("f", "fork", 2),
            hint("n", CENTER_NEW_CHAT, 3),
        ];
        let movement = [
            hint("↑/↓", "scroll", 2),
            hint("pgup/pgdn", "page", 4),
            hint("home", "top", 3),
            hint("end", if center.watching { "follow" } else { "bottom" }, 1),
        ];
        vec![hint_line(&actions, w), hint_line(&movement, w)]
    };
    let frame = resume_view::PreviewFrame {
        title: page_title_line(title, w),
        session: line,
        hints,
        tail: &[],
    };
    resume_view::render_preview(area, buf, preview, page, frame);
}

pub(super) fn session_line(app: &App, width: u16) -> Line<'static> {
    let name = app
        .center_session()
        .map_or("", crate::session::SessionSummary::name);
    resume_view::preview_title_line(&clean(name), width)
}

/// Paint the alternate-screen command center. Return the visible task count
/// (without headers) for the next Page Up / Page Down.
pub fn render_agent_center(area: Rect, buf: &mut Buffer, app: &App) -> usize {
    let Some(center) = app.agent_center.as_ref() else {
        return 0;
    };
    if area.is_empty() {
        return 0;
    }
    if let Some(selected) = center.help {
        shortcuts(area, buf, selected);
        return 0;
    }
    let tasks = center.tasks(app);
    let selected = tasks.selected.map(|i| &tasks.rows[i]);
    let (w, h) = (area.width, area.height);
    let split = w >= CENTER_SPLIT && h >= 10 && selected.is_some();
    let compact = !split && h >= 13 && selected.is_some();
    let list_width = if split { w * 3 / 5 } else { w };
    let mut head = Vec::new();
    if h >= 5 {
        head.push(page_title_line(CENTER_TITLE, w));
    }
    if h >= 12 {
        head.push(Line::default());
    }
    if h >= 6 {
        head.push(filters(center, &tasks, w));
    }
    if h >= 4 {
        if center.opening {
            head.push(model_placeholder_row(CENTER_OPENING, menu_dim_color(), w));
        } else if center.confirming {
            head.push(model_placeholder_row(
                "Archive this saved chat? Restore it from /resume",
                menu_selected_color(),
                w,
            ));
        } else if let Some(notice) = &center.notice {
            head.push(notice_line(notice, w));
        } else if let Some(field) = &center.search {
            head.push(field_line(field, RESUME_SEARCH_PROMPT, menu_dim_color(), w));
        } else if center.loading() {
            head.push(model_placeholder_row(
                "Loading saved chats…",
                menu_dim_color(),
                w,
            ));
        } else if !tasks.rows.is_empty() && selected.is_none() {
            head.push(model_placeholder_row(
                "Task no longer listed — use ↑↓ to select another",
                menu_dim_color(),
                w,
            ));
        } else if h >= 12 {
            head.push(Line::default());
        }
    }
    let mut foot = Vec::new();
    if compact && let Some(task) = selected {
        foot.extend(details(app, task, w, true));
    }
    if h >= 2 {
        foot.push(footer(center, selected, app.controlled_elsewhere(), w));
    }
    let body_y = area.y + head.len() as u16;
    let body_height = h.saturating_sub((head.len() + foot.len()) as u16 + u16::from(h >= 7));
    Paragraph::new(head).render(Rect::new(area.x, area.y, w, body_y - area.y), buf);
    let mut list = Vec::new();
    if h >= 9 {
        list.push(columns(app, None, false, list_width));
    }
    let available = usize::from(body_height).saturating_sub(list.len());
    let group = |i: usize| {
        if center.by_status {
            label(tasks.rows[i].status.filter())
        } else {
            tasks.rows[i].directory
        }
    };
    let heights: Vec<_> = (0..tasks.rows.len())
        .map(|i| 1 + usize::from(available > 1 && (i == 0 || group(i) != group(i - 1))))
        .collect();
    let (start, end) =
        centered_window_rows(&heights, tasks.selected.unwrap_or(0), available, usize::MAX);
    for (i, &height) in heights.iter().enumerate().take(end).skip(start) {
        if height > 1 {
            let title = if center.by_status {
                group(i).to_string()
            } else if group(i).is_empty() {
                "Current directory".into()
            } else {
                display_cwd(Path::new(group(i)), app.path_display().home())
            };
            list.push(model_placeholder_row(&clean(&title), menu_dim_color(), list_width).bold());
        }
        list.push(columns(
            app,
            Some(&tasks.rows[i]),
            Some(i) == tasks.selected,
            list_width,
        ));
    }
    if tasks.rows.is_empty() {
        let text = if center.loading() {
            "Loading tasks…"
        } else {
            "No matching tasks"
        };
        list.push(model_placeholder_row(text, menu_dim_color(), list_width));
    }
    Paragraph::new(list).render(Rect::new(area.x, body_y, list_width, body_height), buf);
    if split && let Some(task) = selected {
        let width = w - list_width;
        let lines = details(
            app,
            task,
            width.saturating_sub(cols(CENTER_GUTTER) as u16),
            false,
        );
        let rows = (0..body_height)
            .map(|i| {
                Line::from_iter(
                    std::iter::once(Span::styled(
                        CENTER_GUTTER,
                        Style::new().fg(menu_dim_color()),
                    ))
                    .chain(lines.get(i as usize).cloned().unwrap_or_default().spans),
                )
            })
            .collect::<Vec<_>>();
        Paragraph::new(rows).render(
            Rect::new(area.x + list_width, body_y, width, body_height),
            buf,
        );
    }
    if h >= 7 {
        let position = tasks.selected.map_or_else(String::new, |i| {
            rule_label(i, tasks.rows.len(), (start, end), w)
        });
        foot.insert(0, rule_with_label(w, &position));
    }
    Paragraph::new(foot).render(
        Rect::new(
            area.x,
            body_y + body_height,
            w,
            area.bottom() - body_y - body_height,
        ),
        buf,
    );
    end - start
}
