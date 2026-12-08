//! The `/worktree` page. See `docs/sessions/worktree.md`.
//!
//! The `/export` page's frame — the family's rules and inset, the `❯` marker
//! on the highlighted row, the dim hint — over each of the page's screens:
//! the read, the menu, the repository's checkouts, a checkout's actions, the
//! removal's confirmation, and the waits while git works. A row that can't
//! be chosen is dimmed with its reason beside it, and what the highlighted
//! row does is said once, under the list (the `/settings` shape).
//! [`worktree_view_lines`] builds the whole framed body line by line, so the
//! height is content-driven and falls out as `lines.len()`; on a terminal
//! too short for a screen, its optional rows yield first and the list of
//! checkouts windows round its highlight (`first_page_that_fits`,
//! `docs/architecture/view-flow.md`).

use super::model_view::{
    compact_page, first_page_that_fits, list_window, model_compact_list, model_placeholder_row,
    model_rule, model_wrapped_rows, picker_header,
};
use super::theme::*;
use super::wrap::clamp_spans;
use super::*;

use crate::app::{
    WorktreeAction, WorktreeCheckout, WorktreeChoice, WorktreePage, WorktreeRepo, WorktreeRow,
    WorktreeScreen,
};
use crate::worktree::short_commit;

/// A screen's blocks, joined by [`framed`].
type Blocks = Vec<Vec<Line<'static>>>;

/// The rows a windowed list of checkouts spends on everything but its rows:
/// the two rules, the title, the two overflow slots and the hint.
const WINDOW_CHROME: usize = 6;

/// Join `blocks` between the family's rules with exactly one blank row
/// between two of them, so none ever stacks and none hugs a rule
/// (`docs/architecture/view-flow.md` *The frame hugs its content*). An empty
/// block takes no row.
fn framed(blocks: Blocks, width: u16) -> Vec<Line<'static>> {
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

/// `text` wrapped in the family's dim — no rows at all for no text, so an
/// empty block leaves no gap in the frame.
fn dim(text: &str, width: u16) -> Vec<Line<'static>> {
    if text.is_empty() {
        return Vec::new();
    }
    model_wrapped_rows(text, model_meta_color(), width)
}

/// A screen's key hint: its whole grammar, `…`-cut on a narrow terminal.
fn hint(text: &str, width: u16) -> Vec<Line<'static>> {
    vec![model_placeholder_row(text, model_meta_color(), width)]
}

/// Why the last creation or removal failed, in git's words and the error
/// red — nothing when nothing did.
fn error_block(page: &WorktreePage, width: u16) -> Vec<Line<'static>> {
    page.error.as_deref().map_or_else(Vec::new, |error| {
        model_wrapped_rows(error, toast_error_color(), width)
    })
}

/// The page's title alone, for the read and the narrowest rungs.
fn title(width: u16) -> Vec<Line<'static>> {
    vec![super::header::page_title_line(WORKTREE_TITLE, width)]
}

/// The checkout the session runs in, as git listed it.
fn current_checkout(repo: &WorktreeRepo) -> Option<&WorktreeCheckout> {
    repo.checkouts
        .iter()
        .find(|checkout| checkout.worktree.path == repo.current)
}

/// The title over where the session is: `~/dev/app · main at 3f2c1d9`.
fn here_header(repo: &WorktreeRepo, width: u16) -> Vec<Line<'static>> {
    let here = current_checkout(repo).map_or_else(
        || {
            format!(
                "{}{WORKTREE_FACT_SEPARATOR}{}",
                repo.current.display(),
                short_commit(&repo.head)
            )
        },
        |checkout| {
            let at = match (&checkout.worktree.branch, &checkout.worktree.head) {
                (Some(branch), Some(head)) => format!("{branch} at {}", short_commit(head)),
                _ => checkout.worktree.checked_out(),
            };
            format!("{}{WORKTREE_FACT_SEPARATOR}{at}", checkout.display)
        },
    );
    picker_header(WORKTREE_TITLE, &here, width)
}

/// `1 file` / `2 files`.
fn files(count: usize) -> String {
    if count == 1 {
        "1 file".to_string()
    } else {
        format!("{count} files")
    }
}

/// `1 commit` / `2 commits`.
fn commits(count: usize) -> String {
    if count == 1 {
        "1 commit".to_string()
    } else {
        format!("{count} commits")
    }
}

/// How many checkouts the repository has, as a phrase.
fn checkouts_phrase(count: usize) -> String {
    if count == 1 {
        "The one checkout of this repository".to_string()
    } else {
        format!("The {count} checkouts of this repository")
    }
}

/// A numbered row: `❯ 1. Label`, the marker and the words in the accent on
/// the highlighted row (the palette's whole-row rule), the muted ink on the
/// others. A row that can't be chosen dims whole, its reason in brackets
/// after it; the marker still says where the highlight is.
fn numbered_row(
    index: usize,
    label: &str,
    disabled: Option<&str>,
    selected: bool,
    width: u16,
) -> Line<'static> {
    let accent = Style::new().fg(model_selected_color());
    let dim = Style::new().fg(model_meta_color());
    let (marker, marker_style) = if selected {
        (HOOKS_MARKER, accent)
    } else {
        ("  ", Style::default())
    };
    let (number_style, label_style) = match (selected, disabled.is_some()) {
        (_, true) => (dim, dim),
        (true, false) => (accent, accent.add_modifier(Modifier::BOLD)),
        (false, false) => (dim, Style::new().fg(model_id_color())),
    };
    let mut spans = vec![
        Span::raw(MODEL_INDENT),
        Span::styled(marker.to_string(), marker_style),
        Span::styled(format!("{}. ", index + 1), number_style),
        Span::styled(label.to_string(), label_style),
    ];
    if let Some(reason) = disabled {
        spans.push(Span::styled(format!("  ({reason})"), dim));
    }
    clamp_spans(spans, usize::from(width))
}

/// The rows of `items`, numbered, the one at `selected` highlighted.
fn numbered_rows<T: Copy>(
    rows: &[WorktreeRow<T>],
    label: impl Fn(T) -> &'static str,
    selected: usize,
    width: u16,
) -> Vec<Line<'static>> {
    rows.iter()
        .enumerate()
        .map(|(i, row)| numbered_row(i, label(row.item), row.disabled, i == selected, width))
        .collect()
}

/// What a checkout row says after its directory: what it has checked out,
/// then `this checkout`, `missing`, `locked`, and how many files have
/// changes.
fn row_facts(checkout: &WorktreeCheckout, current: bool) -> String {
    let mut facts = Vec::new();
    let checked_out = checkout.worktree.checked_out();
    if !checked_out.is_empty() {
        facts.push(checked_out);
    }
    if current {
        facts.push("this checkout".to_string());
    }
    if checkout.worktree.prunable.is_some() {
        facts.push("missing".to_string());
    }
    if checkout.worktree.locked.is_some() {
        facts.push("locked".to_string());
    }
    if let Some(changed) = checkout.changed.filter(|&changed| changed > 0) {
        facts.push(format!("{changed} changed"));
    }
    facts.join(WORKTREE_FACT_SEPARATOR)
}

/// One checkout's row: `❯ ~/dev/app  main · this checkout`, the directory in
/// the accent when highlighted and the facts dim either way.
fn checkout_row(
    checkout: &WorktreeCheckout,
    current: bool,
    selected: bool,
    width: u16,
) -> Line<'static> {
    let accent = Style::new().fg(model_selected_color());
    let (marker, marker_style, path_style) = if selected {
        (HOOKS_MARKER, accent, accent.add_modifier(Modifier::BOLD))
    } else {
        ("  ", Style::default(), Style::new().fg(model_id_color()))
    };
    let mut spans = vec![
        Span::raw(MODEL_INDENT),
        Span::styled(marker.to_string(), marker_style),
        Span::styled(checkout.display.clone(), path_style),
    ];
    let facts = row_facts(checkout, current);
    if !facts.is_empty() {
        spans.push(Span::styled(
            format!("  {facts}"),
            Style::new().fg(model_meta_color()),
        ));
    }
    clamp_spans(spans, usize::from(width))
}

/// The highlighted checkout's details, said under the list: why it is
/// missing or locked, the newest conversation recorded in it, and the
/// commits only its detached HEAD reaches.
fn checkout_details(checkout: &WorktreeCheckout) -> String {
    let mut parts = Vec::new();
    if let Some(reason) = &checkout.worktree.prunable {
        parts.push(format!("Missing: {reason}."));
    }
    if let Some(reason) = checkout
        .worktree
        .locked
        .as_deref()
        .filter(|r| !r.is_empty())
    {
        parts.push(format!("Locked: {reason}."));
    }
    if let Some(conversation) = &checkout.conversation {
        parts.push(format!(
            "Latest conversation: \"{}\", {}.",
            conversation.preview, conversation.age
        ));
    }
    if checkout.unreachable > 0 {
        parts.push(format!("{} on no branch.", commits(checkout.unreachable)));
    }
    parts.join(" ")
}

/// The framed page as lines for the screen the page is on — on a terminal
/// `height` rows tall, the first of the screen's pages that fits
/// (`first_page_that_fits`). What [`render_worktree_page`] paints
/// (bottom-anchored) and `worktree_menu_rows` counts, so the reserved height
/// and the painted rows can never disagree. `height` is the terminal's, or
/// the region already reserved for the page, which builds the same page.
/// Empty when the page is closed.
#[must_use]
pub fn worktree_view_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    let Some(page) = app.worktree_page.as_ref() else {
        return Vec::new();
    };
    let Some(repo) = page.repo.as_ref() else {
        return framed(
            vec![
                title(width),
                dim(WORKTREE_READING, width),
                hint(WORKTREE_READING_HINT, width),
            ],
            width,
        );
    };
    match page.screen {
        WorktreeScreen::Reading => framed(
            vec![
                title(width),
                dim(WORKTREE_READING, width),
                hint(WORKTREE_READING_HINT, width),
            ],
            width,
        ),
        WorktreeScreen::Menu { selected } => menu_page(app, page, repo, selected, width, height),
        WorktreeScreen::Creating { .. } => framed(
            vec![
                here_header(repo, width),
                dim(
                    &format!("Creating a worktree at {}…", short_commit(&repo.head)),
                    width,
                ),
                hint(WORKTREE_CREATING_HINT, width),
            ],
            width,
        ),
        WorktreeScreen::Browse { selected } => browse_page(repo, selected, width, height),
        WorktreeScreen::Actions { row, selected } => {
            actions_page(app, page, repo, row, selected, width, height)
        }
        WorktreeScreen::Confirm { row, selected } => confirm_page(repo, row, selected, width),
        WorktreeScreen::Removing { row } => {
            let display = repo
                .checkouts
                .get(row)
                .map_or_else(String::new, |checkout| checkout.display.clone());
            framed(
                vec![
                    title(width),
                    dim(&format!("Removing {display}…"), width),
                    hint(WORKTREE_REMOVING_HINT, width),
                ],
                width,
            )
        }
    }
}

/// The menu: where the session is, what a new worktree takes and leaves,
/// the three choices, the highlighted one's description, git's words for a
/// failed creation, the hint. On a short terminal the description yields,
/// then the note, then where the session is.
fn menu_page(
    app: &App,
    page: &WorktreePage,
    repo: &WorktreeRepo,
    selected: usize,
    width: u16,
    height: u16,
) -> Vec<Line<'static>> {
    let mut note = format!(
        "A new worktree checks out {} with a detached HEAD.",
        short_commit(&repo.head)
    );
    if repo.changed > 0 {
        note.push_str(&format!(
            " The uncommitted changes here ({}) stay here.",
            files(repo.changed)
        ));
    }
    let rows = app.worktree_menu_rows();
    let description = match rows.get(selected).map(|row| row.item) {
        Some(WorktreeChoice::Continue) => {
            "Makes the worktree and carries this conversation into it. It stays saved here too."
                .to_string()
        }
        Some(WorktreeChoice::New) => {
            "Makes the worktree and starts a new conversation there.".to_string()
        }
        Some(WorktreeChoice::Browse) => format!(
            "{}: switch to one, copy its path, or remove it.",
            checkouts_phrase(repo.checkouts.len())
        ),
        None => String::new(),
    };
    let list = || numbered_rows(&rows, WorktreeChoice::label, selected, width);
    let closing = || vec![error_block(page, width), hint(WORKTREE_MENU_HINT, width)];
    first_page_that_fits(
        height,
        &[
            &|| {
                framed(
                    [
                        vec![here_header(repo, width), dim(&note, width), list()],
                        vec![dim(&description, width)],
                        closing(),
                    ]
                    .concat(),
                    width,
                )
            },
            &|| {
                framed(
                    [
                        vec![here_header(repo, width), dim(&note, width), list()],
                        closing(),
                    ]
                    .concat(),
                    width,
                )
            },
            &|| {
                framed(
                    [vec![here_header(repo, width), list()], closing()].concat(),
                    width,
                )
            },
            &|| framed([vec![title(width), list()], closing()].concat(), width),
        ],
    )
}

/// The repository's checkouts: the whole list with the highlighted one's
/// details, then without them; on a terminal too short for every row, a
/// window of as many rows as fit riding the highlight between the `↑`/`↓`
/// slots, down to the compact pages' three.
fn browse_page(
    repo: &WorktreeRepo,
    selected: usize,
    width: u16,
    height: u16,
) -> Vec<Line<'static>> {
    let len = repo.checkouts.len();
    let selected = selected.min(len.saturating_sub(1));
    let row = |i: usize| {
        let checkout = &repo.checkouts[i];
        checkout_row(
            checkout,
            checkout.worktree.path == repo.current,
            i == selected,
            width,
        )
    };
    let header = || {
        picker_header(
            WORKTREE_TITLE,
            &if len > 1 {
                format!("{}, the main one first.", checkouts_phrase(len))
            } else {
                format!("{}.", checkouts_phrase(len))
            },
            width,
        )
    };
    let details = || {
        repo.checkouts
            .get(selected)
            .map_or_else(Vec::new, |checkout| dim(&checkout_details(checkout), width))
    };
    let every_row = || (0..len).map(row).collect::<Vec<_>>();
    let window = |max: usize| {
        let (above, range, below) = list_window(len, selected, max);
        (above, range.map(row).collect::<Vec<_>>(), below)
    };
    // As many rows as the terminal leaves, between the title and the hint.
    let windowed = || {
        let max = usize::from(height).saturating_sub(WINDOW_CHROME).max(1);
        let (above, rows, below) = window(max);
        let mut lines = vec![model_rule(width)];
        lines.extend(title(width));
        lines.extend(model_compact_list(above, rows, below, width));
        lines.extend(hint(WORKTREE_BROWSE_HINT, width));
        lines.push(model_rule(width));
        lines
    };
    let title_line = super::header::page_title_line(WORKTREE_TITLE, width);
    let tail = hint(WORKTREE_BROWSE_HINT, width);
    first_page_that_fits(
        height,
        &[
            &|| {
                framed(
                    vec![
                        header(),
                        every_row(),
                        details(),
                        hint(WORKTREE_BROWSE_HINT, width),
                    ],
                    width,
                )
            },
            &|| {
                framed(
                    vec![header(), every_row(), hint(WORKTREE_BROWSE_HINT, width)],
                    width,
                )
            },
            &windowed,
            &|| compact_page(height, &title_line, &window, &tail, width),
        ],
    )
}

/// A checkout's actions: its directory and facts, the numbered actions with
/// the reasons some can't be taken, the highlighted one's description, git's
/// words for a failed removal, the hint. On a short terminal the description
/// yields, then the facts.
fn actions_page(
    app: &App,
    page: &WorktreePage,
    repo: &WorktreeRepo,
    row: usize,
    selected: usize,
    width: u16,
    height: u16,
) -> Vec<Line<'static>> {
    let Some(checkout) = repo.checkouts.get(row) else {
        return framed(
            vec![title(width), hint(WORKTREE_ACTIONS_HINT, width)],
            width,
        );
    };
    let current = checkout.worktree.path == repo.current;
    let facts = row_facts(checkout, current);
    let about = if facts.is_empty() {
        checkout.display.clone()
    } else {
        format!("{}{WORKTREE_FACT_SEPARATOR}{facts}", checkout.display)
    };
    let rows = app.worktree_action_rows(row);
    let description = match rows.get(selected).map(|listed| listed.item) {
        Some(WorktreeAction::Continue) => {
            "Moves the session to this checkout and carries this conversation on there.".to_string()
        }
        Some(WorktreeAction::Resume) => {
            checkout
                .conversation
                .as_ref()
                .map_or_else(String::new, |conversation| {
                    format!(
                        "Moves the session to this checkout and resumes \"{}\" ({}).",
                        conversation.preview, conversation.age
                    )
                })
        }
        Some(WorktreeAction::New) => {
            "Moves the session to this checkout and starts a new conversation there.".to_string()
        }
        Some(WorktreeAction::Copy) => format!(
            "Copies {} to the clipboard.",
            checkout.worktree.path.display()
        ),
        Some(WorktreeAction::Remove) if checkout.worktree.prunable.is_some() => {
            WORKTREE_FORGET_NOTE.to_string()
        }
        Some(WorktreeAction::Remove) => {
            "Deletes the checkout and its files; git refuses while it has modified or untracked \
             files."
                .to_string()
        }
        None => String::new(),
    };
    let list = || numbered_rows(&rows, WorktreeAction::label, selected, width);
    let closing = || vec![error_block(page, width), hint(WORKTREE_ACTIONS_HINT, width)];
    first_page_that_fits(
        height,
        &[
            &|| {
                framed(
                    [
                        vec![picker_header(WORKTREE_TITLE, &about, width), list()],
                        vec![dim(&description, width)],
                        closing(),
                    ]
                    .concat(),
                    width,
                )
            },
            &|| {
                framed(
                    [
                        vec![picker_header(WORKTREE_TITLE, &about, width), list()],
                        closing(),
                    ]
                    .concat(),
                    width,
                )
            },
            &|| framed([vec![title(width), list()], closing()].concat(), width),
        ],
    )
}

/// `Remove …?`: the directory, what goes with it, the commits that would be
/// lost, and the two answers with Cancel first. Whole on every terminal:
/// what a removal loses is the point of asking, so a short terminal flows
/// the page rather than shed it.
fn confirm_page(
    repo: &WorktreeRepo,
    row: usize,
    selected: usize,
    width: u16,
) -> Vec<Line<'static>> {
    let Some(checkout) = repo.checkouts.get(row) else {
        return framed(
            vec![title(width), hint(WORKTREE_CONFIRM_HINT, width)],
            width,
        );
    };
    let mut warnings = if checkout.worktree.prunable.is_some() {
        dim(WORKTREE_FORGET_NOTE, width)
    } else {
        dim(WORKTREE_REMOVE_WARNING, width)
    };
    if checkout.unreachable > 0 {
        warnings.extend(model_wrapped_rows(
            &format!(
                "{} on no branch would be lost.",
                commits(checkout.unreachable)
            ),
            ask_warning_color(),
            width,
        ));
    }
    let answers: Vec<Line<'static>> = WORKTREE_CONFIRM_ROWS
        .iter()
        .enumerate()
        .map(|(i, label)| numbered_row(i, label, None, i == selected, width))
        .collect();
    framed(
        vec![
            picker_header(WORKTREE_CONFIRM_TITLE, &checkout.display, width),
            warnings,
            answers,
            hint(WORKTREE_CONFIRM_HINT, width),
        ],
        width,
    )
}

/// The rows the page's own frame occupies — the built page's line count
/// ([`worktree_view_lines`]). What [`worktree_page_height`] reserves under
/// the strip, and what `render_live` hands [`render_worktree_page`].
pub(super) fn worktree_menu_rows(app: &App, width: u16, height: u16) -> u16 {
    u16::try_from(worktree_view_lines(app, width, height).len()).unwrap_or(u16::MAX)
}

/// The inline live-region height when the `/worktree` page is open, or
/// `None` when it isn't (the caller then falls back to `live_height`). Like
/// every sibling page it replaces the composer — and only the composer.
/// Clamped to the terminal height.
#[must_use]
pub fn worktree_page_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.worktree_page.as_ref()?;
    Some(super::layout::view_height(
        app,
        width,
        worktree_menu_rows(app, width, term_height),
        term_height,
    ))
}

/// Render the inline `/worktree` page into the live region, in place of the
/// composer — bottom-anchored, so a squeezed area keeps the rows, the hint
/// and the closing rule on screen while the skipped top flows into
/// scrollback (`docs/architecture/view-flow.md`). Pure — `render_live` paints
/// this. See `docs/sessions/worktree.md`.
pub fn render_worktree_page(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(
        area,
        buf,
        worktree_view_lines(app, area.width, area.height),
    );
}
