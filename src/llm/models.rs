//! The `/v1/models` listing: the pure response parse ([`parse_models`], the
//! [`ModelEntry`] row the `/model` picker shows) and the boundary
//! [`fetch_models`] that GETs it. See `docs/llm/llm.md`.

use std::io::Read;
use std::sync::Arc;

use serde::Deserialize;

use super::config::ModelConfig;
use super::fast_mode;
use super::reasoning::{
    LevelDescriptions, PERSISTENT_LEVEL, PersistentInstructions, ReasoningEffort, ReasoningSupport,
    ThinkingMode, TimeBudget,
};
use super::service_tier::ServiceTier;
use super::{LlmError, Result};
use crate::stream::CancelToken;

/// One selectable model row in the `/model` picker. Plain data (no HTTP), so the
/// pure `app`/`ui` picker code consumes it freely (like `session::SessionSummary`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelEntry {
    /// The model id sent to the API (e.g. `anthropic/claude-3.5-haiku`).
    pub id: String,
    /// The provider it came from (e.g. `openrouter`) — shown as a `[tag]`.
    pub provider: String,
    /// The friendly name (the response's `name` field, else the id) — shown in
    /// the picker's capability summary.
    pub display_name: String,
    /// The model's reasoning ("thinking") capability, when the record
    /// advertises one — drives the Ctrl+T mode cycle. `None` for a model
    /// with no reasoning. See `docs/llm/reasoning.md`.
    pub reasoning: Option<ReasoningSupport>,
    /// Whether the model accepts **image input** (vision), when the record
    /// says either way — `Some(false)` makes the backend degrade image
    /// attachments gracefully instead of letting the provider fail the turn
    /// (OpenRouter 404s an image part sent to a text-only model). `None` =
    /// the record doesn't say (a bare OpenAI-style list) — the backend then
    /// attaches optimistically, exactly as before. See `docs/tools/tools.md`.
    pub vision: Option<bool>,
    /// The model's context window in tokens, when the record reports one —
    /// drives the footer's `{used}/{window} ({pct}%)` gauge and the auto-compact
    /// trigger. `None` = unknown (a bare OpenAI-style list; the gauge hides
    /// and auto-compact stays off). See `docs/context/compact.md`.
    pub context: Option<u64>,
    /// The **speed tiers** the model offers (`docs/llm/fast-mode.md`), a
    /// palette command each: those its record lists, as the ChatGPT backend's
    /// do, or, on the Messages wire, the one the app knows it to have. Empty
    /// for every other list — no fast mode there, and no unknown to probe
    /// for: a list is what it lists.
    pub service_tiers: Vec<ServiceTier>,
}

/// The OpenAI `/models` envelope: `{ "data": [ { "id", "name"? } ] }`. Each
/// record stays an **unparsed** [`RawValue`] slice borrowed from the body, so
/// the envelope parse costs one fat pointer per record: materializing every
/// record as a [`serde_json::Value`] at once cost ~10x the body's size in
/// small heap blocks the allocator then kept — +6.6 MB RSS per `/model` open
/// against a real 668 KB OpenRouter list, where the rows the picker keeps
/// ([`ModelEntry`]) total ~47 KB (`examples/mem_probe.rs`). [`parse_models`]
/// builds one record's tree at a time and drops it before the next, so the
/// peak is a single record — and one malformed aggregator entry (a
/// missing/null/non-string id, a non-object row) is still skipped per-record
/// instead of failing the whole list into a Decode error.
///
/// Both arrays are optional so that a body carrying **neither** is told apart
/// from an empty list: that body said nothing about its models
/// ([`not_a_listing`]).
///
/// [`RawValue`]: serde_json::value::RawValue
#[derive(Debug, Deserialize)]
struct ModelsResponse<'a> {
    #[serde(default, borrow)]
    data: Option<Vec<&'a serde_json::value::RawValue>>,
    /// The ChatGPT backend names the same array `models` and its records
    /// `slug` (`docs/providers/chatgpt.md`). One extra field costs nothing and keeps a
    /// second parse function from existing.
    #[serde(default, borrow)]
    models: Option<Vec<&'a serde_json::value::RawValue>>,
}

/// Does `body` carry a models list at all — a bare array, or an object with a
/// `data` or `models` array? A server that answers a path it does not serve
/// with 200 and an error object (LM Studio does) has not.
fn is_listing(body: &str) -> bool {
    body.trim_start().starts_with('[')
        || serde_json::from_str::<ModelsResponse>(body)
            .is_ok_and(|parsed| parsed.data.is_some() || parsed.models.is_some())
}

/// The failure for a body with no models list in it: not an empty catalog —
/// a server with nothing to chat with still says so with an empty list — but
/// a server that said nothing about its models at all, whose own words lead
/// the message (`Unexpected endpoint or method. (GET /api/tags)`).
pub(crate) fn not_a_listing(body: &str) -> LlmError {
    let flat = body.split_whitespace().collect::<Vec<_>>().join(" ");
    LlmError::Decode(format!(
        "no models list in the response: {}",
        super::truncate_chars(&flat, 120)
    ))
}

/// Parse a `/models` response body into rows tagged with `provider`, sorted by
/// id (the picker lists alphabetically, matching the mock). Records without a
/// usable string id are skipped; `name` (OpenRouter and some aggregators send
/// one, OpenAI does not) falls back to the id.
///
/// # Errors
/// Returns a decode error when the body is neither the envelope nor a bare
/// array of records.
pub fn parse_models(body: &str, provider: &str) -> Result<Vec<ModelEntry>> {
    parse_listing(body, provider, super::meta::is_provider(provider))
}

fn parse_listing(body: &str, provider: &str, meta: bool) -> Result<Vec<ModelEntry>> {
    let decode = |e: serde_json::Error| LlmError::Decode(e.to_string());
    // Most servers wrap the records in an envelope; Together AI answers with
    // the bare array (`docs/providers/user-providers.md`). Either way the records stay
    // borrowed slices, read one at a time below.
    let bare: Vec<&serde_json::value::RawValue>;
    let parsed: ModelsResponse;
    let records: &[&serde_json::value::RawValue] = if body.trim_start().starts_with('[') {
        bare = serde_json::from_str(body).map_err(decode)?;
        &bare
    } else {
        parsed = serde_json::from_str(body).map_err(decode)?;
        match (parsed.data.as_deref(), parsed.models.as_deref()) {
            (None, None) => return Err(not_a_listing(body)),
            (Some(data), _) if !data.is_empty() => data,
            (_, Some(models)) => models,
            (Some(data), None) => data,
        }
    };
    let mut out: Vec<ModelEntry> = records
        .iter()
        .filter_map(|raw| {
            // One record's tree at a time (see ModelsResponse); the syntax was
            // validated by the envelope parse, so the re-parse can only fail
            // on a shape the per-record skip covers anyway.
            let record: serde_json::Value = serde_json::from_str(raw.get()).ok()?;
            let entry = entry_of(&record, provider)?;
            if meta {
                super::meta::chat_entry(entry)
            } else {
                Some(entry)
            }
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

/// One `/models` record's [`ModelEntry`], or `None` for a record without a
/// usable string id (skipped, never fatal — aggregator lists carry the odd
/// malformed row).
fn entry_of(record: &serde_json::Value, provider: &str) -> Option<ModelEntry> {
    let id = record
        .get("id")
        .or_else(|| record.get("slug"))
        // LM Studio's native listing names a model by its `key`.
        .or_else(|| record.get("key").filter(|_| is_lmstudio_record(record)))
        .and_then(serde_json::Value::as_str)?;
    if id.is_empty() {
        return None;
    }
    if !is_callable(record) {
        return None;
    }
    let id = super::llamacpp::model_id(record, id);
    let display_name = record
        .get("name")
        .or_else(|| record.get("display_name"))
        .and_then(serde_json::Value::as_str)
        .filter(|n| !n.trim().is_empty())
        .unwrap_or(id);
    Some(ModelEntry {
        id: id.to_string(),
        provider: provider.to_string(),
        display_name: display_name.to_string(),
        reasoning: reasoning_support_of(record),
        vision: vision_support_of(record),
        context: context_window_of(record),
        service_tiers: service_tiers_of(record),
    })
}

/// Read one `/models` record's **speed tiers** (`docs/llm/fast-mode.md`) — the
/// ChatGPT backend's `service_tiers`, each `{id, name, description}` in the
/// record's order (a tier without a string id is skipped; a nameless one is
/// named by its id). With no such list, the older `additional_speed_tiers:
/// ["fast"]` marker still means the fast tier, as codex's own parse reads it
/// (`ModelPreset::supports_fast_mode`). Every other provider's record says
/// nothing about tiers and reads as none; which of a Messages listing's models
/// have fast mode is [`fast_mode::offered`]'s to say, in [`fetch_models`].
fn service_tiers_of(record: &serde_json::Value) -> Vec<ServiceTier> {
    let listed: Vec<ServiceTier> = record
        .get("service_tiers")
        .and_then(serde_json::Value::as_array)
        .map(|tiers| {
            tiers
                .iter()
                .filter_map(|tier| {
                    let id = tier.get("id")?.as_str()?.trim();
                    if id.is_empty() {
                        return None;
                    }
                    let text = |key: &str| {
                        tier.get(key)
                            .and_then(serde_json::Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                    };
                    Some(ServiceTier::new(
                        id,
                        text("name").unwrap_or(id),
                        text("description").unwrap_or(""),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    if !listed.is_empty() {
        return listed;
    }
    let legacy_fast = record
        .get("additional_speed_tiers")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|tiers| {
            tiers
                .iter()
                .any(|t| t.as_str().is_some_and(|s| s.eq_ignore_ascii_case("fast")))
        });
    if legacy_fast {
        vec![ServiceTier::fast()]
    } else {
        Vec::new()
    }
}

/// Is this a record of **LM Studio's** native listing (`GET /api/v1/models`,
/// `docs/providers/local-models.md`)? Its shape is its own: a model is named by its
/// `key`, and every record lists the instances loaded from it — the pair no
/// other provider's list sends.
fn is_lmstudio_record(record: &serde_json::Value) -> bool {
    record.get("key").is_some_and(serde_json::Value::is_string)
        && record
            .get("loaded_instances")
            .is_some_and(serde_json::Value::is_array)
}

/// The context length an LM Studio model is **loaded** with — the window the
/// server actually holds, which is the load setting (often 4096) and not the
/// most the model could take; the **smallest**, when several instances are
/// loaded, since a request may land on any of them. `None` for a model not
/// loaded (the first request loads it, at a saved setting the listing does
/// not report), or a record that is not LM Studio's.
fn lmstudio_loaded_context(record: &serde_json::Value) -> Option<u64> {
    if !is_lmstudio_record(record) {
        return None;
    }
    record
        .get("loaded_instances")?
        .as_array()?
        .iter()
        .filter_map(|instance| instance.get("config")?.get("context_length")?.as_u64())
        .filter(|&n| n > 0)
        .min()
}

/// One record's `capabilities` object, when it is GitHub Copilot's — the
/// nested `{family, type, tokenizer, limits, supports}` shape none of the
/// other providers send. Every Copilot-specific sniff hangs off this, so a
/// bare OpenAI-style list is untouched by all of them — and so is any other
/// server's `capabilities` object: a gateway's flat booleans (OmniRoute's)
/// sit beside a `supported_endpoints` naming the **upstream's** API, which
/// [`is_callable`]'s Copilot rule would have read as a model this client
/// cannot call.
fn copilot_capabilities(record: &serde_json::Value) -> Option<&serde_json::Value> {
    let caps = record.get("capabilities").filter(|c| c.is_object())?;
    let has = |key: &str, shape: fn(&serde_json::Value) -> bool| caps.get(key).is_some_and(shape);
    let copilots = has("type", serde_json::Value::is_string)
        || has("supports", serde_json::Value::is_object)
        || has("limits", serde_json::Value::is_object);
    copilots.then_some(caps)
}

/// One record's `capabilities` object, when it is **Anthropic's** — the
/// `{image_input, thinking, effort, …}` tree of `{supported: bool}` leaves
/// that only the Messages API's `/v1/models` sends. Told apart by the
/// **leaf**, not the key: Copilot's same-named object has neither key, and a
/// gateway's flat object of booleans (OmniRoute's `thinking: true`) has the
/// key without the leaf — read as this tree, its `true` was "unsupported"
/// and its missing `image_input` a model that cannot see. See
/// `docs/providers/claude.md`.
fn anthropic_capabilities(record: &serde_json::Value) -> Option<&serde_json::Value> {
    let caps = record.get("capabilities").filter(|c| c.is_object())?;
    let is_leaf = |key: &str| {
        caps.get(key)
            .and_then(|leaf| leaf.get("supported"))
            .is_some_and(serde_json::Value::is_boolean)
    };
    (is_leaf("image_input") || is_leaf("thinking")).then_some(caps)
}

/// Is one `{ "supported": bool }` leaf on?
fn supported(node: Option<&serde_json::Value>) -> bool {
    node.and_then(|n| n.get("supported"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

/// An Anthropic record's reasoning capability.
///
/// The `effort` sub-object **is the Ctrl+T ladder** — a per-model list of
/// which rungs the model accepts, the third provider to name one natively
/// (`docs/llm/reasoning.md`). Where it says nothing but `thinking` is supported,
/// the model takes the older token-budget form instead, which has no levels:
/// that is an on/off-only reasoner, and [`ThinkingMode::On`] is what drives
/// it (`super::anthropic::thinking_body` reads the same distinction from the
/// other end).
///
/// `None` when the record advertises no thinking at all.
///
/// [`ThinkingMode`]: super::reasoning::ThinkingMode
fn anthropic_reasoning(caps: &serde_json::Value) -> Option<ReasoningSupport> {
    let thinking = caps.get("thinking")?;
    if !supported(Some(thinking)) {
        return None;
    }
    let effort = caps.get("effort").filter(|e| supported(Some(e)));
    let efforts: Vec<ReasoningEffort> = effort.map_or_else(Vec::new, |effort| {
        ReasoningEffort::LADDER
            .iter()
            .copied()
            .filter(|level| supported(effort.get(level.as_str())))
            .collect()
    });
    Some(ReasoningSupport {
        efforts,
        // Most Anthropic models can be asked to stop thinking, but the ones
        // whose thinking is always on answer `{"type": "disabled"}` with a
        // 400 — so where the record names the leaf, it decides. Absent, the
        // permissive answer stands: an explicit disable on a model that takes
        // one, or (on the budgeted family) simply no `thinking` field.
        can_disable: thinking
            .get("types")
            .and_then(|types| types.get("disabled"))
            .is_none_or(|leaf| supported(Some(leaf))),
        default_effort: None,
        descriptions: Some(LevelDescriptions::NONE),
        can_persist: None,
        persistent_instructions: None,
        ultra_effort: None,
    })
}

/// One record's flat `capabilities.{key}` boolean — the shape an
/// OpenAI-compatible gateway (OmniRoute) sends, every capability a bare
/// `true`/`false` (`docs/providers/user-providers.md`). `None` when the key is absent or
/// not a boolean, so Anthropic's `{supported}` leaves never read as one.
fn flat_capability(record: &serde_json::Value, key: &str) -> Option<bool> {
    record.get("capabilities")?.get(key)?.as_bool()
}

/// A gateway record's reasoning capability, for a model its flat
/// `capabilities.thinking` doesn't say cannot think: `effort_tiers` **is the
/// Ctrl+T ladder** — the levels the gateway passes on for this model,
/// canonically ordered here like every other provider's list. The gateway
/// counts `"none"` as a tier, so the explicit disable `Off` sends is offered
/// only where the list names it. A list naming no level — or none at all —
/// is the gateway saying the level isn't adjustable, and offers no Ctrl+T:
/// not even Off, which it would pass upstream unchecked as the effort `none`
/// to a model that never listed it.
fn flat_reasoning(record: &serde_json::Value) -> Option<ReasoningSupport> {
    let tiers: Vec<&str> = record
        .get("capabilities")
        .and_then(|caps| caps.get("effort_tiers"))
        .and_then(serde_json::Value::as_array)
        .map(|list| list.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    let (efforts, offers_none) = listed_efforts(&tiers);
    if efforts.is_empty() {
        return None;
    }
    Some(ReasoningSupport {
        can_disable: offers_none,
        efforts,
        default_effort: None,
        descriptions: Some(LevelDescriptions::NONE),
        can_persist: None,
        persistent_instructions: None,
        ultra_effort: None,
    })
}

/// The efforts a provider's list of level labels names, canonically ordered
/// and deduplicated, and whether it offers `"none"` — the off switch, which
/// is not a rung.
pub(super) fn listed_efforts(labels: &[&str]) -> (Vec<ReasoningEffort>, bool) {
    let mut efforts: Vec<ReasoningEffort> = labels
        .iter()
        .filter_map(|label| ReasoningEffort::parse(label))
        .collect();
    efforts.sort_by_key(|e| ReasoningEffort::LADDER.iter().position(|l| l == e));
    efforts.dedup();
    let offers_none = labels
        .iter()
        .any(|label| label.trim().eq_ignore_ascii_case("none"));
    (efforts, offers_none)
}

/// The level a request asks for where a ChatGPT model's `ultra` is chosen,
/// `None` for one that doesn't list it — codex's `resolve_reasoning_effort`
/// (`docs/llm/ultra.md`): the `multi_agent_reasoning_effort` its record names
/// where the model lists that, else `max`, else the highest level there is,
/// else `medium`.
fn ultra_effort(
    record: &serde_json::Value,
    efforts: &[ReasoningEffort],
) -> Option<ReasoningEffort> {
    let listed =
        |effort: &ReasoningEffort| *effort != ReasoningEffort::Ultra && efforts.contains(effort);
    efforts.contains(&ReasoningEffort::Ultra).then(|| {
        record
            .get("multi_agent_reasoning_effort")
            .and_then(serde_json::Value::as_str)
            .and_then(ReasoningEffort::parse)
            .filter(listed)
            .or(Some(ReasoningEffort::Max).filter(listed))
            .or_else(|| efforts.iter().rev().copied().find(listed))
            .unwrap_or(ReasoningEffort::Medium)
    })
}

/// The level a record names as the model's default (`docs/slash-commands/effort.md` *The
/// default*) — OpenRouter's `default_effort`, the ChatGPT backend's
/// `default_reasoning_level`, xAI's `default_reasoning_effort`, Venice's
/// `defaultReasoningEffort` — as a mode: an effort, or the APIs' `none` as
/// [`ThinkingMode::Off`], a model that does not think unless asked. `None` for
/// a missing value or a label off the ladder; whether the model offers it is
/// [`ReasoningSupport::default_mode`]'s to check.
fn default_level(value: Option<&serde_json::Value>) -> Option<ThinkingMode> {
    let label = value?.as_str()?;
    if label.trim().eq_ignore_ascii_case("none") {
        return Some(ThinkingMode::Off);
    }
    ReasoningEffort::parse(label).map(ThinkingMode::Effort)
}

/// What a ChatGPT record's `model_messages` have a conversation told in
/// persistent mode: codex's own text and time budget for the model.
fn persistent_instructions(messages: Option<&serde_json::Value>) -> PersistentInstructions {
    let said = |key: &str| messages.and_then(|messages| messages.get(key));
    let text = said("persistent_instructions").and_then(serde_json::Value::as_str);
    PersistentInstructions {
        text: text.unwrap_or_default().into(),
        budget: said("persistent_turn_budget").and_then(time_budget),
    }
}

/// A record's `persistent_turn_budget`, whole or not at all. No interval, or
/// one of 0, never renews the deadline.
fn time_budget(budget: &serde_json::Value) -> Option<TimeBudget> {
    let text = |key: &str| Some(budget.get(key)?.as_str()?.to_string());
    let seconds = |key: &str| {
        let seconds = u32::try_from(budget.get(key)?.as_u64()?).ok()?;
        (seconds > 0).then_some(seconds)
    };
    Some(TimeBudget {
        instructions: text("instructions")?,
        deadline: text("deadline_template")?,
        seconds: seconds("budget_seconds")?,
        renewed_after: seconds("refresh_interval_seconds"),
    })
}

/// Can this client actually call the model? Copilot's list carries records
/// this one can't use, and offering them puts models in the picker that fail
/// every turn:
///
/// - **embeddings / completion** models (`capabilities.type`), which have no
///   chat surface at all;
/// - models served **only** from `/responses` (`supported_endpoints`) — most
///   of the current GPT-5 reasoning family — which answer a
///   `/chat/completions` request with a 400.
///
/// An absent endpoint list means chat completions (the legacy GPT records
/// omit it), and a record whose `capabilities` object isn't Copilot's
/// ([`copilot_capabilities`]) — or that has none at all — passes untouched:
/// another server's endpoint list says nothing about what this one serves.
fn is_callable(record: &serde_json::Value) -> bool {
    // LM Studio lists its embedding models beside the ones that chat — and
    // ships one with every install (`docs/providers/local-models.md`).
    if is_lmstudio_record(record) {
        return matches!(
            record.get("type").and_then(serde_json::Value::as_str),
            None | Some("llm" | "vlm")
        );
    }
    // A llama.cpp router lists what it has not finished downloading, and
    // models that answer in something other than text.
    if super::llamacpp::is_record(record) {
        return super::llamacpp::can_chat(record);
    }
    // The ChatGPT backend marks a record it does not want offered at all
    // (`docs/providers/chatgpt.md`). `hide` only means "not a headline model" — it is
    // still selectable, so only `none` is filtered.
    if record.get("visibility").and_then(serde_json::Value::as_str) == Some("none") {
        return false;
    }
    let Some(capabilities) = copilot_capabilities(record) else {
        return true;
    };
    if let Some(kind) = capabilities.get("type").and_then(serde_json::Value::as_str)
        && kind != "chat"
    {
        return false;
    }
    match record
        .get("supported_endpoints")
        .and_then(serde_json::Value::as_array)
    {
        Some(list) => list.iter().any(|e| e.as_str() == Some("/chat/completions")),
        None => true,
    }
}

/// The effort ladder offered when a provider says "reasoning-capable" without
/// enumerating levels (OpenRouter's null `supported_efforts` means "all
/// accepted"; a Venice record with `supportsReasoningEffort` and no
/// `reasoningEffortOptions` names none) — the three levels every
/// effort-taking provider accepts.
pub(super) const DEFAULT_EFFORTS: [ReasoningEffort; 3] = [
    ReasoningEffort::Low,
    ReasoningEffort::Medium,
    ReasoningEffort::High,
];

/// Read one `/models` record's reasoning capability, sniffing both provider
/// shapes (per record, so a custom OpenAI-compatible provider using either
/// works unconfigured):
///
/// - **OpenRouter**: a `reasoning` object — `supported_efforts` (canonically
///   re-ordered; an offered `"none"` marks the off switch, not a rung; null
///   means "all accepted" → the default ladder), `mandatory` (no Off), and
///   `default_effort`. Absent that object, `"reasoning"`/`"reasoning_effort"`
///   in `supported_parameters` still marks support (default ladder).
/// - **Venice**: `model_spec.capabilities.supportsReasoning` (+
///   `supportsReasoningEffort` for a ladder — `reasoningEffortOptions` where
///   the record lists it, `defaultReasoningEffort` its default; without it
///   the model is an on/off-only reasoner — efforts empty).
///
/// `None` when the record advertises no reasoning at all.
fn reasoning_support_of(record: &serde_json::Value) -> Option<ReasoningSupport> {
    // LM Studio names its own reasoning switch (`capabilities.reasoning`),
    // which the chat wire's `reasoning` parameter does not drive — a Ctrl+T
    // mode the server would ignore is a footer that lies
    // (`docs/providers/local-models.md`).
    if is_lmstudio_record(record) {
        return None;
    }
    if let Some(caps) = anthropic_capabilities(record) {
        return anthropic_reasoning(caps);
    }
    // The OpenRouter `reasoning` object.
    if let Some(reasoning) = record.get("reasoning").filter(|r| r.is_object()) {
        let mandatory = reasoning
            .get("mandatory")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let (efforts, offers_none) = match reasoning
            .get("supported_efforts")
            .and_then(serde_json::Value::as_array)
        {
            Some(list) => {
                let labels: Vec<&str> = list.iter().filter_map(|v| v.as_str()).collect();
                let mut efforts: Vec<ReasoningEffort> = labels
                    .iter()
                    .filter_map(|l| ReasoningEffort::parse(l))
                    .collect();
                efforts.sort_by_key(|e| ReasoningEffort::LADDER.iter().position(|l| l == e));
                efforts.dedup();
                let offers_none = labels.iter().any(|l| l.eq_ignore_ascii_case("none"));
                (efforts, offers_none)
            }
            None => (DEFAULT_EFFORTS.to_vec(), false),
        };
        let can_disable = !mandatory || offers_none;
        // `default_enabled: false` is the record saying the model does not
        // reason unless the request asks, so the API's default is Off, and
        // `default_effort` only the level it reasons at once asked. Where Off
        // is not a mode the model has, that named level stays the default
        // (docs/slash-commands/effort.md *The default*).
        let thinks_by_default = reasoning
            .get("default_enabled")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        let default_effort = if thinks_by_default || !can_disable {
            default_level(reasoning.get("default_effort"))
        } else {
            Some(ThinkingMode::Off)
        };
        return Some(ReasoningSupport {
            efforts,
            can_disable,
            default_effort,
            descriptions: Some(LevelDescriptions::NONE),
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        });
    }
    // OpenRouter's supported_parameters, when no reasoning object was sent.
    if let Some(params) = record
        .get("supported_parameters")
        .and_then(serde_json::Value::as_array)
    {
        let has = |name: &str| params.iter().any(|p| p.as_str() == Some(name));
        if has("reasoning") || has("reasoning_effort") {
            return Some(ReasoningSupport {
                efforts: DEFAULT_EFFORTS.to_vec(),
                can_disable: true,
                default_effort: None,
                descriptions: Some(LevelDescriptions::NONE),
                can_persist: None,
                persistent_instructions: None,
                ultra_effort: None,
            });
        }
    }
    // GitHub Copilot's `capabilities.supports`. Uniquely among the providers
    // it publishes the **exact** effort levels the model accepts, so the
    // Ctrl+T cycle offers what the API will take instead of the default
    // ladder — and never sends a level this model would reject.
    if let Some(supports) = copilot_capabilities(record)
        .and_then(|c| c.get("supports"))
        .filter(|s| s.is_object())
    {
        let flag = |name: &str| {
            supports
                .get(name)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
        };
        let ladder = supports
            .get("reasoning_effort")
            .and_then(serde_json::Value::as_array);
        let budgeted = supports.get("max_thinking_budget").is_some() || flag("adaptive_thinking");
        let Some(levels) = ladder else {
            // No ladder: an Anthropic-shaped model that takes a thinking
            // *budget* instead. It still reasons, so Ctrl+T must offer On.
            return budgeted.then(|| ReasoningSupport {
                efforts: Vec::new(),
                can_disable: true,
                default_effort: None,
                descriptions: Some(LevelDescriptions::NONE),
                can_persist: None,
                persistent_instructions: None,
                ultra_effort: None,
            });
        };
        let mut efforts: Vec<ReasoningEffort> = levels
            .iter()
            .filter_map(|l| l.as_str())
            .filter_map(ReasoningEffort::parse)
            .collect();
        efforts.sort_by_key(|e| ReasoningEffort::LADDER.iter().position(|l| l == e));
        efforts.dedup();
        if efforts.is_empty() && !budgeted {
            return None;
        }
        return Some(ReasoningSupport {
            // Reasoning is opt-in on Copilot — omitting the parameter is
            // always allowed, so Off is always a rung.
            can_disable: true,
            efforts,
            default_effort: None,
            descriptions: Some(LevelDescriptions::NONE),
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        });
    }
    // The ChatGPT backend's `supported_reasoning_levels` — like Copilot it
    // publishes the **exact** rungs the model takes, so Ctrl+T offers what the
    // API will accept. Entries are objects (`{effort, description}`) on the
    // live endpoint and bare strings in some fixtures; both are read.
    if let Some(levels) = record
        .get("supported_reasoning_levels")
        .and_then(serde_json::Value::as_array)
    {
        let labels = |value: &serde_json::Value| -> Option<String> {
            value
                .as_str()
                .or_else(|| value.get("effort")?.as_str())
                .map(str::to_string)
        };
        let named: Vec<String> = levels.iter().filter_map(labels).collect();
        // Persistent mode is listed as one more level and is not one here
        // (`docs/llm/persistent-mode.md`): the ladder below skips it, like
        // any label it does not know.
        let persists = named
            .iter()
            .any(|label| label.trim().eq_ignore_ascii_case(PERSISTENT_LEVEL));
        let mut efforts: Vec<ReasoningEffort> = named
            .iter()
            .filter_map(|l| ReasoningEffort::parse(l))
            .collect();
        efforts.sort_by_key(|e| ReasoningEffort::LADDER.iter().position(|l| l == e));
        efforts.dedup();
        if efforts.is_empty() {
            return None;
        }
        let ultra_effort = ultra_effort(record, &efforts);
        // The one listing that says what a level is **for**: each object
        // entry's `description`, kept per mode for the `/effort` page
        // (`docs/slash-commands/effort.md`). A listed `none` is the off switch, so its line
        // describes `Off`; an entry without one describes nothing.
        let described = levels.iter().filter_map(|level| {
            let label = level.get("effort")?.as_str()?;
            let text = level.get("description")?.as_str()?;
            let mode = if label.trim().eq_ignore_ascii_case("none") {
                ThinkingMode::Off
            } else {
                ThinkingMode::Effort(ReasoningEffort::parse(label)?)
            };
            Some((mode, text.to_string()))
        });
        return Some(ReasoningSupport {
            // An offered `"none"` is the off switch, not a rung — and
            // omitting the parameter is always allowed here besides.
            can_disable: true,
            efforts,
            default_effort: default_level(record.get("default_reasoning_level")),
            descriptions: Some(LevelDescriptions::new(described)),
            can_persist: Some(persists),
            // What codex has it told in that mode, beside the rest of what a
            // record has the model told.
            persistent_instructions: persists
                .then(|| Arc::new(persistent_instructions(record.get("model_messages")))),
            ultra_effort,
        });
    }
    // xAI's `capabilities.reasoning_effort` (`docs/providers/xai.md`) — the third
    // provider after Copilot and ChatGPT to publish the **exact** rungs a
    // model takes, on both its listings, beside the model's own
    // `default_reasoning_effort`. A listed `"none"` is the off switch, and
    // only a listed one: xAI answers `none` with a 400 on a model whose list
    // does not name it, since that model's reasoning is mandatory.
    if let Some(levels) = record
        .get("capabilities")
        .and_then(|caps| caps.get("reasoning_effort"))
        .and_then(serde_json::Value::as_array)
    {
        let labels: Vec<&str> = levels
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect();
        let (efforts, offers_none) = listed_efforts(&labels);
        if efforts.is_empty() {
            return None;
        }
        return Some(ReasoningSupport {
            efforts,
            can_disable: offers_none,
            default_effort: default_level(
                record
                    .get("capabilities")
                    .and_then(|caps| caps.get("default_reasoning_effort")),
            ),
            descriptions: Some(LevelDescriptions::NONE),
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        });
    }
    // A gateway's flat `capabilities` (OmniRoute's). Its `effort_tiers` is the
    // ladder whether or not a `thinking` key stands beside it: the gateway
    // writes `thinking` only for a model one of its capability sources knows,
    // and lists the levels discovery or its own runtime learning found for
    // the rest. `thinking: false` is an answer that overrules a list — one
    // the gateway left there and never cleared — and `thinking: true` with
    // no level listed is no ladder either. The `reasoning` flag is not read:
    // the gateway writes a guess there for every model.
    let thinks = flat_capability(record, "thinking");
    let lists_levels = record
        .get("capabilities")
        .and_then(|caps| caps.get("effort_tiers"))
        .is_some_and(serde_json::Value::is_array);
    if thinks.is_some() || lists_levels {
        return thinks
            .unwrap_or(true)
            .then(|| flat_reasoning(record))
            .flatten();
    }
    // Venice's model_spec.capabilities booleans.
    let capabilities = record.get("model_spec")?.get("capabilities")?;
    let flag = |name: &str| {
        capabilities
            .get(name)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    };
    if !flag("supportsReasoning") {
        return None;
    }
    // Venice names each effort-capable model's exact ladder and the level it
    // starts at (`reasoningEffortOptions`, `defaultReasoningEffort`), its
    // `"none"` the off switch rather than a rung; a model with effort
    // support and no list keeps the standard trio (docs/llm/reasoning.md).
    let listed: Vec<&str> = capabilities
        .get("reasoningEffortOptions")
        .and_then(serde_json::Value::as_array)
        .map(|list| list.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    let (options, _) = listed_efforts(&listed);
    let efforts = if !flag("supportsReasoningEffort") {
        Vec::new()
    } else if options.is_empty() {
        DEFAULT_EFFORTS.to_vec()
    } else {
        options
    };
    Some(ReasoningSupport {
        efforts,
        // The off switch Venice honours is `disable_thinking`, which the
        // payload builder sends for Off whatever the list says
        // (docs/llm/reasoning.md *The Venice quirk*).
        can_disable: true,
        default_effort: default_level(capabilities.get("defaultReasoningEffort")),
        descriptions: Some(LevelDescriptions::NONE),
        can_persist: None,
        persistent_instructions: None,
        ultra_effort: None,
    })
}

/// Read one `/models` record's **image-input** (vision) capability, sniffing
/// both provider shapes like [`reasoning_support_of`]:
///
/// - **OpenRouter**: `architecture.input_modalities` — an array; `"image"` in
///   it means vision. Absent that, the older combined `architecture.modality`
///   string (`"text+image->text"`) decides by its **input** side only — an
///   image *generator* (`"text->image"`) is not image input.
/// - **Venice**: `model_spec.capabilities.supportsVision`.
///
/// `None` when the record says nothing either way (a bare OpenAI-style list) —
/// the backend then attaches images optimistically, exactly as before.
fn vision_support_of(record: &serde_json::Value) -> Option<bool> {
    // LM Studio's own `capabilities.vision`, an explicit bool on every model
    // that chats.
    if is_lmstudio_record(record) {
        return record.get("capabilities")?.get("vision")?.as_bool();
    }
    // Anthropic's own `capabilities.image_input.supported`. Every leaf here
    // is present with an explicit `true`/`false`, so absence of the key is
    // "no vision" rather than "unknown".
    if let Some(caps) = anthropic_capabilities(record) {
        return Some(supported(caps.get("image_input")));
    }
    if let Some(arch) = record.get("architecture").filter(|a| a.is_object()) {
        if let Some(inputs) = arch
            .get("input_modalities")
            .and_then(serde_json::Value::as_array)
        {
            return Some(inputs.iter().any(|m| m.as_str() == Some("image")));
        }
        if let Some(modality) = arch.get("modality").and_then(serde_json::Value::as_str) {
            let input_side = modality.split("->").next().unwrap_or("");
            return Some(
                input_side
                    .split('+')
                    .any(|token| token.trim().eq_ignore_ascii_case("image")),
            );
        }
    }
    // GitHub Copilot's `capabilities.supports.vision`. It never sends a
    // `false` — an unsupported capability is simply absent — so once the
    // object exists, absence *is* the answer rather than "unknown".
    if let Some(supports) = copilot_capabilities(record)
        .and_then(|c| c.get("supports"))
        .filter(|s| s.is_object())
    {
        return Some(
            supports
                .get("vision")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
        );
    }
    // The ChatGPT backend's `input_modalities` — a bare top-level array,
    // where OpenRouter nests the same idea under `architecture`. A gateway
    // flattening its capabilities (OmniRoute) sends the same array.
    if let Some(inputs) = record
        .get("input_modalities")
        .and_then(serde_json::Value::as_array)
    {
        return Some(inputs.iter().any(|m| m.as_str() == Some("image")));
    }
    // That gateway names modalities only for a model whose modalities it
    // knows; its flat `capabilities.vision` still answers for the rest.
    if let Some(sees) = flat_capability(record, "vision") {
        return Some(sees);
    }
    record
        .get("model_spec")?
        .get("capabilities")?
        .get("supportsVision")?
        .as_bool()
}

/// Read one `/models` record's context-window size, sniffing both provider
/// shapes (per record, like the vision sniff):
///
/// - **OpenRouter** (and most aggregators): a top-level `context_length`.
/// - **Self-hosted servers**: vLLM's `max_model_len`, and Mistral's (or LM
///   Studio's) `max_context_length` — what a user's own OpenAI-compatible
///   provider most often names it (`docs/providers/user-providers.md`).
/// - **Venice**: `model_spec.availableContextTokens`.
/// - **GitHub Copilot**: `capabilities.limits.max_prompt_tokens`, falling back
///   to `max_context_window_tokens` (`docs/providers/copilot.md`).
///
/// `None` when the record doesn't say, or reports a non-positive size (a
/// meaningless window would divide the gauge by zero). See `docs/context/compact.md`.
fn context_window_of(record: &serde_json::Value) -> Option<u64> {
    // An LM Studio model is served at its load setting, not its maximum, and
    // one not loaded yet will be loaded at a setting the listing does not
    // name: its window is unknown — never `max_context_length`, which a
    // gauge would claim right up to the server's refusal.
    if is_lmstudio_record(record) {
        return lmstudio_loaded_context(record);
    }
    if super::llamacpp::is_record(record) {
        return super::llamacpp::window(record);
    }
    let raw = record
        .get("context_length")
        .and_then(serde_json::Value::as_u64)
        .or_else(|| {
            ["max_model_len", "max_context_length"]
                .iter()
                .find_map(|key| record.get(key)?.as_u64())
        })
        .or_else(|| {
            // Anthropic names the window `max_input_tokens` — there is no
            // `context_length` and no `context_window` on this list at all,
            // and `max_tokens` beside it is the *output* cap, so reading the
            // wrong one gauges a 1M window against 128K.
            record
                .get("max_input_tokens")
                .and_then(serde_json::Value::as_u64)
        })
        .or_else(|| {
            record
                .get("model_spec")?
                .get("availableContextTokens")?
                .as_u64()
        })
        .or_else(|| {
            // The ChatGPT backend's own window, scaled by the share of it the
            // backend will actually accept a prompt in
            // (`effective_context_window_percent`, 95 by default). Same rule
            // as Copilot's `max_prompt_tokens` below: gauge against the limit
            // the API *enforces*, not the nominal one.
            let window = record
                .get("context_window")
                .and_then(serde_json::Value::as_u64)
                .or_else(|| {
                    record
                        .get("max_context_window")
                        .and_then(serde_json::Value::as_u64)
                })?;
            let percent = record
                .get("effective_context_window_percent")
                .and_then(serde_json::Value::as_u64)
                .filter(|p| (1..=100).contains(p))
                .unwrap_or(DEFAULT_EFFECTIVE_CONTEXT_PERCENT);
            Some(window.saturating_mul(percent) / 100)
        })
        .or_else(|| {
            // GitHub Copilot's `capabilities.limits`. Its **prompt** cap is
            // what to gauge against, not the nominal window: Copilot sets the
            // two apart (gpt-4o windows 128000 but accepts a 63997-token
            // prompt), and the gauge exists to keep a turn inside the limit
            // the API enforces.
            let limits = copilot_capabilities(record)?.get("limits")?;
            limits
                .get("max_prompt_tokens")
                .and_then(serde_json::Value::as_u64)
                .or_else(|| {
                    limits
                        .get("max_context_window_tokens")
                        .and_then(serde_json::Value::as_u64)
                })
        })?;
    (raw > 0).then_some(raw)
}

/// The share of a ChatGPT model's nominal window the backend actually accepts
/// a prompt in, when the record doesn't say. Codex's own default — and the
/// live listing does *not* send the field, so this is the value in force.
const DEFAULT_EFFECTIVE_CONTEXT_PERCENT: u64 = 95;

/// A parsed catalog, or the reason an **empty** one is a failure rather than
/// a fact.
///
/// For an ordinary provider an empty list is just an empty list. For a
/// signed-in ChatGPT account it never is: the request authenticated, so
/// listing nothing means either the plan reaches no models or the backend's
/// per-record client-version gate has moved past what
/// [`chatgpt::CLIENT_VERSION`] claims. Both are actionable, and both used to
/// arrive as a provider that simply contributed no rows to the `/model`
/// picker — a silence that reads like the fetch never happened. An xAI
/// sign-in's empty listing is the same silence, about its Grok plan.
///
/// [`chatgpt::CLIENT_VERSION`]: super::chatgpt::CLIENT_VERSION
///
/// # Errors
/// An empty ChatGPT or xAI sign-in catalog becomes an [`LlmError`] naming
/// the likely cause.
fn catalog_or_error(models: Vec<ModelEntry>, auth: super::AuthScheme) -> Result<Vec<ModelEntry>> {
    if models.is_empty() && auth == super::AuthScheme::ChatGptCodex {
        return Err(LlmError::Api {
            status: 200,
            body: "the account listed no models — its ChatGPT plan may not include Codex, \
                   or this client is too old for the models it serves"
                .to_string(),
        });
    }
    // The same silence on an xAI sign-in: the listing authenticated, so an
    // empty one is the account (`docs/providers/xai.md` *What `/model` lists*).
    if models.is_empty() && auth == super::AuthScheme::XaiGrok {
        return Err(LlmError::Api {
            status: 200,
            body: "the account listed no models — its Grok plan may not include API access \
                   through the sign-in, which xAI limits to some SuperGrok tiers"
                .to_string(),
        });
    }
    Ok(models)
}

/// The `/models` endpoint for a config: `{api_model_base}/models`.
///
/// The ChatGPT backend additionally **requires** a `client_version` query
/// parameter; without it the listing is refused rather than defaulted
/// (`docs/providers/chatgpt.md`).
#[must_use]
pub fn models_endpoint(cfg: &ModelConfig) -> String {
    models_url(&cfg.api_model_base, cfg.auth, cfg.wire_api)
}

/// The `/models` URL for a base, auth scheme and wire format — the one place
/// each listing's required query parameter is added.
///
/// The two that need one need it for opposite reasons, which is why they read
/// different fields: the ChatGPT backend's `client_version` is a property of
/// the **credential's** backend, while Anthropic's page size is a property of
/// the **listing**, and its pasted-key provider is an ordinary
/// [`AuthScheme::ApiKey`](super::AuthScheme::ApiKey).
#[must_use]
fn models_url(base: &str, auth: super::AuthScheme, wire: super::WireApi) -> String {
    let base = base.trim_end_matches('/');
    if wire == super::WireApi::Anthropic {
        return format!("{base}/models?limit={ANTHROPIC_PAGE_SIZE}");
    }
    // Ollama's native listing — its `/v1/models` names the models and
    // nothing else, where `/api/tags` (and each `/api/show`) carries the
    // window and the capabilities (`docs/providers/ollama.md`).
    if wire == super::WireApi::Ollama {
        return format!("{base}/api/tags");
    }
    match auth {
        super::AuthScheme::ChatGptCodex => {
            // Required, and load-bearing: the backend filters the catalog by
            // it (`chatgpt::CLIENT_VERSION`), answering a version below every
            // record's own gate with an empty list on an HTTP 200.
            format!(
                "{base}/models?client_version={}",
                super::chatgpt::CLIENT_VERSION
            )
        }
        _ => format!("{base}/models"),
    }
}

/// The page size the Anthropic listing asks for. Its default is **20**, which
/// silently truncates the catalog to whichever models happen to sort first —
/// a `/model` picker missing half the models with no error anywhere. 1000 is
/// the endpoint's own maximum and comfortably one page.
const ANTHROPIC_PAGE_SIZE: u32 = 1000;

/// GET the provider's model list (boundary — real HTTP). Polls `cancel` so a
/// closed picker doesn't leave the worker running.
///
/// # Errors
/// HTTP/decoding failures and non-2xx responses become an [`LlmError`].
pub fn fetch_models(cfg: &ModelConfig, cancel: &CancelToken) -> Result<Vec<ModelEntry>> {
    if cancel.is_cancelled() {
        return Err(LlmError::Cancelled);
    }
    // A Cline account sign-in reaches the ClinePass plan, whose models are
    // not on any `/models`: Cline publishes the plan's list for its own
    // clients instead (`docs/providers/cline.md`). The listing is the credential's
    // backend's to decide, as the ChatGPT one's `client_version` is.
    if cfg.auth == super::AuthScheme::ClineAccount {
        let plan = super::cline::fetch_clinepass_models()?;
        // What each plan model borrows its facts from. Not having it costs
        // only the facts — Cline's own defaults stand in — never a row.
        let catalog = fetch_cline_catalog(cfg).unwrap_or_default();
        if cancel.is_cancelled() {
            return Err(LlmError::Cancelled);
        }
        return clinepass_entries(cfg, plan, &catalog);
    }
    // A Google Antigravity sign-in lists what Cloud Code serves *this*
    // account: `fetchAvailableModels` for its project, a POST on the same
    // host the chat goes to, read into rows with level siblings grouped
    // under one ladder (`docs/providers/antigravity.md` *The catalog*).
    if cfg.wire_api == super::WireApi::CloudCode {
        return cloud_code_catalog(cfg, cancel);
    }
    // A one-shot GET on the session's **shared** HTTP client — the chat
    // stream's own per-operation stall deadline, on purpose: `http_client`
    // caches one client per timeout, so a models-only deadline paid a second
    // full client stack (blocking-runtime thread, pool, TLS config) for the
    // life of the process (see `openai::NET_OP_TIMEOUT`).
    let client = super::http_client(super::openai::NET_OP_TIMEOUT)?;
    // The same auth seam the chat request uses: a subscription's stored token
    // is exchanged for the bearer the API takes, the account's own host
    // outranks the configured one (`docs/providers/copilot.md`), and the credential's
    // own identity headers ride along (`docs/providers/chatgpt.md`).
    let auth = super::auth::request_auth(cfg)?;
    let url = auth.base.as_ref().map_or_else(
        || models_endpoint(cfg),
        |base| models_url(base, cfg.auth, cfg.wire_api),
    );
    let get = |url: &str| -> Result<String> {
        let mut req = client.get(url).header("accept", "application/json");
        if let Some(key) = &auth.bearer {
            req = req.bearer_auth(key);
        }
        for (k, v) in &cfg.extra_headers {
            req = req.header(k, v);
        }
        for (k, v) in &auth.headers {
            req = req.header(k, v);
        }
        let mut resp = req.send().map_err(|e| LlmError::transport(&e))?;
        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let mut body = String::new();
            let _ = (&mut resp)
                .take(MODELS_BODY_MAX_BYTES)
                .read_to_string(&mut body);
            let advice = match cfg.auth {
                super::AuthScheme::MetaMuse => {
                    super::meta::advise(status, &body, cfg.api_key.as_deref())
                }
                super::AuthScheme::ApiKey if super::meta::serves(cfg) => {
                    super::meta::key_advice(status, &body)
                }
                _ => None,
            };
            if let Some(advice) = advice {
                body = advice;
            }
            return Err(LlmError::Api { status, body });
        }
        if cancel.is_cancelled() {
            return Err(LlmError::Cancelled);
        }
        let mut body = String::new();
        (&mut resp)
            .take(MODELS_BODY_MAX_BYTES)
            .read_to_string(&mut body)
            .map_err(|e| LlmError::Http(e.to_string()))?;
        Ok(body)
    };
    // xAI's API splits a model's facts across two listings (`docs/providers/xai.md`
    // *What `/model` lists*): `/language-models` for the rows — the chat
    // models alone, with their modalities and ladders — and `/models` for
    // each one's window. A sign-in's refusal is worded as a turn's is.
    if super::xai::serves(cfg) {
        let base = auth
            .base
            .as_deref()
            .unwrap_or(&cfg.api_model_base)
            .trim_end_matches('/');
        let languages = get(&format!("{base}/language-models"));
        if cancel.is_cancelled() {
            return Err(LlmError::Cancelled);
        }
        let listed = get(&format!("{base}/models"));
        let models =
            xai_catalog(languages, listed, &cfg.provider_id).map_err(|error| match error {
                LlmError::Api { status, body } if cfg.auth == super::AuthScheme::XaiGrok => {
                    let body =
                        super::xai::advise(status, &body, cfg.api_key.as_deref()).unwrap_or(body);
                    LlmError::Api { status, body }
                }
                other => other,
            })?;
        return catalog_or_error(models, cfg.auth);
    }
    // A listing of its own that the server does not have stands down for the
    // chat base's `/models`, which every chat-completions server answers
    // (`docs/providers/local-models.md`): a server answers such a path 404 — or, as
    // LM Studio before 0.4 answers its native `/api/v1/models`, 200 and an
    // error object with no models list in it.
    let chat_listing = (cfg.wire_api == super::WireApi::Chat
        && auth.base.is_none()
        && cfg.api_model_base.trim_end_matches('/') != cfg.api_base.trim_end_matches('/'))
    .then(|| models_url(&cfg.api_base, cfg.auth, cfg.wire_api));
    let body = match (get(&url), chat_listing) {
        (Err(LlmError::Api { status: 404, .. }), Some(chat)) => get(&chat)?,
        (Ok(body), Some(chat)) if !is_listing(&body) => get(&chat)?,
        (listed, _) => listed?,
    };
    if cfg.wire_api == super::WireApi::Ollama {
        let base = auth
            .base
            .clone()
            .unwrap_or_else(|| cfg.api_model_base.clone());
        return ollama_catalog(&client, cfg, &auth, &base, &body, cancel);
    }
    let mut models = parse_listing(&body, &cfg.provider_id, super::meta::serves(cfg))?;
    if cfg.wire_api == super::WireApi::Chat && super::llamacpp::may_list(&body) {
        let base = auth.base.as_deref().unwrap_or(&cfg.api_base);
        read_llamacpp_props(cfg, base, &body, &mut models, &get)?;
    }
    // Whether a listing's word on speed is the one to go by is its wire's to
    // say (`docs/llm/fast-mode.md` *Detection*).
    for model in &mut models {
        let listed = std::mem::take(&mut model.service_tiers);
        model.service_tiers = fast_mode::offered(cfg.wire_api, &model.id, listed);
    }
    catalog_or_error(models, cfg.auth)
}

/// Fill a llama.cpp listing's rows in from `/props`, which alone knows
/// whether a model can think (`docs/providers/llama-cpp.md` *What `/model`
/// lists*), and which a build from before `/v1/models` named windows and
/// modalities has to be asked for those too. `base` is the chat base and
/// `body` the listing `models` was read from.
///
/// A model a router has not loaded has no props, and asking would load it:
/// its thinking is left **unread** ([`ReasoningSupport::unread`]), for the
/// session to read once the model has run. So is that of a server that did
/// not manage to answer, where one that has no such page has said all it
/// will.
///
/// # Errors
/// A refused credential — an older build lists its models to anyone and
/// keeps everything else behind its key, so this is the listing's first
/// sign of it — or a cancelled fetch. Nothing else costs a row.
fn read_llamacpp_props(
    cfg: &ModelConfig,
    base: &str,
    body: &str,
    models: &mut [ModelEntry],
    get: &dyn Fn(&str) -> Result<String>,
) -> Result<()> {
    use super::llamacpp::{Props, PropsAt, listed, props_url};
    let unread = || {
        (cfg.reasoning_param == super::ReasoningParam::ReasoningEffort)
            .then(ReasoningSupport::unread)
    };
    for served in listed(body) {
        let Some(row) = models.iter_mut().find(|row| row.id == served.id) else {
            continue;
        };
        let PropsAt::Path(path) = served.props else {
            row.reasoning = unread();
            continue;
        };
        match get(&props_url(base, &path)) {
            Ok(body) => {
                let props = Props::parse(&body);
                row.context = row.context.or_else(|| props.window());
                row.vision = row.vision.or_else(|| props.vision());
                row.reasoning = props.reasoning(cfg.reasoning_param);
            }
            Err(
                refused @ (LlmError::Cancelled
                | LlmError::Api {
                    status: 401 | 403, ..
                }),
            ) => return Err(refused),
            Err(LlmError::Api { status: 404, .. }) => {}
            Err(_) => row.reasoning = unread(),
        }
    }
    Ok(())
}

/// An xAI catalog out of its two listings' answers (`docs/providers/xai.md` *What
/// `/model` lists*): the rows are `/language-models`' — each borrowing the
/// window, and a ladder it lacks, from the `/models` record of the same id —
/// so an image or video model `/models` also lists is no row. Not having
/// `/models` costs only the windows. A server that answers no
/// `/language-models` (a 404, or a body that is no listing) is listed from
/// `/models` alone, the OpenAI-compatible list every route to xAI serves.
///
/// # Errors
/// `/language-models`' own failure; or, where that listing is not served,
/// `/models`' failure or a body it cannot read.
fn xai_catalog(
    languages: Result<String>,
    listed: Result<String>,
    provider: &str,
) -> Result<Vec<ModelEntry>> {
    let rows = match languages {
        Ok(body) if is_listing(&body) => parse_models(&body, provider)?,
        Ok(_) | Err(LlmError::Api { status: 404, .. }) => return parse_models(&listed?, provider),
        Err(error) => return Err(error),
    };
    let Ok(listed) = listed else {
        return Ok(rows);
    };
    let facts = parse_models(&listed, provider).unwrap_or_default();
    Ok(rows
        .into_iter()
        .map(|mut row| {
            if let Some(record) = facts.iter().find(|record| record.id == row.id) {
                row.context = row.context.or(record.context);
                if row.reasoning.is_none() {
                    row.reasoning.clone_from(&record.reasoning);
                }
            }
            row
        })
        .collect())
}

/// The Cloud Code catalog for `cfg`'s account (boundary — real HTTP): the
/// same auth seam the chat request uses, so the bearer is minted (and
/// cached) and the project looked up once, then one `fetchAvailableModels`.
///
/// # Errors
/// A config never signed in to, a refusal (worded by
/// [`super::antigravity::auth_advice`]), or a catalog this parse cannot read.
fn cloud_code_catalog(cfg: &ModelConfig, cancel: &CancelToken) -> Result<Vec<ModelEntry>> {
    let auth = super::auth::request_auth(cfg)?;
    let (Some(bearer), Some(project)) = (auth.bearer.as_deref(), auth.project.as_deref()) else {
        return Err(LlmError::Api {
            status: 401,
            body: super::auth::NOT_SIGNED_IN.to_string(),
        });
    };
    let base = if cfg.api_model_base.trim().is_empty() {
        &cfg.api_base
    } else {
        &cfg.api_model_base
    };
    let body = super::antigravity::fetch_catalog(base, bearer, project)
        .map_err(super::antigravity::explained)?;
    if cancel.is_cancelled() {
        return Err(LlmError::Cancelled);
    }
    let rows = super::antigravity::catalog_rows(&body)?;
    Ok(super::antigravity::model_entries(&rows, &cfg.provider_id))
}

/// The window Cline's own client assumes for a ClinePass model its catalog
/// can't name (`CLINE_PASS_MODEL_DEFAULTS` in
/// `sdk/packages/llms/src/catalog/catalog-cline-recommended.ts`), beside
/// reasoning on and no image input.
const CLINEPASS_DEFAULT_CONTEXT: u64 = 128_000;

/// ClinePass's catalog from what the two fetches brought back.
///
/// The **rows** are Cline's published list, in its order. A list naming no
/// model is a failure — the provider's own note in the picker — rather than
/// a provider with no rows, which would read as though the fetch never
/// happened: an empty list says nothing about the plan
/// ([`catalog_or_error`]'s rule for a signed-in ChatGPT account).
///
/// The **facts** come from Cline's catalog (`catalog`, the records the key
/// row lists), found the way Cline's own client finds them: by the model's
/// name without its lab — `cline-pass/glm-5.3` is `z-ai/glm-5.3`. That gives
/// the plan's models a context window for the gauge and auto-compaction, the
/// image input that decides whether a picture is attached, and the reasoning
/// ladder Ctrl+T cycles. A model the catalog doesn't name — or a name two
/// labs share, which is not guessed at — gets the facts Cline's client
/// assumes for one: [`CLINEPASS_DEFAULT_CONTEXT`], reasoning, no images.
///
/// # Errors
/// A published list that named no model.
fn clinepass_entries(
    cfg: &ModelConfig,
    plan: Vec<super::cline::PlanModel>,
    catalog: &[ModelEntry],
) -> Result<Vec<ModelEntry>> {
    if plan.is_empty() {
        return Err(LlmError::Api {
            status: 200,
            body: "Cline's published ClinePass list named no models".to_string(),
        });
    }
    let bare = |id: &str| id.rsplit('/').next().unwrap_or(id).to_string();
    let mut by_name: std::collections::HashMap<String, Option<&ModelEntry>> =
        std::collections::HashMap::new();
    for entry in catalog {
        by_name
            .entry(bare(&entry.id))
            .and_modify(|seen| *seen = None)
            .or_insert(Some(entry));
    }
    Ok(plan
        .into_iter()
        .map(|model| {
            let known = by_name.get(&bare(&model.id)).copied().flatten();
            clinepass_entry(cfg, model.id, model.name, known)
        })
        .collect())
}

/// One ClinePass row: the plan's id with the catalog record's facts — and its
/// display name, which says which model this is (`Z.ai: GLM 5.3`), unless the
/// record has none — or, with no record, Cline's defaults.
fn clinepass_entry(
    cfg: &ModelConfig,
    id: String,
    name: String,
    known: Option<&ModelEntry>,
) -> ModelEntry {
    match known {
        Some(known) => ModelEntry {
            display_name: if known.display_name == known.id {
                name
            } else {
                known.display_name.clone()
            },
            id,
            provider: cfg.provider_id.clone(),
            reasoning: known.reasoning.clone(),
            vision: known.vision,
            context: known.context,
            service_tiers: Vec::new(),
        },
        None => ModelEntry {
            id,
            provider: cfg.provider_id.clone(),
            display_name: name,
            reasoning: Some(ReasoningSupport {
                efforts: DEFAULT_EFFORTS.to_vec(),
                can_disable: true,
                default_effort: None,
                descriptions: Some(LevelDescriptions::NONE),
                can_persist: None,
                persistent_instructions: None,
                ultra_effort: None,
            }),
            vision: Some(false),
            context: Some(CLINEPASS_DEFAULT_CONTEXT),
            service_tiers: Vec::new(),
        },
    }
}

/// Cline's catalog (boundary — real HTTP): the OpenRouter-shaped records at
/// [`super::cline::catalog_url`], public and read with no credential, the
/// way Cline's clients read it — the facts ClinePass's rows borrow.
fn fetch_cline_catalog(cfg: &ModelConfig) -> Result<Vec<ModelEntry>> {
    let client = super::http_client(super::openai::NET_OP_TIMEOUT)?;
    let mut resp = client
        .get(super::cline::catalog_url())
        .header("accept", "application/json")
        .send()
        .map_err(|e| LlmError::transport(&e))?;
    if !resp.status().is_success() {
        return Err(LlmError::Api {
            status: resp.status().as_u16(),
            body: String::new(),
        });
    }
    let mut body = String::new();
    (&mut resp)
        .take(MODELS_BODY_MAX_BYTES)
        .read_to_string(&mut body)
        .map_err(|e| LlmError::Http(e.to_string()))?;
    parse_models(&body, &cfg.provider_id)
}

/// The Ollama catalog (boundary — real HTTP): the `/api/tags` body already
/// in hand names the models, and one `POST /api/show` per model fills in
/// what the listing may not say — the window, the capabilities, and the
/// Modelfile's own `num_ctx`, which only the show carries and which the
/// window rule must honour (`docs/providers/ollama.md`). A show that fails keeps the
/// tags record as it was rather than dropping the model. Sequential, the
/// cancel polled between calls: a closed picker stops the walk.
///
/// The server's configured default window is read off this process's
/// `OLLAMA_CONTEXT_LENGTH`, a mirror of the server's own; the cloud, which
/// serves every model at its maximum, is told by its host.
fn ollama_catalog(
    client: &reqwest::blocking::Client,
    cfg: &ModelConfig,
    auth: &super::auth::RequestAuth,
    base: &str,
    tags: &str,
    cancel: &CancelToken,
) -> Result<Vec<ModelEntry>> {
    use super::ollama;
    let server_default = std::env::var(ollama::CONTEXT_LENGTH_ENV)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&n| n > 0);
    let uncapped = ollama::is_cloud_host(base);
    let show_url = format!("{}/api/show", base.trim_end_matches('/'));
    let mut out = Vec::new();
    for record in ollama::tags_records(tags)? {
        if cancel.is_cancelled() {
            return Err(LlmError::Cancelled);
        }
        let shown = ollama_show(client, cfg, auth, &show_url, &record.name)
            .and_then(|body| ollama::show_record(&record.name, &body))
            .ok();
        let record = match shown {
            // The show is the fuller account, but a listing that already
            // said something is not contradicted by a show that says nothing.
            Some(mut shown) => {
                if shown.capabilities.is_none() {
                    shown.capabilities = record.capabilities;
                }
                if shown.context_length.is_none() {
                    shown.context_length = record.context_length;
                }
                if shown.family.is_empty() {
                    shown.family = record.family;
                }
                shown.remote |= record.remote;
                shown
            }
            None => record,
        };
        if let Some(entry) = ollama::entry_of(&record, &cfg.provider_id, server_default, uncapped) {
            out.push(entry);
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

/// One `POST /api/show` for `model`, its body bounded like the listing's.
fn ollama_show(
    client: &reqwest::blocking::Client,
    cfg: &ModelConfig,
    auth: &super::auth::RequestAuth,
    url: &str,
    model: &str,
) -> Result<String> {
    let mut req = client
        .post(url)
        .header("accept", "application/json")
        .json(&serde_json::json!({"model": model}));
    if let Some(key) = &auth.bearer {
        req = req.bearer_auth(key);
    }
    for (k, v) in &cfg.extra_headers {
        req = req.header(k, v);
    }
    for (k, v) in &auth.headers {
        req = req.header(k, v);
    }
    let mut resp = req.send().map_err(|e| LlmError::transport(&e))?;
    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        let mut body = String::new();
        let _ = (&mut resp)
            .take(MODELS_BODY_MAX_BYTES)
            .read_to_string(&mut body);
        return Err(LlmError::Api { status, body });
    }
    let mut body = String::new();
    (&mut resp)
        .take(MODELS_BODY_MAX_BYTES)
        .read_to_string(&mut body)
        .map_err(|e| LlmError::Http(e.to_string()))?;
    Ok(body)
}

/// The most a `/models` response body may buffer — the `SHELL_OUTPUT_MAX_BYTES`
/// posture: an unbounded `read_to_string` off the network lets one broken (or
/// hostile) endpoint balloon resident memory without limit. Generous — the
/// largest real list (OpenRouter's whole catalog) is under 1 MiB; a body cut
/// at the cap fails the parse as an ordinary decode error.
const MODELS_BODY_MAX_BYTES: u64 = 8 * 1024 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_only_lists_the_accounts_chat_models_and_fills_in_missing_facts() {
        let body = r#"{"data":[{"id":"muse-image-2.0"},{"id":"muse-video-2.0"},
            {"id":"muse-realtime-voice-1.0"},{"id":"sam-3.1"},{"id":"muse-voice-transcribe-1.0"},
            {"id":"muse-spark-1.3"},{"id":"muse-ember-1.1","owned_by":"meta"},
            {"id":"muse-spark-2.0"},{"id":"muse-spark-1.2","context_length":32000,
            "name":"My Spark","input_modalities":["text"]}]}"#;
        let rows = parse_models(body, "meta").unwrap();
        assert_eq!(
            rows.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            [
                "muse-ember-1.1",
                "muse-spark-1.2",
                "muse-spark-1.3",
                "muse-spark-2.0"
            ]
        );
        assert_eq!(rows[0].display_name, "Muse Ember 1.1");
        assert_eq!(rows[0].vision, Some(true));
        assert_eq!(rows[1].display_name, "My Spark");
        assert_eq!(rows[1].context, Some(32_000));
        assert_eq!(rows[1].vision, Some(false));
        assert_eq!(rows[2].context, Some(1_048_576));
        assert_eq!(rows[3].context, None);
        assert!(rows[3].reasoning.is_none());
        let mut account = parse_models(body, "meta_muse").unwrap();
        for row in &mut account {
            assert_eq!(row.provider, "meta_muse");
            row.provider = "meta".into();
        }
        assert_eq!(rows, account);
        let others = parse_models(body, "other").unwrap();
        assert_eq!(others.len(), 9);
        assert!(others.iter().all(|m| m.reasoning.is_none()));
    }

    #[test]
    fn meta_thinking_is_mandatory_with_the_ladder_for_each_version() {
        use ReasoningEffort::{High, Low, Max, Medium, Minimal, XHigh};
        // A fresh pick starts where Meta runs with no level sent, the
        // default each model's page names (`docs/llm/reasoning.md`).
        for (model, has_max, default) in [
            ("muse-ember-1.0", true, Max),
            ("muse-ember-1.1", true, Max),
            ("muse-spark-1.1", false, High),
            ("muse-spark-1.2", false, High),
            ("muse-spark-1.2-contributor", false, High),
            ("muse-spark-1.3", true, High),
            ("muse-spark-1.3-contributor", true, High),
            ("muse-wonder-1.0", true, Max),
        ] {
            let rows = parse_models(&format!(r#"[{{"id":"{model}"}}]"#), "meta").unwrap();
            let support = rows[0].reasoning.as_ref().expect("thinking available");
            let mut expected = vec![Minimal, Low, Medium, High, XHigh];
            if has_max {
                expected.push(Max);
            }
            assert_eq!(support.efforts, expected, "{model}");
            assert!(!support.can_disable);
            assert_eq!(
                support.default_mode(),
                ThinkingMode::Effort(default),
                "{model}"
            );
            assert!(support.descriptions.is_some());
        }
    }

    // --- Anthropic's `/v1/models` (docs/providers/claude.md) ---

    /// One record in the shape Anthropic's listing actually sends.
    fn anthropic_record(extra: &str) -> String {
        format!(
            r#"{{"data":[{{"id":"claude-opus-5","type":"model",
                "display_name":"Claude Opus 5","created_at":"2026-07-24T00:00:00Z",
                "max_input_tokens":1000000,"max_tokens":128000,
                "capabilities":{{{extra}}}}}]}}"#
        )
    }

    #[test]
    fn an_anthropic_record_reports_its_window_from_max_input_tokens() {
        // There is no `context_length` and no `context_window` on this list,
        // and the `max_tokens` beside it is the *output* cap — reading the
        // wrong one gauges a 1M window against 128K.
        let body = anthropic_record(r#""image_input":{"supported":true}"#);
        let models = parse_models(&body, "anthropic").unwrap();
        assert_eq!(models[0].context, Some(1_000_000));
        assert_eq!(models[0].display_name, "Claude Opus 5");
    }

    #[test]
    fn an_anthropic_record_reports_vision_from_image_input() {
        let seeing = anthropic_record(r#""image_input":{"supported":true}"#);
        assert_eq!(
            parse_models(&seeing, "anthropic").unwrap()[0].vision,
            Some(true)
        );
        // Every leaf here is explicit, so `false` is an answer, not a silence.
        let blind = anthropic_record(r#""image_input":{"supported":false}"#);
        assert_eq!(
            parse_models(&blind, "anthropic").unwrap()[0].vision,
            Some(false)
        );
    }

    #[test]
    fn an_anthropic_effort_object_is_the_ctrl_t_ladder_itself() {
        // The third provider to name the ladder natively (docs/llm/reasoning.md).
        let body = anthropic_record(
            r#""image_input":{"supported":true},
               "thinking":{"supported":true,"types":{"adaptive":{"supported":true}}},
               "effort":{"supported":true,
                 "low":{"supported":true},"medium":{"supported":true},
                 "high":{"supported":true},"xhigh":{"supported":true},
                 "max":{"supported":true}}"#,
        );
        let reasoning = parse_models(&body, "anthropic").unwrap()[0]
            .reasoning
            .clone()
            .expect("a reasoning-capable model");
        assert_eq!(
            reasoning.efforts,
            vec![
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High,
                ReasoningEffort::XHigh,
                ReasoningEffort::Max,
            ]
        );
        assert!(reasoning.can_disable);
    }

    #[test]
    fn an_anthropic_effort_object_offers_only_the_rungs_it_names() {
        let body = anthropic_record(
            r#""thinking":{"supported":true},
               "effort":{"supported":true,
                 "low":{"supported":true},"medium":{"supported":true},
                 "high":{"supported":true},
                 "xhigh":{"supported":false},"max":{"supported":false}}"#,
        );
        let reasoning = parse_models(&body, "anthropic").unwrap()[0]
            .reasoning
            .clone()
            .expect("reasoning");
        assert_eq!(
            reasoning.efforts,
            vec![
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High
            ]
        );
    }

    #[test]
    fn an_anthropic_model_that_cannot_stop_thinking_is_not_offered_the_off_rung() {
        // `thinking: {"type": "disabled"}` is a 400 on the models whose
        // thinking is always on. Ctrl+T must not be able to reach a mode that
        // fails every request — so where the record says so, `Off` goes away.
        let body = anthropic_record(
            r#""thinking":{"supported":true,
                 "types":{"adaptive":{"supported":true},"disabled":{"supported":false}}},
               "effort":{"supported":true,"high":{"supported":true},"max":{"supported":true}}"#,
        );
        let reasoning = parse_models(&body, "anthropic").unwrap()[0]
            .reasoning
            .clone()
            .expect("reasoning");
        assert!(!reasoning.can_disable);
        assert!(
            !reasoning.modes().contains(&crate::llm::ThinkingMode::Off),
            "{:?}",
            reasoning.modes()
        );
        // A record that says nothing keeps the old, permissive answer.
        let quiet = anthropic_record(r#""thinking":{"supported":true}"#);
        assert!(
            parse_models(&quiet, "anthropic").unwrap()[0]
                .reasoning
                .as_ref()
                .unwrap()
                .can_disable
        );
    }

    #[test]
    fn an_anthropic_model_with_thinking_but_no_efforts_is_an_on_off_reasoner() {
        // The older budgeted family: it thinks, but takes no effort level —
        // which is the mode `anthropic::thinking_body` maps to `budget_tokens`.
        let body = anthropic_record(
            r#""thinking":{"supported":true,"types":{"enabled":{"supported":true}}}"#,
        );
        let reasoning = parse_models(&body, "anthropic").unwrap()[0]
            .reasoning
            .clone()
            .expect("reasoning");
        assert!(reasoning.efforts.is_empty());
        assert_eq!(reasoning.modes().len(), 2, "just Off and On");
    }

    #[test]
    fn an_anthropic_model_that_says_it_cannot_think_offers_no_ctrl_t() {
        let body = anthropic_record(r#""thinking":{"supported":false}"#);
        assert_eq!(parse_models(&body, "anthropic").unwrap()[0].reasoning, None);
        let silent = anthropic_record(r#""image_input":{"supported":true}"#);
        assert_eq!(
            parse_models(&silent, "anthropic").unwrap()[0].reasoning,
            None
        );
    }

    #[test]
    fn a_copilot_capabilities_object_never_reaches_the_anthropic_sniffs() {
        // Both providers send a `capabilities` object and they are nothing
        // alike; telling them apart by a key only one has is what keeps each
        // sniff to its own shape.
        let copilot = r#"{"data":[{"id":"gpt-4o","capabilities":{"type":"chat",
            "limits":{"max_prompt_tokens":63997},"supports":{"vision":true}}}]}"#;
        let models = parse_models(copilot, "github_copilot").unwrap();
        assert_eq!(models[0].context, Some(63_997), "copilot's own rule stands");
        assert_eq!(models[0].vision, Some(true));
    }

    #[test]
    fn only_a_supported_leaf_marks_the_anthropic_capability_tree() {
        // Anthropic's leaves are `{supported: bool}` objects, and that shape —
        // not the key's name — is what tells its tree apart. A bare value
        // under the same name is another server's flat shape (a gateway's
        // `thinking: true` turned every model behind it blind), which says
        // nothing about image input: unknown, never Anthropic's explicit "no".
        for caps in [
            r#""thinking":true"#,
            r#""image_input":true"#,
            r#""thinking":"enabled""#,
            r#""thinking":{"type":"enabled"}"#,
        ] {
            let body = format!(r#"{{"data":[{{"id":"m","capabilities":{{{caps}}}}}]}}"#);
            assert_eq!(parse_models(&body, "p").unwrap()[0].vision, None, "{caps}");
        }
    }

    #[test]
    fn the_anthropic_listing_asks_for_a_page_big_enough_to_hold_the_catalog() {
        // Its default page is 20: without an explicit limit the picker
        // silently shows whichever models sort first, with no error anywhere.
        let mut cfg = ModelConfig::fallback();
        cfg.api_model_base = "https://api.anthropic.com/v1".to_string();
        cfg.wire_api = super::super::WireApi::Anthropic;
        // The pasted-key provider is an ordinary ApiKey scheme, so the page
        // size has to key on the wire format rather than on `auth`.
        assert_eq!(
            models_endpoint(&cfg),
            "https://api.anthropic.com/v1/models?limit=1000"
        );
        cfg.auth = super::super::AuthScheme::AnthropicConsole;
        assert_eq!(
            models_endpoint(&cfg),
            "https://api.anthropic.com/v1/models?limit=1000"
        );
        // Every other provider's URL is what it always was.
        let plain = ModelConfig::fallback();
        assert_eq!(models_endpoint(&plain), "https://api.openai.com/v1/models");
    }

    // --- a gateway's flat capabilities (OmniRoute — docs/providers/user-providers.md) ---

    /// One record of a gateway's `/v1/models` in the shape OmniRoute sends
    /// for every model it routes: a flat `capabilities` object of booleans
    /// beside a top-level `input_modalities` list. Its `thinking` shares a
    /// name with a key of Anthropic's tree, but is a bare boolean rather than
    /// a `{supported: …}` leaf.
    fn gateway_record(capabilities: &str, extra: &str) -> String {
        format!(
            r#"{{"object":"list","data":[{{"id":"codex/gpt-6-astra","object":"model",
                "owned_by":"codex","capabilities":{{{capabilities}}}{extra}}}]}}"#
        )
    }

    #[test]
    fn a_gateways_boolean_thinking_flag_is_not_read_as_an_anthropic_leaf() {
        // `thinking: true` used to mark the record as Anthropic's, whose
        // leaves read a bare boolean as unsupported and the absent
        // `image_input` as a model that cannot see: every image refused on a
        // model the gateway serves pictures to. The record's own modalities
        // decide.
        let body = gateway_record(
            r#""vision":true,"tool_calling":true,"reasoning":true,"thinking":true"#,
            r#","input_modalities":["text","image"]"#,
        );
        let models = parse_models(&body, "omniroute").unwrap();
        assert_eq!(models[0].vision, Some(true));
    }

    #[test]
    fn a_gateways_effort_tiers_are_the_reported_records_ctrl_t_ladder() {
        // The reported record in full: read as Anthropic's tree, it was blind
        // and offered Ctrl+T nothing to cycle, though it names its levels.
        let body = gateway_record(
            r#""vision":true,"tool_calling":true,"reasoning":true,"thinking":true,
               "supportsThinking":true,
               "effort_tiers":["low","medium","high","xhigh","max","ultra"]"#,
            r#","input_modalities":["text","image"],"output_modalities":["text"]"#,
        );
        let model = &parse_models(&body, "omniroute").unwrap()[0];
        assert_eq!(model.vision, Some(true));
        let reasoning = model.reasoning.clone().expect("a reasoning model");
        assert_eq!(
            reasoning.efforts,
            vec![
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High,
                ReasoningEffort::XHigh,
                ReasoningEffort::Max,
                ReasoningEffort::Ultra,
            ]
        );
    }

    #[test]
    fn a_gateways_effort_tiers_are_ordered_and_offer_no_off_without_none() {
        // The levels the gateway passes on for this model, canonically
        // re-ordered like every other provider's list, a label off the ladder
        // skipped. The gateway counts `none` among its tiers, so a list
        // without it offers no way to turn the thinking off — and Ctrl+T
        // offers no explicit disable either.
        let body = gateway_record(
            r#""tool_calling":true,"reasoning":true,"thinking":true,
               "effort_tiers":["max","low","turbo","high","low"]"#,
            "",
        );
        let reasoning = parse_models(&body, "p").unwrap()[0]
            .reasoning
            .clone()
            .expect("reasoning");
        assert_eq!(
            reasoning.efforts,
            vec![
                ReasoningEffort::Low,
                ReasoningEffort::High,
                ReasoningEffort::Max
            ]
        );
        assert!(!reasoning.can_disable);
        assert!(
            !reasoning.modes().contains(&crate::llm::ThinkingMode::Off),
            "{:?}",
            reasoning.modes()
        );
    }

    #[test]
    fn a_gateways_none_tier_is_the_off_switch() {
        // The gateway's fallback list for a model whose own levels it doesn't
        // know: `none` is reasoning off, not a rung.
        let body = gateway_record(
            r#""tool_calling":true,"reasoning":true,"thinking":true,
               "effort_tiers":["none","low","medium","high","xhigh","max"]"#,
            "",
        );
        let reasoning = parse_models(&body, "p").unwrap()[0]
            .reasoning
            .clone()
            .expect("reasoning");
        assert_eq!(
            reasoning.efforts,
            vec![
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High,
                ReasoningEffort::XHigh,
                ReasoningEffort::Max,
            ]
        );
        assert!(reasoning.can_disable);
        assert_eq!(
            reasoning.default_mode(),
            crate::llm::ThinkingMode::Effort(ReasoningEffort::Medium)
        );
    }

    #[test]
    fn a_gateway_model_that_thinks_without_tiers_offers_no_ctrl_t() {
        // No level listed — no `effort_tiers` at all (the gateway's built-in
        // Codex rows), the empty list it sends for a family that takes none,
        // or a list naming no level this client knows — is the gateway saying
        // the level isn't adjustable. Not even Off: the gateway turns Off
        // into the effort `none` and passes it upstream unchecked, to a model
        // that never listed it.
        for caps in [
            r#""tool_calling":true,"reasoning":true,"thinking":true"#,
            r#""tool_calling":true,"reasoning":true,"thinking":true,"effort_tiers":[]"#,
            r#""tool_calling":true,"reasoning":true,"thinking":true,"effort_tiers":["none"]"#,
            r#""tool_calling":true,"reasoning":true,"thinking":true,"effort_tiers":["turbo"]"#,
        ] {
            let body = gateway_record(caps, "");
            assert_eq!(
                parse_models(&body, "p").unwrap()[0].reasoning,
                None,
                "{caps}"
            );
        }
    }

    #[test]
    fn a_gateways_levels_are_read_where_it_names_no_thinking_flag() {
        // The gateway writes `thinking` only for a model one of its capability
        // sources knows. A model it discovered upstream arrives with the
        // levels that discovery, or the gateway's own runtime learning, found
        // — and no `thinking` key at all. The levels still say what it takes.
        let body = gateway_record(
            r#""effort_tiers":["high","low","medium"],"tool_calling":true,"reasoning":true"#,
            r#","input_modalities":["text"]"#,
        );
        let reasoning = parse_models(&body, "omniroute").unwrap()[0]
            .reasoning
            .clone()
            .expect("the listed levels are a ladder");
        assert_eq!(
            reasoning.efforts,
            vec![
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High
            ]
        );
        assert!(!reasoning.can_disable, "no `none` is listed");
    }

    #[test]
    fn a_gateway_model_that_does_not_think_offers_no_ctrl_t() {
        // `thinking: false` is an answer, and `effort_tiers` beside it is a
        // leftover the gateway never cleared, not a ladder. `reasoning` alone
        // is a guess the gateway writes for every model, which no Ctrl+T mode
        // can act on.
        for caps in [
            r#""tool_calling":true,"reasoning":true,"thinking":false,
               "effort_tiers":["low","medium","high"]"#,
            r#""tool_calling":true,"reasoning":true"#,
        ] {
            let body = gateway_record(caps, "");
            assert_eq!(
                parse_models(&body, "p").unwrap()[0].reasoning,
                None,
                "{caps}"
            );
        }
    }

    #[test]
    fn a_gateways_vision_flag_decides_where_it_names_no_modalities() {
        // The gateway writes `input_modalities` only for a model whose
        // modalities it knows; its `vision` flag still answers for the rest,
        // so a blind model degrades an image instead of failing the turn.
        let seeing = gateway_record(r#""tool_calling":true,"vision":true"#, "");
        assert_eq!(parse_models(&seeing, "p").unwrap()[0].vision, Some(true));
        let blind = gateway_record(r#""tool_calling":true,"vision":false"#, "");
        assert_eq!(parse_models(&blind, "p").unwrap()[0].vision, Some(false));
        // Where both are sent, the modalities lead, as on every record that
        // carries the top-level array.
        let both = gateway_record(
            r#""tool_calling":true,"vision":true"#,
            r#","input_modalities":["text"]"#,
        );
        assert_eq!(parse_models(&both, "p").unwrap()[0].vision, Some(false));
    }

    #[test]
    fn a_gateways_upstream_endpoints_never_take_its_models_off_the_list() {
        // OmniRoute lists a Codex model it discovered under the upstream's own
        // endpoints, `["responses"]`, and serves it over chat completions all
        // the same, translating each request. Only Copilot's record names the
        // endpoints a model answers on *there*; read as Copilot's, the
        // gateway's list took every such model out of the picker.
        let body = gateway_record(
            r#""vision":true,"effort_tiers":["low","medium","high","xhigh"],
               "tool_calling":true,"reasoning":true,"thinking":true,"supportsThinking":true"#,
            r#","api_format":"responses","supported_endpoints":["responses"],
               "visibility":"list","input_modalities":["text","image"]"#,
        );
        let models = parse_models(&body, "omniroute").unwrap();
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["codex/gpt-6-astra"]);
    }

    // --- context window (docs/context/compact.md: the footer gauge + auto-compact) ---

    #[test]
    fn context_length_parses_from_an_openrouter_record() {
        let body = r#"{"data":[{"id":"m","context_length":262144}]}"#;
        let models = parse_models(body, "openrouter").unwrap();
        assert_eq!(models[0].context, Some(262_144));
    }

    #[test]
    fn context_window_sniffs_venice_and_defaults_to_unknown() {
        let venice = r#"{"data":[{"id":"m","model_spec":{"availableContextTokens":131072}}]}"#;
        assert_eq!(
            parse_models(venice, "venice").unwrap()[0].context,
            Some(131_072)
        );
        let bare = r#"{"data":[{"id":"m"}]}"#;
        assert_eq!(parse_models(bare, "openai").unwrap()[0].context, None);
        // A zero/negative length is meaningless — treat as unknown.
        let zero = r#"{"data":[{"id":"m","context_length":0}]}"#;
        assert_eq!(parse_models(zero, "p").unwrap()[0].context, None);
    }

    #[test]
    fn the_window_spellings_self_hosted_servers_use_are_read() {
        // A user's own OpenAI-compatible provider (docs/providers/user-providers.md)
        // gets its gauge and auto-compaction from whatever the server names:
        // vLLM's `max_model_len`, Mistral's (and LM Studio's)
        // `max_context_length`.
        let vllm = r#"{"object":"list","data":[{"id":"Qwen/Qwen2.5-7B-Instruct",
            "object":"model","owned_by":"vllm","max_model_len":32768}]}"#;
        assert_eq!(parse_models(vllm, "vllm").unwrap()[0].context, Some(32_768));
        let mistral = r#"{"object":"list","data":[{"id":"mistral-medium-2505",
            "object":"model","max_context_length":131072}]}"#;
        assert_eq!(
            parse_models(mistral, "mistral").unwrap()[0].context,
            Some(131_072)
        );
        // A window the record names twice is the conventional field's.
        let both = r#"{"data":[{"id":"m","context_length":8192,"max_model_len":4096}]}"#;
        assert_eq!(parse_models(both, "p").unwrap()[0].context, Some(8192));
    }

    #[test]
    fn a_listing_that_is_a_bare_array_reads_like_the_envelope() {
        // Together AI answers `/models` with the records themselves, no
        // `{"data": …}` around them — which used to fail the whole listing
        // as a decode error, leaving the provider with no models to pick.
        let body = r#"[
            {"id":"meta-llama/Llama-3.3-70B-Instruct-Turbo","object":"model","type":"chat",
             "display_name":"Llama 3.3 70B Instruct Turbo","context_length":131072},
            {"id":"deepseek-ai/DeepSeek-V3"},
            {"object":"model"}
        ]"#;
        let models = parse_models(body, "together").unwrap();
        assert_eq!(
            models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            [
                "deepseek-ai/DeepSeek-V3",
                "meta-llama/Llama-3.3-70B-Instruct-Turbo"
            ],
            "sorted, and the id-less record skipped as in an envelope"
        );
        assert_eq!(models[1].display_name, "Llama 3.3 70B Instruct Turbo");
        assert_eq!(models[1].context, Some(131_072));
        assert_eq!(models[1].provider, "together");
        // Leading whitespace is still an array, and an empty one is no models.
        assert!(parse_models("  \n[]", "together").unwrap().is_empty());
        // Anything else is still a decode error.
        assert!(parse_models("\"models\"", "p").is_err());
    }

    // --- the ChatGPT backend's own record shape (docs/providers/chatgpt.md) ---

    /// One record of the ChatGPT backend's `/models` listing, in its own
    /// envelope. Nothing about it matches the OpenAI-compatible shape: the
    /// array is `models`, the id is `slug`, and every capability is a
    /// top-level field.
    fn chatgpt_catalog(record: &str) -> Vec<ModelEntry> {
        parse_models(&format!(r#"{{"models":[{record}]}}"#), "chatgpt_codex").unwrap()
    }

    #[test]
    fn a_chatgpt_record_lists_under_its_slug_and_display_name() {
        let models = chatgpt_catalog(
            r#"{"slug":"gpt-5.5","display_name":"GPT-5.5","context_window":272000,
                "input_modalities":["text","image"]}"#,
        );
        assert_eq!(models[0].id, "gpt-5.5");
        assert_eq!(models[0].display_name, "GPT-5.5");
    }

    #[test]
    fn a_chatgpt_records_context_window_is_the_share_the_backend_enforces() {
        // The gauge exists to keep a turn inside the limit the API actually
        // accepts a prompt in — the same rule Copilot's `max_prompt_tokens`
        // gets, since the nominal window is not what is enforced.
        let models = chatgpt_catalog(r#"{"slug":"m","context_window":272000}"#);
        assert_eq!(models[0].context, Some(272_000 * 95 / 100));
        let explicit = chatgpt_catalog(
            r#"{"slug":"m","context_window":200000,"effective_context_window_percent":50}"#,
        );
        assert_eq!(explicit[0].context, Some(100_000));
        // With only a ceiling reported, that is what there is to gauge against.
        let ceiling = chatgpt_catalog(r#"{"slug":"m","max_context_window":100000}"#);
        assert_eq!(ceiling[0].context, Some(95_000));
    }

    #[test]
    fn a_chatgpt_records_input_modalities_decide_vision() {
        let seeing = chatgpt_catalog(r#"{"slug":"m","input_modalities":["text","image"]}"#);
        assert_eq!(seeing[0].vision, Some(true));
        let blind = chatgpt_catalog(r#"{"slug":"m","input_modalities":["text"]}"#);
        assert_eq!(blind[0].vision, Some(false));
    }

    #[test]
    fn a_chatgpt_records_reasoning_levels_are_the_ctrl_t_ladder() {
        // Like Copilot, this backend publishes the exact rungs the model
        // takes — including `ultra`, which no other provider names.
        let models = chatgpt_catalog(
            r#"{"slug":"gpt-5.6-sol","default_reasoning_level":"low",
                "supported_reasoning_levels":[
                    {"effort":"low","description":"…"},{"effort":"medium","description":"…"},
                    {"effort":"high","description":"…"},{"effort":"xhigh","description":"…"},
                    {"effort":"max","description":"…"},{"effort":"ultra","description":"…"}]}"#,
        );
        let support = models[0].reasoning.clone().expect("reasoning-capable");
        assert_eq!(
            support.efforts,
            vec![
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High,
                ReasoningEffort::XHigh,
                ReasoningEffort::Max,
                ReasoningEffort::Ultra,
            ]
        );
        assert!(support.can_disable, "omitting the parameter is allowed");
        assert_eq!(
            support.default_effort,
            Some(ThinkingMode::Effort(ReasoningEffort::Low))
        );
    }

    #[test]
    fn a_chatgpt_default_of_none_starts_the_model_without_thinking() {
        let models = chatgpt_catalog(
            r#"{"slug":"m","default_reasoning_level":"none",
                "supported_reasoning_levels":[{"effort":"none"},{"effort":"low"},{"effort":"medium"}]}"#,
        );
        let support = models[0].reasoning.clone().expect("reasoning-capable");
        assert_eq!(support.default_effort, Some(ThinkingMode::Off));
        assert_eq!(support.default_mode(), ThinkingMode::Off);
    }

    #[test]
    fn a_chatgpt_records_level_descriptions_are_kept_per_mode() {
        // The one listing that says what a level is for (docs/slash-commands/effort.md):
        // every entry is `{effort, description}`, and the `/effort` page
        // shows those words rather than its own. A listed `none` is the off
        // switch, so its line describes `Off`.
        use crate::llm::reasoning::{LevelDescriptions, ThinkingMode};
        let models = chatgpt_catalog(
            r#"{"slug":"gpt-5.5","default_reasoning_level":"medium",
                "supported_reasoning_levels":[
                    {"effort":"none","description":"No reasoning"},
                    {"effort":"low","description":"Fast responses with lighter reasoning"},
                    {"effort":"medium","description":"Balances speed and reasoning depth for everyday tasks"},
                    {"effort":"high","description":"Greater reasoning depth for complex problems"},
                    {"effort":"xhigh"},
                    {"effort":"max","description":"  "}]}"#,
        );
        let support = models[0].reasoning.clone().expect("reasoning-capable");
        let low = ThinkingMode::Effort(ReasoningEffort::Low);
        let medium = ThinkingMode::Effort(ReasoningEffort::Medium);
        let high = ThinkingMode::Effort(ReasoningEffort::High);
        let xhigh = ThinkingMode::Effort(ReasoningEffort::XHigh);
        let max = ThinkingMode::Effort(ReasoningEffort::Max);
        assert_eq!(
            support.descriptions,
            Some(LevelDescriptions::new([
                (ThinkingMode::Off, "No reasoning".to_string()),
                (low, "Fast responses with lighter reasoning".to_string()),
                (
                    medium,
                    "Balances speed and reasoning depth for everyday tasks".to_string()
                ),
                (
                    high,
                    "Greater reasoning depth for complex problems".to_string()
                ),
            ]))
        );
        assert_eq!(
            support.describe(high),
            "Greater reasoning depth for complex problems"
        );
        assert_eq!(support.describe(ThinkingMode::Off), "No reasoning");
        // An entry with no description, or a blank one, is a level the
        // record offers and does not describe: the built-in line stands in.
        assert_eq!(support.describe(xhigh), xhigh.description());
        assert_eq!(support.describe(max), max.description());
        // The record's own default is where a fresh pick starts.
        assert_eq!(support.default_mode(), medium);
    }

    #[test]
    fn a_chatgpt_record_listing_persistent_has_the_mode_and_no_extra_level() {
        // codex's persistent mode is one more entry among the levels a model
        // takes (docs/llm/persistent-mode.md). Here it is a switch beside
        // the ladder: never a rung Ctrl+T could land on, nor a description
        // of one.
        let low = ThinkingMode::Effort(ReasoningEffort::Low);
        let medium = ThinkingMode::Effort(ReasoningEffort::Medium);
        let models = chatgpt_catalog(
            r#"{"slug":"gpt-6.3-astra","default_reasoning_level":"medium",
                "supported_reasoning_levels":[
                    {"effort":"low","description":"Fast"},{"effort":"medium","description":"Balanced"},
                    {"effort":"persistent","description":"Keep working on long-running tasks"}]}"#,
        );
        let support = models[0].reasoning.clone().expect("reasoning-capable");
        assert_eq!(support.can_persist, Some(true));
        assert_eq!(support.modes(), [ThinkingMode::Off, low, medium]);
        assert_eq!(support.default_mode(), medium);
        let described: Vec<ThinkingMode> = support
            .descriptions
            .iter()
            .flat_map(LevelDescriptions::iter)
            .map(|(mode, _)| mode)
            .collect();
        assert_eq!(described, [low, medium]);
    }

    #[test]
    fn a_chatgpt_records_ultra_is_asked_for_by_codexs_rule() {
        // codex's `resolve_reasoning_effort` (docs/llm/ultra.md): the level the
        // record names for it where the model lists that, else `max`, else the
        // highest there is, else `medium`.
        use ReasoningEffort::{Max, Medium, XHigh};
        let asked = |levels: &str, named: &str| {
            let record =
                format!(r#"{{"slug":"m","supported_reasoning_levels":[{levels}]{named}}}"#);
            chatgpt_catalog(&record)[0]
                .reasoning
                .clone()
                .unwrap()
                .ultra_effort
        };
        let named = |level: &str| format!(r#","multi_agent_reasoning_effort":"{level}""#);
        let whole = r#""low","xhigh","max","ultra""#;
        assert_eq!(asked(whole, &named("xhigh")), Some(XHigh));
        for unnamed in [String::new(), named("ultra"), named("high"), named("new")] {
            assert_eq!(asked(whole, &unnamed), Some(Max), "{unnamed}");
        }
        assert_eq!(asked(r#""low","xhigh","ultra""#, ""), Some(XHigh));
        assert_eq!(asked(r#""ultra""#, ""), Some(Medium));
        assert_eq!(asked(r#""low","xhigh""#, &named("xhigh")), None);
    }

    /// What the only model of a listing is told in persistent mode: one of
    /// these `levels`, whose record has these `messages` besides.
    fn told(levels: &str, messages: &str) -> Option<Arc<PersistentInstructions>> {
        let record = format!(
            r#"{{"slug":"m","supported_reasoning_levels":[{levels}],"model_messages":{messages}}}"#
        );
        let support = chatgpt_catalog(&record)[0].reasoning.clone().unwrap();
        support.persistent_instructions
    }

    /// The levels of a model with persistent mode.
    const PERSISTS: &str = r#""low","persistent""#;

    #[test]
    fn what_a_chatgpt_record_says_in_persistent_mode_is_read_beside_the_mode() {
        // codex takes it from the record too, and has its own text for one that
        // gives none (docs/llm/persistent-mode.md *What the model is told*).
        // Read and empty is an answer; a model without the mode is owed none.
        let own = r#"{"persistent_instructions":"Keep at it."}"#;
        let read = told(PERSISTS, own).expect("read");
        assert_eq!(read.text, "Keep at it.");
        assert_eq!(read.budget, None);
        for nothing in ["{}", "null", r#"{"persistent_instructions":null}"#] {
            let read = told(PERSISTS, nothing).expect("read, if empty");
            assert_eq!(*read, PersistentInstructions::default(), "{nothing}");
        }
        assert_eq!(told(r#""low""#, own), None);
    }

    #[test]
    fn the_time_a_chatgpt_record_gives_a_persistent_turn_is_read_as_codex_reads_it() {
        // docs/llm/persistent-mode.md *The time budget*.
        let budget = |fields: &str| {
            let read = told(
                PERSISTS,
                &format!(r#"{{"persistent_turn_budget":{{{fields}}}}}"#),
            );
            read.expect("read").budget.clone()
        };
        let words = r#""instructions":"Use it fully.","deadline_template":"Due {{ deadline }}.""#;
        let day = TimeBudget {
            instructions: "Use it fully.".into(),
            deadline: "Due {{ deadline }}.".into(),
            seconds: 86_400,
            renewed_after: Some(43_200),
        };
        assert_eq!(
            budget(&format!(
                r#"{words},"budget_seconds":86400,"refresh_interval_seconds":43200"#
            )),
            Some(day.clone())
        );
        // Without an interval the deadline stands for the whole turn.
        for never in [
            "",
            r#","refresh_interval_seconds":null"#,
            r#","refresh_interval_seconds":0"#,
        ] {
            assert_eq!(
                budget(&format!(r#"{words},"budget_seconds":86400{never}"#)),
                Some(TimeBudget {
                    renewed_after: None,
                    ..day.clone()
                }),
                "{never}"
            );
        }
        // Half a budget, or one of no time, is none.
        for broken in [
            words.to_string(),
            format!(r#"{words},"budget_seconds":0"#),
            format!(r#"{words},"budget_seconds":"a day""#),
            r#""deadline_template":"Due {{ deadline }}.","budget_seconds":60"#.into(),
            r#""instructions":"Use it fully.","budget_seconds":60"#.into(),
        ] {
            assert_eq!(budget(&broken), None, "{broken}");
        }
    }

    #[test]
    fn a_chatgpt_record_without_persistent_says_so() {
        // An answer, unlike the `None` of a selection saved before the mode
        // was read: there is nothing left for the probe to ask.
        for record in [
            r#"{"slug":"gpt-5.5","supported_reasoning_levels":[{"effort":"low"},{"effort":"high"}]}"#,
            r#"{"slug":"gpt-5.5","supported_reasoning_levels":["low","high"]}"#,
        ] {
            let support = chatgpt_catalog(record)[0].reasoning.clone().unwrap();
            assert_eq!(support.can_persist, Some(false), "{record}");
        }
        let bare =
            chatgpt_catalog(r#"{"slug":"m","supported_reasoning_levels":["low"," Persistent "]}"#);
        assert_eq!(bare[0].reasoning.clone().unwrap().can_persist, Some(true));
    }

    #[test]
    fn no_other_providers_levels_are_persistent_mode() {
        // Only the ChatGPT backend has the mode, and its request a word for
        // it. A level another provider happens to call that is one this app
        // does not know, as it was.
        for body in [
            r#"{"data":[{"id":"m","reasoning":{"supported_efforts":["high","persistent"]}}]}"#,
            r#"{"data":[{"id":"m","capabilities":{"type":"chat",
                "supports":{"reasoning_effort":["high","persistent"]}}}]}"#,
            r#"{"data":[{"id":"m","capabilities":{"reasoning_effort":["high","persistent"]}}]}"#,
            r#"{"data":[{"id":"m","capabilities":{"thinking":true,"effort_tiers":["high","persistent"]}}]}"#,
        ] {
            let support = parse_models(body, "p").unwrap()[0].reasoning.clone();
            let support = support.unwrap_or_else(|| panic!("a reasoner: {body}"));
            assert_eq!(support.can_persist, None, "{body}");
            assert_eq!(support.efforts, [ReasoningEffort::High], "{body}");
        }
    }

    #[test]
    fn a_chatgpt_ladder_that_describes_nothing_says_so() {
        // Bare strings, as some fixtures list them: a record that was read
        // and described no level — never the "not known yet" of a file from
        // before descriptions were kept.
        use crate::llm::reasoning::LevelDescriptions;
        let models = chatgpt_catalog(r#"{"slug":"m","supported_reasoning_levels":["high","low"]}"#);
        assert_eq!(
            models[0].reasoning.clone().unwrap().descriptions,
            Some(LevelDescriptions::NONE)
        );
    }

    #[test]
    fn every_parsed_ladder_says_whether_its_record_described_the_levels() {
        // A parsed record always answers the question (`Some`), whichever
        // provider's shape it is — an unanswered one would have the startup
        // probe ask again at every launch (docs/slash-commands/effort.md *An older file
        // learns them once*). Only the ChatGPT backend's has anything to say.
        use crate::llm::reasoning::LevelDescriptions;
        let bodies = [
            // OpenRouter's `reasoning` object, as its live listing sends it.
            r#"{"data":[{"id":"m","reasoning":{"mandatory":false,"default_enabled":false,
                "supported_efforts":["high","medium","low","none"],"default_effort":"medium"}}]}"#
                .to_string(),
            // OpenRouter's `supported_parameters`, with no object.
            r#"{"data":[{"id":"m","supported_parameters":["reasoning","tools"]}]}"#.to_string(),
            // GitHub Copilot's exact ladder, and its budgeted reasoner.
            r#"{"data":[{"id":"m","capabilities":{"type":"chat",
                "supports":{"reasoning_effort":["low","high"]}}}]}"#
                .to_string(),
            r#"{"data":[{"id":"m","capabilities":{"type":"chat",
                "supports":{"max_thinking_budget":32000}}}]}"#
                .to_string(),
            // Anthropic's `{supported}` leaves.
            anthropic_record(
                r#""image_input":{"supported":true},"thinking":{"supported":true},
                   "effort":{"supported":true,"low":{"supported":true},"high":{"supported":true}}"#,
            ),
            // xAI's `capabilities.reasoning_effort`.
            r#"{"data":[{"id":"m","capabilities":{"reasoning_effort":["low","high"],
                "default_reasoning_effort":"high"}}]}"#
                .to_string(),
            // A gateway's flat `effort_tiers`.
            gateway_record(
                r#""thinking":true,"effort_tiers":["low","medium","high"]"#,
                "",
            ),
            // Venice's capability booleans.
            r#"{"data":[{"id":"m","model_spec":{"capabilities":{"supportsReasoning":true,
                "supportsReasoningEffort":true}}}]}"#
                .to_string(),
        ];
        for body in bodies {
            let models = parse_models(&body, "p").expect("a listing");
            let support = models[0]
                .reasoning
                .clone()
                .unwrap_or_else(|| panic!("a reasoner: {body}"));
            assert_eq!(
                support.descriptions,
                Some(LevelDescriptions::NONE),
                "read, and described nothing: {body}"
            );
        }
    }

    #[test]
    fn a_chatgpt_reasoning_ladder_of_bare_strings_reads_the_same() {
        let models = chatgpt_catalog(r#"{"slug":"m","supported_reasoning_levels":["high","low"]}"#);
        let support = models[0].reasoning.clone().unwrap();
        // Canonically re-ordered, like every other provider's unordered list.
        assert_eq!(
            support.efforts,
            vec![ReasoningEffort::Low, ReasoningEffort::High]
        );
    }

    #[test]
    fn a_chatgpt_records_service_tiers_are_the_fast_mode_catalog() {
        // Codex's fast mode: a record listing a `priority` tier can be asked
        // for priority processing (docs/llm/fast-mode.md). Every tier rides the
        // entry in the record's order, description included — the cost
        // statement the /fast toast repeats.
        let models = chatgpt_catalog(
            r#"{"slug":"gpt-5.6-sol","service_tiers":[
                {"id":"priority","name":"Fast","description":"1.5x speed, increased usage"},
                {"id":"ultrafast","name":"Ultrafast","description":"The fastest available responses."}],
                "additional_speed_tiers":["fast"]}"#,
        );
        assert_eq!(
            models[0].service_tiers,
            vec![
                ServiceTier::new("priority", "Fast", "1.5x speed, increased usage"),
                ServiceTier::new("ultrafast", "Ultrafast", "The fastest available responses."),
            ]
        );
    }

    #[test]
    fn the_legacy_speed_tier_marker_still_reads_as_the_fast_tier() {
        // Older records name fast mode only as `additional_speed_tiers:
        // ["fast"]` (codex's SPEED_TIER_FAST, which its parse still honours):
        // that alone is the fast tier, with no description to show.
        let models = chatgpt_catalog(r#"{"slug":"gpt-5.4","additional_speed_tiers":["fast"]}"#);
        assert_eq!(models[0].service_tiers, vec![ServiceTier::fast()]);
        let other = chatgpt_catalog(r#"{"slug":"m","additional_speed_tiers":["turbo"]}"#);
        assert!(other[0].service_tiers.is_empty());
    }

    #[test]
    fn a_tier_record_without_an_id_is_skipped_and_a_nameless_one_takes_its_id() {
        let models = chatgpt_catalog(
            r#"{"slug":"m","service_tiers":[{"name":"Broken"},{"id":"priority"}]}"#,
        );
        assert_eq!(
            models[0].service_tiers,
            vec![ServiceTier::new("priority", "priority", "")]
        );
    }

    #[test]
    fn a_record_that_lists_no_tier_offers_none() {
        // Every other provider's list (and the platform's own) says nothing
        // about tiers — no fast mode there, and no field to misread.
        let models = parse_models(r#"{"data":[{"id":"gpt-4o"}]}"#, "openai").unwrap();
        assert!(models[0].service_tiers.is_empty());
    }

    #[test]
    fn a_chatgpt_record_marked_invisible_is_not_offered() {
        // `hide` only means "not a headline model" — still selectable. Only
        // `none` is withheld.
        assert!(chatgpt_catalog(r#"{"slug":"m","visibility":"none"}"#).is_empty());
        assert_eq!(
            chatgpt_catalog(r#"{"slug":"m","visibility":"hide"}"#).len(),
            1
        );
        assert_eq!(
            chatgpt_catalog(r#"{"slug":"m","visibility":"list"}"#).len(),
            1
        );
    }

    #[test]
    fn the_chatgpt_models_url_sends_a_client_version_past_the_catalog_gate() {
        // The reported bug: this query is not decoration. Every record the
        // backend holds carries a `minimal_client_version` (0.98.0 … 0.144.0
        // when measured), and it serves only the records at or below what the
        // caller claims — so the crate's own `0.1.0` came back
        // `{"models":[]}` with an HTTP 200 and no hint why. It must be the
        // Codex client version this client presents as, never
        // `CARGO_PKG_VERSION`, which means nothing to OpenAI.
        let mut cfg = ModelConfig::fallback();
        cfg.api_model_base = "https://chatgpt.com/backend-api/codex".to_string();
        cfg.auth = super::super::AuthScheme::ChatGptCodex;
        let url = models_endpoint(&cfg);
        assert!(
            url.ends_with(&format!(
                "/models?client_version={}",
                super::super::chatgpt::CLIENT_VERSION
            )),
            "{url}"
        );
        assert!(
            !url.contains(env!("CARGO_PKG_VERSION")),
            "the crate version is not a Codex client version: {url}"
        );
    }

    #[test]
    fn an_empty_chatgpt_catalog_is_an_error_rather_than_a_silent_blank_picker() {
        // A signed-in account that lists nothing is a *failure* — a plan with
        // no access, or a gate raised past the version we send — and the
        // picker showing an empty provider says none of that. Every other
        // provider's empty list stays an ordinary empty list.
        let chatgpt = super::super::AuthScheme::ChatGptCodex;
        let err = catalog_or_error(Vec::new(), chatgpt).expect_err("empty is an error here");
        let shown = err.to_string();
        assert!(shown.contains("no models"), "{shown}");
        assert!(shown.contains("plan"), "names the likeliest cause: {shown}");
        // A non-empty one passes straight through.
        let one = vec![ModelEntry {
            id: "gpt-5.5".to_string(),
            provider: "chatgpt_codex".to_string(),
            display_name: "GPT-5.5".to_string(),
            reasoning: None,
            vision: None,
            context: None,
            service_tiers: Vec::new(),
        }];
        assert_eq!(catalog_or_error(one.clone(), chatgpt).unwrap(), one);
        // And an ordinary provider's empty list is not an error at all.
        assert!(
            catalog_or_error(Vec::new(), super::super::AuthScheme::ApiKey)
                .unwrap()
                .is_empty()
        );
        // An xAI sign-in's silence names the subscription.
        let shown = catalog_or_error(Vec::new(), super::super::AuthScheme::XaiGrok)
            .expect_err("empty is an error here")
            .to_string();
        assert!(shown.contains("no models"), "{shown}");
        assert!(shown.contains("SuperGrok"), "{shown}");
    }

    #[test]
    fn the_chatgpt_models_url_carries_the_client_version_it_requires() {
        // Without it the listing is refused rather than defaulted.
        let mut cfg = ModelConfig::fallback();
        cfg.api_model_base = "https://chatgpt.com/backend-api/codex".to_string();
        cfg.auth = super::super::AuthScheme::ChatGptCodex;
        let url = models_endpoint(&cfg);
        assert!(url.starts_with("https://chatgpt.com/backend-api/codex/models?client_version="));
        // Every other provider's URL is untouched.
        cfg.auth = super::super::AuthScheme::ApiKey;
        assert_eq!(
            models_endpoint(&cfg),
            "https://chatgpt.com/backend-api/codex/models"
        );
    }

    // --- GitHub Copilot's own record shape (docs/providers/copilot.md) ---

    /// One real `GET https://api.githubcopilot.com/models` record, trimmed to
    /// the keys this parse reads — the shape three independent captures agree
    /// on.
    fn copilot_body(extra_supports: &str, extra_top: &str) -> String {
        format!(
            r#"{{"data":[{{"id":"claude-sonnet-4.6","name":"Claude Sonnet 4.6",
              "vendor":"Anthropic","model_picker_enabled":true{extra_top},
              "capabilities":{{"family":"claude-sonnet-4.6","type":"chat",
                "tokenizer":"o200k_base",
                "limits":{{"max_context_window_tokens":1000000,
                  "max_prompt_tokens":936000,"max_output_tokens":64000,
                  "vision":{{"max_prompt_images":5}}}},
                "supports":{{"streaming":true,"tool_calls":true{extra_supports}}}}}}}]}}"#
        )
    }

    #[test]
    fn a_copilot_record_reports_its_prompt_budget_as_the_context_window() {
        // Copilot caps the *prompt* well below the nominal window (gpt-4o:
        // 128000 vs 63997), and the prompt cap is what the footer gauge and
        // auto-compaction must respect — a gauge against the window would let
        // a turn sail past the limit the API actually enforces.
        let models = parse_models(&copilot_body("", ""), "github_copilot").unwrap();
        assert_eq!(models[0].context, Some(936_000));
        assert_eq!(models[0].display_name, "Claude Sonnet 4.6");
    }

    #[test]
    fn a_copilot_record_without_a_prompt_cap_falls_back_to_the_window() {
        let body = r#"{"data":[{"id":"m","capabilities":{"type":"chat",
            "limits":{"max_context_window_tokens":128000}}}]}"#;
        assert_eq!(
            parse_models(body, "github_copilot").unwrap()[0].context,
            Some(128_000)
        );
    }

    #[test]
    fn copilot_vision_is_read_off_the_supports_object() {
        // Copilot never sends `false` — an unsupported capability is simply
        // absent — so absence must read as "no", not "unknown".
        let seeing = parse_models(&copilot_body(r#","vision":true"#, ""), "p").unwrap();
        assert_eq!(seeing[0].vision, Some(true));
        let blind = parse_models(&copilot_body("", ""), "p").unwrap();
        assert_eq!(blind[0].vision, Some(false));
    }

    #[test]
    fn a_copilot_effort_array_is_the_thinking_ladder_itself() {
        // Unlike every other provider, Copilot publishes the exact levels the
        // model accepts — so Ctrl+T cycles what the API will take rather than
        // a hardcoded guess, and a level outside the list is never sent.
        let body = copilot_body(
            r#","reasoning_effort":["minimal","low","medium","high"]"#,
            "",
        );
        let support = parse_models(&body, "p").unwrap()[0]
            .reasoning
            .clone()
            .expect("a reasoning model");
        assert_eq!(
            support.efforts,
            vec![
                ReasoningEffort::Minimal,
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High
            ]
        );
        assert!(support.can_disable, "reasoning is opt-in on Copilot");
    }

    #[test]
    fn a_copilot_effort_array_is_ordered_canonically() {
        let body = copilot_body(r#","reasoning_effort":["high","none","low"]"#, "");
        let support = parse_models(&body, "p").unwrap()[0]
            .reasoning
            .clone()
            .unwrap();
        assert_eq!(
            support.efforts,
            vec![ReasoningEffort::Low, ReasoningEffort::High],
            "sorted, and the `none` rung is the off switch rather than a level"
        );
    }

    #[test]
    fn a_copilot_thinking_budget_marks_an_on_off_reasoner() {
        // The Anthropic-shaped models advertise a budget instead of a ladder;
        // they still reason, so Ctrl+T must offer On.
        let budget = copilot_body(r#","max_thinking_budget":32000"#, "");
        let support = parse_models(&budget, "p").unwrap()[0]
            .reasoning
            .clone()
            .unwrap();
        assert!(support.efforts.is_empty(), "no ladder — on/off only");
        let adaptive = copilot_body(r#","adaptive_thinking":true"#, "");
        assert!(parse_models(&adaptive, "p").unwrap()[0].reasoning.is_some());
    }

    #[test]
    fn a_copilot_record_with_no_reasoning_at_all_reports_none() {
        assert!(
            parse_models(&copilot_body("", ""), "p").unwrap()[0]
                .reasoning
                .is_none()
        );
    }

    #[test]
    fn copilot_lists_only_what_this_client_can_actually_call() {
        // The list mixes in embeddings and — the trap — reasoning models
        // served *only* from `/responses`. Offering one puts a model in the
        // picker that 400s every turn.
        let body = r#"{"data":[
            {"id":"chat-ok","capabilities":{"type":"chat"},
             "supported_endpoints":["/chat/completions","/v1/messages"]},
            {"id":"responses-only","capabilities":{"type":"chat"},
             "supported_endpoints":["/responses","ws:/responses"]},
            {"id":"embeddings","capabilities":{"type":"embeddings"}},
            {"id":"legacy-chat","capabilities":{"type":"chat"}}
        ]}"#;
        let ids: Vec<String> = parse_models(body, "github_copilot")
            .unwrap()
            .into_iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(
            ids,
            vec!["chat-ok".to_string(), "legacy-chat".to_string()],
            "an absent endpoint list means chat completions, as the legacy models send"
        );
    }

    #[test]
    fn an_ordinary_providers_records_are_untouched_by_the_copilot_filter() {
        // The filter keys off Copilot's own `capabilities` object, so an
        // OpenAI-style bare list — which has neither a type nor an endpoint
        // list — must still list in full.
        let body = r#"{"data":[{"id":"gpt-4o-mini"},{"id":"o3"}]}"#;
        assert_eq!(parse_models(body, "openai").unwrap().len(), 2);
    }

    #[test]
    fn entry_of_reads_one_record_and_skips_an_unusable_one() {
        // The per-record conversion: one record's parsed tree in, one
        // ModelEntry out — `parse_models` materializes records one at a time
        // through this, so the whole-list `Value` tree (megabytes of small
        // heap blocks for a real aggregator body) never exists at once.
        let record: serde_json::Value =
            serde_json::from_str(r#"{"id":"m","name":"M","context_length":8192}"#).unwrap();
        let entry = entry_of(&record, "p").expect("a usable record");
        assert_eq!(entry.id, "m");
        assert_eq!(entry.display_name, "M");
        assert_eq!(entry.provider, "p");
        assert_eq!(entry.context, Some(8192));
        // The per-record skip: a non-object / id-less record is None, never
        // an error (the list must survive one malformed aggregator row).
        assert!(entry_of(&serde_json::Value::from(42), "p").is_none());
        assert!(entry_of(&serde_json::json!({"name": "no id"}), "p").is_none());
    }

    #[test]
    fn envelope_keys_around_data_are_ignored() {
        // OpenAI sends `{"object":"list","data":[…]}` — keys before *and*
        // after `data` must be skipped, whatever the parse's internal shape.
        let body = r#"{"object":"list","data":[{"id":"m"}],"has_more":false}"#;
        let models = parse_models(body, "p").unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "m");
    }

    #[test]
    fn parses_ids_and_names() {
        let body = r#"{"data":[
            {"id":"anthropic/claude-3.5-haiku","name":"Anthropic: Claude 3.5 Haiku"},
            {"id":"moonshotai/kimi-k2.6","name":"MoonshotAI: Kimi K2.6"}
        ]}"#;
        let models = parse_models(body, "openrouter").unwrap();
        assert_eq!(models.len(), 2);
        // Sorted by id: anthropic before moonshotai.
        assert_eq!(models[0].id, "anthropic/claude-3.5-haiku");
        assert_eq!(models[0].display_name, "Anthropic: Claude 3.5 Haiku");
        assert_eq!(models[0].provider, "openrouter");
        assert_eq!(models[1].id, "moonshotai/kimi-k2.6");
    }

    #[test]
    fn missing_name_falls_back_to_id() {
        let body = r#"{"data":[{"id":"gpt-4o-mini"}]}"#;
        let models = parse_models(body, "openai").unwrap();
        assert_eq!(models[0].display_name, "gpt-4o-mini");
    }

    #[test]
    fn blank_name_falls_back_to_id() {
        let body = r#"{"data":[{"id":"x","name":"   "}]}"#;
        let models = parse_models(body, "p").unwrap();
        assert_eq!(models[0].display_name, "x");
    }

    #[test]
    fn empty_data_is_an_empty_list_not_an_error() {
        let models = parse_models(r#"{"data":[]}"#, "p").unwrap();
        assert!(models.is_empty());
    }

    #[test]
    fn records_without_an_id_are_skipped() {
        let body = r#"{"data":[{"id":""},{"id":"keep"}]}"#;
        let models = parse_models(body, "p").unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "keep");
    }

    #[test]
    fn one_malformed_record_does_not_fail_the_list() {
        // A single aggregator entry with a missing / null / non-string id (or
        // a non-object row) must be skipped — not turn the provider's whole
        // list into a Decode error and mark it unavailable in the picker.
        let body = r#"{"data":[
            {"name":"no id at all"},
            {"id":null},
            {"id":42},
            "not even an object",
            {"id":"keep","name":"Keeper"}
        ]}"#;
        let models = parse_models(body, "p").unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "keep");
        assert_eq!(models[0].display_name, "Keeper");
    }

    #[test]
    fn malformed_body_is_a_decode_error() {
        assert!(parse_models("not json", "p").is_err());
    }

    #[test]
    fn results_are_sorted_alphabetically() {
        let body = r#"{"data":[{"id":"zzz"},{"id":"aaa"},{"id":"mmm"}]}"#;
        let models = parse_models(body, "p").unwrap();
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["aaa", "mmm", "zzz"]);
    }

    use crate::llm::reasoning::ReasoningEffort;

    #[test]
    fn openrouter_reasoning_object_parses_efforts_and_default() {
        // The OpenRouter record shape: a `reasoning` object naming the
        // accepted efforts (arbitrary order) and the model's default.
        let body = r#"{"data":[{
            "id":"anthropic/claude-sonnet-5",
            "supported_parameters":["reasoning","tools"],
            "reasoning":{"mandatory":false,"supported_efforts":["max","xhigh","high","medium","low"],"default_effort":"medium"}
        }]}"#;
        let models = parse_models(body, "openrouter").unwrap();
        let support = models[0].reasoning.as_ref().expect("reasoning-capable");
        assert_eq!(
            support.efforts,
            vec![
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High,
                ReasoningEffort::XHigh,
                ReasoningEffort::Max,
            ],
            "canonically ordered regardless of the wire order"
        );
        assert!(support.can_disable);
        assert_eq!(
            support.default_effort,
            Some(ThinkingMode::Effort(ReasoningEffort::Medium))
        );
    }

    #[test]
    fn openrouter_mandatory_reasoning_cannot_be_disabled() {
        let body = r#"{"data":[{
            "id":"moonshotai/kimi-k3",
            "reasoning":{"mandatory":true,"supported_efforts":["max"]}
        }]}"#;
        let models = parse_models(body, "openrouter").unwrap();
        let support = models[0].reasoning.as_ref().unwrap();
        assert_eq!(support.efforts, vec![ReasoningEffort::Max]);
        assert!(!support.can_disable);
    }

    #[test]
    fn a_none_effort_maps_to_disable_not_a_level() {
        // Some records list "none" among the efforts — that's the off switch,
        // not a ladder rung.
        let body = r#"{"data":[{
            "id":"openai/gpt-5.6",
            "reasoning":{"mandatory":true,"supported_efforts":["high","medium","low","none"]}
        }]}"#;
        let models = parse_models(body, "openrouter").unwrap();
        let support = models[0].reasoning.as_ref().unwrap();
        assert_eq!(
            support.efforts,
            vec![
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High
            ]
        );
        assert!(
            support.can_disable,
            "an offered \"none\" overrides the mandatory flag"
        );
    }

    #[test]
    fn a_reasoning_object_without_efforts_gets_the_default_ladder() {
        // OpenRouter documents a null/absent supported_efforts as "all
        // accepted" — offer the standard trio rather than nothing.
        let body = r#"{"data":[{
            "id":"deepseek/deepseek-v3.2",
            "reasoning":{"mandatory":false,"default_enabled":false}
        }]}"#;
        let models = parse_models(body, "openrouter").unwrap();
        let support = models[0].reasoning.as_ref().unwrap();
        assert_eq!(
            support.efforts,
            vec![
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High
            ]
        );
        assert!(support.can_disable);
        // `default_enabled: false`: the model does not think unless asked,
        // which is where it starts (docs/slash-commands/effort.md *The default*).
        assert_eq!(support.default_effort, Some(ThinkingMode::Off));
    }

    #[test]
    fn an_openrouter_model_that_does_not_think_by_default_starts_off() {
        // `default_enabled: false` is OpenRouter saying the model does not
        // reason unless the request asks (anthropic/claude-opus-4.8's live
        // record); its `default_effort` is only the level it reasons at once
        // asked. So the API's own default is Off.
        let body = r#"{"data":[{
            "id":"anthropic/claude-opus-4.8",
            "reasoning":{"mandatory":false,"default_enabled":false,
                         "supported_efforts":["max","xhigh","high","medium","low","none"],
                         "default_effort":"high"}
        }]}"#;
        let support = parse_models(body, "openrouter").unwrap()[0]
            .reasoning
            .clone()
            .unwrap();
        assert_eq!(support.default_effort, Some(ThinkingMode::Off));
        assert_eq!(support.default_mode(), ThinkingMode::Off);
        // `default_enabled: true` leaves the named effort the default.
        let on = body.replace(r#""default_enabled":false"#, r#""default_enabled":true"#);
        let support = parse_models(&on, "openrouter").unwrap()[0]
            .reasoning
            .clone()
            .unwrap();
        assert_eq!(
            support.default_mode(),
            ThinkingMode::Effort(ReasoningEffort::High)
        );
    }

    #[test]
    fn a_model_that_cannot_stop_thinking_keeps_its_named_effort_as_the_default() {
        // Off is no default for a reasoner that cannot be turned off, so the
        // effort the record names stands rather than being thrown away.
        let body = r#"{"data":[{
            "id":"vendor/always",
            "reasoning":{"mandatory":true,"default_enabled":false,
                         "supported_efforts":["high","medium","low"],"default_effort":"high"}
        }]}"#;
        let support = parse_models(body, "openrouter").unwrap()[0]
            .reasoning
            .clone()
            .unwrap();
        assert!(!support.can_disable);
        assert_eq!(
            support.default_mode(),
            ThinkingMode::Effort(ReasoningEffort::High)
        );
    }

    #[test]
    fn an_openrouter_default_effort_of_none_is_off() {
        // OpenRouter's `default_effort` may be `none` (its documented enum);
        // on a model that can stop thinking that is where it starts.
        let body = r#"{"data":[{
            "id":"vendor/hybrid",
            "reasoning":{"mandatory":false,"supported_efforts":["low","high","none"],"default_effort":"none"}
        }]}"#;
        let support = parse_models(body, "openrouter").unwrap()[0]
            .reasoning
            .clone()
            .unwrap();
        assert_eq!(support.default_mode(), ThinkingMode::Off);
    }

    #[test]
    fn supported_parameters_alone_marks_reasoning_support() {
        // A record with no `reasoning` object but "reasoning" among its
        // supported parameters still gets the default ladder.
        let body = r#"{"data":[
            {"id":"thinker","supported_parameters":["reasoning","max_tokens"]},
            {"id":"plain","supported_parameters":["max_tokens","tools"]}
        ]}"#;
        let models = parse_models(body, "openrouter").unwrap();
        let thinker = models.iter().find(|m| m.id == "thinker").unwrap();
        let support = thinker.reasoning.as_ref().expect("supported");
        assert_eq!(support.efforts.len(), 3);
        assert!(support.can_disable);
        let plain = models.iter().find(|m| m.id == "plain").unwrap();
        assert!(plain.reasoning.is_none());
    }

    #[test]
    fn venice_capabilities_parse_both_reasoning_shapes() {
        // Venice's shape: model_spec.capabilities booleans. With
        // supportsReasoningEffort the standard ladder applies; without it the
        // model is an on/off-only reasoner (efforts empty).
        let body = r#"{"data":[
            {"id":"qwen","model_spec":{"capabilities":{"supportsReasoning":true,"supportsReasoningEffort":true}}},
            {"id":"claude","model_spec":{"capabilities":{"supportsReasoning":true,"supportsReasoningEffort":false}}},
            {"id":"plain","model_spec":{"capabilities":{"supportsReasoning":false,"supportsReasoningEffort":false}}}
        ]}"#;
        let models = parse_models(body, "a0_venice").unwrap();
        let by_id = |id: &str| models.iter().find(|m| m.id == id).unwrap();
        let qwen = by_id("qwen").reasoning.as_ref().expect("effort-capable");
        assert_eq!(
            qwen.efforts,
            vec![
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High
            ]
        );
        assert!(qwen.can_disable);
        let claude = by_id("claude").reasoning.as_ref().expect("on/off-only");
        assert!(claude.efforts.is_empty());
        assert!(claude.can_disable);
        assert!(by_id("plain").reasoning.is_none());
    }

    #[test]
    fn venice_lists_each_models_own_levels_and_default() {
        // Venice's live records name the exact ladder and the level the
        // model starts at — `reasoningEffortOptions` and
        // `defaultReasoningEffort` on every one of its 101 effort-capable
        // models, November 2026, 64 of them a ladder other than low, medium
        // and high (docs/llm/reasoning.md). Its `"none"` is the off switch, not
        // a rung.
        let body = r#"{"data":[
            {"id":"claude-fable-5-2","model_spec":{"capabilities":{"supportsReasoning":true,
                "supportsReasoningEffort":true,"reasoningEffortOptions":["low","medium","high","xhigh","max"],
                "defaultReasoningEffort":"high"}}},
            {"id":"kimi-k3-1-pro","model_spec":{"capabilities":{"supportsReasoning":true,
                "supportsReasoningEffort":true,"reasoningEffortOptions":["none","low","high","max"],
                "defaultReasoningEffort":"max"}}}
        ]}"#;
        let models = parse_models(body, "a0_venice").unwrap();
        let by_id = |id: &str| {
            models
                .iter()
                .find(|m| m.id == id)
                .and_then(|m| m.reasoning.clone())
                .expect("a reasoner")
        };
        let fable = by_id("claude-fable-5-2");
        assert_eq!(
            fable.efforts,
            vec![
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High,
                ReasoningEffort::XHigh,
                ReasoningEffort::Max,
            ]
        );
        assert_eq!(
            fable.default_mode(),
            ThinkingMode::Effort(ReasoningEffort::High)
        );
        let kimi = by_id("kimi-k3-1-pro");
        assert_eq!(
            kimi.efforts,
            vec![
                ReasoningEffort::Low,
                ReasoningEffort::High,
                ReasoningEffort::Max
            ],
            "no medium, which the model does not list"
        );
        // Venice's off switch is `disable_thinking`, sent for Off whatever
        // the list says (docs/llm/reasoning.md *The Venice quirk*).
        assert!(kimi.can_disable);
        assert_eq!(
            kimi.default_mode(),
            ThinkingMode::Effort(ReasoningEffort::Max)
        );
    }

    #[test]
    fn a_venice_list_only_counts_where_the_model_takes_an_effort() {
        // Without `supportsReasoningEffort` the model is an on/off reasoner
        // whatever else the record lists, and an empty list keeps the trio.
        let body = r#"{"data":[
            {"id":"onoff","model_spec":{"capabilities":{"supportsReasoning":true,
                "supportsReasoningEffort":false,"reasoningEffortOptions":["low","high"]}}},
            {"id":"empty","model_spec":{"capabilities":{"supportsReasoning":true,
                "supportsReasoningEffort":true,"reasoningEffortOptions":[]}}}
        ]}"#;
        let models = parse_models(body, "a0_venice").unwrap();
        let by_id = |id: &str| {
            models
                .iter()
                .find(|m| m.id == id)
                .and_then(|m| m.reasoning.clone())
                .unwrap()
        };
        let onoff = by_id("onoff");
        assert!(onoff.efforts.is_empty());
        assert_eq!(onoff.default_mode(), ThinkingMode::On);
        assert_eq!(by_id("empty").efforts, DEFAULT_EFFORTS.to_vec());
    }

    #[test]
    fn unknown_effort_labels_are_skipped_not_fatal() {
        let body = r#"{"data":[{
            "id":"x",
            "reasoning":{"supported_efforts":["medium","turbo-think","high"]}
        }]}"#;
        let models = parse_models(body, "p").unwrap();
        let support = models[0].reasoning.as_ref().unwrap();
        assert_eq!(
            support.efforts,
            vec![ReasoningEffort::Medium, ReasoningEffort::High]
        );
    }

    #[test]
    fn a_record_without_reasoning_hints_has_no_support() {
        let body = r#"{"data":[{"id":"gpt-4o-mini"}]}"#;
        let models = parse_models(body, "openai").unwrap();
        assert!(models[0].reasoning.is_none());
    }

    // ===== vision (image-input) support =====

    #[test]
    fn openrouter_input_modalities_mark_vision_support() {
        // The live OpenRouter shape: every record carries
        // architecture.input_modalities; "image" in it means the model can
        // see attachments, its absence means the provider 404s an image part
        // ("No endpoints found that support image input").
        let body = r#"{"data":[
            {"id":"openai/gpt-4o-mini","architecture":{"modality":"text+image+file->text","input_modalities":["text","image","file"],"output_modalities":["text"]}},
            {"id":"openai/gpt-oss-120b","architecture":{"modality":"text->text","input_modalities":["text"],"output_modalities":["text"]}}
        ]}"#;
        let models = parse_models(body, "openrouter").unwrap();
        let by_id = |id: &str| models.iter().find(|m| m.id == id).unwrap();
        assert_eq!(by_id("openai/gpt-4o-mini").vision, Some(true));
        assert_eq!(by_id("openai/gpt-oss-120b").vision, Some(false));
    }

    #[test]
    fn the_modality_string_alone_marks_vision_by_its_input_side() {
        // An older/other aggregator record with only the combined string: the
        // input side ("text+image") decides — an image *output* (a generator,
        // "text->image") must not read as image input.
        let body = r#"{"data":[
            {"id":"sees","architecture":{"modality":"text+image->text"}},
            {"id":"blind","architecture":{"modality":"text->text"}},
            {"id":"paints","architecture":{"modality":"text->image"}}
        ]}"#;
        let models = parse_models(body, "p").unwrap();
        let by_id = |id: &str| models.iter().find(|m| m.id == id).unwrap();
        assert_eq!(by_id("sees").vision, Some(true));
        assert_eq!(by_id("blind").vision, Some(false));
        assert_eq!(by_id("paints").vision, Some(false));
    }

    #[test]
    fn venice_supports_vision_capability_parses() {
        // The live Venice shape: model_spec.capabilities.supportsVision,
        // beside the supportsReasoning flag already sniffed.
        let body = r#"{"data":[
            {"id":"claude-fable-5","model_spec":{"capabilities":{"supportsVision":true,"supportsReasoning":true}}},
            {"id":"zai-org-glm-5","model_spec":{"capabilities":{"supportsVision":false,"supportsReasoning":false}}}
        ]}"#;
        let models = parse_models(body, "a0_venice").unwrap();
        let by_id = |id: &str| models.iter().find(|m| m.id == id).unwrap();
        assert_eq!(by_id("claude-fable-5").vision, Some(true));
        assert_eq!(by_id("zai-org-glm-5").vision, Some(false));
    }

    #[test]
    fn a_record_without_modality_hints_has_unknown_vision() {
        // A bare OpenAI-style list says nothing either way — unknown, so the
        // backend keeps attaching optimistically (today's behavior).
        let body = r#"{"data":[{"id":"gpt-4o-mini"}]}"#;
        let models = parse_models(body, "openai").unwrap();
        assert_eq!(models[0].vision, None);
    }

    #[test]
    fn models_endpoint_appends_models() {
        let mut cfg = ModelConfig::fallback();
        cfg.api_model_base = "https://openrouter.ai/api/v1".to_string();
        assert_eq!(models_endpoint(&cfg), "https://openrouter.ai/api/v1/models");
    }

    #[test]
    fn models_endpoint_trims_trailing_slash() {
        let mut cfg = ModelConfig::fallback();
        cfg.api_model_base = "https://x/v1/".to_string();
        assert_eq!(models_endpoint(&cfg), "https://x/v1/models");
    }

    // --- ClinePass's catalog (docs/providers/cline.md) ---

    /// Three records as Cline's `/api/v1/ai/cline/models` sends them (the
    /// fields read, and a few beside them): a reasoner that reads images, a
    /// text-only reasoner whose parameters name `reasoning` but not
    /// `reasoning_effort`, and a model with no reasoning at all.
    const CLINE_CATALOG: &str = r#"{"data":[
      {"id":"z-ai/glm-5.3-flash","name":"Z.ai: GLM 5.3 Flash","context_length":1048576,
       "architecture":{"input_modalities":["text","image","video"],"output_modalities":["text"]},
       "top_provider":{"context_length":1048576,"max_completion_tokens":943718,"is_moderated":false},
       "supported_parameters":["include_reasoning","max_tokens","reasoning","reasoning_effort","temperature","tool_choice","tools"]},
      {"id":"xiaomi/mimo-v2.5-pro","name":"Xiaomi: MiMo-V2.5-Pro","context_length":1050000,
       "architecture":{"input_modalities":["text"],"output_modalities":["text"]},
       "top_provider":{"context_length":1048576,"max_completion_tokens":131072,"is_moderated":false},
       "supported_parameters":["include_reasoning","max_tokens","reasoning","temperature","tool_choice","tools"]},
      {"id":"scaledown/summarize","name":"ScaleDown: Summarize","context_length":1000000,
       "architecture":{"input_modalities":["text","image","file"],"output_modalities":["text"]},
       "top_provider":{"context_length":1000000,"max_completion_tokens":4000,"is_moderated":false},
       "supported_parameters":["max_tokens"]}]}"#;

    /// A ClinePass row as the published list names it.
    fn plan(id: &str) -> crate::llm::cline::PlanModel {
        crate::llm::cline::PlanModel {
            id: id.to_string(),
            name: id.to_string(),
        }
    }

    fn clinepass_config() -> ModelConfig {
        let mut cfg = ModelConfig::fallback();
        cfg.provider_id = "cline_pass".to_string();
        cfg.auth = crate::llm::AuthScheme::ClineAccount;
        cfg
    }

    #[test]
    fn cline_s_catalog_names_each_model_s_window_images_and_thinking_ladder() {
        // The key row lists this catalog rather than the chat base's
        // `/models`, which names ids and nothing else (docs/providers/cline.md).
        let models = parse_models(CLINE_CATALOG, "cline").unwrap();
        let glm = models
            .iter()
            .find(|m| m.id == "z-ai/glm-5.3-flash")
            .unwrap();
        assert_eq!(glm.display_name, "Z.ai: GLM 5.3 Flash");
        assert_eq!(glm.context, Some(1_048_576));
        assert_eq!(glm.vision, Some(true));
        let ladder = glm.reasoning.as_ref().expect("a reasoner");
        assert_eq!(
            ladder.efforts,
            [
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High
            ]
        );
        assert!(
            ladder.can_disable,
            "Off is offered — the live API honours it"
        );
        let mimo = models
            .iter()
            .find(|m| m.id == "xiaomi/mimo-v2.5-pro")
            .unwrap();
        assert_eq!(mimo.context, Some(1_050_000));
        assert_eq!(mimo.vision, Some(false));
        assert!(
            mimo.reasoning.is_some(),
            "`reasoning` alone marks a reasoner"
        );
        let plain = models
            .iter()
            .find(|m| m.id == "scaledown/summarize")
            .unwrap();
        assert_eq!(plain.reasoning, None);
    }

    #[test]
    fn a_clinepass_model_borrows_its_facts_from_cline_s_catalog_by_bare_name() {
        // The published list names each plan model and nothing about it;
        // Cline's own client finds its facts in the catalog under the same
        // name without the lab — `cline-pass/glm-5.3-flash` is
        // `z-ai/glm-5.3-flash` — and so does this.
        let catalog = parse_models(CLINE_CATALOG, "cline_pass").unwrap();
        let live = vec![
            plan("cline-pass/glm-5.3-flash"),
            plan("cline-pass/mimo-v2.5-pro"),
            plan("cline-pass/qwen3.8-max"),
        ];
        let entries = clinepass_entries(&clinepass_config(), live, &catalog).unwrap();
        let glm = &entries[0];
        assert_eq!(glm.id, "cline-pass/glm-5.3-flash");
        assert_eq!(glm.provider, "cline_pass");
        assert_eq!(glm.display_name, "Z.ai: GLM 5.3 Flash");
        assert_eq!(glm.context, Some(1_048_576));
        assert_eq!(glm.vision, Some(true));
        assert!(glm.reasoning.is_some());
        let mimo = &entries[1];
        assert_eq!(mimo.context, Some(1_050_000));
        assert_eq!(mimo.vision, Some(false));
        // A plan model the catalog doesn't name gets what Cline's own client
        // assumes for one: a 128K window, reasoning, and no image input.
        let qwen = &entries[2];
        assert_eq!(qwen.id, "cline-pass/qwen3.8-max");
        assert_eq!(qwen.display_name, "cline-pass/qwen3.8-max");
        assert_eq!(qwen.context, Some(CLINEPASS_DEFAULT_CONTEXT));
        assert_eq!(qwen.vision, Some(false));
        // …a ladder that is assumed, and so describes nothing — which is
        // still an answer, not the "not known yet" the startup probe would
        // keep asking about (docs/slash-commands/effort.md).
        assert_eq!(
            qwen.reasoning.as_ref().and_then(|r| r.descriptions.clone()),
            Some(LevelDescriptions::NONE)
        );
    }

    #[test]
    fn a_bare_name_two_labs_share_lends_nothing() {
        // No two labs share a bare name in the catalog today; if two ever do,
        // the plan's model is not guessed at.
        let catalog = parse_models(
            r#"{"data":[{"id":"a/twin","context_length":1000},
                        {"id":"b/twin","context_length":2000}]}"#,
            "cline_pass",
        )
        .unwrap();
        let entries =
            clinepass_entries(&clinepass_config(), vec![plan("cline-pass/twin")], &catalog)
                .unwrap();
        assert_eq!(entries[0].context, Some(CLINEPASS_DEFAULT_CONTEXT));
    }

    #[test]
    fn an_empty_published_clinepass_list_is_the_provider_s_failure() {
        // A list naming nothing says nothing about the plan, and a picker
        // that silently shows ClinePass with no rows reads as though the
        // fetch never happened — the ChatGPT listing's rule
        // (`catalog_or_error`).
        let error = clinepass_entries(&clinepass_config(), Vec::new(), &[])
            .unwrap_err()
            .to_string();
        assert!(error.contains("named no models"), "{error}");
    }

    #[test]
    fn clinepass_s_published_list_is_its_catalog() {
        // A model Cline adds is in the picker the day it is listed, under the
        // name the list gives it, in the list's own order.
        let live = vec![
            crate::llm::cline::PlanModel {
                id: "cline-pass/mimo-v2.6-pro".to_string(),
                name: "MiMo V2.6 Pro".to_string(),
            },
            plan("cline-pass/glm-5.3-flash"),
        ];
        let entries = clinepass_entries(&clinepass_config(), live, &[]).unwrap();
        let ids: Vec<&str> = entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ids,
            ["cline-pass/mimo-v2.6-pro", "cline-pass/glm-5.3-flash"]
        );
        assert_eq!(entries[0].display_name, "MiMo V2.6 Pro");
        assert!(entries.iter().all(|e| e.provider == "cline_pass"));
        // No catalog to borrow from: Cline's own defaults stand in for every
        // row, and no row is lost for it.
        assert!(
            entries
                .iter()
                .all(|e| e.context == Some(CLINEPASS_DEFAULT_CONTEXT) && e.vision == Some(false))
        );
    }

    // --- lenient fields: one odd field must not cost the whole record ---
    //
    // The parse reads a handful of fields out of records it otherwise ignores,
    // and aggregators are loose about types. A record whose `name`,
    // `context_length` or capability block arrives in an unexpected shape
    // still names a real, selectable model, so it stays in the list with that
    // one field unread — it is never dropped, and it never fails the body.

    #[test]
    fn a_non_string_name_falls_back_to_the_id() {
        let models = parse_models(r#"{"data":[{"id":"m","name":42}]}"#, "p").unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].display_name, "m");
    }

    #[test]
    fn a_non_numeric_context_length_reads_as_unknown() {
        let body = r#"{"data":[{"id":"m","context_length":"262144"}]}"#;
        let models = parse_models(body, "p").unwrap();
        assert_eq!(models.len(), 1, "the model is still listed");
        assert_eq!(models[0].context, None);
    }

    #[test]
    fn a_misshapen_capability_block_reads_as_no_capability() {
        // `reasoning` as a string, `supported_parameters` as a string, and
        // `architecture` as an array — none is the shape the sniffs expect.
        let body = r#"{"data":[
            {"id":"a","reasoning":"high"},
            {"id":"b","supported_parameters":"reasoning"},
            {"id":"c","architecture":[]},
            {"id":"d","model_spec":"none"}
        ]}"#;
        let models = parse_models(body, "p").unwrap();
        assert_eq!(models.len(), 4, "every record is still listed");
        assert!(models.iter().all(|m| m.reasoning.is_none()));
        assert!(models.iter().all(|m| m.vision.is_none()));
    }

    #[test]
    fn a_misshapen_reasoning_field_reads_as_a_default_reasoner() {
        // The object is there, so the model reasons; its inner fields are junk,
        // so the ladder falls back to the default rungs rather than vanishing.
        let body = r#"{"data":[{"id":"m","reasoning":{"mandatory":"no","supported_efforts":"low","default_effort":7}}]}"#;
        let models = parse_models(body, "p").unwrap();
        let support = models[0].reasoning.as_ref().expect("reasoning-capable");
        assert_eq!(support.efforts, DEFAULT_EFFORTS.to_vec());
        assert!(support.can_disable);
        assert_eq!(support.default_effort, None);
    }

    // --- LM Studio's native listing (docs/providers/local-models.md) ---

    /// LM Studio's `GET /api/v1/models` in the shape its docs show: a
    /// language model loaded at 4096 tokens, and the embedding model every
    /// install ships with.
    const LMSTUDIO_MODELS: &str = r#"{"models":[
      {"type":"llm","publisher":"qwen","key":"qwen/qwen3-8b","display_name":"Qwen3 8B",
       "architecture":"qwen3","quantization":{"name":"Q4_K_M","bits_per_weight":4},
       "size_bytes":5027783488,"params_string":"8B",
       "loaded_instances":[{"id":"qwen/qwen3-8b","config":{"context_length":4096,"eval_batch_size":512}}],
       "max_context_length":131072,"format":"gguf",
       "capabilities":{"vision":false,"trained_for_tool_use":true,
         "reasoning":{"allowed_options":["off","on"],"default":"on"}},
       "description":null},
      {"type":"embedding","publisher":"nomic-ai","key":"text-embedding-nomic-embed-text-v1.5",
       "display_name":"Nomic Embed Text v1.5","quantization":{"name":"Q4_K_M","bits_per_weight":4},
       "size_bytes":84106624,"params_string":null,"loaded_instances":[],
       "max_context_length":2048,"format":"gguf"}]}"#;

    #[test]
    fn an_lm_studio_listing_offers_its_language_models_by_key() {
        // LM Studio names a model by its `key` — there is no `id` — and lists
        // embedding models beside the ones that chat; picking one of those
        // would fail every turn.
        let models = parse_models(LMSTUDIO_MODELS, "lmstudio").unwrap();
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["qwen/qwen3-8b"]);
        assert_eq!(models[0].display_name, "Qwen3 8B");
        assert_eq!(models[0].vision, Some(false));
    }

    #[test]
    fn a_loaded_lm_studio_model_reports_the_window_it_was_loaded_with() {
        // LM Studio serves a model at the context length it was loaded with,
        // not the most it could hold — and 4096 is a common load setting. The
        // gauge reads what the server holds.
        let models = parse_models(LMSTUDIO_MODELS, "lmstudio").unwrap();
        assert_eq!(models[0].context, Some(4096));
    }

    #[test]
    fn an_unloaded_lm_studio_models_window_is_unknown() {
        // The first request loads it at its saved setting — commonly 4096 —
        // which the listing does not report. Its `max_context_length` is what
        // it could take, not what the server will hold, and a gauge claiming
        // that would never warn before the server refuses.
        let body = LMSTUDIO_MODELS.replace(
            r#"[{"id":"qwen/qwen3-8b","config":{"context_length":4096,"eval_batch_size":512}}]"#,
            "[]",
        );
        let models = parse_models(&body, "lmstudio").unwrap();
        assert_eq!(models[0].context, None);
    }

    #[test]
    fn a_model_loaded_twice_reports_the_smaller_window() {
        // A request may land on either instance, so only the smaller window
        // is one the server always holds.
        let body = LMSTUDIO_MODELS.replace(
            r#"[{"id":"qwen/qwen3-8b","config":{"context_length":4096,"eval_batch_size":512}}]"#,
            r#"[{"id":"qwen/qwen3-8b","config":{"context_length":32768}},
                {"id":"qwen/qwen3-8b:2","config":{"context_length":8192}}]"#,
        );
        let models = parse_models(&body, "lmstudio").unwrap();
        assert_eq!(models[0].context, Some(8192));
    }

    #[test]
    fn an_lm_studio_record_says_whether_the_model_sees() {
        let body = LMSTUDIO_MODELS.replace(r#""vision":false"#, r#""vision":true"#);
        let models = parse_models(&body, "lmstudio").unwrap();
        assert_eq!(models[0].vision, Some(true));
    }

    #[test]
    fn an_lm_studio_model_offers_no_thinking_mode_of_ours() {
        // LM Studio names its own reasoning switch, which the chat wire's
        // `reasoning` parameter does not drive — so Ctrl+T offers nothing
        // rather than a mode the server would ignore (docs/providers/local-models.md).
        let models = parse_models(LMSTUDIO_MODELS, "lmstudio").unwrap();
        assert_eq!(models[0].reasoning, None);
    }

    /// A loopback server answering each request by its path through
    /// `answer` (a status line and a body), and logging the paths asked for.
    fn serve(
        answer: fn(&str) -> (&'static str, &'static str),
    ) -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = std::sync::Arc::clone(&seen);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream);
                let mut request = String::new();
                if reader.read_line(&mut request).is_err() {
                    continue;
                }
                loop {
                    let mut header = String::new();
                    match reader.read_line(&mut header) {
                        Ok(n) if n > 0 && header != "\r\n" => {}
                        _ => break,
                    }
                }
                let path = request.split_whitespace().nth(1).unwrap_or("").to_string();
                log.lock().unwrap().push(path.clone());
                let (status, body) = answer(&path);
                let mut stream = reader.into_inner();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\n\
                     content-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        (port, seen)
    }

    #[test]
    fn the_wire_says_which_listed_models_have_fast_mode() {
        // A Messages listing says nothing of speed, Anthropic's own record no
        // more than a proxy's bare id, so the app's table speaks for both
        // (docs/llm/fast-mode.md *Detection*). The same record passed on by a
        // gateway of another wire offers none: nothing there takes a `speed`.
        let (port, _) = serve(|_| {
            (
                "200 OK",
                r#"{"data":[
                    {"id":"claude-opus-5-5","max_input_tokens":1000000,
                     "capabilities":{"image_input":{"supported":true}}},
                    {"id":"claude-fable-5-2"},
                    {"id":"claude-opus-5-6"}]}"#,
            )
        });
        let fast_over = |wire| {
            let mut cfg = ModelConfig::fallback();
            cfg.api_base = format!("http://127.0.0.1:{port}/v1");
            cfg.api_model_base = cfg.api_base.clone();
            cfg.wire_api = wire;
            let models = fetch_models(&cfg, &CancelToken::new()).expect("listed");
            assert_eq!(models.len(), 3);
            let fast = models.into_iter().filter(|m| !m.service_tiers.is_empty());
            fast.map(|m| m.id).collect::<Vec<_>>()
        };
        assert_eq!(
            fast_over(crate::llm::WireApi::Anthropic),
            ["claude-fable-5-2", "claude-opus-5-5"]
        );
        assert_eq!(fast_over(crate::llm::WireApi::Chat), Vec::<String>::new());
    }

    #[test]
    fn a_body_with_no_models_list_is_not_an_empty_listing() {
        // LM Studio answers a path it does not serve with 200 and an error
        // object: a server that said nothing about its models, which read as
        // one with none — a `/login` test that passed and a `/model` with no
        // rows (docs/providers/local-models.md).
        let err = parse_models(
            r#"{"error":"Unexpected endpoint or method. (GET /api/v1/models)"}"#,
            "lmstudio",
        )
        .unwrap_err();
        assert!(
            matches!(&err, LlmError::Decode(m) if m.contains("Unexpected endpoint")),
            "{err:?}"
        );
        // An empty list is still a list.
        assert!(parse_models(r#"{"data":[]}"#, "x").unwrap().is_empty());
        assert!(parse_models(r#"{"models":[]}"#, "x").unwrap().is_empty());
        assert!(parse_models("[]", "x").unwrap().is_empty());
    }

    #[test]
    fn an_lm_studio_without_its_native_listing_is_listed_from_the_chat_base() {
        // LM Studio before 0.4 has no `/api/v1`, and answers its native
        // listing as it answers every path it does not serve: 200 and an
        // error object. The OpenAI-compatible `/v1/models` stands in.
        let (port, seen) = serve(|path| match path {
            "/v1/models" => (
                "200 OK",
                r#"{"object":"list","data":[{"id":"qwen3-8b","object":"model"}]}"#,
            ),
            _ => (
                "200 OK",
                r#"{"error":"Unexpected endpoint or method. (GET /api/v1/models)"}"#,
            ),
        });
        let mut cfg = ModelConfig::fallback();
        cfg.provider_id = "lmstudio".to_string();
        cfg.auth = crate::llm::AuthScheme::OptionalKey;
        cfg.api_base = format!("http://127.0.0.1:{port}/v1");
        cfg.api_model_base = format!("http://127.0.0.1:{port}/api/v1");
        let models = fetch_models(&cfg, &CancelToken::new()).expect("listed");
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["qwen3-8b"]);
        assert_eq!(*seen.lock().unwrap(), ["/api/v1/models", "/v1/models"]);
    }

    #[test]
    fn a_server_without_its_native_listing_is_listed_from_the_chat_base() {
        // A server with no listing of its own at the model base answers 404
        // there, and the OpenAI-compatible `/models` on the chat base stands
        // in — ids alone, but a picker with models in it.
        let (port, seen) = serve(|path| match path {
            "/v1/models" => (
                "200 OK",
                r#"{"object":"list","data":[{"id":"qwen3-8b","object":"model"}]}"#,
            ),
            _ => (
                "404 Not Found",
                r#"{"error":"Unexpected endpoint or method."}"#,
            ),
        });
        let mut cfg = ModelConfig::fallback();
        cfg.provider_id = "lmstudio".to_string();
        cfg.auth = crate::llm::AuthScheme::OptionalKey;
        cfg.api_base = format!("http://127.0.0.1:{port}/v1");
        cfg.api_model_base = format!("http://127.0.0.1:{port}/api/v1");
        let models = fetch_models(&cfg, &CancelToken::new()).expect("listed");
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["qwen3-8b"]);
        assert_eq!(*seen.lock().unwrap(), ["/api/v1/models", "/v1/models"]);
    }

    #[test]
    fn a_listing_at_the_chat_base_that_answers_404_is_asked_once() {
        let (port, seen) = serve(|_| ("404 Not Found", "{}"));
        let mut cfg = ModelConfig::fallback();
        cfg.api_base = format!("http://127.0.0.1:{port}/v1");
        cfg.api_model_base = cfg.api_base.clone();
        let err = fetch_models(&cfg, &CancelToken::new()).unwrap_err();
        assert!(matches!(err, LlmError::Api { status: 404, .. }), "{err:?}");
        assert_eq!(*seen.lock().unwrap(), ["/v1/models"]);
    }

    // --- llama.cpp's listing (docs/providers/llama-cpp.md) ---

    /// `llama-server -m <path> --mmproj …`'s own `/v1/models`, trimmed: the
    /// Ollama-shaped `models` twin beside `data`, and no `status`, which only
    /// a router's records carry.
    const LLAMACPP_ONE: &str = r#"{"models":[{"name":"/models/Qwen3.5-2B-Q4_K_M.gguf",
        "model":"/models/Qwen3.5-2B-Q4_K_M.gguf","type":"model",
        "capabilities":["completion","multimodal"]}],"object":"list",
      "data":[{"id":"/models/Qwen3.5-2B-Q4_K_M.gguf","aliases":[],"tags":[],"object":"model",
        "architecture":{"input_modalities":["text","image","video"],"output_modalities":["text"]},
        "created":1798860475,"owned_by":"llamacpp",
        "meta":{"vocab_type":2,"n_vocab":248320,"n_ctx":32768,"n_ctx_train":262144}}]}"#;

    /// A router's `/v1/models`, trimmed: one model loaded, one not, one still
    /// downloading, one whose download was given up, and one that answers
    /// with decisions rather than text.
    const LLAMACPP_ROUTER: &str = r#"{"data":[
        {"id":"ggml-org/gemma-4-e4b-it-GGUF:Q4_K_M","object":"model","owned_by":"llamacpp",
         "status":{"value":"loaded","args":["llama-server"]},
         "architecture":{"input_modalities":["text","image"],"output_modalities":["text"]},
         "context_length":32768,"meta":{"n_ctx":32768,"n_ctx_train":131072}},
        {"id":"Qwen3.5-0.8B","object":"model","owned_by":"llamacpp",
         "status":{"value":"unloaded","args":["llama-server","--ctx-size","16384"],
           "preset":"[Qwen3.5-0.8B]\nctx-size = 16384\n"},
         "architecture":{"input_modalities":["text"],"output_modalities":["text"]},
         "context_length":16384},
        {"id":"on-its-way","object":"model","owned_by":"llamacpp",
         "status":{"value":"downloading","progress":{}}},
        {"id":"given-up","object":"model","owned_by":"llamacpp",
         "status":{"value":"incomplete","args":[]}},
        {"id":"decider","object":"model","owned_by":"llamacpp","status":{"value":"unloaded"},
         "architecture":{"input_modalities":["text"],"output_modalities":["decisions"]},
         "context_length":8192}
      ],"object":"list"}"#;

    /// `/props` of a model whose chat template has a thinking switch and no
    /// levels (Qwen3.5), trimmed.
    const LLAMACPP_PROPS_SWITCH: &str = r#"{"default_generation_settings":{"n_ctx":32768},
        "modalities":{"vision":true,"video":true,"audio":false},
        "chat_template":"{%- if enable_thinking is defined and enable_thinking is true %}",
        "chat_template_caps":{"supports_reasoning_effort":false,
            "reasoning_effort_levels":[],"reasoning_effort_rejected":[]}}"#;

    fn llamacpp(port: u16) -> ModelConfig {
        let mut cfg = ModelConfig::fallback();
        cfg.provider_id = "llamacpp".to_string();
        cfg.auth = crate::llm::AuthScheme::OptionalKey;
        cfg.reasoning_param = crate::llm::ReasoningParam::ReasoningEffort;
        cfg.api_base = format!("http://127.0.0.1:{port}/v1");
        cfg.api_model_base = cfg.api_base.clone();
        cfg
    }

    #[test]
    fn a_llama_cpp_model_has_the_window_it_runs_with_not_the_one_it_was_trained_for() {
        // `meta.n_ctx` is what one request may fill — `--ctx-size` shared out
        // among the slots — and `n_ctx_train` beside it eight times that.
        let models = parse_models(LLAMACPP_ONE, "llamacpp").unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].context, Some(32_768));
        assert_eq!(models[0].vision, Some(true));
        let bare = LLAMACPP_ONE.replace(r#""n_ctx":32768,"#, "");
        let models = parse_models(&bare, "llamacpp").unwrap();
        assert_eq!(models[0].context, None, "never the trained maximum");
    }

    #[test]
    fn a_llama_cpp_model_named_by_its_file_is_called_by_the_files_name() {
        // `-m` names the model by the path it was loaded from, which would
        // fill a picker row and the footer. A server running one model
        // answers any name, so the file's own is the better one.
        let named = |id: &str| {
            let body = LLAMACPP_ONE.replace("/models/Qwen3.5-2B-Q4_K_M.gguf", id);
            let models = parse_models(&body, "llamacpp").unwrap();
            assert_eq!(models[0].display_name, models[0].id);
            models[0].id.clone()
        };
        assert_eq!(named("/models/Qwen3.5-2B-Q4_K_M.gguf"), "Qwen3.5-2B-Q4_K_M");
        assert_eq!(named("Qwen3.5-2B-Q4_K_M.gguf"), "Qwen3.5-2B-Q4_K_M");
        assert_eq!(named(r"C:\\models\\gemma.GGUF"), "gemma");
        assert_eq!(
            named("../Kimi/Kimi-K3-UD-IQ1_S-00001-of-00006.gguf"),
            "Kimi-K3-UD-IQ1_S"
        );
        // A name the server was given is kept as it is.
        assert_eq!(
            named("unsloth/Qwen3.5-2B-GGUF:Q4_K_M"),
            "unsloth/Qwen3.5-2B-GGUF:Q4_K_M"
        );
        assert_eq!(named("my-alias"), "my-alias");
        // A router loads the model a request names, so its names are sent as
        // listed, whatever they look like.
        let routed = LLAMACPP_ROUTER.replace("Qwen3.5-0.8B\",\"object", "/m/a.gguf\",\"object");
        let models = parse_models(&routed, "llamacpp").unwrap();
        assert!(models.iter().any(|m| m.id == "/m/a.gguf"), "{models:?}");
        // Another server's path-like id is its own business.
        let other = LLAMACPP_ONE.replace(r#""owned_by":"llamacpp""#, r#""owned_by":"me""#);
        let models = parse_models(&other, "x").unwrap();
        assert_eq!(models[0].id, "/models/Qwen3.5-2B-Q4_K_M.gguf");
    }

    #[test]
    fn a_llama_cpp_router_offers_the_models_that_can_answer_a_chat() {
        let models = parse_models(LLAMACPP_ROUTER, "llamacpp").unwrap();
        let rows: Vec<(&str, Option<u64>, Option<bool>)> = models
            .iter()
            .map(|m| (m.id.as_str(), m.context, m.vision))
            .collect();
        assert_eq!(
            rows,
            [
                ("Qwen3.5-0.8B", Some(16_384), Some(false)),
                (
                    "ggml-org/gemma-4-e4b-it-GGUF:Q4_K_M",
                    Some(32_768),
                    Some(true)
                ),
            ]
        );
    }

    #[test]
    fn a_llama_cpp_models_thinking_is_read_from_the_servers_props() {
        let (port, seen) = serve(|path| match path {
            "/v1/models" => ("200 OK", LLAMACPP_ONE),
            "/props" => ("200 OK", LLAMACPP_PROPS_SWITCH),
            _ => ("404 Not Found", "{}"),
        });
        let models = fetch_models(&llamacpp(port), &CancelToken::new()).expect("listed");
        assert_eq!(*seen.lock().unwrap(), ["/v1/models", "/props"]);
        let support = models[0].reasoning.clone().expect("it can think");
        assert_eq!(support.modes(), [ThinkingMode::Off, ThinkingMode::On]);
        assert!(support.descriptions.is_some(), "its record was read");
    }

    #[test]
    fn a_llama_cpp_template_s_own_levels_are_the_ladder() {
        // gpt-oss, trimmed: three levels and no switch, so nothing that turns
        // its thinking off is offered.
        let (port, _) = serve(|path| match path {
            "/v1/models" => ("200 OK", LLAMACPP_ONE),
            _ => (
                "200 OK",
                r#"{"chat_template":"{{ reasoning_effort }}","chat_template_caps":{
                    "supports_reasoning_effort":true,
                    "reasoning_effort_levels":["low","medium","high"],
                    "reasoning_effort_rejected":["minimal"]}}"#,
            ),
        });
        let models = fetch_models(&llamacpp(port), &CancelToken::new()).expect("listed");
        let support = models[0].reasoning.clone().expect("it can think");
        assert_eq!(
            support.efforts,
            [
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High
            ]
        );
        assert!(!support.can_disable);
    }

    #[test]
    fn a_llama_cpp_template_that_lists_no_levels_it_takes_offers_the_usual_three() {
        // A build from before October 2026 says that the template takes a
        // level and not which, and one that takes `none` can be turned off.
        let (port, _) = serve(|path| match path {
            "/v1/models" => ("200 OK", LLAMACPP_ONE),
            _ => (
                "200 OK",
                r#"{"chat_template":"{{ enable_thinking }}{{ reasoning_effort }}",
                    "chat_template_caps":{"supports_reasoning_effort":true}}"#,
            ),
        });
        let models = fetch_models(&llamacpp(port), &CancelToken::new()).expect("listed");
        let support = models[0].reasoning.clone().expect("it can think");
        assert_eq!(support.efforts, DEFAULT_EFFORTS);
        assert!(support.can_disable);
    }

    #[test]
    fn a_llama_cpp_model_with_no_thinking_to_steer_offers_none() {
        let (port, _) = serve(|path| match path {
            "/v1/models" => ("200 OK", LLAMACPP_ONE),
            _ => (
                "200 OK",
                r#"{"chat_template":"{{ messages }}","chat_template_caps":{}}"#,
            ),
        });
        let models = fetch_models(&llamacpp(port), &CancelToken::new()).expect("listed");
        assert_eq!(models[0].reasoning, None);
    }

    #[test]
    fn an_older_llama_cpp_s_props_fill_in_what_its_listing_leaves_out() {
        // A listing from before `meta.n_ctx` and `architecture`.
        let (port, _) = serve(|path| match path {
            "/v1/models" => (
                "200 OK",
                r#"{"object":"list","data":[{"id":"gemma","object":"model",
                    "owned_by":"llamacpp","meta":{"n_ctx_train":131072}}]}"#,
            ),
            _ => ("200 OK", LLAMACPP_PROPS_SWITCH),
        });
        let models = fetch_models(&llamacpp(port), &CancelToken::new()).expect("listed");
        assert_eq!(models[0].context, Some(32_768));
        assert_eq!(models[0].vision, Some(true));
    }

    #[test]
    fn a_llama_cpp_router_is_asked_about_loaded_models_only_and_loads_none() {
        // `autoload=false`: reading a model's facts never loads it, and one
        // that is not loaded has none to read. Its thinking is unread rather
        // than absent: on and off are offered, to be read once it has run.
        let (port, seen) = serve(|path| match path {
            "/v1/models" => ("200 OK", LLAMACPP_ROUTER),
            path if path.starts_with("/props?") => ("200 OK", LLAMACPP_PROPS_SWITCH),
            _ => ("404 Not Found", "{}"),
        });
        let models = fetch_models(&llamacpp(port), &CancelToken::new()).expect("listed");
        assert_eq!(
            *seen.lock().unwrap(),
            [
                "/v1/models",
                "/props?model=ggml-org%2Fgemma-4-e4b-it-GGUF%3AQ4_K_M&autoload=false"
            ]
        );
        let unloaded = models[0].reasoning.clone().expect("unread, not absent");
        assert_eq!(unloaded.modes(), [ThinkingMode::Off, ThinkingMode::On]);
        assert_eq!(unloaded.descriptions, None, "nobody has read its record");
        let loaded = models[1].reasoning.clone().expect("it can think");
        assert!(loaded.descriptions.is_some());
    }

    #[test]
    fn a_llama_cpp_server_that_keeps_its_props_still_lists_its_models() {
        let (port, _) = serve(|path| match path {
            "/v1/models" => ("200 OK", LLAMACPP_ONE),
            _ => ("404 Not Found", "{}"),
        });
        let models = fetch_models(&llamacpp(port), &CancelToken::new()).expect("listed");
        assert_eq!(models[0].context, Some(32_768));
        assert_eq!(models[0].reasoning, None);
    }

    #[test]
    fn a_llama_cpp_server_wanting_a_key_says_so_even_where_its_listing_is_public() {
        // Older builds answer `/v1/models` to anyone and refuse the chat: a
        // `/login` test that passed without asking for the key left every
        // turn to fail on it.
        let (port, _) = serve(|path| match path {
            "/v1/models" => ("200 OK", LLAMACPP_ONE),
            _ => (
                "401 Unauthorized",
                r#"{"error":{"message":"Invalid API Key","type":"authentication_error","code":401}}"#,
            ),
        });
        let err = fetch_models(&llamacpp(port), &CancelToken::new()).unwrap_err();
        assert!(matches!(err, LlmError::Api { status: 401, .. }), "{err:?}");
    }

    #[test]
    fn a_llama_cpp_under_a_block_of_the_users_own_gets_levels_only_where_it_sends_them() {
        // The server reads `reasoning_effort` and ignores the `reasoning`
        // object a block asks for by default, so a level would change
        // nothing. The window is a fact either way.
        let (port, _) = serve(|path| match path {
            "/v1/models" => ("200 OK", LLAMACPP_ONE),
            _ => ("200 OK", LLAMACPP_PROPS_SWITCH),
        });
        let mut cfg = llamacpp(port);
        cfg.provider_id = "gpu-box".to_string();
        cfg.reasoning_param = crate::llm::ReasoningParam::Reasoning;
        let models = fetch_models(&cfg, &CancelToken::new()).expect("listed");
        assert_eq!(models[0].reasoning, None);
        assert_eq!(models[0].context, Some(32_768));
    }

    #[test]
    fn an_xai_effort_list_is_the_thinking_ladder_itself() {
        // xAI's `/v1/models` and `/v1/language-models` both name the exact
        // levels a model takes under `capabilities` (`docs/providers/xai.md`), so
        // Ctrl+T cycles what the API accepts — and the model's own default
        // is kept. Without `"none"` in the list the model cannot stop
        // reasoning: xAI answers `none` there with a 400, so Off is no rung.
        let body = r#"{"data":[{"id":"grok-4.7","object":"model","owned_by":"xai",
            "context_length":500000,
            "capabilities":{"reasoning_effort":["low","medium","high","xhigh"],
                            "default_reasoning_effort":"high"}}],"object":"list"}"#;
        let models = parse_models(body, "xai_grok").unwrap();
        let support = models[0].reasoning.clone().expect("a reasoning model");
        assert_eq!(
            support.efforts,
            vec![
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High,
                ReasoningEffort::XHigh
            ]
        );
        assert!(!support.can_disable, "no `none` in the list: no Off");
        assert_eq!(
            support.default_effort,
            Some(ThinkingMode::Effort(ReasoningEffort::High))
        );
        assert_eq!(models[0].context, Some(500_000));
    }

    #[test]
    fn an_xai_none_effort_is_the_off_switch_rather_than_a_rung() {
        let body = r#"{"models":[{"id":"grok-4.3","input_modalities":["text","image"],
            "output_modalities":["text"],
            "capabilities":{"reasoning_effort":["none","low","medium"],
                            "default_reasoning_effort":"low"}}]}"#;
        let models = parse_models(body, "xai_grok").unwrap();
        let support = models[0].reasoning.clone().expect("a reasoning model");
        assert_eq!(
            support.efforts,
            vec![ReasoningEffort::Low, ReasoningEffort::Medium]
        );
        assert!(support.can_disable, "the listed `none` is Off");
        assert_eq!(
            support.default_effort,
            Some(ThinkingMode::Effort(ReasoningEffort::Low))
        );
        assert_eq!(models[0].vision, Some(true), "`input_modalities` decides");
    }

    #[test]
    fn an_xai_default_of_none_starts_the_model_without_thinking() {
        let body = r#"{"models":[{"id":"grok-4.3",
            "capabilities":{"reasoning_effort":["none","low","medium"],
                            "default_reasoning_effort":"none"}}]}"#;
        let support = parse_models(body, "xai_grok").unwrap()[0]
            .reasoning
            .clone()
            .unwrap();
        assert_eq!(support.default_mode(), ThinkingMode::Off);
        // A `none` default on a model whose list has no Off is no default.
        let mandatory = body.replace(r#""none","low""#, r#""low""#);
        let support = parse_models(&mandatory, "xai_grok").unwrap()[0]
            .reasoning
            .clone()
            .unwrap();
        assert!(!support.can_disable);
        assert_eq!(
            support.default_mode(),
            ThinkingMode::Effort(ReasoningEffort::Medium)
        );
    }

    #[test]
    fn a_pasted_meta_key_refused_by_the_listing_says_what_to_do() {
        let (port, _) = serve(|_| {
            (
                "401 Unauthorized",
                r#"{"error":{"code":"invalid_api_key","message":"Unauthorized","param":null,"type":"authentication_error"}}"#,
            )
        });
        let mut cfg = ModelConfig::fallback();
        cfg.provider_id = "meta".to_string();
        cfg.wire_api = crate::llm::WireApi::Responses;
        cfg.api_base = format!("http://127.0.0.1:{port}/v1");
        cfg.api_model_base = cfg.api_base.clone();
        cfg.api_key = Some("LLM_1_mistyped".to_string());
        let error = fetch_models(&cfg, &CancelToken::new())
            .unwrap_err()
            .to_string();
        assert!(error.contains("Meta refused this API key"), "{error}");
    }

    /// An xAI sign-in's config listing from the stub at `port`.
    fn xai_cfg(port: u16) -> ModelConfig {
        let mut cfg = ModelConfig::fallback();
        cfg.provider_id = "xai_grok".to_string();
        cfg.auth = crate::llm::AuthScheme::XaiGrok;
        cfg.wire_api = crate::llm::WireApi::Responses;
        cfg.api_base = format!("http://127.0.0.1:{port}/v1");
        cfg.api_model_base = cfg.api_base.clone();
        cfg
    }

    #[test]
    fn an_xai_catalog_is_its_language_models_with_each_window_from_models() {
        // xAI splits a model's facts across two listings (`docs/providers/xai.md`):
        // `/language-models` names the chat models, their modalities and
        // their ladders, `/models` every model's window — image models
        // included, which are no row.
        let (port, seen) = serve(|path| match path {
            "/v1/language-models" => (
                "200 OK",
                r#"{"models":[
                    {"id":"grok-4.7","input_modalities":["text","image"],"output_modalities":["text"],
                     "capabilities":{"reasoning_effort":["low","medium","high","xhigh"],
                                     "default_reasoning_effort":"high"}},
                    {"id":"grok-4.3","input_modalities":["text"],"output_modalities":["text"],
                     "capabilities":{"reasoning_effort":["none","low","medium"],
                                     "default_reasoning_effort":"low"}}]}"#,
            ),
            "/v1/models" => (
                "200 OK",
                r#"{"object":"list","data":[
                    {"id":"grok-4.7","object":"model","context_length":500000},
                    {"id":"grok-4.3","object":"model","context_length":1000000},
                    {"id":"grok-imagine-image","object":"model","context_length":null}]}"#,
            ),
            _ => ("404 Not Found", "{}"),
        });
        let models = fetch_models(&xai_cfg(port), &CancelToken::new()).expect("listed");
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["grok-4.3", "grok-4.7"], "the image model is no row");
        let (light, heavy) = (&models[0], &models[1]);
        assert_eq!(heavy.context, Some(500_000));
        assert_eq!(heavy.vision, Some(true));
        assert_eq!(
            heavy.reasoning.as_ref().map(|r| r.default_effort),
            Some(Some(ThinkingMode::Effort(ReasoningEffort::High)))
        );
        assert_eq!(light.context, Some(1_000_000));
        assert_eq!(light.vision, Some(false));
        assert!(light.reasoning.as_ref().is_some_and(|r| r.can_disable));
        let mut asked = seen.lock().unwrap().clone();
        asked.sort();
        assert_eq!(asked, ["/v1/language-models", "/v1/models"]);
    }

    #[test]
    fn an_xai_server_without_language_models_is_listed_from_models_alone() {
        // The OpenAI-compatible list every route to xAI's API serves.
        let (port, _) = serve(|path| match path {
            "/v1/models" => (
                "200 OK",
                r#"{"data":[{"id":"grok-4.7","context_length":500000,
                    "capabilities":{"reasoning_effort":["low","high"]}}]}"#,
            ),
            _ => (
                "404 Not Found",
                r#"{"code":"not-found","error":"Not found"}"#,
            ),
        });
        let models = fetch_models(&xai_cfg(port), &CancelToken::new()).expect("listed");
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].context, Some(500_000));
        assert!(models[0].reasoning.is_some());
    }

    #[test]
    fn an_xai_catalog_without_models_loses_only_the_windows() {
        let (port, _) = serve(|path| match path {
            "/v1/language-models" => (
                "200 OK",
                r#"{"models":[{"id":"grok-4.7","input_modalities":["text","image"]}]}"#,
            ),
            _ => ("500 Internal Server Error", r#"{"error":"upstream"}"#),
        });
        let models = fetch_models(&xai_cfg(port), &CancelToken::new()).expect("listed");
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].context, None, "only the window is lost");
        assert_eq!(models[0].vision, Some(true));
    }

    #[test]
    fn an_xai_sign_in_s_refused_listing_says_what_to_do() {
        // The listing meets the refusals a turn does, and reads the same.
        let (port, _) = serve(|_| {
            (
                "403 Forbidden",
                r#"{"code":"The caller does not have permission to execute the specified operation","error":"You have either run out of available resources or do not have an active Grok subscription. Manage subscriptions at https://grok.com"}"#,
            )
        });
        let err = fetch_models(&xai_cfg(port), &CancelToken::new()).unwrap_err();
        let shown = err.to_string();
        assert!(shown.contains("no active Grok subscription"), "{shown}");
        assert!(!shown.contains("\"code\""), "{shown}");
    }

    #[test]
    fn an_xai_sign_in_that_lists_no_models_says_why() {
        // The listing authenticated, so an empty one is the account — a Grok
        // plan without API access — which a blank picker would not say. A
        // pasted key's empty list stays an ordinary empty list.
        let (port, _) = serve(|path| match path {
            "/v1/language-models" => ("200 OK", r#"{"models":[]}"#),
            "/v1/models" => ("200 OK", r#"{"object":"list","data":[]}"#),
            _ => ("404 Not Found", "{}"),
        });
        let err = fetch_models(&xai_cfg(port), &CancelToken::new()).unwrap_err();
        let shown = err.to_string();
        assert!(shown.contains("no models"), "{shown}");
        assert!(shown.contains("SuperGrok"), "{shown}");
        let mut keyed = xai_cfg(port);
        keyed.auth = crate::llm::AuthScheme::ApiKey;
        assert!(
            fetch_models(&keyed, &CancelToken::new())
                .expect("listed")
                .is_empty()
        );
    }

    #[test]
    fn an_xai_model_with_an_empty_effort_list_takes_no_ladder() {
        // A model that does not reason names no level, or no list at all.
        for caps in [
            r#","capabilities":{"reasoning_effort":[],"default_reasoning_effort":null}"#,
            r#","capabilities":{}"#,
            "",
        ] {
            let body = format!(r#"{{"data":[{{"id":"grok-4.20-0309-non-reasoning"{caps}}}]}}"#);
            let models = parse_models(&body, "xai_grok").unwrap();
            assert_eq!(models[0].reasoning, None, "{caps}");
        }
    }
}
