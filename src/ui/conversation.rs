//! Whole-conversation rendering: the inline scrollback walk over `history` and
//! the tail a resize or an overlay return repaints from it.
//!
//! The repaint is content-anchored and reflows both directions (AGENTS.md
//! invariant 3); the tail restores the startup banner over a short conversation
//! (`docs/screen/header.md`).

use super::*;

/// Whether `item` is a `!` shell command's header message (`Role::Shell`).
/// Such an item gets **no** blank spacer after it: its tool's `⎿` output (or
/// the live `⎿ Running…` preview) sits flush below, forming one exec cell
/// (docs/input/shell-command.md). Shared by [`conversation_lines`] and
/// [`transcript_lines`] so the inline view and the Ctrl+O overlay agree.
pub(super) fn is_shell_header(item: &HistoryItem) -> bool {
    matches!(item, HistoryItem::Message(m) if m.role == Role::Shell)
}

/// The slice of `history` that has actually reached scrollback: everything
/// except what the commit path is still holding while the live strip speaks
/// for it — the **open collapsed group** from `group_start` on
/// ([`App::tool_group_range`](crate::app::App::tool_group_range),
/// `docs/tools/tool-groups.md`), else, with `verbose` (the `/settings` **Verbose
/// output** row, and an agent session view's cell per call), the trailing
/// cells of a **parallel MCP run still in flight** ([`held_run_len`],
/// `docs/extensions/mcp.md`). Every rebuild renders *this*, so a repaint landing
/// mid-group or mid-run can't paint a line the commit is about to write.
///
/// The default view holds no MCP run: every MCP call that ran is the open
/// group's, so with no group open nothing is held back — the calls a closed
/// group held are already in its line (`docs/tools/tool-groups.md` *MCP calls*).
#[must_use]
pub fn committed_history<'a>(
    history: &'a [HistoryItem],
    queue: &VecDeque<ToolCall>,
    group_start: Option<usize>,
    verbose: bool,
) -> &'a [HistoryItem] {
    match group_start {
        Some(start) => &history[..start.min(history.len())],
        None => &history[..history.len() - super::tool::held_run_len(history, queue, verbose)],
    }
}

/// Build the whole conversation as styled lines, mirroring how it was streamed
/// to scrollback: each message's wrapped lines (or each tool call's collapsed
/// peek), with a blank spacer after every item. Used to repaint after a resize
/// clears the screen, or when returning from the tool-output view.
///
/// Unless `verbose` (the `/settings` **Verbose output** row), a run of reads,
/// searches, listings, shell commands, session steps and MCP calls is one
/// settled line — the one the commit path wrote when the group closed
/// ([`tool_group_lines`], `docs/tools/tool-groups.md`).
#[must_use]
pub fn conversation_lines(
    history: &[HistoryItem],
    width: u16,
    paths: &PathDisplay,
    verbose: bool,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut index = 0;
    while index < history.len() {
        let (step, len) = step_at(history, index, paths, verbose);
        push_step(history, index, step, width, paths, &mut lines);
        index += len;
    }
    lines
}

/// What [`conversation_lines`] renders as one, starting at some item: a
/// collapsed group, a parallel MCP run, or the item alone. Where the
/// steps fall depends on the history alone, so they are found without
/// rendering anything ([`step_starts`]).
pub(super) enum Step<'a> {
    Group(usize),
    McpRun(Vec<&'a str>),
    Item,
}

/// The step the walk takes at `history[index]`, and how many items it covers.
pub(super) fn step_at<'a>(
    history: &'a [HistoryItem],
    index: usize,
    paths: &PathDisplay,
    verbose: bool,
) -> (Step<'a>, usize) {
    if !verbose && let Some(len) = crate::app::group_run(&history[index..], paths) {
        return (Step::Group(len), len);
    }
    // A parallel MCP run is Verbose output's alone: otherwise every such
    // call is a member, and the group above took it (`docs/tools/tool-groups.md`
    // *MCP calls*).
    if let Some((len, servers)) = super::tool::mcp_run(&history[index..]) {
        return (Step::McpRun(servers), len);
    }
    (Step::Item, 1)
}

/// The rows of the step at `history[index]`, appended to `lines`. A
/// [`Step::Item`]'s come from the item alone, whatever is around it.
pub(super) fn push_step(
    history: &[HistoryItem],
    index: usize,
    step: Step<'_>,
    width: u16,
    paths: &PathDisplay,
    lines: &mut Vec<Line<'static>>,
) {
    let item = &history[index];
    match step {
        Step::Group(len) => {
            lines.extend(tool_group_lines(history, index..index + len, width, paths));
            lines.push(Line::default());
            return;
        }
        // A **parallel MCP run** — consecutive cells of one announced batch,
        // all resolved ok — is one act, so it collapses to the single
        // `Called deepwiki 2 times (ctrl+o to expand)` line the commit path
        // writes ([`tool_commit_lines`], `docs/extensions/mcp.md`), spacer included.
        Step::McpRun(servers) => {
            lines.push(super::tool::mcp_called_line(&servers));
            lines.push(Line::default());
            return;
        }
        Step::Item => {}
    }
    match item {
        // A task tool call renders NOTHING inline — no cell, no spacer:
        // the live checklist is its display, and the record expands only
        // in the Ctrl+O transcript (docs/tools/task-tools.md).
        HistoryItem::TaskCall(_) => return,
        // What the hooks said is their `● Ran 1 Stop hook` cell; a
        // note no hook said anything about — a continuation prompt, a
        // note recorded before reports — is cell-less inline, the Ctrl+O
        // transcript its record (docs/extensions/hooks.md *The hook-run cell*).
        HistoryItem::HookNote(note) => match &note.report {
            Some(report) => lines.extend(hook_report_lines(report, width)),
            None if note.is_prompt() => lines.push(loaded_prompt_line(note)),
            None => return,
        },
        HistoryItem::Message(m) => lines.extend(message_lines(m.role, &m.text, width)),
        HistoryItem::Tool(t) => lines.extend(tool_lines(t, width, paths)),
        HistoryItem::Summary(s) => lines.extend(summary_lines(s, width)),
        HistoryItem::Background(n) => lines.extend(background_notice_lines(n, width)),
        HistoryItem::AgentGroup(g) => lines.extend(agent_group_lines(g, width)),
        HistoryItem::AgentNotice(n) => lines.extend(agent_notice_lines(n, width)),
        HistoryItem::Compaction(c) => lines.extend(compaction_lines(c, width)),
        // Collapsed: only the `Thought for …` line reaches scrollback —
        // the chain-of-thought expands in Ctrl+O (docs/rendering/thinking-stream.md).
        HistoryItem::Reasoning(r) => lines.extend(reasoning_lines(r, width)),
        HistoryItem::Recap(r) => lines.extend(recap_lines(r, width)),
    }
    // A picture the item carries — an image `read`'s result, a message's
    // Ctrl+V attachments — hangs below the cell, one blank row apart and
    // flush at the left margin (`docs/rendering/images.md`). Empty for everything
    // else, and for every session where images are off.
    lines.extend(super::image::image_block_lines(item, width));
    // Blank spacer after every item — except a shell command's header:
    // its cell stays flush ([`is_shell_header`]).
    if !is_shell_header(item) {
        lines.push(Line::default());
    }
}

/// The first item of every step of `history`, oldest first.
pub(super) fn step_starts(
    history: &[HistoryItem],
    paths: &PathDisplay,
    verbose: bool,
) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut index = 0;
    while index < history.len() {
        starts.push(index);
        index += step_at(history, index, paths, verbose).1;
    }
    starts
}

/// The rows of the newest of a rebuild's `steps` ([`step_starts`]), rendered
/// newest first and whole until there are `rows` of them, and how many steps
/// are left above those.
pub(super) fn newest_rows(
    rebuild: &Rebuild<'_>,
    steps: &[usize],
    rows: usize,
) -> (Vec<Line<'static>>, usize) {
    let &Rebuild {
        history,
        width,
        paths,
        verbose,
        replies,
        ..
    } = rebuild;
    let mut parts: Vec<Vec<Line<'static>>> = Vec::new();
    let mut count = 0;
    let mut left = steps.len();
    while left > 0 && count < rows {
        left -= 1;
        let start = steps[left];
        let part = match replies.and_then(|replies| replies.of(history, start)) {
            Some(reply) => reply.owned_range(0..reply.len()),
            None => {
                let mut part = Vec::new();
                let (step, _) = step_at(history, start, paths, verbose);
                push_step(history, start, step, width, paths, &mut part);
                part
            }
        };
        count += part.len();
        parts.push(part);
    }
    let mut lines = Vec::with_capacity(count);
    for part in parts.into_iter().rev() {
        lines.extend(part);
    }
    (lines, left)
}

/// The last `max_rows` rows of [`conversation_lines`], wrapped at `width`:
/// what a resumed session opens on. Only the steps they come from are
/// rendered, so a long conversation costs what that tail does instead of
/// rendering — and highlighting — the whole history to throw most of it away
/// (`docs/performance/memory.md`).
#[must_use]
pub fn repaint_lines(
    history: &[HistoryItem],
    width: u16,
    max_rows: usize,
    paths: &PathDisplay,
    verbose: bool,
) -> Vec<Line<'static>> {
    let steps = step_starts(history, paths, verbose);
    let rebuild = Rebuild {
        history,
        streaming: None,
        width,
        max_rows,
        paths,
        verbose,
        replies: None,
    };
    let (lines, _) = newest_rows(&rebuild, &steps, max_rows);
    keep_last_rows(lines, max_rows)
}

/// The rows of the reply in flight that won't change any more, for a purge
/// rebuild — none of a reply with nothing to show.
///
/// The purge takes the rows the reply had committed along with the rest of the
/// scrollback, so `render` writes them again ([`StreamRender::recommit`]) in
/// the frame that rebuilds the screen, and is left as having committed exactly
/// those. Queued for the draw after it instead, a reply taller than the strip
/// lost its first rows for a frame on every resize
/// (`docs/architecture/flicker.md`).
pub(super) fn settled_reply_rows(
    streaming: Option<&str>,
    render: &mut StreamRender,
    width: u16,
) -> Vec<Line<'static>> {
    match streaming.filter(|text| !text.trim_start().is_empty()) {
        Some(text) => render.recommit(text, width),
        None => {
            render.reset();
            Vec::new()
        }
    }
}

/// The last `max_rows` of `lines`: the cap on what is written again.
pub(super) fn keep_last_rows(mut lines: Vec<Line<'static>>, max_rows: usize) -> Vec<Line<'static>> {
    if lines.len() > max_rows {
        lines = lines.split_off(lines.len() - max_rows);
    }
    lines
}

/// A rebuilt repaint tail with the header banner (docs/screen/header.md) restored
/// above it: `banner`, a blank spacer, then `tail`. Every purge rebuild goes
/// through this — the purge dropped scrollback whole, so the banner
/// unconditionally tops the reconstructed conversation. (An ordinary overlay
/// return never rebuilds: the on-screen banner survives untouched and the
/// queued commits flush beneath it.)
#[must_use]
pub fn banner_tail(mut banner: Vec<Line<'static>>, tail: Vec<Line<'static>>) -> Vec<Line<'static>> {
    banner.push(Line::default());
    banner.extend(tail);
    banner
}
