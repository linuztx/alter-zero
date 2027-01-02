//! The inline `AskUserQuestion` modal: the chip strip of question tabs, the
//! numbered options, the side-by-side preview panel, and the Submit review
//! page. See `docs/tools/ask.md`.
//!
//! The permission prompt's sibling ([`super::permission_view`]): one builder
//! ([`ask_build`]) produces every row **and** the hardware cursor's seat, and
//! [`ask_height`] reserves those rows clamped to the terminal, so the
//! reserved height, the painted rows, and the cursor can never drift apart.
//! On a terminal too short for the whole page the builder sheds what the
//! choice doesn't need first — the descriptions, then the rows outside a
//! window around the selection, then the chip strip — and only a page
//! taller than even that paints bottom-anchored and flows its skipped top
//! into real scrollback like every framed view (`docs/architecture/view-flow.md`).
//!
//! What an MCP server asks is drawn from the same pieces
//! ([`super::elicit_view`]): the chip strip, the numbered rows and their
//! window, the entry field and the review.

use std::collections::BTreeSet;
use std::ops::Range;

use crate::app::{AskAnswerState, AskInput, AskPrompt, AskRow, ask_row_number, ask_rows};
use crate::ask::AskQuestion;
use crate::llm::classifier::CONTEXT_ANSWERED_MAX_CHARS;

use super::layout::{FieldRows, field_rows, text_field_width};
use super::model_view::{chip, list_window};
use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize, spans_cols, wrap_output};
use super::*;

/// A full-width rule in the input box's border colour — the modal's frame
/// (the permission prompt's).
pub(super) fn rule(width: u16) -> Line<'static> {
    Line::from(Span::styled(
        PERMISSION_RULE.repeat(width as usize),
        Style::new().fg(border_color()),
    ))
}

/// The closing rule: plain, or — while the idle clock runs — carrying the
/// countdown right-aligned as a lit chip with one bare rule cell after it
/// (`── Timeout: 9:41 ─`, `docs/tools/ask.md`), the agent session view's label
/// dress: the theme's accent under its on-accent ink, the padding inside the
/// fill. The count rounds **up** to the whole second, so a fresh clock reads
/// `10:00` and the last second `0:01` rather than `0:00` over a question that
/// is still open; in its last minute the chip lights the caution amber. Too
/// narrow to keep [`ASK_TIMEOUT_MIN_LEAD`] rule cells in front of it, the
/// rule stays plain — the clock still runs, and the resolved cell says what
/// happened.
fn closing_rule(width: u16, remaining: Option<std::time::Duration>) -> Line<'static> {
    let Some(left) = remaining else {
        return rule(width);
    };
    let secs = u64::try_from(left.as_millis().div_ceil(1000)).unwrap_or(u64::MAX);
    let count = super::login_view::countdown(std::time::Duration::from_secs(secs));
    let label = format!(" {ASK_TIMEOUT_PREFIX}{count} ");
    let Some(lead) = (width as usize)
        .checked_sub(cols(&label) + 1)
        .filter(|lead| *lead >= ASK_TIMEOUT_MIN_LEAD)
    else {
        return rule(width);
    };
    let ground = if secs < ASK_TIMEOUT_WARN.as_secs() {
        ask_timeout_warn_bg()
    } else {
        ask_timeout_bg()
    };
    let border = Style::new().fg(border_color());
    Line::from(vec![
        Span::styled(PERMISSION_RULE.repeat(lead), border),
        Span::styled(label, Style::new().fg(ask_timeout_fg()).bg(ground)),
        Span::styled(PERMISSION_RULE, border),
    ])
}

/// A one-space-inset row of plain `text`, wrapped to the width.
pub(super) fn text_rows(text: &str, color: Color, width: u16) -> Vec<Line<'static>> {
    let room = (width as usize).saturating_sub(cols(ASK_INDENT)).max(1);
    wrap_output(text, room as u16)
        .into_iter()
        .map(|row| {
            Line::from(vec![
                Span::raw(ASK_INDENT),
                Span::styled(row, Style::new().fg(color)),
            ])
        })
        .collect()
}

/// The hint row under the body — `{key}{label}` pairs joined by ` · `, keys in
/// the accent colour (the permission prompt's shape).
pub(super) fn hint_row(pairs: &[(&str, &str)]) -> Line<'static> {
    let mut spans = vec![Span::raw(ASK_INDENT)];
    for (i, (key, label)) in pairs.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(
                PERMISSION_HINT_SEPARATOR,
                Style::new().fg(permission_hint_text_color()),
            ));
        }
        spans.push(Span::styled(
            (*key).to_string(),
            Style::new().fg(permission_hint_key_color()),
        ));
        spans.push(Span::styled(
            (*label).to_string(),
            Style::new().fg(permission_hint_text_color()),
        ));
    }
    Line::from(spans)
}

/// The questions' tabs for [`chip_strip`]: each one's header and whether it is
/// answered. An empty header falls back to `Question N`.
fn question_tabs(prompt: &AskPrompt) -> Vec<(String, bool)> {
    let questions = prompt.request.questions.iter().zip(&prompt.answers);
    questions
        .enumerate()
        .map(|(i, (question, state))| {
            let header = Some(question.header.trim())
                .filter(|h| !h.is_empty())
                .map_or_else(|| format!("Question {}", i + 1), str::to_string);
            (header, state.answered())
        })
        .collect()
}

/// The chip strip: `←  ☒ Coffee style  ☒ Demo topics  ✔ Submit  →`, the
/// `current` chip lit on the cyan selection background (the user-requested
/// highlight), answered tabs checked `☒`, unanswered `☐`, the Submit tab
/// after the last of them `✔`. Without one (`submit`) a lone question shows
/// just its own chip, no arrows. Where not all of it fits, a `…` takes the
/// arrow's place at an end that has chips left out, those before the current
/// one going first, so it is always there to see, and whole.
pub(super) fn chip_strip(
    tabs: &[(String, bool)],
    submit: bool,
    current: usize,
    width: u16,
) -> Line<'static> {
    let dim = Style::new().fg(ask_chip_color());
    let mut chips: Vec<Span<'static>> = tabs
        .iter()
        .enumerate()
        .map(|(i, (header, answered))| {
            let mark = if *answered {
                ASK_CHIP_ANSWERED
            } else {
                ASK_CHIP_UNANSWERED
            };
            chip(&format!("{mark} {header}"), current == i)
        })
        .collect();
    if submit {
        let label = format!("{ASK_CHIP_SUBMIT} Submit");
        chips.push(chip(&label, current == tabs.len()));
    }
    let end = chips.len().saturating_sub(1);
    // The strip with the chips from `first` to `last` on it.
    let strip = |first: usize, last: usize| {
        let tip = |cut: bool, arrow: &'static str| {
            let mark = if cut { TOOL_HEADER_ELLIPSIS } else { arrow };
            (cut || submit).then(|| Span::styled(mark, dim))
        };
        let mut parts: Vec<Span<'static>> = Vec::new();
        parts.extend(tip(first > 0, ASK_ARROW_LEFT));
        parts.extend(chips.get(first..=last).unwrap_or_default().iter().cloned());
        parts.extend(tip(last < end, ASK_ARROW_RIGHT));
        let mut spans = vec![Span::raw(ASK_INDENT)];
        for (i, part) in parts.into_iter().enumerate() {
            if i > 0 {
                spans.push(Span::raw(ASK_CHIP_GAP));
            }
            spans.push(part);
        }
        spans
    };
    let fits = |first: usize, last: usize| spans_cols(&strip(first, last)) <= usize::from(width);
    let last = |first: usize| (current..=end).rev().find(|last| fits(first, *last));
    let (first, last) = (0..=current)
        .find_map(|first| Some((first, last(first)?)))
        .unwrap_or((current, current));
    // One row, however narrow the terminal.
    clamp_spans(strip(first, last), usize::from(width))
}

/// The ink of a row's marker, number and label.
pub(super) fn row_style(selected: bool) -> Style {
    if selected {
        Style::new().fg(permission_selected_color())
    } else {
        Style::default()
    }
}

/// The row prefix columns: the inset + the `❯ ` marker slot + the `N. `
/// number slot (three columns wide so single digits line up).
pub(super) fn row_prefix(selected: bool, number: Option<usize>) -> Vec<Span<'static>> {
    let number = match number {
        Some(n) => format!("{n}. "),
        None => "   ".to_string(),
    };
    let mut spans = marker_prefix(selected);
    spans.push(Span::styled(number, row_style(selected)));
    spans
}

/// [`row_prefix`] on a page none of whose rows has a number.
pub(super) fn marker_prefix(selected: bool) -> Vec<Span<'static>> {
    let marker = if selected {
        PERMISSION_MARKER.to_string()
    } else {
        " ".repeat(cols(PERMISSION_MARKER))
    };
    vec![
        Span::raw(ASK_INDENT),
        Span::styled(marker, row_style(selected)),
    ]
}

/// A row that is all label, behind its `prefix`.
pub(super) fn label_row(
    mut prefix: Vec<Span<'static>>,
    label: &str,
    selected: bool,
) -> Line<'static> {
    prefix.push(Span::styled(label.to_string(), row_style(selected)));
    Line::from(prefix)
}

/// The columns a row's content starts at — what the description rows and the
/// cursor seat align under.
pub(super) fn content_col() -> usize {
    cols(ASK_INDENT) + cols(PERMISSION_MARKER) + cols("1. ")
}

/// The columns an option's label and description start at: past the checkbox
/// where any number may be picked (`multi`).
fn label_col(multi: bool) -> usize {
    let checkbox = if multi { cols(ASK_CHECKED) } else { 0 };
    content_col() + checkbox
}

/// One option's rows in a column `width` wide: the `❯ N. ` lead, the checkbox
/// where any number may be picked (`multi`), the label, and otherwise the `✔`
/// on the recorded answer. The label is wrapped, never cut, as picking it says
/// all of it; the `✔` has its room kept, so that picking moves nothing.
pub(super) fn option_rows(
    multi: bool,
    label: &str,
    number: Option<usize>,
    picked: bool,
    selected: bool,
    width: usize,
) -> Vec<Vec<Span<'static>>> {
    let style = row_style(selected);
    let mark_room = if multi { 0 } else { cols(ASK_PICKED_MARK) };
    let room = width.saturating_sub(label_col(multi) + mark_room).max(1);
    let mut lead = row_prefix(selected, number);
    if multi {
        let (mark, mark_style) = if picked {
            (ASK_CHECKED, Style::new().fg(ask_picked_color()))
        } else {
            (ASK_UNCHECKED, style)
        };
        lead.push(Span::styled(mark.to_string(), mark_style));
    }
    let label = wrap_output(label, u16::try_from(room).unwrap_or(u16::MAX));
    let mut rows: Vec<Vec<Span<'static>>> = Vec::with_capacity(label.len());
    for text in label {
        let mut spans = if rows.is_empty() {
            std::mem::take(&mut lead)
        } else {
            vec![Span::raw(" ".repeat(label_col(multi)))]
        };
        spans.push(Span::styled(text, style));
        rows.push(spans);
    }
    if !multi
        && picked
        && let Some(last) = rows.last_mut()
    {
        last.push(Span::styled(
            ASK_PICKED_MARK.to_string(),
            Style::new().fg(ask_picked_color()),
        ));
    }
    rows
}

/// What the modal builds: every row of the region; the live entry field, when
/// there is one; and the highlighted `❯` row's index (`marker`), the hidden
/// cursor's resting seat.
#[derive(Default)]
pub(super) struct AskBuild {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) entry: Option<Entry>,
    pub(super) marker: Option<usize>,
    /// The row the question is read from: all of it, or as much of a long one
    /// as its answer is shown with ([`question_read_from`]).
    pub(super) question: usize,
    /// The rows each option's label is on, but for those a window leaves out.
    pub(super) options: Vec<(usize, Range<usize>)>,
}

impl AskBuild {
    /// The hardware cursor's `(x, y)` in a region of `width` by `height`: the
    /// live field's caret, else the highlighted row's label. `None` when
    /// neither is on it.
    pub(super) fn seat(&self, width: u16, height: u16) -> Option<(u16, u16)> {
        let marker_col = cols(ASK_INDENT) + cols(PERMISSION_MARKER);
        let caret = self.entry.map(|entry| entry.caret);
        let (row, col) = caret.or(self.marker.map(|row| (row, marker_col)))?;
        // The paint bottom-anchors the page (`docs/architecture/view-flow.md`), so the
        // seat shifts by the same skipped top — and a seat inside the skip (a
        // row that flowed into scrollback) has no on-screen row.
        let dropped = super::view_flow::view_body_skip(self.lines.len(), height.max(1));
        let row = row.checked_sub(dropped)?;
        Some((
            col.min(usize::from(width.saturating_sub(1))) as u16,
            row.min(usize::from(height.saturating_sub(1))) as u16,
        ))
    }
}

/// The live entry field (the Other row, the notes line) inside the rows it
/// was built among: its caret's `(row, col)` there, and how many of them it
/// takes.
#[derive(Clone, Copy)]
pub(super) struct Entry {
    pub(super) caret: (usize, usize),
    pub(super) rows: usize,
}

impl Entry {
    /// The same field once `rows` rows stand above the ones it was built in.
    pub(super) fn below(self, rows: usize) -> Self {
        let (row, col) = self.caret;
        Self {
            caret: (rows + row, col),
            ..self
        }
    }
}

/// How a question page lays out its options' descriptions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Descriptions {
    /// Wrapped whole — the whole page's layout.
    Wrapped,
    /// Cut to one `…`-ended row each, so the page is one height whatever
    /// the descriptions say.
    OneRow,
    /// Left out.
    Hidden,
}

/// What a page keeps — one rung of the ladder a terminal too short for the
/// whole page walks down (`docs/architecture/view-flow.md` *A page that sheds rows before
/// it flows*, `docs/tools/ask.md`).
#[derive(Clone, Copy, Debug)]
struct Fit {
    /// Whether the chip strip of question tabs shows.
    chips: bool,
    /// The plain layout's descriptions.
    descriptions: Descriptions,
    /// The plain layout's window: at most this many rows between the ↑/↓
    /// overflow slots, or every row.
    window: Option<u16>,
    /// The side-by-side layout's dim `Notes: press n to add notes` line —
    /// typed notes and the live field show whatever this says.
    notes_hint: bool,
    /// Whether the side-by-side layout's panel is cut to the option
    /// column's height.
    panel_capped: bool,
    /// The most rows the live entry field (the Other row, the notes line)
    /// takes before it scrolls the text in it.
    entry: usize,
}

impl Fit {
    /// The whole page.
    const WHOLE: Self = Self {
        chips: true,
        descriptions: Descriptions::Wrapped,
        window: None,
        notes_hint: true,
        panel_capped: false,
        entry: usize::MAX,
    };
}

/// A plain question page's rungs: the descriptions cut to one row, then
/// left out; then the rows windowed around the selection — the compact
/// pages' window — and last the chip strip. codex's order: what the choice
/// doesn't need yields first, the tabs and at least one row stay longest.
const LIST_FITS: [Fit; 5] = [
    Fit::WHOLE,
    Fit {
        descriptions: Descriptions::OneRow,
        ..Fit::WHOLE
    },
    Fit {
        descriptions: Descriptions::Hidden,
        ..Fit::WHOLE
    },
    Fit {
        descriptions: Descriptions::Hidden,
        window: Some(COMPACT_LIST_ROWS),
        ..Fit::WHOLE
    },
    Fit {
        chips: false,
        descriptions: Descriptions::Hidden,
        window: Some(COMPACT_LIST_ROWS),
        ..Fit::WHOLE
    },
];

/// A side-by-side question page's rungs: the dim notes line first (the hint
/// still offers `n`), then the panel cut to the option column, then the
/// chip strip. The options are at most a handful of rows, so they never
/// window here.
const PREVIEW_FITS: [Fit; 4] = [
    Fit::WHOLE,
    Fit {
        notes_hint: false,
        ..Fit::WHOLE
    },
    Fit {
        notes_hint: false,
        panel_capped: true,
        ..Fit::WHOLE
    },
    Fit {
        chips: false,
        notes_hint: false,
        panel_capped: true,
        ..Fit::WHOLE
    },
];

/// Build the modal at `width` — the first rung of its page's ladder whose
/// rows fit `height` ([`LIST_FITS`], [`PREVIEW_FITS`]; the review page has
/// only the whole page, its choices already at the bottom where the anchor
/// keeps them), else the last rung, its live entry field cut to the rows the
/// rest leaves it and scrolling, which the paint bottom-anchors if it still
/// doesn't fit. `height` is the terminal's, or the region already reserved
/// for the modal, which builds the same page. Pure and total — an app without
/// an open modal builds empty.
fn ask_build(app: &App, width: u16, height: u16) -> AskBuild {
    let Some(prompt) = app.ask() else {
        return AskBuild::default();
    };
    let fits: &[Fit] = if prompt.on_submit_tab() {
        &[Fit::WHOLE]
    } else if prompt
        .current_question()
        .is_some_and(AskQuestion::has_previews)
    {
        &PREVIEW_FITS
    } else {
        &LIST_FITS
    };
    let rows = usize::from(height);
    let mut build = AskBuild::default();
    for fit in fits {
        build = ask_page(app, prompt, width, *fit);
        if build.lines.len() <= rows {
            break;
        }
    }
    if let (Some(smallest), Some(entry), true) =
        (fits.last(), build.entry, build.lines.len() > rows)
    {
        let over = build.lines.len() - rows;
        let fit = Fit {
            entry: entry.rows.saturating_sub(over).max(1),
            ..*smallest
        };
        build = ask_page(app, prompt, width, fit);
    }
    // Enter does nothing on a choice that isn't all there, so the hint says
    // what would change that.
    if let Some(question) = prompt.current_question()
        && let Some(AskRow::Option(at)) = ask_rows(question).get(prompt.row)
        && !prompt.answers[prompt.tab].selected.contains(at)
        && build.unread(question, height).contains(at)
        && let Some(hint) = build.lines.iter_mut().nth_back(1)
    {
        *hint = hint_row(&[("", ASK_UNREAD_HINT), ("Esc", " to cancel")]);
    }
    build
}

impl AskBuild {
    /// The options of `question` a region of `height` rows doesn't show whole,
    /// or shows without the question. The paint keeps the page's end
    /// ([`render_ask`]), so what is missing is its top.
    fn unread(&self, question: &AskQuestion, height: u16) -> BTreeSet<usize> {
        let top = super::view_flow::view_body_skip(self.lines.len(), height.max(1));
        let mut unread: BTreeSet<usize> = (0..question.options.len()).collect();
        if self.question >= top {
            for (option, rows) in &self.options {
                if rows.start >= top {
                    unread.remove(option);
                }
            }
        }
        unread
    }
}

/// One page of the modal at `width`, keeping what `fit` keeps: rule → chip
/// strip → the current page → hints → rule, with no blank row hugging
/// either rule (`docs/architecture/view-flow.md` *The frame hugs its content*).
fn ask_page(app: &App, prompt: &AskPrompt, width: u16, fit: Fit) -> AskBuild {
    let mut lines = vec![rule(width)];
    if fit.chips {
        lines.push(chip_strip(
            &question_tabs(prompt),
            prompt.has_submit_tab(),
            prompt.tab,
            width,
        ));
        lines.push(Line::default());
    }
    let mut entry = None;
    let mut marker = None;
    let mut options = Vec::new();
    let mut read_from = lines.len();
    if prompt.on_submit_tab() {
        build_review_page(prompt, width, &mut lines, &mut marker);
        lines.push(Line::default());
    } else if let Some(question) = prompt.current_question() {
        let rows = text_rows(&question.question, Color::Reset, width);
        read_from += question_read_from(&rows);
        lines.extend(rows);
        if question.has_previews() {
            lines.push(Line::default());
            build_preview_page(
                app,
                prompt,
                question,
                width,
                fit,
                &mut lines,
                &mut entry,
                &mut marker,
                &mut options,
            );
            lines.push(Line::default());
        } else {
            // The list brings its own gaps: blank rows, or the overflow
            // slots standing in for them.
            build_list_page(
                app,
                prompt,
                question,
                width,
                fit,
                &mut lines,
                &mut entry,
                &mut marker,
                &mut options,
            );
        }
    } else {
        lines.push(Line::default());
    }
    lines.push(hint_row(&hints(prompt)));
    lines.push(closing_rule(width, prompt.remaining));
    AskBuild {
        lines,
        entry,
        marker,
        question: read_from,
        options,
    }
}

/// Which of a question's `rows` it has to be read from before it is answered.
/// A long one is context with the question at its end, and the end is what
/// auto mode's reviewer is told the answer is to
/// ([`CONTEXT_ANSWERED_MAX_CHARS`], `docs/tools/permissions.md`).
fn question_read_from(rows: &[Line<'_>]) -> usize {
    let mut chars = 0;
    for (at, row) in rows.iter().enumerate().rev() {
        let text = row.spans.iter().flat_map(|span| span.content.chars());
        chars += text.filter(|c| !c.is_whitespace()).count();
        if chars >= CONTEXT_ANSWERED_MAX_CHARS {
            return at;
        }
    }
    0
}

/// The hint pairs for the modal's current state. The entry fields name the
/// newline key (Shift+Enter — Ctrl+J is the universal fallback, as in the
/// composer, `docs/input/shift-enter.md`).
fn hints(prompt: &AskPrompt) -> Vec<(&'static str, &'static str)> {
    match prompt.input_mode {
        AskInput::Other => vec![
            ("Enter", " to accept"),
            ("Shift+Enter", " for newline"),
            ("Esc", " to go back"),
        ],
        AskInput::Notes => vec![
            ("Enter/Esc", " to save and go back"),
            ("Shift+Enter", " for newline"),
        ],
        AskInput::Select => {
            let mut out = vec![("Enter", " to select")];
            if prompt.has_submit_tab() {
                out.push(("Tab/Arrow keys", " to navigate"));
            } else {
                out.push(("↑/↓", " to navigate"));
            }
            if prompt
                .current_question()
                .is_some_and(AskQuestion::has_previews)
            {
                out.push(("n", " to add notes"));
            }
            out.push(("Esc", " to cancel"));
            out
        }
    }
}

/// One row of a plain question page: its lines, the live entry field when it
/// is one, and whether it is the highlighted row (its first line wears the
/// `❯`).
struct RowBlock {
    lines: Vec<Line<'static>>,
    /// The option it is, and how many of its lines are the label.
    label: Option<(usize, usize)>,
    entry: Option<Entry>,
    selected: bool,
}

/// A compact page's reserved overflow slot at the modal's inset: `↑ N more
/// above` / `↓ N more below` in the dim description ink when `hidden` rows
/// lie that way, else the blank row the page wants there anyway — so the
/// page is one height at every selection.
pub(super) fn overflow_slot(arrow: &str, hidden: usize, direction: &str) -> Line<'static> {
    if hidden == 0 {
        return Line::default();
    }
    Line::from(vec![
        Span::raw(ASK_INDENT),
        Span::styled(
            format!("{arrow}{hidden} more {direction}"),
            Style::new().fg(ask_desc_color()),
        ),
    ])
}

/// A question page in the plain (no-preview) layout: every row full-width,
/// each option's dim description under its label as `fit` lays it out,
/// between two gaps — or, when `fit` windows the rows, the window around the
/// selection between the overflow slots standing in for those gaps.
#[allow(clippy::too_many_arguments)] // one page, the builder's whole state
fn build_list_page(
    app: &App,
    prompt: &AskPrompt,
    question: &AskQuestion,
    width: u16,
    fit: Fit,
    lines: &mut Vec<Line<'static>>,
    entry: &mut Option<Entry>,
    marker: &mut Option<usize>,
    options: &mut Vec<(usize, Range<usize>)>,
) {
    let blocks = list_row_blocks(app, prompt, question, width, fit);
    let selected = prompt.row.min(blocks.len().saturating_sub(1));
    let (above, range, below) = match fit.window {
        Some(max) => list_window(blocks.len(), selected, usize::from(max)),
        None => (0, 0..blocks.len(), 0),
    };
    lines.push(overflow_slot(HOOKS_UP_MARKER, above, "above"));
    for block in &blocks[range] {
        if block.selected {
            *marker = Some(lines.len());
        }
        if let Some(field) = block.entry {
            *entry = Some(field.below(lines.len()));
        }
        if let Some((option, rows)) = block.label {
            options.push((option, lines.len()..lines.len() + rows));
        }
        lines.extend(block.lines.iter().cloned());
    }
    lines.push(overflow_slot(HOOKS_DOWN_MARKER, below, "below"));
}

/// Every row of a plain question page, one [`RowBlock`] each, the options'
/// descriptions and the live entry field laid out by `fit`.
fn list_row_blocks(
    app: &App,
    prompt: &AskPrompt,
    question: &AskQuestion,
    width: u16,
    fit: Fit,
) -> Vec<RowBlock> {
    let state = &prompt.answers[prompt.tab];
    let desc_indent = " ".repeat(label_col(question.multi_select));
    let room = (width as usize).saturating_sub(content_col()).max(1);
    let mut blocks = Vec::new();
    for (at, row) in ask_rows(question).iter().enumerate() {
        let selected = prompt.row == at;
        let number = ask_row_number(question, *row);
        let mut block = RowBlock {
            lines: Vec::new(),
            label: None,
            entry: None,
            selected,
        };
        match *row {
            AskRow::Option(i) => {
                let picked = state.selected.contains(&i);
                let rows = option_rows(
                    question.multi_select,
                    &question.options[i].label,
                    number,
                    picked,
                    selected,
                    usize::from(width),
                );
                block.label = Some((i, rows.len()));
                block.lines.extend(rows.into_iter().map(Line::from));
                let description = question.options[i].description.trim();
                if !description.is_empty() {
                    let desc_room = (width as usize).saturating_sub(cols(&desc_indent)).max(1);
                    let rows = match fit.descriptions {
                        Descriptions::Wrapped => wrap_output(description, desc_room as u16),
                        Descriptions::OneRow => vec![ellipsize(
                            &description.split_whitespace().collect::<Vec<_>>().join(" "),
                            desc_room,
                        )],
                        Descriptions::Hidden => Vec::new(),
                    };
                    for text in rows {
                        block.lines.push(Line::from(vec![
                            Span::raw(desc_indent.clone()),
                            Span::styled(text, Style::new().fg(ask_desc_color())),
                        ]));
                    }
                }
            }
            AskRow::Other => {
                (block.lines, block.entry) =
                    other_rows(app, prompt, question, state, selected, room, fit.entry);
            }
            AskRow::Confirm => {
                let prefix = row_prefix(selected, None);
                block
                    .lines
                    .push(label_row(prefix, ASK_CONFIRM_LABEL, selected));
            }
            AskRow::Chat => {
                let prefix = row_prefix(selected, number);
                block
                    .lines
                    .push(label_row(prefix, ASK_CHAT_LABEL, selected));
            }
        }
        blocks.push(block);
    }
    blocks
}

/// A multi-line text flattened for a one-row display (an accepted Other
/// answer, the saved notes): the entry fields take Shift+Enter newlines, and
/// a raw `\n` inside a span paints as nothing, gluing the lines together.
pub(super) fn flat(text: &str) -> String {
    text.trim().replace('\n', " ")
}

/// The free-text "Other" row in whatever state it is in: the **entry field**
/// while it is edited — the composer's wrapped rows behind the `❯ N. ` lead,
/// at most `max` of them, continuations aligned under the text (Tab's
/// amend-field shape, so Shift+Enter newlines and `[Pasted Content N chars]`
/// placeholders render exactly as in the composer) — else the accepted text
/// with its pick mark, or the `Type something.` label.
fn other_rows(
    app: &App,
    prompt: &AskPrompt,
    question: &AskQuestion,
    state: &crate::app::AskAnswerState,
    selected: bool,
    room: usize,
    max: usize,
) -> (Vec<Line<'static>>, Option<Entry>) {
    let number = ask_row_number(question, AskRow::Other);
    let style = row_style(selected);
    if prompt.input_mode == AskInput::Other {
        let (rows, entry) = entry_rows(&app.input, content_col(), room, max);
        let continuation = " ".repeat(content_col());
        let lines = rows
            .into_iter()
            .enumerate()
            .map(|(i, text)| {
                let mut spans = if i == 0 {
                    row_prefix(selected, number)
                } else {
                    vec![Span::raw(continuation.clone())]
                };
                spans.push(Span::styled(text, style));
                Line::from(spans)
            })
            .collect();
        return (lines, Some(entry));
    }
    let mut spans = row_prefix(selected, number);
    if question.multi_select {
        let (mark, mark_style) = if state.other_chosen {
            (ASK_CHECKED, Style::new().fg(ask_picked_color()))
        } else {
            (ASK_UNCHECKED, style)
        };
        spans.push(Span::styled(mark.to_string(), mark_style));
    }
    let text = flat(&state.other);
    if text.is_empty() {
        spans.push(Span::styled(ASK_OTHER_LABEL.to_string(), style));
    } else {
        spans.push(Span::styled(ellipsize(&text, room), style));
        if !question.multi_select && state.other_chosen {
            spans.push(Span::styled(
                ASK_PICKED_MARK.to_string(),
                Style::new().fg(ask_picked_color()),
            ));
        }
    }
    (vec![Line::from(spans)], None)
}

/// `text` in a live entry field — the modals' is the composer, a page has its
/// own — set `indent` columns in with `room` columns to itself: at most `max`
/// rows of it, and where its caret stands among them.
pub(super) fn entry_rows(
    text: &TextArea,
    indent: usize,
    room: usize,
    max: usize,
) -> (Vec<String>, Entry) {
    let width = text_field_width(u16::try_from(room).unwrap_or(u16::MAX));
    let FieldRows {
        rows,
        caret: (row, col),
    } = field_rows(text, width, max);
    let entry = Entry {
        caret: (row, indent + col),
        rows: rows.len(),
    };
    (rows, entry)
}

/// A question page in the **side-by-side** layout (any option carries a
/// preview): the option rows on the left, the focused option's preview in a
/// bordered panel on the right — cut to the option column's height when
/// `fit` caps it — the notes line beneath the panel (the dim hint only when
/// `fit` keeps it), and the `Chat about this` row below.
#[allow(clippy::too_many_arguments)] // one page, the builder's whole state
fn build_preview_page(
    app: &App,
    prompt: &AskPrompt,
    question: &AskQuestion,
    width: u16,
    fit: Fit,
    lines: &mut Vec<Line<'static>>,
    entry: &mut Option<Entry>,
    marker: &mut Option<usize>,
    options: &mut Vec<(usize, Range<usize>)>,
) {
    let state = &prompt.answers[prompt.tab];
    let rows = ask_rows(question);
    // The left column: every row but Chat (which renders full-width below).
    let left_rows: Vec<AskRow> = rows
        .iter()
        .copied()
        .filter(|row| *row != AskRow::Chat)
        .collect();
    // Sized to the widest left row, capped at the share that keeps a useful
    // panel.
    let left_max = ((f32::from(width) * ASK_LEFT_MAX_SHARE) as usize).max(content_col() + 8);
    let left_width = left_rows
        .iter()
        .map(|row| {
            content_col()
                + match *row {
                    AskRow::Option(i) => {
                        label_col(question.multi_select) - content_col()
                            + cols(&question.options[i].label)
                    }
                    AskRow::Other => cols(ASK_OTHER_LABEL).max(cols(state.other.trim())),
                    AskRow::Confirm => cols(ASK_CONFIRM_LABEL),
                    AskRow::Chat => 0,
                }
                + cols(ASK_PICKED_MARK)
        })
        .max()
        .unwrap_or(content_col())
        .min(left_max);
    let panel_x = left_width + 2;
    let panel_width = (width as usize).saturating_sub(panel_x + 1);
    // The panel shows the focused option's preview; a non-option focus falls
    // back to the picked option, then the first with a preview.
    let focused = match rows.get(prompt.row) {
        Some(AskRow::Option(i)) => Some(*i),
        _ => None,
    };
    let shown = focused
        .filter(|i| {
            question
                .options
                .get(*i)
                .is_some_and(|o| o.preview.is_some())
        })
        .or_else(|| state.selected.iter().next().copied())
        .filter(|i| {
            question
                .options
                .get(*i)
                .is_some_and(|o| o.preview.is_some())
        })
        .or_else(|| question.options.iter().position(|o| o.preview.is_some()));
    // The left column, one or more **visual** rows per logical row: the Other
    // entry wraps to the column while it is edited (Shift+Enter newlines, a
    // pasted placeholder), an option's label always. The field is
    // remembered by its visual rows and made absolute once the zip below
    // fixes where the columns start.
    let entry_room = left_width.saturating_sub(content_col()).max(1);
    let mut left: Vec<Vec<Span<'static>>> = Vec::new();
    let mut pending_entry: Option<Entry> = None;
    let mut pending_marker: Option<usize> = None;
    for (at, row) in left_rows.iter().enumerate() {
        let selected = prompt.row == at;
        if selected {
            // The highlighted left row's first visual row — made absolute
            // once the zip below fixes where the columns start.
            pending_marker = Some(left.len());
        }
        match *row {
            AskRow::Option(idx) => {
                let picked = state.selected.contains(&idx);
                let label = option_rows(
                    question.multi_select,
                    &question.options[idx].label,
                    ask_row_number(question, *row),
                    picked,
                    selected,
                    left_width,
                );
                let at = lines.len() + left.len();
                options.push((idx, at..at + label.len()));
                left.extend(label);
            }
            AskRow::Other => {
                let (rows, field) = other_rows(
                    app, prompt, question, state, selected, entry_room, fit.entry,
                );
                pending_entry = field.map(|field| field.below(left.len()));
                left.extend(rows.into_iter().map(|line| line.spans));
            }
            AskRow::Confirm => {
                let prefix = row_prefix(selected, None);
                left.push(label_row(prefix, ASK_CONFIRM_LABEL, selected).spans);
            }
            AskRow::Chat => {}
        }
    }
    // The panel's rows: every preview row it may show, or — capped — no
    // taller than the option column (never under one content row).
    let max_rows = if fit.panel_capped {
        left.len().max(3) - 2
    } else {
        ASK_PREVIEW_MAX_ROWS
    };
    let panel = shown
        .and_then(|i| question.options[i].preview.as_deref())
        .map(|preview| panel_lines(preview, panel_width, max_rows))
        .unwrap_or_default();
    let zip_start = lines.len();
    if let Some(field) = pending_entry {
        *entry = Some(field.below(zip_start));
    }
    if let Some(vrow) = pending_marker {
        *marker = Some(zip_start + vrow);
    }
    let total = left.len().max(panel.len());
    for i in 0..total {
        let mut spans: Vec<Span<'static>> = left.get(i).cloned().unwrap_or_default();
        let mut used: usize = spans.iter().map(|s| cols(&s.content)).sum();
        // A left row wider than its column is cut so the panel stays on its
        // grid.
        if used > left_width {
            spans = clamp_spans(spans, left_width).spans;
            used = spans_cols(&spans);
        }
        if let Some(panel_row) = panel.get(i) {
            spans.push(Span::raw(" ".repeat(panel_x.saturating_sub(used))));
            spans.extend(panel_row.iter().cloned());
        }
        lines.push(Line::from(spans));
    }
    // The notes block under the panel, at the panel's column (the reference
    // layout): the typed notes, the live entry field — the composer's wrapped
    // rows, continuations aligned under the text — or the dim hint, which a
    // short page leaves to the key hint that offers `n` too.
    let notes_typed = prompt.input_mode == AskInput::Notes || !state.notes.trim().is_empty();
    if notes_typed || fit.notes_hint {
        lines.push(Line::default());
        notes_rows(app, prompt, state, width, panel_x, fit.entry, lines, entry);
    }
    // The Chat row, full-width below.
    lines.push(Line::default());
    if let Some(at) = rows.iter().position(|row| *row == AskRow::Chat) {
        let selected = prompt.row == at;
        if selected {
            *marker = Some(lines.len());
        }
        let prefix = row_prefix(selected, ask_row_number(question, AskRow::Chat));
        lines.push(label_row(prefix, ASK_CHAT_LABEL, selected));
    }
}

/// The side-by-side page's notes rows at the panel's column `panel_x`: the
/// live entry field, at most `max` rows of it, the typed notes, or the dim
/// hint.
#[allow(clippy::too_many_arguments)] // one block, the builder's whole state
fn notes_rows(
    app: &App,
    prompt: &AskPrompt,
    state: &AskAnswerState,
    width: u16,
    panel_x: usize,
    max: usize,
    lines: &mut Vec<Line<'static>>,
    entry: &mut Option<Entry>,
) {
    let notes_pad = " ".repeat(panel_x);
    let notes_room = (width as usize)
        .saturating_sub(panel_x + cols(ASK_NOTES_LABEL))
        .max(1);
    let label = || {
        Span::styled(
            ASK_NOTES_LABEL.to_string(),
            Style::new().fg(ask_desc_color()),
        )
    };
    if prompt.input_mode == AskInput::Notes {
        let indent = panel_x + cols(ASK_NOTES_LABEL);
        let (rows, field) = entry_rows(&app.input, indent, notes_room, max);
        *entry = Some(field.below(lines.len()));
        let continuation = " ".repeat(indent);
        for (i, text) in rows.into_iter().enumerate() {
            let mut spans = if i == 0 {
                vec![Span::raw(notes_pad.clone()), label()]
            } else {
                vec![Span::raw(continuation.clone())]
            };
            spans.push(Span::raw(text));
            lines.push(Line::from(spans));
        }
    } else if state.notes.trim().is_empty() {
        lines.push(Line::from(vec![
            Span::raw(notes_pad),
            label(),
            Span::styled(
                ASK_NOTES_PLACEHOLDER.to_string(),
                Style::new().fg(ask_desc_color()),
            ),
        ]));
    } else {
        lines.push(Line::from(vec![
            Span::raw(notes_pad),
            label(),
            Span::raw(ellipsize(&flat(&state.notes), notes_room)),
        ]));
    }
}

/// The preview panel's bordered rows at `width` columns (border included):
/// each row is a span run — dim `│ ` edges around the content — ready to be
/// appended after a left-column row.
fn panel_lines(preview: &str, width: usize, max_rows: usize) -> Vec<Vec<Span<'static>>> {
    let dim = Style::new().fg(ask_preview_color());
    if width < 6 {
        return Vec::new();
    }
    let inner = width - 4; // `│ ` + ` │`
    let mut rows: Vec<Vec<Span>> = Vec::new();
    rows.push(vec![Span::styled(
        format!("┌{}┐", "─".repeat(width - 2)),
        dim,
    )]);
    for line in preview.split('\n').take(max_rows.min(ASK_PREVIEW_MAX_ROWS)) {
        let text = ellipsize(&super::assistant::expand_code_tabs(line), inner);
        let pad = inner.saturating_sub(cols(&text));
        rows.push(vec![
            Span::styled("│ ".to_string(), dim),
            Span::styled(
                format!("{text}{}", " ".repeat(pad)),
                Style::new().fg(tool_output_color()),
            ),
            Span::styled(" │".to_string(), dim),
        ]);
    }
    rows.push(vec![Span::styled(
        format!("└{}┘", "─".repeat(width - 2)),
        dim,
    )]);
    rows
}

/// The Submit page: a `⚠` warning when any question is still unanswered,
/// the review list of the **answered** questions only (`● question` over the
/// green `→ answer` — an unanswered one is omitted, its ☐ chip and the
/// warning already say so), the closing question, and the `Submit answers` /
/// `Cancel` options.
fn build_review_page(
    prompt: &AskPrompt,
    width: u16,
    lines: &mut Vec<Line<'static>>,
    marker: &mut Option<usize>,
) {
    // Only the answered questions are reviewed — an open one shows nothing
    // here (the warning above and its ☐ chip already say so).
    let answered: Vec<(&str, String)> = prompt
        .request
        .questions
        .iter()
        .zip(&prompt.answers)
        .filter(|(_, state)| state.answered())
        .map(|(question, state)| {
            let mut labels: Vec<String> = state
                .selected
                .iter()
                .filter_map(|&i| question.options.get(i).map(|o| o.label.clone()))
                .collect();
            if state.other_chosen {
                labels.push(flat(&state.other));
            }
            (question.question.as_str(), labels.join(", "))
        })
        .collect();
    // The warning leads the page whenever the submission would be partial —
    // Submit answers sends only what is answered (and with nothing answered
    // it walks back to the first open question instead).
    let partial = answered.len() < prompt.answers.len();
    lines.extend(review_rows(&answered, partial, width));
    for (i, label) in [ASK_SUBMIT_LABEL, ASK_CANCEL_LABEL].iter().enumerate() {
        let selected = prompt.row == i;
        if selected {
            *marker = Some(lines.len());
        }
        lines.push(label_row(
            row_prefix(selected, Some(i + 1)),
            label,
            selected,
        ));
    }
}

/// The review above its answers' rows: the title, the warning that some are
/// missing (`partial`), what each was asked over what it was `answered`, and
/// the question the rows are the answers to.
pub(super) fn review_rows(
    answered: &[(&str, String)],
    partial: bool,
    width: u16,
) -> Vec<Line<'static>> {
    let mut lines = text_rows(ASK_REVIEW_TITLE, Color::Reset, width);
    lines.push(Line::default());
    if partial {
        lines.extend(text_rows(ASK_WARNING, ask_warning_color(), width));
        lines.push(Line::default());
    }
    let bullet_indent = cols(ASK_INDENT) + cols(ASK_REVIEW_BULLET);
    let q_room = (width as usize).saturating_sub(bullet_indent).max(1);
    for (question, answer) in answered {
        for (i, row) in wrap_output(question, q_room as u16).into_iter().enumerate() {
            let lead = if i == 0 {
                Span::styled(
                    ASK_REVIEW_BULLET.to_string(),
                    Style::new().fg(system_color()),
                )
            } else {
                Span::raw(" ".repeat(cols(ASK_REVIEW_BULLET)))
            };
            lines.push(Line::from(vec![
                Span::raw(ASK_INDENT),
                lead,
                Span::raw(row),
            ]));
        }
        let answer_indent = " ".repeat(bullet_indent);
        let a_room = (width as usize)
            .saturating_sub(bullet_indent + cols(ASK_ANSWER_ARROW))
            .max(1);
        // A huge answer (an expanded paste) previews capped — the page must
        // stay a review, not a pager; the full text rides the submission.
        let mut rows = wrap_output(answer, a_room as u16);
        let capped = rows.len() > ASK_REVIEW_ANSWER_MAX_ROWS;
        if capped {
            rows.truncate(ASK_REVIEW_ANSWER_MAX_ROWS);
        }
        for (i, row) in rows.into_iter().enumerate() {
            let lead = if i == 0 {
                Span::styled(
                    ASK_ANSWER_ARROW.to_string(),
                    Style::new().fg(ask_desc_color()),
                )
            } else {
                Span::raw(" ".repeat(cols(ASK_ANSWER_ARROW)))
            };
            lines.push(Line::from(vec![
                Span::raw(answer_indent.clone()),
                lead,
                // Green, so the recorded answer is the row that carries the
                // eye (the user-requested emphasis).
                Span::styled(row, Style::new().fg(ask_answer_color())),
            ]));
        }
        if capped {
            lines.push(Line::from(vec![
                Span::raw(" ".repeat(bullet_indent + cols(ASK_ANSWER_ARROW))),
                Span::styled("…".to_string(), Style::new().fg(ask_desc_color())),
            ]));
        }
    }
    if !answered.is_empty() {
        lines.push(Line::default());
    }
    lines.extend(text_rows(ASK_REVIEW_QUESTION, Color::Reset, width));
    lines.push(Line::default());
    lines
}

/// Every row of the open ask modal at `width`, top rule to bottom rule — the
/// first page that fits `height` rows, most complete first (`docs/tools/ask.md`):
/// a short terminal sheds the options' descriptions, then the rows outside
/// a window around the selection, then the chip strip, so the question, the
/// highlighted row and the hint stay on screen. Empty when no modal is open.
/// The page is never cut here: the paint bottom-anchors it into the region
/// ([`render_ask`]), and a page taller than the terminal **flows** its
/// skipped top into the terminal's real scrollback like every framed view
/// (`view_flow`, `docs/architecture/view-flow.md`) — the retired top-drop clamp put the
/// chip strip, the question and the first options in no buffer at all.
#[must_use]
pub fn ask_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    ask_build(app, width, height).lines
}

/// The inline live-region height when the ask modal is open, or `None` when
/// it isn't (the caller falls back through the picker chain). The rows
/// [`ask_lines`] builds, clamped to the terminal — the permission prompt's
/// `permission_height` shape.
#[must_use]
pub fn ask_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.ask()?;
    let rows = u16::try_from(ask_lines(app, width, term_height).len()).unwrap_or(u16::MAX);
    Some(rows.min(term_height.max(1)))
}

/// The options of the open page that a terminal this size doesn't show whole,
/// which it takes no key for ([`App::set_ask_unread`]).
#[must_use]
pub fn ask_unread_options(app: &App, width: u16, term_height: u16) -> BTreeSet<usize> {
    app.ask()
        .and_then(AskPrompt::current_question)
        .map(|question| ask_build(app, width, term_height).unread(question, term_height))
        .unwrap_or_default()
}

/// The hardware cursor's `(x, y)` inside the modal's region: the live entry
/// field's caret (the Other row, the notes line) when one is open, else the
/// highlighted `❯` row at the option text's column — the permission prompt's
/// seat, so a terminal's cursor animation lands on the row being chosen
/// (`❯ 1. Black`) rather than the far end of the bottom rule, while
/// [`cursor_visible`](super::cursor_visible) still hides it over the menu.
/// `None` only with no open modal, or when the seat's row was clamped off the
/// page (the caller's far-corner fallback, the menus' rule).
#[must_use]
pub(super) fn ask_cursor(app: &App, width: u16, term_height: u16) -> Option<(u16, u16)> {
    ask_build(app, width, term_height).seat(width, term_height)
}

/// Paint the open ask modal over the whole live region — bottom-anchored, so
/// a page taller than the region keeps its tail (the options, the hints, the
/// closing rule) on screen while the skipped top flows into scrollback
/// (`docs/architecture/view-flow.md`). Pure — [`render_live`] calls this in place of the
/// composer, and the region is sized from the same builder ([`ask_height`]).
pub fn render_ask(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(area, buf, ask_lines(app, area.width, area.height));
}
