//! Compact storage for already-rendered transcript rows
//! (`docs/rendering/tool-view-performance.md`, `docs/performance/memory.md`).
//! Text lives in one slab and repeated styles are interned; paging expands
//! only the visible rows, borrowing their text rather than allocating a
//! string per token.

use std::collections::HashMap;
use std::ops::Range;

use ratatui::layout::Alignment;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

#[derive(Default, Clone, Debug)]
pub(super) struct CachedLines {
    text: String,
    /// Each span's text length and style id, packed together for short
    /// syntax tokens. See `write_span`; offsets count bytes, not spans.
    spans: Vec<u8>,
    rows: Vec<CachedLine>,
    styles: Vec<Style>,
    /// References from rows and spans. Tail removal can release unused
    /// styles without changing the ids of entries that are still in use.
    style_refs: Vec<usize>,
    style_ids: HashMap<Style, usize>,
    /// Test-only: how many rows were ever put down — so a test can prove a
    /// rebuild appended what changed, not everything again.
    #[cfg(test)]
    pub(super) appended: usize,
}

/// One row's place in the store, in sixteen bytes: a session's store holds
/// hundreds of thousands of rows, most of them a few bytes of command output,
/// and three `usize`s and an alignment took thirty-two (`docs/performance/memory.md`).
///
/// The exclusive span-stream and text offsets where the row ends — its starts
/// are the previous row's ends, including for rows with no spans — keep 48
/// bits each, 256 TiB, more than a process on any target this builds for can
/// address; the row style's id keeps 30, beside the row's alignment.
#[derive(Clone, Copy, Debug)]
struct CachedLine {
    /// The span-stream offset's low 32 bits.
    end: u32,
    /// The text offset's low 32 bits.
    text_end: u32,
    /// Both offsets' high 16 bits: the span stream's low, the text's high.
    high: u32,
    /// The row style's id, over the alignment's two bits.
    style: u32,
}

/// The bits a row keeps of each offset ([`CachedLine`]).
const OFFSET_BITS: u32 = 48;

/// The bits a row keeps of its style's id ([`CachedLine`]).
const STYLE_BITS: u32 = 30;

impl CachedLine {
    fn new(end: usize, text_end: usize, style: usize, alignment: Option<Alignment>) -> Self {
        let (end, text_end, style) = (end as u64, text_end as u64, style as u64);
        assert!(
            end >> OFFSET_BITS == 0 && text_end >> OFFSET_BITS == 0,
            "a transcript row past 2^48 bytes"
        );
        assert!(style >> STYLE_BITS == 0, "more than 2^30 row styles");
        let alignment = match alignment {
            None => 0,
            Some(Alignment::Left) => 1,
            Some(Alignment::Center) => 2,
            Some(Alignment::Right) => 3,
        };
        Self {
            end: end as u32,
            text_end: text_end as u32,
            high: (end >> 32) as u32 | ((text_end >> 32) as u32) << 16,
            style: (style as u32) << 2 | alignment,
        }
    }

    fn end(self) -> usize {
        (u64::from(self.end) | u64::from(self.high & 0xFFFF) << 32) as usize
    }

    fn text_end(self) -> usize {
        (u64::from(self.text_end) | u64::from(self.high >> 16) << 32) as usize
    }

    fn style(self) -> usize {
        (self.style >> 2) as usize
    }

    fn alignment(self) -> Option<Alignment> {
        match self.style & 3 {
            0 => None,
            1 => Some(Alignment::Left),
            2 => Some(Alignment::Center),
            _ => Some(Alignment::Right),
        }
    }

    /// The same row under another style.
    fn with_style(self, style: usize) -> Self {
        Self::new(self.end(), self.text_end(), style, self.alignment())
    }
}

impl CachedLines {
    pub(super) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(super) fn clear(&mut self) {
        #[cfg(test)]
        let appended = self.appended;
        *self = Self::default();
        #[cfg(test)]
        {
            self.appended = appended;
        }
    }

    fn intern_style(&mut self, style: Style) -> usize {
        let id = if let Some(&id) = self.style_ids.get(&style) {
            id
        } else {
            let id = self.styles.len();
            self.styles.push(style);
            self.style_refs.push(0);
            self.style_ids.insert(style, id);
            id
        };
        self.style_refs[id] += 1;
        id
    }

    /// A live tail may introduce unique link/image carriers on each refresh.
    /// Drop its unused style suffix; leave middle slots in place while later
    /// ids are referenced, so every retained span keeps the same meaning.
    fn release_unused_styles(&mut self) {
        while self.style_refs.last() == Some(&0) {
            let style = self.styles.pop().expect("one style per reference count");
            self.style_refs.pop();
            self.style_ids.remove(&style);
        }
    }

    pub(super) fn extend(&mut self, lines: impl IntoIterator<Item = Line<'static>>) {
        for line in lines {
            for span in line.spans {
                self.text.push_str(&span.content);
                let style = self.intern_style(span.style);
                write_span(&mut self.spans, span.content.len(), style);
            }
            let style = self.intern_style(line.style);
            self.rows.push(CachedLine::new(
                self.spans.len(),
                self.text.len(),
                style,
                line.alignment,
            ));
            #[cfg(test)]
            {
                self.appended += 1;
            }
        }
    }

    /// Append `other`'s rows — what [`extend`](Self::extend) would leave
    /// behind for the rows `other` was built from, without expanding one of
    /// them: the text is copied whole and each span's style is mapped onto
    /// this store's own ids. What lets a transcript item be rendered **and**
    /// compacted off the loop thread, the loop left only this splice
    /// (`docs/performance/input-latency.md`).
    pub(super) fn append(&mut self, other: Self) {
        self.append_range(&other, 0..other.len());
    }

    /// A store of the rows in `range` alone, none of them expanded: what a
    /// rebuild takes of the page (`docs/architecture/scrollback-refill.md`).
    pub(super) fn copy_range(&self, range: Range<usize>) -> Self {
        let mut copy = Self::default();
        copy.append_range(self, range);
        copy
    }

    fn append_range(&mut self, other: &Self, range: Range<usize>) {
        // `other`'s style ids, as this store's: interned on first use, then
        // only counted — a row of highlighted code is a dozen spans in three
        // or four styles.
        let mut ids: Vec<Option<usize>> = vec![None; other.styles.len()];
        let mut mapped = |store: &mut Self, style: usize| match ids[style] {
            Some(id) => {
                store.style_refs[id] += 1;
                id
            }
            None => {
                let id = store.intern_style(other.styles[style]);
                ids[style] = Some(id);
                id
            }
        };
        let (mut cursor, text_start) = other.starts(range.start);
        let (span_end, text_end) = other.starts(range.end);
        let text_base = self.text.len();
        self.text.push_str(&other.text[text_start..text_end]);
        self.spans.reserve(span_end - cursor);
        self.rows.reserve(range.len());
        for row in &other.rows[range] {
            while cursor < row.end() {
                let (len, style) = read_span(&other.spans, &mut cursor);
                let style = mapped(self, style);
                write_span(&mut self.spans, len, style);
            }
            let style = mapped(self, row.style());
            self.rows.push(CachedLine::new(
                self.spans.len(),
                text_base + row.text_end() - text_start,
                style,
                row.alignment(),
            ));
            #[cfg(test)]
            {
                self.appended += 1;
            }
        }
    }

    pub(super) fn truncate(&mut self, len: usize) {
        if len >= self.rows.len() {
            return;
        }
        let (span_end, text_end) = self.starts(len);
        for row in &self.rows[len..] {
            self.style_refs[row.style()] -= 1;
        }
        let mut cursor = span_end;
        while cursor < self.spans.len() {
            let (_, style) = read_span(&self.spans, &mut cursor);
            self.style_refs[style] -= 1;
        }
        self.text.truncate(text_end);
        self.spans.truncate(span_end);
        self.rows.truncate(len);
        self.release_unused_styles();
    }

    /// Give back the room of rows long gone, once that is most of the store:
    /// a rewind can drop hundreds of kilobytes that nothing will fill again
    /// (`docs/performance/memory.md`). One cut back a little keeps its room
    /// for what comes next.
    pub(super) fn release_spare(&mut self) {
        if self.text.capacity() > self.text.len().saturating_mul(2) {
            self.text.shrink_to_fit();
            self.spans.shrink_to_fit();
            self.rows.shrink_to_fit();
        }
    }

    /// Where row `i` starts in the span stream and in the text: where the
    /// one before it ends.
    fn starts(&self, i: usize) -> (usize, usize) {
        i.checked_sub(1).map_or((0, 0), |before| {
            (self.rows[before].end(), self.rows[before].text_end())
        })
    }

    /// Expand just this window, borrowing every span's text from the slab.
    /// Styles include invisible hyperlink/image carriers verbatim.
    pub(super) fn range(&self, range: Range<usize>) -> Vec<Line<'_>> {
        let (mut span_start, mut text_start) = self.starts(range.start);
        self.rows[range]
            .iter()
            .map(|row| {
                let mut spans = Vec::new();
                while span_start < row.end() {
                    let (len, style) = read_span(&self.spans, &mut span_start);
                    let end = text_start + len;
                    spans.push(Span::styled(
                        &self.text[text_start..end],
                        self.styles[style],
                    ));
                    text_start = end;
                }
                Line {
                    spans,
                    style: self.styles[row.style()],
                    alignment: row.alignment(),
                }
            })
            .collect()
    }

    /// Row `i`'s text — its spans' contents joined, styles dropped — borrowed
    /// from the slab: a row's spans are written to it back to back, so the
    /// row is the one slice between the previous row's end and its own. What
    /// `/export` reads, a row at a time, instead of expanding every row into
    /// owned spans first (`docs/slash-commands/export.md`).
    pub(super) fn row_text(&self, i: usize) -> &str {
        &self.text[self.starts(i).1..self.rows[i].text_end()]
    }

    /// Compatibility for callers that need independently owned rows. The
    /// interactive pager uses `range` and keeps its allocation to one window.
    pub(super) fn owned_range(&self, range: Range<usize>) -> Vec<Line<'static>> {
        self.range(range)
            .into_iter()
            .map(|line| Line {
                spans: line
                    .spans
                    .into_iter()
                    .map(|span| Span::styled(span.content.into_owned(), span.style))
                    .collect(),
                style: line.style,
                alignment: line.alignment,
            })
            .collect()
    }

    /// Backtrack selection changes only row styles, exactly as it does for
    /// expanded rows. Shared span styles remain untouched.
    pub(super) fn set_reversed(&mut self, range: Range<usize>, reversed: bool) {
        for i in range {
            let previous = self.rows[i].style();
            let mut style = self.styles[previous];
            style.add_modifier.set(Modifier::REVERSED, reversed);
            let style = self.intern_style(style);
            self.rows[i] = self.rows[i].with_style(style);
            self.style_refs[previous] -= 1;
        }
        self.release_unused_styles();
    }

    #[cfg(test)]
    pub(super) fn retained_bytes(&self) -> usize {
        use std::mem::size_of;
        self.text.capacity()
            + self.spans.capacity()
            + self.rows.capacity() * size_of::<CachedLine>()
            + self.styles.capacity() * size_of::<Style>()
            + self.style_refs.capacity() * size_of::<usize>()
            // Include a control byte per bucket and conservatively count
            // the map at twice its usable capacity for unoccupied buckets.
            + self.style_ids.capacity() * (size_of::<(Style, usize)>() + 1) * 2
    }
}

/// With the high bit set, two bits hold a 1–4 byte token's length minus
/// one and five its style id. Otherwise the byte is the length (127 escapes
/// to a full varint) and a style varint follows, even for an empty span.
fn write_span(bytes: &mut Vec<u8>, len: usize, style: usize) {
    if (1..=4).contains(&len) && style < 32 {
        bytes.push(0x80 | ((len - 1) << 5) as u8 | style as u8);
    } else {
        bytes.push(len.min(127) as u8);
        if len >= 127 {
            write_index(bytes, len);
        }
        write_index(bytes, style);
    }
}

fn read_span(bytes: &[u8], cursor: &mut usize) -> (usize, usize) {
    let tag = bytes[*cursor];
    *cursor += 1;
    if tag & 0x80 != 0 {
        return (usize::from((tag >> 5) & 3) + 1, usize::from(tag & 31));
    }
    let len = if tag == 127 {
        read_index(bytes, cursor)
    } else {
        usize::from(tag)
    };
    (len, read_index(bytes, cursor))
}

/// Unsigned base-128 encoding of an internally generated usize. No offset is
/// narrowed: even usize::MAX needs at most ten bytes on a 64-bit target.
fn write_index(bytes: &mut Vec<u8>, mut value: usize) {
    while value > 0x7f {
        bytes.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    bytes.push(value as u8);
}

/// Decode only the span stream we wrote; it never contains external data.
fn read_index(bytes: &[u8], cursor: &mut usize) -> usize {
    let mut value = 0;
    let mut shift = 0;
    loop {
        let byte = bytes[*cursor];
        *cursor += 1;
        value |= usize::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return value;
        }
        shift += 7;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::layout::Alignment;
    use ratatui::style::{Color, Modifier, Style};
    use ratatui::text::{Line, Span};
    use std::borrow::Cow;
    use std::mem::size_of;

    fn fixture() -> Vec<Line<'static>> {
        let style = Style::new()
            .fg(Color::Rgb(1, 2, 3))
            .bg(Color::Indexed(17))
            .underline_color(Color::Rgb(0x80, 1, 2))
            .add_modifier(Modifier::BOLD | Modifier::ITALIC)
            .remove_modifier(Modifier::DIM);
        vec![
            Line::default(),
            Line::from(vec![Span::raw(""), Span::styled("你好 👩‍💻", style)])
                .style(Style::new().fg(Color::Yellow))
                .alignment(Alignment::Right),
            Line::from(vec![Span::styled("e\u{301}", style), Span::raw("")])
                .alignment(Alignment::Center),
        ]
    }

    #[test]
    fn cached_rows_round_trip_every_span_and_line_property() {
        let expected = fixture();
        let mut cache = CachedLines::default();
        cache.extend(expected.clone());
        assert_eq!(cache.len(), expected.len());
        assert_eq!(cache.range(0..cache.len()), expected);
        assert_eq!(cache.owned_range(1..3), expected[1..3]);
        assert!(cache.range(0..0).is_empty());
        assert!(cache.range(1..3).iter().all(|line| {
            line.spans
                .iter()
                .all(|span| matches!(span.content, Cow::Borrowed(_)))
        }));
    }

    fn second_fixture() -> Vec<Line<'static>> {
        // One style the first fixture already holds, one it does not.
        let shared = Style::new().fg(Color::Yellow);
        let fresh = Style::new().bg(Color::Rgb(9, 9, 9));
        vec![
            Line::from(vec![Span::styled("x", fresh), Span::styled("你", shared)]),
            Line::default(),
            Line::from("plain").style(fresh).alignment(Alignment::Right),
        ]
    }

    /// A row's spans' contents, joined — what `row_text` must answer.
    fn joined(line: &Line<'_>) -> String {
        line.spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect()
    }

    #[test]
    fn a_rows_text_is_its_spans_text_joined() {
        // Empty rows, empty spans, wide glyphs, a ZWJ emoji, a combining
        // mark, multibyte varints — and the same after an append and a
        // truncate, the two ways rows land on a page besides `extend`.
        let wide: Vec<Line<'static>> = (0..200u16)
            .map(|id| {
                Line::from(vec![
                    Span::raw(""),
                    Span::styled(
                        "界👩‍💻 ".repeat(usize::from(id % 7)),
                        Style::new().underline_color(Color::Rgb(0x80, (id >> 8) as u8, id as u8)),
                    ),
                    Span::raw("e\u{301}"),
                ])
            })
            .collect();
        let mut chunk = CachedLines::default();
        chunk.extend(second_fixture());
        let mut cache = CachedLines::default();
        cache.extend(fixture());
        cache.append(chunk);
        cache.extend(wide.clone());
        let expected: Vec<Line<'static>> = fixture()
            .into_iter()
            .chain(second_fixture())
            .chain(wide)
            .collect();
        assert_eq!(cache.len(), expected.len());
        for (i, line) in expected.iter().enumerate() {
            assert_eq!(cache.row_text(i), joined(line), "row {i}");
        }
        cache.truncate(4);
        cache.extend([Line::from(vec![
            Span::raw("你"),
            Span::raw(""),
            Span::raw("好"),
        ])]);
        assert_eq!(cache.row_text(3), joined(&expected[3]));
        assert_eq!(cache.row_text(4), "你好");
    }

    #[test]
    fn appending_a_store_equals_extending_with_its_rows() {
        let (first, second) = (fixture(), second_fixture());
        let mut expected = CachedLines::default();
        expected.extend(first.clone());
        expected.extend(second.clone());

        let mut chunk = CachedLines::default();
        chunk.extend(second.clone());
        let mut actual = CachedLines::default();
        actual.extend(first.clone());
        actual.append(chunk);

        assert_eq!(actual.len(), first.len() + second.len());
        assert_eq!(
            actual.range(0..actual.len()),
            expected.range(0..expected.len())
        );
        assert_eq!(actual.style_refs, expected.style_refs, "one count per use");
    }

    #[test]
    fn an_appended_store_truncates_like_rows_it_was_extended_with() {
        let (first, second) = (fixture(), second_fixture());
        let mut chunk = CachedLines::default();
        chunk.extend(second.clone());
        let mut cache = CachedLines::default();
        cache.extend(first.clone());
        cache.append(chunk);

        cache.truncate(first.len() + 1);
        assert_eq!(cache.range(first.len()..cache.len()), second[..1]);
        cache.truncate(first.len());
        assert_eq!(cache.range(0..cache.len()), first);
        cache.truncate(0);
        assert!(
            cache.styles.is_empty() && cache.style_ids.is_empty(),
            "every style the rows held was released with them"
        );
    }

    #[test]
    fn a_copied_range_is_a_store_of_those_rows_alone() {
        let rows: Vec<_> = fixture().into_iter().chain(second_fixture()).collect();
        let mut store = CachedLines::default();
        store.extend(rows.clone());
        for start in 0..=rows.len() {
            for end in start..=rows.len() {
                let mut expected = CachedLines::default();
                expected.extend(rows[start..end].to_vec());
                let copy = store.copy_range(start..end);
                assert_eq!(copy.range(0..copy.len()), rows[start..end]);
                assert_eq!(copy.text, expected.text);
                assert_eq!(copy.style_refs, expected.style_refs, "their styles only");
            }
        }
    }

    #[test]
    fn a_store_cut_back_to_little_gives_its_room_back() {
        // A rewind to an early message leaves a store the size of the whole
        // conversation behind a few rows.
        let row = || Line::from("a row of a conversation long gone");
        let mut store = CachedLines::default();
        store.extend((0..1000).map(|_| row()));
        let full = store.retained_bytes();
        store.truncate(900);
        store.release_spare();
        assert_eq!(store.retained_bytes(), full, "kept for what comes next");
        store.truncate(10);
        store.release_spare();
        assert!(store.retained_bytes() * 20 < full);
        assert_eq!(store.owned_range(9..10), [row()]);
    }

    #[test]
    fn appending_to_or_from_an_empty_store_is_the_other_store() {
        let rows = fixture();
        let mut chunk = CachedLines::default();
        chunk.extend(rows.clone());
        let mut cache = CachedLines::default();
        cache.append(chunk);
        assert_eq!(cache.range(0..cache.len()), rows);
        cache.append(CachedLines::default());
        assert_eq!(cache.range(0..cache.len()), rows);
    }

    #[test]
    fn truncating_then_appending_keeps_text_and_span_boundaries() {
        let expected = fixture();
        let mut cache = CachedLines::default();
        cache.extend(expected.clone());
        cache.truncate(2);
        cache.extend([Line::from("replacement")]);
        assert_eq!(cache.range(0..2), expected[..2]);
        assert_eq!(cache.range(2..3), [Line::from("replacement")]);
        cache.truncate(99);
        assert_eq!(cache.len(), 3);
        cache.clear();
        assert_eq!(cache.len(), 0);
        cache.extend([Line::from("fresh")]);
        assert_eq!(cache.range(0..1), [Line::from("fresh")]);
    }

    #[test]
    fn long_unicode_spans_and_many_carrier_styles_round_trip() {
        let rows: Vec<Line<'static>> = (0..300u16)
            .map(|id| {
                Line::from(vec![Span::styled(
                    "界👩‍💻".repeat(100),
                    Style::new().underline_color(Color::Rgb(0x80, (id >> 8) as u8, id as u8)),
                )])
            })
            .collect();
        let mut cache = CachedLines::default();
        cache.extend(rows.clone());
        assert_eq!(cache.range(120..140), rows[120..140]);
        assert_eq!(cache.owned_range(280..300), rows[280..300]);
    }

    #[test]
    fn backtrack_restyles_rows_without_touching_span_styles() {
        let expected = fixture();
        let mut cache = CachedLines::default();
        cache.extend(expected.clone());
        cache.set_reversed(1..3, true);
        let reversed = cache.range(0..3);
        assert_eq!(reversed[0], expected[0]);
        for i in 1..3 {
            assert_eq!(reversed[i].spans, expected[i].spans);
            assert_eq!(reversed[i].alignment, expected[i].alignment);
            assert_eq!(
                reversed[i].style,
                expected[i].style.add_modifier(Modifier::REVERSED)
            );
        }
        cache.set_reversed(1..3, false);
        assert_eq!(cache.range(0..3), expected);
    }

    #[test]
    fn discarded_live_tails_release_unique_link_and_image_styles() {
        let frozen = fixture();
        let mut cache = CachedLines::default();
        cache.extend(frozen.clone());
        let baseline_styles = cache.styles.len();
        let baseline_bytes = cache.retained_bytes();
        for id in 1..2_000u16 {
            let carrier = if id % 2 == 0 { 0x80 } else { 0x01 };
            let style =
                Style::new().underline_color(Color::Rgb(carrier, (id >> 8) as u8, id as u8));
            cache.extend([Line::from(vec![
                Span::styled("你好 👩‍💻", style),
                Span::styled("", style),
            ])
            .style(style)]);
            // Repeated assignment of the same selection state must not lose
            // the references shared by this row and its two spans.
            cache.set_reversed(3..4, true);
            cache.set_reversed(3..4, true);
            cache.set_reversed(3..4, false);
            cache.set_reversed(3..4, false);
            cache.truncate(3);
        }
        assert_eq!(cache.range(0..3), frozen);
        assert_eq!(
            cache.styles.len(),
            baseline_styles,
            "discarded live tails left {} stale styles",
            cache.styles.len() - baseline_styles
        );
        assert_eq!(cache.style_ids.len(), baseline_styles);
        assert!(cache.retained_bytes() < baseline_bytes + 2_048);
    }

    #[test]
    fn a_zero_reference_middle_style_keeps_its_id_when_reused() {
        let row_style = Style::new().fg(Color::Green);
        let row = Line::from("你好").style(row_style);
        let mut cache = CachedLines::default();
        cache.extend([row.clone()]);
        let original_id = cache.style_ids[&row_style];
        cache.set_reversed(0..1, true);
        // The original row style now has no references, but a later style
        // remains in use. Its slot cannot be removed or shift other ids.
        assert_eq!(cache.style_ids[&row_style], original_id);
        cache.extend([Line::from(Span::styled("shared", row_style)).style(row_style)]);
        assert_eq!(cache.style_ids[&row_style], original_id);
        cache.set_reversed(0..1, false);
        cache.truncate(1);
        assert_eq!(cache.range(0..1), [row]);
        cache.truncate(0);
        assert!(cache.styles.is_empty());
        assert!(cache.style_ids.is_empty());
        cache.extend(fixture());
        assert_eq!(cache.range(0..3), fixture());
    }

    #[test]
    fn truncation_releases_styles_with_multibyte_varint_ids_and_lengths() {
        let frozen = fixture();
        let mut cache = CachedLines::default();
        cache.extend(frozen.clone());
        let baseline_styles = cache.styles.len();
        let tail = (0..300u16).map(|id| {
            let style = Style::new().underline_color(Color::Rgb(0x80, (id >> 8) as u8, id as u8));
            Line::from(Span::styled("界👩‍💻".repeat(100), style)).style(style)
        });
        cache.extend(tail);
        assert!(cache.styles.len() > 128);
        cache.truncate(frozen.len());
        assert_eq!(cache.range(0..frozen.len()), frozen);
        assert_eq!(cache.styles.len(), baseline_styles);
        cache.extend([Line::from("replacement 👩‍💻")]);
        assert_eq!(cache.range(3..4), [Line::from("replacement 👩‍💻")]);
    }

    #[test]
    fn repeated_code_styles_cost_less_than_a_third_of_expanded_rows() {
        let rows: Vec<Line<'static>> = (0..2_000)
            .map(|_| {
                Line::from(
                    vec![
                        Span::raw("      "),
                        Span::styled("123 ", Style::new().fg(Color::DarkGray)),
                        Span::styled("const", Style::new().fg(Color::Magenta)),
                        Span::raw(" item "),
                        Span::styled("=", Style::new().fg(Color::Cyan)),
                        Span::raw(" "),
                        Span::styled("\"task\"", Style::new().fg(Color::Green)),
                        Span::raw(";"),
                    ]
                    .into_iter()
                    .map(|span| Span::styled(span.content.into_owned(), span.style))
                    .collect::<Vec<_>>(),
                )
            })
            .collect();
        let expanded = rows.capacity() * size_of::<Line<'static>>()
            + rows
                .iter()
                .map(|line| {
                    line.spans.capacity() * size_of::<Span<'static>>()
                        + line
                            .spans
                            .iter()
                            .map(|span| match &span.content {
                                Cow::Owned(text) => text.capacity(),
                                Cow::Borrowed(_) => 0,
                            })
                            .sum::<usize>()
                })
                .sum::<usize>();
        let mut cache = CachedLines::default();
        cache.extend(rows);
        assert!(
            cache.retained_bytes() * 3 < expanded,
            "compact {} bytes vs expanded {expanded}",
            cache.retained_bytes()
        );
        let retained = cache.retained_bytes();
        // Paging borrows the text of only the requested rows; it does not
        // expand or otherwise grow the stored transcript.
        assert_eq!(cache.range(900..940).len(), 40);
        assert_eq!(cache.retained_bytes(), retained);
    }

    #[test]
    fn a_row_is_sixteen_bytes() {
        // A session's store holds hundreds of thousands of rows, most of
        // them a few bytes of command output (docs/performance/memory.md).
        assert_eq!(size_of::<CachedLine>(), 16);
    }

    #[test]
    fn a_row_keeps_its_offsets_style_and_alignment() {
        let alignments = [
            None,
            Some(Alignment::Left),
            Some(Alignment::Center),
            Some(Alignment::Right),
        ];
        let offsets = [0, 1, u32::MAX as usize, (1 << 40) + 5, (1 << 48) - 1];
        for alignment in alignments {
            for end in offsets {
                for text_end in offsets {
                    for style in [0, 1, 7, (1 << 30) - 1] {
                        let row = CachedLine::new(end, text_end, style, alignment);
                        assert_eq!(row.end(), end);
                        assert_eq!(row.text_end(), text_end);
                        assert_eq!(row.style(), style);
                        assert_eq!(row.alignment(), alignment);
                        let restyled = row.with_style(3);
                        assert_eq!(
                            (restyled.end(), restyled.text_end(), restyled.style()),
                            (end, text_end, 3)
                        );
                        assert_eq!(restyled.alignment(), alignment);
                    }
                }
            }
        }
    }

    #[test]
    fn short_tokens_use_one_byte_per_span_even_after_a_worker_splice() {
        let line = Line::from(
            (0..32)
                .map(|i| Span::styled("let", Style::new().fg(Color::Indexed(i))))
                .collect::<Vec<_>>(),
        );
        let mut chunk = CachedLines::default();
        chunk.extend([line.clone()]);
        assert_eq!(chunk.spans.len(), line.spans.len());

        // The worker's first style is the destination's last, and vice versa.
        let mut reversed = line.clone();
        reversed.spans.reverse();
        let mut cache = CachedLines::default();
        cache.extend([reversed.clone()]);
        cache.append(chunk);
        assert_eq!(cache.spans.len(), 2 * line.spans.len());
        assert_eq!(cache.range(0..2), [reversed, line]);
        cache.truncate(0);
        assert!(cache.styles.is_empty());
    }

    #[test]
    fn span_tags_keep_both_numbers_at_every_encoding_boundary() {
        let mut bytes = Vec::new();
        let mut cursor = 0;
        for len in [0, 1, 2, 3, 4, 5, 126, 127, 128, 16_384, usize::MAX] {
            for style in [0, 1, 31, 32, 127, 128, usize::MAX] {
                write_span(&mut bytes, len, style);
                assert_eq!(read_span(&bytes, &mut cursor), (len, style));
                assert_eq!(cursor, bytes.len());
            }
        }
    }

    #[test]
    fn compact_indices_keep_the_full_usize_range() {
        let values = [
            0,
            1,
            127,
            128,
            16_383,
            16_384,
            u32::MAX as usize,
            usize::MAX,
        ];
        let mut bytes = Vec::new();
        for value in values {
            write_index(&mut bytes, value);
        }
        let mut cursor = 0;
        for expected in values {
            assert_eq!(read_index(&bytes, &mut cursor), expected);
        }
        assert_eq!(cursor, bytes.len());
    }
}
