//! Completion evidence from the provider, independent of what a caller
//! does with a partial answer. See docs/llm/llm.md and
//! docs/slash-commands/recap.md.

use std::time::Duration;

use serde::Deserialize;
use serde_json::value::RawValue;

use super::{ErrorBody, StopReason, StreamChoice, StreamOutcome};

/// An ordinary turn can use partial text. A recap needs confirmation
/// from the wire, even when the partial text already parses as JSON.
/// Keep this separate from the public outcome and its stop-reason policy.
pub(in crate::llm) struct Drained {
    pub(in crate::llm) outcome: StreamOutcome,
    pub(in crate::llm) completion: Completion,
}

/// Keep provider stops separate from transport interruptions. The ordinary
/// agent loop still reads its original finish reason, including the last
/// reason in a stream with conflicting markers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::llm) enum Completion {
    Confirmed,
    Incomplete,
    Refused,
    OutputCap,
    ContextWindow,
    ContentFilter,
    ToolCall,
}

impl Completion {
    /// HTTP errors and in-band failures can carry the same stop code.
    /// Ignore the message shape and any echoed prompt.
    pub(in crate::llm) fn http_stop(body: &str) -> Option<Completion> {
        #[derive(Deserialize)]
        struct Failure<'a> {
            #[serde(borrow)]
            error: Code<'a>,
        }
        #[derive(Deserialize)]
        struct Code<'a> {
            code: &'a str,
        }
        let failure: Failure<'_> = serde_json::from_str(body).ok()?;
        Completion::api_code(failure.error.code)
    }

    /// Classify only the provider's machine-readable error code. The
    /// explanation and echoed request can contain arbitrary user text.
    pub(in crate::llm) fn api_code(code: &str) -> Option<Self> {
        match code {
            "context_length_exceeded" | "model_context_window_exceeded" => {
                Some(Self::ContextWindow)
            }
            "content_policy_violation" | "content_filter" => Some(Self::ContentFilter),
            "max_output_tokens" | "max_tokens" => Some(Self::OutputCap),
            "refusal" => Some(Self::Refused),
            _ => None,
        }
    }

    pub(super) fn interrupted(reason: &str) -> Self {
        match StopReason::from_wire(reason) {
            StopReason::OutputCap => Self::OutputCap,
            StopReason::ContextWindow => Self::ContextWindow,
            StopReason::ContentFilter => Self::ContentFilter,
            StopReason::Finished if reason.eq_ignore_ascii_case("refusal") => Self::Refused,
            StopReason::Finished if reason.eq_ignore_ascii_case("tool_calls") => Self::ToolCall,
            StopReason::Finished => Self::api_code(reason).unwrap_or(Self::Incomplete),
        }
    }
}

impl Drained {
    pub(super) fn new(outcome: StreamOutcome, confirmed: bool) -> Self {
        let completion = if confirmed {
            Completion::Confirmed
        } else {
            Completion::interrupted(outcome.finish_reason.as_deref().unwrap_or_default())
        };
        Self {
            outcome,
            completion,
        }
    }
}

/// Chat can use partial text. Verified consumers require a confirmed
/// answer and supply the timeout for their own request.
#[derive(Clone, Copy, Default)]
pub(in crate::llm) enum StreamMode {
    #[default]
    Chat,
    Verified(Duration),
}

impl StreamMode {
    pub(in crate::llm) const fn verifies(self) -> bool {
        matches!(self, Self::Verified(_))
    }
}

/// An ordinary Chat stream records just the last finish reason. Extra
/// evidence is collected only for a caller that requested verification.
#[derive(Default)]
pub(super) struct ChatFinish {
    pub(super) reason: Option<String>,
    verification: Option<Verification>,
}

impl ChatFinish {
    pub(super) fn new(mode: StreamMode) -> Self {
        Self {
            reason: None,
            verification: mode.verifies().then(Verification::default),
        }
    }

    pub(super) fn observe(&mut self, choice: &mut StreamChoice<'_>, single: bool) {
        if let Some(checks) = &mut self.verification {
            checks.observe(choice, single);
        }
        if let Some(reason) = choice.finish_reason.take().filter(|r| !r.is_empty()) {
            self.reason = Some(reason);
        }
    }

    pub(super) fn observe_error(&mut self, data: &str, error: Option<&ErrorBody>) {
        if let Some(checks) = &mut self.verification {
            // A non-text error message can hide a perfectly valid code.
            let stop = match error {
                Some(error) => error
                    .code
                    .as_ref()
                    .and_then(|code| code.as_str())
                    .and_then(Completion::api_code),
                None => Completion::http_stop(data),
            };
            checks.stop = stop.or(checks.stop);
        }
    }

    pub(super) fn recover(&mut self, choices: &str) {
        if let Some(checks) = &mut self.verification {
            checks.recover(choices);
        }
    }

    pub(super) fn stop(&self) -> Option<Completion> {
        self.verification.as_ref()?.stop
    }

    pub(super) fn drain(self, mut outcome: StreamOutcome, streamed: bool, done: bool) -> Drained {
        outcome.finish_reason = self.reason;
        let ended = streamed && (done || outcome.finish_reason.is_some());
        let Some(checks) = self.verification else {
            return Drained::new(outcome, ended);
        };
        let confirmed = !checks.rejected && (ended || (!streamed && checks.whole_message));
        let mut reply = Drained::new(outcome, confirmed);
        if let Some(stop) = checks.stop {
            reply.completion = stop;
        }
        reply
    }
}

#[derive(Default)]
struct Verification {
    choice: Option<u64>,
    rejected: bool,
    stop: Option<Completion>,
    whole_message: bool,
}

// Compatible servers can send a blank placeholder instead of null.
fn is_chat_refusal(value: &RawValue) -> bool {
    !serde_json::from_str::<String>(value.get()).is_ok_and(|text| text.trim().is_empty())
}

impl Verification {
    fn observe(&mut self, choice: &StreamChoice<'_>, single: bool) {
        self.rejected |= !single;
        self.whole_message = choice.message.is_some() && choice.delta.is_none();
        self.observe_index(choice.index);
        if let Some(reason) = &choice.finish_reason {
            self.check_reason(reason);
        }
        for part in choice.delta.iter().chain(&choice.message) {
            self.check_part(
                part.refusal,
                part.tool_calls
                    .as_ref()
                    .is_some_and(|calls| !calls.is_empty()),
            );
        }
    }

    fn observe_index(&mut self, index: Option<&RawValue>) {
        if let Some(index) = index
            && let Ok(index) = index.get().trim_matches('"').parse::<u64>()
        {
            self.rejected |= *self.choice.get_or_insert(index) != index;
        }
    }

    fn check_part(&mut self, refusal: Option<&RawValue>, has_tools: bool) {
        if refusal.is_some_and(is_chat_refusal) {
            self.stop = Some(Completion::Refused);
        } else if has_tools {
            // Even an id-only fragment is a tool request. Waiting for a
            // name would lose it when the provider stops prematurely.
            self.stop.get_or_insert(Completion::ToolCall);
        }
    }

    // Compatible servers also report their native end-of-sequence or
    // stop-sequence marker. An unknown finish never confirms a recap.
    fn check_reason(&mut self, reason: &str) {
        if !reason.is_empty()
            && !["stop", "eos", "eos_token", "end_turn", "stop_sequence"]
                .iter()
                .any(|stop| reason.eq_ignore_ascii_case(stop))
        {
            self.rejected = true;
            let interruption = Completion::interrupted(reason);
            if interruption != Completion::Incomplete {
                self.stop.get_or_insert(interruption);
            }
        }
    }

    /// A shim can send a filter beside e.g. an array-valued `content`. Only
    /// when the ordinary frame decoder failed, read the stop signals without
    /// depending on the types of text, reasoning or tool-call fields. Never
    /// recover an answer from a frame we could not read.
    fn recover(&mut self, choices: &str) {
        #[derive(Deserialize)]
        struct Choice<'a> {
            #[serde(borrow)]
            index: Option<&'a RawValue>,
            #[serde(borrow)]
            finish_reason: Option<&'a RawValue>,
            #[serde(borrow)]
            delta: Option<&'a RawValue>,
            #[serde(borrow)]
            message: Option<&'a RawValue>,
        }
        #[derive(Deserialize)]
        struct Signals<'a> {
            #[serde(borrow)]
            tool_calls: Option<&'a RawValue>,
            #[serde(borrow)]
            refusal: Option<&'a RawValue>,
        }
        let Ok(choices) = serde_json::from_str::<Vec<&RawValue>>(choices) else {
            return;
        };
        self.rejected |= choices.len() > 1;
        for raw in choices {
            let Ok(choice) = serde_json::from_str::<Choice>(raw.get()) else {
                continue;
            };
            self.observe_index(choice.index);
            if let Some(reason) = choice.finish_reason {
                match serde_json::from_str::<String>(reason.get()) {
                    Ok(reason) => self.check_reason(&reason),
                    Err(_) => self.rejected = true,
                }
            }
            for part in [choice.delta, choice.message].into_iter().flatten() {
                if let Ok(signal) = serde_json::from_str::<Signals>(part.get()) {
                    let has_tools = signal.tool_calls.is_some_and(|calls| {
                        serde_json::from_str::<Vec<&RawValue>>(calls.get())
                            .is_ok_and(|items| !items.is_empty())
                    });
                    self.check_part(signal.refusal, has_tools);
                }
            }
        }
    }
}
