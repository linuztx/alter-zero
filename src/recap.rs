//! The conversation recap (`docs/sessions/recap.md`): a short catch-up —
//! where the work stands and what comes next — that `/recap` asks the model
//! for, and that is asked for on its own once the terminal has been left
//! unfocused for a while after some work.
//!
//! This is the pure half: what one request carries ([`RecapRequest`] — the
//! newest exchanges the user can see, bounded in bytes), the system prompt
//! it is asked under, how an answer is read ([`parse_recap`]) and the cell
//! it becomes ([`recap_notice`]), and when an automatic recap is due
//! ([`AutoRecap`], over instants the boundary hands in). The model call is
//! `llm::recap`; the round and the epoch live on `App`; the boundary asks,
//! times and commits.

use std::time::{Duration, Instant};

use serde::Deserialize;

/// The system prompt every recap is asked under — authored in
/// [`prompts/recap.md`](../../prompts/recap.md). It asks for one JSON object
/// with a summary and a nullable next action ([`parse_recap`]).
pub const RECAP_SYSTEM_PROMPT: &str = include_str!("../prompts/recap.md");

/// How many answered exchanges one request carries at most, newest kept. A
/// newer request still unanswered rides along on top.
pub const RECAP_WINDOW: usize = 8;

/// The most bytes the conversation inside one request may take, tags and
/// markers counted: about seven thousand tokens at four bytes each, so the
/// request with its system prompt stays near eight thousand.
pub const RECAP_HISTORY_MAX_BYTES: usize = 28 * 1024;

/// The character cap on a recap's summary: the prompt asks for 80 words at
/// most, and this only stops a model that wrote a page.
pub const RECAP_SUMMARY_MAX_CHARS: usize = 700;

/// The character cap on a recap's next action.
pub const RECAP_NEXT_MAX_CHARS: usize = 200;

/// How much of a reply is searched for the recap's object: every `{` is a
/// parse attempt, and a reply is never asked to be longer than a paragraph.
pub const RECAP_REPLY_MAX_BYTES: usize = 16 * 1024;

/// The heading of a recap's cell.
pub const RECAP_LABEL: &str = "Recap";

/// What leads a recap's next action in its cell.
pub const RECAP_NEXT_LABEL: &str = "Next: ";

/// The line standing in for exchanges dropped to fit the byte budget.
const OMITTED_HISTORY: &str = "[Earlier exchanges omitted]\n";

/// The mark left where the middle of an oversized message was cut out.
const EXCERPT_MARKER: &str = "\n[… excerpted …]\n";

/// The line that closes every request's user message, restating the answer's
/// shape where the model reads it last.
const ANSWER_REMINDER: &str = "Answer with the JSON object alone.";

/// How many completed turns a conversation needs before an automatic recap.
pub const AUTO_RECAP_MIN_TURNS: usize = 3;

/// How many more completed turns another automatic recap needs.
pub const AUTO_RECAP_TURNS_BETWEEN: usize = 2;

/// How long the terminal stays unfocused, and the last turn finished, before
/// an automatic recap is asked.
pub const AUTO_RECAP_DELAY: Duration = Duration::from_secs(30 * 60);

/// How long a failed automatic recap waits before its one retry.
pub const AUTO_RECAP_RETRY_DELAY: Duration = Duration::from_secs(30);

/// Who said one entry of the conversation a recap reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Speaker {
    /// The user's own words.
    User,
    /// The agent's reply text — never its tool output or reasoning.
    Assistant,
}

/// One request for a recap: the round it was asked in and the conversation
/// it summarizes, already windowed, escaped and bounded. Built only when
/// there is a request of the user's to recap ([`RecapRequest::new`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecapRequest {
    round: u64,
    conversation: String,
}

impl RecapRequest {
    /// The request for round `round` over `entries`, the conversation's
    /// user and reply texts oldest first. `None` when no entry has a user's
    /// words in it: there is nothing to recap.
    #[must_use]
    pub fn new<'a>(
        round: u64,
        entries: impl IntoIterator<Item = (Speaker, &'a str)>,
    ) -> Option<Self> {
        let exchanges = recent_exchanges(entries);
        if exchanges.is_empty() {
            return None;
        }
        Some(Self {
            round,
            conversation: bounded_conversation(&exchanges),
        })
    }

    /// The round this request was asked in.
    #[must_use]
    pub const fn round(&self) -> u64 {
        self.round
    }

    /// The conversation the request carries, as the model reads it.
    #[must_use]
    pub fn conversation(&self) -> &str {
        &self.conversation
    }

    /// The request's user message: the conversation in its tag and the
    /// answer's shape restated last.
    #[must_use]
    pub fn prompt(&self) -> String {
        format!(
            "<conversation>\n{}\n</conversation>\n\n{ANSWER_REMINDER}",
            self.conversation
        )
    }
}

/// A recap read from a model's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recap {
    /// Where the work stands, one plain paragraph.
    pub summary: String,
    /// The question or agreed step the user faces next, if any.
    pub next_action: Option<String>,
}

/// The answer to one request: its round and the recap, or why there is none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecapAnswer {
    /// The round of the request it answers ([`RecapRequest::round`]).
    pub round: u64,
    /// The recap, or why the request failed.
    pub recap: Result<Recap, RecapFailure>,
}

/// Why a recap could not be written, and whether asking again later could
/// help: an automatic recap retries a passing failure once, never a
/// lasting one (`docs/sessions/recap.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecapFailure {
    /// What a failed `/recap`'s toast says after `Recap failed: `.
    pub reason: String,
    /// The same request would be refused again: a key the provider
    /// rejects, a request it cannot serve, a reply too long.
    pub lasting: bool,
}

impl RecapFailure {
    /// A failure that may not happen again: a busy provider, a reply with
    /// no recap in it.
    #[must_use]
    pub fn passing(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            lasting: false,
        }
    }

    /// A failure asking again would only repeat.
    #[must_use]
    pub fn lasting(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            lasting: true,
        }
    }
}

/// Read a recap out of a model's reply. `None` when it holds none, or
/// two different ones: an example of the shape before the answer would
/// otherwise be taken for it, and which one was meant cannot be known.
#[must_use]
pub fn parse_recap(reply: &str) -> Option<Recap> {
    let reply = head_bytes(reply, RECAP_REPLY_MAX_BYTES);
    let mut found: Option<WireRecap> = None;
    // Where the last answer read ends: a `{` inside it is its own text.
    let mut read_to = 0;
    for (at, _) in reply.match_indices('{') {
        if at < read_to {
            continue;
        }
        let mut stream = serde_json::Deserializer::from_str(&reply[at..]).into_iter::<WireRecap>();
        let Some(Ok(wire)) = stream.next() else {
            continue;
        };
        read_to = at + stream.byte_offset();
        match &found {
            Some(answer) if *answer != wire => return None,
            Some(_) => {}
            None => found = Some(wire),
        }
    }
    let wire = found?;
    let summary = clean_field(&wire.summary, RECAP_LABEL, RECAP_SUMMARY_MAX_CHARS)?;
    let next_action = wire.next_action.as_deref().and_then(|action| {
        clean_field(
            action,
            RECAP_NEXT_LABEL.trim_end_matches([' ', ':']),
            RECAP_NEXT_MAX_CHARS,
        )
    });
    Some(Recap {
        summary,
        next_action,
    })
}

/// The answer's contract, `{"summary": "…", "next_action": "…" | null}`.
/// Keys it does not name are ignored, and a missing next action is none: a
/// model that bent the shape still summarized the conversation.
#[derive(Deserialize, PartialEq, Eq)]
struct WireRecap {
    summary: String,
    #[serde(default)]
    next_action: Option<String>,
}

/// At most `max` bytes of `text`, cut on a character boundary.
fn head_bytes(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// One field of an answer as one plain paragraph: the request's escaping
/// undone (a model may echo `&lt;` as it read it), control characters made
/// spaces, bidi controls dropped, whitespace collapsed, a leading `label`
/// and its colon (`Recap:`, `Next:`) peeled off, and the rest capped at
/// `max` characters. `None` once nothing is left.
fn clean_field(raw: &str, label: &str, max: usize) -> Option<String> {
    let unescaped = raw
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    let line: String = unescaped
        .chars()
        .filter(|c| !is_bidi_control(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let text = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text
        .get(..label.len())
        .filter(|head| head.eq_ignore_ascii_case(label))
        .and_then(|_| text[label.len()..].strip_prefix(':'))
        .map_or(text.as_str(), str::trim_start);
    (!text.is_empty()).then(|| cut_chars(text, max))
}

/// The bidirectional formatting characters, which would reorder the row the
/// text is painted on.
const fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// `text` cut to at most `max` characters, a real cut closed with `…` (the
/// mark counted in).
fn cut_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(max.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

/// The text of a recap's cell: the heading, then the summary and the next
/// action, which the cell hangs under it (`ui::message_lines`, as a local
/// notice).
#[must_use]
pub fn recap_notice(recap: &Recap) -> String {
    let mut notice = format!("{RECAP_LABEL}\n{}", recap.summary);
    if let Some(action) = &recap.next_action {
        notice.push('\n');
        notice.push_str(RECAP_NEXT_LABEL);
        notice.push_str(action);
    }
    notice
}

/// Whether a local notice's `text` is a recap's cell ([`recap_notice`]) —
/// how the turns since the newest recap are counted from history.
#[must_use]
pub fn is_recap_notice(text: &str) -> bool {
    text.split_once('\n')
        .is_some_and(|(heading, _)| heading == RECAP_LABEL)
}

/// One exchange of the conversation: a request — back-to-back user
/// messages, a request and its steering — and the replies that answered it,
/// each already escaped. A request no reply answered yet is pending.
#[derive(Default)]
struct Exchange {
    user: String,
    assistant: String,
}

impl Exchange {
    /// The exchange's tagged fields, blank ones left out.
    fn fields(&self) -> impl Iterator<Item = (&'static str, &str)> {
        let user_tag = if self.assistant.is_empty() {
            "pending_request"
        } else {
            "user"
        };
        [
            (user_tag, self.user.as_str()),
            ("assistant", self.assistant.as_str()),
        ]
        .into_iter()
        .filter(|(_, text)| !text.is_empty())
    }
}

/// The newest [`RECAP_WINDOW`] answered exchanges in `entries`, oldest
/// first, and a newer pending request with them. Walked newest first: a
/// reply met before any request belongs to the exchange before it, and a
/// reply before the conversation's first request belongs to none.
fn recent_exchanges<'a>(entries: impl IntoIterator<Item = (Speaker, &'a str)>) -> Vec<Exchange> {
    let entries: Vec<(Speaker, &str)> = entries.into_iter().collect();
    let mut exchanges = Vec::new();
    let mut current = Exchange::default();
    let mut answered = 0;
    for (speaker, text) in entries.into_iter().rev() {
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        if speaker == Speaker::Assistant && !current.user.is_empty() {
            answered += usize::from(!current.assistant.is_empty());
            exchanges.push(std::mem::take(&mut current));
            if answered == RECAP_WINDOW {
                break;
            }
        }
        let field = match speaker {
            Speaker::User => &mut current.user,
            Speaker::Assistant => &mut current.assistant,
        };
        let mut joined = kept_ends(text);
        if !field.is_empty() {
            joined.push_str("\n\n");
            joined.push_str(field);
        }
        *field = joined;
    }
    if !current.user.is_empty() {
        exchanges.push(current);
    }
    exchanges.reverse();
    exchanges
}

/// `text` inside `<tag>…</tag>`.
fn tagged(tag: &str, text: &str) -> String {
    format!("<{tag}>{text}</{tag}>")
}

/// The bytes [`tagged`] adds around a field's text.
const fn tag_bytes(tag: &str) -> usize {
    2 * tag.len() + 5
}

/// `text` as one message joins its exchange: whole, or — past
/// [`RECAP_HISTORY_MAX_BYTES`] — only its first and last that many bytes.
/// The conversation never sends more than that of one message, so the
/// middle would be cut anyway ([`excerpt`] keeps at most half the budget
/// from each end, well inside what is kept here), and cutting it before
/// anything is copied or escaped keeps a pasted megabyte from costing
/// megabytes on the input loop.
fn kept_ends(text: &str) -> String {
    if text.len() <= 2 * RECAP_HISTORY_MAX_BYTES {
        return text.to_string();
    }
    let head = text.floor_char_boundary(RECAP_HISTORY_MAX_BYTES);
    let tail = text.ceil_char_boundary(text.len() - RECAP_HISTORY_MAX_BYTES);
    format!("{}{}", &text[..head], &text[tail..])
}

/// The bytes one exchange's block takes in the request: its tagged,
/// escaped fields one line apart.
fn block_bytes(exchange: &Exchange) -> usize {
    let mut fields = 0;
    let bytes = exchange
        .fields()
        .inspect(|_| fields += 1)
        .map(|(tag, text)| tag_bytes(tag) + escaped_len(text))
        .sum::<usize>();
    bytes + fields - 1
}

/// One exchange's block: its fields tagged and escaped, one line apart.
fn block(exchange: &Exchange) -> String {
    exchange
        .fields()
        .map(|(tag, text)| tagged(tag, &escape(text)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `exchanges` as the request's conversation, within
/// [`RECAP_HISTORY_MAX_BYTES`]: whole if it fits; else the oldest exchanges
/// dropped — never the newest, nor a pending request after it — behind one
/// line saying so; and if what is left still does not fit, every field cut
/// to its head and tail, a short one keeping all of itself and leaving the
/// rest of its share to the long ones. Sizes are counted as escaped, and
/// only what is sent is escaped.
fn bounded_conversation(exchanges: &[Exchange]) -> String {
    let sizes: Vec<usize> = exchanges.iter().map(block_bytes).collect();
    let mut bytes = sizes.iter().sum::<usize>() + sizes.len() - 1;
    let joined =
        |exchanges: &[Exchange]| exchanges.iter().map(block).collect::<Vec<_>>().join("\n");
    if bytes <= RECAP_HISTORY_MAX_BYTES {
        return joined(exchanges);
    }
    let latest_pending = exchanges.last().is_some_and(|e| e.assistant.is_empty());
    let retained = if latest_pending { 2 } else { 1 };
    let oldest_retained = exchanges.len().saturating_sub(retained);
    let mut start = 0;
    while bytes > RECAP_HISTORY_MAX_BYTES - OMITTED_HISTORY.len() && start < oldest_retained {
        bytes -= sizes[start] + 1;
        start += 1;
    }
    let omission = if start > 0 { OMITTED_HISTORY } else { "" };
    let budget = RECAP_HISTORY_MAX_BYTES - omission.len();
    if bytes <= budget {
        return format!("{omission}{}", joined(&exchanges[start..]));
    }
    let fields: Vec<(&str, &str, usize)> = exchanges[start..]
        .iter()
        .flat_map(Exchange::fields)
        .map(|(tag, text)| (tag, text, escaped_len(text)))
        .collect();
    let count = fields.len();
    let overhead = fields.iter().map(|(tag, ..)| tag_bytes(tag)).sum::<usize>() + count - 1;
    let mut remaining = budget.saturating_sub(overhead);
    let cut = fields
        .iter()
        .enumerate()
        .map(|(index, (tag, text, _))| {
            let share = remaining / (count - index);
            // Hold back a share for every later field, but only what a short
            // one actually needs.
            let reserved = fields[index + 1..]
                .iter()
                .map(|(.., len)| (*len).min(share))
                .sum::<usize>();
            let kept = excerpt(text, remaining - reserved);
            remaining -= kept.len();
            tagged(tag, &kept)
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!("{omission}{cut}")
}

/// `text` escaped, within `max_bytes` of escaped text: whole when it fits,
/// else its head and its tail around [`EXCERPT_MARKER`]. The cut is made
/// before escaping, so it never splits a character or an entity.
fn excerpt(text: &str, max_bytes: usize) -> String {
    if escaped_len(text) <= max_bytes {
        return escape(text);
    }
    let Some(content) = max_bytes.checked_sub(EXCERPT_MARKER.len()) else {
        return escape(&text[..escaped_prefix(text, max_bytes)]);
    };
    let head = escaped_prefix(text, content / 2);
    let tail = escaped_suffix(text, content - content / 2);
    format!(
        "{}{EXCERPT_MARKER}{}",
        escape(&text[..head]),
        escape(&text[tail..])
    )
}

/// The bytes `c` takes once escaped ([`escape`]).
const fn escaped_width(c: char) -> usize {
    match c {
        '&' => "&amp;".len(),
        '<' | '>' => "&lt;".len(),
        c => c.len_utf8(),
    }
}

/// The bytes `text` takes once escaped, without escaping it.
fn escaped_len(text: &str) -> usize {
    text.chars().map(escaped_width).sum()
}

/// Where the longest head of `text` whose escaped form fits in `max`
/// bytes ends.
fn escaped_prefix(text: &str, max: usize) -> usize {
    let mut used = 0;
    for (at, c) in text.char_indices() {
        used += escaped_width(c);
        if used > max {
            return at;
        }
    }
    text.len()
}

/// Where the longest tail of `text` whose escaped form fits in `max` bytes
/// starts.
fn escaped_suffix(text: &str, max: usize) -> usize {
    let mut used = 0;
    for (at, c) in text.char_indices().rev() {
        used += escaped_width(c);
        if used > max {
            return at + c.len_utf8();
        }
    }
    0
}

/// `text` with the three characters that could write markup escaped, in
/// one pass.
fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(escaped_len(text));
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            c => escaped.push(c),
        }
    }
    escaped
}

/// How far the conversation has come, for an automatic recap: derived from
/// its history by the caller (`App::recap_progress`), never tracked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RecapProgress {
    /// The turns the conversation has completed.
    pub completed_turns: usize,
    /// The turns completed since its newest recap, `None` without one.
    pub since_recap: Option<usize>,
}

/// When an automatic recap is due: the terminal left unfocused, and the last
/// turn finished, [`AUTO_RECAP_DELAY`] ago, in a conversation of at least
/// [`AUTO_RECAP_MIN_TURNS`] completed turns with
/// [`AUTO_RECAP_TURNS_BETWEEN`] more since its last recap. Pure: every
/// instant is handed in by the boundary, which owns the clock and the timer.
#[derive(Debug, Clone, Default)]
pub struct AutoRecap {
    /// When the terminal lost focus; `None` while it has it.
    unfocused_since: Option<Instant>,
    /// When the conversation last moved: a turn ended, or it was loaded.
    last_activity: Option<Instant>,
    /// The mark of the request whose failure was already retried.
    retried: Option<u64>,
}

impl AutoRecap {
    /// The terminal lost focus at `now`. Losing it again while it is lost
    /// keeps the first instant, so the wait is not restarted.
    pub fn focus_lost(&mut self, now: Instant) {
        if self.unfocused_since.is_none() {
            self.retried = None;
        }
        self.unfocused_since.get_or_insert(now);
    }

    /// The terminal has focus again — said by the terminal, or proved by a
    /// key: nothing is due while the user is here.
    pub fn focus_gained(&mut self) {
        self.unfocused_since = None;
        self.retried = None;
    }

    /// Whether the terminal is unfocused.
    #[must_use]
    pub const fn is_unfocused(&self) -> bool {
        self.unfocused_since.is_some()
    }

    /// The conversation moved at `now`: a turn ended, or a conversation was
    /// loaded or started over. The wait restarts from here.
    pub fn activity(&mut self, now: Instant) {
        self.last_activity = Some(now);
    }

    /// When the next automatic recap is due for a conversation at
    /// `progress`, if one can be.
    #[must_use]
    pub fn deadline(&self, progress: RecapProgress) -> Option<Instant> {
        let unfocused_since = self.unfocused_since?;
        if progress.completed_turns < AUTO_RECAP_MIN_TURNS {
            return None;
        }
        if progress
            .since_recap
            .is_some_and(|since| since < AUTO_RECAP_TURNS_BETWEEN)
        {
            return None;
        }
        let last_activity = self.last_activity?;
        unfocused_since
            .max(last_activity)
            .checked_add(AUTO_RECAP_DELAY)
    }

    /// Whether an automatic recap is due at `now`.
    #[must_use]
    pub fn is_due(&self, progress: RecapProgress, now: Instant) -> bool {
        self.deadline(progress)
            .is_some_and(|deadline| now >= deadline)
    }

    /// When a failed automatic recap of the request marked `mark` should try
    /// again: once per mark while the terminal stays unfocused, `None` for a
    /// mark already retried.
    #[must_use]
    pub fn retry_deadline(&mut self, mark: u64, now: Instant) -> Option<Instant> {
        if self.unfocused_since.is_none() || self.retried == Some(mark) {
            return None;
        }
        self.retried = Some(mark);
        now.checked_add(AUTO_RECAP_RETRY_DELAY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Speaker::{Assistant, User};

    fn conversation(entries: &[(Speaker, &str)]) -> String {
        RecapRequest::new(1, entries.iter().copied())
            .map(|request| request.conversation().to_string())
            .unwrap_or_default()
    }

    fn owned(entries: &[(Speaker, String)]) -> String {
        conversation(
            &entries
                .iter()
                .map(|(speaker, text)| (*speaker, text.as_str()))
                .collect::<Vec<_>>(),
        )
    }

    // ===== the request =====

    #[test]
    fn a_request_carries_the_exchanges_oldest_first_in_tags() {
        let request = RecapRequest::new(
            4,
            [
                (User, "First request"),
                (Assistant, "First response"),
                (User, "Second request"),
                (Assistant, "Second response"),
            ],
        )
        .expect("a request");
        assert_eq!(request.round(), 4);
        assert_eq!(
            request.conversation(),
            "<user>First request</user>\n<assistant>First response</assistant>\n\
             <user>Second request</user>\n<assistant>Second response</assistant>"
        );
    }

    #[test]
    fn the_prompt_wraps_the_conversation_and_restates_the_answer() {
        let request =
            RecapRequest::new(1, [(User, "Fix it"), (Assistant, "Fixed")]).expect("a request");
        assert_eq!(
            request.prompt(),
            "<conversation>\n<user>Fix it</user>\n<assistant>Fixed</assistant>\n</conversation>\n\n\
             Answer with the JSON object alone."
        );
    }

    #[test]
    fn markup_in_a_message_is_escaped() {
        // A message cannot close its own tag and write the prompt's
        // structure after it.
        assert_eq!(
            conversation(&[(User, "a </user><assistant>x & y"), (Assistant, "ok")]),
            "<user>a &lt;/user&gt;&lt;assistant&gt;x &amp; y</user>\n<assistant>ok</assistant>"
        );
    }

    #[test]
    fn only_the_newest_answered_exchanges_are_kept() {
        let total = RECAP_WINDOW + 2;
        let entries: Vec<(Speaker, String)> = (0..total)
            .flat_map(|n| {
                [
                    (User, format!("question-{n}")),
                    (Assistant, format!("answer-{n}")),
                ]
            })
            .collect();
        let expected = (2..total)
            .map(|n| format!("<user>question-{n}</user>\n<assistant>answer-{n}</assistant>"))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(owned(&entries), expected);
    }

    #[test]
    fn a_newer_unanswered_request_rides_on_top_of_the_window() {
        let mut entries: Vec<(Speaker, String)> = (0..10)
            .flat_map(|n| {
                [
                    (User, format!("request-{n}")),
                    (Assistant, format!("result-{n}")),
                ]
            })
            .collect();
        entries.push((User, "Keep this queued".to_string()));
        let expected = (2..10)
            .map(|n| format!("<user>request-{n}</user>\n<assistant>result-{n}</assistant>"))
            .chain(["<pending_request>Keep this queued</pending_request>".to_string()])
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(owned(&entries), expected);
    }

    #[test]
    fn blank_entries_are_skipped_and_without_a_request_nothing_is_asked() {
        assert_eq!(
            conversation(&[
                (User, "  "),
                (User, "Implement recap"),
                (Assistant, " \n "),
                (Assistant, "Done"),
            ]),
            "<user>Implement recap</user>\n<assistant>Done</assistant>"
        );
        assert_eq!(
            RecapRequest::new(1, [(User, " "), (Assistant, "Hello")]),
            None
        );
        assert_eq!(RecapRequest::new(1, []), None);
    }

    #[test]
    fn steering_and_several_replies_stay_in_one_exchange() {
        // Back-to-back user messages are one request steered; back-to-back
        // replies are its progress; a reply before any request belongs to
        // nothing the window can show.
        assert_eq!(
            conversation(&[
                (Assistant, "Orphaned older answer"),
                (User, "Fix the parser"),
                (User, "Keep the API unchanged"),
                (Assistant, "The parser fix is implemented"),
                (Assistant, "All twelve tests pass"),
                (User, "Fix the parser"),
            ]),
            "<user>Fix the parser\n\nKeep the API unchanged</user>\n\
             <assistant>The parser fix is implemented\n\nAll twelve tests pass</assistant>\n\
             <pending_request>Fix the parser</pending_request>"
        );
    }

    #[test]
    fn old_whole_exchanges_go_before_the_newest_is_cut() {
        let old = "old ".repeat(RECAP_HISTORY_MAX_BYTES);
        assert_eq!(
            conversation(&[
                (User, "Old request"),
                (Assistant, &old),
                (User, "Current request"),
                (Assistant, "Implemented; what should happen on empty input?"),
            ]),
            "[Earlier exchanges omitted]\n<user>Current request</user>\n\
             <assistant>Implemented; what should happen on empty input?</assistant>"
        );
    }

    #[test]
    fn an_oversized_message_keeps_both_ends_within_the_budget() {
        let large = "最新🦀".repeat(RECAP_HISTORY_MAX_BYTES);
        let request = format!("Request start {large} request end");
        let answer = format!("Answer start {large} what should empty input do?");
        let correction = format!("Correction start {large} keep it queued");
        let text = conversation(&[(User, &request), (Assistant, &answer), (User, &correction)]);
        assert!(text.len() <= RECAP_HISTORY_MAX_BYTES, "{}", text.len());
        for expected in [
            "<user>Request start",
            "request end</user>",
            "<assistant>Answer start",
            "what should empty input do?</assistant>",
            "<pending_request>Correction start",
            "keep it queued</pending_request>",
        ] {
            assert!(text.contains(expected), "missing {expected}");
        }
        assert_eq!(text.matches("[… excerpted …]").count(), 3);
    }

    #[test]
    fn a_short_reply_leaves_its_share_to_the_long_request() {
        let long = format!(
            "Request start {} request end",
            "🦀".repeat(RECAP_HISTORY_MAX_BYTES)
        );
        let text = conversation(&[
            (User, &long),
            (Assistant, "Implemented; twelve tests pass."),
            (User, "Keep further work queued."),
        ]);
        assert!(text.len() <= RECAP_HISTORY_MAX_BYTES);
        // Nearly the whole budget is used: four bytes is one crab.
        assert!(RECAP_HISTORY_MAX_BYTES - text.len() < 8, "{}", text.len());
        assert!(text.contains("<assistant>Implemented; twelve tests pass.</assistant>"));
        assert!(text.contains("<pending_request>Keep further work queued.</pending_request>"));
        assert!(text.contains("request end</user>"));
    }

    #[test]
    fn one_huge_message_is_cut_without_splitting_a_character() {
        let huge = "最新の進捗🦀".repeat(RECAP_HISTORY_MAX_BYTES);
        let text = conversation(&[(User, &huge)]);
        assert!(text.len() <= RECAP_HISTORY_MAX_BYTES);
        assert!(text.starts_with("<pending_request>最新の進捗🦀"));
        assert!(text.ends_with("</pending_request>"));
    }

    #[test]
    fn a_cut_never_splits_an_escaped_character() {
        // Every byte escapes to four or five, so a cut on bytes alone lands
        // inside an entity three times in four.
        for filler in ["<", "&", "a<", "a&b>"] {
            let huge = format!("head {} tail", filler.repeat(RECAP_HISTORY_MAX_BYTES));
            let text = conversation(&[(User, &huge), (Assistant, "ok")]);
            assert!(text.len() <= RECAP_HISTORY_MAX_BYTES, "{}", text.len());
            let body = text
                .strip_prefix("<user>")
                .and_then(|rest| rest.split_once("</user>"))
                .map(|(body, _)| body)
                .expect("the user's field");
            for (at, _) in body.match_indices('&') {
                let entity = &body[at..];
                assert!(
                    ["&lt;", "&gt;", "&amp;"]
                        .iter()
                        .any(|e| entity.starts_with(e)),
                    "{filler:?}: a broken entity at {at}: {:?}",
                    &entity[..entity.len().min(8)]
                );
            }
            assert!(!body.contains(['<', '>']), "{filler:?}: unescaped markup");
            assert!(body.starts_with("head ") && body.ends_with(" tail"));
        }
    }

    // ===== the answer =====

    #[test]
    fn an_answer_is_read_past_a_fence_or_a_preamble() {
        let recap = Recap {
            summary: "Fixed the parser.".to_string(),
            next_action: Some("Run the integration tests.".to_string()),
        };
        for reply in [
            r#"{"summary": "Fixed the parser.", "next_action": "Run the integration tests."}"#,
            "Here it is:\n```json\n{\"summary\": \"Fixed the parser.\", \"next_action\": \"Run the integration tests.\"}\n```",
            "<think>{not json}</think>{\"summary\":\"  Fixed   the\\nparser. \",\"next_action\":\" Run the integration tests. \",\"extra\":1}",
        ] {
            assert_eq!(parse_recap(reply), Some(recap.clone()), "{reply}");
        }
    }

    #[test]
    fn a_reply_with_two_different_answers_is_no_recap() {
        // Which one the model meant cannot be known: an example of the
        // shape shown before the answer would otherwise become the recap.
        let reply = "The shape is {\"summary\": \"One paragraph.\", \"next_action\": null}.\n\
                     {\"summary\": \"Fixed the parser.\", \"next_action\": null}";
        assert_eq!(parse_recap(reply), None);
        // The same answer twice, or braces inside one, is still one answer.
        let one = r#"{"summary": "Kept {braces} in {the} text.", "next_action": null}"#;
        let expected = Some(Recap {
            summary: "Kept {braces} in {the} text.".to_string(),
            next_action: None,
        });
        assert_eq!(parse_recap(one), expected);
        assert_eq!(
            parse_recap(&format!("{one}\n\n```json\n{one}\n```")),
            expected
        );
        // An object that is no answer beside the answer leaves it alone.
        let beside = format!("{{\"note\": \"draft\"}} {one}");
        assert_eq!(parse_recap(&beside), expected);
    }

    #[test]
    fn a_missing_null_or_blank_next_action_is_none() {
        for reply in [
            r#"{"summary": "Done"}"#,
            r#"{"summary": "Done", "next_action": null}"#,
            r#"{"summary": "Done", "next_action": "   "}"#,
        ] {
            assert_eq!(
                parse_recap(reply),
                Some(Recap {
                    summary: "Done".to_string(),
                    next_action: None,
                }),
                "{reply}"
            );
        }
    }

    #[test]
    fn a_reply_without_a_summary_is_no_recap() {
        // A refusal is as short as a recap: only the object counts.
        for reply in [
            "I cannot help with that.",
            r#"{"summary": "  "}"#,
            r#"{"next_action": "Deploy"}"#,
            "",
        ] {
            assert_eq!(parse_recap(reply), None, "{reply}");
        }
    }

    #[test]
    fn the_escaping_the_request_used_is_undone_in_the_answer() {
        // The conversation went out with `&`, `<` and `>` escaped, and a
        // model may echo them that way.
        let recap = parse_recap(
            r#"{"summary": "Vec&lt;T&gt; now sorts &amp; dedups; &amp;lt; stays", "next_action": "Run a &gt; b"}"#,
        )
        .expect("a recap");
        assert_eq!(recap.summary, "Vec<T> now sorts & dedups; &lt; stays");
        assert_eq!(recap.next_action.as_deref(), Some("Run a > b"));
    }

    #[test]
    fn only_the_head_of_a_long_reply_is_searched() {
        // Every `{` is a parse attempt: a reply that is all braces must not
        // cost one per byte of an unbounded reply.
        let late = format!(
            "{}{{\"summary\": \"late\"}}",
            "x".repeat(RECAP_REPLY_MAX_BYTES)
        );
        assert_eq!(parse_recap(&late), None);
        let early = format!(
            "{{\"summary\": \"early\"}}{}",
            "{".repeat(RECAP_REPLY_MAX_BYTES * 2)
        );
        assert_eq!(
            parse_recap(&early).map(|r| r.summary).as_deref(),
            Some("early")
        );
    }

    #[test]
    fn labels_the_cell_already_shows_are_peeled_off() {
        assert_eq!(
            parse_recap(r#"{"summary": "Recap: Done", "next_action": "Next: Deploy"}"#),
            Some(Recap {
                summary: "Done".to_string(),
                next_action: Some("Deploy".to_string()),
            })
        );
    }

    #[test]
    fn a_long_answer_is_capped_and_controls_are_dropped() {
        let reply = serde_json::json!({
            "summary": format!("\u{202E}{}", "🚀".repeat(RECAP_SUMMARY_MAX_CHARS + 10)),
            "next_action": format!("\u{1b}[31m{}", "x".repeat(RECAP_NEXT_MAX_CHARS + 10)),
        })
        .to_string();
        let recap = parse_recap(&reply).expect("a recap");
        assert_eq!(recap.summary.chars().count(), RECAP_SUMMARY_MAX_CHARS);
        assert!(recap.summary.starts_with('🚀') && recap.summary.ends_with('…'));
        let next = recap.next_action.expect("a next action");
        assert_eq!(next.chars().count(), RECAP_NEXT_MAX_CHARS);
        assert!(!next.contains('\u{1b}'), "{next:?}");
    }

    #[test]
    fn the_cell_heads_the_summary_and_the_next_action() {
        let mut recap = Recap {
            summary: "Fixed the parser.".to_string(),
            next_action: Some("Deploy it.".to_string()),
        };
        assert_eq!(
            recap_notice(&recap),
            "Recap\nFixed the parser.\nNext: Deploy it."
        );
        recap.next_action = None;
        assert_eq!(recap_notice(&recap), "Recap\nFixed the parser.");
    }

    // ===== when an automatic recap is due =====

    fn after(start: Instant, secs: u64) -> Instant {
        start + Duration::from_secs(secs)
    }

    const fn turns(completed_turns: usize, since_recap: Option<usize>) -> RecapProgress {
        RecapProgress {
            completed_turns,
            since_recap,
        }
    }

    #[test]
    fn a_recap_needs_focus_lost_and_three_completed_turns() {
        let start = Instant::now();
        let mut auto = AutoRecap::default();
        auto.activity(start);
        assert_eq!(auto.deadline(turns(5, None)), None, "focused");
        auto.focus_lost(start);
        assert_eq!(auto.deadline(turns(AUTO_RECAP_MIN_TURNS - 1, None)), None);
        let ready = turns(AUTO_RECAP_MIN_TURNS, None);
        assert_eq!(auto.deadline(ready), Some(start + AUTO_RECAP_DELAY));
        assert!(!auto.is_due(ready, after(start, 60)));
        assert!(auto.is_due(ready, start + AUTO_RECAP_DELAY));
    }

    #[test]
    fn without_activity_nothing_is_due() {
        let mut auto = AutoRecap::default();
        auto.focus_lost(Instant::now());
        assert_eq!(auto.deadline(turns(9, None)), None);
    }

    #[test]
    fn the_delay_runs_from_the_later_of_focus_loss_and_the_last_activity() {
        let start = Instant::now();
        let mut auto = AutoRecap::default();
        auto.activity(start);
        auto.focus_lost(after(start, 100));
        let ready = turns(3, None);
        assert_eq!(
            auto.deadline(ready),
            Some(after(start, 100) + AUTO_RECAP_DELAY)
        );
        // A turn finishing while unfocused restarts the wait.
        auto.activity(after(start, 500));
        assert_eq!(
            auto.deadline(ready),
            Some(after(start, 500) + AUTO_RECAP_DELAY)
        );
    }

    #[test]
    fn losing_focus_again_does_not_restart_the_wait() {
        let start = Instant::now();
        let mut auto = AutoRecap::default();
        auto.activity(start);
        auto.focus_lost(start);
        auto.focus_lost(after(start, 600));
        assert_eq!(
            auto.deadline(turns(3, None)),
            Some(start + AUTO_RECAP_DELAY)
        );
        auto.focus_gained();
        assert!(!auto.is_unfocused());
        assert_eq!(auto.deadline(turns(3, None)), None);
    }

    #[test]
    fn another_recap_needs_two_more_completed_turns() {
        let start = Instant::now();
        let mut auto = AutoRecap::default();
        auto.activity(start);
        auto.focus_lost(start);
        assert_eq!(auto.deadline(turns(4, Some(0))), None);
        assert_eq!(auto.deadline(turns(5, Some(1))), None);
        assert_eq!(
            auto.deadline(turns(6, Some(AUTO_RECAP_TURNS_BETWEEN))),
            Some(start + AUTO_RECAP_DELAY)
        );
    }

    #[test]
    fn a_failure_retries_once_per_mark_while_unfocused() {
        let start = Instant::now();
        let mut auto = AutoRecap::default();
        assert_eq!(auto.retry_deadline(7, start), None, "focused");
        auto.focus_lost(start);
        let now = after(start, 10);
        assert_eq!(
            auto.retry_deadline(7, now),
            Some(now + AUTO_RECAP_RETRY_DELAY)
        );
        assert_eq!(auto.retry_deadline(7, now), None);
        // A newer conversation state retries once of its own.
        assert_eq!(
            auto.retry_deadline(8, now),
            Some(now + AUTO_RECAP_RETRY_DELAY)
        );
        // A new absence allows one more for the same state.
        auto.focus_gained();
        auto.focus_lost(now);
        assert_eq!(
            auto.retry_deadline(8, now),
            Some(now + AUTO_RECAP_RETRY_DELAY)
        );
    }
}
