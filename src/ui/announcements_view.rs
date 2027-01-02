//! The announcements page and the line that leads to it
//! (`docs/distribution/announcements.md`).
//!
//! The page is built from two siblings. Its choices are `/archive`'s numbered
//! answers ([`answer_line`]), a question over them; its reply is a field of
//! the `/secrets` form's kind, the caret seated from the rows the page paints
//! ([`announcements_build`]), a `❯` before it like the composer's. What is its
//! own is the rule that a choice is marked `✓` once it is the answer, since
//! the `❯` may be on the reply by then, and the dim line over the hint, which
//! says what goes with an answer before it goes.
//!
//! The line ([`announcement_rows`]) stands where the tasks left over at rest
//! do, over the empty box: a `●` and the question, and hung under it what the
//! two keys do.

use super::archive_view::answer_line;
use super::file_cell::gutter_row_styled;
use super::layout::{FieldRows, field_rows, text_field_width};
use super::model_view::{
    chip, first_page_that_fits, framed_page, kept_clauses, model_wrapped_rows, terse_hint_row,
    view_prompt_row,
};
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize};
use super::*;

use crate::announcements::{Announcement, AnnouncementKind, Listed};
use crate::app::{AnnouncementForm, AnnouncementsPage};

/// A built page: its lines, and the reply's caret `(column, row)` within
/// them, `None` where nothing is typed.
pub(super) struct AnnouncementsBuild {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) cursor: Option<(u16, u16)>,
}

/// How many strip rows the line takes for `app` at `width`: 0 while there is
/// nothing to say or something else has the screen.
#[must_use]
pub fn announcement_rows(app: &App, width: u16) -> u16 {
    u16::try_from(announcement_lines(app, width).len()).unwrap_or(u16::MAX)
}

/// The line over the box: the `●` and the title, one row, over what it is and
/// what its keys do. With a draft in the box the keys are the draft's, so the
/// row names the command instead.
pub(super) fn announcement_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    let Some(listed) = app.announcement_line() else {
        return Vec::new();
    };
    let asks = listed.announcement.asks();
    let room = usize::from(width).saturating_sub(usize::from(BULLET_WIDTH));
    let bullet = Style::new().fg(system_color()).add_modifier(Modifier::BOLD);
    let title = vec![
        Span::styled(SYSTEM_BULLET, bullet),
        Span::raw(ellipsize(&listed.announcement.title, room)),
    ];
    let from = if asks {
        ANNOUNCEMENT_LINE_ASKS
    } else {
        ANNOUNCEMENT_LINE_SAYS
    };
    let keys: &[(&str, u8)] = match (app.announcement_takes_keys(), asks) {
        (true, true) => &[(ANNOUNCEMENT_LINE_ANSWER, 1), (ANNOUNCEMENT_LINE_HIDE, 0)],
        (true, false) => &[(ANNOUNCEMENT_LINE_READ, 1), (ANNOUNCEMENT_LINE_HIDE, 0)],
        (false, true) => &[(ANNOUNCEMENT_LINE_COMMAND_ANSWER, 0)],
        (false, false) => &[(ANNOUNCEMENT_LINE_COMMAND_READ, 0)],
    };
    let mut clauses = vec![(from, 2)];
    clauses.extend_from_slice(keys);
    let room = usize::from(width).saturating_sub(cols(TOOL_RESULT_PREFIX));
    let hint = ellipsize(&kept_clauses(&clauses, FOOTER_SEPARATOR, room), room);
    let hint = gutter_row_styled(0, hint, Style::new().fg(tip_color()));
    [title, hint.spans]
        .map(|row| clamp_spans(row, usize::from(width)))
        .into()
}

/// The day an announcement closes, as the page says it: `open until Jan 16`.
fn closes(ends: &str) -> String {
    let day = ends
        .parse::<chrono::NaiveDate>()
        .map_or_else(|_| ends.to_string(), |day| day.format("%b %-d").to_string());
    format!("{ANNOUNCEMENT_UNTIL}{day}")
}

/// The question in the pages' title dress, wrapped whole, over who asks and
/// until when; a notice has nothing to close.
fn header(announcement: &Announcement, width: u16) -> (Vec<Line<'static>>, Vec<Line<'static>>) {
    let room = width
        .saturating_sub(u16::try_from(cols(MODEL_INDENT)).unwrap_or(u16::MAX))
        .max(1);
    let title = wrap_text(&announcement.title, room)
        .iter()
        .map(|row| super::header::page_title_line(row, width))
        .collect();
    let mut from = format!("{ANNOUNCEMENT_FROM}{}", crate::APP_NAME);
    if announcement.asks() {
        from = format!("{from}{FOOTER_SEPARATOR}{}", closes(&announcement.ends));
    }
    (title, model_wrapped_rows(&from, model_meta_color(), width))
}

/// One choice: its number and words, wrapped whole under themselves, the
/// mark saying whether it is picked (`✔`/`◯` where several go, a `✓` after
/// the one otherwise).
fn choice_lines(form: &AnnouncementForm, index: usize, width: u16) -> Vec<Line<'static>> {
    let announcement = &form.listed.announcement;
    let Some(label) = announcement.options.get(index) else {
        return Vec::new();
    };
    let highlighted = form.row == Some(index);
    let picked = form.picks.contains(&index);
    let several = announcement.kind == AnnouncementKind::Choices;
    let mut head = answer_line(index, "", highlighted, width).spans;
    let words = head.pop().map(|label| label.style).unwrap_or_default();
    if several {
        let (mark, ink) = if picked {
            (SKILLS_ON_MARK, tool_ok_color())
        } else {
            (SKILLS_OFF_MARK, model_meta_color())
        };
        head.push(Span::styled(mark, Style::new().fg(ink)));
        head.push(Span::raw(" "));
    }
    let hang: usize = head.iter().map(|span| cols(&span.content)).sum();
    // The mark's columns are kept whether or not it shows, so picking moves
    // no word.
    let room = usize::from(width).saturating_sub(hang + cols(MODEL_ACTIVE_MARK));
    let mut rows = wrap_text(label, u16::try_from(room.max(1)).unwrap_or(u16::MAX))
        .into_iter()
        .enumerate()
        .map(|(i, row)| {
            let mut spans = if i == 0 {
                head.clone()
            } else {
                vec![Span::raw(" ".repeat(hang))]
            };
            spans.push(Span::styled(row, words));
            Line::from(spans)
        })
        .collect::<Vec<_>>();
    if picked
        && !several
        && let Some(row) = rows.last_mut()
    {
        row.push_span(Span::styled(
            MODEL_ACTIVE_MARK,
            Style::new().fg(model_selected_color()),
        ));
    }
    rows.into_iter()
        .map(|row| clamp_spans(row.spans, usize::from(width)))
        .collect()
}

/// The choices: a row each, or a rating's five chips on one over what its
/// ends mean.
fn choices(form: &AnnouncementForm, width: u16) -> Vec<Line<'static>> {
    let announcement = &form.listed.announcement;
    match announcement.kind {
        AnnouncementKind::Notice | AnnouncementKind::Text => Vec::new(),
        AnnouncementKind::Rating => {
            let marker = if form.writing() {
                Span::raw(" ".repeat(cols(HOOKS_MARKER)))
            } else {
                Span::styled(HOOKS_MARKER, Style::new().fg(model_selected_color()))
            };
            let mut spans = vec![Span::raw(MODEL_INDENT), marker];
            for (i, option) in announcement.options.iter().enumerate() {
                spans.push(chip(option, form.picks.first() == Some(&i)));
            }
            let mut lines = vec![clamp_spans(spans, usize::from(width))];
            lines.extend(model_wrapped_rows(
                ANNOUNCEMENT_RATING_ENDS,
                model_meta_color(),
                width,
            ));
            lines
        }
        _ => (0..announcement.options.len())
            .flat_map(|i| choice_lines(form, i, width))
            .collect(),
    }
}

/// The reply: the composer's `❯` while it has the keys, over what is written
/// or, dim, what the field is for. With the lines, the caret's `(column,
/// row)` among them.
fn reply(form: &AnnouncementForm, width: u16) -> (Vec<Line<'static>>, (u16, u16)) {
    if !form.listed.announcement.reply {
        return (Vec::new(), (0, 0));
    }
    let writing = form.writing();
    let hang = cols(MODEL_INDENT) + cols(HOOKS_MARKER);
    let room = usize::from(width).saturating_sub(hang).max(1);
    let (rows, caret, ink) = if form.reply.is_empty() {
        let hint = if form.choice_rows() == 0 {
            ANNOUNCEMENT_REPLY_EMPTY
        } else {
            ANNOUNCEMENT_NOTE_EMPTY
        };
        (vec![ellipsize(hint, room)], (0, 0), model_meta_color())
    } else {
        let field = text_field_width(u16::try_from(room).unwrap_or(u16::MAX));
        let FieldRows { rows, caret } = field_rows(&form.reply, field, ANNOUNCEMENT_REPLY_MAX_ROWS);
        let ink = if writing {
            ai_color()
        } else {
            model_id_color()
        };
        (rows, caret, ink)
    };
    let lines = rows
        .into_iter()
        .enumerate()
        .map(|(i, row)| {
            let marker = if i == 0 && writing {
                Span::styled(HOOKS_MARKER, Style::new().fg(model_selected_color()))
            } else {
                Span::raw(" ".repeat(cols(HOOKS_MARKER)))
            };
            Line::from(vec![
                Span::raw(MODEL_INDENT),
                marker,
                Span::styled(row, Style::new().fg(ink)),
            ])
        })
        .collect();
    let at = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
    (lines, (at(hang + caret.1), at(caret.0)))
}

/// The line over the hint: why nothing was sent, red, or dim that it is on
/// its way, or what goes with an answer.
fn note(form: &AnnouncementForm, width: u16) -> Vec<Line<'static>> {
    if let Some(error) = &form.error {
        return model_wrapped_rows(error, error_color(), width);
    }
    if !form.listed.announcement.asks() {
        return Vec::new();
    }
    let says = if form.sending {
        ANNOUNCEMENT_SENDING
    } else if form.listed.answered {
        ANNOUNCEMENT_ANSWERED_NOTE
    } else {
        ANNOUNCEMENT_SENT_WITH
    };
    model_wrapped_rows(says, model_meta_color(), width)
}

/// What the keys do now, the one that leaves last.
fn hint(form: &AnnouncementForm, listed: bool) -> String {
    let leave = if listed {
        ANNOUNCEMENT_HINT_BACK
    } else {
        ANNOUNCEMENT_HINT_CLOSE
    };
    if form.sending || !form.listed.announcement.asks() {
        return leave.to_string();
    }
    let mut clauses: Vec<&str> = Vec::with_capacity(5);
    if form.writing() {
        clauses.push(ANNOUNCEMENT_HINT_NEWLINE);
        if form.choice_rows() > 0 {
            clauses.push(ANNOUNCEMENT_HINT_CHOICES);
        }
    } else {
        clauses.push(match form.listed.announcement.kind {
            AnnouncementKind::YesNo => ANNOUNCEMENT_HINT_YES_NO,
            AnnouncementKind::Rating => ANNOUNCEMENT_HINT_RATE,
            _ => ANNOUNCEMENT_HINT_MOVE,
        });
        if form.listed.announcement.kind == AnnouncementKind::Choices {
            clauses.push(ANNOUNCEMENT_HINT_MARK);
        }
        if form.listed.announcement.reply {
            clauses.push(ANNOUNCEMENT_HINT_NOTE);
        }
    }
    clauses.push(ANNOUNCEMENT_HINT_SEND);
    clauses.push(leave);
    clauses.join(TERSE_HINT_SEPARATOR)
}

/// One announcement: the question, its details, the choices, the reply, what
/// goes with it, the hint. On a terminal too short for them what goes first
/// is what the answer doesn't need: who asks, the details, what goes with it
/// (a refusal stays), the question. A notice's details are what it says, so
/// they stay and the page flows (`docs/architecture/view-flow.md`).
fn form_build(
    form: &AnnouncementForm,
    listed: bool,
    width: u16,
    height: u16,
) -> AnnouncementsBuild {
    let announcement = &form.listed.announcement;
    let (title, from) = header(announcement, width);
    let whole: Vec<_> = title.iter().chain(&from).cloned().collect();
    let body = if announcement.body.is_empty() {
        Vec::new()
    } else {
        model_wrapped_rows(&announcement.body, model_id_color(), width)
    };
    let choices = choices(form, width);
    let (reply, (col, row)) = reply(form, width);
    let note = note(form, width);
    let kept: &[_] = if form.error.is_some() { &note } else { &[] };
    let short: &[_] = if announcement.asks() { &[] } else { &body };
    let hint = vec![terse_hint_row(&hint(form, listed), width)];
    let page = |header: &[Line<'static>], body: &[Line<'static>], note: &[Line<'static>]| {
        framed_page(
            vec![
                header.to_vec(),
                body.to_vec(),
                choices.clone(),
                reply.clone(),
                note.to_vec(),
                hint.clone(),
            ],
            width,
        )
    };
    let lines = first_page_that_fits(
        height,
        &[
            &|| page(&whole, &body, &note),
            &|| page(&title, &body, &note),
            &|| page(&title, short, &note),
            &|| page(&title, short, kept),
            &|| page(&[], short, kept),
        ],
    );
    let cursor = form.writing().then(|| {
        let field = view_prompt_row(&lines).unwrap_or(0);
        (col, field.saturating_add(row))
    });
    AnnouncementsBuild { lines, cursor }
}

/// The list: a numbered row each, and dim after it what became of it.
fn list_lines(items: &[Listed], page: &AnnouncementsPage, width: u16) -> Vec<Line<'static>> {
    let header = super::model_view::picker_header(
        ANNOUNCEMENTS_TITLE,
        &format!("{ANNOUNCEMENTS_SUBTITLE}{}", crate::APP_NAME),
        width,
    );
    let rows = items
        .iter()
        .enumerate()
        .map(|(i, listed)| {
            let state = if listed.answered {
                ANNOUNCEMENT_ANSWERED
            } else if listed.hidden && !listed.announcement.asks() {
                ANNOUNCEMENT_READ
            } else {
                ""
            };
            let room = usize::from(width).saturating_sub(cols(state));
            let mut row = answer_line(
                i,
                &listed.announcement.title,
                i == page.selected,
                u16::try_from(room).unwrap_or(u16::MAX),
            );
            row.push_span(Span::styled(state, Style::new().fg(model_meta_color())));
            clamp_spans(row.spans, usize::from(width))
        })
        .collect();
    framed_page(
        vec![
            header,
            rows,
            vec![terse_hint_row(ANNOUNCEMENTS_HINT, width)],
        ],
        width,
    )
}

/// The framed page and the reply's caret. `height` is the terminal's, or the
/// region already reserved for the page, which builds the same page. Empty
/// when it is closed.
pub(super) fn announcements_build(app: &App, width: u16, height: u16) -> AnnouncementsBuild {
    match &app.announcements_page {
        None => AnnouncementsBuild {
            lines: Vec::new(),
            cursor: None,
        },
        Some(page) => match &page.form {
            Some(form) => form_build(form, page.listed, width, height),
            None => AnnouncementsBuild {
                lines: list_lines(app.announcements(), page, width),
                cursor: None,
            },
        },
    }
}

/// The page as lines: what [`render_announcements_page`] paints, what its
/// height counts and what flows, so the three can't disagree.
#[must_use]
pub fn announcements_view_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    announcements_build(app, width, height).lines
}

/// The rows the page's own frame occupies.
pub(super) fn announcements_page_rows(app: &App, width: u16, height: u16) -> u16 {
    u16::try_from(announcements_view_lines(app, width, height).len()).unwrap_or(u16::MAX)
}

/// The live region's height while the page is open, `None` when it isn't.
#[must_use]
pub fn announcements_page_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.announcements_page.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        announcements_page_rows(app, width, term_height),
        term_height,
    ))
}

/// Render the page into the live region, in the composer's place.
pub fn render_announcements_page(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        announcements_view_lines(app, area.width, area.height),
    );
}
