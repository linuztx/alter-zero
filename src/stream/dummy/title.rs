//! The offline demo's thread title (`docs/screen/thread-title.md` *The
//! offline demo*): a few words picked from the latest message, kept while
//! the conversation stays on them — the stability the title prompt asks a
//! model for — and read back through the real answer's parse, so the demo
//! shows what a model's answer would.

use std::time::Duration;

use crate::thread_title::{TitleRequest, parse_title};

/// How long the demo takes to name its conversation: well inside its
/// reply's startup pause ([`STARTUP_DELAY`](super::STARTUP_DELAY)), so the
/// title shows before the reply's first word, as a fast title model's does.
pub const TITLE_DELAY: Duration = Duration::from_millis(400);

/// The most words a demo title keeps.
const TITLE_WORDS: usize = 5;

/// Words a title leaves out wherever they are: the asking (`who is`, `can
/// you`, `please`), greetings and thanks, articles and pronouns.
const FILLER: &[&str] = &[
    "a", "actually", "also", "am", "an", "are", "but", "can", "could", "did", "do", "does",
    "hello", "her", "hey", "hi", "him", "his", "how", "i", "is", "it", "its", "me", "my", "now",
    "ok", "okay", "our", "please", "should", "so", "thank", "thanks", "that", "the", "their",
    "them", "then", "these", "this", "those", "us", "was", "we", "were", "what", "when", "where",
    "which", "who", "why", "will", "would", "you", "your",
];

/// Words that join one word to the next — never a title's first or last.
const JOINERS: &[&str] = &[
    "about", "and", "at", "by", "for", "from", "in", "into", "of", "on", "or", "to", "with",
];

/// The demo's title for `request`, as the app would read a model's answer:
/// written into the contract's `{"title": …}` form and parsed back. With a
/// title already set, a latest message of fewer than two words of its own
/// or sharing one with the title keeps it; otherwise the first words of the
/// latest message that say something, capitalized. `None` when nothing in
/// it does (`hi`) — no title, as from a model that gave none.
#[must_use]
pub fn demo_title(request: &TitleRequest) -> Option<String> {
    let words = content_words(request.latest());
    let title = match request.current() {
        Some(current) if keeps(current, &words) => current.to_string(),
        _ => {
            let mut words = words;
            words.truncate(TITLE_WORDS);
            trim_joiners(&mut words);
            capitalized(&words.join(" "))?
        }
    };
    parse_title(&serde_json::json!({ "title": title }).to_string())
}

/// Whether a message of `words` stays on the conversation titled `current`.
fn keeps(current: &str, words: &[String]) -> bool {
    let titled = content_words(current);
    let own: Vec<&String> = words
        .iter()
        .filter(|word| !JOINERS.contains(&word.to_lowercase().as_str()))
        .collect();
    own.len() < 2
        || own
            .iter()
            .any(|word| titled.iter().any(|t| t.eq_ignore_ascii_case(word)))
}

/// `text`'s words, punctuation trimmed off their ends, with the filler
/// dropped and no joiner at either end.
fn content_words(text: &str) -> Vec<String> {
    let mut words: Vec<String> = text
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|word| !word.is_empty() && !FILLER.contains(&word.to_lowercase().as_str()))
        .map(str::to_string)
        .collect();
    trim_joiners(&mut words);
    words
}

/// Drop the joiners at either end of `words`.
fn trim_joiners(words: &mut Vec<String>) {
    let joiner = |word: &String| JOINERS.contains(&word.to_lowercase().as_str());
    while words.last().is_some_and(joiner) {
        words.pop();
    }
    let lead = words.iter().take_while(|word| joiner(word)).count();
    words.drain(..lead);
}

/// `text` with its first letter capitalized, or `None` when it is empty.
fn capitalized(text: &str) -> Option<String> {
    let mut chars = text.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}
