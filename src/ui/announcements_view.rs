//! What the maintainer has to say: the line above the box and the
//! `/announcements` page. See `docs/distribution/announcements.md`.
//!
//! The page is the `/archive` page's frame ([`super::archive_view`]) — the
//! family's rules and two-column inset, a title in the title dress over a dim
//! row, the `❯` answers — with the agent's question modal
//! ([`super::ask_view`]) for what takes more than a pick: its checkboxes, its
//! `✔` and the field its typed answers are written in. [`announcements_build`]
//! builds the whole page, so the height, the paint and the caret agree. A
//! short terminal windows a poll's answers, then flows its top into
//! scrollback: what is sent with an answer stays in sight.
//!
//! The line ([`announcement_line_row`]) has the toast's seat, which a toast
//! takes over while it is up, so the box moves for neither.

use super::ask_view::{Entry, entry_rows};
use super::header::page_title_spans;
use super::model_view::{
    fitted_hint, list_window, model_overflow_slot, model_rule, model_url_rows, model_wrapped_rows,
};
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize, wrap_output, wrap_text};
use super::*;

use crate::announcements::{Announcement, AnnouncementKind, day_label};
use crate::app::{AnnouncementDraft, AnnouncementsPage, FeedCheck};

/// The announcement whose turn it is, as one row in the toast's seat; empty
/// while none has its line up. Too narrow for all of it, it gives up who is
/// talking, then what the command is for, then the end of the title.
pub(super) fn announcement_line_row(app: &App, width: u16) -> Line<'static> {
    let Some(one) = app.announcement_line() else {
        return Line::default();
    };
    let (says, does) = if one.asks() {
        (ANNOUNCE_ASKS, ANNOUNCE_TO_ANSWER)
    } else {
        (ANNOUNCE_SAYS, ANNOUNCE_TO_READ)
    };
    let who = format!("{}{says}", crate::APP_NAME);
    // As far from the end of the row as from its start.
    let room = usize::from(width).saturating_sub(2 * cols(TOAST_INDENT));
    let command = cols(ANNOUNCE_COMMAND_GAP) + cols(ANNOUNCE_COMMAND);
    let rest = room.saturating_sub(cols(SYSTEM_BULLET) + command);
    let title = cols(&one.title);
    let who = Some(who).filter(|who| cols(who) + title + cols(does) <= rest);
    let does = Some(does).filter(|does| title + cols(does) <= rest);

    let accent = Style::new().fg(model_selected_color());
    let dim = Style::new().fg(tool_dim_color());
    let mut spans = vec![Span::raw(TOAST_INDENT), Span::styled(SYSTEM_BULLET, accent)];
    spans.extend(who.map(|who| Span::styled(who, dim)));
    spans.push(Span::styled(
        ellipsize(&one.title, rest),
        Style::new().fg(ai_color()).add_modifier(Modifier::BOLD),
    ));
    spans.push(Span::raw(ANNOUNCE_COMMAND_GAP));
    spans.push(Span::styled(ANNOUNCE_COMMAND, accent));
    spans.extend(does.map(|does| Span::styled(does, dim)));
    clamp_spans(spans, usize::from(width))
}

/// The page as it is painted, and its field's caret as `(row, column)`.
#[derive(Default)]
pub(super) struct AnnouncementsBuild {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) caret: Option<(usize, usize)>,
    /// The rows its field takes.
    field: usize,
}

/// The page on a terminal of this size: the most complete one that fits its
/// height, else the shortest with its field cut to what the rest leaves it.
pub(super) fn announcements_build(app: &App, width: u16, height: u16) -> AnnouncementsBuild {
    let Some(page) = app.announcements_page.as_ref() else {
        return AnnouncementsBuild::default();
    };
    let Some((one, draft)) = page.current() else {
        return AnnouncementsBuild {
            lines: nothing_lines(page, width),
            ..AnnouncementsBuild::default()
        };
    };
    let height = usize::from(height);
    let least = usize::from(COMPACT_LIST_ROWS);
    let build = |window, field| page_build(app, page, one, draft, width, window, field);
    let mut shown = AnnouncementsBuild::default();
    for window in [one.choices(), MENU_MAX_COMMANDS, least] {
        shown = build(window, ANNOUNCE_FIELD_MAX_ROWS);
        if shown.lines.len() <= height {
            return shown;
        }
    }
    let over = shown.lines.len() - height;
    if shown.field > 1 {
        shown = build(least, shown.field.saturating_sub(over).max(1));
    }
    shown
}

/// One page, rule to rule: `window` answers at once and `field` rows of the
/// words, its blocks one blank row apart. The rows over and under the answers
/// are the gaps there anyway, and say what a window leaves out.
fn page_build(
    app: &App,
    page: &AnnouncementsPage,
    one: &Announcement,
    draft: &AnnouncementDraft,
    width: u16,
    window: usize,
    field: usize,
) -> AnnouncementsBuild {
    let mut build = AnnouncementsBuild {
        lines: vec![model_rule(width)],
        ..AnnouncementsBuild::default()
    };
    let lines = &mut build.lines;
    lines.extend(title_rows(&one.title, width));
    lines.extend(model_wrapped_rows(
        &byline(page, one),
        model_meta_color(),
        width,
    ));
    let block = |lines: &mut Vec<Line<'static>>, rows: Vec<Line<'static>>| {
        if !rows.is_empty() {
            lines.push(Line::default());
            lines.extend(rows);
        }
    };
    if !one.body.is_empty() {
        block(lines, model_wrapped_rows(&one.body, ai_color(), width));
    }
    if let Some(link) = &one.link {
        block(lines, model_url_rows(link, link_url_color(), width));
    }
    let rows = one.choices();
    let mut gap = Line::default();
    if rows > 0 {
        let (above, shown, below) = list_window(rows, draft.row.unwrap_or(0), window);
        lines.push(model_overflow_slot(HOOKS_UP_MARKER, above, "above", width));
        for at in shown {
            lines.extend(answer_rows(one, draft, at, width));
        }
        gap = model_overflow_slot(HOOKS_DOWN_MARKER, below, "below", width);
    }
    if draft.typing || (draft.sends_words(one) && !draft.text.is_empty()) {
        let (rows, entry) = field_lines(one, draft, width, field);
        lines.push(std::mem::take(&mut gap));
        if draft.typing && !app.announcement_sending() {
            build.caret = Some(entry.below(lines.len()).caret);
        }
        build.field = entry.rows;
        lines.extend(rows);
    }
    let sends = one.asks() || draft.typing || !draft.text.is_empty();
    let note = if sends { sent_with(app, one) } else { None };
    for rows in [
        note.map(|note| model_wrapped_rows(&note, model_meta_color(), width)),
        status_rows(app, page, width),
        Some(vec![hint(app, page, one, draft, width)]),
    ]
    .into_iter()
    .flatten()
    {
        lines.push(std::mem::take(&mut gap));
        lines.extend(rows);
    }
    lines.push(model_rule(width));
    build
}

/// The title whole, each row of a long one in the title dress.
fn title_rows(title: &str, width: u16) -> Vec<Line<'static>> {
    let room = width.saturating_sub(cols(MODEL_INDENT) as u16).max(1);
    wrap_text(title, room)
        .iter()
        .map(|row| {
            let mut spans = vec![Span::raw(MODEL_INDENT)];
            spans.extend(page_title_spans(row));
            Line::from(spans)
        })
        .collect()
}

/// Who it is from, the last day it takes an answer, and which of several it
/// is.
fn byline(page: &AnnouncementsPage, one: &Announcement) -> String {
    let from = if one.asks() {
        ANNOUNCE_FROM_ASKING
    } else {
        ANNOUNCE_FROM_TELLING
    };
    let mut facts = vec![format!("{from}{}{ANNOUNCE_FROM_TEAM}", crate::APP_NAME)];
    if let Some(day) = &one.closes_on {
        facts.push(format!("{ANNOUNCE_CLOSES}{}", day_label(day)));
    }
    let (at, count) = page.place();
    if count > 1 {
        facts.push(format!("{at} of {count}"));
    }
    facts.join(FOOTER_SEPARATOR)
}

/// One answer: `❯ 1. Voice input`, its label whole. While the field has the
/// keys the `❯` is there, and the row its words go with keeps the accent and
/// is marked; otherwise the mark is on the answer given before.
fn answer_rows(
    one: &Announcement,
    draft: &AnnouncementDraft,
    at: usize,
    width: u16,
) -> Vec<Line<'static>> {
    let selected = draft.row == Some(at);
    let accent = Style::new().fg(model_selected_color());
    let (marker, key_style, label_style) = if selected {
        let marker = if draft.typing { "  " } else { HOOKS_MARKER };
        (marker, accent, accent.add_modifier(Modifier::BOLD))
    } else {
        (
            "  ",
            Style::new().fg(model_meta_color()),
            Style::new().fg(model_id_color()),
        )
    };
    let key = match ANNOUNCE_YES_NO_KEYS.get(at) {
        Some(key) if one.kind == AnnouncementKind::YesNo => (*key).to_string(),
        _ => format!("{}. ", at + 1),
    };
    let mut lead = vec![
        Span::raw(MODEL_INDENT),
        Span::styled(marker, accent),
        Span::styled(key, key_style),
    ];
    let ticked = draft.picked.contains(&at);
    if one.multiple {
        lead.push(if ticked {
            Span::styled(ASK_CHECKED, Style::new().fg(ask_picked_color()))
        } else {
            Span::styled(ASK_UNCHECKED, key_style)
        });
    }
    let marked = !one.multiple && if draft.typing { selected } else { ticked };
    let indent: usize = lead.iter().map(Span::width).sum();
    let label = one.options.get(at).map_or(ANNOUNCE_OTHER_LABEL, |o| o);
    // The mark's room is kept whether it is there or not, so that giving an
    // answer moves no word of it.
    let taken = indent
        + if one.multiple {
            0
        } else {
            cols(ASK_PICKED_MARK)
        };
    let room = usize::from(width).saturating_sub(taken).max(1);
    let mut rows: Vec<Line<'static>> = wrap_output(label, room as u16)
        .into_iter()
        .map(|text| {
            let mut spans = std::mem::take(&mut lead);
            if spans.is_empty() {
                spans.push(Span::raw(" ".repeat(indent)));
            }
            spans.push(Span::styled(text, label_style));
            Line::from(spans)
        })
        .collect();
    if let Some(last) = rows.last_mut().filter(|_| marked) {
        last.push_span(Span::styled(
            ASK_PICKED_MARK,
            Style::new().fg(ask_picked_color()),
        ));
    }
    rows
}

/// The words, at most `max` rows of them: behind the `❯` while they have the
/// keys, muted once they don't, and what they are for while there are none.
fn field_lines(
    one: &Announcement,
    draft: &AnnouncementDraft,
    width: u16,
    max: usize,
) -> (Vec<Line<'static>>, Entry) {
    let indent = cols(MODEL_INDENT) + cols(MODEL_PROMPT);
    let room = usize::from(width).saturating_sub(indent).max(1);
    let (rows, entry) = entry_rows(&draft.text, indent, room, max);
    let placeholder = match one.kind {
        AnnouncementKind::Text => ANNOUNCE_ANSWER_PLACEHOLDER,
        AnnouncementKind::Note => ANNOUNCE_REPLY_PLACEHOLDER,
        _ if draft.sends_words(one) && !one.comment => ANNOUNCE_ANSWER_PLACEHOLDER,
        _ => ANNOUNCE_COMMENT_PLACEHOLDER,
    };
    let (marker, color) = if draft.typing {
        (MODEL_PROMPT, ai_color())
    } else {
        ("  ", model_id_color())
    };
    let lines = rows
        .into_iter()
        .enumerate()
        .map(|(at, text)| {
            let mut spans = vec![Span::raw(MODEL_INDENT)];
            spans.push(if at == 0 {
                Span::styled(marker, Style::new().fg(model_selected_color()))
            } else {
                Span::raw(" ".repeat(cols(MODEL_PROMPT)))
            });
            spans.push(if draft.text.is_empty() {
                let text = ellipsize(placeholder, room);
                Span::styled(text, Style::new().fg(model_meta_color()))
            } else {
                Span::styled(text, Style::new().fg(color))
            });
            Line::from(spans)
        })
        .collect();
    (lines, entry)
}

/// What goes with an answer, in this machine's own words.
fn sent_with(app: &App, one: &Announcement) -> Option<String> {
    let here = app.announcement_platform()?;
    let again = app.announcement_outcome() == Some(crate::announcements::Outcome::Answered);
    let again = if again { ANNOUNCE_SENT_AGAIN } else { "" };
    let with = if one.asks() {
        ANNOUNCE_SENT_WITH
    } else {
        ANNOUNCE_SENT_WITH_REPLY
    };
    Some(format!(
        "{with}{}, {} and version {}. {ANNOUNCE_NOT_SENT}{again}",
        here.label(),
        here.arch,
        here.version
    ))
}

/// The answer on its way, or why the last key or the last answer got nowhere.
fn status_rows(app: &App, page: &AnnouncementsPage, width: u16) -> Option<Vec<Line<'static>>> {
    if app.announcement_sending() {
        return Some(model_wrapped_rows(
            ANNOUNCE_SENDING,
            model_meta_color(),
            width,
        ));
    }
    let problem = page.problem.as_deref()?;
    Some(model_wrapped_rows(problem, error_color(), width))
}

/// What the keys do now. A row too narrow for it drops the clauses a user
/// finds without being told, and never how to send or how to leave.
fn hint(
    app: &App,
    page: &AnnouncementsPage,
    one: &Announcement,
    draft: &AnnouncementDraft,
    width: u16,
) -> Line<'static> {
    if app.announcement_sending() {
        return fitted_hint(&[(ANNOUNCE_HINT_CLOSE, 0)], width);
    }
    let note = one.kind == AnnouncementKind::Note;
    let reply = one.kind == AnnouncementKind::Text;
    let several = page.place().1 > 1;
    let leave = if app.announcement_outcome().is_some() || note {
        ANNOUNCE_HINT_CLOSE
    } else {
        ANNOUNCE_HINT_SKIP
    };
    let mut clauses: Vec<(&str, u8)> = Vec::with_capacity(6);
    if draft.typing {
        clauses.push((ANNOUNCE_HINT_SEND, 1));
        clauses.push((ANNOUNCE_HINT_NEWLINE, 2));
        if reply && several && draft.text.is_empty() {
            clauses.push((ANNOUNCE_HINT_OTHERS, 3));
        }
        clauses.push((if reply { leave } else { ANNOUNCE_HINT_BACK }, 0));
        return fitted_hint(&clauses, width);
    }
    // A note with no reply on it is put away by either key.
    let reads = note && draft.text.text().trim().is_empty();
    let chosen = draft.has_chosen(one);
    if reads {
        clauses.push((ANNOUNCE_HINT_READ, 0));
    } else if one.kind == AnnouncementKind::YesNo {
        clauses.push((ANNOUNCE_HINT_LETTERS, 1));
    } else if chosen {
        clauses.push((ANNOUNCE_HINT_SEND, 1));
    }
    if one.multiple {
        clauses.push((ANNOUNCE_HINT_TICK, 2));
    } else if one.kind == AnnouncementKind::Poll {
        clauses.push(if chosen {
            (ANNOUNCE_HINT_MOVE, 4)
        } else {
            (ANNOUNCE_HINT_CHOOSE, 1)
        });
    }
    if one.comment {
        let words = if note {
            ANNOUNCE_HINT_REPLY
        } else {
            ANNOUNCE_HINT_COMMENT
        };
        clauses.push((words, 3));
    }
    if one.link.is_some() {
        clauses.push((ANNOUNCE_HINT_LINK, 5));
    }
    if several {
        clauses.push((ANNOUNCE_HINT_OTHERS, 6));
    }
    if !reads {
        clauses.push((leave, 0));
    }
    fitted_hint(&clauses, width)
}

/// The page with no announcement to show.
fn nothing_lines(page: &AnnouncementsPage, width: u16) -> Vec<Line<'static>> {
    let (said, color) = match page.news {
        FeedCheck::Running => (ANNOUNCE_CHECKING, model_meta_color()),
        FeedCheck::Done => (ANNOUNCE_NONE, model_meta_color()),
        FeedCheck::Failed => (ANNOUNCE_CHECK_FAILED, error_color()),
    };
    super::model_view::framed_page(
        vec![
            title_rows(ANNOUNCE_TITLE, width),
            model_wrapped_rows(said, color, width),
            vec![fitted_hint(&[(ANNOUNCE_HINT_CLOSE, 0)], width)],
        ],
        width,
    )
}

/// Every row of the page at this size. Empty while it is closed.
#[must_use]
pub fn announcements_view_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    announcements_build(app, width, height).lines
}

/// The rows the page's own frame occupies, as [`render_announcements_page`]
/// paints them.
pub(super) fn announcements_menu_rows(app: &App, width: u16, height: u16) -> u16 {
    u16::try_from(announcements_view_lines(app, width, height).len()).unwrap_or(u16::MAX)
}

/// The inline live region's height while the page is open, or `None` when it
/// isn't. Like every sibling it replaces the composer alone: what runs above
/// it keeps its rows.
#[must_use]
pub fn announcements_page_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.announcements_page.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        announcements_menu_rows(app, width, term_height),
        term_height,
    ))
}

/// Paint the page in the composer's place, bottom-anchored.
pub fn render_announcements_page(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        announcements_view_lines(app, area.width, area.height),
    );
}
