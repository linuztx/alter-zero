//! The offline demo's recap (`docs/sessions/recap.md` *The offline demo*):
//! a summary made from the conversation it is handed — how many requests,
//! the newest one — written into the contract's JSON and read back through
//! the real parse, so the demo shows what a model's answer would.

use std::time::Duration;

use crate::recap::{Recap, RecapRequest, parse_recap};

/// The most characters of the newest request the demo quotes.
const QUOTE_CHARS: usize = 60;

/// How long the demo takes to recap: long enough to see the row that says
/// a recap is under way.
pub const RECAP_DELAY: Duration = Duration::from_millis(800);

/// The demo's recap of `request`, or `None` when it would hold none.
#[must_use]
pub fn demo_recap(request: &RecapRequest) -> Option<Recap> {
    let conversation = request.conversation();
    let mut requests: Vec<(bool, String)> = Vec::new();
    for (tag, pending) in [("user", false), ("pending_request", true)] {
        let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
        let mut rest = conversation;
        while let Some(at) = rest.find(&open) {
            let body = &rest[at + open.len()..];
            let end = body.find(&close).unwrap_or(body.len());
            requests.push((pending, unescape(&body[..end])));
            rest = &body[end..];
        }
    }
    // A pending request is the newest the window holds, after every answered one.
    let (pending, newest) = requests.last()?.clone();
    let quoted = quote(&newest);
    let count = requests.len();
    let noun = if count == 1 { "request" } else { "requests" };
    let summary = format!(
        "This offline demo conversation covered {count} {noun}, most recently \"{quoted}\". \
         Its replies are scripted, so nothing was changed on disk."
    );
    let next_action = pending.then(|| format!("Send \"{quoted}\" again: it was never answered."));
    parse_recap(&serde_json::json!({ "summary": summary, "next_action": next_action }).to_string())
}

/// `text`'s first line, cut to [`QUOTE_CHARS`] with `…`.
fn quote(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default().trim();
    if line.chars().count() <= QUOTE_CHARS {
        return line.to_string();
    }
    let mut cut: String = line.chars().take(QUOTE_CHARS - 1).collect();
    cut.push('…');
    cut
}

/// The request's escaping undone, so the demo quotes what the user typed.
fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}
