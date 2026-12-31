//! Persistent mode's tools (`docs/llm/persistent-mode.md`): a message to the
//! user that leaves the turn open, a sleep the conversation can cut short,
//! and the time. Offered to the main agent while the mode is on, and to
//! nobody else — built from [`super::goal`], the other set one session
//! switches on.
//!
//! Runs on the tool thread. The clock is injected, so the pure half is
//! tested with none.

use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};

use super::persistent::utc;
use super::tools::{
    CURRENT_TIME_TOOL, SEND_MESSAGE_TOOL, SLEEP_TOOL, ToolCallRequest, ToolOutcome, function_spec,
    parse_args,
};
use crate::app::format_timeout;
use crate::background::BackgroundRegistry;
use crate::steer::SteerQueue;
use crate::stream::{CancelToken, ToolErrorKind};
use crate::wake::Bell;

/// The longest one sleep lasts: twelve hours, codex's.
const MAX_SLEEP_MS: f64 = 43_200_000.0;

/// What a delivered message answers the model — codex's reply.
const ACCEPTED: &str = r#"{"accepted":true}"#;

/// What a call runs against.
pub(super) struct Context<'a> {
    pub cancel: &'a CancelToken,
    /// What the user types while the turn runs, which ends a sleep.
    pub steer: &'a SteerQueue,
    /// What finishes in the background while it does, which ends one too.
    pub background: Option<&'a BackgroundRegistry>,
    /// Unix seconds.
    pub now: fn() -> i64,
}

pub(super) fn specs() -> [Value; 3] {
    [
        function_spec(
            SEND_MESSAGE_TOOL,
            "Send the user a message without ending the turn or waiting for a reply; a reply \
             arrives as a new user message. Use it to answer a question the user asked while \
             work remains, or to report an important result or blocker. Do not use it for \
             routine progress, and do not repeat it in your final answer.",
            json!({
                "type": "object",
                "properties": {
                    "message": {
                        "type": "string",
                        "description": "The message, in Markdown."
                    }
                },
                "required": ["message"],
                "additionalProperties": false
            }),
        ),
        function_spec(
            SLEEP_TOOL,
            "Pause until something outside your control may have changed. Ends early when the \
             user writes or a background task finishes. Returns how long it slept.",
            json!({
                "type": "object",
                "properties": {
                    "duration_ms": {
                        "type": "integer",
                        "description": "How long to sleep, in milliseconds, from 1 to 43200000."
                    }
                },
                "required": ["duration_ms"],
                "additionalProperties": false
            }),
        ),
        function_spec(
            CURRENT_TIME_TOOL,
            "Get the current time in UTC.",
            json!({
                "type": "object", "properties": {}, "required": [], "additionalProperties": false
            }),
        ),
    ]
}

#[derive(Deserialize)]
struct SleepArgs {
    // A model may write a whole number as `60000.0`.
    duration_ms: f64,
}

/// How long a sleep call asks for, when that can be slept.
fn duration(arguments: &str) -> Result<Duration, String> {
    let SleepArgs { duration_ms } = parse_args(arguments)?;
    if !(1.0..=MAX_SLEEP_MS).contains(&duration_ms) {
        return Err(format!(
            "duration_ms must be between 1 and {MAX_SLEEP_MS:.0}"
        ));
    }
    Ok(Duration::from_secs_f64(duration_ms / 1_000.0))
}

/// A sleep call's length for its cell's header (`Sleep(5m)`).
pub(super) fn sleep_summary(arguments: &str) -> Option<String> {
    let length = duration(arguments).ok()?;
    Some(format_timeout(length.as_millis() as u64))
}

/// Run one of [`specs`]' calls.
pub(super) fn run(ctx: &Context<'_>, call: &ToolCallRequest) -> ToolOutcome {
    let outcome = match call.name.as_str() {
        SEND_MESSAGE_TOOL => message(&call.arguments),
        SLEEP_TOOL => duration(&call.arguments).map(|length| sleep(ctx, length)),
        CURRENT_TIME_TOOL => Ok(ToolOutcome::ok(clock(ctx))),
        _ => Err("unknown persistent mode tool".to_string()),
    };
    outcome.unwrap_or_else(ToolOutcome::error)
}

fn clock(ctx: &Context<'_>) -> String {
    format!("It is {}.", utc((ctx.now)()))
}

/// The cell is the message itself, drawn as a reply (`ui::tool`), so the
/// call's output is its text and the model reads the acknowledgement.
fn message(arguments: &str) -> Result<ToolOutcome, String> {
    #[derive(Deserialize)]
    struct Args {
        message: String,
    }
    let Args { message } = parse_args(arguments)?;
    let message = message.trim();
    if message.is_empty() {
        return Err("message must not be empty".to_string());
    }
    Ok(ToolOutcome::ok(message).with_context(ACCEPTED))
}

/// Sleep for `length`, or until the user writes, something finishes in the
/// background, or the turn is interrupted. Asleep throughout: each of those
/// rings one bell (`docs/performance/idle-cpu.md`).
fn sleep(ctx: &Context<'_>, length: Duration) -> ToolOutcome {
    let started = Instant::now();
    let bell = Bell::new();
    let waker = bell.waker();
    let _cancel = ctx.cancel.wake_on_cancel(&waker);
    let _steer = ctx.steer.on_input(&waker);
    let _notices = ctx.background.map(|registry| registry.on_notice(&waker));
    let woken = loop {
        if ctx.cancel.is_cancelled() {
            return ToolOutcome::error(crate::app::INTERRUPT_TOOL_OUTPUT)
                .with_error_kind(ToolErrorKind::Interrupted);
        }
        if ctx.steer.has_input()
            || ctx
                .background
                .is_some_and(BackgroundRegistry::has_pending_notices)
        {
            break true;
        }
        let Some(left) = length
            .checked_sub(started.elapsed())
            .filter(|left| !left.is_zero())
        else {
            break false;
        };
        bell.wait(Some(left));
    };
    // Whole seconds past the first, as a limit reads.
    let slept = started.elapsed().as_millis() as u64;
    let slept = format_timeout(if slept < 1_000 {
        slept
    } else {
        slept / 1_000 * 1_000
    });
    let (cell, end) = if woken {
        ("Woken after", "New input ended the sleep early.")
    } else {
        ("Slept for", "The sleep is over.")
    };
    ToolOutcome::ok(format!("{cell} {slept}"))
        .with_context(format!("Slept for {slept}. {end} {}", clock(ctx)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str, arguments: Value) -> ToolCallRequest {
        ToolCallRequest {
            id: "p".into(),
            name: name.into(),
            arguments: arguments.to_string(),
        }
    }

    struct Rig {
        cancel: CancelToken,
        steer: SteerQueue,
        background: BackgroundRegistry,
    }

    impl Rig {
        fn new() -> Self {
            let (events, _) = tokio::sync::mpsc::unbounded_channel();
            Self {
                cancel: CancelToken::new(),
                steer: SteerQueue::new(),
                background: BackgroundRegistry::new(events, std::env::temp_dir()),
            }
        }

        fn run(&self, call: &ToolCallRequest) -> ToolOutcome {
            let ctx = Context {
                cancel: &self.cancel,
                steer: &self.steer,
                background: Some(&self.background),
                now: || 1_798_675_200,
            };
            run(&ctx, call)
        }

        /// A twelve-hour sleep, and the outcome `wake` ends it with.
        fn woken_by(self, wake: impl FnOnce(&Self)) -> ToolOutcome {
            let rig = std::sync::Arc::new(self);
            let sleeper = std::sync::Arc::clone(&rig);
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(sleeper.run(&call(SLEEP_TOOL, json!({"duration_ms": 43_200_000}))));
            });
            wake(&rig);
            rx.recv_timeout(Duration::from_secs(10))
                .expect("the sleep ended")
        }
    }

    #[test]
    fn a_message_shows_its_text_and_answers_the_model_apart() {
        let sent = Rig::new().run(&call(SEND_MESSAGE_TOOL, json!({"message": " **Done**\n"})));
        assert!(sent.ok);
        assert_eq!(sent.output, "**Done**");
        assert_eq!(sent.context.as_deref(), Some(ACCEPTED));
    }

    #[test]
    fn an_empty_message_is_refused() {
        for arguments in [json!({"message": " "}), json!({})] {
            assert!(!Rig::new().run(&call(SEND_MESSAGE_TOOL, arguments)).ok);
        }
    }

    #[test]
    fn the_time_is_the_injected_clocks() {
        let now = Rig::new().run(&call(CURRENT_TIME_TOOL, json!({})));
        assert_eq!(now.output, "It is 2026-12-31 00:00:00 UTC.");
    }

    #[test]
    fn a_sleep_ends_when_its_time_is_up() {
        let slept = Rig::new().run(&call(SLEEP_TOOL, json!({"duration_ms": 1.0})));
        assert!(slept.ok, "{}", slept.output);
        assert!(slept.output.starts_with("Slept for "), "{}", slept.output);
        let read = slept.context.expect("the model reads the time too");
        assert!(read.ends_with("It is 2026-12-31 00:00:00 UTC."), "{read}");
    }

    #[test]
    fn a_length_that_cannot_be_slept_is_refused() {
        for bad in [json!(0), json!(-5), json!(43_200_001), json!("soon")] {
            let outcome = Rig::new().run(&call(SLEEP_TOOL, json!({"duration_ms": bad})));
            assert!(!outcome.ok, "{bad}");
        }
    }

    #[test]
    fn a_message_typed_ends_a_sleep_and_stays_for_the_round() {
        let rig = Rig::new();
        let steer = rig.steer.clone();
        let outcome = rig.woken_by(|rig| rig.steer.push("how is it going?"));
        assert!(
            outcome.output.starts_with("Woken after "),
            "{}",
            outcome.output
        );
        assert_eq!(
            steer.take(),
            ["how is it going?"],
            "never taken by the sleep"
        );
    }

    #[test]
    fn a_background_notice_ends_a_sleep() {
        let outcome = Rig::new().woken_by(|rig| {
            let _ = rig.background.post_notice("build finished".into(), true);
        });
        assert!(outcome.ok && outcome.output.starts_with("Woken after "));
    }

    #[test]
    fn an_interrupt_ends_a_sleep_as_an_interrupted_call() {
        let outcome = Rig::new().woken_by(|rig| rig.cancel.cancel());
        assert!(!outcome.ok);
        assert_eq!(outcome.error_kind, Some(ToolErrorKind::Interrupted));
    }

    #[test]
    fn a_sleeps_header_says_how_long() {
        assert_eq!(
            sleep_summary(r#"{"duration_ms":300000}"#).as_deref(),
            Some("5m")
        );
        assert_eq!(sleep_summary("{}"), None);
    }
}
