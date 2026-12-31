//! Tool search's pure core (`docs/tools/tool-search.md`): the deferred tools'
//! catalog, the `toolsearch` query and its ranking, the reminder's listing,
//! the budgets that decide when tools defer, the `toolsearch` and `toolcall`
//! specs, and the `toolcall` unwrap; and for the wires that load a tool
//! themselves, which ones do, how far a refusal steps them down, and what a
//! request's results loaded. Nothing here reads a clock, a file or the
//! network; the backend hands it specs and gets back text and names.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::AtomicU8;
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};

use super::config::ModelConfig;
use super::tools::{ToolCallRequest, ToolOutcome, function_spec};
use super::{ChatMessage, WireApi, flatten_text};
use crate::json_text::JsonText;
use crate::mcp::{MCP_TOOL_PREFIX, parse_wire_name};

/// The search tool's wire name: one lowercase word, the task tools'
/// convention.
pub const TOOL_SEARCH_TOOL_NAME: &str = "toolsearch";

/// The search tool's cell name: CamelCase, lowercasing back to the wire
/// name, as the task tools' do.
pub const TOOL_SEARCH_TOOL_DISPLAY: &str = "ToolSearch";

/// The stable entry a generic wire calls a deferred tool through.
pub const TOOL_CALL_TOOL_NAME: &str = "toolcall";

/// The cell name of a `toolcall` that couldn't be unwrapped; one that was
/// wears the name of the call it wrapped.
pub const TOOL_CALL_TOOL_DISPLAY: &str = "ToolCall";

/// The group the deferred built-in tools are listed under.
pub const BUILTIN_GROUP: &str = "builtin";

/// How many tools a keyword search loads when the call doesn't say.
pub const DEFAULT_MAX_RESULTS: usize = 5;

/// The most a keyword search loads, whatever the call asks.
pub const MAX_RESULTS_CAP: usize = 20;

/// How many names a `select:` name no tool has is answered with.
const NEAREST_NAMES: usize = 3;

/// The listing's budget, in tokens, when 5% of the window is more.
const LISTING_BUDGET_CAP: usize = 4_000;

/// The MCP schemas' size, in tokens, past which they defer, when 5% of the
/// window is more.
const DEFER_THRESHOLD_CAP: usize = 10_000;

/// The share of the context window, in percent, that each budget is held to.
const WINDOW_SHARE_PERCENT: usize = 5;

/// The listing's opening sentences, which `/context` finds the section by
/// (`docs/context/context-usage.md`). Every request repeats the first, so
/// the last says a load outlives its turn (`docs/tools/tool-search.md`
/// *Loaded once*).
pub const LISTING_HEADER: &str = "The following tools are deferred: their schemas are not loaded. \
     Call toolsearch with \"select:<name>[,<name>…]\" or keywords to load one before calling it. \
     A loaded tool stays loaded in later turns.";

/// The sentence the listing adds when it names an MCP tool: how to read a
/// line [`line_prefix`] heads. It rules out the dot some models put between
/// the two ([`undotted`]).
const LISTING_MCP_NAMES: &str = "An MCP tool's full name is its line's prefix, then its name, \
     with no \".\" between: mcp__server__tool.";

/// What a `toolsearch` call with no query is answered with.
const SEARCH_NEEDS_QUERY: &str =
    "toolsearch needs a \"query\": \"select:<name>[,<name>…]\" or keywords.";

/// BM25's term-frequency saturation and length normalization, the usual
/// values.
const BM25_K1: f64 = 1.2;
const BM25_B: f64 = 0.75;

/// How much a query word counts in a tool's name, its server and its
/// description.
const NAME_WEIGHT: f64 = 3.0;
const SERVER_WEIGHT: f64 = 2.0;
const DESCRIPTION_WEIGHT: f64 = 1.0;

/// One deferred tool: its wire name, the group it is listed under (its MCP
/// server, or [`BUILTIN_GROUP`]), its name within that group, its
/// description, and the Chat Completions spec it would have been offered as,
/// whose text is enough for all the while nobody loads it.
#[derive(Debug, Clone, PartialEq)]
pub struct DeferredTool {
    pub name: String,
    pub group: String,
    pub short: String,
    pub description: String,
    pub spec: JsonText,
}

impl DeferredTool {
    /// The tool `spec` offers; `None` for one without a name.
    fn of(spec: JsonText) -> Option<Self> {
        #[derive(Deserialize)]
        struct Spec<'a> {
            #[serde(borrow)]
            function: Function<'a>,
        }
        #[derive(Deserialize)]
        struct Function<'a> {
            #[serde(borrow)]
            name: Cow<'a, str>,
            #[serde(borrow, default)]
            description: Cow<'a, str>,
        }
        let Spec { function } = serde_json::from_str(spec.as_str()).ok()?;
        let name = function.name.into_owned();
        if name.is_empty() {
            return None;
        }
        let description = function.description.into_owned();
        let (group, short) = match parse_wire_name(&name) {
            Some((server, tool)) => (server.to_string(), tool.to_string()),
            None => (BUILTIN_GROUP.to_string(), name.clone()),
        };
        Some(Self {
            name,
            group,
            short,
            description,
            spec,
        })
    }

    /// Its spec's `function` object as JSON.
    fn function(&self) -> &str {
        #[derive(Deserialize)]
        struct Spec<'a> {
            #[serde(borrow)]
            function: &'a RawValue,
        }
        serde_json::from_str::<Spec<'_>>(self.spec.as_str())
            .map_or("null", |spec| spec.function.get())
    }

    /// The MCP server the tool comes from; `None` for a built-in tool.
    fn server(&self) -> Option<&str> {
        parse_wire_name(&self.name).map(|(server, _)| server)
    }
}

/// The session's deferred tools, in name order.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    tools: Vec<DeferredTool>,
}

impl Catalog {
    /// The catalog of `specs`, each a Chat Completions tool spec. A spec
    /// without a name is skipped, and a repeated name is kept once.
    #[must_use]
    pub fn new(specs: impl IntoIterator<Item = impl Into<JsonText>>) -> Self {
        Self::default().with(specs)
    }

    /// This catalog with `specs` added, the built-in companions beside the
    /// MCP tools: still in name order, a name already here kept once.
    #[must_use]
    pub fn with(mut self, specs: impl IntoIterator<Item = impl Into<JsonText>>) -> Self {
        // Each goes to its place as it comes, mostly the end, since the
        // manager hands its own over in order. Sorting them all at once
        // would pull every instance of the large stable sort into the idle
        // layout (docs/performance/text-layout.md).
        for spec in specs {
            if let Some(tool) = DeferredTool::of(spec.into())
                && let Err(place) = self.position(&tool.name)
            {
                self.tools.insert(place, tool);
            }
        }
        self
    }

    /// Where the tool named `name` is, or the place it would take.
    fn position(&self, name: &str) -> Result<usize, usize> {
        self.tools
            .binary_search_by(|tool| tool.name.as_str().cmp(name))
    }

    /// Whether nothing is deferred.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    /// The error a call to a deferred MCP tool is answered with when it
    /// leaves out an argument the tool's schema requires: the names it left
    /// out, then the schema, so a model that called the tool without loading
    /// it repairs the call in one round. Arguments that don't parse as an
    /// object count as none given. `None` for a complete call, for a tool
    /// this catalog doesn't hold, and for a built-in tool, which its own
    /// executor checks: it reads every spelling the tool accepts
    /// (`shell_id` for `session_id`) and words its own error.
    #[must_use]
    pub fn missing_arguments(&self, call: &ToolCallRequest) -> Option<String> {
        let tool = self
            .get(&call.name)
            .filter(|tool| tool.server().is_some())?;
        let spec = tool.spec.value();
        let required = spec["function"]["parameters"]["required"].as_array()?;
        let given = serde_json::from_str::<Value>(&call.arguments).unwrap_or(Value::Null);
        let missing: Vec<&str> = required
            .iter()
            .filter_map(Value::as_str)
            .filter(|key| given.get(key).is_none())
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
            functions_block([tool])
        ))
    }

    /// The answer to a call naming a tool that is neither deferred nor
    /// among the request's tools (`offered`) while a deferred one is named
    /// like it — a misspelt `toolcall`, most often: the note a search gives
    /// a name it doesn't hold, so the next round loads or calls the right
    /// tool. `None` when nothing is deferred, for a name the catalog holds
    /// or the request carries, for the legacy `bash_session`, which the
    /// executor still runs for a model that remembers it, and for a name near
    /// no deferred one: such a call keeps its usual answer.
    #[must_use]
    pub fn unknown_tool(&self, name: &str, offered: impl Fn(&str) -> bool) -> Option<String> {
        if self.is_empty()
            || self.get(name).is_some()
            || offered(name)
            || name == super::tools::BASH_SESSION_TOOL_NAME
        {
            return None;
        }
        let nearest = self.nearest(name);
        (!nearest.is_empty()).then(|| unknown_note(name, &nearest))
    }

    /// Every deferred tool, in name order.
    #[must_use]
    pub fn tools(&self) -> &[DeferredTool] {
        &self.tools
    }

    /// The deferred tool named `name`, by its full wire name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&DeferredTool> {
        self.position(name).ok().map(|at| &self.tools[at])
    }

    /// Run a `toolsearch` query (`docs/tools/tool-search.md` *`toolsearch`*):
    /// `select:` loads the tools it names, whatever `max_results` says;
    /// anything else is keywords, ranked by BM25, where a `+word` keeps to the
    /// tools whose name carries it. A `max_results` of 0 means the default.
    #[must_use]
    pub fn search(&self, query: &str, max_results: usize) -> Search {
        let query = query.trim();
        if let Some(names) = strip_prefix_ignore_case(query, "select:") {
            return self.select(names);
        }
        let limit = match max_results {
            0 => DEFAULT_MAX_RESULTS,
            asked => asked.min(MAX_RESULTS_CAP),
        };
        let (required, keywords): (Vec<&str>, Vec<&str>) = query
            .split_whitespace()
            .partition(|word| word.starts_with('+'));
        let keywords = keywords.join(" ");
        let required: Vec<String> = required
            .iter()
            .map(|word| word[1..].to_lowercase())
            .filter(|word| !word.is_empty())
            .collect();
        let candidates: Vec<usize> = (0..self.tools.len())
            .filter(|&at| {
                let name = self.tools[at].name.to_lowercase();
                required.iter().all(|word| name.contains(word.as_str()))
            })
            .collect();
        let mut terms = words(&keywords);
        terms.sort();
        terms.dedup();
        let loaded = if terms.is_empty() {
            if required.is_empty() {
                return Search::default();
            }
            candidates
                .iter()
                .map(|&at| self.tools[at].name.clone())
                .collect()
        } else {
            self.ranked(&candidates, &terms, &keywords)
        };
        Search {
            loaded: loaded.into_iter().take(limit).collect(),
            ..Search::default()
        }
    }

    /// The `select:` form: each comma- or space-separated name, resolved in
    /// the order asked, once.
    fn select(&self, names: &str) -> Search {
        let mut search = Search::default();
        for asked in names
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|asked| !asked.is_empty())
        {
            let matches = self.resolve(asked);
            match matches.len() {
                0 => {
                    if !search.unknown.iter().any(|known| known == asked) {
                        search.unknown.push(asked.to_string());
                    }
                }
                1 => {
                    if !search.loaded.contains(&matches[0]) {
                        search.loaded.extend(matches);
                    }
                }
                _ => {
                    if !search.ambiguous.iter().any(|(known, _)| known == asked) {
                        search.ambiguous.push((asked.to_string(), matches));
                    }
                }
            }
        }
        search
    }

    /// The full names `asked` can mean, case and a namespace's dot
    /// ([`undotted`]) aside: the tool of that full name, else every tool of
    /// that short name.
    fn resolve(&self, asked: &str) -> Vec<String> {
        let asked = undotted(asked);
        if let Some(tool) = self
            .tools
            .iter()
            .find(|tool| tool.name.eq_ignore_ascii_case(&asked))
        {
            return vec![tool.name.clone()];
        }
        self.tools
            .iter()
            .filter(|tool| tool.short.eq_ignore_ascii_case(&asked))
            .map(|tool| tool.name.clone())
            .collect()
    }

    /// The names nearest `asked`, a name no tool has: the tools its words
    /// rank highest, at most [`NEAREST_NAMES`].
    fn nearest(&self, asked: &str) -> Vec<String> {
        let mut terms = words(asked);
        terms.sort();
        terms.dedup();
        if terms.is_empty() {
            return Vec::new();
        }
        let every: Vec<usize> = (0..self.tools.len()).collect();
        let mut nearest = self.ranked(&every, &terms, asked);
        nearest.truncate(NEAREST_NAMES);
        nearest
    }

    /// The `candidates` that match `terms`, best first: a tool named exactly
    /// `phrase` ahead of the rest, then by BM25 over the whole catalog, then
    /// by name.
    fn ranked(&self, candidates: &[usize], terms: &[String], phrase: &str) -> Vec<String> {
        let documents: Vec<Document> = self.tools.iter().map(Document::of).collect();
        let count = documents.len() as f64;
        let average = documents
            .iter()
            .map(|document| document.length)
            .sum::<f64>()
            / count;
        let average = if average > 0.0 { average } else { 1.0 };
        let weights: Vec<f64> = terms
            .iter()
            .map(|term| {
                let frequency = documents
                    .iter()
                    .filter(|document| document.counts.contains_key(term))
                    .count() as f64;
                (1.0 + (count - frequency + 0.5) / (frequency + 0.5)).ln()
            })
            .collect();
        let mut scored: Vec<(bool, f64, &str)> = candidates
            .iter()
            .filter_map(|&at| {
                let tool = &self.tools[at];
                let document = &documents[at];
                let norm = BM25_K1 * (1.0 - BM25_B + BM25_B * document.length / average);
                let score: f64 = terms
                    .iter()
                    .zip(&weights)
                    .filter_map(|(term, weight)| {
                        let found = document.counts.get(term)?;
                        Some(weight * found * (BM25_K1 + 1.0) / (found + norm))
                    })
                    .sum();
                let exact = tool.short.eq_ignore_ascii_case(phrase)
                    || tool.name.eq_ignore_ascii_case(phrase);
                (exact || score > 0.0).then_some((exact, score, tool.name.as_str()))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(b.2)));
        scored
            .into_iter()
            .map(|(_, _, name)| name.to_string())
            .collect()
    }
}

/// One tool as BM25 reads it: each word's weighted count across its name,
/// server and description, and the weighted word count.
struct Document {
    counts: HashMap<String, f64>,
    length: f64,
}

impl Document {
    fn of(tool: &DeferredTool) -> Self {
        let mut document = Self {
            counts: HashMap::new(),
            length: 0.0,
        };
        let fields = [
            (tool.short.as_str(), NAME_WEIGHT),
            (tool.server().unwrap_or_default(), SERVER_WEIGHT),
            (tool.description.as_str(), DESCRIPTION_WEIGHT),
        ];
        for (text, weight) in fields {
            for word in words(text) {
                *document.counts.entry(word).or_default() += weight;
                document.length += weight;
            }
        }
        document
    }
}

/// The words of `text` a search compares: lower-cased, split at anything
/// that is not a letter or digit and at a camelCase step, each without a
/// plural ending.
fn words(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut words = Vec::new();
    let mut word = String::new();
    for (at, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            push_word(&mut word, &mut words);
            continue;
        }
        let previous = at.checked_sub(1).map(|before| chars[before]);
        let next = chars.get(at + 1);
        let step = c.is_uppercase()
            && previous.is_some_and(|p| {
                p.is_lowercase()
                    || p.is_numeric()
                    || (p.is_uppercase() && next.is_some_and(|n| n.is_lowercase()))
            });
        if step {
            push_word(&mut word, &mut words);
        }
        word.extend(c.to_lowercase());
    }
    push_word(&mut word, &mut words);
    words
}

fn push_word(word: &mut String, words: &mut Vec<String>) {
    if !word.is_empty() {
        words.push(stem(word));
        word.clear();
    }
}

/// `word` without a plural ending, so `commit` finds `list_commits`.
fn stem(word: &str) -> String {
    let len = word.len();
    if len > 4 && word.ends_with("ies") {
        return format!("{}y", &word[..len - 3]);
    }
    if len > 4
        && ["ches", "shes", "sses", "xes"]
            .iter()
            .any(|end| word.ends_with(end))
    {
        return word[..len - 2].to_string();
    }
    if len > 3 && word.ends_with('s') && !["ss", "us", "is"].iter().any(|end| word.ends_with(end)) {
        return word[..len - 1].to_string();
    }
    word.to_string()
}

/// `text` after `prefix`, with the prefix's case ignored.
fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// `name` without the dot a model puts after a server's prefix when it takes
/// the prefix for a namespace: `mcp__github__.get_issue`. No tool's name holds
/// a `.` ([`normalize_name`](crate::mcp::normalize_name)), so nothing else
/// changes.
fn undotted(name: &str) -> String {
    name.replace("__.", "__")
}

/// What a `toolsearch` query found: the full names it loads, in order, those
/// the context holds already ([`LoadedTools`]), the names it didn't know, and
/// each short name more than one server has, with the full names to choose
/// from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Search {
    pub loaded: Vec<String>,
    pub held: Vec<String>,
    pub unknown: Vec<String>,
    pub ambiguous: Vec<(String, Vec<String>)>,
}

/// What heads a group's line in the [`listing`]: a server's tools carry
/// their names' own prefix, so the line spells each tool as a call does and
/// the model has one spelling to search for.
fn line_prefix(group: &str, server: bool) -> String {
    if server {
        format!("{MCP_TOOL_PREFIX}{group}__")
    } else {
        group.to_string()
    }
}

/// The reminder's section naming every deferred tool, kept within `budget`
/// tokens (`docs/tools/tool-search.md` *The listing*): the built-in tools
/// first, then each server in name order, under the prefix its tools' names
/// share. Over budget, the server with the most tools shrinks to its count
/// and a search hint, then the next, until the section fits; the built-in
/// tools stay named. Empty for an empty catalog.
#[must_use]
pub fn listing(catalog: &Catalog, budget: usize) -> String {
    if catalog.is_empty() {
        return String::new();
    }
    // Keyed on (is an MCP server, group): `false` sorts first, so the
    // built-in tools lead and the servers follow in name order.
    let mut groups: BTreeMap<(bool, &str), Vec<&str>> = BTreeMap::new();
    for tool in &catalog.tools {
        let server = tool.server().is_some();
        groups
            .entry((server, tool.group.as_str()))
            .or_default()
            .push(tool.short.as_str());
    }
    let mut header = LISTING_HEADER.to_string();
    if groups.keys().any(|&(server, _)| server) {
        header.push(' ');
        header.push_str(LISTING_MCP_NAMES);
    }
    let mut lines: Vec<String> = groups
        .iter()
        .map(|(&(server, group), names)| {
            format!("{}: {}", line_prefix(group, server), names.join(", "))
        })
        .collect();
    let render = |lines: &[String]| format!("{header}\n\n{}", lines.join("\n"));
    let mut largest: Vec<(usize, &str, usize)> = groups
        .iter()
        .enumerate()
        .filter_map(|(at, (&(server, group), names))| server.then_some((at, group, names.len())))
        .collect();
    largest.sort_by(|a, b| b.2.cmp(&a.2).then(a.1.cmp(b.1)));
    let mut text = render(&lines);
    for (at, group, count) in largest {
        if crate::tokens::estimate(&text) <= budget {
            break;
        }
        let hint = shrunk_line(group, count);
        if crate::tokens::estimate(&hint) < crate::tokens::estimate(&lines[at]) {
            lines[at] = hint;
            text = render(&lines);
        }
    }
    text
}

/// A server's line once the listing shrinks it: its tool count and the
/// search that lists them.
fn shrunk_line(server: &str, count: usize) -> String {
    format!(
        "{}: {count} {} — toolsearch \"+{server} …\"",
        line_prefix(server, true),
        tools_noun(count)
    )
}

fn tools_noun(count: usize) -> &'static str {
    if count == 1 { "tool" } else { "tools" }
}

/// One group's line in a rendered [`listing`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListedGroup<'a> {
    /// The server, or `builtin`.
    pub group: &'a str,
    /// How many tools the line names, or counts once shrunk.
    pub tools: usize,
    /// The line itself, which is what the group costs.
    pub line: &'a str,
}

/// The groups a rendered [`listing`] section names, in its order: the
/// inverse of [`listing`], for the `/context` page, which counts what the
/// reminder carries (`docs/context/context-usage.md`). Only a whole listing
/// reads: its own header, a blank line, then nothing but group lines, the
/// reminder's closing tag allowed last. Anything else — an MCP server's
/// instructions quoting the header, which the listing follows — reads as
/// no groups at all.
#[must_use]
pub fn listed_groups(section: &str) -> Vec<ListedGroup<'_>> {
    let Some((header, body)) = section.split_once("\n\n") else {
        return Vec::new();
    };
    let headed = header == LISTING_HEADER
        || header
            .strip_prefix(LISTING_HEADER)
            .and_then(|rest| rest.strip_prefix(' '))
            == Some(LISTING_MCP_NAMES);
    if !headed {
        return Vec::new();
    }
    let body = body
        .strip_suffix(crate::reminder::REMINDER_CLOSE)
        .map_or(body, |rest| rest.strip_suffix('\n').unwrap_or(rest));
    body.lines()
        .map(listed_group)
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

/// One line of a rendered [`listing`] read back: a group's names, or its
/// count once shrunk. Only what [`line_prefix`] writes heads one.
fn listed_group(line: &str) -> Option<ListedGroup<'_>> {
    let (head, names) = line.split_once(": ")?;
    let group = if head == BUILTIN_GROUP {
        head
    } else {
        head.strip_prefix(MCP_TOOL_PREFIX)?.strip_suffix("__")?
    };
    if group.is_empty() || group.contains(char::is_whitespace) || names.trim().is_empty() {
        return None;
    }
    let shrunk = names
        .split_once(' ')
        .and_then(|(count, _)| count.parse::<usize>().ok())
        .filter(|&count| line == shrunk_line(group, count));
    let tools = shrunk.unwrap_or_else(|| names.split(", ").count());
    Some(ListedGroup { group, tools, line })
}

/// The share of `window` that a budget is held to, capped at `cap`.
fn window_share(window: Option<usize>, cap: usize) -> usize {
    window.map_or(cap, |window| (window * WINDOW_SHARE_PERCENT / 100).min(cap))
}

/// The listing's budget in tokens: the smaller of 4,000 and 5% of the
/// context window, when the window is known.
#[must_use]
pub fn listing_budget(window: Option<usize>) -> usize {
    window_share(window, LISTING_BUDGET_CAP)
}

/// Whether MCP schemas of `schema_tokens` defer: past the smaller of 10,000
/// tokens and 5% of the context window.
#[must_use]
pub fn should_defer(schema_tokens: usize, window: Option<usize>) -> bool {
    schema_tokens > window_share(window, DEFER_THRESHOLD_CAP)
}

/// The variable that seeds the `/settings` **Tool search** row for one run,
/// never saved: `auto`, or a switch's on and off words.
pub const TOOL_SEARCH_ENV: &str = "ALTER_ZERO_TOOL_SEARCH";

/// The `/settings` **Tool search** row (`docs/tools/tool-search.md` *When
/// tools defer*): whether MCP schemas defer past the window's budget, always,
/// or never.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolSearchMode {
    /// Past the budget ([`should_defer`]).
    #[default]
    Auto,
    /// Every MCP tool, whatever the budget says.
    On,
    /// None: every schema rides every request.
    Off,
}

impl ToolSearchMode {
    /// Every mode, in the order the row cycles through them.
    pub const ALL: [Self; 3] = [Self::Auto, Self::On, Self::Off];

    /// The row's value text, and the word `settings.json` keeps.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::On => "on",
            Self::Off => "off",
        }
    }

    /// Whether this is the default, which `settings.json` leaves out.
    #[must_use]
    pub const fn is_auto(&self) -> bool {
        matches!(self, Self::Auto)
    }

    /// Whether a window `learned` after the tools were split against
    /// `known` changes the split: only `auto` reads the window, one
    /// `pinned` by `ALTER_ZERO_CONTEXT_WINDOW` doesn't move, and a window
    /// gone unknown keeps the split it had.
    #[must_use]
    pub fn splits_again(self, pinned: bool, known: Option<u64>, learned: Option<u64>) -> bool {
        self.is_auto() && !pinned && learned.is_some() && learned != known
    }

    /// The mode [`TOOL_SEARCH_ENV`] names: `auto`, else off for the words
    /// every `ALTER_ZERO_*` switch reads as off, and on for anything else.
    #[must_use]
    pub fn from_env_value(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Self::Auto,
            "0" | "false" | "no" | "off" => Self::Off,
            _ => Self::On,
        }
    }
}

/// The MCP specs a request offers, split (`docs/tools/tool-search.md` *When
/// tools defer*): under [`ToolSearchMode::Auto`], all of them loaded while
/// their schemas, counted as they are sent, fit the budget the window allows
/// ([`should_defer`]), and past it none, with the catalog `toolsearch` loads
/// them from; [`ToolSearchMode::On`] defers them all and
/// [`ToolSearchMode::Off`] none.
#[must_use]
pub fn defer_mcp(
    specs: Vec<JsonText>,
    window: Option<usize>,
    mode: ToolSearchMode,
) -> (Vec<Value>, Catalog) {
    let defer = match mode {
        ToolSearchMode::Off => false,
        ToolSearchMode::On => true,
        ToolSearchMode::Auto => {
            let tokens: usize = specs
                .iter()
                .map(|spec| crate::tokens::estimate(spec.as_str()))
                .sum();
            should_defer(tokens, window)
        }
    };
    if defer {
        (Vec::new(), Catalog::new(specs))
    } else {
        let loaded = specs.iter().map(JsonText::value).collect();
        (loaded, Catalog::default())
    }
}

/// The built-in specs a request leaves out on a wire that loads a tool
/// itself (`docs/tools/tool-search.md` *Built-in tools*): under `auto` or
/// `on` the companions leave `specs` for the second list, each loaded by the
/// result that makes it usable; `off` keeps them all. The caller asks only
/// for such a wire: elsewhere the companions stay loaded.
#[must_use]
pub fn defer_companions(specs: Vec<Value>, mode: ToolSearchMode) -> (Vec<Value>, Vec<Value>) {
    if mode == ToolSearchMode::Off {
        return (specs, Vec::new());
    }
    let (deferred, kept) = specs
        .into_iter()
        .partition(|spec| spec_name(spec).is_some_and(is_companion));
    (kept, deferred)
}

/// The deferred tools whose schemas one agent's context holds, so a search
/// for one of them doesn't load it again (`docs/tools/tool-search.md` *Loaded
/// once*): the `skill` tool's rule ([`LoadedSkills`]) for tools. Read off the
/// messages of the request each round of searches answered, so a compaction
/// or a rewind needs no word of its own; each search of the round adds what
/// it loads.
///
/// [`LoadedSkills`]: super::skill::LoadedSkills
#[derive(Debug, Default)]
pub struct LoadedTools {
    names: BTreeSet<String>,
}

impl LoadedTools {
    /// The tools of `catalog` that `messages` loaded: each one whose schema,
    /// as the catalog has it now, a `toolsearch` result in them carries. A
    /// tool its server changed since is not among them, so it loads anew.
    ///
    /// So does each companion a result in them named, which a native wire
    /// loads with that result ([`native_loads`]), or sends whole once a
    /// refusal stepped it down. No other result counts. `secrets` are the
    /// session's, whose values the recorded result holds masked.
    #[must_use]
    pub fn from_messages(
        catalog: &Catalog,
        messages: &[ChatMessage],
        secrets: Option<&crate::secrets::SecretRegistry>,
    ) -> Self {
        let mut names = BTreeSet::new();
        if catalog.is_empty() {
            return Self { names };
        }
        let mut searches: HashSet<&str> = HashSet::new();
        for message in messages {
            searches.extend(
                message
                    .tool_calls
                    .iter()
                    .filter(|call| call.function.name == TOOL_SEARCH_TOOL_NAME)
                    .map(|call| call.id.as_str()),
            );
            let answers_a_search = message.role == "tool"
                && message
                    .tool_call_id
                    .as_deref()
                    .is_some_and(|id| searches.contains(id));
            if !answers_a_search {
                continue;
            }
            let answer = flatten_text(&message.content);
            for name in answered_names(&answer) {
                let Some(tool) = catalog.get(&name) else {
                    continue;
                };
                let schema = function_line(tool);
                let masked = secrets.map(|secrets| secrets.redact(&schema));
                if answer
                    .lines()
                    .any(|line| line == schema || masked.as_deref() == Some(line))
                {
                    names.insert(name);
                }
            }
        }
        for load in native_loads(messages, catalog, true).into_values() {
            if let Load::Companions(companions) = load {
                names.extend(companions);
            }
        }
        Self { names }
    }

    /// `search` with the tools this context holds told apart from those it
    /// loads, which count as held from here on.
    fn admit(&mut self, search: Search) -> Search {
        let (held, loaded): (Vec<String>, Vec<String>) = search
            .loaded
            .into_iter()
            .partition(|name| self.names.contains(name));
        self.names.extend(loaded.iter().cloned());
        Search {
            loaded,
            held,
            ..search
        }
    }
}

/// A `toolsearch` call against `catalog` in a context that holds `held`
/// (`docs/tools/tool-search.md` *`toolsearch`*): the cell says how many tools
/// it loaded and the model reads [`result_text`], the schemas inline, those
/// already held left out. Nothing runs, so nothing asks: the `skill` tool's
/// rule. A `max_results` the model sent as a string is read too, and anything
/// else unreadable is the default.
#[must_use]
pub fn run_tool_search(
    catalog: &Catalog,
    held: &mut LoadedTools,
    call: &ToolCallRequest,
) -> ToolOutcome {
    let arguments: Value = serde_json::from_str(call.arguments.trim()).unwrap_or(Value::Null);
    let Some(query) = arguments
        .get("query")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|query| !query.is_empty())
    else {
        return ToolOutcome::error(SEARCH_NEEDS_QUERY);
    };
    let max_results = arguments
        .get("max_results")
        .and_then(|value| {
            value
                .as_u64()
                .or_else(|| value.as_str()?.trim().parse().ok())
        })
        .map_or(0, |asked| usize::try_from(asked).unwrap_or(usize::MAX));
    let search = held.admit(catalog.search(query, max_results));
    let (display, context) = result_text(catalog, &search);
    ToolOutcome::ok(display).with_context(context)
}

/// The `toolsearch` tool's Chat Completions spec.
#[must_use]
pub fn tool_search_spec() -> Value {
    function_spec(
        TOOL_SEARCH_TOOL_NAME,
        "Load deferred tools, which the system reminder lists by name, so they can be called.",
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "\"select:<name>[,<name>…]\" loads tools by name; anything else is keywords, and a \"+word\" keeps to tools whose name has it."
                },
                "max_results": {
                    "type": "integer",
                    "description": "The most tools keywords load (default 5)."
                }
            },
            "required": ["query"]
        }),
    )
}

/// The `toolcall` tool's Chat Completions spec.
#[must_use]
pub fn tool_call_spec() -> Value {
    function_spec(
        TOOL_CALL_TOOL_NAME,
        "Call a deferred tool that toolsearch loaded.",
        json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "The tool's full name."
                },
                "arguments": {
                    "type": "object",
                    "description": "The tool's arguments, matching its schema."
                }
            },
            "required": ["name", "arguments"]
        }),
    )
}

/// The call a `toolcall` names, under the wrapper's id, or why it can't be
/// made (`docs/tools/tool-search.md` *`toolcall`*). Arguments sent as a JSON
/// string are parsed; missing ones are an empty object. A dot after a
/// server's prefix is dropped, as a search drops it.
///
/// # Errors
///
/// The message the model reads when the wrapper names no tool, names one
/// only ever called directly (a tool-search tool, `agent`, a task tool), or
/// carries arguments that are not an object.
pub fn unwrap_tool_call(call: &ToolCallRequest) -> Result<ToolCallRequest, String> {
    let wrapper: Value = serde_json::from_str(&call.arguments).unwrap_or_default();
    let name = wrapper
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(undotted)
        .ok_or_else(|| {
            format!("{TOOL_CALL_TOOL_NAME} needs the deferred tool's full name in \"name\".")
        })?;
    // The two search tools, and the tools a round runs its own way (the
    // `agent` launches, the task tools), are only ever called directly.
    if name == TOOL_CALL_TOOL_NAME
        || name == TOOL_SEARCH_TOOL_NAME
        || name == super::tools::AGENT_TOOL_NAME
        || crate::tasks::is_task_tool(&name)
    {
        return Err(format!(
            "{name} can't be called through {TOOL_CALL_TOOL_NAME}; call it directly."
        ));
    }
    let not_an_object = || {
        format!(
            "{TOOL_CALL_TOOL_NAME}'s \"arguments\" must be a JSON object of {name}'s arguments."
        )
    };
    let arguments = match wrapper.get("arguments") {
        None | Some(Value::Null) => Value::Object(Map::new()),
        Some(Value::String(text)) if text.trim().is_empty() => Value::Object(Map::new()),
        Some(Value::String(text)) => serde_json::from_str::<Value>(text)
            .ok()
            .filter(Value::is_object)
            .ok_or_else(not_an_object)?,
        Some(object @ Value::Object(_)) => object.clone(),
        Some(_) => return Err(not_an_object()),
    };
    Ok(ToolCallRequest {
        id: call.id.clone(),
        name,
        arguments: arguments.to_string(),
    })
}

/// The `toolcall` arguments that call `name` with `arguments`, a JSON
/// object kept byte for byte: the form a wrapped call is sent back in, in
/// the turn and in every replay after it, so the cached prefix holds
/// (`docs/tools/tool-search.md` *Permissions, hooks and the record*).
#[must_use]
pub fn wrap_tool_call(name: &str, arguments: &str) -> String {
    format!(
        "{{\"name\":{},\"arguments\":{arguments}}}",
        Value::String(name.to_string())
    )
}

/// What opens and closes a search answer's schemas ([`functions_block`]).
const FUNCTIONS_OPEN: &str = "<functions>";
const FUNCTIONS_CLOSE: &str = "</functions>";

/// The schemas of `tools` as the generic wires carry them: one
/// `<function>` line each, a tool's Chat Completions `function` object as
/// JSON, inside `<functions>`.
fn functions_block<'a>(tools: impl IntoIterator<Item = &'a DeferredTool>) -> String {
    let mut block = String::from(FUNCTIONS_OPEN);
    for tool in tools {
        block.push('\n');
        block.push_str(&function_line(tool));
    }
    block.push('\n');
    block.push_str(FUNCTIONS_CLOSE);
    block
}

/// One tool's line of a [`functions_block`].
fn function_line(tool: &DeferredTool) -> String {
    format!("<function>{}</function>", tool.function())
}

/// What a search's answer says that its native load (`loaded`) doesn't, in
/// the words of a wire that loads tools itself (*Per wire*): the tools it
/// named that the load leaves out — companions, which one step down ride
/// every request whole — to be called directly, then its notes on the
/// names it couldn't resolve; all of it when it loaded nothing. Never the
/// bridge's schemas, nor its advice to call through `toolcall`, a tool such
/// a request doesn't offer. None when the load says everything.
#[must_use]
pub fn native_answer<'a>(answer: Cow<'a, str>, loaded: &[String]) -> Option<Cow<'a, str>> {
    match answer {
        Cow::Borrowed(answer) => native_answer_of(answer, loaded),
        Cow::Owned(answer) => {
            native_answer_of(&answer, loaded).map(|text| Cow::Owned(text.into_owned()))
        }
    }
}

/// [`native_answer`] over a borrowed answer.
fn native_answer_of<'a>(answer: &'a str, loaded: &[String]) -> Option<Cow<'a, str>> {
    let named = answered_names(answer);
    if named.is_empty() {
        let whole = answer.trim();
        return (!whole.is_empty()).then_some(Cow::Borrowed(whole));
    }
    let notes = answer
        .find(FUNCTIONS_CLOSE)
        .map(|at| answer[at + FUNCTIONS_CLOSE.len()..].trim())
        .filter(|notes| !notes.is_empty());
    let direct: Vec<&str> = named
        .iter()
        .map(String::as_str)
        .filter(|name| !loaded.iter().any(|known| known == name))
        .collect();
    if direct.is_empty() {
        return notes.map(Cow::Borrowed);
    }
    let mut text = direct_line(&direct);
    if let Some(notes) = notes {
        text.push('\n');
        text.push_str(notes);
    }
    Some(Cow::Owned(text))
}

/// The line saying `names` loaded, for a wire whose request calls them by
/// their own names.
fn direct_line(names: &[&str]) -> String {
    let count = names.len();
    let pronoun = if count == 1 { "it" } else { "them" };
    format!(
        "Loaded {count} {}: {}. Call {pronoun} directly.",
        tools_noun(count),
        names.join(", ")
    )
}

/// A `toolsearch` result: the cell's one line, which counts the tools and
/// never names them, and the text the model reads, which carries each loaded
/// tool's schema — the generic wires' form, from which a native wire derives
/// its own ([`native_answer`]). What follows the schemas is said on every
/// wire that can say it: that the load lasts, the tools the context held
/// already, then the names the search couldn't resolve.
#[must_use]
pub fn result_text(catalog: &Catalog, search: &Search) -> (String, String) {
    let (count, held) = (search.loaded.len(), search.held.len());
    let display = match (count, held) {
        (0, 0) => "No matching tools".to_string(),
        (0, _) => format!("{held} {} already loaded", tools_noun(held)),
        (_, 0) => format!("Loaded {count} {}", tools_noun(count)),
        _ => format!(
            "Loaded {count} {} · {held} already loaded",
            tools_noun(count)
        ),
    };
    let mut parts = Vec::new();
    if count > 0 {
        parts.push(call_line(count));
        parts.push(functions_block(
            search.loaded.iter().filter_map(|name| catalog.get(name)),
        ));
        parts.push(loaded_line(count));
    }
    if held > 0 {
        parts.push(held_line(&search.held));
    }
    if parts.is_empty() {
        let hint = if search.unknown.is_empty() && search.ambiguous.is_empty() {
            " The deferred tools are listed by name in the system reminder."
        } else {
            ""
        };
        parts.push(format!("No tool loaded.{hint}"));
    }
    for (asked, names) in &search.ambiguous {
        parts.push(format!(
            "\"{asked}\" names more than one tool: {}. Select one by its full name.",
            names.join(", ")
        ));
    }
    for asked in &search.unknown {
        parts.push(unknown_note(asked, &catalog.nearest(asked)));
    }
    (display, parts.join("\n"))
}

/// What opens an answer that loads `count` tools: how a generic wire calls
/// them.
fn call_line(count: usize) -> String {
    if count == 1 {
        format!(
            "Loaded 1 tool. Call it through {TOOL_CALL_TOOL_NAME}, with its full name \
             and arguments that match its schema."
        )
    } else {
        format!(
            "Loaded {count} tools. Call them through {TOOL_CALL_TOOL_NAME}, with their \
             full names and arguments that match their schemas."
        )
    }
}

/// What closes the schemas of `count` loaded tools: that they stay, the
/// `skill` tool's closing line ([`loaded_skill_result`]) for tools
/// (*Loaded once*). It names no wire's way to call one, so a native wire
/// forwards it as it is.
///
/// [`loaded_skill_result`]: crate::skills::loaded_skill_result
fn loaded_line(count: usize) -> String {
    if count == 1 {
        "This tool is now loaded and stays in context. Call it whenever you need it, in later \
         turns too; do not load it again."
            .to_string()
    } else {
        "These tools are now loaded and stay in context. Call them whenever you need them, in \
         later turns too; do not load them again."
            .to_string()
    }
}

/// What a search for tools the context holds reads: their names, and to call
/// them, in no wire's words, as [`loaded_line`] is.
fn held_line(names: &[String]) -> String {
    let (are, them) = if names.len() == 1 {
        ("is", "it")
    } else {
        ("are", "them")
    };
    format!(
        "{} {are} already loaded. Call {them}; do not load {them} again.",
        names.join(", ")
    )
}

/// What a search, or a call, reads for a name no deferred tool has: the
/// miss, then the deferred names nearest it, if any.
fn unknown_note(asked: &str, nearest: &[String]) -> String {
    let mut note = format!("No deferred tool is named \"{asked}\".");
    if !nearest.is_empty() {
        note.push_str(&format!(" Nearest names: {}.", nearest.join(", ")));
    }
    note
}

// ---------------------------------------------------------------------------
// Native loading (`docs/tools/tool-search.md` *Per wire*)
// ---------------------------------------------------------------------------

/// The namespace a native Responses request declares every loaded tool in:
/// the backend's default, the one a call without a namespace belongs to.
pub const LOADED_NAMESPACE: &str = "functions";

/// The host a native Messages request goes to.
const MESSAGES_HOST: &str = "api.anthropic.com";
/// The hosts a native Responses request goes to: the ChatGPT backend, and
/// OpenAI's own API under a provider configured for this wire.
const RESPONSES_HOSTS: [&str; 2] = ["chatgpt.com", "api.openai.com"];
/// The oldest Opus, Sonnet or Haiku the Messages API serves tool search on.
const MESSAGES_FLOOR: (u32, u32) = (4, 5);
/// The oldest GPT the Responses API serves a client-run tool search on.
const RESPONSES_FLOOR: (u32, u32) = (5, 4);
/// What a refusal names, per wire: the fields and types its native request
/// sends that the plain one doesn't, as an error spells them. Messages also
/// names references by what they expand to, where it refuses one that shares
/// a tool result with other content: "Tool definitions/code execution
/// functions cannot be mixed with other content".
const MESSAGES_REFUSALS: [&str; 4] = [
    "defer_loading",
    "tool_reference",
    "tool reference",
    "tool definitions/code execution functions",
];
const RESPONSES_REFUSALS: [&str; 6] = [
    "defer_loading",
    "tool_search",
    "tool_search_call",
    "tool_search_output",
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
    /// The Responses API: the wire's own `tool_search` tool, run here, and
    /// answered with a `tool_search_output`.
    Responses,
}

impl NativeWire {
    /// The level a model on this wire starts at, before any refusal. The
    /// Messages API refuses a tool result that mixes text with
    /// `tool_reference` blocks, which is what a parent's result loading its
    /// companions would send, so there the companions ride every request
    /// whole from the start (`docs/tools/tool-search.md` *Answered*).
    /// Responses loads them in an item of their own.
    #[must_use]
    pub const fn first_level(self) -> NativeLevel {
        match self {
            Self::Messages => NativeLevel::SearchOnly,
            Self::Responses => NativeLevel::Full,
        }
    }
}

/// The wire a model's requests load deferred tools on natively, decided from
/// its config alone, or `None` for the generic way.
#[must_use]
pub fn native_wire(cfg: &ModelConfig) -> Option<NativeWire> {
    let base = Some(cfg.api_base.trim())
        .filter(|base| !base.is_empty())
        .unwrap_or(super::openai::DEFAULT_API_BASE);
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
/// `claude-{opus|sonnet|haiku}-X[-Y]` at or past [`MESSAGES_FLOOR`] (a date
/// where the minor would be is read as `.0`), or any Fable or Mythos.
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
    /// Searches and the companions load natively.
    #[default]
    Full,
    /// Searches load natively; the companions ride every request.
    SearchOnly,
    /// The generic way: schemas as text, calls through `toolcall`.
    Generic,
}

impl NativeLevel {
    /// The level a refused request is sent again at: without the
    /// companions' loads when it carried any, else the generic way.
    #[must_use]
    pub const fn after_refusal(self, loaded_companions: bool) -> Self {
        match self {
            Self::Full if loaded_companions => Self::SearchOnly,
            _ => Self::Generic,
        }
    }
}

/// A level as the byte a client's clones share, ordered by how far down it
/// is, so a refusal steps the shared level down with `fetch_max`.
impl From<NativeLevel> for u8 {
    fn from(level: NativeLevel) -> Self {
        match level {
            NativeLevel::Full => 0,
            NativeLevel::SearchOnly => 1,
            NativeLevel::Generic => 2,
        }
    }
}

impl From<u8> for NativeLevel {
    fn from(bits: u8) -> Self {
        match bits {
            0 => Self::Full,
            1 => Self::SearchOnly,
            _ => Self::Generic,
        }
    }
}

/// How far refusals have stepped native loading, per provider and model,
/// for one session: every build of its backend binds the same set, so a
/// refusal is paid once a session, not once a build — and a model switched
/// back to keeps the step it was refused at (*When a wire refuses*).
#[derive(Debug, Clone, Default)]
pub struct NativeLevels(Arc<Mutex<HashMap<String, Arc<AtomicU8>>>>);

impl NativeLevels {
    /// The level the provider and model `cfg` names share — the wire, the
    /// base and the model are what a refusal was about — starting at its
    /// wire's [`first_level`](NativeWire::first_level).
    pub(crate) fn level_for(&self, cfg: &ModelConfig) -> Arc<AtomicU8> {
        let key = format!("{:?}\n{}\n{}", cfg.wire_api, cfg.api_base, cfg.model);
        let first = native_wire(cfg).map_or_else(NativeLevel::default, NativeWire::first_level);
        let mut levels = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(
            levels
                .entry(key)
                .or_insert_with(|| Arc::new(AtomicU8::new(first.into()))),
        )
    }
}

/// Whether a provider's answer refuses one of the fields `wire`'s native
/// request sends: a 400 or 422 whose error names one as a word of its own —
/// never inside a longer name, such as an MCP tool's. Any other failure is
/// not native loading's to answer.
#[must_use]
pub fn is_native_refusal(wire: NativeWire, status: u16, body: &str) -> bool {
    if !matches!(status, 400 | 422) {
        return false;
    }
    let fields: &[&str] = match wire {
        NativeWire::Messages => &MESSAGES_REFUSALS,
        NativeWire::Responses => &RESPONSES_REFUSALS,
    };
    error_words(body).iter().any(|words| {
        let words = words.to_ascii_lowercase();
        fields.iter().any(|field| names_word(&words, field))
    })
}

/// What an error body says of itself: the message and the parameter it
/// blames, where it is a provider's JSON error, so a request a gateway
/// echoes beside it is never read; else the whole body, a plain-text error.
pub(super) fn error_words(body: &str) -> Vec<String> {
    #[derive(Deserialize)]
    struct Body {
        error: Option<Error>,
        message: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Error {
        Said(String),
        Fields {
            message: Option<String>,
            param: Option<String>,
        },
    }
    let Ok(parsed) = serde_json::from_str::<Body>(body) else {
        return vec![body.to_string()];
    };
    let words: Vec<String> = match parsed.error {
        Some(Error::Said(message)) => vec![message],
        Some(Error::Fields { message, param }) => message.into_iter().chain(param).collect(),
        None => Vec::new(),
    }
    .into_iter()
    .chain(parsed.message)
    .collect();
    if words.is_empty() {
        vec![body.to_string()]
    } else {
        words
    }
}

/// What one tool result loads on a native wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Load {
    /// A `toolsearch` result: the tools its answer named, none when it
    /// found none.
    Search(Vec<String>),
    /// A result that names companions: those not loaded before it.
    Companions(Vec<String>),
}

/// The tools a `toolsearch` answer loaded: the names of its `<function>`
/// lines, in order.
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
/// one pass front to back: every `toolsearch` result, and with
/// `companions_defer` a pointing result's companions the first time it
/// makes them usable (`family_named`). Without it a companion never loads:
/// one step down it rides every request whole (*When a wire refuses*). Only
/// tools in `catalog` load, so a tool no longer deferred never does. Derived
/// from the conversation each time a request is rendered, so compaction, a
/// backtrack and a resume need nothing kept beside the record.
#[must_use]
pub fn native_loads(
    messages: &[ChatMessage],
    catalog: &Catalog,
    companions_defer: bool,
) -> HashMap<String, Load> {
    let companions: Vec<&str> = catalog
        .tools()
        .iter()
        .map(|tool| tool.name.as_str())
        .filter(|name| is_companion(name))
        .collect();
    let mut called: HashMap<&str, Cow<'_, str>> = HashMap::new();
    let mut loaded: HashSet<&str> = HashSet::new();
    let mut loads = HashMap::new();
    for message in messages {
        for call in &message.tool_calls {
            called.insert(&call.id, called_tool(call));
        }
        let (Some(id), "tool") = (message.tool_call_id.as_deref(), message.role.as_str()) else {
            continue;
        };
        let Some(tool) = called.get(id).map(Cow::as_ref) else {
            continue;
        };
        let text = flatten_text(&message.content);
        if tool == TOOL_SEARCH_TOOL_NAME {
            let names: Vec<String> = answered_names(&text)
                .into_iter()
                .filter(|name| catalog.get(name).is_some())
                .filter(|name| companions_defer || !is_companion(name))
                .collect();
            for name in &names {
                if let Some(known) = catalog.get(name) {
                    loaded.insert(known.name.as_str());
                }
            }
            loads.insert(id.to_string(), Load::Search(names));
        } else if companions_defer && points_at_companions(tool) {
            let named: Vec<&str> = companions
                .iter()
                .copied()
                .filter(|name| !loaded.contains(name) && family_named(tool, &text, name))
                .collect();
            if !named.is_empty() {
                loaded.extend(named.iter().copied());
                loads.insert(
                    id.to_string(),
                    Load::Companions(named.into_iter().map(str::to_string).collect()),
                );
            }
        }
    }
    loads
}

/// The tool a call runs: the one a `toolcall` wraps — what a conversation
/// the bridge started replays — else its own, as for a wrapper the loop
/// refused ([`unwrap_tool_call`]), which ran nothing.
fn called_tool(call: &super::ToolCallSpec) -> Cow<'_, str> {
    let own = Cow::Borrowed(call.function.name.as_str());
    if call.function.name != TOOL_CALL_TOOL_NAME {
        return own;
    }
    let wrapper = ToolCallRequest {
        id: String::new(),
        name: call.function.name.clone(),
        arguments: call.function.arguments.to_string(),
    };
    unwrap_tool_call(&wrapper).map_or(own, |inner| Cow::Owned(inner.name))
}

/// The task tools a task's existence makes usable, which no result names.
const TASK_FAMILY: &[&str] = &[crate::tasks::TASK_GET_TOOL, crate::tasks::TASK_LIST_TOOL];

/// What looks after a call a server keeps as a task
/// (`docs/extensions/mcp-tasks.md`).
const MCP_TASK_FAMILY: &[&str] = &[super::mcp::TASK_OUTPUT_TOOL, super::mcp::TASK_KILL_TOOL];

/// The companions, by family: what makes one usable makes its siblings
/// usable too — a session to type into is one to wait on, stop and list —
/// so they load together (*Built-in tools*).
const FAMILIES: [&[&str]; 6] = [
    &[
        super::tools::BASH_SEND_TOOL,
        super::tools::BASH_WAIT_TOOL,
        super::tools::BASH_KILL_TOOL,
        super::tools::BASH_LIST_TOOL,
    ],
    &[
        super::tools::POWERSHELL_WAIT_TOOL,
        super::tools::POWERSHELL_KILL_TOOL,
        super::tools::POWERSHELL_LIST_TOOL,
    ],
    &[
        super::tools::AGENT_SEND_TOOL,
        super::tools::AGENT_OUTPUT_TOOL,
        super::tools::AGENT_KILL_TOOL,
        super::tools::AGENT_LIST_TOOL,
    ],
    TASK_FAMILY,
    MCP_TASK_FAMILY,
    &[super::imagegen::IMAGEGEN_TOOL_NAME],
];

/// Whether the result `text` of a call to `parent` makes `companion`
/// usable: it names a member of the companion's family as a whole word,
/// or `parent` is a task tool and `companion` a task tool too, a task
/// existing once either answers. A server's own tool leaves nothing behind
/// but a task of the server's.
fn family_named(parent: &str, text: &str, companion: &str) -> bool {
    let task_parent = matches!(
        parent,
        crate::tasks::TASK_CREATE_TOOL | crate::tasks::TASK_UPDATE_TOOL
    );
    FAMILIES
        .iter()
        .find(|family| family.contains(&companion))
        .filter(|family| **family == MCP_TASK_FAMILY || !crate::mcp::is_mcp_tool(parent))
        .is_some_and(|family| {
            family.iter().any(|member| names_word(text, member))
                || (task_parent && *family == TASK_FAMILY)
        })
}

/// Whether a tool's result can name a companion: a shell, `agent`, `skill`,
/// a server's tool, the task tools that make or change a task, and the
/// companions themselves.
fn points_at_companions(name: &str) -> bool {
    use super::tools::{AGENT_TOOL_NAME, is_shell_tool};
    is_shell_tool(name)
        || is_companion(name)
        || crate::mcp::is_mcp_tool(name)
        || matches!(
            name,
            AGENT_TOOL_NAME
                | crate::skills::SKILL_TOOL_NAME
                | crate::tasks::TASK_CREATE_TOOL
                | crate::tasks::TASK_UPDATE_TOOL
        )
}

/// Whether `text` names `word` as a whole word: no letter, digit, `_` or
/// `-` against either end, the characters of a tool's name.
fn names_word(text: &str, word: &str) -> bool {
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    text.match_indices(word).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        !before.is_some_and(is_word) && !after.is_some_and(is_word)
    })
}

/// Whether the conversation holds a call to `toolcall`, one made on a
/// generic wire before a switch to a native one: its replay needs the tool
/// to stay offered.
#[must_use]
pub fn holds_tool_call(messages: &[ChatMessage]) -> bool {
    messages
        .iter()
        .flat_map(|message| &message.tool_calls)
        .any(|call| call.function.name == TOOL_CALL_TOOL_NAME)
}

/// The calls a conversation made through `toolcall`, sent as the calls
/// they wrap: for a request that no longer offers `toolcall` — tool search
/// turned off, or nothing left to defer — so the conversation names only
/// tools a model could call. A wrapper its round refused stays as it was.
pub fn unwrap_held_calls(messages: &mut [ChatMessage]) {
    for call in messages
        .iter_mut()
        .flat_map(|message| message.tool_calls.iter_mut())
        .filter(|call| call.function.name == TOOL_CALL_TOOL_NAME)
    {
        let wrapper = ToolCallRequest {
            id: call.id.clone(),
            name: TOOL_CALL_TOOL_NAME.to_string(),
            arguments: call.function.arguments.to_string(),
        };
        if let Ok(inner) = unwrap_tool_call(&wrapper) {
            call.function.name = inner.name;
            call.function.arguments = inner.arguments.into();
        }
    }
}

/// What a native request renders with.
#[derive(Debug, Clone)]
pub struct NativeRender {
    /// The deferred tools.
    pub catalog: Arc<Catalog>,
    /// What each tool result loads, by the call id it answers.
    pub loads: HashMap<String, Load>,
    /// `toolcall` stays in the tools: the conversation holds a call to it.
    pub offers_tool_call: bool,
    /// The companions defer and load natively: at `Full` only. One step
    /// down they ride every request whole (*When a wire refuses*).
    pub companions_defer: bool,
}

impl NativeRender {
    /// The render a request at `level` gets.
    /// `None`, the generic way, when the level is the generic one or
    /// nothing is deferred.
    #[must_use]
    pub fn derive(
        messages: &[ChatMessage],
        catalog: &Arc<Catalog>,
        level: NativeLevel,
    ) -> Option<Self> {
        if catalog.is_empty() || level == NativeLevel::Generic {
            return None;
        }
        let companions_defer = level == NativeLevel::Full;
        Some(Self {
            catalog: Arc::clone(catalog),
            loads: native_loads(messages, catalog, companions_defer),
            offers_tool_call: holds_tool_call(messages),
            companions_defer,
        })
    }

    /// Whether any result loads companions, which a refusal steps down past
    /// first.
    #[must_use]
    pub fn loads_companions(&self) -> bool {
        self.loads
            .values()
            .any(|load| matches!(load, Load::Companions(_)))
    }

    /// The tools this request defers: the catalog's, less the companions
    /// one step down, which ride every request whole.
    pub fn deferred(&self) -> impl Iterator<Item = &DeferredTool> {
        self.catalog
            .tools()
            .iter()
            .filter(|tool| self.defers(&tool.name))
    }

    /// The deferred tool named `name`, whole; `None` for a tool this request
    /// sends whole.
    #[must_use]
    pub fn spec(&self, name: &str) -> Option<&JsonText> {
        self.catalog
            .get(name)
            .filter(|tool| self.defers(&tool.name))
            .map(|tool| &tool.spec)
    }

    /// Whether this request defers the catalog's tool `name`.
    fn defers(&self, name: &str) -> bool {
        self.companions_defer || !is_companion(name)
    }

    /// What the result answering `call_id` loads.
    #[must_use]
    pub fn load(&self, call_id: &str) -> Option<&Load> {
        self.loads.get(call_id)
    }

    /// Whether a tool spec stays in a native request's tools: every loaded
    /// one but `toolcall`, unless the conversation holds a call to it.
    #[must_use]
    pub fn offers(&self, spec: &Value) -> bool {
        self.offers_tool_call || spec_name(spec) != Some(TOOL_CALL_TOOL_NAME)
    }
}

/// Whether a built-in tool is a companion: usable only once a parent's
/// result has made something for it to act on, so on a native wire it
/// defers, loaded by the result that names it (*Built-in tools*).
#[must_use]
pub fn is_companion(name: &str) -> bool {
    FAMILIES.iter().any(|family| family.contains(&name))
}

/// A function spec's name (`{"type":"function","function":{"name":…}}`).
#[must_use]
pub fn spec_name(spec: &Value) -> Option<&str> {
    spec.pointer("/function/name").and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn spec(name: &str, description: &str) -> Value {
        crate::llm::tools::function_spec(
            name,
            description,
            json!({"type": "object", "properties": {"id": {"type": "string"}}}),
        )
    }

    fn catalog() -> Catalog {
        Catalog::new(specs())
    }

    fn specs() -> Vec<Value> {
        vec![
            spec(
                "mcp__github__create_issue",
                "Create a new issue in a GitHub repository.",
            ),
            spec("mcp__github__get_issue", "Get the details of one issue."),
            spec(
                "mcp__github__create_pull_request",
                "Open a new pull request in a GitHub repository.",
            ),
            spec("mcp__github__list_commits", "List the commits of a branch."),
            spec("mcp__linear__create_issue", "Create an issue in a team."),
            spec(
                "mcp__linear__list_projects",
                "List the projects of a workspace.",
            ),
            spec("bashsend", "Type into a running session."),
        ]
    }

    fn call(arguments: &str) -> ToolCallRequest {
        ToolCallRequest {
            id: "call_7".to_string(),
            name: TOOL_CALL_TOOL_NAME.to_string(),
            arguments: arguments.to_string(),
        }
    }

    #[test]
    fn a_catalog_files_each_tool_under_its_server_or_the_builtins() {
        let catalog = catalog();
        let issue = catalog.get("mcp__github__create_issue").expect("listed");
        assert_eq!(issue.group, "github");
        assert_eq!(issue.short, "create_issue");
        assert_eq!(
            issue.description,
            "Create a new issue in a GitHub repository."
        );
        let send = catalog.get("bashsend").expect("listed");
        assert_eq!(send.group, BUILTIN_GROUP);
        assert_eq!(send.short, "bashsend");
        assert!(catalog.get("mcp__github__delete_repo").is_none());
    }

    #[test]
    fn a_catalog_skips_a_spec_without_a_name() {
        let catalog = Catalog::new([json!({"type": "function", "function": {}})]);
        assert!(catalog.is_empty());
    }

    /// Whatever order the specs come in, and however often one of them.
    #[test]
    fn a_catalog_is_in_name_order_and_keeps_the_first_of_a_name() {
        let kept = |catalog: &Catalog| -> Vec<String> {
            let tools = catalog.tools().iter();
            tools
                .map(|tool| format!("{} {}", tool.name, tool.description))
                .collect()
        };
        let catalog = Catalog::new([spec("c", "1"), spec("a", "2"), spec("c", "3")]);
        assert_eq!(kept(&catalog), ["a 2", "c 1"]);
        let more = catalog.with([spec("b", "4"), spec("a", "5"), spec("d", "6")]);
        assert_eq!(kept(&more), ["a 2", "b 4", "c 1", "d 6"]);
        assert_eq!(
            more.get("b").map(|tool| tool.description.as_str()),
            Some("4")
        );
        assert!(more.get("e").is_none());
    }

    #[test]
    fn select_loads_exactly_the_named_tools_in_the_order_asked() {
        let search = catalog().search("select:mcp__github__get_issue,mcp__github__create_issue", 5);
        assert_eq!(
            search.loaded,
            ["mcp__github__get_issue", "mcp__github__create_issue"]
        );
        assert!(search.unknown.is_empty() && search.ambiguous.is_empty());
    }

    #[test]
    fn select_ignores_max_results() {
        let search = catalog().search("select:mcp__github__get_issue,bashsend", 1);
        assert_eq!(search.loaded, ["mcp__github__get_issue", "bashsend"]);
    }

    #[test]
    fn select_resolves_a_short_name_only_one_server_has() {
        let search = catalog().search("select:create_pull_request", 5);
        assert_eq!(search.loaded, ["mcp__github__create_pull_request"]);
    }

    #[test]
    fn select_names_back_a_short_name_two_servers_share() {
        let search = catalog().search("select:create_issue", 5);
        assert!(search.loaded.is_empty());
        assert_eq!(
            search.ambiguous,
            [(
                "create_issue".to_string(),
                vec![
                    "mcp__github__create_issue".to_string(),
                    "mcp__linear__create_issue".to_string()
                ]
            )]
        );
    }

    #[test]
    fn select_names_back_what_it_does_not_know() {
        let search = catalog().search("select:delete_repo,bashsend", 5);
        assert_eq!(search.loaded, ["bashsend"]);
        assert_eq!(search.unknown, ["delete_repo"]);
    }

    #[test]
    fn select_tolerates_case_and_spaces_and_drops_repeats() {
        let search = catalog().search(
            "SELECT: mcp__github__get_issue , MCP__GITHUB__GET_ISSUE,, get_issue",
            5,
        );
        assert_eq!(search.loaded, ["mcp__github__get_issue"]);
        assert!(search.unknown.is_empty());
    }

    /// A GPT model takes the prefix that heads a server's line for a
    /// namespace and writes one's dot after it
    /// (docs/tools/tool-search.md *The listing*).
    #[test]
    fn select_loads_a_tool_named_with_a_dot_after_its_servers_prefix() {
        let search = catalog().search(
            "select:mcp__github__.get_issue,mcp__linear__.create_issue",
            5,
        );
        assert_eq!(
            search.loaded,
            ["mcp__github__get_issue", "mcp__linear__create_issue"]
        );
        assert!(search.unknown.is_empty(), "{:?}", search.unknown);
        // The dot forgives nothing else: a name no tool has stays unknown,
        // as it was asked.
        let search = catalog().search("select:mcp__github__.delete_repo", 5);
        assert!(search.loaded.is_empty());
        assert_eq!(search.unknown, ["mcp__github__.delete_repo"]);
    }

    #[test]
    fn keywords_rank_a_name_match_above_a_description_match() {
        let search = catalog().search("pull request", 5);
        assert_eq!(search.loaded[0], "mcp__github__create_pull_request");
    }

    #[test]
    fn keywords_weigh_the_server_name() {
        let search = catalog().search("linear issue", 5);
        assert_eq!(search.loaded[0], "mcp__linear__create_issue");
    }

    #[test]
    fn keywords_match_plural_and_camel_case_forms() {
        assert_eq!(
            catalog().search("commit", 5).loaded,
            ["mcp__github__list_commits"]
        );
        assert_eq!(
            catalog().search("createPullRequests", 5).loaded[0],
            "mcp__github__create_pull_request"
        );
    }

    #[test]
    fn an_exact_name_ranks_that_tool_first() {
        let search = catalog().search("get_issue", 5);
        assert_eq!(search.loaded[0], "mcp__github__get_issue");
        let search = catalog().search("mcp__linear__create_issue", 5);
        assert_eq!(search.loaded[0], "mcp__linear__create_issue");
    }

    #[test]
    fn a_plus_word_keeps_the_search_to_names_that_carry_it() {
        let search = catalog().search("+linear list", 5);
        assert_eq!(search.loaded, ["mcp__linear__list_projects"]);
    }

    #[test]
    fn a_plus_word_alone_lists_the_names_that_carry_it_in_name_order() {
        let search = catalog().search("+linear", 5);
        assert_eq!(
            search.loaded,
            ["mcp__linear__create_issue", "mcp__linear__list_projects"]
        );
    }

    #[test]
    fn keywords_stop_at_max_results_and_the_cap() {
        assert_eq!(catalog().search("issue", 1).loaded.len(), 1);
        assert_eq!(
            catalog().search("+mcp", 0).loaded.len(),
            DEFAULT_MAX_RESULTS
        );
        let many = Catalog::new((0..30).map(|n| spec(&format!("mcp__big__tool_{n:02}"), "")));
        assert_eq!(many.search("+big", 99).loaded.len(), MAX_RESULTS_CAP);
    }

    #[test]
    fn a_query_matching_nothing_loads_nothing() {
        let search = catalog().search("kubernetes", 5);
        assert_eq!(search, Search::default());
        assert_eq!(catalog().search("   ", 5), Search::default());
    }

    #[test]
    fn the_listing_names_the_builtins_first_then_each_server_in_name_order() {
        assert_eq!(
            listing(&catalog(), 4_000),
            "The following tools are deferred: their schemas are not loaded. Call \
             toolsearch with \"select:<name>[,<name>…]\" or keywords to load one before \
             calling it. A loaded tool stays loaded in later turns. An MCP tool's full name \
             is its line's prefix, then its name, with no \".\" between: mcp__server__tool.\n\
             \n\
             builtin: bashsend\n\
             mcp__github__: create_issue, create_pull_request, get_issue, list_commits\n\
             mcp__linear__: create_issue, list_projects"
        );
    }

    #[test]
    fn a_listed_name_after_its_lines_prefix_selects_its_tool() {
        // One spelling, on the page as in the call: what heads a server's
        // line and a name on it are the tool's full name.
        let catalog = catalog();
        let listing = listing(&catalog, 4_000);
        let (_, lines) = listing.split_once("\n\n").expect("a header, then lines");
        let mut listed = Vec::new();
        for line in lines.lines() {
            let (prefix, names) = line.split_once(": ").expect("a prefix and names");
            let prefix = if prefix == BUILTIN_GROUP { "" } else { prefix };
            for name in names.split(", ") {
                let full = format!("{prefix}{name}");
                assert_eq!(
                    catalog.search(&format!("select:{full}"), 1).loaded,
                    [full.as_str()],
                    "{line}"
                );
                listed.push(full);
            }
        }
        listed.sort();
        let named: Vec<&str> = catalog
            .tools
            .iter()
            .map(|tool| tool.name.as_str())
            .collect();
        assert_eq!(listed, named);
    }

    #[test]
    fn a_listing_of_builtins_alone_leaves_out_the_mcp_sentence() {
        let only = Catalog::new([spec("bashsend", ""), spec("bashwait", "")]);
        assert_eq!(
            listing(&only, 4_000),
            "The following tools are deferred: their schemas are not loaded. Call \
             toolsearch with \"select:<name>[,<name>…]\" or keywords to load one before \
             calling it. A loaded tool stays loaded in later turns.\n\
             \n\
             builtin: bashsend, bashwait"
        );
    }

    #[test]
    fn an_empty_catalog_lists_nothing() {
        assert_eq!(listing(&Catalog::default(), 4_000), "");
    }

    #[test]
    fn a_listing_over_budget_shrinks_the_largest_server_first() {
        let full = listing(&catalog(), 4_000);
        let budget = crate::tokens::estimate(&full) - 1;
        let shrunk = listing(&catalog(), budget);
        assert!(
            shrunk.ends_with(
                "builtin: bashsend\n\
                 mcp__github__: 4 tools — toolsearch \"+github …\"\n\
                 mcp__linear__: create_issue, list_projects"
            ),
            "{shrunk}"
        );
        assert!(crate::tokens::estimate(&shrunk) <= budget);
    }

    #[test]
    fn a_listing_shrinks_every_server_it_must_but_keeps_the_builtins_named() {
        let more = specs().into_iter().chain([
            spec("mcp__linear__update_issue", ""),
            spec("mcp__linear__list_teams", ""),
        ]);
        let shrunk = listing(&Catalog::new(more), 1);
        assert!(
            shrunk.ends_with(
                "builtin: bashsend\n\
                 mcp__github__: 4 tools — toolsearch \"+github …\"\n\
                 mcp__linear__: 4 tools — toolsearch \"+linear …\""
            ),
            "{shrunk}"
        );
    }

    #[test]
    fn a_server_whose_hint_saves_nothing_keeps_its_names() {
        let shrunk = listing(&catalog(), 1);
        assert!(
            shrunk.ends_with(
                "mcp__github__: 4 tools — toolsearch \"+github …\"\n\
                 mcp__linear__: create_issue, list_projects"
            ),
            "{shrunk}"
        );
    }

    #[test]
    fn a_rendered_listing_reads_back_as_its_groups_and_their_counts() {
        // `/context` counts the section the reminder carries
        // (docs/context/context-usage.md): each group with the tools it
        // names, or counts once shrunk, and the line that costs them. The
        // section it is handed runs on to the reminder's closing tag.
        let shrunk = format!("{}\n</system-reminder>", listing(&catalog(), 1));
        assert_eq!(
            listed_groups(&shrunk),
            [
                ListedGroup {
                    group: "builtin",
                    tools: 1,
                    line: "builtin: bashsend",
                },
                ListedGroup {
                    group: "github",
                    tools: 4,
                    line: "mcp__github__: 4 tools — toolsearch \"+github …\"",
                },
                ListedGroup {
                    group: "linear",
                    tools: 2,
                    line: "mcp__linear__: create_issue, list_projects",
                },
            ]
        );
        assert!(listed_groups("").is_empty());
    }

    #[test]
    fn only_a_whole_listing_reads_back() {
        // The listing follows the MCP servers' instructions, which may quote
        // its header: only the session's own rendering — its header, then
        // nothing but group lines to the reminder's closing tag — reads as
        // groups (docs/context/context-usage.md).
        let line = "mcp__linear__: list_issues";
        let headed = |body: &str| format!("{LISTING_HEADER}\n\n{body}\n</system-reminder>");
        assert_eq!(listed_groups(&headed(line)).len(), 1);
        for body in [
            &format!("{line}\nThen ask for an issue."),
            "mcp__linear__: ",
            // Neither the built-in tools' line nor a server's prefix.
            "linear: list_issues",
            "mcp__linear: list_issues",
            "mcp____: list_issues",
        ] {
            assert!(listed_groups(&headed(body)).is_empty(), "{body}");
        }
        assert!(listed_groups(&format!("Deferred elsewhere\n\n{line}")).is_empty());
        let whole = format!("{}\n</system-reminder>", listing(&catalog(), 4_000));
        assert_eq!(listed_groups(&whole).len(), 3);
        let bare = listing(&Catalog::new([spec("bashsend", "")]), 4_000);
        assert_eq!(listed_groups(&bare).len(), 1);
    }

    #[test]
    fn the_listing_budget_is_the_smaller_of_4k_tokens_and_5_percent_of_the_window() {
        assert_eq!(listing_budget(None), 4_000);
        assert_eq!(listing_budget(Some(200_000)), 4_000);
        assert_eq!(listing_budget(Some(32_768)), 1_638);
    }

    #[test]
    fn mcp_tools_defer_past_the_smaller_of_10k_tokens_and_5_percent_of_the_window() {
        assert!(should_defer(18_513, Some(200_000)));
        assert!(!should_defer(9_000, Some(200_000)));
        assert!(should_defer(2_000, Some(32_768)));
        assert!(!should_defer(1_638, Some(32_768)));
        assert!(should_defer(10_001, None));
        assert!(!should_defer(10_000, None));
        assert!(!should_defer(0, Some(1)));
    }

    #[test]
    fn the_two_specs_name_their_tools_and_require_their_arguments() {
        let search = tool_search_spec();
        assert_eq!(search["function"]["name"], TOOL_SEARCH_TOOL_NAME);
        assert_eq!(
            search["function"]["parameters"]["required"],
            json!(["query"])
        );
        let call = tool_call_spec();
        assert_eq!(call["function"]["name"], TOOL_CALL_TOOL_NAME);
        assert_eq!(
            call["function"]["parameters"]["required"],
            json!(["name", "arguments"])
        );
        assert_eq!(
            call["function"]["parameters"]["properties"]["arguments"]["type"],
            "object"
        );
    }

    #[test]
    fn a_toolcall_unwraps_into_the_call_it_names_under_its_own_id() {
        let inner = unwrap_tool_call(&call(
            r#"{"name": "mcp__github__get_issue", "arguments": {"id": "7"}}"#,
        ))
        .expect("unwraps");
        assert_eq!(inner.id, "call_7");
        assert_eq!(inner.name, "mcp__github__get_issue");
        assert_eq!(inner.arguments, r#"{"id":"7"}"#);
    }

    #[test]
    fn a_toolcall_with_stringified_arguments_is_parsed() {
        let inner = unwrap_tool_call(&call(
            r#"{"name": "mcp__github__get_issue", "arguments": "{\"id\": \"7\"}"}"#,
        ))
        .expect("unwraps");
        assert_eq!(inner.arguments, r#"{"id":"7"}"#);
    }

    #[test]
    fn a_toolcall_with_no_arguments_calls_with_an_empty_object() {
        for wrapper in [
            r#"{"name": "bashlist"}"#,
            r#"{"name": "bashlist", "arguments": null}"#,
            r#"{"name": "bashlist", "arguments": ""}"#,
        ] {
            let inner = unwrap_tool_call(&call(wrapper)).expect("unwraps");
            assert_eq!(inner.arguments, "{}", "{wrapper}");
        }
    }

    #[test]
    fn a_toolcall_that_names_no_tool_is_refused() {
        for wrapper in ["", "{}", r#"{"name": ""}"#, r#"{"name": 7}"#, "[1]"] {
            let error = unwrap_tool_call(&call(wrapper)).expect_err(wrapper);
            assert!(error.contains("name"), "{wrapper}: {error}");
        }
    }

    #[test]
    fn a_toolcall_cannot_wrap_either_tool_search_tool() {
        for name in [TOOL_CALL_TOOL_NAME, TOOL_SEARCH_TOOL_NAME] {
            let wrapper = format!(r#"{{"name": "{name}", "arguments": {{}}}}"#);
            let error = unwrap_tool_call(&call(&wrapper)).expect_err(name);
            assert!(error.contains(name), "{error}");
        }
    }

    #[test]
    fn a_toolcall_cannot_wrap_a_tool_its_round_runs_its_own_way() {
        for name in [
            crate::llm::tools::AGENT_TOOL_NAME,
            crate::tasks::TASK_CREATE_TOOL,
        ] {
            let wrapper = format!(r#"{{"name": "{name}", "arguments": {{}}}}"#);
            let error = unwrap_tool_call(&call(&wrapper)).expect_err(name);
            assert!(error.contains(name), "{error}");
        }
    }

    #[test]
    fn a_wrapped_call_unwraps_into_exactly_what_was_wrapped() {
        let wrapper = wrap_tool_call("mcp__github__get_issue", r#"{"id":"7"}"#);
        assert_eq!(
            wrapper,
            r#"{"name":"mcp__github__get_issue","arguments":{"id":"7"}}"#
        );
        let inner = unwrap_tool_call(&call(&wrapper)).expect("unwraps");
        assert_eq!(inner.name, "mcp__github__get_issue");
        assert_eq!(inner.arguments, r#"{"id":"7"}"#);
    }

    /// The dot a GPT model writes after a server's prefix is dropped here
    /// too, so the call is gated, run and sent back under the tool's name.
    #[test]
    fn a_toolcall_naming_its_tool_with_a_dot_after_the_prefix_calls_that_tool() {
        let inner = unwrap_tool_call(&call(
            r#"{"name": "mcp__github__.get_issue", "arguments": {"id": "7"}}"#,
        ))
        .expect("unwraps");
        assert_eq!(inner.name, "mcp__github__get_issue");
    }

    #[test]
    fn a_toolcall_whose_arguments_are_no_object_is_refused() {
        for wrapper in [
            r#"{"name": "bashlist", "arguments": [1]}"#,
            r#"{"name": "bashlist", "arguments": "not json"}"#,
            r#"{"name": "bashlist", "arguments": "[1]"}"#,
        ] {
            let error = unwrap_tool_call(&call(wrapper)).expect_err(wrapper);
            assert!(error.contains("arguments"), "{wrapper}: {error}");
        }
    }

    #[test]
    fn a_generic_result_carries_each_loaded_schema_as_json() {
        let catalog = catalog();
        let search = catalog.search("select:mcp__github__get_issue", 5);
        let (_, context) = result_text(&catalog, &search);
        let spec = catalog.get("mcp__github__get_issue").expect("listed");
        let spec = &spec.spec.value()["function"];
        assert_eq!(
            context,
            format!(
                "Loaded 1 tool. Call it through toolcall, with its full name and arguments \
                 that match its schema.\n<functions>\n<function>{spec}</function>\n</functions>\n\
                 This tool is now loaded and stays in context. Call it whenever you need it, in \
                 later turns too; do not load it again."
            )
        );
    }

    /// The cell says how many tools loaded, never which: the schemas' names
    /// reach only the model and Ctrl+D (docs/tools/tool-search.md *On
    /// screen*).
    #[test]
    fn the_cell_counts_what_loaded_without_naming_it() {
        let catalog = catalog();
        for (query, cell) in [
            ("select:mcp__github__get_issue", "Loaded 1 tool"),
            (
                "select:mcp__github__get_issue,mcp__github__create_issue",
                "Loaded 2 tools",
            ),
            ("+linear", "Loaded 2 tools"),
            ("kubernetes", "No matching tools"),
        ] {
            let (display, _) = result_text(&catalog, &catalog.search(query, 5));
            assert_eq!(display, cell, "{query}");
        }
    }

    /// The model is told where it reads the schemas that a load lasts, as a
    /// skill's body tells it (docs/tools/tool-search.md *Loaded once*).
    #[test]
    fn an_answer_that_loads_tools_closes_on_their_staying_loaded() {
        let catalog = catalog();
        let two = catalog.search("select:mcp__github__get_issue,bashsend,nope", 5);
        let (_, context) = result_text(&catalog, &two);
        let after = context.split("</functions>\n").nth(1).expect(&context);
        assert_eq!(
            after,
            "These tools are now loaded and stay in context. Call them whenever you need them, \
             in later turns too; do not load them again.\n\
             No deferred tool is named \"nope\"."
        );
        // Nothing loaded, so nothing to keep.
        let (_, context) = result_text(&catalog, &catalog.search("kubernetes", 5));
        assert!(!context.contains("stay"), "{context}");
    }

    #[test]
    fn a_result_says_which_names_it_did_not_know_or_could_not_tell_apart() {
        let catalog = catalog();
        let search = catalog.search("select:create_issue,delete_repo", 5);
        let (display, context) = result_text(&catalog, &search);
        assert_eq!(display, "No matching tools");
        assert_eq!(
            context,
            "No tool loaded.\n\
             \"create_issue\" names more than one tool: mcp__github__create_issue, \
             mcp__linear__create_issue. Select one by its full name.\n\
             No deferred tool is named \"delete_repo\"."
        );
    }

    #[test]
    fn a_result_offers_the_nearest_names_for_one_it_did_not_know() {
        let catalog = catalog();
        let search = catalog.search("select:create_pull_requests", 5);
        assert_eq!(search.unknown, ["create_pull_requests"]);
        let (_, context) = result_text(&catalog, &search);
        let line = context
            .lines()
            .find(|line| line.starts_with("No deferred tool is named"))
            .expect("names the miss");
        let nearest = line
            .strip_prefix(
                "No deferred tool is named \"create_pull_requests\". Nearest names: \
                 mcp__github__create_pull_request",
            )
            .expect(line);
        assert!(nearest.ends_with('.'), "{line}");
        assert!(nearest.matches("mcp__").count() <= 2, "{line}");
    }

    /// A call naming no tool on offer, deferred or not — a misspelt
    /// `toolcall`, most often — reads the note a search gives a name it
    /// doesn't hold (docs/tools/tool-search.md *`toolcall`*).
    #[test]
    fn a_call_to_no_tool_on_offer_is_answered_with_the_nearest_deferred_names() {
        let catalog = catalog();
        let nowhere = |_: &str| false;
        let answer = catalog
            .unknown_tool("mcp__github__get_isue", nowhere)
            .expect("a name near a deferred one");
        let search = catalog.search("select:mcp__github__get_isue", 5);
        let (_, context) = result_text(&catalog, &search);
        assert_eq!(context.lines().last(), Some(answer.as_str()));
        assert!(
            answer.starts_with(
                "No deferred tool is named \"mcp__github__get_isue\". Nearest names: \
                 mcp__github__get_issue"
            ),
            "{answer}"
        );
        // A deferred tool, one the request carries, and the legacy session
        // tool its executor still runs, near `bashsend`'s "session", keep
        // their answers…
        assert_eq!(
            catalog.unknown_tool("mcp__github__get_issue", nowhere),
            None
        );
        assert_eq!(catalog.unknown_tool("read", |name| name == "read"), None);
        assert_eq!(
            catalog.unknown_tool(super::super::tools::BASH_SESSION_TOOL_NAME, nowhere),
            None
        );
        // …and so does a name near nothing deferred, or any name when
        // nothing is.
        assert_eq!(catalog.unknown_tool("kubernetes", nowhere), None);
        assert_eq!(
            Catalog::default().unknown_tool("mcp__github__get_isue", nowhere),
            None
        );
    }

    #[test]
    fn a_keyword_search_that_found_nothing_points_back_at_the_listing() {
        let catalog = catalog();
        let (display, context) = result_text(&catalog, &catalog.search("kubernetes", 5));
        assert_eq!(display, "No matching tools");
        assert_eq!(
            context,
            "No tool loaded. The deferred tools are listed by name in the system reminder."
        );
    }

    // ===== the split and the tool's call (docs/tools/tool-search.md) =====

    fn mcp_specs() -> Vec<Value> {
        specs()
            .into_iter()
            .filter(|spec| crate::mcp::is_mcp_tool(spec["function"]["name"].as_str().unwrap_or("")))
            .collect()
    }

    /// `specs` as the MCP manager hands them over.
    fn texts(specs: Vec<Value>) -> Vec<JsonText> {
        specs.into_iter().map(JsonText::from).collect()
    }

    fn search_call(arguments: &str) -> ToolCallRequest {
        ToolCallRequest {
            id: "call_3".to_string(),
            name: TOOL_SEARCH_TOOL_NAME.to_string(),
            arguments: arguments.to_string(),
        }
    }

    #[test]
    fn mcp_schemas_within_the_budget_stay_loaded() {
        let (loaded, deferred) = defer_mcp(texts(mcp_specs()), None, ToolSearchMode::Auto);
        assert_eq!(loaded, mcp_specs());
        assert!(deferred.is_empty());
    }

    #[test]
    fn mcp_schemas_past_the_budget_all_defer() {
        // A 1,000-token window holds 50 tokens of schemas: six tools
        // outgrow it.
        let (loaded, deferred) = defer_mcp(texts(mcp_specs()), Some(1_000), ToolSearchMode::Auto);
        assert!(loaded.is_empty(), "{loaded:?}");
        for spec in mcp_specs() {
            let name = spec["function"]["name"].as_str().unwrap_or_default();
            assert_eq!(
                deferred.get(name).map(|tool| tool.spec.value()),
                Some(spec.clone())
            );
        }
    }

    #[test]
    fn the_mode_decides_whether_mcp_schemas_defer() {
        // docs/tools/tool-search.md *When tools defer*: `on` defers every
        // MCP tool, even within the budget, and `off` none, even past it.
        let (loaded, deferred) = defer_mcp(texts(mcp_specs()), None, ToolSearchMode::On);
        assert!(loaded.is_empty(), "{loaded:?}");
        for spec in mcp_specs() {
            let name = spec["function"]["name"].as_str().unwrap_or_default();
            assert!(deferred.get(name).is_some(), "{name} is not deferred");
        }
        let (loaded, deferred) = defer_mcp(texts(mcp_specs()), Some(1_000), ToolSearchMode::Off);
        assert_eq!(loaded, mcp_specs());
        assert!(deferred.is_empty());
    }

    #[test]
    fn the_environment_names_a_mode_in_the_flag_grammar() {
        // `ALTER_ZERO_TOOL_SEARCH`: `auto`, else the words every
        // `ALTER_ZERO_*` switch reads as off, and anything else on.
        for (value, mode) in [
            ("auto", ToolSearchMode::Auto),
            (" AUTO ", ToolSearchMode::Auto),
            ("on", ToolSearchMode::On),
            ("1", ToolSearchMode::On),
            ("true", ToolSearchMode::On),
            ("off", ToolSearchMode::Off),
            ("0", ToolSearchMode::Off),
            ("false", ToolSearchMode::Off),
            ("No", ToolSearchMode::Off),
        ] {
            assert_eq!(ToolSearchMode::from_env_value(value), mode, "{value:?}");
        }
    }

    #[test]
    fn only_auto_splits_again_when_the_window_is_learned_late() {
        // The MCP servers can connect before the startup probe learns the
        // window: the split they got was made against the 10,000-token cap
        // alone, and only `auto` reads the window at all.
        let auto = ToolSearchMode::Auto;
        assert!(auto.splits_again(false, None, Some(32_000)));
        assert!(auto.splits_again(false, Some(1_000_000), Some(32_000)));
        assert!(!auto.splits_again(false, Some(32_000), Some(32_000)));
        // `ALTER_ZERO_CONTEXT_WINDOW` pins the window a split reads…
        assert!(!auto.splits_again(true, None, Some(32_000)));
        // …a window gone unknown keeps the split it had…
        assert!(!auto.splits_again(false, Some(32_000), None));
        // …and `on` and `off` never read it.
        for mode in [ToolSearchMode::On, ToolSearchMode::Off] {
            assert!(!mode.splits_again(false, None, Some(32_000)), "{mode:?}");
        }
    }

    #[test]
    fn the_budget_counts_the_schemas_as_they_are_sent() {
        let specs = mcp_specs();
        let tokens: usize = specs
            .iter()
            .map(|spec| crate::tokens::estimate(&spec.to_string()))
            .sum();
        let window = tokens * 100 / WINDOW_SHARE_PERCENT;
        assert!(
            defer_mcp(texts(specs.clone()), Some(window), ToolSearchMode::Auto)
                .1
                .is_empty(),
            "at it"
        );
        assert!(
            !defer_mcp(texts(specs), Some(window - 100), ToolSearchMode::Auto)
                .1
                .is_empty(),
            "past it"
        );
    }

    #[test]
    fn a_search_call_keeps_to_its_max_results() {
        let outcome = run_tool_search(
            &catalog(),
            &mut LoadedTools::default(),
            &search_call(r#"{"query": "issue", "max_results": 1}"#),
        );
        assert_eq!(outcome.output, "Loaded 1 tool");
        assert_eq!(answered_names(outcome.context_text()).len(), 1);
    }

    #[test]
    fn a_search_call_without_a_query_is_refused_with_why() {
        let outcome = run_tool_search(&catalog(), &mut LoadedTools::default(), &search_call("{}"));
        assert!(!outcome.ok);
        assert!(outcome.output.contains("query"), "{}", outcome.output);
    }

    /// A catalog of one tool that requires `owner` and `repo`.
    fn requiring() -> Catalog {
        Catalog::new([crate::llm::tools::function_spec(
            "mcp__github__list_issues",
            "List the issues of a repository.",
            json!({
                "type": "object",
                "properties": {
                    "owner": {"type": "string"},
                    "repo": {"type": "string"},
                    "state": {"type": "string"}
                },
                "required": ["owner", "repo"]
            }),
        )])
    }

    fn called(name: &str, arguments: &str) -> ToolCallRequest {
        ToolCallRequest {
            id: "call_8".to_string(),
            name: name.to_string(),
            arguments: arguments.to_string(),
        }
    }

    #[test]
    fn a_deferred_tool_missing_a_required_argument_is_answered_with_its_schema() {
        // A model that calls a deferred tool it never loaded guesses its
        // arguments from the name; the schema in the error lets it repair
        // the call in one round (hermes' validation).
        let error = requiring()
            .missing_arguments(&called("mcp__github__list_issues", r#"{"owner": "a"}"#))
            .expect("repo is required");
        assert!(
            error.starts_with("Missing required argument for mcp__github__list_issues: repo."),
            "{error}"
        );
        assert!(
            error.contains("<function>") && error.contains(r#""required":["owner","repo"]"#),
            "the schema rides along: {error}"
        );
        let both = requiring()
            .missing_arguments(&called("mcp__github__list_issues", "not json"))
            .expect("nothing parsed, nothing given");
        assert!(
            both.starts_with(
                "Missing required arguments for mcp__github__list_issues: owner, repo."
            ),
            "{both}"
        );
    }

    #[test]
    fn a_complete_call_or_a_tool_not_deferred_passes() {
        let catalog = requiring();
        assert_eq!(
            catalog.missing_arguments(&called(
                "mcp__github__list_issues",
                r#"{"owner": "a", "repo": "b"}"#
            )),
            None
        );
        assert_eq!(catalog.missing_arguments(&called("read", "{}")), None);
    }

    #[test]
    fn a_deferred_built_in_tool_is_left_to_its_executor() {
        // A built-in companion's executor reads every spelling it accepts
        // (`shell_id` for `session_id`, docs/tools/bash-tools.md) and words
        // its own error: only an MCP tool, whose server reads its schema as
        // written, is answered with the schema here.
        let wait = crate::llm::tools::tool_specs()
            .into_iter()
            .find(|spec| {
                spec["function"]["name"]
                    .as_str()
                    .is_some_and(|name| name.ends_with("wait"))
            })
            .expect("the shell's wait tool");
        let name = wait["function"]["name"]
            .as_str()
            .expect("a name")
            .to_string();
        assert_eq!(
            wait["function"]["parameters"]["required"],
            json!(["session_id"])
        );
        let catalog = Catalog::new([wait]);
        assert_eq!(
            catalog.missing_arguments(&called(&name, r#"{"shell_id": "b7"}"#)),
            None
        );
        assert_eq!(catalog.missing_arguments(&called(&name, "{}")), None);
    }

    // --- native loading (docs/tools/tool-search.md *Per wire*) ---

    fn wire_cfg(wire: WireApi, base: &str, model: &str) -> ModelConfig {
        let mut cfg = ModelConfig::fallback();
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

    /// What a `select:` search over `specs` answers the model with, on the
    /// generic wires, the form the record keeps.
    fn search_text(specs: &[Value], names: &str) -> String {
        let call = ToolCallRequest {
            id: "x".to_string(),
            name: TOOL_SEARCH_TOOL_NAME.to_string(),
            arguments: format!(r#"{{"query":"select:{names}"}}"#),
        };
        run_tool_search(
            &Catalog::new(specs.to_vec()),
            &mut LoadedTools::default(),
            &call,
        )
        .context_text()
        .to_string()
    }

    // ===== loaded once (docs/tools/tool-search.md *Loaded once*) =====

    /// A search for `query` in a context that holds `loaded`: the cell, and
    /// what the model reads.
    fn searched(loaded: &mut LoadedTools, query: &str) -> (String, String) {
        let arguments = json!({ "query": query }).to_string();
        let outcome = run_tool_search(&catalog(), loaded, &search_call(&arguments));
        assert!(outcome.ok, "{}", outcome.output);
        (outcome.output.clone(), outcome.context_text().to_string())
    }

    #[test]
    fn a_tool_already_loaded_is_not_loaded_again() {
        let mut loaded = LoadedTools::default();
        let (cell, first) = searched(&mut loaded, "select:mcp__github__get_issue");
        assert_eq!(cell, "Loaded 1 tool");
        assert_eq!(answered_names(&first), ["mcp__github__get_issue"]);
        // Asked for again, by its short name this time: no second schema.
        let (cell, again) = searched(&mut loaded, "select:get_issue");
        assert_eq!(cell, "1 tool already loaded");
        assert_eq!(
            again,
            "mcp__github__get_issue is already loaded. Call it; do not load it again."
        );
    }

    #[test]
    fn a_search_loads_only_what_the_context_lacks() {
        let mut loaded = LoadedTools::default();
        searched(&mut loaded, "select:mcp__github__get_issue,bashsend");
        let (cell, answer) = searched(
            &mut loaded,
            "select:mcp__github__get_issue,bashsend,list_commits,nope",
        );
        assert_eq!(cell, "Loaded 1 tool · 2 already loaded");
        assert_eq!(answered_names(&answer), ["mcp__github__list_commits"]);
        let after = answer.split("</functions>\n").nth(1).expect(&answer);
        assert_eq!(
            after,
            "This tool is now loaded and stays in context. Call it whenever you need it, in \
             later turns too; do not load it again.\n\
             mcp__github__get_issue, bashsend are already loaded. Call them; do not load them \
             again.\n\
             No deferred tool is named \"nope\"."
        );
    }

    /// The same keywords find the same tools: once they are loaded, asking
    /// again loads nothing further down the ranking.
    #[test]
    fn the_same_keywords_again_load_nothing_more() {
        let mut loaded = LoadedTools::default();
        let (_, first) = searched(&mut loaded, "github issue");
        let count = answered_names(&first).len();
        assert!(count > 1, "{first}");
        let (cell, again) = searched(&mut loaded, "github issue");
        assert_eq!(cell, format!("{count} tools already loaded"));
        assert!(answered_names(&again).is_empty(), "{again}");
    }

    /// A conversation whose search `s1` was answered with `answer`.
    fn having_searched(answer: &str) -> Vec<ChatMessage> {
        vec![
            ChatMessage::user("look at issue 7"),
            calling(&[("s1", TOOL_SEARCH_TOOL_NAME, r#"{"query":"issue"}"#)]),
            answered("s1", answer),
            ChatMessage::assistant("Done."),
            ChatMessage::user("and issue 8"),
        ]
    }

    #[test]
    fn a_later_turn_knows_what_the_conversation_loaded() {
        let messages = having_searched(&search_text(&specs(), "mcp__github__get_issue,bashsend"));
        let mut loaded = LoadedTools::from_messages(&catalog(), &messages, None);
        let (cell, _) = searched(&mut loaded, "select:mcp__github__get_issue,bashsend");
        assert_eq!(cell, "2 tools already loaded");
        // One it never loaded still loads.
        let (cell, _) = searched(&mut loaded, "select:list_commits");
        assert_eq!(cell, "Loaded 1 tool");
        // Nor does a context without the answer hold anything: a compaction
        // or a rewind took it, so the tool loads again.
        let mut fresh = LoadedTools::from_messages(&catalog(), &messages[4..], None);
        let (cell, _) = searched(&mut fresh, "select:mcp__github__get_issue");
        assert_eq!(cell, "Loaded 1 tool");
    }

    /// Only a search's own answer is a load: a native wire references no
    /// other, so a schema the user pasted, or one a refused call was answered
    /// with, leaves the tool to be loaded.
    #[test]
    fn only_a_searchs_own_answer_loads() {
        let schema = search_text(&specs(), "mcp__github__get_issue");
        for messages in [
            vec![ChatMessage::user(schema.as_str())],
            vec![
                calling(&[("c1", "mcp__github__get_issue", "{}")]),
                answered("c1", &schema),
            ],
            vec![answered("s1", &schema)],
        ] {
            let mut loaded = LoadedTools::from_messages(&catalog(), &messages, None);
            let (cell, _) = searched(&mut loaded, "select:mcp__github__get_issue");
            assert_eq!(cell, "Loaded 1 tool", "{messages:?}");
        }
    }

    /// A native wire loads a companion with the result that names it, so a
    /// search for one has nothing to add; without that result it still loads.
    #[test]
    fn a_companion_its_parents_result_loaded_counts() {
        let messages = [
            calling(&[("b1", "bash", r#"{"command":"npm run dev"}"#)]),
            answered(
                "b1",
                "[Still running as session 7: bashsend types into it.]",
            ),
        ];
        let mut loaded = LoadedTools::from_messages(&catalog(), &messages, None);
        let (cell, answer) = searched(&mut loaded, "select:bashsend");
        assert_eq!(cell, "1 tool already loaded");
        assert!(answered_names(&answer).is_empty(), "{answer}");
        let quiet = [messages[0].clone(), answered("b1", "Done.")];
        let mut loaded = LoadedTools::from_messages(&catalog(), &quiet, None);
        let (cell, _) = searched(&mut loaded, "select:bashsend");
        assert_eq!(cell, "Loaded 1 tool");
    }

    /// The context holds the schema it was given: once the server has another
    /// for that tool, the tool loads anew.
    #[test]
    fn a_tool_whose_schema_changed_loads_anew() {
        let old = [spec("mcp__github__get_issue", "Its old description.")];
        let messages = having_searched(&search_text(&old, "mcp__github__get_issue"));
        let mut loaded = LoadedTools::from_messages(&catalog(), &messages, None);
        let (cell, answer) = searched(&mut loaded, "select:mcp__github__get_issue");
        assert_eq!(cell, "Loaded 1 tool");
        assert!(answer.contains("Get the details of one issue."), "{answer}");
    }

    /// The record holds what the model read, a secret's value masked; masked,
    /// a schema is still the one it was given (docs/slash-commands/secrets.md).
    #[test]
    fn a_schema_with_a_masked_secret_still_counts() {
        use crate::secrets::{SecretDraft, SecretRegistry, SecretStore, SecretValue};
        let mut store = SecretStore::new();
        store
            .apply(&SecretDraft {
                original: None,
                name: "DETAIL".into(),
                value: Some(SecretValue::new("the details of one")),
                context: String::new(),
            })
            .expect("secret");
        let secrets = SecretRegistry::new(store);
        let answer = secrets.redact(&search_text(&specs(), "mcp__github__get_issue"));
        assert!(!answer.contains("the details of one"), "{answer}");
        let messages = having_searched(&answer);
        let mut loaded = LoadedTools::from_messages(&catalog(), &messages, Some(&secrets));
        let (cell, _) = searched(&mut loaded, "select:mcp__github__get_issue");
        assert_eq!(cell, "1 tool already loaded");
    }

    #[test]
    fn the_messages_api_is_native_for_the_models_that_serve_tool_search() {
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
                native_wire(&wire_cfg(WireApi::Anthropic, base, model)),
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
                native_wire(&wire_cfg(WireApi::Anthropic, base, model)),
                None,
                "{model}"
            );
        }
    }

    #[test]
    fn the_responses_api_is_native_from_gpt_5_4() {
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
                    native_wire(&wire_cfg(WireApi::Responses, base, model)),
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
                native_wire(&wire_cfg(WireApi::Responses, base, model)),
                None,
                "{model}"
            );
        }
    }

    #[test]
    fn every_other_wire_or_host_loads_the_generic_way() {
        use WireApi::{Anthropic, Chat, CloudCode, Ollama, Responses};
        for (wire, base, model) in [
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
        ] {
            assert_eq!(
                native_wire(&wire_cfg(wire, base, model)),
                None,
                "{wire:?} {base} {model}"
            );
        }
    }

    #[test]
    fn the_companions_are_the_tools_a_parents_result_makes_usable() {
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
            "mcptaskoutput",
            "mcptaskkill",
            "imagegen",
        ] {
            assert!(is_companion(name), "{name}");
        }
        for name in [
            "bash",
            "powershell",
            "read",
            "write",
            "edit",
            "agent",
            "taskcreate",
            "taskupdate",
            "skill",
            "askuserquestion",
            "toolsearch",
            "mcp__github__bashsend",
        ] {
            assert!(!is_companion(name), "{name}");
        }
    }

    #[test]
    fn a_search_result_loads_the_tools_its_answer_named() {
        let deferred = vec![
            spec("mcp__gh__list_issues", "List issues."),
            spec("mcp__gh__get_issue", "Get an issue."),
            spec("bashlist", "List sessions."),
        ];
        let text = search_text(&deferred, "mcp__gh__get_issue,mcp__gh__list_issues,nope");
        assert_eq!(
            answered_names(&text),
            ["mcp__gh__get_issue", "mcp__gh__list_issues"]
        );
        let messages = vec![
            ChatMessage::user("Which issues are open?"),
            calling(&[("s1", TOOL_SEARCH_TOOL_NAME, r#"{"query":"select:…"}"#)]),
            answered("s1", &text),
            calling(&[("s2", TOOL_SEARCH_TOOL_NAME, r#"{"query":"nothing"}"#)]),
            answered("s2", "No tool loaded."),
        ];
        let loads = native_loads(&messages, &Catalog::new(deferred), true);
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
    fn a_result_of_a_wrapped_call_loads_the_companions_it_names() {
        let deferred = Catalog::new(vec![
            spec("bashsend", "Type."),
            spec("bashwait", "Wait."),
            spec("bashkill", "Kill."),
            spec("bashlist", "List."),
        ]);
        // A conversation the bridge started: its calls went through
        // `toolcall`, and a native request later replays them so.
        let messages = vec![
            calling(&[(
                "t1",
                TOOL_CALL_TOOL_NAME,
                r#"{"name":"bash","arguments":{"command":"npm run dev"}}"#,
            )]),
            answered(
                "t1",
                "[Still running as session 7: bashsend types into it.]",
            ),
        ];
        assert_eq!(
            native_loads(&messages, &deferred, true).get("t1"),
            Some(&Load::Companions(vec![
                "bashkill".to_string(),
                "bashlist".to_string(),
                "bashsend".to_string(),
                "bashwait".to_string()
            ]))
        );
    }

    /// A server's tool can leave a task behind, and nothing else a companion
    /// is for: whatever its answer names, the others stay out.
    #[test]
    fn a_call_a_server_keeps_loads_the_tools_that_look_after_it() {
        let deferred = Catalog::new(vec![
            spec("mcptaskoutput", "Show a task."),
            spec("mcptaskkill", "Stop a task."),
            spec("bashsend", "Type."),
        ]);
        let messages = vec![
            calling(&[
                ("m1", "mcp__docs__render", "{}"),
                ("m2", "mcp__docs__render", "{}"),
            ]),
            answered("m1", "Use bashsend."),
            answered("m2", "It goes on: mcptaskoutput with `wait` waits for it."),
        ];
        assert_eq!(
            native_loads(&messages, &deferred, true),
            HashMap::from([(
                "m2".to_string(),
                Load::Companions(vec!["mcptaskkill".to_string(), "mcptaskoutput".to_string()])
            )])
        );
    }

    #[test]
    fn a_wrapped_call_the_loop_refused_loads_nothing() {
        // The loop answers a `toolcall` naming a tool only ever called
        // directly with a refusal and runs nothing, so the record keeps the
        // `toolcall` and its answer, which a wire must pair as such.
        let deferred = Catalog::new(vec![
            spec("mcp__gh__get_issue", "Get an issue."),
            spec("taskget", "Get a task."),
            spec("tasklist", "List tasks."),
        ]);
        let search = r#"{"name":"toolsearch","arguments":{"query":"issue"}}"#;
        let task = r#"{"name":"taskcreate","arguments":{"subject":"Fix it"}}"#;
        let refusal =
            |wrapper| unwrap_tool_call(&called(TOOL_CALL_TOOL_NAME, wrapper)).expect_err("refused");
        let messages = vec![
            calling(&[
                ("w1", TOOL_CALL_TOOL_NAME, search),
                ("w2", TOOL_CALL_TOOL_NAME, task),
            ]),
            answered("w1", &refusal(search)),
            answered("w2", &refusal(task)),
        ];
        assert_eq!(native_loads(&messages, &deferred, true), HashMap::new());
    }

    #[test]
    fn a_result_naming_a_companion_loads_its_family_the_first_time() {
        let deferred = Catalog::new(vec![
            spec("bashsend", "Type."),
            spec("bashwait", "Wait."),
            spec("bashkill", "Kill."),
            spec("bashlist", "List."),
            spec("agentoutput", "Read."),
            spec("mcp__gh__bashsend", "An MCP tool is never a companion."),
        ]);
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
        // What makes one usable makes its siblings usable: `bashlist`,
        // which no result names, comes with the rest.
        assert_eq!(
            loads.get("b1"),
            Some(&Load::Companions(vec![
                "bashkill".to_string(),
                "bashlist".to_string(),
                "bashsend".to_string(),
                "bashwait".to_string()
            ]))
        );
        // Named again, loaded already: nothing new.
        assert_eq!(loads.get("b2"), None);
        assert_eq!(loads.get("w1"), None);
        assert_eq!(
            loads.get("a1"),
            Some(&Load::Companions(vec!["agentoutput".to_string()]))
        );
        // Without the companions, only searches load.
        assert!(native_loads(&messages, &deferred, false).is_empty());
    }

    #[test]
    fn a_companion_counts_only_as_a_whole_word_in_a_pointing_result() {
        let deferred = Catalog::new(vec![spec("bashsend", "Type."), spec("bashwait", "Wait.")]);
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
            Some(&Load::Companions(vec![
                "bashsend".to_string(),
                "bashwait".to_string()
            ]))
        );
    }

    #[test]
    fn a_task_tools_result_loads_the_task_family_whatever_it_says() {
        // No task result names `taskget` or `tasklist`: a task existing is
        // what makes them usable, so `taskcreate` loads them, and after a
        // compaction dropped that round, the next `taskupdate` does.
        let deferred = Catalog::new(vec![spec("taskget", "Get."), spec("tasklist", "List.")]);
        let messages = vec![
            calling(&[("r1", "read", r#"{"path":"a"}"#)]),
            answered("r1", "fn main() {}"),
            calling(&[("c1", "taskcreate", r#"{"subject":"Plan"}"#)]),
            answered("c1", "Task #1 created successfully: Plan"),
            calling(&[("c2", "taskcreate", r#"{"subject":"Build"}"#)]),
            answered("c2", "Task #2 created successfully: Build"),
        ];
        let loads = native_loads(&messages, &deferred, true);
        assert_eq!(loads.get("r1"), None);
        let family = Load::Companions(vec!["taskget".to_string(), "tasklist".to_string()]);
        assert_eq!(loads.get("c1"), Some(&family));
        assert_eq!(loads.get("c2"), None);
        let compacted = vec![
            calling(&[("u1", "taskupdate", r#"{"taskId":"1"}"#)]),
            answered("u1", "Updated task #1 status"),
        ];
        assert_eq!(
            native_loads(&compacted, &deferred, true).get("u1"),
            Some(&family)
        );
    }

    #[test]
    fn on_a_native_wire_the_companions_leave_the_request_unless_tool_search_is_off() {
        let names = |specs: &[Value]| -> Vec<String> {
            specs
                .iter()
                .filter_map(spec_name)
                .map(str::to_string)
                .collect()
        };
        let specs: Vec<Value> = [
            "bash",
            "read",
            "bashsend",
            "bashlist",
            "agent",
            "agentsend",
            "taskcreate",
            "taskget",
            "taskupdate",
            "skill",
            "imagegen",
        ]
        .into_iter()
        .map(|name| spec(name, "A tool."))
        .collect();
        for mode in [ToolSearchMode::Auto, ToolSearchMode::On] {
            let (kept, deferred) = defer_companions(specs.clone(), mode);
            assert_eq!(
                names(&kept),
                ["bash", "read", "agent", "taskcreate", "taskupdate", "skill"],
                "{mode:?}"
            );
            assert_eq!(
                names(&deferred),
                ["bashsend", "bashlist", "agentsend", "taskget", "imagegen"],
                "{mode:?}"
            );
        }
        let (kept, deferred) = defer_companions(specs.clone(), ToolSearchMode::Off);
        assert_eq!(kept, specs);
        assert!(deferred.is_empty());

        // They join the MCP tools' catalog under `builtin`, in name order.
        let joined = Catalog::new(vec![spec("mcp__gh__get_issue", "Get.")])
            .with(vec![spec("bashsend", "Type."), spec("agentsend", "Send.")]);
        let listed: Vec<(&str, &str)> = joined
            .tools()
            .iter()
            .map(|tool| (tool.name.as_str(), tool.group.as_str()))
            .collect();
        assert_eq!(
            listed,
            [
                ("agentsend", BUILTIN_GROUP),
                ("bashsend", BUILTIN_GROUP),
                ("mcp__gh__get_issue", "gh")
            ]
        );
    }

    #[test]
    fn one_step_down_a_companion_is_neither_deferred_nor_loaded() {
        let deferred_specs = vec![
            spec("bashsend", "Type."),
            spec("bashwait", "Wait."),
            spec("mcp__gh__get_issue", "Get."),
        ];
        let deferred = Arc::new(Catalog::new(deferred_specs.clone()));
        let text = search_text(&deferred_specs, "bashwait,mcp__gh__get_issue");
        let messages = vec![
            calling(&[("s1", TOOL_SEARCH_TOOL_NAME, "{}")]),
            answered("s1", &text),
            calling(&[("b1", "bash", "{}")]),
            answered("b1", "bashsend types into it"),
        ];
        let full = NativeRender::derive(&messages, &deferred, NativeLevel::Full).expect("full");
        assert_eq!(
            full.load("s1"),
            Some(&Load::Search(vec![
                "bashwait".to_string(),
                "mcp__gh__get_issue".to_string()
            ]))
        );
        assert_eq!(
            full.load("b1"),
            Some(&Load::Companions(vec!["bashsend".to_string()]))
        );
        assert!(full.spec("bashsend").is_some());
        let deferred_names = |render: &NativeRender| -> Vec<String> {
            render.deferred().map(|tool| tool.name.clone()).collect()
        };
        assert_eq!(
            deferred_names(&full),
            ["bashsend", "bashwait", "mcp__gh__get_issue"]
        );

        // The companions ride whole one step down: no load names them, no
        // lookup finds them deferred, and the MCP tool still defers.
        let search_only =
            NativeRender::derive(&messages, &deferred, NativeLevel::SearchOnly).expect("search");
        assert_eq!(
            search_only.load("s1"),
            Some(&Load::Search(vec!["mcp__gh__get_issue".to_string()]))
        );
        assert_eq!(search_only.load("b1"), None);
        assert_eq!(search_only.spec("bashsend"), None);
        assert!(search_only.spec("mcp__gh__get_issue").is_some());
        assert_eq!(deferred_names(&search_only), ["mcp__gh__get_issue"]);
    }

    #[test]
    fn a_tool_no_longer_deferred_is_never_loaded() {
        let text = search_text(
            &[
                spec("mcp__gh__get_issue", "Get."),
                spec("mcp__gone__x", "Gone."),
            ],
            "mcp__gone__x,mcp__gh__get_issue",
        );
        let messages = vec![
            calling(&[("s1", TOOL_SEARCH_TOOL_NAME, "{}")]),
            answered("s1", &text),
            calling(&[("b1", "bash", "{}")]),
            answered("b1", "bashsend types into it"),
        ];
        let loads = native_loads(
            &messages,
            &Catalog::new(vec![spec("mcp__gh__get_issue", "Get.")]),
            true,
        );
        assert_eq!(
            loads.get("s1"),
            Some(&Load::Search(vec!["mcp__gh__get_issue".to_string()]))
        );
        assert_eq!(loads.get("b1"), None);
    }

    #[test]
    fn toolcall_stays_offered_while_the_conversation_holds_a_call_to_it() {
        let plain = vec![calling(&[("b1", "bash", "{}")]), answered("b1", "ok")];
        assert!(!holds_tool_call(&plain));
        let wrapped = vec![
            calling(&[(
                "t1",
                TOOL_CALL_TOOL_NAME,
                r#"{"name":"mcp__gh__get_issue","arguments":{}}"#,
            )]),
            answered("t1", "issue 7"),
        ];
        assert!(holds_tool_call(&wrapped));
    }

    #[test]
    fn a_refusal_names_a_tool_search_field() {
        use NativeWire::{Messages, Responses};
        for (wire, status, body) in [
            (
                Messages,
                400,
                r#"{"error":{"message":"Tool reference 'x' not found in available tools"}}"#,
            ),
            (
                Messages,
                400,
                "tools.3.defer_loading: Extra inputs are not permitted",
            ),
            (
                Messages,
                400,
                "At least one tool must have defer_loading=false.",
            ),
            (
                Messages,
                400,
                "messages.2.content.0.tool_result.content.1: unknown type tool_reference",
            ),
            // The live API's answer to a tool result that mixes a text block
            // with references (`docs/tools/tool-search.md` *Answered*):
            // it names neither field, and went unrecognized, so every later
            // request of the session replayed the result and failed alike.
            (
                Messages,
                400,
                r#"{"type":"error","error":{"type":"invalid_request_error","message":"Tool definitions/code execution functions cannot be mixed with other content"},"request_id":"req_011Ci75uMxJDWJUDWHSZk1hp"}"#,
            ),
            (Responses, 422, "Unsupported tool type: tool_search"),
            (Responses, 400, "Invalid value: 'tool_search_output'."),
            (Responses, 400, "Unknown input item type: additional_tools"),
            (Responses, 400, "function_call.namespace is not supported"),
            (
                Responses,
                400,
                r#"{"error":{"message":"Unknown parameter.","param":"input[3].namespace"}}"#,
            ),
        ] {
            assert!(is_native_refusal(wire, status, body), "{status} {body}");
        }
        for (wire, status, body) in [
            (
                Messages,
                400,
                "prompt is too long: 250000 tokens > 200000 maximum",
            ),
            (Messages, 401, "tool_reference: invalid x-api-key"),
            (
                Messages,
                429,
                "rate limited while loading defer_loading tools",
            ),
            (Responses, 500, "tool_search exploded"),
            // A field inside a longer name is that name: an MCP tool's.
            (
                Responses,
                400,
                r#"{"error":{"message":"Invalid schema for function 'mcp__k8s__list_namespace'.","param":"tools[3].parameters"}}"#,
            ),
            (
                Responses,
                400,
                "Invalid schema for function 'mcp__docs__tool_search_api'.",
            ),
            // MCP names keep their hyphens (`mcp::names::normalize_name`).
            (
                Responses,
                400,
                r#"{"error":{"message":"Invalid schema for function 'mcp__k8s__get-namespace'.","param":"tools[3].parameters"}}"#,
            ),
            // A field this wire never sends refuses nothing of ours.
            (Messages, 400, "namespace: field not permitted"),
            (
                Responses,
                400,
                "messages.1: tool_reference is not supported",
            ),
            // A gateway that echoes the request beside its error names our
            // fields without refusing them.
            (
                Messages,
                400,
                r#"{"error":{"message":"prompt is too long"},"request":{"tools":[{"name":"x","defer_loading":true}]}}"#,
            ),
        ] {
            assert!(!is_native_refusal(wire, status, body), "{status} {body}");
        }
    }

    #[test]
    fn a_messages_model_starts_with_its_companions_loaded() {
        // The Messages API refuses a tool result that mixes a text block with
        // `tool_reference` blocks — "Tool definitions/code execution
        // functions cannot be mixed with other content", asked of the live
        // API — and a parent's result that loads its companions is that mix:
        // its text, then a reference per companion. So a Messages model
        // starts one step down, its searches loading natively and its
        // companions riding every request whole (`docs/tools/tool-search.md`
        // *Answered*). Responses loads them with an item of its own.
        use std::sync::atomic::Ordering;
        let levels = NativeLevels::default();
        let level =
            |cfg: &ModelConfig| NativeLevel::from(levels.level_for(cfg).load(Ordering::Relaxed));
        let messages = wire_cfg(
            WireApi::Anthropic,
            "https://api.anthropic.com/v1",
            "claude-haiku-5-5",
        );
        assert_eq!(native_wire(&messages), Some(NativeWire::Messages));
        assert_eq!(level(&messages), NativeLevel::SearchOnly);
        let responses = wire_cfg(WireApi::Responses, "https://api.openai.com/v1", "gpt-5.5");
        assert_eq!(native_wire(&responses), Some(NativeWire::Responses));
        assert_eq!(level(&responses), NativeLevel::Full);
        // A refusal still steps a Messages model down from there, and the
        // level it reached is the one every later read starts at.
        levels
            .level_for(&messages)
            .fetch_max(NativeLevel::Generic.into(), Ordering::Relaxed);
        assert_eq!(level(&messages), NativeLevel::Generic);
    }

    #[test]
    fn a_refused_request_steps_down_once_per_refusal_and_never_up() {
        use NativeLevel::{Full, Generic, SearchOnly};
        assert_eq!(Full.after_refusal(true), SearchOnly);
        assert_eq!(Full.after_refusal(false), Generic);
        assert_eq!(SearchOnly.after_refusal(true), Generic);
        assert_eq!(SearchOnly.after_refusal(false), Generic);
        assert_eq!(Generic.after_refusal(true), Generic);
        for level in [Full, SearchOnly, Generic] {
            assert_eq!(NativeLevel::from(u8::from(level)), level);
        }
        assert!(u8::from(Full) < u8::from(SearchOnly) && u8::from(SearchOnly) < u8::from(Generic));
    }

    #[test]
    fn a_native_render_is_derived_for_a_level_with_something_deferred() {
        let deferred = Arc::new(Catalog::new(vec![
            spec("bashsend", "Type."),
            spec("bashwait", "Wait."),
        ]));
        let messages = vec![
            calling(&[("b1", "bash", "{}")]),
            answered("b1", "bashsend types into it"),
        ];
        let full = NativeRender::derive(&messages, &deferred, NativeLevel::Full)
            .expect("a full level renders natively");
        assert!(full.loads_companions());
        assert!(!full.offers_tool_call);
        let wait = full.spec("bashwait").map(JsonText::value);
        assert_eq!(wait.as_ref().and_then(spec_name), Some("bashwait"));
        assert_eq!(full.spec("bash"), None);
        assert_eq!(
            full.load("b1"),
            Some(&Load::Companions(vec![
                "bashsend".to_string(),
                "bashwait".to_string()
            ]))
        );
        assert!(full.offers(&spec("bash", "Run.")));
        assert!(!full.offers(&tool_call_spec()));

        let search_only = NativeRender::derive(&messages, &deferred, NativeLevel::SearchOnly)
            .expect("a search-only level renders natively");
        assert!(!search_only.loads_companions());
        assert!(NativeRender::derive(&messages, &deferred, NativeLevel::Generic).is_none());
        assert!(
            NativeRender::derive(&messages, &Arc::new(Catalog::default()), NativeLevel::Full)
                .is_none()
        );
    }
}
