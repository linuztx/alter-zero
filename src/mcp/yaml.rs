//! The YAML a skill's frontmatter is written in, read whole
//! (`docs/extensions/mcp-skills.md` *The frontmatter check*).
//!
//! [`crate::frontmatter`] reads the few plain keys this app acts on and
//! passes over the rest, which is right for a file the user put there. A
//! skill served over MCP is checked instead: every field its server listed
//! has to be what the file says, nested ones included, so here a map is a
//! map and a list a list. What this reader doesn't know — an anchor, a tag,
//! a tab for an indent — is refused rather than guessed at.

use std::borrow::Cow;
use std::collections::HashSet;
use std::str::Chars;

use serde_json::{Map, Value};

/// A value as the file spells it. A scalar keeps its text, since YAML's two
/// revisions disagree about which words are numbers and booleans, and the
/// server's parser may be of either.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Yaml {
    Scalar {
        text: String,
        /// Written without quotes or a block marker: `1.0` may be a number.
        plain: bool,
    },
    List(Vec<Yaml>),
    Map(Vec<(String, Yaml)>),
}

/// How deep a frontmatter may nest. Reading goes one call deeper with each
/// level, and the file is a server's to write.
const MAX_DEPTH: usize = 32;

/// What parts words here. Any other space is a character of the text's.
const WHITE: [char; 2] = [' ', '\t'];

fn is_blank(text: &str) -> bool {
    text.trim_matches(WHITE).is_empty()
}

/// Read a frontmatter block (what stands between the `---`s). `None` when it
/// is no map, or holds something this reader doesn't know.
pub(super) fn parse(block: &str) -> Option<Yaml> {
    let mut reader = Reader {
        lines: block.lines().map(Cow::Borrowed).collect(),
        at: 0,
        depth: 0,
    };
    let map = match reader.peek()? {
        Some((_, text)) if text.starts_with('{') => {
            reader.at += 1;
            reader.inline(&text, 0)?
        }
        _ => reader.map(0)?,
    };
    reader.peek()?.is_none().then_some(map)
}

/// The first field of the file's frontmatter that isn't what the server's
/// entry says, or that only one of the two has. `None` when they agree.
pub(super) fn difference(read: &Yaml, listed: &Map<String, Value>) -> Option<String> {
    let Yaml::Map(fields) = read else {
        return Some("frontmatter".to_string());
    };
    let differs =
        |(key, value): &&(String, Yaml)| listed.get(key).is_none_or(|listed| !same(value, listed));
    if let Some((key, _)) = fields.iter().find(differs) {
        return Some(key.clone());
    }
    listed
        .keys()
        .find(|key| !fields.iter().any(|(read, _)| read == *key))
        .cloned()
}

/// Does the file's `yaml` say what the server's `json` says?
fn same(yaml: &Yaml, json: &Value) -> bool {
    match (yaml, json) {
        (Yaml::Scalar { text, plain }, Value::String(said)) => {
            text.trim() == said.trim() || (*plain && is_the_date(text, said))
        }
        (Yaml::Scalar { text, plain: true }, said) => is_the_word(text, said),
        (Yaml::List(items), Value::Array(said)) => {
            items.len() == said.len() && items.iter().zip(said).all(|(yaml, json)| same(yaml, json))
        }
        (Yaml::Map(fields), Value::Object(said)) => {
            fields.len() == said.len()
                && fields
                    .iter()
                    .all(|(key, yaml)| said.get(key).is_some_and(|json| same(yaml, json)))
        }
        _ => false,
    }
}

/// Is `said` the moment a JavaScript server's parser makes of the bare date
/// `text`? `2026-07-28` leaves one as `2026-07-28T00:00:00.000Z`.
fn is_the_date(text: &str, said: &str) -> bool {
    text.len() == "2026-07-28".len()
        && text.bytes().enumerate().all(|(at, byte)| match at {
            4 | 7 => byte == b'-',
            _ => byte.is_ascii_digit(),
        })
        && said
            .strip_prefix(text)
            .is_some_and(|rest| rest.starts_with("T00:00:00"))
}

/// Is the bare word `text` the null, boolean or number `said`, by either of
/// YAML's revisions?
fn is_the_word(text: &str, said: &Value) -> bool {
    let is_one_of = |words: &[&str]| {
        words.iter().any(|word| {
            // `yes`, `Yes` and `YES` are the boolean; `yEs` is a word.
            let mut title = word.to_string();
            if let Some(first) = title.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            text == *word || text == title || text == word.to_ascii_uppercase()
        })
    };
    match said {
        Value::Null => text.is_empty() || text == "~" || is_one_of(&["null"]),
        Value::Bool(true) => is_one_of(&["true", "yes", "on"]),
        Value::Bool(false) => is_one_of(&["false", "no", "off"]),
        Value::Number(said) => {
            let digits = text.replace('_', "");
            let (whole, octal) = whole_number(&digits);
            if let (Some(whole), Some(said)) = (whole, said.as_i64()) {
                return whole == said || octal == Some(said);
            }
            let read = whole.map(|whole| whole as f64).or_else(|| {
                // `inf` and `nan` are words here, and numbers to `parse`.
                digits
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || b"+-.eE".contains(&byte))
                    .then(|| digits.parse().ok())
                    .flatten()
            });
            read.is_some() && read == said.as_f64()
        }
        _ => false,
    }
}

/// A whole number in decimal, or in the `0x` and `0o` forms. One that only
/// opens with a `0` is octal to the older revision: what it is to that one
/// comes second.
fn whole_number(text: &str) -> (Option<i64>, Option<i64>) {
    let (sign, digits) = match text.strip_prefix('-') {
        Some(digits) => (-1, digits),
        None => (1, text.strip_prefix('+').unwrap_or(text)),
    };
    let read = |digits: &str, radix| {
        let digits = digits
            .starts_with(|c: char| c.is_ascii_hexdigit())
            .then_some(digits)?;
        Some(sign * i64::from_str_radix(digits, radix).ok()?)
    };
    if let Some(hex) = digits.strip_prefix("0x") {
        (read(hex, 16), None)
    } else if let Some(octal) = digits.strip_prefix("0o") {
        (read(octal, 8), None)
    } else {
        (
            read(digits, 10),
            digits.strip_prefix('0').and_then(|octal| read(octal, 8)),
        )
    }
}

/// The lines still to read.
struct Reader<'a> {
    /// A list item's `- ` is blanked out as it is taken, which leaves what
    /// follows it a line like any other.
    lines: Vec<Cow<'a, str>>,
    at: usize,
    depth: usize,
}

impl Reader<'_> {
    /// The next line that says something, past the blank ones and the
    /// comments: its indent and its text. `Some(None)` at the end; `None`,
    /// the refusal, for one indented with a tab.
    fn peek(&mut self) -> Option<Option<(usize, String)>> {
        while let Some(line) = self.lines.get(self.at) {
            let text = line.trim_start_matches(' ');
            if is_blank(text) || text.starts_with('#') {
                self.at += 1;
                continue;
            }
            if text.starts_with('\t') {
                return None;
            }
            return Some(Some((line.len() - text.len(), text.to_string())));
        }
        Some(None)
    }

    /// One level further in, while there are levels left.
    fn deeper<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        if self.depth == MAX_DEPTH {
            return None;
        }
        self.depth += 1;
        let read = read(self);
        self.depth -= 1;
        read
    }

    /// The map whose keys stand at `indent`.
    fn map(&mut self, indent: usize) -> Option<Yaml> {
        self.deeper(|reader| {
            let mut fields = Vec::new();
            let mut named = HashSet::new();
            while let Some((at, text)) = reader.peek()? {
                if at < indent {
                    break;
                }
                let (key, rest) = key_of(&text)?;
                if at > indent || !named.insert(key.clone()) {
                    return None;
                }
                reader.at += 1;
                let rest = rest.trim_start_matches(WHITE);
                let value = if rest.is_empty() || rest.starts_with('#') {
                    match reader.peek()? {
                        // A list may stand right under its key.
                        Some((at, text)) if at == indent && is_item(&text) => reader.list(at)?,
                        _ => reader.below(indent)?,
                    }
                } else {
                    reader.inline(rest, indent)?
                };
                fields.push((key, value));
            }
            (!fields.is_empty()).then_some(Yaml::Map(fields))
        })
    }

    /// The list whose dashes stand at `indent`.
    fn list(&mut self, indent: usize) -> Option<Yaml> {
        self.deeper(|reader| {
            let mut items = Vec::new();
            while let Some((at, text)) = reader.peek()? {
                if at < indent || (at == indent && !is_item(&text)) {
                    break;
                }
                if at > indent {
                    return None;
                }
                let rest = text[1..].trim_start_matches(WHITE);
                items.push(if rest.is_empty() || rest.starts_with('#') {
                    reader.at += 1;
                    reader.below(indent)?
                } else {
                    reader.lines[reader.at].to_mut().replace_range(at..=at, " ");
                    reader.block(at + text.len() - rest.len(), indent)?
                });
            }
            Some(Yaml::List(items))
        })
    }

    /// The value on the lines below a key or a dash that stands at `indent`
    /// and has nothing after it: null, when those lines aren't its.
    fn below(&mut self, indent: usize) -> Option<Yaml> {
        match self.peek()? {
            Some((at, _)) if at > indent => self.block(at, indent),
            _ => Some(plain(String::new())),
        }
    }

    /// The value whose first line, at `at`, is the next one: a list, a map,
    /// or a text. `indent` is its parent's.
    fn block(&mut self, at: usize, indent: usize) -> Option<Yaml> {
        let (_, text) = self.peek()??;
        if is_item(&text) {
            return self.list(at);
        }
        if key_of(&text).is_some() {
            return self.map(at);
        }
        self.at += 1;
        self.inline(&text, indent)
    }

    /// The value `rest` opens, on the line before this one: a text or a
    /// bracketed list or map, which may go on over the lines below.
    fn inline(&mut self, rest: &str, indent: usize) -> Option<Yaml> {
        let (value, after) = match rest.chars().next()? {
            '|' | '>' => return self.block_text(rest, indent),
            '"' | '\'' => {
                let (text, after) = self.quoted(rest)?;
                (Yaml::Scalar { text, plain: false }, after)
            }
            '[' | '{' => {
                let mut flow = Flow {
                    line: rest.chars().collect(),
                    at: 0,
                    reader: self,
                };
                let value = flow.node()?;
                (value, flow.line[flow.at..].iter().collect())
            }
            _ => return self.plain_text(rest, indent),
        };
        // Nothing but a comment may stand after a closing quote or bracket.
        let nothing = is_blank(&after)
            || (after.starts_with(WHITE) && after.trim_start_matches(WHITE).starts_with('#'));
        nothing.then_some(value)
    }

    /// A text without quotes, and the deeper lines below that go on with it:
    /// a line break is a space, a blank line a break.
    fn plain_text(&mut self, rest: &str, indent: usize) -> Option<Yaml> {
        if !opens_a_text(rest) {
            return None;
        }
        let first = before_comment(rest);
        let mut commented = first.len() < rest.len();
        let mut text = first.trim_end_matches(WHITE).to_string();
        while !commented {
            let below = self.lines[self.at..]
                .iter()
                .position(|line| !is_blank(line));
            let Some(blank) = below else { break };
            let line = &self.lines[self.at + blank];
            let words = line.trim_start_matches(' ');
            if line.len() - words.len() <= indent || words.starts_with('#') {
                break;
            }
            let shown = before_comment(words);
            commented = shown.len() < words.len();
            let shown = shown.trim_end_matches(WHITE);
            // A key can't stand inside a text, and a tab is no indent.
            if words.starts_with('\t') || key_of(shown).is_some() {
                return None;
            }
            match blank {
                0 => text.push(' '),
                blank => text.push_str(&"\n".repeat(blank)),
            }
            text.push_str(shown);
            self.at += blank + 1;
        }
        Some(plain(text))
    }

    /// A text under a `|` or a `>`, by its own indent.
    fn block_text(&mut self, header: &str, indent: usize) -> Option<Yaml> {
        let literal = header.starts_with('|');
        let marks = before_comment(&header[1..]).trim_end_matches(WHITE);
        let mut deeper = None;
        let mut ends = None;
        for mark in marks.chars() {
            match mark {
                '1'..='9' if deeper.is_none() => deeper = mark.to_digit(10),
                '+' | '-' if ends.is_none() => ends = Some(mark),
                _ => return None,
            }
        }
        let depth = match deeper {
            Some(deeper) => indent + deeper as usize,
            None => self.lines[self.at..]
                .iter()
                .find(|line| !is_blank(line))
                .map_or(0, |line| line.len() - line.trim_start_matches(' ').len())
                .max(indent + 1),
        };
        let mut text = String::new();
        // Blank lines are counted, and written once a line follows them.
        let mut blank = 0;
        let mut any = false;
        let mut was_set_in = false;
        while let Some(line) = self.lines.get(self.at) {
            let spaces = line.len() - line.trim_start_matches(' ').len();
            if spaces == line.len() && spaces <= depth {
                blank += 1;
                self.at += 1;
                continue;
            }
            if spaces < depth {
                break;
            }
            let words = &line[depth..];
            // A `>` folds the break between two lines at its own indent, and
            // keeps the one beside a line set further in.
            let set_in = words.starts_with([' ', '\t']);
            if any && (literal || was_set_in || set_in) {
                text.push('\n');
            } else if any && blank == 0 {
                text.push(' ');
            }
            text.push_str(&"\n".repeat(blank));
            text.push_str(words);
            (blank, any, was_set_in) = (0, true, set_in);
            self.at += 1;
        }
        if any && ends != Some('-') {
            text.push('\n');
        }
        if ends == Some('+') {
            text.push_str(&"\n".repeat(blank));
        }
        Some(Yaml::Scalar { text, plain: false })
    }

    /// The text of the quotes `rest` opens with, read on over the lines
    /// below until they close, and what is left of the last line.
    fn quoted(&mut self, rest: &str) -> Option<(String, String)> {
        let quote = rest.chars().next()?;
        let mut text = String::new();
        let mut line = rest[1..].to_string();
        loop {
            // Where the text would end without the white space at the end of
            // this line, which a break there folds away.
            let mut solid = text.len();
            let mut joined = false;
            let mut chars = line.chars();
            while let Some(c) = chars.next() {
                if c == quote && quote == '\'' && chars.as_str().starts_with('\'') {
                    chars.next();
                } else if c == quote {
                    return Some((text, chars.as_str().to_string()));
                } else if c == '\\' && quote == '"' {
                    if chars.as_str().is_empty() {
                        joined = true;
                        break;
                    }
                    text.push(escaped(&mut chars)?);
                    solid = text.len();
                    continue;
                }
                text.push(c);
                if !matches!(c, ' ' | '\t') {
                    solid = text.len();
                }
            }
            if !joined {
                text.truncate(solid);
            }
            let blank = self.lines[self.at..]
                .iter()
                .position(|line| !is_blank(line))?;
            line = self.lines[self.at + blank]
                .trim_start_matches(WHITE)
                .to_string();
            self.at += blank + 1;
            match blank {
                0 if joined => {}
                0 => text.push(' '),
                blank => text.push_str(&"\n".repeat(blank)),
            }
        }
    }
}

/// A bracketed list or map, read across the lines it is written over.
struct Flow<'r, 'a> {
    reader: &'r mut Reader<'a>,
    /// The line being read, and how far.
    line: Vec<char>,
    at: usize,
}

impl Flow<'_, '_> {
    /// The next character that says something, not taken.
    fn peek(&mut self) -> Option<char> {
        loop {
            match self.line.get(self.at) {
                None => {
                    self.line = self.reader.lines.get(self.reader.at)?.chars().collect();
                    self.reader.at += 1;
                    self.at = 0;
                }
                Some('#') if self.at == 0 || WHITE.contains(&self.line[self.at - 1]) => {
                    self.at = self.line.len();
                }
                Some(c) if WHITE.contains(c) => self.at += 1,
                Some(c) => return Some(*c),
            }
        }
    }

    fn node(&mut self) -> Option<Yaml> {
        match self.peek()? {
            open @ ('[' | '{') => {
                if self.reader.depth == MAX_DEPTH {
                    return None;
                }
                self.reader.depth += 1;
                self.at += 1;
                let read = if open == '[' { self.list() } else { self.map() };
                self.reader.depth -= 1;
                read
            }
            '"' | '\'' => {
                let rest: String = self.line[self.at..].iter().collect();
                let (text, after) = self.reader.quoted(&rest)?;
                self.line = after.chars().collect();
                self.at = 0;
                Some(Yaml::Scalar { text, plain: false })
            }
            _ => {
                let from = self.at;
                let ends = |at: usize| match self.line[at] {
                    ',' | '[' | ']' | '{' | '}' => true,
                    ':' => self
                        .line
                        .get(at + 1)
                        .is_none_or(|next| WHITE.contains(next) || ",[]{}".contains(*next)),
                    '#' => at > 0 && WHITE.contains(&self.line[at - 1]),
                    _ => false,
                };
                let to = (from..self.line.len())
                    .find(|&at| ends(at))
                    .unwrap_or(self.line.len());
                self.at = to;
                let text: String = self.line[from..to].iter().collect();
                let text = text.trim_end_matches(WHITE);
                opens_a_text(text).then(|| plain(text.to_string()))
            }
        }
    }

    /// The items up to the `]`, a comma after the last one or not.
    fn list(&mut self) -> Option<Yaml> {
        let mut items = Vec::new();
        while self.peek()? != ']' {
            items.push(self.node()?);
            self.comma_or(']')?;
        }
        self.at += 1;
        Some(Yaml::List(items))
    }

    /// The fields up to the `}`. A key alone has a null.
    fn map(&mut self) -> Option<Yaml> {
        let mut fields = Vec::new();
        let mut named = HashSet::new();
        while self.peek()? != '}' {
            let Yaml::Scalar { text: key, .. } = self.node()? else {
                return None;
            };
            let mut value = plain(String::new());
            let line = self.reader.at;
            if self.peek()? == ':' {
                // On a line below it, it would be more of a bare key's text.
                if self.reader.at != line {
                    return None;
                }
                self.at += 1;
                if !matches!(self.peek()?, ',' | '}') {
                    value = self.node()?;
                }
            }
            if !named.insert(key.clone()) {
                return None;
            }
            fields.push((key, value));
            self.comma_or('}')?;
        }
        self.at += 1;
        Some(Yaml::Map(fields))
    }

    /// Take the comma after an item, unless `close` ends them.
    fn comma_or(&mut self, close: char) -> Option<()> {
        match self.peek()? {
            ',' => self.at += 1,
            c if c == close => {}
            _ => return None,
        }
        Some(())
    }
}

fn plain(text: String) -> Yaml {
    Yaml::Scalar { text, plain: true }
}

/// Does `text` open as one without quotes may?
fn opens_a_text(text: &str) -> bool {
    let is_mark = |mark: &str| {
        text.strip_prefix(mark)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(WHITE))
    };
    !text.is_empty()
        && !text.starts_with([
            '&', '*', '!', '|', '>', '%', '@', '`', '#', ',', '[', ']', '{', '}',
        ])
        && !["-", "?", ":"].into_iter().any(is_mark)
}

/// Does a line hold a list's item?
fn is_item(text: &str) -> bool {
    text == "-" || text.starts_with("- ")
}

/// The key a line opens with and what follows its colon, when it has one.
fn key_of(text: &str) -> Option<(String, &str)> {
    if text.starts_with(['"', '\'']) {
        let mut line = Reader {
            lines: Vec::new(),
            at: 0,
            depth: 0,
        };
        let (key, after) = line.quoted(text)?;
        let rest = &text[text.len() - after.len()..];
        let value = rest.trim_start_matches(WHITE).strip_prefix(':')?;
        return (value.is_empty() || value.starts_with(WHITE)).then_some((key, value));
    }
    if text.starts_with([
        '[', '{', ']', '}', ',', '#', '&', '*', '!', '|', '>', '%', '@', '`',
    ]) || text.starts_with("? ")
    {
        return None;
    }
    // The value is left as it is written: a `#` may stand between its quotes.
    let (at, _) = before_comment(text).match_indices(':').find(|(at, _)| {
        text[at + 1..]
            .chars()
            .next()
            .is_none_or(|c| WHITE.contains(&c))
    })?;
    let key = text[..at].trim_end_matches(WHITE);
    (!key.is_empty()).then(|| (key.to_string(), &text[at + 1..]))
}

/// `text` up to the comment it ends on: a `#` with a space before it.
fn before_comment(text: &str) -> &str {
    let mut before = ' ';
    for (at, c) in text.char_indices() {
        if c == '#' && matches!(before, ' ' | '\t') {
            return &text[..at];
        }
        before = c;
    }
    text
}

/// The character that what follows a backslash stands for.
fn escaped(chars: &mut Chars<'_>) -> Option<char> {
    Some(match chars.next()? {
        '0' => '\0',
        'a' => '\x07',
        'b' => '\x08',
        't' | '\t' => '\t',
        'n' => '\n',
        'v' => '\x0b',
        'f' => '\x0c',
        'r' => '\r',
        'e' => '\x1b',
        c @ (' ' | '"' | '/' | '\\') => c,
        'N' => '\u{85}',
        '_' => '\u{a0}',
        'L' => '\u{2028}',
        'P' => '\u{2029}',
        'x' => char::from_u32(hex(chars, 2)?)?,
        'u' => match hex(chars, 4)? {
            // JSON's way of writing what four digits don't reach.
            high @ 0xD800..0xDC00 => {
                let low =
                    (chars.next()? == '\\' && chars.next()? == 'u').then(|| hex(chars, 4))??;
                let low = low.checked_sub(0xDC00).filter(|low| *low < 0x400)?;
                char::from_u32(0x1_0000 + ((high - 0xD800) << 10) + low)?
            }
            code => char::from_u32(code)?,
        },
        'U' => char::from_u32(hex(chars, 8)?)?,
        _ => return None,
    })
}

/// The number the next `digits` characters spell.
fn hex(chars: &mut Chars<'_>, digits: usize) -> Option<u32> {
    let text = chars.as_str().get(..digits)?;
    if !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    chars.nth(digits - 1);
    u32::from_str_radix(text, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// `block` reads as exactly `json`, and as nothing that differs from it.
    fn reads_as(block: &str, json: Value) {
        let yaml = parse(block).unwrap_or_else(|| panic!("reads:\n{block}"));
        assert!(same(&yaml, &json), "{block}\n{yaml:#?}\n{json:#}");
    }

    fn refused(block: &str) {
        assert_eq!(parse(block), None, "{block}");
    }

    #[test]
    fn plain_and_quoted_scalars_are_their_text() {
        reads_as(
            "name: pdf\n\
             description: Fill in PDF forms, and read C# and a#b\n\
             url: https://example.com/a:b\n\
             single: 'It''s \\n here'\n\
             double: \"a\\tb \\\"c\\\" \\u00e9 \\x41\\\\\"\n\
             empty: ''\n",
            json!({
                "name": "pdf",
                "description": "Fill in PDF forms, and read C# and a#b",
                "url": "https://example.com/a:b",
                "single": "It's \\n here",
                "double": "a\tb \"c\" é A\\",
                "empty": "",
            }),
        );
    }

    /// `description: Deploy: to ECS` is an error to a strict reader and a
    /// sentence to everyone who writes one. A server that serves it read it
    /// as the sentence.
    #[test]
    fn a_colon_in_a_sentence_is_part_of_it() {
        reads_as(
            "description: Deploy: to ECS",
            json!({"description": "Deploy: to ECS"}),
        );
    }

    #[test]
    fn comments_and_blank_lines_say_nothing() {
        reads_as(
            "# the skill\n\nname: pdf # not this\n\n  # nor this\nlicense: \"MIT\"  # a licence\n",
            json!({"name": "pdf", "license": "MIT"}),
        );
    }

    /// A long description is written over several lines four ways, and each
    /// folds by its own rules.
    /// ` #` opens a comment in a bare text, and is text between quotes.
    #[test]
    fn a_hash_between_quotes_is_no_comment() {
        reads_as(
            "a: \"closes #12\"\nb: 1",
            json!({"a": "closes #12", "b": 1}),
        );
        reads_as("a: 'closes #12' # so", json!({"a": "closes #12"}));
        reads_as(
            "a: \"closes #12\n  and #13\"",
            json!({"a": "closes #12 and #13"}),
        );
        reads_as("a: ['x #1', \"y #2\"]", json!({"a": ["x #1", "y #2"]}));
        reads_as(
            "- x: '#1 #2'".replace("- ", "a:\n- ").as_str(),
            json!({"a": [{"x": "#1 #2"}]}),
        );
    }

    /// The space and the tab are YAML's white space. The wide space of a
    /// Japanese text is a character like any other.
    #[test]
    fn a_wide_space_is_text() {
        let wide = "x:\u{3000}y";
        reads_as(
            &format!("a: b\n  {wide}"),
            json!({"a": format!("b {wide}")}),
        );
        reads_as(
            &format!("a: \"b\n  \u{3000}{wide}\""),
            json!({"a": format!("b \u{3000}{wide}")}),
        );
        reads_as(&format!("a: [{wide}, z]"), json!({"a": [wide, "z"]}));
    }

    /// JSON is YAML, and what a server's serializer may write.
    #[test]
    fn the_whole_may_be_a_map_in_brackets() {
        reads_as(
            "{\"name\": \"pdf\",\n  \"metadata\": {\"by\": \"acme\"}}\n",
            json!({"name": "pdf", "metadata": {"by": "acme"}}),
        );
        refused("{\"name\": \"pdf\"}\nlicense: MIT");
        refused("[\"name\", \"pdf\"]");
    }

    #[test]
    fn lines_fold_the_way_each_style_folds_them() {
        reads_as(
            "a: one\n  two\n  three\n\n  four\nb: x\n",
            json!({"a": "one two three\nfour", "b": "x"}),
        );
        reads_as(
            "a: \"one\n  two\n\n  three \\\n  four\"\nb: 'x\n  y'\n",
            json!({"a": "one two\nthree four", "b": "x y"}),
        );
        reads_as(
            "a: >\n  one\n  two\n\n  three\n    kept\n  four\nb: x",
            json!({"a": "one two\nthree\n  kept\nfour\n", "b": "x"}),
        );
        reads_as(
            "a: |\n  one\n    two\n\n  three\n\nb: x",
            json!({"a": "one\n  two\n\nthree\n", "b": "x"}),
        );
        // A space that is escaped is no end of a line.
        reads_as("a: \"one\\ \n  two\"\n", json!({"a": "one  two"}));
        // What ends the block: nothing, or every line there was.
        reads_as(
            "a: >-\n  one\n  two\n\nb: x",
            json!({"a": "one two", "b": "x"}),
        );
        reads_as("a: |-\n  one\n\nb: x", json!({"a": "one", "b": "x"}));
        reads_as("a: |+\n  one\n\nb: x", json!({"a": "one\n\n", "b": "x"}));
        // The first line's own indent, said outright.
        reads_as("a: |2\n    one\n  two\n", json!({"a": "  one\ntwo\n"}));
    }

    #[test]
    fn a_value_may_start_on_the_next_line() {
        reads_as(
            "description:\n  Fill in forms\n  and read them\nname: pdf",
            json!({"description": "Fill in forms and read them", "name": "pdf"}),
        );
        reads_as(
            "description:\n  \"Fill in: forms\"\nname: pdf",
            json!({"description": "Fill in: forms", "name": "pdf"}),
        );
    }

    #[test]
    fn maps_and_lists_nest() {
        reads_as(
            "name: pdf\n\
             metadata:\n  author: acme\n  version: \"1.0\"\n  deep:\n    er: yes it is\n\
             allowed-tools:\n  - Read\n  - Bash(git:*)\n\
             tags:\n- one\n- two\n\
             flow: [a, \"b, c\", 'd']\n\
             inline: {x: 1, \"y\": [true, null]}\n\
             nothing:\n\
             last: 1\n",
            json!({
                "name": "pdf",
                "metadata": {"author": "acme", "version": "1.0", "deep": {"er": "yes it is"}},
                "allowed-tools": ["Read", "Bash(git:*)"],
                "tags": ["one", "two"],
                "flow": ["a", "b, c", "d"],
                "inline": {"x": 1, "y": [true, null]},
                "nothing": null,
                "last": 1,
            }),
        );
        reads_as(
            "hooks:\n  - matcher: Bash\n    run: check\n  - matcher: Edit\n    run:\n      - a\n      - b\n",
            json!({"hooks": [
                {"matcher": "Bash", "run": "check"},
                {"matcher": "Edit", "run": ["a", "b"]},
            ]}),
        );
        reads_as(
            "flow: [\n  a,\n  b,\n]\nafter: x",
            json!({"flow": ["a", "b"], "after": "x"}),
        );
        reads_as("a: []\nb: {}", json!({"a": [], "b": {}}));
    }

    /// `1.0` is a number to one parser and the server's own text to another;
    /// both mean what the file says. A quoted one is text alone.
    #[test]
    fn an_unquoted_word_is_what_either_revision_makes_of_it() {
        for (yaml, json) in [
            ("1.0", json!(1.0)),
            ("1.0", json!("1.0")),
            ("1.0", json!(1)),
            ("1e3", json!(1000)),
            ("0x1F", json!(31)),
            ("-025", json!(-25)),
            ("-025", json!(-21)),
            ("true", json!(true)),
            ("True", json!(true)),
            ("true", json!("true")),
            ("yes", json!(true)),
            ("off", json!(false)),
            ("no", json!("no")),
            ("null", json!(null)),
            ("~", json!(null)),
            ("", json!(null)),
            ("2026-07-28", json!("2026-07-28")),
        ] {
            reads_as(&format!("a: {yaml}"), json!({ "a": json }));
        }
        for (yaml, json) in [
            ("'1'", json!(1)),
            ("\"true\"", json!(true)),
            ("''", json!(null)),
            ("1", json!(2)),
            ("0x-5", json!(-5)),
            ("true", json!(false)),
            ("1", json!(true)),
            ("x", json!(null)),
            ("[1]", json!(1)),
            ("[1]", json!([1, 2])),
            ("{a: 1}", json!({"a": 1, "b": 2})),
            ("{a: 1, b: 2}", json!({"a": 1})),
        ] {
            let read = parse(&format!("a: {yaml}")).expect("reads");
            assert!(!same(&read, &json!({ "a": json })), "{yaml} is not {json}");
        }
    }

    /// White space at a value's ends means nothing to anyone, and a server
    /// that trims what its parser gave it is not lying about the skill.
    #[test]
    fn the_white_space_around_a_text_is_no_difference() {
        reads_as("a: >\n  one\n  two\n", json!({"a": "one two"}));
        reads_as("a: ' x '", json!({"a": "x"}));
        let read = parse("a: x y").expect("reads");
        assert!(!same(&read, &json!({"a": "x  y"})));
    }

    #[test]
    fn a_key_is_a_word_quoted_or_not() {
        reads_as(
            "\"name\": pdf\n'other key': 1\nplain key: 2\n",
            json!({"name": "pdf", "other key": 1, "plain key": 2}),
        );
    }

    /// Refused, never guessed at: what is read here is held against what the
    /// user was shown.
    #[test]
    fn what_it_does_not_know_is_refused() {
        refused("");
        refused("just words");
        refused("- a\n- list");
        refused("a: &anchor x\nb: *anchor");
        refused("a: !!str x");
        refused("a:\n\tb: tab");
        refused("? complex\n: key");
        refused("a: \"never closed");
        refused("a: [never, closed");
        refused("a: {never: closed");
        refused("a: x\n  b: deeper than its place\n c: odd");
        refused("a: 1\na: 2");
        refused("a: \"x\" trailing");
        refused("a: \"\\q\"");
        // A comment has a space before it, and a bare key its colon beside it.
        refused("a: [1,#no]");
        refused("a: [- x]");
        refused("a: {? x: 1}");
        refused("a: {b\n  ::c}");
    }

    /// A server writes the file, and each level is a call deeper.
    #[test]
    fn a_nesting_without_end_is_refused() {
        let maps = |levels: usize| {
            let above: String = (1..levels)
                .map(|level| format!("{}a:\n", " ".repeat(level - 1)))
                .collect();
            format!("{above}{}a: x", " ".repeat(levels - 1))
        };
        assert!(parse(&maps(MAX_DEPTH)).is_some());
        refused(&maps(MAX_DEPTH + 1));
        let lists = |levels: usize| format!("a: {}{}", "[".repeat(levels), "]".repeat(levels));
        assert!(parse(&lists(MAX_DEPTH - 1)).is_some());
        refused(&lists(MAX_DEPTH));
        refused(&lists(1_000_000));
    }

    #[test]
    fn a_difference_is_the_first_field_that_has_one() {
        let read = parse("name: pdf\nmetadata:\n  by: acme").expect("reads");
        let listed = |json: Value| json.as_object().cloned().expect("a map");
        for (json, field) in [
            (json!({"name": "pdf", "metadata": {"by": "acme"}}), None),
            (json!({"metadata": {"by": "acme"}, "name": "pdf"}), None),
            (json!({"name": "doc", "metadata": {}}), Some("name")),
            (
                json!({"name": "pdf", "metadata": {"by": "me"}}),
                Some("metadata"),
            ),
            (json!({"name": "pdf"}), Some("metadata")),
            (
                json!({"name": "pdf", "metadata": {"by": "acme"}, "hooks": 1}),
                Some("hooks"),
            ),
        ] {
            assert_eq!(difference(&read, &listed(json)).as_deref(), field);
        }
    }

    /// The frontmatter of the skill Vercel serves, the one live server that
    /// had one to check against.
    #[test]
    fn a_real_frontmatter_reads() {
        reads_as(
            "name: optimize-performance\n\
             description: Use when the user wants a deployed Vercel project to be faster or more \
             reliable, or to use less of its plan's included usage, with this server's project, \
             error, deployment and observability tools. Covers slow routes, caching, cold starts, \
             Core Web Vitals, page weight, errors and build time. Not for deploying, debugging \
             one failed deployment, or buying anything.",
            json!({
                "name": "optimize-performance",
                "description": "Use when the user wants a deployed Vercel project to be faster \
                    or more reliable, or to use less of its plan's included usage, with this \
                    server's project, error, deployment and observability tools. Covers slow \
                    routes, caching, cold starts, Core Web Vitals, page weight, errors and build \
                    time. Not for deploying, debugging one failed deployment, or buying anything.",
            }),
        );
    }
}
