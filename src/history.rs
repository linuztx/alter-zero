//! Cross-session input-history file — the pure core (see
//! `docs/input/history-persistence.md`).
//!
//! The composer's ↑/↓ recall and Ctrl+R reverse search read
//! [`InputHistory::entries`]; to make them span sessions we persist every
//! submitted input to an append-only JSONL file and seed `entries` from it at
//! startup. This module owns *only* the on-disk format — one codex-shaped JSON
//! object per line:
//!
//! ```text
//! {"session_id":"<id>","ts":<unix_seconds>,"text":"<message>"}
//! ```
//!
//! serde lives on this module's **own** record type; the `app` types stay
//! serde-free (the `session` module's convention). Every impurity — the path,
//! the clock for `ts`, the reads/appends/compaction — lives at the boundary in
//! `main.rs` (`InputHistoryStore`), which injects ids/timestamps into these
//! pure functions (the `set_clock` pattern).
//!
//! [`InputHistory::entries`]: crate::app::InputHistory

use std::collections::VecDeque;
use std::io::{self, BufRead, Write};

use serde::{Deserialize, Serialize};

/// One history line on disk — codex's `HistoryEntry` schema. `session_id`/`ts`
/// are recorded for the file's self-description and codex interop; the app never
/// reads them back (only `text` seeds `entries`). Unknown extra fields are
/// ignored on parse (serde's default), so a file a future build wrote still
/// loads — the forward-compatibility contract, like `session`'s reader.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct HistoryRecord {
    session_id: String,
    ts: u64,
    text: String,
}

/// Serialize one entry as a single JSONL line (no trailing newline — the caller
/// adds it). serde_json escapes embedded newlines/quotes, so a multi-line draft
/// (Shift+Enter) or a `"`-containing message is still **one physical line**,
/// keeping the file valid JSON-Lines. Infallible: the record is plain owned
/// data, so serialization cannot fail (mirrors `session::meta_line`).
#[must_use]
pub fn history_line(session_id: &str, ts: u64, text: &str) -> String {
    let record = HistoryRecord {
        session_id: session_id.to_string(),
        ts,
        text: text.to_string(),
    };
    // A struct of owned String/u64 always serializes; fall back to an empty
    // object on the impossible error rather than panicking the recorder.
    serde_json::to_string(&record).unwrap_or_else(|_| "{}".to_string())
}

/// [`HistoryRecord`] borrowing its texts — what [`write_history_line`]
/// serializes: the same bytes, without copying the entry first.
#[derive(Serialize)]
struct HistoryRecordRef<'a> {
    session_id: &'a str,
    ts: u64,
    text: &'a str,
}

/// [`history_line`] serialized straight into `out`, its newline included —
/// the compaction's writer, so rewriting the file never builds it in memory
/// first (`docs/performance/memory.md`). The same bytes as [`history_line`] and a `\n`.
pub fn write_history_line(
    out: &mut impl Write,
    session_id: &str,
    ts: u64,
    text: &str,
) -> io::Result<()> {
    let record = HistoryRecordRef {
        session_id,
        ts,
        text,
    };
    serde_json::to_writer(&mut *out, &record)?;
    out.write_all(b"\n")
}

/// What the startup load keeps of a history file ([`read_history_tail`]): its
/// newest texts, and how many it held in all — the count that decides
/// whether the file wants compacting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryTail {
    /// The newest texts, at most the `keep` asked for, **oldest-first** (the
    /// order [`InputHistory::seed`] wants).
    ///
    /// [`InputHistory::seed`]: crate::app::InputHistory::seed
    pub texts: Vec<String>,
    /// Every text the file held, kept or not.
    pub total: usize,
}

/// Read a history file a line at a time, keeping only its newest `keep`
/// texts — the startup load, which so holds one line of the file and the
/// entries it keeps, never the whole file and never every entry in it
/// (`docs/input/history-persistence.md`, `docs/performance/memory.md`). Blank lines, lines that
/// don't parse as a `HistoryRecord`, and records whose `text` is empty are
/// skipped — a torn last line, a future-version line, or a hand-edited empty
/// entry never breaks the load or seeds a blank recall entry (codex's
/// forward-compatible reader; `record` never writes an empty text, but a
/// hand-edited/future file could). Each line's bytes are lossy-decoded on
/// their own, which is decoding the whole file: no UTF-8 sequence, valid or
/// not, spans a newline byte, so a torn or interleaved append's bad bytes
/// cost only their own line. A read that fails fails the load.
pub fn read_history_tail(mut reader: impl BufRead, keep: usize) -> io::Result<HistoryTail> {
    let mut texts = VecDeque::new();
    let mut total = 0;
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        let Some(text) = entry_text(&String::from_utf8_lossy(&line)) else {
            continue;
        };
        total += 1;
        texts.push_back(text);
        if texts.len() > keep {
            texts.pop_front();
        }
    }
    Ok(HistoryTail {
        texts: texts.into(),
        total,
    })
}

/// The text one line of a history file records: the line as [`str::lines`]
/// yields it (its `\n` dropped, then a `\r` before that), parsed — `None` for
/// a blank line, one that isn't a record, or an empty text.
fn entry_text(line: &str) -> Option<String> {
    let line = line
        .strip_suffix('\n')
        .map_or(line, |line| line.strip_suffix('\r').unwrap_or(line));
    if line.trim().is_empty() {
        return None;
    }
    let record = serde_json::from_str::<HistoryRecord>(line).ok()?;
    (!record.text.is_empty()).then_some(record.text)
}

/// Parse a whole file's contents into the recorded texts, **oldest-first** —
/// [`read_history_tail`] over a string, every text kept.
#[must_use]
pub fn parse_history(contents: &str) -> Vec<String> {
    read_history_tail(contents.as_bytes(), usize::MAX)
        .expect("reading a string cannot fail")
        .texts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_line_round_trips_through_parse() {
        let line = history_line("sess-1", 1_700_000_000, "cargo test");
        let texts = parse_history(&line);
        assert_eq!(texts, ["cargo test"]);
    }

    #[test]
    fn a_multiline_text_stays_one_physical_line_and_round_trips() {
        let text = "first line\nsecond line";
        let line = history_line("s", 1, text);
        assert!(
            !line.contains('\n'),
            "the serialized line must have no raw newline (JSONL stays one line per record)"
        );
        assert_eq!(parse_history(&line), [text]);
    }

    #[test]
    fn quotes_and_unicode_round_trip() {
        let text = r#"say "hi" — café 日本語"#;
        let line = history_line("s", 1, text);
        assert!(!line.contains('\n'));
        assert_eq!(parse_history(&line), [text]);
    }

    #[test]
    fn parse_preserves_order_oldest_first() {
        let mut file = String::new();
        for (i, t) in ["one", "two", "three"].iter().enumerate() {
            file.push_str(&history_line("s", i as u64, t));
            file.push('\n');
        }
        assert_eq!(parse_history(&file), ["one", "two", "three"]);
    }

    #[test]
    fn blank_and_malformed_lines_are_skipped() {
        let file = format!(
            "{}\n\n   \nnot json at all\n{{\"missing\":\"fields\"}}\n{}\n",
            history_line("s", 1, "kept-a"),
            history_line("s", 2, "kept-b"),
        );
        assert_eq!(parse_history(&file), ["kept-a", "kept-b"]);
    }

    #[test]
    fn an_empty_text_record_is_dropped() {
        // `record` never writes an empty text, but a hand-edited or future file
        // could carry one — it is not a recallable entry (a blank ↑ recall).
        let file = format!(
            "{}\n{}\n{}\n",
            history_line("s", 1, "kept"),
            r#"{"session_id":"s","ts":2,"text":""}"#,
            history_line("s", 3, "also"),
        );
        assert_eq!(parse_history(&file), ["kept", "also"]);
    }

    #[test]
    fn unknown_extra_fields_still_parse() {
        // A future build may add fields; serde ignores unknown keys by default.
        let line = r#"{"session_id":"s","ts":1,"text":"hello","future":42}"#;
        assert_eq!(parse_history(line), ["hello"]);
    }

    #[test]
    fn empty_input_is_empty() {
        assert!(parse_history("").is_empty());
        assert!(parse_history("\n\n  \n").is_empty());
    }

    #[test]
    fn a_torn_last_line_without_a_newline_does_not_break_earlier_entries() {
        // The newest append lost its trailing bytes (a torn write): the good
        // earlier line still loads, the torn tail is skipped.
        let file = format!(
            "{}\n{{\"session_id\":\"s\",\"ts\":2,\"te",
            history_line("s", 1, "good")
        );
        assert_eq!(parse_history(&file), ["good"]);
    }

    // ===== the startup load, line by line (docs/input/history-persistence.md) =====

    /// The load as it was before [`read_history_tail`]: the whole file read
    /// and lossy-decoded at once, every entry parsed, then all but the newest
    /// `keep` drained — the oracle the line reader is held to. Returns the
    /// kept texts and how many the file held.
    fn whole_file(bytes: &[u8], keep: usize) -> (Vec<String>, usize) {
        let contents = String::from_utf8_lossy(bytes);
        let mut texts: Vec<String> = contents
            .lines()
            .filter(|line| !line.trim().is_empty())
            .filter_map(|line| serde_json::from_str::<HistoryRecord>(line).ok())
            .map(|record| record.text)
            .filter(|text| !text.is_empty())
            .collect();
        let total = texts.len();
        if texts.len() > keep {
            texts.drain(..texts.len() - keep);
        }
        (texts, total)
    }

    /// The line reader keeps what the whole-file load kept, counts what it
    /// counted, and reads the same through a buffer one byte wide.
    fn assert_tail_matches(bytes: &[u8], keep: usize) {
        let (texts, total) = whole_file(bytes, keep);
        let tail = read_history_tail(bytes, keep).expect("a slice reads");
        assert_eq!((&tail.texts, tail.total), (&texts, total), "{bytes:?}");
        let trickled = std::io::BufReader::with_capacity(1, bytes);
        let tail = read_history_tail(trickled, keep).expect("a slice reads");
        assert_eq!((&tail.texts, tail.total), (&texts, total), "{bytes:?}");
    }

    /// One history line of `text`, newline included, as bytes.
    fn entry(text: &str) -> Vec<u8> {
        let mut line = history_line("s", 1, text).into_bytes();
        line.push(b'\n');
        line
    }

    #[test]
    fn the_line_reader_keeps_what_the_whole_file_load_kept() {
        let good = [entry("one"), entry("two"), entry("three")].concat();
        let mut fixtures: Vec<Vec<u8>> = vec![
            Vec::new(),
            b"\n\n  \n".to_vec(),
            good.clone(),
            // A torn last line, with and without a newline after it.
            [good.clone(), br#"{"session_id":"s","ts":2,"te"#.to_vec()].concat(),
            [
                good.clone(),
                b"{\"session_id\":\"s\",\"ts\":2,\"te\n".to_vec(),
            ]
            .concat(),
            // Empty texts, missing and unknown fields, other shapes.
            [
                entry(""),
                br#"{"session_id":"s","ts":1}"#.to_vec(),
                b"\n".to_vec(),
                br#"{"session_id":"s","ts":1,"text":"extra","future":42}"#.to_vec(),
                b"\n[1,2]\nnot json\n".to_vec(),
                br#"{"session_id":"s","ts":"one","text":"bad ts"}"#.to_vec(),
                b"\n".to_vec(),
            ]
            .concat(),
            // CRLF endings, a `\r` with no newline after it, padding.
            [
                b"{\"session_id\":\"s\",\"ts\":1,\"text\":\"crlf\"}\r\n".to_vec(),
                b"  {\"session_id\":\"s\",\"ts\":1,\"text\":\"padded\"}\t\n".to_vec(),
                "\u{3000}\n".as_bytes().to_vec(),
                b"{\"session_id\":\"s\",\"ts\":1,\"text\":\"last\"}\r".to_vec(),
            ]
            .concat(),
        ];
        // Bad bytes: inside a text, as a line of their own, a sequence cut
        // by its newline, and one cut by the end of the file.
        let bad: [&[u8]; 9] = [
            b"\xff",
            b"\xc3",
            b"\xe2\x82",
            b"\xf0\x9f\x98",
            b"\xed\xa0\x80",
            b"\xf4\x90\x80\x80",
            b"\xc0\xaf",
            b"\x80\x80",
            "é".as_bytes(),
        ];
        for bytes in bad {
            let inside = [
                br#"{"session_id":"s","ts":1,"text":"a"#.as_slice(),
                bytes,
                br#"b"}"#,
                b"\n",
            ]
            .concat();
            fixtures.push([good.clone(), inside.clone(), entry("after")].concat());
            fixtures.push([good.clone(), bytes.to_vec(), b"\n".to_vec(), entry("after")].concat());
            fixtures.push([good.clone(), bytes.to_vec()].concat());
            fixtures.push([inside.clone(), bytes.to_vec()].concat());
        }
        for bytes in &fixtures {
            for keep in [0, 1, 2, 3, 10_000] {
                assert_tail_matches(bytes, keep);
            }
        }
    }

    #[test]
    fn the_line_reader_keeps_the_newest_of_an_oversized_file() {
        // Past the cap the oldest go, and the count says how far past it
        // the file had grown (what decides a compaction).
        let bytes: Vec<u8> = (0..300)
            .flat_map(|n| entry(&format!("entry {n}")))
            .collect();
        assert_tail_matches(&bytes, 250);
        assert_tail_matches(&bytes, 299);
        assert_tail_matches(&bytes, 300);
        let tail = read_history_tail(bytes.as_slice(), 250).expect("reads");
        assert_eq!(tail.total, 300);
        assert_eq!(tail.texts.first().map(String::as_str), Some("entry 50"));
        assert_eq!(tail.texts.last().map(String::as_str), Some("entry 299"));
    }

    #[test]
    fn the_line_reader_matches_the_whole_file_load_on_mixed_bytes() {
        // Lines of every kind, with stray bytes of every class between and
        // inside them: decoding line by line is decoding the file, since no
        // UTF-8 sequence — valid or not — ever spans a newline byte.
        let pool: Vec<Vec<u8>> = vec![
            entry("plain"),
            entry("multi\nline"),
            entry("café 日本語 🎉"),
            entry(""),
            b"\n".to_vec(),
            b"\r\n".to_vec(),
            b"garbage\n".to_vec(),
            br#"{"session_id":"s","ts":1,"text":"x","more":{"a":[1]}}"#.to_vec(),
            b"\xff".to_vec(),
            b"\xe2\x82".to_vec(),
            b"\xf0\x9f".to_vec(),
            b"\x80".to_vec(),
            "\u{3000}".as_bytes().to_vec(),
            b"\r".to_vec(),
            br#"{"session_id":"s","ts":1,"text":"a"#.to_vec(),
            br#"b"}"#.to_vec(),
        ];
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = |bound: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            usize::try_from(state % bound as u64).expect("below the bound")
        };
        for _ in 0..1_000 {
            let bytes: Vec<u8> = (0..next(16))
                .flat_map(|_| pool[next(pool.len())].clone())
                .collect();
            let keep = next(6);
            assert_tail_matches(&bytes, keep);
            // The premise itself: the whole file's decode is its lines'.
            let whole = String::from_utf8_lossy(&bytes).into_owned();
            let lines: String = bytes
                .split_inclusive(|byte| *byte == b'\n')
                .map(String::from_utf8_lossy)
                .collect();
            assert_eq!(lines, whole, "{bytes:?}");
        }
    }

    #[test]
    fn a_line_written_to_a_writer_is_the_line_and_its_newline() {
        // The compaction streams its rewrite; what it writes must be exactly
        // what `history_line` serializes, so the file reads back the same.
        for text in ["cargo test", "multi\nline \"quoted\"", "café 日本語 🎉", ""] {
            let mut out = Vec::new();
            write_history_line(&mut out, "sess-1", 1_700_000_000, text).expect("writes");
            assert_eq!(
                String::from_utf8(out).expect("UTF-8"),
                format!("{}\n", history_line("sess-1", 1_700_000_000, text))
            );
        }
    }

    #[test]
    fn a_failed_read_fails_the_load() {
        // The whole-file read lost the history on any read error; so does
        // the line reader (the boundary then seeds nothing).
        struct Failing;
        impl std::io::Read for Failing {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("the disk went away"))
            }
        }
        let error = read_history_tail(std::io::BufReader::new(Failing), 10).expect_err("fails");
        assert_eq!(error.to_string(), "the disk went away");
    }
}
