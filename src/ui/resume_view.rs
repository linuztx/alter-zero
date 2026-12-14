//! The full-screen `/resume` session picker. See `docs/sessions/resume.md`.
//!
//! One page, top to bottom: the title, the Filter/Status/Sort toolbar, the
//! search line — each with a gap under it while the screen has rows to spare — then
//! the session list, inset from both edges, and the bottom rule counting the
//! selection over two rows of key hints. A session is one line, its age and
//! then what it began with (its directory between them where that tells
//! sessions apart); Ctrl+O makes it two, what it began with over its age,
//! directory and branch. The selected one is tinted across the list,
//! and Ctrl+E opens it: its details, then where its conversation left off.
//! Ctrl+T trades the list for the whole conversation under its title, in the
//! same frame: the transcript the Ctrl+O pager would show, inset like the
//! list, over the rule placing the window and the preview's own hints.

use std::path::Path;

use chrono::{DateTime, FixedOffset};

use super::header::page_title_line;
use super::menu::centered_window_rows;
use super::model_view::{model_overflow_row_at, model_placeholder_row};
use super::theme::*;
use super::transcript::{SessionTranscript, rule_with_label, tool_view_separator};
use super::wrap::{clamp_spans, cols, ellipsize, ellipsize_start, spans_cols};
use super::*;

/// How many lines a session takes in the list at `density`, and how many
/// blank rows separate two sessions.
const fn row_shape(density: ResumeDensity) -> (usize, usize) {
    match density {
        ResumeDensity::Comfortable => (2, 1),
        ResumeDensity::Dense => (1, 0),
    }
}

/// One key hint: the key, what it does, and how readily it gives way on a
/// narrow screen (the highest rank first; `0` never).
pub(super) struct Hint {
    pub(super) key: &'static str,
    pub(super) label: &'static str,
    pub(super) rank: u8,
}

/// The toolbar's label for a filter mode.
const fn filter_label(filter: ResumeFilter) -> &'static str {
    match filter {
        ResumeFilter::Cwd => "Cwd",
        ResumeFilter::Repo => "Repo",
        ResumeFilter::All => "All",
    }
}

/// The toolbar's label for a status.
const fn status_label(status: ResumeStatus) -> &'static str {
    match status {
        ResumeStatus::Active => "Active",
        ResumeStatus::Archived => "Archived",
    }
}

/// The toolbar's label for a sort key.
const fn sort_label(sort: ResumeSort) -> &'static str {
    match sort {
        ResumeSort::Updated => "Updated",
        ResumeSort::Created => "Created",
    }
}

/// One toolbar value as a chip, ` {label} `: the chosen value of the
/// focused control in the accent chip, the other control's chosen value on
/// a quieter ground, and a value not chosen as dim text.
pub(super) fn chip(label: &str, chosen: bool, focused: bool) -> Span<'static> {
    let style = match (chosen, focused) {
        (true, true) => Style::new()
            .fg(resume_focus_fg())
            .bg(resume_focus_bg())
            .add_modifier(Modifier::BOLD),
        (true, false) => Style::new()
            .fg(resume_choice_fg())
            .bg(resume_choice_bg())
            .add_modifier(Modifier::BOLD),
        (false, _) => Style::new().fg(menu_dim_color()),
    };
    Span::styled(format!(" {label} "), style)
}

/// The toolbar row: every value of the three controls when they fit — the
/// Filter's `Repo` only inside a checkout — else each control's chosen
/// value, else only the focused control's.
fn toolbar_line(picker: &ResumePicker, width: u16) -> Line<'static> {
    let dim = Style::new().fg(menu_dim_color());
    let filter_focused = picker.focus == ResumeControl::Filter;
    let status_focused = picker.focus == ResumeControl::Status;
    let sort_focused = picker.focus == ResumeControl::Sort;
    let filter_chip = chip(filter_label(picker.filter), true, filter_focused);
    let status_chip = chip(status_label(picker.status), true, status_focused);
    let sort_chip = chip(sort_label(picker.sort), true, sort_focused);
    let mut full = vec![Span::styled("Filter: ", dim)];
    for filter in [ResumeFilter::Cwd, ResumeFilter::Repo, ResumeFilter::All] {
        if filter == ResumeFilter::Repo && picker.repo.is_none() {
            continue;
        }
        full.push(chip(
            filter_label(filter),
            picker.filter == filter,
            filter_focused,
        ));
    }
    full.extend([
        Span::styled(RESUME_TOOLBAR_GAP, dim),
        Span::styled("Status: ", dim),
        chip(
            status_label(ResumeStatus::Active),
            picker.status == ResumeStatus::Active,
            status_focused,
        ),
        chip(
            status_label(ResumeStatus::Archived),
            picker.status == ResumeStatus::Archived,
            status_focused,
        ),
        Span::styled(RESUME_TOOLBAR_GAP, dim),
        Span::styled("Sort: ", dim),
        chip(
            sort_label(ResumeSort::Updated),
            picker.sort == ResumeSort::Updated,
            sort_focused,
        ),
        chip(
            sort_label(ResumeSort::Created),
            picker.sort == ResumeSort::Created,
            sort_focused,
        ),
    ]);
    let compact = vec![
        Span::styled("Filter:", dim),
        filter_chip.clone(),
        Span::styled(RESUME_TOOLBAR_COMPACT_GAP, dim),
        Span::styled("Status:", dim),
        status_chip.clone(),
        Span::styled(RESUME_TOOLBAR_COMPACT_GAP, dim),
        Span::styled("Sort:", dim),
        sort_chip.clone(),
    ];
    let focused = match picker.focus {
        ResumeControl::Filter => vec![Span::styled("Filter:", dim), filter_chip],
        ResumeControl::Status => vec![Span::styled("Status:", dim), status_chip],
        ResumeControl::Sort => vec![Span::styled("Sort:", dim), sort_chip],
    };
    let room = usize::from(width).saturating_sub(cols(RESUME_INDENT));
    let chosen = [full, compact]
        .into_iter()
        .find(|spans| spans_cols(spans) <= room)
        .unwrap_or(focused);
    let mut spans = vec![Span::raw(RESUME_INDENT)];
    spans.extend(chosen);
    Line::from(spans)
}

/// The search row: the dim placeholder, or the prompt and the query typed —
/// or, in their place until the next key, what Ctrl+A just did, or in red
/// why it could not, cut to the `width`.
fn search_line(picker: &ResumePicker, width: u16) -> Line<'static> {
    if let Some(notice) = &picker.notice {
        return notice_line(notice, width);
    }
    let dim = Style::new().fg(menu_dim_color());
    let query = picker.query.as_str();
    let mut spans = vec![Span::raw(RESUME_INDENT)];
    if query.is_empty() {
        spans.push(Span::styled(RESUME_SEARCH_PLACEHOLDER, dim));
    } else {
        spans.push(Span::styled(RESUME_SEARCH_PROMPT, dim));
        spans.push(Span::styled(
            query.to_string(),
            Style::new().fg(search_query_color()),
        ));
    }
    Line::from(spans)
}

/// A [`ResumeNotice`] on a line of its own, cut to `width`: what was done
/// in the notice colour, why it could not be in the error colour.
pub(super) fn notice_line(notice: &ResumeNotice, width: u16) -> Line<'static> {
    let room = usize::from(width).saturating_sub(cols(RESUME_INDENT));
    let color = if notice.failed {
        error_color()
    } else {
        resume_notice_color()
    };
    Line::from(vec![
        Span::raw(RESUME_INDENT),
        Span::styled(ellipsize(&notice.text, room), Style::new().fg(color)),
    ])
}

/// What the page shows where the list would be, when there is no row: with
/// nothing typed, the filter hid every session of the status listed.
fn empty_list_text(picker: &ResumePicker) -> &'static str {
    let archived = picker.status == ResumeStatus::Archived;
    if !picker
        .sessions
        .iter()
        .any(|session| session.archived == archived)
    {
        if archived {
            RESUME_NO_ARCHIVED
        } else {
            RESUME_NO_SESSIONS
        }
    } else if !picker.query.is_empty() {
        RESUME_NO_MATCH
    } else {
        match (picker.filter == ResumeFilter::Repo, archived) {
            (true, false) => RESUME_NO_REPO_SESSIONS,
            (true, true) => RESUME_NO_ARCHIVED_REPO,
            (false, false) => RESUME_NO_CWD_SESSIONS,
            (false, true) => RESUME_NO_ARCHIVED_CWD,
        }
    }
}

/// How wide a row's directory column is in a list `width` columns wide:
/// half of what the indent and the age leave, less the gap after it, within
/// [`RESUME_CWD_MIN_WIDTH`]..=[`RESUME_CWD_MAX_WIDTH`].
fn cwd_width(width: usize) -> usize {
    let after_age = width.saturating_sub(cols(RESUME_INDENT) + RESUME_AGE_WIDTH);
    (after_age / 2)
        .saturating_sub(RESUME_CWD_GAP)
        .clamp(RESUME_CWD_MIN_WIDTH, RESUME_CWD_MAX_WIDTH)
}

/// How wide a dense list's directory column is, gap included: `0` — no
/// column — unless the `matches` span more than the picker's own directory
/// and a row `width` columns wide has [`RESUME_DENSE_CWD_MIN_ROW`] for it;
/// else as wide as the longest directory, home folded to `~`, within a
/// third of what the marker and the age leave. One width for the list, so
/// the titles line up after it.
fn dense_cwd_column(
    app: &App,
    picker: &ResumePicker,
    matches: &[&crate::session::SessionSummary],
    width: usize,
) -> usize {
    if picker.density != ResumeDensity::Dense
        || width < RESUME_DENSE_CWD_MIN_ROW
        || matches.iter().all(|session| session.cwd == picker.cwd)
    {
        return 0;
    }
    let home = app.path_display().home();
    let longest = matches
        .iter()
        .map(|session| cols(&display_cwd(Path::new(&session.cwd), home)))
        .max()
        .unwrap_or(0);
    let third = width.saturating_sub(cols(RESUME_MARKER) + RESUME_AGE_WIDTH) / 3;
    (longest + RESUME_CWD_GAP).min(third)
}

/// `text` padded with spaces to `width` display columns.
pub(super) fn padded(mut text: String, width: usize) -> String {
    let pad = width.saturating_sub(cols(&text));
    text.push_str(&" ".repeat(pad));
    text
}

/// A session's lines, `width` columns wide. Comfortable, two: the marker and
/// the title, then the age of the active sort key, the directory — when the
/// filter lets sessions from elsewhere in, or this one ran elsewhere — and
/// the branch. Dense, one: the marker, the age, the directory in a column
/// `cwd_column` wide ([`dense_cwd_column`]; none when `0`) and the title.
/// The selected session's lines are padded across the list on the selection
/// tint, its title in the accent. Expanded (Ctrl+E), the selected session
/// trades its second line for its details ([`detail_lines`]), at most `room`
/// lines in all, and only its title is tinted.
fn session_lines(
    app: &App,
    picker: &ResumePicker,
    session: &crate::session::SessionSummary,
    selected: bool,
    (width, cwd_column): (usize, usize),
    room: usize,
) -> Vec<Line<'static>> {
    let expanded = selected && picker.expanded;
    let (marker, title_style, meta_style) = if selected {
        let marker = if expanded {
            RESUME_EXPANDED_MARKER
        } else {
            RESUME_MARKER
        };
        (
            Span::styled(marker, Style::new().fg(menu_selected_color())),
            Style::new()
                .fg(menu_selected_color())
                .add_modifier(Modifier::BOLD),
            Style::new().fg(model_id_color()),
        )
    } else {
        (
            Span::raw(RESUME_INDENT),
            Style::new().fg(ai_color()),
            Style::new().fg(menu_dim_color()),
        )
    };
    let secs = match picker.sort {
        ResumeSort::Updated => session.updated_secs,
        ResumeSort::Created => session.created_secs,
    };
    let age = padded(crate::session::relative_age(secs), RESUME_AGE_WIDTH);
    let rows = match picker.density {
        ResumeDensity::Dense => {
            let room = width.saturating_sub(cols(RESUME_MARKER) + RESUME_AGE_WIDTH + cwd_column);
            let mut row = vec![marker, Span::styled(age, meta_style)];
            if cwd_column > 0 {
                let cwd = display_cwd(Path::new(&session.cwd), app.path_display().home());
                row.push(Span::styled(
                    padded(
                        ellipsize_start(&cwd, cwd_column.saturating_sub(RESUME_CWD_GAP)),
                        cwd_column,
                    ),
                    meta_style,
                ));
            }
            row.push(Span::styled(ellipsize(session.name(), room), title_style));
            vec![row]
        }
        ResumeDensity::Comfortable => {
            let title_room = width.saturating_sub(cols(RESUME_MARKER));
            let title = vec![
                marker,
                Span::styled(ellipsize(session.name(), title_room), title_style),
            ];
            if expanded {
                vec![title]
            } else {
                vec![
                    title,
                    comfortable_meta(app, picker, session, age, meta_style, width),
                ]
            }
        }
    };
    let mut lines: Vec<Line<'static>> = rows
        .into_iter()
        .map(|spans| {
            let line = clamp_spans(spans, width);
            if !selected {
                return line;
            }
            let mut spans = line.spans;
            let pad = width.saturating_sub(spans_cols(&spans));
            spans.push(Span::raw(" ".repeat(pad)));
            Line::from(spans).style(Style::new().bg(resume_selected_bg()))
        })
        .collect();
    if expanded {
        let room = room.saturating_sub(lines.len());
        lines.extend(detail_lines(app, picker, session, width, room));
    }
    lines
}

/// When something `secs` before the scan happened, on the local clock —
/// `2026-12-07 9:55 AM` — or `None` until the boundary has said when the
/// scan was ([`ResumePicker::now`]).
fn local_stamp(app: &App, picker: &ResumePicker, secs: u64) -> Option<String> {
    if picker.now == 0 {
        return None;
    }
    let at = picker.now.checked_sub(i64::try_from(secs).ok()?)?;
    let zone = FixedOffset::east_opt(app.local_offset(at)).or_else(|| FixedOffset::east_opt(0))?;
    let local = DateTime::from_timestamp(at, 0)?.with_timezone(&zone);
    Some(local.format("%Y-%m-%d %-I:%M %p").to_string())
}

/// The expanded session's lines under its title, at most `room` of them:
/// its id, when it began and last changed, where it ran and its branch, a
/// blank, then where the conversation left off ([`excerpt_rows`]) — all
/// down a dim gutter that closes on the last line. With less room than the
/// details, the blank and a message line, only the first details that
/// fit.
fn detail_lines(
    app: &App,
    picker: &ResumePicker,
    session: &crate::session::SessionSummary,
    width: usize,
    room: usize,
) -> Vec<Line<'static>> {
    let dim = Style::new().fg(menu_dim_color());
    let plain = Style::new().fg(ai_color());
    let value_room = width
        .saturating_sub(cols(RESUME_INDENT) + cols(RESUME_DETAIL_PIPE) + RESUME_DETAIL_LABEL_WIDTH);
    let detail = |label: &str, value: Span<'static>| {
        vec![
            Span::styled(padded(label.to_string(), RESUME_DETAIL_LABEL_WIDTH), dim),
            value,
        ]
    };
    let value = |text: &str| Span::styled(ellipsize(text, value_room), plain);
    let when = |secs: u64| {
        let age = crate::session::relative_age_long(secs);
        match local_stamp(app, picker, secs) {
            Some(stamp) => format!("{age} · {stamp}"),
            None => age,
        }
    };
    let cwd = display_cwd(Path::new(&session.cwd), app.path_display().home());
    let branch = session
        .branch
        .as_deref()
        .map_or_else(|| Span::styled(RESUME_NO_BRANCH, dim), value);
    let mut rows = vec![
        detail("Session:", value(&session.id)),
        detail("Created:", value(&when(session.created_secs))),
        detail("Updated:", value(&when(session.updated_secs))),
        detail(
            "Directory:",
            Span::styled(ellipsize_start(&cwd, value_room), plain),
        ),
        detail("Branch:", branch),
    ];
    if room > rows.len() + 1 {
        rows.push(Vec::new());
        rows.extend(excerpt_rows(picker, session, width, room - rows.len()));
    } else {
        rows.truncate(room);
    }
    let last = rows.len().saturating_sub(1);
    rows.into_iter()
        .enumerate()
        .map(|(index, row)| {
            let gutter = if index == last {
                RESUME_DETAIL_LAST
            } else {
                RESUME_DETAIL_PIPE
            };
            let mut spans = vec![Span::raw(RESUME_INDENT), Span::styled(gutter, dim)];
            spans.extend(row);
            clamp_spans(spans, width)
        })
        .collect()
}

/// Where the expanded session's conversation left off, in at most `room`
/// rows: the newest of its message lines — the user's plain, the
/// assistant's dim, each message bulleted where it begins, as the
/// transcript does — or what stands in for them while they are read, when
/// there are none, or when the file could not be read.
fn excerpt_rows(
    picker: &ResumePicker,
    session: &crate::session::SessionSummary,
    width: usize,
    room: usize,
) -> Vec<Vec<Span<'static>>> {
    let dim = Style::new().fg(menu_dim_color());
    let state = |text: &'static str, style: Style| vec![vec![Span::styled(text, style)]];
    let lines = match picker.excerpts.get(&session.path) {
        None => return state(RESUME_EXCERPT_LOADING, dim),
        Some(ResumeExcerpt::Unreadable) => {
            return state(RESUME_EXCERPT_UNREADABLE, Style::new().fg(error_color()));
        }
        Some(ResumeExcerpt::Read(lines)) if lines.is_empty() => {
            return state(RESUME_EXCERPT_EMPTY, dim);
        }
        Some(ResumeExcerpt::Read(lines)) => lines,
    };
    let text_room = width
        .saturating_sub(cols(RESUME_INDENT) + cols(RESUME_DETAIL_PIPE) + usize::from(BULLET_WIDTH));
    lines[lines.len().saturating_sub(room)..]
        .iter()
        .map(|line| {
            let (bullet, style) = match line.role {
                Role::User => (USER_BULLET, Style::new().fg(ai_color())),
                _ => (AI_BULLET, dim),
            };
            let bullet = if line.first { bullet } else { INDENT };
            vec![
                Span::styled(bullet, dim),
                Span::styled(ellipsize(&line.text, text_room), style),
            ]
        })
        .collect()
}

/// A comfortable row's second line: the padded `age`, the directory when it
/// tells sessions apart — folded to `~`, its front cut to its column — and
/// the branch.
fn comfortable_meta(
    app: &App,
    picker: &ResumePicker,
    session: &crate::session::SessionSummary,
    age: String,
    meta_style: Style,
    width: usize,
) -> Vec<Span<'static>> {
    let mut meta = vec![Span::raw(RESUME_INDENT), Span::styled(age, meta_style)];
    if picker.filter == ResumeFilter::All || session.cwd != picker.cwd {
        let column = cwd_width(width);
        let cwd = display_cwd(Path::new(&session.cwd), app.path_display().home());
        meta.push(Span::styled(
            padded(ellipsize_start(&cwd, column), column + RESUME_CWD_GAP),
            meta_style,
        ));
    }
    if let Some(branch) = &session.branch {
        let room = width.saturating_sub(spans_cols(&meta) + cols(RESUME_BRANCH_GLYPH));
        meta.push(Span::styled(
            format!("{RESUME_BRANCH_GLYPH}{}", ellipsize(branch, room)),
            meta_style,
        ));
    }
    meta
}

/// The list: the window of sessions that keeps the selection centered, and
/// — when not every session fits — a dim overflow row at each end counting
/// what lies that way, its arrow in the selection marker's column. The row
/// below is kept, blank once nothing lies below; the row above shows only
/// while something lies above, so the first thing under the gap over the
/// list is the first session at the top and the `↑` row once it scrolls.
/// Returns the window, for the rule's position.
fn render_list(
    area: Rect,
    buf: &mut Buffer,
    app: &App,
    picker: &ResumePicker,
    matches: &[&crate::session::SessionSummary],
    selected: usize,
) -> (usize, usize) {
    let rows = usize::from(area.height);
    let width = area.width;
    let columns = usize::from(width);
    // Each session takes its lines and the blank rows under it; the last
    // one's blank may fall off the bottom, hence the budget's spare rows.
    // The selected one, expanded, is as tall as its details.
    let (lines_per, gap) = row_shape(picker.density);
    let shape = (columns, dense_cwd_column(app, picker, matches, columns));
    let selected_lines = |room| session_lines(app, picker, matches[selected], true, shape, room);
    let mut tall = selected_lines(usize::MAX);
    let mut heights = vec![lines_per + gap; matches.len()];
    heights[selected] = tall.len() + gap;
    let fits = heights.iter().sum::<usize>() <= rows + gap;
    // The overflow rows only where a session still fits between them.
    let slots = !fits && rows >= lines_per + 2;
    let mut window = |budget: usize| {
        // Taller than the list, it gives up its oldest message lines first.
        if tall.len() > budget {
            tall = selected_lines(budget);
            heights[selected] = tall.len() + gap;
        }
        centered_window_rows(&heights, selected, budget + gap, usize::MAX)
    };
    // The row below is kept; the row above is spent only once the window,
    // fitted without it, leaves sessions above.
    let (mut start, mut end) = window(if slots { rows - 1 } else { rows });
    if slots && start > 0 {
        (start, end) = window(rows - 2);
    }
    let mut lines: Vec<Line<'static>> = Vec::new();
    if slots && start > 0 {
        lines.push(model_overflow_row_at(
            "",
            HOOKS_UP_MARKER,
            start,
            "above",
            width,
        ));
    }
    let mut tall = Some(tall);
    for (index, session) in matches.iter().enumerate().take(end).skip(start) {
        if index > start {
            lines.extend(std::iter::repeat_n(Line::default(), gap));
        }
        if index == selected {
            lines.extend(tall.take().unwrap_or_default());
        } else {
            lines.extend(session_lines(
                app,
                picker,
                session,
                false,
                shape,
                usize::MAX,
            ));
        }
    }
    let list_rows = if slots { rows - 1 } else { rows };
    lines.truncate(list_rows);
    let below = matches.len() - end;
    if slots && below > 0 {
        lines.resize(list_rows, Line::default());
        lines.push(model_overflow_row_at(
            "",
            HOOKS_DOWN_MARKER,
            below,
            "below",
            width,
        ));
    }
    Paragraph::new(lines).render(area, buf);
    (start, end)
}

/// The rule's label: the selection's place among the rows and how far down
/// the window is (100% whenever every row is in it) — shortened, then cut to
/// the position alone, to leave a dash at each end.
pub(super) fn rule_label(
    selected: usize,
    len: usize,
    window: (usize, usize),
    width: u16,
) -> String {
    let (start, end) = window;
    let hidden = len - (end - start);
    let pct = if hidden == 0 {
        100
    } else {
        (start * 100 + hidden / 2) / hidden
    };
    let n = selected + 1;
    [
        format!(" {n} / {len} · {pct}% "),
        format!(" {n}/{len} · {pct}% "),
        format!(" {pct}% "),
    ]
    .into_iter()
    .find(|label| cols(label) + 2 <= usize::from(width))
    .unwrap_or_default()
}

/// The hint rows, `rows` of them: what the picker's keys do now — Esc clears
/// a search, else starts a new conversation over a fresh one, else goes
/// back to it; Ctrl+A, offered while there is a row, archives or restores
/// it, and Ctrl+T shows its transcript. Two rows split the actions from the
/// movement; one holds the most needed of both.
fn hint_lines(app: &App, picker: &ResumePicker, width: u16, rows: u16) -> Vec<Line<'static>> {
    let esc = if !picker.query.is_empty() {
        "clear search"
    } else if crate::session::preview_of(&app.history).is_none() {
        "start new"
    } else {
        "back"
    };
    let has_rows = !picker.matches().is_empty();
    let archive = has_rows.then_some(Hint {
        key: "ctrl+a",
        label: match picker.status {
            ResumeStatus::Active => "archive",
            ResumeStatus::Archived => "restore",
        },
        rank: 3,
    });
    let actions: Vec<Hint> = [
        Some(Hint {
            key: "enter",
            label: "resume",
            rank: 0,
        }),
        Some(Hint {
            key: "esc",
            label: esc,
            rank: 0,
        }),
        archive,
        Some(Hint {
            key: "tab",
            label: "focus",
            rank: 2,
        }),
        Some(Hint {
            key: "←/→",
            label: "change",
            rank: 3,
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    let movement: Vec<Hint> = [
        Some(Hint {
            key: "↑/↓",
            label: "browse",
            rank: 1,
        }),
        Some(Hint {
            key: "ctrl+o",
            label: picker.density.toggled().name(),
            rank: 3,
        }),
        Some(Hint {
            key: "ctrl+e",
            label: if picker.expanded {
                "collapse"
            } else {
                "expand"
            },
            rank: 3,
        }),
        has_rows.then_some(Hint {
            key: "ctrl+t",
            label: "transcript",
            rank: 3,
        }),
        Some(Hint {
            key: "pgup/pgdn",
            label: "page",
            rank: 4,
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    if rows < 2 {
        let both: Vec<Hint> = actions.into_iter().chain(movement).collect();
        return vec![hint_line(&both, width)];
    }
    vec![hint_line(&actions, width), hint_line(&movement, width)]
}

/// One hint row: every hint while they fit, else without the ones that give
/// way first, each key in the accent beside its dim label.
pub(super) fn hint_line(hints: &[Hint], width: u16) -> Line<'static> {
    let mut kept: Vec<&Hint> = hints.iter().collect();
    let row_cols = |kept: &[&Hint]| {
        cols(RESUME_INDENT)
            + kept
                .iter()
                .map(|hint| cols(hint.key) + 1 + cols(hint.label))
                .sum::<usize>()
            + cols(RESUME_HINT_SEPARATOR) * kept.len().saturating_sub(1)
    };
    while row_cols(&kept) > usize::from(width) {
        let Some(drop) = kept
            .iter()
            .enumerate()
            .filter(|(_, hint)| hint.rank > 0)
            .max_by_key(|(_, hint)| hint.rank)
            .map(|(index, _)| index)
        else {
            break;
        };
        kept.remove(drop);
    }
    let dim = Style::new().fg(menu_dim_color());
    let mut spans = vec![Span::raw(RESUME_INDENT)];
    for (index, hint) in kept.iter().enumerate() {
        if index > 0 {
            spans.push(Span::styled(RESUME_HINT_SEPARATOR, dim));
        }
        spans.push(Span::styled(
            hint.key,
            Style::new().fg(menu_selected_color()),
        ));
        spans.push(Span::styled(format!(" {}", hint.label), dim));
    }
    Line::from(spans)
}

/// The width the transcript preview renders a conversation at on a screen
/// `width` columns wide: the list's, inset from both edges.
#[must_use]
pub fn resume_preview_width(width: u16) -> u16 {
    let inset = u16::try_from(cols(RESUME_INDENT)).unwrap_or(0);
    width.saturating_sub(2 * inset)
}

/// How many blank rows the preview spends under its title and its
/// session's line on a screen `height` rows tall: none until the transcript
/// keeps [`RESUME_PREVIEW_MIN_BODY_ROWS`].
fn preview_gaps(height: u16) -> u16 {
    RESUME_PREVIEW_MAX_GAPS
        .min(height.saturating_sub(RESUME_PREVIEW_CHROME_ROWS + RESUME_PREVIEW_MIN_BODY_ROWS))
}

/// The largest scroll of the transcript preview over a transcript `len`
/// rows long on a screen `height` rows tall — its last row at the bottom of
/// the window.
#[must_use]
pub fn resume_preview_max_scroll(len: usize, height: u16) -> usize {
    let body = height.saturating_sub(RESUME_PREVIEW_CHROME_ROWS + preview_gaps(height));
    len.saturating_sub(usize::from(body))
}

/// The preview's line naming its session: the marker and the title, in the
/// accent its row showed them in.
pub(super) fn preview_title_line(title: &str, width: u16) -> Line<'static> {
    let room = usize::from(width).saturating_sub(cols(RESUME_INDENT) + cols(RESUME_MARKER));
    Line::from(vec![
        Span::raw(RESUME_INDENT),
        Span::styled(RESUME_MARKER, Style::new().fg(menu_selected_color())),
        Span::styled(
            ellipsize(title, room),
            Style::new()
                .fg(menu_selected_color())
                .add_modifier(Modifier::BOLD),
        ),
    ])
}

/// The preview's two hint rows: Enter resumes and Esc goes back, then the
/// transcript pager's keys.
fn preview_hint_lines(width: u16) -> Vec<Line<'static>> {
    let actions = [
        Hint {
            key: "enter",
            label: "resume",
            rank: 0,
        },
        Hint {
            key: "esc",
            label: "back",
            rank: 0,
        },
    ];
    let movement = [
        Hint {
            key: "↑/↓",
            label: "scroll",
            rank: 1,
        },
        Hint {
            key: "←/→",
            label: "entry",
            rank: 3,
        },
        Hint {
            key: "pgup/pgdn",
            label: "page",
            rank: 4,
        },
        Hint {
            key: "home/end",
            label: "jump",
            rank: 2,
        },
    ];
    vec![hint_line(&actions, width), hint_line(&movement, width)]
}

/// One frame for `/resume`, the saved follower and an attached chat. A
/// controller's entry line uses the normally blank third footer row; the
/// transcript window and its scroll range never change with ownership.
pub(super) struct PreviewFrame<'a> {
    pub(super) title: Line<'static>,
    pub(super) session: Line<'static>,
    pub(super) hints: Vec<Line<'static>>,
    pub(super) tail: &'a [String],
}

/// The transcript preview (Ctrl+T), in the list page's frame: the title,
/// the session's line, then its transcript `page` — windowed at the
/// preview's scroll (the draw settled it), inset like the list, the header
/// of a cell the window opens inside pinned over its top — or what stands
/// in for it while it is read, when the file could not be, or when it shows
/// nothing; the rule placing the window, and the preview's hints.
pub(super) fn render_preview(
    area: Rect,
    buf: &mut Buffer,
    preview: &ResumePreview,
    page: Option<&SessionTranscript>,
    frame: PreviewFrame<'_>,
) {
    let gaps = preview_gaps(area.height);
    let gap = |n: u16| Constraint::Length(u16::from(gaps >= n));
    let [
        title_area,
        _,
        session_area,
        _,
        body_area,
        rule_area,
        hint_area,
    ] = Layout::vertical([
        Constraint::Length(1),
        gap(2),
        Constraint::Length(1),
        gap(1),
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(3),
    ])
    .areas(area);
    Paragraph::new(frame.title).render(title_area, buf);
    Paragraph::new(frame.session).render(session_area, buf);
    let inset = u16::try_from(cols(RESUME_INDENT)).unwrap_or(0);
    let body_area = Rect {
        x: body_area.x + inset,
        width: body_area.width.saturating_sub(2 * inset),
        ..body_area
    };
    let page = page.filter(|_| preview.state == ResumePreviewState::Ready);
    let prefix = page.map_or(0, SessionTranscript::len);
    let len = prefix.saturating_add(frame.tail.len());
    let rule = if len == 0 {
        let (text, color) = match (preview.state, page) {
            (ResumePreviewState::Unreadable, _) => (RESUME_EXCERPT_UNREADABLE, error_color()),
            (_, Some(_)) => (RESUME_EXCERPT_EMPTY, menu_dim_color()),
            _ => (RESUME_PREVIEW_LOADING, menu_dim_color()),
        };
        Paragraph::new(model_placeholder_row(text, color, body_area.width)).render(body_area, buf);
        rule_with_label(area.width, "")
    } else {
        let rows = usize::from(body_area.height);
        let max = len.saturating_sub(rows);
        let scroll = preview.scroll.min(max);
        // Borrow only the window. A row in the saved half still gets the
        // pinned header, and a window in the live half never visits disk rows.
        let mut visible = page
            .filter(|_| scroll < prefix)
            .map_or_else(Vec::new, |p| p.window(scroll, rows));
        visible.extend(
            frame
                .tail
                .iter()
                .skip(scroll.saturating_sub(prefix))
                .take(rows.saturating_sub(visible.len()))
                .map(|line| Line::raw(line.as_str())),
        );
        Paragraph::new(visible).render(body_area, buf);
        tool_view_separator(area.width, scroll, max)
    };
    Paragraph::new(rule).render(rule_area, buf);
    Paragraph::new(frame.hints).render(hint_area, buf);
}

/// How many sessions PageUp/PageDown move the picker on an `area` screen:
/// as many as its list shows at once.
pub fn resume_page(app: &App, area: Rect) -> usize {
    let density = app
        .resume_picker
        .as_ref()
        .map_or(ResumeDensity::default(), |picker| picker.density);
    let (lines_per, gap) = row_shape(density);
    let [_, _, _, _, _, _, list_area, ..] = picker_layout(area);
    // A page is only needed when the list overflows, so its overflow rows
    // are taken, as `render_list` takes them once the list has scrolled (at
    // the top it may show a session more); the last session's blank may
    // fall off the bottom.
    let rows = usize::from(list_area.height);
    let budget = if rows >= lines_per + 2 {
        rows - 2
    } else {
        rows
    };
    ((budget + gap) / (lines_per + gap)).max(1)
}

/// The picker's rows, top to bottom: the title, a gap, the toolbar, a gap,
/// the search line, a gap, the list, the rule, the hints and a closing
/// blank. The spare rows go in the order a growing screen gets them: the
/// second hint row, the gap over the list, the closing blank, the gap over
/// the search line, the gap under the title.
fn picker_layout(area: Rect) -> [Rect; 10] {
    let spare = RESUME_SPARE_ROWS.min(
        area.height
            .saturating_sub(RESUME_CHROME_ROWS + RESUME_MIN_LIST_ROWS),
    );
    let spent = |nth: u16| Constraint::Length(u16::from(spare >= nth));
    Layout::vertical([
        Constraint::Length(1),
        spent(5),
        Constraint::Length(1),
        spent(4),
        Constraint::Length(1),
        spent(2),
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(1 + u16::from(spare >= 1)),
        spent(3),
    ])
    .areas(area)
}

/// Render the full-screen `/resume` session picker (`docs/sessions/resume.md`).
/// Pure — `term.rs` paints this onto the alternate screen, like the
/// transcript pager. While the transcript preview is up it shows instead,
/// paging `page`: the session's transcript once the boundary has rendered
/// it at [`resume_preview_width`], `None` until then.
pub fn render_resume_picker(
    area: Rect,
    buf: &mut Buffer,
    app: &App,
    page: Option<&SessionTranscript>,
) {
    if let Some(picker) = app.resume_picker.as_ref()
        && let Some(preview) = picker.preview.as_ref()
    {
        let title = picker
            .sessions
            .iter()
            .find(|s| s.path == preview.path)
            .map_or("", crate::session::SessionSummary::name);
        // A refused restore says why in the session line until the next key.
        let session_line = picker.notice.as_ref().map_or_else(
            || preview_title_line(title, area.width),
            |notice| notice_line(notice, area.width),
        );
        render_preview(
            area,
            buf,
            preview,
            page,
            PreviewFrame {
                title: page_title_line(RESUME_TITLE, area.width),
                session: session_line,
                hints: preview_hint_lines(area.width),
                tail: &[],
            },
        );
        return;
    }
    let [
        title_area,
        _,
        toolbar_area,
        _,
        search_area,
        _,
        list_area,
        rule_area,
        hint_area,
        _,
    ] = picker_layout(area);

    Paragraph::new(page_title_line(RESUME_TITLE, area.width)).render(title_area, buf);
    let Some(picker) = app.resume_picker.as_ref() else {
        return;
    };
    Paragraph::new(toolbar_line(picker, area.width)).render(toolbar_area, buf);
    Paragraph::new(search_line(picker, area.width)).render(search_area, buf);

    // The list sits in from both edges, so the selection tint reads as a
    // card under the page's text rather than a band across the screen.
    let inset = u16::try_from(cols(RESUME_INDENT)).unwrap_or(0);
    let list_area = Rect {
        x: list_area.x + inset,
        width: list_area.width.saturating_sub(2 * inset),
        ..list_area
    };
    let matches = picker.matches();
    let label = if matches.is_empty() {
        Paragraph::new(model_placeholder_row(
            empty_list_text(picker),
            menu_dim_color(),
            list_area.width,
        ))
        .render(list_area, buf);
        String::new()
    } else {
        let selected = picker.selected.min(matches.len() - 1);
        let window = render_list(list_area, buf, app, picker, &matches, selected);
        rule_label(selected, matches.len(), window, area.width)
    };
    Paragraph::new(rule_with_label(area.width, &label)).render(rule_area, buf);
    Paragraph::new(hint_lines(app, picker, area.width, hint_area.height)).render(hint_area, buf);
}
