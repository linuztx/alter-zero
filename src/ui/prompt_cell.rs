//! An MCP prompt's rows in the conversation: `● Loading prompt from Vercel…`
//! in the strip while its server is asked, the dim `Loaded prompt · 12 lines`
//! it settles into, and its text in Ctrl+O (`docs/extensions/mcp-prompts.md`).
//! The live row is the MCP call's ([`tool`](super::tool)), the settled one
//! the thinking line's ([`reasoning`](super::reasoning)), and the text a hook
//! note's ([`message`](super::message)), but laid out as its server wrote it.

use super::assistant::expand_code_tabs;
use super::mcp_view::count_noun;
use super::reasoning::settled_span;
use super::theme::*;
use super::tool::{bullet_span, tool_status_color};
use super::wrap::{cols, ellipsize, wrap_output};
use super::*;

/// The strip's row for a prompt still on its way.
pub(super) fn loading_prompt_line(server: &str, pulse: Duration, width: u16) -> Line<'static> {
    let label = format!(
        "{MCP_PROMPT_LOADING_PREFIX}{}{MCP_CALLING_SUFFIX}",
        crate::mcp::capitalize_server(server)
    );
    under_way_line(&label, None, pulse, width)
}

/// The strip's row for something under way with no body to show — a prompt on
/// its way, a recap being written, a `/cd` — its bullet blinking like a
/// running call's. The `aside` is the one fact beside its name, dim and in
/// parentheses as the status line's are: how long it has been, or the key
/// that stops it. It is left out whole where it doesn't fit.
pub(super) fn under_way_line(
    label: &str,
    aside: Option<&str>,
    pulse: Duration,
    width: u16,
) -> Line<'static> {
    let room = usize::from(width).saturating_sub(cols(TOOL_BULLET)).max(1);
    let aside = aside
        .map(|aside| format!(" ({aside})"))
        .filter(|aside| cols(label) + cols(aside) <= room);
    let mut line = Line::from(vec![
        bullet_span(tool_status_color(ToolStatus::Running), Some(pulse)),
        Span::styled(
            ellipsize(label, room),
            Style::new()
                .fg(tool_name_color())
                .add_modifier(Modifier::BOLD),
        ),
    ]);
    if let Some(aside) = aside {
        line.push_span(Span::styled(aside, Style::new().fg(tool_dim_color())));
    }
    line
}

/// The row a loaded prompt leaves in scrollback: how much the model was
/// given, which the command above it doesn't say.
#[must_use]
pub fn loaded_prompt_line(note: &crate::app::HookNote) -> Line<'static> {
    let lines = crate::mcp::prompt_block_lines(&note.text);
    Line::from(settled_span(format!(
        "{MCP_PROMPT_LOADED}{FOOTER_SEPARATOR}{}{EXPAND_HINT}",
        count_noun(lines, "line")
    )))
}

/// The Ctrl+O transcript's cell: the command over the text the model read.
/// Its lines keep their own spacing, since a prompt is as often a template
/// or a listing as prose.
pub(super) fn loaded_prompt_full_lines(
    note: &crate::app::HookNote,
    width: u16,
) -> Vec<Line<'static>> {
    let dim = Style::new().fg(tool_dim_color());
    let body_width = width.saturating_sub(BULLET_WIDTH).max(1);
    let heading = Line::from(Span::styled(format!("{SYSTEM_BULLET}{}", note.label), dim));
    std::iter::once(heading)
        .chain(
            wrap_output(&expand_code_tabs(&note.text), body_width)
                .into_iter()
                .map(|row| Line::from(vec![Span::raw(INDENT), Span::styled(row, dim)])),
        )
        .collect()
}
