//! A pure Server-Sent-Events frame parser (`docs/extensions/mcp.md`) — shared by the
//! streamable-HTTP response drain and the legacy HTTP+SSE stream, and tested
//! without a socket. Feed it lines (or raw chunks) as they arrive; it yields
//! complete events at each blank-line boundary.
//!
//! The subset of the SSE spec both MCP transports need: `event:` names,
//! multi-line `data:` accumulation (joined with `\n`), comment (`:`) and
//! unknown-field lines ignored, and the optional single leading space after
//! the colon stripped. `id:` and `retry:` say from where and when the rest of
//! a stream is asked for ([`SseParser::last_id`], [`SseParser::retry`]).
//!
//! An event's data is bounded. The transports bound each line where they
//! read it, and the lines an event gathers until the blank one that ends it
//! are bounded here ([`EventTooLarge`]): a server sending `data:` lines
//! without end must not grow the process without end.

use std::time::Duration;

/// The longest event id that is kept: it goes back to the server in a
/// request header, where a longer one would be refused.
const MAX_ID_BYTES: usize = 4096;

/// One complete SSE event: its `event:` name (`message` when the stream
/// didn't name one — the SSE default) and the joined `data:` payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: String,
    pub data: String,
}

/// An event whose data ran past the parser's limit. The event is let go,
/// and the rest of it passed over until the blank line that ends it — the
/// next event reads as usual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventTooLarge {
    /// The most an event's data may hold, in bytes.
    pub limit: usize,
}

/// The incremental parser: push lines, collect events.
#[derive(Debug)]
pub struct SseParser {
    event: Option<String>,
    /// The event's data so far — its `data:` lines and a `\n` between each
    /// two — gathered as one string, so what it holds is what the limit
    /// counts: a line apiece would keep a `String` for each empty one.
    data: String,
    /// Whether a `data:` line was read for the event: the first may be
    /// empty, and the next one is still joined to it.
    has_data: bool,
    /// The most `data` may hold.
    limit: usize,
    /// The event being read went past `limit` and is being passed over.
    passing_over: bool,
    /// The id the event being read gives the stream, which is its place once
    /// the event is whole: empty for none.
    next_id: Option<String>,
    last_id: Option<String>,
    retry: Option<Duration>,
    /// Carry for a chunk that ended mid-line ([`push_chunk`](Self::push_chunk)).
    partial: String,
    /// Has a line been seen — the stream's first may open on a byte-order
    /// mark, which the SSE spec strips.
    started: bool,
}

impl SseParser {
    /// A parser whose events may carry at most `limit` bytes of data.
    #[must_use]
    pub fn new(limit: usize) -> Self {
        Self {
            event: None,
            data: String::new(),
            has_data: false,
            limit,
            passing_over: false,
            next_id: None,
            last_id: None,
            retry: None,
            partial: String::new(),
            started: false,
        }
    }

    /// Where the stream got to: the id of the last event read to its end, or
    /// of the last one before it that had any. What a server that lets a
    /// stream be taken up is asked to go on after. Empty once the server took
    /// it back, and `None` while it has named none.
    #[must_use]
    pub fn last_id(&self) -> Option<&str> {
        self.last_id.as_deref()
    }

    /// How long the server last said to wait before the stream is asked for
    /// again.
    #[must_use]
    pub const fn retry(&self) -> Option<Duration> {
        self.retry
    }

    /// Feed one **line** (no trailing newline). Returns the completed event
    /// when this line was the blank separator ending one.
    ///
    /// # Errors
    /// [`EventTooLarge`] when this line takes the event's data past the
    /// limit.
    pub fn push_line(&mut self, line: &str) -> Result<Option<SseEvent>, EventTooLarge> {
        // A CR left by a CRLF split is not content, and neither is a
        // byte-order mark opening the stream.
        let line = line.strip_suffix('\r').unwrap_or(line);
        let line = if self.started {
            line
        } else {
            self.started = true;
            line.strip_prefix('\u{feff}').unwrap_or(line)
        };
        if line.is_empty() {
            if self.next_id.is_some() {
                self.last_id = self.next_id.take();
            }
            if std::mem::take(&mut self.passing_over) {
                return Ok(None);
            }
            return Ok(self.take_event());
        }
        // The rest of an event let go, and a comment, are ignored.
        if self.passing_over || line.starts_with(':') {
            return Ok(None);
        }
        let (field, value) = match line.split_once(':') {
            Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
            None => (line, ""),
        };
        match field {
            "event" => self.event = Some(value.to_string()),
            "data" => {
                let bytes = self
                    .data
                    .len()
                    .saturating_add(usize::from(self.has_data))
                    .saturating_add(value.len());
                if bytes > self.limit {
                    self.event = None;
                    self.data = String::new();
                    self.has_data = false;
                    self.passing_over = true;
                    return Err(EventTooLarge { limit: self.limit });
                }
                if self.has_data {
                    self.data.push('\n');
                }
                self.data.push_str(value);
                self.has_data = true;
            }
            // One that can't be sent back is no place to go on from.
            "id" => {
                let sendable = value.len() <= MAX_ID_BYTES
                    && value.bytes().all(|byte| matches!(byte, b' '..=b'~'));
                self.next_id = Some(if sendable { value } else { "" }.to_string());
            }
            "retry" if value.bytes().all(|byte| byte.is_ascii_digit()) => {
                self.retry = value.parse().map(Duration::from_millis).ok().or(self.retry);
            }
            _ => {}
        }
        Ok(None)
    }

    /// Feed a raw **chunk** (any split point). Returns every event completed
    /// within it; a trailing partial line is carried to the next push.
    ///
    /// # Errors
    /// [`EventTooLarge`] when a line of the chunk takes an event past the
    /// limit. The events the chunk completed before it are let go with it,
    /// and the rest of the chunk is read by the next push.
    pub fn push_chunk(&mut self, chunk: &str) -> Result<Vec<SseEvent>, EventTooLarge> {
        let mut events = Vec::new();
        let mut buffer = std::mem::take(&mut self.partial);
        buffer.push_str(chunk);
        let mut start = 0;
        while let Some(nl) = buffer[start..].find('\n') {
            let pushed = self.push_line(&buffer[start..start + nl]);
            start += nl + 1;
            match pushed {
                Ok(Some(event)) => events.push(event),
                Ok(None) => {}
                Err(too_large) => {
                    self.partial = buffer[start..].to_string();
                    return Err(too_large);
                }
            }
        }
        self.partial = buffer[start..].to_string();
        Ok(events)
    }

    /// The bytes the event being read holds on the heap for its data.
    #[cfg(test)]
    fn retained_bytes(&self) -> usize {
        self.data.capacity()
    }

    /// The pending event, if any data accumulated — the blank-line flush.
    fn take_event(&mut self) -> Option<SseEvent> {
        if !self.has_data && self.event.is_none() {
            return None;
        }
        self.has_data = false;
        let data = std::mem::take(&mut self.data);
        let event = self.event.take().unwrap_or_else(|| "message".to_string());
        // A name with no data is dispatchable per spec, but neither MCP
        // transport sends one — treat it as noise rather than surfacing an
        // empty frame the JSON parse would then reject.
        if data.is_empty() {
            return None;
        }
        Some(SseEvent { event, data })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A parser with room for any event these tests send.
    fn parser() -> SseParser {
        SseParser::new(usize::MAX)
    }

    /// A stream may open on a UTF-8 byte-order mark, which the SSE spec
    /// strips — kept, it made the first field `\u{feff}event` and the
    /// legacy transport's `endpoint` event never arrived.
    #[test]
    fn a_leading_byte_order_mark_is_not_part_of_the_first_field() {
        let mut parser = parser();
        assert_eq!(parser.push_line("\u{feff}event: endpoint"), Ok(None));
        assert_eq!(parser.push_line("data: /messages"), Ok(None));
        assert_eq!(
            parser.push_line(""),
            Ok(Some(SseEvent {
                event: "endpoint".to_string(),
                data: "/messages".to_string(),
            }))
        );
        // Only the stream's first line: a mark later on is content.
        assert_eq!(parser.push_line("data: \u{feff}x"), Ok(None));
        assert_eq!(parser.push_line("").unwrap().unwrap().data, "\u{feff}x");
    }

    #[test]
    fn a_data_line_and_a_blank_complete_an_event() {
        let mut p = parser();
        assert_eq!(p.push_line("data: {\"a\":1}"), Ok(None));
        assert_eq!(
            p.push_line(""),
            Ok(Some(SseEvent {
                event: "message".to_string(),
                data: "{\"a\":1}".to_string(),
            }))
        );
    }

    #[test]
    fn named_events_and_multi_line_data_join() {
        let mut p = parser();
        p.push_line("event: endpoint").unwrap();
        p.push_line("data: /messages?session=1").unwrap();
        let ev = p.push_line("").unwrap().unwrap();
        assert_eq!(ev.event, "endpoint");
        assert_eq!(ev.data, "/messages?session=1");

        p.push_line("data: line one").unwrap();
        p.push_line("data: line two").unwrap();
        assert_eq!(p.push_line("").unwrap().unwrap().data, "line one\nline two");
    }

    #[test]
    fn comments_ids_and_crlf_are_tolerated() {
        let mut p = parser();
        p.push_line(": keep-alive").unwrap();
        p.push_line("id: 42").unwrap();
        p.push_line("retry: 100").unwrap();
        p.push_line("data: x\r").unwrap();
        let ev = p.push_line("\r").unwrap().unwrap();
        assert_eq!(ev.data, "x");
        // The bare blank after an already-flushed event yields nothing.
        assert_eq!(p.push_line(""), Ok(None));
    }

    #[test]
    fn chunks_reassemble_across_arbitrary_splits() {
        let mut p = parser();
        let mut got = Vec::new();
        for chunk in ["data: hel", "lo\n\nda", "ta: world\n", "\n"] {
            got.extend(p.push_chunk(chunk).unwrap());
        }
        assert_eq!(
            got.iter().map(|e| e.data.as_str()).collect::<Vec<_>>(),
            ["hello", "world"]
        );
    }

    #[test]
    fn a_value_keeps_extra_colons_and_only_one_leading_space() {
        let mut p = parser();
        p.push_line("data: https://a/b?c=d").unwrap();
        assert_eq!(p.push_line("").unwrap().unwrap().data, "https://a/b?c=d");
        p.push_line("data:  two spaces").unwrap();
        assert_eq!(p.push_line("").unwrap().unwrap().data, " two spaces");
    }

    /// An event's data is bounded, its lines and the `\n` between each two
    /// counted: an event at the limit is kept, and the line that takes one
    /// past it is refused. That event is let go, name and all, and the rest
    /// of it passed over until the blank line that ends it — the next event
    /// reads as usual.
    #[test]
    fn an_event_past_the_limit_is_let_go_and_the_next_one_reads() {
        let mut p = SseParser::new(9);
        assert_eq!(p.push_line("data: 1234"), Ok(None));
        assert_eq!(p.push_line("data: 5678"), Ok(None));
        assert_eq!(p.push_line("").unwrap().unwrap().data, "1234\n5678");
        assert_eq!(p.push_line("event: big"), Ok(None));
        assert_eq!(p.push_line("data: 1234"), Ok(None));
        assert_eq!(p.push_line("data: 56789"), Err(EventTooLarge { limit: 9 }));
        assert_eq!(p.push_line("data: more of it"), Ok(None));
        assert_eq!(p.push_line(""), Ok(None), "the event let go ends here");
        assert_eq!(p.push_line("data: next"), Ok(None));
        assert_eq!(
            p.push_line(""),
            Ok(Some(SseEvent {
                event: "message".to_string(),
                data: "next".to_string(),
            })),
            "its name went with it"
        );
        // One line past the limit on its own is refused too.
        assert_eq!(
            p.push_line("data: 0123456789"),
            Err(EventTooLarge { limit: 9 })
        );
        assert_eq!(p.push_line(""), Ok(None));
    }

    /// A chunk that takes an event past the limit is refused, and the part
    /// of it after the refused line is read by the next push.
    #[test]
    fn a_chunk_past_the_limit_is_refused_and_its_rest_read_next() {
        let mut p = SseParser::new(4);
        assert_eq!(
            p.push_chunk("data: 12345\ndata: x\n\ndata: ok\n"),
            Err(EventTooLarge { limit: 4 })
        );
        assert_eq!(
            p.push_chunk("\n").unwrap(),
            [SseEvent {
                event: "message".to_string(),
                data: "ok".to_string(),
            }]
        );
    }

    /// The bound is on what an event holds, not only on the bytes it
    /// counts: an event of empty `data:` lines — a byte each, the `\n`
    /// between two — must not keep a line's bookkeeping for every byte.
    #[test]
    fn an_event_of_empty_data_lines_holds_about_what_it_counts() {
        let limit = 1 << 20;
        let mut p = SseParser::new(limit);
        for _ in 0..limit - 1 {
            assert_eq!(p.push_line("data:"), Ok(None));
        }
        assert!(
            p.retained_bytes() <= 2 * limit,
            "{} bytes held for an event of {limit} bytes",
            p.retained_bytes()
        );
        let event = p.push_line("").unwrap().unwrap();
        assert_eq!(event.data, "\n".repeat(limit - 2));
    }

    /// A place is known once the event that names it is read to its end, and
    /// one that brings nothing names it too: that is how a server says where
    /// a stream it is about to close can be taken up.
    #[test]
    fn the_place_a_stream_got_to_is_its_last_whole_events() {
        let mut p = parser();
        let mut after = |lines: &[&str]| {
            for line in lines {
                p.push_line(line).unwrap();
            }
            p.last_id().map(str::to_string)
        };
        assert_eq!(after(&["data: x", ""]), None);
        assert_eq!(after(&["id: s_0", "data: ", ""]).as_deref(), Some("s_0"));
        assert_eq!(after(&["id: s_1", "data: x"]).as_deref(), Some("s_0"));
        assert_eq!(after(&[""]).as_deref(), Some("s_1"));
        // It stands for the events after it that have none.
        assert_eq!(after(&["data: y", ""]).as_deref(), Some("s_1"));
        // An empty one takes it back, and so does one that can't be sent.
        assert_eq!(after(&["id", "data: z", ""]).as_deref(), Some(""));
        let long = format!("id: {}", "x".repeat(MAX_ID_BYTES + 1));
        for unusable in ["id: a\0b", "id: a\tb", "id: é", long.as_str()] {
            let place = after(&["id: ok", "", unusable, ""]);
            assert_eq!(place.as_deref(), Some(""), "{unusable:.12}");
        }
    }

    #[test]
    fn a_stream_says_when_to_come_back() {
        let mut p = parser();
        assert_eq!(p.retry(), None);
        for (line, wait) in [
            ("retry: 1500", 1500),
            ("retry: soon", 1500),
            ("retry: -1", 1500),
            ("retry: +5", 1500),
            ("retry:", 1500),
            ("retry: 99999999999999999999999", 1500),
            ("retry:0", 0),
        ] {
            p.push_line(line).unwrap();
            assert_eq!(p.retry(), Some(Duration::from_millis(wait)), "{line}");
        }
    }
}
