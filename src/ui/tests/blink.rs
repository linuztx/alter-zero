//! The live bullets' blink: a cell opens on a lit bullet, whatever half of
//! the cycle the clock is in (`docs/rendering/tool-pulse.md` *A cell opens
//! lit*).

use super::*;
use crate::app::ToolPlacement;
use crate::stream::{StreamEvent, ToolCallFragment, ToolCallSummary};
use crate::ui::live::strip_lines;
use crate::ui::theme::TOOL_BULLET;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// A strip drawn the way the boundary draws one: the frame clock injected,
/// the blink settled, the rows built.
struct Strip {
    app: App,
    blink: BulletBlink,
}

impl Strip {
    /// A turn under way, its first frame drawn at the loop's start.
    fn new() -> Self {
        let mut app = App::new();
        app.begin_stream();
        let mut strip = Self {
            app,
            blink: BulletBlink::default(),
        };
        strip.rows(0);
        strip
    }

    /// The strip's rows `at` milliseconds into the loop.
    fn rows(&mut self, at: u64) -> Vec<String> {
        self.app.set_pulse(ms(at));
        self.blink.settle(&mut self.app);
        let rows = preview_rows(&self.app, 80);
        strip_lines(&self.app, 80, None, rows)
            .iter()
            .map(plain)
            .collect()
    }

    /// Whether the strip's first cell shows its bullet `at` milliseconds
    /// into the loop — lit, or blanks of the bullet's width.
    fn lit(&mut self, at: u64) -> bool {
        let rows = self.rows(at);
        let lit = rows[0].starts_with(TOOL_BULLET);
        assert!(lit || rows[0].starts_with("  "), "no cell: {rows:#?}");
        lit
    }
}

#[test]
fn a_call_opens_lit_whatever_half_the_clock_is_in() {
    // The loop's clock is in the hidden half when the call starts: a call
    // over in a tenth of a second was on screen without its bullet for all
    // of it, so a fast turn's dots came and went at random.
    let mut strip = Strip::new();
    strip.app.start_tool("Write", "notes.md", None);
    assert!(strip.lit(600), "the first frame of a cell shows its bullet");
    assert!(strip.lit(1_099), "for a whole half of the cycle");
    assert!(!strip.lit(1_100), "then it blinks");
    assert!(strip.lit(1_600), "and goes on blinking");
    assert!(!strip.lit(2_100));
}

#[test]
fn each_call_of_a_batch_opens_lit() {
    let mut strip = Strip::new();
    strip.app.settings_mut().verbose = true;
    let batch: Vec<ToolCallSummary> = ["make", "make test"]
        .iter()
        .map(|args| ToolCallSummary {
            name: "Bash".to_string(),
            args: (*args).to_string(),
        })
        .collect();
    strip.app.start_tool_batch(&batch);
    strip.app.start_tool("Bash", "make", None);
    assert!(strip.lit(700));
    assert!(!strip.lit(1_300));
    strip.app.end_tool("ok", true).expect("the first call");
    strip.app.start_tool("Bash", "make test", None);
    assert!(strip.lit(1_350), "the next call's cell is a new one");
}

#[test]
fn a_call_that_ends_as_the_same_one_starts_opens_lit() {
    // Two calls that read alike are two cells: the second is not the first
    // one blinking on.
    let mut strip = Strip::new();
    strip.app.settings_mut().verbose = true;
    strip.app.start_tool("Bash", "make", None);
    assert!(strip.lit(0));
    assert!(!strip.lit(700));
    strip.app.end_tool("ok", true).expect("the first call");
    strip.app.start_tool("Bash", "make", None);
    assert!(strip.lit(710));
}

#[test]
fn a_groups_cell_blinks_on_through_the_calls_that_join_it() {
    // One cell however many calls it counts, so one steady blink: a call
    // joining it changes its words, not its rhythm.
    let mut strip = Strip::new();
    strip.app.start_tool("Read", "a.rs", None);
    assert!(strip.lit(300), "the group opens lit");
    assert!(!strip.lit(850));
    strip.app.end_tool("1 x", true).expect("the read");
    assert_eq!(strip.app.place_resolved_tool(), ToolPlacement::Held);
    assert!(!strip.lit(900), "held between two calls, it blinks on");
    strip.app.start_tool("Read", "b.rs", None);
    assert!(!strip.lit(950), "and through the next one's start");
    assert!(strip.lit(1_300));
    assert!(!strip.lit(1_800));
}

#[test]
fn a_thought_opens_lit() {
    let mut strip = Strip::new();
    strip.app.begin_reasoning();
    strip.app.push_thinking("Let me look.");
    strip.app.set_status_times(ms(1_000), Some(ms(200)));
    assert!(strip.lit(650));
    assert!(!strip.lit(1_150));
}

#[test]
fn a_write_still_being_generated_opens_lit() {
    let mut strip = Strip::new();
    strip.app.push_tool_call_fragment(&ToolCallFragment {
        index: 0,
        name: "write".to_string(),
        arguments: r#"{"file_path":"notes.md","content":"one\ntwo"#.to_string(),
    });
    assert!(strip.lit(800));
    assert!(!strip.lit(1_300));
}

#[test]
fn a_viewed_agents_call_opens_lit() {
    let mut strip = Strip::new();
    strip
        .app
        .start_agent_group(false, &[spec("a1", "Fetch Warsaw", false)]);
    strip.app.open_agent_view("a1");
    strip.rows(100);
    strip.app.apply_agent_event(
        "a1",
        &StreamEvent::ToolStart {
            name: "Bash".to_string(),
            args: "make".to_string(),
            arguments: None,
            detail: None,
        },
    );
    assert!(strip.lit(700));
    assert!(!strip.lit(1_200));
}

#[test]
fn a_directory_slow_to_answer_opens_lit() {
    let mut strip = Strip {
        app: super::live::changing_directory(Duration::ZERO),
        blink: BulletBlink::default(),
    };
    assert_eq!(strip.rows(100), [] as [&str; 0]);
    strip.app.set_cd_elapsed(crate::app::CD_HEAD_START);
    assert!(strip.lit(700));
    assert!(!strip.lit(1_200));
}

#[test]
fn the_frame_booked_is_the_restarted_blinks_edge() {
    // With no status line ticking, a blink's edge is the only frame booked
    // (`docs/performance/idle-cpu.md`): it is the edge of the blink on
    // screen, not of the loop's clock.
    let mut strip = Strip {
        app: super::recap_cell::recapping(),
        blink: BulletBlink::default(),
    };
    assert!(strip.lit(900));
    assert_eq!(animation_frame_in(&strip.app), Some(ms(500)));
    assert!(strip.lit(1_399));
    assert_eq!(animation_frame_in(&strip.app), Some(ms(1)));
    assert!(!strip.lit(1_400));
}
