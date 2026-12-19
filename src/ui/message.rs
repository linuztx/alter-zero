//! Rendering one committed message: the role-bulleted user/assistant/system/
//! error lines, the `/compact` marker cell (`docs/context/compact.md`) and the
//! `/goal` cell with a tool result's hanging gutter (`docs/slash-commands/goal.md`).
//! A `/recap` uses the same gutter (docs/slash-commands/recap.md).
//!
//! The walk over the whole history lives in
//! [`conversation`](super::conversation).

use super::assistant::{assistant_lines, assistant_rows, expand_code_tabs};
use super::file_cell::{gutter_row, gutter_row_spans, gutter_row_styled};
use super::theme::*;
use super::wrap::{WrapMode, cols, wrap_output};
use super::*;
use crate::recap::{NEXT_LABEL, RECAP_LABEL};

/// An assistant reply's rows — [`message_lines`]`(Role::Assistant, …)`, the
/// same rows from the same renderer — handed out one at a time instead of
/// collected, for a caller that keeps rows in another form
/// (`assistant_rows`).
pub(super) fn assistant_message_rows(text: &str, width: u16, emit: impl FnMut(Line<'static>)) {
    assistant_rows(text, width, AI_BULLET, ai_color(), emit);
}

/// Build the styled, wrapped lines for one message.
///
/// The first line carries a coloured role bullet; continuation lines are
/// indented to align under it. Returned lines are `'static` (owned), so the
/// caller can hand them to `insert_before` without lifetime juggling.
#[must_use]
pub fn message_lines(role: Role, text: &str, width: u16) -> Vec<Line<'static>> {
    message_cell(role, text, width).0
}

/// The same cell with its wrapped heading height for the Ctrl+O pager
/// (docs/rendering/transcript-navigation.md). Plain messages have no heading.
pub(super) fn message_cell(role: Role, text: &str, width: u16) -> (Vec<Line<'static>>, usize) {
    let (bullet, color) = match role {
        Role::User => (USER_BULLET, user_color()),
        Role::Assistant => (AI_BULLET, ai_color()),
        Role::Error => (ERROR_BULLET, error_color()),
        Role::System | Role::Local | Role::UserGoal => (SYSTEM_BULLET, system_color()),
        Role::Shell => (SHELL_BULLET, shell_mode_color()),
    };
    // Only the assistant's replies are markdown; user/shell/notice text stays
    // literal (a user pasting ``` must not be code-blocked, and the dark-bg
    // padding math below assumes plain wrapped lines). See `docs/rendering/markdown.md`.
    if role == Role::Assistant {
        return (assistant_lines(text, width, bullet, color), 0);
    }
    // A submitted goal stores only the objective. A local control or summary
    // carries its own heading, followed by any detail on the next line.
    let (text, detail) = match role {
        Role::UserGoal => (crate::goal::GOAL_SET_LABEL, Some(text)),
        Role::Local => text
            .split_once('\n')
            .map_or((text, None), |(title, body)| (title, Some(body))),
        _ => (text, None),
    };
    let text_style = if matches!(role, Role::UserGoal | Role::Local) {
        Style::new().add_modifier(Modifier::BOLD)
    } else {
        Style::default()
    };
    let content_width = width.saturating_sub(BULLET_WIDTH).max(1);
    let bullet_style = Style::new().fg(color).add_modifier(Modifier::BOLD);

    // User messages get the dark full-width block; a shell command's header
    // (`! pwd`) shares it — the mock's "dark line, like a user message".
    let dark = matches!(role, Role::User | Role::Shell);
    let bg = if dark {
        Style::new().bg(user_bg_color())
    } else {
        Style::default()
    };
    let cw = content_width as usize;
    // Literal text keeps its own spacing — a run of spaces the user typed, a
    // pasted line's indentation, a `!` command's quoted spaces — wrapped at
    // word boundaries with the whitespace preserved ([`wrap_output`], the tool
    // output rows' wrapper), tabs expanded for display like a code block's
    // (a tab paints as zero cells but measures as one, which left the dark
    // row a column short of the edge). The composer shows the draft that
    // way, so the bubble it becomes agrees with it (`docs/input/textarea.md`).
    let mut lines: Vec<_> = wrap_output(&expand_code_tabs(text), content_width)
        .into_iter()
        .enumerate()
        .map(|(i, line)| {
            // Pad to content_width *columns* (not chars) so the background fills
            // the full terminal row even when the line holds wide CJK/emoji.
            let padded = if dark {
                let pad = " ".repeat(cw.saturating_sub(cols(&line)));
                format!("{line}{pad}")
            } else {
                line
            };
            let lead = if i == 0 {
                Span::styled(bullet.to_string(), bullet_style)
            } else {
                Span::raw(INDENT.to_string())
            };
            Line::from(vec![lead, Span::styled(padded, text_style)]).style(bg)
        })
        .collect();
    let Some(body) = detail else {
        return (lines, 0);
    };
    let header = lines.len();
    let gutter = u16::try_from(cols(TOOL_RESULT_PREFIX)).unwrap_or(u16::MAX);
    let wrap_width = width.saturating_sub(gutter).max(1);
    if role == Role::Local && text == RECAP_LABEL {
        let style = Style::new()
            .fg(tool_dim_color())
            .add_modifier(Modifier::ITALIC);
        let label = style.fg(system_color()).add_modifier(Modifier::BOLD);
        // The two fields are single paragraphs. Only the final source line
        // can carry an action. Style its prefix by source range, even when
        // the label itself wraps or the wrapper consumes its trailing space.
        let body = expand_code_tabs(body);
        let mut sources = body.split('\n').peekable();
        while let Some(source) = sources.next() {
            let next =
                lines.len() > header && sources.peek().is_none() && source.starts_with(NEXT_LABEL);
            WrapMode::Output.scan(source, usize::from(wrap_width), &mut |row| {
                let index = lines.len() - header;
                let line = if !next || row.start >= NEXT_LABEL.len() {
                    gutter_row_styled(index, source[row].to_string(), style)
                } else if row.end <= NEXT_LABEL.len() {
                    gutter_row_styled(index, source[row].to_string(), label)
                } else {
                    gutter_row_spans(
                        index,
                        vec![
                            Span::styled(&NEXT_LABEL[row.start..], label),
                            Span::styled(source[NEXT_LABEL.len()..row.end].to_string(), style),
                        ],
                    )
                };
                lines.push(line);
            });
        }
        return (lines, header);
    }
    lines.extend(
        wrap_output(&expand_code_tabs(body), wrap_width)
            .into_iter()
            .enumerate()
            .map(|(i, row)| gutter_row(i, row, Some(tool_output_color()))),
    );
    (lines, header)
}

/// The inline `/compact` marker cell: the one-line `● Context compacted`
/// notice in the system-notice dress (cyan bullet, literal text), carrying a
/// dim ` · {before} → {after} tokens` shrink clause when the marker recorded
/// the gauge (0/0 — an old rollout — hides it), a dim ` · {elapsed}` clause
/// when it recorded how long the summarization turn ran
/// ([`format_elapsed`]-humanized; 0 hides it), and a dim ` · auto` tag for an
/// auto-triggered compaction. A single unwrapped line, the [`summary_lines`]
/// precedent. The summary body never shows inline — it expands in the Ctrl+O
/// transcript only (`compaction_full_lines`). See `docs/context/compact.md`.
#[must_use]
pub fn compaction_lines(compaction: &crate::app::Compaction, width: u16) -> Vec<Line<'static>> {
    let _ = width; // one unwrapped line, like summary_lines
    let bullet_style = Style::new().fg(system_color()).add_modifier(Modifier::BOLD);
    let dim = Style::new().fg(tool_dim_color());
    let mut spans = vec![
        Span::styled(SYSTEM_BULLET.to_string(), bullet_style),
        Span::raw(COMPACTED_NOTICE.to_string()),
    ];
    if compaction.before > 0 || compaction.after > 0 {
        spans.push(Span::styled(
            format!(
                " · {} → {} tokens",
                format_token_count(usize::try_from(compaction.before).unwrap_or(usize::MAX)),
                format_token_count(usize::try_from(compaction.after).unwrap_or(usize::MAX)),
            ),
            dim,
        ));
    }
    if compaction.secs > 0 {
        spans.push(Span::styled(
            format!(" · {}", format_elapsed(compaction.secs)),
            dim,
        ));
    }
    // A summary written while the agent kept working says so; it is
    // automatic by nature, so the tag replaces `auto` rather than joining it
    // (docs/context/background-compaction.md *What the user sees*).
    if compaction.background {
        spans.push(Span::styled(" · background".to_string(), dim));
    } else if compaction.auto {
        spans.push(Span::styled(" · auto".to_string(), dim));
    }
    vec![Line::from(spans)]
}

/// The Ctrl+O transcript's expanded `/compact` cell: the marker line with the
/// model-written handoff summary wrapped dim + indented below it — what the
/// bridge will replay to the model, readable in place. An empty summary shows
/// just the marker. See `docs/context/compact.md`.
pub(super) fn compaction_full_lines(
    compaction: &crate::app::Compaction,
    width: u16,
) -> Vec<Line<'static>> {
    let mut lines = compaction_lines(compaction, width);
    if compaction.summary.is_empty() {
        return lines;
    }
    let body_width = width.saturating_sub(BULLET_WIDTH).max(1);
    let dim = Style::new().fg(tool_dim_color());
    for row in wrap_text(&compaction.summary, body_width) {
        lines.push(Line::from(vec![
            Span::raw(INDENT.to_string()),
            Span::styled(row, dim),
        ]));
    }
    lines
}

/// A hook-injected conversation entry's transcript cell (`docs/extensions/hooks.md`):
/// a dim `● {label}` heading over the wire text, wrapped + indented — what
/// the model read, readable in place. **Transcript-only**: the inline view
/// skips the item entirely (Claude Code hides these from its normal view
/// too), so this renders nowhere else.
pub(super) fn hook_note_lines(note: &crate::app::HookNote, width: u16) -> Vec<Line<'static>> {
    let dim = Style::new().fg(tool_dim_color());
    // An update can also be a pause or a clear. Reserve the edit heading
    // for the user's action while keeping the delivered instructions visible.
    let label = match note.label.as_str() {
        crate::goal::GOAL_UPDATE_LABEL => "Goal instructions",
        label => label,
    };
    let mut lines = vec![Line::from(Span::styled(
        format!("{SYSTEM_BULLET}{label}"),
        dim,
    ))];
    let body_width = width.saturating_sub(BULLET_WIDTH).max(1);
    for row in wrap_text(&note.text, body_width) {
        lines.push(Line::from(vec![
            Span::raw(INDENT.to_string()),
            Span::styled(row, dim),
        ]));
    }
    lines
}

/// The stamp footer under a **user** message in the transcript: a blank row,
/// then the dim timestamp right-aligned flush to `width`. Empty for an empty
/// timestamp (no clock injected). Only user messages get this — the other item
/// kinds record a stamp too but never display it. Called **only** from the
/// transcript builder — the inline view stays stamp-free.
pub(super) fn user_stamp_lines(timestamp: &str, width: u16) -> Vec<Line<'static>> {
    if timestamp.is_empty() {
        return Vec::new();
    }
    let pad = (width as usize).saturating_sub(cols(timestamp));
    vec![
        Line::default(),
        Line::from(vec![
            Span::raw(" ".repeat(pad)),
            Span::styled(timestamp.to_string(), Style::new().fg(timestamp_color())),
        ]),
    ]
}
