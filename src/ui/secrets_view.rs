//! The `/secrets` page (`docs/slash-commands/secrets.md`): the user's secrets by
//! name, the highlighted one described beside them, and the form that adds or
//! edits one.
//!
//! The list is the `/skills` page's — the names in one column, the
//! highlighted one described beside them, or under them on a narrow terminal
//! ([`PreviewLayout`], [`described_rows`]) — behind a menu's `❯`, with no
//! search line above it to have one. The form is the `/mcp` client form's, a
//! field a row and the focused one lit. The rule the page exists to keep
//! lives here: **a value is masked in the builder**, never at paint time —
//! the list shows a fixed eight-dot mask whatever the value's length, the
//! form one dot per character typed, capped at the field's width, and no
//! path puts a value into a `Line` (a flowed row is committed to real
//! scrollback as text). [`secrets_build`] returns the form's caret seat with
//! the lines, which say which field has the `❯` and not where in its text
//! the caret stands.

use std::ops::Range;

use super::header::page_title_line;
use super::layout::text_field_width;
use super::model_view::{
    PreviewLayout, compact_page, described_rows, first_page_that_fits, framed_page, list_window,
    marked_row_head_with, model_compact_list, model_rule, model_styled_rows, model_wrapped_rows,
    picker_header, row_head_cols, terse_hint_row, view_prompt_row,
};
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize};
use super::*;

use crate::app::{SecretField, SecretForm, SecretsPage};
use crate::secrets::{SecretMeta, placeholder};
use crate::textarea::TextArea;

/// A built page: its lines, and the form's caret `(column, row)` within
/// them — `None` on the list, whose cursor hides on its `❯`.
pub(super) struct SecretsBuild {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) cursor: Option<(u16, u16)>,
}

/// One row of the list, the `❯` on the highlighted one: a secret's name, or
/// past the last of them the add row's words, dim until they are the
/// highlighted ones, being an action and not a secret. Either is `…`-cut to
/// `width`.
fn list_row(metas: &[SecretMeta], i: usize, selected: bool, width: u16) -> Line<'static> {
    let name = metas.get(i).map_or(SECRETS_ADD_ROW, |meta| &meta.name);
    let room = usize::from(width).saturating_sub(row_head_cols());
    let mut spans = marked_row_head_with(HOOKS_MARKER, &ellipsize(name, room), selected);
    if i >= metas.len()
        && !selected
        && let Some(words) = spans.last_mut()
    {
        words.style = Style::new().fg(model_meta_color());
    }
    clamp_spans(spans, usize::from(width))
}

/// What the page says of the highlighted row ([`described_rows`]): a secret's
/// placeholder, which the agent writes and `c` copies, over the context the
/// agent is told with it; on the add row, what adding one is for. After the
/// placeholder the fixed mask says that a value is stored, on a row with room
/// for both whole.
fn preview(
    metas: &[SecretMeta],
    selected: usize,
    width: u16,
    limit: Option<usize>,
) -> Vec<Line<'static>> {
    let Some(meta) = metas.get(selected) else {
        let (title, detail) = if metas.is_empty() {
            (SECRETS_NONE_TITLE, SECRETS_NONE_DETAIL)
        } else {
            (SECRETS_NEW_TITLE, SECRETS_NEW_DETAIL)
        };
        return described_rows(title, &[], (detail, model_id_color()), width, limit);
    };
    let title = placeholder(&meta.name);
    let context = meta
        .context
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let about = if context.is_empty() {
        (SECRETS_NO_CONTEXT, model_meta_color())
    } else {
        (context.as_str(), model_id_color())
    };
    let mut lines = described_rows(&title, &[], about, width, limit);
    let both = cols(&title) + cols(SECRETS_MASK_GAP) + cols(SECRETS_LIST_MASK);
    if both <= usize::from(width)
        && let Some(title) = lines.first_mut()
    {
        title.push_span(Span::raw(SECRETS_MASK_GAP));
        title.push_span(Span::styled(
            SECRETS_LIST_MASK,
            Style::new().fg(model_meta_color()),
        ));
    }
    lines
}

/// What closes the list page: the keys the highlighted row takes or, while a
/// delete waits for its second `d`, the question in their place.
fn list_tail(metas: &[SecretMeta], page: &SecretsPage, width: u16) -> Vec<Line<'static>> {
    if let Some(name) = &page.confirm_delete {
        return delete_rows(name, width);
    }
    let hint = if metas.is_empty() {
        SECRETS_FIRST_HINT
    } else if page.selected < metas.len() {
        SECRETS_LIST_HINT
    } else {
        SECRETS_ADD_HINT
    };
    vec![terse_hint_row(hint, width)]
}

/// The question a first `d` asks, red, and the keys that answer it, dim, on
/// the hint's one row, so asking moves nothing. A narrow row goes without
/// what deleting costs; one with no room for the keys either gives them a row
/// of their own.
fn delete_rows(name: &str, width: u16) -> Vec<Line<'static>> {
    let question = secrets_delete_question(name);
    let warned = format!("{question} {SECRETS_DELETE_WARNING}");
    let keys = cols(TERSE_HINT_SEPARATOR) + cols(SECRETS_DELETE_HINT);
    let room = usize::from(width).saturating_sub(cols(MODEL_INDENT) + keys);
    if let Some(asked) = [&warned, &question]
        .into_iter()
        .find(|asked| cols(asked) <= room)
    {
        return vec![Line::from(vec![
            Span::raw(MODEL_INDENT),
            Span::styled(asked.clone(), Style::new().fg(error_color())),
            Span::raw(TERSE_HINT_SEPARATOR),
            Span::styled(SECRETS_DELETE_HINT, Style::new().fg(model_meta_color())),
        ])];
    }
    let mut rows = model_wrapped_rows(&question, error_color(), width);
    rows.push(terse_hint_row(SECRETS_DELETE_HINT, width));
    rows
}

/// The list page as lines — the first that fits `height` rows
/// ([`first_page_that_fits`]):
///
/// 1. the **whole** page: the header, every secret's name and the add row,
///    the highlighted one described beside them, or under them where the
///    terminal is too narrow, and the hint;
/// 2. the same with the description cut: to the list's rows beside it, or
///    under it to one;
/// 3. under the list, without it;
/// 4. the header over a window of as many rows as fit, as the `/worktree`
///    list's, [`COMPACT_LIST_ROWS`] at the least, riding the highlighted one
///    between the `↑`/`↓` overflow slots, each in the seat of the gap the
///    whole page has there;
/// 5. the compact page and its rungs ([`compact_page`]), the title in the
///    seat of a picker's search line, down to the title alone.
fn list_lines(
    metas: &[SecretMeta],
    page: &SecretsPage,
    width: u16,
    height: u16,
) -> Vec<Line<'static>> {
    let len = metas.len() + 1;
    let selected = page.selected.min(metas.len());
    // Sized off every name, so the preview holds its column while a window
    // scrolls over the list.
    let widest = metas
        .iter()
        .map(|meta| cols(&meta.name))
        .fold(cols(SECRETS_ADD_ROW), usize::max);
    let layout = PreviewLayout {
        list_cols: row_head_cols() + widest.min(SECRETS_PREVIEW_NAME_MAX),
        gap: THEME_PREVIEW_GAP,
        min_cols: SKILLS_PREVIEW_MIN_COLS,
    };
    let beside = layout.fits_beside(width);
    let header = picker_header(SECRETS_TITLE, SECRETS_SUBTITLE, width);
    let tail = list_tail(metas, page, width);
    let rows = |range: Range<usize>, width: u16| -> Vec<Line<'static>> {
        range
            .map(|i| list_row(metas, i, i == selected, width))
            .collect()
    };
    let described = |range: Range<usize>, limit: Option<usize>| {
        layout.block(width, &|width| rows(range.clone(), width), &|width| {
            preview(metas, selected, width, limit)
        })
    };
    // Beside the list, the preview's title shares the first row of it.
    let within = |rows: usize| Some(if beside { rows - 1 } else { 1 });
    let whole = |list| framed_page(vec![header.clone(), list, tail.clone()], width);
    let window = |max: usize| {
        let (above, range, below) = list_window(len, selected, max);
        (above, rows(range, width), below)
    };
    let windowed = || {
        // The two rules and the two slots, around the header and the tail.
        let taken = 4 + header.len() + tail.len();
        let max = usize::from(height)
            .saturating_sub(taken)
            .max(usize::from(COMPACT_LIST_ROWS));
        let (above, range, below) = list_window(len, selected, max);
        let list = if beside {
            let limit = within(range.len());
            described(range, limit)
        } else {
            rows(range, width)
        };
        let mut lines = vec![model_rule(width)];
        lines.extend(header.iter().cloned());
        lines.extend(model_compact_list(above, list, below, width));
        lines.extend(tail.iter().cloned());
        lines.push(model_rule(width));
        lines
    };
    let title = page_title_line(SECRETS_TITLE, width);
    first_page_that_fits(
        height,
        &[
            &|| whole(described(0..len, None)),
            &|| whole(described(0..len, within(len))),
            &|| whole(rows(0..len, width)),
            &windowed,
            &|| compact_page(height, &title, &window, &tail, width),
        ],
    )
}

/// A form row: the `❯` marker and the label in the accent on the focused
/// field, dim on the others — or, for a continuation row (`label` `None`),
/// blanks of the same width — then `content`, from [`SECRETS_FIELD_COL`].
fn field_line(
    label: Option<&str>,
    focused: bool,
    content: Vec<Span<'static>>,
    width: u16,
) -> Line<'static> {
    let accent = Style::new().fg(model_selected_color());
    let mut spans = vec![Span::raw(MODEL_INDENT)];
    match label {
        Some(label) => {
            let (marker, style) = if focused {
                (HOOKS_MARKER, accent.add_modifier(Modifier::BOLD))
            } else {
                ("  ", Style::new().fg(model_meta_color()))
            };
            spans.push(Span::styled(marker, accent));
            spans.push(Span::styled(
                format!("{label:<width$}", width = SECRETS_LABEL_WIDTH),
                style,
            ));
        }
        None => spans.push(Span::raw(" ".repeat(2 + SECRETS_LABEL_WIDTH))),
    }
    spans.extend(content);
    clamp_spans(spans, width as usize)
}

/// A text field's rows — its text wrapped to the field
/// ([`text_field_width`]), or the dim `empty` hint — and the caret's
/// `(column, row)` within them.
fn text_rows(
    area: &TextArea,
    empty: &str,
    style: Style,
    room: usize,
) -> (Vec<Vec<Span<'static>>>, (usize, usize)) {
    if area.is_empty() {
        let hint = Span::styled(ellipsize(empty, room), Style::new().fg(model_meta_color()));
        return (vec![vec![hint]], (0, 0));
    }
    let wrap = text_field_width(u16::try_from(room).unwrap_or(u16::MAX));
    let (row, col) = area.cursor_row_col(wrap);
    let rows = area
        .display_rows(wrap)
        .into_iter()
        .map(|text| vec![Span::styled(text, style)])
        .collect();
    (rows, (col, row))
}

/// The form's three fields — the value **masked**, the name and the context
/// wrapped to the column — the focused one's text lit, and the caret's
/// `(column, row)`, its row counted from the focused field's first.
fn form_fields(form: &SecretForm, width: u16) -> (Vec<Line<'static>>, (u16, u16)) {
    let room = usize::from(width)
        .saturating_sub(usize::from(SECRETS_FIELD_COL))
        .max(1);
    let ink = |field| {
        Style::new().fg(if form.focus == field {
            ai_color()
        } else {
            model_id_color()
        })
    };
    // The value: never its text — one dot per character typed, as many as
    // the field holds, so a keystroke shows without the value being readable.
    let value = {
        let typed = form.value.char_count();
        if typed == 0 {
            let empty = if form.original.is_some() {
                SECRETS_VALUE_KEEP
            } else {
                SECRETS_VALUE_EMPTY
            };
            let hint = ellipsize(empty, room);
            let dim = Style::new().fg(model_meta_color());
            (vec![vec![Span::styled(hint, dim)]], (0, 0))
        } else {
            let field = text_field_width(u16::try_from(room).unwrap_or(u16::MAX));
            let shown = typed.min(usize::from(field));
            let mask: String = std::iter::repeat_n(LOGIN_MASK_CHAR, shown).collect();
            let dots = Span::styled(mask, ink(SecretField::Value));
            (vec![vec![dots]], (shown, 0))
        }
    };
    let text = |area, empty, field| text_rows(area, empty, ink(field), room);
    let fields = [
        (
            SECRETS_NAME_LABEL,
            SecretField::Name,
            text(&form.name, SECRETS_NAME_EMPTY, SecretField::Name),
        ),
        (SECRETS_VALUE_LABEL, SecretField::Value, value),
        (
            SECRETS_CONTEXT_LABEL,
            SecretField::Context,
            text(&form.context, SECRETS_CONTEXT_EMPTY, SecretField::Context),
        ),
    ];
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut caret = (SECRETS_FIELD_COL, 0);
    for (label, field, (rows, (col, row))) in fields {
        let focused = form.focus == field;
        if focused {
            let col = u16::try_from(col).unwrap_or(u16::MAX);
            let row = u16::try_from(row).unwrap_or(u16::MAX);
            caret = (SECRETS_FIELD_COL.saturating_add(col), row);
        }
        for (i, content) in rows.into_iter().enumerate() {
            let label = (i == 0).then_some(label);
            lines.push(field_line(label, focused, content, width));
        }
    }
    (lines, caret)
}

/// The line under the fields: why the last Enter was refused, red, or what
/// becomes of the focused field, dim — for the name the placeholder it makes,
/// in the accent, or an example of one until a name is typed.
fn form_note(form: &SecretForm, width: u16) -> Vec<Line<'static>> {
    if let Some(error) = &form.error {
        return model_wrapped_rows(error, error_color(), width);
    }
    let dim = model_meta_color();
    match form.focus {
        SecretField::Name => {
            let (name, ink) = if form.name.is_empty() {
                (SECRETS_NAME_EXAMPLE, dim)
            } else {
                (form.name.text(), model_selected_color())
            };
            let runs = [
                (SECRETS_NAME_NOTE.to_string(), Style::new().fg(dim)),
                (placeholder(name), Style::new().fg(ink)),
            ];
            model_styled_rows(&runs, width)
        }
        SecretField::Value => model_wrapped_rows(SECRETS_VALUE_NOTE, dim, width),
        SecretField::Context => model_wrapped_rows(SECRETS_CONTEXT_NOTE, dim, width),
    }
}

/// The form: its title over who sees what, the fields, the line about the
/// focused one, the hint. On a terminal too short for them the line goes
/// first, but not a refusal, which is why nothing was saved; then the header,
/// its second line before its title. What is left flows like any page
/// (`docs/architecture/view-flow.md`).
fn form_build(form: &SecretForm, width: u16, height: u16) -> SecretsBuild {
    let title = match &form.original {
        Some(name) => format!("{SECRETS_EDIT_TITLE}{name}"),
        None => SECRETS_NEW_TITLE.to_string(),
    };
    let header = picker_header(&title, SECRETS_FORM_SUBTITLE, width);
    let (fields, (col, row)) = form_fields(form, width);
    let note = form_note(form, width);
    let kept: &[_] = if form.error.is_some() { &note } else { &[] };
    let hint = terse_hint_row(
        if form.focus == SecretField::Context {
            SECRETS_FORM_HINT_SAVE
        } else {
            SECRETS_FORM_HINT_NEXT
        },
        width,
    );
    let page = |header: &[Line<'static>], note: &[Line<'static>]| {
        framed_page(
            vec![
                header.to_vec(),
                fields.clone(),
                note.to_vec(),
                vec![hint.clone()],
            ],
            width,
        )
    };
    let lines = first_page_that_fits(
        height,
        &[
            &|| page(&header, &note),
            &|| page(&header, kept),
            &|| page(&header[..1], kept),
            &|| page(&[], kept),
        ],
    );
    let field = view_prompt_row(&lines).unwrap_or(0);
    SecretsBuild {
        lines,
        cursor: Some((col, field.saturating_add(row))),
    }
}

/// The framed page and the form's caret — the form ([`form_build`]) or the
/// list ([`list_lines`]), the first page of either that fits `height` rows.
/// `height` is the terminal's, or the region already reserved for the page,
/// which builds the same page. Empty when the page is closed.
pub(super) fn secrets_build(app: &App, width: u16, height: u16) -> SecretsBuild {
    let Some(page) = app.secrets_page.as_ref() else {
        return SecretsBuild {
            lines: Vec::new(),
            cursor: None,
        };
    };
    match &page.form {
        Some(form) => form_build(form, width, height),
        None => SecretsBuild {
            lines: list_lines(app.secret_metas(), page, width, height),
            cursor: None,
        },
    }
}

/// The page as lines (`secrets_build`'s) — what [`render_secrets_picker`]
/// paints (bottom-anchored), what `secrets_menu_rows` counts and what flows
/// (`docs/architecture/view-flow.md`), so the reserved height and the painted rows can
/// never disagree. Empty when the page is closed.
#[must_use]
pub fn secrets_view_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    secrets_build(app, width, height).lines
}

/// The rows the page's own frame occupies — the built page's line count.
pub(super) fn secrets_menu_rows(app: &App, width: u16, height: u16) -> u16 {
    u16::try_from(secrets_view_lines(app, width, height).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height when the `/secrets` page is open, or `None`
/// when it isn't. Like every sibling it **replaces** the composer — and only
/// the composer: a running turn's strip keeps its rows above it. Clamped to
/// the terminal height.
#[must_use]
pub fn secrets_picker_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.secrets_page.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        secrets_menu_rows(app, width, term_height),
        term_height,
    ))
}

/// Render the **inline** `/secrets` page into the live region, in place of
/// the composer — bottom-anchored, so a squeezed area keeps the fields, the
/// hint and the closing rule on screen while the skipped top flows into
/// scrollback (`docs/architecture/view-flow.md`). Pure — `render_live` paints this.
pub fn render_secrets_picker(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        secrets_view_lines(app, area.width, area.height),
    );
}
