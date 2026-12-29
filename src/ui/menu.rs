//! The bands below the input box: the slash-command palette, its goal
//! controls, the arguments of an MCP prompt's command and the directories
//! under a `/cd`, the `@` file and `$` skill pickers, and the `?` shortcuts
//! overlay. See `docs/slash-commands/goal.md`, `docs/input/slash-skills.md`,
//! `docs/extensions/mcp-prompts.md`, `docs/sessions/cd.md`,
//! `docs/input/file-search.md`, `docs/input/skill-mentions.md` and
//! `docs/input/shortcuts.md`.

use super::theme::*;
use super::wrap::{clamp_spans, cols, ellipsize, truncate_cols, wrap_text};
use super::*;
use crate::app::{CdRows, PromptArguments};
use crate::mcp::ResourceMention;

/// How many rows the command palette occupies for `app` at `width`: 0 when
/// closed, otherwise **the built line count** of [`command_menu_lines`] — the
/// window over the matches (at most `MENU_MAX_COMMANDS`), wrapped-description
/// continuation rows included, and the `(n/total)` counter under them, never
/// more than `MENU_MAX_ROWS` (or a single placeholder row when the query
/// matches nothing). Height-is-the-line-count is the settings/model pickers'
/// rule (`docs/architecture/view-flow.md`): the reserved rows and the painted rows agree
/// by construction, which is what lets a long description *wrap* instead of
/// clipping at the width. [`live_height`] adds this; [`render_live`] paints
/// exactly this many rows.
#[must_use]
pub fn menu_rows(app: &App, width: u16) -> u16 {
    u16::try_from(command_menu_lines(app, width).len()).unwrap_or(u16::MAX)
}

/// The scroll offset (first visible match index) so a window of `max` rows keeps
/// `selected` visible: 0 while the selection fits the first window, then it
/// follows the selection toward the end, clamped so the last window sits flush
/// with the end.
#[must_use]
pub fn menu_window(len: usize, selected: usize, max: usize) -> usize {
    if max == 0 || len <= max || selected < max {
        0
    } else {
        (selected + 1 - max).min(len - max)
    }
}

/// The scroll offset (first visible match index) that keeps `selected`
/// **centered** in a window of `max` rows: the selection rides the middle row
/// (`max/2`) while there is room on both sides, so the user always sees as much
/// of the list *above and below* the highlight as fits — the "broad view" the
/// `/model` and `/login` pickers want, the `@` and `$` pickers below the box,
/// and the slash-command palette too (row-budgeted by `centered_window_rows`,
/// whose wrapped entries make each one a different height). Near the ends the
/// window can't center (there aren't enough rows on one side), so it anchors:
/// the top for the first `max/2` selections, the bottom (flush with the tail)
/// for the last. Clamped to `[0, len - max]`.
///
/// Unlike [`menu_window`] — which only scrolls once the selection would leave
/// the window, pinning it to whichever edge it exited — this recenters on every
/// move, which is what stops the highlight getting stuck against the bottom row
/// of a long model list.
#[must_use]
pub fn centered_window(len: usize, selected: usize, max: usize) -> usize {
    if max == 0 || len <= max {
        return 0;
    }
    // Put the selection on the middle row, then clamp so the window never runs
    // off either end (`len - max` is safe: `len > max` here).
    selected.saturating_sub(max / 2).min(len - max)
}

/// The window of variable-height entries (entry `i` painting `heights[i]`
/// rows) that keeps `selected` **centered** inside a budget of `max_rows`
/// painted rows and at most `max_entries` entries — [`centered_window`] for
/// the palette's wrapped entries, returned as the visible `(start, end)`
/// entry range. Whole entries only, balanced by *rows*: each step adds the
/// next entry on whichever side of the selection holds fewer rows so far
/// (above on a tie, which is where `centered_window`'s middle row leaves the
/// odd row), and a side that has run out of entries — or whose next entry
/// no longer fits — leaves the rest of the budget to the other, which is
/// what anchors the window at the top and flush with the tail; the window
/// stops growing at whichever limit it reaches first. With uniform heights
/// this is [`centered_window`] over the `max_rows / height` whole entries
/// the budget holds (or `max_entries`, when that is fewer), exactly; a lone
/// entry taller than the whole budget still windows alone (the caller trims
/// its rows to the budget).
pub(super) fn centered_window_rows(
    heights: &[usize],
    selected: usize,
    max_rows: usize,
    max_entries: usize,
) -> (usize, usize) {
    if heights.is_empty() || max_rows == 0 || max_entries == 0 {
        return (0, 0);
    }
    let selected = selected.min(heights.len() - 1);
    let (mut start, mut end) = (selected, selected + 1);
    let (mut above, mut below) = (0, 0);
    loop {
        let rows = heights[selected] + above + below;
        let room = end - start < max_entries;
        let fits = |i: usize| room && rows + heights[i] <= max_rows;
        let up = start > 0 && fits(start - 1);
        let down = end < heights.len() && fits(end);
        if !(up || down) {
            return (start, end);
        }
        // The side holding fewer rows grows first (above on a tie); a side
        // that can't grow hands its turn to the other.
        if up && (above <= below || !down) {
            start -= 1;
            above += heights[start];
        } else {
            below += heights[end];
            end += 1;
        }
    }
}

/// A band's lone placeholder row — `No matching commands`, `Searching…` —
/// dim, and inset by [`MENU_INDENT`] so it says so in the column the names
/// would have filled rather than in the marker's gutter.
fn placeholder_line(text: &str) -> Line<'static> {
    Line::from(vec![
        Span::raw(MENU_INDENT),
        Span::styled(text.to_string(), Style::new().fg(menu_dim_color())),
    ])
}

/// Command names and argument choices share the same marker and emphasis.
fn menu_row_head(selected: bool) -> (Span<'static>, Style) {
    let (marker, color) = if selected {
        (MENU_MARKER, menu_selected_color())
    } else {
        (MENU_INDENT, menu_dim_color())
    };
    let style = Style::new().fg(color);
    let name_style = if selected {
        style.add_modifier(Modifier::BOLD)
    } else {
        style
    };
    (Span::styled(marker, style), name_style)
}

/// One palette entry's rows: the [`MENU_MARKER`] on the selected entry (the
/// others open on [`MENU_INDENT`], its width in spaces, so every name starts in
/// one column), `/name` padded out to [`MENU_DESC_COL`], then its description
/// **word-wrapped** to the room past that column — a description wider than the
/// terminal continues on rows indented to the same column instead of being
/// silently cut (nothing the palette says is lost at a narrow width). The
/// selected entry also lights up whole in cyan, continuation rows included
/// (name bold), the others dimmed grey — the marker saying which row Enter
/// runs where the colour cannot. No background bar. A width with no
/// description room at all degrades to the marker and the name alone.
fn menu_row_lines(cmd: &SlashCommand, selected: bool, width: u16) -> Vec<Line<'static>> {
    let name = format!("/{}", cmd.name);
    let (marker_span, name_style) = menu_row_head(selected);
    let desc_style = marker_span.style;
    let marker = marker_span.content.as_ref();
    // Pad the name out to the description column so descriptions line up.
    let pad = " ".repeat(
        MENU_DESC_COL
            .saturating_sub(cols(marker) + cols(&name))
            .max(1),
    );
    let desc_width = (width as usize).saturating_sub(MENU_DESC_COL);
    if desc_width == 0 {
        // Too narrow for a description column at all: the marker and the
        // name (the file picker's marker-and-name degradation), `…`-cut to
        // the room left — codex's popup ellipsizes the name the same way
        // (`/statuslin…`).
        let room = (width as usize).saturating_sub(cols(marker)).max(1);
        return vec![Line::from(vec![
            marker_span,
            Span::styled(ellipsize(&name, room), name_style),
        ])];
    }
    let mut rows = wrap_text(&cmd.description, desc_width as u16).into_iter();
    let first = rows.next().unwrap_or_default();
    let mut lines = vec![Line::from(vec![
        marker_span,
        Span::styled(name, name_style),
        Span::raw(pad),
        Span::styled(first, desc_style),
    ])];
    lines.extend(rows.map(|row| {
        Line::from(vec![
            Span::raw(" ".repeat(MENU_DESC_COL)),
            Span::styled(row, desc_style),
        ])
    }));
    lines
}

/// A skill's or an MCP prompt's palette entry: [`clipped_row`], its
/// description led by the `label` that tells it from a command
/// (`docs/input/slash-skills.md`, `docs/extensions/mcp-prompts.md`).
fn menu_labelled_line(
    cmd: &SlashCommand,
    label: &str,
    column: usize,
    selected: bool,
    width: u16,
) -> Line<'static> {
    let (marker, name_style) = menu_row_head(selected);
    let name = vec![Span::styled(format!("/{}", cmd.name), name_style)];
    clipped_row(marker, name, label, &cmd.description, column, width)
}

/// The column the labels of what MCP servers offer start at, prompts and
/// skills: the user's own skills', or past the longest name where that is too
/// long for it. Every name opens on a server's, so many are, and the labels
/// stay in line only by moving together. One that takes over half the row
/// doesn't count, and moves its own alone.
fn served_desc_col(matches: &[&SlashCommand], width: u16) -> usize {
    let longest = matches
        .iter()
        .filter(|cmd| {
            matches!(
                cmd.effect,
                CommandEffect::McpPrompt(_) | CommandEffect::McpSkill
            )
        })
        .map(|cmd| cols(MENU_MARKER) + cols("/") + cols(&cmd.name))
        .filter(|named| named * 2 <= usize::from(width))
        .max()
        .unwrap_or(0);
    column_past(longest, MENU_DESC_COL)
}

/// The column that follows a name `named` columns wide, marker included:
/// `column`, or past a name too long for it.
fn column_past(named: usize, column: usize) -> usize {
    if named < column {
        column
    } else {
        named + FILE_MENU_GAP
    }
}

/// A row held to one line, where a command's ([`menu_row_lines`]) wraps: a
/// skill's and an MCP prompt's in the palette, `label` ahead of the
/// description, and a skill's in the `$` picker. The description was written
/// for the model, or by whoever runs the server, and may run to several
/// sentences, so it ends on `…` at the edge rather than wrapping the rows
/// around it out of the band, and goes whole where the label has no room. The
/// name is what the user came for: one wider than `column` (a plugin's,
/// `commit-commands:commit-push-pr`) moves its description along instead of
/// losing characters to it, and only a terminal narrower than the name cuts it.
fn clipped_row(
    marker: Span<'static>,
    name: Vec<Span<'static>>,
    label: &str,
    description: &str,
    column: usize,
    width: u16,
) -> Line<'static> {
    let desc_style = marker.style;
    let mut row = vec![marker];
    row.extend(name);
    let named: usize = row.iter().map(|span| cols(&span.content)).sum();
    let desc_col = column_past(named, column);
    let desc_room = usize::from(width).saturating_sub(desc_col);
    // A prompt may come without a description, and its label then ends the row.
    let desc = format!("{label}{description}");
    let desc = desc.trim_end();
    let desc = if cols(desc) <= desc_room {
        desc.to_string()
    } else {
        // The `…` sits against the last word kept, never alone or beside
        // part of the label.
        let head = truncate_cols(desc, desc_room.saturating_sub(1));
        let head = head.trim_end();
        if head.is_empty() || !head.starts_with(label.trim_end()) {
            String::new()
        } else {
            format!("{head}{TOOL_HEADER_ELLIPSIS}")
        }
    };
    if desc.is_empty() {
        return super::wrap::clamp_spans(row, usize::from(width));
    }
    row.push(Span::raw(" ".repeat(desc_col - named)));
    row.push(Span::styled(desc, desc_style));
    Line::from(row)
}

/// The rows naming the arguments of the prompt command being typed, the one
/// the caret is on marked: whether each must be given, then what it is.
fn prompt_argument_lines(prompt: &PromptArguments, width: u16) -> Vec<Line<'static>> {
    let arguments = prompt.arguments();
    let total = usize::from(width);
    let name_col = arguments
        .iter()
        .map(|argument| cols(&argument.name))
        .max()
        .unwrap_or(0)
        .min(total / 2);
    let first = centered_window(arguments.len(), prompt.selected, MENU_MAX_COMMANDS);
    let mut lines: Vec<Line<'static>> = arguments
        .iter()
        .enumerate()
        .skip(first)
        .take(MENU_MAX_COMMANDS)
        .map(|(index, argument)| {
            let (marker, name_style) = menu_row_head(index == prompt.selected);
            let style = marker.style;
            let name = ellipsize(&argument.name, name_col);
            let pad = " ".repeat(name_col - cols(&name) + FILE_MENU_GAP);
            let mut what = if argument.required {
                MENU_ARGUMENT_REQUIRED.to_string()
            } else {
                MENU_ARGUMENT_OPTIONAL.to_string()
            };
            for (at, word) in argument.description.split_whitespace().enumerate() {
                what.push_str(if at == 0 { FOOTER_SEPARATOR } else { " " });
                what.push_str(word);
            }
            let room = total.saturating_sub(cols(MENU_MARKER) + name_col + FILE_MENU_GAP);
            clamp_spans(
                vec![
                    marker,
                    Span::styled(name, name_style),
                    Span::raw(pad),
                    Span::styled(ellipsize(&what, room), style),
                ],
                total,
            )
        })
        .collect();
    lines.extend(menu_counter_line(prompt.selected, arguments.len(), width));
    lines
}

/// The directories a `/cd` can go on to, each with the `/` Tab writes in
/// after it (`docs/sessions/cd.md`). None is marked until ↑/↓ pick one, and
/// the counter says 0: Enter goes where the path says until then.
fn directory_lines(rows: &CdRows<'_>, width: u16) -> Vec<Line<'static>> {
    let total = rows.names.len();
    let room = usize::from(width).saturating_sub(cols(MENU_MARKER));
    let first = centered_window(total, rows.picked.unwrap_or(0), MENU_MAX_COMMANDS);
    let mut lines: Vec<Line<'static>> = rows
        .names
        .iter()
        .enumerate()
        .skip(first)
        .take(MENU_MAX_COMMANDS)
        .map(|(index, name)| {
            let (marker, style) = menu_row_head(rows.picked == Some(index));
            let name = ellipsize(&format!("{name}/"), room);
            clamp_spans(vec![marker, Span::styled(name, style)], usize::from(width))
        })
        .collect();
    let picked = rows.picked.map_or(0, |row| row + 1);
    let partial = if rows.truncated {
        FILE_MENU_PARTIAL_MARK
    } else {
        ""
    };
    lines.extend(counter_line(format!("({picked}/{total}{partial})"), width));
    lines
}

/// The palette's dim `(n/total)` counter: which match the highlight is on,
/// of how many — the pickers' counter (`docs/architecture/view-flow.md` *A picker's
/// page*), hanging under the command names at [`MENU_INDENT`] the way
/// theirs hangs under their rows' names. `None` on a terminal too narrow to
/// hold it whole, since a count cut at the edge would misread (`(1/2` for
/// one of twenty-one).
fn menu_counter_line(selected: usize, total: usize, width: u16) -> Option<Line<'static>> {
    counter_line(format!("({}/{total})", selected + 1), width)
}

/// A band's dim counter row: `counter` hanging at [`MENU_INDENT`] under the
/// names, or `None` where the width cannot hold it whole.
fn counter_line(counter: String, width: u16) -> Option<Line<'static>> {
    (cols(MENU_INDENT) + cols(&counter) <= usize::from(width)).then(|| {
        Line::from(vec![
            Span::raw(MENU_INDENT),
            Span::styled(counter, Style::new().fg(menu_dim_color())),
        ])
    })
}

/// The styled lines for the open command palette: the session's commands
/// ([`App::commands`] — the active model's speed-tier rows, the user's
/// skills and the MCP servers' prompts included) filtered by the query, a
/// command's description **wrapped** to the width and a skill's or a prompt's
/// cut to its one row, windowed by
/// `centered_window_rows` to keep the selection **centered** among at most
/// `MENU_MAX_COMMANDS` of them — the `/model` and `/resume` lists' rule, so
/// the commands above *and* below the highlight stay in view as it scrolls —
/// over the `(n/total)` counter saying where the highlight is and how many
/// commands match. At widths where every description fits its row that is
/// five rows of commands; where descriptions wrap the window shows fewer
/// *whole* commands (scrolling reveals the rest) rather than clipping text
/// or growing the band past `MENU_MAX_ROWS`; or a single dim placeholder
/// when nothing matches, saying why when it is an MCP prompt that can't run.
/// The band's other lists are the goal's controls, the arguments of a prompt
/// being typed and the directories under a `/cd`. Empty when the palette is
/// closed.
#[must_use]
pub fn command_menu_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    // Codex offers the goal controls as bare words in the same band.
    if let Some(menu) = app.goal_completions() {
        let mut lines = Vec::with_capacity(menu.choices.len() + 1);
        for (index, control) in menu.choices.iter().enumerate() {
            let (marker, style) = menu_row_head(index == menu.selected);
            lines.push(clamp_spans(
                vec![marker, Span::styled(control.word(), style)],
                usize::from(width),
            ));
        }
        lines.extend(menu_counter_line(menu.selected, menu.choices.len(), width));
        return lines;
    }
    if let Some(prompt) = app.prompt_arguments() {
        return prompt_argument_lines(&prompt, width);
    }
    if let Some(rows) = app.cd_rows() {
        return directory_lines(&rows, width);
    }
    let Some(menu) = &app.command_menu else {
        return Vec::new();
    };
    let Some(query) = command_query(app.input.text()) else {
        return Vec::new();
    };
    let commands = app.commands();
    let matches = matching_commands(&commands, query);
    if matches.is_empty() {
        let room = usize::from(width).saturating_sub(cols(MENU_INDENT)).max(1);
        return vec![app.prompt_refusal().map_or_else(
            || placeholder_line(MENU_NO_MATCH),
            |why| placeholder_line(&ellipsize(&why, room)),
        )];
    }
    // The commands' rows: the band's ceiling less the counter's row.
    let max_rows = usize::from(MENU_MAX_ROWS) - 1;
    // A skill or a prompt is always one row, so only the window's are built:
    // a server may list thousands.
    let heights: Vec<usize> = matches
        .iter()
        .map(|cmd| match cmd.effect {
            CommandEffect::Skill | CommandEffect::McpSkill | CommandEffect::McpPrompt(_) => 1,
            _ => menu_row_lines(cmd, false, width).len(),
        })
        .collect();
    let served_col = served_desc_col(&matches, width);
    let (start, end) = centered_window_rows(&heights, menu.selected, max_rows, MENU_MAX_COMMANDS);
    // `take(max_rows)` only ever bites on a lone entry taller than the whole
    // budget (a degenerately narrow terminal): its first rows show.
    let mut lines: Vec<Line<'static>> = matches
        .iter()
        .enumerate()
        .skip(start)
        .take(end.saturating_sub(start))
        .flat_map(|(i, cmd)| {
            let selected = i == menu.selected;
            let labelled = |label, col| vec![menu_labelled_line(cmd, label, col, selected, width)];
            match cmd.effect {
                CommandEffect::Skill => labelled(MENU_SKILL_LABEL, MENU_DESC_COL),
                CommandEffect::McpSkill => labelled(MENU_MCP_SKILL_LABEL, served_col),
                CommandEffect::McpPrompt(_) => labelled(MENU_PROMPT_LABEL, served_col),
                _ => menu_row_lines(cmd, selected, width),
            }
        })
        .take(max_rows)
        .collect();
    let selected = menu.selected.min(matches.len() - 1);
    lines.extend(menu_counter_line(selected, matches.len(), width));
    lines
}

/// How many rows the `@` file picker occupies for `app` at `width`: **the
/// built line count** of [`file_menu_lines`] — 0 when closed, one placeholder
/// row while searching / when nothing matched, else the matches capped at
/// `FILE_MENU_MAX_ROWS` (longer lists scroll) and the `(n/total)` counter
/// under them, which a terminal too narrow to hold it whole goes without.
/// Height-is-the-line-count is [`menu_rows`]' rule: [`live_height`] adds this
/// via [`band_rows`] and [`render_live`] paints exactly this many rows, so the
/// two agree by construction. See `docs/input/file-search.md`.
#[must_use]
pub fn file_menu_rows(app: &App, width: u16) -> u16 {
    u16::try_from(file_menu_lines(app, width).len()).unwrap_or(u16::MAX)
}

/// Append `text` to `spans`, bolding the characters the query matched: a
/// character at local byte `off` is emphasized when `base_off + off` appears in
/// `indices` (the byte offsets in the *whole* match path). Splitting a path
/// into name/parent columns reorders its pieces, so each column passes its own
/// `base_off` and the highlight follows the characters wherever they land
/// (truncation keeps the surviving prefix's offsets, so it stays aligned).
fn file_menu_highlight(
    spans: &mut Vec<Span<'static>>,
    text: &str,
    base_off: usize,
    indices: &[usize],
    normal: Style,
    matched: Style,
) {
    let mut run = String::new();
    let mut run_matched = false;
    for (off, ch) in text.char_indices() {
        let is_match = indices.binary_search(&(base_off + off)).is_ok();
        if !run.is_empty() && is_match != run_matched {
            let style = if run_matched { matched } else { normal };
            spans.push(Span::styled(std::mem::take(&mut run), style));
        }
        run_matched = is_match;
        run.push(ch);
    }
    if !run.is_empty() {
        let style = if run_matched { matched } else { normal };
        spans.push(Span::styled(run, style));
    }
}

/// [`file_menu_highlight`] for a `piece` of a path with `room` columns to
/// itself: a wider one is cut ([`ellipsize`]), its `…` no character of the
/// path and so never bold. Returns the columns taken.
fn file_menu_piece(
    spans: &mut Vec<Span<'static>>,
    piece: &str,
    room: usize,
    base_off: usize,
    indices: &[usize],
    normal: Style,
    matched: Style,
) -> usize {
    let shown = ellipsize(piece, room);
    let kept = if shown == piece {
        piece
    } else {
        shown.trim_end_matches(TOOL_HEADER_ELLIPSIS)
    };
    file_menu_highlight(spans, kept, base_off, indices, normal, matched);
    if kept.len() < shown.len() {
        spans.push(Span::styled(TOOL_HEADER_ELLIPSIS, normal));
    }
    cols(&shown)
}

/// What a file-picker row says of one entry, its characters the query matched
/// as byte offsets counted from where each piece begins in what was matched.
struct FileMenuEntry<'m> {
    name: &'m str,
    name_start: usize,
    /// Where it is: empty for an entry of the workspace's own folder.
    place: &'m str,
    kind: &'static str,
    matched: &'m [usize],
}

/// One file-picker row — the codex-style columns:
///
/// ```text
/// → public      ./                                          Dir
///   cv.pdf      public/assets/                              File
///   readme      docs:lib://readme                           MCP
/// ```
///
/// The `→ ` marker on the selected row (the rest indent by its width), the
/// entry's *name*, its parent directory (`./` for a root-level entry, deeper
/// parents truncated to the column) or the server and URI of a resource, and
/// the `File`/`Dir`/`MCP` kind label pinned at the right edge
/// (`width − FILE_MENU_TYPE_WIDTH`). `name_col` is the shared
/// name-column width — the widest visible name plus [`FILE_MENU_GAP`], computed
/// by [`file_menu_lines`] so the parent column aligns across rows. The selected
/// row lights up cyan like the palette, the rest dim, and the characters the
/// query matched, worked out by [`file_menu_lines`] for the rows it draws, stay
/// bolded across the split columns. A width too narrow for the columns
/// degrades to marker + name alone.
fn file_menu_row(
    entry: &FileMenuEntry<'_>,
    selected: bool,
    name_col: usize,
    width: u16,
) -> Line<'static> {
    let color = if selected {
        menu_selected_color()
    } else {
        menu_dim_color()
    };
    let base = Style::new().fg(color);
    let matched = base.add_modifier(Modifier::BOLD);
    let marker = if selected { MENU_MARKER } else { MENU_INDENT };
    let mut spans = vec![Span::styled(marker, base)];
    let avail = (width as usize).saturating_sub(cols(marker));
    // Too narrow for the parent/kind columns: just the name.
    let columned = avail >= name_col + FILE_MENU_TYPE_WIDTH;
    let named = file_menu_piece(
        &mut spans,
        entry.name,
        if columned { name_col } else { avail },
        entry.name_start,
        entry.matched,
        base,
        matched,
    );
    if !columned {
        return Line::from(spans);
    }
    spans.push(Span::styled(" ".repeat(name_col - named), base));
    let dir_w = avail - name_col - FILE_MENU_TYPE_WIDTH;
    if entry.place.is_empty() {
        // Root-level: a synthesized `./` no match byte can land on.
        let root = truncate_cols(FILE_MENU_ROOT_DIR, dir_w);
        let pad = " ".repeat(dir_w - cols(&root));
        spans.push(Span::styled(format!("{root}{pad}"), base));
    } else {
        // Clear of the kind beside it.
        let room = dir_w.saturating_sub(FILE_MENU_GAP);
        let shown = file_menu_piece(
            &mut spans,
            entry.place,
            room,
            0,
            entry.matched,
            base,
            matched,
        );
        spans.push(Span::styled(" ".repeat(dir_w - shown), base));
    }
    spans.push(Span::styled(entry.kind, base));
    Line::from(spans)
}

/// [`file_menu_row`] for a file or a folder.
fn file_row(
    file: &FileMatch,
    query: &str,
    selected: bool,
    name_col: usize,
    width: u16,
) -> Line<'static> {
    // What to bold, worked out for this row alone: a match keeps no
    // positions, since the list holds every match the walk found and only
    // these few are ever drawn. A row the query no longer matches — the last
    // search's, awaiting the next — bolds nothing.
    let matched = matched_in(query, &file.path);
    let entry = FileMenuEntry {
        name: file.name(),
        name_start: file.name_start(),
        place: file.parent(),
        kind: if file.is_dir() {
            FILE_MENU_DIR_LABEL
        } else {
            FILE_MENU_FILE_LABEL
        },
        matched: &matched,
    };
    file_menu_row(&entry, selected, name_col, width)
}

/// [`file_menu_row`] for an MCP server's resource: what it is called, `name`
/// as the column has room for it, over the server and URI a message names it
/// by. The query is found in the second where it can be, else in the first.
fn resource_row(
    resource: &ResourceMention,
    name: &str,
    query: &str,
    selected: bool,
    name_col: usize,
    width: u16,
) -> Line<'static> {
    let in_target = matched_in(query, &resource.target);
    let (matched, name_start) = if in_target.is_empty() {
        // The two pieces share one set of offsets: these are the name's, and
        // no character of the other's is among them.
        let past = resource.target.len();
        let kept = name.trim_end_matches(TOOL_HEADER_ELLIPSIS).len();
        let in_name = matched_in(query, &resource.label).into_iter();
        let shown = in_name.filter(|at| *at < kept).map(|at| past + at);
        (shown.collect(), past)
    } else {
        (in_target, resource.target.len())
    };
    let entry = FileMenuEntry {
        name,
        name_start,
        place: &resource.target,
        kind: FILE_MENU_RESOURCE_LABEL,
        matched: &matched,
    };
    file_menu_row(&entry, selected, name_col, width)
}

/// Where the characters of `text` are that `query` matched.
fn matched_in(query: &str, text: &str) -> Vec<usize> {
    crate::file_search::fuzzy_match(query, text)
        .map(|(_, indices)| indices)
        .unwrap_or_default()
}

/// The styled lines for the open file picker: a *Searching…* / *No matching
/// files* placeholder while the band has no matches, else the file rows
/// windowed by [`centered_window`] — the `/` palette's window, so the
/// highlight rides the middle row and the files above *and* below it stay in
/// view — and capped at `FILE_MENU_MAX_ROWS`, over the palette's dim
/// `(n/total)` counter: which match is highlighted, of how many the search
/// found (every match, `docs/input/file-search.md`) — the total closed by
/// `FILE_MENU_PARTIAL_MARK` when the walk stopped at its cap, the list then
/// being only part of the workspace. Empty when the picker is closed.
#[must_use]
pub fn file_menu_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    let Some(fs) = &app.file_search else {
        return Vec::new();
    };
    if fs.is_empty() {
        let text = if fs.waiting {
            FILE_MENU_SEARCHING
        } else {
            FILE_MENU_NO_MATCH
        };
        return vec![placeholder_line(text)];
    }
    let max = FILE_MENU_MAX_ROWS as usize;
    let first = centered_window(fs.len(), fs.selected, max);
    let past = (first + max).min(fs.len());
    let files = &fs.matches[first.min(fs.matches.len())..past.min(fs.matches.len())];
    // The resources go on where the files end; a title is a sentence at
    // times, and leaves the columns their room.
    let from = |row: usize| row.saturating_sub(fs.matches.len());
    let most = usize::from(width) / 2;
    let resources: Vec<(&ResourceMention, String)> = fs.resources[from(first)..from(past)]
        .iter()
        .map(|resource| (resource, ellipsize(&resource.label, most)))
        .collect();
    // The shared name-column width: the widest *visible* name + the gap, so
    // the parent column starts at the same place on every shown row.
    let names = files.iter().map(|file| cols(file.name()));
    let widest = names
        .chain(resources.iter().map(|(_, name)| cols(name)))
        .max();
    let name_col = widest.unwrap_or(0) + FILE_MENU_GAP;
    let mut lines: Vec<Line<'static>> = Vec::with_capacity(max + 1);
    for file in files {
        let selected = first + lines.len() == fs.selected;
        lines.push(file_row(file, &fs.query, selected, name_col, width));
    }
    for (resource, name) in resources {
        let selected = first + lines.len() == fs.selected;
        lines.push(resource_row(
            resource, &name, &fs.query, selected, name_col, width,
        ));
    }
    let selected = fs.selected.min(fs.len() - 1);
    let partial = if fs.truncated {
        FILE_MENU_PARTIAL_MARK
    } else {
        ""
    };
    let counter = format!("({}/{}{partial})", selected + 1, fs.len());
    lines.extend(counter_line(counter, width));
    lines
}

/// How many rows the `$` skill picker occupies for `app` at `width`: **the
/// built line count** of [`skill_menu_lines`] — 0 when closed (which
/// includes the cursor having *left* the mention, since the matches derive
/// from the live token, [`App::skill_band_active`]), one placeholder row when
/// the query matches no skill, else the matches capped at
/// `SKILL_MENU_MAX_ROWS` (longer lists scroll) and the `(n/total)` counter
/// under them, which a terminal too narrow to hold it whole goes without.
/// Height-is-the-line-count is [`menu_rows`]' rule: [`live_height`] adds
/// this via [`band_rows`] and [`render_live`] paints exactly this many rows,
/// so the two agree by construction. See `docs/input/skill-mentions.md`.
#[must_use]
pub fn skill_menu_rows(app: &App, width: u16) -> u16 {
    u16::try_from(skill_menu_lines(app, width).len()).unwrap_or(u16::MAX)
}

/// One skill-picker row, the palette's own ([`clipped_row`]): the skill as the
/// message will say it, `$name`, then its description. Every row here is a
/// skill, so only an MCP server's wears a label, which says it is one:
///
/// ```text
///   $dataviz                 Generate or edit charts for websites, games,…
/// → $skill-creator           Create or update a skill
///   $docs:pdf                [MCP] Fill in PDF forms
/// ```
///
/// The characters the query matched are bold in every row. With no query to
/// match, the selected name is bold whole, as a command's is.
fn skill_menu_row(m: &crate::skills::SkillMatch, selected: bool, width: u16) -> Line<'static> {
    let (marker, name_style) = menu_row_head(selected);
    let sigil = crate::skills::SKILL_MENTION_PREFIX;
    let name = if m.indices.is_empty() {
        vec![Span::styled(format!("{sigil}{}", m.name), name_style)]
    } else {
        let base = marker.style;
        let matched = base.add_modifier(Modifier::BOLD);
        let mut name = vec![Span::styled(sigil.to_string(), base)];
        file_menu_highlight(&mut name, &m.name, 0, &m.indices, base, matched);
        name
    };
    let label = if m.served { MENU_PROMPT_LABEL } else { "" };
    clipped_row(marker, name, label, &m.description, MENU_DESC_COL, width)
}

/// The styled lines for the open skill picker: a *No matching skills*
/// placeholder when the query misses, else the skill rows windowed by
/// [`centered_window`] — the `/` palette's window, so the highlight rides
/// the middle row and the skills above *and* below it stay in view — and
/// capped at `SKILL_MENU_MAX_ROWS`, over the palette's dim `(n/total)`
/// counter: which match is highlighted, of how many the query matched.
/// Empty when the band is closed (or the cursor has left the mention). See
/// `docs/input/skill-mentions.md`.
#[must_use]
pub fn skill_menu_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    if !app.skill_band_active() {
        return Vec::new();
    }
    let matches = app.skill_matches();
    if matches.is_empty() {
        return vec![placeholder_line(SKILL_MENU_NO_MATCH)];
    }
    let selected = app
        .skill_picker
        .as_ref()
        .map_or(0, |picker| picker.selected);
    let max = SKILL_MENU_MAX_ROWS as usize;
    let offset = centered_window(matches.len(), selected, max);
    let visible = &matches[offset..(offset + max).min(matches.len())];
    let mut lines: Vec<Line<'static>> = visible
        .iter()
        .enumerate()
        .map(|(i, m)| skill_menu_row(m, offset + i == selected, width))
        .collect();
    lines.extend(menu_counter_line(
        selected.min(matches.len() - 1),
        matches.len(),
        width,
    ));
    lines
}

/// How many rows the `?` shortcuts band asks for, for `app` at `width`: 0
/// when closed, otherwise **the built line count** of the whole band
/// ([`shortcuts_lines`] with no height to cut it to) — as many columns as
/// `width` holds whole, and so as few rows as fit (`docs/input/shortcuts.md`).
/// [`live_height`] adds this (via its band parameter); [`render_live`] paints
/// exactly this many rows wherever the terminal has them — the two agree by
/// construction, like [`menu_rows`] — and on a terminal too short for them it
/// paints the rows it was given, the last one counting what did not fit.
#[must_use]
pub fn shortcuts_rows(app: &App, width: u16) -> u16 {
    if !app.shortcuts_open {
        return 0;
    }
    let lines = shortcuts_for_app(app, width, u16::MAX);
    u16::try_from(lines.len()).unwrap_or(u16::MAX)
}

/// Total rows of the band below the input box: the slash-command palette, the
/// `?` shortcuts overview, the `@` file picker, *or* the `$` skill picker
/// (mutually exclusive — the palette needs a `/token`, the shortcuts an empty
/// composer, and each picker its own sigil opening the token, so at most one
/// term is non-zero). `width` sizes the palette's wrapped descriptions
/// ([`menu_rows`]) and the shortcuts' columns ([`shortcuts_rows`]). The
/// **one** band-height sum shared by [`render_live`], [`cursor_position`],
/// and the boundary's `live_region_height`, so the three can never drift.
#[must_use]
pub fn band_rows(app: &App, width: u16) -> u16 {
    menu_rows(app, width)
        + shortcuts_rows(app, width)
        + file_menu_rows(app, width)
        + skill_menu_rows(app, width)
}

/// What the entries that follow the context say now.
#[derive(Clone, Copy)]
struct ShortcutState {
    turn: ShortcutTurn,
    /// Whether Tab would take the message suggested in the empty box
    /// (`docs/input/prompt-suggestion.md`).
    suggested: bool,
}

/// Both Esc and Ctrl+C interrupt a running goal. On other turns only
/// Esc interrupts. While idle Esc can also offer to edit a prior message.
#[derive(Clone, Copy)]
enum ShortcutTurn {
    Idle,
    Backtrack,
    Running,
    Goal,
}

impl ShortcutTurn {
    /// Every state, for the widest text an entry can show.
    const ALL: [Self; 4] = [Self::Idle, Self::Backtrack, Self::Running, Self::Goal];

    fn new(turn_active: bool, can_backtrack: bool) -> Self {
        if turn_active {
            Self::Running
        } else if can_backtrack {
            Self::Backtrack
        } else {
            Self::Idle
        }
    }
}

/// A label without its leading ` for` / ` to` — ` for commands` →
/// ` commands`, ` to search history` → ` search history` — the terse
/// wording a narrow terminal gets when the full one would cost the band its
/// second column (`docs/input/shortcuts.md`). Every label leads with one
/// (`every_label_leads_with_a_connective_the_terse_wording_drops`); one that
/// did not would keep its words.
fn terse_label(label: &'static str) -> &'static str {
    [" for", " to"]
        .into_iter()
        .find_map(|connective| {
            label
                .strip_prefix(connective)
                .filter(|rest| rest.starts_with(' '))
        })
        .unwrap_or(label)
}

/// The text a `SHORTCUTS` entry shows in a context state, in the full or
/// the terse wording.
fn shortcut_text(
    entry: (&'static str, &'static str),
    state: ShortcutState,
    terse: bool,
) -> (&'static str, &'static str) {
    let (key, label) = match (entry.0, state.turn) {
        ("tab", _) if state.suggested => SHORTCUTS_SUGGESTION,
        ("esc", ShortcutTurn::Running | ShortcutTurn::Goal) => SHORTCUTS_INTERRUPT,
        ("esc", ShortcutTurn::Backtrack) => SHORTCUTS_BACKTRACK,
        ("ctrl+c", ShortcutTurn::Goal) => (entry.0, SHORTCUTS_INTERRUPT.1),
        _ => entry,
    };
    (key, if terse { terse_label(label) } else { label })
}

/// The widest text a `SHORTCUTS` entry ever shows in a wording, over every
/// context state — what a column holding it is sized by, so a context swap
/// under an open band never slides the columns after it.
fn shortcut_widest(entry: (&'static str, &'static str), terse: bool) -> usize {
    ShortcutTurn::ALL
        .into_iter()
        .flat_map(|turn| [false, true].map(|suggested| ShortcutState { turn, suggested }))
        .map(|state| {
            let (key, label) = shortcut_text(entry, state, terse);
            cols(key) + cols(label)
        })
        .max()
        .unwrap_or(0)
}

/// How the `?` band lays its entries out at one terminal width
/// (`docs/input/shortcuts.md`): the `SHORTCUTS` entries run **down** each column
/// in order (column-major, like `ls`), the first columns one entry longer
/// when the count does not divide; a column is as wide as the widest text
/// any of its entries ever shows; two columns sit `gutter` blank columns
/// apart; and the labels keep their `for`/`to` unless `terse`.
struct ShortcutsGrid {
    /// The `SHORTCUTS` indices each column holds, top to bottom.
    columns: Vec<Range<usize>>,
    /// Each column's width, in display columns.
    widths: Vec<usize>,
    /// The blank columns between one column's width and the next column.
    gutter: usize,
    /// Whether the labels drop their leading ` for` / ` to` (`terse_label`).
    terse: bool,
}

impl ShortcutsGrid {
    /// `SHORTCUTS` split into `count` balanced columns in a wording, at no
    /// gutter yet.
    fn split(count: usize, terse: bool) -> Self {
        let total = SHORTCUTS.len();
        let count = count.clamp(1, total.max(1));
        let (base, extra) = (total / count, total % count);
        let mut start = 0;
        let columns: Vec<Range<usize>> = (0..count)
            .map(|c| {
                let len = base + usize::from(c < extra);
                let column = start..start + len;
                start += len;
                column
            })
            .collect();
        let widths = columns
            .iter()
            .map(|column| {
                SHORTCUTS[column.clone()]
                    .iter()
                    .map(|&entry| shortcut_widest(entry, terse))
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        Self {
            columns,
            widths,
            gutter: 0,
            terse,
        }
    }

    /// `count` columns in a wording, if they fit `width` whole — inset, and
    /// at least [`SHORTCUTS_MIN_GUTTER`] apart — with the width they do not
    /// need shared out between the gutters, up to [`SHORTCUTS_MAX_GUTTER`].
    fn fitted(count: usize, terse: bool, width: u16) -> Option<Self> {
        let grid = Self::split(count, terse);
        let content: usize = grid.widths.iter().sum();
        let gaps = grid.columns.len() - 1;
        let need = cols(MENU_INDENT) + content + gaps * SHORTCUTS_MIN_GUTTER;
        let spare = usize::from(width).checked_sub(need)?;
        let gutter = if gaps == 0 {
            0
        } else {
            (SHORTCUTS_MIN_GUTTER + spare / gaps).min(SHORTCUTS_MAX_GUTTER)
        };
        Some(Self { gutter, ..grid })
    }

    /// The layout for a terminal `width` columns wide: the **fewest rows**
    /// whose columns fit the width whole — never fewer than
    /// [`SHORTCUTS_MIN_ROWS`], and for a given row count the fewest columns
    /// that make it — in the full wording. Where the full wording cannot
    /// make even two columns, the terse one (`terse_label`) tries the same
    /// counts, since dropping each `for`/`to` is what keeps a narrow pane's
    /// band at half the height; one column, where nothing else fits, is the
    /// full wording again — the terse one would save no row there — unless
    /// only the terse one fits whole. A terminal too narrow even for that
    /// still gets the one column; the paint's clip is all that is left to it.
    fn for_width(width: u16) -> Self {
        let total = SHORTCUTS.len();
        let mut counts: Vec<usize> = (SHORTCUTS_MIN_ROWS.clamp(1, total.max(1))..=total)
            .map(|rows| total.div_ceil(rows))
            .collect();
        counts.dedup(); // more rows, the same columns: measured once
        let (several, one): (Vec<usize>, Vec<usize>) =
            counts.into_iter().partition(|&count| count > 1);
        [
            (&several, false),
            (&several, true),
            (&one, false),
            (&one, true),
        ]
        .into_iter()
        .find_map(|(counts, terse)| {
            counts
                .iter()
                .find_map(|&count| Self::fitted(count, terse, width))
        })
        .unwrap_or_else(|| Self::split(1, true))
    }

    /// How many rows the layout takes: its first (longest) column's length.
    fn rows(&self) -> usize {
        self.columns.first().map_or(0, ExactSizeIterator::len)
    }

    /// How many entries sit on row `row` and below — what a band cut to
    /// `row` rows leaves out.
    fn entries_from(&self, row: usize) -> usize {
        self.columns
            .iter()
            .map(|column| column.len().saturating_sub(row))
            .sum()
    }

    /// Row `row` of the band: the inset, then the entry each column holds on
    /// that row, the key cyan and the label dim, each padded out to its
    /// column's width plus the gutter before the next. Padded from the text
    /// actually shown — a context swap can change the key too (`esc` →
    /// `esc esc`) — so the next column starts where it always does.
    fn line(&self, row: usize, state: ShortcutState) -> Line<'static> {
        let mut spans = vec![Span::raw(MENU_INDENT)];
        let mut pad = None;
        for (column, &width) in self.columns.iter().zip(&self.widths) {
            if row >= column.len() {
                break; // the columns only shorten to the right
            }
            let entry = SHORTCUTS[column.start + row];
            let (key, label) = shortcut_text(entry, state, self.terse);
            if let Some(pad) = pad {
                spans.push(Span::raw(" ".repeat(pad)));
            }
            spans.push(Span::styled(key, Style::new().fg(shortcuts_key_color())));
            spans.push(Span::styled(label, Style::new().fg(shortcuts_text_color())));
            pad = Some(width.saturating_sub(cols(key) + cols(label)) + self.gutter);
        }
        Line::from(spans)
    }
}

/// The styled lines for the open shortcuts band at `width`, cut to `height`
/// rows: the `SHORTCUTS` entries inset by `MENU_INDENT` — the band takes the
/// footer's slot, so it starts where the footer does, in the column every
/// band's names start at — laid out by `ShortcutsGrid::for_width` in as
/// many columns as the width holds whole, keys cyan and labels dim. A
/// narrow terminal gets the labels without their `for`/`to` where that
/// keeps two columns, and one entry per row under that — never an entry cut
/// mid-word, which is what the paint's clip did to a fixed second column
/// once (`docs/input/shortcuts.md`). The `esc` entry follows the context
/// (`shortcut_text`).
///
/// A band with more rows than `height` — a terminal too short for the whole
/// band, where the region gave it fewer rows than [`shortcuts_rows`] asked
/// for — shows the rows that fit but the last, and on that last row a dim
/// `… +N more` counting the entries left out, rather than losing the bottom
/// of the list (the way out among it) without a word.
#[must_use]
pub fn shortcuts_lines(
    turn_active: bool,
    can_backtrack: bool,
    width: u16,
    height: u16,
) -> Vec<Line<'static>> {
    let state = ShortcutState {
        turn: ShortcutTurn::new(turn_active, can_backtrack),
        suggested: false,
    };
    shortcut_grid_lines(state, width, height)
}

pub(super) fn shortcuts_for_app(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    let turn = if app.running_goal() {
        ShortcutTurn::Goal
    } else {
        // A recap takes Esc as a turn does (docs/slash-commands/recap.md).
        ShortcutTurn::new(
            app.turn_active() || app.recapping(),
            app.has_backtrack_target(),
        )
    };
    let state = ShortcutState {
        turn,
        suggested: app.prompt_suggestion().is_some(),
    };
    shortcut_grid_lines(state, width, height)
}

fn shortcut_grid_lines(state: ShortcutState, width: u16, height: u16) -> Vec<Line<'static>> {
    let grid = ShortcutsGrid::for_width(width);
    let rows = grid.rows();
    let height = usize::from(height);
    let shown = if rows <= height {
        rows
    } else {
        height.saturating_sub(1)
    };
    let mut lines: Vec<Line<'static>> = (0..shown).map(|row| grid.line(row, state)).collect();
    if shown < rows && height > 0 {
        lines.push(Line::from(vec![
            Span::raw(MENU_INDENT),
            Span::styled(
                format!("{SHORTCUTS_MORE_MARKER} +{} more", grid.entries_from(shown)),
                Style::new().fg(shortcuts_text_color()),
            ),
        ]));
    }
    lines
}
