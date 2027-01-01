//! The prompt suggestion (`docs/input/prompt-suggestion.md`): the message the
//! user is likely to send next, written by the model once a turn is over and
//! shown dim in the empty input box until Tab takes it.
//!
//! This is the pure half: what one request carries ([`SuggestionRequest`] —
//! the end of the conversation as a recap tells it, cut to
//! [`SUGGESTION_PROMPT_MAX_BYTES`]) and the user message it renders, the
//! system prompt it is asked under, and how an answer is read
//! ([`parse_suggestion`]). The model call is `llm::prompt_suggestion`; the
//! round, the epoch and what the box shows live on `App`; the boundary asks
//! and applies.

use serde::{Deserialize, Deserializer};

use crate::app::HistoryItem;
use crate::goal::Goal;
use crate::recap::{Conversation, Exchange, FRAME_ROOM, says_something, spells_null};
use crate::stream::TokenUsage;
use crate::thread_title::{json_objects, peel, plain_line};

/// The system prompt every suggestion is asked under — authored in
/// [`prompts/prompt_suggestion.md`](../../prompts/prompt_suggestion.md), the
/// maintainable-markdown seam every prompt uses. It asks for the answer as
/// one JSON object ([`parse_suggestion`]).
pub const PROMPT_SUGGESTION_SYSTEM_PROMPT: &str = include_str!("../prompts/prompt_suggestion.md");

/// The most bytes one request may send, its system prompt included: about
/// three thousand tokens. One follows every turn, so it carries far less than
/// a recap does.
pub const SUGGESTION_PROMPT_MAX_BYTES: usize = 12 * 1024;

/// How many of the newest exchanges one request carries. What comes next
/// hangs on the last of them; the others say what the work is and how its
/// user writes.
pub const SUGGESTION_WINDOW: usize = 6;

/// The character cap on a suggestion. The prompt asks for a dozen words, and
/// a longer answer is turned down rather than cut: half a message is not one
/// to send.
pub const SUGGESTION_MAX_CHARS: usize = 200;

/// What is left for the texts themselves, counted as they are sent — escaped.
const TEXT_ROOM: usize =
    SUGGESTION_PROMPT_MAX_BYTES - FRAME_ROOM - PROMPT_SUGGESTION_SYSTEM_PROMPT.len();

/// One request for a suggestion: the round it was asked in and the
/// conversation's newest exchanges, oldest first, already cut to what one
/// request carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionRequest {
    round: u64,
    conversation: Conversation,
}

/// The answer to one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionAnswer {
    /// The round of the request it answers ([`SuggestionRequest::round`]).
    pub round: u64,
    /// The message suggested, already read ([`parse_suggestion`]), or
    /// `None` when the request failed or nothing obvious comes next.
    pub suggestion: Option<String>,
    /// What it was billed, where the provider said.
    pub usage: Option<TokenUsage>,
}

impl SuggestionRequest {
    /// The request for a conversation asked in `round`, or `None` when the
    /// user has said nothing in it yet. It carries the newest
    /// [`SUGGESTION_WINDOW`] exchanges and `goal`, the conversation's if it
    /// has one.
    #[must_use]
    pub fn new(round: u64, history: &[HistoryItem], goal: Option<&Goal>) -> Option<Self> {
        Some(Self {
            round,
            conversation: Conversation::new(history, goal, SUGGESTION_WINDOW, TEXT_ROOM)?,
        })
    }

    /// Name the conversation, where the request leaves its beginning out
    /// (`Conversation::titled`).
    #[must_use]
    pub fn titled(mut self, title: Option<&str>) -> Self {
        self.conversation = self.conversation.titled(title);
        self
    }

    /// The round this request was asked in — what its answer carries back.
    #[must_use]
    pub const fn round(&self) -> u64 {
        self.round
    }

    /// The exchanges the request carries, oldest first — never empty.
    #[must_use]
    pub fn exchanges(&self) -> &[Exchange] {
        self.conversation.exchanges()
    }

    /// The request's user message (`Conversation::prompt`).
    #[must_use]
    pub fn prompt(&self) -> String {
        self.conversation.prompt()
    }
}

/// The answer's contract, `{"suggestion": "…"}` with `null` for none. The key
/// has to be there: an object without it is something else a model printed.
#[derive(Deserialize)]
struct WireSuggestion {
    #[serde(deserialize_with = "said_or_null")]
    suggestion: Option<String>,
}

fn said_or_null<'de, D: Deserializer<'de>>(value: D) -> Result<Option<String>, D::Error> {
    Option::deserialize(value)
}

/// Read a suggestion out of a model's reply: the last object in the answer's
/// form, past a code fence, a thought or a form the prompt shows, cleaned to
/// one plain line out of any quotes around it. `None` when that one says there
/// is none, when no object has the form — a refusal must never be put in the
/// user's mouth — and for what is no message to send: a `/` or `!` command,
/// which the input box would take as one, and an answer past
/// [`SUGGESTION_MAX_CHARS`].
#[must_use]
pub fn parse_suggestion(reply: &str) -> Option<String> {
    let said = json_objects::<WireSuggestion>(reply).last()?.suggestion?;
    let text = peel(&plain_line(&said));
    let sendable = says_something(&text)
        && !spells_null(&text)
        && !text.starts_with(['/', '!'])
        && text.chars().count() <= SUGGESTION_MAX_CHARS;
    sendable.then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Message, Role};

    fn message(role: Role, text: &str) -> HistoryItem {
        HistoryItem::Message(Message {
            role,
            text: text.to_string(),
            timestamp: String::new(),
            images: Vec::new(),
            queued: false,
            answering: Vec::new(),
        })
    }

    /// A conversation of `(asked, answered)` pairs, as the history has it.
    fn conversation(exchanges: &[(&str, &str)]) -> Vec<HistoryItem> {
        exchanges
            .iter()
            .flat_map(|(asked, answered)| {
                [
                    message(Role::User, asked),
                    message(Role::Assistant, answered),
                ]
            })
            .collect()
    }

    fn request(exchanges: &[(&str, &str)]) -> SuggestionRequest {
        SuggestionRequest::new(7, &conversation(exchanges), None).expect("a request")
    }

    // ===== the request =====

    #[test]
    fn a_request_carries_the_newest_exchanges_as_a_recap_tells_them() {
        let said: Vec<(String, String)> = (1..=9)
            .map(|n| (format!("ask {n}"), format!("answer {n}")))
            .collect();
        let pairs: Vec<(&str, &str)> = said
            .iter()
            .map(|(asked, answered)| (asked.as_str(), answered.as_str()))
            .collect();
        let request = request(&pairs).titled(Some("Nine questions"));
        assert_eq!(request.round(), 7);
        assert_eq!(request.exchanges().len(), SUGGESTION_WINDOW);
        assert_eq!(request.exchanges()[0].asked, "ask 4");
        assert_eq!(request.exchanges()[5].answered, "answer 9");
        let prompt = request.prompt();
        assert!(
            prompt
                .contains("[Earlier exchanges left out. The conversation's title: Nine questions]"),
            "{prompt}"
        );
        assert!(
            prompt.contains("<user>\nask 9\n</user>\n<agent>\nanswer 9\n</agent>\n"),
            "{prompt}"
        );
        assert!(
            prompt.ends_with(crate::recap::ANSWER_REMINDER),
            "the shape is what the model reads last: {prompt}"
        );
    }

    #[test]
    fn a_conversation_with_nothing_said_asks_for_no_suggestion() {
        assert_eq!(SuggestionRequest::new(1, &[], None), None);
        let notice = [message(Role::System, "Theme: dark")];
        assert_eq!(SuggestionRequest::new(1, &notice, None), None);
    }

    #[test]
    fn a_request_stays_inside_its_budget_whatever_was_said() {
        // One goes out after every turn, so a pasted log costs what a line
        // does; and the short texts beside it stay whole.
        let log = "<warn> & more\n".repeat(20_000);
        let request = request(&[
            ("fix the build", "Which target?"),
            (&log, &log),
            ("the linux one", "Fixed. Shall I run the tests?"),
        ]);
        let sent = request.prompt().len() + PROMPT_SUGGESTION_SYSTEM_PROMPT.len();
        assert!(sent <= SUGGESTION_PROMPT_MAX_BYTES, "{sent}");
        assert!(sent > SUGGESTION_PROMPT_MAX_BYTES / 2, "{sent}");
        assert_eq!(
            request.exchanges()[2].answered,
            "Fixed. Shall I run the tests?"
        );
    }

    #[test]
    fn the_prompt_is_short_and_names_the_app_and_the_answers_shape() {
        // It rides in a request after every turn.
        let prompt = PROMPT_SUGGESTION_SYSTEM_PROMPT;
        assert!(prompt.len() < 1536, "{} bytes", prompt.len());
        assert!(prompt.contains(crate::APP_NAME), "{prompt}");
        assert!(prompt.contains(r#"{"suggestion": null}"#), "{prompt}");
        assert!(
            prompt.contains("their goal"),
            "a request carries it: {prompt}"
        );
        assert!(
            prompt.contains("`<questions>`"),
            "and what the agent asked: {prompt}"
        );
    }

    // ===== the answer =====

    #[test]
    fn a_suggestion_is_read_past_what_a_model_puts_around_it() {
        for reply in [
            r#"{"suggestion": "run the tests"}"#,
            "```json\n{\"suggestion\": \"run the tests\"}\n```",
            "They want it checked.\n{\"suggestion\": \"  run\\nthe   tests \"}",
            // A form a model thought aloud first is not the answer.
            r#"{"suggestion": "…"} or {"suggestion": null}: {"suggestion": "run the tests"}"#,
            r#"{"suggestion": "run the tests"} {"note": "done"}"#,
        ] {
            assert_eq!(
                parse_suggestion(reply).as_deref(),
                Some("run the tests"),
                "{reply}"
            );
        }
    }

    #[test]
    fn a_suggestion_with_quotes_left_bare_in_it_is_read() {
        // No JSON, and models write it all the same as soon as they name a
        // string.
        for (reply, said) in [
            (
                r#"{"suggestion": "rename "getUser" to "fetchUser""}"#,
                r#"rename "getUser" to "fetchUser""#,
            ),
            (
                r#"{"suggestion": ""dry run" first, then "for real", please"}"#,
                r#""dry run" first, then "for real", please"#,
            ),
            // One that is escaped as it should be stays as it is.
            (
                r#"{"suggestion": "add \"dry run\" to "prune""}"#,
                r#"add "dry run" to "prune""#,
            ),
        ] {
            assert_eq!(parse_suggestion(reply).as_deref(), Some(said), "{reply}");
        }
        // Where the text ends can't be told, or it was cut: none is guessed.
        for reply in [
            r#"{"suggestion": "say "yes", "no" or nothing"}"#,
            r#"{"suggestion": "rename "getUser" to"#,
        ] {
            assert_eq!(parse_suggestion(reply), None, "{reply}");
        }
    }

    #[test]
    fn a_reply_that_suggests_nothing_is_no_suggestion() {
        for reply in [
            r#"{"suggestion": null}"#,
            // The last word is the answer, and here it is none.
            r#"{"suggestion": "run the tests"} no: {"suggestion": null}"#,
            r#"{"suggestion": ""}"#,
            r#"{"suggestion": "…"}"#,
            r#"{"suggestion": "null"}"#,
            r#"{"suggestion": "None."}"#,
            r#"{"suggestion": ["run the tests"]}"#,
            r#"{"title": "Run the tests"}"#,
            "run the tests",
            "I cannot help with that.",
            "",
        ] {
            assert_eq!(parse_suggestion(reply), None, "{reply}");
        }
    }

    #[test]
    fn a_suggestion_comes_out_of_the_quotes_a_model_puts_around_it() {
        let read =
            |text: &str| parse_suggestion(&serde_json::json!({ "suggestion": text }).to_string());
        for quoted in [
            "\"run the tests\"",
            "“run the tests”",
            "'run the tests'",
            "`run the tests`",
            "**run the tests**",
        ] {
            assert_eq!(read(quoted).as_deref(), Some("run the tests"), "{quoted}");
        }
        // An apostrophe or a quote inside one that is around it ends nothing.
        for (quoted, bare) in [
            ("'say why it's slow'", "say why it's slow"),
            (
                "\"add \"dry run\" to the pruner\"",
                "add \"dry run\" to the pruner",
            ),
        ] {
            assert_eq!(read(quoted).as_deref(), Some(bare));
        }
        // Marks the message itself has at its ends are not around it.
        for own in [
            "`getUser` or `fetchUser`",
            "\"yes\" and not \"no\"",
            "**docs** first, then **tests**",
            "rename it to `fetchUser`",
        ] {
            assert_eq!(read(own).as_deref(), Some(own));
        }
        // What was quoted is held to the same as what was not.
        assert_eq!(read("`/compact`"), None);
        assert_eq!(read("\"null\""), None);
    }

    #[test]
    fn a_suggestion_is_never_a_command() {
        // Tab puts it in the box as typed, where a `/` opens the palette and
        // a `!` is the user's own shell.
        for command in ["/compact", "!cargo test", " ! ls"] {
            let reply = serde_json::json!({ "suggestion": command }).to_string();
            assert_eq!(parse_suggestion(&reply), None, "{command}");
        }
        let reply = r#"{"suggestion": "why does src/main.rs panic?"}"#;
        assert!(parse_suggestion(reply).is_some());
    }

    #[test]
    fn a_suggestion_too_long_to_be_one_is_turned_down_whole() {
        // Cut, it would be a message nobody meant to send.
        let of = |chars: usize| {
            let text = "a".repeat(chars);
            parse_suggestion(&serde_json::json!({ "suggestion": text }).to_string())
        };
        assert!(of(SUGGESTION_MAX_CHARS).is_some());
        assert_eq!(of(SUGGESTION_MAX_CHARS + 1), None);
    }
}
