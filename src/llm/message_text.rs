//! Share a message's text between the request snapshots a turn makes
//! (`docs/performance/memory.md`), including a provider's wire-only tool
//! reasoning when present (`docs/providers/opencode.md`).

use std::fmt;
use std::ops::Deref;
use std::sync::Arc;

use super::opencode::Replay;

/// A chat message's text, shared rather than copied.
///
/// Every request re-sends the whole conversation, and a turn holds several
/// copies of it: the request it builds, the prefix it retains for the next
/// turn's cache (`wire_history`), and the list each attempt hands the thread
/// that serializes the body. As owned strings each was the conversation's
/// text over again, three and four times at a round's peak
/// (`docs/performance/memory.md`, *A turn copied the conversation every round*); cloning
/// this handle keeps one allocation alive instead — the
/// [`ToolArguments`](super::ToolArguments) rule for the rest of the text.
#[derive(Clone, Default)]
pub struct MessageText {
    text: Arc<String>,
    replay: Option<Arc<Replay>>,
}

// Wire history compares reconstructed messages by their visible content.
// Only after a match can it restore fields the rollout never recorded.
impl PartialEq for MessageText {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Eq for MessageText {}

impl MessageText {
    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.text.as_str()
    }

    /// The text to change in place — copied first when another snapshot
    /// still shares it, so a change never reaches a copy it was not made on.
    pub fn make_mut(&mut self) -> &mut String {
        self.replay = None;
        Arc::make_mut(&mut self.text)
    }

    pub(super) fn with_replay(mut self, replay: Replay) -> Self {
        self.replay = Some(Arc::new(replay));
        self
    }

    pub(super) fn replay(&self) -> Option<&Replay> {
        self.replay.as_deref()
    }

    /// Buffer capacity and shared-allocation metadata a handle keeps alive,
    /// charged to the retained prefix's budget like
    /// [`ToolArguments`](super::ToolArguments)'.
    pub(crate) fn retained_bytes(&self) -> usize {
        self.text
            .capacity()
            .saturating_add(std::mem::size_of::<String>())
            .saturating_add(std::mem::size_of::<[usize; 2]>())
            .saturating_add(self.replay().map_or(0, Replay::retained_bytes))
    }
}

impl Deref for MessageText {
    type Target = str;

    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for MessageText {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Debug for MessageText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl fmt::Display for MessageText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<String> for MessageText {
    /// Takes the string's own buffer: no copy.
    fn from(text: String) -> Self {
        Self {
            text: Arc::new(text),
            replay: None,
        }
    }
}

impl From<&String> for MessageText {
    fn from(text: &String) -> Self {
        text.clone().into()
    }
}

impl From<&MessageText> for MessageText {
    /// Shares the text.
    fn from(text: &MessageText) -> Self {
        text.clone()
    }
}

impl From<&str> for MessageText {
    fn from(text: &str) -> Self {
        text.to_string().into()
    }
}

impl PartialEq<str> for MessageText {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for MessageText {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl serde::Serialize for MessageText {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taking_an_owned_string_keeps_its_allocation() {
        let source = String::from("build log\n猫\n");
        let bytes = source.as_ptr();
        let text = MessageText::from(source);
        assert_eq!(text.as_ptr(), bytes);
        let copy = text.clone();
        assert_eq!(copy.as_ptr(), bytes, "a clone shares the text");
        assert_eq!(copy, text);
        assert_eq!(copy, "build log\n猫\n");
    }

    #[test]
    fn a_change_is_made_on_its_own_copy() {
        let mut text = MessageText::from("shared".to_string());
        let other = text.clone();
        text.make_mut().push_str(" and changed");
        assert_eq!(text, "shared and changed");
        assert_eq!(other, "shared", "the other snapshot keeps what it had");
    }

    #[test]
    fn it_serializes_as_the_bare_string() {
        let text = MessageText::from("a \"quoted\" line\n");
        assert_eq!(
            serde_json::to_string(&text).expect("serializes"),
            r#""a \"quoted\" line\n""#
        );
    }
}
