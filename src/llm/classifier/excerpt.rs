//! Quoting a text in the classifier's request (`docs/tools/permissions.md`
//! *The action is quoted*), and cutting it to the room it has there and saying
//! so: a cut nobody mentions reads as the end of what was said (*The session
//! so far*).

/// `text` as one JSON string: a single line whatever it holds, so that nothing
/// in it can pass for the request's own structure.
pub(super) fn quoted(text: &str) -> String {
    let mut quoted = serde_json::Value::from(text).to_string();
    // The breaks JSON leaves as they are.
    for (breaker, escaped) in [
        ('\u{85}', "\\u0085"),
        ('\u{2028}', "\\u2028"),
        ('\u{2029}', "\\u2029"),
    ] {
        if quoted.contains(breaker) {
            quoted = quoted.replace(breaker, escaped);
        }
    }
    quoted
}

/// Cut `text` to at most `max` chars, closing a real cut with `…`. Char-based
/// (this is a model-facing prompt, not a terminal — display columns don't
/// apply), and always on a char boundary by construction.
pub(super) fn truncate_chars(text: &str, max: usize) -> String {
    let mut out = String::with_capacity(text.len().min(max * 4));
    let mut chars = text.chars();
    for _ in 0..max {
        match chars.next() {
            Some(c) => out.push(c),
            None => return out,
        }
    }
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

/// The most each of the texts may keep so that together they fit `budget`,
/// short ones whole; `usize::MAX` when they all fit as they are.
fn fair_share(lens: &[usize], budget: usize) -> usize {
    let mut lens = lens.to_vec();
    lens.sort_unstable();
    let mut left = budget;
    for (index, len) in lens.iter().enumerate() {
        let share = left / (lens.len() - index);
        if *len > share {
            return share;
        }
        left -= len;
    }
    usize::MAX
}

/// Where a model may see a line begin — more than [`str::lines`] splits on,
/// and every one of them has to open a marked line.
fn is_line_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// A text cut to the room it has: its opening and its end, which say what it
/// is and what it comes to, and how much of the middle is missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Excerpt {
    /// What is kept, the opening and the end run together.
    kept: String,
    /// The characters left out between them.
    left_out: usize,
}

impl Excerpt {
    pub(super) fn new(text: &str, max: usize) -> Self {
        let mut excerpt = Self {
            kept: String::new(),
            left_out: 0,
        };
        excerpt.keep(text, max);
        excerpt
    }

    /// Count `unread` more characters as missing from the middle: `text` was
    /// itself the two ends of something longer.
    pub(super) fn with_unread(mut self, unread: usize) -> Self {
        self.left_out += unread;
        self
    }

    fn len(&self) -> usize {
        self.kept.chars().count()
    }

    /// Cut to `max` characters, when it is longer.
    fn cut_to(&mut self, max: usize) {
        if self.len() > max {
            let text = std::mem::take(&mut self.kept);
            self.keep(&text, max);
        }
    }

    fn keep(&mut self, text: &str, max: usize) {
        let len = text.chars().count();
        if len <= max {
            self.kept = text.to_string();
            return;
        }
        let end = max / 2;
        self.kept = text
            .chars()
            .take(max - end)
            .chain(text.chars().skip(len - end))
            .collect();
        self.left_out += len - max;
    }

    /// The text, with the cut said on a line of its own.
    pub(super) fn text(&self) -> String {
        if self.left_out == 0 {
            return self.kept.clone();
        }
        let middle = self
            .kept
            .char_indices()
            .nth(self.len().div_ceil(2))
            .map_or(self.kept.len(), |(at, _)| at);
        let (opening, end) = self.kept.split_at(middle);
        format!(
            "{opening}\n[… {} characters left out …]\n{end}",
            self.left_out
        )
    }

    /// Its lines, each behind `mark`.
    pub(super) fn quote_into(&self, mark: &str, out: &mut String) {
        for line in self.text().split(is_line_break) {
            out.push('\n');
            out.push_str(mark);
            out.push_str(line);
        }
    }
}

/// Cut `excerpts` so that together they fit `budget`: short ones are kept
/// whole, and the longest are cut to an equal share.
pub(super) fn share_out(excerpts: &mut [&mut Excerpt], budget: usize) {
    let lens: Vec<usize> = excerpts.iter().map(|excerpt| excerpt.len()).collect();
    let share = fair_share(&lens, budget);
    for excerpt in excerpts {
        excerpt.cut_to(share);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quoted_text_is_one_line_and_loses_nothing() {
        let text = "a \"b\" \\ ⏎\n\r\u{b}\u{c}\u{85}\u{2028}\u{2029}c";
        let line = quoted(text);
        assert!(!line.contains(is_line_break), "{line}");
        assert!(line.contains('⏎'), "only what must be is escaped: {line}");
        let read: String = serde_json::from_str(&line).expect("a JSON string");
        assert_eq!(read, text);
    }

    #[test]
    fn a_share_leaves_short_texts_whole() {
        assert_eq!(fair_share(&[], 100), usize::MAX);
        assert_eq!(fair_share(&[10, 20, 30], 100), usize::MAX, "all fit");
        assert_eq!(fair_share(&[10, 500, 20], 100), 70, "the long one's room");
        assert_eq!(fair_share(&[500, 10, 500], 100), 45, "split evenly");
        assert_eq!(fair_share(&[60, 60], 100), 50);
    }

    #[test]
    fn a_cut_takes_the_middle_and_counts_it() {
        let whole = Excerpt::new("0123456789", 10);
        assert_eq!(whole.text(), "0123456789");
        let mut cut = Excerpt::new("0123456789", 7);
        assert_eq!(cut.text(), "0123\n[… 3 characters left out …]\n789");
        // Cut again it still counts from the whole.
        cut.cut_to(4);
        assert_eq!(cut.text(), "01\n[… 6 characters left out …]\n89");
        assert_eq!(
            Excerpt::new("abyz", 10).with_unread(22).text(),
            "ab\n[… 22 characters left out …]\nyz"
        );
    }
}
