//! The inline modal for what an MCP server asks the user
//! (`docs/extensions/mcp-elicitation.md`): a yes or a no, a form a field at a
//! time, or a page to visit.
//!
//! Built from the `AskUserQuestion` modal ([`super::ask_view`]), whose chip
//! strip, numbered rows, entry field, review and cursor seat it draws with,
//! under the permission prompt's title: who asks comes first, since it isn't
//! the agent. The server's message is shown whole — on a page taller than
//! the terminal it flows into scrollback like every framed view's top
//! (`docs/architecture/view-flow.md`) — and a short terminal sheds the field's
//! description, then the options outside a window around the selection, then
//! the chips.

use crate::app::{ElicitDraft, ElicitPrompt, ElicitRow};
use crate::mcp::{ElicitField, ElicitKind, ElicitUrl};

use super::ask_view::{
    AskBuild, chip_strip, content_col, entry_rows, flat, hint_row, label_row, marker_prefix,
    option_label_spans, overflow_slot, review_rows, row_prefix, rule, text_rows,
};
use super::inline::wrap_inline;
use super::model_view::{clauses_that_fit, list_window};
use super::theme::*;
use super::wrap::{cols, ellipsize};
use super::*;

/// What a page keeps — one rung of the ladder a short terminal walks down
/// (`docs/architecture/view-flow.md` *A page that sheds rows before it flows*).
#[derive(Clone, Copy)]
struct Fit {
    /// Whether the field's description shows under its title.
    description: bool,
    /// The most options that show at once, between the ↑/↓ overflow slots.
    window: usize,
    /// Whether the chip strip of the form's fields shows.
    chips: bool,
    /// The most rows the live entry field takes before it scrolls.
    entry: usize,
}

impl Fit {
    const WHOLE: Self = Self {
        description: true,
        window: ELICIT_LIST_MAX_ROWS,
        chips: true,
        entry: usize::MAX,
    };

    /// The rungs, most complete first.
    fn ladder() -> impl Iterator<Item = Self> {
        let least = usize::from(COMPACT_LIST_ROWS);
        let bare = Self {
            description: false,
            ..Self::WHOLE
        };
        let windows = (least..ELICIT_LIST_MAX_ROWS)
            .rev()
            .map(move |window| Self { window, ..bare });
        [Self::WHOLE, bare].into_iter().chain(windows).chain([Self {
            chips: false,
            window: least,
            ..bare
        }])
    }
}

/// Build the modal at `width`: the first rung whose rows fit `height`, else
/// the last one with its live field cut to the rows the rest leaves it — the
/// ask modal's `ask_build`.
fn elicit_build(app: &App, width: u16, height: u16) -> AskBuild {
    let Some(prompt) = app.elicit() else {
        return AskBuild::default();
    };
    let height = usize::from(height);
    let mut build = AskBuild::default();
    let mut last = Fit::WHOLE;
    for fit in Fit::ladder() {
        build = elicit_page(app, prompt, width, fit);
        if build.lines.len() <= height {
            return build;
        }
        last = fit;
    }
    if let Some(entry) = build.entry {
        let over = build.lines.len() - height;
        let fit = Fit {
            entry: entry.rows.saturating_sub(over).max(1),
            ..last
        };
        build = elicit_page(app, prompt, width, fit);
    }
    build
}

/// One page of the modal, rule to rule: who asks, what for, the chips of a
/// form of several fields, what is on the page, its rows, and the hint.
fn elicit_page(app: &App, prompt: &ElicitPrompt, width: u16, fit: Fit) -> AskBuild {
    let mut lines = vec![rule(width)];
    lines.extend(title_rows(prompt, width));
    lines.push(Line::default());
    let message = &prompt.question.asked.message;
    if !message.is_empty() {
        lines.extend(text_rows(message, Color::Reset, width));
        lines.push(Line::default());
    }
    if fit.chips && prompt.pages() > 1 {
        let tabs: Vec<(String, bool)> = prompt
            .fields()
            .iter()
            .zip(&prompt.answers)
            .map(|(field, draft)| {
                let answered = matches!(draft.value(field), Ok(Some(_)));
                (ellipsize(&field.title, ELICIT_CHIP_MAX), answered)
            })
            .collect();
        lines.push(chip_strip(&tabs, true, prompt.tab, width));
        lines.push(Line::default());
    }
    let mut build = AskBuild {
        lines,
        ..AskBuild::default()
    };
    if let Some(url) = prompt.url() {
        build.lines.extend(url_rows(url, width));
        build.lines.push(Line::default());
    } else if let Some(field) = prompt.field() {
        field_block(app, prompt, field, width, fit, &mut build);
    } else if prompt.on_review() {
        build.lines.extend(answers_review(prompt, width));
    }
    page_rows(prompt, width, &mut build);
    // What a key here did is said here: the modal has the strip's place, and
    // a toast takes the gap over the hint so the page keeps its height.
    build.lines.push(toast_line(app, width));
    build.lines.push(fitted_hint(prompt, width));
    build.lines.push(rule(width));
    build
}

/// Who asks, and for what — `MCP server "docs" asks for input`, then dim what
/// it was doing and for which subagent, as the permission prompt says it.
fn title_rows(prompt: &ElicitPrompt, width: u16) -> Vec<Line<'static>> {
    let question = &prompt.question;
    let asks = if prompt.url().is_some() {
        ELICIT_ASKS_VISIT
    } else if prompt.fields().is_empty() {
        ELICIT_ASKS_APPROVAL
    } else {
        ELICIT_ASKS_INPUT
    };
    let title = Style::new()
        .fg(permission_title_color())
        .add_modifier(Modifier::BOLD);
    let mut runs = vec![(
        format!("{ELICIT_TITLE}\"{}\"{asks}", question.server),
        title,
    )];
    let mut facts = String::new();
    if let Some(during) = &question.during {
        facts.push_str(&format!("{PERMISSION_HINT_SEPARATOR}{during}"));
    }
    if let Some(agent) = &question.agent {
        facts.push_str(&format!(
            "{PERMISSION_AGENT_SEPARATOR}{agent}{PERMISSION_AGENT_SUFFIX}"
        ));
    }
    runs.push((facts, Style::new().fg(permission_agent_color())));
    inset_rows(&runs, width)
}

/// Styled `runs` wrapped at the modal's inset.
fn inset_rows(runs: &[(String, Style)], width: u16) -> Vec<Line<'static>> {
    let room = usize::from(width).saturating_sub(cols(ASK_INDENT)).max(1);
    wrap_inline(runs, u16::try_from(room).unwrap_or(u16::MAX))
        .into_iter()
        .map(|row| {
            let mut spans = vec![Span::raw(ASK_INDENT)];
            spans.extend(row);
            Line::from(spans)
        })
        .collect()
}

/// The page to visit: its whole address as one link, whose it is in bold, and
/// what to look twice at.
fn url_rows(page: &ElicitUrl, width: u16) -> Vec<Line<'static>> {
    let dress = Style::new()
        .fg(model_selected_color())
        .add_modifier(Modifier::UNDERLINED);
    let link = crate::links::linked(dress, &page.url);
    let run = |part: &str, style: Style| (part.to_string(), style);
    let mut rows = inset_rows(
        &[
            run(&page.url[..page.host.start], link),
            run(
                &page.url[page.host.clone()],
                link.add_modifier(Modifier::BOLD),
            ),
            run(&page.url[page.host.end..], link),
        ],
        width,
    );
    if let Some(caution) = page.caution {
        rows.extend(text_rows(
            &format!("{ELICIT_CAUTION_MARK}{caution}"),
            ask_warning_color(),
            width,
        ));
    }
    rows
}

/// A form's field: its title, what the server says about it, and what is
/// typed or picked for it — with, under that, what to change about it.
fn field_block(
    app: &App,
    prompt: &ElicitPrompt,
    field: &ElicitField,
    width: u16,
    fit: Fit,
    build: &mut AskBuild,
) {
    let mut title = vec![(
        field.title.clone(),
        Style::new().add_modifier(Modifier::BOLD),
    )];
    if !field.required {
        title.push((
            format!("{PERMISSION_HINT_SEPARATOR}{ELICIT_OPTIONAL}"),
            Style::new().fg(ask_desc_color()),
        ));
    }
    build.lines.extend(inset_rows(&title, width));
    if let Some(description) = field.description.as_ref().filter(|_| fit.description) {
        build
            .lines
            .extend(text_rows(description, ask_desc_color(), width));
    }
    match &field.kind {
        ElicitKind::Choice { options, .. } | ElicitKind::Choices { options, .. } => {
            let labels: Vec<&str> = options.iter().map(|option| option.label.as_str()).collect();
            option_rows(prompt, &labels, width, fit.window, build);
        }
        ElicitKind::Text(_) | ElicitKind::Number(_) | ElicitKind::List { .. } => {
            build.lines.push(Line::default());
            text_field(app, prompt, field, width, fit.entry, build);
            build.lines.push(Line::default());
        }
    }
    if let Some(problem) = &prompt.problem {
        // It takes the gap below the answer, which follows it.
        if build.lines.last().is_some_and(|line| line.width() == 0) {
            build.lines.pop();
        }
        build.lines.extend(text_rows(problem, error_color(), width));
        build.lines.push(Line::default());
    }
}

/// The options of a pick, `max` of them at once around the highlighted one,
/// each label whole.
fn option_rows(
    prompt: &ElicitPrompt,
    labels: &[&str],
    width: u16,
    max: usize,
    build: &mut AskBuild,
) {
    let picked = match prompt.answers.get(prompt.tab) {
        Some(ElicitDraft::Picked(picked)) => picked.clone(),
        _ => std::collections::BTreeSet::new(),
    };
    let any = matches!(
        prompt.field().map(|field| &field.kind),
        Some(ElicitKind::Choices { .. })
    );
    let numbers = prompt.numbers();
    let room = usize::from(width).saturating_sub(content_col()).max(1);
    let (above, shown, below) = list_window(labels.len(), prompt.row.min(labels.len() - 1), max);
    build
        .lines
        .push(overflow_slot(HOOKS_UP_MARKER, above, "above"));
    for at in shown {
        let selected = prompt.row == at;
        if selected {
            build.marker = Some(build.lines.len());
        }
        let label: Vec<(String, Style)> =
            option_label_spans(any, labels[at], picked.contains(&at), selected)
                .into_iter()
                .map(|span| (span.content.into_owned(), span.style))
                .collect();
        let rows = wrap_inline(&label, u16::try_from(room).unwrap_or(u16::MAX));
        for (i, row) in rows.into_iter().enumerate() {
            let mut spans = if i == 0 {
                row_prefix(selected, numbers[at])
            } else {
                vec![Span::raw(" ".repeat(content_col()))]
            };
            spans.extend(row);
            build.lines.push(Line::from(spans));
        }
    }
    build
        .lines
        .push(overflow_slot(HOOKS_DOWN_MARKER, below, "below"));
}

/// The text of a typed field, at most `max` rows of it — while it is empty,
/// dim, what goes in it.
fn text_field(
    app: &App,
    prompt: &ElicitPrompt,
    field: &ElicitField,
    width: u16,
    max: usize,
    build: &mut AskBuild,
) {
    let indent = cols(ASK_INDENT) + cols(PERMISSION_MARKER);
    let room = usize::from(width).saturating_sub(indent).max(1);
    let typing = prompt.typing();
    let (rows, entry) = entry_rows(app, indent, room, max);
    let first = build.lines.len();
    if typing {
        build.marker = Some(first);
        build.entry = Some(entry.below(first));
    }
    let example = field
        .example()
        .filter(|_| app.input.text().is_empty())
        .map(|example| Span::styled(ellipsize(&example, room), Style::new().fg(ask_desc_color())));
    for (i, text) in rows.into_iter().enumerate() {
        let mut spans = if i == 0 {
            marker_prefix(typing)
        } else {
            vec![Span::raw(" ".repeat(indent))]
        };
        spans.push(match &example {
            Some(example) if i == 0 => example.clone(),
            _ => Span::raw(text),
        });
        build.lines.push(Line::from(spans));
    }
}

/// The review of a form of several fields, over the rows that send it.
fn answers_review(prompt: &ElicitPrompt, width: u16) -> Vec<Line<'static>> {
    let mut answered: Vec<(&str, String)> = Vec::new();
    let mut partial = false;
    for (field, draft) in prompt.fields().iter().zip(&prompt.answers) {
        match draft.value(field) {
            Ok(Some(_)) => answered.push((&field.title, shown_answer(field, draft))),
            Ok(None) => {}
            Err(_) => partial = true,
        }
    }
    review_rows(&answered, partial, width)
}

/// An answer as the user gave it.
fn shown_answer(field: &ElicitField, draft: &ElicitDraft) -> String {
    match (draft, &field.kind) {
        (
            ElicitDraft::Picked(picked),
            ElicitKind::Choice { options, .. } | ElicitKind::Choices { options, .. },
        ) => picked
            .iter()
            .filter_map(|&at| options.get(at))
            .map(|option| option.label.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        (ElicitDraft::Typed(text), _) => flat(text),
        (ElicitDraft::Picked(_), _) => String::new(),
    }
}

/// The rows that go on, or answer the whole of it.
fn page_rows(prompt: &ElicitPrompt, width: u16, build: &mut AskBuild) {
    let typed = prompt.rows().contains(&ElicitRow::Entry);
    let form = prompt.field().is_some() || prompt.on_review();
    for (at, (row, number)) in prompt.rows().iter().zip(prompt.numbers()).enumerate() {
        let label = match row {
            ElicitRow::Entry | ElicitRow::Option(_) => continue,
            ElicitRow::Empty => ELICIT_EMPTY_LABEL,
            ElicitRow::Confirm => ASK_CONFIRM_LABEL,
            ElicitRow::Accept if prompt.on_review() => ASK_SUBMIT_LABEL,
            ElicitRow::Accept if prompt.url().is_some() => ELICIT_VISITED_LABEL,
            ElicitRow::Accept => ELICIT_ACCEPT_LABEL,
            ElicitRow::Decline if form || prompt.url().is_some() => ELICIT_DECLINE_FORM_LABEL,
            ElicitRow::Decline => ELICIT_DECLINE_LABEL,
        };
        let selected = prompt.row == at;
        if selected {
            build.marker = Some(build.lines.len());
        }
        let prefix = if typed {
            marker_prefix(selected)
        } else {
            row_prefix(selected, number)
        };
        let room = usize::from(width).saturating_sub(prefix.iter().map(Span::width).sum());
        build
            .lines
            .push(label_row(prefix, &ellipsize(label, room), selected));
    }
}

/// The hint, the clauses a narrow row has no room for left out whole.
fn fitted_hint(prompt: &ElicitPrompt, width: u16) -> Line<'static> {
    let clauses = match (prompt.typing(), prompt.pages() > 1) {
        (true, false) => ELICIT_TEXT_HINTS,
        (true, true) => ELICIT_FIELD_HINTS,
        (false, true) => ELICIT_PAGES_HINTS,
        (false, false) if prompt.url().is_some() => ELICIT_VISIT_HINTS,
        (false, false) => ELICIT_ANSWER_HINTS,
    };
    let offered: Vec<&(&str, &str, u8)> = clauses
        .iter()
        .filter(|(_, does, _)| *does != ELICIT_NEWLINE_HINT || prompt.takes_lines())
        .collect();
    let sized: Vec<(usize, u8)> = offered
        .iter()
        .map(|(key, does, rank)| (cols(key) + cols(does), *rank))
        .collect();
    let room = usize::from(width).saturating_sub(cols(ASK_INDENT));
    let kept: Vec<(&str, &str)> = clauses_that_fit(&sized, cols(PERMISSION_HINT_SEPARATOR), room)
        .into_iter()
        .map(|i| (offered[i].0, offered[i].1))
        .collect();
    hint_row(&kept)
}

/// Every row of the open question at `width`, top rule to bottom rule — the
/// most complete page `height` rows have room for. Empty when none is open.
#[must_use]
pub fn elicit_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    elicit_build(app, width, height).lines
}

/// The live region's height while a server's question is open — the ask
/// modal's `ask_height`.
#[must_use]
pub fn elicit_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.elicit()?;
    let rows = u16::try_from(elicit_lines(app, width, term_height).len()).unwrap_or(u16::MAX);
    Some(rows.min(term_height.max(1)))
}

/// The hardware cursor's seat in the modal's region: the field's caret while
/// it is typed into, else the highlighted row.
#[must_use]
pub(super) fn elicit_cursor(app: &App, width: u16, term_height: u16) -> Option<(u16, u16)> {
    elicit_build(app, width, term_height).seat(width, term_height)
}

/// Paint the open question over the whole live region, bottom-anchored.
pub fn render_elicit(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(area, buf, elicit_lines(app, area.width, area.height));
}
