//! `vte`'s parser, for output that arrives in pieces
//! (`docs/tools/interactive-shell.md`).
//!
//! A read ends wherever the program's writes happened to fall, in the middle
//! of a character as often as not where most of them take two bytes. `vte`
//! (0.15) carries a character begun in one piece on into the next, but looks
//! three bytes ahead to finish it, and where those hold the end of a two-byte
//! character, one of ASCII and the start of another long one it drops the
//! ASCII: `слово и дело` cut inside the `и` read back as `слово идело`.
//! [`Parser`] hands it whole characters only, and keeps the start of one for
//! the piece that finishes it.

/// See the module docs.
#[derive(Default)]
pub(super) struct Parser {
    parser: vte::Parser,
    /// A character begun at the end of the last piece.
    begun: Vec<u8>,
}

impl Parser {
    /// Parse the next piece of the output into `performer`.
    pub(super) fn advance<P: vte::Perform>(&mut self, performer: &mut P, bytes: &[u8]) {
        let mut joined = std::mem::take(&mut self.begun);
        let bytes = if joined.is_empty() {
            bytes
        } else {
            joined.extend_from_slice(bytes);
            &joined
        };
        let (whole, begun) = bytes.split_at(bytes.len() - begun(bytes));
        self.parser.advance(performer, whole);
        self.begun = begun.to_vec();
    }
}

/// How many bytes at the end of `bytes` begin a character that is not
/// finished there.
fn begun(bytes: &[u8]) -> usize {
    for back in 1..=bytes.len().min(3) {
        let width = match bytes[bytes.len() - back] {
            // The middle of one, which began further back.
            0x80..=0xbf => continue,
            0xc2..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf4 => 4,
            _ => 1,
        };
        return if back < width { back } else { 0 };
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a parser prints and executes, as text.
    #[derive(Default)]
    struct Text(String);

    impl vte::Perform for Text {
        fn print(&mut self, c: char) {
            self.0.push(c);
        }

        fn execute(&mut self, byte: u8) {
            self.0.push(char::from(byte));
        }
    }

    fn read<'a>(pieces: impl IntoIterator<Item = &'a [u8]>) -> String {
        let (mut parser, mut text) = (Parser::default(), Text::default());
        for piece in pieces {
            parser.advance(&mut text, piece);
        }
        text.0
    }

    #[test]
    fn text_reads_the_same_wherever_a_read_cuts_it() {
        let samples = [
            "слово и дело\n",
            "é\tà l'été, ça va\n",
            "日本語 と English\n",
            "a😀b😀 é😀\n",
            "\u{1b}[1mжирный\u{1b}[0m и нет\n",
        ];
        for sample in samples {
            let bytes = sample.as_bytes();
            let whole = read([bytes]);
            for first in 0..=bytes.len() {
                for second in first..=bytes.len() {
                    let pieces = [&bytes[..first], &bytes[first..second], &bytes[second..]];
                    assert_eq!(read(pieces), whole, "cut at {first} and {second}");
                }
            }
            assert_eq!(read(bytes.chunks(1)), whole, "a byte at a time");
        }
        assert_eq!(read([samples[0].as_bytes()]), samples[0]);
    }

    #[test]
    fn bytes_that_are_no_character_are_not_waited_on() {
        // The start of a character is kept for its end, and nothing else is.
        assert_eq!(read([&b"a\xff"[..], b"b\n"]), "a\u{FFFD}b\n");
        assert_eq!(read([&b"a\xbf"[..]]), "a\u{FFFD}");
        assert_eq!(read([&b"\xd0"[..], b"a"]), "\u{FFFD}a");
        assert_eq!(read([&b"\xf0\x9f"[..], b"\x98", b"\x80!"]), "😀!");
    }
}
