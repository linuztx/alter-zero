//! Conversation recaps (docs/slash-commands/recap.md). Like a thread title,
//! a recap uses a separate request with a small window of conversation.
//! Its answer is a local notice in the same form as a goal summary.

use crate::app::{HistoryItem, Role};
use serde::Deserialize;

/// Instructions for the tools-free request. The user message is [`recap_history`].
pub const RECAP_SYSTEM_PROMPT: &str = include_str!("../prompts/recap.md");
/// Limit the reply before parsing it, including any JSON escaping.
pub const MAX_RESPONSE_BYTES: usize = 8 * 1024;

/// The notice heading.
pub const RECAP_LABEL: &str = "Recap";
/// Prefix of the notice's optional final line.
pub const NEXT_LABEL: &str = "Next: ";

/// A short catch-up and any agreed next step, for display only.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recap {
    pub summary: String,
    // A missing key is malformed. Only explicit null means no action.
    #[serde(deserialize_with = "Option::deserialize")]
    pub next_action: Option<String>,
}

impl Recap {
    /// The heading and detail of a [`Role::Local`] message.
    #[must_use]
    pub fn notice(&self) -> String {
        let mut text = format!("{RECAP_LABEL}\n{}", self.summary);
        if let Some(action) = &self.next_action {
            text.push('\n');
            text.push_str(NEXT_LABEL);
            text.push_str(action);
        }
        text
    }
}

/// Accept a single JSON object with both fields. Count Unicode characters
/// after trimming, so a non-ASCII answer gets the same space as an ASCII one.
#[must_use]
pub fn parse_recap(text: &str) -> Option<Recap> {
    // Serde also accepts a struct as a positional array.
    if text.len() > MAX_RESPONSE_BYTES || !text.trim_start().starts_with('{') {
        return None;
    }
    let mut recap: Recap = serde_json::from_str(text).ok()?;
    recap.summary = clean(recap.summary, 700)?;
    if recap.summary.is_empty() {
        return None;
    }
    if let Some(action) = recap.next_action {
        let action = clean(action, 200)?;
        recap.next_action = (!action.is_empty()).then_some(action);
    }
    Some(recap)
}

fn clean(mut text: String, limit: usize) -> Option<String> {
    if text.trim().chars().count() > limit {
        return None;
    }
    // Keep paragraph breaks and emoji joiners, strip terminal and bidi controls.
    text.retain(|ch| {
        (!ch.is_control() || ch == '\n' || ch == '\t')
            && !matches!(
                ch,
                '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
            )
    });
    Some(text.trim().to_owned())
}

const HISTORY_BYTES: usize = 32 * 1024 - RECAP_SYSTEM_PROMPT.len();
const EXCHANGES: usize = 8;
// The offline demo reads the same labelled conversation as a real model.
pub(crate) const USER: &str = "User: ";
pub(crate) const PENDING: &str = "Pending user request: ";
pub(crate) const ASSISTANT: &str = "Assistant: ";
pub(crate) const GAP: &str = "\n\n";
const OMITTED: &str = "[Earlier exchanges omitted]\n\n";
const EXCERPT: &str = "\n[... excerpted ...]\n";

/// Recent visible exchanges in chronological order, or no request if the
/// user hasn't said anything. The prompt, labels and excerpts together fit
/// in 32 KiB, even when a single message runs to megabytes.
#[must_use]
pub fn recap_history(history: &[HistoryItem]) -> Option<String> {
    let recent = recent_fields(history);
    let mut fields = recent.as_slice();
    // Keep the latest answered pair together with any newer correction.
    let keep = if fields.last()?.label == PENDING {
        3
    } else {
        2
    };
    let mut bytes = fields
        .iter()
        .map(|f| f.label.len() + f.bytes + GAP.len())
        .sum::<usize>()
        - GAP.len();
    let mut prefix = "";
    while bytes + prefix.len() > HISTORY_BYTES && fields.len() > keep {
        for field in &fields[..2] {
            bytes -= field.label.len() + field.bytes + GAP.len();
        }
        fields = &fields[2..];
        prefix = OMITTED;
    }

    let mut output = String::with_capacity((bytes + prefix.len()).min(HISTORY_BYTES));
    output.push_str(prefix);
    let labels = fields.iter().map(|f| f.label.len()).sum::<usize>();
    let mut room = HISTORY_BYTES - prefix.len() - labels - GAP.len() * (fields.len() - 1);
    for (index, field) in fields.iter().enumerate() {
        if index > 0 {
            output.push_str(GAP);
        }
        output.push_str(field.label);
        // Reserve a fair share for each later field. A short answer leaves
        // its spare bytes for the request, even when that request comes first.
        let share = room / (fields.len() - index);
        let reserved = fields[index + 1..]
            .iter()
            .map(|f| f.bytes.min(share))
            .sum::<usize>();
        let before = output.len();
        field.append(&mut output, room - reserved);
        room -= output.len() - before;
    }
    Some(output)
}

/// A run of user messages or reply segments. Borrow the span across
/// intervening tools and thoughts, never their output or attachment data.
struct Field<'a> {
    label: &'static str,
    items: &'a [HistoryItem],
    bytes: usize,
}

fn visible(item: &HistoryItem) -> Option<(bool, &str)> {
    let HistoryItem::Message(message) = item else {
        return None;
    };
    let user = message.role.is_user();
    if !user && message.role != Role::Assistant {
        return None;
    }
    let text = message.text.trim();
    (!text.is_empty()).then_some((user, text))
}

fn recent_fields(history: &[HistoryItem]) -> Vec<Field<'_>> {
    let mut messages = history
        .iter()
        .enumerate()
        .rev()
        .filter_map(|(i, item)| visible(item).map(|(user, text)| (i, user, text)))
        .peekable();
    let mut fields = Vec::with_capacity(2 * EXCHANGES + 1);
    let mut answers = 0;
    while let Some((end, user, text)) = messages.next() {
        if !user && answers == EXCHANGES {
            break;
        }
        let label = match (user, fields.is_empty()) {
            (true, true) => PENDING,
            (true, false) => USER,
            (false, _) => ASSISTANT,
        };
        answers += usize::from(!user);
        let mut start = end;
        let mut bytes = text.len();
        while let Some((index, _, more)) = messages.next_if(|(_, same, _)| *same == user) {
            start = index;
            bytes += GAP.len() + more.len();
        }
        fields.push(Field {
            label,
            items: &history[start..=end],
            bytes,
        });
    }
    if fields.last().is_some_and(|f| f.label == ASSISTANT) {
        fields.pop(); // An orphaned reply has no corresponding request.
    }
    fields.reverse();
    fields
}

impl Field<'_> {
    fn append(&self, output: &mut String, budget: usize) {
        let parts = self
            .items
            .iter()
            .filter_map(visible)
            .flat_map(|(_, text)| [GAP, text])
            .skip(1);
        if self.bytes <= budget {
            output.extend(parts);
            return;
        }

        // Split the joined field without materializing it. Only the first
        // and last pieces of the omitted range can cut through a character.
        let content = budget - EXCERPT.len();
        let head = content / 2;
        let tail = self.bytes - (content - head);
        let mut offset = 0;
        for part in parts {
            let end = offset + part.len();
            if offset < head {
                output.push_str(&part[..part.floor_char_boundary(head - offset)]);
                if end >= head {
                    output.push_str(EXCERPT);
                }
            }
            if end > tail {
                output.push_str(&part[part.ceil_char_boundary(tail.saturating_sub(offset))..]);
            }
            offset = end;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{HistoryItem, HookNote, Message, Reasoning, Role};

    fn message(role: Role, text: &str) -> HistoryItem {
        HistoryItem::Message(Message {
            role,
            text: text.to_owned(),
            timestamp: String::new(),
            images: vec!["private.png".into()],
        })
    }

    #[test]
    fn only_visible_exchanges_reach_the_recap() {
        let mut app = crate::app::App::new();
        app.start_tool("read", "private.txt", None);
        let tool = app
            .end_tool("private contents", true)
            .expect("finished tool");
        let mut items = vec![
            message(Role::Assistant, "orphan"),
            message(Role::User, "   "),
            message(Role::Shell, "env"),
            message(Role::System, "system"),
            message(Role::Error, "failed"),
            message(Role::Local, "Recap\nOld recap"),
        ];
        assert_eq!(recap_history(&items), None);
        items.extend([
            message(Role::UserGoal, " Fix login "),
            message(Role::User, "Keep the old API"),
            HistoryItem::HookNote(HookNote {
                label: "Hook".into(),
                text: "injected".into(),
                report: None,
                timestamp: String::new(),
            }),
            message(Role::Assistant, "Fixed the redirect"),
            HistoryItem::Tool(tool),
            HistoryItem::Reasoning(Reasoning {
                text: "private".into(),
                secs: 1,
                tokens: 2,
                timestamp: String::new(),
            }),
            message(Role::Assistant, "Tests pass"),
            message(Role::User, "Wait before deploying"),
            message(Role::Assistant, "\n"),
        ]);
        assert_eq!(
            recap_history(&items).as_deref(),
            Some(
                "User: Fix login\n\nKeep the old API\n\nAssistant: Fixed the redirect\n\nTests pass\n\nPending user request: Wait before deploying"
            )
        );
    }

    #[test]
    fn a_pending_request_does_not_displace_the_eighth_answer() {
        let mut items = Vec::new();
        for i in 0..10 {
            items.push(message(Role::User, &format!("question {i}")));
            items.push(message(Role::Assistant, &format!("answer {i}")));
        }
        items.push(message(Role::User, "hold"));
        let text = recap_history(&items).expect("visible conversation");
        assert!(text.starts_with("User: question 2\n\nAssistant: answer 2"));
        assert_eq!(text.matches("Assistant: ").count(), 8);
        assert!(text.ends_with("answer 9\n\nPending user request: hold"));
    }

    #[test]
    fn an_oversized_old_exchange_drops_whole() {
        let items = [
            message(Role::User, "Old request"),
            message(Role::Assistant, &"x".repeat(40_000)),
            message(Role::User, "New request"),
            message(Role::Assistant, "Done"),
        ];
        assert_eq!(
            recap_history(&items).as_deref(),
            Some("[Earlier exchanges omitted]\n\nUser: New request\n\nAssistant: Done")
        );
    }

    #[test]
    fn oversized_fields_share_the_prompt_and_keep_both_ends() {
        let large = "日本語🚀".repeat(10_000);
        let items = [
            message(Role::User, &format!("Begin {large} end")),
            message(Role::Assistant, &format!("Applied {large} tests pending")),
            message(Role::User, &format!("Wait {large} do not deploy")),
        ];
        for history in [&items[..], &items[..1]] {
            let text = recap_history(history).expect("a bounded excerpt");
            let len = RECAP_SYSTEM_PROMPT.len() + text.len();
            assert!((32_750..=32_768).contains(&len));
            assert_eq!(text.matches("[... excerpted ...]").count(), history.len());
            assert!(text.contains("Begin ") && text.contains(" end"));
            if history.len() == 3 {
                assert!(text.contains("Assistant: Applied ") && text.contains(" tests pending"));
                assert!(
                    text.contains("Pending user request: Wait ")
                        && text.ends_with(" do not deploy")
                );
            }
        }
    }

    #[test]
    fn short_answers_leave_room_for_a_long_split_request() {
        let items = [
            message(Role::User, "First"),
            message(Role::User, &"a".repeat(80_000)),
            message(Role::User, "Last"),
            message(Role::Assistant, "Fixed"),
            message(Role::User, "Stop"),
        ];
        let text = recap_history(&items).expect("excerpt");
        assert_eq!(text.len() + RECAP_SYSTEM_PROMPT.len(), 32_768);
        assert!(text.starts_with("User: First\n\na"));
        assert!(text.ends_with("a\n\nLast\n\nAssistant: Fixed\n\nPending user request: Stop"));
    }

    #[test]
    fn a_recap_requires_a_summary_and_an_explicit_nullable_action() {
        assert_eq!(
            parse_recap(r#"{"summary":"  Fixed. ","next_action":" Run the tests. "}"#),
            Some(Recap {
                summary: "Fixed.".into(),
                next_action: Some("Run the tests.".into()),
            })
        );
        for action in ["null", r#""   ""#] {
            let reply = format!(r#"{{"summary":"Fixed","next_action":{action}}}"#);
            assert_eq!(parse_recap(&reply).expect("summary only").next_action, None);
        }
        for reply in [
            "plain text",
            r#"{"summary":"ok"}"#,
            r#"{"summary":"  ","next_action":null}"#,
            r#"{"summary":"ok","next_action":false}"#,
            r#"{"summary":"ok","next_action":null,"extra":1}"#,
            r#"{"summary":"ok","next_action":null} trailing"#,
            r#"["ok",null]"#,
        ] {
            assert_eq!(parse_recap(reply), None, "{reply}");
        }
    }

    #[test]
    fn response_bytes_and_display_characters_are_bounded_separately() {
        assert_eq!(MAX_RESPONSE_BYTES, 8192);
        let reply = |summary: usize, action: usize| {
            format!(
                r#"{{"summary":"{}","next_action":"{}"}}"#,
                "🚀".repeat(summary),
                "🚀".repeat(action)
            )
        };
        let mut valid = reply(700, 200);
        valid.push_str(&" ".repeat(8192 - valid.len()));
        assert!(parse_recap(&valid).is_some());
        assert!(parse_recap(&(valid + " ")).is_none());
        assert!(parse_recap(&reply(701, 0)).is_none());
        assert!(parse_recap(&reply(1, 201)).is_none());
    }

    #[test]
    fn a_model_cannot_send_terminal_or_direction_controls_to_the_screen() {
        let reply = r#"{"summary":"Done\u001b\u0007","next_action":"\u202eCheck\u2069"}"#;
        assert_eq!(
            parse_recap(reply),
            Some(Recap {
                summary: "Done".into(),
                next_action: Some("Check".into()),
            })
        );
    }

    #[test]
    fn a_local_recap_notice_omits_a_missing_step() {
        let mut recap = Recap {
            summary: "Fixed.".into(),
            next_action: None,
        };
        assert_eq!(recap.notice(), "Recap\nFixed.");
        recap.next_action = Some("Run the tests.".into());
        assert_eq!(recap.notice(), "Recap\nFixed.\nNext: Run the tests.");
    }

    #[test]
    fn the_request_explains_the_response_contract_and_trust_boundary() {
        for term in [
            "summary",
            "next_action",
            "null",
            "700",
            "200",
            "data",
            "user's language",
        ] {
            assert!(RECAP_SYSTEM_PROMPT.contains(term), "missing {term}");
        }
    }
}
