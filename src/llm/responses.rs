//! OpenAI's **Responses** API as a wire format — the one the ChatGPT backend
//! speaks, and the only one it speaks, and the one xAI's API serves the Grok
//! sign-in on, with three differences [`super::xai::serves`] decides. See
//! `docs/providers/chatgpt.md` and `docs/providers/xai.md`, and
//! `docs/tools/tool-search.md` *Per wire* for the wire's own tool
//! search.
//!
//! Everything here is a **translation**, in both directions, between that
//! format and the Chat Completions currency the rest of the crate already
//! uses ([`ChatMessage`] in, [`Delta`](super::openai::Delta) /
//! [`StreamOutcome`](super::openai::StreamOutcome) out). Nothing above
//! [`super::openai::OpenAiClient`] learns that a second wire format exists:
//! the agent loop, the transcript, the rollout and the derived context are
//! untouched.
//!
//! Three shapes differ, and each is a place a naive port breaks:
//!
//! - **`messages` becomes `input`**, an array of *typed items* rather than
//!   role/content pairs — and a tool call is an item of its own, not a field
//!   on an assistant message.
//! - **The system prompt is `instructions`**, a top-level string. It is
//!   required, so a request with no system message still carries the field.
//! - **Content parts are `input_text`/`input_image`**, not `text`/`image_url`.
//!
//! Pure and unit-tested — the HTTP lives in [`super::openai`].

use std::borrow::Cow;

use serde_json::{Value, json};

use super::config::{AuthScheme, ModelConfig};
use super::flatten_text;
use super::reasoning::{ReasoningEffort, ThinkingMode, effort_label};
use super::tool_search::{self, Load, NativeRender};
use super::tools::ToolCallRequest;
use super::{ChatMessage, ContentPart, MessageContent};
use crate::stream::{TokenUsage, ToolCallFragment};

/// Build the streamed request body for `messages` — as a JSON tree, the
/// tests' view of the request. The wire streams a [`RequestSource`], which
/// writes the same request from the messages **by reference**.
///
/// Three fields are **mandatory** on this backend rather than merely
/// conventional, and omitting any of them is a 400 that does not say which:
/// `instructions` (present even when empty), `store: false` (the ChatGPT
/// backend keeps nothing), and `stream: true`.
#[must_use]
pub fn build_payload(cfg: &ModelConfig, tools: &[Value], messages: &[ChatMessage]) -> Value {
    serde_json::to_value(request(cfg, tools, messages, None)).unwrap_or(Value::Null)
}

/// [`build_payload`] for a request that loads deferred tools natively
/// (`docs/tools/tool-search.md` *Per wire*): the search is the wire's
/// own `tool_search`, and what a result loads is declared by an item after
/// it.
#[must_use]
pub fn build_native_payload(
    cfg: &ModelConfig,
    tools: &[Value],
    messages: &[ChatMessage],
    native: &NativeRender,
) -> Value {
    serde_json::to_value(request(cfg, tools, messages, Some(native))).unwrap_or(Value::Null)
}

/// The Responses request as it is serialized: the `input` items **borrowed
/// from the conversation** — a picture's `data:` URL is the session's one
/// shared encoding, never a copy into a tree (`docs/performance/memory.md`) — beside
/// every other field in one small map.
#[derive(serde::Serialize)]
struct Request<'a> {
    #[serde(flatten)]
    fields: serde_json::Map<String, Value>,
    input: Vec<Item<'a>>,
}

fn request<'a>(
    cfg: &ModelConfig,
    tools: &[Value],
    messages: &'a [ChatMessage],
    native: Option<&NativeRender>,
) -> Request<'a> {
    let (instructions, input) = items_of(messages, native);
    let mut fields = serde_json::Map::new();
    fields.insert("model".to_string(), json!(cfg.model));
    fields.insert("instructions".to_string(), json!(instructions));
    fields.insert("store".to_string(), json!(false));
    fields.insert("stream".to_string(), json!(true));
    if super::meta::serves(cfg)
        && let Some(limit) = super::meta::max_output(&cfg.model)
    {
        fields.insert("max_output_tokens".to_string(), json!(limit));
    }
    let mut specs = match native {
        Some(native) => native_tools(tools, native),
        None => responses_tools(tools),
    };
    if !specs.is_empty() {
        // xAI's `/responses` refuses a few schema keywords outright, and an
        // MCP server's tools often carry one (`docs/providers/xai.md` *The wire*).
        if super::xai::serves(cfg) {
            for spec in &mut specs {
                if let Some(parameters) = spec.get_mut("parameters") {
                    super::xai::sanitize_schema(parameters);
                }
            }
        }
        fields.insert("tools".to_string(), json!(specs));
        fields.insert("tool_choice".to_string(), json!("auto"));
        fields.insert("parallel_tool_calls".to_string(), json!(true));
    }
    if let Some(key) = cfg.cache_key.as_deref().filter(|k| !k.is_empty()) {
        fields.insert("prompt_cache_key".to_string(), json!(key));
    }
    // The Responses API spells reasoning as an object with an `effort`, the
    // same word Chat Completions uses — but `enabled: false` is not a thing
    // here, so `Off` sends *no* reasoning field rather than a disable the
    // server would reject. Except on xAI's API, whose off switch is the
    // effort `none` — offered only where a model's ladder lists it, so only
    // ever sent where it is accepted (`docs/providers/xai.md` *The wire*).
    // Persistent mode is asked for in the level's place, with a word of its
    // own (`docs/llm/persistent-mode.md` *The wire*).
    match cfg.thinking {
        _ if cfg.persistent => {
            let effort = super::reasoning::PERSISTENT_EFFORT;
            fields.insert(
                "reasoning".to_string(),
                json!({"effort": effort, "summary": "auto"}),
            );
        }
        Some(ThinkingMode::Off) if super::xai::serves(cfg) => {
            fields.insert("reasoning".to_string(), json!({"effort": "none"}));
        }
        Some(mode) => {
            if let Some(effort) = effort_label(accepted(cfg, mode)) {
                fields.insert(
                    "reasoning".to_string(),
                    json!({"effort": effort, "summary": "auto"}),
                );
            }
        }
        None => {}
    }
    // Codex's fast mode (`docs/llm/fast-mode.md`): the selected speed tier's id,
    // top-level — `priority` — and nothing for standard, which is the
    // backend's own default rather than a value it needs told.
    if let Some(tier) = cfg.service_tier.as_deref() {
        fields.insert("service_tier".to_string(), json!(tier));
    }
    for (k, v) in &cfg.extra_body {
        fields.insert(k.clone(), v.clone());
    }
    cfg.drop_refused(&mut fields);
    Request { fields, input }
}

/// The mode the server takes for the one chosen. The ChatGPT backend's API
/// refuses `ultra`, whose request asks for the level the model's record names
/// (`docs/llm/ultra.md`). Where a file from before that was read says nothing
/// of it, `max` is what every model that lists `ultra` takes.
fn accepted(cfg: &ModelConfig, mode: ThinkingMode) -> ThinkingMode {
    match mode {
        ThinkingMode::Effort(ReasoningEffort::Ultra) if cfg.auth == AuthScheme::ChatGptCodex => {
            ThinkingMode::Effort(ReasoningEffort::Max)
        }
        mode => mode,
    }
}

/// The request as owned data the serializer thread writes from
/// ([`super::body::BodySource`]): the config, the tool specs and the round's
/// messages, their pictures shared.
pub struct RequestSource {
    cfg: ModelConfig,
    tools: Vec<Value>,
    messages: Vec<ChatMessage>,
    native: Option<NativeRender>,
}

impl RequestSource {
    #[must_use]
    pub fn new(cfg: ModelConfig, tools: Vec<Value>, messages: Vec<ChatMessage>) -> Self {
        Self {
            cfg,
            tools,
            messages,
            native: None,
        }
    }

    /// Render the request with deferred tools loading natively, or — with
    /// `None` — the generic way ([`build_native_payload`]).
    #[must_use]
    pub fn with_native(mut self, native: Option<NativeRender>) -> Self {
        self.native = native;
        self
    }
}

impl super::body::BodySource for RequestSource {
    fn write_to(&self, out: &mut dyn std::io::Write) -> serde_json::Result<()> {
        let request = request(&self.cfg, &self.tools, &self.messages, self.native.as_ref());
        serde_json::to_writer(out, &request)
    }
}

/// Split `messages` into the top-level `instructions` and the `input` array
/// — the items as JSON trees, the tests' view of `items_of`.
#[must_use]
pub fn build_input(messages: &[ChatMessage]) -> (String, Vec<Value>) {
    let (instructions, items) = items_of(messages, None);
    (
        instructions,
        items
            .iter()
            .map(|item| serde_json::to_value(item).unwrap_or(Value::Null))
            .collect(),
    )
}

/// One `input` item, borrowed from the conversation.
#[derive(Debug, serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Item<'a> {
    Message {
        role: &'a str,
        content: Vec<Part<'a>>,
    },
    FunctionCall {
        call_id: &'a str,
        name: &'a str,
        /// The namespace a natively loaded tool was declared in.
        #[serde(skip_serializing_if = "Option::is_none")]
        namespace: Option<&'static str>,
        arguments: &'a str,
    },
    FunctionCallOutput {
        call_id: &'a str,
        output: Cow<'a, str>,
    },
    /// A `toolsearch` call, on a native request: the wire's own search.
    ToolSearchCall {
        call_id: &'a str,
        execution: &'static str,
        status: &'static str,
        arguments: Value,
    },
    /// What a native search loaded, declared.
    ToolSearchOutput {
        call_id: &'a str,
        execution: &'static str,
        status: &'static str,
        tools: Vec<Value>,
    },
    /// The companions a result named, declared after it.
    AdditionalTools {
        role: &'static str,
        tools: Vec<Value>,
    },
}

/// How a client-run search's items say who ran it.
const CLIENT_EXECUTION: &str = "client";
/// A finished search's status, the only one this app replays.
const COMPLETED: &str = "completed";

/// One content part of a `message` item.
#[derive(Debug, serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Part<'a> {
    InputText { text: Cow<'a, str> },
    InputImage { image_url: &'a str },
    OutputText { text: Cow<'a, str> },
}

/// Split `messages` into the top-level `instructions` and the `input` array.
///
/// System messages are **hoisted** (joined by a blank line, in order): the
/// Responses API has no system role in `input`, and a request without
/// `instructions` is refused.
fn items_of<'a>(
    messages: &'a [ChatMessage],
    native: Option<&NativeRender>,
) -> (String, Vec<Item<'a>>) {
    let mut instructions: Vec<&str> = Vec::new();
    let mut input = Vec::new();
    // What a round's searches say beyond their loads waits for the last of
    // its outputs, so nothing comes between two outputs of one round.
    let mut notes = Vec::new();
    for message in messages {
        if message.role != "tool" {
            input.append(&mut notes);
        }
        match message.role.as_str() {
            "system" | "developer" => {
                if let MessageContent::Text(text) = &message.content
                    && !text.is_empty()
                {
                    instructions.push(text);
                }
            }
            "tool" => {
                // A tool result is its own item, linked to the call by
                // `call_id` — there is no `role: "tool"` message here.
                let call_id = message.tool_call_id.as_deref().unwrap_or("");
                match native.and_then(|native| Some((native, native.load(call_id)?))) {
                    Some((native, Load::Search(names))) => {
                        input.push(Item::ToolSearchOutput {
                            call_id,
                            execution: CLIENT_EXECUTION,
                            status: COMPLETED,
                            tools: declared(native, names, true),
                        });
                        // The output carries no text, so what the answer
                        // says beyond what it loads is a note of its own.
                        if let Some(text) =
                            tool_search::native_answer(flatten_text(&message.content), names)
                        {
                            notes.push(Item::Message {
                                role: "developer",
                                content: vec![Part::InputText { text }],
                            });
                        }
                    }
                    Some((native, Load::Companions(names))) => {
                        input.push(Item::FunctionCallOutput {
                            call_id,
                            output: flatten_text(&message.content),
                        });
                        input.push(Item::AdditionalTools {
                            role: "developer",
                            tools: declared(native, names, false),
                        });
                    }
                    None => input.push(Item::FunctionCallOutput {
                        call_id,
                        output: flatten_text(&message.content),
                    }),
                }
            }
            "assistant" => {
                if let Some(content) = assistant_content(&message.content) {
                    input.push(Item::Message {
                        role: "assistant",
                        content,
                    });
                }
                // The calls the model made ride *after* the text it wrote,
                // which is the order they happened in.
                for call in &message.tool_calls {
                    input.push(call_item(call, native));
                }
            }
            role => input.push(Item::Message {
                role,
                content: user_content(&message.content),
            }),
        }
    }
    input.append(&mut notes);
    (instructions.join("\n\n"), input)
}

/// An assistant's call as its item: on a native request a `toolsearch` call
/// is the wire's own `tool_search_call`, and a call to a deferred tool names
/// the namespace its load declared it in.
fn call_item<'a>(call: &'a super::ToolCallSpec, native: Option<&NativeRender>) -> Item<'a> {
    let name = call.function.name.as_str();
    match native {
        Some(_) if name == tool_search::TOOL_SEARCH_TOOL_NAME => Item::ToolSearchCall {
            call_id: &call.id,
            execution: CLIENT_EXECUTION,
            status: COMPLETED,
            arguments: serde_json::from_str::<Value>(&call.function.arguments)
                .ok()
                .filter(Value::is_object)
                .unwrap_or_else(|| json!({})),
        },
        _ => Item::FunctionCall {
            call_id: &call.id,
            name,
            namespace: native
                .filter(|native| native.spec(name).is_some())
                .map(|_| tool_search::LOADED_NAMESPACE),
            arguments: &call.function.arguments,
        },
    }
}

/// The tools a load declares: `names`, whole, in the namespace a call to
/// them names ([`tool_search::LOADED_NAMESPACE`], codex's shape) — marked
/// `defer_loading` in a search's output, as the wire expects there. Empty
/// when the load found none.
fn declared(native: &NativeRender, names: &[String], deferred: bool) -> Vec<Value> {
    let tools: Vec<Value> = names
        .iter()
        .filter_map(|name| native.spec(name))
        .filter_map(|spec| responses_tool(&spec.value()))
        .map(|mut tool| {
            if deferred {
                tool["defer_loading"] = json!(true);
            }
            tool
        })
        .collect();
    if tools.is_empty() {
        return Vec::new();
    }
    vec![json!({
        "type": "namespace",
        "name": tool_search::LOADED_NAMESPACE,
        "description": "",
        "tools": tools,
    })]
}

/// A user-side message's content parts. Text is `input_text` and an image is
/// `input_image` carrying the `data:` URL directly — **not** the nested
/// `image_url: {url}` object Chat Completions uses.
fn user_content(content: &MessageContent) -> Vec<Part<'_>> {
    match content {
        MessageContent::Text(text) => vec![Part::InputText {
            text: Cow::Borrowed(text.as_str()),
        }],
        MessageContent::Parts(parts) => parts
            .iter()
            .map(|part| match part {
                ContentPart::Text { text, .. } => Part::InputText {
                    text: Cow::Borrowed(text.as_str()),
                },
                ContentPart::ImageUrl { image_url } => Part::InputImage {
                    image_url: &image_url.url,
                },
            })
            .collect(),
    }
}

/// An assistant message's content, or `None` when it said nothing (a round
/// that was only tool calls) — an empty `content` array is a 400 here, where
/// Chat Completions tolerates `""`.
fn assistant_content(content: &MessageContent) -> Option<Vec<Part<'_>>> {
    let text = flatten_text(content);
    (!text.is_empty()).then(|| vec![Part::OutputText { text }])
}

/// Flatten Chat Completions tool specs into the Responses shape: the
/// `function` object's fields are lifted to the top level beside
/// `type: "function"`, where Chat Completions nests them.
#[must_use]
pub fn responses_tools(tools: &[Value]) -> Vec<Value> {
    tools.iter().filter_map(responses_tool).collect()
}

/// One tool spec in the Responses shape ([`responses_tools`]).
fn responses_tool(spec: &Value) -> Option<Value> {
    let function = spec.get("function")?;
    let mut out = json!({
        "type": "function",
        "name": function.get("name")?.clone(),
        "parameters": function.get("parameters").cloned().unwrap_or(json!({})),
        // Every schema here has optional fields, so strict mode (which
        // demands each property be required) would refuse them all.
        "strict": false,
    });
    if let Some(description) = function.get("description") {
        out["description"] = description.clone();
    }
    Some(out)
}

/// A native request's tools: the loaded ones it offers — all but `toolcall`,
/// unless the conversation holds a call to it — with `toolsearch` as the
/// wire's own client-run `tool_search`, its description and parameters
/// kept. The deferred tools are not listed: a load declares them.
fn native_tools(tools: &[Value], native: &NativeRender) -> Vec<Value> {
    tools
        .iter()
        .filter(|spec| native.offers(spec))
        .filter_map(|spec| {
            if tool_search::spec_name(spec) != Some(tool_search::TOOL_SEARCH_TOOL_NAME) {
                return responses_tool(spec);
            }
            let function = spec.get("function")?;
            Some(json!({
                "type": "tool_search",
                "execution": CLIENT_EXECUTION,
                "description": function.get("description").cloned().unwrap_or(json!("")),
                "parameters": function.get("parameters").cloned().unwrap_or(json!({})),
            }))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// The event stream
// ---------------------------------------------------------------------------

/// What one `data:` frame of a Responses stream means. The vocabulary is
/// event-typed rather than delta-shaped: the frame names what happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResponseEvent {
    /// A message of the reply **opened**. A response may hold several, such as
    /// an answer and where the work stands, and each is words of its own.
    MessageOpened,
    /// Reply text to show.
    Text(String),
    /// Reasoning summary text (the model's own summary of its thinking).
    Reasoning(String),
    /// What a model that declines says of it, apart from the reply: the next
    /// piece…
    Refusal(String),
    /// …and the whole of it at the end, which is all that a server sends that
    /// streams no pieces.
    Refused(String),
    /// A `function_call` item **opened** — the first moment its name is
    /// known, so a call being generated can be named and previewed while its
    /// arguments stream (`docs/tools/write-streaming.md`). `slot` is the item's
    /// `output_index`, which every later frame of the call repeats — `None`
    /// when the frame left it out, for [`ToolStreams`] to key by order.
    ToolOpened { slot: Option<usize>, name: String },
    /// A piece of a tool call's arguments being *generated*, under its
    /// item's `output_index` — counted so the tally ticks while the call is
    /// produced, and previewed for a `write`.
    ToolFragment { slot: Option<usize>, delta: String },
    /// A tool call the model finished asking for, under its `output_index`.
    ToolCall {
        slot: Option<usize>,
        call: ToolCallRequest,
    },
    /// The stream finished; the round's usage, when the frame carried one.
    Completed {
        usage: Option<TokenUsage>,
        status: Option<String>,
        /// Why an **incomplete** response stopped short —
        /// `incomplete_details.reason`, `max_output_tokens` or
        /// `content_filter` — which the bare `incomplete` status does not
        /// say (`docs/llm/unfinished-replies.md`). `None` for a finished one.
        reason: Option<String>,
    },
    /// The server failed the response in-band.
    Failed(String),
    /// A frame this client has no use for (there are many).
    Ignored,
}

/// Classify one `data:` payload.
#[must_use]
pub fn parse_event(data: &str) -> ResponseEvent {
    let Ok(value) = serde_json::from_str::<Value>(data) else {
        return ResponseEvent::Ignored;
    };
    let kind = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let said = |field: &str| {
        value
            .get(field)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let delta = || said("delta");
    // The item's slot in the response's output, which every frame about it
    // repeats — `None` when a frame leaves it out, which the drain's
    // `ToolStreams` keys by the stream's order instead.
    let slot = || {
        value
            .get("output_index")
            .and_then(Value::as_u64)
            .and_then(|index| usize::try_from(index).ok())
    };
    match kind {
        "response.output_text.delta" => ResponseEvent::Text(delta()),
        // Both spellings occur: models that stream a *summary* of their
        // reasoning, and models that stream the reasoning text itself.
        "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
            ResponseEvent::Reasoning(delta())
        }
        "response.refusal.delta" => ResponseEvent::Refusal(delta()),
        "response.refusal.done" => ResponseEvent::Refused(said("refusal")),
        "response.function_call_arguments.delta" => ResponseEvent::ToolFragment {
            slot: slot(),
            delta: delta(),
        },
        "response.output_item.added" => value
            .get("item")
            .and_then(|item| {
                let name = match item.get("type").and_then(Value::as_str)? {
                    "message" => return Some(ResponseEvent::MessageOpened),
                    "function_call" => item.get("name").and_then(Value::as_str)?,
                    "tool_search_call" if is_client_run(item) => tool_search::TOOL_SEARCH_TOOL_NAME,
                    _ => return None,
                };
                Some(ResponseEvent::ToolOpened {
                    slot: slot(),
                    name: name.to_string(),
                })
            })
            .unwrap_or(ResponseEvent::Ignored),
        "response.output_item.done" => {
            value
                .get("item")
                .and_then(function_call_of)
                .map_or(ResponseEvent::Ignored, |call| ResponseEvent::ToolCall {
                    slot: slot(),
                    call,
                })
        }
        "response.completed" | "response.incomplete" => {
            let response = value.get("response");
            let text = |field: Option<&Value>| field.and_then(Value::as_str).map(str::to_string);
            ResponseEvent::Completed {
                usage: response.and_then(parse_usage),
                status: text(response.and_then(|r| r.get("status"))),
                reason: text(
                    response
                        .and_then(|r| r.get("incomplete_details"))
                        .and_then(|d| d.get("reason")),
                ),
            }
        }
        "response.failed" | "error" => ResponseEvent::Failed(failure_message(&value, data)),
        _ => ResponseEvent::Ignored,
    }
}

/// The calls one Responses round streams, and what each has already sent —
/// so every [`ToolCallFragment`] names its call by one key, and a finished
/// item streams only what no earlier frame did: its name when the item never
/// announced its opening, its arguments when none of them streamed as deltas
/// (`docs/tools/write-streaming.md`). The preview gets the whole call either way,
/// and the tally counts each part of it exactly once.
///
/// A call's frames are keyed by their `output_index`. The field is the
/// server's to send, and a stream produces its output items one at a time,
/// so a frame without it opens a new call when it opens one, and otherwise
/// belongs to the call still open — or, when every earlier call has
/// finished, starts a new one.
#[derive(Debug, Default)]
pub struct ToolStreams {
    calls: Vec<StreamedCall>,
}

/// What one call of a [`ToolStreams`] round has sent so far.
#[derive(Debug)]
struct StreamedCall {
    /// The [`ToolCallFragment::index`] its pieces carry.
    key: usize,
    /// Its tool's wire name, once a frame named it.
    name: String,
    named: bool,
    /// Some of its arguments streamed as deltas.
    streamed: bool,
    /// Its `output_item.done` landed.
    finished: bool,
}

impl ToolStreams {
    /// A call's item opened, naming its tool: the piece naming it, or `None`
    /// when the name is empty or was already sent.
    pub fn opened(&mut self, slot: Option<usize>, name: &str) -> Option<ToolCallFragment> {
        let at = self.position(slot, false);
        let call = &mut self.calls[at];
        if name.is_empty() || call.named {
            return None;
        }
        call.named = true;
        call.name = name.to_string();
        Some(ToolCallFragment {
            index: call.key,
            name: name.to_string(),
            arguments: String::new(),
        })
    }

    /// A piece of a call's arguments.
    pub fn fragment(&mut self, slot: Option<usize>, delta: String) -> ToolCallFragment {
        let at = self.position(slot, true);
        let call = &mut self.calls[at];
        call.streamed = true;
        ToolCallFragment {
            index: call.key,
            name: String::new(),
            arguments: delta,
        }
    }

    /// A call finished: the piece carrying whatever of it no earlier frame
    /// sent, or `None` when they all did.
    pub fn finished(
        &mut self,
        slot: Option<usize>,
        request: &ToolCallRequest,
    ) -> Option<ToolCallFragment> {
        let at = self.position(slot, true);
        let call = &mut self.calls[at];
        let name = if call.named {
            String::new()
        } else {
            request.name.clone()
        };
        let arguments = if call.streamed {
            String::new()
        } else {
            request.arguments.clone()
        };
        call.named = true;
        if call.name.is_empty() {
            call.name.clone_from(&request.name);
        }
        call.streamed = true;
        call.finished = true;
        (!name.is_empty() || !arguments.is_empty()).then_some(ToolCallFragment {
            index: call.key,
            name,
            arguments,
        })
    }

    /// The call the model was still writing when the stream stopped — one
    /// that opened or streamed but whose `output_item.done` never came — by
    /// its tool's name, empty when no frame named it. The output cap stopping
    /// a response mid-call is what leaves one: the round then has no call to
    /// run, and the continuation says one was cut off
    /// (`docs/llm/unfinished-replies.md`).
    #[must_use]
    pub fn unfinished(&self) -> Option<String> {
        self.calls
            .iter()
            .find(|call| !call.finished)
            .map(|call| call.name.clone())
    }

    /// The call a frame belongs to, made when new: the one its `slot` names;
    /// with none, the call still open when the frame `continues` one, else a
    /// fresh call keyed past every other.
    fn position(&mut self, slot: Option<usize>, continues: bool) -> usize {
        let found = match slot {
            Some(key) => self.calls.iter().position(|call| call.key == key),
            None if continues => self.calls.iter().rposition(|call| !call.finished),
            None => None,
        };
        if let Some(at) = found {
            return at;
        }
        let key = slot.unwrap_or_else(|| {
            self.calls
                .iter()
                .map(|call| call.key.saturating_add(1))
                .max()
                .unwrap_or(0)
        });
        self.calls.push(StreamedCall {
            key,
            name: String::new(),
            named: false,
            streamed: false,
            finished: false,
        });
        self.calls.len() - 1
    }
}

/// Whether a `tool_search_call` item is one this app runs: a native
/// request declares only a client-run search.
fn is_client_run(item: &Value) -> bool {
    item.get("execution").and_then(Value::as_str) == Some(CLIENT_EXECUTION)
}

/// One completed client-run `tool_search_call` as the `toolsearch` call it
/// is (`docs/tools/tool-search.md` *Per wire*): its arguments, an
/// object on this wire, become the JSON text every call carries.
fn tool_search_call_of(item: &Value) -> Option<ToolCallRequest> {
    if item.get("type").and_then(Value::as_str)? != "tool_search_call" || !is_client_run(item) {
        return None;
    }
    let arguments = match item.get("arguments") {
        Some(Value::String(text)) => text.clone(),
        Some(object @ Value::Object(_)) => object.to_string(),
        _ => "{}".to_string(),
    };
    Some(ToolCallRequest {
        id: item
            .get("call_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        name: tool_search::TOOL_SEARCH_TOOL_NAME.to_string(),
        arguments,
    })
}

/// One completed `function_call` output item as a [`ToolCallRequest`] — or
/// a client-run `tool_search_call`, as a `toolsearch` call — or `None` for
/// any other item type (a finished message, a reasoning block).
fn function_call_of(item: &Value) -> Option<ToolCallRequest> {
    if item.get("type").and_then(Value::as_str)? != "function_call" {
        return tool_search_call_of(item);
    }
    let name = item.get("name").and_then(Value::as_str)?.to_string();
    Some(ToolCallRequest {
        // `call_id` is the key a `function_call_output` links back with; the
        // item's own `id` is a different (and, with `store: false`,
        // uninteresting) thing.
        id: item
            .get("call_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        name,
        arguments: item
            .get("arguments")
            .and_then(Value::as_str)
            .unwrap_or("{}")
            .to_string(),
    })
}

/// The message out of a failure frame, however it is nested. Falls back to the
/// whole payload rather than reporting an empty reason.
fn failure_message(value: &Value, data: &str) -> String {
    let error = value
        .get("response")
        .and_then(|r| r.get("error"))
        .or_else(|| value.get("error"));
    error
        .and_then(|e| {
            e.get("message")
                .and_then(Value::as_str)
                .or_else(|| e.as_str())
        })
        // OpenAI's own `error` event names its message at the top level, as
        // does the frame xAI can open a stream with (`docs/providers/xai.md`).
        .or_else(|| value.get("message").and_then(Value::as_str))
        .filter(|m| !m.trim().is_empty())
        .map_or_else(|| data.to_string(), str::to_string)
}

/// The round's token usage out of a completed response. The Responses API
/// names its counts differently from Chat Completions —
/// `input_tokens`/`output_tokens` rather than `prompt_tokens`/
/// `completion_tokens` — with the cache and reasoning detail nested the same
/// way.
fn parse_usage(response: &Value) -> Option<TokenUsage> {
    let usage = response.get("usage")?;
    let count = |value: Option<&Value>| value.and_then(Value::as_u64).unwrap_or(0);
    Some(TokenUsage {
        input: count(usage.get("input_tokens")),
        output: count(usage.get("output_tokens")),
        cached: count(
            usage
                .get("input_tokens_details")
                .and_then(|d| d.get("cached_tokens")),
        ),
        // Reported beside `cached_tokens` on this API, where chat completions
        // leaves it to Anthropic-style aliases.
        cache_write: count(
            usage
                .get("input_tokens_details")
                .and_then(|d| d.get("cache_write_tokens")),
        ),
        reasoning: count(
            usage
                .get("output_tokens_details")
                .and_then(|d| d.get("reasoning_tokens")),
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::tool_search::{NativeLevel, NativeRender};
    use crate::llm::{ImageUrl, ToolCallSpec};

    fn user(text: &str) -> ChatMessage {
        ChatMessage::user(text)
    }

    // --- the request body ---

    #[test]
    fn the_payload_carries_the_three_fields_this_backend_refuses_to_do_without() {
        let cfg = ModelConfig::fallback();
        let payload = build_payload(&cfg, &[], &[user("hi")]);
        // Each of these is a 400 that does not say which one is missing.
        assert_eq!(payload["store"], json!(false));
        assert_eq!(payload["stream"], json!(true));
        assert!(payload.get("instructions").is_some(), "always present");
        // And none of Chat Completions' own field names survive.
        assert!(payload.get("messages").is_none());
        assert!(payload.get("stream_options").is_none());
    }

    #[test]
    fn the_system_prompt_is_hoisted_into_instructions() {
        let messages = vec![
            ChatMessage::system("be helpful"),
            user("hi"),
            ChatMessage::system("also be brief"),
        ];
        let (instructions, input) = build_input(&messages);
        assert_eq!(instructions, "be helpful\n\nalso be brief");
        assert_eq!(input.len(), 1, "no system item survives in the input array");
        assert_eq!(input[0]["role"], "user");
    }

    #[test]
    fn user_text_is_an_input_text_part() {
        // `text` (the Chat Completions spelling) is refused here.
        let (_, input) = build_input(&[user("hello")]);
        assert_eq!(input[0]["type"], "message");
        assert_eq!(input[0]["content"][0]["type"], "input_text");
        assert_eq!(input[0]["content"][0]["text"], "hello");
    }

    #[test]
    fn an_image_part_becomes_a_flat_input_image_url() {
        // Chat Completions nests `image_url: {url}`; here the URL is the value.
        let message = ChatMessage {
            role: "user".to_string(),
            content: MessageContent::Parts(vec![
                ContentPart::text("look"),
                ContentPart::ImageUrl {
                    image_url: ImageUrl {
                        url: "data:image/png;base64,AAA".into(),
                    },
                },
            ]),
            tool_calls: Vec::new(),
            tool_call_id: None,
        };
        let (_, input) = build_input(&[message]);
        let parts = input[0]["content"].as_array().unwrap();
        assert_eq!(parts[0]["type"], "input_text");
        assert_eq!(parts[1]["type"], "input_image");
        assert_eq!(parts[1]["image_url"], "data:image/png;base64,AAA");
    }

    #[test]
    fn a_tool_round_becomes_a_function_call_item_and_its_output_item() {
        let assistant = ChatMessage {
            role: "assistant".to_string(),
            content: MessageContent::Text("running it".into()),
            tool_calls: vec![ToolCallSpec::function(
                "call_1",
                "bash",
                r#"{"command":"ls"}"#,
            )],
            tool_call_id: None,
        };
        let result = ChatMessage {
            role: "tool".to_string(),
            content: MessageContent::Text("a.txt".into()),
            tool_calls: Vec::new(),
            tool_call_id: Some("call_1".to_string()),
        };
        let (_, input) = build_input(&[user("ls"), assistant, result]);
        assert_eq!(input.len(), 4, "user, assistant text, the call, its output");
        assert_eq!(input[1]["type"], "message");
        assert_eq!(input[1]["content"][0]["type"], "output_text");
        assert_eq!(input[2]["type"], "function_call");
        assert_eq!(input[2]["call_id"], "call_1");
        assert_eq!(input[2]["name"], "bash");
        assert_eq!(input[2]["arguments"], r#"{"command":"ls"}"#);
        assert_eq!(input[3]["type"], "function_call_output");
        assert_eq!(input[3]["call_id"], "call_1");
        assert_eq!(input[3]["output"], "a.txt");
    }

    #[test]
    fn an_assistant_round_that_only_called_tools_carries_no_empty_message() {
        // An empty `content` array is a 400 here, where Chat Completions
        // tolerates `""`.
        let assistant = ChatMessage {
            role: "assistant".to_string(),
            content: MessageContent::Text(String::new().into()),
            tool_calls: vec![ToolCallSpec::function("c", "bash", "{}")],
            tool_call_id: None,
        };
        let (_, input) = build_input(&[assistant]);
        assert_eq!(input.len(), 1);
        assert_eq!(input[0]["type"], "function_call");
    }

    #[test]
    fn tool_specs_are_flattened_out_of_their_function_object() {
        let specs = crate::llm::tools::tool_specs();
        let flat = responses_tools(&specs);
        assert_eq!(flat.len(), specs.len());
        assert_eq!(flat[0]["type"], "function");
        assert_eq!(
            flat[0]["name"],
            crate::llm::tools::SHELL_TOOL,
            "the native launcher name is top-level now"
        );
        assert!(flat[0].get("function").is_none(), "and never nested");
        assert!(flat[0]["parameters"].is_object());
        assert_eq!(flat[0]["strict"], json!(false));
    }

    #[test]
    fn a_provider_drops_the_fields_its_server_refuses_here_too() {
        // `drop_params` is the provider's, whatever its wire
        // (docs/providers/user-providers.md).
        let mut cfg = ModelConfig::fallback();
        cfg.cache_key = Some("k".to_string());
        cfg.drop_params = vec!["prompt_cache_key".to_string(), "model".to_string()];
        let payload = build_payload(&cfg, &[], &[user("hi")]);
        assert!(payload.get("prompt_cache_key").is_none(), "{payload}");
        assert_eq!(payload["model"], json!("gpt-4o-mini"), "never dropped");
    }

    #[test]
    fn offering_tools_asks_for_parallel_calls_and_omitting_them_sends_neither_field() {
        let cfg = ModelConfig::fallback();
        let with = build_payload(&cfg, &crate::llm::tools::tool_specs(), &[user("hi")]);
        assert_eq!(with["tool_choice"], "auto");
        assert_eq!(with["parallel_tool_calls"], json!(true));
        let without = build_payload(&cfg, &[], &[user("hi")]);
        assert!(without.get("tools").is_none());
        assert!(without.get("tool_choice").is_none());
    }

    #[test]
    fn the_thinking_mode_rides_as_a_reasoning_effort() {
        use crate::llm::{ReasoningEffort, ThinkingMode};
        let mut cfg = ModelConfig::fallback();
        cfg.thinking = Some(ThinkingMode::Effort(ReasoningEffort::High));
        let payload = build_payload(&cfg, &[], &[user("hi")]);
        assert_eq!(payload["reasoning"]["effort"], "high");
        assert_eq!(payload["reasoning"]["summary"], "auto");
        // `Off` sends no reasoning field at all: this API has no
        // `enabled: false`, and inventing one is a 400.
        cfg.thinking = Some(ThinkingMode::Off);
        assert!(
            build_payload(&cfg, &[], &[user("hi")])
                .get("reasoning")
                .is_none()
        );
    }

    #[test]
    fn ultra_goes_to_the_chatgpt_backend_as_max() {
        // Its API answers the word with a 400, so a request still carrying it
        // asks for `max`, which every model that lists it lists too
        // (docs/llm/ultra.md). Any other server that lists the level is one
        // that takes it.
        use crate::llm::{AuthScheme, ReasoningEffort, ThinkingMode};
        let sent = |auth, effort| {
            let cfg = ModelConfig {
                auth,
                thinking: Some(ThinkingMode::Effort(effort)),
                ..ModelConfig::fallback()
            };
            build_payload(&cfg, &[], &[user("hi")])["reasoning"]["effort"].clone()
        };
        let chatgpt = AuthScheme::ChatGptCodex;
        assert_eq!(sent(chatgpt, ReasoningEffort::Ultra), "max");
        assert_eq!(sent(chatgpt, ReasoningEffort::Max), "max");
        assert_eq!(sent(chatgpt, ReasoningEffort::XHigh), "xhigh");
        assert_eq!(sent(AuthScheme::ApiKey, ReasoningEffort::Ultra), "ultra");
    }

    #[test]
    fn meta_limits_output_by_model_and_keeps_the_session_cache_and_effort() {
        use crate::llm::reasoning::{ReasoningEffort, ThinkingMode};
        let mut cfg = ModelConfig {
            provider_id: "meta".into(),
            cache_key: Some("session".into()),
            thinking: Some(ThinkingMode::Effort(ReasoningEffort::High)),
            ..ModelConfig::default()
        };
        for (id, limit) in [
            ("muse-ember-1.1", 524_288),
            ("muse-spark-1.3", 131_072),
            ("muse-wonder-1.0", 131_072),
        ] {
            cfg.model = id.into();
            let body = build_payload(&cfg, &[], &[user("hi")]);
            assert_eq!(body["max_output_tokens"], limit);
            assert_eq!(body["reasoning"], json!({"effort":"high","summary":"auto"}));
            assert_eq!(body["prompt_cache_key"], "session");
            assert_eq!(body["store"], false);
        }
        cfg.extra_body
            .insert("max_output_tokens".into(), json!(512));
        assert_eq!(build_payload(&cfg, &[], &[])["max_output_tokens"], 512);
        cfg.extra_body.clear();
        cfg.provider_id = "other".into();
        assert!(
            build_payload(&cfg, &[], &[])
                .get("max_output_tokens")
                .is_none()
        );
    }

    /// A config whose requests go to xAI's API (`docs/providers/xai.md`).
    fn xai() -> ModelConfig {
        let mut cfg = ModelConfig::fallback();
        cfg.auth = crate::llm::AuthScheme::XaiGrok;
        cfg.api_base = "https://api.x.ai/v1".to_string();
        cfg
    }

    #[test]
    fn off_on_xai_s_api_is_an_explicit_none_effort() {
        // Elsewhere `Off` is no field at all, which on grok-4.3 would leave it
        // reasoning at its default. xAI offers Off only on a model whose
        // ladder lists `none`, so the `none` is always one it accepts.
        use crate::llm::{ReasoningEffort, ThinkingMode};
        let mut cfg = xai();
        cfg.thinking = Some(ThinkingMode::Off);
        let payload = build_payload(&cfg, &[], &[user("hi")]);
        assert_eq!(payload["reasoning"], json!({"effort": "none"}));
        // An effort rides as it does everywhere.
        cfg.thinking = Some(ThinkingMode::Effort(ReasoningEffort::XHigh));
        let payload = build_payload(&cfg, &[], &[user("hi")]);
        assert_eq!(
            payload["reasoning"],
            json!({"effort": "xhigh", "summary": "auto"})
        );
        // A model with no ladder carries no reasoning field.
        cfg.thinking = None;
        assert!(
            build_payload(&cfg, &[], &[user("hi")])
                .get("reasoning")
                .is_none()
        );
        // And no `include`: reasoning is replayed on no provider, so asking
        // for its encrypted form would only download it.
        assert!(
            build_payload(&cfg, &[], &[user("hi")])
                .get("include")
                .is_none()
        );
    }

    #[test]
    fn a_request_to_xai_s_api_drops_the_schema_keywords_it_refuses() {
        // `pattern` and `format` break the grammar xAI's `/responses` builds
        // for a tool call's arguments — and an MCP server's schemas often
        // carry them.
        let tools = vec![json!({"type": "function", "function": {
            "name": "fetch",
            "description": "Fetch a page.",
            "parameters": {"type": "object", "properties": {
                "url": {"type": "string", "format": "uri"},
                "pattern": {"type": "string", "pattern": "^a"},
            }},
        }})];
        let payload = build_payload(&xai(), &tools, &[user("hi")]);
        assert_eq!(
            payload["tools"][0]["parameters"],
            json!({"type": "object", "properties": {
                "url": {"type": "string"},
                "pattern": {"type": "string"},
            }})
        );
        assert_eq!(payload["tools"][0]["name"], "fetch");
        // Any other provider's request carries the schema as written.
        let plain = build_payload(&ModelConfig::fallback(), &tools, &[user("hi")]);
        assert_eq!(
            plain["tools"][0]["parameters"]["properties"]["url"]["format"],
            "uri"
        );
    }

    // --- native tool search (docs/tools/tool-search.md *Per wire*) ---

    fn chatgpt() -> ModelConfig {
        let mut cfg = ModelConfig::fallback();
        cfg.model = "gpt-5.5".to_string();
        cfg.api_base = "https://chatgpt.com/backend-api/codex".to_string();
        cfg.wire_api = crate::llm::WireApi::Responses;
        cfg
    }

    fn spec(name: &str) -> Value {
        crate::llm::tools::function_spec(
            name,
            &format!("The {name} tool."),
            json!({"type": "object", "properties": {}}),
        )
    }

    fn calls(calls: &[(&str, &str, &str)]) -> ChatMessage {
        ChatMessage::assistant_tool_calls(
            "",
            calls
                .iter()
                .map(|(id, name, arguments)| ToolCallSpec::function(*id, *name, *arguments))
                .collect(),
        )
    }

    fn result(id: &str, text: &str) -> ChatMessage {
        ChatMessage::tool_result(id, text)
    }

    fn native(messages: &[ChatMessage], deferred: Vec<Value>, level: NativeLevel) -> NativeRender {
        let catalog = std::sync::Arc::new(tool_search::Catalog::new(deferred));
        NativeRender::derive(messages, &catalog, level).expect("something is deferred")
    }

    /// What a `select:` search over `deferred` answers the model with.
    fn search_answer(deferred: &[Value], names: &str) -> String {
        let call = ToolCallRequest {
            id: "x".to_string(),
            name: tool_search::TOOL_SEARCH_TOOL_NAME.to_string(),
            arguments: format!(r#"{{"query":"select:{names}"}}"#),
        };
        tool_search::run_tool_search(
            &tool_search::Catalog::new(deferred.to_vec()),
            &mut tool_search::LoadedTools::default(),
            &call,
        )
        .context_text()
        .to_string()
    }

    /// A deferred tool's definition as a load declares it.
    fn definition(name: &str, deferred: bool) -> Value {
        let mut tool = json!({
            "type": "function",
            "name": name,
            "description": format!("The {name} tool."),
            "parameters": {"type": "object", "properties": {}},
            "strict": false,
        });
        if deferred {
            tool["defer_loading"] = json!(true);
        }
        tool
    }

    fn in_namespace(tools: Vec<Value>) -> Value {
        json!({"type": "namespace", "name": "functions", "description": "", "tools": tools})
    }

    #[test]
    fn a_native_request_offers_the_wires_own_search_and_no_toolcall() {
        let eager = vec![
            spec("bash"),
            tool_search::tool_search_spec(),
            tool_search::tool_call_spec(),
        ];
        let messages = vec![user("hi")];
        let native = native(
            &messages,
            vec![spec("mcp__gh__list_issues")],
            NativeLevel::Full,
        );
        let payload = build_native_payload(&chatgpt(), &eager, &messages, &native);
        let tools = payload["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 2, "{tools:?}");
        assert_eq!(tools[0]["name"], "bash");
        let search = tool_search::tool_search_spec();
        assert_eq!(
            tools[1],
            json!({
                "type": "tool_search",
                "execution": "client",
                "description": search["function"]["description"],
                "parameters": search["function"]["parameters"],
            })
        );
        assert_eq!(payload["tool_choice"], "auto");
    }

    #[test]
    fn a_native_search_round_trips_as_the_wires_own_items() {
        let deferred = vec![spec("mcp__gh__list_issues"), spec("mcp__gh__get_issue")];
        let answer = search_answer(&deferred, "mcp__gh__list_issues");
        let messages = vec![
            user("Which issues are open?"),
            calls(&[(
                "call_1",
                tool_search::TOOL_SEARCH_TOOL_NAME,
                r#"{"query":"select:mcp__gh__list_issues"}"#,
            )]),
            result("call_1", &answer),
            calls(&[
                ("call_2", "mcp__gh__list_issues", r#"{"repo":"a"}"#),
                ("call_3", "bash", r#"{"command":"ls"}"#),
            ]),
            result("call_2", "[]"),
            result("call_3", "a.txt"),
        ];
        let native = native(&messages, deferred, NativeLevel::Full);
        let payload = build_native_payload(
            &chatgpt(),
            &[tool_search::tool_search_spec()],
            &messages,
            &native,
        );
        let input = payload["input"].as_array().unwrap();
        assert_eq!(
            input[1],
            json!({
                "type": "tool_search_call",
                "call_id": "call_1",
                "execution": "client",
                "status": "completed",
                "arguments": {"query": "select:mcp__gh__list_issues"},
            })
        );
        assert_eq!(
            input[2],
            json!({
                "type": "tool_search_output",
                "call_id": "call_1",
                "execution": "client",
                "status": "completed",
                "tools": [in_namespace(vec![definition("mcp__gh__list_issues", true)])],
            })
        );
        // The output has no text, so that the load lasts is said after it.
        assert_eq!(input[3], developer_note(STAYS_LOADED));
        // A loaded tool is called in the namespace its load declared it in;
        // an eager one as it always was.
        assert_eq!(
            input[4],
            json!({
                "type": "function_call",
                "call_id": "call_2",
                "name": "mcp__gh__list_issues",
                "namespace": "functions",
                "arguments": r#"{"repo":"a"}"#,
            })
        );
        assert!(input[5].get("namespace").is_none(), "{}", input[5]);
        assert_eq!(input[6]["type"], "function_call_output");
        assert_eq!(input[6]["call_id"], "call_2");
    }

    /// A round's outputs stay together: what its searches say beyond their
    /// loads waits for the last of them, so no message comes between two
    /// outputs of one round.
    #[test]
    fn what_a_native_search_says_follows_its_rounds_last_output() {
        let deferred = vec![spec("mcp__gh__list_issues")];
        let answer = search_answer(&deferred, "mcp__gh__list_issues");
        let messages = vec![
            calls(&[
                (
                    "call_1",
                    tool_search::TOOL_SEARCH_TOOL_NAME,
                    r#"{"query":"select:mcp__gh__list_issues"}"#,
                ),
                ("call_2", "bash", r#"{"command":"ls"}"#),
            ]),
            result("call_1", &answer),
            result("call_2", "a.txt"),
            user("Go on."),
        ];
        let native = native(&messages, deferred, NativeLevel::Full);
        let mut messages = messages;
        let order = |messages: &[ChatMessage]| -> Vec<String> {
            let payload = build_native_payload(&chatgpt(), &[], messages, &native);
            let input = payload["input"].as_array().unwrap();
            input
                .iter()
                .map(|item| match item["type"].as_str() {
                    Some("message") => item["role"].as_str().unwrap_or("?").to_string(),
                    kind => kind.unwrap_or("?").to_string(),
                })
                .collect()
        };
        let mut expected = vec![
            "tool_search_call",
            "function_call",
            "tool_search_output",
            "function_call_output",
            "developer",
            "user",
        ];
        assert_eq!(order(&messages), expected);
        // The same when the round is the last thing the request carries.
        messages.pop();
        expected.pop();
        assert_eq!(order(&messages), expected);
    }

    /// What closes the answer that loaded one tool.
    const STAYS_LOADED: &str = "This tool is now loaded and stays in context. Call it whenever \
                                you need it, in later turns too; do not load it again.";

    /// A developer message carrying `text`, as the wire reads one.
    fn developer_note(text: &str) -> Value {
        json!({
            "type": "message",
            "role": "developer",
            "content": [{"type": "input_text", "text": text}],
        })
    }

    #[test]
    fn a_native_search_that_loaded_nothing_still_says_why() {
        let deferred = vec![spec("mcp__gh__list_issues")];
        let answer = search_answer(&deferred, "mcp__gh__list_isues");
        let messages = vec![
            calls(&[(
                "call_1",
                tool_search::TOOL_SEARCH_TOOL_NAME,
                r#"{"query":"select:mcp__gh__list_isues"}"#,
            )]),
            result("call_1", &answer),
        ];
        let native = native(&messages, deferred, NativeLevel::Full);
        let payload = build_native_payload(&chatgpt(), &[], &messages, &native);
        let input = payload["input"].as_array().unwrap();
        assert_eq!(input[1]["type"], "tool_search_output");
        assert_eq!(input[1]["tools"], json!([]));
        // The output has no text of its own, so the answer follows it: the
        // model learns the name was wrong and which ones are near it.
        assert!(
            answer.contains("Nearest names: mcp__gh__list_issues"),
            "{answer}"
        );
        assert_eq!(input[2], developer_note(&answer));
        assert_eq!(input.len(), 3, "{input:?}");
    }

    #[test]
    fn one_step_down_a_search_for_a_companion_says_to_call_it_directly() {
        let deferred = vec![spec("bashsend"), spec("mcp__gh__get_issue")];
        let answer = search_answer(&deferred, "bashsend");
        let messages = vec![
            calls(&[(
                "call_1",
                tool_search::TOOL_SEARCH_TOOL_NAME,
                r#"{"query":"select:bashsend"}"#,
            )]),
            result("call_1", &answer),
        ];
        let render = native(&messages, deferred, NativeLevel::SearchOnly);
        let payload = build_native_payload(&chatgpt(), &[], &messages, &render);
        let input = payload["input"].as_array().unwrap();
        // The companion rides whole one step down, so the output declares
        // nothing, and the note says what is callable.
        assert_eq!(input[1]["tools"], json!([]));
        assert_eq!(
            input[2],
            developer_note(&format!(
                "Loaded 1 tool: bashsend. Call it directly.\n{STAYS_LOADED}"
            ))
        );
    }

    #[test]
    fn a_native_search_says_which_names_it_missed_beside_what_it_loaded() {
        let deferred = vec![spec("mcp__gh__list_issues"), spec("mcp__gh__get_issue")];
        let answer = search_answer(&deferred, "mcp__gh__list_issues,mcp__gh__close_issue");
        let messages = vec![
            calls(&[(
                "call_1",
                tool_search::TOOL_SEARCH_TOOL_NAME,
                r#"{"query":"select:mcp__gh__list_issues,mcp__gh__close_issue"}"#,
            )]),
            result("call_1", &answer),
        ];
        let native = native(&messages, deferred, NativeLevel::SearchOnly);
        let payload = build_native_payload(&chatgpt(), &[], &messages, &native);
        let input = payload["input"].as_array().unwrap();
        assert_eq!(
            input[1]["tools"],
            json!([in_namespace(vec![definition("mcp__gh__list_issues", true)])])
        );
        // Only the notes: the schemas are the output's, and the bridge's
        // advice to call through `toolcall` is not this wire's.
        let note = input[2]["content"][0]["text"].as_str().unwrap();
        assert!(
            note.starts_with(&format!(
                "{STAYS_LOADED}\nNo deferred tool is named \"mcp__gh__close_issue\"."
            )),
            "{note}"
        );
        assert!(!note.contains("<function"), "{note}");
        assert!(!note.contains(tool_search::TOOL_CALL_TOOL_NAME), "{note}");
        assert_eq!(input[2]["role"], "developer");
    }

    #[test]
    fn a_result_naming_a_companion_declares_it_after_its_output() {
        let deferred = vec![spec("bashsend"), spec("bashwait"), spec("bashkill")];
        let running = "[Still running as session 7: bashsend types into it, bashwait waits \
                       for more, bashkill stops it.]";
        let messages = vec![
            calls(&[("call_1", "bash", r#"{"command":"npm run dev"}"#)]),
            result("call_1", running),
        ];
        let full = native(&messages, deferred.clone(), NativeLevel::Full);
        let payload = build_native_payload(&chatgpt(), &[], &messages, &full);
        let input = payload["input"].as_array().unwrap();
        assert_eq!(input.len(), 3, "{input:?}");
        assert_eq!(input[1]["type"], "function_call_output");
        assert_eq!(
            input[2],
            json!({
                "type": "additional_tools",
                "role": "developer",
                "tools": [in_namespace(vec![
                    definition("bashkill", false),
                    definition("bashsend", false),
                    definition("bashwait", false),
                ])],
            })
        );
        // One step down, nothing follows the output.
        let search_only = native(&messages, deferred, NativeLevel::SearchOnly);
        let payload = build_native_payload(&chatgpt(), &[], &messages, &search_only);
        assert_eq!(payload["input"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn one_step_down_a_call_to_a_companion_names_no_namespace() {
        let deferred = vec![spec("bashsend"), spec("mcp__gh__get_issue")];
        let messages = vec![
            calls(&[
                ("call_1", "bashsend", r#"{"session_id":"7","text":"y"}"#),
                ("call_2", "mcp__gh__get_issue", "{}"),
            ]),
            result("call_1", "ok"),
            result("call_2", "issue 7"),
        ];
        let full = native(&messages, deferred.clone(), NativeLevel::Full);
        let payload = build_native_payload(&chatgpt(), &[], &messages, &full);
        assert_eq!(
            payload["input"][0]["namespace"],
            tool_search::LOADED_NAMESPACE
        );
        // One step down the companion is an ordinary function tool, and the
        // MCP tool is still loaded into the namespace.
        let search_only = native(&messages, deferred, NativeLevel::SearchOnly);
        let payload = build_native_payload(&chatgpt(), &[], &messages, &search_only);
        assert_eq!(payload["input"][0]["name"], "bashsend");
        assert_eq!(payload["input"][0].get("namespace"), None);
        assert_eq!(
            payload["input"][1]["namespace"],
            tool_search::LOADED_NAMESPACE
        );
    }

    #[test]
    fn a_native_request_keeps_toolcall_while_the_conversation_holds_a_call_to_it() {
        let eager = vec![
            tool_search::tool_search_spec(),
            tool_search::tool_call_spec(),
        ];
        let messages = vec![
            calls(&[(
                "call_1",
                tool_search::TOOL_CALL_TOOL_NAME,
                r#"{"name":"bashlist","arguments":{}}"#,
            )]),
            result("call_1", "No sessions"),
        ];
        let native = native(&messages, vec![spec("bashlist")], NativeLevel::Full);
        let payload = build_native_payload(&chatgpt(), &eager, &messages, &native);
        let tools = payload["tools"].as_array().unwrap();
        assert_eq!(tools[0]["type"], "tool_search");
        assert_eq!(tools[1]["name"], tool_search::TOOL_CALL_TOOL_NAME);
        // The wrapped call replays as the plain call it was.
        assert_eq!(payload["input"][0]["type"], "function_call");
        assert_eq!(
            payload["input"][0]["name"],
            tool_search::TOOL_CALL_TOOL_NAME
        );
    }

    #[test]
    fn the_streamed_request_renders_natively_when_handed_a_render() {
        use crate::llm::body::BodySource;
        let deferred = vec![spec("mcp__gh__list_issues")];
        let answer = search_answer(&deferred, "mcp__gh__list_issues");
        let messages = vec![
            calls(&[("call_1", tool_search::TOOL_SEARCH_TOOL_NAME, "{}")]),
            result("call_1", &answer),
        ];
        let tools = vec![
            tool_search::tool_search_spec(),
            tool_search::tool_call_spec(),
        ];
        let native = native(&messages, deferred, NativeLevel::Full);
        let expected = build_native_payload(&chatgpt(), &tools, &messages, &native);
        let mut written = Vec::new();
        RequestSource::new(chatgpt(), tools.clone(), messages.clone())
            .with_native(Some(native))
            .write_to(&mut written)
            .unwrap();
        let streamed: Value = serde_json::from_slice(&written).unwrap();
        assert_eq!(streamed, expected);
        let mut written = Vec::new();
        RequestSource::new(chatgpt(), tools.clone(), messages.clone())
            .write_to(&mut written)
            .unwrap();
        let streamed: Value = serde_json::from_slice(&written).unwrap();
        assert_eq!(streamed, build_payload(&chatgpt(), &tools, &messages));
    }

    #[test]
    fn a_client_tool_search_call_is_read_as_a_toolsearch_call() {
        let added = r#"{"type":"response.output_item.added","output_index":1,"item":
            {"type":"tool_search_call","execution":"client","call_id":"call_9","status":"in_progress"}}"#;
        assert_eq!(
            parse_event(added),
            ResponseEvent::ToolOpened {
                slot: Some(1),
                name: tool_search::TOOL_SEARCH_TOOL_NAME.to_string(),
            }
        );
        let done = r#"{"type":"response.output_item.done","output_index":1,"item":
            {"type":"tool_search_call","execution":"client","call_id":"call_9","status":"completed",
             "arguments":{"query":"select:mcp__gh__list_issues"}}}"#;
        let ResponseEvent::ToolCall { slot, call } = parse_event(done) else {
            panic!("expected a tool call");
        };
        assert_eq!(slot, Some(1));
        assert_eq!(call.id, "call_9");
        assert_eq!(call.name, tool_search::TOOL_SEARCH_TOOL_NAME);
        let arguments: Value = serde_json::from_str(&call.arguments).unwrap();
        assert_eq!(arguments, json!({"query": "select:mcp__gh__list_issues"}));
        // Arguments the stream sends as a string are taken as written.
        let stringly = r#"{"type":"response.output_item.done","item":{"type":"tool_search_call",
            "execution":"client","call_id":"call_9","arguments":"{\"query\":\"x\"}"}}"#;
        let ResponseEvent::ToolCall { call, .. } = parse_event(stringly) else {
            panic!("expected a tool call");
        };
        assert_eq!(call.arguments, r#"{"query":"x"}"#);
        // A search the server ran is not this app's to answer.
        let server = r#"{"type":"response.output_item.done","item":{"type":"tool_search_call",
            "execution":"server","call_id":null,"arguments":{"paths":["crm"]}}}"#;
        assert_eq!(parse_event(server), ResponseEvent::Ignored);
        let server_added = r#"{"type":"response.output_item.added","item":{"type":"tool_search_call",
            "execution":"server","call_id":null}}"#;
        assert_eq!(parse_event(server_added), ResponseEvent::Ignored);
    }

    // --- the event stream ---

    #[test]
    fn a_text_delta_is_reply_text() {
        assert_eq!(
            parse_event(r#"{"type":"response.output_text.delta","delta":"Hi"}"#),
            ResponseEvent::Text("Hi".to_string())
        );
    }

    #[test]
    fn a_message_says_when_it_opens() {
        assert_eq!(
            parse_event(
                r#"{"type":"response.output_item.added","output_index":2,"item":{"type":"message","id":"m","role":"assistant","content":[]}}"#
            ),
            ResponseEvent::MessageOpened
        );
    }

    #[test]
    fn both_reasoning_deltas_are_reasoning() {
        for kind in [
            "response.reasoning_summary_text.delta",
            "response.reasoning_text.delta",
        ] {
            let frame = format!(r#"{{"type":"{kind}","delta":"why"}}"#);
            assert_eq!(
                parse_event(&frame),
                ResponseEvent::Reasoning("why".to_string()),
                "{kind}"
            );
        }
    }

    #[test]
    fn what_a_model_says_as_it_declines_is_no_reply_text() {
        for (frame, said) in [
            (
                r#"{"type":"response.refusal.delta","delta":"I can"}"#,
                ResponseEvent::Refusal("I can".to_string()),
            ),
            (
                r#"{"type":"response.refusal.done","refusal":"I can't."}"#,
                ResponseEvent::Refused("I can't.".to_string()),
            ),
        ] {
            assert_eq!(parse_event(frame), said, "{frame}");
        }
    }

    #[test]
    fn a_finished_output_item_yields_the_whole_tool_call() {
        let frame = r#"{"type":"response.output_item.done","item":{"type":"function_call",
            "id":"fc_1","call_id":"call_abc","name":"bash","arguments":"{\"command\":\"ls\"}"}}"#;
        let ResponseEvent::ToolCall { slot, call } = parse_event(frame) else {
            panic!("expected a tool call");
        };
        // A frame that names no `output_index` says so, for the drain to key
        // it by order.
        assert_eq!(slot, None);
        // `call_id` links the result back, not the item's own `id`.
        assert_eq!(call.id, "call_abc");
        assert_eq!(call.name, "bash");
        assert_eq!(call.arguments, r#"{"command":"ls"}"#);
    }

    #[test]
    fn a_finished_message_item_is_not_a_tool_call() {
        let frame = r#"{"type":"response.output_item.done","item":{"type":"message","id":"m"}}"#;
        assert_eq!(parse_event(frame), ResponseEvent::Ignored);
    }

    #[test]
    fn argument_fragments_surface_under_their_output_index() {
        assert_eq!(
            parse_event(
                r#"{"type":"response.function_call_arguments.delta","output_index":3,"delta":"{\"c"}"#
            ),
            ResponseEvent::ToolFragment {
                slot: Some(3),
                delta: "{\"c".to_string(),
            }
        );
    }

    #[test]
    fn an_opening_function_call_item_names_its_call() {
        // The name used to arrive only with the finished item, too late to
        // preview a call being generated (docs/tools/write-streaming.md).
        assert_eq!(
            parse_event(
                r#"{"type":"response.output_item.added","output_index":2,"item":{"type":"function_call","id":"fc_1","call_id":"call_a","name":"write","arguments":""}}"#
            ),
            ResponseEvent::ToolOpened {
                slot: Some(2),
                name: "write".to_string(),
            }
        );
    }

    fn request(name: &str, arguments: &str) -> ToolCallRequest {
        ToolCallRequest {
            id: "call_1".to_string(),
            name: name.to_string(),
            arguments: arguments.to_string(),
        }
    }

    #[test]
    fn a_call_is_named_once_however_often_its_item_says_so() {
        let mut streams = ToolStreams::default();
        assert!(streams.opened(Some(4), "write").is_some());
        assert_eq!(streams.opened(Some(4), "write"), None);
        assert_eq!(
            streams.finished(Some(4), &request("write", "{}")),
            Some(ToolCallFragment {
                index: 4,
                name: String::new(),
                arguments: "{}".to_string(),
            }),
            "the finished item still owes its arguments, never the name"
        );
    }

    #[test]
    fn a_call_whose_item_never_finished_is_named_as_unfinished() {
        // A response the output cap stopped mid-call never sends the call's
        // `output_item.done`, so the round has no call to run — but the
        // model was writing one, and the continuation says so
        // (docs/llm/unfinished-replies.md).
        let mut streams = ToolStreams::default();
        assert_eq!(streams.unfinished(), None, "no call at all");
        streams.opened(Some(0), "read");
        streams.finished(Some(0), &request("read", "{}"));
        assert_eq!(streams.unfinished(), None, "every call finished");
        streams.opened(Some(1), "write");
        streams.fragment(Some(1), r#"{"content":"x"#.to_string());
        assert_eq!(streams.unfinished().as_deref(), Some("write"));

        // One that streamed without ever being named is a call all the same.
        let mut unnamed = ToolStreams::default();
        unnamed.fragment(None, "{".to_string());
        assert_eq!(unnamed.unfinished().as_deref(), Some(""));
    }

    #[test]
    fn a_piece_with_no_output_index_never_joins_a_call_that_finished() {
        // A server sending neither the index nor the opening item: once a
        // call's item is done, the next piece is the next call's — and its
        // finished item then owes the name alone, not the arguments again.
        let mut streams = ToolStreams::default();
        let first = streams.fragment(None, "{}".to_string());
        streams.finished(None, &request("read", "{}"));
        let second = streams.fragment(None, "{\"a\"".to_string());
        assert_ne!(first.index, second.index);
        assert_eq!(
            streams.finished(None, &request("bash", "{\"a\"}")),
            Some(ToolCallFragment {
                index: second.index,
                name: "bash".to_string(),
                arguments: String::new(),
            })
        );
    }

    #[test]
    fn a_completed_response_carries_the_rounds_usage() {
        // The shape a live `response.completed` actually carries.
        let frame = r#"{"type":"response.completed","response":{"status":"completed","usage":{
            "input_tokens":100,"input_tokens_details":{"cached_tokens":40,"cache_write_tokens":7},
            "output_tokens":20,"output_tokens_details":{"reasoning_tokens":12},
            "total_tokens":120}}}"#;
        let ResponseEvent::Completed { usage, status, .. } = parse_event(frame) else {
            panic!("expected completion");
        };
        let usage = usage.expect("usage present");
        // The names differ from Chat Completions; the meaning does not.
        assert_eq!(usage.input, 100);
        assert_eq!(usage.output, 20);
        assert_eq!(usage.cached, 40);
        assert_eq!(usage.cache_write, 7);
        assert_eq!(usage.reasoning, 12);
        assert_eq!(status.as_deref(), Some("completed"));
    }

    #[test]
    fn an_incomplete_response_names_why_it_stopped() {
        let frame = r#"{"type":"response.incomplete","response":{"status":"incomplete",
            "incomplete_details":{"reason":"max_output_tokens"},
            "usage":{"input_tokens":100,"output_tokens":4096}}}"#;
        let ResponseEvent::Completed {
            usage,
            status,
            reason,
        } = parse_event(frame)
        else {
            panic!("an incomplete response still ends the stream");
        };
        assert_eq!(usage.map(|u| u.output), Some(4096));
        assert_eq!(status.as_deref(), Some("incomplete"));
        assert_eq!(reason.as_deref(), Some("max_output_tokens"));
        // A finished response has no reason to give.
        let ResponseEvent::Completed { reason, .. } =
            parse_event(r#"{"type":"response.completed","response":{"status":"completed"}}"#)
        else {
            panic!("expected completion");
        };
        assert_eq!(reason, None);
    }

    #[test]
    fn a_completion_without_usage_still_ends_the_stream() {
        let ResponseEvent::Completed { usage, .. } =
            parse_event(r#"{"type":"response.completed","response":{}}"#)
        else {
            panic!("expected completion");
        };
        assert!(usage.is_none());
    }

    #[test]
    fn an_in_band_failure_surfaces_its_message() {
        for frame in [
            r#"{"type":"response.failed","response":{"error":{"message":"rate limited"}}}"#,
            r#"{"type":"error","error":{"message":"rate limited"}}"#,
            // OpenAI's own `error` event names its message at the top level,
            // and so does the frame xAI can open a stream with.
            r#"{"type":"error","code":"rate_limit_exceeded","message":"rate limited","param":null,"sequence_number":1}"#,
        ] {
            assert_eq!(
                parse_event(frame),
                ResponseEvent::Failed("rate limited".to_string()),
                "{frame}"
            );
        }
    }

    #[test]
    fn a_failure_with_no_message_reports_the_payload_rather_than_nothing() {
        let frame = r#"{"type":"response.failed","response":{}}"#;
        assert_eq!(parse_event(frame), ResponseEvent::Failed(frame.to_string()));
    }

    #[test]
    fn the_many_frames_this_client_has_no_use_for_are_skipped() {
        for frame in [
            r#"{"type":"response.created","response":{}}"#,
            r#"{"type":"response.in_progress"}"#,
            r#"{"type":"response.output_item.added","item":{"type":"reasoning"}}"#,
            r#"{"type":"response.content_part.added"}"#,
            "not json",
            "",
        ] {
            assert_eq!(parse_event(frame), ResponseEvent::Ignored, "{frame}");
        }
    }

    #[test]
    fn the_request_borrows_a_pictures_bytes_rather_than_copying_them() {
        // The whole point of the typed request (`docs/performance/memory.md`): an
        // `input_image` part's URL is the session's one shared encoding.
        let url = crate::llm::AttachmentUrl::from("data:image/png;base64,AAAA");
        let messages_in = [ChatMessage::with_parts(
            "user",
            vec![ContentPart::text("look"), ContentPart::image(url.clone())],
        )];
        let (_, input) = items_of(&messages_in, None);
        let Item::Message { content, .. } = &input[0] else {
            panic!("a message item: {input:?}");
        };
        let Part::InputImage { image_url } = &content[1] else {
            panic!("an image part: {content:?}");
        };
        assert!(
            std::ptr::eq(image_url.as_ptr(), url.as_ptr()) && image_url.len() == url.len(),
            "the part points at the shared encoding"
        );
    }

    #[test]
    fn persistent_mode_rides_as_the_effort_this_api_calls_disabled() {
        // codex's persistent mode on the wire (docs/llm/persistent-mode.md):
        // the listing names it `persistent`, a request that says so is a 400,
        // and the word it takes is `disabled`. It goes out in the level's
        // place whatever level is set behind it, `Off` included.
        use crate::llm::reasoning::{ReasoningEffort, ThinkingMode};
        let mut cfg = ModelConfig::fallback();
        let reasoning = |cfg: &ModelConfig| {
            build_payload(cfg, &[], &[user("hi")])
                .get("reasoning")
                .cloned()
        };
        for level in [
            None,
            Some(ThinkingMode::Off),
            Some(ThinkingMode::Effort(ReasoningEffort::High)),
        ] {
            cfg.thinking = level;
            cfg.persistent = true;
            assert_eq!(
                reasoning(&cfg),
                Some(json!({"effort": "disabled", "summary": "auto"})),
                "{level:?}"
            );
        }
        cfg.persistent = false;
        assert_eq!(
            reasoning(&cfg),
            Some(json!({"effort": "high", "summary": "auto"}))
        );
    }

    #[test]
    fn the_selected_speed_tier_rides_as_the_top_level_service_tier() {
        // Codex's fast mode on the wire (docs/llm/fast-mode.md): the tier's id,
        // top-level, beside `reasoning` — and nothing at all for standard,
        // the backend's own default, rather than a `"default"` it would
        // have to know.
        let mut cfg = ModelConfig::fallback();
        cfg.service_tier = Some("priority".to_string());
        let payload = build_payload(&cfg, &[], &[user("hi")]);
        assert_eq!(payload["service_tier"], "priority");
        cfg.service_tier = None;
        assert!(
            build_payload(&cfg, &[], &[user("hi")])
                .get("service_tier")
                .is_none()
        );
    }
}
