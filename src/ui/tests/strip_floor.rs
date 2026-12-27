//! The strip's floor: nothing that settles in the strip lifts the composer
//! under it while a turn runs (`docs/architecture/slow-stream.md` *The strip
//! never gives the composer's rows back*).

use super::*;
use crate::app::ToolPlacement;
use crate::ui::layout::{live_height_for, live_rows};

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
        }
    }

    /// Draw a frame. Answers the composer's row, counted from the first row
    /// of the conversation: what a user sees move when the box moves.
    fn frame(&mut self) -> usize {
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
        self.committed + usize::from(y)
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

    /// Start a call: its cell joins the open group, or closes it.
    fn start(&mut self, name: &str, args: &str) {
        self.flush();
        self.app.start_tool(name, args, None);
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
            check_failure: None,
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
    // group and calls that don't, verbose or collapsed, a frame drawn after
    // any number of events — the composer only stays or goes down until the
    // turn ends. Every upward step is one the next cell takes back, which is
    // what a fast turn's flicker is made of.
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
                    let (name, args, output) = RUN[rng.below(RUN.len())];
                    stage.start(name, args);
                    if rng.below(2) == 0 {
                        stage.app.push_tool_output(output);
                        stage.step(&mut last, seed, &trace, "running");
                    }
                    stage.end(output);
                    trace.push(format!("{name}({args})"));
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
