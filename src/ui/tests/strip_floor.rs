//! The strip's floor: nothing that settles in the strip lifts the composer
//! under it while a turn runs (`docs/architecture/slow-stream.md` *The strip
//! never gives the composer's rows back*).

use super::*;
use crate::app::ToolPlacement;
use crate::ui::layout::{live_height_for, live_rows};
use crate::ui::theme::{STATUS_FRAME_INTERVAL, STRIP_HOLD};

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
    width: u16,
    height: u16,
    /// The region's painted rows, as the last frame left them.
    rows: Vec<String>,
    /// The frame clock — `None` on a stage where no time passes — and its
    /// reading when the running call started.
    now: Option<Duration>,
    started: Option<Duration>,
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
            width,
            height,
            rows: Vec::new(),
            now: None,
            started: None,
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
    /// with nothing live over them the spacer the last committed cell ends on.
    fn blanks(&self) -> usize {
        let above = &self.rows[..self.status_row()];
        let blank = above
            .iter()
            .rev()
            .take_while(|row| row.trim().is_empty())
            .count();
        blank + usize::from(blank == above.len())
    }

    /// Draw a frame. Answers the composer's row, counted from the first row
    /// of the conversation: what a user sees move when the box moves.
    fn frame(&mut self) -> usize {
        self.tick();
        let (width, height) = (self.width, self.height);
        let max = stream_preview_max_rows(&self.app, width, height);
        let preview = match self.app.streaming_text() {
            Some(text) if !text.is_empty() && self.app.current_tool().is_none() => {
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
            });
        }
        composer
    }

    /// Queue `rows` and the spacer every cell commits under it.
    fn commit(&mut self, rows: usize) {
        self.pending += rows + 1;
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
            self.close_group();
        }
        if let Some(text) = self.app.streaming_text() {
            self.pending += self.render.commit(text, self.width).len();
        }
    }

    /// Finalise the text before a cell that interleaves with it.
    fn flush(&mut self) {
        if let Some(segment) = self.app.flush_streaming_segment() {
            let rows = self.render.finish(&segment, self.width).len();
            self.commit(rows);
        }
        self.render.reset();
    }

    /// Open a thinking phase, shown, and stream `text` into it.
    fn think(&mut self, text: &str) {
        self.flush();
        self.app.begin_reasoning();
        self.app.push_thinking(text);
        let second = Duration::from_secs(1);
        self.app.set_status_times(second, Some(second));
    }

    /// Settle the open phase into its one committed line — or into the open
    /// group, which commits a line of its own.
    fn thought(&mut self) {
        let thought = self.app.finish_reasoning(1).expect("the phase had text");
        self.app.set_status_times(Duration::from_secs(1), None);
        if self.app.tool_group_range().is_none() {
            self.commit(reasoning_lines(&thought, self.width).len());
        }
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
        for width in [20u16, 60] {
            let mut stage = Stage::new(width, height);
            stage.think(THOUGHT);
            stage.frame();
            stage.thought();
            stage.app.input = TextArea::from_text("one\ntwo\nthree");
            stage.frame();
            assert!(stage.rows.len() <= usize::from(height));
            let flow = |app: &App| view_flow_signature(app, width, height, usize::MAX);
            let held = flow(&stage.app);
            stage.app.set_strip_floor(0);
            assert_eq!(held, flow(&stage.app), "{width}×{height}");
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

#[test]
fn an_agents_view_lets_go_under_the_agents_running_call() {
    // The session view's strip is the main one's over the agent's own queue,
    // and its batches settle the same way.
    use crate::stream::{StreamEvent, ToolCallSummary, ToolRun};
    let (width, height) = (80, 40);
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &[spec("a1", "Ping", false)]);
    let start = |args: &str| StreamEvent::ToolStart {
        name: "Bash".into(),
        args: args.into(),
        detail: None,
        arguments: None,
    };
    let call = |args: &str| ToolCallSummary {
        name: "Bash".into(),
        args: args.into(),
    };
    app.apply_agent_event("a1", &StreamEvent::ToolBatch(vec![call("a"), call("b")]));
    app.apply_agent_event("a1", &start("a"));
    app.apply_agent_event("a1", &StreamEvent::ToolOutput(PINGS.into()));
    app.open_agent_view("a1");
    let mut floor = StripFloor::default();
    floor.settle(&mut app, width, height, 0);
    let tailing = preview_rows(&app, width);
    app.apply_agent_event(
        "a1",
        &StreamEvent::ToolEnd {
            output: PINGS.into(),
            ok: true,
            truncated: false,
            run: ToolRun::default(),
        },
    );
    app.apply_agent_event("a1", &start("b"));
    // Its cell: the header, three rows, the hint, and the spacer.
    let committed = 6;
    floor.settle(&mut app, width, height, committed);
    let held = preview_rows(&app, width);
    assert_eq!(usize::from(held), usize::from(tailing) - committed);
    app.set_pulse(STRIP_HOLD);
    floor.settle(&mut app, width, height, 0);
    assert_eq!(
        preview_rows(&app, width),
        2,
        "the running call's cell alone"
    );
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
fn rows_held_for_the_models_next_step_wait_for_it() {
    // With nothing live in the strip there is a cell still to come, and the
    // rows are kept for it at whatever pace the model works.
    let mut stage = Stage::clocked(87, 60, true);
    let second = Duration::from_secs(1);
    stage.ping("ping a", second, second);
    let held = stage.frame();
    stage.seen.clear();
    stage.pass(Duration::from_secs(20));
    assert!(
        stage.seen.iter().all(|seen| seen.composer == held),
        "{:#?}",
        stage.seen
    );
}

#[test]
fn the_collapsed_groups_cell_keeps_the_rows_its_hint_gives_back() {
    // In the default view a batch of commands is one cell whose `⎿` row steps
    // through them, some of them two rows long. Letting those rows go would
    // bob the composer at every step.
    let mut stage = Stage::clocked(87, 60, false);
    let commands = [SEARCHES[1], "ls", SEARCHES[2], "ls -la"];
    stage.batch(&bash(&commands));
    for command in commands {
        stage.start("Bash", command);
        stage.pass(Duration::from_secs(3));
        stage.end("done");
        stage.frame();
    }
    assert_never_rose(&stage.seen);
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
    // passes between these frames, so no call has kept rows waiting
    // (`held_rows_never_outstay_a_running_call`).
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

/// The lines a random command prints: plain, blank, and long enough to wrap.
const PRINTED: &[&str] = &[
    "ok",
    "",
    "Compiling alter-zero v0.25.0 (/home/me/src/alter-zero)",
    "a line that wraps in sixty-four columns and all but fills the wider terminal",
];

#[test]
fn held_rows_never_outstay_a_running_call() {
    // Batches of commands printing anything at any pace, or nothing: what one
    // gives back is taken by the next or gone within the hold, and nothing
    // but letting it go ever lifts the composer.
    let ms = Duration::from_millis;
    for seed in 1..=24u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut stage = Stage::clocked([64, 87][rng.below(2)], 60, true);
        let commands = &SEARCHES[..2 + rng.below(4)];
        stage.batch(&bash(commands));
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
        let mut waiting: Option<Duration> = None;
        for pair in stage.seen.windows(2) {
            let [before, after] = [pair[0], pair[1]];
            waiting = (after.live && after.blanks > 1).then(|| waiting.unwrap_or(after.at));
            if let Some(since) = waiting {
                assert!(
                    after.at - since < STRIP_HOLD,
                    "seed {seed}: blank rows under a running call since {since:?}: {after:?}"
                );
            }
            assert!(
                after.composer >= before.composer || (before.blanks > 1 && after.blanks == 1),
                "seed {seed}: the composer rose: {pair:?}"
            );
        }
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
