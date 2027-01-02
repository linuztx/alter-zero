//! The collapsed tool group's two looks (`docs/tools/tool-groups.md`) — Claude
//! Code's non-verbose tool view, over reads, searches, listings, shell
//! commands, the steps that work a running program, a persistent turn's
//! sleeps and MCP calls.
//!
//! **Live**, in the strip while the group is open — its bullet blinking for
//! as long as the group stays open, between calls too, because the next call
//! may well be another read:
//!
//! ```text
//! ● Reading 1 file, listing 1 directory… (ctrl+o to expand)
//!   ⎿  $ ls -la
//! ```
//!
//! — or, while the row shows a shell command the model described, that
//! description in place of the clauses:
//!
//! ```text
//! ● Showing current directory and list its contents… (ctrl+o to expand)
//!   ⎿  $ pwd && ls -la
//! ```
//!
//! **Settled**, in scrollback once something that is not part of it arrives —
//! bullet-less and dim, the settled thought's dress, since what is left is a
//! fact about the turn:
//!
//! ```text
//! Ran 1 shell command, read 1 file, listed 1 directory (ctrl+o to expand)
//! ```
//!
//! An MCP call names the servers it reached — `Called Deepwiki 2 times, read
//! 1 file (ctrl+o to expand)` — and its row the call itself, `Deepwiki -
//! ask_question(repoName: "…")` (`docs/tools/tool-groups.md` *MCP calls*).
//!
//! Every call stays whole in the Ctrl+O transcript; this is only what the
//! conversation shows of them.

use std::ops::Range;

use super::theme::*;
use super::tool::{
    answer_rows, bullet_span, cut_row, cut_rows, display_command, header_cut, is_command_tool,
    result_row, running_line_count, server_says,
};
use super::wrap::{cols, ellipsize, wrap_output};
use super::*;
use crate::app::{
    EditLines, GroupCounts, GroupHintItem, GroupKind, ToolDraft, group_counts, group_kind,
    leading_group_calls, pending_edit_lines, previewed_display, read_session, step_session,
};

/// One clause of a group's line: its verb, what it counts, and what rides
/// beside it — the lines the scratchpad edits changed, the calls that
/// errored.
struct Clause {
    verb: &'static str,
    body: ClauseBody,
    lines: Option<EditLines>,
    /// How many of the clause's calls errored, said dim after it — `· 1
    /// errored`: the commands' failures ride the first clause about commands
    /// or the sessions they run in, the MCP calls' their own clause
    /// (`docs/tools/tool-groups.md` *Failures*, *MCP calls*). None at 0.
    errored: usize,
}

/// What a clause counts, in the order it reads.
enum ClauseBody {
    /// The count, bold, then its noun: `2 files`.
    Counted { count: usize, noun: &'static str },
    /// A noun that names no number: a listing of the running sessions names
    /// no session to count.
    Bare(&'static str),
    /// The servers a run of MCP calls reached, then — past one call — how
    /// many calls, bold: `Deepwiki, Context7 3 times`; one call is the server
    /// alone, the line its own cell always settled as (`docs/tools/tool-groups.md`
    /// *MCP calls*).
    Servers { names: String, calls: usize },
}

/// A group's clauses in the reference's order — what it did, then what it
/// read: scratchpad edits, shell commands and the steps that worked a running
/// program, the times a persistent turn slept between them, its looks at the
/// clock, the MCP servers it called, then searches, reads and listings — each verb in the tense the
/// group is in (`Searching for` while it runs, `Searched for` once it is
/// over), nouns in the plural past one.
fn clauses(counts: &GroupCounts, active: bool) -> Vec<Clause> {
    let pick = |live: &'static str, done: &'static str| if active { live } else { done };
    let plural = |count: usize, one: &'static str, many: &'static str| {
        if count == 1 { one } else { many }
    };
    let clause = |verb, body| Clause {
        verb,
        body,
        lines: None,
        errored: 0,
    };
    let counted = |verb, count, noun| clause(verb, ClauseBody::Counted { count, noun });
    // The commands' failures, for the first clause about commands or the
    // sessions they run in.
    let mut failed = counts.failed;
    let mut out = Vec::new();
    if counts.edits > 0 {
        out.push(Clause {
            lines: Some(counts.lines),
            ..counted(
                pick("making", "made"),
                counts.edits,
                plural(counts.edits, "scratchpad edit", "scratchpad edits"),
            )
        });
    }
    if counts.commands > 0 {
        out.push(Clause {
            errored: std::mem::take(&mut failed),
            ..counted(
                pick("running", "ran"),
                counts.commands,
                plural(counts.commands, "shell command", "shell commands"),
            )
        });
    }
    for (count, live, done) in [
        (counts.sends, "typing into", "typed into"),
        (counts.waits, "waiting on", "waited on"),
        (counts.kills, "stopping", "stopped"),
    ] {
        if count > 0 {
            out.push(Clause {
                errored: std::mem::take(&mut failed),
                ..counted(
                    pick(live, done),
                    count,
                    plural(count, "session", "sessions"),
                )
            });
        }
    }
    if counts.session_lists > 0 {
        out.push(Clause {
            errored: std::mem::take(&mut failed),
            ..clause(
                pick("listing", "listed"),
                ClauseBody::Bare("the running sessions"),
            )
        });
    }
    if counts.sleeps > 0 {
        out.push(counted(
            pick("sleeping", "slept"),
            counts.sleeps,
            plural(counts.sleeps, "time", "times"),
        ));
    }
    if counts.clock_checks > 0 {
        out.push(clause(
            pick("checking", "checked"),
            ClauseBody::Bare("the time"),
        ));
    }
    if counts.mcp_calls > 0 {
        out.push(Clause {
            errored: counts.mcp_failed,
            ..clause(
                pick("calling", "called"),
                ClauseBody::Servers {
                    names: crate::mcp::servers_label(&counts.mcp_servers),
                    calls: counts.mcp_calls,
                },
            )
        });
    }
    if counts.searches > 0 {
        out.push(counted(
            pick("searching for", "searched for"),
            counts.searches,
            plural(counts.searches, "pattern", "patterns"),
        ));
    }
    if counts.reads > 0 {
        out.push(counted(
            pick("reading", "read"),
            counts.reads,
            plural(counts.reads, "file", "files"),
        ));
    }
    if counts.resources > 0 {
        out.push(counted(
            pick("reading", "read"),
            counts.resources,
            plural(counts.resources, "resource", "resources"),
        ));
    }
    if counts.lists > 0 {
        out.push(counted(
            pick("listing", "listed"),
            counts.lists,
            plural(counts.lists, "directory", "directories"),
        ));
    }
    if counts.resource_lists > 0 {
        out.push(clause(
            pick("listing", "listed"),
            ClauseBody::Bare("MCP resources"),
        ));
    }
    out
}

/// The clauses as styled spans — `Read `, **`2`**, ` files, listed `, … —
/// every piece in `style`, the counts bold on top of it, the first verb
/// capitalised, and in `dim` the scratchpad edits' `+55 -2` and the calls
/// that errored — `· 1 errored` after the first clause about commands or
/// sessions, and after the MCP clause for its own (`docs/tools/tool-groups.md`
/// *Failures*, *MCP calls*). `active` closes an open group's line with a `…`.
fn summary_spans(
    counts: &GroupCounts,
    active: bool,
    style: Style,
    dim: Style,
) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    for (i, clause) in clauses(counts, active).into_iter().enumerate() {
        let verb = if i == 0 {
            capitalize(clause.verb)
        } else {
            format!(", {}", clause.verb)
        };
        spans.push(Span::styled(format!("{verb} "), style));
        let bold = style.add_modifier(Modifier::BOLD);
        match clause.body {
            ClauseBody::Counted { count, noun } => {
                spans.push(Span::styled(count.to_string(), bold));
                spans.push(Span::styled(format!(" {noun}"), style));
            }
            ClauseBody::Bare(noun) => spans.push(Span::styled(noun.to_string(), style)),
            ClauseBody::Servers { names, calls } => {
                spans.push(Span::styled(names, style));
                if calls > 1 {
                    spans.push(Span::styled(" ".to_string(), style));
                    spans.push(Span::styled(calls.to_string(), bold));
                    spans.push(Span::styled(" times".to_string(), style));
                }
            }
        }
        // `+55 -2`, dim beside the clause; a side that changed nothing is
        // left out.
        let lines = clause.lines.unwrap_or_default();
        for (count, sign) in [(lines.added, '+'), (lines.removed, '-')] {
            if count > 0 {
                spans.push(Span::styled(" ".to_string(), style));
                spans.push(Span::styled(format!("{sign}{count}"), dim));
            }
        }
        if clause.errored > 0 {
            spans.push(Span::styled(TOOL_GROUP_ERRORED_SEPARATOR.to_string(), dim));
            spans.push(Span::styled(
                format!("{} {TOOL_GROUP_ERRORED}", clause.errored),
                dim,
            ));
        }
    }
    if active {
        spans.push(Span::styled(TOOL_GROUP_ACTIVE_SUFFIX.to_string(), style));
    }
    spans
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// `spans` laid out in `room` columns with the dim `(ctrl+o to expand)` hint
/// after them: the hint goes first when the row is too narrow for both, then
/// the clauses are cut with a `…` (into one span — a cut count would read as
/// a different number).
fn fit(mut spans: Vec<Span<'static>>, hint: Style, room: usize) -> Vec<Span<'static>> {
    let text: String = spans.iter().map(|span| span.content.as_ref()).collect();
    if cols(&text) + cols(EXPAND_HINT) <= room {
        spans.push(Span::styled(EXPAND_HINT.to_string(), hint));
        return spans;
    }
    if cols(&text) <= room {
        return spans;
    }
    let style = spans.first().map_or_else(Style::new, |span| span.style);
    vec![Span::styled(
        cut_row(&text, room, ""),
        style.remove_modifier(Modifier::BOLD),
    )]
}

/// A closed group as **committed** lines — what the commit path writes when
/// the group closes and what every rebuild paints in its place
/// ([`conversation_lines`]): the one settled line over the members of the
/// group over `group` of `history` (a [`crate::app::group_run`]), what the
/// user was asked by a server on the way and answered (`answer_rows`), and
/// nothing else. The thoughts the turn settled while the group was open are part of
/// the run but show only in the Ctrl+O transcript, the line's `(ctrl+o to
/// expand)` saying where (`docs/tools/tool-groups.md` *Thoughts*).
#[must_use]
pub fn tool_group_lines(
    history: &[HistoryItem],
    group: Range<usize>,
    width: u16,
    paths: &PathDisplay,
) -> Vec<Line<'static>> {
    let through = &history[..group.end];
    let members: Vec<&ToolCall> = history[group]
        .iter()
        .filter_map(|item| match item {
            HistoryItem::Tool(tool) => Some(tool),
            _ => None,
        })
        .collect();
    let counts = group_counts(members.iter().copied(), through, paths);
    let style = Style::new().fg(reasoning_label_color());
    let mut lines = vec![Line::from(fit(
        summary_spans(&counts, false, style, style),
        style,
        usize::from(width),
    ))];
    lines.extend(
        members
            .into_iter()
            .flat_map(|tool| answer_rows(tool, width)),
    );
    lines
}

/// What the group's `⎿` row says a value is about.
enum HintText {
    /// A file — read, or edited in the scratchpad — as the session shows
    /// paths (`docs/tools/tools.md` *Path display*).
    Path(String),
    /// A command as it was typed — every line that has any text, its spacing
    /// kept — the session a step worked and what it typed, or an MCP call as
    /// its permission prompt names it, behind its `prompt`: `$ ` for a
    /// command, `session ` for a session its call could not name, `for ` for
    /// how long a sleep lasts, nothing for what a listing of the sessions
    /// found or for an MCP call.
    Command { prompt: &'static str, text: String },
}

fn hint_text(item: GroupHintItem<'_>, paths: &PathDisplay) -> HintText {
    let tool = match item {
        GroupHintItem::Call(tool)
            if crate::llm::tools::shell_launch_wire_name(&tool.name).is_some() =>
        {
            tool
        }
        GroupHintItem::Call(tool) => match group_kind(tool, paths) {
            Some(kind) if kind.is_session_step() => return session_hint(tool),
            Some(GroupKind::SessionList | GroupKind::Clock) => return answer_hint(tool),
            Some(GroupKind::Mcp) => return mcp_hint(tool),
            Some(GroupKind::Sleep) => {
                return HintText::Command {
                    prompt: TOOL_GROUP_SLEEP_PROMPT,
                    text: tool.args.clone(),
                };
            }
            // Whose, and which: neither is a path of this machine.
            Some(GroupKind::Resource | GroupKind::ResourceList) => {
                return HintText::Path(tool.args.clone());
            }
            _ => return HintText::Path(paths.display(&tool.args)),
        },
        other => return HintText::Path(paths.display(other.target())),
    };
    // A commit's `"$(cat <<'EOF' … EOF)"` gives way to the message it carries,
    // as on the cell header; then every line with any text.
    let command = display_command(tool);
    let lines: Vec<&str> = command
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    HintText::Command {
        prompt: TOOL_GROUP_COMMAND_PROMPT,
        text: lines.join("\n"),
    }
}

/// A session step's value: the session by its command, as the cell header
/// names it — `./configure.sh ← demo⏎`, `cargo build` — behind the `$ ` a
/// command wears; one its call could not name keeps its id, which `$ ` would
/// pass off as a program (`docs/tools/tool-groups.md` *Session steps*).
fn session_hint(tool: &ToolCall) -> HintText {
    let text = crate::llm::tools::flatten_one_line(&tool.args);
    let unnamed = step_session(tool).is_some_and(|id| {
        text == id
            || text
                .strip_prefix(id.as_str())
                .is_some_and(|rest| rest.starts_with(' '))
    });
    HintText::Command {
        prompt: if unnamed {
            TOOL_GROUP_SESSION_PROMPT
        } else {
            TOOL_GROUP_COMMAND_PROMPT
        },
        text,
    }
}

/// An MCP call's value: the call as its permission prompt names it — the
/// server, capitalized for display, the tool, and the arguments in the
/// `key: "value"` form in the model's own key order (`mcp::pretty_args`),
/// `Deepwiki - ask_question(repoName: "…")` — with no prompt in front of it
/// and no ` (MCP)` after it, the clause having said what it is
/// (`docs/tools/tool-groups.md` *MCP calls*). The record keeps the configured
/// spelling and the raw arguments; this lives only at the render seam.
fn mcp_hint(tool: &ToolCall) -> HintText {
    let label = tool
        .name
        .strip_suffix(crate::mcp::MCP_DISPLAY_SUFFIX)
        .unwrap_or(&tool.name);
    let label = crate::mcp::capitalize_display(label);
    let args = crate::mcp::pretty_args(&tool.args);
    HintText::Command {
        prompt: "",
        text: if args.is_empty() {
            label
        } else {
            format!("{label}({args})")
        },
    }
}

/// What a `bashlist` found, as its report's first line says it — `2 sessions
/// running`, `No sessions are running` (`pty::report::list`) — or the time a
/// `current_time` told, with no prompt, since neither names a command; empty
/// while it has answered nothing yet, which leaves the row out
/// (`docs/tools/tool-groups.md` *Session steps*, *Sleeps*).
fn answer_hint(tool: &ToolCall) -> HintText {
    let head = tool
        .output
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .trim_end_matches([':', '.']);
    HintText::Command {
        prompt: "",
        text: head.to_string(),
    }
}

/// A path on the `⎿` row, **wrapped** under the corner rather than cut —
/// its file name is at its end, which a cut would take — over as many rows
/// as it takes.
fn path_hint_rows(path: &str, room: usize) -> Vec<Line<'static>> {
    let width = u16::try_from(room.max(1)).unwrap_or(u16::MAX);
    wrap_output(path, width)
        .into_iter()
        .enumerate()
        .map(|(at, row)| result_row(usize::from(at > 0), row))
        .collect()
}

/// A command on the `⎿` row — its `prompt` and then its lines, **wrapped**,
/// each row after the first hanging under the text after the prompt — and,
/// when it is long, **cut** the collapsed cell header's way ([`header_cut`],
/// then [`cut_rows`]): its first two lines and 160 columns, at most two
/// rows, the `…` on the last kept word, so a heredoc that writes a whole
/// file is two rows rather than the file (`docs/tools/tool-groups.md` *What the
/// row says*). An already clipped command gives up space before its `…`
/// for the clock or outcome. A fully visible command keeps all its text.
fn command_hint_rows(
    prompt: &str,
    command: &str,
    tail: Option<&str>,
    room: usize,
) -> Vec<Line<'static>> {
    let hang = " ".repeat(cols(prompt));
    let text_room = room.saturating_sub(cols(prompt)).max(1);
    let (shown, cut) = header_cut(command);
    let marker = if cut { TOOL_HEADER_ELLIPSIS } else { "" };
    let rows = wrap_output(
        &format!("{shown}{marker}"),
        u16::try_from(text_room).unwrap_or(u16::MAX),
    );
    let clipped = cut || rows.len() > TOOL_HEADER_MAX_ROWS;
    let mut rows = cut_rows(rows, TOOL_HEADER_MAX_ROWS, text_room, "");
    if let Some(tail) = tail {
        let tail_width = cols(tail);
        match rows.last_mut() {
            Some(last) if cols(last.trim_end()) + tail_width <= text_room => {
                last.truncate(last.trim_end().len());
                last.push_str(tail);
            }
            // The last update before exit can widen "1 line" to "2 lines".
            // Move the existing ellipsis back instead of growing the strip
            // for a single frame.
            Some(last) if clipped && cols(TOOL_HEADER_ELLIPSIS) + tail_width <= text_room => {
                *last = cut_row(last, text_room, tail);
            }
            _ => rows.push(tail.trim_start().to_string()),
        }
    }
    rows.into_iter()
        .enumerate()
        .map(|(at, row)| match at {
            0 => result_row(0, format!("{prompt}{row}")),
            _ => result_row(1, format!("{hang}{row}")),
        })
        .collect()
}

/// The **open** group's live cell — the held reads plus, with `with_queue`,
/// the members leading the live tool queue (running, or waiting their turn in
/// a batch) — or nothing when there is no group to show, or **Verbose
/// output** is on. `pulse` blinks the bullet in the strip; `None` draws it
/// at rest (the permission prompt's still frame, which passes `with_queue:
/// false` because the call it asks about has a cell of its own there).
///
/// The `⎿` hint steps through the group's calls in the order they ran, each
/// value holding the row for [`GROUP_HINT_HOLD`](crate::app::GROUP_HINT_HOLD)
/// ([`App::group_hint`]) — so a batch that resolved within a frame still shows
/// every call's value, its first call first — and between rounds it keeps
/// saying what the group last did.
pub(super) fn live_group_lines(
    app: &App,
    width: u16,
    pulse: Option<Duration>,
    with_queue: bool,
) -> Vec<Line<'static>> {
    if app.settings().verbose {
        return Vec::new();
    }
    let held: Vec<&ToolCall> = app.held_group_calls().collect();
    let queued: Vec<&ToolCall> = if with_queue {
        leading_group_calls(app.tool_queue(), app.path_display()).collect()
    } else {
        Vec::new()
    };
    let paths = app.path_display();
    let mut counts = group_counts(
        held.iter().chain(queued.iter()).copied(),
        &app.history,
        paths,
    );
    if with_queue {
        // A queued scratchpad write counts the content it carries: the draft
        // it streamed, which the batch handed its cell
        // (docs/tools/write-streaming.md), else its announced arguments. The k-th
        // previewed call pairs with the k-th adopted draft, and the group's
        // calls lead the queue.
        let mut adopted = app.tool_drafts().queued();
        for tool in &queued {
            let draft = previewed_display(&tool.name)
                .then(|| adopted.next())
                .flatten();
            if group_kind(tool, paths) == Some(GroupKind::ScratchpadEdit) {
                counts.lines += pending_edit_lines(tool, draft.map(ToolDraft::content));
            }
        }
        // A scratchpad write still being generated is an edit already, its
        // lines counted as they arrive.
        for draft in app.group_drafts() {
            counts.add_edit(EditLines {
                added: draft.content().lines().count(),
                removed: 0,
            });
        }
    }
    if counts.is_empty() {
        return Vec::new();
    }
    let label = Style::new().fg(tool_name_color());
    let dim = Style::new().fg(tool_dim_color());
    let room = usize::from(width).saturating_sub(cols(TOOL_BULLET));
    let mut spans = vec![bullet_span(tool_running_color(), pulse)];
    let hint = app.group_hint(with_queue);
    // A described shell command on the row says what it is for in its own
    // words, in place of a clause that could only say a command ran
    // (docs/tools/tool-groups.md *Shell commands*). A turn that sleeps does
    // nothing else meanwhile, so it says only that — until it wakes, when it
    // is at work on whatever woke it (docs/llm/persistent-mode.md).
    let headline = match app.group_headline(with_queue) {
        Some(description) => vec![Span::styled(
            format!("{description}{TOOL_GROUP_ACTIVE_SUFFIX}"),
            label,
        )],
        None if hint.is_some_and(|item| is_asleep(item, paths)) => {
            vec![Span::styled(SLEEP_RUNNING, label)]
        }
        None => summary_spans(&counts, true, label, dim),
    };
    spans.extend(fit(headline, dim, room));
    let mut lines = vec![Line::from(spans)];
    if let Some(item) = hint {
        let room = usize::from(width).saturating_sub(cols(TOOL_RESULT_PREFIX));
        match hint_text(item, paths) {
            HintText::Path(path) => lines.extend(path_hint_rows(&path, room)),
            // A listing that has found nothing yet has nothing to say.
            HintText::Command { text, .. } if text.is_empty() => {}
            HintText::Command { prompt, text } => {
                let tail = hint_tail(app, item, with_queue, room.saturating_sub(cols(prompt)));
                lines.extend(command_hint_rows(prompt, &text, tail.as_deref(), room));
            }
        }
    }
    lines
}

/// Whether the value on the row is a `sleep` still under way.
fn is_asleep(shown: GroupHintItem<'_>, paths: &PathDisplay) -> bool {
    matches!(shown, GroupHintItem::Call(tool)
        if tool.status == ToolStatus::Running
            && group_kind(tool, paths) == Some(GroupKind::Sleep))
}

/// What the hint row adds after a command, a session step, a sleep or an MCP
/// call: while it runs, once it has run [`TOOL_GROUP_CLOCK_DELAY`], its
/// clock — ` (12s)`, then for a command ` (12s · 34 lines)` once it has
/// printed: the reference's collapsed group, so a long command — or a server
/// taking its time over a question — does not look frozen — and once it has
/// resolved, how it ended when that is not plainly done ([`outcome_tail`]).
/// Only the running call's own value wears the clock: a row still showing an
/// earlier call never borrows the clock of the one behind it.
///
/// An MCP call prints no lines to count, but its server may say what it is
/// doing ([`server_says`]): ` (12s · Rendering page 3 of 12)`, cut to
/// [`TOOL_GROUP_SAYS_COLS`] and to the `room` a row has.
fn hint_tail(app: &App, item: GroupHintItem<'_>, with_queue: bool, room: usize) -> Option<String> {
    let GroupHintItem::Call(shown) = item else {
        return None;
    };
    match shown.status {
        ToolStatus::Running => {}
        ToolStatus::Ok | ToolStatus::Failed => {
            return outcome_tail(shown, &app.history, app.path_display());
        }
        ToolStatus::Waiting | ToolStatus::Backgrounded => return None,
    }
    let mcp = group_kind(shown, app.path_display()) == Some(GroupKind::Mcp);
    let running = app
        .tool_queue()
        .front()
        .filter(|front| with_queue && std::ptr::eq(*front, shown))
        .filter(|front| mcp || is_command_tool(front) || is_asleep(item, app.path_display()))?;
    let time = app
        .command_elapsed()
        .filter(|elapsed| *elapsed >= TOOL_GROUP_CLOCK_DELAY)
        .map(|elapsed| crate::app::format_elapsed(elapsed.as_secs()));
    if mcp {
        let clock = time.map_or_else(String::new, |time| format!("{time}{TOOL_CLOCK_SEPARATOR}"));
        let room = room.saturating_sub(cols(&clock) + "()".len());
        let says = server_says(running)
            .map(|says| ellipsize(&says, room.min(TOOL_GROUP_SAYS_COLS)))
            .filter(|_| room > 0);
        return match says {
            Some(says) => Some(format!(" ({clock}{says})")),
            None => clock
                .strip_suffix(TOOL_CLOCK_SEPARATOR)
                .map(|time| format!(" ({time})")),
        };
    }
    let time = time?;
    Some(match running_line_count(running, app.live_tail()) {
        0 => format!(" ({time})"),
        1 => format!(" ({time}{TOOL_CLOCK_SEPARATOR}1 line)"),
        printed => format!(" ({time}{TOOL_CLOCK_SEPARATOR}{printed} lines)"),
    })
}

/// How a resolved shell call ended, for its row's tail
/// (`docs/tools/tool-groups.md` *What the row says*): a program it left running
/// says where it stands — the session frame its verbose cell's state row
/// reads, ` (waiting for input)`, ` (still running)`, ` (stopped)` — and a
/// command or session step that ended in failure says how, ` (exit 101)`,
/// ` (killed by signal)`. A clean exit adds nothing, and so does a read's
/// failure, whichever call sees it — the read's own, or a step on the
/// session it left running ([`read_session`], over `history`): `grep`'s
/// exit 1 is its answer. An MCP call that errored says ` (errored)`, the
/// word its clause counts it by (`docs/tools/tool-groups.md` *MCP calls*).
fn outcome_tail(tool: &ToolCall, history: &[HistoryItem], paths: &PathDisplay) -> Option<String> {
    use crate::pty::report::{Frame, Waiting};
    let kind = group_kind(tool, paths)?;
    // An MCP call has no exit code: one that errored says so
    // (docs/tools/tool-groups.md *MCP calls*).
    if kind == GroupKind::Mcp {
        return (tool.status == ToolStatus::Failed).then(|| format!(" ({TOOL_GROUP_ERRORED})"));
    }
    let step = kind.is_session_step();
    if !step && crate::llm::tools::shell_launch_wire_name(&tool.name).is_none() {
        return None;
    }
    let first = tool.output.lines().next().unwrap_or_default();
    if let Some(frame) = crate::pty::report::parse_frame(first) {
        let state = match frame {
            Frame::Running {
                waiting: Waiting::Input,
                ..
            } => SESSION_WAITING_ROW,
            Frame::Running {
                waiting: Waiting::Password,
                ..
            } => SESSION_PASSWORD_ROW,
            Frame::Running {
                waiting: Waiting::No,
                ..
            } => SESSION_RUNNING_ROW,
            Frame::Stopped { .. } => SESSION_STOPPED_ROW,
        };
        return Some(format!(" ({})", state.to_lowercase()));
    }
    let code = first.strip_prefix("Exit code: ")?.trim();
    let read = match kind {
        GroupKind::Command => false,
        _ if step => step_session(tool).is_some_and(|id| read_session(history, &id)),
        _ => true,
    };
    if read {
        return None;
    }
    match code.parse::<i64>() {
        Ok(0) => None,
        Ok(code) => Some(format!(" ({TOOL_GROUP_EXIT_LABEL}{code})")),
        Err(_) => Some(format!(" ({code})")),
    }
}
