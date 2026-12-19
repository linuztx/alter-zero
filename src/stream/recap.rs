//! One-shot requests for conversation recaps (docs/slash-commands/recap.md).
//! Like the thread title, a recap runs separately from a conversation turn.

use std::fmt;
use std::time::Duration;

/// Allow a slow model the normal provider timeout. Unlike the transport's
/// per-operation timeout, this bounds the entire request, including retries.
pub const RECAP_TIMEOUT: Duration = crate::llm::openai::NET_OP_TIMEOUT;

/// A bounded excerpt and the retry policy to use on the worker.
pub struct RecapRequest {
    pub history: String,
    pub automatic: bool,
}

/// The one answer on a request's dedicated channel.
pub type RecapResult = Result<crate::recap::Recap, RecapError>;

/// Only safe, actionable details cross into the UI. A provider's raw
/// response or transport error can include credentials or conversation text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecapError {
    InvalidReply,
    Incomplete,
    OutputLimit,
    ContextLimit,
    ContentFilter,
    Refused,
    TooLarge,
    ReasoningTooLarge,
    ToolCall,
    Http(u16),
    Network,
    Unreachable,
    TimedOut,
    Unavailable,
    WorkerStopped,
    Cancelled,
}

impl RecapError {
    /// A delayed retry can recover from a transient service failure or a
    /// bad sample. Permanent configuration and policy errors need user input.
    #[must_use]
    pub fn retry_automatic(self) -> bool {
        match self {
            Self::Http(status) => crate::llm::retry::is_retryable_status(status),
            Self::Network
            | Self::Unreachable
            | Self::TimedOut
            | Self::InvalidReply
            | Self::Incomplete
            | Self::WorkerStopped => true,
            Self::Cancelled
            | Self::Unavailable
            | Self::TooLarge
            | Self::ReasoningTooLarge
            | Self::ToolCall
            | Self::OutputLimit
            | Self::ContextLimit
            | Self::ContentFilter
            | Self::Refused => false,
        }
    }
}

impl fmt::Display for RecapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = match self {
            Self::Http(status) => {
                let hint = match status {
                    401 | 403 => "check access with /login",
                    429 => "wait and try /recap again",
                    _ if self.retry_automatic() => "try /recap again",
                    _ => "check the provider and recap model",
                };
                return write!(f, "HTTP {status} — {hint}");
            }
            Self::TimedOut => {
                return write!(
                    f,
                    "timed out after {} seconds — try /recap again",
                    RECAP_TIMEOUT.as_secs()
                );
            }
            Self::Unavailable => return f.write_str("no model available — check /model"),
            Self::TooLarge => return f.write_str("reply too long — try another model"),
            Self::ReasoningTooLarge => {
                return f.write_str("reasoning exceeded 128 KiB — try another model");
            }
            Self::OutputLimit => return f.write_str("output limit reached — try another model"),
            Self::ContextLimit => {
                return f.write_str("context limit reached — use a model with a larger context");
            }
            Self::ContentFilter => {
                return f.write_str("provider filtered the reply — check the provider policy");
            }
            Self::Refused => {
                return f.write_str("model declined the request — review the conversation");
            }
            Self::ToolCall => return f.write_str("unexpected tool call — try another model"),
            Self::Unreachable => return f.write_str("provider unreachable — check the connection"),
            Self::Network => "connection lost",
            Self::InvalidReply => "invalid model response",
            Self::Incomplete => "incomplete model response",
            Self::WorkerStopped => "worker stopped",
            Self::Cancelled => "request cancelled",
        };
        write!(f, "{reason} — try /recap again")
    }
}

#[cfg(test)]
mod tests {
    use super::RecapError::*;

    #[test]
    fn only_recoverable_failures_get_a_second_automatic_request() {
        for error in [
            Http(408),
            Http(429),
            Http(503),
            Network,
            Unreachable,
            TimedOut,
            InvalidReply,
            Incomplete,
            WorkerStopped,
        ] {
            assert!(error.retry_automatic(), "{error:?}");
        }
        for error in [
            Http(400),
            Http(401),
            Http(403),
            Http(404),
            Http(422),
            Http(501),
            Unavailable,
            Cancelled,
            ToolCall,
            TooLarge,
            ReasoningTooLarge,
            OutputLimit,
            ContextLimit,
            ContentFilter,
            Refused,
        ] {
            assert!(!error.retry_automatic(), "{error:?}");
        }
    }

    #[test]
    fn manual_recap_errors_name_the_problem_and_offer_a_relevant_action() {
        for (error, reason, action) in [
            (Http(401), "401", "/login"),
            (Http(404), "404", "model"),
            (Http(429), "429", "/recap"),
            (TimedOut, "120 seconds", "/recap"),
            (InvalidReply, "invalid model response", "/recap"),
            (TooLarge, "too long", "model"),
            (ReasoningTooLarge, "reasoning exceeded 128 KiB", "model"),
            (OutputLimit, "output limit reached", "model"),
            (ContextLimit, "context limit reached", "larger context"),
            (ContentFilter, "provider filtered the reply", "policy"),
            (Refused, "model declined the request", "review"),
            (WorkerStopped, "worker stopped", "/recap"),
        ] {
            let message = error.to_string();
            assert!(
                message.contains(reason) && message.contains(action),
                "{error:?} {message}"
            );
        }
    }
}
