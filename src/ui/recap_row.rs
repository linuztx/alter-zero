//! The strip's row while the recap the user asked for is being written —
//! `● Recapping the conversation… (esc to cancel)`
//! (`docs/slash-commands/recap.md`). Built from the MCP prompt's loading row
//! ([`prompt_cell`](super::prompt_cell)): it stands in the preview slot for
//! the few seconds it takes, is squeezed out of a short terminal rather than
//! flowed into its scrollback, and leaves as the cell lands. That cell is a
//! [`Role::Local`] notice, drawn as every other one is
//! ([`message`](super::message)).

use super::prompt_cell::working_line;
use super::theme::*;
use super::wrap::cols;
use super::*;

/// The row at `width`: the label, then the way out of it where both fit.
pub(super) fn recap_line(pulse: Duration, width: u16) -> Line<'static> {
    let mut line = working_line(RECAP_WRITING, pulse, width);
    if line.width() + cols(RECAP_CANCEL_HINT) <= usize::from(width) {
        line.push_span(Span::styled(RECAP_CANCEL_HINT, tool_dim_color()));
    }
    line
}
