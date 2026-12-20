//! The conversation recap's model request (docs/slash-commands/recap.md).
//! Like a thread title, it has its own client and silent retry policy.

pub(super) mod request;

use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::classifier::worth_retrying;
use super::openai::{Completion, Delta, Drained, OpenAiClient, StreamMode};
use super::{ChatMessage, LlmError, retry};
use crate::recap::{MAX_RESPONSE_BYTES, RECAP_SYSTEM_PROMPT, parse_recap};
use crate::stream::{CancelToken, RECAP_TIMEOUT, RecapError, RecapRequest, RecapResult};

/// Resolve the optional model only when a recap is requested. The worker
/// has no access to the main conversation's events or tool executor.
pub(super) fn spawn(
    client: &OpenAiClient,
    max_retries: u32,
    request: RecapRequest,
    tx: tokio::sync::oneshot::Sender<RecapResult>,
    cancel: CancelToken,
) -> Option<JoinHandle<()>> {
    let started = Instant::now();
    let model = std::env::var("ALTER_ZERO_RECAP_MODEL").ok();
    let client = client.for_recap(model.as_deref())?;
    Some(thread::spawn(move || {
        let messages = vec![
            ChatMessage::system(RECAP_SYSTEM_PROMPT.trim()),
            ChatMessage::user(request.history),
        ];
        let result = reach_recap(
            client,
            request.automatic,
            max_retries,
            &cancel,
            |client, on_delta| {
                client.stream_with_completion(
                    messages.clone(),
                    &cancel,
                    StreamMode::Recap,
                    on_delta,
                )
            },
            retry::sleep_cancellable,
            || started.elapsed(),
        );
        if !matches!(result, Err(RecapError::Cancelled)) {
            let _ = tx.send(result);
        }
    }))
}

/// A manual request can spend the session's retry budget. An automatic
/// one already has a single delayed retry in App. Both can recover once
/// from explicit schema refusal, without spending a transport retry.
/// The TUI cancels even a silent socket at this same absolute deadline.
fn reach_recap(
    mut client: OpenAiClient,
    automatic: bool,
    max_retries: u32,
    cancel: &CancelToken,
    mut send: impl FnMut(&OpenAiClient, &mut dyn FnMut(Delta)) -> super::Result<Drained>,
    mut sleep: impl FnMut(Duration, &CancelToken),
    elapsed: impl Fn() -> Duration,
) -> RecapResult {
    // The stream reader accumulates hidden reasoning alongside the answer.
    // Bound it separately so it cannot consume the answer's allowance.
    const MAX_REASONING_BYTES: usize = 128 * 1024;
    let mut retried = 0;
    loop {
        if cancel.is_cancelled() {
            return Err(RecapError::Cancelled);
        }
        if elapsed() >= RECAP_TIMEOUT {
            return Err(RecapError::TimedOut);
        }
        let mut bytes = 0;
        let mut reasoning_bytes = 0;
        let mut stopped = None;
        let result = send(&client, &mut |delta| {
            if stopped.is_some() {
                return;
            }
            bytes += delta.response.len();
            reasoning_bytes += delta.reasoning.len();
            if !delta.tool_calls.is_empty() {
                stopped = Some(RecapError::ToolCall);
            } else if bytes > MAX_RESPONSE_BYTES {
                stopped = Some(RecapError::TooLarge);
            } else if reasoning_bytes > MAX_REASONING_BYTES {
                stopped = Some(RecapError::ReasoningTooLarge);
            }
            if stopped.is_some() {
                cancel.cancel();
            }
        });
        // A local limit also trips the token to stop the transport. Keep
        // that reason distinct from a cancellation requested by the user.
        if let Some(error) = stopped {
            return Err(error);
        }
        if cancel.is_cancelled() {
            return Err(RecapError::Cancelled);
        }
        if elapsed() >= RECAP_TIMEOUT {
            return Err(RecapError::TimedOut);
        }
        let error = match result {
            Ok(reply) => return validate(reply),
            Err(error) => error,
        };
        if let LlmError::Api {
            status: status @ (0 | 400 | 422),
            body,
        } = &error
        {
            if *status != 0
                && let Some(stop) = http_stop(body)
            {
                check_completion(stop)?;
            }
            if client.local_context_overflow(body) {
                return Err(RecapError::ContextLimit);
            }
        }
        if bytes == 0 && client.retry_recap_without_schema(&error) {
            continue;
        }
        if automatic || retried >= max_retries || !worth_retrying(&error) {
            return Err(match error {
                LlmError::Http(_) => RecapError::Network,
                LlmError::Unreachable { .. } => RecapError::Unreachable,
                LlmError::Api { status: 0, .. } | LlmError::Decode(_) => RecapError::InvalidReply,
                LlmError::Api { status, .. } => RecapError::Http(status),
                LlmError::Cancelled => RecapError::Cancelled,
            });
        }
        retried += 1;
        let wait = retry::retry_backoff(retried);
        if wait >= RECAP_TIMEOUT.saturating_sub(elapsed()) {
            return Err(RecapError::TimedOut);
        }
        sleep(wait, cancel);
    }
}

/// HTTP errors and in-band failures can carry the same stop code.
/// Ignore the message shape and any echoed prompt.
pub(super) fn http_stop(body: &str) -> Option<Completion> {
    #[derive(serde::Deserialize)]
    struct Failure<'a> {
        #[serde(borrow)]
        error: Code<'a>,
    }
    #[derive(serde::Deserialize)]
    struct Code<'a> {
        code: &'a str,
    }
    let failure: Failure<'_> = serde_json::from_str(body).ok()?;
    Completion::api_code(failure.error.code)
}

fn check_completion(completion: Completion) -> Result<(), RecapError> {
    match completion {
        Completion::Confirmed => Ok(()),
        Completion::Incomplete => Err(RecapError::Incomplete),
        Completion::OutputCap => Err(RecapError::OutputLimit),
        Completion::ContextWindow => Err(RecapError::ContextLimit),
        Completion::ContentFilter => Err(RecapError::ContentFilter),
        Completion::Refused => Err(RecapError::Refused),
        Completion::ToolCall => Err(RecapError::ToolCall),
    }
}

fn validate(drained: Drained) -> RecapResult {
    let reply = drained.outcome;
    if !reply.tool_calls.is_empty() || reply.unfinished_call.is_some() {
        return Err(RecapError::ToolCall);
    }
    check_completion(drained.completion)?;
    if reply.text.response.len() > MAX_RESPONSE_BYTES {
        return Err(RecapError::TooLarge);
    }
    parse_recap(&reply.text.response).ok_or(RecapError::InvalidReply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::ModelConfig;
    use crate::llm::openai::StreamOutcome;
    use std::cell::Cell;

    fn client() -> OpenAiClient {
        OpenAiClient::new(ModelConfig::fallback())
            .for_recap(None)
            .unwrap()
    }

    fn good() -> Drained {
        let mut outcome = StreamOutcome::default();
        outcome.text.response = r#"{"summary":"Fixed login","next_action":null}"#.into();
        Drained {
            outcome,
            completion: Completion::Confirmed,
        }
    }

    fn api(status: u16) -> LlmError {
        LlmError::Api {
            status,
            body: "Private provider details".into(),
        }
    }

    #[test]
    fn a_manual_recap_retries_transient_failures_with_backoff() {
        let mut replies = [
            Err(api(429)),
            Err(LlmError::Http("reset".into())),
            Ok(good()),
        ]
        .into_iter();
        let mut waits = Vec::new();
        let result = reach_recap(
            client(),
            false,
            2,
            &CancelToken::new(),
            |_, _| replies.next().unwrap(),
            |delay, _| waits.push(delay),
            || Duration::ZERO,
        );
        assert_eq!(result.unwrap().summary, "Fixed login");
        assert_eq!(waits, [retry::retry_backoff(1), retry::retry_backoff(2)]);
    }

    #[test]
    fn reasoning_past_128_kib_stops_the_stream_immediately_without_retrying() {
        for automatic in [false, true] {
            let cancel = CancelToken::new();
            let result = reach_recap(
                client(),
                automatic,
                3,
                &cancel,
                |_, on_delta| {
                    for _ in 0..2 {
                        on_delta(Delta {
                            reasoning: "é".repeat(32 * 1024),
                            ..Delta::default()
                        });
                    }
                    assert!(!cancel.is_cancelled());
                    on_delta(Delta {
                        reasoning: "x".into(),
                        ..Delta::default()
                    });
                    assert!(cancel.is_cancelled());
                    // Another frame can share the cancelled transport chunk.
                    on_delta(Delta {
                        response: "x".repeat(MAX_RESPONSE_BYTES + 1),
                        ..Delta::default()
                    });
                    Err(LlmError::Cancelled)
                },
                |_, _| panic!("unexpected backoff"),
                || Duration::ZERO,
            );
            assert_eq!(result, Err(RecapError::ReasoningTooLarge));
        }
    }

    #[test]
    fn each_attempt_can_use_the_full_reasoning_budget_and_still_answer() {
        let mut replies = [Err(api(503)), Ok(good())].into_iter();
        let result = reach_recap(
            client(),
            false,
            1,
            &CancelToken::new(),
            |_, on_delta| {
                on_delta(Delta {
                    reasoning: "r".repeat(128 * 1024),
                    ..Delta::default()
                });
                let reply = replies.next().unwrap();
                if let Ok(answer) = &reply {
                    on_delta(Delta {
                        response: answer.outcome.text.response.clone(),
                        ..Delta::default()
                    });
                }
                reply
            },
            |_, _| {},
            || Duration::ZERO,
        );
        assert_eq!(result.unwrap().summary, "Fixed login");
    }

    #[test]
    fn automatic_recaps_leave_retries_to_the_app_and_manual_ones_obey_the_setting() {
        for (automatic, budget, requests) in [(true, 3, 1), (false, 0, 1), (false, 1, 2)] {
            let mut sent = 0;
            let result = reach_recap(
                client(),
                automatic,
                budget,
                &CancelToken::new(),
                |_, _| {
                    sent += 1;
                    Err(api(503))
                },
                |_, _| {},
                || Duration::ZERO,
            );
            assert_eq!(result, Err(RecapError::Http(503)));
            assert_eq!(sent, requests);
        }
    }

    #[test]
    fn explicit_schema_refusal_allows_one_fallback_even_without_transport_retries() {
        for automatic in [false, true] {
            let mut sent = 0;
            let result = reach_recap(
                client(),
                automatic,
                0,
                &CancelToken::new(),
                |_, _| {
                    sent += 1;
                    assert!(sent <= 2);
                    Err(LlmError::Api {
                        status: 400,
                        body: "Unsupported response_format".into(),
                    })
                },
                |_, _| panic!("no transport backoff for an unsupported schema"),
                || Duration::ZERO,
            );
            assert_eq!(result, Err(RecapError::Http(400)));
            assert_eq!(sent, 2);
        }
    }

    #[test]
    fn a_schema_error_after_visible_output_never_replays_the_request() {
        let mut sent = 0;
        let result = reach_recap(
            client(),
            false,
            0,
            &CancelToken::new(),
            |_, on_delta| {
                sent += 1;
                on_delta(Delta {
                    response: "Partial reply".into(),
                    ..Delta::default()
                });
                Err(LlmError::Api {
                    status: 400,
                    body: "Unsupported response_format".into(),
                })
            },
            |_, _| panic!("unexpected backoff"),
            || Duration::ZERO,
        );
        assert_eq!(result, Err(RecapError::Http(400)));
        assert_eq!(sent, 1);
    }

    #[test]
    fn an_invalid_reply_is_not_a_schema_refusal() {
        let mut sent = 0;
        let result = reach_recap(
            client(),
            false,
            3,
            &CancelToken::new(),
            |_, _| {
                sent += 1;
                Ok(Drained {
                    outcome: StreamOutcome::default(),
                    completion: Completion::Confirmed,
                })
            },
            |_, _| panic!("unexpected backoff"),
            || Duration::ZERO,
        );
        assert_eq!(result, Err(RecapError::InvalidReply));
        assert_eq!(sent, 1);
    }

    #[test]
    fn explicit_http_limits_precede_schema_fallback_without_reading_echoed_input() {
        for (status, body, expected) in [
            (
                400,
                r#"{"error":{"code":"context_length_exceeded","message":"Unsupported response_format"}}"#,
                RecapError::ContextLimit,
            ),
            (
                422,
                r#"{"error":{"code":"content_policy_violation"}}"#,
                RecapError::ContentFilter,
            ),
            (
                400,
                r#"{"error":{"message":"context_length_exceeded","request":{"code":"content_filter"}}}"#,
                RecapError::Http(400),
            ),
            (
                401,
                r#"{"error":{"code":"content_filter"}}"#,
                RecapError::Http(401),
            ),
        ] {
            let mut sent = 0;
            let result = reach_recap(
                client(),
                false,
                3,
                &CancelToken::new(),
                |_, _| {
                    sent += 1;
                    Err(LlmError::Api {
                        status,
                        body: body.into(),
                    })
                },
                |_, _| panic!("unexpected backoff"),
                || Duration::ZERO,
            );
            assert_eq!(result, Err(expected));
            assert_eq!(sent, 1);
        }
    }

    #[test]
    fn permanent_failures_are_redacted_and_do_not_retry() {
        let offline = LlmError::Unreachable {
            host: "private".into(),
            message: "private".into(),
        };
        for (error, expected) in [
            (api(401), RecapError::Http(401)),
            (offline, RecapError::Unreachable),
            (LlmError::Decode("private".into()), RecapError::InvalidReply),
            (LlmError::Cancelled, RecapError::Cancelled),
        ] {
            let mut error = Some(error);
            let result = reach_recap(
                client(),
                false,
                3,
                &CancelToken::new(),
                |_, _| Err(error.take().unwrap()),
                |_, _| panic!("unexpected backoff"),
                || Duration::ZERO,
            );
            assert_eq!(result, Err(expected));
        }
    }

    #[test]
    fn a_cancel_or_elapsed_deadline_during_backoff_prevents_another_request() {
        for cancel in [false, true] {
            let elapsed = Cell::new(Duration::ZERO);
            let mut sent = 0;
            let result = reach_recap(
                client(),
                false,
                3,
                &CancelToken::new(),
                |_, _| {
                    sent += 1;
                    Err(api(429))
                },
                |_, token| {
                    if cancel {
                        token.cancel();
                    } else {
                        elapsed.set(RECAP_TIMEOUT);
                    }
                },
                || elapsed.get(),
            );
            assert_eq!(sent, 1);
            assert_eq!(
                result,
                Err(if cancel {
                    RecapError::Cancelled
                } else {
                    RecapError::TimedOut
                })
            );
        }
    }

    #[test]
    fn a_manual_or_automatic_recap_can_take_almost_three_minutes() {
        for automatic in [false, true] {
            let elapsed = Cell::new(Duration::ZERO);
            let result = reach_recap(
                client(),
                automatic,
                0,
                &CancelToken::new(),
                |_, _| {
                    elapsed.set(Duration::from_secs(179));
                    Ok(good())
                },
                |_, _| panic!("no retry needed"),
                || elapsed.get(),
            );
            assert_eq!(result.unwrap().summary, "Fixed login");
        }
    }

    #[test]
    fn late_answers_and_backoffs_beyond_the_deadline_are_rejected() {
        for success in [false, true] {
            let elapsed = Cell::new(Duration::ZERO);
            let result = reach_recap(
                client(),
                false,
                3,
                &CancelToken::new(),
                |_, _| {
                    if success {
                        elapsed.set(Duration::from_secs(180));
                        Ok(good())
                    } else {
                        elapsed.set(RECAP_TIMEOUT - Duration::from_millis(1));
                        Err(api(503))
                    }
                },
                |_, _| panic!("no time left to retry"),
                || elapsed.get(),
            );
            assert_eq!(result, Err(RecapError::TimedOut));
        }
    }
}
