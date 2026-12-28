//! MCP elicitation — the pure half (`docs/extensions/mcp-elicitation.md`):
//! what a server asks the user in the middle of its work, read from either
//! era's request, the rules an answer has to keep, and the answer's shape.
//!
//! A form's schema is a small one by design: named fields, each a text, a
//! number or a pick. [`ElicitField`] is one of them, and a yes or no is a
//! pick of two. A page to go to ([`ElicitAsk::Url`]) is the other kind:
//! what is typed there never passes through this app, which is what it is
//! for.

use std::ops::Range;

use serde_json::{Map, Value, json};
use url::{Position, Url};

use super::protocol::RpcError;

/// What a server asks.
#[derive(Debug, Clone, PartialEq)]
pub struct Elicitation {
    /// Why it asks, in its own words.
    pub message: String,
    pub ask: ElicitAsk,
}

impl Elicitation {
    /// Put what the user reads of it through `hide`, which masks their
    /// secrets. What the server gets back stays as it said it, so a value it
    /// suggests that `hide` would change is not suggested any more.
    ///
    /// # Errors
    /// Why it can't be shown at all: it is a page with a secret in its
    /// address, which leads there only as it is.
    pub fn hide(&mut self, hide: impl Fn(&str) -> String) -> Result<(), String> {
        let stays = |text: &str| hide(text) == text;
        self.message = hide(&self.message);
        let fields = match &mut self.ask {
            ElicitAsk::Form(fields) => fields,
            ElicitAsk::Url(page) if stays(&page.url) && stays(&percent_decoded(&page.url)) => {
                return Ok(());
            }
            ElicitAsk::Url(_) => {
                return Err("the address of the page has a stored secret in it".to_string());
            }
        };
        for field in fields {
            field.title = hide(&field.title);
            if let Some(description) = &mut field.description {
                *description = hide(description);
            }
            match &mut field.kind {
                ElicitKind::Text(text) => {
                    text.default = text.default.take().filter(|it| stays(it));
                    // A value may have its dots and dashes escaped there.
                    text.hides_pattern = text
                        .pattern
                        .as_ref()
                        .is_some_and(|it| !stays(it) || !stays(&it.replace('\\', "")));
                }
                ElicitKind::Number(number) => {
                    number.default = number.default.take().filter(|it| stays(&it.to_string()));
                }
                ElicitKind::List { default, .. } => default.retain(|it| stays(it)),
                ElicitKind::Choice { options, .. } | ElicitKind::Choices { options, .. } => {
                    for option in options {
                        option.label = hide(&option.label);
                    }
                }
            }
        }
        Ok(())
    }
}

/// `address` with what is percent-encoded in it written out, as the server it
/// leads to reads it.
fn percent_decoded(address: &str) -> String {
    let hex = |byte: &u8| char::from(*byte).to_digit(16);
    let mut rest = address.as_bytes();
    let mut decoded = Vec::with_capacity(rest.len());
    while let [first, after @ ..] = rest {
        let encoded = match after {
            [high, low, ..] if *first == b'%' => hex(high).zip(hex(low)),
            _ => None,
        };
        let byte = encoded.and_then(|(high, low)| u8::try_from(high * 16 + low).ok());
        decoded.push(byte.unwrap_or(*first));
        rest = &after[if byte.is_some() { 2 } else { 0 }..];
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// How it wants to be answered.
#[derive(Debug, Clone, PartialEq)]
pub enum ElicitAsk {
    /// By values the server gets. With no fields it asks for a yes alone.
    Form(Vec<ElicitField>),
    /// By a visit to a page. The server is told that it was made, and sees
    /// the rest for itself.
    Url(ElicitUrl),
}

/// The page a server sends the user to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElicitUrl {
    /// The whole address, as a browser goes there.
    pub url: String,
    /// The part of it that says whose page it is, by its place in it.
    pub host: Range<usize>,
    /// What a careful reader would want pointed out about it.
    pub caution: Option<&'static str>,
    /// What a legacy server calls it, when it says that the user is done
    /// ([`completed_elicitation`]).
    pub id: Option<String>,
}

/// One field of a form.
#[derive(Debug, Clone, PartialEq)]
pub struct ElicitField {
    /// What the server calls it.
    pub key: String,
    /// What the user reads.
    pub title: String,
    pub description: Option<String>,
    pub required: bool,
    pub kind: ElicitKind,
}

/// What a field takes.
#[derive(Debug, Clone, PartialEq)]
pub enum ElicitKind {
    Text(ElicitText),
    Number(ElicitNumber),
    /// One of the options; `default` is its index. A yes or no is one too.
    Choice {
        options: Vec<ElicitOption>,
        default: Option<usize>,
    },
    /// Any of the options.
    Choices {
        options: Vec<ElicitOption>,
        default: Vec<usize>,
        count: ElicitCount,
    },
    /// A list of the user's own words, typed with commas between them.
    List {
        default: Vec<String>,
        count: ElicitCount,
    },
}

/// One option of a pick.
#[derive(Debug, Clone, PartialEq)]
pub struct ElicitOption {
    /// What the server gets.
    pub value: Value,
    pub label: String,
}

/// How many a field takes, at least and at most.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ElicitCount {
    pub min: Option<usize>,
    pub max: Option<usize>,
}

/// What a text has to be.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ElicitText {
    pub format: Option<ElicitFormat>,
    /// In characters.
    pub length: ElicitCount,
    pub pattern: Option<String>,
    /// Is the pattern one the user can't be shown ([`Elicitation::hide`])?
    pub hides_pattern: bool,
    pub default: Option<String>,
}

/// The formats a schema may name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElicitFormat {
    Email,
    Uri,
    Date,
    DateTime,
}

/// What a number has to be.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ElicitNumber {
    pub whole: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub default: Option<Value>,
}

/// What the user said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElicitAnswer {
    /// Yes: with a form's values, or `None` for a page they went to.
    Accept(Option<Map<String, Value>>),
    /// No, said out loud.
    Decline,
    /// Put away without an answer.
    Cancel,
}

impl ElicitAnswer {
    /// As the server reads it. A form's values are there even when there
    /// are none, which some servers insist on.
    #[must_use]
    pub fn result(&self) -> Value {
        match self {
            Self::Accept(Some(values)) => json!({"action": "accept", "content": values}),
            Self::Accept(None) => json!({"action": "accept"}),
            Self::Decline => json!({"action": "decline"}),
            Self::Cancel => json!({"action": "cancel"}),
        }
    }
}

/// How a question to the user went, for the note a call's cell carries. The
/// values they gave are the server's alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElicitSaid {
    Accepted,
    Declined,
    /// Put away without an answer.
    Dismissed,
    /// There was nobody to ask in this run.
    Nobody,
}

impl ElicitSaid {
    const ALL: [Self; 4] = [
        Self::Accepted,
        Self::Declined,
        Self::Dismissed,
        Self::Nobody,
    ];

    const fn opening(self) -> &'static str {
        match self {
            Self::Accepted => "User accepted “",
            Self::Declined => "User declined “",
            Self::Dismissed => "User dismissed “",
            Self::Nobody => "Nobody was there to answer “",
        }
    }

    /// The note: `User accepted “Delete the project?”`.
    #[must_use]
    pub fn note(self, question: &str) -> String {
        format!("{}{question}”", self.opening())
    }
}

/// The part of a cell's note that says what the user was asked and answered
/// ([`ElicitSaid::note`]), in a note that says other things too: who allowed
/// the call, what a hook did.
#[must_use]
pub fn answers_in(note: &str) -> Option<&str> {
    let start = ElicitSaid::ALL
        .iter()
        .filter_map(|said| note.find(said.opening()))
        .min()?;
    let end = note.rfind('”')? + '”'.len_utf8();
    note.get(start..end)
}

/// Read an `elicitation/create`'s params.
///
/// # Errors
/// What this app can't ask, for the server or the model to read: a mode or a
/// kind of field it doesn't know, a page that is none, or more than it keeps.
pub fn parse_elicitation(params: &Value) -> Result<Elicitation, String> {
    if is_over(params, MAX_QUESTION_BYTES) {
        return Err(format!(
            "the question is over {} KB",
            MAX_QUESTION_BYTES / 1024
        ));
    }
    let ask = match params.get("mode") {
        None | Some(Value::Null) => ElicitAsk::Form(parse_form(params)?),
        Some(Value::String(mode)) if mode == "form" => ElicitAsk::Form(parse_form(params)?),
        Some(Value::String(mode)) if mode == "url" => ElicitAsk::Url(
            parse_page(params).ok_or("the server names no address a browser could open")?,
        ),
        Some(mode) => return Err(format!("this app can't ask in the mode {mode}")),
    };
    let mut message = text_of(params, "message").map_or_else(String::new, clean);
    if let Some((end, _)) = message.char_indices().nth(MAX_MESSAGE) {
        message.truncate(end);
        message.push('…');
    }
    Ok(Elicitation { message, ask })
}

/// The pages a legacy server's "do this first" error names: a call it can't
/// serve until the user has been to them. `None` for any other error.
#[must_use]
pub fn required_urls(error: &RpcError) -> Option<Vec<Elicitation>> {
    if error.code != -32042 {
        return None;
    }
    let asked = error.data.as_ref()?.get("elicitations")?.as_array()?;
    let pages: Vec<Elicitation> = asked
        .iter()
        .filter_map(|params| parse_elicitation(params).ok())
        .filter(|asked| matches!(asked.ask, ElicitAsk::Url(_)))
        .collect();
    (!pages.is_empty()).then_some(pages)
}

/// Which page a legacy server says the user is done with, from its
/// `notifications/elicitation/complete`.
#[must_use]
pub fn completed_elicitation(params: &Value) -> Option<&str> {
    text_of(params, "elicitationId")
}

fn text_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// The most a question may hold, as JSON: it is kept for as long as the user
/// takes to answer, and others behind it.
const MAX_QUESTION_BYTES: usize = 256 * 1024;

/// Is `value` over `most` bytes as JSON? It is written to nowhere to find
/// out, and no further than it takes.
fn is_over(value: &Value, most: usize) -> bool {
    struct Room(usize);
    impl std::io::Write for Room {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let left = self.0.checked_sub(bytes.len());
            self.0 = left.ok_or(std::io::ErrorKind::StorageFull)?;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Room(most), value).is_err()
}

/// The most of a server's message that is shown. It is built anew with each
/// frame, and nobody reads more of it before they answer.
const MAX_MESSAGE: usize = 20_000;

/// A server's words as they may be painted: its line breaks, and no other
/// character that acts on a terminal or turns the reading direction round.
fn clean(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\t', " ")
        .chars()
        .filter(|&c| c == '\n' || !(c.is_control() || turns_direction(c)))
        .collect::<String>()
        .trim()
        .to_string()
}

/// [`clean`], on one row.
fn clean_row(text: &str) -> String {
    clean(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The marks that reorder what follows them, which can make an address or a
/// label read as another.
const fn turns_direction(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn parse_page(params: &Value) -> Option<ElicitUrl> {
    let url = Url::parse(text_of(params, "url")?.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let name = url.host_str()?;
    // A name in another alphabet travels in `xn--` spelling, and one letter
    // of it may be there to pass for another.
    let caution = if name.split('.').any(|label| label.starts_with("xn--")) {
        Some("The address has letters that can be look-alikes")
    } else if !url.username().is_empty() || url.password().is_some() {
        Some("What stands before the @ in the address says nothing about whose it is")
    } else if url.scheme() == "http" && !is_this_machine(&url) {
        Some("The connection is not encrypted")
    } else {
        None
    };
    Some(ElicitUrl {
        host: url[..Position::BeforeHost].len()..url[..Position::AfterPort].len(),
        caution,
        id: text_of(params, "elicitationId").map(str::to_string),
        url: url.into(),
    })
}

fn is_this_machine(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(name)) => name == "localhost" || name.ends_with(".localhost"),
        Some(url::Host::Ipv4(address)) => address.is_loopback(),
        Some(url::Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    }
}

fn parse_form(params: &Value) -> Result<Vec<ElicitField>, String> {
    let schema = params.get("requestedSchema").unwrap_or(&Value::Null);
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    properties
        .iter()
        .map(|(key, schema)| {
            let kind = parse_kind(schema)
                .ok_or_else(|| format!("this app can't ask for the field {}", clean_row(key)))?;
            let words = |name: &str| {
                text_of(schema, name)
                    .map(clean_row)
                    .filter(|text| !text.is_empty())
            };
            Ok(ElicitField {
                title: words("title").unwrap_or_else(|| clean_row(key)),
                description: words("description"),
                required: required.contains(&key.as_str()),
                kind,
                key: key.clone(),
            })
        })
        .collect()
}

/// What a field's schema takes, or `None` for a kind there is no asking for.
fn parse_kind(schema: &Value) -> Option<ElicitKind> {
    let default = schema.get("default").filter(|value| !value.is_null());
    if let Some(options) = parse_options(schema) {
        return Some(ElicitKind::Choice {
            default: default.and_then(|value| index_of(&options, value)),
            options,
        });
    }
    if schema.get("enum").is_some() {
        return None;
    }
    // An optional field from the older Python servers: this, or null.
    if let Some(either) = schema.get("anyOf").and_then(Value::as_array) {
        let mut kinds = either
            .iter()
            .filter(|kind| text_of(kind, "type") != Some("null"));
        let (Some(only), None) = (kinds.next(), kinds.next()) else {
            return None;
        };
        let mut merged = only.as_object()?.clone();
        for (key, value) in schema.as_object()? {
            if key != "anyOf" {
                merged.insert(key.clone(), value.clone());
            }
        }
        return parse_kind(&Value::Object(merged));
    }
    let count = |min: &str, max: &str| ElicitCount {
        min: count_of(schema, min),
        max: count_of(schema, max),
    };
    match type_of(schema)? {
        "string" => Some(ElicitKind::Text(ElicitText {
            format: text_of(schema, "format").and_then(|format| match format {
                "email" => Some(ElicitFormat::Email),
                "uri" => Some(ElicitFormat::Uri),
                "date" => Some(ElicitFormat::Date),
                "date-time" => Some(ElicitFormat::DateTime),
                _ => None,
            }),
            length: count("minLength", "maxLength"),
            pattern: text_of(schema, "pattern").map(str::to_string),
            hides_pattern: false,
            default: default.and_then(Value::as_str).map(str::to_string),
        })),
        kind @ ("number" | "integer") => Some(ElicitKind::Number(ElicitNumber {
            whole: kind == "integer",
            min: schema.get("minimum").and_then(Value::as_f64),
            max: schema.get("maximum").and_then(Value::as_f64),
            default: default.filter(|value| value.is_number()).cloned(),
        })),
        "boolean" => {
            let options = [("Yes", true), ("No", false)].map(|(label, value)| ElicitOption {
                value: Value::Bool(value),
                label: label.to_string(),
            });
            Some(ElicitKind::Choice {
                default: default.and_then(|value| index_of(&options, value)),
                options: options.into(),
            })
        }
        "array" => {
            let count = count("minItems", "maxItems");
            let items = schema.get("items")?;
            let defaults = default.and_then(Value::as_array).into_iter().flatten();
            match parse_options(items) {
                Some(options) => Some(ElicitKind::Choices {
                    default: defaults
                        .filter_map(|value| index_of(&options, value))
                        .collect(),
                    options,
                    count,
                }),
                None if type_of(items) == Some("string") => Some(ElicitKind::List {
                    default: defaults
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect(),
                    count,
                }),
                None => None,
            }
        }
        _ => None,
    }
}

/// A schema's type; the other one, where it is a type or null.
fn type_of(schema: &Value) -> Option<&str> {
    match schema.get("type")? {
        Value::String(kind) => Some(kind),
        Value::Array(kinds) => {
            let mut kinds = kinds
                .iter()
                .filter_map(Value::as_str)
                .filter(|kind| *kind != "null");
            kinds.next().filter(|_| kinds.next().is_none())
        }
        _ => None,
    }
}

fn count_of(schema: &Value, key: &str) -> Option<usize> {
    usize::try_from(schema.get(key)?.as_u64()?).ok()
}

/// The options a schema lists: an `enum`, with `enumNames` beside it in the
/// older form, or a `const` and a `title` apiece.
fn parse_options(schema: &Value) -> Option<Vec<ElicitOption>> {
    let label = |value: &Value| match value {
        Value::String(text) => clean_row(text),
        other => other.to_string(),
    };
    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        let names = schema.get("enumNames").and_then(Value::as_array);
        let options: Vec<ElicitOption> = values
            .iter()
            .enumerate()
            .map(|(index, value)| ElicitOption {
                label: names
                    .and_then(|names| names.get(index)?.as_str())
                    .map_or_else(|| label(value), clean_row),
                value: value.clone(),
            })
            .collect();
        return (!options.is_empty()).then_some(options);
    }
    let listed = ["oneOf", "anyOf"]
        .iter()
        .find_map(|key| schema.get(key).and_then(Value::as_array))?;
    let options: Vec<ElicitOption> = listed
        .iter()
        .map(|option| {
            let value = option.get("const")?;
            Some(ElicitOption {
                label: text_of(option, "title").map_or_else(|| label(value), clean_row),
                value: value.clone(),
            })
        })
        .collect::<Option<_>>()?;
    (!options.is_empty()).then_some(options)
}

fn index_of(options: &[ElicitOption], value: &Value) -> Option<usize> {
    options.iter().position(|option| option.value == *value)
}

/// What an answer that isn't there is told, where one has to be.
const REQUIRED: &str = "This one is required";

/// The same, where an empty text is one the server takes: another Enter says
/// that it is meant.
pub(crate) const BLANK_AGAIN: &str = "This one is required — press Enter again to leave it empty";

impl ElicitField {
    /// What an empty typed field shows for it: a text that would do, or what
    /// one has to be. `None` where anything does.
    #[must_use]
    pub fn example(&self) -> Option<String> {
        match &self.kind {
            ElicitKind::Text(rules) => match rules.format {
                Some(ElicitFormat::Email) => Some("name@example.com".to_string()),
                Some(ElicitFormat::Uri) => Some("https://example.com".to_string()),
                Some(ElicitFormat::Date) => Some("2026-12-31".to_string()),
                Some(ElicitFormat::DateTime) => Some("2026-12-31T09:30:00Z".to_string()),
                None => rules.length.words("character"),
            },
            ElicitKind::Number(rules) => {
                let kind = if rules.whole {
                    "a whole number"
                } else {
                    "a number"
                };
                Some(match (rules.min, rules.max) {
                    (Some(min), Some(max)) => format!("{kind} from {min} to {max}"),
                    (Some(min), None) => format!("{kind}, {min} or more"),
                    (None, Some(max)) => format!("{kind}, {max} or less"),
                    (None, None) => kind.to_string(),
                })
            }
            ElicitKind::List { .. } => Some("one, two, three".to_string()),
            ElicitKind::Choice { .. } | ElicitKind::Choices { .. } => None,
        }
    }

    /// What a typed field opens with.
    #[must_use]
    pub fn default_text(&self) -> String {
        match &self.kind {
            ElicitKind::Text(rules) => rules.default.clone().unwrap_or_default(),
            ElicitKind::Number(rules) => rules
                .default
                .as_ref()
                .map_or_else(String::new, Value::to_string),
            ElicitKind::List { default, .. } => written_words(default),
            ElicitKind::Choice { .. } | ElicitKind::Choices { .. } => String::new(),
        }
    }

    /// The value `text` gives a typed field; `None` leaves it out.
    ///
    /// # Errors
    /// What to change about it.
    pub fn typed(&self, text: &str) -> Result<Option<Value>, String> {
        if text.trim().is_empty() {
            return self.nothing();
        }
        match &self.kind {
            ElicitKind::Text(rules) => rules.read(text).map(Some),
            ElicitKind::Number(rules) => rules.read(text.trim()).map(Some),
            ElicitKind::List { count, .. } => {
                let words = read_words(text)?;
                if words.is_empty() {
                    return self.nothing();
                }
                count.check(words.len(), "Enter", "")?;
                Ok(Some(json!(words)))
            }
            ElicitKind::Choice { .. } | ElicitKind::Choices { .. } => Ok(None),
        }
    }

    /// The value the options at `picked` give a pick; `None` leaves it out.
    ///
    /// # Errors
    /// What to change about them.
    pub fn picked(&self, picked: &[usize]) -> Result<Option<Value>, String> {
        let value = |options: &[ElicitOption], index: usize| {
            options.get(index).map(|option| option.value.clone())
        };
        match &self.kind {
            _ if picked.is_empty() => self.nothing(),
            ElicitKind::Choice { options, .. } => Ok(value(options, picked[0])),
            ElicitKind::Choices { options, count, .. } => {
                count.check(picked.len(), "Pick", "")?;
                let values: Vec<Value> = picked
                    .iter()
                    .filter_map(|&index| value(options, index))
                    .collect();
                Ok(Some(Value::Array(values)))
            }
            ElicitKind::Text(_) | ElicitKind::Number(_) | ElicitKind::List { .. } => Ok(None),
        }
    }

    /// What the field has with nothing in it, where its schema takes that: an
    /// empty text or an empty list.
    #[must_use]
    pub fn blank(&self) -> Option<Value> {
        match &self.kind {
            ElicitKind::Text(rules) => rules.read("").ok(),
            ElicitKind::Choices { count, .. } | ElicitKind::List { count, .. } => {
                (count.min.unwrap_or(0) == 0).then(|| json!([]))
            }
            ElicitKind::Number(_) | ElicitKind::Choice { .. } => None,
        }
    }

    /// What a field that was given nothing sends. One the server can do
    /// without is left out — unless it has a default, which the server would
    /// fall back on and the user has cleared. A text that has to be there is
    /// mostly one that wasn't typed yet, so an empty one has to be confirmed
    /// ([`BLANK_AGAIN`]) where the server doesn't suggest it.
    fn nothing(&self) -> Result<Option<Value>, String> {
        let (has_default, wants_a_word) = match &self.kind {
            ElicitKind::Text(rules) => {
                let default = rules.default.as_deref();
                (default.is_some(), default != Some(""))
            }
            ElicitKind::Choices { default, .. } => (!default.is_empty(), false),
            ElicitKind::List { default, .. } => (!default.is_empty(), false),
            ElicitKind::Number(_) | ElicitKind::Choice { .. } => (false, false),
        };
        match self.blank() {
            None if self.required => Err(REQUIRED.to_string()),
            Some(_) if self.required && wants_a_word => Err(BLANK_AGAIN.to_string()),
            blank => Ok(blank.filter(|_| self.required || has_default)),
        }
    }
}

impl ElicitCount {
    /// Its bounds as a reader takes them; `None` where there are none.
    fn words(self, unit: &str) -> Option<String> {
        let some = |count: usize| match count {
            1 => format!("1 {unit}"),
            _ => format!("{count} {unit}s"),
        };
        match (self.min.filter(|min| *min > 1), self.max) {
            (Some(min), Some(max)) if min == max => Some(some(min)),
            (Some(min), Some(max)) => Some(format!("{min} to {}", some(max))),
            (Some(min), None) => Some(format!("at least {}", some(min))),
            (None, Some(max)) => Some(format!("up to {}", some(max))),
            (None, None) => None,
        }
    }

    /// Is `n` as many as it takes? `verb` and `unit` word the answer.
    fn check(self, n: usize, verb: &str, unit: &str) -> Result<(), String> {
        let unit = |count: usize| match (unit, count) {
            ("", _) => String::new(),
            (unit, 1) => format!(" {unit}"),
            (unit, _) => format!(" {unit}s"),
        };
        match (self.min, self.max) {
            (Some(min), _) if n < min => Err(format!("{verb} at least {min}{}", unit(min))),
            (_, Some(max)) if n > max => Err(format!("{verb} at most {max}{}", unit(max))),
            _ => Ok(()),
        }
    }
}

impl ElicitText {
    fn read(&self, text: &str) -> Result<Value, String> {
        // A format has no room for the spaces a paste brings along.
        let text = if self.format.is_some() {
            text.trim()
        } else {
            text
        };
        self.length
            .check(text.chars().count(), "Enter", "character")?;
        if let Some(format) = self.format {
            format.check(text)?;
        }
        if let Some(pattern) = &self.pattern {
            // A pattern this reader can't take (a look-ahead) is one the
            // server still checks.
            let reads = regex::RegexBuilder::new(pattern)
                .size_limit(PATTERN_SIZE)
                .build()
                .map_or(true, |pattern| pattern.is_match(text));
            if !reads && self.hides_pattern {
                return Err("Enter text in the form the server asks for".to_string());
            }
            if !reads {
                return Err(format!("Enter text matching {}", clean_row(pattern)));
            }
        }
        Ok(json!(text))
    }
}

/// `words` on one line, as [`read_words`] takes them apart again: a comma
/// between two, and quotes around one that has a comma in it, or anything
/// else a plain one would lose.
fn written_words(words: &[String]) -> String {
    let written = |word: &String| {
        let is_plain = !word.is_empty()
            && word.trim() == word
            && !word.starts_with('"')
            && !word.contains(',');
        if is_plain {
            word.clone()
        } else {
            format!("\"{}\"", word.replace('"', "\"\""))
        }
    };
    words.iter().map(written).collect::<Vec<_>>().join(", ")
}

/// The words of a typed list: what is between the commas, without the spaces
/// around it. One that opens on a quote goes on to the next, commas and all,
/// and has a quote of its own doubled, as a spreadsheet writes them.
fn read_words(text: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        let after = if let Some(quoted) = rest.strip_prefix('"') {
            let mut word = String::new();
            let mut left = quoted;
            loop {
                let (part, after) = left.split_once('"').ok_or("Add the closing \"")?;
                word.push_str(part);
                match after.strip_prefix('"') {
                    Some(after) => {
                        word.push('"');
                        left = after;
                    }
                    None => {
                        left = after.trim_start();
                        break;
                    }
                }
            }
            words.push(word);
            if left.is_empty() {
                return Ok(words);
            }
            left.strip_prefix(',')
                .ok_or("Put a comma after the closing \"")?
        } else {
            let (word, after) = rest.split_once(',').unwrap_or((rest, ""));
            let word = word.trim();
            if !word.is_empty() {
                words.push(word.to_string());
            }
            after
        };
        if after.is_empty() {
            return Ok(words);
        }
        rest = after;
    }
}

/// How large a server's pattern may compile to, in bytes.
const PATTERN_SIZE: usize = 256 * 1024;

impl ElicitFormat {
    fn check(self, text: &str) -> Result<(), String> {
        let (keeps, wants) = match self {
            Self::Email => (is_email(text), "an email address"),
            Self::Uri => (Url::parse(text).is_ok(), "a URL"),
            Self::Date => (is_date(text), "a date like 2026-12-31"),
            Self::DateTime => (
                chrono::DateTime::parse_from_rfc3339(text).is_ok(),
                "a date and time like 2026-12-31T09:30:00Z",
            ),
        };
        if keeps {
            Ok(())
        } else {
            Err(format!("Enter {wants}"))
        }
    }
}

fn is_email(text: &str) -> bool {
    text.rsplit_once('@').is_some_and(|(name, host)| {
        !name.is_empty()
            && !host.is_empty()
            && !host.starts_with('.')
            && !host.ends_with('.')
            && !text.contains(char::is_whitespace)
    })
}

fn is_date(text: &str) -> bool {
    text.len() == 10 && chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").is_ok()
}

impl ElicitNumber {
    fn read(&self, text: &str) -> Result<Value, String> {
        let wants = if self.whole {
            "Enter a whole number"
        } else {
            "Enter a number"
        };
        // `inf` and `nan` are numbers to a parser, and to no schema.
        let is_written = text
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E'));
        let number: f64 = text
            .parse()
            .ok()
            .filter(|number: &f64| is_written && number.is_finite())
            .ok_or(wants)?;
        if self.whole && number.fract() != 0.0 {
            return Err(wants.to_string());
        }
        if let Some(min) = self.min.filter(|min| number < *min) {
            return Err(format!("Enter {min} or more"));
        }
        if let Some(max) = self.max.filter(|max| number > *max) {
            return Err(format!("Enter {max} or less"));
        }
        if number.fract() != 0.0 {
            return Ok(json!(number));
        }
        // `3.0` is no integer to a strict server.
        let whole = if let Ok(whole) = text.parse::<i64>() {
            json!(whole)
        } else if let Ok(whole) = text.parse::<u64>() {
            json!(whole)
        } else if number.abs() < MAX_EXACT {
            json!(number as i64)
        } else {
            json!(number)
        };
        // It may be an id, and past 2^53 the nearest float is another one.
        if digits(&whole.to_string()) == digits(text) {
            Ok(whole)
        } else {
            Err("Enter a number with fewer digits".to_string())
        }
    }
}

/// The digits of a number without the zeros around them, which are the same
/// however it is written: `3` for `3.0`, `300` and `3e2`.
fn digits(number: &str) -> String {
    let digits: String = number
        .chars()
        .take_while(|c| !matches!(c, 'e' | 'E'))
        .filter(char::is_ascii_digit)
        .collect();
    digits.trim_matches('0').to_string()
}

/// Up to here a float holds every whole number exactly.
const MAX_EXACT: f64 = 9_007_199_254_740_992.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn form(properties: Value, required: Value) -> Result<Vec<ElicitField>, String> {
        let asked = parse_elicitation(&json!({
            "mode": "form",
            "message": "Who are you?",
            "requestedSchema": {
                "type": "object", "properties": properties, "required": required
            }
        }))?;
        match asked.ask {
            ElicitAsk::Form(fields) => Ok(fields),
            ElicitAsk::Url(url) => panic!("a form: {url:?}"),
        }
    }

    fn field(schema: Value) -> ElicitField {
        form(json!({"it": schema}), json!(["it"]))
            .expect("a form")
            .remove(0)
    }

    fn optional(schema: Value) -> ElicitField {
        form(json!({"it": schema}), json!([]))
            .expect("a form")
            .remove(0)
    }

    // ===== the question =====

    #[test]
    fn a_form_is_its_fields_in_the_servers_order() {
        let fields = form(
            json!({
                "name": {"type": "string", "title": "Full name", "description": "As on the card"},
                "age": {"type": "integer"},
                "ok": {"type": "boolean"}
            }),
            json!(["name", "ok"]),
        )
        .expect("a form");
        let shown: Vec<_> = fields
            .iter()
            .map(|field| (field.key.as_str(), field.title.as_str(), field.required))
            .collect();
        assert_eq!(
            shown,
            [
                ("name", "Full name", true),
                ("age", "age", false),
                ("ok", "ok", true)
            ]
        );
        assert_eq!(fields[0].description.as_deref(), Some("As on the card"));
        assert_eq!(fields[1].description, None);
    }

    /// Every server before the modes, and any that leaves the mode out,
    /// means a form; one with no fields asks for a yes.
    #[test]
    fn a_question_without_a_mode_is_a_form() {
        for params in [
            json!({"message": "Deploy?", "requestedSchema": {"type": "object", "properties": {}}}),
            json!({"message": "Deploy?"}),
            json!({"message": "Deploy?", "mode": null}),
        ] {
            assert_eq!(
                parse_elicitation(&params),
                Ok(Elicitation {
                    message: "Deploy?".to_string(),
                    ask: ElicitAsk::Form(vec![])
                })
            );
        }
    }

    #[test]
    fn a_question_this_app_cannot_ask_says_what_it_is() {
        for (params, why) in [
            (json!({"mode": "voice", "message": "x"}), "voice"),
            (json!({"mode": "url", "message": "x"}), "no address"),
            (
                json!({"mode": "url", "url": "not one", "message": "x"}),
                "no address",
            ),
            (
                json!({"mode": "url", "url": "file:///etc/passwd"}),
                "no address",
            ),
            (
                json!({"mode": "url", "url": "javascript:alert(1)"}),
                "no address",
            ),
            (
                json!({"requestedSchema": {"properties": {"a": {"type": "object"}}}}),
                "field a",
            ),
            (
                json!({"requestedSchema": {"properties": {"a": {"type": "string", "enum": []}}}}),
                "field a",
            ),
        ] {
            let error = parse_elicitation(&params).expect_err("unknown");
            assert!(error.contains(why), "{error}");
        }
    }

    /// A question is kept for as long as the user thinks it over, so there is
    /// a limit to what one holds. A long list to choose from is well under it.
    #[test]
    fn a_question_too_big_to_keep_is_refused() {
        let choosing = |options: usize| {
            let options: Vec<String> = (0..options).map(|n| format!("project-{n}")).collect();
            json!({
                "message": "Which project?",
                "requestedSchema": {
                    "type": "object",
                    "properties": {"project": {"type": "string", "enum": options}}
                }
            })
        };
        assert!(parse_elicitation(&choosing(5_000)).is_ok());
        assert_eq!(
            parse_elicitation(&choosing(50_000)),
            Err("the question is over 256 KB".to_string())
        );
    }

    #[test]
    fn a_message_without_end_is_cut() {
        let asked = parse_elicitation(&json!({"message": "é".repeat(50_000)})).expect("a form");
        assert_eq!(asked.message.chars().count(), 20_001);
        assert!(asked.message.ends_with("é…"));
    }

    /// A server's words reach the terminal: no escape sequence, and nothing
    /// that turns the reading direction round, comes with them.
    #[test]
    fn a_servers_words_bring_no_control_characters() {
        let asked = parse_elicitation(&json!({
            "message": "Line one\r\n\u{1b}[31mLine\ttwo\u{202e}\u{7}",
            "requestedSchema": {"properties": {"a\u{1b}": {
                "type": "string", "title": "A\nb", "description": "c\u{0}d", "enum": ["x\u{1b}y"]
            }}}
        }))
        .expect("a form");
        assert_eq!(asked.message, "Line one\n[31mLine two");
        let ElicitAsk::Form(fields) = asked.ask else {
            panic!("a form");
        };
        assert_eq!(fields[0].title, "A b");
        assert_eq!(fields[0].description.as_deref(), Some("cd"));
        assert_eq!(
            fields[0].key, "a\u{1b}",
            "the key goes back as it came, and is never painted"
        );
        let ElicitKind::Choice { options, .. } = &fields[0].kind else {
            panic!("a pick");
        };
        assert_eq!(options[0].label, "xy");
        assert_eq!(options[0].value, json!("x\u{1b}y"));
    }

    #[test]
    fn an_empty_field_shows_what_goes_in_it() {
        for (schema, example) in [
            (json!({"type": "string"}), None),
            (
                json!({"type": "string", "format": "email"}),
                Some("name@example.com"),
            ),
            (
                json!({"type": "string", "format": "uri"}),
                Some("https://example.com"),
            ),
            (
                json!({"type": "string", "format": "date"}),
                Some("2026-12-31"),
            ),
            (
                json!({"type": "string", "format": "date-time"}),
                Some("2026-12-31T09:30:00Z"),
            ),
            (json!({"type": "string", "minLength": 1}), None),
            (
                json!({"type": "string", "maxLength": 1}),
                Some("up to 1 character"),
            ),
            (
                json!({"type": "string", "minLength": 3}),
                Some("at least 3 characters"),
            ),
            (
                json!({"type": "string", "minLength": 3, "maxLength": 20}),
                Some("3 to 20 characters"),
            ),
            (
                json!({"type": "string", "minLength": 4, "maxLength": 4}),
                Some("4 characters"),
            ),
            (json!({"type": "number"}), Some("a number")),
            (
                json!({"type": "integer", "minimum": 1}),
                Some("a whole number, 1 or more"),
            ),
            (
                json!({"type": "number", "maximum": 0.5}),
                Some("a number, 0.5 or less"),
            ),
            (
                json!({"type": "integer", "minimum": 1, "maximum": 10}),
                Some("a whole number from 1 to 10"),
            ),
            (
                json!({"type": "array", "items": {"type": "string"}}),
                Some("one, two, three"),
            ),
            (json!({"type": "boolean"}), None),
        ] {
            assert_eq!(
                field(schema.clone()).example().as_deref(),
                example,
                "{schema}"
            );
        }
        // The ones that have a form fill it in themselves.
        for format in ["email", "uri", "date", "date-time"] {
            let field = field(json!({"type": "string", "format": format}));
            let example = field.example().expect("an example");
            assert_eq!(field.typed(&example), Ok(Some(json!(example))));
        }
    }

    /// Wherever the user would read it, and nothing the server gets back is
    /// other than what it said.
    #[test]
    fn what_is_hidden_is_nowhere_on_the_form() {
        let mut asked = parse_elicitation(&json!({
            "message": "Is it hunter22?",
            "requestedSchema": {"type": "object", "properties": {
                "word": {
                    "type": "string", "title": "Not hunter22",
                    "description": "hunter22 or another", "default": "hunter22"
                },
                "other": {"type": "string", "default": "blue"},
                "number": {"type": "integer", "default": 4821},
                "words": {
                    "type": "array", "items": {"type": "string"}, "default": ["hunter22", "blue"]
                },
                "one": {"type": "string", "enum": ["blue", "hunter22"], "default": "hunter22"},
                "some": {
                    "type": "array", "items": {"type": "string", "enum": ["hunter22", "blue"]}
                }
            }}
        }))
        .expect("a form");
        let shown = asked.hide(|text| text.replace("hunter22", "***").replace("4821", "***"));
        assert_eq!(shown, Ok(()));
        assert_eq!(asked.message, "Is it ***?");
        let ElicitAsk::Form(fields) = asked.ask else {
            panic!("a form");
        };
        let field = |key: &str| {
            let found = fields.iter().find(|field| field.key == key);
            found.expect("a field").clone()
        };
        let word = field("word");
        assert_eq!(word.title, "Not ***");
        assert_eq!(word.description.as_deref(), Some("*** or another"));
        for (key, suggested) in [
            ("word", ""),
            ("other", "blue"),
            ("number", ""),
            ("words", "blue"),
        ] {
            assert_eq!(field(key).default_text(), suggested, "{key}");
        }
        for (key, order) in [("one", [1, 0]), ("some", [0, 1])] {
            let (ElicitKind::Choice { options, .. } | ElicitKind::Choices { options, .. }) =
                field(key).kind
            else {
                panic!("{key} is a pick");
            };
            let [hidden, shown] = order.map(|index: usize| &options[index]);
            assert_eq!(
                (hidden.label.as_str(), shown.label.as_str()),
                ("***", "blue")
            );
            assert_eq!(hidden.value, "hunter22", "{key}");
        }
    }

    // ===== a page =====

    fn page(url: &str) -> ElicitUrl {
        let params =
            json!({"mode": "url", "url": url, "message": "Sign in", "elicitationId": "e1"});
        match parse_elicitation(&params).expect("a page").ask {
            ElicitAsk::Url(url) => url,
            ElicitAsk::Form(fields) => panic!("a page: {fields:?}"),
        }
    }

    #[test]
    fn a_page_shows_whose_it_is() {
        let host = |url: &str| {
            let page = page(url);
            page.url[page.host].to_string()
        };
        let page_of = page("https://auth.example.com/connect?state=a%2Fb#x");
        assert_eq!(
            page_of.url,
            "https://auth.example.com/connect?state=a%2Fb#x"
        );
        assert_eq!(page_of.caution, None);
        assert_eq!(page_of.id.as_deref(), Some("e1"));
        assert_eq!(host("https://auth.example.com/connect"), "auth.example.com");
        // Whatever stands before an `@` is no host, however it reads.
        assert_eq!(host("https://bank.com@evil.example/x"), "evil.example");
        assert_eq!(host("http://localhost:8080/x"), "localhost:8080");
        assert_eq!(host("https://\u{430}pple.com/"), "xn--pple-43d.com");
    }

    #[test]
    fn a_page_worth_a_second_look_says_why() {
        let caution = |url| page(url).caution.unwrap_or_default();
        assert!(caution("https://xn--pple-43d.com/").contains("look-alike"));
        assert!(caution("https://\u{430}pple.com/").contains("look-alike"));
        assert!(caution("https://bank.com@evil.example/").contains("before the @"));
        assert!(caution("http://example.com/").contains("not encrypted"));
        for own in [
            "http://localhost/",
            "http://127.0.0.1:3000/",
            "http://[::1]/",
        ] {
            assert_eq!(page(own).caution, None, "{own}");
        }
    }

    /// Masked, it would lead elsewhere. The server at its end reads what is
    /// percent-encoded as what it stands for.
    #[test]
    fn a_page_with_something_hidden_in_its_address_cant_be_shown() {
        let hide = |text: &str| text.replace("pa/s é", "***");
        for (address, shown) in [
            ("https://docs.example/in?state=1", true),
            ("https://docs.example/in?state=100%&x=%zz%4", true),
            ("https://docs.example/in?key=pa/s é", false),
            ("https://docs.example/pa%2Fs%20%C3%A9/in", false),
            ("https://docs.example/in#%70a/s%20%c3%a9", false),
        ] {
            let params = json!({"mode": "url", "message": "Is it pa/s é?", "url": address});
            let mut asked = parse_elicitation(&params).expect("a page");
            assert_eq!(asked.hide(hide).is_ok(), shown, "{address}");
            assert_eq!(asked.message, "Is it ***?");
        }
    }

    /// The legacy era's other way to send a user to a page: a call refused
    /// until they have been there.
    #[test]
    fn a_refusal_can_name_the_pages_to_go_to() {
        let error = |code: i64, data: Value| RpcError {
            code,
            message: "sign in first".to_string(),
            data: Some(data),
        };
        let pages = json!({"elicitations": [
            {"mode": "url", "elicitationId": "e1", "url": "https://a.example/", "message": "A"},
            {"mode": "url", "elicitationId": "e2", "url": "https://b.example/", "message": "B"}
        ]});
        let asked = required_urls(&error(-32042, pages.clone())).expect("two pages");
        let messages: Vec<&str> = asked.iter().map(|asked| asked.message.as_str()).collect();
        assert_eq!(messages, ["A", "B"]);
        assert_eq!(required_urls(&error(-32602, pages)), None);
        for nothing in [json!({}), json!({"elicitations": []}), Value::Null] {
            assert_eq!(required_urls(&error(-32042, nothing)), None);
        }
        let form = json!({"elicitations": [{"mode": "form", "message": "x"}]});
        assert_eq!(required_urls(&error(-32042, form)), None);
    }

    #[test]
    fn a_page_that_is_done_with_is_named() {
        assert_eq!(
            completed_elicitation(&json!({"elicitationId": "e1"})),
            Some("e1")
        );
        assert_eq!(completed_elicitation(&Value::Null), None);
    }

    // ===== the fields =====

    fn options(field: &ElicitField) -> Vec<(&str, &Value)> {
        match &field.kind {
            ElicitKind::Choice { options, .. } | ElicitKind::Choices { options, .. } => options
                .iter()
                .map(|option| (option.label.as_str(), &option.value))
                .collect(),
            kind => panic!("a pick: {kind:?}"),
        }
    }

    #[test]
    fn a_pick_is_written_four_ways() {
        for schema in [
            json!({"type": "string", "enum": ["r", "g"], "enumNames": ["Red", "Green"], "default": "g"}),
            json!({"type": "string", "default": "g",
                   "oneOf": [{"const": "r", "title": "Red"}, {"const": "g", "title": "Green"}]}),
            json!({"default": "g",
                   "anyOf": [{"const": "r", "title": "Red"}, {"const": "g", "title": "Green"}]}),
        ] {
            let field = field(schema);
            assert_eq!(
                options(&field),
                [("Red", &json!("r")), ("Green", &json!("g"))]
            );
            assert!(matches!(
                field.kind,
                ElicitKind::Choice {
                    default: Some(1),
                    ..
                }
            ));
        }
        let bare = field(json!({"type": "integer", "enum": [1, 2]}));
        assert_eq!(options(&bare), [("1", &json!(1)), ("2", &json!(2))]);
    }

    /// A yes or no nobody gave a default is one nobody answered yet.
    #[test]
    fn a_yes_or_no_is_a_pick_of_two() {
        let yes_no = field(json!({"type": "boolean"}));
        assert_eq!(
            options(&yes_no),
            [("Yes", &json!(true)), ("No", &json!(false))]
        );
        assert!(matches!(
            yes_no.kind,
            ElicitKind::Choice { default: None, .. }
        ));
        let no = field(json!({"type": "boolean", "default": false}));
        assert!(matches!(
            no.kind,
            ElicitKind::Choice {
                default: Some(1),
                ..
            }
        ));
    }

    #[test]
    fn a_pick_of_several_is_written_two_ways() {
        for items in [
            json!({"type": "string", "enum": ["a", "b", "c"]}),
            json!({"anyOf": [{"const": "a", "title": "a"}, {"const": "b", "title": "b"},
                             {"const": "c", "title": "c"}]}),
        ] {
            let field = field(json!({
                "type": "array", "items": items, "minItems": 1, "maxItems": 2, "default": ["c", "z"]
            }));
            assert_eq!(options(&field).len(), 3);
            let ElicitKind::Choices { default, count, .. } = &field.kind else {
                panic!("several: {:?}", field.kind);
            };
            assert_eq!(default, &[2], "one that isn't offered is nobody's default");
            assert_eq!((count.min, count.max), (Some(1), Some(2)));
        }
    }

    /// What the older Python servers send: an optional field is "this or
    /// null", and a list of strings has nothing to pick from.
    #[test]
    fn older_servers_schemas_are_read_too() {
        let nullable = json!({
            "title": "Note", "default": null, "description": "Any",
            "anyOf": [{"type": "string", "maxLength": 3}, {"type": "null"}]
        });
        let note = optional(nullable);
        assert_eq!(note.title, "Note");
        assert_eq!(note.description.as_deref(), Some("Any"));
        assert_eq!(note.default_text(), "");
        assert_eq!(note.typed("abc"), Ok(Some(json!("abc"))));
        assert!(note.typed("abcd").is_err());
        let listed = optional(json!({"type": ["integer", "null"]}));
        assert!(matches!(listed.kind, ElicitKind::Number(_)));
        let list =
            field(json!({"type": "array", "items": {"type": "string"}, "default": ["a", "b"]}));
        assert_eq!(list.default_text(), "a, b");
        assert_eq!(list.typed(" x ,, y"), Ok(Some(json!(["x", "y"]))));
    }

    /// What a list opens with is what it sends, whatever is in its words.
    #[test]
    fn a_lists_default_is_sent_as_it_came() {
        for default in [
            json!(["Smith, Jane"]),
            json!(["Smith, Jane", "Bob"]),
            json!(["say \"hi\"", "\"quoted\"", "\"", "\"\""]),
            json!(["", " spaced ", "a\nb", ",", "\",\""]),
            json!(["5\" pipe", "it's"]),
        ] {
            let schema = json!({
                "type": "array", "items": {"type": "string"}, "default": default,
                "maxItems": default.as_array().map(Vec::len)
            });
            let list = field(schema);
            let text = list.default_text();
            assert_eq!(list.typed(&text), Ok(Some(default)), "{text}");
        }
    }

    /// A word with a comma in it is typed in quotes.
    #[test]
    fn a_word_in_quotes_keeps_its_commas() {
        let list = optional(json!({"type": "array", "items": {"type": "string"}}));
        let sent = |text: &str| list.typed(text).map(Option::unwrap_or_default);
        assert_eq!(
            sent(r#" "Smith, Jane" ,Bob, "a ""b"", c""#),
            Ok(json!(["Smith, Jane", "Bob", r#"a "b", c"#]))
        );
        assert_eq!(
            sent(r#"5" pipe, 6" pipe"#),
            Ok(json!([r#"5" pipe"#, r#"6" pipe"#]))
        );
        for (text, problem) in [
            (r#""Smith, Jane"#, "Add the closing \""),
            (
                r#""Smith, Jane" Jr, Bob"#,
                "Put a comma after the closing \"",
            ),
        ] {
            assert_eq!(sent(text), Err(problem.to_string()), "{text}");
        }
    }

    // ===== what an answer has to be =====

    #[test]
    fn a_text_keeps_its_rules() {
        let name =
            field(json!({"type": "string", "minLength": 2, "maxLength": 4, "default": "Ada"}));
        assert_eq!(name.default_text(), "Ada");
        assert_eq!(
            name.typed("Åda"),
            Ok(Some(json!("Åda"))),
            "characters, not bytes"
        );
        assert_eq!(
            name.typed("A"),
            Err("Enter at least 2 characters".to_string())
        );
        assert_eq!(
            name.typed("Adele"),
            Err("Enter at most 4 characters".to_string())
        );
        let code = field(json!({"type": "string", "pattern": "^[A-Z]{3}$"}));
        assert_eq!(code.typed("ABC"), Ok(Some(json!("ABC"))));
        assert_eq!(
            code.typed("abc"),
            Err("Enter text matching ^[A-Z]{3}$".to_string())
        );
        // A pattern this app's reader doesn't take is the server's to check.
        let ahead = field(json!({"type": "string", "pattern": "^(?=a)b"}));
        assert_eq!(ahead.typed("x"), Ok(Some(json!("x"))));
    }

    #[test]
    fn a_format_says_what_it_wants() {
        for (format, good, bad, says) in [
            ("email", "ada@example.com", "ada@", "Enter an email address"),
            ("uri", "https://example.com/x", "example", "Enter a URL"),
            (
                "date",
                "2026-12-26",
                "26/12/2026",
                "Enter a date like 2026-12-31",
            ),
            (
                "date-time",
                "2026-12-26T10:00:00Z",
                "2026-12-26",
                "Enter a date and time like 2026-12-31T09:30:00Z",
            ),
        ] {
            let field = field(json!({"type": "string", "format": format}));
            assert_eq!(field.typed(&format!(" {good} ")), Ok(Some(json!(good))));
            assert_eq!(field.typed(bad), Err(says.to_string()));
        }
        let impossible = field(json!({"type": "string", "format": "date"}));
        assert!(impossible.typed("2026-02-30").is_err());
        let unknown = field(json!({"type": "string", "format": "hostname"}));
        assert_eq!(unknown.typed("x"), Ok(Some(json!("x"))));
    }

    /// `3` goes out as `3`, never `3.0`: a server's own check of a whole
    /// number refuses the second.
    #[test]
    fn a_number_goes_out_as_it_was_typed() {
        let number = field(json!({"type": "number", "default": 1.5}));
        assert_eq!(number.default_text(), "1.5");
        for (typed, value) in [
            ("3", "3"),
            (" 3.0 ", "3"),
            ("3.25", "3.25"),
            ("-1e3", "-1000"),
            ("9007199254740993", "9007199254740993"),
            ("9223372036854775809", "9223372036854775809"),
            ("18446744073709551615", "18446744073709551615"),
            ("6.02e23", "6.02e+23"),
            ("100000000000000000000", "1e+20"),
            ("3.14159265358979323846", "3.141592653589793"),
        ] {
            let read = number.typed(typed).expect("a number").expect("a value");
            assert_eq!(read.to_string(), value, "{typed}");
        }
        for not in ["x", "1,5", "NaN", "inf", "0x10"] {
            assert_eq!(
                number.typed(not),
                Err("Enter a number".to_string()),
                "{not}"
            );
        }
        let whole = field(json!({"type": "integer", "minimum": 1, "maximum": 10, "default": 5}));
        assert_eq!(whole.default_text(), "5");
        assert_eq!(whole.typed("10"), Ok(Some(json!(10))));
        assert_eq!(whole.typed("2.5"), Err("Enter a whole number".to_string()));
        assert_eq!(whole.typed("0"), Err("Enter 1 or more".to_string()));
        assert_eq!(whole.typed("11"), Err("Enter 10 or less".to_string()));
    }

    /// A whole number may be an id: one that can't be sent as it is typed is
    /// refused, never sent as another.
    #[test]
    fn a_whole_number_is_never_rounded() {
        for kind in ["integer", "number"] {
            let id = field(json!({"type": kind, "default": 9_223_372_036_854_775_809_u64}));
            assert_eq!(
                id.typed(&id.default_text()),
                Ok(Some(json!(9_223_372_036_854_775_809_u64)))
            );
            for typed in [
                "18446744073709551616",
                "-9223372036854775809",
                "123456789012345678901",
                "9007199254740993.0",
                "1.2345678901234567891e19",
            ] {
                assert_eq!(
                    id.typed(typed),
                    Err("Enter a number with fewer digits".to_string()),
                    "{kind}: {typed}"
                );
            }
        }
    }

    /// Nothing typed is no answer: a required field asks for one, and an
    /// optional one is left out rather than sent empty.
    #[test]
    fn an_empty_field_is_left_out_unless_it_is_required() {
        for schema in [
            json!({"type": "string", "minLength": 2}),
            json!({"type": "string", "format": "email"}),
            json!({"type": "number"}),
            json!({"type": "array", "items": {"type": "string"}, "minItems": 1}),
        ] {
            assert_eq!(optional(schema.clone()).typed("  "), Ok(None));
            assert_eq!(
                field(schema).typed("  "),
                Err("This one is required".to_string())
            );
        }
        for schema in [
            json!({"type": "boolean"}),
            json!({"type": "string", "enum": ["a"]}),
            json!({"type": "array", "items": {"enum": ["a"]}, "minItems": 1}),
        ] {
            assert_eq!(optional(schema.clone()).picked(&[]), Ok(None));
            assert_eq!(
                field(schema).picked(&[]),
                Err("This one is required".to_string())
            );
        }
    }

    /// An empty text can be what the server takes, and is asked for once more:
    /// mostly nothing was typed yet. Where the server suggests it, it is an
    /// answer as any default is.
    #[test]
    fn a_required_text_may_be_an_empty_one() {
        let again = "This one is required — press Enter again to leave it empty";
        for (more, blank, typed) in [
            (json!({}), Some(json!("")), Err(again.to_string())),
            (
                json!({"maxLength": 0}),
                Some(json!("")),
                Err(again.to_string()),
            ),
            (
                json!({"pattern": "^[a-z]*$"}),
                Some(json!("")),
                Err(again.to_string()),
            ),
            (
                json!({"default": "main"}),
                Some(json!("")),
                Err(again.to_string()),
            ),
            (
                json!({"default": "", "maxLength": 0}),
                Some(json!("")),
                Ok(Some(json!(""))),
            ),
            (
                json!({"pattern": "^[a-z]+$"}),
                None,
                Err(REQUIRED.to_string()),
            ),
            (
                json!({"default": "", "minLength": 1}),
                None,
                Err(REQUIRED.to_string()),
            ),
            (json!({"format": "email"}), None, Err(REQUIRED.to_string())),
        ] {
            let mut schema = more.clone();
            schema["type"] = json!("string");
            assert_eq!(field(schema.clone()).blank(), blank, "{more}");
            assert_eq!(field(schema).typed(" "), typed, "{more}");
        }
    }

    /// A server falls back on its default where a field isn't there, so one
    /// that was cleared is sent as empty as the user left it.
    #[test]
    fn a_default_that_was_cleared_stays_away() {
        for (schema, expected) in [
            (
                json!({"type": "string", "default": "main"}),
                Some(json!("")),
            ),
            (
                json!({"type": "string", "default": "main", "minLength": 1}),
                None,
            ),
            (json!({"type": "string"}), None),
            (
                json!({"type": "array", "items": {"type": "string"}, "default": ["a"]}),
                Some(json!([])),
            ),
            (json!({"type": "integer", "default": 3}), None),
        ] {
            assert_eq!(optional(schema.clone()).typed(""), Ok(expected), "{schema}");
        }
        let picks = json!({"type": "array", "items": {"enum": ["a", "b"]}, "default": ["a"]});
        assert_eq!(optional(picks).picked(&[]), Ok(Some(json!([]))));
    }

    /// Nothing is an answer to which of them, where the server takes it: the
    /// field has to be there, and what is in it need not.
    #[test]
    fn a_required_list_may_be_an_empty_one() {
        for least in [Value::Null, json!(0)] {
            let words = json!({"type": "array", "items": {"type": "string"}, "minItems": least});
            assert_eq!(optional(words.clone()).typed(""), Ok(None));
            for nothing in ["", "  ", ","] {
                assert_eq!(field(words.clone()).typed(nothing), Ok(Some(json!([]))));
            }
            let options = json!({"type": "array", "items": {"enum": ["a"]}, "minItems": least});
            assert_eq!(optional(options.clone()).picked(&[]), Ok(None));
            assert_eq!(field(options).picked(&[]), Ok(Some(json!([]))));
        }
    }

    #[test]
    fn a_pick_goes_out_as_the_servers_value() {
        let one = field(json!({"type": "boolean"}));
        assert_eq!(
            one.picked(&[1]),
            Ok(Some(json!(false))),
            "a no is an answer"
        );
        let some = field(json!({
            "type": "array", "items": {"enum": ["a", "b", "c", "d"]}, "minItems": 2, "maxItems": 3
        }));
        assert_eq!(some.picked(&[0, 2]), Ok(Some(json!(["a", "c"]))));
        assert_eq!(some.picked(&[0]), Err("Pick at least 2".to_string()));
        assert_eq!(
            some.picked(&[0, 1, 2, 3]),
            Err("Pick at most 3".to_string())
        );
        let list = field(json!({"type": "array", "items": {"type": "string"}, "maxItems": 1}));
        assert_eq!(list.typed("a, b"), Err("Enter at most 1".to_string()));
    }

    // ===== the answer =====

    /// A question may hold anything but the end of the note: what else the
    /// note says goes around it.
    #[test]
    fn a_note_says_what_the_user_answered() {
        let yes = ElicitSaid::Accepted.note("Delete “shop” · for good?");
        assert_eq!(yes, "User accepted “Delete “shop” · for good?”");
        let no = ElicitSaid::Declined.note("Sure?");
        let nobody = ElicitSaid::Nobody.note("Sure?");
        assert_eq!(nobody, "Nobody was there to answer “Sure?”");
        for said in [
            yes.clone(),
            format!("{yes} · {no}"),
            ElicitSaid::Dismissed.note("Sure?"),
            nobody,
        ] {
            assert_eq!(answers_in(&said), Some(said.as_str()));
            let among = format!("Allowed by auto mode classifier · {said} · Updated by a hook");
            assert_eq!(answers_in(&among), Some(said.as_str()));
        }
        for other in [
            "Allowed by auto mode classifier",
            "",
            "User accepted nothing",
        ] {
            assert_eq!(answers_in(other), None);
        }
    }

    #[test]
    fn an_answer_is_what_the_user_did() {
        let values = json!({"a": 1}).as_object().cloned();
        for (answer, result) in [
            (
                ElicitAnswer::Accept(values),
                json!({"action": "accept", "content": {"a": 1}}),
            ),
            (
                ElicitAnswer::Accept(Some(Map::new())),
                json!({"action": "accept", "content": {}}),
            ),
            (ElicitAnswer::Accept(None), json!({"action": "accept"})),
            (ElicitAnswer::Decline, json!({"action": "decline"})),
            (ElicitAnswer::Cancel, json!({"action": "cancel"})),
        ] {
            assert_eq!(answer.result(), result);
        }
    }
}
