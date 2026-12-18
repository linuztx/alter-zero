//! OpenCode Go's assistant tool-call echoes (`docs/providers/opencode.md`).
//! A request borrows the original fields, including signatures and opaque
//! data, without materializing a JSON tree or changing visible message text.

use serde::Serialize;
use serde_json::value::RawValue;

use super::wire_history::MAX_RETAINED_BYTES;
use super::{ChatMessage, MessageContent};

/// A model may return structured records across several deltas. Their order
/// and fields matter, including fields this client doesn't interpret.
#[derive(Default)]
pub(super) struct Details {
    items: Vec<Box<RawValue>>,
    bytes: usize,
}

impl Details {
    /// A partial signed sequence is unusable. Once over budget, discard
    /// the whole sequence and ignore subsequent fragments in this round.
    pub(super) fn capture(&mut self, raw: &RawValue) {
        if self.bytes > MAX_RETAINED_BYTES {
            return;
        }
        self.bytes = self.bytes.saturating_add(raw.get().len());
        if self.bytes <= MAX_RETAINED_BYTES {
            let Ok(items) = serde_json::from_str::<Vec<&RawValue>>(raw.get()) else {
                return;
            };
            self.bytes = self
                .bytes
                .saturating_add(items.len() * size_of::<Box<RawValue>>());
            if self.bytes <= MAX_RETAINED_BYTES {
                self.items.extend(items.into_iter().map(RawValue::to_owned));
                return;
            }
        }
        self.items = Vec::new();
    }
}

/// A native scalar can come with a secondary summary. Signed structured
/// reasoning, on the other hand, must keep its original records.
fn structured(item: &RawValue) -> bool {
    #[derive(serde::Deserialize)]
    struct Kind<'a> {
        r#type: &'a str,
    }
    serde_json::from_str::<Kind>(item.get()).is_ok_and(|kind| kind.r#type.starts_with("reasoning."))
}

#[derive(Serialize)]
pub(super) enum Replay {
    #[serde(rename = "reasoning_content")]
    Content(String),
    #[serde(rename = "reasoning_details")]
    Details(Vec<Box<RawValue>>),
}

impl Replay {
    pub(super) fn from_stream(text: String, details: Details) -> Option<Self> {
        if !text.is_empty() && !details.items.iter().any(|item| structured(item)) {
            Some(Self::Content(text))
        } else if !details.items.is_empty() {
            Some(Self::Details(details.items))
        } else {
            None
        }
    }

    pub(super) fn retained_bytes(&self) -> usize {
        let heap = match self {
            Self::Content(text) => text.capacity(),
            Self::Details(items) => items
                .iter()
                .fold(items.capacity() * size_of::<Box<RawValue>>(), |n, item| {
                    n.saturating_add(item.get().len())
                }),
        };
        heap.saturating_add(size_of::<Self>() + size_of::<[usize; 2]>())
    }

    pub(super) fn tokens(&self) -> usize {
        match self {
            Self::Content(text) => crate::tokens::estimate(text),
            Self::Details(items) => items
                .iter()
                .map(|item| crate::tokens::estimate(item.get()))
                .sum(),
        }
    }
}

/// The gateway can require an empty scalar on older assistant messages
/// rebuilt from history, even when they have no reasoning left to replay.
#[derive(Serialize)]
pub(super) struct Message<'a> {
    #[serde(flatten)]
    message: &'a ChatMessage,
    #[serde(flatten)]
    replay: Option<&'a Replay>,
}

impl<'a> From<&'a ChatMessage> for Message<'a> {
    fn from(message: &'a ChatMessage) -> Self {
        static EMPTY: Replay = Replay::Content(String::new());
        let replay = (message.role == "assistant").then(|| match &message.content {
            MessageContent::Text(text) => text.replay().unwrap_or(&EMPTY),
            MessageContent::Parts(_) => &EMPTY,
        });
        Self { message, replay }
    }
}
