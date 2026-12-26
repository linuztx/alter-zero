//! How many terminal columns a string is painted into: the one measure every
//! wrap, pad, cut and caret goes by (`docs/rendering/table-streaming.md`
//! *What is measured is what is painted*).

use std::borrow::Cow;

use ratatui::buffer::CellWidth;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// The columns a tab is drawn as, in code, a sent message and a draft alike.
/// A fixed run and not a tab stop, which keeps it simple and prefix-stable
/// (codex's `expand_tabs`).
pub(crate) const TAB_COLS: usize = 4;

/// `text` as it is drawn: ratatui paints nothing for a tab, so each becomes
/// its [`TAB_COLS`] spaces, or tab-indented code would collapse to the left.
/// For the screen alone: what is stored, sent and copied keeps its tabs.
/// Borrowed when there is no tab, which is nearly always.
pub(crate) fn expand_tabs(text: &str) -> Cow<'_, str> {
    if text.contains('\t') {
        Cow::Owned(text.replace('\t', &" ".repeat(TAB_COLS)))
    } else {
        Cow::Borrowed(text)
    }
}

/// The columns `text` takes on screen: CJK and most emoji two each, a
/// combining mark none.
///
/// ratatui paints a string one grapheme cluster at a time, each in a cell as
/// wide as itself, and a control character nowhere, so that is what this
/// sums. `str::width` measures the string whole, and the two part where a
/// font may draw two clusters as one glyph: it gives an Arabic lam-alef one
/// column, the row holds two, and a line wrapped by it ran past the edge.
pub(crate) fn cols(text: &str) -> usize {
    if text.is_ascii() {
        return text.bytes().filter(|b| !b.is_ascii_control()).count();
    }
    if !text.chars().any(measured_by_cluster) {
        return text.width();
    }
    text.graphemes(true)
        .filter(|cluster| !cluster.contains(char::is_control))
        .map(|cluster| usize::from(cluster.cell_width()))
        .sum()
}

/// Whether `c` is from a script or a range where the string's width and the
/// sum of its cells can differ. Everywhere else they agree, and measuring the
/// string whole is several times faster.
fn measured_by_cluster(c: char) -> bool {
    matches!(
        c,
        '\0'..='\u{1f}'                 // control characters
            | '\u{7f}'..='\u{9f}'       // and the C1 set
            | '\u{590}'..='\u{8ff}'     // Hebrew and Arabic: alef-lamed, lam-alef
            | '\u{1780}'..='\u{17ff}'   // Khmer: a consonant under a coeng sign
            | '\u{1a00}'..='\u{1a1f}'   // Buginese
            | '\u{2d30}'..='\u{2d7f}'   // Tifinagh: joined consonants
            | '\u{a4d0}'..='\u{a4ff}'   // Lisu: paired tone letters
            | '\u{ff9e}'..='\u{ff9f}'   // halfwidth kana's voicing marks
            | '\u{10c00}'..='\u{10c4f}' // Old Turkic
            | '\u{16d40}'..='\u{16d7f}' // Kirat Rai
    )
}
