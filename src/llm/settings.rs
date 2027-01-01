//! The persisted `/model` selection — kept **per working directory**, so each
//! project runs the model that was picked *in* it, with the last choice made
//! anywhere seeding a directory launched in for the first time
//! (`docs/config/per-directory-state.md`). Written to `~/.alter-zero/config.json` by
//! the boundary (`tui::config`); the parse/serialize here is **pure and
//! unit-tested**, like the `.env` keystore's. See `docs/llm/llm.md`.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use super::config::WireApi;
use super::fast_mode;
use super::reasoning::{LevelDescriptions, ReasoningEffort, ReasoningSupport, ThinkingMode};
use super::service_tier::{ServiceTier, SpeedState};

/// The persisted `config.json`.
///
/// The **top-level** fields are the *last* selection made anywhere — the seed
/// a directory launched in for the first time takes ([`Settings::adopt`]) —
/// and also exactly the pre-directory file, so a `config.json` written before
/// selections were per directory still loads and applies everywhere until a
/// directory chooses otherwise. [`projects`](Self::projects) holds each
/// directory's own. Every field is optional so an old, partial, or future file
/// still loads — a missing key just leaves that setting unset, and unknown
/// keys are ignored.
///
/// ```json
/// {
///   "provider": "openrouter",
///   "model": "openai/gpt-4o-mini",
///   "projects": {
///     "/home/user/project": { "provider": "a0_venice", "model": "llama-3.3-70b" }
///   }
/// }
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// The provider id of the last selection made anywhere (e.g. `openrouter`)
    /// — read through `canonical_provider`, so a file naming a provider by
    /// an id it has since shed still loads.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "canonical_provider_opt"
    )]
    pub provider: Option<String>,
    /// The model id of the last selection made anywhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The saved model's reasoning capability + chosen mode, when it supports
    /// thinking — restored at startup so the Ctrl+T cycle needs no refetch.
    /// See `docs/llm/reasoning.md`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<ThinkingSettings>,
    /// The saved model's image-input support, when its `/v1/models` record
    /// said either way — restored at startup so the backend gates image
    /// attachments without a re-probe. Absent = unknown (a legacy file, or a
    /// provider whose records don't say) — the probe finds out. See
    /// `docs/tools/tools.md`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vision: Option<bool>,
    /// The saved model's context window in tokens, when its `/v1/models`
    /// record reported one — restored at startup so the footer's
    /// `{used}/{window} ({pct}%)` gauge (and the auto-compact trigger) work
    /// without a re-probe. Absent = unknown. See `docs/context/compact.md`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<u64>,
    /// The saved model's speed tiers and the choice over them
    /// (`docs/llm/fast-mode.md`) — restored at startup so the tier commands
    /// start where they left off and the tier rides the first request. Absent = unknown (a
    /// legacy file) — the probe finds out; the empty blob is the marker for a
    /// model known to list none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<SpeedSettings>,
    /// One entry per working directory (its absolute path): the selection
    /// made *in* that directory, or the last one pinned there at its first
    /// launch. Omitted when empty, so a file with no entries is byte-for-byte
    /// the old shape. See `docs/config/per-directory-state.md`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub projects: BTreeMap<String, ModelSelection>,
}

/// One saved `/model` selection: the provider/model pair plus what is known
/// about the model — its reasoning state, image-input support and context
/// window, each `None` until the picker's record or the startup probe says.
/// The shape of a [`Settings::projects`] entry, and of the top-level "last"
/// selection read back through [`Settings::last`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSelection {
    /// The provider id (e.g. `openrouter`) — read through
    /// `canonical_provider`, so a directory's entry, or a rollout's
    /// `model` record (`docs/sessions/session-model.md`), written under an id the
    /// provider has since shed still lands on it.
    #[serde(deserialize_with = "canonical_provider")]
    pub provider: String,
    /// The model id.
    pub model: String,
    /// The model's reasoning capability + chosen mode (`docs/llm/reasoning.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<ThinkingSettings>,
    /// The model's image-input support (`docs/tools/tools.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vision: Option<bool>,
    /// The model's context window in tokens (`docs/context/compact.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<u64>,
    /// The model's speed tiers and the `/fast` choice (`docs/llm/fast-mode.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<SpeedSettings>,
    /// Whether the conversation runs in persistent mode
    /// (`docs/llm/persistent-mode.md`), left out while it does not. A
    /// rollout's record alone carries it: [`Settings`] drops it, so a new
    /// session never starts in the mode.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub persistent_mode: bool,
}

/// Deserialize a provider id as this build spells it — the ChatGPT Codex
/// provider's old `openai_chatgpt` reads as `chatgpt_codex`
/// ([`chatgpt::canonical_provider_id`](super::chatgpt::canonical_provider_id)),
/// every other id as itself — so renaming a provider costs no saved
/// selection its model. Serialization writes the canonical id back, which
/// is how a file migrates on its next write.
fn canonical_provider<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    String::deserialize(deserializer)
        .map(|id| super::chatgpt::canonical_provider_id(&id).to_string())
}

/// `canonical_provider` for the optional top-level id.
fn canonical_provider_opt<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(deserializer)
        .map(|id| id.map(|id| super::chatgpt::canonical_provider_id(&id).to_string()))
}

impl ModelSelection {
    /// A bare selection — the pair, nothing yet known about the model.
    #[must_use]
    pub fn new(provider: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            provider: provider.into(),
            model: model.into(),
            thinking: None,
            vision: None,
            context: None,
            speed: None,
            persistent_mode: false,
        }
    }

    /// The same selection with the model's reasoning state attached (`None`
    /// = unknown; [`ThinkingSettings::unsupported`] for a known non-reasoner).
    #[must_use]
    pub fn with_thinking(mut self, thinking: Option<ThinkingSettings>) -> Self {
        self.thinking = thinking;
        self
    }

    /// The same selection at another of the model's thinking levels.
    #[must_use]
    pub fn with_level(mut self, mode: ThinkingMode) -> Self {
        if let Some(thinking) = &mut self.thinking
            && thinking.supported != Some(false)
        {
            thinking.mode = Some(mode.label().to_string());
        }
        self
    }

    /// The selection as what a new session starts on, where it names a ChatGPT
    /// model: `ultra` is a conversation's own there (`docs/llm/ultra.md`), and
    /// a build from before that kept it like any level.
    #[must_use]
    pub fn without_ultra(mut self) -> Self {
        if let Some(thinking) = &mut self.thinking {
            let ultra = ReasoningEffort::Ultra.as_str();
            thinking.mode = thinking.mode.take().filter(|mode| mode != ultra);
        }
        self
    }

    /// The same selection with the model's image-input support attached.
    #[must_use]
    pub fn with_vision(mut self, vision: Option<bool>) -> Self {
        self.vision = vision;
        self
    }

    /// The same selection with the model's context window attached.
    #[must_use]
    pub fn with_context(mut self, context: Option<u64>) -> Self {
        self.context = context;
        self
    }

    /// The same selection with the model's speed blob attached (`None` =
    /// unknown; [`SpeedSettings::from_state`]`(None)` for a model known to
    /// list no tier).
    #[must_use]
    pub fn with_speed(mut self, speed: Option<SpeedSettings>) -> Self {
        self.speed = speed;
        self
    }

    /// The same selection with persistent mode on or off.
    #[must_use]
    pub fn with_persistent(mut self, persistent: bool) -> Self {
        self.persistent_mode = persistent;
        self
    }

    /// Take over whether the conversation is in persistent mode from
    /// `stand_in`, the model it goes on with while this one, which its record
    /// names, can't be had (`docs/sessions/session-model.md`). One that lacks
    /// the mode, or is not known to have it, says nothing: it is off there
    /// because it has to be, not because the user left it.
    pub fn follow_mode(&mut self, stand_in: &Self) {
        let has_mode = stand_in
            .thinking
            .as_ref()
            .is_some_and(|thinking| thinking.can_persist == Some(true));
        if has_mode {
            self.persistent_mode = stand_in.persistent_mode;
        }
    }

    /// This saved selection after a session's, `now`, of the same model: with
    /// what the user just `chosen` in it, or, for `None`, with what a listing
    /// has just said of the model. No more than that: the level and the speed
    /// `now` is at are its conversation's, which may have come back at its own
    /// (`docs/sessions/session-model.md`), and this is what new ones start on.
    fn updated(&self, now: &Self, chosen: Option<ModelChoice>) -> Self {
        let mut saved = self.clone().with_persistent(false);
        let level = self
            .thinking
            .as_ref()
            .and_then(|own| own.mode.as_deref())
            .and_then(ThinkingMode::parse);
        let ladder = now.thinking.as_ref().and_then(ThinkingSettings::to_seed);
        match chosen {
            Some(ModelChoice::Level) => {
                saved.thinking = now.thinking.clone();
                if let Some((support, mode)) = ladder {
                    saved = saved.with_level(support.lasting(mode, level));
                }
            }
            Some(ModelChoice::Speed) => saved.speed = now.speed.clone(),
            None => {
                let tier = self.speed.as_ref().and_then(|own| own.tier.clone());
                saved = now.clone().with_persistent(false);
                if let Some((support, _)) = ladder {
                    saved = saved.with_level(support.starting(level));
                }
                if let Some(speed) = &mut saved.speed {
                    speed.tier = tier.filter(|id| speed.tiers.iter().any(|tier| tier.id == *id));
                }
            }
        }
        saved
    }

    /// The `(provider, model)` pair — what makes two selections the *same*
    /// model, whatever each knows about it.
    #[must_use]
    pub fn pair(&self) -> (&str, &str) {
        (&self.provider, &self.model)
    }
}

/// What the user just switched about the model in use, and so what a save of it
/// carries over to new sessions ([`Settings::record_capabilities`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelChoice {
    /// Its thinking level: Ctrl+T, `/effort` (`docs/llm/reasoning.md`).
    Level,
    /// Its speed tier: `/fast` (`docs/llm/fast-mode.md`).
    Speed,
}

/// The persisted reasoning state, as plain labels so a hand-edited or
/// future-versioned file still loads ([`ThinkingSettings::to_state`] skips
/// what it can't parse). See `docs/llm/reasoning.md`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThinkingSettings {
    /// `Some(false)` records "this model has no thinking" so startup doesn't
    /// re-probe `/v1/models` for it; absent/`Some(true)` means the rest of the
    /// blob describes a real reasoning state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supported: Option<bool>,
    /// The chosen [`ThinkingMode`] label (`off`/`on`/an effort name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// The model's accepted effort labels (empty = an on/off-only reasoner).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub efforts: Option<Vec<String>>,
    /// Whether the model's reasoning can be turned off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_disable: Option<bool>,
    /// The level the provider's record names as the model's default, when
    /// it names one — an effort's label, or `off` for a model that does not
    /// think unless asked (`docs/slash-commands/effort.md` *The default*). An older build
    /// reads `off` as no default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_effort: Option<String>,
    /// What the model's record says each level is for, mode label → line
    /// (`docs/slash-commands/effort.md`). The key is **absent** until a record has been
    /// read for it — a blob written before descriptions were kept, which
    /// the startup probe then asks about once — and an empty object once one
    /// was read and described nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descriptions: Option<BTreeMap<String, String>>,
    /// Whether the model lists persistent mode, absent until its record has
    /// been read for it ([`ReasoningSupport::can_persist`]). Whether the mode
    /// is *on* is [`ModelSelection::persistent_mode`]'s.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_persist: Option<bool>,
    /// The level a request asks for at `ultra`
    /// ([`ReasoningSupport::ultra_effort`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ultra_effort: Option<String>,
}

impl ThinkingSettings {
    /// The blob recording a live reasoning state.
    #[must_use]
    pub fn from_state(support: &ReasoningSupport, mode: ThinkingMode) -> Self {
        Self {
            supported: Some(true),
            mode: Some(mode.label().to_string()),
            efforts: Some(
                support
                    .efforts
                    .iter()
                    .map(|e| e.as_str().to_string())
                    .collect(),
            ),
            can_disable: Some(support.can_disable),
            default_effort: support.default_effort.map(|m| m.label().to_string()),
            descriptions: support.descriptions.as_ref().map(|notes| {
                notes
                    .labelled()
                    .into_iter()
                    .map(|(label, text)| (label.to_string(), text.to_string()))
                    .collect()
            }),
            can_persist: support.can_persist,
            ultra_effort: support.ultra_effort.map(|e| e.as_str().to_string()),
        }
    }

    /// The marker blob for a model known to have no thinking at all — startup
    /// then skips the support probe entirely.
    #[must_use]
    pub fn unsupported() -> Self {
        Self {
            supported: Some(false),
            ..Self::default()
        }
    }

    /// What to seed [`crate::app::App::set_thinking`] with: `None` for the
    /// [`unsupported`](Self::unsupported) marker, else the restored state.
    #[must_use]
    pub fn to_seed(&self) -> Option<(ReasoningSupport, ThinkingMode)> {
        if self.supported == Some(false) {
            return None;
        }
        Some(self.to_state())
    }

    /// Restore the live state: unknown effort labels are skipped, and a mode
    /// the restored support doesn't offer (or that doesn't parse) falls back
    /// to its default — a stale file degrades, never wedges.
    #[must_use]
    pub fn to_state(&self) -> (ReasoningSupport, ThinkingMode) {
        let support = ReasoningSupport {
            efforts: self
                .efforts
                .as_deref()
                .unwrap_or_default()
                .iter()
                .filter_map(|label| ReasoningEffort::parse(label))
                .collect(),
            can_disable: self.can_disable.unwrap_or(true),
            default_effort: self.default_effort.as_deref().and_then(ThinkingMode::parse),
            descriptions: self.descriptions.as_ref().map(|labelled| {
                LevelDescriptions::from_labelled(
                    labelled
                        .iter()
                        .map(|(label, text)| (label.as_str(), text.as_str())),
                )
            }),
            can_persist: self.can_persist,
            persistent_instructions: None,
            ultra_effort: self
                .ultra_effort
                .as_deref()
                .and_then(ReasoningEffort::parse),
        };
        let mode = self
            .mode
            .as_deref()
            .and_then(ThinkingMode::parse)
            .filter(|m| support.modes().contains(m))
            .unwrap_or_else(|| support.default_mode());
        (support, mode)
    }
}

/// The persisted speed state (`docs/llm/fast-mode.md`): the tiers the model's
/// record listed and the selected one's wire id, kept beside the thinking
/// blob. The **empty** blob (`{}`) records "this model lists no tier" so
/// startup doesn't re-probe `/models` for it, the way
/// [`ThinkingSettings::unsupported`] does for reasoning; an absent blob is a
/// file from before the feature — unknown, and probed. A hand-edited or stale
/// file degrades: a chosen tier the list no longer offers reads as standard
/// ([`SpeedState::new`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpeedSettings {
    /// The tiers the record listed, in its order (the cycle's order).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tiers: Vec<ServiceTier>,
    /// The selected tier's wire id; absent is standard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
}

impl SpeedSettings {
    /// The blob recording a live state — or, for `None`, the marker for a
    /// model known to list no tier.
    #[must_use]
    pub fn from_state(state: Option<&SpeedState>) -> Self {
        state.map_or_else(Self::default, |state| Self {
            tiers: state.tiers.clone(),
            tier: state.tier.clone(),
        })
    }

    /// What to seed `App::set_speed` with: `None` for the no-tier marker,
    /// else the restored state (a stale choice falling back to standard).
    #[must_use]
    pub fn to_state(&self) -> Option<SpeedState> {
        SpeedState::new(self.tiers.clone(), self.tier.clone())
    }

    /// The blob a persist should write — the **three-state** rule the
    /// boundary's `persist` follows. `known` says whether the tiers were ever
    /// learned first-hand (the saved blob, a `/model` switch, the probe's
    /// answer); until they are, the answer is `None`: **write no blob**. The
    /// empty blob is the "known to list none" marker, and writing it for a
    /// state that is merely *unknown* — a Ctrl+T persisting before the
    /// startup probe answers, or a probe that failed — would tell the next
    /// launch not to probe, leaving `/fast` dead for that model in that
    /// directory with nothing ever saying why.
    #[must_use]
    pub fn recorded(known: bool, state: Option<&SpeedState>) -> Option<Self> {
        known.then(|| Self::from_state(state))
    }

    /// The blob `saved` for `model`, read as what the model offers **now** on
    /// the wire it is reached over ([`fast_mode::offered`]).
    ///
    /// On the Messages wire the tiers are always known, so the answer is
    /// always a blob: the tiers from the app's own table, and from the file
    /// only the choice among them. That is what lets the `{}` every such
    /// model was saved with before fast mode came to them hide nothing, and
    /// what leaves startup no question to ask. On any other wire the blob is
    /// the answer as it stands, and an absent one still means unknown.
    #[must_use]
    pub fn resolved(saved: Option<Self>, wire: WireApi, model: &str) -> Option<Self> {
        if wire != WireApi::Anthropic {
            return saved;
        }
        let chosen = saved.and_then(|saved| saved.tier);
        let state = SpeedState::new(fast_mode::offered(wire, model, Vec::new()), chosen);
        Some(Self::from_state(state.as_ref()))
    }
}

impl Settings {
    /// Parse a `config.json` body, best-effort: malformed or empty JSON yields
    /// the default (all-unset) settings rather than an error, so a corrupt file
    /// never blocks startup.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    /// Serialize to pretty JSON for writing back to `config.json`. A plain
    /// struct of strings can't really fail to serialize; an impossible failure
    /// falls back to `{}`.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// The settings whose last selection is `provider`/`model`, with no
    /// directory entries yet.
    #[must_use]
    pub fn for_selection(provider: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            provider: Some(provider.into()),
            model: Some(model.into()),
            ..Self::default()
        }
    }

    /// The same settings with the saved model's reasoning state attached
    /// (`None` for a model with no thinking support).
    #[must_use]
    pub fn with_thinking(mut self, thinking: Option<ThinkingSettings>) -> Self {
        self.thinking = thinking;
        self
    }

    /// The same settings with the saved model's image-input support attached
    /// (`None` = the record didn't say).
    #[must_use]
    pub fn with_vision(mut self, vision: Option<bool>) -> Self {
        self.vision = vision;
        self
    }

    /// The same settings with the saved model's context window attached
    /// (`None` = the record didn't report one). See `docs/context/compact.md`.
    #[must_use]
    pub fn with_context(mut self, context: Option<u64>) -> Self {
        self.context = context;
        self
    }

    /// The same settings with the saved model's speed blob attached (`None`
    /// = unknown). See `docs/llm/fast-mode.md`.
    #[must_use]
    pub fn with_speed(mut self, speed: Option<SpeedSettings>) -> Self {
        self.speed = speed;
        self
    }

    // ----- per-directory selections (docs/config/per-directory-state.md) -----

    /// The last selection made anywhere — the top-level fields — when both
    /// halves of the pair are there. A half-written file (a model with no
    /// provider) is not a selection.
    #[must_use]
    pub fn last(&self) -> Option<ModelSelection> {
        Some(ModelSelection {
            provider: self.provider.clone()?,
            model: self.model.clone()?,
            thinking: self.thinking.clone(),
            vision: self.vision,
            context: self.context,
            speed: self.speed.clone(),
            persistent_mode: false,
        })
    }

    /// Make `selection` the last one made anywhere.
    fn set_last(&mut self, selection: &ModelSelection) {
        self.provider = Some(selection.provider.clone());
        self.model = Some(selection.model.clone());
        self.thinking = selection.thinking.clone();
        self.vision = selection.vision;
        self.context = selection.context;
        self.speed = selection.speed.clone();
    }

    /// The entry a working directory holds, if it has one of its own.
    #[must_use]
    pub fn project(&self, dir: &str) -> Option<&ModelSelection> {
        self.projects.get(dir)
    }

    /// What a session in `dir` runs: the directory's own entry, else the last
    /// selection made anywhere, else nothing (the dummy).
    #[must_use]
    pub fn selection_for(&self, dir: &str) -> Option<ModelSelection> {
        self.project(dir).cloned().or_else(|| self.last())
    }

    /// Pin the last selection as `dir`'s own entry when it has none — what a
    /// directory launched in for the first time does, so that a later `/model`
    /// switch elsewhere never moves it. Returns whether anything changed (the
    /// boundary writes the file only then); a directory that already has an
    /// entry, or a file with no last selection, is left alone.
    pub fn adopt(&mut self, dir: &str) -> bool {
        if self.projects.contains_key(dir) {
            return false;
        }
        match self.last() {
            Some(last) => {
                self.projects.insert(dir.to_string(), last);
                true
            }
            None => false,
        }
    }

    /// Record a `/model` choice made in `dir`: it becomes the directory's
    /// entry **and** the last selection made anywhere (the seed for the next
    /// new directory). Every other directory's entry is untouched — the caller
    /// re-reads the file first, so two sessions in two directories never
    /// clobber each other.
    ///
    /// Persistent mode is left behind here and in
    /// [`record_capabilities`](Self::record_capabilities): the conversation
    /// it was turned on in keeps it, and what is saved seeds other ones
    /// (`docs/llm/persistent-mode.md`).
    pub fn record(&mut self, dir: &str, selection: &ModelSelection) {
        let saved = selection.clone().with_persistent(false);
        self.projects.insert(dir.to_string(), saved);
        self.set_last(selection);
    }

    /// Save what a session switched or learned of the model `dir` already
    /// records, `selection` being that model as the session has it now, and
    /// `chosen` what the user just switched in it: that alone is saved then.
    /// `None` is a listing that answered, whose facts are saved — the ladder,
    /// vision, the window, the tiers — while the level and the speed stay what
    /// they were, since nobody chose those. The entry is updated only when it
    /// names the same pair, and the last selection beside it, keeping its own,
    /// only when it does too (so a new directory then seeds without a probe).
    /// Returns whether the entry was updated; a directory recording a
    /// different model, or none, refuses — an env-overridden selection never
    /// writes back through here (env always wins, never sticks).
    pub fn record_capabilities(
        &mut self,
        dir: &str,
        selection: &ModelSelection,
        chosen: Option<ModelChoice>,
    ) -> bool {
        let Some(entry) = self
            .projects
            .get_mut(dir)
            .filter(|entry| entry.pair() == selection.pair())
        else {
            return false;
        };
        *entry = entry.updated(selection, chosen);
        if let Some(last) = self.last().filter(|last| last.pair() == selection.pair()) {
            self.set_last(&last.updated(selection, chosen));
        }
        true
    }
}

/// Does an environment pin outrank a saved selection? The startup precedence
/// (`docs/llm/llm.md`), asked again when a resume brings a conversation's own
/// model back (`docs/sessions/session-model.md`): `ALTER_ZERO_MODEL` pins the model
/// for the run whatever the record says, and `ALTER_ZERO_PROVIDER` alone pins
/// the provider — a saved pair applies only under the provider it was saved
/// with, since a different provider may not serve that model at all. Both
/// values arrive already filtered of empties (an empty variable is no pin).
#[must_use]
pub fn env_outranks(
    env_provider: Option<&str>,
    env_model: Option<&str>,
    selection: &ModelSelection,
) -> bool {
    env_model.is_some() || env_provider.is_some_and(|provider| provider != selection.provider)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::llm::reasoning::PersistentInstructions;

    #[test]
    fn a_saved_selection_naming_the_legacy_chatgpt_id_reads_as_the_renamed_provider() {
        // The provider was `openai_chatgpt` before it was named for what it
        // is (docs/providers/chatgpt.md); a config.json written then still loads — the
        // top-level last selection and a directory's entry alike — and is
        // written back under the new id. Every other id is itself.
        let s = Settings::parse(
            r#"{"provider":"openai_chatgpt","model":"gpt-5.5",
                "projects":{"/p":{"provider":"openai_chatgpt","model":"gpt-5.6-sol"}}}"#,
        );
        assert_eq!(s.provider.as_deref(), Some("chatgpt_codex"));
        assert_eq!(s.projects["/p"].provider, "chatgpt_codex");
        assert_eq!(s.projects["/p"].model, "gpt-5.6-sol");
        assert!(!s.to_json().contains("openai_chatgpt"), "{}", s.to_json());
        let other = Settings::parse(r#"{"provider":"openrouter","model":"m"}"#);
        assert_eq!(other.provider.as_deref(), Some("openrouter"));
        let bare: ModelSelection =
            serde_json::from_str(r#"{"provider":"openai_chatgpt","model":"m"}"#).unwrap();
        assert_eq!(bare.provider, "chatgpt_codex");
    }

    #[test]
    fn parse_reads_provider_and_model() {
        let s =
            Settings::parse(r#"{"provider":"openrouter","model":"anthropic/claude-3.5-haiku"}"#);
        assert_eq!(s.provider.as_deref(), Some("openrouter"));
        assert_eq!(s.model.as_deref(), Some("anthropic/claude-3.5-haiku"));
    }

    #[test]
    fn parse_of_garbage_or_empty_is_the_default() {
        assert_eq!(Settings::parse(""), Settings::default());
        assert_eq!(Settings::parse("not json at all"), Settings::default());
        assert_eq!(Settings::parse("{}"), Settings::default());
    }

    #[test]
    fn parse_tolerates_missing_and_unknown_fields() {
        // Only `model` set; an unknown key is ignored (forward compatibility).
        let s = Settings::parse(r#"{"model":"gpt-4o-mini","theme":"dark"}"#);
        assert_eq!(s.provider, None);
        assert_eq!(s.model.as_deref(), Some("gpt-4o-mini"));
    }

    #[test]
    fn json_round_trips() {
        let s = Settings::for_selection("openrouter", "vendor/model-1");
        assert_eq!(Settings::parse(&s.to_json()), s);
    }

    #[test]
    fn the_context_window_round_trips_and_omits_when_absent() {
        // The saved model's context window (docs/context/compact.md) — restored at
        // startup so the footer gauge shows without a re-probe.
        let s = Settings::for_selection("p", "m").with_context(Some(128_000));
        assert_eq!(Settings::parse(&s.to_json()).context, Some(128_000));
        assert!(
            !Settings::for_selection("p", "m")
                .to_json()
                .contains("context"),
            "absent stays off the wire (old-shape compat)"
        );
    }

    fn trio_support() -> ReasoningSupport {
        ReasoningSupport {
            efforts: vec![
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High,
            ],
            can_disable: true,
            default_effort: Some(ThinkingMode::Effort(ReasoningEffort::Medium)),
            descriptions: None,
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        }
    }

    #[test]
    fn thinking_round_trips_through_json() {
        let s = Settings::for_selection("openrouter", "vendor/model-1").with_thinking(Some(
            ThinkingSettings::from_state(
                &trio_support(),
                ThinkingMode::Effort(ReasoningEffort::High),
            ),
        ));
        let restored = Settings::parse(&s.to_json());
        assert_eq!(restored, s);
        let (support, mode) = restored.thinking.unwrap().to_state();
        assert_eq!(support, trio_support());
        assert_eq!(mode, ThinkingMode::Effort(ReasoningEffort::High));
    }

    #[test]
    fn a_default_of_off_round_trips_and_an_older_effort_default_still_reads() {
        // A provider default of Off (docs/slash-commands/effort.md *The default*) keeps the
        // key and is written as the mode's own label — which an older build
        // reads as no default at all, since `off` is no effort.
        let support = ReasoningSupport {
            default_effort: Some(ThinkingMode::Off),
            ..trio_support()
        };
        let blob = ThinkingSettings::from_state(&support, ThinkingMode::Off);
        assert_eq!(blob.default_effort.as_deref(), Some("off"));
        assert_eq!(blob.to_state().0, support);
        // A file written before reads exactly as it did.
        let old = Settings::parse(
            r#"{"thinking":{"mode":"high","efforts":["low","medium","high"],"can_disable":true,"default_effort":"medium"}}"#,
        );
        assert_eq!(old.thinking.unwrap().to_state().0, trio_support());
        // And a provider's own `none`, should a file carry it, is Off too.
        let none = Settings::parse(
            r#"{"thinking":{"mode":"low","efforts":["low","medium","high"],"can_disable":true,"default_effort":"none"}}"#,
        );
        assert_eq!(
            none.thinking.unwrap().to_state().0.default_effort,
            Some(ThinkingMode::Off)
        );
    }

    #[test]
    fn an_effortless_reasoner_round_trips() {
        // efforts = [] (Venice's on/off-only shape) must survive the file —
        // it is a real state, distinct from "no thinking support at all".
        let support = ReasoningSupport {
            efforts: vec![],
            can_disable: true,
            default_effort: None,
            descriptions: None,
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        };
        let blob = ThinkingSettings::from_state(&support, ThinkingMode::On);
        let (restored, mode) = blob.to_state();
        assert_eq!(restored, support);
        assert_eq!(mode, ThinkingMode::On);
    }

    #[test]
    fn level_descriptions_round_trip_and_an_older_blob_leaves_them_unknown() {
        // What a provider's record says each level is for rides the blob
        // (docs/slash-commands/effort.md) — as an object, label → text — and its three
        // states each survive the file: described, read-and-undescribed (the
        // key written empty, so the next launch does not ask), and not known
        // yet (no key at all, which is also what an older file reads as).
        use crate::llm::reasoning::LevelDescriptions;
        let high = ThinkingMode::Effort(ReasoningEffort::High);
        let described = ReasoningSupport {
            descriptions: Some(LevelDescriptions::new([
                (ThinkingMode::Off, "No reasoning".to_string()),
                (high, "Greater reasoning depth".to_string()),
            ])),
            ..trio_support()
        };
        let s = Settings::for_selection("chatgpt_codex", "gpt-5.5")
            .with_thinking(Some(ThinkingSettings::from_state(&described, high)));
        let json = s.to_json();
        let value: serde_json::Value = serde_json::from_str(&json).expect("JSON");
        assert_eq!(
            value["thinking"]["descriptions"],
            serde_json::json!({"off": "No reasoning", "high": "Greater reasoning depth"}),
            "{json}"
        );
        assert_eq!(
            Settings::parse(&json).thinking.unwrap().to_state(),
            (described, high)
        );

        let undescribed = ReasoningSupport {
            descriptions: Some(LevelDescriptions::NONE),
            ..trio_support()
        };
        let blob = ThinkingSettings::from_state(&undescribed, high);
        assert_eq!(
            serde_json::to_value(&blob).unwrap()["descriptions"],
            serde_json::json!({}),
            "read, and nothing said: the key is there"
        );
        assert_eq!(blob.to_state().0, undescribed);

        let unknown = ThinkingSettings::from_state(&trio_support(), high);
        assert!(
            serde_json::to_value(&unknown)
                .unwrap()
                .get("descriptions")
                .is_none(),
            "not known yet: no key, so the next launch asks"
        );
        let older = Settings::parse(
            r#"{"thinking":{"mode":"high","efforts":["low","medium","high"],"can_disable":true}}"#,
        );
        assert_eq!(older.thinking.unwrap().to_state().0.descriptions, None);
    }

    #[test]
    fn whether_a_model_lists_persistent_mode_survives_the_file_in_three_states() {
        // Listed, not listed, and never asked (docs/llm/persistent-mode.md):
        // a blob from before the mode was read has no key, and reads as the
        // one the startup probe then asks about.
        let high = ThinkingMode::Effort(ReasoningEffort::High);
        for (can_persist, key) in [
            (Some(true), serde_json::json!(true)),
            (Some(false), serde_json::json!(false)),
            (None, serde_json::Value::Null),
        ] {
            let support = ReasoningSupport {
                can_persist,
                ..trio_support()
            };
            let blob = ThinkingSettings::from_state(&support, high);
            let json = serde_json::to_value(&blob).unwrap();
            assert_eq!(json["can_persist"], key, "{json}");
            assert_eq!(json.get("can_persist").is_some(), can_persist.is_some());
            assert_eq!(blob.to_state(), (support, high));
        }
    }

    #[test]
    fn the_level_ultra_is_asked_for_at_survives_the_file() {
        // A conversation resumed at `ultra` runs at it from its first request,
        // before any listing has been read (docs/llm/ultra.md).
        let ultra = ThinkingMode::Effort(ReasoningEffort::Ultra);
        let support = ReasoningSupport {
            efforts: vec![ReasoningEffort::XHigh, ReasoningEffort::Ultra],
            ultra_effort: Some(ReasoningEffort::XHigh),
            ..trio_support()
        };
        let blob = ThinkingSettings::from_state(&support, ultra);
        let text = serde_json::to_string(&blob).unwrap();
        assert!(text.contains(r#""ultra_effort":"xhigh""#), "{text}");
        let read: ThinkingSettings = serde_json::from_str(&text).unwrap();
        assert_eq!(read.to_state(), (support, ultra));
        let blob = ThinkingSettings::from_state(&trio_support(), ThinkingMode::On);
        let text = serde_json::to_string(&blob).unwrap();
        assert!(!text.contains("ultra_effort"), "left out: {text}");
    }

    #[test]
    fn a_default_saved_at_ultra_reads_as_the_models_own() {
        // By a build that kept the level like any other, from a time when it
        // failed every request: no new session is put to delegating by it.
        let ultra = ThinkingMode::Effort(ReasoningEffort::Ultra);
        let high = ThinkingMode::Effort(ReasoningEffort::High);
        let support = ReasoningSupport {
            efforts: vec![
                ReasoningEffort::Medium,
                ReasoningEffort::High,
                ReasoningEffort::Ultra,
            ],
            ..trio_support()
        };
        let starts = |mode| {
            let saved = ModelSelection::new("chatgpt_codex", "m")
                .with_thinking(Some(ThinkingSettings::from_state(&support, mode)));
            saved.without_ultra().thinking.unwrap().to_state().1
        };
        assert_eq!(starts(ultra), support.default_mode());
        assert_eq!(starts(high), high);
        let unknown = ModelSelection::new("chatgpt_codex", "m");
        assert_eq!(unknown.clone().without_ultra(), unknown);
    }

    #[test]
    fn a_selection_moves_to_another_level_and_nothing_else_of_it_does() {
        // What a conversation's record keeps and what `config.json` does can
        // differ in the level alone (docs/llm/ultra.md).
        let high = ThinkingMode::Effort(ReasoningEffort::High);
        let blob = |mode| Some(ThinkingSettings::from_state(&trio_support(), mode));
        let at = |mode| {
            ModelSelection::new("p", "m")
                .with_context(Some(9))
                .with_thinking(blob(mode))
        };
        assert_eq!(at(ThinkingMode::Off).with_level(high), at(high));
        // Nothing to move where nothing is known, or there is no thinking.
        let unknown = ModelSelection::new("p", "m");
        assert_eq!(unknown.clone().with_level(high), unknown);
        let none = unknown.with_thinking(Some(ThinkingSettings::unsupported()));
        assert_eq!(none.clone().with_level(high), none);
    }

    #[test]
    fn what_a_model_is_told_in_persistent_mode_stays_out_of_the_file() {
        // Pages of the provider's text, which a copy per directory and per
        // conversation would only let go stale (docs/llm/persistent-mode.md).
        let support = ReasoningSupport {
            can_persist: Some(true),
            persistent_instructions: Some(Arc::new(PersistentInstructions {
                text: "Keep at it.".into(),
                budget: None,
            })),
            ..trio_support()
        };
        let blob = ThinkingSettings::from_state(&support, ThinkingMode::On);
        let text = serde_json::to_string(&blob).unwrap();
        assert!(!text.contains("Keep at it."), "{text}");
        let (read, _) = blob.to_state();
        assert_eq!(read.can_persist, Some(true));
        assert_eq!(read.persistent_instructions, None, "to be read again");
    }

    #[test]
    fn a_conversations_record_keeps_persistent_mode_and_a_saved_choice_never_does() {
        // The mode is a conversation's own: its rollout brings it back, and
        // `config.json`, which seeds every new session, never holds it.
        let on = ModelSelection::new("chatgpt_codex", "gpt-6.3-astra").with_persistent(true);
        let json = serde_json::to_string(&on).unwrap();
        assert!(json.contains(r#""persistent_mode":true"#), "{json}");
        assert_eq!(serde_json::from_str::<ModelSelection>(&json).unwrap(), on);
        let off = on.clone().with_persistent(false);
        let json = serde_json::to_string(&off).unwrap();
        assert!(!json.contains("persistent"), "off is not written: {json}");

        let mut settings = Settings::default();
        settings.record("/work", &on);
        assert_eq!(settings.selection_for("/work"), Some(off.clone()));
        assert!(settings.record_capabilities("/work", &on, None));
        assert_eq!(settings.selection_for("/work"), Some(off));
        assert!(
            !settings.to_json().contains("persistent"),
            "{}",
            settings.to_json()
        );
    }

    #[test]
    fn a_description_under_a_label_this_version_does_not_know_is_skipped() {
        use crate::llm::reasoning::LevelDescriptions;
        let s = Settings::parse(
            r#"{"thinking":{"mode":"low","efforts":["low","high"],
                "descriptions":{"low":"Fast","warp":"Faster than light","on":""}}}"#,
        );
        let (support, _) = s.thinking.unwrap().to_state();
        assert_eq!(
            support.descriptions,
            Some(LevelDescriptions::new([(
                ThinkingMode::Effort(ReasoningEffort::Low),
                "Fast".to_string()
            )]))
        );
    }

    #[test]
    fn a_legacy_file_without_thinking_loads_with_none() {
        let s = Settings::parse(r#"{"provider":"openrouter","model":"m"}"#);
        assert_eq!(s.thinking, None);
        assert!(
            !Settings::for_selection("p", "m")
                .to_json()
                .contains("thinking"),
            "unset thinking is skipped in the output"
        );
    }

    #[test]
    fn a_known_non_reasoner_is_recorded_and_seeds_nothing() {
        // "This model has no thinking" is knowledge worth keeping — without
        // it every startup re-probes /v1/models for nothing. The marker blob
        // seeds None; a real state seeds Some; and a legacy/absent blob stays
        // "unknown" at the caller (which probes).
        let marker = ThinkingSettings::unsupported();
        assert_eq!(marker.to_seed(), None);
        let s = Settings::for_selection("p", "m").with_thinking(Some(marker));
        let restored = Settings::parse(&s.to_json());
        assert_eq!(restored.thinking.unwrap().to_seed(), None);

        let real = ThinkingSettings::from_state(&trio_support(), ThinkingMode::Off);
        assert_eq!(real.to_seed(), Some((trio_support(), ThinkingMode::Off)));
    }

    #[test]
    fn a_stale_or_garbled_thinking_blob_degrades_gracefully() {
        // Unknown effort labels are skipped; an unparseable mode falls back to
        // the support's default. A hand-edited file can never wedge startup.
        let s = Settings::parse(
            r#"{"thinking":{"mode":"turbo","efforts":["low","warp","high"],"can_disable":false}}"#,
        );
        let (support, mode) = s.thinking.unwrap().to_state();
        assert_eq!(
            support.efforts,
            vec![ReasoningEffort::Low, ReasoningEffort::High]
        );
        assert!(!support.can_disable);
        assert_eq!(mode, support.default_mode());
    }

    #[test]
    fn vision_round_trips_and_legacy_files_load_with_none() {
        // The saved model's image-input support is persisted beside the
        // thinking blob so startup needs no re-probe; a legacy file simply
        // has it unknown (the probe finds out). See docs/tools/tools.md.
        let s =
            Settings::for_selection("openrouter", "openai/gpt-oss-120b").with_vision(Some(false));
        let restored = Settings::parse(&s.to_json());
        assert_eq!(restored.vision, Some(false));
        let known_vision = Settings::for_selection("p", "m").with_vision(Some(true));
        assert_eq!(Settings::parse(&known_vision.to_json()).vision, Some(true));
        let legacy = Settings::parse(r#"{"provider":"p","model":"m"}"#);
        assert_eq!(legacy.vision, None);
        assert!(
            !Settings::for_selection("p", "m")
                .to_json()
                .contains("vision"),
            "unset vision is skipped in the output"
        );
    }

    #[test]
    fn to_json_omits_unset_fields() {
        let json = Settings::default().to_json();
        assert!(
            !json.contains("provider"),
            "unset fields are skipped: {json}"
        );
        assert!(!json.contains("model"), "unset fields are skipped: {json}");
    }

    // ===== per-directory selections (docs/config/per-directory-state.md) =====

    fn own(provider: &str, model: &str) -> ModelSelection {
        ModelSelection::new(provider, model)
    }

    #[test]
    fn a_directory_with_its_own_entry_outranks_the_last_selection() {
        // The top-level fields are the LAST selection made anywhere; a
        // directory's own entry, when it has one, is what that directory runs.
        let mut s = Settings::for_selection("p", "last");
        s.record("/a", &own("p", "own"));
        assert_eq!(s.selection_for("/a"), Some(own("p", "own")));
        assert_eq!(
            s.selection_for("/b"),
            Some(own("p", "own")),
            "recording a choice makes it the last selection too"
        );
        assert!(s.project("/b").is_none(), "/b has no entry of its own");
        assert_eq!(Settings::default().selection_for("/a"), None);
    }

    #[test]
    fn adopt_pins_the_last_selection_for_a_new_directory_exactly_once() {
        // A directory launched in for the first time takes the last selection
        // AND keeps it as its own entry, so a later switch elsewhere never
        // moves it. Adopting again is a no-op the boundary can skip writing.
        let mut s = Settings::for_selection("p", "last").with_vision(Some(true));
        assert!(s.adopt("/b"), "the first launch pins the last selection");
        assert_eq!(
            s.project("/b"),
            Some(&own("p", "last").with_vision(Some(true)))
        );
        assert!(!s.adopt("/b"), "already pinned — nothing to write");
        // A switch elsewhere afterwards leaves /b where it was.
        s.record("/a", &own("p", "newer"));
        assert_eq!(
            s.selection_for("/b"),
            Some(own("p", "last").with_vision(Some(true)))
        );
        assert_eq!(s.selection_for("/c"), Some(own("p", "newer")));
    }

    #[test]
    fn adopt_has_nothing_to_pin_without_a_last_selection() {
        let mut empty = Settings::default();
        assert!(!empty.adopt("/a"));
        assert!(empty.projects.is_empty());
        // A half-written file (a model with no provider) is not a selection.
        let mut half = Settings::parse(r#"{"model":"m"}"#);
        assert!(!half.adopt("/a"));
        assert_eq!(half.last(), None);
    }

    #[test]
    fn record_replaces_the_directory_entry_and_moves_the_last_selection() {
        let mut s = Settings::for_selection("p", "last");
        s.record("/a", &own("p", "x"));
        s.record("/z", &own("q", "other"));
        s.record("/a", &own("p", "y").with_context(Some(8_000)));
        assert_eq!(
            s.project("/a"),
            Some(&own("p", "y").with_context(Some(8_000)))
        );
        assert_eq!(
            s.project("/z"),
            Some(&own("q", "other")),
            "other directories untouched"
        );
        assert_eq!(s.last(), Some(own("p", "y").with_context(Some(8_000))));
    }

    #[test]
    fn record_capabilities_touches_only_the_pair_the_directory_records() {
        // Ctrl+T and the startup probe attach what they learned to the model a
        // directory already records — never to a different model, and never
        // moving the last selection unless it IS that same pair.
        let learned = own("p", "m").with_thinking(Some(ThinkingSettings::unsupported()));
        let mut s = Settings::for_selection("p", "m");
        s.record("/a", &own("p", "m"));
        assert!(s.record_capabilities("/a", &learned, None));
        assert_eq!(s.project("/a"), Some(&learned));
        assert_eq!(
            s.last(),
            Some(learned.clone()),
            "the same pair: the seed learns too"
        );

        // The last selection is a different model now — it must not move.
        s.record("/b", &own("p", "other"));
        let refreshed = own("p", "m").with_vision(Some(false));
        assert!(s.record_capabilities("/a", &refreshed, None));
        assert_eq!(s.project("/a"), Some(&refreshed));
        assert_eq!(s.last(), Some(own("p", "other")));

        // A directory recording a different pair, or none, refuses.
        assert!(!s.record_capabilities("/b", &refreshed, None));
        assert_eq!(s.project("/b"), Some(&own("p", "other")));
        assert!(!s.record_capabilities("/nowhere", &refreshed, None));
        assert!(s.project("/nowhere").is_none());
    }

    /// Model `m` as a session has it: at the level `mode`, on the tier `tier`.
    fn at(mode: ThinkingMode, tier: Option<&str>) -> ModelSelection {
        own("p", "m")
            .with_thinking(Some(ThinkingSettings::from_state(&trio_support(), mode)))
            .with_speed(Some(SpeedSettings {
                tiers: vec![fast_tier()],
                tier: tier.map(str::to_string),
            }))
    }

    const LOW: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::Low);
    const MEDIUM: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::Medium);
    const HIGH: ThinkingMode = ThinkingMode::Effort(ReasoningEffort::High);
    const FAST: Option<&str> = Some("priority");

    #[test]
    fn what_a_listing_says_moves_no_level_or_speed_that_new_sessions_start_on() {
        // A conversation comes back at the level and the speed it was left at,
        // and only then does the listing it was asked of answer
        // (docs/sessions/session-model.md). Nobody chose anything: at `high`
        // and fast, every new session here would think longer and cost more.
        let mut s = Settings::default();
        s.record("/a", &at(MEDIUM, None));
        let learned = |selection: ModelSelection| {
            let mut selection = selection.with_vision(Some(true)).with_context(Some(9));
            selection.thinking.as_mut().unwrap().can_persist = Some(true);
            selection
        };
        assert!(s.record_capabilities("/a", &learned(at(HIGH, FAST)), None));
        assert_eq!(s.project("/a"), Some(&learned(at(MEDIUM, None))));
        assert_eq!(s.last(), Some(learned(at(MEDIUM, None))));
    }

    #[test]
    fn a_switch_saves_what_it_switched_and_not_the_rest_of_its_conversation() {
        let after = |chosen| {
            let mut s = Settings::default();
            s.record("/a", &at(MEDIUM, None));
            assert!(s.record_capabilities("/a", &at(HIGH, FAST), Some(chosen)));
            assert_eq!(s.last().as_ref(), s.project("/a"));
            s.project("/a").cloned().unwrap()
        };
        assert_eq!(after(ModelChoice::Level), at(HIGH, None));
        assert_eq!(after(ModelChoice::Speed), at(MEDIUM, FAST));
        // Nor does it unsay what this session has yet to learn: an old
        // conversation's file can know nothing of the model's levels, and its
        // window or its tiers no more than that.
        let mut s = Settings::default();
        s.record("/a", &at(HIGH, FAST).with_context(Some(9)));
        let mut now = at(LOW, None);
        now.thinking = Some(ThinkingSettings::unsupported());
        assert!(s.record_capabilities("/a", &now, Some(ModelChoice::Speed)));
        assert_eq!(s.project("/a"), Some(&at(HIGH, None).with_context(Some(9))));
        let now = at(LOW, None).with_speed(None);
        assert!(s.record_capabilities("/a", &now, Some(ModelChoice::Level)));
        assert_eq!(s.project("/a"), Some(&at(LOW, None).with_context(Some(9))));
    }

    #[test]
    fn a_directory_and_the_last_selection_each_keep_a_level_and_speed_of_their_own() {
        let mut s = Settings::default();
        s.record("/a", &at(LOW, FAST));
        s.record("/b", &at(HIGH, None));
        assert!(s.record_capabilities("/a", &at(MEDIUM, None), None));
        assert_eq!(s.project("/a"), Some(&at(LOW, FAST)));
        assert_eq!(s.last(), Some(at(HIGH, None)));
        assert_eq!(s.project("/b"), Some(&at(HIGH, None)), "untouched");
    }

    #[test]
    fn a_saved_level_or_speed_the_model_does_not_have_gives_way_to_its_default() {
        let mut s = Settings::default();
        s.record("/a", &at(LOW, FAST));
        let shorter = ReasoningSupport {
            efforts: vec![ReasoningEffort::Medium, ReasoningEffort::High],
            ..trio_support()
        };
        let now = |mode| {
            own("p", "m")
                .with_thinking(Some(ThinkingSettings::from_state(&shorter, mode)))
                .with_speed(Some(SpeedSettings::default()))
        };
        assert!(s.record_capabilities("/a", &now(HIGH), None));
        assert_eq!(s.project("/a"), Some(&now(MEDIUM)));
        // A model nothing was known of starts there too, whatever the
        // conversation that asked about it was at.
        s.record("/a", &own("p", "m"));
        assert!(s.record_capabilities("/a", &at(HIGH, FAST), None));
        assert_eq!(s.project("/a"), Some(&at(MEDIUM, None)));
    }

    #[test]
    fn choosing_ultra_saves_no_level() {
        // It is its conversation's own (docs/llm/ultra.md), so what new
        // sessions start on is what it was before.
        let chatgpt = ReasoningSupport {
            efforts: vec![
                ReasoningEffort::Medium,
                ReasoningEffort::High,
                ReasoningEffort::Ultra,
            ],
            ultra_effort: Some(ReasoningEffort::High),
            ..trio_support()
        };
        let now = |mode| {
            let blob = ThinkingSettings::from_state(&chatgpt, mode);
            own("p", "m").with_thinking(Some(blob))
        };
        let ultra = now(ThinkingMode::Effort(ReasoningEffort::Ultra));
        for (saved, kept) in [
            (now(HIGH), HIGH),
            (own("p", "m"), MEDIUM),
            // An older build kept it like any level.
            (ultra.clone(), MEDIUM),
        ] {
            for chosen in [Some(ModelChoice::Level), None] {
                let mut s = Settings::default();
                s.record("/a", &saved);
                assert!(s.record_capabilities("/a", &ultra, chosen));
                assert_eq!(s.project("/a"), Some(&now(kept)), "{chosen:?}");
            }
        }
    }

    #[test]
    fn a_pre_directory_file_loads_as_the_last_selection_alone() {
        // The old flat file is exactly the new file's top level, so an
        // existing config.json keeps applying everywhere until a directory
        // chooses otherwise — and a file with no entries writes no `projects`.
        let s = Settings::parse(r#"{"provider":"p","model":"m","vision":true}"#);
        assert_eq!(s.last(), Some(own("p", "m").with_vision(Some(true))));
        assert!(s.projects.is_empty());
        assert!(!s.to_json().contains("projects"), "{}", s.to_json());
    }

    #[test]
    fn directory_entries_round_trip_through_json() {
        let mut s = Settings::for_selection("p", "last");
        s.record(
            "/home/u/a",
            &own("p", "m")
                .with_thinking(Some(ThinkingSettings::from_state(
                    &trio_support(),
                    ThinkingMode::Effort(ReasoningEffort::Low),
                )))
                .with_vision(Some(false))
                .with_context(Some(32_000)),
        );
        let json = s.to_json();
        assert!(json.contains("\"projects\""), "{json}");
        assert!(json.contains("/home/u/a"), "{json}");
        assert_eq!(Settings::parse(&json), s);
    }

    // ===== the speed blob (docs/llm/fast-mode.md) =====

    fn fast_tier() -> ServiceTier {
        ServiceTier::new("priority", "Fast", "1.5x speed, increased usage")
    }

    #[test]
    fn the_speed_blob_round_trips_and_a_legacy_file_loads_with_none() {
        // The tiers the model's record listed and the /fast choice persist
        // beside the thinking blob so startup seeds the cycle from the file;
        // a file from before the feature simply has it unknown (the probe
        // finds out), and an unset blob stays off the wire.
        let blob = SpeedSettings {
            tiers: vec![fast_tier()],
            tier: Some("priority".to_string()),
        };
        let s = Settings::for_selection("chatgpt_codex", "gpt-5.5").with_speed(Some(blob.clone()));
        let restored = Settings::parse(&s.to_json());
        assert_eq!(restored, s);
        assert_eq!(restored.speed, Some(blob));
        let legacy = Settings::parse(r#"{"provider":"p","model":"m"}"#);
        assert_eq!(legacy.speed, None);
        assert!(
            !Settings::for_selection("p", "m")
                .to_json()
                .contains("speed")
        );
    }

    #[test]
    fn a_model_known_to_list_no_tier_is_a_marker_that_seeds_nothing() {
        // "This model has no speed tier" is worth keeping — without it every
        // startup would re-probe /models for nothing. The empty blob is that
        // marker: `{}` on disk, `None` as a state; a real state round-trips
        // whole, a stale choice the list no longer offers degrading to
        // standard rather than wedging.
        let marker = SpeedSettings::from_state(None);
        assert_eq!(marker, SpeedSettings::default());
        assert_eq!(marker.to_state(), None);
        let s = Settings::for_selection("p", "m").with_speed(Some(marker));
        assert!(s.to_json().contains("\"speed\": {}"), "{}", s.to_json());
        assert_eq!(
            Settings::parse(&s.to_json()).speed,
            Some(SpeedSettings::default())
        );

        let state = SpeedState::new(vec![fast_tier()], Some("priority".to_string())).unwrap();
        let blob = SpeedSettings::from_state(Some(&state));
        assert_eq!(blob.to_state(), Some(state));
        let stale = SpeedSettings {
            tiers: vec![fast_tier()],
            tier: Some("ultrafast".to_string()),
        };
        assert_eq!(stale.to_state().unwrap().tier, None);
    }

    #[test]
    fn a_directory_entry_keeps_its_speed_blob_and_the_last_selection_learns_it() {
        let blob = SpeedSettings::from_state(None);
        let mut s = Settings::for_selection("p", "m");
        s.record("/a", &own("p", "m").with_speed(Some(blob.clone())));
        assert_eq!(s.project("/a").unwrap().speed, Some(blob.clone()));
        assert_eq!(s.last().unwrap().speed, Some(blob));
        assert_eq!(Settings::parse(&s.to_json()), s);
    }

    #[test]
    fn a_speed_state_that_is_not_yet_known_records_no_blob_at_all() {
        // Three states, and the middle one is the trap: the tiers are
        // *unknown* until the startup probe answers, and a Ctrl+T (or
        // anything else) that persists meanwhile must write nothing — the
        // empty blob is the "known to list none" marker, and writing it for
        // an unknown would stop the probe from ever running again, leaving
        // /fast dead for that model in that directory.
        assert_eq!(SpeedSettings::recorded(false, None), None);
        assert_eq!(
            SpeedSettings::recorded(true, None),
            Some(SpeedSettings::default()),
            "known to list none: the marker"
        );
        let state = SpeedState::new(vec![fast_tier()], Some("priority".to_string())).unwrap();
        assert_eq!(
            SpeedSettings::recorded(true, Some(&state)),
            Some(SpeedSettings::from_state(Some(&state)))
        );
        assert_eq!(
            SpeedSettings::recorded(false, Some(&state)),
            None,
            "a state that somehow exists before it is known still waits for the probe"
        );
    }

    #[test]
    fn a_messages_models_tiers_are_the_apps_to_say_and_the_choice_the_files() {
        // Every selection of such a model saved before fast mode came to them
        // holds the "known to list none" marker, and so does every rollout of
        // one. Read as it stands it would hide /fast from exactly the people
        // already on these models, until they picked theirs again.
        let resolved =
            |saved, model| SpeedSettings::resolved(saved, WireApi::Anthropic, model).unwrap();
        let tiers = fast_mode::tiers("claude-opus-5-5");
        assert_eq!(tiers.len(), 1, "the premise: a model with fast mode");
        let standard = SpeedSettings {
            tiers: tiers.clone(),
            tier: None,
        };
        assert_eq!(
            resolved(Some(SpeedSettings::default()), "claude-opus-5-5"),
            standard,
            "the marker"
        );
        // A file from before the blob, or a model saved with nothing known of
        // it, needs no probe either.
        assert_eq!(resolved(None, "claude-opus-5-5"), standard);
        // The choice is the file's own.
        let fast = SpeedSettings {
            tiers,
            tier: Some("fast".to_string()),
        };
        assert_eq!(resolved(Some(fast.clone()), "claude-opus-5-5"), fast);
    }

    #[test]
    fn a_choice_the_model_has_no_tier_for_any_more_is_dropped_with_the_tiers() {
        // Fast mode is taken away as well as given: what the file says of a
        // model that lost it must not put a refused field on every request.
        // The whole blob compares equal to a fresh one, which is what lets a
        // resume see it is on the same selection already.
        let saved = SpeedSettings {
            tiers: vec![ServiceTier::new("fast", "Fast", "faster")],
            tier: Some("fast".to_string()),
        };
        assert_eq!(
            SpeedSettings::resolved(Some(saved), WireApi::Anthropic, "claude-opus-4-8"),
            Some(SpeedSettings::default())
        );
        let other = SpeedSettings {
            tiers: vec![fast_tier()],
            tier: Some("priority".to_string()),
        };
        assert_eq!(
            SpeedSettings::resolved(Some(other), WireApi::Anthropic, "claude-opus-5-5"),
            Some(SpeedSettings {
                tiers: fast_mode::tiers("claude-opus-5-5"),
                tier: None,
            })
        );
    }

    #[test]
    fn on_any_other_wire_the_saved_blob_is_the_answer_as_it_stands() {
        // What a listing said is all there is to go on there, and an absent
        // blob is still the unknown the startup probe is for.
        let listed = SpeedSettings {
            tiers: vec![fast_tier()],
            tier: Some("priority".to_string()),
        };
        for saved in [Some(listed), Some(SpeedSettings::default()), None] {
            assert_eq!(
                SpeedSettings::resolved(saved.clone(), WireApi::Responses, "gpt-5.5"),
                saved
            );
            assert_eq!(
                SpeedSettings::resolved(saved.clone(), WireApi::Chat, "claude-opus-5-5"),
                saved
            );
        }
    }

    // ===== the environment pin over a conversation's own model (docs/sessions/session-model.md) =====

    #[test]
    fn an_environment_pin_outranks_a_sessions_recorded_selection() {
        // The startup precedence, asked again when a resume brings a
        // conversation's model back: `ALTER_ZERO_MODEL` pins the model for the
        // run whatever the record says, and `ALTER_ZERO_PROVIDER` alone pins
        // the provider — a pair applies only under the provider it was saved
        // with. No pin at all: the record applies.
        let recorded = own("openrouter", "vendor/model-1");
        assert!(!env_outranks(None, None, &recorded));
        assert!(env_outranks(None, Some("vendor/other"), &recorded));
        assert!(env_outranks(Some("venice"), None, &recorded));
        assert!(
            !env_outranks(Some("openrouter"), None, &recorded),
            "the record's own provider pinned: its model still applies"
        );
        assert!(env_outranks(
            Some("openrouter"),
            Some("vendor/other"),
            &recorded
        ));
    }
}
