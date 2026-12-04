//! Tool search — deferred tool schemas, loaded on demand
//! (`docs/tools/tool-search.md`).
//!
//! A request carries the schema of every tool it offers, and most of them
//! are for tools a conversation never calls. This module holds the
//! **deferrable** ones back ([`is_deferrable`]: every MCP tool, and three
//! built-in families) — once they are large enough to be worth it, in the
//! default [`ToolSearchMode::Auto`] ([`defers`]) — offers their names in a
//! `<system-reminder>` listing
//! ([`DeferredTools::listing`], [`deferred_section`]) and gives the model one
//! small tool, `toolsearch` ([`tool_search_spec`]), that loads the ones it
//! needs ([`DeferredTools::run`]).
//!
//! What a conversation has loaded is **derived, never stored**:
//! [`DeferredTools::loaded`] reads the messages a round sends, so a resume,
//! a rewind, a compaction and a subagent all agree with no state to carry,
//! and the tools a round offers ([`DeferredTools::loaded_specs`]) are a pure
//! function of the conversation it sends.
//!
//! Pure and unit-tested — the backend wires it into each round
//! (`llm::backend`).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use super::tools::{self, ToolCallRequest, ToolOutcome};
use super::{ChatMessage, ContentPart, MessageContent};
use crate::context::{ContextMessage, ContextRole};

/// The tool's wire name — one lowercase word, the repo's convention, and
/// **not** `tool_search`, which the Responses API and xAI reserve.
pub const TOOL_SEARCH_TOOL: &str = "toolsearch";

/// The display name its cell header shows, and the name a hook matcher or an
/// agent file's `tools:` writes (Claude Code's spelling).
pub const TOOL_SEARCH_DISPLAY: &str = "ToolSearch";

/// How many keyword matches a search loads when the call names no number.
pub const DEFAULT_MAX_RESULTS: usize = 5;

/// The most keyword matches one search may load — each one joins every
/// later request of the conversation.
pub const MAX_RESULTS_CAP: usize = 20;

/// The line of a `toolsearch` result that names what it loaded — the one
/// [`loaded_names`] reads back.
pub const LOADED_PREFIX: &str = "Loaded: ";

/// The deferred-tools section's header inside the `<system-reminder>`.
pub const DEFERRED_LISTING_HEADER: &str = "The following deferred tools are available through \
     toolsearch. Their schemas are not loaded: load the ones you need with toolsearch (query \
     \"select:<name>[,<name>...]\") before you call them.";

/// The line a result that loaded something closes on.
const LOADED_CLOSING: &str = "They are in your tool list now — call them directly.";

/// Where a result that loaded nothing points the model.
const NOTHING_LOADED_GUIDANCE: &str = "The deferred tools are listed in the system-reminder: \
     select one by name, or try other keywords.";

/// How much of an MCP tool's description its listing row keeps.
const LISTING_DESCRIPTION_CHARS: usize = 80;

/// How many loaded names the cell spells out before it counts the rest.
const CELL_NAMES_SHOWN: usize = 8;

/// BM25's term-frequency saturation and length normalisation — the usual
/// values (Codex's `bm25` crate defaults).
const BM25_K1: f64 = 1.2;
const BM25_B: f64 = 0.75;

/// How much a term counts by where it is found: the tool's own name most,
/// then its server and a family's curated keywords, then its description and
/// parameter names.
const NAME_WEIGHT: f64 = 3.0;
const SERVER_WEIGHT: f64 = 2.0;
const KEYWORD_WEIGHT: f64 = 2.0;
const TEXT_WEIGHT: f64 = 1.0;

/// Words that say nothing about what a tool does, dropped from documents and
/// queries alike.
const STOP_WORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "for", "from", "in", "is", "it", "its", "of",
    "on", "or", "that", "the", "this", "to", "with", "you", "your",
];

/// The variable that seeds the `/settings` **Tool search** row for a run.
pub const TOOL_SEARCH_ENV: &str = "ALTER_ZERO_TOOL_SEARCH";

/// `auto` defers once the deferrable schemas reach this share of the model's
/// context window — Claude Code's own `auto` line…
pub const AUTO_THRESHOLD_PERCENT: u64 = 10;

/// …or this many tokens, whichever is smaller: a schema is paid for on every
/// request, however much room the window has left.
pub const AUTO_THRESHOLD_MAX_TOKENS: u64 = 10_000;

/// The window [`auto_threshold`] assumes when the model's is unknown.
pub const ASSUMED_WINDOW: u64 = 128_000;

/// The `/settings` **Tool search** row's three values (`docs/tools/tool-search.md`
/// *When anything waits*).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolSearchMode {
    /// Defer once the deferrable schemas are large enough to be worth what a
    /// load costs ([`auto_threshold`]): on most wires a load changes the
    /// `tools` array, and the request after it reads its prompt uncached.
    #[default]
    Auto,
    /// Defer whatever can be deferred.
    On,
    /// Defer nothing — every request as it was before the feature.
    Off,
}

impl ToolSearchMode {
    /// The value column's text — and the saved spelling.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::On => "on",
            Self::Off => "off",
        }
    }

    /// The value after this one in the row's cycle.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Auto => Self::On,
            Self::On => Self::Off,
            Self::Off => Self::Auto,
        }
    }

    /// [`TOOL_SEARCH_ENV`]'s grammar: `auto`, `on`/`true`/`1`/`yes`,
    /// `off`/`false`/`0`/`no`, in any case, around any whitespace — `None`
    /// for anything else.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "on" | "true" | "1" | "yes" => Some(Self::On),
            "off" | "false" | "0" | "no" => Some(Self::Off),
            _ => None,
        }
    }
}

/// Read leniently, since one value that fails to read takes the whole
/// settings file it sits in with it: a flag (the row was once a switch)
/// reads as the mode it meant, and a word this build does not know as the
/// default.
impl<'de> Deserialize<'de> for ToolSearchMode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Saved {
            Flag(bool),
            Word(String),
        }
        Ok(match Saved::deserialize(deserializer)? {
            Saved::Flag(true) => Self::On,
            Saved::Flag(false) => Self::Off,
            Saved::Word(word) => Self::parse(&word).unwrap_or_default(),
        })
    }
}

/// The size `auto` defers at: [`AUTO_THRESHOLD_PERCENT`] of `window`, at
/// most [`AUTO_THRESHOLD_MAX_TOKENS`] — an unknown window counting as
/// [`ASSUMED_WINDOW`].
#[must_use]
pub fn auto_threshold(window: Option<u64>) -> u64 {
    (window
        .unwrap_or(ASSUMED_WINDOW)
        .saturating_mul(AUTO_THRESHOLD_PERCENT)
        / 100)
        .min(AUTO_THRESHOLD_MAX_TOKENS)
}

/// The estimated tokens the deferrable specs among `specs` add to every
/// request, serialized as sent.
#[must_use]
pub fn deferrable_tokens(specs: &[Value]) -> u64 {
    specs
        .iter()
        .filter(|spec| is_deferrable(spec_name(spec)))
        .map(|spec| u64::try_from(crate::tokens::estimate(&spec.to_string())).unwrap_or(u64::MAX))
        .fold(0, u64::saturating_add)
}

/// Whether `mode` holds back the deferrable tools among `specs` for a model
/// whose window is `window`: never when off, whenever there are any when
/// on, and — `auto` — once they reach [`auto_threshold`], so a small set is
/// sent exactly as it was.
#[must_use]
pub fn defers(mode: ToolSearchMode, specs: &[Value], window: Option<u64>) -> bool {
    match mode {
        ToolSearchMode::Off => false,
        ToolSearchMode::On => specs.iter().any(|spec| is_deferrable(spec_name(spec))),
        ToolSearchMode::Auto => {
            let size = deferrable_tokens(specs);
            size > 0 && size >= auto_threshold(window)
        }
    }
}

/// A built-in family: tools that only make sense together, so they load
/// together — one load is one change to what every later request carries.
struct Family {
    /// The members, in the order the session offers them.
    members: &'static [&'static str],
    /// The listing row's text after the names.
    summary: &'static str,
    /// Words a keyword search should find the family by beyond its own text
    /// (Codex gives its deferred built-ins the same kind of list).
    keywords: &'static str,
}

/// The three built-in families tool search defers (`docs/tools/tool-search.md`
/// *What is deferred*). The task tools are not one of them: the live
/// checklist is the session's planning surface, and a model that is not
/// shown the tools does not think to plan.
const FAMILIES: [Family; 3] = [
    Family {
        members: &[
            tools::BASH_SEND_TOOL,
            tools::BASH_WAIT_TOOL,
            tools::BASH_KILL_TOOL,
            tools::BASH_LIST_TOOL,
        ],
        summary: "answer, wait on, stop or list a command bash left running",
        keywords: "session interactive prompt input type answer password running background \
                   wait stop kill list",
    },
    Family {
        members: &[
            tools::AGENT_SEND_TOOL,
            tools::AGENT_OUTPUT_TOOL,
            tools::AGENT_KILL_TOOL,
            tools::AGENT_LIST_TOOL,
        ],
        summary: "message, check on, stop or list the agents you launched",
        keywords: "agent subagent message send output result progress wait stop kill list",
    },
    Family {
        members: &[super::imagegen::IMAGEGEN_TOOL_NAME],
        summary: "make or edit an image",
        keywords: "image picture photo illustration generate draw create edit",
    },
];

/// Is `name` the `toolsearch` tool?
#[must_use]
pub fn is_tool_search(name: &str) -> bool {
    name == TOOL_SEARCH_TOOL
}

/// Whether tool search holds `name` back until the model loads it: every
/// MCP tool, and every member of a built-in family.
#[must_use]
pub fn is_deferrable(name: &str) -> bool {
    crate::mcp::is_mcp_tool(name) || family_of(name).is_some()
}

/// The built-in family `name` belongs to — the tools that load together —
/// `None` for anything else.
#[must_use]
pub fn family_of(name: &str) -> Option<&'static [&'static str]> {
    family(name).map(|family| family.members)
}

fn family(name: &str) -> Option<&'static Family> {
    FAMILIES
        .iter()
        .find(|family| family.members.contains(&name))
}

/// The `toolsearch` tool definition — short, since it rides every request
/// (`docs/tools/tool-search.md` *What the model is told*).
#[must_use]
pub fn tool_search_spec() -> Value {
    tools::function_spec(
        TOOL_SEARCH_TOOL,
        "Load deferred tools — the ones listed by name in the system-reminder — into your tool \
         list so you can call them. They stay loaded for the rest of the conversation; load all \
         you need in one call.",
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "\"select:<name>[,<name>...]\" loads tools by name; keywords \
                        find tools by what they do (a +word must match)."
                },
                "max_results": {
                    "type": "integer",
                    "description": "How many keyword matches to load (default 5)."
                }
            },
            "required": ["query"],
            "additionalProperties": false
        }),
    )
}

/// The deferred-tools section of the `<system-reminder>`: the header over
/// the listing, empty when there is no listing.
#[must_use]
pub fn deferred_section(listing: &str) -> String {
    let listing = listing.trim();
    if listing.is_empty() {
        return String::new();
    }
    format!("{DEFERRED_LISTING_HEADER}\n\n{listing}")
}

/// The tool names a `toolsearch` result loaded — its [`LOADED_PREFIX`] line,
/// split. Empty for a result that loaded nothing.
#[must_use]
pub fn loaded_names(result: &str) -> Vec<&str> {
    result
        .lines()
        .find_map(|line| line.strip_prefix(LOADED_PREFIX))
        .map(|names| {
            names
                .split(',')
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// What a failed call of a deferred tool the round had not loaded adds to
/// the model-facing text — Claude Code's schema-not-sent hint, with the
/// difference that the tool is loaded by the call itself
/// (`docs/tools/tool-search.md` *A call to a tool that was never loaded*).
#[must_use]
pub fn not_loaded_hint(name: &str) -> String {
    format!(
        "{name} was called before its schema was loaded, so its parameters were guessed. It is \
         in your tool list now — check them there and call it again."
    )
}

/// The deferred tools a derived context has loaded — [`DeferredTools::loaded`]
/// over the app's [`ContextMessage`]s, for the `/context` page, with the
/// catalog given as a membership test.
#[must_use]
pub fn loaded_from_context(
    messages: &[ContextMessage],
    is_deferred: &dyn Fn(&str) -> bool,
) -> BTreeSet<String> {
    derive(
        messages.iter().filter_map(|message| match message.role {
            ContextRole::Assistant if !message.tool_calls.is_empty() => Some(Step::Calls(
                message
                    .tool_calls
                    .iter()
                    .map(|call| {
                        (
                            call.id.as_str(),
                            call.name.as_str(),
                            call.arguments.as_str(),
                        )
                    })
                    .collect(),
            )),
            ContextRole::Tool => message.tool_call_id.as_deref().map(|id| Step::Result {
                id,
                text: Cow::Borrowed(message.text.as_str()),
            }),
            ContextRole::User => Some(Step::User(Cow::Borrowed(message.text.as_str()))),
            _ => None,
        }),
        is_deferred,
    )
    .into_keys()
    .collect()
}

/// How a deferred tool first came to be loaded (`docs/tools/tool-search.md`
/// *What each round sends*), which decides where the native Anthropic wire
/// renders its schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadedBy {
    /// A `toolsearch` result's [`LOADED_PREFIX`] line named it, which that
    /// wire turns into the reference its schema renders at.
    Search,
    /// A call, or a family loading by itself: nothing references it.
    Other,
}

/// One thing the loaded-set derivation reads from a conversation.
enum Step<'a> {
    /// An assistant message's calls: id, name, arguments.
    Calls(Vec<(&'a str, &'a str, &'a str)>),
    /// A tool result, answering the call `id`.
    Result { id: &'a str, text: Cow<'a, str> },
    /// A user-role text — a background notice among them.
    User(Cow<'a, str>),
}

/// Which calls' results the derivation reads.
#[derive(Clone, Copy)]
enum Awaited {
    Search,
    Bash,
}

/// The deferred tools a conversation has loaded (`docs/tools/tool-search.md` *What
/// is loaded*): what its `toolsearch` results loaded, every deferred tool it
/// called, and the families that load by themselves — each pulling in its
/// family, and all of it limited to what `is_deferred` holds now. Each keeps
/// the route that loaded it first, so a later one never moves it.
fn derive<'a>(
    steps: impl IntoIterator<Item = Step<'a>>,
    is_deferred: &dyn Fn(&str) -> bool,
) -> BTreeMap<String, LoadedBy> {
    let mut loaded = BTreeMap::new();
    let load = |name: &str, by: LoadedBy, loaded: &mut BTreeMap<String, LoadedBy>| {
        let members = family_of(name).unwrap_or(std::slice::from_ref(&name));
        for &member in members {
            if is_deferred(member) && !loaded.contains_key(member) {
                loaded.insert(member.to_string(), by);
            }
        }
    };
    let mut awaited: HashMap<&str, Awaited> = HashMap::new();
    for step in steps {
        match step {
            Step::Calls(calls) => {
                for (id, name, arguments) in calls {
                    match name {
                        TOOL_SEARCH_TOOL => {
                            awaited.insert(id, Awaited::Search);
                        }
                        "bash" => {
                            awaited.insert(id, Awaited::Bash);
                        }
                        // An agent launched: its companions are what the
                        // result tells the model to use.
                        tools::AGENT_TOOL_NAME => {
                            load(tools::AGENT_SEND_TOOL, LoadedBy::Other, &mut loaded);
                        }
                        // The imagegen skill tells its reader to call the tool.
                        crate::skills::SKILL_TOOL_NAME
                            if skill_named(arguments).as_deref()
                                == Some(super::imagegen::IMAGEGEN_TOOL_NAME) =>
                        {
                            load(
                                super::imagegen::IMAGEGEN_TOOL_NAME,
                                LoadedBy::Other,
                                &mut loaded,
                            );
                        }
                        _ => {}
                    }
                    // A tool the history calls is declared to the provider,
                    // whatever route it took there.
                    load(name, LoadedBy::Other, &mut loaded);
                }
            }
            Step::Result { id, text } => match awaited.remove(id) {
                Some(Awaited::Search) => {
                    for name in loaded_names(&text) {
                        load(name, LoadedBy::Search, &mut loaded);
                    }
                }
                Some(Awaited::Bash) if leaves_session(&text) => {
                    load(tools::BASH_SEND_TOOL, LoadedBy::Other, &mut loaded);
                }
                _ => {}
            },
            Step::User(text) => {
                if announces_waiting_session(&text) {
                    load(tools::BASH_SEND_TOOL, LoadedBy::Other, &mut loaded);
                }
            }
        }
    }
    loaded
}

/// Whether a `bash` result leaves a session alive — the frame of one still
/// running, or a background launch or handoff naming the session it runs as
/// (`llm::exec`'s launch texts).
fn leaves_session(result: &str) -> bool {
    let running = result
        .lines()
        .next()
        .and_then(crate::pty::report::parse_frame)
        .is_some_and(|frame| matches!(frame, crate::pty::report::Frame::Running { .. }));
    running || result.contains(" as session ")
}

/// Whether a user-role text carries a background session's waiting notice
/// (`app::BackgroundNotice::context_text`) — merged texts included, so it is
/// looked for line by line.
fn announces_waiting_session(text: &str) -> bool {
    text.lines().any(|line| {
        line.starts_with("[background] Background command")
            && line.contains("is waiting for input (session ")
    })
}

/// The skill a `skill` call's arguments name.
fn skill_named(arguments: &str) -> Option<String> {
    serde_json::from_str::<Value>(arguments.trim())
        .ok()?
        .get("skill")?
        .as_str()
        .map(|name| name.trim().to_string())
}

/// A message's text, with any image parts dropped.
fn message_text(content: &MessageContent) -> Cow<'_, str> {
    match content {
        MessageContent::Text(text) => Cow::Borrowed(text),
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

/// A spec's wire name.
fn spec_name(spec: &Value) -> &str {
    spec["function"]["name"].as_str().unwrap_or_default()
}

/// A spec's description.
fn spec_description(spec: &Value) -> &str {
    spec["function"]["description"].as_str().unwrap_or_default()
}

/// A session's tool set split for tool search: the deferred specs (the
/// **catalog**, in the order the session offered them) and the names of the
/// ones every request carries. Cheap to clone — both halves are shared.
#[derive(Debug, Clone, Default)]
pub struct DeferredTools {
    catalog: Arc<[Value]>,
    eager: Arc<[String]>,
}

/// The arguments a `toolsearch` call takes.
#[derive(Deserialize)]
struct SearchArgs {
    query: String,
    #[serde(default, deserialize_with = "tools::lenient::count_usize")]
    max_results: Option<usize>,
}

/// What one search found, before it is worded.
#[derive(Default)]
struct Found {
    /// The deferred tools to load, families expanded.
    loaded: BTreeSet<String>,
    /// Names the query gave that every request already carries.
    already: Vec<String>,
    /// Names the query gave that are no tool here.
    unknown: Vec<String>,
}

impl DeferredTools {
    /// Split `specs` into what every request carries — the specs tool search
    /// never defers, with `toolsearch` appended when anything was deferred —
    /// and the catalog of the rest. Both keep the order `specs` had.
    #[must_use]
    pub fn split(specs: Vec<Value>) -> (Vec<Value>, Self) {
        let (deferred, mut eager): (Vec<Value>, Vec<Value>) = specs
            .into_iter()
            .partition(|spec| is_deferrable(spec_name(spec)));
        if deferred.is_empty() {
            return (eager, Self::default());
        }
        if !eager.iter().any(|spec| is_tool_search(spec_name(spec))) {
            eager.push(tool_search_spec());
        }
        let names: Vec<String> = eager
            .iter()
            .map(|spec| spec_name(spec).to_string())
            .collect();
        (
            eager,
            Self {
                catalog: deferred.into(),
                eager: names.into(),
            },
        )
    }

    /// Whether nothing is deferred.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.catalog.is_empty()
    }

    /// How many tools are deferred.
    #[must_use]
    pub fn len(&self) -> usize {
        self.catalog.len()
    }

    /// The deferred specs, in catalog order.
    #[must_use]
    pub fn specs(&self) -> &[Value] {
        &self.catalog
    }

    /// The deferred tools' names, in catalog order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.catalog.iter().map(spec_name)
    }

    /// Whether `name` is in the catalog.
    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.names().any(|deferred| deferred == name)
    }

    /// The deferred tools `messages` has loaded.
    #[must_use]
    pub fn loaded(&self, messages: &[ChatMessage]) -> BTreeSet<String> {
        self.loaded_by(messages).into_keys().collect()
    }

    /// The deferred tools `messages` has loaded, each with the route that
    /// loaded it first.
    #[must_use]
    pub fn loaded_by(&self, messages: &[ChatMessage]) -> BTreeMap<String, LoadedBy> {
        derive(
            messages
                .iter()
                .filter_map(|message| match message.role.as_str() {
                    "assistant" if !message.tool_calls.is_empty() => Some(Step::Calls(
                        message
                            .tool_calls
                            .iter()
                            .map(|call| {
                                (
                                    call.id.as_str(),
                                    call.function.name.as_str(),
                                    call.function.arguments.as_str(),
                                )
                            })
                            .collect(),
                    )),
                    "tool" => message.tool_call_id.as_deref().map(|id| Step::Result {
                        id,
                        text: message_text(&message.content),
                    }),
                    "user" => Some(Step::User(message_text(&message.content))),
                    _ => None,
                }),
            &|name| self.contains(name),
        )
    }

    /// The specs of `loaded`, in catalog order — so a given set serializes the
    /// same bytes whichever order it was loaded in.
    #[must_use]
    pub fn loaded_specs(&self, loaded: &BTreeSet<String>) -> Vec<Value> {
        self.catalog
            .iter()
            .filter(|spec| loaded.contains(spec_name(spec)))
            .cloned()
            .collect()
    }

    /// Run one `toolsearch` call (`docs/tools/tool-search.md` *The query*, *The
    /// answer*). `pending` names the MCP servers still connecting, which a
    /// search that found nothing mentions.
    #[must_use]
    pub fn run(&self, call: &ToolCallRequest, pending: &[String]) -> ToolOutcome {
        // Tool search off, or nothing to defer: the model is offered every
        // tool already, and no listing names anything to load.
        if self.is_empty() {
            return ToolOutcome::error(
                "Nothing is deferred in this session: every tool is already in your tool list.",
            );
        }
        let args: SearchArgs = match tools::parse_args(&call.arguments) {
            Ok(args) => args,
            Err(err) => return ToolOutcome::error(format!("Invalid toolsearch arguments: {err}")),
        };
        let query = args.query.trim();
        if query.is_empty() {
            return ToolOutcome::error(
                "The query is empty: give \"select:<name>\" or keywords describing the tool",
            );
        }
        let max = args
            .max_results
            .unwrap_or(DEFAULT_MAX_RESULTS)
            .clamp(1, MAX_RESULTS_CAP);
        let (found, by_name) = self.find(query, max);
        self.answer(query, &found, by_name, pending)
    }

    /// What `query` names or matches, and whether it named its tools
    /// (`select:`, a bare name) rather than searching for them.
    fn find(&self, query: &str, max: usize) -> (Found, bool) {
        if let Some(rest) = strip_prefix_ignore_case(query, "select:") {
            return (self.select(rest.split(',')), true);
        }
        let single = !query.contains(char::is_whitespace);
        if single && self.resolve(query).is_some() {
            return (self.select(std::iter::once(query)), true);
        }
        // A wire name keeps its server's and tool's case
        // (`mcp::normalize_name`), so the prefix matches without it, as a
        // name does in `resolve`.
        if single && strip_prefix_ignore_case(query, crate::mcp::MCP_TOOL_PREFIX).is_some() {
            let names: Vec<&str> = self
                .names()
                .filter(|name| strip_prefix_ignore_case(name, query).is_some())
                .take(max)
                .collect();
            return (self.load_all(names), false);
        }
        let ranked = self.rank(query, max);
        (self.load_all(ranked), false)
    }

    /// Resolve each name of a `select:`.
    fn select<'q>(&self, names: impl Iterator<Item = &'q str>) -> Found {
        let mut found = Found::default();
        for name in names.map(str::trim).filter(|name| !name.is_empty()) {
            match self.resolve(name) {
                Some(Resolved::Deferred(wire)) => self.load_into(wire, &mut found.loaded),
                Some(Resolved::Eager(wire)) => {
                    if !found.already.iter().any(|seen| seen == wire) {
                        found.already.push(wire.to_string());
                    }
                }
                None => {
                    if !found.unknown.iter().any(|seen| seen == name) {
                        found.unknown.push(name.to_string());
                    }
                }
            }
        }
        found
    }

    /// The tool `name` means: a deferred tool or an eager one, matched
    /// case-insensitively (so a display name like `AgentSend` finds
    /// `agentsend`), or — for an MCP tool — by its own tool part when exactly
    /// one server has it.
    fn resolve(&self, name: &str) -> Option<Resolved<'_>> {
        if let Some(wire) = self.names().find(|wire| wire.eq_ignore_ascii_case(name)) {
            return Some(Resolved::Deferred(wire));
        }
        if let Some(wire) = self
            .eager
            .iter()
            .find(|wire| wire.eq_ignore_ascii_case(name))
        {
            return Some(Resolved::Eager(wire));
        }
        let mut by_tool = self.names().filter(|wire| {
            crate::mcp::parse_wire_name(wire)
                .is_some_and(|(_, tool)| tool.eq_ignore_ascii_case(name))
        });
        match (by_tool.next(), by_tool.next()) {
            (Some(wire), None) => Some(Resolved::Deferred(wire)),
            _ => None,
        }
    }

    /// Load `names`, each pulling in its family.
    fn load_all<'n>(&self, names: impl IntoIterator<Item = &'n str>) -> Found {
        let mut found = Found::default();
        for name in names {
            self.load_into(name, &mut found.loaded);
        }
        found
    }

    /// Load `name` into `loaded` — its family whole, limited to the catalog.
    fn load_into(&self, name: &str, loaded: &mut BTreeSet<String>) {
        match family_of(name) {
            Some(members) => {
                for member in members.iter().filter(|member| self.contains(member)) {
                    loaded.insert((*member).to_string());
                }
            }
            None => {
                if self.contains(name) {
                    loaded.insert(name.to_string());
                }
            }
        }
    }

    /// The best `max` deferred tools for a keyword `query`, best first
    /// (`docs/tools/tool-search.md` *The query*): BM25 over each tool's weighted
    /// fields, behind the gates that keep a search to precise matches.
    fn rank(&self, query: &str, max: usize) -> Vec<&str> {
        let mut required: Vec<String> = Vec::new();
        let mut optional: Vec<String> = Vec::new();
        for word in query.split_whitespace() {
            match word.strip_prefix('+') {
                Some(word) => required.extend(terms(word)),
                None => optional.extend(terms(word)),
            }
        }
        dedup_in_order(&mut required);
        optional.retain(|term| !required.contains(term));
        dedup_in_order(&mut optional);
        if required.is_empty() && optional.is_empty() {
            return Vec::new();
        }
        let docs: Vec<Doc> = self.catalog.iter().map(Doc::of).collect();
        let count = docs.len() as f64;
        let average = (docs.iter().map(|doc| doc.len).sum::<f64>() / count.max(1.0)).max(1.0);
        let frequency = |term: &str| docs.iter().filter(|doc| doc.has(term)).count();
        // The query's rarest term among those any tool has — the gate that
        // stops a common word alone from loading a tool. Applied only when no
        // word is required: a `+word` already says what must match.
        let hits: Vec<(&String, usize)> = optional
            .iter()
            .map(|term| (term, frequency(term)))
            .filter(|(_, df)| *df > 0)
            .collect();
        if required.is_empty() && hits.is_empty() {
            return Vec::new();
        }
        let rarest = hits.iter().min_by_key(|(_, df)| *df).map(|(term, _)| *term);
        let floor = if hits.len() >= 4 {
            hits.len().div_ceil(2)
        } else {
            0
        };
        let idf = |term: &str| {
            let df = frequency(term) as f64;
            (1.0 + (count - df + 0.5) / (df + 0.5)).ln()
        };
        let mut scored: Vec<(usize, f64)> = docs
            .iter()
            .enumerate()
            .filter(|(_, doc)| required.iter().all(|term| doc.has(term)))
            .filter(|(_, doc)| !required.is_empty() || rarest.is_none_or(|term| doc.has(term)))
            .filter(|(_, doc)| hits.iter().filter(|(term, _)| doc.has(term)).count() >= floor)
            .map(|(at, doc)| {
                let score: f64 = required
                    .iter()
                    .chain(&optional)
                    .map(|term| {
                        let tf = doc.frequency(term);
                        if tf == 0.0 {
                            return 0.0;
                        }
                        let norm = BM25_K1 * (1.0 - BM25_B + BM25_B * doc.len / average);
                        idf(term) * tf * (BM25_K1 + 1.0) / (tf + norm)
                    })
                    .sum();
                (at, score)
            })
            .filter(|(_, score)| *score > 0.0)
            .collect();
        scored.sort_by(|(a_at, a), (b_at, b)| b.total_cmp(a).then(a_at.cmp(b_at)));
        scored
            .into_iter()
            .take(max)
            .map(|(at, _)| spec_name(&self.catalog[at]))
            .collect()
    }

    /// The outcome a search's findings make: the cell's one line, and the
    /// model-facing text whose [`LOADED_PREFIX`] line the derivation reads.
    fn answer(&self, query: &str, found: &Found, by_name: bool, pending: &[String]) -> ToolOutcome {
        // In catalog order, so the line reads the same whatever order the
        // query gave.
        let loaded: Vec<&str> = self
            .names()
            .filter(|name| found.loaded.contains(*name))
            .collect();
        let mut lines: Vec<String> = Vec::new();
        if !loaded.is_empty() {
            lines.push(format!("{LOADED_PREFIX}{}", loaded.join(", ")));
        }
        if !found.already.is_empty() {
            lines.push(format!(
                "Already in your tool list: {}",
                found.already.join(", ")
            ));
        }
        if !found.unknown.is_empty() {
            lines.push(format!(
                "No deferred tool named: {}",
                found.unknown.join(", ")
            ));
        }
        if !loaded.is_empty() {
            lines.push(LOADED_CLOSING.to_string());
            let text = lines.join("\n");
            return ToolOutcome::ok(cell_line(&loaded)).with_context(text);
        }
        if !found.already.is_empty() && found.unknown.is_empty() {
            let display = format!(
                "Nothing to load: {} {} already in the tool list",
                found.already.join(", "),
                if found.already.len() == 1 {
                    "is"
                } else {
                    "are"
                }
            );
            return ToolOutcome::ok(display).with_context(lines.join("\n"));
        }
        let mut guidance = if by_name {
            NOTHING_LOADED_GUIDANCE.to_string()
        } else {
            format!("No deferred tool matched \"{query}\". {NOTHING_LOADED_GUIDANCE}")
        };
        if !pending.is_empty() {
            guidance.push_str(&format!(
                " Some MCP servers are still connecting ({}); their tools can be loaded once they \
                 connect.",
                pending.join(", ")
            ));
        }
        lines.push(guidance);
        let display = if by_name && !found.unknown.is_empty() {
            format!("No deferred tool named: {}", found.unknown.join(", "))
        } else {
            "No deferred tool matched".to_string()
        };
        ToolOutcome::error(display).with_context(lines.join("\n"))
    }

    /// The listing rows within `budget` characters (`docs/tools/tool-search.md`
    /// *What the model is told*): one row per built-in family, then one per
    /// MCP tool with its description's first sentence — over budget the MCP
    /// rows lose their descriptions, then collapse to one row per server.
    /// The built-in rows never degrade, and no tool is ever dropped.
    #[must_use]
    pub fn listing(&self, budget: usize) -> String {
        if self.catalog.is_empty() {
            return String::new();
        }
        let built_in: Vec<String> = FAMILIES
            .iter()
            .filter_map(|family| {
                let present: Vec<&str> = family
                    .members
                    .iter()
                    .copied()
                    .filter(|member| self.contains(member))
                    .collect();
                (!present.is_empty())
                    .then(|| format!("- {}: {}", present.join(", "), family.summary))
            })
            .collect();
        let mcp: Vec<&Value> = self
            .catalog
            .iter()
            .filter(|spec| crate::mcp::is_mcp_tool(spec_name(spec)))
            .collect();
        let full: Vec<String> = mcp
            .iter()
            .map(|spec| match first_sentence(spec_description(spec)) {
                sentence if sentence.is_empty() => format!("- {}", spec_name(spec)),
                sentence => format!("- {}: {sentence}", spec_name(spec)),
            })
            .collect();
        let names: Vec<String> = mcp
            .iter()
            .map(|spec| format!("- {}", spec_name(spec)))
            .collect();
        let tiers = [full, names, server_rows(&mcp)];
        let last = tiers.len() - 1;
        for (at, tier) in tiers.into_iter().enumerate() {
            let text = built_in
                .iter()
                .chain(&tier)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
            if at == last || text.chars().count() <= budget {
                return text;
            }
        }
        unreachable!("the last tier always returns")
    }
}

/// What a `select:` name resolved to.
enum Resolved<'a> {
    Deferred(&'a str),
    Eager(&'a str),
}

/// One MCP server's row when its tools' names alone are over budget.
fn server_rows(mcp: &[&Value]) -> Vec<String> {
    let mut servers: Vec<(&str, usize)> = Vec::new();
    for spec in mcp {
        let Some((server, _)) = crate::mcp::parse_wire_name(spec_name(spec)) else {
            continue;
        };
        match servers.iter_mut().find(|(seen, _)| *seen == server) {
            Some((_, count)) => *count += 1,
            None => servers.push((server, 1)),
        }
    }
    servers
        .into_iter()
        .map(|(server, count)| {
            format!(
                "- {}{server}__*: {count} {} — find them with toolsearch keywords",
                crate::mcp::MCP_TOOL_PREFIX,
                if count == 1 { "tool" } else { "tools" }
            )
        })
        .collect()
}

/// A description's first sentence on one line, cut at
/// [`LISTING_DESCRIPTION_CHARS`] — a newline in it would put an orphan line
/// in the listing (Claude Code collapses its hints' whitespace for the same
/// reason).
fn first_sentence(description: &str) -> String {
    let mut end = description.len();
    let mut chars = description.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if c == '\n' {
            end = at;
            break;
        }
        if c == '.' && chars.peek().is_none_or(|(_, next)| next.is_whitespace()) {
            end = at + 1;
            break;
        }
    }
    let sentence = description[..end]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    crate::frontmatter::truncate_chars(&sentence, LISTING_DESCRIPTION_CHARS)
}

/// The cell's line for what a search loaded.
fn cell_line(loaded: &[&str]) -> String {
    let count = loaded.len();
    let noun = if count == 1 { "tool" } else { "tools" };
    let shown = loaded
        .iter()
        .take(CELL_NAMES_SHOWN)
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    match count.saturating_sub(CELL_NAMES_SHOWN) {
        0 => format!("Loaded {count} {noun}: {shown}"),
        more => format!("Loaded {count} {noun}: {shown} and {more} more"),
    }
}

/// `text` without `prefix`, matched case-insensitively.
fn strip_prefix_ignore_case<'t>(text: &'t str, prefix: &str) -> Option<&'t str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// Drop repeats, keeping each term's first place.
fn dedup_in_order(terms: &mut Vec<String>) {
    let mut seen = BTreeSet::new();
    terms.retain(|term| seen.insert(term.clone()));
}

/// One tool as the ranking reads it: its weighted term frequencies and its
/// weighted length.
struct Doc {
    terms: HashMap<String, f64>,
    len: f64,
}

impl Doc {
    /// The document of one spec: its name's parts (an MCP tool's server
    /// apart from its tool), a family's keywords, its description and its
    /// top-level parameter names, each at its field's weight.
    fn of(spec: &Value) -> Self {
        let name = spec_name(spec);
        let mut doc = Self {
            terms: HashMap::new(),
            len: 0.0,
        };
        match crate::mcp::parse_wire_name(name) {
            Some((server, tool)) => {
                doc.add(server, SERVER_WEIGHT);
                doc.add(tool, NAME_WEIGHT);
            }
            None => doc.add(name, NAME_WEIGHT),
        }
        if let Some(family) = family(name) {
            doc.add(family.keywords, KEYWORD_WEIGHT);
        }
        doc.add(spec_description(spec), TEXT_WEIGHT);
        if let Some(properties) = spec["function"]["parameters"]["properties"].as_object() {
            for param in properties.keys() {
                doc.add(param, TEXT_WEIGHT);
            }
        }
        doc
    }

    fn add(&mut self, text: &str, weight: f64) {
        for term in terms(text) {
            *self.terms.entry(term).or_default() += weight;
            self.len += weight;
        }
    }

    fn has(&self, term: &str) -> bool {
        self.terms.contains_key(term)
    }

    fn frequency(&self, term: &str) -> f64 {
        self.terms.get(term).copied().unwrap_or_default()
    }
}

/// The search terms of `text`: its words — split at anything that is not a
/// letter or a digit and at camelCase humps — lowercased, stop words
/// dropped, lightly stemmed.
fn terms(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in text.split(|c: char| !c.is_alphanumeric()) {
        for part in camel_parts(word) {
            let lower = part.to_lowercase();
            if lower.is_empty() || STOP_WORDS.contains(&lower.as_str()) {
                continue;
            }
            out.push(stem(&lower));
        }
    }
    out
}

/// `word` split at its camelCase humps — `NotebookEdit` → `Notebook`,
/// `Edit`; `HTTPServer` → `HTTP`, `Server`.
fn camel_parts(word: &str) -> Vec<&str> {
    let chars: Vec<(usize, char)> = word.char_indices().collect();
    let mut parts = Vec::new();
    let mut start = 0;
    for i in 1..chars.len() {
        let (at, c) = chars[i];
        let prev = chars[i - 1].1;
        let next_lower = chars.get(i + 1).is_some_and(|(_, n)| n.is_lowercase());
        let hump = (prev.is_lowercase() && c.is_uppercase())
            || (prev.is_uppercase() && c.is_uppercase() && next_lower);
        if hump {
            parts.push(&word[start..at]);
            start = at;
        }
    }
    if start < word.len() {
        parts.push(&word[start..]);
    }
    parts
}

/// A light English stemmer — enough that `creating`, `created`, `creates`
/// and `create` meet at `creat`, and `issues` meets `issue` — that leaves a
/// short word alone.
fn stem(word: &str) -> String {
    if word.chars().count() <= 3 {
        return word.to_string();
    }
    for suffix in ["ing", "ed", "es", "s"] {
        let Some(base) = word.strip_suffix(suffix) else {
            continue;
        };
        // `class`, `status`: an `s` that is no plural.
        if suffix == "s" && (base.ends_with('s') || base.ends_with('u')) {
            continue;
        }
        if base.chars().count() >= 3 {
            return strip_final_e(base).to_string();
        }
    }
    strip_final_e(word).to_string()
}

fn strip_final_e(word: &str) -> &str {
    match word.strip_suffix('e') {
        Some(base) if base.chars().count() >= 3 => base,
        _ => word,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::llm::tools::{self, function_spec};
    use crate::llm::{ChatMessage, ToolCallSpec};

    // ----- fixtures -----

    fn mcp(name: &str, description: &str, params: &[&str]) -> Value {
        let properties: serde_json::Map<String, Value> = params
            .iter()
            .map(|param| ((*param).to_string(), json!({"type": "string"})))
            .collect();
        function_spec(
            name,
            description,
            json!({"type": "object", "properties": properties}),
        )
    }

    fn name_of(spec: &Value) -> &str {
        spec["function"]["name"].as_str().unwrap()
    }

    /// The main backend's whole built-in set, plus a GitHub and a Slack server.
    fn session_specs() -> Vec<Value> {
        let mut specs = tools::tool_specs_with_agents();
        specs.push(tools::ask_spec());
        specs.extend(tools::task_specs());
        specs.push(tools::skill_spec());
        specs.push(crate::llm::imagegen::imagegen_spec());
        specs.extend(mcp_specs());
        specs
    }

    fn mcp_specs() -> Vec<Value> {
        vec![
            mcp(
                "mcp__github__create_issue",
                "Create a new issue in a GitHub repository. Labels and assignees are optional.",
                &["owner", "repo", "title", "body"],
            ),
            mcp(
                "mcp__github__get_issue",
                "Get the details of an issue in a GitHub repository.",
                &["owner", "repo", "issue_number"],
            ),
            mcp(
                "mcp__github__list_pull_requests",
                "List pull requests in a GitHub repository.",
                &["owner", "repo", "state"],
            ),
            mcp(
                "mcp__slack__send_message",
                "Send a message to a Slack channel.",
                &["channel", "text"],
            ),
            mcp(
                "mcp__pager__list_incidents",
                "List open incidents. Each incident can email its responders.",
                &["service"],
            ),
        ]
    }

    fn deferred() -> DeferredTools {
        DeferredTools::split(session_specs()).1
    }

    fn call(id: &str, name: &str, arguments: &str) -> ToolCallRequest {
        ToolCallRequest {
            id: id.to_string(),
            name: name.to_string(),
            arguments: arguments.to_string(),
        }
    }

    fn search(query: &str) -> ToolOutcome {
        deferred().run(
            &call("c1", TOOL_SEARCH_TOOL, &json!({"query": query}).to_string()),
            &[],
        )
    }

    /// What a search loaded, read back the way the derivation reads it.
    fn loaded_by(query: &str) -> Vec<String> {
        loaded_names(search(query).context_text())
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    fn assistant_calls(calls: &[(&str, &str, &str)]) -> ChatMessage {
        ChatMessage::assistant_tool_calls(
            "",
            calls
                .iter()
                .map(|&(id, name, args)| ToolCallSpec::function(id, name, args))
                .collect(),
        )
    }

    fn names(set: &BTreeSet<String>) -> Vec<&str> {
        set.iter().map(String::as_str).collect()
    }

    const AGENT_FAMILY: [&str; 4] = ["agentkill", "agentlist", "agentoutput", "agentsend"];
    const SESSION_FAMILY: [&str; 4] = ["bashkill", "bashlist", "bashsend", "bashwait"];

    // ----- the policy -----

    #[test]
    fn every_mcp_tool_and_the_three_families_are_deferrable() {
        assert!(is_deferrable("mcp__github__create_issue"));
        for name in AGENT_FAMILY
            .iter()
            .chain(&SESSION_FAMILY)
            .chain(&["imagegen"])
        {
            assert!(is_deferrable(name), "{name}");
        }
    }

    #[test]
    fn the_tools_every_turn_needs_are_never_deferred() {
        for name in [
            "bash",
            "read",
            "write",
            "edit",
            "agent",
            "skill",
            "askuserquestion",
            "taskcreate",
            "taskupdate",
            TOOL_SEARCH_TOOL,
            // Not an MCP name: no `__` after the prefix.
            "mcp__lonely",
        ] {
            assert!(!is_deferrable(name), "{name}");
        }
    }

    #[test]
    fn a_family_loads_together() {
        assert_eq!(
            family_of("agentoutput"),
            Some(&["agentsend", "agentoutput", "agentkill", "agentlist"][..])
        );
        assert_eq!(
            family_of("bashkill"),
            Some(&["bashsend", "bashwait", "bashkill", "bashlist"][..])
        );
        assert_eq!(family_of("imagegen"), Some(&["imagegen"][..]));
        assert_eq!(family_of("mcp__github__get_issue"), None);
        assert_eq!(family_of("bash"), None);
    }

    // ----- the split -----

    #[test]
    fn the_split_keeps_the_eager_tools_in_order_and_appends_toolsearch() {
        let (eager, deferred) = DeferredTools::split(session_specs());
        let eager: Vec<&str> = eager.iter().map(name_of).collect();
        assert_eq!(
            eager,
            [
                "bash",
                "read",
                "write",
                "edit",
                "agent",
                "askuserquestion",
                "taskcreate",
                "taskget",
                "tasklist",
                "taskupdate",
                "skill",
                TOOL_SEARCH_TOOL
            ]
        );
        let catalog: Vec<&str> = deferred.specs().iter().map(name_of).collect();
        assert_eq!(
            catalog,
            [
                "bashsend",
                "bashwait",
                "bashkill",
                "bashlist",
                "agentsend",
                "agentoutput",
                "agentkill",
                "agentlist",
                "imagegen",
                "mcp__github__create_issue",
                "mcp__github__get_issue",
                "mcp__github__list_pull_requests",
                "mcp__slack__send_message",
                "mcp__pager__list_incidents",
            ]
        );
        assert_eq!(deferred.len(), 14);
        assert!(deferred.contains("mcp__slack__send_message"));
        assert!(!deferred.contains("bash"));
    }

    #[test]
    fn with_nothing_deferrable_the_set_is_untouched_and_no_toolsearch_is_added() {
        let specs = vec![
            function_spec("bash", "run", json!({"type": "object"})),
            function_spec("read", "read", json!({"type": "object"})),
        ];
        let (eager, deferred) = DeferredTools::split(specs.clone());
        assert_eq!(eager, specs);
        assert!(deferred.is_empty());
    }

    #[test]
    fn the_toolsearch_spec_is_short_and_takes_a_query() {
        let spec = tool_search_spec();
        assert_eq!(spec["type"], "function");
        assert_eq!(spec["function"]["name"], TOOL_SEARCH_TOOL);
        let params = &spec["function"]["parameters"];
        assert_eq!(params["required"], json!(["query"]));
        assert_eq!(params["properties"]["max_results"]["type"], "integer");
        assert_eq!(params["additionalProperties"], false);
        let description = spec["function"]["description"].as_str().unwrap();
        assert!(description.contains("system-reminder"), "{description}");
        // It rides every request: a sentence or two, not a manual.
        assert!(description.len() < 260, "{} chars", description.len());
    }

    // ----- select -----

    #[test]
    fn select_loads_the_named_tool_and_its_family() {
        assert_eq!(
            loaded_by("select:agentsend"),
            ["agentsend", "agentoutput", "agentkill", "agentlist"]
        );
    }

    #[test]
    fn select_matches_case_and_display_names_and_several_at_once() {
        assert_eq!(
            loaded_by("select:AgentOutput, imagegen"),
            [
                "agentsend",
                "agentoutput",
                "agentkill",
                "agentlist",
                "imagegen"
            ]
        );
        assert_eq!(
            loaded_by("SELECT:MCP__SLACK__SEND_MESSAGE"),
            ["mcp__slack__send_message"]
        );
    }

    #[test]
    fn select_finds_an_mcp_tool_by_its_own_name_when_only_one_server_has_it() {
        assert_eq!(
            loaded_by("select:create_issue"),
            ["mcp__github__create_issue"]
        );
    }

    #[test]
    fn a_bare_tool_name_is_a_select_of_one() {
        assert_eq!(loaded_by("imagegen"), ["imagegen"]);
        assert_eq!(
            loaded_by("mcp__github__get_issue"),
            ["mcp__github__get_issue"]
        );
    }

    #[test]
    fn select_names_what_it_could_not_load() {
        let outcome = deferred().run(
            &call(
                "c1",
                TOOL_SEARCH_TOOL,
                r#"{"query":"select:imagegen,bash,nosuchtool"}"#,
            ),
            &[],
        );
        assert!(outcome.ok);
        let text = outcome.context_text();
        assert!(text.starts_with("Loaded: imagegen\n"), "{text}");
        assert!(text.contains("Already in your tool list: bash"), "{text}");
        assert!(
            text.contains("No deferred tool named: nosuchtool"),
            "{text}"
        );
        assert!(
            text.ends_with("They are in your tool list now — call them directly."),
            "{text}"
        );
        assert_eq!(outcome.output, "Loaded 1 tool: imagegen");
    }

    #[test]
    fn a_select_of_tools_already_offered_loads_nothing_but_is_no_failure() {
        let outcome = deferred().run(
            &call("c1", TOOL_SEARCH_TOOL, r#"{"query":"select:bash"}"#),
            &[],
        );
        assert!(outcome.ok);
        assert!(loaded_names(outcome.context_text()).is_empty());
        assert_eq!(
            outcome.output,
            "Nothing to load: bash is already in the tool list"
        );
    }

    // ----- keywords -----

    #[test]
    fn keywords_find_tools_by_what_they_do() {
        assert_eq!(
            loaded_by("slack send message"),
            ["mcp__slack__send_message"]
        );
        assert_eq!(loaded_by("draw a picture"), ["imagegen"]);
        assert_eq!(loaded_by("subagent progress"), AGENT_FAMILY_IN_ORDER);
    }

    const AGENT_FAMILY_IN_ORDER: [&str; 4] = ["agentsend", "agentoutput", "agentkill", "agentlist"];

    /// The first `max` tools a keyword search over `specs` loads.
    fn best(specs: Vec<Value>, query: &str, max: usize) -> Vec<String> {
        let (_, deferred) = DeferredTools::split(specs);
        let outcome = deferred.run(
            &call(
                "c1",
                TOOL_SEARCH_TOOL,
                &json!({"query": query, "max_results": max}).to_string(),
            ),
            &[],
        );
        loaded_names(outcome.context_text())
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn a_name_match_outranks_a_description_mention() {
        let specs = vec![
            mcp(
                "mcp__team__notify",
                "Sends an email to the whole team.",
                &[],
            ),
            mcp("mcp__mail__send_email", "Deliver a message.", &[]),
        ];
        assert_eq!(best(specs, "email", 1), ["mcp__mail__send_email"]);
    }

    #[test]
    fn a_long_query_drops_a_tool_matching_only_its_rarest_term() {
        // `rare` is the query's rarest term; `alpha` has it and nothing else
        // of the four, `beta` has three of them.
        let specs = vec![
            mcp("mcp__s__alpha", "rare.", &[]),
            mcp("mcp__s__beta", "rare xenon yarrow.", &[]),
            mcp("mcp__s__gamma", "xenon yarrow zinc.", &[]),
            mcp("mcp__s__delta", "xenon yarrow zinc.", &[]),
        ];
        assert_eq!(best(specs, "rare xenon yarrow zinc", 5), ["mcp__s__beta"]);
    }

    #[test]
    fn camel_case_names_are_split_into_words() {
        let specs = vec![
            mcp("mcp__tracker__createIssue", "", &[]),
            mcp("mcp__tracker__closeTicket", "", &[]),
        ];
        assert_eq!(
            best(specs, "create issue", 5),
            ["mcp__tracker__createIssue"]
        );
        assert_eq!(camel_parts("HTTPServer"), ["HTTP", "Server"]);
        assert_eq!(camel_parts("notebookEdit"), ["notebook", "Edit"]);
    }

    #[test]
    fn the_stemmer_meets_the_common_inflections() {
        for (a, b) in [
            ("creating", "create"),
            ("created", "creates"),
            ("issues", "issue"),
            ("listing", "list"),
            ("messages", "message"),
            ("processes", "process"),
            ("statuses", "status"),
        ] {
            assert_eq!(stem(a), stem(b), "{a} / {b}");
        }
        // A short word is left alone.
        assert_eq!(stem("bus"), "bus");
    }

    #[test]
    fn stemming_lets_creating_issues_find_create_issue() {
        assert!(
            loaded_by("creating issues").contains(&"mcp__github__create_issue".to_string()),
            "{:?}",
            loaded_by("creating issues")
        );
    }

    #[test]
    fn the_rarest_term_must_match() {
        // `email` alone matches the pager tool's description; `slack` is the
        // query's rarest term, so a tool without it is not loaded.
        let loaded = loaded_by("slack email");
        assert_eq!(loaded, ["mcp__slack__send_message"]);
    }

    #[test]
    fn a_long_query_must_match_half_its_terms() {
        // `repository` and `list` match much of the catalog; four matching
        // terms need two of them in a tool.
        let loaded = loaded_by("list pull requests repository");
        assert_eq!(loaded, ["mcp__github__list_pull_requests"]);
    }

    #[test]
    fn a_plus_word_is_required() {
        let loaded = loaded_by("+slack message");
        assert_eq!(loaded, ["mcp__slack__send_message"]);
        assert!(loaded_by("+jira issue").is_empty());
    }

    #[test]
    fn an_mcp_prefix_loads_that_servers_tools() {
        assert_eq!(
            loaded_by("mcp__github__"),
            [
                "mcp__github__create_issue",
                "mcp__github__get_issue",
                "mcp__github__list_pull_requests"
            ]
        );
    }

    #[test]
    fn an_mcp_prefix_matches_the_wire_names_whatever_their_case() {
        // `mcp::normalize_name` keeps ASCII case, so a server or a tool may
        // be named in capitals: the prefix the listing shows must find it,
        // and so must the same prefix typed in lower case.
        let mut specs = tools::tool_specs_with_agents();
        specs.push(mcp(
            "mcp__GitHub__createIssue",
            "Open an issue.",
            &["title"],
        ));
        specs.push(mcp("mcp__GitHub__listIssues", "List issues.", &["state"]));
        let deferred = DeferredTools::split(specs).1;
        let loaded = |query: &str| -> Vec<String> {
            let args = json!({ "query": query }).to_string();
            let outcome = deferred.run(&call("c1", TOOL_SEARCH_TOOL, &args), &[]);
            loaded_names(outcome.context_text())
                .into_iter()
                .map(str::to_string)
                .collect()
        };
        let both = ["mcp__GitHub__createIssue", "mcp__GitHub__listIssues"];
        assert_eq!(loaded("mcp__GitHub__"), both);
        assert_eq!(loaded("mcp__github__"), both);
        assert_eq!(loaded("mcp__GitHub__createI"), ["mcp__GitHub__createIssue"]);
    }

    #[test]
    fn max_results_bounds_a_keyword_search_and_is_clamped() {
        let with = |max: Value| {
            loaded_names(
                deferred()
                    .run(
                        &call(
                            "c1",
                            TOOL_SEARCH_TOOL,
                            &json!({"query": "github repository", "max_results": max}).to_string(),
                        ),
                        &[],
                    )
                    .context_text(),
            )
            .len()
        };
        assert_eq!(with(json!(1)), 1);
        // A quoted number is a number (`tools::lenient`).
        assert_eq!(with(json!("2")), 2);
        // Zero still loads one: a search that may load nothing is no search.
        assert_eq!(with(json!(0)), 1);
    }

    #[test]
    fn a_search_that_finds_nothing_fails_saying_what_to_do() {
        let outcome = search("kubernetes pods");
        assert!(!outcome.ok);
        assert_eq!(outcome.output, "No deferred tool matched");
        let text = outcome.context_text();
        assert!(
            text.starts_with("No deferred tool matched \"kubernetes pods\"."),
            "{text}"
        );
        assert!(text.contains("system-reminder"), "{text}");
        assert!(!text.contains("connecting"), "{text}");
    }

    #[test]
    fn a_search_racing_a_connecting_server_says_to_wait_for_it() {
        let outcome = deferred().run(
            &call("c1", TOOL_SEARCH_TOOL, r#"{"query":"kubernetes pods"}"#),
            &["k8s".to_string(), "slack".to_string()],
        );
        let text = outcome.context_text();
        assert!(
            text.ends_with(
                "Some MCP servers are still connecting (k8s, slack); their tools can be \
                 loaded once they connect."
            ),
            "{text}"
        );
    }

    #[test]
    fn a_search_where_nothing_is_deferred_says_every_tool_is_already_offered() {
        // Tool search off, or a session with nothing to defer: a model that
        // calls the tool anyway is told so, not pointed at a listing that
        // does not exist.
        let outcome = DeferredTools::default().run(
            &call("c1", TOOL_SEARCH_TOOL, r#"{"query":"select:agentsend"}"#),
            &[],
        );
        assert!(!outcome.ok);
        assert_eq!(
            outcome.context_text(),
            "Nothing is deferred in this session: every tool is already in your tool list."
        );
    }

    #[test]
    fn arguments_that_are_no_query_fail_recoverably() {
        let outcome = deferred().run(&call("c1", TOOL_SEARCH_TOOL, r#"{"max_results":3}"#), &[]);
        assert!(!outcome.ok);
        assert!(outcome.output.contains("query"), "{}", outcome.output);
        let empty = deferred().run(&call("c1", TOOL_SEARCH_TOOL, r#"{"query":"  "}"#), &[]);
        assert!(!empty.ok);
    }

    // ----- the answer -----

    #[test]
    fn the_cell_says_what_loaded_in_a_line_and_the_model_reads_the_names() {
        let outcome = search("select:agentsend");
        assert!(outcome.ok);
        assert_eq!(
            outcome.output,
            "Loaded 4 tools: agentsend, agentoutput, agentkill, agentlist"
        );
        assert_eq!(
            outcome.context_text(),
            "Loaded: agentsend, agentoutput, agentkill, agentlist\n\
             They are in your tool list now — call them directly."
        );
    }

    #[test]
    fn loaded_names_reads_only_the_loaded_line() {
        assert_eq!(
            loaded_names("Loaded: a, mcp__s__t\nAlready in your tool list: bash\nok"),
            ["a", "mcp__s__t"]
        );
        assert!(loaded_names("No deferred tool matched \"x\".").is_empty());
        assert!(loaded_names("").is_empty());
        // Anywhere in the text, so a hook's context ahead of it changes nothing.
        assert_eq!(loaded_names("note\nLoaded: a\n"), ["a"]);
    }

    #[test]
    fn the_not_loaded_hint_names_the_tool_and_says_it_is_loaded_now() {
        let hint = not_loaded_hint("agentsend");
        assert!(
            hint.starts_with("agentsend was called before its schema was loaded"),
            "{hint}"
        );
        assert!(hint.contains("in your tool list now"), "{hint}");
    }

    // ----- what a conversation has loaded -----

    #[test]
    fn nothing_is_loaded_before_anything_loads_it() {
        let messages = vec![ChatMessage::system("sys"), ChatMessage::user("hi")];
        assert!(deferred().loaded(&messages).is_empty());
    }

    #[test]
    fn a_toolsearch_result_loads_what_it_names() {
        let messages = vec![
            ChatMessage::user("check on it"),
            assistant_calls(&[("c1", TOOL_SEARCH_TOOL, r#"{"query":"select:agentsend"}"#)]),
            ChatMessage::tool_result("c1", search("select:agentsend").context_text()),
        ];
        assert_eq!(names(&deferred().loaded(&messages)), AGENT_FAMILY);
    }

    #[test]
    fn a_name_no_longer_in_the_catalog_is_not_loaded() {
        // The server disconnected: its tool is gone from the catalog.
        let messages = vec![
            assistant_calls(&[("c1", TOOL_SEARCH_TOOL, r#"{"query":"x"}"#)]),
            ChatMessage::tool_result("c1", "Loaded: mcp__gone__tool, imagegen\nok"),
        ];
        assert_eq!(names(&deferred().loaded(&messages)), ["imagegen"]);
    }

    #[test]
    fn a_result_of_another_tool_never_loads_anything() {
        let messages = vec![
            assistant_calls(&[("c1", "read", r#"{"file_path":"/notes"}"#)]),
            ChatMessage::tool_result("c1", "Loaded: imagegen"),
        ];
        assert!(deferred().loaded(&messages).is_empty());
    }

    #[test]
    fn a_deferred_tool_the_conversation_called_is_loaded_with_its_family() {
        let messages = vec![
            assistant_calls(&[("c1", "agentoutput", r#"{"agent_id":"a1"}"#)]),
            ChatMessage::tool_result("c1", "ok"),
            assistant_calls(&[("c2", "mcp__github__get_issue", "{}")]),
            ChatMessage::tool_result("c2", "ok"),
        ];
        let loaded = deferred().loaded(&messages);
        let mut expected: Vec<&str> = AGENT_FAMILY.to_vec();
        expected.push("mcp__github__get_issue");
        expected.sort_unstable();
        assert_eq!(names(&loaded), expected);
    }

    #[test]
    fn a_session_left_running_loads_the_session_tools() {
        let running = vec![
            assistant_calls(&[("c1", "bash", r#"{"command":"python3"}"#)]),
            ChatMessage::tool_result("c1", "Running (session s1, waiting for input)\n>>>"),
        ];
        assert_eq!(names(&deferred().loaded(&running)), SESSION_FAMILY);
        let task = crate::background::LaunchedTask {
            id: "b1".to_string(),
            output_path: std::path::PathBuf::from("/tmp/b1.output"),
        };
        for text in [
            crate::llm::exec::background_launch_text(&task),
            crate::llm::exec::tty_background_launch_text(&task),
            crate::llm::exec::tty_handoff_text(&task),
            crate::llm::exec::background_handoff_text(&task),
        ] {
            let messages = vec![
                assistant_calls(&[("c1", "bash", r#"{"command":"npm run dev"}"#)]),
                ChatMessage::tool_result("c1", &text),
            ];
            assert_eq!(
                names(&deferred().loaded(&messages)),
                SESSION_FAMILY,
                "{text}"
            );
        }
    }

    #[test]
    fn a_command_that_exited_loads_nothing() {
        let messages = vec![
            assistant_calls(&[("c1", "bash", r#"{"command":"ls"}"#)]),
            ChatMessage::tool_result("c1", "Exit code: 0\nsrc\nCargo.toml"),
        ];
        assert!(deferred().loaded(&messages).is_empty());
    }

    #[test]
    fn a_background_session_waiting_for_input_loads_the_session_tools() {
        let notice = crate::app::BackgroundNotice {
            description: "the installer".to_string(),
            id: "b7".to_string(),
            code: None,
            killed: false,
            output_tail: "Continue? [y/N]".to_string(),
            origin: None,
            waiting: true,
            timestamp: String::new(),
        };
        let messages = vec![ChatMessage::user(notice.context_text())];
        assert_eq!(names(&deferred().loaded(&messages)), SESSION_FAMILY);
        // The same command's completion is no session to work.
        let done = crate::app::BackgroundNotice {
            waiting: false,
            code: Some(0),
            ..notice
        };
        assert!(
            deferred()
                .loaded(&[ChatMessage::user(done.context_text())])
                .is_empty()
        );
    }

    #[test]
    fn launching_an_agent_loads_the_agent_tools() {
        let messages = vec![
            assistant_calls(&[(
                "c1",
                "agent",
                r#"{"description":"explore","prompt":"look around"}"#,
            )]),
            ChatMessage::tool_result("c1", "done"),
        ];
        assert_eq!(names(&deferred().loaded(&messages)), AGENT_FAMILY);
    }

    #[test]
    fn loading_the_imagegen_skill_loads_the_imagegen_tool() {
        let messages = vec![
            assistant_calls(&[("c1", "skill", r#"{"skill":"imagegen"}"#)]),
            ChatMessage::tool_result("c1", "Base directory for this skill: …"),
        ];
        assert_eq!(names(&deferred().loaded(&messages)), ["imagegen"]);
        let other = vec![
            assistant_calls(&[("c1", "skill", r#"{"skill":"dataviz"}"#)]),
            ChatMessage::tool_result("c1", "…"),
        ];
        assert!(deferred().loaded(&other).is_empty());
    }

    #[test]
    fn a_family_absent_from_the_catalog_is_never_loaded() {
        // A subagent's catalog: no agent tools, no image tool.
        let (_, deferred) =
            DeferredTools::split(tools::tool_specs().into_iter().chain(mcp_specs()).collect());
        let messages = vec![
            assistant_calls(&[("c1", "agent", "{}"), ("c2", "imagegen", "{}")]),
            ChatMessage::tool_result("c1", "x"),
            ChatMessage::tool_result("c2", "y"),
        ];
        assert!(deferred.loaded(&messages).is_empty());
    }

    #[test]
    fn the_context_derivation_agrees_with_the_wire_one() {
        let context = vec![
            ContextMessage::assistant_tool_calls(
                "",
                vec![crate::context::ContextToolCall::new(
                    "c1",
                    TOOL_SEARCH_TOOL,
                    r#"{"query":"select:imagegen"}"#,
                )],
            ),
            ContextMessage::tool_result("c1", "Loaded: imagegen\nok"),
            ContextMessage::assistant_tool_calls(
                "",
                vec![crate::context::ContextToolCall::new("c2", "agent", "{}")],
            ),
            ContextMessage::tool_result("c2", "done"),
        ];
        let catalog = deferred();
        let loaded = loaded_from_context(&context, &|name| catalog.contains(name));
        let mut expected: Vec<&str> = AGENT_FAMILY.to_vec();
        expected.push("imagegen");
        expected.sort_unstable();
        assert_eq!(names(&loaded), expected);
    }

    // ----- what each round sends -----

    #[test]
    fn the_loaded_specs_come_in_catalog_order_whatever_order_they_loaded_in() {
        let catalog = deferred();
        let loaded: BTreeSet<String> = ["mcp__slack__send_message", "imagegen", "agentkill"]
            .into_iter()
            .map(str::to_string)
            .collect();
        let specs = catalog.loaded_specs(&loaded);
        let order: Vec<&str> = specs.iter().map(name_of).collect();
        assert_eq!(order, ["agentkill", "imagegen", "mcp__slack__send_message"]);
    }

    // ----- the listing -----

    #[test]
    fn the_listing_has_a_row_per_family_and_per_mcp_tool() {
        let listing = deferred().listing(100_000);
        let rows: Vec<&str> = listing.lines().collect();
        assert_eq!(
            rows,
            [
                "- bashsend, bashwait, bashkill, bashlist: answer, wait on, stop or list a command bash left running",
                "- agentsend, agentoutput, agentkill, agentlist: message, check on, stop or list the agents you launched",
                "- imagegen: make or edit an image",
                "- mcp__github__create_issue: Create a new issue in a GitHub repository.",
                "- mcp__github__get_issue: Get the details of an issue in a GitHub repository.",
                "- mcp__github__list_pull_requests: List pull requests in a GitHub repository.",
                "- mcp__slack__send_message: Send a message to a Slack channel.",
                "- mcp__pager__list_incidents: List open incidents.",
            ]
        );
    }

    #[test]
    fn a_long_first_sentence_is_cut_at_eighty_characters() {
        let (_, deferred) = DeferredTools::split(vec![mcp(
            "mcp__wiki__ask",
            &format!("{}. Second sentence.", "word ".repeat(40).trim()),
            &[],
        )]);
        let listing = deferred.listing(100_000);
        let row = listing.lines().next().unwrap();
        let description = row.strip_prefix("- mcp__wiki__ask: ").unwrap();
        assert_eq!(description.chars().count(), 80, "{description}");
        assert!(description.ends_with('…'), "{description}");
    }

    #[test]
    fn over_budget_the_mcp_rows_lose_their_descriptions_then_collapse_by_server() {
        let catalog = deferred();
        let full = catalog.listing(100_000);
        let names = catalog.listing(full.chars().count() - 1);
        assert!(names.contains("\n- mcp__github__create_issue\n"), "{names}");
        // The built-in rows never degrade.
        assert!(names.starts_with("- bashsend, bashwait"), "{names}");
        let servers = catalog.listing(names.chars().count() - 1);
        assert!(
            servers.contains("- mcp__github__*: 3 tools — find them with toolsearch keywords"),
            "{servers}"
        );
        assert!(
            servers.contains("- mcp__slack__*: 1 tool — find them with toolsearch keywords"),
            "{servers}"
        );
        assert!(!servers.contains("mcp__github__create_issue"), "{servers}");
    }

    #[test]
    fn nothing_deferred_is_no_listing_and_no_section() {
        assert_eq!(DeferredTools::default().listing(1_000), "");
        assert_eq!(deferred_section(""), "");
        assert_eq!(deferred_section("  \n"), "");
    }

    #[test]
    fn the_section_is_the_header_over_the_listing() {
        assert_eq!(
            deferred_section("- imagegen: make or edit an image\n"),
            format!("{DEFERRED_LISTING_HEADER}\n\n- imagegen: make or edit an image")
        );
    }

    #[test]
    fn every_built_in_family_member_is_a_real_tool_name() {
        let offered: Vec<String> = session_specs()
            .iter()
            .map(|spec| name_of(spec).to_string())
            .collect();
        for family in FAMILIES {
            for member in family.members {
                assert!(offered.iter().any(|name| name == member), "{member}");
            }
        }
    }

    // ----- what always rides, and when anything waits -----

    /// The session's built-ins alone, no server attached.
    fn built_in_specs() -> Vec<Value> {
        session_specs()
            .into_iter()
            .filter(|spec| !crate::mcp::is_mcp_tool(name_of(spec)))
            .collect()
    }

    #[test]
    fn the_task_tools_ride_every_request() {
        // The live checklist is the session's planning surface: a model that
        // is not shown the tools does not think to plan (docs/tools/tool-search.md
        // *What is deferred*).
        for name in [
            crate::tasks::TASK_CREATE_TOOL,
            crate::tasks::TASK_GET_TOOL,
            crate::tasks::TASK_LIST_TOOL,
            crate::tasks::TASK_UPDATE_TOOL,
        ] {
            assert!(!is_deferrable(name), "{name}");
            assert_eq!(family_of(name), None, "{name}");
        }
    }

    #[test]
    fn the_mode_reads_auto_on_and_off() {
        for (text, mode) in [
            ("auto", ToolSearchMode::Auto),
            (" AUTO ", ToolSearchMode::Auto),
            ("on", ToolSearchMode::On),
            ("true", ToolSearchMode::On),
            ("1", ToolSearchMode::On),
            ("Yes", ToolSearchMode::On),
            ("off", ToolSearchMode::Off),
            ("FALSE", ToolSearchMode::Off),
            ("0", ToolSearchMode::Off),
            ("no", ToolSearchMode::Off),
        ] {
            assert_eq!(ToolSearchMode::parse(text), Some(mode), "{text:?}");
        }
        assert_eq!(ToolSearchMode::parse("sometimes"), None);
        assert_eq!(ToolSearchMode::parse(""), None);
    }

    #[test]
    fn the_mode_cycles_from_auto_and_is_saved_as_its_label() {
        assert_eq!(ToolSearchMode::default(), ToolSearchMode::Auto);
        assert_eq!(ToolSearchMode::Auto.next(), ToolSearchMode::On);
        assert_eq!(ToolSearchMode::On.next(), ToolSearchMode::Off);
        assert_eq!(ToolSearchMode::Off.next(), ToolSearchMode::Auto);
        for mode in [
            ToolSearchMode::Auto,
            ToolSearchMode::On,
            ToolSearchMode::Off,
        ] {
            let json = serde_json::to_string(&mode).unwrap();
            assert_eq!(json, format!("\"{}\"", mode.label()));
            assert_eq!(serde_json::from_str::<ToolSearchMode>(&json).unwrap(), mode);
        }
        // A switch saved as a flag still reads, and a word this build does
        // not know falls back to the default rather than failing the file
        // the value sits in.
        let read = |json: &str| serde_json::from_str::<ToolSearchMode>(json).unwrap();
        assert_eq!(read("true"), ToolSearchMode::On);
        assert_eq!(read("false"), ToolSearchMode::Off);
        assert_eq!(read("\"later\""), ToolSearchMode::Auto);
    }

    #[test]
    fn auto_defers_at_a_tenth_of_the_window_or_ten_thousand_tokens() {
        assert_eq!(auto_threshold(Some(200_000)), 10_000);
        assert_eq!(auto_threshold(Some(1_000_000)), 10_000);
        assert_eq!(auto_threshold(Some(32_768)), 3_276);
        // An unknown window counts as 128k: 12.8k, capped.
        assert_eq!(auto_threshold(None), 10_000);
    }

    #[test]
    fn a_mode_defers_what_it_says() {
        let built_ins = built_in_specs();
        assert!(!defers(
            ToolSearchMode::Off,
            &session_specs(),
            Some(200_000)
        ));
        assert!(defers(ToolSearchMode::On, &built_ins, Some(200_000)));
        assert!(
            !defers(ToolSearchMode::On, &[tools::ask_spec()], None),
            "nothing that can wait"
        );
        // The built-ins alone are far under the line on a real window — a
        // small set is sent as it always was…
        assert!(!defers(ToolSearchMode::Auto, &built_ins, Some(200_000)));
        // …and cross it only on a window whose tenth they reach.
        let size = deferrable_tokens(&built_ins);
        assert!(size > 0 && size < 10_000, "{size}");
        assert!(defers(ToolSearchMode::Auto, &built_ins, Some(size * 10)));
        assert!(!defers(
            ToolSearchMode::Auto,
            &built_ins,
            Some((size + 1) * 10)
        ));
        // A big server's schemas cross ten thousand tokens on any window.
        let mut attached = built_ins;
        attached.extend((0..100).map(|i| {
            mcp(
                &format!("mcp__big__tool_{i}"),
                &"Do one large thing with the server, described at length. ".repeat(6),
                &["owner", "repo", "query"],
            )
        }));
        assert!(deferrable_tokens(&attached) >= 10_000);
        assert!(defers(ToolSearchMode::Auto, &attached, Some(1_000_000)));
    }
}
