//! Tool search's pure core (`docs/tools/tool-search.md`): the deferred tools'
//! catalog, the `toolsearch` query and its ranking, the reminder's listing,
//! the budgets that decide when tools defer, the `toolsearch` and `toolcall`
//! specs, and the `toolcall` unwrap. Nothing here reads a clock, a file or the
//! network; the backend hands it specs and gets back text and names.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::tools::{ToolCallRequest, ToolOutcome, function_spec};
use crate::mcp::parse_wire_name;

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
/// (`docs/context/context-usage.md`).
pub const LISTING_HEADER: &str = "The following tools are deferred: their schemas are not loaded. \
     Call toolsearch with \"select:<name>[,<name>…]\" or keywords to load one before calling it.";

/// The sentence the listing adds when it names an MCP tool.
const LISTING_MCP_NAMES: &str = "An MCP tool's full name is mcp__<server>__<tool>.";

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
/// description, and the Chat Completions spec it would have been offered as.
#[derive(Debug, Clone, PartialEq)]
pub struct DeferredTool {
    pub name: String,
    pub group: String,
    pub short: String,
    pub description: String,
    pub spec: Value,
}

impl DeferredTool {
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
    pub fn new(specs: impl IntoIterator<Item = Value>) -> Self {
        let mut tools: Vec<DeferredTool> = specs
            .into_iter()
            .filter_map(|spec| {
                let function = spec.get("function")?;
                let name = function.get("name")?.as_str()?.to_string();
                if name.is_empty() {
                    return None;
                }
                let description = function
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let (group, short) = match parse_wire_name(&name) {
                    Some((server, tool)) => (server.to_string(), tool.to_string()),
                    None => (BUILTIN_GROUP.to_string(), name.clone()),
                };
                Some(DeferredTool {
                    name,
                    group,
                    short,
                    description,
                    spec,
                })
            })
            .collect();
        tools.sort_by(|a, b| a.name.cmp(&b.name));
        tools.dedup_by(|a, b| a.name == b.name);
        Self { tools }
    }

    /// Whether nothing is deferred.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    /// The error a call to a deferred tool is answered with when it leaves
    /// out an argument the tool's schema requires: the names it left out,
    /// then the schema, so a model that called the tool without loading it
    /// repairs the call in one round. Arguments that don't parse as an
    /// object count as none given. `None` for a complete call, or for a
    /// tool this catalog doesn't hold.
    #[must_use]
    pub fn missing_arguments(&self, call: &ToolCallRequest) -> Option<String> {
        let tool = self.get(&call.name)?;
        let required = tool.spec["function"]["parameters"]["required"].as_array()?;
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

    /// The deferred tool named `name`, by its full wire name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&DeferredTool> {
        self.tools
            .binary_search_by(|tool| tool.name.as_str().cmp(name))
            .ok()
            .map(|at| &self.tools[at])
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

    /// The full names `asked` can mean, case aside: the tool of that full
    /// name, else every tool of that short name.
    fn resolve(&self, asked: &str) -> Vec<String> {
        if let Some(tool) = self
            .tools
            .iter()
            .find(|tool| tool.name.eq_ignore_ascii_case(asked))
        {
            return vec![tool.name.clone()];
        }
        self.tools
            .iter()
            .filter(|tool| tool.short.eq_ignore_ascii_case(asked))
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

/// What a `toolsearch` query found: the full names it loads, in order, the
/// names it didn't know, and each short name more than one server has, with
/// the full names to choose from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Search {
    pub loaded: Vec<String>,
    pub unknown: Vec<String>,
    pub ambiguous: Vec<(String, Vec<String>)>,
}

/// The reminder's section naming every deferred tool, kept within `budget`
/// tokens (`docs/tools/tool-search.md` *The listing*): the built-in tools
/// first, then each server in name order. Over budget, the server with the
/// most tools shrinks to its count and a search hint, then the next, until
/// the section fits; the built-in tools stay named. Empty for an empty
/// catalog.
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
        .map(|(&(_, group), names)| format!("{group}: {}", names.join(", ")))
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
fn shrunk_line(group: &str, count: usize) -> String {
    format!(
        "{group}: {count} {} — toolsearch \"+{group} …\"",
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
/// reminder carries (`docs/context/context-usage.md`). The header's
/// paragraph is skipped, and so is any line that is no group's, such as
/// the reminder's closing tag.
#[must_use]
pub fn listed_groups(section: &str) -> Vec<ListedGroup<'_>> {
    let Some((_, body)) = section.split_once("\n\n") else {
        return Vec::new();
    };
    body.lines()
        .filter_map(|line| {
            let (group, names) = line.split_once(": ")?;
            if group.is_empty() || group.contains(char::is_whitespace) {
                return None;
            }
            let shrunk = names
                .split_once(' ')
                .and_then(|(count, _)| count.parse::<usize>().ok())
                .filter(|&count| line == shrunk_line(group, count));
            let tools = shrunk.unwrap_or_else(|| names.split(", ").count());
            Some(ListedGroup { group, tools, line })
        })
        .collect()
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
    specs: Vec<Value>,
    window: Option<usize>,
    mode: ToolSearchMode,
) -> (Vec<Value>, Catalog) {
    let defer = match mode {
        ToolSearchMode::Off => false,
        ToolSearchMode::On => true,
        ToolSearchMode::Auto => {
            let tokens: usize = specs
                .iter()
                .map(|spec| crate::tokens::estimate(&spec.to_string()))
                .sum();
            should_defer(tokens, window)
        }
    };
    if defer {
        (Vec::new(), Catalog::new(specs))
    } else {
        (specs, Catalog::default())
    }
}

/// A `toolsearch` call against `catalog` (`docs/tools/tool-search.md`
/// *`toolsearch`*): the cell says what it loaded and the model reads
/// [`result_text`], the schemas inline with `inline_schemas`. Nothing runs,
/// so nothing asks: the `skill` tool's rule. A `max_results` the model sent
/// as a string is read too, and anything else unreadable is the default.
#[must_use]
pub fn run_tool_search(
    catalog: &Catalog,
    call: &ToolCallRequest,
    inline_schemas: bool,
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
    let search = catalog.search(query, max_results);
    let (display, context) = result_text(catalog, &search, inline_schemas);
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
/// string are parsed; missing ones are an empty object.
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
        .ok_or_else(|| {
            format!("{TOOL_CALL_TOOL_NAME} needs the deferred tool's full name in \"name\".")
        })?;
    // The two search tools, and the tools a round runs its own way (the
    // `agent` launches, the task tools), are only ever called directly.
    if name == TOOL_CALL_TOOL_NAME
        || name == TOOL_SEARCH_TOOL_NAME
        || name == super::tools::AGENT_TOOL_NAME
        || crate::tasks::is_task_tool(name)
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
        name: name.to_string(),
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

/// The schemas of `tools` as the generic wires carry them: one
/// `<function>` line each, a tool's Chat Completions `function` object as
/// JSON, inside `<functions>`.
fn functions_block<'a>(tools: impl IntoIterator<Item = &'a DeferredTool>) -> String {
    let mut block = String::from("<functions>");
    for tool in tools {
        block.push_str(&format!("\n<function>{}</function>", tool.spec["function"]));
    }
    block.push_str("\n</functions>");
    block
}

/// A `toolsearch` result: the cell's one line and the text the model reads.
/// With `inline_schemas`, the generic wires' form, the model's text carries
/// each loaded tool's schema; without it the wire loads them its own way.
/// Names the search couldn't resolve are said after what it loaded.
#[must_use]
pub fn result_text(catalog: &Catalog, search: &Search, inline_schemas: bool) -> (String, String) {
    let count = search.loaded.len();
    let (display, mut context) = if count == 0 {
        let hint = if search.unknown.is_empty() && search.ambiguous.is_empty() {
            " The deferred tools are listed by name in the system reminder."
        } else {
            ""
        };
        (
            "No matching tools".to_string(),
            format!("No tool loaded.{hint}"),
        )
    } else {
        let shorts: Vec<&str> = search
            .loaded
            .iter()
            .map(|name| {
                catalog
                    .get(name)
                    .map_or(name.as_str(), |tool| tool.short.as_str())
            })
            .collect();
        let display = format!(
            "Loaded {count} {}: {}",
            tools_noun(count),
            shorts.join(", ")
        );
        let context = if inline_schemas {
            let mut text = if count == 1 {
                format!(
                    "Loaded 1 tool. Call it through {TOOL_CALL_TOOL_NAME}, with its full name \
                     and arguments that match its schema."
                )
            } else {
                format!(
                    "Loaded {count} tools. Call them through {TOOL_CALL_TOOL_NAME}, with their \
                     full names and arguments that match their schemas."
                )
            };
            text.push('\n');
            text.push_str(&functions_block(
                search.loaded.iter().filter_map(|name| catalog.get(name)),
            ));
            text
        } else {
            let pronoun = if count == 1 { "it" } else { "them" };
            format!(
                "Loaded {count} {}: {}. Call {pronoun} directly.",
                tools_noun(count),
                search.loaded.join(", ")
            )
        };
        (display, context)
    };
    for (asked, names) in &search.ambiguous {
        context.push_str(&format!(
            "\n\"{asked}\" names more than one tool: {}. Select one by its full name.",
            names.join(", ")
        ));
    }
    for asked in &search.unknown {
        context.push_str(&format!("\nNo deferred tool is named \"{asked}\"."));
        let nearest = catalog.nearest(asked);
        if !nearest.is_empty() {
            context.push_str(&format!(" Nearest names: {}.", nearest.join(", ")));
        }
    }
    (display, context)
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
             calling it. An MCP tool's full name is mcp__<server>__<tool>.\n\
             \n\
             builtin: bashsend\n\
             github: create_issue, create_pull_request, get_issue, list_commits\n\
             linear: create_issue, list_projects"
        );
    }

    #[test]
    fn a_listing_of_builtins_alone_leaves_out_the_mcp_sentence() {
        let only = Catalog::new([spec("bashsend", ""), spec("bashwait", "")]);
        assert_eq!(
            listing(&only, 4_000),
            "The following tools are deferred: their schemas are not loaded. Call \
             toolsearch with \"select:<name>[,<name>…]\" or keywords to load one before \
             calling it.\n\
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
                 github: 4 tools — toolsearch \"+github …\"\n\
                 linear: create_issue, list_projects"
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
                 github: 4 tools — toolsearch \"+github …\"\n\
                 linear: 4 tools — toolsearch \"+linear …\""
            ),
            "{shrunk}"
        );
    }

    #[test]
    fn a_server_whose_hint_saves_nothing_keeps_its_names() {
        let shrunk = listing(&catalog(), 1);
        assert!(
            shrunk.ends_with(
                "github: 4 tools — toolsearch \"+github …\"\n\
                 linear: create_issue, list_projects"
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
        let more = specs().into_iter().chain([
            spec("mcp__linear__update_issue", ""),
            spec("mcp__linear__list_teams", ""),
        ]);
        let shrunk = format!("{}\n</system-reminder>", listing(&Catalog::new(more), 1));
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
                    line: "github: 4 tools — toolsearch \"+github …\"",
                },
                ListedGroup {
                    group: "linear",
                    tools: 4,
                    line: "linear: 4 tools — toolsearch \"+linear …\"",
                },
            ]
        );
        let full = listing(&catalog(), 4_000);
        let counts: Vec<(&str, usize)> = listed_groups(&full)
            .iter()
            .map(|listed| (listed.group, listed.tools))
            .collect();
        assert_eq!(counts, [("builtin", 1), ("github", 4), ("linear", 2)]);
        assert!(listed_groups("").is_empty());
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
        let (display, context) = result_text(&catalog, &search, true);
        assert_eq!(display, "Loaded 1 tool: get_issue");
        let spec = &catalog.get("mcp__github__get_issue").expect("listed").spec["function"];
        assert_eq!(
            context,
            format!(
                "Loaded 1 tool. Call it through toolcall, with its full name and arguments \
                 that match its schema.\n<functions>\n<function>{spec}</function>\n</functions>"
            )
        );
    }

    #[test]
    fn a_native_result_names_what_it_loaded_without_schemas() {
        let catalog = catalog();
        let search = catalog.search("select:mcp__github__get_issue,bashsend", 5);
        let (display, context) = result_text(&catalog, &search, false);
        assert_eq!(display, "Loaded 2 tools: get_issue, bashsend");
        assert_eq!(
            context,
            "Loaded 2 tools: mcp__github__get_issue, bashsend. Call them directly."
        );
    }

    #[test]
    fn a_result_says_which_names_it_did_not_know_or_could_not_tell_apart() {
        let catalog = catalog();
        let search = catalog.search("select:create_issue,delete_repo", 5);
        let (display, context) = result_text(&catalog, &search, true);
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
        let (_, context) = result_text(&catalog, &search, true);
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

    #[test]
    fn a_keyword_search_that_found_nothing_points_back_at_the_listing() {
        let catalog = catalog();
        let (display, context) = result_text(&catalog, &catalog.search("kubernetes", 5), true);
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

    fn search_call(arguments: &str) -> ToolCallRequest {
        ToolCallRequest {
            id: "call_3".to_string(),
            name: TOOL_SEARCH_TOOL_NAME.to_string(),
            arguments: arguments.to_string(),
        }
    }

    #[test]
    fn mcp_schemas_within_the_budget_stay_loaded() {
        let (loaded, deferred) = defer_mcp(mcp_specs(), None, ToolSearchMode::Auto);
        assert_eq!(loaded, mcp_specs());
        assert!(deferred.is_empty());
    }

    #[test]
    fn mcp_schemas_past_the_budget_all_defer() {
        // A 1,000-token window holds 50 tokens of schemas: six tools
        // outgrow it.
        let (loaded, deferred) = defer_mcp(mcp_specs(), Some(1_000), ToolSearchMode::Auto);
        assert!(loaded.is_empty(), "{loaded:?}");
        for spec in mcp_specs() {
            let name = spec["function"]["name"].as_str().unwrap_or_default();
            assert_eq!(deferred.get(name).map(|tool| &tool.spec), Some(&spec));
        }
    }

    #[test]
    fn the_mode_decides_whether_mcp_schemas_defer() {
        // docs/tools/tool-search.md *When tools defer*: `on` defers every
        // MCP tool, even within the budget, and `off` none, even past it.
        let (loaded, deferred) = defer_mcp(mcp_specs(), None, ToolSearchMode::On);
        assert!(loaded.is_empty(), "{loaded:?}");
        for spec in mcp_specs() {
            let name = spec["function"]["name"].as_str().unwrap_or_default();
            assert!(deferred.get(name).is_some(), "{name} is not deferred");
        }
        let (loaded, deferred) = defer_mcp(mcp_specs(), Some(1_000), ToolSearchMode::Off);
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
            defer_mcp(specs.clone(), Some(window), ToolSearchMode::Auto)
                .1
                .is_empty(),
            "at it"
        );
        assert!(
            !defer_mcp(specs, Some(window - 100), ToolSearchMode::Auto)
                .1
                .is_empty(),
            "past it"
        );
    }

    #[test]
    fn a_search_call_loads_what_its_query_names_with_the_schemas_as_text() {
        let catalog = catalog();
        let outcome = run_tool_search(
            &catalog,
            &search_call(r#"{"query": "select:mcp__github__get_issue"}"#),
            true,
        );
        assert!(outcome.ok);
        assert_eq!(outcome.output, "Loaded 1 tool: get_issue");
        let context = outcome.context.expect("the model reads the schema");
        assert!(
            context.contains("\"name\":\"mcp__github__get_issue\""),
            "{context}"
        );
        assert!(context.contains("toolcall"), "{context}");
    }

    #[test]
    fn a_search_call_keeps_to_its_max_results() {
        let outcome = run_tool_search(
            &catalog(),
            &search_call(r#"{"query": "issue", "max_results": 1}"#),
            true,
        );
        assert_eq!(
            outcome.output.matches(", ").count(),
            0,
            "{}",
            outcome.output
        );
        assert!(
            outcome.output.starts_with("Loaded 1 tool: "),
            "{}",
            outcome.output
        );
    }

    #[test]
    fn a_search_call_without_a_query_is_refused_with_why() {
        let outcome = run_tool_search(&catalog(), &search_call("{}"), true);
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
}
