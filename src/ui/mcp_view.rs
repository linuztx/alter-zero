//! The `/mcp` manager's inline view (`docs/extensions/mcp.md`) — the hooks menu's twin:
//! a content-driven framed body ([`mcp_view_lines`] builds it line by line,
//! so the height falls out as `lines.len()` and [`mcp_menu_height`] /
//! [`render_mcp_menu`] can never disagree), the pages walking
//! servers → server detail → a list of what it offers → one of them (its
//! tools, resources, prompts and skills), plus the OAuth page.

use super::inline::wrap_inline;
use super::layout::{field_tail, text_field_width};
use super::menu::centered_window;
use super::model_view::{
    linked_segments, model_linked_rows, model_rule, model_url_rows, whole_url_run,
};
use super::theme::*;
use super::wrap::{cols, ellipsize, ellipsize_middle, wrap_output};
use super::*;

use crate::app::{
    McpClientField, McpClientForm, McpMenu, McpOffer, McpPage, server_actions, typed_skill,
};
use crate::mcp::{
    McpPromptCommand, McpServerSnapshot, McpServerStatus, McpSkillFiles, McpSkillInfo,
    ServerIdentity, byte_size, skill_names, tool_parameters, tool_wire_name, wire_names,
};
use crate::skills::SkillMetadata;

/// A `MODEL_INDENT`-inset single line in `style`, `…`-cut to the width
/// ([`ellipsize`] — a cut row says so, never a silent clip).
fn mcp_line(text: &str, style: Style, width: u16) -> Line<'static> {
    let room = (width as usize).saturating_sub(cols(MODEL_INDENT)).max(1);
    Line::from(vec![
        Span::raw(MODEL_INDENT),
        Span::styled(ellipsize(text, room), style),
    ])
}

fn dim_line(text: &str, width: u16) -> Line<'static> {
    mcp_line(text, Style::new().fg(model_meta_color()), width)
}

/// The page's headline — the row that says which of the four pages this is
/// (`docs/extensions/mcp.md`), in the pages' title dress
/// ([`page_title_line`](super::header::page_title_line)).
fn title_line(text: &str, width: u16) -> Line<'static> {
    super::header::page_title_line(text, width)
}

/// `text` word-wrapped to inset rows in `style`.
fn wrapped(text: &str, style: Style, width: u16) -> Vec<Line<'static>> {
    let room = (width as usize).saturating_sub(cols(MODEL_INDENT)).max(1) as u16;
    text.split('\n')
        .flat_map(|part| wrap_text(part, room))
        .map(|row| Line::from(vec![Span::raw(MODEL_INDENT), Span::styled(row, style)]))
        .collect()
}

/// `text` word-wrapped to inset dim rows.
fn dim_wrapped(text: &str, width: u16) -> Vec<Line<'static>> {
    wrapped(text, Style::new().fg(model_meta_color()), width)
}

/// `text` word-wrapped to rows carrying a two-space inset past
/// `MODEL_INDENT` — list-item body text (the empty state's config paths).
fn inset_wrapped(text: &str, style: Style, width: u16) -> Vec<Line<'static>> {
    let inset = "  ";
    let room = (width as usize)
        .saturating_sub(cols(MODEL_INDENT) + cols(inset))
        .max(1) as u16;
    wrap_text(text, room)
        .into_iter()
        .map(|row| {
            Line::from(vec![
                Span::raw(MODEL_INDENT),
                Span::raw(inset),
                Span::styled(row, style),
            ])
        })
        .collect()
}

/// `{n} server(s)` / `{n} tool(s)`.
pub(super) fn count_noun(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("{n} {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

/// A status's glyph colour — the reference's success/warning/error/inactive.
fn status_color(status: &McpServerStatus) -> Color {
    match status {
        McpServerStatus::Connected => tool_ok_color(),
        // The ask review page's amber — the needs-attention colour, which a
        // project server waiting for the startup review also is.
        McpServerStatus::NeedsAuth | McpServerStatus::AwaitingReview => ask_warning_color(),
        McpServerStatus::Failed(_) => tool_fail_color(),
        McpServerStatus::Pending | McpServerStatus::Disabled | McpServerStatus::Off => {
            model_meta_color()
        }
    }
}

/// One server row's spans: `{name} · {glyph} {status}` — the name lit when
/// selected, the status two-tone (glyph in its state's colour, text dim).
fn server_row(server: &McpServerSnapshot, selected: bool, width: u16) -> Line<'static> {
    let marker = if selected {
        Span::styled(
            HOOKS_MARKER.to_string(),
            Style::new().fg(model_selected_color()),
        )
    } else {
        Span::raw(" ".repeat(cols(HOOKS_MARKER)))
    };
    let name_style = if selected {
        Style::new()
            .fg(model_selected_color())
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(model_id_color())
    };
    let room = (width as usize)
        .saturating_sub(cols(MODEL_INDENT) + cols(HOOKS_MARKER))
        .max(1);
    let name = ellipsize(&server.name, room);
    let used = cols(&name);
    let mut spans = vec![
        Span::raw(MODEL_INDENT),
        marker,
        Span::styled(name, name_style),
    ];
    // Three spans, not two: the separator is **chrome**, so it stays dim
    // at every state and only the glyph carries the status colour. Riding
    // it along with the glyph painted a connected row's first `·` green
    // while the `·` before its tool count stayed dim. When the row is too
    // narrow for the whole status the words `…`-cut but the **glyph
    // survives** — dropping the suffix whole made a Failed server's red
    // state vanish at narrow widths.
    let glyph = server.status.glyph();
    let words = server.status_line()[glyph.len()..].to_string();
    let avail = room.saturating_sub(used);
    if avail >= cols(MCP_ROW_SEPARATOR) + cols(glyph) {
        spans.push(Span::styled(
            MCP_ROW_SEPARATOR.to_string(),
            Style::new().fg(model_meta_color()),
        ));
        spans.push(Span::styled(
            glyph.to_string(),
            Style::new().fg(status_color(&server.status)),
        ));
        let words_room = avail - cols(MCP_ROW_SEPARATOR) - cols(glyph);
        spans.push(Span::styled(
            ellipsize(&words, words_room),
            Style::new().fg(model_meta_color()),
        ));
    }
    Line::from(spans)
}

/// The list page: the title + count over the scope-grouped rows (dim
/// headings naming each scope's config file), windowed around the selection
/// with `↑ N more above` / `↓ N more below` markers. With MCP off for the
/// session (`mcp_on` false — the `/settings` **MCP** row) a red note under
/// the count says so and where to turn it back on: the rows still browse
/// and toggle, but nothing connects — the `/hooks` and `/skills` rule. Never
/// over an empty list, whose placeholder is the answer there.
fn list_lines(menu: &McpMenu, mcp_on: bool, width: u16) -> Vec<Line<'static>> {
    let mut lines = vec![
        model_rule(width),
        title_line(MCP_TITLE, width),
        dim_line(&count_noun(menu.servers.len(), "server"), width),
    ];
    if !mcp_on && !menu.servers.is_empty() {
        // Wrapped, not clipped: the tail ("turn it on in /settings") is the
        // actionable half.
        lines.extend(wrapped(
            MCP_SESSION_OFF,
            Style::new().fg(error_color()),
            width,
        ));
    }
    lines.push(Line::default());
    if menu.servers.is_empty() {
        lines.push(dim_line(MCP_NONE_FOUND, width));
        // Wrapped: the paths are the instruction, and the clip used to eat
        // exactly the actionable tail (`~/.alter-zero/mcp.json`).
        lines.extend(inset_wrapped(
            "{project}/.mcp.json · ~/.alter-zero/mcp.json",
            Style::new().fg(ai_color()),
            width,
        ));
    } else {
        // The display rows: a heading per scope run + one row per server,
        // windowed by SERVER index (headings ride their first server).
        let selected = menu.selected.min(menu.servers.len() - 1);
        let window = HOOKS_MENU_MAX_ROWS.max(1);
        let offset = centered_window(menu.servers.len(), selected, window);
        let end = (offset + window).min(menu.servers.len());
        if offset > 0 {
            lines.push(dim_line(
                &format!("{HOOKS_UP_MARKER}{} more above", offset),
                width,
            ));
        }
        let mut last_heading: Option<String> = None;
        for (i, server) in menu.servers.iter().enumerate().take(end).skip(offset) {
            let heading = format!("{} ({})", server.scope.heading(), server.config_path);
            if last_heading.as_deref() != Some(&heading) {
                if last_heading.is_some() {
                    lines.push(Line::default());
                }
                lines.push(mcp_line(
                    &format!("  {heading}"),
                    Style::new().fg(model_meta_color()),
                    width,
                ));
                last_heading = Some(heading);
            }
            lines.push(server_row(server, i == selected, width));
        }
        if end < menu.servers.len() {
            lines.push(dim_line(
                &format!("{HOOKS_DOWN_MARKER}{} more below", menu.servers.len() - end),
                width,
            ));
        }
    }
    lines.extend([
        Line::default(),
        dim_line(MCP_LIST_HINT, width),
        model_rule(width),
    ]);
    lines
}

/// One `{label:<18}{value}` field row of the server detail page — the label
/// always bright, the value styled by what it *is*
/// ([`mcp_detail_value_color`] for an address or a count,
/// [`mcp_detail_state_color`] for a value that is itself the answer). The
/// value stays one row (`…`-cut when it can't fit) — bounded values only;
/// the fields a user opens the page to *read whole* go through
/// [`field_lines`].
pub(super) fn field_line(
    label: &str,
    value: &str,
    value_style: Style,
    width: u16,
) -> Line<'static> {
    field_line_at(MCP_FIELD_COL, label, value, value_style, width)
}

/// [`field_line`] with its values at column `col` past the inset — a page
/// whose labels are its own sizes the column to them (`/plugins`).
pub(super) fn field_line_at(
    col: usize,
    label: &str,
    value: &str,
    value_style: Style,
    width: u16,
) -> Line<'static> {
    Line::from(vec![
        Span::raw(MODEL_INDENT),
        label_span(col, label),
        Span::styled(
            ellipsize(value, usize::from(field_room(col, width))),
            value_style,
        ),
    ])
}

/// [`field_line`]'s multi-row sibling: the value **wrapped** with a hanging
/// indent at the field column, for the values the user opens the page to
/// read whole — the server's URL or launch command and its config path
/// routinely outrun a narrow terminal, and the tail is the distinguishing
/// part.
pub(super) fn field_lines(
    label: &str,
    value: &str,
    value_style: Style,
    width: u16,
) -> Vec<Line<'static>> {
    field_lines_at(MCP_FIELD_COL, label, value, value_style, width)
}

/// [`field_lines`] with its values at column `col` ([`field_line_at`]).
pub(super) fn field_lines_at(
    col: usize,
    label: &str,
    value: &str,
    value_style: Style,
    width: u16,
) -> Vec<Line<'static>> {
    let rows = wrap_text(value, field_room(col, width))
        .into_iter()
        .map(|row| vec![Span::styled(row, value_style)])
        .collect();
    field_rows(col, label, rows)
}

/// [`field_lines`] for a remote server's address: the same rows, every
/// fragment a link to the whole URL (`docs/rendering/links.md`) — a wrapped address is
/// exactly where a terminal's own detection opens a truncated target. A value
/// that is not one whole URL reads as plain [`field_lines`].
pub(super) fn url_field_lines(
    label: &str,
    url: &str,
    value_style: Style,
    width: u16,
) -> Vec<Line<'static>> {
    url_field_lines_at(MCP_FIELD_COL, label, url, value_style, width)
}

/// [`url_field_lines`] with its values at column `col` ([`field_line_at`]).
pub(super) fn url_field_lines_at(
    col: usize,
    label: &str,
    url: &str,
    value_style: Style,
    width: u16,
) -> Vec<Line<'static>> {
    match whole_url_run(url, value_style) {
        Some(run) => field_rows(col, label, wrap_inline(&[run], field_room(col, width))),
        None => field_lines_at(col, label, url, value_style, width),
    }
}

/// [`field_lines_at`] for a value with addresses **in** it — a plugin's
/// `https://….git · plugins/x @ v1.5.5` source: each address a link to
/// itself, whole behind every wrapped piece, the rest plain.
pub(super) fn linked_field_lines_at(
    col: usize,
    label: &str,
    value: &str,
    value_style: Style,
    width: u16,
) -> Vec<Line<'static>> {
    if crate::links::find_urls(value).is_empty() {
        return field_lines_at(col, label, value, value_style, width);
    }
    field_rows(
        col,
        label,
        wrap_inline(&linked_segments(value, value_style), field_room(col, width)),
    )
}

/// A label padded to the field column `col`, in the labels' bright.
fn label_span(col: usize, label: &str) -> Span<'static> {
    Span::styled(
        format!("{label:<col$}"),
        Style::new().fg(mcp_detail_label_color()),
    )
}

/// The room a field's value wraps to: what is left of the row past the inset
/// and the label column `col`.
fn field_room(col: usize, width: u16) -> u16 {
    u16::try_from(
        usize::from(width)
            .saturating_sub(cols(MODEL_INDENT) + col)
            .max(1),
    )
    .unwrap_or(u16::MAX)
}

/// A field's already-wrapped value rows laid out under its label: the first
/// row beside the label, the rest hanging at the field column `col`.
fn field_rows(col: usize, label: &str, rows: Vec<Vec<Span<'static>>>) -> Vec<Line<'static>> {
    let mut rows = rows.into_iter();
    let mut first = vec![Span::raw(MODEL_INDENT), label_span(col, label)];
    first.extend(rows.next().unwrap_or_default());
    let mut lines = vec![Line::from(first)];
    lines.extend(rows.map(|row| {
        let mut spans = vec![Span::raw(MODEL_INDENT), Span::raw(" ".repeat(col))];
        spans.extend(row);
        Line::from(spans)
    }));
    lines
}

/// A `{label:<18}{glyph} {words}` state row — `Status:` and `Auth:`, the two
/// rows that answer "is this working?". The glyph keeps its state's colour
/// (it is the one thing on the row that still has to shout when a server is
/// failing) over white words, so the row reads settled without laundering a
/// failure into a calm white line.
pub(super) fn state_field_line(
    label: &str,
    glyph: &str,
    glyph_color: Color,
    words: &str,
    width: u16,
) -> Line<'static> {
    state_field_line_at(MCP_FIELD_COL, label, glyph, glyph_color, words, width)
}

/// [`state_field_line`] with its values at column `col` ([`field_line_at`]).
pub(super) fn state_field_line_at(
    col: usize,
    label: &str,
    glyph: &str,
    glyph_color: Color,
    words: &str,
    width: u16,
) -> Line<'static> {
    let room = usize::from(field_room(col, width))
        .saturating_sub(cols(glyph) + 1)
        .max(1);
    Line::from(vec![
        Span::raw(MODEL_INDENT),
        label_span(col, label),
        Span::styled(format!("{glyph} "), Style::new().fg(glyph_color)),
        Span::styled(
            ellipsize(words, room),
            Style::new().fg(mcp_detail_state_color()),
        ),
    ])
}

/// The `{label} {value}` rows of the **tool** detail page — the compact
/// sibling of [`field_lines`]: one space instead of the server page's
/// [`MCP_FIELD_COL`] pad (its two labels are the same width, so they line up
/// on their own), and the two-tone reversed — the label bright, the value it
/// introduces dim. The value **wraps** under the label's column: the
/// `{server}__{tool}` wire name is what the user copies for allowlisting and
/// debugging, so a clipped one is unusable.
fn tool_field_lines(label: &str, value: &str, width: u16) -> Vec<Line<'static>> {
    let lead = cols(label) + cols(MCP_TOOL_FIELD_GAP);
    let room = (width as usize)
        .saturating_sub(cols(MODEL_INDENT) + lead)
        .max(1) as u16;
    let mut rows = wrap_text(value, room).into_iter();
    let first = rows.next().unwrap_or_default();
    let mut lines = vec![Line::from(vec![
        Span::raw(MODEL_INDENT),
        Span::styled(
            format!("{label}{MCP_TOOL_FIELD_GAP}"),
            Style::new().fg(mcp_detail_label_color()),
        ),
        Span::styled(first, Style::new().fg(mcp_detail_value_color())),
    ])];
    lines.extend(rows.map(|row| {
        Line::from(vec![
            Span::raw(MODEL_INDENT),
            Span::raw(" ".repeat(lead)),
            Span::styled(row, Style::new().fg(mcp_detail_value_color())),
        ])
    }));
    lines
}

/// The numbered action rows (`❯ 1. Authenticate`).
pub(super) fn action_rows(
    labels: &[&'static str],
    selected: usize,
    width: u16,
) -> Vec<Line<'static>> {
    labels
        .iter()
        .enumerate()
        .map(|(i, label)| {
            let marker = if i == selected {
                Span::styled(
                    HOOKS_MARKER.to_string(),
                    Style::new().fg(model_selected_color()),
                )
            } else {
                Span::raw(" ".repeat(cols(HOOKS_MARKER)))
            };
            let style = if i == selected {
                Style::new().fg(model_selected_color())
            } else {
                Style::new().fg(model_id_color())
            };
            let room = (width as usize)
                .saturating_sub(cols(MODEL_INDENT) + cols(HOOKS_MARKER) + 3)
                .max(1);
            Line::from(vec![
                Span::raw(MODEL_INDENT),
                marker,
                Span::styled(format!("{}. ", i + 1), style),
                Span::styled(ellipsize(label, room), style),
            ])
        })
        .collect()
}

/// The server detail page: the fact rows the state affords, then the actions.
fn server_lines(menu: &McpMenu, server: &McpServerSnapshot, width: u16) -> Vec<Line<'static>> {
    // An address, a revision, a count: what the label leads to, not what the
    // page is about.
    let value = Style::new().fg(mcp_detail_value_color());
    // A value that *is* the answer — what this server can do.
    let state = Style::new().fg(mcp_detail_state_color());
    let mut lines = vec![
        model_rule(width),
        title_line(
            // A config key is lower-case by convention, which reads as a
            // typo once it opens a sentence; everywhere the name is an
            // *identity* rather than a headline (the list rows, `Tools for
            // …`, the wire name) it stays verbatim (`docs/extensions/mcp.md`).
            &format!("{} MCP Server", crate::mcp::capitalize_server(&server.name)),
            width,
        ),
        Line::default(),
    ];
    // Status: the glyph in its state colour over white words — and **no tool
    // count**, which is the `Capabilities:` row's own job three lines down.
    lines.push(state_field_line(
        "Status:",
        server.status.glyph(),
        status_color(&server.status),
        server.status.label(),
        width,
    ));
    if let Some(auth) = server.auth {
        // Red only for a state the user should act on; everything else is a
        // settled green ✔ (`docs/extensions/mcp.md`).
        let glyph_color = if auth.is_problem() {
            tool_fail_color()
        } else {
            tool_ok_color()
        };
        lines.push(state_field_line(
            "Auth:",
            auth.glyph(),
            glyph_color,
            auth.label(),
            width,
        ));
    }
    // The protocol revision the handshake settled on — a fact only a server
    // that actually initialized can report.
    if let Some(version) = server
        .identity
        .as_ref()
        .map(|identity| identity.protocol_version.trim())
        .filter(|v| !v.is_empty())
    {
        lines.push(field_line("Protocol:", version, value, width));
    }
    // The two values the user opens the page to read whole — the startup
    // review's verbatim rule: they wrap under their labels, never clip. An
    // address is also a link to itself; a launch command is not.
    let target = server.config.target();
    lines.extend(if server.config.is_remote() {
        url_field_lines("URL:", &target, value, width)
    } else {
        field_lines("Command:", &target, value, width)
    });
    // The OAuth client the sign-in presents, when one is in effect: one
    // entered on the auth page, which outranks the entry's own, else the
    // entry's — seeing it is how the user knows which client the server
    // signs in as. Never a secret.
    if let Some((client_id, _)) = server.oauth_client() {
        lines.extend(field_lines("OAuth client:", client_id, value, width));
    }
    lines.extend(field_lines(
        "Config location:",
        &server.config_path,
        value,
        width,
    ));
    if let Some(identity) = &server.identity {
        // Everything it offers on one row, each kind by its count. A kind
        // that couldn't be listed has no count to give: it says why instead.
        lines.extend(field_lines(
            "Capabilities:",
            &capabilities(server, identity),
            state,
            width,
        ));
        for (label, error) in [
            ("Resources:", &server.resources_error),
            ("Prompts:", &server.prompts_error),
            ("Skills:", &server.skills_error),
        ] {
            if let Some(reason) = error {
                lines.extend(field_lines(
                    label,
                    &format!("{MCP_LISTING_FAILED}{reason}"),
                    Style::new().fg(error_color()),
                    width,
                ));
            }
        }
    }
    if let McpServerStatus::Failed(reason) = &server.status {
        lines.push(Line::default());
        // A reason can name a page to act on (a console to enable an API
        // in): its URL is linked, the `/login` failures' rule.
        lines.extend(model_linked_rows(
            &format!("Error: {reason}"),
            model_meta_color(),
            width,
        ));
    }
    // Off with the whole session (the `/settings` **MCP** row): its one
    // action is its own Disable, so the page says why it is not running and
    // where that changes — the list's note, where the user is looking.
    if server.status == McpServerStatus::Off {
        lines.push(Line::default());
        lines.extend(wrapped(
            MCP_SESSION_OFF,
            Style::new().fg(error_color()),
            width,
        ));
    }
    // The tools set aside at connect, by name and with the reason — the one
    // place "why can't the model see this tool?" is answered.
    if !server.excluded.is_empty() {
        lines.push(Line::default());
        lines.extend(dim_wrapped("Not offered to the model:", width));
        for tool in &server.excluded {
            lines.extend(dim_wrapped(
                &format!("{} — {}", tool.name, tool.reason),
                width,
            ));
        }
    }
    lines.push(Line::default());
    let labels: Vec<&'static str> = server_actions(server)
        .into_iter()
        .map(crate::app::McpServerAction::label)
        .collect();
    lines.extend(action_rows(&labels, menu.selected, width));
    lines.extend([
        Line::default(),
        dim_line(MCP_SERVER_HINT, width),
        model_rule(width),
    ]);
    lines
}

/// What a connected server offers, counted: `327 tools · 1 resource ·
/// 13 prompts · 1 skill`. A kind it has none of is left out, and so are the
/// templates of what it could be asked for, unless they are all it has to
/// read. A server that takes on long jobs says so last.
fn capabilities(server: &McpServerSnapshot, identity: &ServerIdentity) -> String {
    let (resources, resource) = if server.resources.is_empty() {
        (server.templates.len(), "resource template")
    } else {
        (server.resources.len(), "resource")
    };
    let mut offers: Vec<String> = [
        (server.tools.len(), "tool"),
        (resources, resource),
        (server.prompts.len(), "prompt"),
        (server.skills.len(), "skill"),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, noun)| count_noun(count, noun))
    .collect();
    if identity.tasks {
        offers.push(MCP_OFFERS_TASKS.to_string());
    }
    if offers.is_empty() {
        return MCP_OFFERS_NOTHING.to_string();
    }
    offers.join(FOOTER_SEPARATOR)
}

/// The numbered rows of one of a server's lists: each entry's name, and what
/// is worth saying beside it, dim.
fn listing_rows(server: &McpServerSnapshot, offer: McpOffer) -> Vec<(&str, Option<&str>)> {
    match offer {
        McpOffer::Tools => server
            .tools
            .iter()
            .map(|tool| (tool.name.as_str(), None))
            .collect(),
        McpOffer::Resources => {
            let resources = server
                .resources
                .iter()
                .map(|resource| (resource.label(), Some(resource.uri.as_str())));
            let templates = server
                .templates
                .iter()
                .map(|template| (template.label(), Some(template.uri_template.as_str())));
            resources.chain(templates).collect()
        }
        McpOffer::Prompts => server
            .prompts
            .iter()
            .map(|prompt| (prompt.name.as_str(), None))
            .collect(),
        McpOffer::Skills => server
            .skills
            .iter()
            .map(|skill| {
                let refused = skill.problem.is_some().then_some(MCP_SKILL_REFUSED);
                (skill.name.as_str(), refused)
            })
            .collect(),
    }
}

/// What a server offers of one kind: `{Kind} for {server}` and the count over
/// the numbered rows, windowed around the selection.
fn listing_lines(
    menu: &McpMenu,
    server: &McpServerSnapshot,
    offer: McpOffer,
    width: u16,
) -> Vec<Line<'static>> {
    let (kind, count) = match offer {
        McpOffer::Tools => ("Tools", count_noun(server.tools.len(), "tool")),
        McpOffer::Resources => {
            let mut counts = Vec::new();
            for (count, noun) in [
                (server.resources.len(), "resource"),
                (server.templates.len(), "template"),
            ] {
                if count > 0 {
                    counts.push(count_noun(count, noun));
                }
            }
            ("Resources", counts.join(FOOTER_SEPARATOR))
        }
        McpOffer::Prompts => ("Prompts", count_noun(server.prompts.len(), "prompt")),
        McpOffer::Skills => ("Skills", count_noun(server.skills.len(), "skill")),
    };
    let names = listing_rows(server, offer);
    let mut lines = vec![
        model_rule(width),
        title_line(&format!("{kind} for {}", server.name), width),
        dim_line(&count, width),
        Line::default(),
    ];
    let selected = menu.selected;
    let selected = selected.min(names.len().saturating_sub(1));
    let window = HOOKS_MENU_MAX_ROWS.max(1);
    let offset = centered_window(names.len(), selected, window);
    let end = (offset + window).min(names.len());
    if offset > 0 {
        lines.push(dim_line(
            &format!("{HOOKS_UP_MARKER}{offset} more above"),
            width,
        ));
    }
    for (i, (name, beside)) in names.iter().enumerate().take(end).skip(offset) {
        let marker = if i == selected {
            Span::styled(
                HOOKS_MARKER.to_string(),
                Style::new().fg(model_selected_color()),
            )
        } else {
            Span::raw(" ".repeat(cols(HOOKS_MARKER)))
        };
        let style = if i == selected {
            Style::new().fg(model_selected_color())
        } else {
            Style::new().fg(model_id_color())
        };
        let room = (width as usize)
            .saturating_sub(cols(MODEL_INDENT) + cols(HOOKS_MARKER) + 4)
            .max(1);
        // `…`-cut: MCP tool names are long and prefix-heavy (search_x,
        // search_y) — silently clipped, two rows read as the same tool.
        let name = ellipsize(name, room);
        let left = room.saturating_sub(cols(&name) + cols(MCP_LISTING_GAP));
        let mut row = vec![
            Span::raw(MODEL_INDENT),
            marker,
            Span::styled(format!("{}. ", i + 1), style),
            Span::styled(name, style),
        ];
        // An address is known by both its ends, so it is cut in its middle.
        if let Some(beside) = beside.filter(|_| left >= MCP_LISTING_BESIDE_MIN) {
            row.push(Span::styled(
                format!("{MCP_LISTING_GAP}{}", ellipsize_middle(beside, left)),
                Style::new().fg(model_meta_color()),
            ));
        }
        lines.push(Line::from(row));
    }
    if end < names.len() {
        lines.push(dim_line(
            &format!("{HOOKS_DOWN_MARKER}{} more below", names.len() - end),
            width,
        ));
    }
    lines.extend([
        Line::default(),
        dim_line(MCP_SERVER_HINT, width),
        model_rule(width),
    ]);
    lines
}

/// The tool detail page: names, description, and the parameter listing.
fn tool_lines_page(
    server: &McpServerSnapshot,
    tool_index: usize,
    width: u16,
) -> Vec<Line<'static>> {
    let Some(tool) = server.tools.get(tool_index) else {
        return vec![model_rule(width), model_rule(width)];
    };
    let label = Style::new().fg(mcp_detail_label_color());
    let mut lines = vec![
        model_rule(width),
        title_line(&tool.name, width),
        dim_line(&server.name, width),
        Line::default(),
    ];
    lines.extend(tool_field_lines("Tool name:", &tool.name, width));
    // The name the model is offered — `wire_names` over the whole listing,
    // the manager's own derivation, so a clashing or over-long name shows
    // what is actually called rather than its plain spelling.
    let names: Vec<&str> = server.tools.iter().map(|t| t.name.as_str()).collect();
    let full = wire_names(&server.name, &names)
        .into_iter()
        .find(|(_, raw)| *raw == tool.name)
        .map_or_else(
            || tool_wire_name(&server.name, &tool.name),
            |(wire, _)| wire,
        );
    lines.extend(tool_field_lines("Full name:", &full, width));
    lines.extend(description_block(&tool.description, width));
    let parameters = tool_parameters(&tool.input_schema.value());
    if !parameters.is_empty() {
        lines.push(Line::default());
        lines.push(mcp_line("Parameters:", label, width));
        for parameter in parameters {
            let about = if parameter.description.is_empty() {
                parameter.kind
            } else {
                format!("{} - {}", parameter.kind, parameter.description)
            };
            lines.extend(parameter_rows(
                &parameter.name,
                parameter.required,
                &about,
                width,
            ));
        }
    }
    lines.extend([
        Line::default(),
        dim_line(HOOKS_DETAIL_HINT, width),
        model_rule(width),
    ]);
    lines
}

/// A detail page's `Description:` block, or nothing where the server wrote
/// none.
fn description_block(description: &str, width: u16) -> Vec<Line<'static>> {
    let description = description.trim();
    if description.is_empty() {
        return Vec::new();
    }
    let label = Style::new().fg(mcp_detail_label_color());
    let mut lines = vec![Line::default(), mcp_line("Description:", label, width)];
    // The one paragraph on the page written *for* a reader, so it reads as
    // brightly as the label announcing it.
    lines.extend(wrapped(
        description,
        Style::new().fg(mcp_description_color()),
        width,
    ));
    lines
}

/// One entry of a detail page's `Parameters:` or `Arguments:`:
/// `● {name} (required): {about}`, wrapped to hang under its name.
fn parameter_rows(name: &str, required: bool, about: &str, width: u16) -> Vec<Line<'static>> {
    let label = Style::new().fg(mcp_detail_label_color());
    let dim = Style::new().fg(mcp_detail_value_color());
    let room = (width as usize)
        .saturating_sub(cols(MODEL_INDENT) + cols(MCP_PARAM_BULLET))
        .max(1) as u16;
    let requirement = if required { " (required)" } else { "" };
    let text = if about.is_empty() {
        format!("{name}{requirement}")
    } else {
        format!("{name}{requirement}: {about}")
    };
    wrap_output(&text, room)
        .into_iter()
        .enumerate()
        .map(|(i, row)| {
            let first = i == 0;
            let lead = if first {
                MCP_PARAM_BULLET
            } else {
                MCP_PARAM_INDENT
            };
            let mut spans = vec![
                Span::raw(MODEL_INDENT),
                Span::styled(lead, if first { label } else { dim }),
            ];
            // The name leads its row bright — it is what the reader is
            // scanning this column for; the schema's boilerplate around
            // it (the requirement, the type, the server's prose) and
            // every continuation row stay dim.
            match row.strip_prefix(name).filter(|_| first) {
                Some(rest) => {
                    spans.push(Span::styled(name.to_string(), label));
                    spans.push(Span::styled(rest.to_string(), dim));
                }
                None => spans.push(Span::styled(row, dim)),
            }
            Line::from(spans)
        })
        .collect()
}

/// The prompt detail page: the command that runs it, its title, description
/// and arguments, whatever of those the server gave.
fn prompt_lines_page(
    commands: &[std::sync::Arc<McpPromptCommand>],
    server: &McpServerSnapshot,
    prompt_index: usize,
    width: u16,
) -> Vec<Line<'static>> {
    let Some(prompt) = server.prompts.get(prompt_index) else {
        return vec![model_rule(width), model_rule(width)];
    };
    let mut lines = vec![
        model_rule(width),
        title_line(&prompt.name, width),
        dim_line(&server.name, width),
        Line::default(),
    ];
    // The session's own spelling: a name with spaces or one two prompts
    // share is typed differently from how the server wrote it.
    let command = commands
        .iter()
        .find(|command| command.server == server.name && command.prompt.name == prompt.name)
        .map_or_else(
            || format!("/{}:{}", server.name, prompt.name),
            |command| format!("/{}", command.name),
        );
    lines.extend(tool_field_lines(MCP_PROMPT_COMMAND_LABEL, &command, width));
    if let Some(title) = &prompt.title {
        lines.extend(tool_field_lines(MCP_PROMPT_TITLE_LABEL, title, width));
    }
    lines.extend(description_block(&prompt.description, width));
    if !prompt.arguments.is_empty() {
        lines.push(Line::default());
        lines.push(mcp_line(
            "Arguments:",
            Style::new().fg(mcp_detail_label_color()),
            width,
        ));
        for argument in &prompt.arguments {
            lines.extend(parameter_rows(
                &argument.name,
                argument.required,
                argument.description.trim(),
                width,
            ));
        }
    }
    lines.extend([
        Line::default(),
        dim_line(HOOKS_DETAIL_HINT, width),
        model_rule(width),
    ]);
    lines
}

/// A resource's page, or a template's: its address, what it holds, and what
/// the server says of it.
fn resource_lines_page(server: &McpServerSnapshot, row: usize, width: u16) -> Vec<Line<'static>> {
    let (title, name, fields, description) = if let Some(resource) = server.resources.get(row) {
        let mut fields = vec![(MCP_RESOURCE_URI_LABEL, resource.uri.clone())];
        fields.extend(
            resource
                .mime_type
                .clone()
                .map(|kind| (MCP_RESOURCE_TYPE_LABEL, kind)),
        );
        fields.extend(
            resource
                .size
                .map(|size| (MCP_RESOURCE_SIZE_LABEL, byte_size(size))),
        );
        (
            resource.label(),
            &resource.name,
            fields,
            &resource.description,
        )
    } else if let Some(template) = row
        .checked_sub(server.resources.len())
        .and_then(|row| server.templates.get(row))
    {
        let mut fields = vec![(MCP_RESOURCE_TEMPLATE_LABEL, template.uri_template.clone())];
        fields.extend(
            template
                .mime_type
                .clone()
                .map(|kind| (MCP_RESOURCE_TYPE_LABEL, kind)),
        );
        (
            template.label(),
            &template.name,
            fields,
            &template.description,
        )
    } else {
        return vec![model_rule(width), model_rule(width)];
    };
    let mut lines = vec![
        model_rule(width),
        title_line(title, width),
        dim_line(&server.name, width),
        Line::default(),
    ];
    if title != name {
        lines.extend(tool_field_lines(MCP_RESOURCE_NAME_LABEL, name, width));
    }
    for (label, value) in fields {
        lines.extend(tool_field_lines(label, &value, width));
    }
    lines.extend(description_block(description, width));
    lines.extend([
        Line::default(),
        dim_line(HOOKS_DETAIL_HINT, width),
        model_rule(width),
    ]);
    lines
}

/// How the session has the skill `skill` of `server`: what a message says to
/// use it, or why it has it by no name.
///
/// # Errors
/// The reason, for the page.
fn skill_command(
    app: &App,
    server: &McpServerSnapshot,
    skill: &McpSkillInfo,
) -> Result<String, String> {
    let is_this = |offered: &&SkillMetadata| {
        let served = offered.mcp.as_ref();
        served.is_some_and(|served| served.is_at(&server.name, &skill.uri))
    };
    if let Some(offered) = app.skills().iter().find(is_this) {
        return Ok(typed_skill(offered));
    }
    if !app.settings().skills_offered() {
        return Err(MCP_SKILLS_OFF.to_string());
    }
    let row = server
        .skills
        .iter()
        .position(|other| other.uri == skill.uri);
    let mask = |text: &str| app.masked(text);
    let names = skill_names(&server.name, &server.skills, mask);
    let name = row.and_then(|row| names[row].clone());
    let Some(name) = name else {
        return Err(MCP_SKILL_UNNAMED.to_string());
    };
    let same = |other: &SkillMetadata| other.name.eq_ignore_ascii_case(&name);
    Err(if app.skills().iter().any(same) {
        format!("{MCP_SKILL_NAME_TAKEN}{name}")
    } else {
        MCP_SKILL_TURNED_OFF.to_string()
    })
}

/// A skill's page: the command that loads it, where it is kept, why it can't
/// be loaded where it can't, and the files that come with it — what there is
/// to look at before letting the model have it.
fn skill_lines_page(
    app: &App,
    server: &McpServerSnapshot,
    row: usize,
    width: u16,
) -> Vec<Line<'static>> {
    let Some(skill) = server.skills.get(row) else {
        return vec![model_rule(width), model_rule(width)];
    };
    let mut lines = vec![
        model_rule(width),
        title_line(&skill.name, width),
        dim_line(&server.name, width),
        Line::default(),
    ];
    // One that can't be loaded says so below, and has no command.
    if skill.problem.is_none() {
        lines.extend(match skill_command(app, server, skill) {
            Ok(command) => tool_field_lines(MCP_PROMPT_COMMAND_LABEL, &command, width),
            Err(why) => dim_wrapped(&format!("{MCP_SKILL_NOT_OFFERED}{why}"), width),
        });
    }
    lines.extend(tool_field_lines(MCP_SKILL_URI_LABEL, &skill.uri, width));
    if let Some(problem) = &skill.problem {
        lines.push(Line::default());
        lines.extend(wrapped(
            &format!("{MCP_SKILL_PROBLEM}{problem}"),
            Style::new().fg(error_color()),
            width,
        ));
    }
    lines.extend(description_block(&skill.description, width));
    lines.extend(skill_file_lines(skill, width));
    lines.extend([
        Line::default(),
        dim_line(HOOKS_DETAIL_HINT, width),
        model_rule(width),
    ]);
    lines
}

/// A skill's files by their paths and sizes, or that its server lists none.
fn skill_file_lines(skill: &McpSkillInfo, width: u16) -> Vec<Line<'static>> {
    let label = Style::new().fg(mcp_detail_label_color());
    let mut lines = vec![Line::default(), mcp_line("Files:", label, width)];
    let McpSkillFiles::Listed(files) = &skill.files else {
        lines.extend(dim_wrapped(MCP_SKILL_UNLISTED, width));
        return lines;
    };
    for file in files.iter().take(MCP_SKILL_FILES_SHOWN) {
        let size = byte_size(file.size);
        lines.extend(parameter_rows(
            skill.path_of(&file.uri),
            false,
            &size,
            width,
        ));
    }
    if let Some(more) = files
        .len()
        .checked_sub(MCP_SKILL_FILES_SHOWN)
        .filter(|n| *n > 0)
    {
        lines.push(dim_line(
            &format!(
                "{MCP_PARAM_INDENT}{TOOL_HEADER_ELLIPSIS} +{}",
                count_noun(more, "file")
            ),
            width,
        ));
    }
    lines
}

/// A failed sign-in's page: the reason whole — wrapped, any URL in it a
/// link — over how to try again. A toast row cut it at the width and took
/// it away with itself.
fn auth_failed_lines(reason: &str, server: &McpServerSnapshot, width: u16) -> Vec<Line<'static>> {
    let mut lines = vec![
        model_rule(width),
        title_line(&format!("{MCP_AUTH_FAILED_TITLE}{}", server.name), width),
        Line::default(),
    ];
    lines.extend(model_linked_rows(reason, error_color(), width));
    lines.push(Line::default());
    lines.extend(dim_wrapped(MCP_AUTH_FAILED_HINT, width));
    lines.push(model_rule(width));
    lines
}

/// The room a client-form field's value has: the row past the inset and
/// the prompt, less what every text field keeps for its caret
/// ([`text_field_width`]).
fn client_field_room(width: u16) -> usize {
    let lead = cols(MODEL_INDENT) + cols(MCP_CLIENT_ID_PROMPT);
    let lead = u16::try_from(lead).unwrap_or(u16::MAX);
    usize::from(text_field_width(width.saturating_sub(lead)))
}

/// The part of a field's `text` a row of `room` columns shows — a byte
/// range on grapheme boundaries — and the caret's column in it, `cursor`
/// being a byte offset on a grapheme boundary. All of it where it fits;
/// else the end while the caret is within the last `room` columns, so a
/// value being typed keeps its end in view, the start while the caret is
/// within the first, and otherwise a window ending at the caret. One pass
/// over the graphemes, never more.
pub(super) fn field_window(
    text: &str,
    cursor: usize,
    room: usize,
) -> (std::ops::Range<usize>, usize) {
    let before = cols(&text[..cursor]);
    if cols(text) <= room {
        return (0..text.len(), before);
    }
    let graphemes: Vec<(usize, usize, usize)> = text
        .grapheme_indices(true)
        .map(|(at, g)| (at, at + g.len(), cols(g)))
        .collect();
    // Where the widest run of whole graphemes ending at `end` that fits
    // `room` starts.
    let fit_back = |end: usize| {
        let mut start = end;
        let mut width = 0;
        for &(at, _, w) in graphemes.iter().rev().filter(|&&(at, _, _)| at < end) {
            if width + w > room {
                break;
            }
            width += w;
            start = at;
        }
        start
    };
    let tail = fit_back(text.len());
    if cursor >= tail {
        return (tail..text.len(), cols(&text[tail..cursor]));
    }
    if before <= room {
        let mut end = 0;
        let mut width = 0;
        for &(_, stop, w) in &graphemes {
            if width + w > room {
                break;
            }
            width += w;
            end = stop;
        }
        return (0..end, before);
    }
    let start = fit_back(cursor);
    (start..cursor, cols(&text[start..cursor]))
}

/// What a client-form field's row shows of its value at `room` columns, and
/// the caret's column in it ([`field_window`]): the id and the port around
/// their caret, the entry's own id from its end, and the secret as a mask —
/// one mark a character, the last `room` of them, its value never drawn,
/// since a flowed row is committed to scrollback as text.
fn client_field_shown(form: &McpClientForm, field: McpClientField, room: usize) -> (String, usize) {
    let window = |text: &str, cursor: usize| {
        let (range, caret) = field_window(text, cursor, room);
        (text[range].to_string(), caret)
    };
    match field {
        McpClientField::Port => window(form.port.text(), form.port.cursor()),
        McpClientField::ClientId => match &form.fixed_client_id {
            Some(id) => window(id, id.len()),
            None => window(form.client_id.text(), form.client_id.cursor()),
        },
        McpClientField::Secret => {
            let shown = form.secret.char_count().min(room);
            (std::iter::repeat_n(LOGIN_MASK_CHAR, shown).collect(), shown)
        }
    }
}

/// A client-form field's prompt.
const fn client_prompt(field: McpClientField) -> &'static str {
    match field {
        McpClientField::Port => MCP_CLIENT_PORT_PROMPT,
        McpClientField::ClientId => MCP_CLIENT_ID_PROMPT,
        McpClientField::Secret => MCP_CLIENT_SECRET_PROMPT,
    }
}

/// Where the client form's caret sits: the focused field's prompt — the row
/// is found by it in the built page — and the column of that field's caret
/// in what it shows. What [`client_field_row`] draws, so the two agree.
pub(super) fn client_caret(form: &McpClientForm, width: u16) -> (&'static str, usize) {
    let prompt = client_prompt(form.field);
    let (_, caret) = client_field_shown(form, form.field, client_field_room(width));
    (prompt, cols(MODEL_INDENT) + cols(prompt) + caret)
}

/// One form field row: the prompt — lit on the field taking keys — then the
/// value, or `note` in its place while the field is empty.
fn client_field_row(
    form: &McpClientForm,
    field: McpClientField,
    note: &str,
    width: u16,
) -> Line<'static> {
    let fixed = field == McpClientField::ClientId && form.fixed_client_id.is_some();
    let focused = form.field == field && !fixed;
    let prompt_ink = if focused {
        model_selected_color()
    } else {
        model_meta_color()
    };
    let room = client_field_room(width);
    let (shown, _) = client_field_shown(form, field, room);
    let (text, ink) = if shown.is_empty() {
        (ellipsize(note, room), model_meta_color())
    } else {
        let ink = if focused {
            ai_color()
        } else if fixed {
            model_meta_color()
        } else {
            model_id_color()
        };
        (shown, ink)
    };
    Line::from(vec![
        Span::raw(MODEL_INDENT),
        Span::styled(client_prompt(field), Style::new().fg(prompt_ink)),
        Span::styled(text, Style::new().fg(ink)),
    ])
}

/// One labelled fact row: `value` beside its label where the row holds
/// both, under it where it doesn't — so a narrow terminal never breaks an
/// address mid-way beside the label.
fn client_fact_rows(
    label: &'static str,
    value: &str,
    ink: Style,
    width: u16,
) -> Vec<Line<'static>> {
    let label_ink = Style::new().fg(mcp_detail_label_color());
    if cols(MODEL_INDENT) + cols(label) + cols(value) <= usize::from(width) {
        return vec![Line::from(vec![
            Span::raw(MODEL_INDENT),
            Span::styled(label, label_ink),
            Span::styled(value.to_string(), ink),
        ])];
    }
    let mut lines = vec![mcp_line(label.trim_end(), label_ink, width)];
    let room = usize::from(width).saturating_sub(cols(MODEL_INDENT)).max(1) as u16;
    lines.extend(
        wrap_output(value, room)
            .into_iter()
            .map(|row| Line::from(vec![Span::raw(MODEL_INDENT), Span::styled(row, ink)])),
    );
    lines
}

/// A fact row whose value is a URL: [`client_fact_rows`]' layout, the URL
/// linked verbatim (`model_url_rows`, `whole_url_run`) so a click opens
/// exactly what is shown, on every row it wraps onto.
fn client_link_rows(label: &'static str, url: &str, width: u16) -> Vec<Line<'static>> {
    let label_ink = Style::new().fg(mcp_detail_label_color());
    let ink = model_id_color();
    if cols(MODEL_INDENT) + cols(label) + cols(url) <= usize::from(width)
        && let Some((text, style)) = whole_url_run(url, Style::new().fg(ink))
    {
        return vec![Line::from(vec![
            Span::raw(MODEL_INDENT),
            Span::styled(label, label_ink),
            Span::styled(text, style),
        ])];
    }
    let mut lines = vec![mcp_line(label.trim_end(), label_ink, width)];
    lines.extend(model_url_rows(url, ink, width));
    lines
}

/// The redirect URI rows: the address the sign-in will send for the port
/// typed, or what to do while the port is no port. A fact like the issuer,
/// in the issuer's colour — the accent is the lit field's alone.
fn client_redirect_rows(form: &McpClientForm, width: u16) -> Vec<Line<'static>> {
    match form.redirect_uri() {
        Some(uri) => client_fact_rows(
            MCP_CLIENT_REDIRECT_LABEL,
            &uri,
            Style::new().fg(model_id_color()),
            width,
        ),
        None => vec![Line::from(vec![
            Span::raw(MODEL_INDENT),
            Span::styled(
                MCP_CLIENT_REDIRECT_LABEL,
                Style::new().fg(mcp_detail_label_color()),
            ),
            Span::styled(
                ellipsize(
                    MCP_CLIENT_REDIRECT_UNSET,
                    usize::from(width)
                        .saturating_sub(cols(MODEL_INDENT) + cols(MCP_CLIENT_REDIRECT_LABEL))
                        .max(1),
                ),
                Style::new().fg(model_meta_color()),
            ),
        ])],
    }
}

/// The client form (`docs/extensions/mcp.md` *Pre-registered clients*): facts and
/// fields only — the sign-in's own reason, when the form is back; the
/// issuer, the server's documentation link and the redirect URI to
/// register, one block; the fields; what stopped the last submit; the keys.
/// An entry's own client is shown, not asked for: its secret is the one
/// field, and its port its entry's.
fn client_form_lines(
    form: &McpClientForm,
    server: &McpServerSnapshot,
    width: u16,
) -> Vec<Line<'static>> {
    let fixed = form.fixed_client_id.is_some();
    let mut lines = vec![
        model_rule(width),
        title_line(&format!("{MCP_CLIENT_TITLE}{}", server.name), width),
        Line::default(),
    ];
    if let Some(reason) = &form.reason {
        lines.extend(model_linked_rows(reason, error_color(), width));
    }
    // The address the sign-in will send: always for a client entered here,
    // and for an entry's own only where the entry pins the port — one that
    // takes any free port has no address to show.
    let redirect = form.shows_redirect();
    let mut facts = Vec::new();
    if !form.issuer.is_empty() {
        facts.extend(client_fact_rows(
            MCP_CLIENT_ISSUER_LABEL,
            &crate::mcp::issuer_display(&form.issuer),
            Style::new().fg(model_id_color()),
            width,
        ));
    }
    // What the server says about itself: its documentation link, the URL
    // alone, linked.
    if let Some(url) = &form.documentation {
        facts.extend(client_link_rows(MCP_CLIENT_DOCS_LABEL, url, width));
    }
    if redirect {
        facts.extend(client_redirect_rows(form, width));
    }
    if form.reason.is_some() && !facts.is_empty() {
        lines.push(Line::default());
    }
    if form.reason.is_some() || !facts.is_empty() {
        lines.extend(facts);
        lines.push(Line::default());
    }
    if !fixed {
        lines.push(client_field_row(form, McpClientField::Port, "", width));
    }
    lines.push(client_field_row(form, McpClientField::ClientId, "", width));
    let secret_note = if form.keeps_secret() {
        MCP_CLIENT_SECRET_KEPT
    } else if fixed {
        ""
    } else {
        MCP_CLIENT_SECRET_OPTIONAL
    };
    lines.push(client_field_row(
        form,
        McpClientField::Secret,
        secret_note,
        width,
    ));
    if let Some(error) = &form.error {
        lines.extend(wrapped(error, Style::new().fg(error_color()), width));
    }
    lines.push(Line::default());
    let hint = if fixed {
        MCP_CLIENT_SECRET_HINT
    } else {
        MCP_CLIENT_HINT
    };
    lines.extend(dim_wrapped(hint, width));
    lines.push(model_rule(width));
    lines
}

/// The page `Change OAuth client` shows while the server's authorization
/// server is looked up for the form: the form's title over one status line
/// and the one key — nothing to type, and nothing said about the provider.
fn lookup_lines(server: &McpServerSnapshot, width: u16) -> Vec<Line<'static>> {
    let mut lines = vec![
        model_rule(width),
        title_line(&format!("{MCP_CLIENT_TITLE}{}", server.name), width),
        Line::default(),
    ];
    lines.extend(dim_wrapped(MCP_CLIENT_LOOKUP, width));
    lines.extend([
        Line::default(),
        dim_line(HOOKS_DETAIL_HINT, width),
        model_rule(width),
    ]);
    lines
}

/// What the `URL >` field shows of the redirect URL pasted into it: the end
/// of one too long for the row ([`field_tail`]). The caret's seat reads it
/// too.
pub(super) fn shown_redirect(input: &str, width: u16) -> &str {
    field_tail(input, cols(MODEL_INDENT) + cols(MCP_AUTH_PROMPT), width)
}

/// The OAuth page: the flow's narration, the authorize URL (`c` to copy),
/// and the `URL >` paste-the-redirect fallback — or, while the sign-in
/// waits on the user for an OAuth client, the client form; or, while the
/// authorization server is looked up for that form, a status line; or,
/// once it has failed, the reason.
fn auth_lines(menu: &McpMenu, server: &McpServerSnapshot, width: u16) -> Vec<Line<'static>> {
    if let Some(reason) = &menu.auth.failed {
        return auth_failed_lines(reason, server, width);
    }
    if let Some(form) = &menu.auth.client {
        return client_form_lines(form, server, width);
    }
    if menu.auth.lookup {
        return lookup_lines(server, width);
    }
    let mut lines = vec![
        model_rule(width),
        title_line(&format!("Authenticating with {}…", server.name), width),
        Line::default(),
    ];
    // Nothing is launched: the URL on this page is the way in, opened by
    // hand (a click, or `c` and a paste).
    match &menu.auth.url {
        Some(url) => {
            lines.extend(dim_wrapped(MCP_AUTH_COPY_NOTE, width));
            // A real hyperlink (`docs/rendering/links.md`), the `/login` sign-in pages'
            // way: an authorize URL is wider than any row, so it hard-breaks,
            // and a terminal's own detection reads row text — the first row
            // opened a truncated URL and the rest were no links at all. Every
            // fragment carries the whole URL now, verbatim, so a click opens
            // exactly what `c` copies; the accent
            // the page has always lit it in stays, underlined.
            lines.extend(model_url_rows(url, model_selected_color(), width));
        }
        None => lines.push(dim_line(MCP_AUTH_WAITING, width)),
    }
    lines.push(Line::default());
    lines.extend(dim_wrapped(MCP_AUTH_PASTE_NOTE, width));
    // The `URL > {input}` field — the caret parks at its end
    // (`cursor_position`'s branch), so it reads as the one typable line.
    lines.push(Line::from(vec![
        Span::raw(MODEL_INDENT),
        Span::styled(MCP_AUTH_PROMPT, Style::new().fg(model_meta_color())),
        Span::styled(
            shown_redirect(&menu.auth.input, width).to_string(),
            Style::new().fg(ai_color()),
        ),
    ]));
    if menu.auth.submitted {
        lines.push(dim_line(MCP_AUTH_SUBMITTED, width));
    }
    if let Some(error) = &menu.auth.error {
        // A reason can name a page to visit (an authorization server's
        // `error_uri`): its URL is linked, the `/login` failures' rule.
        lines.extend(model_linked_rows(error, error_color(), width));
    }
    lines.push(Line::default());
    // Wrapped: "Press Esc to go back" is the note's actionable tail.
    lines.extend(dim_wrapped(MCP_AUTH_RETURN_NOTE, width));
    lines.push(model_rule(width));
    lines
}

/// The whole framed body for the menu's current page — empty when the menu
/// is closed. What [`render_mcp_menu`] paints and [`mcp_menu_height`] counts.
#[must_use]
pub fn mcp_view_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    let Some(menu) = &app.mcp_menu else {
        return Vec::new();
    };
    // Derived, never stored: the `/settings` **MCP** row the session runs.
    let mcp_on = app.settings().mcp_active();
    match &menu.page {
        McpPage::List => list_lines(menu, mcp_on, width),
        page => {
            let Some(server) = menu.current_server() else {
                return list_lines(menu, mcp_on, width);
            };
            match page {
                McpPage::Server => server_lines(menu, server, width),
                McpPage::Listing(offer) => listing_lines(menu, server, *offer, width),
                McpPage::Detail(McpOffer::Tools, row) => tool_lines_page(server, *row, width),
                McpPage::Detail(McpOffer::Resources, row) => {
                    resource_lines_page(server, *row, width)
                }
                McpPage::Detail(McpOffer::Prompts, row) => {
                    prompt_lines_page(app.mcp_prompts().commands(), server, *row, width)
                }
                McpPage::Detail(McpOffer::Skills, row) => {
                    skill_lines_page(app, server, *row, width)
                }
                McpPage::Auth => auth_lines(menu, server, width),
                McpPage::List => unreachable!("matched above"),
            }
        }
    }
}

/// The inline live-region height when the `/mcp` manager is open, or `None`
/// when it isn't — the hooks menu's rule: the streaming strip keeps its rows
/// above the menu (`layout::view_height`), the body is the built
/// line count, clamped to the terminal.
#[must_use]
pub fn mcp_menu_height(app: &App, width: u16, term_height: u16) -> Option<u16> {
    app.mcp_menu.as_ref()?;
    let body = u16::try_from(mcp_view_lines(app, width).len()).unwrap_or(u16::MAX);
    Some(super::layout::view_height(app, width, body, term_height))
}

/// Render the inline `/mcp` manager into the live region, in place of the
/// composer — bottom-anchored, so a page taller than the area keeps its tail
/// (the hint, the bottom rule) on screen while the skipped top flows into
/// scrollback (`docs/architecture/view-flow.md`). Pure — `render_live` paints this. See
/// `docs/extensions/mcp.md`.
pub fn render_mcp_menu(area: Rect, buf: &mut Buffer, app: &App) {
    super::view_flow::render_framed_tail(area, buf, mcp_view_lines(app, area.width));
}
