//! Reasoning ("thinking") modes — the pure core behind the Ctrl+T cycle and
//! the `/effort` page.
//!
//! A reasoning-capable model advertises what it supports in the provider's
//! `/v1/models` record ([`ReasoningSupport`], parsed in [`super::models`]);
//! the user cycles the active [`ThinkingMode`] with Ctrl+T, or picks it on
//! the `/effort` slider, and the choice rides the request payload
//! (`docs/llm/reasoning.md`, `docs/slash-commands/effort.md`). Pure and unit-tested; no HTTP
//! here.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::json;

use super::truncate_chars;

/// One reasoning-effort level — the canonical ladder both OpenRouter's
/// `reasoning.effort` and Venice's accept (`"minimal"` … `"max"`). A model
/// offers a subset ([`ReasoningSupport::efforts`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReasoningEffort {
    Minimal,
    Low,
    Medium,
    High,
    XHigh,
    Max,
    /// Above `max` — the top rung the ChatGPT backend's newest models offer
    /// (`docs/providers/chatgpt.md`). No other provider names it, so it only ever
    /// appears on a model whose own record listed it.
    Ultra,
}

impl ReasoningEffort {
    /// Every level, lowest to highest — the cycle order and the sort key for a
    /// provider's unordered `supported_efforts` list.
    pub const LADDER: &'static [Self] = &[
        Self::Minimal,
        Self::Low,
        Self::Medium,
        Self::High,
        Self::XHigh,
        Self::Max,
        Self::Ultra,
    ];

    /// The wire label (`reasoning.effort`'s value) — also what the footer and
    /// toast show.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
            Self::Max => "max",
            Self::Ultra => "ultra",
        }
    }

    /// Parse a wire/persisted label (case-insensitive). `None` for anything
    /// off the ladder (including `"none"` — that's [`ThinkingMode::Off`], not
    /// an effort).
    #[must_use]
    pub fn parse(label: &str) -> Option<Self> {
        let label = label.trim().to_ascii_lowercase();
        Self::LADDER.iter().copied().find(|e| e.as_str() == label)
    }
}

/// The active thinking mode of a reasoning-capable model — what Ctrl+T
/// cycles and the footer shows beside the model name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThinkingMode {
    /// Reasoning disabled (`reasoning: {"enabled": false}`, plus Venice's
    /// `venice_parameters.disable_thinking` — the toggle Venice honours).
    Off,
    /// Reasoning at the model's own default — no parameter sent. Only offered
    /// by models that reason but take no effort level (Venice's
    /// `supportsReasoning` without `supportsReasoningEffort`).
    On,
    /// Reasoning at an explicit effort (`reasoning: {"effort": …}`).
    Effort(ReasoningEffort),
}

impl ThinkingMode {
    /// The display/persistence label: `off`, `on`, or the effort's name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::On => "on",
            Self::Effort(effort) => effort.as_str(),
        }
    }

    /// Parse a persisted label back into a mode. A provider's `none` — the
    /// word the APIs use for a model that does not think — reads as
    /// [`Off`](Self::Off) too, so a record or a file naming it as a model's
    /// default keeps that meaning.
    #[must_use]
    pub fn parse(label: &str) -> Option<Self> {
        match label.trim().to_ascii_lowercase().as_str() {
            "off" | "none" => Some(Self::Off),
            "on" => Some(Self::On),
            other => ReasoningEffort::parse(other).map(Self::Effort),
        }
    }

    /// What the mode is for, in one line — the built-in wording the
    /// `/effort` page shows where a provider's record describes nothing
    /// ([`ReasoningSupport::describe`]; one provider's does,
    /// `docs/slash-commands/effort.md`). Each reads whole on one row of a standard
    /// terminal.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::Off => "No thinking before the answer, for the fastest replies",
            Self::On => "Thinks at the model's own depth; it takes no level",
            Self::Effort(ReasoningEffort::Minimal) => {
                "The least thinking the model offers, for simple requests"
            }
            Self::Effort(ReasoningEffort::Low) => {
                "Light thinking for quick answers to simple tasks"
            }
            Self::Effort(ReasoningEffort::Medium) => {
                "A balance of speed and depth for everyday work"
            }
            Self::Effort(ReasoningEffort::High) => {
                "More thinking for harder problems, at a slower pace"
            }
            Self::Effort(ReasoningEffort::XHigh) => {
                "Extra depth for the hardest problems, slower still"
            }
            Self::Effort(ReasoningEffort::Max) => {
                "The most thinking the model allows; slowest, most thorough"
            }
            Self::Effort(ReasoningEffort::Ultra) => {
                "Beyond max: the deepest thinking this model offers"
            }
        }
    }

    /// Where the mode stands among all of them — `off`, `on`, then the
    /// ladder lowest first: the order a cycle and a slider run in, and the
    /// one [`LevelDescriptions`] keeps its entries in.
    fn rank(self) -> usize {
        match self {
            Self::Off => 0,
            Self::On => 1,
            Self::Effort(effort) => {
                2 + ReasoningEffort::LADDER
                    .iter()
                    .position(|rung| *rung == effort)
                    .unwrap_or(ReasoningEffort::LADDER.len())
            }
        }
    }
}

/// What a ChatGPT model's `ultra` is for, where its record doesn't say. The
/// level's own line would call it deeper than `max`, and there it isn't
/// ([`ReasoningSupport::delegates`]).
const ULTRA_DESCRIPTION: &str = "Hands work to subagents by itself, for big jobs that divide";

/// And what that costs, in codex's words: many agents spend a plan faster than
/// one does at any depth.
const ULTRA_COST: &str = "highest usage";

/// The entry a ChatGPT record's levels carry for a model that has persistent
/// mode ([`ReasoningSupport::can_persist`], `docs/llm/persistent-mode.md`).
pub(crate) const PERSISTENT_LEVEL: &str = "persistent";

/// The effort a request asks for that mode with: the Responses API's own word
/// for it, which refuses the listing's.
pub(crate) const PERSISTENT_EFFORT: &str = "disabled";

/// The longest description kept for one level
/// ([`LevelDescriptions`]). A provider's line runs to a few dozen
/// characters; the bound is for the record that sends a paragraph, since the
/// text is persisted with the model's selection and laid out on a page.
pub const LEVEL_DESCRIPTION_MAX_CHARS: usize = 200;

/// What a provider's **own record** says each thinking level is for — its
/// words, per mode (`docs/slash-commands/effort.md`). The ChatGPT backend lists
/// `{effort, description}` for every level a model takes; no other provider
/// describes one, and theirs is the empty set.
///
/// Kept in one canonical form, so two readings of the same words are the
/// same value whatever order a record or a file listed them in: one entry
/// per mode (the first said wins), `off` and `on` ahead of the ladder,
/// lowest level first. Each text is one plain line — a provider's string is
/// read off the network and shown on a row of a page, so runs of whitespace
/// (line breaks and tabs included) fold to single spaces, a control
/// character becomes a space rather than reach the terminal, a text left
/// blank is not a description, and one past
/// [`LEVEL_DESCRIPTION_MAX_CHARS`] is cut with a `…`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LevelDescriptions(Vec<(ThinkingMode, String)>);

impl LevelDescriptions {
    /// No level described — what every record but the ChatGPT backend's
    /// reads as. `Some(NONE)` on a [`ReasoningSupport`] is a record that was
    /// read and said nothing, which is not the `None` of one never read.
    pub const NONE: Self = Self(Vec::new());

    /// The descriptions `entries` name, in canonical form.
    #[must_use]
    pub fn new(entries: impl IntoIterator<Item = (ThinkingMode, String)>) -> Self {
        let mut kept: Vec<(ThinkingMode, String)> = Vec::new();
        for (mode, text) in entries {
            let plain: String = text
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            let line = plain.split_whitespace().collect::<Vec<_>>().join(" ");
            if line.is_empty() || kept.iter().any(|(seen, _)| *seen == mode) {
                continue;
            }
            kept.push((mode, truncate_chars(&line, LEVEL_DESCRIPTION_MAX_CHARS)));
        }
        kept.sort_by_key(|(mode, _)| mode.rank());
        Self(kept)
    }

    /// The provider's line for `mode`, if its record gave one.
    #[must_use]
    pub fn get(&self, mode: ThinkingMode) -> Option<&str> {
        self.0
            .iter()
            .find(|(described, _)| *described == mode)
            .map(|(_, text)| text.as_str())
    }

    /// Whether the record described no level at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Every described mode with its line, in canonical order.
    pub fn iter(&self) -> impl Iterator<Item = (ThinkingMode, &str)> {
        self.0.iter().map(|(mode, text)| (*mode, text.as_str()))
    }

    /// The descriptions as a file keeps them: each mode's
    /// [label](ThinkingMode::label) over its line — the `descriptions`
    /// object of `config.json`'s thinking blob and of a `/model` cache row.
    #[must_use]
    pub fn labelled(&self) -> BTreeMap<&'static str, &str> {
        self.iter()
            .map(|(mode, text)| (mode.label(), text))
            .collect()
    }

    /// The descriptions a file's `label → line` object names
    /// ([`labelled`](Self::labelled) read back). A label this version does
    /// not know is skipped, never fatal — a hand-edited or newer file
    /// degrades.
    #[must_use]
    pub fn from_labelled<'a>(entries: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        Self::new(
            entries
                .into_iter()
                .filter_map(|(label, text)| Some((ThinkingMode::parse(label)?, text.to_string()))),
        )
    }
}

/// What a model's own record has a conversation told in persistent mode
/// (`docs/llm/persistent-mode.md` *What the model is told*).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PersistentInstructions {
    /// How to work in it. Empty where the record does not say.
    pub text: String,
    /// The time each turn in it is given, where the record gives any.
    pub budget: Option<TimeBudget>,
}

/// The time a turn in persistent mode is given
/// (`docs/llm/persistent-mode.md` *The time budget*).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeBudget {
    /// What the model is to make of it.
    pub instructions: String,
    /// The sentence that gives a turn its deadline, which stands in it as
    /// `{{ deadline }}`.
    pub deadline: String,
    /// The seconds from a turn's start to that deadline.
    pub seconds: u32,
    /// The seconds a turn runs before it is given as long again from then.
    /// `None` where its first deadline is its last.
    pub renewed_after: Option<u32>,
}

/// What a model's `/v1/models` record said about its reasoning: which effort
/// levels it accepts (empty = it reasons but takes no effort parameter) and
/// whether reasoning can be turned off at all (OpenRouter marks some models
/// `mandatory`). Parsed per provider shape in [`super::models`]; absent
/// entirely (`Option::None` on the entry) for a model with no reasoning.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReasoningSupport {
    /// The accepted effort levels, canonically ordered (a subset of
    /// [`ReasoningEffort::LADDER`]). Empty for an on/off-only reasoner.
    pub efforts: Vec<ReasoningEffort>,
    /// Whether [`ThinkingMode::Off`] is available (false for a `mandatory`
    /// reasoner).
    pub can_disable: bool,
    /// The level the provider's own record names as the model's default,
    /// when it names one — OpenRouter's `default_effort` (or Off, where its
    /// `default_enabled` is false), the ChatGPT backend's
    /// `default_reasoning_level`, xAI's `default_reasoning_effort`, Venice's
    /// `defaultReasoningEffort`, the level Antigravity's
    /// `defaultAgentModelId` names — and so where a freshly picked model
    /// starts ([`default_mode`](Self::default_mode)). A mode rather than an
    /// effort, because a default can be `none`: a model that does not think
    /// unless asked ([`ThinkingMode::Off`]). See `docs/slash-commands/effort.md` *The
    /// default*.
    pub default_effort: Option<ThinkingMode>,
    /// What the record says each level is for
    /// ([`describe`](Self::describe)) — and whether that is known at all.
    /// `Some` is a record that was read, an empty set where it described
    /// nothing (every provider but one); `None` is a state restored from a
    /// file written before descriptions were kept, which the startup probe
    /// asks about once (`docs/slash-commands/effort.md` *An older file learns them once*).
    pub descriptions: Option<LevelDescriptions>,
    /// Whether the model has codex's **persistent mode**
    /// (`docs/llm/persistent-mode.md`): the ChatGPT backend lists
    /// `persistent` among a model's levels. A switch beside the ladder
    /// rather than a rung of it, so it is no [`ThinkingMode`]. `None` where
    /// nothing has said: every other provider's record, and a ChatGPT
    /// selection saved before the mode was read, which the startup probe
    /// asks about once.
    pub can_persist: Option<bool>,
    /// What the record of a model with that mode has a conversation told
    /// while it is on. `None` until this session has read the record: a file
    /// keeps only that the mode is listed, so what the model is told is never
    /// an old copy (`docs/llm/persistent-mode.md` *What the model is told*).
    pub persistent_instructions: Option<Arc<PersistentInstructions>>,
    /// The level a request asks for where **`ultra`** is chosen, on a ChatGPT
    /// model that lists it (`docs/llm/ultra.md`): there it is a way of working
    /// rather than a depth. `None` for every other provider's record, whose
    /// `ultra` is a level like the rest, and in a file from before this was
    /// read.
    pub ultra_effort: Option<ReasoningEffort>,
}

impl ReasoningSupport {
    /// Whether `mode` is a ChatGPT model's `ultra`: the model is told to hand
    /// work to subagents unasked, and the level is its conversation's own.
    #[must_use]
    pub fn delegates(&self, mode: ThinkingMode) -> bool {
        self.ultra_effort.is_some() && mode == ThinkingMode::Effort(ReasoningEffort::Ultra)
    }

    /// What a request asks for where `mode` is chosen: the mode, or for
    /// [`ultra`](Self::delegates) the level the model's record names.
    #[must_use]
    pub fn requested(&self, mode: ThinkingMode) -> ThinkingMode {
        match self.ultra_effort {
            Some(effort) if self.delegates(mode) => ThinkingMode::Effort(effort),
            _ => mode,
        }
    }

    /// The level the next conversation starts at after one at `mode`, and the
    /// one `config.json` keeps: `mode` itself, or where that is its
    /// conversation's own ([`delegates`](Self::delegates)) the one from
    /// `before` it, else the default.
    #[must_use]
    pub fn lasting(&self, mode: ThinkingMode, before: Option<ThinkingMode>) -> ThinkingMode {
        if self.delegates(mode) {
            self.starting(before)
        } else {
            mode
        }
    }

    /// The level a conversation starts at where `saved` was kept for it: the
    /// default, if that is a level this model does not have, or one that was
    /// its conversation's own.
    #[must_use]
    pub fn starting(&self, saved: Option<ThinkingMode>) -> ThinkingMode {
        saved
            .filter(|mode| !self.delegates(*mode) && self.modes().contains(mode))
            .unwrap_or_else(|| self.default_mode())
    }

    /// A model that may think and whose record nobody could read yet — one a
    /// llama.cpp router has not loaded (`docs/providers/llama-cpp.md`): on
    /// and off, and no [`descriptions`](Self::descriptions), which is what
    /// has the session ask again ([`probe_due`]).
    #[must_use]
    pub const fn unread() -> Self {
        Self {
            efforts: Vec::new(),
            can_disable: true,
            default_effort: None,
            descriptions: None,
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        }
    }

    /// Every mode Ctrl+T cycles through, in order: `Off` (when the model
    /// allows disabling) then the effort ladder — or plain `On` when the model
    /// takes no effort parameter.
    #[must_use]
    pub fn modes(&self) -> Vec<ThinkingMode> {
        let mut modes = Vec::new();
        if self.can_disable {
            modes.push(ThinkingMode::Off);
        }
        if self.efforts.is_empty() {
            modes.push(ThinkingMode::On);
        } else {
            modes.extend(self.efforts.iter().map(|&e| ThinkingMode::Effort(e)));
        }
        modes
    }

    /// The mode a freshly-selected model starts in, and the stop the
    /// `/effort` page tags `default`: **the provider's own default** when its
    /// record names one the model offers — what the same request would run
    /// at with nothing sent, `Off` included for a model that does not think
    /// unless asked — else `medium` when offered, else the middle of the
    /// ladder, and `On` for an effort-less reasoner. Without a named default
    /// it is never `Off`: a reasoning model defaults to reasoning. See
    /// `docs/slash-commands/effort.md` *The default*.
    #[must_use]
    pub fn default_mode(&self) -> ThinkingMode {
        if let Some(default) = self.default_effort
            && self.modes().contains(&default)
            && !self.delegates(default)
        {
            return default;
        }
        if self.efforts.contains(&ReasoningEffort::Medium) {
            return ThinkingMode::Effort(ReasoningEffort::Medium);
        }
        match self.efforts.get(self.efforts.len() / 2) {
            Some(&middle) => ThinkingMode::Effort(middle),
            None => ThinkingMode::On,
        }
    }

    /// Whether these levels were read before codex's two modes were, from the
    /// listing that names them (`lists`): persistent mode
    /// (`docs/llm/persistent-mode.md`), and what `ultra` is asked for at
    /// (`docs/llm/ultra.md`). A file or a kept `/model` list from then leaves
    /// them open, to be asked once.
    #[must_use]
    pub fn owes_codex_modes(&self, lists: bool) -> bool {
        let ultra_unread =
            self.ultra_effort.is_none() && self.efforts.contains(&ReasoningEffort::Ultra);
        lists && (self.can_persist.is_none() || ultra_unread)
    }

    /// Whether the model has persistent mode and this session has yet to read
    /// what its record says in it: what a file and a kept `/model` list leave
    /// out, asked for once the mode is on (`docs/llm/persistent-mode.md`).
    #[must_use]
    pub const fn owes_instructions(&self) -> bool {
        matches!(self.can_persist, Some(true)) && self.persistent_instructions.is_none()
    }

    /// `current` when the ladder offers it, else the
    /// [default](Self::default_mode) — the mode a fresh reading of the
    /// record leaves the session in: what the user chose stands while it
    /// can, and a mode the model no longer takes (or none chosen yet) is
    /// the default's to decide.
    #[must_use]
    pub fn mode_or_default(&self, current: Option<ThinkingMode>) -> ThinkingMode {
        current
            .filter(|mode| self.modes().contains(mode))
            .unwrap_or_else(|| self.default_mode())
    }

    /// What `mode` is for, in one line: the provider's own words when its
    /// record gave them ([`descriptions`](Self::descriptions)), else the
    /// built-in line ([`ThinkingMode::description`]). What the `/effort`
    /// page shows under its slider. A level that
    /// [delegates](Self::delegates) says what that costs, where it is chosen.
    #[must_use]
    pub fn describe(&self, mode: ThinkingMode) -> Cow<'_, str> {
        let own = self.descriptions.as_ref().and_then(|notes| notes.get(mode));
        if self.delegates(mode) {
            return format!("{} · {ULTRA_COST}", own.unwrap_or(ULTRA_DESCRIPTION)).into();
        }
        own.unwrap_or_else(|| mode.description()).into()
    }

    /// The mode after `current` in the cycle, wrapping at the end. A `current`
    /// the model doesn't offer (a stale persisted value) steps to the default.
    /// One that [delegates](Self::delegates) is passed by: it spends a plan
    /// fast, so it is chosen on the `/effort` page and never by one key press
    /// too many.
    #[must_use]
    pub fn next_mode(&self, current: ThinkingMode) -> ThinkingMode {
        let modes = self.modes();
        match modes.iter().position(|&m| m == current) {
            Some(i) => (1..=modes.len())
                .map(|step| modes[(i + step) % modes.len()])
                .find(|mode| !self.delegates(*mode))
                .unwrap_or(current),
            None => self.default_mode(),
        }
    }
}

/// Whether the startup capability probe still has something to learn about
/// a model's thinking, given what a file restored — the outer `None` when it
/// said nothing, `Some(None)` for a known non-reasoner, `Some(Some(_))` for a
/// ladder. Nothing known is the probe's oldest reason
/// (`docs/llm/reasoning.md`); a ladder whose level descriptions were never read
/// — a file from before they were kept — is another (`docs/slash-commands/effort.md` *An
/// older file learns them once*), and one saved before codex's modes were
/// read is the last, where `lists_codex_modes` says the provider's listing
/// is the one that names them ([`ReasoningSupport::owes_codex_modes`]). A
/// ladder whose record was read owes nothing, whatever it said.
#[must_use]
pub fn probe_due(
    restored: Option<&Option<(ReasoningSupport, ThinkingMode)>>,
    lists_codex_modes: bool,
) -> bool {
    match restored {
        None => true,
        Some(None) => false,
        Some(Some((support, _))) => {
            support.descriptions.is_none() || support.owes_codex_modes(lists_codex_modes)
        }
    }
}

/// Does what the session has read of a model's **thinking** stand over what a
/// fresh listing says of it? It does against a record nobody could read
/// ([`ReasoningSupport::unread`]): a llama.cpp router that has put the model
/// to rest knows less of it than a session that has run it. The record's
/// other facts are news all the same. `known` is the state as [`probe_due`]
/// takes it, a known non-reasoner included.
#[must_use]
pub fn stands(
    known: Option<&Option<(ReasoningSupport, ThinkingMode)>>,
    record: Option<&ReasoningSupport>,
) -> bool {
    record.is_some_and(|support| support.descriptions.is_none()) && !probe_due(known, false)
}

/// What a capability probe's answer makes of the session's thinking state
/// (`docs/llm/reasoning.md` *Where the support state comes from*, `docs/slash-commands/effort.md`
/// *An older file learns them once*). `known` is the state the session
/// holds — `None` when it knew nothing — and `record` what the fetched
/// listing says about the model: `Some(Some(_))` its ladder, `Some(None)` a
/// record with no reasoning in it, and `None` a listing that **does not name
/// the model** at all.
///
/// - A ladder replaces what was known, under the mode the user had chosen
///   wherever the fresh ladder still offers it
///   ([`ReasoningSupport::mode_or_default`]). The probe once answered with
///   the default outright, which is right only while nothing was chosen.
/// - A record with no reasoning is the provider's answer: the state clears.
/// - A listing without the model says nothing about it — an alias the
///   provider resolves, a model since delisted — so what the session knows
///   stands. Its descriptions and its persistent mode are marked
///   asked-about, so an older file's state is not asked about again at every
///   launch.
#[must_use]
pub fn after_probe(
    known: Option<(ReasoningSupport, ThinkingMode)>,
    record: Option<Option<ReasoningSupport>>,
) -> Option<(ReasoningSupport, ThinkingMode)> {
    match record {
        Some(Some(support)) => {
            let mode = support.mode_or_default(known.map(|(_, mode)| mode));
            Some((support, mode))
        }
        Some(None) => None,
        None => known.map(|(mut support, mode)| {
            support.descriptions.get_or_insert_default();
            support.can_persist.get_or_insert(false);
            (support, mode)
        }),
    }
}

/// Whether persistent mode stays on under `thinking`, the state a model
/// switch, a resume or a fresh record leaves the session in: only for a model
/// that lists it (`docs/llm/persistent-mode.md`).
#[must_use]
pub fn stays_persistent(on: bool, thinking: Option<&(ReasoningSupport, ThinkingMode)>) -> bool {
    on && thinking.is_some_and(|(support, _)| support.can_persist == Some(true))
}

/// A thinking mode's bare effort label, for the two wires that want the level
/// **on its own** rather than inside [`reasoning_body`]'s object: GitHub
/// Copilot's chat completions, where it is a top-level `reasoning_effort`
/// string (`docs/providers/copilot.md`), and the Responses API, where it is the
/// `effort` field of its own `reasoning` object (`docs/providers/chatgpt.md`).
///
/// Only an explicit effort rides the wire either way. `On` means "the model's
/// own default", and `Off` is expressed by **omitting** the parameter —
/// which is what both of those APIs' opt-in reasoning does anyway, neither
/// having a disable to send. On Copilot an unrecognised value earns the
/// misleading `model_not_supported` 400 rather than a useful error, so the
/// levels offered are gated on what the model's own record advertised.
///
/// One Responses server has a word for Off: xAI's API, whose `none` the
/// request builder sends there itself (`docs/providers/xai.md` *The wire*).
#[must_use]
pub fn effort_label(mode: ThinkingMode) -> Option<&'static str> {
    match mode {
        ThinkingMode::Effort(effort) => Some(effort.as_str()),
        ThinkingMode::On | ThinkingMode::Off => None,
    }
}

/// The request's top-level `reasoning_effort` value for a mode — OpenAI's own
/// spelling, for a chat-completions server that reads it rather than the
/// `reasoning` object ([`super::config::ReasoningParam::ReasoningEffort`],
/// `docs/providers/user-providers.md`). Unlike [`effort_label`]'s opt-in wires, Off has
/// a word here — `none` — since omitting the field leaves a reasoning model
/// at its own default rather than turning it off; `On` sends nothing.
#[must_use]
pub fn reasoning_effort_value(mode: ThinkingMode) -> Option<&'static str> {
    match mode {
        ThinkingMode::Effort(effort) => Some(effort.as_str()),
        ThinkingMode::Off => Some("none"),
        ThinkingMode::On => None,
    }
}

/// The request's `reasoning` object for a mode: an explicit effort, a disable,
/// or nothing at all for [`ThinkingMode::On`] (the model's own default). The
/// Venice-side `disable_thinking` companion is applied by the payload builder
/// (`super::openai`), which knows whether the provider carries a
/// `venice_parameters` table.
#[must_use]
pub fn reasoning_body(mode: ThinkingMode) -> Option<serde_json::Value> {
    match mode {
        ThinkingMode::Off => Some(json!({"enabled": false})),
        ThinkingMode::On => None,
        ThinkingMode::Effort(effort) => Some(json!({"effort": effort.as_str()})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effort_labels_round_trip() {
        for effort in ReasoningEffort::LADDER {
            assert_eq!(ReasoningEffort::parse(effort.as_str()), Some(*effort));
        }
        assert_eq!(
            ReasoningEffort::parse("medium"),
            Some(ReasoningEffort::Medium)
        );
        assert_eq!(
            ReasoningEffort::parse("XHigh"),
            Some(ReasoningEffort::XHigh)
        );
        assert_eq!(ReasoningEffort::parse("nope"), None);
        assert_eq!(ReasoningEffort::parse(""), None);
    }

    #[test]
    fn ladder_orders_minimal_to_max() {
        let labels: Vec<&str> = ReasoningEffort::LADDER.iter().map(|e| e.as_str()).collect();
        assert_eq!(
            labels,
            ["minimal", "low", "medium", "high", "xhigh", "max", "ultra"]
        );
    }

    #[test]
    fn mode_labels_round_trip() {
        assert_eq!(ThinkingMode::Off.label(), "off");
        assert_eq!(ThinkingMode::On.label(), "on");
        assert_eq!(
            ThinkingMode::Effort(ReasoningEffort::Medium).label(),
            "medium"
        );
        for mode in [
            ThinkingMode::Off,
            ThinkingMode::On,
            ThinkingMode::Effort(ReasoningEffort::XHigh),
        ] {
            assert_eq!(ThinkingMode::parse(mode.label()), Some(mode));
        }
        assert_eq!(ThinkingMode::parse("bogus"), None);
    }

    /// The support shape most models advertise: a full effort ladder that can
    /// be disabled.
    fn trio() -> ReasoningSupport {
        ReasoningSupport {
            efforts: vec![
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High,
            ],
            can_disable: true,
            default_effort: None,
            descriptions: None,
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        }
    }

    #[test]
    fn modes_cycle_off_then_the_effort_ladder() {
        let modes = trio().modes();
        assert_eq!(
            modes,
            vec![
                ThinkingMode::Off,
                ThinkingMode::Effort(ReasoningEffort::Low),
                ThinkingMode::Effort(ReasoningEffort::Medium),
                ThinkingMode::Effort(ReasoningEffort::High),
            ]
        );
    }

    #[test]
    fn a_mandatory_reasoner_has_no_off_mode() {
        // OpenRouter's kimi-k3 shape: mandatory, only "max" accepted.
        let support = ReasoningSupport {
            efforts: vec![ReasoningEffort::Max],
            can_disable: false,
            default_effort: None,
            descriptions: None,
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        };
        assert_eq!(
            support.modes(),
            vec![ThinkingMode::Effort(ReasoningEffort::Max)]
        );
    }

    #[test]
    fn an_effortless_reasoner_toggles_on_off() {
        // Venice's supportsReasoning-without-supportsReasoningEffort shape
        // (e.g. Claude through the Agent Zero proxy): no effort parameter, so
        // the cycle is just off ↔ on (the model's own default thinking).
        let support = ReasoningSupport {
            efforts: vec![],
            can_disable: true,
            default_effort: None,
            descriptions: None,
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        };
        assert_eq!(support.modes(), vec![ThinkingMode::Off, ThinkingMode::On]);
    }

    #[test]
    fn default_mode_prefers_medium() {
        assert_eq!(
            trio().default_mode(),
            ThinkingMode::Effort(ReasoningEffort::Medium)
        );
    }

    #[test]
    fn default_mode_prefers_the_providers_own_default_over_medium() {
        // A record naming its own default is asked for exactly that: a model
        // its provider runs at `high` when no effort is sent starts at
        // `high`, not a step below (OpenRouter names `high`, `xhigh`, `max`,
        // `low` or `minimal` on about half the models that name a default —
        // docs/slash-commands/effort.md).
        for default in [
            ReasoningEffort::Low,
            ReasoningEffort::High,
            ReasoningEffort::Medium,
        ] {
            let support = ReasoningSupport {
                default_effort: Some(ThinkingMode::Effort(default)),
                ..trio()
            };
            assert_eq!(support.default_mode(), ThinkingMode::Effort(default));
        }
    }

    #[test]
    fn default_mode_falls_back_to_the_models_default_effort() {
        // OpenRouter's deepseek-v4-flash shape: only xhigh/high, default high.
        let support = ReasoningSupport {
            efforts: vec![ReasoningEffort::High, ReasoningEffort::XHigh],
            can_disable: true,
            default_effort: Some(ThinkingMode::Effort(ReasoningEffort::High)),
            descriptions: None,
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        };
        assert_eq!(
            support.default_mode(),
            ThinkingMode::Effort(ReasoningEffort::High)
        );
    }

    #[test]
    fn default_mode_without_medium_or_a_default_takes_the_middle() {
        let support = ReasoningSupport {
            efforts: vec![
                ReasoningEffort::Low,
                ReasoningEffort::High,
                ReasoningEffort::XHigh,
                ReasoningEffort::Max,
            ],
            can_disable: true,
            default_effort: None,
            descriptions: None,
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        };
        // Four levels, middle = index 4/2 = xhigh — never Off, never a panic.
        assert_eq!(
            support.default_mode(),
            ThinkingMode::Effort(ReasoningEffort::XHigh)
        );
    }

    #[test]
    fn default_mode_of_an_effortless_reasoner_is_on() {
        let support = ReasoningSupport {
            efforts: vec![],
            can_disable: true,
            default_effort: None,
            descriptions: None,
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        };
        assert_eq!(support.default_mode(), ThinkingMode::On);
    }

    #[test]
    fn a_stale_default_effort_outside_the_ladder_is_ignored() {
        // The record's default_effort must actually be offered; otherwise the
        // medium-then-middle fallbacks apply.
        let support = ReasoningSupport {
            efforts: vec![ReasoningEffort::Low, ReasoningEffort::High],
            can_disable: true,
            default_effort: Some(ThinkingMode::Effort(ReasoningEffort::Max)),
            descriptions: None,
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        };
        assert_eq!(
            support.default_mode(),
            ThinkingMode::Effort(ReasoningEffort::High)
        );
    }

    #[test]
    fn a_provider_default_of_off_starts_the_model_without_thinking() {
        // A record can say the model does not think unless asked — a `none`
        // default, or OpenRouter's `default_enabled: false` — and where Off
        // is offered that is where a fresh pick starts (docs/slash-commands/effort.md *The
        // default*).
        let support = ReasoningSupport {
            default_effort: Some(ThinkingMode::Off),
            ..trio()
        };
        assert_eq!(support.default_mode(), ThinkingMode::Off);
        assert_eq!(support.mode_or_default(None), ThinkingMode::Off);
        // A level the user chose still stands over it.
        let high = ThinkingMode::Effort(ReasoningEffort::High);
        assert_eq!(support.mode_or_default(Some(high)), high);
    }

    #[test]
    fn a_default_of_off_on_a_model_that_cannot_stop_thinking_is_no_default() {
        // Off is not a mode a mandatory reasoner has, so the fallbacks apply.
        let support = ReasoningSupport {
            can_disable: false,
            default_effort: Some(ThinkingMode::Off),
            ..trio()
        };
        assert_eq!(
            support.default_mode(),
            ThinkingMode::Effort(ReasoningEffort::Medium)
        );
    }

    #[test]
    fn a_providers_none_reads_as_off() {
        // `none` is the word the APIs use for a model that does not think;
        // read wherever a mode label is, so a record or a file naming it as
        // the default keeps that meaning.
        assert_eq!(ThinkingMode::parse("none"), Some(ThinkingMode::Off));
        assert_eq!(ThinkingMode::parse(" NONE "), Some(ThinkingMode::Off));
        // …but it is never a rung of the ladder.
        assert_eq!(ReasoningEffort::parse("none"), None);
    }

    #[test]
    fn next_mode_cycles_and_wraps() {
        let support = trio();
        let low = ThinkingMode::Effort(ReasoningEffort::Low);
        let medium = ThinkingMode::Effort(ReasoningEffort::Medium);
        let high = ThinkingMode::Effort(ReasoningEffort::High);
        assert_eq!(support.next_mode(ThinkingMode::Off), low);
        assert_eq!(support.next_mode(low), medium);
        assert_eq!(support.next_mode(medium), high);
        assert_eq!(support.next_mode(high), ThinkingMode::Off, "wraps to Off");
    }

    #[test]
    fn next_mode_from_an_unknown_current_lands_on_the_default() {
        // A stale persisted mode the model no longer offers must not wedge the
        // cycle — step to the default rather than panicking or sticking.
        let support = trio();
        assert_eq!(
            support.next_mode(ThinkingMode::Effort(ReasoningEffort::Max)),
            support.default_mode()
        );
    }

    #[test]
    fn single_mode_support_cycles_in_place() {
        let support = ReasoningSupport {
            efforts: vec![ReasoningEffort::Max],
            can_disable: false,
            default_effort: None,
            descriptions: None,
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        };
        let max = ThinkingMode::Effort(ReasoningEffort::Max);
        assert_eq!(support.next_mode(max), max);
    }

    #[test]
    fn copilot_spells_an_effort_as_a_top_level_string() {
        // Copilot's chat-completions endpoint takes `reasoning_effort`, not
        // the `reasoning` object — and the object, being an unknown field
        // there, risks a 400 that blames the model.
        assert_eq!(
            effort_label(ThinkingMode::Effort(ReasoningEffort::High)),
            Some("high")
        );
        assert_eq!(
            effort_label(ThinkingMode::Effort(ReasoningEffort::Minimal)),
            Some("minimal")
        );
        // On = the model's own default, Off = omit it: reasoning is opt-in.
        assert_eq!(effort_label(ThinkingMode::On), None);
        assert_eq!(effort_label(ThinkingMode::Off), None);
    }

    #[test]
    fn reasoning_body_maps_the_modes() {
        use serde_json::json;
        assert_eq!(
            reasoning_body(ThinkingMode::Effort(ReasoningEffort::Medium)),
            Some(json!({"effort": "medium"}))
        );
        assert_eq!(
            reasoning_body(ThinkingMode::Off),
            Some(json!({"enabled": false}))
        );
        // On = the model's own default — no reasoning key at all.
        assert_eq!(reasoning_body(ThinkingMode::On), None);
    }

    #[test]
    fn a_reasoning_effort_server_hears_off_as_none() {
        // OpenAI's own top-level string, for a server that reads it rather
        // than the `reasoning` object (`reasoning_param`,
        // docs/providers/user-providers.md). Unlike Copilot's opt-in, Off has a word
        // here, `none`, and omitting the field would leave a reasoning model
        // at its default instead of turning it off.
        assert_eq!(
            reasoning_effort_value(ThinkingMode::Effort(ReasoningEffort::XHigh)),
            Some("xhigh")
        );
        assert_eq!(reasoning_effort_value(ThinkingMode::Off), Some("none"));
        assert_eq!(reasoning_effort_value(ThinkingMode::On), None);
    }

    // ===== what each level is for, and the probe's answer (docs/slash-commands/effort.md) =====

    /// Every mode there is: off, on, and the whole ladder.
    fn every_mode() -> Vec<ThinkingMode> {
        [ThinkingMode::Off, ThinkingMode::On]
            .into_iter()
            .chain(
                ReasoningEffort::LADDER
                    .iter()
                    .map(|&e| ThinkingMode::Effort(e)),
            )
            .collect()
    }

    #[test]
    fn every_mode_has_a_built_in_description_that_reads_whole() {
        // The line the `/effort` page shows where a provider's record says
        // nothing about a level: one for every mode, each its own, and short
        // enough to read whole on one row of a standard terminal.
        use unicode_width::UnicodeWidthStr;
        let mut seen = std::collections::HashSet::new();
        for mode in every_mode() {
            let text = mode.description();
            assert!(!text.trim().is_empty(), "{mode:?}: no description");
            assert!(
                text.width() <= 60,
                "{mode:?}: {text:?} is too long to read whole"
            );
            assert!(
                !text.ends_with('.'),
                "{mode:?}: a line, not a sentence: {text:?}"
            );
            assert!(seen.insert(text), "{mode:?}: {text:?} describes two modes");
        }
    }

    #[test]
    fn descriptions_are_kept_one_per_mode_in_ladder_order() {
        let high = ThinkingMode::Effort(ReasoningEffort::High);
        let low = ThinkingMode::Effort(ReasoningEffort::Low);
        let medium = ThinkingMode::Effort(ReasoningEffort::Medium);
        let notes = LevelDescriptions::new([
            (high, "Greater depth".to_string()),
            (ThinkingMode::Off, "No reasoning".to_string()),
            (low, "Fast".to_string()),
            // A mode described twice keeps what was said first…
            (high, "said again".to_string()),
            // …and one described with nothing is not described.
            (medium, "   ".to_string()),
        ]);
        let listed: Vec<(ThinkingMode, &str)> = notes.iter().collect();
        assert_eq!(
            listed,
            [
                (ThinkingMode::Off, "No reasoning"),
                (low, "Fast"),
                (high, "Greater depth"),
            ],
            "off, then the ladder lowest first — never the record's order"
        );
        assert_eq!(notes.get(high), Some("Greater depth"));
        assert_eq!(notes.get(medium), None);
        assert!(!notes.is_empty());
        assert!(LevelDescriptions::default().is_empty());
        // The order a record listed them in never shows, so two readings of
        // the same words are the same value (a persisted blob round-trips).
        assert_eq!(
            notes,
            LevelDescriptions::new([
                (low, "Fast".to_string()),
                (high, "Greater depth".to_string()),
                (ThinkingMode::Off, "No reasoning".to_string()),
            ])
        );
    }

    #[test]
    fn a_description_is_one_bounded_line_of_plain_text() {
        // A provider's text is a string off the network: it is shown on one
        // row of a page, so line breaks and tabs fold to single spaces, a
        // control character never reaches the terminal, and a text past the
        // bound is cut with a mark saying so.
        let notes = LevelDescriptions::new([(
            ThinkingMode::On,
            "  Fast\n\tresponses\u{1b}[31m  here ".to_string(),
        )]);
        assert_eq!(
            notes.get(ThinkingMode::On),
            Some("Fast responses [31m here")
        );
        let long = "x".repeat(LEVEL_DESCRIPTION_MAX_CHARS + 50);
        let cut = LevelDescriptions::new([(ThinkingMode::On, long)]);
        let text = cut.get(ThinkingMode::On).expect("kept, cut");
        assert_eq!(text.chars().count(), LEVEL_DESCRIPTION_MAX_CHARS + 1);
        assert!(text.ends_with('…'), "{text:?}");
    }

    #[test]
    fn describe_gives_the_providers_words_and_else_the_built_in_line() {
        let medium = ThinkingMode::Effort(ReasoningEffort::Medium);
        let high = ThinkingMode::Effort(ReasoningEffort::High);
        let support = ReasoningSupport {
            descriptions: Some(LevelDescriptions::new([(
                medium,
                "Balances speed and reasoning depth".to_string(),
            )])),
            ..trio()
        };
        assert_eq!(
            support.describe(medium),
            "Balances speed and reasoning depth"
        );
        assert_eq!(support.describe(high), high.description());
        assert_eq!(
            support.describe(ThinkingMode::Off),
            ThinkingMode::Off.description()
        );
        // Not known yet (a state restored from an older file) reads as
        // nothing said.
        assert_eq!(trio().describe(medium), medium.description());
    }

    #[test]
    fn an_unread_record_offers_on_and_off_and_is_asked_about_again() {
        // A llama.cpp router knows a model's thinking once it has loaded it
        // (docs/providers/llama-cpp.md): until then on and off are offered,
        // and the state stays due for another look.
        let unread = ReasoningSupport::unread();
        assert_eq!(unread.modes(), [ThinkingMode::Off, ThinkingMode::On]);
        assert_eq!(unread.default_mode(), ThinkingMode::On);
        let state = after_probe(None, Some(Some(unread.clone())));
        assert_eq!(state, Some((unread, ThinkingMode::On)));
        assert!(probe_due(Some(&state), false), "nobody has read it yet");
        // The choice made meanwhile survives the ladder that replaces it.
        let off = state.map(|(support, _)| (support, ThinkingMode::Off));
        let read = after_probe(off, Some(Some(trio())));
        assert_eq!(read.map(|(_, mode)| mode), Some(ThinkingMode::Off));
    }

    #[test]
    fn what_was_read_of_a_model_stands_over_a_record_nobody_could_read() {
        // The router put the model to rest: its listing knows less than the
        // session does, of a ladder and of a model with none alike.
        let unread = ReasoningSupport::unread();
        let mut ladder = trio();
        ladder.descriptions = Some(LevelDescriptions::NONE);
        let known = Some((ladder.clone(), ThinkingMode::Off));
        assert!(stands(Some(&known), Some(&unread)));
        assert!(stands(Some(&None), Some(&unread)));
        // Nothing known, or known no better: the record is news.
        assert!(!stands(None, Some(&unread)));
        let same = Some((unread.clone(), ThinkingMode::On));
        assert!(!stands(Some(&same), Some(&unread)));
        // A record that was read always is.
        assert!(!stands(Some(&known), Some(&ladder)));
        assert!(!stands(Some(&known), None));
    }

    #[test]
    fn mode_or_default_keeps_a_mode_the_ladder_still_offers() {
        let support = trio();
        let high = ThinkingMode::Effort(ReasoningEffort::High);
        assert_eq!(support.mode_or_default(Some(high)), high);
        assert_eq!(
            support.mode_or_default(Some(ThinkingMode::Off)),
            ThinkingMode::Off
        );
        // A mode the ladder does not offer, or none chosen at all, is the
        // default's to decide.
        assert_eq!(
            support.mode_or_default(Some(ThinkingMode::Effort(ReasoningEffort::Max))),
            support.default_mode()
        );
        assert_eq!(support.mode_or_default(None), support.default_mode());
    }

    #[test]
    fn a_probe_is_due_for_a_state_never_read_or_never_described() {
        // What the startup probe is owed (docs/slash-commands/effort.md *An older file
        // learns them once*): a model nothing is known about, and one whose
        // ladder a file from before descriptions were kept restored. A known
        // non-reasoner, and a ladder whose record was read — whatever it
        // said — owe it nothing.
        let high = ThinkingMode::Effort(ReasoningEffort::High);
        assert!(probe_due(None, false), "nothing known");
        assert!(!probe_due(Some(&None), false), "a known non-reasoner");
        assert!(
            probe_due(Some(&Some((trio(), high))), false),
            "never described"
        );
        let read = ReasoningSupport {
            descriptions: Some(LevelDescriptions::NONE),
            ..trio()
        };
        assert!(
            !probe_due(Some(&Some((read, high))), false),
            "read, said nothing"
        );
    }

    #[test]
    fn a_probe_asks_the_one_listing_that_can_name_persistent_mode_once() {
        // A ladder saved before the mode was read (docs/llm/persistent-mode.md)
        // owes the ChatGPT listing one look. No other provider's could say
        // anything, so none is asked, and an answer of either kind settles it.
        let high = ThinkingMode::Effort(ReasoningEffort::High);
        let saved = |can_persist| {
            let support = ReasoningSupport {
                descriptions: Some(LevelDescriptions::NONE),
                can_persist,
                ..trio()
            };
            Some((support, high))
        };
        assert!(probe_due(Some(&saved(None)), true));
        assert!(!probe_due(Some(&saved(None)), false));
        for known in [Some(true), Some(false)] {
            assert!(!probe_due(Some(&saved(known)), true), "{known:?}");
        }
        assert!(!probe_due(Some(&None), true), "a known non-reasoner");
        // A `/model` pick owes no more than the mode, so a row whose levels
        // were never described is still one that knows its model.
        let picked = |can_persist| ReasoningSupport {
            can_persist,
            ..trio()
        };
        assert!(picked(None).owes_codex_modes(true));
        assert!(!picked(None).owes_codex_modes(false));
        assert!(!picked(Some(false)).owes_codex_modes(true));
    }

    #[test]
    fn a_ladder_saved_without_what_ultra_is_asked_for_at_owes_a_look_too() {
        // docs/llm/ultra.md: until then the level is one like the rest.
        let saved = |ultra_effort| ReasoningSupport {
            can_persist: Some(false),
            ..up_to_ultra(ultra_effort)
        };
        assert!(saved(None).owes_codex_modes(true));
        assert!(!saved(None).owes_codex_modes(false), "a gateway's own");
        assert!(!saved(Some(ReasoningEffort::Max)).owes_codex_modes(true));
    }

    #[test]
    fn a_model_with_persistent_mode_owes_what_it_is_told_until_its_record_is_read() {
        // A file and a kept list say that the mode is there and no more
        // (docs/llm/persistent-mode.md). A record that gives nothing was read
        // all the same, and a model without the mode has nothing to say.
        let owes = |can_persist, told: Option<&str>| {
            ReasoningSupport {
                can_persist,
                persistent_instructions: told.map(|text| {
                    Arc::new(PersistentInstructions {
                        text: text.into(),
                        budget: None,
                    })
                }),
                ..trio()
            }
            .owes_instructions()
        };
        assert!(owes(Some(true), None));
        assert!(!owes(Some(true), Some("Keep at it.")));
        assert!(!owes(Some(true), Some("")));
        assert!(!owes(Some(false), None));
        assert!(!owes(None, None));
    }

    const ULTRA: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::Ultra);
    const MAX: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::Max);
    const XHIGH: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::XHigh);
    const MEDIUM: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::Medium);

    /// A ladder with `ultra` on top, asked for as `ultra_effort` says.
    fn up_to_ultra(ultra_effort: Option<ReasoningEffort>) -> ReasoningSupport {
        ReasoningSupport {
            efforts: vec![
                ReasoningEffort::Medium,
                ReasoningEffort::XHigh,
                ReasoningEffort::Max,
                ReasoningEffort::Ultra,
            ],
            ultra_effort,
            ..trio()
        }
    }

    #[test]
    fn a_chatgpt_models_ultra_is_asked_for_at_the_level_its_record_names() {
        // docs/llm/ultra.md: a way of working, not a depth. Where no record
        // gives it one, `ultra` is a level like any other.
        let chatgpt = up_to_ultra(Some(ReasoningEffort::XHigh));
        assert!(chatgpt.delegates(ULTRA));
        assert_eq!(chatgpt.requested(ULTRA), XHIGH);
        for other in [ThinkingMode::Off, XHIGH, MAX] {
            assert!(!chatgpt.delegates(other), "{other:?}");
            assert_eq!(chatgpt.requested(other), other);
        }
        let gateway = up_to_ultra(None);
        assert!(!gateway.delegates(ULTRA));
        assert_eq!(gateway.requested(ULTRA), ULTRA);
    }

    #[test]
    fn no_new_conversation_starts_at_a_chatgpt_models_ultra() {
        let chatgpt = up_to_ultra(Some(ReasoningEffort::XHigh));
        assert_eq!(chatgpt.lasting(XHIGH, Some(MAX)), XHIGH, "any other lasts");
        assert_eq!(chatgpt.lasting(ULTRA, Some(MAX)), MAX, "the one before it");
        assert_eq!(chatgpt.lasting(ULTRA, None), MEDIUM, "else the default");
        let low = ThinkingMode::Effort(ReasoningEffort::Low);
        assert_eq!(chatgpt.lasting(ULTRA, Some(low)), MEDIUM, "not its level");
        assert_eq!(chatgpt.lasting(ULTRA, Some(ULTRA)), MEDIUM);
        assert_eq!(up_to_ultra(None).lasting(ULTRA, Some(MAX)), ULTRA);
        // Nor where the record itself names it as the default.
        let named = ReasoningSupport {
            default_effort: Some(ULTRA),
            ..chatgpt
        };
        assert_eq!(named.default_mode(), MEDIUM);
    }

    #[test]
    fn ctrl_t_passes_a_chatgpt_models_ultra_by() {
        // Many agents spend a plan fast, so it is chosen on the `/effort` page
        // and never one key press past `max`, codex's rule for its key too.
        let chatgpt = up_to_ultra(Some(ReasoningEffort::XHigh));
        assert_eq!(chatgpt.next_mode(MAX), ThinkingMode::Off);
        assert_eq!(chatgpt.next_mode(ULTRA), ThinkingMode::Off, "and out of it");
        assert!(chatgpt.modes().contains(&ULTRA), "the page offers it");
        assert_eq!(up_to_ultra(None).next_mode(MAX), ULTRA);
    }

    #[test]
    fn what_a_chatgpt_models_ultra_is_for_names_its_cost() {
        let line = "Maximum reasoning with automatic task delegation";
        let mut chatgpt = up_to_ultra(Some(ReasoningEffort::XHigh));
        assert_eq!(
            chatgpt.describe(ULTRA),
            "Hands work to subagents by itself, for big jobs that divide · highest usage",
            "a record that says nothing of it"
        );
        chatgpt.descriptions = Some(LevelDescriptions::new([(ULTRA, line.to_string())]));
        assert_eq!(chatgpt.describe(ULTRA), format!("{line} · highest usage"));
        assert_eq!(chatgpt.describe(MAX), MAX.description());
        chatgpt.ultra_effort = None;
        assert_eq!(chatgpt.describe(ULTRA), line);
    }

    #[test]
    fn persistent_mode_outlives_only_a_move_to_a_model_that_lists_it() {
        // One rule for a `/model` switch, a resume and a fresh record
        // (docs/llm/persistent-mode.md).
        let thinking = |can_persist| {
            let support = ReasoningSupport {
                can_persist,
                ..trio()
            };
            (support, ThinkingMode::Effort(ReasoningEffort::High))
        };
        assert!(stays_persistent(true, Some(&thinking(Some(true)))));
        for unlisted in [Some(false), None] {
            let thinking = thinking(unlisted);
            assert!(!stays_persistent(true, Some(&thinking)), "{unlisted:?}");
        }
        assert!(
            !stays_persistent(true, None),
            "a model that does not reason"
        );
        assert!(
            !stays_persistent(false, Some(&thinking(Some(true)))),
            "nothing turns it on by itself"
        );
    }

    #[test]
    fn a_probes_ladder_replaces_the_known_one_and_keeps_the_chosen_mode() {
        // The refresh an older file's state gets (docs/slash-commands/effort.md): the fresh
        // record's ladder and descriptions, under the mode the user chose.
        let high = ThinkingMode::Effort(ReasoningEffort::High);
        let fresh = ReasoningSupport {
            descriptions: Some(LevelDescriptions::new([(high, "Deep".to_string())])),
            ..trio()
        };
        assert_eq!(
            after_probe(Some((trio(), high)), Some(Some(fresh.clone()))),
            Some((fresh.clone(), high))
        );
        // A mode the fresh ladder dropped falls to its default…
        let max = ThinkingMode::Effort(ReasoningEffort::Max);
        assert_eq!(
            after_probe(Some((trio(), max)), Some(Some(fresh.clone()))),
            Some((fresh.clone(), fresh.default_mode()))
        );
        // …as does a model nothing was known about.
        assert_eq!(
            after_probe(None, Some(Some(fresh.clone()))),
            Some((fresh.clone(), fresh.default_mode()))
        );
    }

    #[test]
    fn a_record_that_lists_no_reasoning_clears_the_state() {
        // The record is the provider's answer: named, and not a reasoner.
        let high = ThinkingMode::Effort(ReasoningEffort::High);
        assert_eq!(after_probe(Some((trio(), high)), Some(None)), None);
        assert_eq!(after_probe(None, Some(None)), None);
    }

    #[test]
    fn a_listing_that_does_not_name_the_model_leaves_what_is_known() {
        // An alias the provider resolves, a model since delisted: the
        // listing says nothing about it, so the ladder the session holds
        // stands — marked as asked, so the next launch does not ask again.
        let high = ThinkingMode::Effort(ReasoningEffort::High);
        let kept = after_probe(Some((trio(), high)), None).expect("the state stands");
        assert_eq!(kept.1, high);
        assert_eq!(kept.0.efforts, trio().efforts);
        assert_eq!(
            kept.0.descriptions,
            Some(LevelDescriptions::default()),
            "asked, and nothing was said"
        );
        assert_eq!(kept.0.can_persist, Some(false), "nor asked about again");
        // What a record did say is never thrown away for it.
        let described = ReasoningSupport {
            descriptions: Some(LevelDescriptions::new([(high, "Deep".to_string())])),
            can_persist: Some(true),
            ..trio()
        };
        assert_eq!(
            after_probe(Some((described.clone(), high)), None),
            Some((described, high))
        );
        // Nothing known and nothing listed is still nothing.
        assert_eq!(after_probe(None, None), None);
    }
}
