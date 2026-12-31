//! The inline `/model` picker, and the pieces every picker's page is built
//! from (`docs/architecture/view-flow.md` *A picker's page*). See `docs/llm/llm.md`.
//! These pieces are the page kit every composer-replacing page is built
//! from, whatever its family (`docs/architecture/tui-design.md` *Pages*).
//! The model list aligns its columns like `/settings`. It shares the search
//! field with `/skills` and the width-aware key guide with `/plugins`.

use super::layout::field_tail;
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize, ellipsize_middle, spans_cols, wrap_text};
use super::*;

/// A two-space-inset single-row line (placeholder / hint / description) in
/// the picker family's list area, `…`-cut to `width` ([`ellipsize`]) — the
/// shared single-row primitive of `/model`, `/login`, `/settings`, `/skills`
/// and `/mascot`, so a cut row always says so. Text the user must read whole
/// (errors, paths, descriptions) goes through [`model_wrapped_rows`] instead.
pub(super) fn model_placeholder_row(text: &str, color: Color, width: u16) -> Line<'static> {
    inset_placeholder_row(MODEL_INDENT, text, color, width)
}

/// A terse hint (`↑↓ navigate  enter select  esc close`) as its page's
/// one dim row, fitted the way [`fitted_hint`] fits a spoken one: its
/// clauses give way from the front — the move, then the act — so it never
/// ends on a cut word and always keeps the key that closes
/// (`docs/architecture/tui-design.md` *Hints*). Only a terminal too narrow
/// for that last clause cuts it, on a `…`. Never through `wrap::wrap_text`,
/// which would collapse the two spaces between its clauses.
pub(super) fn terse_hint_row(text: &str, width: u16) -> Line<'static> {
    fit_from_the_front(text, TERSE_HINT_SEPARATOR, width)
}

/// [`terse_hint_row`] for a spoken hint (`Enter to save · Esc to go back`).
pub(super) fn spoken_hint_row(text: &str, width: u16) -> Line<'static> {
    fit_from_the_front(text, FOOTER_SEPARATOR, width)
}

/// A hint whose clauses give way in the order they are written, the last —
/// the key that closes — never.
fn fit_from_the_front(text: &str, separator: &str, width: u16) -> Line<'static> {
    let last = text.matches(separator).count();
    let ranked: Vec<(&str, u8)> = text
        .split(separator)
        .enumerate()
        .map(|(i, clause)| (clause, u8::try_from(last - i).unwrap_or(u8::MAX)))
        .collect();
    fit_clauses(&ranked, separator, width)
}

/// [`model_placeholder_row`] behind `indent` — [`MODEL_DETAIL_INDENT`] for a
/// row of a list's detail.
fn inset_placeholder_row(indent: &str, text: &str, color: Color, width: u16) -> Line<'static> {
    let room = (width as usize).saturating_sub(cols(indent));
    Line::from(vec![
        Span::raw(indent.to_string()),
        Span::styled(ellipsize(text, room), Style::new().fg(color)),
    ])
}

/// A picker's header (`docs/architecture/view-flow.md` *A picker's page*): its `title` in
/// the pages' title dress over a dim `subtitle` saying what a choice changes,
/// wrapped rather than cut — the page's height is its line count, so a
/// narrow terminal's continuation row costs only itself.
pub(super) fn picker_header(title: &str, subtitle: &str, width: u16) -> Vec<Line<'static>> {
    let mut lines = vec![super::header::page_title_line(title, width)];
    lines.extend(model_wrapped_rows(subtitle, model_meta_color(), width));
    lines
}

/// A page's `blocks` between the family's rules, exactly one blank row
/// between two of them, so none ever stacks and none hugs a rule
/// (`docs/architecture/view-flow.md` *The frame hugs its content*). An
/// empty block takes no row.
pub(super) fn framed_page(blocks: Vec<Vec<Line<'static>>>, width: u16) -> Vec<Line<'static>> {
    let mut lines = vec![model_rule(width)];
    for (i, block) in blocks.into_iter().filter(|b| !b.is_empty()).enumerate() {
        if i > 0 {
            lines.push(Line::default());
        }
        lines.extend(block);
    }
    lines.push(model_rule(width));
    lines
}

/// A search-line picker's page: the top rule, the `header` and the gap
/// under it (when there is one), the `search` line, the `body` — everything
/// after the search line, its tail included — and the bottom rule. No blank
/// row hugs either rule (`docs/architecture/view-flow.md` *The frame hugs its content*).
pub(super) fn picker_page(
    header: &[Line<'static>],
    search: &Line<'static>,
    body: Vec<Line<'static>>,
    width: u16,
) -> Vec<Line<'static>> {
    let mut lines = vec![model_rule(width)];
    if !header.is_empty() {
        lines.extend_from_slice(header);
        lines.push(Line::default());
    }
    lines.push(search.clone());
    lines.extend(body);
    lines.push(model_rule(width));
    lines
}

/// The compact page with its `header` kept — the rung between a picker's
/// whole page and the header-less [`compact_page`]: the rule, the header and
/// its gap, the `search` line, a [`COMPACT_LIST_ROWS`] window of the list
/// between the reserved overflow slots ([`model_compact_list`]), the `tail`,
/// the rule. The description, the preview and the counter have yielded;
/// codex's header outlasts them (`docs/architecture/view-flow.md`). A page with no tail
/// leaves off a blank `↓` slot, which would hug its bottom rule.
pub(super) fn compact_page_with_header(
    header: &[Line<'static>],
    search: &Line<'static>,
    window: &dyn Fn(usize) -> (usize, Vec<Line<'static>>, usize),
    tail: &[Line<'static>],
    width: u16,
) -> Vec<Line<'static>> {
    let (above, rows, below) = window(usize::from(COMPACT_LIST_ROWS));
    let mut body = model_compact_list(above, rows, below, width);
    if tail.is_empty() && below == 0 {
        body.pop();
    }
    body.extend_from_slice(tail);
    picker_page(header, search, body, width)
}

/// How long ago something was read, in one unit: `just now`, `3m ago`,
/// `2h ago`, `1d ago` — the `/usage` page's `updated` and the `/model`
/// page's, worded the same.
pub(super) fn age_text(seconds: i64) -> String {
    match seconds.max(0) {
        s if s < 60 => "just now".to_string(),
        s if s < 3_600 => format!("{}m ago", s / 60),
        s if s < 86_400 => format!("{}h ago", s / 3_600),
        s => format!("{}d ago", s / 86_400),
    }
}

/// What a `❯` field shows of the text typed into it at `width` — a search,
/// a server's address, a key's dots. The paint and the cursor seat use the
/// same slice on a narrow terminal.
pub(super) fn visible_query(query: &str, width: u16) -> &str {
    field_tail(query, cols(MODEL_INDENT) + cols(MODEL_PROMPT), width)
}

/// A picker's `❯` search line: what was typed — the end of it on a row too
/// narrow for it all ([`visible_query`]) — or, while that is nothing, the
/// dim `placeholder` saying what typing matches, which the cursor's seat
/// doesn't count.
pub(super) fn search_field(query: &str, placeholder: &str, width: u16) -> Line<'static> {
    let mut line = Line::from(vec![
        Span::raw(MODEL_INDENT),
        Span::styled(MODEL_PROMPT, Style::new().fg(model_selected_color())),
        Span::raw(visible_query(query, width).to_string()),
    ]);
    if query.is_empty() {
        let room = usize::from(width).saturating_sub(spans_cols(&line.spans));
        line.push_span(Span::styled(
            ellipsize(placeholder, room),
            Style::new().fg(model_meta_color()),
        ));
    }
    line
}

/// One chip of a strip: `text` with a column either side of it, lit on the
/// accent while it is the `current` one and dim otherwise, so which one the
/// keys act on never moves the strip. The ask modal's tabs and the `/plugins`
/// page's marketplaces.
pub(super) fn chip(text: &str, current: bool) -> Span<'static> {
    let style = if current {
        Style::new()
            .fg(ask_chip_current_fg())
            .bg(ask_chip_current_bg())
    } else {
        Style::new().fg(ask_chip_color())
    };
    Span::styled(format!(" {text} "), style)
}

/// `clauses` as one hint row that fits `width`: every clause while they
/// fit, else the ones that give way first (the highest rank; `0` never)
/// left out whole — a hint never ends on a cut word, and always keeps the
/// key that closes the page.
pub(super) fn fitted_hint(clauses: &[(&str, u8)], width: u16) -> Line<'static> {
    fit_clauses(clauses, FOOTER_SEPARATOR, width)
}

/// The hint of a picker whose Enter chooses the highlighted row and closes
/// (`/theme`, `/mascot`, `/spinner`), over the `rows` that match `query`. It
/// says what the keys do now: a move while there is somewhere to go, a choice
/// while there is one to make, and what Esc does, which empties the search
/// before it closes the page. That typing searches is the empty field's to
/// say ([`search_field`]).
pub(super) fn choosing_hint(query: &str, rows: usize, width: u16) -> Line<'static> {
    let mut clauses = Vec::with_capacity(3);
    if rows > 1 {
        clauses.push(MODEL_MOVE_HINT);
    }
    if rows > 0 {
        clauses.push(THEME_CHOOSE_HINT);
    }
    clauses.push(if query.is_empty() {
        THEME_CANCEL_HINT
    } else {
        MODEL_CLEAR_HINT
    });
    fitted_hint(&clauses, width)
}

/// [`fitted_hint`]'s fit, with the dialect's `separator` between clauses.
fn fit_clauses(clauses: &[(&str, u8)], separator: &str, width: u16) -> Line<'static> {
    let room = usize::from(width).saturating_sub(cols(MODEL_INDENT));
    let kept = kept_clauses(clauses, separator, room);
    model_placeholder_row(&kept, model_meta_color(), width)
}

/// `clauses` on one row of `room` columns, the ones that give way first (the
/// highest rank; `0` never) left out whole until the rest fit — a hint's keys,
/// or a line of facts. Where even the ones that never do are too wide, the row
/// is the caller's to cut.
pub(super) fn kept_clauses(clauses: &[(&str, u8)], separator: &str, room: usize) -> String {
    let sized: Vec<(usize, u8)> = clauses
        .iter()
        .map(|(clause, rank)| (cols(clause), *rank))
        .collect();
    clauses_that_fit(&sized, cols(separator), room)
        .into_iter()
        .map(|i| clauses[i].0)
        .collect::<Vec<_>>()
        .join(separator)
}

/// Which clauses [`kept_clauses`] keeps, by their place: `clauses` are each
/// one's columns and its rank, `gap` the columns between two.
pub(super) fn clauses_that_fit(clauses: &[(usize, u8)], gap: usize, room: usize) -> Vec<usize> {
    let mut kept: Vec<usize> = (0..clauses.len()).collect();
    let taken = |kept: &[usize]| {
        kept.iter().map(|&i| clauses[i].0).sum::<usize>() + gap * kept.len().saturating_sub(1)
    };
    while taken(&kept) > room {
        let Some(drop) = (0..kept.len())
            .filter(|&at| clauses[kept[at]].1 > 0)
            .max_by_key(|&at| clauses[kept[at]].1)
        else {
            break;
        };
        kept.remove(drop);
    }
    kept
}

/// The `(selected+1/total)` counter under a picker's list, hanging under the
/// row names at [`MODEL_DETAIL_INDENT`].
pub(super) fn list_counter_line(selected: usize, total: usize) -> Line<'static> {
    Line::from(vec![
        Span::raw(MODEL_DETAIL_INDENT),
        Span::styled(
            format!("({}/{total})", selected + 1),
            Style::new().fg(model_meta_color()),
        ),
    ])
}

/// A list's dim overflow row — `↑ 3 more above`, `↓ 6 more below` — the
/// `/mcp` list's, `…`-cut to `width` like any [`model_placeholder_row`].
pub(super) fn model_overflow_row(
    arrow: &str,
    hidden: usize,
    direction: &str,
    width: u16,
) -> Line<'static> {
    model_overflow_row_at(MODEL_INDENT, arrow, hidden, direction, width)
}

/// [`model_overflow_row`] behind `indent`: none for a list already inset to
/// its marker's column, as the `/resume` picker's is, so the arrow sits
/// under the marker there too.
pub(super) fn model_overflow_row_at(
    indent: &str,
    arrow: &str,
    hidden: usize,
    direction: &str,
    width: u16,
) -> Line<'static> {
    inset_placeholder_row(
        indent,
        &format!("{arrow}{hidden} more {direction}"),
        model_meta_color(),
        width,
    )
}

/// A compact page's reserved overflow slot, codex's arrow row: the
/// [`model_overflow_row`] when `hidden` rows lie that way, else a blank row —
/// so the page is one height at every selection, and a blank slot is the gap
/// the page wants there anyway. The `/theme` and `/skills` compact pages put
/// one directly under the search line and one directly over the hint.
pub(super) fn model_overflow_slot(
    arrow: &str,
    hidden: usize,
    direction: &str,
    width: u16,
) -> Line<'static> {
    if hidden == 0 {
        Line::default()
    } else {
        model_overflow_row(arrow, hidden, direction, width)
    }
}

/// How a picker lays out the highlighted row's description under its list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Description {
    /// Wrapped whole — the whole page's own layout, since the description is
    /// often why the row exists.
    Wrapped,
    /// Cut to one `…`-ended row — the step a description takes before the
    /// list shrinks: a wrapped one moves the page's height with the
    /// selection, and a page deciding whole-versus-compact on that height
    /// alone flips between the two as ↑/↓ cross a long description.
    OneRow,
}

/// The highlighted row's description, `text`, in the picker family's dim,
/// laid out by `layout` — hanging under the row names at
/// [`MODEL_DETAIL_INDENT`], since it speaks for the row the `→` is on.
pub(super) fn model_description_rows(
    text: &str,
    layout: Description,
    width: u16,
) -> Vec<Line<'static>> {
    match layout {
        Description::Wrapped => {
            inset_wrapped_rows(MODEL_DETAIL_INDENT, text, model_meta_color(), width)
        }
        Description::OneRow => {
            let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
            vec![inset_placeholder_row(
                MODEL_DETAIL_INDENT,
                &flat,
                model_meta_color(),
                width,
            )]
        }
    }
}

/// The window of a `len`-row list that keeps `selected` in view — `max`
/// rows, [`centered_window`] riding the selection on the middle one — as how
/// many rows it hides above, the visible index range, and how many it hides
/// below.
pub(super) fn list_window(
    len: usize,
    selected: usize,
    max: usize,
) -> (usize, std::ops::Range<usize>, usize) {
    let offset = centered_window(len, selected, max);
    let end = (offset + max).min(len);
    (offset, offset..end, len - end)
}

/// A compact page's list: the reserved `↑` slot, the window's rows, the
/// reserved `↓` slot ([`model_overflow_slot`] both) — what a picker lays
/// between its search line and its hint on a terminal too short for its whole
/// page (`docs/architecture/view-flow.md`).
pub(super) fn model_compact_list(
    above: usize,
    window: Vec<Line<'static>>,
    below: usize,
    width: u16,
) -> Vec<Line<'static>> {
    let mut lines = vec![model_overflow_slot(HOOKS_UP_MARKER, above, "above", width)];
    lines.extend(window);
    lines.push(model_overflow_slot(
        HOOKS_DOWN_MARKER,
        below,
        "below",
        width,
    ));
    lines
}

/// The head of one list row in every picker (`/model`, `/login`,
/// `/settings`, `/skills`, `/theme`, `/mascot`, `/spinner`): the family's
/// indent, then the accent [`MODEL_MARKER`] and the name in bold accent on
/// the selected row, or the marker's width left blank and the name in the
/// muted ink on every other row, so the names line up under the marker and
/// the marker under the search line's `❯`. A caller with a name that may
/// outrun its row `…`-cuts it first.
pub(super) fn marked_row_head(name: &str, selected: bool) -> Vec<Span<'static>> {
    marked_row_head_with(MODEL_MARKER, name, selected)
}

/// [`marked_row_head`] behind another `marker`: a menu's `❯`
/// ([`HOOKS_MARKER`]), with no search line above its list to have one.
pub(super) fn marked_row_head_with(
    marker: &'static str,
    name: &str,
    selected: bool,
) -> Vec<Span<'static>> {
    let (marker, marker_style, name_style) = if selected {
        (
            marker.to_string(),
            Style::new().fg(model_selected_color()),
            Style::new()
                .fg(model_selected_color())
                .add_modifier(Modifier::BOLD),
        )
    } else {
        (
            " ".repeat(cols(marker)),
            Style::default(),
            Style::new().fg(model_id_color()),
        )
    };
    vec![
        Span::raw(MODEL_INDENT),
        Span::styled(marker, marker_style),
        Span::styled(name.to_string(), name_style),
    ]
}

/// The columns [`marked_row_head`] spends before a row's name: the indent
/// and the marker.
pub(super) fn row_head_cols() -> usize {
    cols(MODEL_INDENT) + cols(MODEL_MARKER)
}

/// `text` with its first letter upper-cased: `crest` reads `Crest`.
pub(super) fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// The caption over a previewed picker's preview: codex's header, a bold
/// title over a dim subtitle, naming what the preview shows. Two rows rather
/// than one `Title — subtitle` row, so the caption reads whole in the
/// preview column of a standard terminal. Each row is still `…`-cut to
/// `width` rather than wrapped, so the preview is one shape whatever is
/// highlighted.
pub(super) fn caption_lines(title: &str, subtitle: &str, width: usize) -> [Line<'static>; 2] {
    let bold = Style::new().add_modifier(Modifier::BOLD);
    let dim = Style::new().fg(model_meta_color());
    [
        Line::from(Span::styled(ellipsize(title, width), bold)),
        Line::from(Span::styled(ellipsize(subtitle, width), dim)),
    ]
}

/// How a picker that previews its highlighted entry lays the preview out.
/// This is codex's theme picker, shared by `/theme`, `/mascot` and
/// `/spinner`. The list sits on the left, and the preview sits **beside**
/// it once the terminal has room for the list column, the gap and the
/// preview's narrowest column. Otherwise the preview is **stacked** under
/// the list (`docs/rendering/theme.md`).
#[derive(Clone, Copy, Debug)]
pub(super) struct PreviewLayout {
    /// The list column's width: the widest row the catalog can paint. A
    /// constant of the catalog, so the preview beside it starts on one
    /// column whatever is selected or searched.
    pub list_cols: usize,
    /// Blank columns between the list column and the preview beside it.
    pub gap: usize,
    /// The narrowest preview column laid out beside the list: the room the
    /// preview needs to read whole.
    pub min_cols: usize,
}

impl PreviewLayout {
    /// Whether the preview sits beside the list at `width`: the list column,
    /// the gap and the preview's narrowest column all fit.
    pub fn fits_beside(self, width: u16) -> bool {
        usize::from(width) >= self.list_cols + self.gap + self.min_cols
    }

    /// The columns the preview has at `width`: what the list column and the
    /// gap leave beside them, or the page inside its inset under the list.
    pub fn preview_cols(self, width: u16) -> u16 {
        let room = if self.fits_beside(width) {
            usize::from(width) - self.list_cols - self.gap
        } else {
            usize::from(width).saturating_sub(cols(MODEL_INDENT))
        };
        u16::try_from(room).unwrap_or(width)
    }

    /// The whole page's body, between the search line and the hint: the
    /// [`block`](Self::block) with a gap over it and another under it.
    pub fn body(
        self,
        width: u16,
        list: &dyn Fn(u16) -> Vec<Line<'static>>,
        preview: &dyn Fn(u16) -> Vec<Line<'static>>,
    ) -> Vec<Line<'static>> {
        let mut lines = vec![Line::default()];
        lines.extend(self.block(width, list, preview));
        lines.push(Line::default());
        lines
    }

    /// The list column and the preview, the one block of a page they make.
    /// `list` builds the list column and is handed the column's width, which
    /// its counter is cut to; `preview` builds the preview and is handed its
    /// column's width. The two sit side by side when
    /// [`fits_beside`](Self::fits_beside), else the preview goes under the
    /// list after a gap, inset by [`MODEL_INDENT`]. Every preview row has its
    /// line style folded onto its spans first, so a ground (the user
    /// bubble's) paints its own column and never the list beside it.
    pub fn block(
        self,
        width: u16,
        list: &dyn Fn(u16) -> Vec<Line<'static>>,
        preview: &dyn Fn(u16) -> Vec<Line<'static>>,
    ) -> Vec<Line<'static>> {
        if self.fits_beside(width) {
            // Beside the list the counter lives in the list column, so the
            // preview's rows never move as the window scrolls.
            let column_width = u16::try_from(self.list_cols).unwrap_or(width);
            let preview = preview(self.preview_cols(width))
                .into_iter()
                .map(fold_line_style)
                .collect();
            lay_beside(list(column_width), self.list_cols, self.gap, preview)
        } else {
            let mut lines = list(width);
            lines.push(Line::default());
            let inset = preview(self.preview_cols(width));
            lines.extend(
                inset
                    .into_iter()
                    .map(|line| inset_row(fold_line_style(line).spans)),
            );
            lines
        }
    }
}

/// `line` with its own style folded onto its spans (the way ratatui patches
/// it at paint time), and the line itself unstyled, so a row can be laid
/// beside, or inset behind, other content without its ground painting that
/// content too.
fn fold_line_style(line: Line<'static>) -> Line<'static> {
    let style = line.style;
    Line::from(
        line.spans
            .into_iter()
            .map(|span| Span::styled(span.content, style.patch(span.style)))
            .collect::<Vec<_>>(),
    )
}

/// Lay `right` beside `left`, row by row: each left row padded out to
/// `left_cols` columns, `gap` blank columns, then the right row. A column
/// that runs out leaves its side of the row blank, and a row with nothing on
/// its right carries no trailing padding.
fn lay_beside(
    left: Vec<Line<'static>>,
    left_cols: usize,
    gap: usize,
    right: Vec<Line<'static>>,
) -> Vec<Line<'static>> {
    let rows = left.len().max(right.len());
    let mut left = left.into_iter();
    let mut right = right.into_iter();
    (0..rows)
        .map(|_| {
            let mut spans = left.next().map(|line| line.spans).unwrap_or_default();
            let right = right.next().map(|line| line.spans).unwrap_or_default();
            if right.iter().any(|s| !s.content.is_empty()) {
                let used: usize = spans.iter().map(|s| cols(&s.content)).sum();
                spans.push(Span::raw(" ".repeat(left_cols.saturating_sub(used) + gap)));
                spans.extend(right);
            }
            Line::from(spans)
        })
        .collect()
}

/// A list row's status ([`StatusColumns::row`]): a mark and the words for it
/// (`✔ enabled`, `◯ unconfigured`), each in its own ink — the check alone is
/// coloured, being what the eye hunts for down a column of names. One with no
/// mark is its words (`/logout`'s `API key · in use`); in a column of marks a
/// value that has none (`/settings`' `120`) keeps a blank one, so its words
/// line up with the others'.
pub(super) struct RowStatus {
    pub mark: &'static str,
    pub mark_color: Color,
    pub words: String,
    pub words_color: Color,
}

impl RowStatus {
    /// The columns the whole status takes.
    pub fn cols(&self) -> usize {
        self.spans(true)
            .iter()
            .map(|span| cols(&span.content))
            .sum()
    }

    /// The mark, then its words where the row has room for them.
    pub fn spans(&self, with_words: bool) -> Vec<Span<'static>> {
        let mut spans = Vec::with_capacity(3);
        if !self.mark.is_empty() {
            spans.push(Span::styled(self.mark, Style::new().fg(self.mark_color)));
            if with_words {
                spans.push(Span::raw(" "));
            }
        }
        if with_words {
            let ink = Style::new().fg(self.words_color);
            spans.push(Span::styled(self.words.clone(), ink));
        }
        spans
    }
}

/// One row of a [`StatusListPage`], and what its highlight previews.
pub(super) struct StatusRow {
    /// The heading the row is listed under, over the first of the rows that
    /// share it. `None` in a list with no groups.
    pub group: Option<&'static str>,
    pub name: String,
    pub status: RowStatus,
    /// The preview's title: the name, or what to type for it.
    pub title: String,
    pub description: String,
}

/// The columns a [`StatusListPage`] or the `/plugins` list seats its rows by:
/// the widest name and the widest status the whole catalog can show, so no
/// search, scroll or toggle moves a column.
#[derive(Clone, Copy, Debug)]
pub(super) struct StatusColumns {
    pub name: usize,
    pub status: usize,
}

impl StatusColumns {
    /// `{→ }{name}   {✔ enabled}`, every status on one column. On a narrow
    /// terminal a recognizable part of the name stays and the mark stands for
    /// its words; a status with no mark has nothing shorter to say, so it
    /// keeps its words and the name gives way — in the column's seat, or in
    /// the marks' where a blank one lined it up with them. A row with no
    /// status at all has the rest of the row for its name.
    pub fn row(
        self,
        name: &str,
        status: Option<&RowStatus>,
        selected: bool,
        width: u16,
    ) -> Line<'static> {
        let room = usize::from(width).saturating_sub(row_head_cols());
        let Some(status) = status else {
            let name = ellipsize(name, room);
            return clamp_spans(marked_row_head(&name, selected), usize::from(width));
        };
        let mark = cols(status.mark);
        let seated = mark == 0
            || room >= self.name.min(SKILLS_MIN_NAME_COLS) + SETTINGS_VALUE_GAP + self.status;
        let with_words = seated || status.mark.trim().is_empty();
        let (gap, status_cols) = if seated {
            (SETTINGS_VALUE_GAP, self.status)
        } else if with_words {
            (1, status.cols())
        } else {
            (1, mark)
        };
        let name_cols = self.name.min(room.saturating_sub(gap + status_cols));
        let name = ellipsize(name, name_cols);
        let pad = name_cols - cols(&name) + gap;
        let mut spans = marked_row_head(&name, selected);
        spans.push(Span::raw(" ".repeat(pad)));
        spans.extend(status.spans(with_words));
        clamp_spans(spans, usize::from(width))
    }
}

/// How many rows of its list a [`StatusListPage`] shows at once.
#[derive(Clone, Copy, Debug)]
pub(super) struct ListRows {
    /// With the preview beside the list.
    pub beside: u16,
    /// With the preview under it.
    pub stacked: u16,
    /// What either gives way to, a row at a time, before the page turns
    /// compact.
    pub least: u16,
}

impl ListRows {
    /// `rows` wherever the preview is, giving way to nothing but the compact
    /// page.
    pub const fn fixed(rows: u16) -> Self {
        Self {
            beside: rows,
            stacked: rows,
            least: rows,
        }
    }
}

/// One row of a [`grouped_window`].
#[derive(Clone, Copy)]
enum Listed {
    Heading(&'static str),
    /// The list's row of this index.
    Row(usize),
}

/// The window of at most `max` rows of a `len`-row list riding the `selected`
/// one ([`list_window`]): how many rows it hides above, its lines, how many it
/// hides below. A row `group` names a heading for stands under it, and the
/// headings are rows of the window too: the heading of a group the window
/// opens inside takes its first row, so the highlighted row is always under
/// its own. A heading always has a row under it: it never takes the row of a
/// group's last entry, and a window that would end on one waits a row for the
/// two to come in together. Under [`GROUPED_LIST_MIN_ROWS`] rows the headings
/// are left out: they would be most of the list. `row` paints a row, and only
/// the ones in the window are.
pub(super) fn grouped_window(
    len: usize,
    group: &dyn Fn(usize) -> Option<&'static str>,
    row: &dyn Fn(usize) -> Line<'static>,
    selected: usize,
    max: usize,
    width: u16,
) -> (usize, Vec<Line<'static>>, usize) {
    let group = |i| group(i).filter(|_| max >= usize::from(GROUPED_LIST_MIN_ROWS));
    let mut rows = Vec::with_capacity(len);
    let mut at = 0;
    let mut above_it = None;
    for i in 0..len {
        let heading = group(i);
        if let Some(heading) = heading.filter(|_| heading != above_it) {
            rows.push(Listed::Heading(heading));
        }
        above_it = heading;
        if i == selected {
            at = rows.len();
        }
        rows.push(Listed::Row(i));
    }
    let (above, range, below) = list_window(rows.len(), at, max);
    let last = rows[range.clone()].last();
    let early = usize::from(above > 0 && matches!(last, Some(Listed::Heading(_))));
    let shown = &mut rows[range.start - early..range.end - early];
    if let [Listed::Row(first), Listed::Row(_), ..] = *shown
        && let Some(heading) = group(first)
    {
        shown[0] = Listed::Heading(heading);
    }
    let lines = shown
        .iter()
        .map(|listed| match *listed {
            Listed::Heading(heading) => group_heading(heading, width),
            Listed::Row(i) => row(i),
        })
        .collect();
    (above - early, lines, below + early)
}

/// What a [`StatusListPage`] shows between the preview's title and its
/// description, built for the preview's width.
pub(super) type UnderTitle<'a> = &'a dyn Fn(u16) -> Vec<Line<'static>>;

/// A search-line picker whose rows each end on a status and whose highlighted
/// row is described — beside the list once both columns fit, under it
/// otherwise ([`PreviewLayout`]). `/skills`' page, every `/login` and
/// `/logout` list's, and `/settings`', whose rows come in groups and whose
/// preview says what else the row could be set to.
pub(super) struct StatusListPage<'a> {
    pub header: Vec<Line<'static>>,
    pub search: Line<'static>,
    pub rows: Vec<StatusRow>,
    pub selected: usize,
    pub columns: StatusColumns,
    pub listed: ListRows,
    /// The narrowest preview laid out beside the list.
    pub preview_cols: usize,
    /// What the highlighted row's preview shows under its title: `/settings`'
    /// values.
    pub under_title: Option<UnderTitle<'a>>,
    /// What stands in the list's place when it has no rows.
    pub empty: Vec<Line<'static>>,
    pub hint: Line<'static>,
}

impl StatusListPage<'_> {
    /// The list's window of at most `max` rows, under its groups' headings
    /// ([`grouped_window`]).
    fn window(
        &self,
        selected: usize,
        max: usize,
        width: u16,
    ) -> (usize, Vec<Line<'static>>, usize) {
        let row = |i: usize| {
            let StatusRow { name, status, .. } = &self.rows[i];
            self.columns.row(name, Some(status), i == selected, width)
        };
        let group = |i: usize| self.rows[i].group;
        grouped_window(self.rows.len(), &group, &row, selected, max, width)
    }

    /// The page on a terminal `height` rows tall: whole, then its description
    /// cut short, then its list a row shorter at a time down to
    /// [`ListRows::least`], then the compact page with the header kept, then
    /// the rungs down to the search line alone ([`compact_page`]). Every
    /// reader (paint, height, flow and caret) builds this same page.
    pub fn lines(&self, width: u16, height: u16) -> Vec<Line<'static>> {
        let tail = std::slice::from_ref(&self.hint);
        let page = |mut body: Vec<Line<'static>>| {
            body.push(self.hint.clone());
            picker_page(&self.header, &self.search, body, width)
        };
        if self.rows.is_empty() {
            // One gap either side of the placeholder, and no counter: nothing
            // is selectable, and there is no window to compact.
            let placeholder = || {
                let mut body = vec![Line::default()];
                body.extend_from_slice(&self.empty);
                body.push(Line::default());
                page(body)
            };
            let block = |max| placeholder_window(&self.empty, max);
            return first_page_that_fits(
                height,
                &[&placeholder, &|| {
                    compact_page(height, &self.search, &block, tail, width)
                }],
            );
        }
        let selected = self.selected.min(self.rows.len() - 1);
        let layout = PreviewLayout {
            list_cols: row_head_cols()
                + self.columns.name.min(SKILLS_PREVIEW_NAME_MAX)
                + SETTINGS_VALUE_GAP
                + self.columns.status,
            gap: THEME_PREVIEW_GAP,
            min_cols: self.preview_cols,
        };
        let beside = layout.fits_beside(width);
        let highlighted = &self.rows[selected];
        let under_title = self
            .under_title
            .map_or_else(Vec::new, |rows| rows(layout.preview_cols(width)));
        let whole = |listed: usize, limit: Option<usize>| {
            let list = |width| {
                let (_, mut lines, _) = self.window(selected, listed, width);
                lines.push(list_counter_line(selected, self.rows.len()));
                lines
            };
            page(layout.body(width, &list, &|width| {
                described_rows(
                    &highlighted.title,
                    &under_title,
                    (&highlighted.description, model_id_color()),
                    width,
                    limit,
                )
            }))
        };
        // Beside the list, the title shares the first list row and the
        // counter supplies one more row for prose. Stacked, keep one summary
        // row, under what stands over it.
        let short = |listed| {
            if beside {
                self.window(selected, listed, width).1.len()
            } else if under_title.is_empty() {
                1
            } else {
                under_title.len() + 2
            }
        };
        let most = usize::from(if beside {
            self.listed.beside
        } else {
            self.listed.stacked
        });
        let shortened = || {
            let mut page = Vec::new();
            for listed in (usize::from(self.listed.least).min(most)..=most).rev() {
                page = whole(listed, Some(short(listed)));
                if page.len() <= usize::from(height) {
                    break;
                }
            }
            page
        };
        let window = |max| self.window(selected, max, width);
        first_page_that_fits(
            height,
            &[
                &|| whole(most, None),
                &shortened,
                &|| compact_page_with_header(&self.header, &self.search, &window, tail, width),
                &|| compact_page(height, &self.search, &window, tail, width),
            ],
        )
    }
}

/// A group's heading in a list ([`grouped_window`]): bold, in the ink of the
/// names under it, on the column of their marker.
fn group_heading(heading: &str, width: u16) -> Line<'static> {
    let mut line = model_placeholder_row(heading, model_id_color(), width);
    if let Some(words) = line.spans.last_mut() {
        words.style = words.style.add_modifier(Modifier::BOLD);
    }
    line
}

/// The preview of a list's highlighted row ([`StatusListPage`]'s, and the
/// `/secrets` list's): its `title`, bold — which names it whole even where
/// the list had to cut it — over its `description` in the ink given with it,
/// with `under_title` between them and a gap under that. All of it wraps on
/// the whole page; `limit` cuts the title to one row and what stands under it
/// to that many, the description going before what is over it. A row with no
/// description is its title.
pub(super) fn described_rows(
    title: &str,
    under_title: &[Line<'static>],
    (description, ink): (&str, Color),
    width: u16,
    limit: Option<usize>,
) -> Vec<Line<'static>> {
    let titles = if limit.is_some() {
        vec![ellipsize(title, usize::from(width))]
    } else {
        wrap_text(title, width.max(1))
    };
    let bold = Style::new().add_modifier(Modifier::BOLD);
    let mut lines: Vec<_> = titles
        .into_iter()
        .map(|title| Line::from(Span::styled(title, bold)))
        .collect();
    let room = limit.unwrap_or(usize::MAX);
    let mut under = cut_rows(under_title.to_vec(), room, width);
    let gap = usize::from(!under.is_empty());
    let room = room.saturating_sub(under.len() + gap);
    if room > 0 && !description.is_empty() {
        under.extend(std::iter::repeat_n(Line::default(), gap));
        let description = wrap_text(description, width.max(1))
            .into_iter()
            .map(|line| Line::styled(line, Style::new().fg(ink)))
            .collect();
        under.extend(cut_rows(description, room, width));
    }
    lines.extend(under);
    lines
}

/// `rows` cut to the first `limit`, the last of them ending on a `…`.
pub(super) fn cut_rows(
    mut rows: Vec<Line<'static>>,
    limit: usize,
    width: u16,
) -> Vec<Line<'static>> {
    if rows.len() <= limit {
        return rows;
    }
    rows.truncate(limit);
    if let Some(row) = rows.last_mut() {
        let room = usize::from(width).saturating_sub(spans_cols(&row.spans));
        if let Some(span) = row.spans.last_mut() {
            let text = format!("{}{STATUS_ELLIPSIS}", span.content);
            span.content = ellipsize(&text, cols(&span.content) + room).into();
        }
    }
    rows
}

/// What one rung of a compact page keeps (`COMPACT_RUNGS`): the frame's
/// rules, the overflow slots, how many rows of the list, and the tail. The
/// `❯` search line is on every rung.
#[derive(Clone, Copy)]
struct Rung {
    top_rule: bool,
    slots: bool,
    rows: u16,
    tail: bool,
    bottom_rule: bool,
}

/// The compact page.
const COMPACT: Rung = Rung {
    top_rule: true,
    slots: true,
    rows: COMPACT_LIST_ROWS,
    tail: true,
    bottom_rule: true,
};

/// A search-line picker's compact page and the rungs it sheds down to, each
/// one row shorter than the last but where the overflow pair goes —
/// codex's order (`selection_picker_layout.rs`: *"optional gaps and
/// previews yield first; headers, tabs, search, and at least one result
/// remain visible"*), adapted to this frame, which pads neither rule
/// (`docs/architecture/view-flow.md` *The frame hugs its content*):
///
/// 1. the compact page: rule, search, `↑`, three rows, `↓`, tail, rule;
/// 2. the overflow slots, as a pair: codex reserves its arrow rows only
///    beside three rows of results;
/// 3. the top rule — a page this short fills the terminal, so nothing is on
///    screen above it to set apart, and the search line opens the screen;
/// 4. the rows, three to two to one — the highlighted one;
/// 5. the bottom rule;
/// 6. the tail;
/// 7. the highlighted row, leaving the search line alone.
const COMPACT_RUNGS: [Rung; 8] = [
    COMPACT,
    Rung {
        slots: false,
        ..COMPACT
    },
    Rung {
        top_rule: false,
        slots: false,
        ..COMPACT
    },
    Rung {
        top_rule: false,
        slots: false,
        rows: 2,
        ..COMPACT
    },
    Rung {
        top_rule: false,
        slots: false,
        rows: 1,
        ..COMPACT
    },
    Rung {
        top_rule: false,
        slots: false,
        rows: 1,
        bottom_rule: false,
        ..COMPACT
    },
    Rung {
        top_rule: false,
        slots: false,
        rows: 1,
        tail: false,
        bottom_rule: false,
    },
    Rung {
        top_rule: false,
        slots: false,
        rows: 0,
        tail: false,
        bottom_rule: false,
    },
];

/// One rung of a compact page as lines: what `rung` keeps of the frame
/// around the `search` line, the list's `window` — called with the rows the
/// rung shows — and the `tail` under it (the key hint,
/// or nothing, when the page closes on its list: a blank `↓` slot is then
/// left off rather than hug the bottom rule). Only a placeholder's page has
/// no tail, and a placeholder hides nothing, so its height still holds.
fn rung_lines(
    rung: Rung,
    search: &Line<'static>,
    window: &dyn Fn(usize) -> (usize, Vec<Line<'static>>, usize),
    tail: &[Line<'static>],
    width: u16,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    if rung.top_rule {
        lines.push(model_rule(width));
    }
    lines.push(search.clone());
    if rung.rows > 0 {
        let (above, rows, below) = window(usize::from(rung.rows));
        if rung.slots {
            let mut list = model_compact_list(above, rows, below, width);
            if tail.is_empty() && below == 0 {
                list.pop();
            }
            lines.extend(list);
        } else {
            lines.extend(rows);
        }
    }
    if rung.tail {
        lines.extend(tail.iter().cloned());
    }
    if rung.bottom_rule {
        lines.push(model_rule(width));
    }
    lines
}

/// A search-line picker's compact page on a terminal `height` rows tall: the
/// first of `COMPACT_RUNGS` that fits — the search line on every one, so it
/// never flows into scrollback (where the caret cannot follow it), and the
/// highlighted row on every one but the last. `window(max)` builds the
/// list's window of at most `max` rows riding the selection, as
/// [`list_window`] does — how many rows it hides above, its rows, how many
/// below; a placeholder's window is [`placeholder_window`]. Like
/// [`first_page_that_fits`], a region between the chosen page's height and
/// the terminal's builds the same rung.
pub(super) fn compact_page(
    height: u16,
    search: &Line<'static>,
    window: &dyn Fn(usize) -> (usize, Vec<Line<'static>>, usize),
    tail: &[Line<'static>],
    width: u16,
) -> Vec<Line<'static>> {
    let mut page = Vec::new();
    for rung in COMPACT_RUNGS {
        page = rung_lines(rung, search, window, tail, width);
        if page.len() <= usize::from(height) {
            break;
        }
    }
    page
}

/// A placeholder block — a search that matched nothing, a list still
/// loading, an empty catalog — as a compact page's window
/// ([`compact_page`]): the whole block while the page keeps three rows of
/// list, its first `max` rows once the rows shrink. Nothing is hidden around
/// it, so the overflow slots stay blank.
pub(super) fn placeholder_window(
    block: &[Line<'static>],
    max: usize,
) -> (usize, Vec<Line<'static>>, usize) {
    let shown = if max >= usize::from(COMPACT_LIST_ROWS) {
        block.len()
    } else {
        max.min(block.len())
    };
    (0, block[..shown].to_vec(), 0)
}

/// The first of `pages` — tried in order, most complete first, each built
/// only once the ones before it did not fit — whose rows fit `height`; the
/// last one when none does, which then bottom-anchors like any framed page.
/// The rule every height-aware page shares (`docs/architecture/view-flow.md`): on a
/// terminal too short for the whole page, what is optional yields before the
/// choices do.
///
/// The pages must shrink in order, so that every reader of a page — the
/// reserved height, the paint, the cursor seat, the flow — builds the same
/// one whether it passes the terminal's height or the region already
/// reserved for the page, which is at least the chosen page's height and at
/// most the terminal's.
pub(super) fn first_page_that_fits(
    height: u16,
    pages: &[&dyn Fn() -> Vec<Line<'static>>],
) -> Vec<Line<'static>> {
    let mut page = Vec::new();
    for build in pages {
        page = build();
        if page.len() <= usize::from(height) {
            break;
        }
    }
    page
}

/// `text` word-wrapped to two-space-inset rows in `color` — the multi-row
/// sibling of [`model_placeholder_row`] for informational text (an error's
/// diagnostic, an actionable hint, a path, a description): the picker pages
/// derive their height from the built line count (`docs/architecture/view-flow.md`), so
/// continuation rows are free and nothing the user must read is ever cut.
pub(super) fn model_wrapped_rows(text: &str, color: Color, width: u16) -> Vec<Line<'static>> {
    inset_wrapped_rows(MODEL_INDENT, text, color, width)
}

/// [`model_wrapped_rows`] behind `indent` — [`MODEL_DETAIL_INDENT`] for the
/// rows of a list's detail.
fn inset_wrapped_rows(indent: &str, text: &str, color: Color, width: u16) -> Vec<Line<'static>> {
    let room = (width as usize).saturating_sub(cols(indent)).max(1) as u16;
    text.split('\n')
        .flat_map(|part| super::wrap::wrap_text(part, room))
        .map(|row| {
            Line::from(vec![
                Span::raw(indent.to_string()),
                Span::styled(row, Style::new().fg(color)),
            ])
        })
        .collect()
}

/// The columns inside a [`titled_box`] on a page `width` columns wide: what
/// its rows are wrapped or cut to.
pub(super) fn titled_box_cols(width: u16) -> u16 {
    let walls = 2 * (cols(DEVICE_BOX_VERTICAL) + 1);
    let taken = u16::try_from(2 * cols(MODEL_INDENT) + walls).unwrap_or(u16::MAX);
    width.saturating_sub(taken).max(1)
}

/// `rows` in a rounded box across the page, a command or its output set apart
/// from the page's own words: `label` dim in the top border, where a notice
/// card has its heading ([`notice_card_lines`](super::header::notice_card_lines)),
/// a `note` on the rows at the border's far end when there is one to make,
/// and one column of padding inside each wall. The rows come wrapped or cut
/// to [`titled_box_cols`], in `style`. A box too narrow for both words goes
/// without the note, then without its label. The `/hooks` detail page's
/// command and the ↓ manager's output.
pub(super) fn titled_box(
    label: &str,
    note: Option<&str>,
    rows: Vec<String>,
    style: Style,
    width: u16,
) -> Vec<Line<'static>> {
    let border = Style::new().fg(border_color());
    let inner = usize::from(titled_box_cols(width));
    // Between the corners: the rows and the padding either side of them.
    let between = inner + 2;
    let bar = |columns: usize| Span::styled(DEVICE_BOX_HORIZONTAL.repeat(columns), border);
    let word = |text: &str| Span::styled(format!(" {text} "), Style::new().fg(model_meta_color()));
    // The dashes left beside a word, or between the two: at least one, with
    // one more outside each.
    let rest = |words: &[&str]| {
        let taken: usize = words.iter().map(|text| cols(text) + 3).sum();
        between.checked_sub(taken).filter(|dashes| *dashes > 0)
    };
    let mut top = vec![
        Span::raw(MODEL_INDENT),
        Span::styled(DEVICE_BOX_TOP_LEFT, border),
    ];
    if let Some((note, dashes)) = note.and_then(|note| Some((note, rest(&[label, note])?))) {
        top.extend([bar(1), word(label), bar(dashes), word(note), bar(1)]);
    } else if let Some(dashes) = rest(&[label]) {
        top.extend([bar(1), word(label), bar(dashes)]);
    } else {
        top.push(bar(between));
    }
    top.push(Span::styled(DEVICE_BOX_TOP_RIGHT, border));
    let mut lines = vec![Line::from(top)];
    lines.extend(rows.into_iter().map(|row| {
        let pad = " ".repeat(inner.saturating_sub(cols(&row)));
        Line::from(vec![
            Span::raw(MODEL_INDENT),
            Span::styled(format!("{DEVICE_BOX_VERTICAL} "), border),
            Span::styled(row, style),
            Span::raw(pad),
            Span::styled(format!(" {DEVICE_BOX_VERTICAL}"), border),
        ])
    }));
    lines.push(Line::from(vec![
        Span::raw(MODEL_INDENT),
        Span::styled(DEVICE_BOX_BOTTOM_LEFT, border),
        bar(between),
        Span::styled(DEVICE_BOX_BOTTOM_RIGHT, border),
    ]));
    lines
}

/// [`model_wrapped_rows`] for a text in more than one style: its styled
/// `runs`, wrapped as the one text they make.
pub(super) fn model_styled_rows(runs: &[(String, Style)], width: u16) -> Vec<Line<'static>> {
    let room = (width as usize).saturating_sub(cols(MODEL_INDENT)).max(1) as u16;
    super::inline::wrap_inline(runs, room)
        .into_iter()
        .map(inset_row)
        .collect()
}

/// [`model_wrapped_rows`] with every bare URL in `text` made **clickable**
/// (`docs/rendering/links.md`).
///
/// The link is stamped on the *unwrapped* text and the wrap carries it, which
/// is the whole point of the carrier: a URL wider than the row hard-breaks
/// across display rows, and a terminal's own detection only ever sees row
/// text — so a per-row pass would leave the second fragment opening a
/// truncated target, which is precisely the bug `links` exists to fix.
///
/// The caller's colour is **kept**, with only an underline added, rather than
/// taking the chat link dress: these pages colour their URL on purpose (the
/// device page dims it so the code box stays what the eye lands on —
/// `docs/providers/copilot.md`), and the underline alone already says "clickable".
pub(super) fn model_linked_rows(text: &str, color: Color, width: u16) -> Vec<Line<'static>> {
    let base = Style::new().fg(color);
    text.split('\n')
        .flat_map(|part| model_styled_rows(&linked_segments(part, base), width))
        .collect()
}

/// [`model_linked_rows`] for a text that **is** one URL — the `/mcp` sign-in
/// page's authorize URL (`docs/extensions/mcp.md`): the same dress, the caller's colour
/// underlined, but the target is the whole text **verbatim**
/// ([`whole_url_run`]). The page shows one thing, the URL `c` copies and the
/// browser was handed, so a click must open exactly that — where prose
/// detection would give a closing `.` or an unbalanced `)` back to a
/// sentence that isn't there. Any other text is linked the prose way.
pub(super) fn model_url_rows(text: &str, color: Color, width: u16) -> Vec<Line<'static>> {
    let Some(run) = whole_url_run(text, Style::new().fg(color)) else {
        return model_linked_rows(text, color, width);
    };
    model_styled_rows(&[run], width)
}

/// One wrapped row of spans behind the pages' `MODEL_INDENT` inset.
fn inset_row(spans: Vec<Span<'static>>) -> Line<'static> {
    let mut row = Vec::with_capacity(spans.len() + 1);
    row.push(Span::raw(MODEL_INDENT));
    row.extend(spans);
    Line::from(row)
}

/// A text that is, whole, one URL ([`links::is_whole_url`]) as the one
/// styled run that links it: underlined over `base` and carrying the whole
/// text as its target, which the wrap then carries onto every fragment —
/// `None` for anything else. The shared piece of [`model_url_rows`] and of
/// the `/mcp` server page's `URL:` row, which wraps under its label.
///
/// [`links::is_whole_url`]: crate::links::is_whole_url
pub(super) fn whole_url_run(text: &str, base: Style) -> Option<(String, Style)> {
    crate::links::is_whole_url(text).then(|| {
        let dress = base.add_modifier(Modifier::UNDERLINED);
        (text.to_string(), crate::links::linked(dress, text))
    })
}

/// One line split into styled runs: the prose under `base`, each bare URL
/// underlined and carrying itself as its link target.
pub(super) fn linked_segments(line: &str, base: Style) -> Vec<(String, Style)> {
    let mut out: Vec<(String, Style)> = Vec::new();
    let mut at = 0;
    for range in crate::links::find_urls(line) {
        if range.start > at {
            out.push((line[at..range.start].to_string(), base));
        }
        let url = &line[range.clone()];
        let dress = base.add_modifier(Modifier::UNDERLINED);
        out.push((url.to_string(), crate::links::linked(dress, url)));
        at = range.end;
    }
    if at < line.len() || out.is_empty() {
        out.push((line[at..].to_string(), base));
    }
    out
}

/// Size both columns from just the visible rows so a long id elsewhere in
/// the catalog cannot push the tags away. The id gets at least half the
/// space when both are long. Reserve the check even when it is off screen.
struct ModelColumns {
    id: usize,
    gap: usize,
    provider: usize,
}

impl ModelColumns {
    fn new(visible: &[&ModelEntry], width: u16) -> Self {
        let mut id = 0;
        let mut provider = 0;
        for entry in visible {
            id = id.max(cols(&entry.id));
            provider = provider.max(cols(&entry.provider));
        }
        let room = usize::from(width).saturating_sub(row_head_cols() + cols(MODEL_ACTIVE_MARK));
        let inner = room.saturating_sub(cols(MODEL_PROVIDER_OPEN) + cols(MODEL_PROVIDER_CLOSE));
        // Give up padding before cutting a variant suffix or provider.
        let gap = inner
            .saturating_sub(id + provider)
            .clamp(1, MODEL_PROVIDER_GAP);
        let available = inner.saturating_sub(gap);
        let cap = (available / 2).max(available.saturating_sub(id));
        // A tag containing only an ellipsis cannot identify a provider.
        if provider == 0 || (cap < provider && cap <= cols(STATUS_ELLIPSIS)) {
            return Self {
                id: room,
                gap: 0,
                provider: 0,
            };
        }
        let provider = provider.min(cap);
        Self {
            id: id.min(available - provider),
            gap,
            provider,
        }
    }

    fn row(&self, entry: &ModelEntry, selected: bool, active: bool) -> Line<'static> {
        let id = ellipsize_middle(&entry.id, self.id);
        let mut spans = marked_row_head(&id, selected);
        if self.provider > 0 {
            let pad = self.id.saturating_sub(cols(&id)) + self.gap;
            let provider =
                ModelPicker::provider_label(&ellipsize_middle(&entry.provider, self.provider));
            spans.push(Span::raw(" ".repeat(pad)));
            spans.push(Span::styled(
                format!("{MODEL_PROVIDER_OPEN}{provider}{MODEL_PROVIDER_CLOSE}"),
                Style::new().fg(model_meta_color()),
            ));
        }
        if active {
            spans.push(Span::styled(
                MODEL_ACTIVE_MARK,
                Style::new().fg(model_active_color()),
            ));
        }
        Line::from(spans)
    }
}

/// A fact and its separator either fit together or disappear together.
fn append_fact(line: &mut Line<'static>, fact: &str, width: u16) {
    if spans_cols(&line.spans) + cols(FOOTER_SEPARATOR) + cols(fact) <= usize::from(width) {
        line.push_span(Span::styled(
            format!("{FOOTER_SEPARATOR}{fact}"),
            Style::new().fg(model_meta_color()),
        ));
    }
}

/// Keep one detail row at every selection. An unreported capability says
/// nothing about support, especially on an id-only OpenAI-style listing.
fn model_detail(entry: &ModelEntry, width: u16) -> Line<'static> {
    let mut line = inset_placeholder_row(
        MODEL_DETAIL_INDENT,
        &entry.display_name,
        model_id_color(),
        width,
    );
    if let Some(context) = entry.context.filter(|&n| n > 0) {
        let size = format_token_count(usize::try_from(context).unwrap_or(usize::MAX));
        append_fact(&mut line, &format!("{size}{MODEL_CONTEXT_SUFFIX}"), width);
    }
    if entry.reasoning.is_some() {
        append_fact(&mut line, MODEL_REASONING, width);
    }
    if let Some(images) = entry.vision {
        append_fact(
            &mut line,
            if images {
                MODEL_IMAGES
            } else {
                MODEL_NO_IMAGES
            },
            width,
        );
    }
    if entry
        .service_tiers
        .iter()
        .any(crate::llm::ServiceTier::is_fast)
    {
        append_fact(&mut line, MODEL_FAST, width);
    }
    if let Some(reasoning) = &entry.reasoning
        && reasoning.can_persist == Some(true)
    {
        append_fact(&mut line, MODEL_PERSISTENT, width);
    }
    line
}

/// Status beside the count (or the no-match message). Keep work in progress
/// visible in preference to the age on a narrow terminal.
fn with_progress(mut line: Line<'static>, picker: &ModelPicker, width: u16) -> Line<'static> {
    let progress = if picker.loading() {
        Some(MODEL_LOADING_MORE)
    } else if picker.refreshing() {
        Some(MODEL_REFRESHING)
    } else {
        None
    };
    if let Some(age) = shown_age(picker) {
        let reserved = progress.map_or(0, |text| cols(FOOTER_SEPARATOR) + cols(text));
        let room = usize::from(width).saturating_sub(reserved);
        append_fact(
            &mut line,
            &format!("{MODEL_UPDATED}{}", age_text(age)),
            room as u16,
        );
    }
    if let Some(text) = progress {
        append_fact(&mut line, text, width);
    }
    clamp_spans(line.spans, usize::from(width))
}

fn shown_age(picker: &ModelPicker) -> Option<i64> {
    list_age(picker).filter(|age| *age >= MODEL_AGE_SHOWN_SECS)
}

/// Mirror the picker's key handler. No Enter on an empty list, no Ctrl+R
/// during a fetch, and Esc clears the query before it closes the page.
fn model_hint(picker: &ModelPicker, count: usize, width: u16) -> Line<'static> {
    let mut clauses = Vec::with_capacity(4);
    if count > 1 {
        clauses.push(MODEL_MOVE_HINT);
    }
    if count > 0 {
        clauses.push(MODEL_SELECT_HINT);
    }
    if !picker.fetching() {
        match picker.status {
            ModelLoad::Error(_) => clauses.push(MODEL_RETRY_HINT),
            ModelLoad::Ready
                if shown_age(picker).is_some() || failures(picker).next().is_some() =>
            {
                clauses.push(MODEL_REFRESH_HINT);
            }
            _ => {}
        }
    }
    let escape = if picker.query.is_empty() {
        MODEL_CLOSE_HINT
    } else {
        MODEL_CLEAR_HINT
    };
    if cols(MODEL_INDENT) + cols(escape.0) > usize::from(width) {
        return model_placeholder_row(SKILLS_HINT_ESC, model_meta_color(), width);
    }
    clauses.push(escape);
    fitted_hint(&clauses, width)
}

/// With no matching entry the placeholder takes the list's place. A partial
/// response cannot prove that a search has no matches.
fn model_placeholder(picker: &ModelPicker, width: u16) -> Vec<Line<'static>> {
    match &picker.status {
        ModelLoad::Error(msg) => {
            if failures(picker).next().is_none() {
                model_wrapped_rows(&format!("{MODEL_ERROR_PREFIX}{msg}"), error_color(), width)
            } else {
                failures(picker)
                    .flat_map(|(list, error)| {
                        model_wrapped_rows(&format!("{}: {error}", list.name), error_color(), width)
                    })
                    .collect()
            }
        }
        ModelLoad::NeedsLogin => {
            model_wrapped_rows(MODEL_LOGIN_HINT, model_selected_color(), width)
        }
        ModelLoad::Ready if !picker.fetching() => {
            let text = if picker.models.is_empty() {
                MODEL_NONE
            } else {
                MODEL_NO_MATCH
            };
            let line = model_placeholder_row(text, model_meta_color(), width);
            let mut rows = vec![with_progress(line, picker, width)];
            rows.extend(model_error_lines(picker, width));
            rows
        }
        ModelLoad::Loading | ModelLoad::Ready => {
            vec![model_placeholder_row(
                MODEL_LOADING,
                model_meta_color(),
                width,
            )]
        }
    }
}

/// How old the oldest list on screen is, in seconds of the injected clock —
/// `None` while no list is dated, and for a date no age can be counted from:
/// a hand-edited cache can date a list anywhere an i64 reaches, and an age
/// that cannot be told is not shown.
fn list_age(picker: &ModelPicker) -> Option<i64> {
    picker.listed_at().and_then(|at| picker.now.checked_sub(at))
}

/// How long until the page's age note reads differently with the clock
/// alone — the second the oldest list on screen is old enough to date
/// ([`MODEL_AGE_SHOWN_SECS`]), then each turn of its [`age_text`] — or `None`
/// while no list is dated, the frame the draw tick books for an open picker
/// (`docs/performance/idle-cpu.md`). The clock counts whole seconds, so a
/// frame booked this long after a draw lands in the second the note changes,
/// never short of it; and it is at most a day out, the age's largest unit,
/// however far ahead of the clock a list is dated.
pub(super) fn model_age_change_in(picker: &ModelPicker) -> Option<Duration> {
    let age = list_age(picker)?;
    let next = if age < MODEL_AGE_SHOWN_SECS {
        MODEL_AGE_SHOWN_SECS.saturating_sub(age)
    } else {
        age_text_change_in(age)
    };
    Some(Duration::from_secs(next.clamp(1, 86_400).unsigned_abs()))
}

/// Seconds until [`age_text`] of `seconds` next reads differently: the
/// moment `just now` turns `1m ago`, then the turn of the unit it counts in.
fn age_text_change_in(seconds: i64) -> i64 {
    match seconds {
        s if s < 60 => 60_i64.saturating_sub(s),
        s if s < 3_600 => 60 - s % 60,
        s if s < 86_400 => 3_600 - s % 3_600,
        s => 86_400 - s % 86_400,
    }
}

/// Every provider whose fetch failed, with why.
fn failures(picker: &ModelPicker) -> impl Iterator<Item = (&ProviderList, &str)> {
    picker
        .lists
        .iter()
        .filter_map(|list| list.error.as_deref().map(|error| (list, error)))
}

/// Show each failure once, with the reason right beside its status. Only
/// the status takes the failure colour. A failed refresh leaves usable
/// models on screen and takes the same amber as the usage page.
fn model_error_lines(picker: &ModelPicker, width: u16) -> Vec<Line<'static>> {
    let room = width
        .saturating_sub(cols(MODEL_DETAIL_INDENT) as u16)
        .max(1);
    let limit = usize::from(MODEL_ERROR_MAX_ROWS);
    let dim = Style::new().fg(model_meta_color());
    let mut rows: Vec<_> = failures(picker)
        .flat_map(|(list, error)| {
            let (status, color) = if list.listed_at.is_some() {
                (MODEL_NOT_REFRESHED, model_stale_color())
            } else {
                (MODEL_UNAVAILABLE, error_color())
            };
            let parts = [
                (format!("{} {status}", list.name), Style::new().fg(color)),
                (format!("{MODEL_FAILURE_SEP}{error}"), dim),
            ];
            super::inline::wrap_inline(&parts, room)
        })
        .take(limit + 1)
        .map(|spans| {
            let mut line = Line::from(MODEL_DETAIL_INDENT);
            line.extend(spans);
            line
        })
        .collect();
    if rows.len() > limit {
        rows.truncate(limit);
        if let Some(mut last) = rows.pop() {
            last.push_span(Span::styled(STATUS_ELLIPSIS, dim));
            rows.push(clamp_spans(last.spans, usize::from(width)));
        }
    }
    rows
}

/// The row of a framed page's `lines` carrying the `❯` prompt — `/login`'s
/// list filter or key field, the `/skills` search line — and `None` on a page
/// that has none (the `/login` sign-in page, which is a wait rather than a
/// field).
///
/// **Found, not counted.** `/login`'s key field used to sit on a constant
/// row, which stopped being true the moment the provider's description block
/// moved in above it — that block is as tall as the terminal is narrow — and
/// the `/skills` search line sits under a session-off note that wraps the
/// same way. Reading the row back out of the very page the paint builds is
/// `menu_marker_seat`'s rule, and it cannot drift from what is on screen.
pub(super) fn view_prompt_row(lines: &[Line<'static>]) -> Option<u16> {
    view_row_of(lines, MODEL_PROMPT)
}

/// The row of a framed page's `lines` carrying a span that reads exactly
/// `prompt` — [`view_prompt_row`] for a field whose prompt is not the `❯`,
/// like the `/mcp` auth page's `URL >`. `None` on a page without one.
pub(super) fn view_row_of(lines: &[Line<'static>], prompt: &str) -> Option<u16> {
    lines
        .iter()
        .position(|line| line.spans.iter().any(|s| s.content == prompt))
        .and_then(|row| u16::try_from(row).ok())
}

/// A full-width `─` rule in the box's border colour (the picker's top/bottom
/// frame, matching the input box's rules).
pub(super) fn model_rule(width: u16) -> Line<'static> {
    Line::from(Span::styled(
        VIEW_RULE.repeat(width as usize),
        Style::new().fg(border_color()),
    ))
}

/// Build the same page for measurement, paint and caret placement. Filter
/// once, even when the terminal needs several attempts at the compact page.
/// The full page gives up one result at a time down to three before the
/// counter and details yield to the family's compact picker.
pub(super) fn model_view_lines(
    picker: &ModelPicker,
    width: u16,
    height: u16,
) -> Vec<Line<'static>> {
    let header = picker_header(MODEL_TITLE, MODEL_SUBTITLE, width);
    let search = search_field(&picker.query, MODEL_SEARCH_PLACEHOLDER, width);
    let matches = if picker.status == ModelLoad::Ready {
        picker.matches()
    } else {
        Vec::new()
    };
    let hint = model_hint(picker, matches.len(), width);
    let tail = std::slice::from_ref(&hint);
    let page = |mut body: Vec<Line<'static>>| {
        body.push(Line::default());
        body.push(hint.clone());
        picker_page(&header, &search, body, width)
    };
    if matches.is_empty() {
        let block = model_placeholder(picker, width);
        let whole = || {
            let mut body = vec![Line::default()];
            body.extend(block.iter().cloned());
            page(body)
        };
        let compact = || {
            compact_page(
                height,
                &search,
                &|max| placeholder_window(&block, max),
                tail,
                width,
            )
        };
        return first_page_that_fits(height, &[&whole, &compact]);
    }

    let selected = picker.selected.min(matches.len() - 1);
    let window = |max| {
        let (above, range, below) = list_window(matches.len(), selected, max);
        let visible = &matches[range.clone()];
        let columns = ModelColumns::new(visible, width);
        let rows = visible
            .iter()
            .zip(range)
            .map(|(m, i)| columns.row(m, i == selected, picker.is_active(m)))
            .collect();
        (above, rows, below)
    };
    let whole = || {
        // Measure the actual header and wrapped diagnostics before choosing
        // a window. Leave a gap after the search, just above the list.
        let counter = list_counter_line(selected, matches.len());
        let mut body = vec![
            Line::default(),
            with_progress(counter, picker, width),
            Line::default(),
            model_detail(matches[selected], width),
        ];
        body.extend(model_error_lines(picker, width));
        let mut lines = page(body);
        let room = usize::from(height).saturating_sub(lines.len());
        let max = room.clamp(
            usize::from(COMPACT_LIST_ROWS),
            usize::from(MODEL_MENU_MAX_ROWS),
        );
        let (_, rows, _) = window(max);
        // The window starts after the search field and its gap.
        let at = usize::from(view_prompt_row(&lines).expect("picker has a search field")) + 2;
        lines.splice(at..at, rows);
        lines
    };
    let with_header = || compact_page_with_header(&header, &search, &window, tail, width);
    let compact = || compact_page(height, &search, &window, tail, width);
    first_page_that_fits(height, &[&whole, &with_header, &compact])
}

/// Render the **inline** `/model` picker into the live region, in place of the
/// composer. The page is built for the area's height — the whole list, the
/// compact page, or that page's rungs down to the search line — so it always
/// fits and nothing flows (`docs/architecture/view-flow.md`). Pure — `render_live` paints
/// this. See `docs/llm/llm.md`.
pub fn render_model_picker(area: Rect, buf: &mut Buffer, picker: &ModelPicker) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        model_view_lines(picker, area.width, area.height),
    );
}
