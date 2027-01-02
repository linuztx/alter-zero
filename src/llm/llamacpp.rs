//! **llama.cpp**'s own words about the models it serves
//! (`docs/providers/llama-cpp.md`) — the pure half of listing them.
//!
//! `llama-server` speaks chat completions like LM Studio, so a turn needs
//! nothing of its own. What a listing says does: `/v1/models` names a model
//! by the file it was loaded from and its window inside `meta`, a **router**
//! (one server over many models, started with none) lists models it cannot
//! chat with, and whether a model can think — and how it is told to — is on
//! `/props` alone. [`super::models`] reads a record with the helpers here and
//! asks `/props` for the rest.
//!
//! Everything is sniffed off the record ([`is_record`]), never off the
//! provider's id, so a user's own block over a `llama-server` gets it too.

use std::borrow::Cow;

use serde::Deserialize;
use serde_json::value::RawValue;

use super::config::ReasoningParam;
use super::models::{DEFAULT_EFFORTS, listed_efforts};
use super::reasoning::{LevelDescriptions, ReasoningSupport};

/// What `owned_by` says on every record `llama-server` lists.
const OWNER: &str = "llamacpp";

/// Is this a record of llama.cpp's `/v1/models`?
#[must_use]
pub fn is_record(record: &serde_json::Value) -> bool {
    record.get("owned_by").and_then(serde_json::Value::as_str) == Some(OWNER)
}

/// Could `body` be llama.cpp's listing? A glance that spares every other
/// server's list — hundreds of records, at an aggregator — a second read.
#[must_use]
pub fn may_list(body: &str) -> bool {
    body.contains(OWNER)
}

/// Can a model of a llama.cpp listing answer a chat? One whose files are not
/// all here cannot, nor one whose architecture answers in something other
/// than text (a speech model's `audio`, a classifier's `decisions`).
#[must_use]
pub fn can_chat(record: &serde_json::Value) -> bool {
    if matches!(standing(record), Some("downloading" | "incomplete")) {
        return false;
    }
    record
        .get("architecture")
        .and_then(|arch| arch.get("output_modalities")?.as_array())
        .is_none_or(|outputs| outputs.iter().any(|kind| kind.as_str() == Some("text")))
}

/// A router's word on where a model stands (`loaded`, `unloaded`, …), or
/// `None` from a server running one model, whose record has no `status`.
fn standing(record: &serde_json::Value) -> Option<&str> {
    record.get("status")?.get("value")?.as_str()
}

/// Does a router start the model with a `--ctx-size` somebody gave? Without
/// one the server begins at the trained maximum and cuts it to what fits in
/// memory, which nobody knows until the model is loaded.
fn sets_window(record: &serde_json::Value) -> bool {
    record
        .get("status")
        .and_then(|status| status.get("args")?.as_array())
        .is_some_and(|args| args.iter().any(|arg| arg.as_str() == Some("--ctx-size")))
}

/// The window a request to the model may fill: what a running one was given
/// (`meta.n_ctx`, one slot's share of `--ctx-size`), or what a router will
/// start one with (`context_length`) where the launch sets it. Never
/// `meta.n_ctx_train` beside it, the most the model was trained for, which a
/// gauge would claim right up to the server's refusal.
#[must_use]
pub fn window(record: &serde_json::Value) -> Option<u64> {
    record
        .get("meta")
        .and_then(|meta| meta.get("n_ctx")?.as_u64())
        .or_else(|| {
            let known = standing(record).is_none() || sets_window(record);
            record.get("context_length").filter(|_| known)?.as_u64()
        })
        .filter(|&tokens| tokens > 0)
}

/// The id the picker shows and a request sends for a record naming `id`.
///
/// A server started with `-m` names its model by the path it was loaded
/// from — `/home/me/models/gemma-4-E4B-it-Q4_K_M.gguf` — which would fill a
/// row and the footer. Running one model, it answers a request for any name,
/// so the file's own stands for it: no folders, no `.gguf`, and no
/// `-00001-of-00006` on the first of a split model's files. A name the server
/// was given (`--alias`, `-hf`) is not a path and is kept, and so is every
/// name of a router, which picks the model to load by it.
#[must_use]
pub fn model_id<'a>(record: &serde_json::Value, id: &'a str) -> &'a str {
    if !is_record(record) || standing(record).is_some() {
        return id;
    }
    file_stem(id).unwrap_or(id)
}

/// A `.gguf` path's bare name, or `None` for anything else.
fn file_stem(path: &str) -> Option<&str> {
    const EXTENSION: &str = ".gguf";
    let name = path.rsplit(['/', '\\']).next()?;
    let cut = name.len().checked_sub(EXTENSION.len())?;
    let stem = name.get(..cut)?;
    if stem.is_empty() || !name.get(cut..)?.eq_ignore_ascii_case(EXTENSION) {
        return None;
    }
    Some(without_shard(stem))
}

/// `stem` without the `-00001-of-00006` a split model's files end in.
fn without_shard(stem: &str) -> &str {
    let number = |text: &str| text.len() == 5 && text.bytes().all(|b| b.is_ascii_digit());
    stem.rsplit_once("-of-")
        .filter(|(_, count)| number(count))
        .and_then(|(head, _)| head.rsplit_once('-'))
        .filter(|(name, index)| number(index) && !name.is_empty())
        .map_or(stem, |(name, _)| name)
}

/// Where a model's props are read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropsAt {
    /// The path and query to ask the server for.
    Path(String),
    /// Nowhere yet: a router has props only for a model it has loaded, and
    /// reading a listing must not load one.
    NotLoaded,
}

/// One model of a llama.cpp listing, as [`super::models`] pairs it with a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The row's id ([`model_id`]).
    pub id: String,
    /// Where its props are.
    pub props: PropsAt,
}

/// The models of llama.cpp's `/v1/models` with where each one's props are —
/// empty for another server's body.
#[must_use]
pub fn listed(body: &str) -> Vec<Listed> {
    #[derive(Deserialize)]
    struct Listing<'a> {
        #[serde(default, borrow)]
        data: Vec<&'a RawValue>,
    }
    let Ok(listing) = serde_json::from_str::<Listing>(body) else {
        return Vec::new();
    };
    listing
        .data
        .iter()
        .filter_map(|raw| {
            let record: serde_json::Value = serde_json::from_str(raw.get()).ok()?;
            let id = record.get("id")?.as_str().filter(|_| is_record(&record))?;
            let props = match standing(&record) {
                None => PropsAt::Path("/props".to_string()),
                Some("loaded" | "sleeping") => {
                    let query = url::form_urlencoded::Serializer::new(String::new())
                        .append_pair("model", id)
                        .append_pair("autoload", "false")
                        .finish();
                    PropsAt::Path(format!("/props?{query}"))
                }
                Some(_) => PropsAt::NotLoaded,
            };
            Some(Listed {
                id: model_id(&record, id).to_string(),
                props,
            })
        })
        .collect()
}

/// The URL of a props `path` on the server whose chat base is `base`. Props
/// sit beside `/v1`, not under it; whatever comes before that — a server's
/// `--api-prefix`, a reverse proxy's path — is kept.
#[must_use]
pub fn props_url(base: &str, path: &str) -> String {
    let base = base.trim_end_matches('/');
    format!("{}{path}", base.strip_suffix("/v1").unwrap_or(base))
}

/// What `/props` says of a running model, as far as it is read here.
#[derive(Debug, Default, Deserialize)]
pub struct Props<'a> {
    #[serde(default)]
    default_generation_settings: GenerationSettings,
    #[serde(default)]
    modalities: Modalities,
    #[serde(default, borrow)]
    chat_template: Cow<'a, str>,
    /// The template a request offering tools is rendered with, for a model
    /// that has one of its own for them.
    #[serde(default, borrow)]
    chat_template_tool_use: Option<Cow<'a, str>>,
    #[serde(default)]
    chat_template_caps: TemplateCaps,
}

#[derive(Debug, Default, Deserialize)]
struct GenerationSettings {
    #[serde(default)]
    n_ctx: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
struct Modalities {
    #[serde(default)]
    vision: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
struct TemplateCaps {
    #[serde(default)]
    supports_reasoning_effort: bool,
    /// The levels the template renders, `none` among them where it turns
    /// thinking off. Builds from before October 2026 do not list them.
    #[serde(default)]
    reasoning_effort_levels: Vec<String>,
}

impl<'a> Props<'a> {
    /// Read a `/props` body; one that says nothing readable says nothing.
    #[must_use]
    pub fn parse(body: &'a str) -> Self {
        serde_json::from_str(body).unwrap_or_default()
    }

    /// The window of one request, as [`window`] reads it off a record.
    #[must_use]
    pub fn window(&self) -> Option<u64> {
        self.default_generation_settings
            .n_ctx
            .filter(|&tokens| tokens > 0)
    }

    /// Whether the model takes images: a projector (`--mmproj`) is loaded.
    #[must_use]
    pub const fn vision(&self) -> Option<bool> {
        self.modalities.vision
    }

    /// The model's thinking, for a provider that sends its level as `param`.
    ///
    /// The server reads `reasoning_effort` and hands it to the model's chat
    /// template: as the level, where the template takes one, and as its
    /// `enable_thinking` switch for `none`. So the template decides what can
    /// be offered — its levels, or the usual three where a build says it
    /// takes one and not which; Off where it has the switch; and nothing for
    /// a template with neither, which renders the same prompt whatever is
    /// asked, nor for a provider that sends the `reasoning` object, which the
    /// server does not read.
    #[must_use]
    pub fn reasoning(&self, param: ReasoningParam) -> Option<ReasoningSupport> {
        if param != ReasoningParam::ReasoningEffort {
            return None;
        }
        let caps = &self.chat_template_caps;
        let levels: Vec<&str> = caps
            .reasoning_effort_levels
            .iter()
            .map(String::as_str)
            .collect();
        let (mut efforts, offers_none) = listed_efforts(&levels);
        if levels.is_empty() && caps.supports_reasoning_effort {
            efforts = DEFAULT_EFFORTS.to_vec();
        }
        let template = self
            .chat_template_tool_use
            .as_ref()
            .unwrap_or(&self.chat_template);
        let can_disable = offers_none || template.contains("enable_thinking");
        if efforts.is_empty() && !can_disable {
            return None;
        }
        Some(ReasoningSupport {
            efforts,
            can_disable,
            default_effort: None,
            descriptions: Some(LevelDescriptions::NONE),
            can_persist: None,
            persistent_instructions: None,
            ultra_effort: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn record(extra: serde_json::Value) -> serde_json::Value {
        let mut record = json!({"id": "m", "owned_by": "llamacpp"});
        for (key, value) in extra.as_object().unwrap() {
            record[key] = value.clone();
        }
        record
    }

    #[test]
    fn a_running_models_own_window_outranks_what_the_router_would_give_it() {
        // `meta.n_ctx` is the instance's own word. `context_length` is worked
        // out from the launch settings until there is one, and only an upper
        // bound where the server fits the window to memory.
        let loaded = record(json!({"context_length": 262_144,
            "meta": {"n_ctx": 40_960, "n_ctx_train": 262_144}}));
        assert_eq!(window(&loaded), Some(40_960));
        assert_eq!(window(&record(json!({"context_length": 8192}))), Some(8192));
        let trained = record(json!({"meta": {"n_ctx_train": 262_144}}));
        assert_eq!(window(&trained), None);
        assert_eq!(window(&record(json!({"context_length": 0}))), None);
    }

    #[test]
    fn a_resting_models_window_is_known_where_its_launch_sets_one() {
        // A router works `context_length` out for a model it has not loaded.
        // Left to itself the server starts from the trained maximum and cuts
        // it to what fits in memory, so the number is a ceiling, and a gauge
        // would claim it right up to the refusal. Given `--ctx-size`, on the
        // command line or in the model's preset, it is the window to come.
        let resting = |standing: &str, args: &serde_json::Value| {
            window(&record(json!({"context_length": 16_384,
                "status": {"value": standing, "args": args}})))
        };
        let given = json!(["llama-server", "--port", "0", "--ctx-size", "16384"]);
        let left = json!([
            "llama-server",
            "--port",
            "0",
            "--model",
            "/m/--ctx-size.gguf"
        ]);
        for standing in ["unloaded", "loading"] {
            assert_eq!(resting(standing, &given), Some(16_384));
            assert_eq!(resting(standing, &left), None);
        }
        // Running, its own word is there to read.
        let running = record(json!({"context_length": 16_384, "meta": {"n_ctx": 16_384},
            "status": {"value": "loaded", "args": left}}));
        assert_eq!(window(&running), Some(16_384));
    }

    #[test]
    fn a_file_name_loses_its_folders_extension_and_shard_number_only() {
        for (path, name) in [
            (
                "/a/b/gemma-4-E4B-it-Q4_K_M.gguf",
                Some("gemma-4-E4B-it-Q4_K_M"),
            ),
            ("big-00001-of-00012.gguf", Some("big")),
            ("big-1-of-2.gguf", Some("big-1-of-2")),
            ("one-of-00006.gguf", Some("one-of-00006")),
            ("-00001-of-00006.gguf", Some("-00001-of-00006")),
            ("modèle.gguf", Some("modèle")),
            ("/a/b/.gguf", None),
            (".gguf", None),
            ("ggml-org/gemma-4-E4B-it-GGUF", None),
            ("é", None),
            ("", None),
        ] {
            assert_eq!(file_stem(path), name, "{path:?}");
        }
    }

    #[test]
    fn props_are_asked_for_beside_the_api_not_under_it() {
        for (base, url) in [
            ("http://127.0.0.1:9931/v1", "http://127.0.0.1:9931/props"),
            ("http://127.0.0.1:9931/v1/", "http://127.0.0.1:9931/props"),
            // `--api-prefix /llm`, or a reverse proxy's path.
            ("https://box.lan/llm/v1", "https://box.lan/llm/props"),
            // The server answers the chat without `/v1` too.
            ("http://127.0.0.1:9931", "http://127.0.0.1:9931/props"),
        ] {
            assert_eq!(props_url(base, "/props"), url, "{base}");
        }
    }

    #[test]
    fn a_body_that_is_not_llama_cpps_lists_nothing_to_ask_about() {
        assert!(may_list(r#"{"data":[{"id":"m","owned_by":"llamacpp"}]}"#));
        assert!(!may_list(r#"{"data":[{"id":"m","owned_by":"vllm"}]}"#));
        for body in [
            "",
            "[]",
            r#"{"data":[{"id":"llamacpp/m","owned_by":"gateway"}]}"#,
            r#"{"data":[{"owned_by":"llamacpp"},{"id":7,"owned_by":"llamacpp"}]}"#,
        ] {
            assert_eq!(listed(body), Vec::new(), "{body}");
        }
    }

    #[test]
    fn props_that_cannot_be_read_say_nothing() {
        for body in ["", "<html>", r#"{"modalities":"text"}"#, "{}"] {
            let props = Props::parse(body);
            assert_eq!(props.window(), None, "{body}");
            assert_eq!(props.vision(), None, "{body}");
            assert_eq!(props.reasoning(ReasoningParam::ReasoningEffort), None);
        }
    }

    #[test]
    fn a_template_kept_for_tools_is_the_one_read() {
        // The server renders a request that offers tools with it, as every
        // turn of this app's does.
        let off = |body: &str| {
            Props::parse(body)
                .reasoning(ReasoningParam::ReasoningEffort)
                .is_some_and(|support| support.can_disable)
        };
        assert!(off(
            r#"{"chat_template":"{{ messages }}","chat_template_tool_use":"{{ enable_thinking }}"}"#
        ));
        assert!(!off(
            r#"{"chat_template":"{{ enable_thinking }}","chat_template_tool_use":"{{ messages }}"}"#
        ));
        assert!(off(
            r#"{"chat_template":"{{ enable_thinking }}","chat_template_tool_use":null}"#
        ));
    }

    #[test]
    fn a_template_whose_levels_name_an_off_switch_can_be_turned_off() {
        let props = Props::parse(
            r#"{"chat_template_caps":{"supports_reasoning_effort":true,
                "reasoning_effort_levels":["none","high","low"]}}"#,
        );
        let support = props.reasoning(ReasoningParam::ReasoningEffort).unwrap();
        assert!(support.can_disable);
        let levels: Vec<&str> = support.efforts.iter().map(|e| e.as_str()).collect();
        assert_eq!(levels, ["low", "high"]);
    }
}
