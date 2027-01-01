//! The `send_message_to_user_async` tool (`docs/llm/persistent-mode.md`
//! *Telling the user*): how a turn in persistent mode says what needs the
//! user, an answer or a question, and works on. A reply with no call beside it
//! ends the turn.
//!
//! Built from [`super::sleep`], and offered as that is: to the main
//! conversation alone, and only while the mode is on.

use serde::Deserialize;
use serde_json::{Value, json};

use super::exec::ToolProgress;
use super::tools::{ToolCallRequest, ToolOutcome, function_spec, parse_args};
use crate::steer::SteerQueue;

/// The tool's wire name, codex's: the one a ChatGPT model's own instructions
/// have it use.
pub const SEND_MESSAGE_TOOL_NAME: &str = "send_message_to_user_async";

/// The name its cell shows until the message is sent, and a hook's matcher
/// goes by.
pub const SEND_MESSAGE_TOOL_DISPLAY: &str = "SendUserMessage";

/// The tool as the model is offered it.
#[must_use]
pub fn send_message_spec() -> Value {
    function_spec(
        SEND_MESSAGE_TOOL_NAME,
        "Send the user a message that needs their attention, and go on working: it \
         doesn't end your turn or wait, and a reply comes as a new user message. Use \
         it for the answer to something they asked, a question of your own, a \
         blocker, or a result that changes the plan. Routine progress goes in text \
         beside a tool call.",
        json!({
            "type": "object",
            "properties": {
                "message": {
                    "type": "string",
                    "description": "The message, in Markdown, with any question in bold."
                }
            },
            "required": ["message"],
            "additionalProperties": false
        }),
    )
}

#[derive(Debug, Deserialize)]
struct SendMessageArgs {
    #[serde(default)]
    message: Option<String>,
}

/// What a call with nothing to say is told.
const NO_MESSAGE: &str = "send_message_to_user_async needs `message`: what to tell the user";

/// What the model reads of a message that was sent: codex's answer.
pub const SENT: &str = r#"{"accepted":true}"#;

/// How the same begins where the user had written something before they could
/// read it. That is the next thing the model reads, and would pass for the
/// reply.
const CROSSED: &str = r#"{"accepted":true,"note":"The user wrote the "#;

/// What the model reads of a message that reached the user when they had
/// written `earlier` of theirs.
fn read_of(earlier: usize) -> String {
    match earlier {
        0 => SENT.to_string(),
        1 => format!(r#"{CROSSED}message that follows before they saw this one."}}"#),
        _ => format!(r#"{CROSSED}{earlier} messages that follow before they saw this one."}}"#),
    }
}

/// How many messages the user had written before one reached them, by what the
/// model `read` of sending it, which a hook's words can follow.
pub(super) fn written_first(read: &str) -> usize {
    let Some(note) = read.strip_prefix(CROSSED) else {
        return 0;
    };
    let count = note.split_once(' ').map(|(count, _)| count.parse());
    count.and_then(Result::ok).unwrap_or(1)
}

/// The message the call with these `arguments` sends, if it says anything.
fn message(arguments: &str) -> Option<String> {
    let message = parse_args::<SendMessageArgs>(arguments).ok()?.message?;
    let message = message.trim();
    (!message.is_empty()).then(|| message.to_string())
}

/// The first line of the message a call sends, for its cell's header.
pub(super) fn summary(arguments: &str) -> Option<String> {
    message(arguments)?.lines().next().map(str::to_string)
}

/// Run one call. Its cell is the message itself, drawn as the reply it is
/// (`ToolCall::sent_message`) from the moment `on_output` has it, and `steer`
/// is the turn's own queue, where whatever the user wrote first is waiting.
#[must_use]
pub fn run_send_message(
    steer: &SteerQueue,
    call: &ToolCallRequest,
    on_output: &mut dyn FnMut(ToolProgress<'_>),
) -> ToolOutcome {
    let Some(message) = message(&call.arguments) else {
        return ToolOutcome::error(NO_MESSAGE);
    };
    // They can read it from here on, whatever a `PostToolUse` hook has to do
    // before the call settles.
    on_output(ToolProgress::Screen {
        settled: &message,
        live: "",
    });
    let read = read_of(steer.len());
    ToolOutcome::ok(message).with_context(read)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::context::wire_tool_name;
    use crate::llm::tools::{display_name, summarize_call};
    use crate::stream::CancelToken;

    fn send(steer: &SteerQueue, arguments: &Value) -> ToolOutcome {
        shown(steer, arguments).0
    }

    /// [`send`], with what its cell shows while the call still runs.
    fn shown(steer: &SteerQueue, arguments: &Value) -> (ToolOutcome, Vec<String>) {
        let call = ToolCallRequest {
            id: "m1".into(),
            name: SEND_MESSAGE_TOOL_NAME.into(),
            arguments: arguments.to_string(),
        };
        let mut screens = Vec::new();
        let outcome = run_send_message(steer, &call, &mut |progress| {
            if let ToolProgress::Screen { settled, live } = progress {
                screens.push(format!("{settled}{live}"));
            }
        });
        (outcome, screens)
    }

    #[test]
    fn a_message_is_shown_as_it_was_written_and_the_model_hears_it_was_sent() {
        let written = json!({"message": "\n**Publish to production?**\n\nAll green.\n"});
        let sent = send(&SteerQueue::new(), &written);
        assert!(sent.ok, "{}", sent.output);
        assert_eq!(sent.output, "**Publish to production?**\n\nAll green.");
        // codex's answer, word for word: what the model was trained on.
        assert_eq!(sent.context.as_deref(), Some(r#"{"accepted":true}"#));
        assert_eq!(written_first(sent.context.as_deref().unwrap()), 0);
    }

    #[test]
    fn a_message_is_in_front_of_the_user_before_a_hook_hears_of_it() {
        // `PostToolUse` runs before the call settles, and can take minutes
        // (docs/extensions/hooks.md). What they write meanwhile is counted as
        // written under the message, so it has to be there to read.
        let queue = SteerQueue::new();
        let (sent, screens) = shown(&queue, &json!({"message": "Publish?\n\nAll green."}));
        assert_eq!(screens, [sent.output.as_str()]);
        let (_, screens) = shown(&queue, &json!({"message": " "}));
        assert!(screens.is_empty(), "{screens:?}");
    }

    #[test]
    fn a_message_the_user_wrote_first_is_said_to_come_before_it() {
        // "go on", about something else, was on its way when this question
        // reached them. The model reads the two in the order it took them, and
        // would take the one for the answer to the other.
        let queue = SteerQueue::new();
        queue.push("yes, go on");
        let sent = send(&queue, &json!({"message": "Publish?"}));
        assert_eq!(sent.output, "Publish?", "the user reads the same");
        let note = |sent: &ToolOutcome| {
            let read = sent.context.as_deref().expect("what the model reads");
            let read: Value = serde_json::from_str(read).expect("json");
            assert_eq!(read["accepted"], true);
            read["note"].as_str().expect("why it says more").to_string()
        };
        assert_eq!(
            note(&sent),
            "The user wrote the message that follows before they saw this one."
        );
        assert!(!queue.is_empty(), "the turn has yet to read it");
        // Which of them can be the reply takes knowing how many can't.
        queue.push("and hurry");
        let twice = send(&queue, &json!({"message": "Publish?"}));
        assert_eq!(
            note(&twice),
            "The user wrote the 2 messages that follow before they saw this one."
        );
        for (sent, earlier) in [(sent, 1), (twice, 2)] {
            let read = sent.context.unwrap();
            assert_eq!(written_first(&read), earlier, "{read}");
            // A hook's words go behind the tool's own.
            let hooked = format!("{read}\n\nThe user is away.");
            assert_eq!(written_first(&hooked), earlier, "{hooked}");
        }
        for hooked in [
            "{\"accepted\":true}\n\n{\"note\":\"The user wrote the message\"}",
            "",
        ] {
            assert_eq!(written_first(hooked), 0, "{hooked}");
        }
    }

    #[test]
    fn an_edit_of_the_goal_answers_nothing_it_could_be_taken_for() {
        let queue = SteerQueue::new();
        let _turn = queue.goal_turn(&CancelToken::new());
        queue.steer_goal(Some("Ship by Friday".into()));
        let sent = send(&queue, &json!({"message": "Publish?"}));
        assert_eq!(written_first(sent.context.as_deref().expect("sent")), 0);
    }

    #[test]
    fn a_message_that_says_nothing_is_refused() {
        for nothing in [
            json!({}),
            json!({"message": " \n"}),
            json!({"message": null}),
            json!({"text": "Publish?"}),
        ] {
            let sent = send(&SteerQueue::new(), &nothing);
            assert!(!sent.ok, "{nothing}");
            assert!(sent.output.contains("message"), "{}", sent.output);
            assert_eq!(sent.context, None);
        }
    }

    #[test]
    fn a_call_goes_by_one_name_on_screen_and_by_its_own_on_the_wire() {
        let shown = display_name(SEND_MESSAGE_TOOL_NAME);
        assert_eq!(shown, SEND_MESSAGE_TOOL_DISPLAY);
        assert_eq!(wire_tool_name(&shown), SEND_MESSAGE_TOOL_NAME);
        // Its header, while the message waits to be sent, is one line.
        let written = json!({"message": "\n**Publish?**\n\nAll green."}).to_string();
        assert_eq!(
            summarize_call(SEND_MESSAGE_TOOL_NAME, &written),
            "**Publish?**"
        );
    }

    #[test]
    fn the_model_is_told_how_it_differs_from_a_reply() {
        let spec = send_message_spec();
        let function = &spec["function"];
        assert_eq!(function["name"], SEND_MESSAGE_TOOL_NAME);
        assert_eq!(function["parameters"]["required"], json!(["message"]));
        let said = function["description"].as_str().expect("a description");
        for point in ["end your turn", "new user message", "progress"] {
            assert!(said.contains(point), "{point:?} is missing from {said}");
        }
    }
}
