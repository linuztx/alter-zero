//! The strip's floor: nothing that settles in the strip lifts the composer
//! under it while a turn runs (`docs/architecture/slow-stream.md` *The strip
//! never gives the composer's rows back*).

use super::*;
use crate::app::{GROUP_HINT_HOLD, ToolPlacement};
use crate::ui::assistant::row_is_blank;
use crate::ui::layout::{live_height_for, live_rows};
use crate::ui::theme::{
    GROUP_STRIP_HOLD, STATUS_FRAME_INTERVAL, STRIP_HOLD, TOOL_TAIL_DELAY, WRITING_STRIP_HOLD,
};

/// A turn driven the way the boundary drives one (`src/tui/stream.rs`): rows
/// are queued for scrollback as things settle, and a frame writes them above
/// the live region and paints the region under them.
struct Stage {
    app: App,
    render: StreamRender,
    floor: StripFloor,
    /// Rows a frame has written above the region.
    committed: usize,
    /// Rows queued for the next frame.
    pending: usize,
    /// The blank rows scrollback ends on: a cell's spacer, or what a reply
    /// still streaming has left there.
    spaced: usize,
    width: u16,
    height: u16,
    /// The region's painted rows, as the last frame left them.
    rows: Vec<String>,
    /// The frame clock — `None` on a stage where no time passes — and its
    /// reading when the running call started.
    now: Option<Duration>,
    started: Option<Duration>,
    /// The clock's reading when the model last wrote something for the strip:
    /// a line it shows, or a call whose cell is next.
    wrote: Option<Duration>,
    /// What each frame of a clocked stage looked like, oldest first.
    seen: Vec<Seen>,
}

/// One frame of a clocked [`Stage`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Seen {
    at: Duration,
    /// The composer's row, as [`Stage::frame`] answers it.
    composer: usize,
    /// The blank rows straight above the status line ([`Stage::blanks`]).
    blanks: usize,
    /// Whether a call was up in the strip.
    live: bool,
    /// When the model last wrote something that lands on them.
    wrote: Option<Duration>,
}

impl Stage {
    /// A turn before its first frame, on a `width` × `height` terminal.
    fn new(width: u16, height: u16) -> Self {
        let mut app = App::new();
        app.begin_stream();
        Self {
            app,
            render: StreamRender::new(),
            floor: StripFloor::default(),
            committed: 0,
            pending: 0,
            spaced: 1, // the user's message, and the spacer under it
            width,
            height,
            rows: Vec::new(),
            now: None,
            started: None,
            wrote: None,
            seen: Vec::new(),
        }
    }

    /// A turn whose frames read a clock ([`pass`](Self::pass)), under
    /// **Verbose output** or the collapsed view.
    fn clocked(width: u16, height: u16, verbose: bool) -> Self {
        let mut stage = Self::new(width, height);
        stage.app.settings_mut().verbose = verbose;
        // Any reading but zero, where an app with no clock stands.
        stage.now = Some(Duration::from_secs(5));
        stage
    }

    /// Let `time` go by, drawing the status line's frames as they come due
    /// and one more at the end of it.
    fn pass(&mut self, time: Duration) {
        let now = self.now.expect("a clocked stage");
        let mut drawn = STATUS_FRAME_INTERVAL;
        while drawn < time {
            self.now = Some(now + drawn);
            self.frame();
            drawn += STATUS_FRAME_INTERVAL;
        }
        self.now = Some(now + time);
        self.frame();
    }

    /// Write the clocks onto the app, as the boundary does before a draw.
    fn tick(&mut self) {
        let Some(now) = self.now else { return };
        self.app.set_pulse(now);
        self.app
            .set_command_elapsed(self.started.map(|started| now - started));
        self.app.advance_group_hint(now);
    }

    /// The blank rows straight above the status line: the strip's own, and
    /// with nothing live over them the ones scrollback ends on.
    fn blanks(&self) -> usize {
        let above = &self.rows[..self.status_row()];
        let blank = above
            .iter()
            .rev()
            .take_while(|row| row.trim().is_empty())
            .count();
        if blank == above.len() {
            blank + self.spaced
        } else {
            blank
        }
    }

    /// Draw a frame. Answers the composer's row, counted from the first row
    /// of the conversation: what a user sees move when the box moves.
    fn frame(&mut self) -> usize {
        self.tick();
        let (width, height) = (self.width, self.height);
        let max = stream_preview_max_rows(&self.app, width, height);
        let preview = match self.app.preview_text() {
            Some(text) if self.app.current_tool().is_none() => {
                Some(self.render.preview(text, width, max))
            }
            _ => None,
        };
        self.app.set_stream_preview_rows(
            preview
                .as_ref()
                .map_or(1, |rows| u16::try_from(rows.len()).unwrap()),
        );
        self.floor
            .settle(&mut self.app, width, height, self.pending);
        self.committed += std::mem::take(&mut self.pending);
        let rows = live_rows(&self.app, width, height);
        let tall = live_height_for(&self.app.input, width, height, &rows);
        let mut buf = buffer(width, tall);
        render_live_with_preview(buf.area, &mut buf, &self.app, preview.as_deref());
        self.rows = (0..tall).map(|y| row(&buf, y, width)).collect();
        let (_, y) = cursor_position(buf.area, &self.app);
        let composer = self.committed + usize::from(y);
        if let Some(at) = self.now {
            self.seen.push(Seen {
                at,
                composer,
                blanks: self.blanks(),
                live: !self.app.tool_queue().is_empty(),
                wrote: self.wrote,
            });
        }
        composer
    }

    /// Queue `rows` and the spacer every cell commits under it.
    fn commit(&mut self, rows: usize) {
        self.pending += rows + 1;
        self.spaced = 1;
    }

    /// Queue the rows a reply has settled so far, which end on no spacer.
    fn scroll(&mut self, rows: &[Line<'_>]) {
        self.pending += rows.len();
        let blank = rows.iter().rev().take_while(|row| row_is_blank(row));
        let blank = blank.count();
        self.spaced = blank + if blank == rows.len() { self.spaced } else { 0 };
    }

    fn close_group(&mut self) {
        if let Some(range) = self.app.close_tool_group() {
            let lines = tool_group_lines(
                &self.app.history,
                range,
                self.width,
                self.app.path_display(),
            );
            self.commit(lines.len());
        }
    }

    /// Stream `text` into the reply.
    fn say(&mut self, text: &str) {
        self.app.push_chunk(text);
        if self
            .app
            .streaming_text()
            .is_some_and(|text| !text.trim().is_empty())
        {
            self.wrote = self.now;
            self.close_group();
        }
        if let Some(text) = self.app.streaming_text() {
            let rows = self.render.commit(text, self.width);
            self.scroll(&rows);
        }
    }

    /// Finalise the text before a cell that interleaves with it.
    fn flush(&mut self) {
        if let Some(segment) = self.app.flush_streaming_segment() {
            self.wrote = self.now;
            let rows = self.render.finish(&segment, self.width).len();
            self.commit(rows);
        }
        self.render.reset();
    }

    /// Open a thinking phase, shown, and stream `text` into it.
    fn think(&mut self, text: &str) {
        self.flush();
        self.app.begin_reasoning();
        self.think_on(text);
        let second = Duration::from_secs(1);
        self.app.set_status_times(second, Some(second));
    }

    /// Stream more of the open thought, which the strip doesn't show under
    /// the open group's cell.
    fn think_on(&mut self, text: &str) {
        self.app.push_thinking(text);
        if self.app.tool_group_range().is_none() {
            self.wrote = self.now;
        }
    }

    /// Settle the open phase into its one committed line — or into the open
    /// group, which commits a line of its own.
    fn thought(&mut self) {
        let thought = self.app.finish_reasoning(1).expect("the phase had text");
        self.app.set_status_times(Duration::from_secs(1), None);
        if self.app.tool_group_range().is_none() {
            self.wrote = self.now;
            self.commit(reasoning_lines(&thought, self.width).len());
        }
    }

    /// Write one more piece of the round's `index`th call, which shows nothing
    /// until the round is announced, but for a `write`'s own cell.
    fn write_call(&mut self, index: usize, name: &str, arguments: &str) {
        let opens = self
            .app
            .push_tool_call_fragment(&crate::stream::ToolCallFragment {
                index,
                name: name.into(),
                arguments: arguments.into(),
            });
        if opens {
            self.flush();
        }
        if self.app.draft_ends_group() {
            self.close_group();
        }
        self.wrote = self.now;
    }

    /// End the round the calls were written in, a step ahead of the cells
    /// they get: hooks run in between, and agents are launched.
    fn announce(&mut self) {
        self.app.open_round(Vec::new());
        self.wrote = self.now;
    }

    /// Announce a round's parallel calls, each waiting its turn.
    fn batch(&mut self, calls: &[(&str, &str)]) {
        self.flush();
        let calls: Vec<crate::stream::ToolCallSummary> = calls
            .iter()
            .map(|(name, args)| crate::stream::ToolCallSummary {
                name: (*name).to_string(),
                args: (*args).to_string(),
            })
            .collect();
        self.app.start_tool_batch(&calls);
        self.close_group_unless_the_front_joins();
    }

    /// Start a call: its cell joins the open group, or closes it.
    fn start(&mut self, name: &str, args: &str) {
        self.flush();
        self.app.start_tool(name, args, None);
        self.started = self.now;
        self.close_group_unless_the_front_joins();
    }

    fn close_group_unless_the_front_joins(&mut self) {
        let joins =
            self.app.tool_queue().front().is_some_and(|call| {
                crate::app::group_kind(call, self.app.path_display()).is_some()
            });
        if !joins {
            self.close_group();
        }
    }

    /// Resolve the running call.
    fn end(&mut self, output: &str) {
        self.app.end_tool(output, true).expect("a running call");
        self.started = None;
        match self.app.place_resolved_tool() {
            ToolPlacement::Held => return,
            ToolPlacement::Commit { closed } => {
                if let Some(range) = closed {
                    let lines = tool_group_lines(
                        &self.app.history,
                        range,
                        self.width,
                        self.app.path_display(),
                    );
                    self.commit(lines.len());
                }
            }
        }
        if let Some(lines) = tool_commit_lines(
            &self.app.history,
            self.app.tool_queue(),
            self.width,
            self.app.path_display(),
            self.app.settings().verbose,
        ) && !lines.is_empty()
        {
            self.commit(lines.len());
        }
    }

    /// End the turn: the reply's last rows, then the turn's summary.
    fn done(&mut self) {
        self.close_group();
        let text = self.app.finish_stream();
        let summary = self.app.take_turn_summary(1).expect("a turn was running");
        if let Some(text) = text {
            let rows = self.render.finish(&text, self.width).len();
            self.commit(rows);
        }
        self.commit(summary_lines(&summary, self.width).len());
        self.render.reset();
    }

    /// The painted row the status line is on.
    fn status_row(&self) -> usize {
        self.rows
            .iter()
            .position(|row| row.contains(crate::ui::theme::STATUS_INTERRUPT_HINT))
            .unwrap_or_else(|| panic!("no status line in {:#?}", self.rows))
    }
}

/// Enough thought for the block to stand at its full height: the header and
/// three rows of tail.
const THOUGHT: &str = "first\nsecond\nthird\nfourth";

#[test]
fn a_thought_that_settles_leaves_the_composer_where_it_was() {
    // The reported flicker: the thinking block gives back five rows and its
    // settled line takes two, so the box rose three rows and the next cell
    // pushed it down again a frame or two later.
    let mut stage = Stage::new(80, 40);
    stage.think(THOUGHT);
    let thinking = stage.frame();
    stage.thought();
    assert_eq!(stage.frame(), thinking, "{:#?}", stage.rows);
}

#[test]
fn the_held_rows_stand_between_the_settled_cell_and_the_status_line() {
    // The status line keeps its place with the box: what the thought gave
    // back is blank rows above it, where the next cell will land.
    let mut stage = Stage::new(80, 40);
    stage.think(THOUGHT);
    stage.frame();
    let status = stage.committed + stage.status_row();
    stage.thought();
    stage.frame();
    assert_eq!(stage.committed + stage.status_row(), status);
    assert!(
        stage.rows[..stage.status_row()]
            .iter()
            .all(|row| row.trim().is_empty()),
        "nothing but the held rows above the status line: {:#?}",
        stage.rows
    );
}

#[test]
fn the_next_cell_takes_the_held_rows() {
    // The rows are held for what comes next, not kept beside it: a reply's
    // first line lands in them, and the box still has not moved.
    let mut stage = Stage::new(80, 40);
    stage.think(THOUGHT);
    let thinking = stage.frame();
    stage.thought();
    stage.frame();
    stage.say("Looking at the parser.");
    assert_eq!(stage.frame(), thinking);
    assert!(
        stage.rows[0].starts_with("● Looking at the parser."),
        "the reply opens on the first held row: {:#?}",
        stage.rows
    );
}

#[test]
fn a_row_off_the_status_line_leaves_the_composer_where_it_was() {
    // The lost-connection row hangs under the status line, and goes when the
    // connection is back: the row it held is the strip's as much as a cell's.
    let mut stage = Stage::new(80, 40);
    stage.app.set_offline("api.example.com", 1);
    let offline = stage.frame();
    stage.say("Back.");
    stage.app.set_status_times(Duration::from_secs(2), None);
    assert!(stage.frame() >= offline, "{:#?}", stage.rows);
}

#[test]
fn a_turn_that_ends_lets_the_held_rows_go() {
    // Nothing follows a finished turn, so nothing is held for it: the box
    // sits right under the summary, as it does after any other turn.
    let mut stage = Stage::new(80, 40);
    stage.think(THOUGHT);
    stage.frame();
    stage.thought();
    stage.frame();
    stage.done();
    stage.frame();
    assert!(
        stage.rows[0].starts_with('─'),
        "the composer's top rule leads the region: {:#?}",
        stage.rows
    );
}

#[test]
fn a_rebuilt_screen_holds_nothing() {
    // A purge rebuild (a resize, a rewind) lays the screen out afresh, so
    // there is no last frame to stay level with.
    let mut stage = Stage::new(80, 40);
    stage.think(THOUGHT);
    stage.frame();
    stage.thought();
    let (width, height) = (stage.width, stage.height);
    stage.floor.restart(&mut stage.app, width, height);
    stage.pending = 0;
    stage.frame();
    assert_eq!(stage.status_row(), 0, "{:#?}", stage.rows);
}

#[test]
fn a_rebuilt_screen_keeps_the_row_under_a_closed_code_block() {
    // …but the one row that parts a reply from the status line is the
    // strip's own, and a block that is all in scrollback has none under it.
    let mut stage = Stage::new(80, 40);
    stage.say("Then:\n\n```\nlet wide = 1;\n```\n");
    stage.frame();
    let before = (stage.blanks(), stage.rows.clone());
    assert_eq!(before.0, 1, "{:#?}", stage.rows);
    let (width, height) = (stage.width, stage.height);
    stage.floor.restart(&mut stage.app, width, height);
    stage.frame();
    assert_eq!((stage.blanks(), stage.rows.clone()), before);
}

#[test]
fn a_prompt_over_the_region_holds_nothing_for_the_strip() {
    // A permission prompt replaces the whole region, strip and composer, so
    // the strip that comes back is laid out afresh too.
    let mut stage = Stage::new(80, 40);
    stage.think(THOUGHT);
    stage.frame();
    stage.thought();
    stage
        .app
        .open_permission(crate::permission::PermissionRequest {
            id: "perm_0".to_string(),
            kind: crate::permission::PermissionKind::Bash,
            target: "make".to_string(),
            body: "make".to_string(),
            detail: None,
            agent: None,
            agent_id: None,
            why_asked: None,
            skill: None,
        });
    let (width, height) = (stage.width, stage.height);
    stage.floor.settle(&mut stage.app, width, height, 0);
    assert_eq!(stage.app.drain_covered_permissions(&|_| true), ["perm_0"]);
    stage.frame();
    assert_eq!(stage.status_row(), 0, "{:#?}", stage.rows);
}

#[test]
fn held_rows_never_squeeze_or_flow_a_short_terminal() {
    // The held rows are the first to give way: a terminal without room for
    // them keeps the composer whole, and rows that say nothing never flow
    // into scrollback (`docs/architecture/strip-flow.md`) — what flows on it
    // is what would have with none held.
    for height in 1..=20u16 {
        for (width, lone) in [(20u16, false), (60, false), (60, true)] {
            let mut stage = Stage::new(width, height);
            if lone {
                // A reply all in scrollback: the gap over the status line.
                stage.say("```\ncode\n");
            } else {
                stage.think(THOUGHT);
                stage.frame();
                stage.thought();
            }
            stage.app.input = TextArea::from_text("one\ntwo\nthree");
            stage.frame();
            assert!(stage.rows.len() <= usize::from(height));
            let flow = |app: &App| view_flow_signature(app, width, height, usize::MAX);
            let held = flow(&stage.app);
            stage.app.set_strip_floor(0);
            assert_eq!(held, flow(&stage.app), "{width}×{height}, {lone}");
            if height >= 10 {
                assert!(
                    stage.rows.iter().any(|row| row.contains("three")),
                    "{width}×{height}: {:#?}",
                    stage.rows
                );
            }
        }
    }
}

/// The reported batch: five searches, all but the first long enough to take
/// a second header row in the reported 87 columns.
const SEARCHES: &[&str] = &[
    "python3 /home/me/.alter-zero/skills/web-search/search.py '\"linuztx\"'",
    "python3 /home/me/.alter-zero/skills/web-search/search.py 'linuztx site:github.com'",
    "python3 /home/me/.alter-zero/skills/web-search/search.py 'linuztx site:reddit.com'",
    "python3 /home/me/.alter-zero/skills/web-search/search.py 'linuztx site:x.com'",
    "python3 /home/me/.alter-zero/skills/web-search/search.py 'linuztx site:youtube.com'",
];

/// What each finds: a block of two rows, then ninety-seven more — the settled
/// cell's `… +97 lines (ctrl+o to expand)`.
fn found() -> String {
    let mut out = String::from("Title: linuztx - Overview\nURL: https://github.com/linuztx\n");
    for i in 1..=97 {
        out.push_str(&if i % 4 == 1 {
            "\n".to_string()
        } else {
            format!("result row {i}\n")
        });
    }
    out
}

/// `commands` as the calls of one batch.
fn bash<'a>(commands: &[&'a str]) -> Vec<(&'a str, &'a str)> {
    commands.iter().map(|command| ("Bash", *command)).collect()
}

/// Assert no frame of `seen` drew the composer above the one before it.
fn assert_never_rose(seen: &[Seen]) {
    for pair in seen.windows(2) {
        assert!(
            pair[1].composer >= pair[0].composer,
            "the composer rose: {pair:?}"
        );
    }
}

#[test]
fn a_batch_printing_as_it_exits_keeps_one_blank_row_over_the_status_line() {
    // The reported screen. Each search is silent for a second, prints a
    // hundred lines at once and is gone a frame later. That one frame opened
    // the output tail, and the rows it gave back stood blank between the last
    // `⎿ Waiting…` and the status line until the next search had something to
    // say — three newlines where there is one.
    let mut stage = Stage::clocked(87, 60, true);
    stage.batch(&bash(SEARCHES));
    for command in SEARCHES {
        stage.start("Bash", command);
        stage.pass(Duration::from_millis(1200));
        stage.app.push_tool_screen(&found(), "");
        stage.pass(Duration::from_millis(13));
        stage.end(&found());
        stage.frame();
    }
    stage.pass(Duration::from_secs(3)); // …and the model reads them
    let more: Vec<&Seen> = stage.seen.iter().filter(|seen| seen.blanks != 1).collect();
    assert!(more.is_empty(), "never more than one blank row: {more:#?}");
    assert_never_rose(&stage.seen);
}

/// What a call prints a line at a time: enough for its running cell to stand
/// at its full five rows, one more than it settles into.
const PINGS: &str = "PING a\nreply 1\nreply 2\nreply 3\nreply 4\nstatistics";

impl Stage {
    /// Run `command`: silent for `quiet`, then a line of [`PINGS`] `every` so
    /// often, then its cell.
    fn ping(&mut self, command: &str, quiet: Duration, every: Duration) {
        self.start("Bash", command);
        self.pass(quiet);
        for line in PINGS.split_inclusive('\n') {
            self.app.push_tool_output(line);
            self.pass(every);
        }
        self.end(PINGS);
    }
}

#[test]
fn a_quiet_call_lets_go_of_the_rows_the_last_one_gave_back() {
    // A command whose output ran settles a row or more shorter than it was.
    // The rows are held for the next cell to land on — but in a batch that
    // cell is already up, and a call that prints nothing would stand over
    // them for as long as it ran.
    let mut stage = Stage::clocked(87, 60, true);
    stage.batch(&bash(&["ping a", "sleep 60", "sleep 61"]));
    let second = Duration::from_secs(1);
    stage.ping("ping a", second, second);
    let running = stage.seen.last().expect("a frame").composer;
    stage.start("Bash", "sleep 60");
    assert_eq!(stage.frame(), running, "held at first: {:#?}", stage.rows);
    assert!(stage.blanks() > 1, "{:#?}", stage.rows);
    stage.pass(STRIP_HOLD);
    assert_eq!(stage.blanks(), 1, "{:#?}", stage.rows);
    stage.seen.clear();
    stage.pass(Duration::from_secs(20));
    assert!(
        stage.seen.iter().all(|seen| seen.blanks == 1),
        "and it stays at one: {:#?}",
        stage.seen
    );
    assert_never_rose(&stage.seen);
}

#[test]
fn a_call_behind_a_settled_group_lets_go_too() {
    // The default view's batch: the reads are one cell of two rows that
    // settles into one line, and the fetch behind them has a cell of its own.
    let mut stage = Stage::clocked(87, 60, false);
    let fetch = "https://example.com/a/page";
    stage.batch(&[("Read", "src/ui/live.rs"), ("WebFetch", fetch)]);
    stage.start("Read", "src/ui/live.rs");
    stage.frame();
    stage.end("1 a");
    stage.start("WebFetch", fetch);
    stage.frame();
    assert_eq!(stage.blanks(), 2, "held at first: {:#?}", stage.rows);
    stage.pass(Duration::from_secs(5));
    assert_eq!(stage.blanks(), 1, "{:#?}", stage.rows);
}

/// An agent's session view, whose strip is the main one's over the agent's own
/// queue and clocks. The main conversation behind it holds an open group,
/// which is nothing to the view.
struct AgentView {
    app: App,
    floor: StripFloor,
    now: Duration,
    /// The clock's reading when the agent's running command started.
    started: Duration,
}

impl AgentView {
    /// The view over an agent whose first command filled its running cell and
    /// then settled as one line, giving back all it can.
    fn new() -> Self {
        let mut app = App::new();
        app.begin_stream();
        app.start_agent_group(true, &[spec("a1", "Ping", true)]);
        app.start_tool("Read", "src/ui/live.rs", None);
        app.end_tool("1 a", true).expect("a running call");
        assert_eq!(app.place_resolved_tool(), ToolPlacement::Held);
        app.open_agent_view("a1");
        let now = Duration::from_secs(5);
        let mut view = Self {
            app,
            floor: StripFloor::default(),
            now,
            started: now,
        };
        view.start("make a");
        view.print(PINGS);
        view.pass(Duration::from_secs(1), 0);
        view.end("done", 3);
        view
    }

    fn apply(&mut self, event: &crate::stream::StreamEvent) {
        self.app.apply_agent_event("a1", event);
    }

    /// Start a command: silent until it [`print`](Self::print)s.
    fn start(&mut self, args: &str) {
        self.started = self.now;
        self.apply(&crate::stream::StreamEvent::ToolStart {
            name: "Bash".into(),
            args: args.into(),
            detail: None,
            arguments: None,
        });
        self.pass(Duration::ZERO, 0);
    }

    fn print(&mut self, output: &str) {
        self.apply(&crate::stream::StreamEvent::ToolOutput(output.into()));
    }

    /// Resolve it into a cell of `rows`, its spacer included.
    fn end(&mut self, output: &str, rows: usize) {
        self.apply(&crate::stream::StreamEvent::ToolEnd {
            output: output.into(),
            ok: true,
            truncated: false,
            run: crate::stream::ToolRun::default(),
        });
        self.pass(Duration::ZERO, rows);
    }

    /// Let `time` go by, then lay out a frame that commits `committed` rows.
    fn pass(&mut self, time: Duration, committed: usize) {
        self.now += time;
        self.app.set_pulse(self.now);
        self.app
            .set_agent_command_elapsed("a1", self.now - self.started);
        self.floor.settle(&mut self.app, 80, 40, committed);
    }

    /// The blank rows held over the strip's one gap.
    fn held(&self) -> u16 {
        let content = crate::ui::layout::content_slot_rows(&self.app, 80);
        self.app.strip_floor().saturating_sub(content.max(1))
    }
}

#[test]
fn an_agents_view_lets_go_of_the_rows_its_cells_give_back() {
    // With nothing up, and under a call that says nothing.
    let mut view = AgentView::new();
    assert_eq!(view.held(), 3, "held at first");
    view.pass(STRIP_HOLD - STATUS_FRAME_INTERVAL, 0);
    assert_eq!(view.held(), 3, "until the hold is out");
    view.pass(STATUS_FRAME_INTERVAL, 0);
    assert_eq!(view.held(), 0);

    let mut view = AgentView::new();
    view.start("sleep 60");
    assert_eq!(view.held(), 1, "one more than its cell takes");
    view.pass(STRIP_HOLD, 0);
    assert_eq!(view.held(), 0);
}

#[test]
fn an_agents_view_waits_for_what_its_agent_is_showing() {
    // A command whose output is in, and about to open its tail on the rows.
    let mut view = AgentView::new();
    view.start("make b");
    view.pass(STRIP_HOLD - TOOL_TAIL_DELAY / 2, 0);
    view.print(PINGS);
    view.pass(TOOL_TAIL_DELAY / 2, 0);
    assert_eq!(view.held(), 1, "the tail opens in a moment");
    view.pass(TOOL_TAIL_DELAY, 0);
    assert!(view.app.strip_floor() >= 6, "{}", view.app.strip_floor());

    // The calls its model is writing, which land on them once announced.
    let mut view = AgentView::new();
    for _ in 0..8 {
        view.apply(&crate::stream::StreamEvent::ToolCallDelta(
            crate::stream::ToolCallFragment {
                index: 0,
                name: String::new(),
                arguments: "make c && ".into(),
            },
        ));
        view.pass(Duration::from_millis(100), 0);
    }
    assert_eq!(view.held(), 3, "its cell is on the way");
    view.pass(STRIP_HOLD, 0);
    assert_eq!(view.held(), 0, "or was");

    // A thought, for as long as more of it keeps coming.
    let mut view = AgentView::new();
    view.app.begin_agent_reasoning("a1");
    for word in PARAGRAPH.split_inclusive(' ').take(8) {
        view.apply(&crate::stream::StreamEvent::ThinkingChunk(word.into()));
        view.pass(Duration::from_millis(100), 0);
    }
    assert_eq!(view.held(), 1, "its second row is on the way");
    view.pass(STRIP_HOLD, 0);
    assert_eq!(view.held(), 0, "or was");
}

#[test]
fn a_call_that_prints_as_it_starts_takes_the_held_rows() {
    // Ping after ping, the batch of the reference: the next one's first rows
    // land on what the last gave back, so the composer never moves up.
    let mut stage = Stage::clocked(87, 60, true);
    let hosts = ["ping a", "ping b", "ping c"];
    stage.batch(&bash(&hosts));
    for host in hosts {
        stage.ping(host, Duration::from_millis(60), Duration::from_millis(400));
    }
    stage.frame();
    assert_never_rose(&stage.seen);
    let held: Vec<&Seen> = stage.seen.iter().filter(|seen| seen.blanks > 1).collect();
    assert!(!held.is_empty(), "the pings settle shorter than they ran");
}

#[test]
fn a_call_that_has_begun_to_print_keeps_the_rows_for_its_tail() {
    // The hold runs out with the next call's first line already in and its
    // tail about to open on the rows. Letting them go in between would lift
    // the box for a frame or two and drop it again.
    let mut stage = Stage::clocked(87, 60, true);
    stage.batch(&bash(&["ping a", "ping b"]));
    let second = Duration::from_secs(1);
    stage.ping("ping a", second, second);
    stage.ping("ping b", STRIP_HOLD - TOOL_TAIL_DELAY / 2, second / 10);
    assert_never_rose(&stage.seen);
}

#[test]
fn a_single_held_row_is_one_row() {
    // A command whose output ran settles one row shorter than it was. The
    // strip kept that row in a slot with a gap of its own, two rows where
    // one was owed: the box stepped down under every command that streamed.
    let mut stage = Stage::clocked(87, 60, true);
    let second = Duration::from_secs(1);
    stage.ping("ping a", second, second);
    let running = stage.seen.last().expect("a frame").composer;
    assert_eq!(stage.frame(), running, "{:#?}", stage.rows);
    assert_eq!(
        stage.blanks(),
        2,
        "its spacer and the row: {:#?}",
        stage.rows
    );
}

#[test]
fn rows_nothing_lands_on_are_let_go_while_the_model_works() {
    // With nothing live the next cell is the model's to start, and it takes
    // seconds. The rows waited for it all that time, three or four blank
    // lines over the status line under every command that streamed.
    let mut stage = Stage::clocked(87, 60, true);
    let second = Duration::from_secs(1);
    stage.ping("ping a", second, second);
    stage.frame();
    assert!(stage.blanks() > 1, "held at first: {:#?}", stage.rows);
    stage.pass(STRIP_HOLD);
    assert_eq!(stage.blanks(), 1, "{:#?}", stage.rows);
    stage.seen.clear();
    stage.pass(Duration::from_secs(20));
    assert!(
        stage.seen.iter().all(|seen| seen.blanks == 1),
        "and it stays at one: {:#?}",
        stage.seen
    );
    assert_never_rose(&stage.seen);
}

#[test]
fn a_thought_lets_go_of_the_rows_it_gave_back() {
    // The same after a thinking block, when the model stops to think over
    // what comes next.
    let mut stage = Stage::clocked(87, 60, true);
    stage.think(THOUGHT);
    stage.pass(Duration::from_secs(2));
    stage.thought();
    let held = stage.frame();
    assert!(stage.blanks() > 1, "held at first: {:#?}", stage.rows);
    stage.pass(STRIP_HOLD - STATUS_FRAME_INTERVAL);
    assert_eq!(stage.frame(), held, "until the hold is out");
    stage.pass(STATUS_FRAME_INTERVAL * 2);
    assert_eq!(stage.blanks(), 1, "{:#?}", stage.rows);
}

#[test]
fn a_call_being_written_keeps_the_rows_for_its_cell() {
    // A thought settles and the model writes the calls it thought up, which
    // show nothing until the round is announced. The hold ran out while it
    // wrote them: the box rose two rows and dropped back a moment later.
    for calls in 1..=5 {
        let mut stage = Stage::clocked(80, 40, true);
        stage.think(THOUGHT);
        stage.pass(Duration::from_secs(2));
        stage.thought();
        for index in 0..calls {
            stage.write_call(index, "bash", r#"{"command": "ping a"}"#);
            stage.pass(Duration::from_millis(150));
        }
        stage.batch(&vec![("Bash", "ping a"); calls]);
        stage.pass(Duration::from_secs(1));
        assert_never_rose(&stage.seen);
        assert_eq!(stage.blanks(), 1, "{:#?}", stage.rows);
    }
}

#[test]
fn a_call_just_written_keeps_the_rows_until_its_cell_is_up() {
    // The round ends a step ahead of its cells. A frame drawn in between saw
    // nothing being written and the hold long out: it let the rows go, and
    // the next one took them back.
    for wait in [1, 100, 200] {
        let mut stage = Stage::clocked(80, 40, true);
        stage.think(THOUGHT);
        stage.pass(Duration::from_secs(2));
        stage.thought();
        for _ in 0..5 {
            stage.write_call(0, "bash", r#"{"command": "ping a"}"#);
            stage.pass(Duration::from_millis(150));
        }
        stage.announce();
        stage.pass(Duration::from_millis(wait));
        stage.start("Bash", "ping a");
        stage.pass(Duration::from_secs(1));
        assert_never_rose(&stage.seen);
    }
}

#[test]
fn a_call_too_long_for_the_held_rows_lets_them_go() {
    // An edit of a hundred lines is written for half a minute, and says
    // nothing all that time. The box rises once, and waits for its cell.
    let mut stage = Stage::clocked(87, 60, true);
    stage.think(THOUGHT);
    stage.pass(Duration::from_secs(2));
    stage.thought();
    let settled = stage.now.expect("a clocked stage");
    stage.write_call(0, "edit", r#"{"new_string": ""#);
    for _ in 0..200 {
        stage.write_call(0, "", "let wide = 1;");
        stage.pass(Duration::from_millis(40));
    }
    let gone = |seen: &&Seen| seen.at > settled && seen.blanks == 1;
    let waited = stage.seen.iter().find(gone).expect("they went").at - settled;
    assert!(
        (WRITING_STRIP_HOLD..WRITING_STRIP_HOLD + STATUS_FRAME_INTERVAL * 2).contains(&waited),
        "held for {waited:?}"
    );
    assert_eq!(stage.blanks(), 1, "{:#?}", stage.rows);
    assert_held_rows_are_let_go(&stage.seen, "a long call");
}

impl Stage {
    /// A command that filled its running cell and cleared the screen as it
    /// ended: four rows come back at once, the most a cell gives.
    fn cleared(&mut self) {
        self.start("Bash", "make watch");
        self.pass(Duration::from_secs(1));
        self.app.push_tool_output(PINGS);
        self.pass(Duration::from_secs(1));
        self.end("done");
        self.frame();
    }
}

/// Forty-eight words, a little under three rows of the 87-column stage.
const PARAGRAPH: &str = "The wrap keeps a row of its own for the caret, so a \
     line that fills the box exactly pushes the last word down before the caret \
     gets there, and the box grows by one row a character earlier than anyone \
     who is typing would expect it to.";

/// The pause after each word of a model that writes thirty of them a second,
/// some forty tokens: most of a second to fill a row of a wide terminal.
const TYPED: Duration = Duration::from_millis(33);

#[test]
fn a_reply_that_keeps_coming_fills_the_held_rows() {
    // Each row that lands starts the hold again, and the line on its way to
    // the next one counts for something too: the hold ran out under it, and
    // the box rose and then dropped again as it wrapped.
    for width in [87, 120, 140] {
        let mut stage = Stage::clocked(width, 60, true);
        stage.cleared();
        assert_eq!(stage.blanks(), 5, "{:#?}", stage.rows);
        stage.seen.clear();
        for word in PARAGRAPH.repeat(5).split_inclusive(' ') {
            stage.say(word);
            stage.pass(TYPED);
        }
        assert_never_rose(&stage.seen);
        assert_eq!(stage.blanks(), 1, "{:#?}", stage.rows);
    }
}

#[test]
fn a_reply_too_slow_for_the_held_rows_lets_them_go() {
    // Five words a second fill a row in three seconds, and four rows of
    // nothing would stand under them for twelve. The box rises once.
    let mut stage = Stage::clocked(87, 60, true);
    stage.cleared();
    let settled = stage.now.expect("a clocked stage");
    stage.seen.clear();
    for word in PARAGRAPH.split_inclusive(' ') {
        stage.say(word);
        stage.pass(Duration::from_millis(200));
    }
    let gone = stage.seen.iter().position(|seen| seen.blanks == 1);
    let (held, after) = stage.seen.split_at(gone.expect("they went"));
    let waited = after[0].at - settled;
    assert!(
        (WRITING_STRIP_HOLD..WRITING_STRIP_HOLD + STATUS_FRAME_INTERVAL * 2).contains(&waited),
        "held for {waited:?}"
    );
    assert_never_rose(held);
    assert_never_rose(after);
    assert!(after.iter().all(|seen| seen.blanks == 1), "{after:#?}");
}

#[test]
fn a_thought_being_written_fills_the_held_rows_too() {
    let mut stage = Stage::clocked(140, 60, true);
    stage.cleared();
    stage.seen.clear();
    stage.think("");
    for word in PARAGRAPH.repeat(4).split_inclusive(' ') {
        stage.think_on(word);
        stage.pass(TYPED);
    }
    assert_never_rose(&stage.seen);
    assert_eq!(stage.blanks(), 1, "{:#?}", stage.rows);
}

#[test]
fn a_reply_that_stalls_lets_go_of_the_rows_under_it() {
    // One that stops after a word stands over the rows like a silent call.
    let mut stage = Stage::clocked(87, 60, true);
    stage.cleared();
    stage.say("Looking");
    stage.pass(STRIP_HOLD + STATUS_FRAME_INTERVAL);
    assert_eq!(stage.blanks(), 1, "{:#?}", stage.rows);
    assert!(stage.rows[0].starts_with("● Looking"), "{:#?}", stage.rows);
}

#[test]
fn a_cell_that_settles_over_held_rows_gives_them_a_new_hold() {
    // A thought comes and goes over rows that were waiting already. Counted
    // from the first of them, the hold was out a moment after it settled, and
    // the box rose just before the next cell came to push it down.
    let mut stage = Stage::clocked(87, 60, true);
    stage.cleared();
    stage.think("first");
    stage.pass(STRIP_HOLD - STATUS_FRAME_INTERVAL * 2);
    stage.seen.clear();
    stage.thought();
    stage.pass(STRIP_HOLD - STATUS_FRAME_INTERVAL);
    assert_never_rose(&stage.seen);
    assert!(stage.blanks() > 1, "{:#?}", stage.rows);
    stage.pass(STATUS_FRAME_INTERVAL * 2);
    assert_eq!(stage.blanks(), 1, "{:#?}", stage.rows);
}

#[test]
fn an_output_redrawn_shorter_and_longer_never_bobs_the_box() {
    // The rows are in use for as long as what stands on them keeps changing.
    let mut stage = Stage::clocked(87, 60, true);
    let screens = ["one\ntwo\nthree", "one"];
    stage.start("Bash", "make watch");
    stage.app.push_tool_screen("", "one\ntwo\nthree\nfour");
    stage.pass(Duration::from_millis(300));
    for screen in screens.iter().cycle().take(20) {
        stage.app.push_tool_screen("", screen);
        stage.pass(Duration::from_millis(200));
    }
    assert_never_rose(&stage.seen);
    stage.pass(STRIP_HOLD);
    assert_eq!(stage.blanks(), 1, "{:#?}", stage.rows);
}

/// Every shape a reply takes on its way: rows that wrap, lists, a code block
/// with blank lines in it and after it, a fence behind a paragraph, a table.
const SHAPES: &str = "Here is what I found, in a line long enough to wrap onto \
     a second row of the wider terminal and a third of the other.\n\n\
     ## The caret\n\n- one\n- two\n  - inner\n\n1. first\n\n   more\n\n2. second\n\n\
     ```python\ndef a():\n    pass\n\n\ndef b():\n    pass\n\n```\n\n\
     Then:\n\n```\nplain\n```\n> a quote\n> of two\n\n\
     | a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n\n---\n\nThat is `all` of **it**.\n";

#[test]
fn a_streaming_reply_keeps_one_blank_row_over_the_status_line() {
    // Wherever a slow model pauses, and at the end of a line for longer than
    // any row is held. A finished line of code, a closing fence and an opening
    // one draw nothing of the line after them, and the strip padded that with
    // a blank row over its gap: two newlines over the status line under every
    // code block, one more for each blank line in it, for as long as the
    // model took to go on.
    let tour = crate::stream::MARKDOWN_TOUR;
    for text in [SHAPES, tour] {
        let mut stage = Stage::clocked(87, 60, false);
        let mut said = String::new();
        for letter in text.chars() {
            said.push(letter);
            stage.say(letter.encode_utf8(&mut [0; 4]));
            stage.pass(match letter {
                '\n' => STRIP_HOLD + STATUS_FRAME_INTERVAL,
                _ => STATUS_FRAME_INTERVAL,
            });
            assert_eq!(stage.blanks(), 1, "after {said:?}: {:#?}", stage.rows);
        }
        assert_never_rose(&stage.seen);
    }
}

#[test]
fn the_collapsed_groups_row_never_bobs_the_box_as_it_steps() {
    // In the default view a batch of commands is one cell whose `⎿` row steps
    // through them, some of them two rows long. A short one shows for less
    // time than its row is held, so the next long one takes the row back.
    let mut stage = Stage::clocked(87, 60, false);
    let commands = [SEARCHES[1], "ls", SEARCHES[2], "ls -la"];
    stage.batch(&bash(&commands));
    for command in commands {
        stage.start("Bash", command);
        stage.frame();
        stage.end("done");
        stage.frame();
    }
    stage.pass(GROUP_HINT_HOLD * 3 - STATUS_FRAME_INTERVAL);
    assert_never_rose(&stage.seen);
    // The last is short, and nothing is left to take the row it doesn't need.
    stage.pass(STRIP_HOLD + STATUS_FRAME_INTERVAL * 5);
    assert_eq!(stage.blanks(), 1, "{:#?}", stage.rows);
}

#[test]
fn the_collapsed_groups_row_lets_go_once_it_rests() {
    // …and with no step left the row under it goes as soon as any other,
    // whatever the model is thinking: the group's cell hides that. It waited
    // out a step that wasn't coming, half as long again.
    for thinks in [false, true] {
        let mut stage = Stage::clocked(87, 60, false);
        let commands = [SEARCHES[1], "sleep 60"];
        stage.batch(&bash(&commands));
        stage.start("Bash", commands[0]);
        stage.pass(Duration::from_secs(1));
        stage.end("done");
        stage.start("Bash", commands[1]);
        stage.frame();
        if thinks {
            stage.end("done");
            stage.think("");
        }
        assert_eq!(stage.blanks(), 2, "held at first: {:#?}", stage.rows);
        stage.seen.clear();
        for word in PARAGRAPH.split_inclusive(' ') {
            if thinks {
                stage.think_on(word);
            }
            stage.pass(TYPED);
        }
        let held = stage.seen.iter().take_while(|seen| seen.blanks == 2);
        let last = held.last().expect("held at first").at - stage.seen[0].at;
        assert!(last < STRIP_HOLD, "held for {last:?}, thinks {thinks}");
        assert_eq!(stage.blanks(), 1, "{:#?}", stage.rows);
    }
}

/// A small xorshift generator, so a failing turn is replayed by its seed.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) % n as u64) as usize
    }
}

/// What a turn says between its calls: a line, a wrapping one, a paragraph
/// break, code, a list.
const SAID: &[&str] = &[
    "Reading the parser first.",
    "The cursor is clamped to the last visible cell, which is why the box \
     grows a row late when a line fills it exactly.",
    "\n\n",
    "Two things to check:\n- the wrap\n- the caret\n",
    "```rust\nfn main() {}\n```\n",
];

/// What it runs: members of a collapsed group, and calls with a cell each.
const RUN: &[(&str, &str, &str)] = &[
    ("Read", "src/ui/live.rs", "1 a\n2 b\n3 c"),
    ("Bash", "ls -la", "one\ntwo\nthree\nfour\nfive\nsix"),
    ("Write", "notes.md", "1 a\n2 b"),
    ("WebFetch", "https://example.com/a/page", "ok"),
];

#[test]
fn no_turn_ever_lifts_the_composer() {
    // Whatever a turn does — thoughts shown or not, narration, calls that
    // group and calls that don't, alone or in a batch, verbose or collapsed,
    // a frame drawn after any number of events — the composer only stays or
    // goes down until the turn ends. Every upward step is one the next cell
    // takes back, which is what a fast turn's flicker is made of. No time
    // passes between these frames, so nothing has kept rows waiting
    // (`held_rows_never_outstay_their_hold`).
    for seed in 1..=400u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut stage = Stage::new([44, 87][rng.below(2)], 60);
        stage.app.settings_mut().verbose = rng.below(2) == 0;
        let mut trace = Vec::new();
        let mut last = stage.frame();
        for _ in 0..14 {
            match rng.below(6) {
                0 => {
                    stage.think(THOUGHT);
                    trace.push("think".to_string());
                }
                1..=3 => {
                    let text = SAID[rng.below(SAID.len())];
                    stage.say(text);
                    trace.push(format!("say {text:?}"));
                }
                _ => {
                    let calls: Vec<_> = (0..[1, 1, 2, 4][rng.below(4)])
                        .map(|_| RUN[rng.below(RUN.len())])
                        .collect();
                    if calls.len() > 1 {
                        let batch: Vec<_> = calls.iter().map(|call| (call.0, call.1)).collect();
                        stage.batch(&batch);
                        trace.push(format!("batch of {}", batch.len()));
                    }
                    for (name, args, output) in calls {
                        stage.start(name, args);
                        if rng.below(2) == 0 {
                            stage.app.push_tool_output(output);
                            stage.step(&mut last, seed, &trace, "running");
                        }
                        stage.end(output);
                        trace.push(format!("{name}({args})"));
                    }
                }
            }
            if rng.below(3) > 0 {
                stage.step(&mut last, seed, &trace, "drawn");
            }
            if stage.app.reasoning().is_some() {
                stage.thought();
                trace.push("thought".to_string());
                if rng.below(2) == 0 {
                    stage.step(&mut last, seed, &trace, "settled");
                }
            }
        }
    }
}

#[test]
fn no_reply_lifts_the_composer_between_two_tokens() {
    // The shapes that shrink inside one reply, a character at a time: a
    // closing fence leaves nothing to draw, a table's header wraps as prose
    // until its delimiter confirms a shorter grid, and at a narrow width the
    // grid gives way to records when its first row arrives.
    let table = "## A table\n\n| Element | Rendered as | Streams as |\n\
        |---------|-------------|------------|\n| Heading | bold text | one line |\n\
        | Fence | code | held whole |\n\ndone";
    for text in [SHAPES, table] {
        for width in [20u16, 40, 80] {
            let mut stage = Stage::new(width, 60);
            let mut last = stage.frame();
            let mut said = String::new();
            for letter in text.chars() {
                said.push(letter);
                stage.say(letter.encode_utf8(&mut [0; 4]));
                stage.step(&mut last, u64::from(width), &[format!("{said:?}")], "said");
            }
        }
    }
}

/// The lines a random command prints: plain, blank, and long enough to wrap.
const PRINTED: &[&str] = &[
    "ok",
    "",
    "Compiling alter-zero v0.25.0 (/home/me/src/alter-zero)",
    "a line that wraps in eighty columns and leaves some of the wider terminal's one row free",
];

/// Hold every frame of a clocked turn to the strip's two rules: a blank row
/// over the status line always, and more than one only while the rows wait
/// for something to land on them; and nothing but letting those go, once
/// they have waited, ever lifts the composer.
fn assert_held_rows_are_let_go(seen: &[Seen], turn: &str) {
    // How many blank rows there are while it is more than one, and since when.
    let mut waiting: Option<(usize, Duration)> = None;
    for pair in seen.windows(2) {
        let [before, after] = [pair[0], pair[1]];
        assert!(
            after.blanks > 0,
            "{turn}: flush with the status line: {pair:?}"
        );
        // A line or a call on its way keeps them for as long as more of it
        // comes, and for a hold after that.
        let writing = |seen: Seen| seen.wrote.is_some_and(|wrote| seen.at - wrote < STRIP_HOLD);
        if after.composer < before.composer {
            let waited = waiting.map(|(_, since)| after.at - since);
            let owed = if writing(before) && writing(after) {
                WRITING_STRIP_HOLD
            } else {
                STRIP_HOLD
            };
            assert!(
                after.blanks == 1 && waited >= Some(owed),
                "{turn}: the composer rose after {waited:?}: {pair:?}"
            );
        }
        waiting = match waiting {
            _ if after.blanks == 1 => None,
            Some((blanks, since)) if blanks == after.blanks => Some((blanks, since)),
            _ => Some((after.blanks, after.at)),
        };
        if let Some((_, since)) = waiting {
            // A tail about to open puts it off, and so does the group's step.
            let hold = GROUP_STRIP_HOLD.max(STRIP_HOLD + TOOL_TAIL_DELAY);
            let written = before.wrote.map_or(Duration::ZERO, |wrote| {
                (wrote + STRIP_HOLD).min(since + WRITING_STRIP_HOLD)
            });
            assert!(
                after.at < (since + hold).max(written) + STATUS_FRAME_INTERVAL * 2,
                "{turn}: blank rows since {since:?}: {after:?}"
            );
        }
    }
}

#[test]
fn held_rows_never_outstay_their_hold() {
    // Whole turns at any pace, in both views: thoughts, replies cut anywhere,
    // commands printing anything or nothing, alone and in batches, and a
    // model that takes from no time to seconds between them.
    let ms = Duration::from_millis;
    for seed in 1..=60u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let verbose = rng.below(2) == 0;
        let mut stage = Stage::clocked([80, 120][rng.below(2)], 60, verbose);
        let mut turn = format!("seed {seed}, verbose {verbose}");
        stage.frame();
        for _ in 0..7 {
            match rng.below(4) {
                0 => {
                    turn.push_str(", think");
                    stage.think(["", THOUGHT][rng.below(2)]);
                    let every = ms([1, 33, 200][rng.below(3)]);
                    for word in PARAGRAPH.split_inclusive(' ').take(1 + rng.below(30)) {
                        stage.think_on(word);
                        stage.pass(every);
                    }
                    stage.pass(ms([1, 200, 900][rng.below(3)]));
                    stage.thought();
                }
                1 => {
                    let text = [SHAPES, PARAGRAPH, SAID[rng.below(SAID.len())]][rng.below(3)];
                    let letters: Vec<char> = text.chars().collect();
                    let (from, piece) = (rng.below(letters.len()), 1 + rng.below(30));
                    let every = ms([1, 30, 200][rng.below(3)]);
                    turn.push_str(&format!(", say from {from} by {piece}"));
                    for part in letters[from..].chunks(piece).take(24) {
                        stage.say(&part.iter().collect::<String>());
                        stage.pass(every);
                    }
                }
                _ => {
                    let commands: Vec<&str> = (0..1 + rng.below(4))
                        .map(|_| [SEARCHES[1], SEARCHES[3], "ls", "make"][rng.below(4)])
                        .collect();
                    turn.push_str(&format!(", run {}", commands.len()));
                    let every = ms([1, 40, 150, 700][rng.below(4)]);
                    for (index, command) in commands.iter().enumerate() {
                        stage.write_call(index, "bash", "");
                        stage.pass(every);
                        stage.write_call(index, "", command);
                        stage.pass(every);
                    }
                    stage.announce();
                    stage.pass(ms([1, 100, 700][rng.below(3)]));
                    if commands.len() > 1 {
                        stage.batch(&bash(&commands));
                    }
                    for command in commands {
                        stage.start("Bash", command);
                        stage.pass(ms([1, 60, 400, 900][rng.below(4)]));
                        let every = ms([1, 40, 130, 300][rng.below(4)]);
                        let mut output = String::new();
                        for _ in 0..rng.below(9) {
                            let line = format!("{}\n", PRINTED[rng.below(PRINTED.len())]);
                            stage.app.push_tool_output(&line);
                            output.push_str(&line);
                            stage.pass(every);
                        }
                        stage.end(&output);
                        stage.frame();
                    }
                }
            }
            stage.pass(ms([1, 100, 600, 2000][rng.below(4)]));
        }
        assert_held_rows_are_let_go(&stage.seen, &turn);
    }
}

impl Stage {
    /// Draw a frame of a random turn, holding it to the composer never
    /// having risen since the last one.
    fn step(&mut self, last: &mut usize, seed: u64, trace: &[String], what: &str) {
        let before = std::mem::take(&mut self.rows);
        let now = self.frame();
        assert!(
            now >= *last,
            "seed {seed}, {what}: the composer rose {} row(s) after {trace:#?}\n\
             before {before:#?}\nafter {:#?}",
            *last - now,
            self.rows,
        );
        *last = now;
    }
}
