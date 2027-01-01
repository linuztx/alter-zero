//! The `sleep` tool (`docs/llm/persistent-mode.md` *Waiting*): how a turn in
//! persistent mode waits on something outside it — a deployment, a review, a
//! time of day — without ending, and without a shell sitting in `sleep 600`.
//!
//! The main conversation's alone, and only while the mode is on: a subagent
//! reports back rather than waits, and a fork, offered the lead's whole set,
//! is refused when it calls one (`docs/agents/fork-agent.md`).
//!
//! Only the tool's own thread waits, asleep on a [`Bell`] that everything
//! able to end the wait rings (`docs/performance/idle-cpu.md`), so the wait
//! itself costs nothing. The turn's status line goes on moving above it, as
//! under any tool that runs.

use std::time::{Duration, Instant};

use chrono::{DateTime, TimeZone};
use serde::Deserialize;
use serde_json::{Value, json};

use super::tools::{ToolCallRequest, ToolOutcome, function_spec, lenient, parse_args};
use crate::app::{INTERRUPT_TOOL_OUTPUT, format_timeout};
use crate::background::BackgroundRegistry;
use crate::steer::SteerQueue;
use crate::stream::{CancelToken, ToolErrorKind};
use crate::wake::Bell;

/// The tool's wire name, codex's.
pub const SLEEP_TOOL_NAME: &str = "sleep";

/// The name its cell shows.
pub const SLEEP_TOOL_DISPLAY: &str = "Sleep";

/// The longest one call sleeps, as codex's does: 12 hours. A longer one is
/// cut to it, and the model, awake, sleeps again.
const MAX_SLEEP_SECS: u64 = 43_200;

/// The tool as the model is offered it.
#[must_use]
pub fn sleep_spec() -> Value {
    function_spec(
        SLEEP_TOOL_NAME,
        "Pause this turn until there is something to check again. Ends early when \
         the user sends a message or a background command or agent has news. Returns \
         how long it slept and the time now.",
        json!({
            "type": "object",
            "properties": {
                "seconds": {
                    "type": "number",
                    "description": format!(
                        "How long to sleep, up to {MAX_SLEEP_SECS} (12 hours)."
                    )
                }
            },
            "required": ["seconds"],
            "additionalProperties": false
        }),
    )
}

#[derive(Debug, Deserialize)]
struct SleepArgs {
    #[serde(default, deserialize_with = "lenient::count")]
    seconds: Option<u64>,
}

/// What a call that does not say how long to sleep is told.
const NO_LENGTH: &str = "sleep needs `seconds`: how long to sleep, as a number";

/// How long the call with these `arguments` sleeps, when they say.
fn length(arguments: &str) -> Option<Duration> {
    let seconds = parse_args::<SleepArgs>(arguments).ok()?.seconds?;
    Some(Duration::from_secs(seconds.min(MAX_SLEEP_SECS)))
}

/// `2m`: how long a call sleeps, for its cell's header.
pub(super) fn summary(arguments: &str) -> Option<String> {
    length(arguments).map(spelled)
}

/// `length` in whole seconds, as every limit reads (`1h 2m 5s`).
fn spelled(length: Duration) -> String {
    format_timeout(length.as_secs() * 1_000)
}

/// The turn a call sleeps in: all that can wake it.
pub struct SleepContext<'a> {
    /// The turn's cancel: Esc.
    pub cancel: &'a CancelToken,
    /// The turn's mid-turn queue: a message, or an edit of the goal.
    pub steer: &'a SteerQueue,
    /// The board a finished shell, agent or server's task is noted on, and
    /// the owner of the Ctrl+B latch.
    pub background: Option<&'a BackgroundRegistry>,
}

/// What ended a sleep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    /// Its time passed.
    Passed,
    /// Something came in for the turn: a message, news from the background.
    /// Which it was reaches the model right after the call's result.
    Input,
    /// The user pressed Ctrl+B.
    User,
    /// The turn was interrupted.
    Interrupted,
}

/// Run one call.
#[must_use]
pub fn run_sleep(ctx: &SleepContext<'_>, call: &ToolCallRequest) -> ToolOutcome {
    let Some(length) = length(&call.arguments) else {
        return ToolOutcome::error(NO_LENGTH);
    };
    let began = Instant::now();
    let end = wait(ctx, began, length);
    report(end, began.elapsed(), &clock(&chrono::Local::now()))
}

/// Sleep from `began` until `length` has passed or something ends it.
fn wait(ctx: &SleepContext<'_>, began: Instant, length: Duration) -> End {
    let board = ctx.background;
    // A Ctrl+B pressed before this wait began belongs to nothing — the
    // `bash` runner's rule (docs/tools/background.md).
    if let Some(board) = board {
        board.clear_background_request();
    }
    let bell = Bell::new();
    let waker = bell.waker();
    let _esc = ctx.cancel.wake_on_cancel(&waker);
    let _message = ctx.steer.on_input(&waker);
    let _news = board.map(|board| board.on_notice(&waker));
    let _key = board.map(|board| board.on_background_request(&waker));
    loop {
        if ctx.cancel.is_cancelled() {
            return End::Interrupted;
        }
        let left = length.saturating_sub(began.elapsed());
        if left.is_zero() {
            return End::Passed;
        }
        if ctx.steer.has_input() || board.is_some_and(BackgroundRegistry::has_pending_notices) {
            return End::Input;
        }
        if board.is_some_and(BackgroundRegistry::take_background_request) {
            return End::User;
        }
        bell.wait(Some(left));
    }
}

/// What a call shows of a wait that was cut short, around how long it lasted:
/// the start, and how it ends by what cut it.
const WOKEN: &str = "Woken after ";
const BY_INPUT: &str = " by new input";
const BY_USER: &str = ": the user ended this wait";

/// The call's outcome after `slept`: how the sleep went, for its cell, and
/// that with the time `now`, for the model — the only clock it is given
/// while its turn runs on.
fn report(end: End, slept: Duration, now: &str) -> ToolOutcome {
    let slept = spelled(slept);
    let went = match end {
        End::Passed => format!("Slept {slept}"),
        End::Input => format!("{WOKEN}{slept}{BY_INPUT}"),
        End::User => format!("{WOKEN}{slept}{BY_USER}"),
        End::Interrupted => {
            return ToolOutcome::error(INTERRUPT_TOOL_OUTPUT)
                .with_error_kind(ToolErrorKind::Interrupted);
        }
    };
    let read = format!("{went}. It is now {now}.");
    ToolOutcome::ok(went).with_context(read)
}

/// How long a wait that was cut short lasted, off what its call shows
/// ([`report`]): `34s`, and `None` of one that ran its time.
pub(super) fn cut_short(shown: &str) -> Option<&str> {
    let lasted = shown.strip_prefix(WOKEN)?;
    lasted
        .strip_suffix(BY_INPUT)
        .or_else(|| lasted.strip_suffix(BY_USER))
}

/// `Thursday 2026-12-31 14:05:12 +08:00`: the day as the environment block
/// gives it (`docs/context/environment.md`), the time, and how far that is
/// from UTC, which is what a server's own clock tends to be in.
fn clock<Tz: TimeZone>(now: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    now.format("%A %Y-%m-%d %H:%M:%S %:z").to_string()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::mpsc::{RecvTimeoutError, channel};
    use std::time::Instant;

    use super::*;
    use crate::llm::tools::{display_name, summarize_call};
    use crate::stream::ToolErrorKind;

    /// Twelve hours: far past any test's patience, so whatever returned from
    /// it was woken.
    const ALL_NIGHT: &str = r#"{"seconds": 43200}"#;

    /// A turn nothing has happened to yet.
    struct Turn {
        cancel: CancelToken,
        steer: SteerQueue,
        background: BackgroundRegistry,
    }

    impl Turn {
        fn new() -> Self {
            let (events, _) = tokio::sync::mpsc::unbounded_channel();
            Self {
                cancel: CancelToken::new(),
                steer: SteerQueue::new(),
                background: BackgroundRegistry::new(events, std::env::temp_dir()),
            }
        }

        fn sleep(&self, arguments: &str) -> ToolOutcome {
            run_sleep(
                &SleepContext {
                    cancel: &self.cancel,
                    steer: &self.steer,
                    background: Some(&self.background),
                },
                &ToolCallRequest {
                    id: "s1".into(),
                    name: SLEEP_TOOL_NAME.into(),
                    arguments: arguments.into(),
                },
            )
        }
    }

    /// How a sleep of twelve hours ends once `nudge` happens to its turn —
    /// run again every few milliseconds, since a Ctrl+B pressed before the
    /// sleep began is no answer to it.
    fn woken_by(nudge: impl Fn(&Turn)) -> (Arc<Turn>, ToolOutcome) {
        let turn = Arc::new(Turn::new());
        let (done, ended) = channel();
        let sleeping = Arc::clone(&turn);
        std::thread::spawn(move || {
            let _ = done.send(sleeping.sleep(ALL_NIGHT));
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            nudge(&turn);
            match ended.recv_timeout(Duration::from_millis(10)) {
                Ok(outcome) => return (turn, outcome),
                Err(RecvTimeoutError::Timeout) if Instant::now() < deadline => {}
                Err(error) => panic!("nothing woke the sleep: {error}"),
            }
        }
    }

    #[test]
    fn a_sleep_of_no_time_returns_at_once_with_the_clock() {
        // What codex has a tool of its own for (`curr_time`).
        let outcome = Turn::new().sleep(r#"{"seconds": 0}"#);
        assert!(outcome.ok);
        assert_eq!(outcome.output, "Slept 0s");
        let read = outcome.context.expect("the model reads the time too");
        assert!(read.starts_with("Slept 0s. It is now "), "{read}");
    }

    #[test]
    fn a_message_from_the_user_ends_a_sleep_and_is_left_for_the_turn_to_read() {
        let (turn, outcome) = woken_by(|turn| {
            if turn.steer.is_empty() {
                turn.steer.push("also check Manila");
            }
        });
        assert!(outcome.ok);
        assert!(outcome.output.ends_with(" by new input"), "{outcome:?}");
        assert_eq!(turn.steer.take(), ["also check Manila"]);
    }

    #[test]
    fn a_message_already_waiting_is_never_slept_on() {
        let turn = Turn::new();
        turn.steer.push("stop at noon");
        let outcome = turn.sleep(ALL_NIGHT);
        assert_eq!(outcome.output, "Woken after 0s by new input");
    }

    #[test]
    fn an_edit_of_the_goal_ends_a_sleep() {
        let turn = Turn::new();
        let slot = turn.steer.goal_turn(&turn.cancel);
        turn.steer.steer_goal(Some("Ship by Friday".into()));
        assert!(turn.sleep(ALL_NIGHT).output.ends_with(" by new input"));
        assert_eq!(slot.take().as_deref(), Some("Ship by Friday"));
    }

    #[test]
    fn news_from_the_background_ends_a_sleep_and_stays_on_the_board() {
        // A shell or an agent that finished, a server's task that answered:
        // each is a note on the board, which the next round delivers.
        let (turn, outcome) = woken_by(|turn| {
            if !turn.background.has_pending_notices() {
                turn.background
                    .post_notice("the build is done".into(), true);
            }
        });
        assert!(outcome.output.ends_with(" by new input"), "{outcome:?}");
        let notes = turn.background.take_pending_notices();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].context, "the build is done");
    }

    #[test]
    fn ctrl_b_ends_a_sleep_and_says_who_did() {
        let (turn, outcome) = woken_by(|turn| turn.background.request_background());
        assert!(outcome.ok);
        assert!(
            outcome.output.ends_with(": the user ended this wait"),
            "{outcome:?}"
        );
        // The press is spent, but for one the loop above raised since.
        turn.background.clear_background_request();
    }

    #[test]
    fn a_ctrl_b_from_before_the_sleep_does_not_end_it() {
        let turn = Turn::new();
        turn.background.request_background();
        let outcome = turn.sleep(r#"{"seconds": 1}"#);
        assert_eq!(outcome.output, "Slept 1s");
    }

    #[test]
    fn interrupting_the_turn_ends_a_sleep_as_any_call_ends() {
        let (_turn, outcome) = woken_by(|turn| turn.cancel.cancel());
        assert!(!outcome.ok);
        assert_eq!(outcome.output, crate::app::INTERRUPT_TOOL_OUTPUT);
        assert_eq!(outcome.error_kind, Some(ToolErrorKind::Interrupted));
        assert_eq!(outcome.context, None);
    }

    #[test]
    fn a_sleep_with_no_background_still_wakes_for_a_message() {
        let turn = Turn::new();
        turn.steer.push("hello");
        let outcome = run_sleep(
            &SleepContext {
                cancel: &turn.cancel,
                steer: &turn.steer,
                background: None,
            },
            &ToolCallRequest {
                id: "s1".into(),
                name: SLEEP_TOOL_NAME.into(),
                arguments: ALL_NIGHT.into(),
            },
        );
        assert_eq!(outcome.output, "Woken after 0s by new input");
    }

    #[test]
    fn a_call_that_names_no_length_is_told_what_to_send() {
        for arguments in ["", "{}", r#"{"seconds": null}"#, r#"{"seconds": "soon"}"#] {
            let outcome = Turn::new().sleep(arguments);
            assert!(!outcome.ok, "{arguments}");
            assert!(outcome.output.contains("seconds"), "{}", outcome.output);
        }
    }

    #[test]
    fn a_report_says_how_long_what_ended_it_and_the_time() {
        let now = "Thursday 2026-12-31 14:05:12 +08:00";
        for (end, secs, said) in [
            (End::Passed, 120, "Slept 2m"),
            (End::Input, 34, "Woken after 34s by new input"),
            (
                End::User,
                3_725,
                "Woken after 1h 2m 5s: the user ended this wait",
            ),
        ] {
            // Part of a second is no news.
            let outcome = report(end, Duration::from_millis(secs * 1_000 + 400), now);
            assert!(outcome.ok);
            assert_eq!(outcome.output, said);
            assert_eq!(
                outcome.context,
                Some(format!("{said}. It is now {now}.")),
                "the time is the model's, whose clock this is"
            );
        }
    }

    #[test]
    fn a_wait_cut_short_is_told_from_one_that_ran() {
        let shown = |end| report(end, Duration::from_secs(3_725), "now").output;
        assert_eq!(cut_short(&shown(End::Input)), Some("1h 2m 5s"));
        assert_eq!(cut_short(&shown(End::User)), Some("1h 2m 5s"));
        assert_eq!(cut_short(&shown(End::Passed)), None);
        assert_eq!(cut_short(&shown(End::Interrupted)), None);
    }

    #[test]
    fn the_time_carries_its_day_and_its_offset() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-31T14:05:12+08:00").unwrap();
        assert_eq!(clock(&now), "Thursday 2026-12-31 14:05:12 +08:00");
    }

    #[test]
    fn a_calls_header_is_how_long_it_sleeps() {
        assert_eq!(display_name(SLEEP_TOOL_NAME), "Sleep");
        for (arguments, shown) in [
            (r#"{"seconds": 120}"#, "2m"),
            (r#"{"seconds": "90"}"#, "1m 30s"),
            // Twelve hours is the longest a call sleeps.
            (r#"{"seconds": 999999}"#, "12h"),
        ] {
            assert_eq!(summarize_call(SLEEP_TOOL_NAME, arguments), shown);
        }
    }

    #[test]
    fn the_schema_asks_for_a_length_and_says_what_ends_it_early() {
        let spec = sleep_spec();
        let function = &spec["function"];
        assert_eq!(function["name"], "sleep");
        let description = function["description"].as_str().unwrap();
        assert!(description.contains("Ends early"), "{description}");
        let parameters = &function["parameters"];
        assert_eq!(parameters["required"], serde_json::json!(["seconds"]));
        assert_eq!(parameters["additionalProperties"], false);
        let seconds = parameters["properties"]["seconds"]["description"]
            .as_str()
            .unwrap();
        assert!(seconds.contains("43200"), "{seconds}");
    }
}
