//! Deferred tools — tool search's pure core (`docs/tools/tool-search.md`).
//!
//! A request can carry a tool's **name** instead of its schema: the plan
//! ([`plan`]) splits the assembled tool set into the tools sent whole and the
//! ones deferred, the catalog ([`catalog_section`]) names the deferred ones in
//! the `<system-reminder>`, `toolsearch` ([`answer`]) hands their schemas to
//! the model at the conversation's frontier, and `toolcall` carries a call to
//! one, which the agent loop unwraps ([`unwrap_call`]) before anything else
//! reads it. Nothing here touches a provider: every wire carries the two
//! tools as plain function tools.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{Value, json};

use super::config::{ModelConfig, WireApi};
use super::tools::{ToolCallRequest, ToolOutcome, function_spec};
use super::{ChatMessage, ContentPart, MessageContent};

/// The search tool's wire name. Not `tool_search`, which the Responses wires
/// of OpenAI and xAI reserve for their own native search.
pub const TOOL_SEARCH_NAME: &str = "toolsearch";
/// The search tool's display name, on its cell's header.
pub const TOOL_SEARCH_DISPLAY: &str = "ToolSearch";
/// The bridge's wire name: a deferred tool is called through it.
pub const TOOL_CALL_NAME: &str = "toolcall";
/// The bridge's display name — seen only on a call the loop could not unwrap.
pub const TOOL_CALL_DISPLAY: &str = "ToolCall";

/// `auto` turns tool search on when the MCP tools' schemas take at least
/// this share of the model's context window, in percent.
pub const AUTO_WINDOW_PERCENT: usize = 10;
/// The MCP schemas' size, in tokens, that turns `auto` on whatever the
/// window: the ceiling on [`AUTO_WINDOW_PERCENT`]'s share, so a 1M window
/// never carries 100k tokens of schemas, and the threshold when the window
/// is unknown.
pub const AUTO_MAX_TOKENS: usize = 10_000;
/// How many tools a keyword search loads when the model names no number.
pub const DEFAULT_MAX_RESULTS: usize = 5;
/// The most tools one keyword search loads.
pub const MAX_RESULTS_CAP: usize = 20;
/// The catalog's share of the context window, in percent, before a server's
/// names give way to one line for the server.
pub const CATALOG_WINDOW_PERCENT: usize = 5;
/// The catalog's ceiling in characters — about 4,000 tokens.
pub const CATALOG_MAX_CHARS: usize = 16_000;

/// The catalog's opening line: what the names are and what to do with one —
/// in words every wire keeps, since how a loaded tool is called comes with
/// its schema ([`CALL_USAGE`] on the bridge; the wire itself when native).
pub const CATALOG_HEADER: &str = "Deferred tools — listed by name; their schemas are not loaded. \
Load one with tool search (query \"select:<name>[,<name>…]\", or keywords) before calling it.";

/// The catalog's sentence when it lists an MCP tool: how its short name,
/// the one the catalog lists, makes its full one.
pub const CATALOG_MCP_NAMES: &str =
    "An MCP tool's full name is mcp__<server>__<tool>; select takes either name.";

/// The catalog's group for the built-in tools, ahead of the servers.
pub const BUILTIN_GROUP: &str = "built-in";

/// The line under a search's schemas: how a loaded tool is called.
pub const CALL_USAGE: &str = "Call a loaded tool through toolcall by its full name: \
{\"name\": \"<tool>\", \"arguments\": {…}}.";

/// The search cell's row when it loaded nothing.
pub const NO_MATCH_DISPLAY: &str = "No matching tools";

/// What `toolsearch` says to a call with no query.
const MISSING_QUERY: &str =
    "toolsearch needs a query: \"select:<name>,<name>\" to load tools by name, or keywords";

/// `toolsearch`'s description and parameters: short, since every word rides
/// in every request that offers it.
const SEARCH_DESCRIPTION: &str = "Load the schemas of deferred tools so you can call them. The \
system reminder lists every deferred tool by name.";
const QUERY_DESCRIPTION: &str =
    "\"select:<name>,<name>\" loads those tools; otherwise keywords, a +word required in the name.";
const MAX_RESULTS_DESCRIPTION: &str = "How many tools a keyword search loads (default 5).";

/// `toolcall`'s description and parameters.
const CALL_DESCRIPTION: &str = "Call a deferred tool whose schema toolsearch loaded.";
const CALL_NAME_DESCRIPTION: &str = "The deferred tool's name.";
const CALL_ARGUMENTS_DESCRIPTION: &str = "The tool's arguments, as its schema describes.";

/// How much a word counts in a tool's own name, its server's name and its
/// description: `github` in `github_sync`'s name outranks it in the server
/// every one of a server's tools shares.
const NAME_WEIGHT: usize = 3;
const SERVER_WEIGHT: usize = 2;
/// How many names an unknown `select:` name comes back with.
const NEAREST_NAMES: usize = 3;
/// BM25's term-saturation and length-normalisation constants.
const BM25_K1: f64 = 1.2;
const BM25_B: f64 = 0.75;
/// A query word this long matches a longer word it begins (`repo` finds
/// `repository`); a shorter one must match whole.
const PREFIX_MIN_CHARS: usize = 3;

/// The variable that seeds the **Tool search** row for one run, never saved:
/// a [`Mode`] as [`Mode::parse`] reads it.
pub const TOOL_SEARCH_ENV: &str = "ALTER_ZERO_TOOL_SEARCH";

/// Whether tool search runs: the `/settings` **Tool search** row, seeded
/// from [`TOOL_SEARCH_ENV`], and saved as its label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// On when the MCP tools' schemas are large for the window.
    #[default]
    Auto,
    /// Defer whatever the plan can.
    On,
    /// Send every schema whole.
    Off,
}

impl Mode {
    /// The mode a setting or variable spells, case-insensitively; `true`
    /// and `1` read as `on`, `false` and `0` as `off`.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "on" | "true" | "1" => Some(Self::On),
            "off" | "false" | "0" => Some(Self::Off),
            _ => None,
        }
    }

    /// The mode as the settings row shows it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::On => "on",
            Self::Off => "off",
        }
    }
}

/// Whether `name` is a follow-up built-in: deferred whenever tool search is
/// on, never a reason to turn it on. Each is pointed at by another tool's
/// result when it is needed; a tool the model must think of on its own is
/// never one of them (`docs/tools/tool-search.md` *What is deferred*).
#[must_use]
pub fn is_deferrable_builtin(name: &str) -> bool {
    use super::tools::{
        BASH_KILL_TOOL, BASH_LIST_TOOL, BASH_SEND_TOOL, BASH_WAIT_TOOL, POWERSHELL_KILL_TOOL,
        POWERSHELL_LIST_TOOL, POWERSHELL_WAIT_TOOL,
    };
    matches!(
        name,
        BASH_SEND_TOOL
            | BASH_WAIT_TOOL
            | BASH_KILL_TOOL
            | BASH_LIST_TOOL
            | POWERSHELL_WAIT_TOOL
            | POWERSHELL_KILL_TOOL
            | POWERSHELL_LIST_TOOL
            | crate::tasks::TASK_GET_TOOL
            | crate::tasks::TASK_LIST_TOOL
            | super::imagegen::IMAGEGEN_TOOL_NAME
    ) || super::tools::is_agent_companion(name)
}

/// Whether a tool is deferred once tool search is on: every MCP tool, and
/// the follow-up built-ins only where the wire loads them itself, since a
/// result that names one loads it there for free (`native_loads`).
fn is_deferred_name(name: &str, native: Option<NativeWire>) -> bool {
    crate::mcp::is_mcp_tool(name) || (native.is_some() && is_deferrable_builtin(name))
}

/// The tool set split in two: what every request sends whole, and what it
/// names in the catalog instead.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// Sent whole, in the assembled order, with `toolsearch` and `toolcall`
    /// last when anything is deferred.
    pub eager: Vec<Value>,
    /// Named in the catalog, loaded by `toolsearch`.
    pub deferred: Vec<Value>,
}

/// Split `specs` under `mode`, for a model whose window is `window` tokens
/// and whose wire loads deferred tools itself where `native` names it.
/// `auto` counts only the MCP tools against [`AUTO_WINDOW_PERCENT`] of the
/// window, at most [`AUTO_MAX_TOKENS`] (all of it when the window is
/// unknown): the follow-up built-ins ride tool search once it is on, on a
/// native wire only, and never turn it on.
#[must_use]
pub fn plan(
    specs: Vec<Value>,
    mode: Mode,
    window: Option<usize>,
    native: Option<NativeWire>,
) -> Plan {
    let on = match mode {
        Mode::Off => false,
        Mode::On => true,
        Mode::Auto => {
            let mcp_tokens: usize = specs
                .iter()
                .filter(|spec| spec_name(spec).is_some_and(crate::mcp::is_mcp_tool))
                .map(|spec| crate::tokens::estimate(&spec.to_string()))
                .sum();
            let threshold = window.map_or(AUTO_MAX_TOKENS, |w| {
                (w * AUTO_WINDOW_PERCENT / 100).min(AUTO_MAX_TOKENS)
            });
            mcp_tokens > 0 && mcp_tokens >= threshold
        }
    };
    if !on {
        return Plan {
            eager: specs,
            deferred: Vec::new(),
        };
    }
    let (deferred, mut eager): (Vec<Value>, Vec<Value>) = specs
        .into_iter()
        .partition(|spec| spec_name(spec).is_some_and(|name| is_deferred_name(name, native)));
    if !deferred.is_empty() {
        eager.push(search_spec());
        eager.push(call_spec());
    }
    Plan { eager, deferred }
}

/// A function spec's name (`{"type":"function","function":{"name":…}}`).
#[must_use]
pub fn spec_name(spec: &Value) -> Option<&str> {
    spec.pointer("/function/name").and_then(Value::as_str)
}

/// What a `toolsearch` query asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Query {
    /// `select:a,b` — exactly these names, in this order.
    Select(Vec<String>),
    /// Words to rank by, and words a name must contain (`+word`).
    Keywords {
        /// Ranked over names and descriptions.
        terms: Vec<String>,
        /// Each must appear in the tool's name.
        required: Vec<String>,
    },
}

/// Read a `toolsearch` query.
#[must_use]
pub fn parse_query(query: &str) -> Query {
    const SELECT: &str = "select:";
    let query = query.trim();
    if let Some(rest) = query
        .get(..SELECT.len())
        .filter(|head| head.eq_ignore_ascii_case(SELECT))
        .map(|_| &query[SELECT.len()..])
    {
        return Query::Select(
            rest.split(',')
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_string)
                .collect(),
        );
    }
    let mut terms = Vec::new();
    let mut required = Vec::new();
    for word in query.split_whitespace() {
        match word.strip_prefix('+') {
            Some(part) if !part.is_empty() => required.push(part.to_ascii_lowercase()),
            _ => terms.extend(split_words(word)),
        }
    }
    Query::Keywords { terms, required }
}

/// What a search found: the tools, and the `select:` names it did not know.
#[derive(Debug, Default, PartialEq)]
pub struct Found<'a> {
    /// The tools, best first.
    pub tools: Vec<&'a Value>,
    /// The names `select:` asked for that no deferred tool has.
    pub missing: Vec<String>,
    /// The short names `select:` asked for that more than one server's
    /// tool has, each with their full names.
    pub ambiguous: Vec<(String, Vec<String>)>,
}

/// Run `query` over the `deferred` specs, keeping at most `limit` of a
/// keyword search's hits.
#[must_use]
pub fn search<'a>(deferred: &'a [Value], query: &Query, limit: usize) -> Found<'a> {
    match query {
        Query::Select(names) => {
            let mut found = Found::default();
            for name in names {
                match resolve(deferred, name).as_slice() {
                    [] => {
                        if !found.missing.contains(name) {
                            found.missing.push(name.clone());
                        }
                    }
                    [spec] => {
                        if !found.tools.iter().any(|seen| std::ptr::eq(*seen, *spec)) {
                            found.tools.push(spec);
                        }
                    }
                    several => {
                        if !found.ambiguous.iter().any(|(seen, _)| seen == name) {
                            let mut names: Vec<String> = several
                                .iter()
                                .filter_map(|spec| spec_name(spec))
                                .map(str::to_string)
                                .collect();
                            names.sort_unstable();
                            found.ambiguous.push((name.clone(), names));
                        }
                    }
                }
            }
            found
        }
        Query::Keywords { terms, required } => Found {
            tools: rank(deferred, terms, required, limit),
            ..Found::default()
        },
    }
}

/// The deferred tools `asked` can mean, case aside: the one of that full
/// name, else every one whose short name it is (an MCP tool's name on its
/// server, as the catalog lists it).
fn resolve<'a>(deferred: &'a [Value], asked: &str) -> Vec<&'a Value> {
    let named =
        |spec: &&Value, matches: &dyn Fn(&str) -> bool| spec_name(spec).is_some_and(matches);
    if let Some(spec) = deferred
        .iter()
        .find(|spec| named(spec, &|name| name.eq_ignore_ascii_case(asked)))
    {
        return vec![spec];
    }
    deferred
        .iter()
        .filter(|spec| named(spec, &|name| short_name(name).eq_ignore_ascii_case(asked)))
        .collect()
}

/// A deferred tool's server, `None` for a built-in.
fn server_of(name: &str) -> Option<&str> {
    crate::mcp::parse_wire_name(name).map(|(server, _)| server)
}

/// A deferred tool's name in the catalog: an MCP tool's name on its server,
/// a built-in's own.
fn short_name(name: &str) -> &str {
    crate::mcp::parse_wire_name(name).map_or(name, |(_, tool)| tool)
}

/// The full names nearest `asked`, a `select:` name no deferred tool has:
/// the tools its words rank highest.
fn nearest<'a>(deferred: &'a [Value], asked: &str) -> Vec<&'a str> {
    rank(deferred, &split_words(asked), &[], NEAREST_NAMES)
        .into_iter()
        .filter_map(|spec| spec_name(spec))
        .collect()
}

/// One tool as the ranking reads it.
struct Doc<'a> {
    spec: &'a Value,
    name: &'a str,
    name_words: Vec<String>,
    server_words: Vec<String>,
    description_words: Vec<String>,
    /// Whether the query's words are this tool's own name or full name, in
    /// order: it ranks first.
    exact: bool,
}

impl Doc<'_> {
    /// How often `term` occurs, a word of the tool's own name weighing
    /// [`NAME_WEIGHT`] and one of its server's [`SERVER_WEIGHT`].
    fn frequency(&self, term: &str) -> usize {
        NAME_WEIGHT * occurrences(&self.name_words, term)
            + SERVER_WEIGHT * occurrences(&self.server_words, term)
            + occurrences(&self.description_words, term)
    }

    /// The tool's length in the same weighting.
    fn length(&self) -> usize {
        NAME_WEIGHT * self.name_words.len()
            + SERVER_WEIGHT * self.server_words.len()
            + self.description_words.len()
    }
}

fn occurrences(words: &[String], term: &str) -> usize {
    words
        .iter()
        .filter(|word| {
            word.as_str() == term
                || (term.chars().count() >= PREFIX_MIN_CHARS && word.starts_with(term))
        })
        .count()
}

/// BM25 over the tools whose names hold every `required` word: the best
/// `limit` with any hit, ties by name. With no words to rank by, the
/// required words alone pick the tools, in name order.
fn rank<'a>(
    deferred: &'a [Value],
    terms: &[String],
    required: &[String],
    limit: usize,
) -> Vec<&'a Value> {
    let docs: Vec<Doc<'a>> = deferred
        .iter()
        .filter_map(|spec| {
            let name = spec_name(spec)?;
            let lower = name.to_ascii_lowercase();
            required
                .iter()
                .all(|word| lower.contains(word.as_str()))
                .then(|| {
                    let name_words = split_words(short_name(name));
                    let exact =
                        !terms.is_empty() && (name_words == terms || split_words(name) == terms);
                    Doc {
                        spec,
                        name,
                        name_words,
                        server_words: server_of(name).map(split_words).unwrap_or_default(),
                        description_words: split_words(
                            spec.pointer("/function/description")
                                .and_then(Value::as_str)
                                .unwrap_or_default(),
                        ),
                        exact,
                    }
                })
        })
        .collect();
    let mut terms: Vec<&str> = terms.iter().map(String::as_str).collect();
    terms.sort_unstable();
    terms.dedup();
    if terms.is_empty() {
        if required.is_empty() {
            return Vec::new();
        }
        let mut docs = docs;
        docs.sort_by(|a, b| a.name.cmp(b.name));
        return docs.into_iter().take(limit).map(|doc| doc.spec).collect();
    }
    let (count, average) = {
        let total: usize = docs.iter().map(Doc::length).sum();
        let count = docs.len() as f64;
        let average = if total == 0 {
            1.0
        } else {
            total as f64 / count
        };
        (count, average)
    };
    let weights: Vec<f64> = terms
        .iter()
        .map(|term| {
            let holding = docs.iter().filter(|doc| doc.frequency(term) > 0).count() as f64;
            (1.0 + (count - holding + 0.5) / (holding + 0.5)).ln()
        })
        .collect();
    let mut scored: Vec<(f64, &Doc<'a>)> = docs
        .iter()
        .filter_map(|doc| {
            let norm = BM25_K1 * (1.0 - BM25_B + BM25_B * doc.length() as f64 / average);
            let score: f64 = terms
                .iter()
                .zip(&weights)
                .map(|(term, weight)| {
                    let frequency = doc.frequency(term) as f64;
                    weight * frequency * (BM25_K1 + 1.0) / (frequency + norm)
                })
                .sum();
            (doc.exact || score > 0.0).then_some((score, doc))
        })
        .collect();
    scored.sort_by(|a, b| {
        b.1.exact
            .cmp(&a.1.exact)
            .then_with(|| b.0.total_cmp(&a.0))
            .then_with(|| a.1.name.cmp(b.1.name))
    });
    scored
        .into_iter()
        .take(limit)
        .map(|(_, doc)| doc.spec)
        .collect()
}

/// The words a name or description is searched by: split at anything not a
/// letter or digit and at a lower-to-upper case step, lower-cased, a plural
/// folded to its singular, one-letter words dropped.
#[must_use]
pub fn split_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut after_lower = false;
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            if ch.is_uppercase() && after_lower {
                push_word(&mut words, &mut current);
            }
            after_lower = ch.is_lowercase() || ch.is_numeric();
            current.extend(ch.to_lowercase());
        } else {
            push_word(&mut words, &mut current);
            after_lower = false;
        }
    }
    push_word(&mut words, &mut current);
    words
}

fn push_word(words: &mut Vec<String>, current: &mut String) {
    if current.chars().nth(1).is_some() {
        words.push(singular(current));
    }
    current.clear();
}

/// A plural folded to its singular, closely enough that a query and a
/// description meet: `repositories` → `repository`, `branches` → `branch`,
/// `issues` → `issue`; `status`, `analysis` and `process` stay whole.
fn singular(word: &str) -> String {
    if let Some(stem) = word.strip_suffix("ies").filter(|stem| stem.len() > 1) {
        return format!("{stem}y");
    }
    for suffix in ["ches", "shes", "sses", "xes"] {
        if word.len() > suffix.len() + 1 && word.ends_with(suffix) {
            return word[..word.len() - 2].to_string();
        }
    }
    if word.len() > 3
        && word.ends_with('s')
        && !["ss", "us", "is"]
            .iter()
            .any(|ending| word.ends_with(ending))
    {
        return word[..word.len() - 1].to_string();
    }
    word.to_string()
}

/// The catalog's character budget for a model whose window is `window`
/// tokens: [`CATALOG_WINDOW_PERCENT`] of it, at most [`CATALOG_MAX_CHARS`],
/// which is also the budget when the window is unknown.
#[must_use]
pub fn catalog_budget(window: Option<usize>) -> usize {
    window.map_or(CATALOG_MAX_CHARS, |window| {
        (window * crate::skills::CHARS_PER_TOKEN * CATALOG_WINDOW_PERCENT / 100)
            .min(CATALOG_MAX_CHARS)
    })
}

/// The catalog section of the `<system-reminder>`: [`CATALOG_HEADER`] (and
/// [`CATALOG_MCP_NAMES`] when it lists an MCP tool) over one line a group,
/// `group: name, name`, the built-ins first under [`BUILTIN_GROUP`], then
/// each server by name with its tools' short names, sorted. Over `budget`
/// characters a server's line gives way to its count and the search that
/// finds its tools, largest server first, wherever that line is shorter;
/// the built-ins keep their names. Empty when nothing is deferred.
#[must_use]
pub fn catalog_section(deferred: &[Value], budget: usize) -> String {
    let mut names: Vec<&str> = deferred.iter().filter_map(spec_name).collect();
    if names.is_empty() {
        return String::new();
    }
    names.sort_unstable();
    names.dedup();
    // Each group's short names, the built-ins (`None`) first, then the
    // servers by name.
    let mut groups: Vec<(Option<&str>, Vec<&str>)> = Vec::new();
    for name in &names {
        let server = server_of(name);
        match groups.iter_mut().find(|(seen, _)| *seen == server) {
            Some((_, shorts)) => shorts.push(short_name(name)),
            None => groups.push((server, vec![short_name(name)])),
        }
    }
    groups.sort_by(|a, b| a.0.cmp(&b.0));
    let header = if groups.iter().any(|(server, _)| server.is_some()) {
        format!("{CATALOG_HEADER} {CATALOG_MCP_NAMES}")
    } else {
        CATALOG_HEADER.to_string()
    };
    let mut lines: Vec<String> = groups
        .iter()
        .map(|(server, shorts)| {
            format!("{}: {}", server.unwrap_or(BUILTIN_GROUP), shorts.join(", "))
        })
        .collect();
    let render = |lines: &[String]| format!("{header}\n\n{}", lines.join("\n"));
    // The servers, largest first: the order their lines give way in.
    let mut order: Vec<usize> = (0..groups.len())
        .filter(|&at| groups[at].0.is_some())
        .collect();
    order.sort_by(|&a, &b| {
        groups[b]
            .1
            .len()
            .cmp(&groups[a].1.len())
            .then_with(|| groups[a].0.cmp(&groups[b].0))
    });
    let mut section = render(&lines);
    for at in order {
        if section.chars().count() <= budget {
            break;
        }
        let (server, shorts) = &groups[at];
        let shrunk = shrunk_line(server.unwrap_or_default(), shorts.len());
        if shrunk.chars().count() < lines[at].chars().count() {
            lines[at] = shrunk;
            section = render(&lines);
        }
    }
    section
}

/// One group's line in a rendered [`catalog_section`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogGroup<'a> {
    /// The server, `None` for the built-ins' line.
    pub server: Option<&'a str>,
    /// How many tools the line names, or counts once shrunk.
    pub tools: usize,
    /// The line itself, which is what the group costs.
    pub line: &'a str,
}

/// The groups a rendered [`catalog_section`] names, in its order: its
/// inverse, for the `/context` page, which counts what the reminder carries
/// (`docs/context/context-usage.md`). Only a whole catalog reads: its own
/// header, a blank line, then nothing but group lines, the reminder's
/// closing tag allowed last. Anything else, such as an MCP server's
/// instructions quoting the header, reads as no groups at all. The
/// built-ins' line is the one under [`BUILTIN_GROUP`].
#[must_use]
pub fn catalog_groups(section: &str) -> Vec<CatalogGroup<'_>> {
    let Some((header, body)) = section.split_once("\n\n") else {
        return Vec::new();
    };
    if header != CATALOG_HEADER && header != format!("{CATALOG_HEADER} {CATALOG_MCP_NAMES}") {
        return Vec::new();
    }
    let body = body
        .strip_suffix(crate::reminder::REMINDER_CLOSE)
        .map_or(body, |rest| rest.strip_suffix('\n').unwrap_or(rest));
    body.lines()
        .map(catalog_group)
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

/// One catalog line read back: a full line or a shrunk one.
fn catalog_group(line: &str) -> Option<CatalogGroup<'_>> {
    let (group, names) = line.split_once(": ")?;
    if group.is_empty() || group.contains(char::is_whitespace) || names.is_empty() {
        return None;
    }
    let shrunk = names
        .split_once(' ')
        .and_then(|(count, _)| count.parse::<usize>().ok())
        .filter(|&count| line == shrunk_line(group, count));
    Some(CatalogGroup {
        server: (group != BUILTIN_GROUP).then_some(group),
        tools: shrunk.unwrap_or_else(|| names.split(", ").count()),
        line,
    })
}

/// A server's catalog line once its names no longer fit: how many tools it
/// has and the search that finds them, in words every wire keeps.
fn shrunk_line(server: &str, count: usize) -> String {
    let noun = if count == 1 { "tool" } else { "tools" };
    format!("{server}: {count} {noun} — find them with tool search \"+{server} …\"")
}

/// The `toolsearch` tool's spec.
#[must_use]
pub fn search_spec() -> Value {
    function_spec(
        TOOL_SEARCH_NAME,
        SEARCH_DESCRIPTION,
        json!({
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": QUERY_DESCRIPTION},
                "max_results": {"type": "integer", "description": MAX_RESULTS_DESCRIPTION},
            },
            "required": ["query"],
        }),
    )
}

/// The `toolcall` tool's spec.
#[must_use]
pub fn call_spec() -> Value {
    function_spec(
        TOOL_CALL_NAME,
        CALL_DESCRIPTION,
        json!({
            "type": "object",
            "properties": {
                "name": {"type": "string", "description": CALL_NAME_DESCRIPTION},
                "arguments": {"type": "object", "description": CALL_ARGUMENTS_DESCRIPTION},
            },
            "required": ["name", "arguments"],
        }),
    )
}

/// The `<functions>` block a search answers with: one `<function>` element
/// per tool, its description, name and parameters as one line of JSON.
#[must_use]
pub fn functions_block(tools: &[&Value]) -> String {
    let mut block = String::from("<functions>\n");
    for spec in tools {
        let function = json!({
            "description": spec.pointer("/function/description").cloned().unwrap_or_else(|| json!("")),
            "name": spec_name(spec).unwrap_or_default(),
            "parameters": spec.pointer("/function/parameters").cloned().unwrap_or_else(|| json!({})),
        });
        block.push_str("<function>");
        block.push_str(&function.to_string());
        block.push_str("</function>\n");
    }
    block.push_str("</functions>");
    block
}

/// Run a `toolsearch` call over the `deferred` specs: the schemas are what
/// the model reads, `Loaded n tools: a, b` what its cell shows. Loading nothing
/// fails, saying where the names are.
#[must_use]
pub fn answer(deferred: &[Value], call: &ToolCallRequest) -> ToolOutcome {
    #[derive(Deserialize)]
    struct Arguments {
        query: Option<String>,
        max_results: Option<Value>,
    }
    let arguments: Option<Arguments> = serde_json::from_str(&call.arguments).ok();
    let query = arguments
        .as_ref()
        .and_then(|arguments| arguments.query.as_deref())
        .map(str::trim)
        .filter(|query| !query.is_empty());
    let Some(query) = query else {
        return ToolOutcome::error(MISSING_QUERY);
    };
    let limit = arguments
        .as_ref()
        .and_then(|arguments| arguments.max_results.as_ref())
        .and_then(|value| {
            value
                .as_u64()
                .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
        })
        .map_or(DEFAULT_MAX_RESULTS, |limit| {
            usize::try_from(limit)
                .unwrap_or(MAX_RESULTS_CAP)
                .clamp(1, MAX_RESULTS_CAP)
        });
    let found = search(deferred, &parse_query(query), limit);
    let notes = select_notes(deferred, &found);
    if found.tools.is_empty() {
        let context = if notes.is_empty() {
            format!(
                "No deferred tool matches \"{query}\". The system reminder lists every \
                 deferred tool by name; \"select:<name>\" loads one."
            )
        } else {
            notes.join("\n")
        };
        return ToolOutcome::error(NO_MATCH_DISPLAY).with_context(context);
    }
    let mut context = format!("{}\n{CALL_USAGE}", functions_block(&found.tools));
    for note in notes {
        context.push('\n');
        context.push_str(&note);
    }
    // The cell names what loaded, as the catalog does: by short name.
    let count = found.tools.len();
    let noun = if count == 1 { "tool" } else { "tools" };
    let loaded: Vec<&str> = found
        .tools
        .iter()
        .filter_map(|spec| spec_name(spec))
        .map(short_name)
        .collect();
    ToolOutcome::ok(format!("Loaded {count} {noun}: {}", loaded.join(", "))).with_context(context)
}

/// What a `select:` search could not load, one line a name: a short name
/// more than one server's tool has, with their full names, and a name no
/// deferred tool has, with the nearest ones.
fn select_notes(deferred: &[Value], found: &Found<'_>) -> Vec<String> {
    let ambiguous = found.ambiguous.iter().map(|(asked, names)| {
        format!(
            "\"{asked}\" names more than one tool: {}. Select one by its full name.",
            names.join(", ")
        )
    });
    let missing = found.missing.iter().map(|asked| {
        let nearest = nearest(deferred, asked);
        if nearest.is_empty() {
            format!("No deferred tool is named \"{asked}\".")
        } else {
            format!(
                "No deferred tool is named \"{asked}\". Nearest names: {}.",
                nearest.join(", ")
            )
        }
    });
    ambiguous.chain(missing).collect()
}

/// Why a `toolcall`'s arguments do not unwrap.
enum BridgeFault {
    /// Not `{"name": …, "arguments": …}` with a name.
    Shape,
    /// It names one of the two tool-search tools.
    Recursive(String),
    /// It names `agent`, whose launches take the round's own path and are
    /// recorded as direct calls: never deferred, so never wrapped.
    Direct(String),
    /// `arguments` is neither an object nor a string holding one.
    Arguments,
}

/// A `toolcall`'s name and its inner arguments, verbatim.
fn read_bridge(text: &str) -> Result<(String, String), BridgeFault> {
    #[derive(Deserialize)]
    struct Wrapper<'a> {
        name: Option<String>,
        #[serde(borrow)]
        arguments: Option<&'a RawValue>,
    }
    let wrapper: Wrapper<'_> = serde_json::from_str(text.trim()).map_err(|_| BridgeFault::Shape)?;
    let name = wrapper
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .ok_or(BridgeFault::Shape)?;
    if name == TOOL_CALL_NAME || name == TOOL_SEARCH_NAME {
        return Err(BridgeFault::Recursive(name.to_string()));
    }
    if name == super::tools::AGENT_TOOL_NAME {
        return Err(BridgeFault::Direct(name.to_string()));
    }
    let arguments = match wrapper.arguments.map(|raw| raw.get().trim()) {
        None | Some("null") => "{}".to_string(),
        Some(raw) if raw.starts_with('{') => raw.to_string(),
        Some(raw) if raw.starts_with('"') => {
            let inner: String = serde_json::from_str(raw).map_err(|_| BridgeFault::Arguments)?;
            let inner = inner.trim();
            serde_json::from_str::<serde_json::Map<String, Value>>(inner)
                .map_err(|_| BridgeFault::Arguments)?;
            inner.to_string()
        }
        Some(_) => return Err(BridgeFault::Arguments),
    };
    Ok((name.to_string(), arguments))
}

/// The call a `toolcall` carries, with the wrapper's verbatim arguments —
/// `None` for any other call, and for a `toolcall` that names no tool, names
/// `toolcall`, `toolsearch` or `agent`, or whose `arguments` are not an
/// object (or a string holding one). The inner arguments are the model's own text, never
/// re-serialised; absent, they are `{}`.
#[must_use]
pub fn unwrap_call(call: &ToolCallRequest) -> Option<(ToolCallRequest, String)> {
    if call.name != TOOL_CALL_NAME {
        return None;
    }
    let (name, arguments) = read_bridge(&call.arguments).ok()?;
    Some((
        ToolCallRequest {
            id: call.id.clone(),
            name,
            arguments,
        },
        call.arguments.clone(),
    ))
}

/// Why a `toolcall` could not be unwrapped — the error the model reads when
/// the bridge itself runs.
#[must_use]
pub fn bridge_error(arguments: &str) -> String {
    match read_bridge(arguments) {
        Err(BridgeFault::Recursive(name)) if name == TOOL_SEARCH_NAME => {
            "Call toolsearch directly, not through toolcall.".to_string()
        }
        Err(BridgeFault::Recursive(_)) => {
            "toolcall can't call itself: put the deferred tool's name in \"name\".".to_string()
        }
        Err(BridgeFault::Direct(name)) => {
            format!("{name} can't be called through toolcall; call it directly.")
        }
        Err(BridgeFault::Arguments) => {
            "toolcall's \"arguments\" must be a JSON object of the tool's arguments.".to_string()
        }
        Err(BridgeFault::Shape) | Ok(_) => {
            "toolcall takes {\"name\": \"<tool>\", \"arguments\": {…}}: \
             a deferred tool's name and its arguments."
                .to_string()
        }
    }
}

/// Tool search's part of a backend's routing: a `toolsearch` call is
/// answered from the `deferred` specs, a `toolcall` that reaches the
/// executor (the loop could not unwrap it) fails saying why, and a deferred
/// tool called without an argument its schema requires fails with the
/// schema. `None` for every other call, which routes on.
#[must_use]
pub fn route(deferred: &[Value], call: &ToolCallRequest) -> Option<ToolOutcome> {
    match call.name.as_str() {
        TOOL_SEARCH_NAME => Some(answer(deferred, call)),
        TOOL_CALL_NAME => Some(ToolOutcome::error(bridge_error(&call.arguments))),
        _ => missing_required_error(deferred, call).map(ToolOutcome::error),
    }
}

/// The `toolcall` a bridged record replays as: the model's own `wrapper`
/// while it still says what ran — the tool `name` with these `arguments` —
/// else one rebuilt around what did run, since a `PreToolUse` hook may have
/// rewritten the arguments, and a replay says what ran
/// (`docs/tools/tool-search.md` *What is recorded, what is replayed*).
#[must_use]
pub fn replayed_bridge(wrapper: &str, name: &str, arguments: &str) -> String {
    let arguments = arguments.trim();
    match read_bridge(wrapper) {
        Ok((wrapped_name, wrapped_arguments))
            if wrapped_name == name && wrapped_arguments == arguments =>
        {
            wrapper.to_string()
        }
        _ => format!(
            "{{\"name\":{},\"arguments\":{arguments}}}",
            Value::String(name.to_string())
        ),
    }
}

/// The error a call to a tool in `specs` gets when its arguments lack a key
/// its schema requires, with the schema in it, so a model that guessed the
/// arguments from a name repairs the call in one round. `None` when nothing
/// is missing or `specs` has no such tool.
#[must_use]
pub fn missing_required_error(specs: &[Value], call: &ToolCallRequest) -> Option<String> {
    let spec = specs
        .iter()
        .find(|spec| spec_name(spec) == Some(call.name.as_str()))?;
    let required = spec.pointer("/function/parameters/required")?.as_array()?;
    let given: serde_json::Map<String, Value> =
        serde_json::from_str(call.arguments.trim()).unwrap_or_default();
    let missing: Vec<&str> = required
        .iter()
        .filter_map(Value::as_str)
        .filter(|key| !given.contains_key(*key))
        .collect();
    if missing.is_empty() {
        return None;
    }
    let noun = if missing.len() == 1 {
        "argument"
    } else {
        "arguments"
    };
    Some(format!(
        "Missing required {noun} for {}: {}. Its schema:\n{}",
        call.name,
        missing.join(", "),
        functions_block(&[spec])
    ))
}

// ---------------------------------------------------------------------------
// Native loading (`docs/tools/tool-search.md` *Native loading*)
// ---------------------------------------------------------------------------

/// The namespace a native Responses request declares every loaded tool in:
/// the backend's default, the one a call without a namespace belongs to.
pub const LOADED_NAMESPACE: &str = "functions";

/// The host a native Messages request goes to.
const MESSAGES_HOST: &str = "api.anthropic.com";
/// The hosts a native Responses request goes to: the ChatGPT backend, and
/// OpenAI's own API under a provider configured for this wire.
const RESPONSES_HOSTS: [&str; 2] = ["chatgpt.com", "api.openai.com"];
/// The base a config with none talks to (`OpenAiClient`'s own fallback).
const DEFAULT_BASE: &str = "https://api.openai.com/v1";
/// The oldest Opus, Sonnet or Haiku the Messages API serves tool search on.
const MESSAGES_FLOOR: (u32, u32) = (4, 5);
/// The oldest GPT the Responses API serves a client-run tool search on.
const RESPONSES_FLOOR: (u32, u32) = (5, 4);
/// The words of a refusal that names one of tool search's own fields.
const REFUSAL_FIELDS: [&str; 6] = [
    "tool_reference",
    "tool reference",
    "defer_loading",
    "tool_search",
    "additional_tools",
    "namespace",
];

/// A wire that loads a deferred tool itself, so the model calls it by its
/// own name and `toolcall` is not offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeWire {
    /// The Messages API: deferred tools sent with `defer_loading`, a search
    /// answered with `tool_reference` blocks.
    Messages,
    /// The ChatGPT backend's Responses API: the wire's own `tool_search`
    /// tool, run here, answered with a `tool_search_output`.
    Responses,
}

/// The wire a model's requests load deferred tools on natively, decided from
/// its config alone — or `None`, the bridge.
#[must_use]
pub fn native_wire(cfg: &ModelConfig) -> Option<NativeWire> {
    let base = Some(cfg.api_base.trim())
        .filter(|base| !base.is_empty())
        .unwrap_or(DEFAULT_BASE);
    let host = url::Url::parse(base).ok()?.host_str()?.to_ascii_lowercase();
    let model = cfg.model.trim().to_ascii_lowercase();
    match cfg.wire_api {
        WireApi::Anthropic if host == MESSAGES_HOST && messages_model_searches(&model) => {
            Some(NativeWire::Messages)
        }
        WireApi::Responses
            if RESPONSES_HOSTS.contains(&host.as_str()) && responses_model_searches(&model) =>
        {
            Some(NativeWire::Responses)
        }
        _ => None,
    }
}

/// Whether a Messages model id names one the API serves tool search on:
/// `claude-{opus|sonnet|haiku}-X[-Y]` at or past [`MESSAGES_FLOOR`] — a date
/// where the minor would be reads as `.0` — or any Fable or Mythos.
fn messages_model_searches(model: &str) -> bool {
    let Some(rest) = model.strip_prefix("claude-") else {
        return false;
    };
    let mut parts = rest.split('-');
    match parts.next() {
        Some("fable" | "mythos") => true,
        Some("opus" | "sonnet" | "haiku") => {
            let Some(major) = parts.next().and_then(|part| part.parse::<u32>().ok()) else {
                return false;
            };
            let minor = parts
                .next()
                .filter(|part| part.len() <= 2)
                .and_then(|part| part.parse::<u32>().ok())
                .unwrap_or(0);
            (major, minor) >= MESSAGES_FLOOR
        }
        _ => false,
    }
}

/// Whether a Responses model id names a GPT at or past [`RESPONSES_FLOOR`]:
/// `gpt-X[.Y]`, then anything after a `-`.
fn responses_model_searches(model: &str) -> bool {
    let Some(rest) = model.strip_prefix("gpt-") else {
        return false;
    };
    let mut numbers = rest.split('-').next().unwrap_or_default().split('.');
    let Some(major) = numbers.next().and_then(|n| n.parse::<u32>().ok()) else {
        return false;
    };
    let minor = match numbers.next().map(str::parse::<u32>) {
        None => 0,
        Some(Ok(minor)) => minor,
        Some(Err(_)) => return false,
    };
    (major, minor) >= RESPONSES_FLOOR
}

/// How much of native loading a client's requests use. A refusal steps it
/// down, never up (*When a wire refuses*).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NativeLevel {
    /// Searches and follow-ups load natively.
    #[default]
    Full,
    /// Searches load natively; a follow-up waits for one.
    SearchOnly,
    /// The bridge.
    Bridge,
}

impl NativeLevel {
    /// The level a refused request is sent again at: without the follow-up
    /// loads when it carried any, else the bridge.
    #[must_use]
    pub const fn after_refusal(self, had_follow_ups: bool) -> Self {
        match self {
            Self::Full if had_follow_ups => Self::SearchOnly,
            _ => Self::Bridge,
        }
    }
}

impl From<NativeLevel> for u8 {
    fn from(level: NativeLevel) -> Self {
        match level {
            NativeLevel::Full => 0,
            NativeLevel::SearchOnly => 1,
            NativeLevel::Bridge => 2,
        }
    }
}

impl From<u8> for NativeLevel {
    fn from(bits: u8) -> Self {
        match bits {
            0 => Self::Full,
            1 => Self::SearchOnly,
            _ => Self::Bridge,
        }
    }
}

/// Whether a provider's answer refuses one of tool search's own fields: a
/// 400 or 422 whose body names one. Any other failure is not native
/// loading's to answer.
#[must_use]
pub fn is_native_refusal(status: u16, body: &str) -> bool {
    if !matches!(status, 400 | 422) {
        return false;
    }
    let body = body.to_ascii_lowercase();
    REFUSAL_FIELDS.iter().any(|field| body.contains(field))
}

/// What one tool result loads on a native wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Load {
    /// A `toolsearch` result: the tools its answer named, none when it
    /// found none.
    Search(Vec<String>),
    /// A result that names follow-up built-ins: those not loaded before it.
    FollowUps(Vec<String>),
}

/// The tools a `toolsearch` answer loaded: the names of its `<function>`
/// elements, in order.
#[must_use]
pub fn answered_names(text: &str) -> Vec<String> {
    #[derive(Deserialize)]
    struct Named {
        name: String,
    }
    text.lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("<function>")?
                .strip_suffix("</function>")
        })
        .filter_map(|json| serde_json::from_str::<Named>(json).ok())
        .map(|named| named.name)
        .collect()
}

/// What each tool result of `messages` loads, by the call id it answers, in
/// one pass front to back: every `toolsearch` result, and — when
/// `follow_ups` — a pointing result's follow-ups the first time it names
/// them. Only tools in `deferred` load.
#[must_use]
pub fn native_loads(
    messages: &[ChatMessage],
    deferred: &[Value],
    follow_ups: bool,
) -> HashMap<String, Load> {
    let deferred_names: HashSet<&str> = deferred.iter().filter_map(spec_name).collect();
    let follow_up_names: Vec<&str> = deferred
        .iter()
        .filter_map(spec_name)
        .filter(|name| is_deferrable_builtin(name))
        .collect();
    let mut called: HashMap<&str, &str> = HashMap::new();
    let mut loaded: HashSet<&str> = HashSet::new();
    let mut loads = HashMap::new();
    for message in messages {
        for call in &message.tool_calls {
            called.insert(&call.id, &call.function.name);
        }
        let (Some(id), "tool") = (message.tool_call_id.as_deref(), message.role.as_str()) else {
            continue;
        };
        let Some(&tool) = called.get(id) else {
            continue;
        };
        let text = result_text(&message.content);
        if tool == TOOL_SEARCH_NAME {
            let names: Vec<String> = answered_names(&text)
                .into_iter()
                .filter(|name| deferred_names.contains(name.as_str()))
                .collect();
            for name in &names {
                if let Some(known) = deferred_names.get(name.as_str()) {
                    loaded.insert(known);
                }
            }
            loads.insert(id.to_string(), Load::Search(names));
        } else if follow_ups && points_at_follow_ups(tool) {
            let named: Vec<&str> = follow_up_names
                .iter()
                .copied()
                .filter(|name| !loaded.contains(name) && names_word(&text, name))
                .collect();
            if !named.is_empty() {
                loaded.extend(named.iter().copied());
                loads.insert(
                    id.to_string(),
                    Load::FollowUps(named.into_iter().map(str::to_string).collect()),
                );
            }
        }
    }
    loads
}

/// Whether a tool's result can point at a follow-up built-in by name: a
/// shell, `agent`, `skill`, the task tools, and the follow-ups themselves.
fn points_at_follow_ups(name: &str) -> bool {
    use super::tools::{AGENT_TOOL_NAME, is_shell_tool};
    is_shell_tool(name)
        || is_deferrable_builtin(name)
        || matches!(
            name,
            AGENT_TOOL_NAME
                | crate::skills::SKILL_TOOL_NAME
                | crate::tasks::TASK_CREATE_TOOL
                | crate::tasks::TASK_UPDATE_TOOL
        )
}

/// Whether `text` names `word` as a whole word: no letter, digit or `_`
/// against either end.
fn names_word(text: &str, word: &str) -> bool {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(word).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        !before.is_some_and(is_word) && !after.is_some_and(is_word)
    })
}

/// A tool result's text, its pictures left out.
fn result_text(content: &MessageContent) -> Cow<'_, str> {
    match content {
        MessageContent::Text(text) => Cow::Borrowed(text.as_str()),
        MessageContent::Parts(parts) => Cow::Owned(
            parts
                .iter()
                .filter_map(|part| match part {
                    ContentPart::Text { text, .. } => Some(text.as_str()),
                    ContentPart::ImageUrl { .. } => None,
                })
                .collect::<Vec<_>>()
                .join("\n"),
        ),
    }
}

/// Whether the conversation holds a call to `toolcall` — a session that ran
/// on the bridge — so a native request still offers it.
#[must_use]
pub fn holds_bridge_call(messages: &[ChatMessage]) -> bool {
    messages
        .iter()
        .flat_map(|message| &message.tool_calls)
        .any(|call| call.function.name == TOOL_CALL_NAME)
}

/// What a native request renders with, derived from the conversation it
/// sends: the deferred tools, what each result loads, and whether the bridge
/// stays offered.
#[derive(Debug, Clone)]
pub struct NativeRender {
    /// The deferred tools, whole.
    pub deferred: Arc<[Value]>,
    /// What each tool result loads, by the call id it answers.
    pub loads: HashMap<String, Load>,
    /// `toolcall` stays in the tools: the conversation holds a call to it.
    pub offers_bridge: bool,
}

impl NativeRender {
    /// The render a request at `level` gets, or `None` — the bridge — when
    /// the level is the bridge or nothing is deferred.
    #[must_use]
    pub fn derive(
        messages: &[ChatMessage],
        deferred: &Arc<[Value]>,
        level: NativeLevel,
    ) -> Option<Self> {
        if deferred.is_empty() || level == NativeLevel::Bridge {
            return None;
        }
        Some(Self {
            deferred: Arc::clone(deferred),
            loads: native_loads(messages, deferred, level == NativeLevel::Full),
            offers_bridge: holds_bridge_call(messages),
        })
    }

    /// Whether any result loads follow-ups — what a refusal steps down past
    /// first.
    #[must_use]
    pub fn has_follow_ups(&self) -> bool {
        self.loads
            .values()
            .any(|load| matches!(load, Load::FollowUps(_)))
    }

    /// The deferred tool named `name`, whole.
    #[must_use]
    pub fn spec(&self, name: &str) -> Option<&Value> {
        self.deferred
            .iter()
            .find(|spec| spec_name(spec) == Some(name))
    }

    /// What the result answering `call_id` loads.
    #[must_use]
    pub fn load(&self, call_id: &str) -> Option<&Load> {
        self.loads.get(call_id)
    }

    /// Whether a tool spec stays in a native request's tools: everything
    /// eager but `toolcall`, unless the conversation holds a call to it.
    #[must_use]
    pub fn offers(&self, spec: &Value) -> bool {
        self.offers_bridge || spec_name(spec) != Some(TOOL_CALL_NAME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::tools::function_spec;
    use serde_json::json;

    fn tool(name: &str, description: &str) -> Value {
        function_spec(
            name,
            description,
            json!({"type": "object", "properties": {}}),
        )
    }

    fn tool_requiring(name: &str, required: &[&str]) -> Value {
        let properties: serde_json::Map<String, Value> = required
            .iter()
            .map(|key| ((*key).to_string(), json!({"type": "string"})))
            .collect();
        function_spec(
            name,
            "A tool with required arguments.",
            json!({"type": "object", "properties": properties, "required": required}),
        )
    }

    fn names(specs: &[Value]) -> Vec<&str> {
        specs.iter().filter_map(spec_name).collect()
    }

    fn found_names<'a>(found: &Found<'a>) -> Vec<&'a str> {
        found
            .tools
            .iter()
            .filter_map(|spec| spec_name(spec))
            .collect()
    }

    fn call(name: &str, arguments: &str) -> ToolCallRequest {
        ToolCallRequest {
            id: "call_1".to_string(),
            name: name.to_string(),
            arguments: arguments.to_string(),
        }
    }

    /// An MCP tool whose schema is about `tokens` tokens.
    fn mcp_tool_of(name: &str, tokens: usize) -> Value {
        let mut description = String::new();
        while crate::tokens::estimate(&tool(name, &description).to_string()) < tokens {
            description.push_str("word ");
        }
        tool(name, &description)
    }

    fn tokens_of(spec: &Value) -> usize {
        crate::tokens::estimate(&spec.to_string())
    }

    // --- the mode ---

    #[test]
    fn a_mode_reads_its_label_and_the_boolean_spellings() {
        assert_eq!(Mode::parse("auto"), Some(Mode::Auto));
        assert_eq!(Mode::parse(" ON "), Some(Mode::On));
        assert_eq!(Mode::parse("off"), Some(Mode::Off));
        assert_eq!(Mode::parse("true"), Some(Mode::On));
        assert_eq!(Mode::parse("1"), Some(Mode::On));
        assert_eq!(Mode::parse("false"), Some(Mode::Off));
        assert_eq!(Mode::parse("0"), Some(Mode::Off));
        assert_eq!(Mode::parse("sometimes"), None);
        for mode in [Mode::Auto, Mode::On, Mode::Off] {
            assert_eq!(Mode::parse(mode.label()), Some(mode));
        }
        assert_eq!(Mode::default(), Mode::Auto);
    }

    // --- the plan ---

    #[test]
    fn the_follow_up_builtins_are_deferrable_and_the_rest_are_not() {
        for name in [
            "bashsend",
            "bashwait",
            "bashkill",
            "bashlist",
            "powershellwait",
            "powershellkill",
            "powershelllist",
            "agentsend",
            "agentoutput",
            "agentkill",
            "agentlist",
            "taskget",
            "tasklist",
            "imagegen",
        ] {
            assert!(is_deferrable_builtin(name), "{name} should be deferrable");
        }
        for name in [
            "bash",
            "powershell",
            "read",
            "write",
            "edit",
            "agent",
            "askuserquestion",
            "skill",
            "taskcreate",
            "taskupdate",
            TOOL_SEARCH_NAME,
            TOOL_CALL_NAME,
            "mcp__github__list_issues",
        ] {
            assert!(!is_deferrable_builtin(name), "{name} should stay eager");
        }
    }

    #[test]
    fn off_keeps_every_tool_eager() {
        let specs = vec![tool("bash", "Run"), tool("mcp__gh__list_issues", "List")];
        let plan = plan(
            specs.clone(),
            Mode::Off,
            Some(1_000),
            Some(NativeWire::Messages),
        );
        assert_eq!(plan.eager, specs);
        assert!(plan.deferred.is_empty());
    }

    #[test]
    fn on_defers_mcp_and_the_follow_up_builtins_and_appends_the_two_tools() {
        let specs = vec![
            tool("bash", "Run"),
            tool("read", "Read"),
            tool("bashwait", "Wait"),
            tool("agentsend", "Send"),
            tool("taskget", "Get"),
            tool("taskupdate", "Update"),
            tool("askuserquestion", "Ask"),
            tool("mcp__gh__list_issues", "List"),
        ];
        let plan = plan(specs, Mode::On, None, Some(NativeWire::Messages));
        assert_eq!(
            names(&plan.eager),
            [
                "bash",
                "read",
                "taskupdate",
                "askuserquestion",
                TOOL_SEARCH_NAME,
                TOOL_CALL_NAME
            ]
        );
        assert_eq!(
            names(&plan.deferred),
            ["bashwait", "agentsend", "taskget", "mcp__gh__list_issues"]
        );
        assert_eq!(plan.eager[4], search_spec());
        assert_eq!(plan.eager[5], call_spec());
    }

    /// On the bridge a deferred follow-up costs a search and a wrapped call
    /// each time it is first needed, and no result loads it: the few hundred
    /// tokens its schema saves are not worth that, so it stays sent.
    #[test]
    fn on_the_bridge_only_the_mcp_tools_defer() {
        let specs = vec![
            tool("bash", "Run"),
            tool("bashwait", "Wait"),
            tool("agentsend", "Send"),
            tool("tasklist", "List"),
            tool("imagegen", "Draw"),
            tool("mcp__gh__list_issues", "List"),
        ];
        let plan = plan(specs, Mode::On, None, None);
        assert_eq!(
            names(&plan.eager),
            [
                "bash",
                "bashwait",
                "agentsend",
                "tasklist",
                "imagegen",
                TOOL_SEARCH_NAME,
                TOOL_CALL_NAME
            ]
        );
        assert_eq!(names(&plan.deferred), ["mcp__gh__list_issues"]);

        let builtins_only = vec![tool("bash", "Run"), tool("bashwait", "Wait")];
        let plan = super::plan(builtins_only.clone(), Mode::On, None, None);
        assert_eq!(plan.eager, builtins_only);
        assert!(plan.deferred.is_empty());
    }

    #[test]
    fn on_with_nothing_to_defer_offers_no_search() {
        let specs = vec![tool("bash", "Run"), tool("read", "Read")];
        let plan = plan(specs.clone(), Mode::On, None, Some(NativeWire::Messages));
        assert_eq!(plan.eager, specs);
        assert!(plan.deferred.is_empty());
    }

    #[test]
    fn auto_turns_on_when_mcp_schemas_reach_a_tenth_of_the_window() {
        let mcp = mcp_tool_of("mcp__gh__list_issues", 400);
        let tokens = tokens_of(&mcp);
        let specs = vec![tool("bash", "Run"), tool("bashwait", "Wait"), mcp];

        let on = plan(
            specs.clone(),
            Mode::Auto,
            Some(tokens * 10),
            Some(NativeWire::Messages),
        );
        assert_eq!(names(&on.deferred), ["bashwait", "mcp__gh__list_issues"]);

        let off = plan(
            specs.clone(),
            Mode::Auto,
            Some(tokens * 10 + 10),
            Some(NativeWire::Messages),
        );
        assert_eq!(off.eager, specs);
        assert!(off.deferred.is_empty());
    }

    #[test]
    fn auto_never_turns_on_for_the_builtins_alone() {
        let specs = vec![
            tool("bash", "Run"),
            mcp_tool_of("bashsend", 600),
            mcp_tool_of("agentoutput", 600),
        ];
        let plan = plan(
            specs.clone(),
            Mode::Auto,
            Some(100),
            Some(NativeWire::Messages),
        );
        assert_eq!(plan.eager, specs);
    }

    /// A tenth of a 1M window is 100k tokens, which every request would carry
    /// whole: past 10,000 tokens of MCP schemas tool search turns on whatever
    /// the window.
    #[test]
    fn auto_turns_on_past_ten_thousand_tokens_on_a_large_window() {
        let large = vec![
            mcp_tool_of("mcp__gh__a", 6_000),
            mcp_tool_of("mcp__gh__b", 6_000),
        ];
        assert_eq!(
            names(
                &plan(
                    large,
                    Mode::Auto,
                    Some(1_000_000),
                    Some(NativeWire::Messages)
                )
                .deferred
            ),
            ["mcp__gh__a", "mcp__gh__b"]
        );
        let small = vec![mcp_tool_of("mcp__gh__a", 6_000)];
        assert!(
            plan(
                small,
                Mode::Auto,
                Some(1_000_000),
                Some(NativeWire::Messages)
            )
            .deferred
            .is_empty()
        );
    }

    #[test]
    fn auto_with_an_unknown_window_uses_the_fallback() {
        let small = vec![mcp_tool_of("mcp__gh__a", AUTO_MAX_TOKENS / 2)];
        assert!(
            plan(small, Mode::Auto, None, Some(NativeWire::Messages))
                .deferred
                .is_empty()
        );
        let large = vec![
            mcp_tool_of("mcp__gh__a", AUTO_MAX_TOKENS / 2),
            mcp_tool_of("mcp__gh__b", AUTO_MAX_TOKENS / 2 + 10),
        ];
        assert_eq!(
            names(&plan(large, Mode::Auto, None, Some(NativeWire::Messages)).deferred),
            ["mcp__gh__a", "mcp__gh__b"]
        );
    }

    // --- the query and the ranking ---

    #[test]
    fn words_split_at_separators_and_case_steps_and_fold_plurals() {
        assert_eq!(
            split_words("mcp__github__listPullRequests"),
            ["mcp", "github", "list", "pull", "request"]
        );
        assert_eq!(
            split_words("Get a file's branches, repositories and status."),
            ["get", "file", "branch", "repository", "and", "status"]
        );
    }

    #[test]
    fn a_query_reads_select_and_required_words() {
        assert_eq!(
            parse_query(" select: mcp__gh__a , mcp__gh__b,, "),
            Query::Select(vec!["mcp__gh__a".to_string(), "mcp__gh__b".to_string()])
        );
        assert_eq!(
            parse_query("SELECT:x"),
            Query::Select(vec!["x".to_string()])
        );
        assert_eq!(
            parse_query("+slack sendMessages now"),
            Query::Keywords {
                terms: vec!["send".to_string(), "message".to_string(), "now".to_string()],
                required: vec!["slack".to_string()],
            }
        );
    }

    #[test]
    fn select_loads_exact_names_in_order_and_names_the_unknown() {
        let deferred = vec![
            tool("a_tool", "A"),
            tool("b_tool", "B"),
            tool("c_tool", "C"),
        ];
        let found = search(
            &deferred,
            &parse_query("select:C_TOOL,a_tool,c_tool,nope"),
            1,
        );
        assert_eq!(found_names(&found), ["c_tool", "a_tool"]);
        assert_eq!(found.missing, ["nope"]);
    }

    #[test]
    fn select_takes_a_short_name_that_one_tool_has() {
        let deferred = vec![
            tool("mcp__gh__list_issues", "L"),
            tool("mcp__gl__list_issues", "L"),
            tool("mcp__gh__get_me", "Me"),
            tool("bashwait", "Wait"),
        ];
        let found = search(
            &deferred,
            &parse_query("select:GET_ME,list_issues,mcp__gl__list_issues,bashwait,get_me"),
            1,
        );
        assert_eq!(
            found_names(&found),
            ["mcp__gh__get_me", "mcp__gl__list_issues", "bashwait"]
        );
        assert_eq!(
            found.ambiguous,
            [(
                "list_issues".to_string(),
                vec![
                    "mcp__gh__list_issues".to_string(),
                    "mcp__gl__list_issues".to_string()
                ]
            )]
        );
        assert!(found.missing.is_empty());
    }

    #[test]
    fn a_word_in_a_tools_own_name_outranks_its_servers_name() {
        let deferred = vec![
            tool("mcp__github__sync_repo", "Sync."),
            tool("mcp__tools__github_sync", "Sync."),
        ];
        let found = search(&deferred, &parse_query("github"), DEFAULT_MAX_RESULTS);
        assert_eq!(
            found_names(&found),
            ["mcp__tools__github_sync", "mcp__github__sync_repo"]
        );
    }

    #[test]
    fn a_query_that_is_a_tools_name_ranks_it_first() {
        let deferred = vec![
            tool("mcp__gh__show", "Me me me me me me."),
            tool("mcp__gh__me", "Profile."),
        ];
        let found = search(&deferred, &parse_query("me"), DEFAULT_MAX_RESULTS);
        assert_eq!(found_names(&found), ["mcp__gh__me", "mcp__gh__show"]);
        let full = search(&deferred, &parse_query("mcp__gh__me"), DEFAULT_MAX_RESULTS);
        assert_eq!(found_names(&full)[0], "mcp__gh__me");
    }

    #[test]
    fn a_name_hit_ranks_above_a_description_hit() {
        let deferred = vec![
            tool("mcp__gh__get_file", "Get a file; mentions issues once."),
            tool("mcp__gh__create_branch", "Create a branch."),
            tool("mcp__gh__list_issues", "List issues in a repository."),
        ];
        let found = search(&deferred, &parse_query("issues"), DEFAULT_MAX_RESULTS);
        assert_eq!(
            found_names(&found),
            ["mcp__gh__list_issues", "mcp__gh__get_file"]
        );
        assert!(found.missing.is_empty());
    }

    #[test]
    fn a_word_matches_its_plural_and_a_longer_word_it_begins() {
        let deferred = vec![
            tool("mcp__gh__list_issues", "List issues."),
            tool("mcp__gh__fork", "Fork a repository."),
        ];
        let issue = search(&deferred, &parse_query("issue"), DEFAULT_MAX_RESULTS);
        assert_eq!(found_names(&issue), ["mcp__gh__list_issues"]);
        let repo = search(&deferred, &parse_query("repo"), DEFAULT_MAX_RESULTS);
        assert_eq!(found_names(&repo), ["mcp__gh__fork"]);
    }

    #[test]
    fn a_required_word_must_be_in_the_name() {
        let deferred = vec![
            tool(
                "mcp__github__add_comment",
                "Comment on an issue; never sends a message.",
            ),
            tool("mcp__slack__send_message", "Send a message to a channel."),
            tool("mcp__slack__list_channels", "List channels."),
        ];
        let found = search(
            &deferred,
            &parse_query("+slack message"),
            DEFAULT_MAX_RESULTS,
        );
        assert_eq!(found_names(&found), ["mcp__slack__send_message"]);
        let all = search(&deferred, &parse_query("+slack"), DEFAULT_MAX_RESULTS);
        assert_eq!(
            found_names(&all),
            ["mcp__slack__list_channels", "mcp__slack__send_message"]
        );
    }

    #[test]
    fn a_keyword_search_keeps_its_limit() {
        let deferred: Vec<Value> = (0..9)
            .map(|i| tool(&format!("mcp__gh__issue_{i}"), "An issue tool."))
            .collect();
        let found = search(&deferred, &parse_query("issue"), 3);
        assert_eq!(found.tools.len(), 3);
    }

    // --- the catalog ---

    #[test]
    fn the_catalog_groups_short_names_under_their_server() {
        let deferred = vec![
            tool("mcp__b__x", "X"),
            tool("bashwait", "Wait"),
            tool("mcp__a__y", "Y"),
            tool("bashkill", "Kill"),
            tool("mcp__a__w", "W"),
        ];
        assert_eq!(
            catalog_section(&deferred, CATALOG_MAX_CHARS),
            format!(
                "{CATALOG_HEADER} {CATALOG_MCP_NAMES}\n\n\
                 {BUILTIN_GROUP}: bashkill, bashwait\na: w, y\nb: x"
            )
        );
        // With no MCP tool, no word of their full names.
        assert_eq!(
            catalog_section(&[tool("bashwait", "Wait")], CATALOG_MAX_CHARS),
            format!("{CATALOG_HEADER}\n\n{BUILTIN_GROUP}: bashwait")
        );
        assert_eq!(catalog_section(&[], CATALOG_MAX_CHARS), "");
    }

    #[test]
    fn over_budget_the_largest_server_shrinks_to_its_count_and_search_first() {
        let mut deferred = vec![tool("bashwait", "Wait")];
        deferred.extend((0..20).map(|i| tool(&format!("mcp__big__tool_{i:02}"), "Big")));
        deferred.extend((0..2).map(|i| tool(&format!("mcp__small__tool_{i}"), "Small")));
        let whole = catalog_section(&deferred, CATALOG_MAX_CHARS);
        let shrunk = catalog_section(&deferred, whole.chars().count() - 1);
        assert_eq!(
            shrunk,
            format!(
                "{CATALOG_HEADER} {CATALOG_MCP_NAMES}\n\n{BUILTIN_GROUP}: bashwait\n\
                 big: 20 tools — find them with tool search \"+big …\"\n\
                 small: tool_0, tool_1"
            )
        );
        let tight = catalog_section(&deferred, 10);
        assert_eq!(
            tight,
            format!(
                "{CATALOG_HEADER} {CATALOG_MCP_NAMES}\n\n{BUILTIN_GROUP}: bashwait\n\
                 big: 20 tools — find them with tool search \"+big …\"\n\
                 small: tool_0, tool_1"
            )
        );
    }

    /// `/context` reads the catalog back as the request carries it: each
    /// group's line and how many tools it names, or counts once shrunk. The
    /// header and the reminder's closing tag are no group's.
    #[test]
    fn the_catalog_reads_back_into_its_groups() {
        let mut deferred = vec![tool("bashwait", "Wait"), tool("bashkill", "Kill")];
        deferred.extend((0..20).map(|i| tool(&format!("mcp__big__tool_{i:02}"), "Big")));
        deferred.push(tool("mcp__small__tool_0", "Small"));
        let whole = catalog_section(&deferred, CATALOG_MAX_CHARS);
        let shrunk = format!(
            "{}\n</system-reminder>",
            catalog_section(&deferred, whole.chars().count() - 1)
        );
        let read = |section: &str| -> Vec<(Option<String>, usize)> {
            catalog_groups(section)
                .iter()
                .map(|group| (group.server.map(str::to_string), group.tools))
                .collect()
        };
        let expected = [
            (None, 2),
            (Some("big".to_string()), 20),
            (Some("small".to_string()), 1),
        ];
        assert_eq!(read(&whole), expected);
        assert_eq!(read(&shrunk), expected);
        let lines: Vec<&str> = catalog_groups(&shrunk)
            .iter()
            .map(|group| group.line)
            .collect();
        assert_eq!(
            lines,
            [
                format!("{BUILTIN_GROUP}: bashkill, bashwait").as_str(),
                "big: 20 tools — find them with tool search \"+big …\"",
                "small: tool_0",
            ]
        );
        assert!(catalog_groups("").is_empty());
        assert!(catalog_groups(CATALOG_HEADER).is_empty());
        // Only a whole catalog reads: a quote of its header with other text
        // after it is none.
        let quoted = format!("{CATALOG_HEADER}\n\nlinear: list_issues\nThen ask for an issue.");
        assert!(catalog_groups(&quoted).is_empty());
        assert!(catalog_groups(&format!("Deferred tools\n\n{BUILTIN_GROUP}: bashwait")).is_empty());
    }

    #[test]
    fn the_catalog_budget_is_a_share_of_the_window_with_a_ceiling() {
        assert_eq!(catalog_budget(Some(32_000)), 6_400);
        assert_eq!(catalog_budget(Some(1_000_000)), CATALOG_MAX_CHARS);
        assert_eq!(catalog_budget(None), CATALOG_MAX_CHARS);
    }

    // --- the two tools ---

    #[test]
    fn the_two_specs_are_function_tools_with_their_required_parameters() {
        let search = search_spec();
        assert_eq!(spec_name(&search), Some(TOOL_SEARCH_NAME));
        assert_eq!(
            search.pointer("/function/parameters/required"),
            Some(&json!(["query"]))
        );
        let bridge = call_spec();
        assert_eq!(spec_name(&bridge), Some(TOOL_CALL_NAME));
        assert_eq!(
            bridge.pointer("/function/parameters/required"),
            Some(&json!(["name", "arguments"]))
        );
    }

    #[test]
    fn the_functions_block_carries_description_name_and_parameters() {
        let spec = tool("mcp__gh__list_issues", "List issues.");
        assert_eq!(
            functions_block(&[&spec]),
            "<functions>\n<function>{\"description\":\"List issues.\",\"name\":\"mcp__gh__list_issues\",\
             \"parameters\":{\"type\":\"object\",\"properties\":{}}}</function>\n</functions>"
        );
    }

    #[test]
    fn a_search_answers_with_schemas_the_cell_with_what_it_loaded() {
        let deferred = vec![
            tool("mcp__gh__list_issues", "List issues."),
            tool("mcp__gh__get_issue", "Get an issue."),
        ];
        let one = answer(
            &deferred,
            &call(
                TOOL_SEARCH_NAME,
                r#"{"query":"select:mcp__gh__list_issues"}"#,
            ),
        );
        assert!(one.ok);
        assert_eq!(one.output, "Loaded 1 tool: list_issues");
        let context = one.context.expect("the schemas are what the model reads");
        assert_eq!(
            context,
            format!("{}\n{CALL_USAGE}", functions_block(&[&deferred[0]]))
        );

        let two = answer(&deferred, &call(TOOL_SEARCH_NAME, r#"{"query":"issue"}"#));
        assert_eq!(two.output, "Loaded 2 tools: list_issues, get_issue");
        let builtin = answer(
            &[tool("bashwait", "Wait.")],
            &call(TOOL_SEARCH_NAME, r#"{"query":"select:bashwait"}"#),
        );
        assert_eq!(builtin.output, "Loaded 1 tool: bashwait");
    }

    #[test]
    fn a_search_says_what_select_could_not_load_and_the_nearest_names() {
        let deferred = vec![
            tool("mcp__gh__list_issues", "List issues."),
            tool("mcp__gh__get_issue", "Get an issue."),
            tool("mcp__gl__list_issues", "List issues."),
            tool("mcp__gh__get_me", "Who am I."),
        ];
        let partial = answer(
            &deferred,
            &call(
                TOOL_SEARCH_NAME,
                r#"{"query":"select:get_me,list_issue,list_issues"}"#,
            ),
        );
        assert!(partial.ok);
        let text = partial.context.expect("the model reads it");
        assert!(
            text.ends_with(
                "\n\"list_issues\" names more than one tool: mcp__gh__list_issues, \
                 mcp__gl__list_issues. Select one by its full name.\n\
                 No deferred tool is named \"list_issue\". Nearest names: \
                 mcp__gh__list_issues, mcp__gl__list_issues, mcp__gh__get_issue."
            ),
            "{text}"
        );

        let none = answer(
            &deferred,
            &call(TOOL_SEARCH_NAME, r#"{"query":"select:list_issues"}"#),
        );
        assert!(!none.ok);
        assert_eq!(none.output, NO_MATCH_DISPLAY);
        let text = none.context.expect("the model reads why");
        assert!(text.contains("names more than one tool"), "{text}");
    }

    #[test]
    fn a_search_that_loads_nothing_fails_and_points_at_the_catalog() {
        let deferred = vec![tool("mcp__gh__list_issues", "List issues.")];
        let none = answer(&deferred, &call(TOOL_SEARCH_NAME, r#"{"query":"weather"}"#));
        assert!(!none.ok);
        assert_eq!(none.output, NO_MATCH_DISPLAY);
        let text = none.context.expect("the model reads why");
        assert!(text.contains("\"weather\""), "{text}");
        assert!(text.contains("system reminder"), "{text}");

        let empty = answer(&deferred, &call(TOOL_SEARCH_NAME, "{}"));
        assert!(!empty.ok);
        assert!(empty.output.contains("query"), "{}", empty.output);
    }

    #[test]
    fn a_search_reads_max_results_within_its_bounds() {
        let deferred: Vec<Value> = (0..30)
            .map(|i| tool(&format!("mcp__gh__issue_{i:02}"), "An issue tool."))
            .collect();
        let two = answer(
            &deferred,
            &call(TOOL_SEARCH_NAME, r#"{"query":"issue","max_results":2}"#),
        );
        assert!(two.output.starts_with("Loaded 2 tools: "), "{}", two.output);
        let capped = answer(
            &deferred,
            &call(TOOL_SEARCH_NAME, r#"{"query":"issue","max_results":500}"#),
        );
        assert!(
            capped
                .output
                .starts_with(&format!("Loaded {MAX_RESULTS_CAP} tools: ")),
            "{}",
            capped.output
        );
        let default = answer(&deferred, &call(TOOL_SEARCH_NAME, r#"{"query":"issue"}"#));
        assert!(
            default
                .output
                .starts_with(&format!("Loaded {DEFAULT_MAX_RESULTS} tools: ")),
            "{}",
            default.output
        );
    }

    // --- the bridge ---

    #[test]
    fn a_bridged_call_unwraps_with_its_arguments_verbatim() {
        let wrapper =
            r#"{"name": "mcp__gh__list_issues", "arguments": {"owner": "a",  "repo":"b"}}"#;
        let (inner, via) = unwrap_call(&call(TOOL_CALL_NAME, wrapper)).expect("it unwraps");
        assert_eq!(inner.id, "call_1");
        assert_eq!(inner.name, "mcp__gh__list_issues");
        assert_eq!(inner.arguments, r#"{"owner": "a",  "repo":"b"}"#);
        assert_eq!(via, wrapper);
    }

    #[test]
    fn stringified_or_missing_arguments_unwrap_too() {
        let (inner, _) = unwrap_call(&call(
            TOOL_CALL_NAME,
            r#"{"name":" bashwait ","arguments":"{\"session_id\": \"7\"}"}"#,
        ))
        .expect("a string holding an object unwraps");
        assert_eq!(inner.name, "bashwait");
        assert_eq!(inner.arguments, r#"{"session_id": "7"}"#);

        let (bare, _) =
            unwrap_call(&call(TOOL_CALL_NAME, r#"{"name":"bashlist"}"#)).expect("no arguments");
        assert_eq!(bare.arguments, "{}");
        let (null, _) = unwrap_call(&call(
            TOOL_CALL_NAME,
            r#"{"name":"bashlist","arguments":null}"#,
        ))
        .expect("null arguments");
        assert_eq!(null.arguments, "{}");
    }

    #[test]
    fn only_a_well_formed_bridge_call_unwraps() {
        assert_eq!(unwrap_call(&call("bash", r#"{"command":"ls"}"#)), None);
        for arguments in [
            "not json",
            "[]",
            r#"{"arguments":{}}"#,
            r#"{"name":"  "}"#,
            r#"{"name":"toolcall","arguments":{}}"#,
            r#"{"name":"toolsearch","arguments":{"query":"x"}}"#,
            r#"{"name":"bashlist","arguments":7}"#,
            r#"{"name":"bashlist","arguments":"not an object"}"#,
            r#"{"name":"bashlist","arguments":"[1]"}"#,
        ] {
            assert_eq!(
                unwrap_call(&call(TOOL_CALL_NAME, arguments)),
                None,
                "{arguments}"
            );
        }
    }

    #[test]
    fn the_bridge_says_why_it_could_not_unwrap() {
        let shape = bridge_error("not json");
        assert!(shape.contains("\"name\""), "{shape}");
        assert!(bridge_error(r#"{"name":"toolcall"}"#).contains("itself"));
        assert!(bridge_error(r#"{"name":"toolsearch"}"#).contains("directly"));
        assert!(bridge_error(r#"{"name":"bashlist","arguments":7}"#).contains("object"));
    }

    /// An `agent` launch takes the round's own path, and its record replays
    /// a direct call: wrapped, the replay would not be what the model wrote.
    /// It is never deferred, so the bridge refuses it.
    #[test]
    fn an_agent_launch_is_never_unwrapped_from_the_bridge() {
        let wrapper = r#"{"name":"agent","arguments":{"prompt":"look"}}"#;
        assert_eq!(unwrap_call(&call(TOOL_CALL_NAME, wrapper)), None);
        let error = bridge_error(wrapper);
        assert!(
            error.contains("agent") && error.contains("directly"),
            "{error}"
        );
    }

    #[test]
    fn missing_required_arguments_come_back_with_the_schema() {
        let specs = vec![tool_requiring("mcp__gh__list_issues", &["owner", "repo"])];
        let error =
            missing_required_error(&specs, &call("mcp__gh__list_issues", r#"{"owner":"a"}"#))
                .expect("repo is missing");
        assert!(error.contains("repo"), "{error}");
        assert!(!error.contains("owner,"), "{error}");
        assert!(error.contains(&functions_block(&[&specs[0]])), "{error}");

        assert_eq!(
            missing_required_error(
                &specs,
                &call("mcp__gh__list_issues", r#"{"owner":"a","repo":"b"}"#)
            ),
            None
        );
        assert_eq!(
            missing_required_error(&specs, &call("mcp__gh__other", "{}")),
            None
        );
        let garbage = missing_required_error(&specs, &call("mcp__gh__list_issues", "nope"))
            .expect("unparseable arguments lack every key");
        assert!(garbage.contains("owner, repo"), "{garbage}");
    }

    #[test]
    fn a_replay_keeps_the_wrapper_while_it_says_what_ran() {
        let wrapper = r#"{"name": "bashwait", "arguments": "{\"session_id\": \"7\"}"}"#;
        assert_eq!(
            replayed_bridge(wrapper, "bashwait", r#"{"session_id": "7"}"#),
            wrapper
        );
        assert_eq!(
            replayed_bridge(wrapper, "bashwait", r#"{"session_id":"8"}"#),
            r#"{"name":"bashwait","arguments":{"session_id":"8"}}"#
        );
        assert_eq!(
            replayed_bridge("garbage", "bashlist", "{}"),
            r#"{"name":"bashlist","arguments":{}}"#
        );
    }

    #[test]
    fn routing_answers_the_two_tools_and_guards_the_deferred_ones() {
        let deferred = vec![tool_requiring("mcp__gh__list_issues", &["repo"])];
        let search = route(
            &deferred,
            &call(
                TOOL_SEARCH_NAME,
                r#"{"query":"select:mcp__gh__list_issues"}"#,
            ),
        )
        .expect("a search is answered here");
        assert_eq!(search.output, "Loaded 1 tool: list_issues");

        let bridge = route(&deferred, &call(TOOL_CALL_NAME, "nope")).expect("a bridge fails here");
        assert!(!bridge.ok);
        assert_eq!(bridge.output, bridge_error("nope"));

        let guessed =
            route(&deferred, &call("mcp__gh__list_issues", "{}")).expect("the schema comes back");
        assert!(!guessed.ok);
        assert!(guessed.output.contains("repo"), "{}", guessed.output);

        assert_eq!(
            route(&deferred, &call("mcp__gh__list_issues", r#"{"repo":"a"}"#)),
            None
        );
        assert_eq!(route(&deferred, &call("bash", r#"{"command":"ls"}"#)), None);
    }

    // --- native loading ---

    fn wire_cfg(wire: crate::llm::WireApi, base: &str, model: &str) -> crate::llm::ModelConfig {
        let mut cfg = crate::llm::ModelConfig::fallback();
        cfg.wire_api = wire;
        cfg.api_base = base.to_string();
        cfg.model = model.to_string();
        cfg
    }

    fn calling(calls: &[(&str, &str, &str)]) -> ChatMessage {
        ChatMessage::assistant_tool_calls(
            "",
            calls
                .iter()
                .map(|(id, name, arguments)| {
                    crate::llm::ToolCallSpec::function(*id, *name, *arguments)
                })
                .collect(),
        )
    }

    fn answered(id: &str, text: &str) -> ChatMessage {
        ChatMessage::tool_result(id, text)
    }

    /// The answer text a `select:` search over `deferred` gives the model.
    fn search_text(deferred: &[Value], names: &str) -> String {
        let outcome = answer(
            deferred,
            &call(
                TOOL_SEARCH_NAME,
                &format!(r#"{{"query":"select:{names}"}}"#),
            ),
        );
        outcome.context_text().to_string()
    }

    #[test]
    fn the_catalog_and_the_search_name_no_wires_mechanism() {
        // How a loaded tool is called comes with its schema, so a request
        // that steps down from native loading to the bridge changes nothing
        // ahead of the frontier.
        let description = search_spec()
            .pointer("/function/description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        for text in [CATALOG_HEADER, description.as_str()] {
            assert!(!text.contains(TOOL_CALL_NAME), "{text}");
        }
        assert!(CATALOG_HEADER.contains("tool search"), "{CATALOG_HEADER}");
        let text = search_text(
            &[tool("mcp__gh__list_issues", "List.")],
            "mcp__gh__list_issues",
        );
        assert!(text.ends_with(CALL_USAGE), "{text}");
    }

    #[test]
    fn the_messages_api_is_native_for_the_models_that_serve_tool_search() {
        use crate::llm::WireApi::Anthropic;
        let base = "https://api.anthropic.com/v1";
        for model in [
            "claude-opus-4-5",
            "claude-opus-4-5-20251101",
            "claude-sonnet-4-5-20250929",
            "claude-haiku-4-5",
            "claude-sonnet-4-6",
            "claude-opus-4-8",
            "claude-opus-5",
            "claude-opus-5-5",
            "claude-haiku-5-5",
            "claude-fable-5-2",
            "claude-mythos-1",
            " Claude-Opus-4-5 ",
        ] {
            assert_eq!(
                native_wire(&wire_cfg(Anthropic, base, model)),
                Some(NativeWire::Messages),
                "{model}"
            );
        }
        for model in [
            "claude-opus-4-1-20250805",
            "claude-opus-4-1",
            "claude-opus-4-20250514",
            "claude-sonnet-4-20250514",
            "claude-sonnet-4-0",
            "claude-3-7-sonnet-20250219",
            "claude-3-5-haiku-latest",
            "claude-opus-latest",
            "gpt-5.5",
            "",
        ] {
            assert_eq!(
                native_wire(&wire_cfg(Anthropic, base, model)),
                None,
                "{model}"
            );
        }
    }

    #[test]
    fn the_chatgpt_backend_is_native_from_gpt_5_4() {
        use crate::llm::WireApi::Responses;
        for base in [
            "https://chatgpt.com/backend-api/codex",
            "https://api.openai.com/v1/",
            "",
        ] {
            for model in [
                "gpt-5.4",
                "gpt-5.4-mini",
                "gpt-5.5",
                "gpt-5.10-codex",
                "gpt-6",
                "GPT-5.5",
            ] {
                assert_eq!(
                    native_wire(&wire_cfg(Responses, base, model)),
                    Some(NativeWire::Responses),
                    "{base} {model}"
                );
            }
        }
        let base = "https://chatgpt.com/backend-api/codex";
        for model in [
            "gpt-5.3-codex",
            "gpt-5.2",
            "gpt-5",
            "gpt-4.1",
            "gpt-4o",
            "gpt-oss-120b",
            "o3",
            "codex-mini-latest",
        ] {
            assert_eq!(
                native_wire(&wire_cfg(Responses, base, model)),
                None,
                "{model}"
            );
        }
    }

    #[test]
    fn every_other_wire_or_host_keeps_the_bridge() {
        use crate::llm::WireApi::{Anthropic, Chat, CloudCode, Ollama, Responses};
        let cases = [
            (Anthropic, "https://proxy.example.com/v1", "claude-opus-5"),
            (
                Anthropic,
                "https://api.anthropic.com.example.com/v1",
                "claude-opus-5",
            ),
            (Responses, "https://api.x.ai/v1", "gpt-5.5"),
            (Responses, "http://127.0.0.1:8080/v1", "gpt-5.5"),
            (Chat, "https://api.openai.com/v1", "gpt-5.5"),
            (Chat, "https://api.anthropic.com/v1", "claude-opus-5"),
            (
                CloudCode,
                "https://cloudcode-pa.googleapis.com",
                "claude-opus-5",
            ),
            (Ollama, "http://localhost:11434", "gpt-5.5"),
        ];
        for (wire, base, model) in cases {
            assert_eq!(
                native_wire(&wire_cfg(wire, base, model)),
                None,
                "{wire:?} {base} {model}"
            );
        }
    }

    #[test]
    fn a_search_result_loads_the_tools_its_answer_named() {
        let deferred = vec![
            tool("mcp__gh__list_issues", "List issues."),
            tool("mcp__gh__get_issue", "Get an issue."),
            tool("bashlist", "List sessions."),
        ];
        let text = search_text(&deferred, "mcp__gh__get_issue,mcp__gh__list_issues,nope");
        assert_eq!(
            answered_names(&text),
            ["mcp__gh__get_issue", "mcp__gh__list_issues"]
        );
        let messages = vec![
            ChatMessage::user("Which issues are open?"),
            calling(&[("s1", TOOL_SEARCH_NAME, r#"{"query":"select:…"}"#)]),
            answered("s1", &text),
            calling(&[("s2", TOOL_SEARCH_NAME, r#"{"query":"nothing"}"#)]),
            answered("s2", "No deferred tool matches \"nothing\"."),
        ];
        let loads = native_loads(&messages, &deferred, true);
        assert_eq!(
            loads.get("s1"),
            Some(&Load::Search(vec![
                "mcp__gh__get_issue".to_string(),
                "mcp__gh__list_issues".to_string()
            ]))
        );
        // A search that loaded nothing is still a search's result: a wire
        // that pairs its own search items answers it as one.
        assert_eq!(loads.get("s2"), Some(&Load::Search(Vec::new())));
        assert_eq!(loads.len(), 2);
    }

    #[test]
    fn a_result_naming_a_follow_up_loads_it_the_first_time() {
        let deferred = vec![
            tool("bashsend", "Type."),
            tool("bashwait", "Wait."),
            tool("bashkill", "Kill."),
            tool("bashlist", "List."),
            tool("agentoutput", "Read."),
            tool(
                "mcp__gh__bashsend_alias",
                "An MCP tool is never a follow-up.",
            ),
        ];
        let running = "line 1\n[Still running as session 7: bashsend types into it, bashwait \
                       waits for more, bashkill stops it.]";
        let messages = vec![
            calling(&[("b1", "bash", r#"{"command":"npm run dev"}"#)]),
            answered("b1", running),
            calling(&[("b2", "bash", r#"{"command":"npm test"}"#)]),
            answered("b2", running),
            calling(&[("w1", "bashwait", r#"{"session_id":"7"}"#)]),
            answered("w1", "done; bashlist shows the rest"),
            calling(&[("a1", "agent", r#"{"prompt":"…"}"#)]),
            answered(
                "a1",
                "[Still running — agentoutput with `wait` waits for it.]",
            ),
        ];
        let loads = native_loads(&messages, &deferred, true);
        assert_eq!(
            loads.get("b1"),
            Some(&Load::FollowUps(vec![
                "bashsend".to_string(),
                "bashwait".to_string(),
                "bashkill".to_string()
            ]))
        );
        // Named again, loaded already: nothing new.
        assert_eq!(loads.get("b2"), None);
        // A follow-up's own result can point at a sibling.
        assert_eq!(
            loads.get("w1"),
            Some(&Load::FollowUps(vec!["bashlist".to_string()]))
        );
        assert_eq!(
            loads.get("a1"),
            Some(&Load::FollowUps(vec!["agentoutput".to_string()]))
        );
        // Without follow-ups, only searches load.
        assert!(native_loads(&messages, &deferred, false).is_empty());
    }

    #[test]
    fn a_follow_up_counts_only_as_a_whole_word_in_a_pointing_result() {
        let deferred = vec![tool("bashsend", "Type."), tool("bashwait", "Wait.")];
        let messages = vec![
            calling(&[("r1", "read", r#"{"path":"src/pty/report.rs"}"#)]),
            answered("r1", "bashsend types into it"),
            calling(&[("b1", "bash", r#"{"command":"grep"}"#)]),
            answered("b1", "bashsend_tool, xbashwait, bashwaiting"),
            calling(&[("b2", "bash", r#"{"command":"grep"}"#)]),
            answered("b2", "(bashwait)."),
        ];
        let loads = native_loads(&messages, &deferred, true);
        assert_eq!(loads.get("r1"), None);
        assert_eq!(loads.get("b1"), None);
        assert_eq!(
            loads.get("b2"),
            Some(&Load::FollowUps(vec!["bashwait".to_string()]))
        );
    }

    #[test]
    fn a_tool_no_longer_deferred_is_never_loaded() {
        let deferred = vec![tool("mcp__gh__get_issue", "Get.")];
        let text = search_text(
            &[
                tool("mcp__gh__get_issue", "Get."),
                tool("mcp__gone__x", "Gone."),
            ],
            "mcp__gone__x,mcp__gh__get_issue",
        );
        let messages = vec![
            calling(&[("s1", TOOL_SEARCH_NAME, "{}")]),
            answered("s1", &text),
            calling(&[("b1", "bash", "{}")]),
            answered("b1", "bashsend types into it"),
        ];
        let loads = native_loads(&messages, &deferred, true);
        assert_eq!(
            loads.get("s1"),
            Some(&Load::Search(vec!["mcp__gh__get_issue".to_string()]))
        );
        assert_eq!(loads.get("b1"), None);
    }

    #[test]
    fn the_bridge_stays_offered_while_the_conversation_holds_a_call_to_it() {
        let plain = vec![calling(&[("b1", "bash", "{}")]), answered("b1", "ok")];
        assert!(!holds_bridge_call(&plain));
        let bridged = vec![
            calling(&[(
                "t1",
                TOOL_CALL_NAME,
                r#"{"name":"bashlist","arguments":{}}"#,
            )]),
            answered("t1", "no sessions"),
        ];
        assert!(holds_bridge_call(&bridged));
    }

    #[test]
    fn a_refusal_names_a_tool_search_field() {
        for (status, body) in [
            (
                400,
                r#"{"error":{"message":"Tool reference 'x' not found in available tools"}}"#,
            ),
            (400, "tools.3.defer_loading: Extra inputs are not permitted"),
            (400, "At least one tool must have defer_loading=false."),
            (
                400,
                "messages.2.content.0.tool_result.content.1: unknown type tool_reference",
            ),
            (422, "Unsupported tool type: tool_search"),
            (400, "Unknown input item type: additional_tools"),
            (400, "function_call.namespace is not supported"),
        ] {
            assert!(is_native_refusal(status, body), "{status} {body}");
        }
        for (status, body) in [
            (400, "prompt is too long: 250000 tokens > 200000 maximum"),
            (401, "tool_reference: invalid x-api-key"),
            (429, "rate limited while loading defer_loading tools"),
            (500, "tool_search exploded"),
        ] {
            assert!(!is_native_refusal(status, body), "{status} {body}");
        }
    }

    #[test]
    fn a_refused_request_steps_down_once_per_refusal_and_never_up() {
        assert_eq!(
            NativeLevel::Full.after_refusal(true),
            NativeLevel::SearchOnly
        );
        assert_eq!(NativeLevel::Full.after_refusal(false), NativeLevel::Bridge);
        assert_eq!(
            NativeLevel::SearchOnly.after_refusal(true),
            NativeLevel::Bridge
        );
        assert_eq!(
            NativeLevel::SearchOnly.after_refusal(false),
            NativeLevel::Bridge
        );
        assert_eq!(NativeLevel::Bridge.after_refusal(true), NativeLevel::Bridge);
    }

    #[test]
    fn a_native_render_is_derived_for_a_level_with_something_deferred() {
        let deferred: std::sync::Arc<[Value]> =
            vec![tool("bashsend", "Type."), tool("bashwait", "Wait.")].into();
        let messages = vec![
            calling(&[("b1", "bash", "{}")]),
            answered("b1", "bashsend types into it"),
        ];
        let full = NativeRender::derive(&messages, &deferred, NativeLevel::Full)
            .expect("a full level renders natively");
        assert!(full.has_follow_ups());
        assert!(!full.offers_bridge);
        assert_eq!(full.spec("bashwait").and_then(spec_name), Some("bashwait"));
        assert_eq!(full.spec("bash"), None);

        let search_only = NativeRender::derive(&messages, &deferred, NativeLevel::SearchOnly)
            .expect("a search-only level renders natively");
        assert!(!search_only.has_follow_ups());
        assert!(NativeRender::derive(&messages, &deferred, NativeLevel::Bridge).is_none());
        assert!(NativeRender::derive(&messages, &[].into(), NativeLevel::Full).is_none());
    }
}
