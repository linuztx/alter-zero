//! The MCP JSON-RPC protocol shapes (`docs/extensions/mcp.md`): request/notification
//! builders, the response parse, the `initialize` handshake, the `tools/list`
//! page, the `tools/call` result mapping — all pure over `serde_json::Value`,
//! so every transport speaks through the same tested vocabulary.

use std::collections::HashMap;

use serde::de::{self, Deserialize, Deserializer, IgnoredAny, MapAccess, Visitor};
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};

use crate::json_text::JsonText;

/// The modern protocol revision this client proposes — 2026-07-28, the
/// current spec: **stateless**, no `initialize` handshake, the version and
/// the client's capabilities riding every request's `_meta`, and
/// `server/discover` as the identity/negotiation surface. Era detection is
/// the spec's own recipe and runs at **every** connect: probe modern first,
/// fall back to the legacy handshake when the server answers with anything
/// but a modern error. This is what the probe *proposes*; what a connect
/// settles on is whatever the server names back (`docs/extensions/mcp.md`).
pub const PROTOCOL_VERSION: &str = "2026-07-28";

/// The newest handshake-based ("legacy") revision — what the `initialize`
/// fallback proposes. The server answers with the newest revision *it*
/// supports and we accept whatever it says (the handshake's contract),
/// echoing it on the streamable-HTTP `MCP-Protocol-Version` header.
pub const LEGACY_PROTOCOL_VERSION: &str = "2025-11-25";

/// Every revision this client speaks, newest first — the modern revision,
/// then the handshake ones, which differ from each other in nothing this
/// client reads. What [`choose_version`] picks from when a server names its
/// own list. Revision dates compare lexicographically.
pub const SUPPORTED_VERSIONS: [&str; 5] = [
    "2026-07-28",
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];

/// The Tasks extension: a tool call that runs on as a job of the server's,
/// asked after with `tasks/get` (`docs/extensions/mcp-tasks.md`).
pub const TASKS_EXTENSION: &str = "io.modelcontextprotocol/tasks";

/// The Skills extension: `SKILL.md`s a server offers beside its tools
/// (`docs/extensions/mcp-skills.md`).
pub const SKILLS_EXTENSION: &str = "io.modelcontextprotocol/skills";

/// How many characters of a server's tool description ride the tool spec —
/// Claude Code's `MAX_MCP_DESCRIPTION_LENGTH`, 4,096 since it doubled the
/// old 2,048 (2.1.296): enough for the usage notes a server puts there, while
/// a wiki-length description would spend the context budget the schemas
/// share.
pub const MAX_TOOL_DESCRIPTION_CHARS: usize = 4096;

/// A JSON-RPC 2.0 **request** — `id` pairs the eventual response.
#[must_use]
pub fn request(id: u64, method: &str, params: Value) -> Value {
    let mut out = json!({"jsonrpc": "2.0", "id": id, "method": method});
    if !params.is_null() {
        out["params"] = params;
    }
    out
}

/// A JSON-RPC 2.0 **notification** — no `id`, no response.
#[must_use]
pub fn notification(method: &str, params: Value) -> Value {
    let mut out = json!({"jsonrpc": "2.0", "method": method});
    if !params.is_null() {
        out["params"] = params;
    }
    out
}

/// One message parsed off a transport: the response to a request we made, a
/// request the server is making of us, or something else (a notification —
/// dropped; the tools surface needs none).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    /// A response carrying the `id` it answers and the outcome, its result
    /// as the text it came as: nobody has read it yet.
    Response {
        id: u64,
        result: Result<JsonText, RpcError>,
    },
    /// An error response with no usable `id` — the `id: null` a server sends
    /// when it could not read the request at all (a parse error, a missing
    /// header). With one request in flight, it is that request's answer.
    OrphanError(RpcError),
    /// A server→client request (`ping`, `elicitation/create`, …).
    Request(ServerRequest),
    /// A notification — not one of ours to answer.
    Other,
}

/// A request a server makes of this client, its `id` kept exactly as it came
/// so an answer can echo it. A legacy-era server waits for that answer —
/// JSON-RPC's "MUST reply" — while a modern server never sends one: what it
/// needs rides an `input_required` result instead ([`input_required`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerRequest {
    pub id: Value,
    pub method: String,
    /// `Null` when it sent none (`ping`).
    pub params: Value,
}

/// A JSON-RPC error object, flattened for display. `data` is kept whole —
/// the 2026-07-28 errors carry their payload there (`-32022`'s `supported`
/// list is how a server names the versions it *does* speak).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} (code {})", self.message, self.code)?;
        // `-32021` names the capabilities the server needed and didn't get —
        // the one part of the error the model can act on (by saying so).
        if self.code == -32021
            && let Some(needed) = self
                .data
                .as_ref()
                .and_then(|data| data.get("requiredCapabilities"))
                .and_then(Value::as_object)
            && !needed.is_empty()
        {
            // An extension goes by its own identifier.
            let names: Vec<&str> = needed
                .iter()
                .flat_map(|(name, value)| match value.as_object() {
                    Some(extensions) if name == "extensions" => {
                        extensions.keys().map(String::as_str).collect()
                    }
                    _ => vec![name.as_str()],
                })
                .collect();
            write!(f, " — it needs: {}", names.join(", "))?;
        }
        Ok(())
    }
}

/// Parse one incoming JSON-RPC message. `None` when the text isn't JSON at
/// all (transport noise — the caller decides how loud to be).
///
/// Read the way real servers write it rather than the way JSON-RPC says to:
/// an id echoed as `"5"` or `5.0` is still request 5, an `"error": null`
/// beside a result (Go structs without `omitempty`) is no error, and an
/// error with `id: null` is surfaced as [`Incoming::OrphanError`] rather than
/// dropped — dropped, it left the request waiting out its whole deadline.
///
/// A response's result is handed on unread. It is most of the message, a
/// tools listing or a 5 MB tool result, and the thread that reads a server
/// is no place to build it: whoever asked does, a listing an entry at a time
/// (`docs/performance/memory.md`).
#[must_use]
pub fn parse_incoming(text: &str) -> Option<Incoming> {
    let answer = TopLevel::of(text).and_then(|top| top.answer());
    answer.or_else(|| parse_whole(text))
}

/// [`parse_incoming`] for all but a plain answer: a few hundred bytes, as an
/// error, a request or a notification is.
fn parse_whole(text: &str) -> Option<Incoming> {
    let mut value: Value = serde_json::from_str(text.trim()).ok()?;
    let error = value.get("error").filter(|error| !error.is_null());
    if let Some(method) = value.get("method").and_then(Value::as_str) {
        // A message with a method is the server's: with an id it is a
        // request of us, without one a notification.
        return Some(match value.get("id").filter(|id| is_request_id(id)) {
            Some(id) => Incoming::Request(ServerRequest {
                id: id.clone(),
                method: method.to_string(),
                params: value.get("params").cloned().unwrap_or(Value::Null),
            }),
            None => Incoming::Other,
        });
    }
    let Some(id) = value.get("id").and_then(request_id) else {
        return Some(match error {
            Some(error) if value.get("id").is_none_or(Value::is_null) => {
                Incoming::OrphanError(rpc_error(error))
            }
            _ => Incoming::Other,
        });
    };
    if let Some(error) = error {
        return Some(Incoming::Response {
            id,
            result: Err(rpc_error(error)),
        });
    }
    let result = value
        .get_mut("result")
        .map(Value::take)
        .unwrap_or(Value::Null);
    Some(Incoming::Response {
        id,
        result: Ok(result.into()),
    })
}

/// The longest id of a server's request that is taken for one.
const MAX_REQUEST_ID_BYTES: usize = 1024;

/// Can `id` be a server's request's? It is kept until the request is
/// answered, and goes back with that.
fn is_request_id(id: &Value) -> bool {
    match id {
        Value::Number(_) => true,
        Value::String(text) => text.len() <= MAX_REQUEST_ID_BYTES,
        _ => false,
    }
}

/// One of our request ids as a server echoed it: the integer we sent, or
/// that integer spelled as a string or an integral float.
fn request_id(id: &Value) -> Option<u64> {
    match id {
        Value::Number(number) => number.as_u64().or_else(|| {
            number
                .as_f64()
                .filter(|f| *f >= 0.0 && f.fract() == 0.0 && *f < 9.007_199_254_740_992e15)
                .map(|f| f as u64)
        }),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// A JSON-RPC error object, flattened.
pub(super) fn rpc_error(error: &Value) -> RpcError {
    RpcError {
        code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
        message: error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error")
            .to_string(),
        data: error.get("data").cloned(),
    }
}

/// The method a server asks the user something with
/// (`docs/extensions/mcp-elicitation.md`): the one request of a server's this
/// client puts to a person.
pub const ELICITATION_CREATE: &str = "elicitation/create";

/// This client's answer to a server→client request, where it needs no one to
/// give it — what a **legacy** (handshake-era) server is owed: JSON-RPC's
/// "MUST reply", and 2025-11-25's `ping` "MUST respond promptly". `ping` gets
/// the empty result, and anything this client declares no capability for
/// method-not-found. `None` for an [`ELICITATION_CREATE`], which the user
/// answers ([`server_response`]). A modern server never sends one (its
/// requests ride `input_required` results).
#[must_use]
pub fn server_request_answer(asked: &ServerRequest) -> Option<Value> {
    let answer = match asked.method.as_str() {
        ELICITATION_CREATE => return None,
        "ping" => Ok(json!({})),
        method => Err(RpcError {
            code: -32601,
            message: format!(
                "Method not found: {} (this client did not offer it)",
                body_line(method, 200)
            ),
            data: None,
        }),
    };
    Some(server_response(&asked.id, answer))
}

/// The JSON-RPC response that answers a server's request `id`.
#[must_use]
pub fn server_response(id: &Value, answer: Result<Value, RpcError>) -> Value {
    match answer {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(error) => {
            let mut said = json!({"code": error.code, "message": error.message});
            if let Some(data) = error.data {
                said["data"] = data;
            }
            json!({"jsonrpc": "2.0", "id": id, "error": said})
        }
    }
}

/// Why a result can't be read as an ordinary one — `None` for an absent
/// `resultType` (an earlier-revision server; "MUST treat … as complete") and
/// for `"complete"`. Anything else is "considered invalid" (2026-07-28), so a
/// value from a revision to come never passes for an empty success. The two
/// others this client reads are read before this is asked: `input_required`
/// ([`input_required`]) and a tool call's `task`
/// ([`created_task`](super::created_task)).
#[must_use]
pub fn result_type_problem(result: &Value) -> Option<String> {
    unknown_result_type(result.get("resultType"))
}

fn unknown_result_type(kind: Option<&Value>) -> Option<String> {
    match kind {
        None | Some(Value::Null) => None,
        Some(Value::String(kind)) if kind == "complete" => None,
        Some(other) => Some(format!(
            "the server answered with a result type this client does not know ({other})"
        )),
    }
}

/// What an `input_required` result asks of the client before the server goes
/// on (2026-07-28's multi-round-trip requests): what a `tools/call`, a
/// `prompts/get` or a `resources/read` may answer with instead of its
/// result, as many times as it needs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InputRequired {
    /// What the server wants, in the order it asked. None at all is a server
    /// asking to be asked again — a load-shedding one's "try me later".
    pub requests: Vec<InputRequest>,
    /// The `requestState` to hand back exactly as it came, never read: the
    /// server's own notes to itself.
    pub state: Option<String>,
}

/// One request inside an [`InputRequired`], under the key its answer goes
/// back under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputRequest {
    pub key: String,
    /// `elicitation/create` is the one this client answers.
    pub method: String,
    pub params: Value,
}

impl InputRequired {
    /// Is there anything to send back? A result with neither half is
    /// malformed: asking again would get the same.
    #[must_use]
    pub fn can_retry(&self) -> bool {
        self.state.is_some() || !self.requests.is_empty()
    }
}

/// Read an `input_required` result — `None` for any other result.
#[must_use]
pub fn input_required(result: &Value) -> Option<InputRequired> {
    if result.get("resultType").and_then(Value::as_str) != Some("input_required") {
        return None;
    }
    Some(InputRequired {
        requests: input_requests(result),
        state: result
            .get("requestState")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

/// Why an `input_required` result ended a request: what the server wanted
/// that this app can't give, or that it wanted something again without end.
/// `None` for any other result. The client answers what it can and asks
/// again before a result gets this far.
#[must_use]
pub fn unanswered_input(result: &Value) -> Option<String> {
    let asked = input_required(result)?;
    if asked.requests.is_empty() {
        return Some("the server kept asking for the request to be repeated".to_string());
    }
    let methods: Vec<&str> = asked
        .requests
        .iter()
        .map(|request| request.method.as_str())
        .filter(|method| *method != ELICITATION_CREATE)
        .collect();
    if methods.is_empty() {
        return Some("the server kept asking for more input".to_string());
    }
    Some(format!(
        "the server asked for input this app can't provide ({})",
        methods.join(", ")
    ))
}

/// The `inputRequests` map of an `input_required` result or of a task that
/// waits for input, in the server's order.
pub(super) fn input_requests(result: &Value) -> Vec<InputRequest> {
    result
        .get("inputRequests")
        .and_then(Value::as_object)
        .map(|requests| {
            requests
                .iter()
                .map(|(key, request)| InputRequest {
                    key: key.clone(),
                    method: request
                        .get("method")
                        .and_then(Value::as_str)
                        .unwrap_or("an unknown request")
                        .to_string(),
                    params: request.get("params").cloned().unwrap_or(Value::Null),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The params of the retry an [`InputRequired`] asks for: `params` as they
/// were first sent, with the `answers` under their requests' keys and the
/// server's `requestState` echoed **exactly** — neither where the server gave
/// none (the multi-round-trip rules).
#[must_use]
pub fn retry_params(params: &Value, answers: &Map<String, Value>, state: Option<&str>) -> Value {
    let mut params = params.clone();
    if !answers.is_empty() {
        params["inputResponses"] = Value::Object(answers.clone());
    }
    if let Some(state) = state {
        params["requestState"] = Value::String(state.to_string());
    }
    params
}

/// This client's identity — the legacy `clientInfo` and the modern
/// `_meta`-carried one are the same object.
fn client_info() -> Value {
    json!({
        "name": "alter-zero",
        "title": "Alter Zero",
        "version": env!("CARGO_PKG_VERSION"),
    })
}

/// The `User-Agent` every request to an MCP server carries, and every
/// request of a sign-in to one: this client's `clientInfo` as HTTP's
/// `name/version` product, `alter-zero/{version}`. What `clientInfo` tells
/// the server in the protocol, this tells whatever stands in front of it —
/// and a gateway's stock rules turn away a request naming no client with a
/// `403` web page, the server never asked (`docs/extensions/mcp.md`).
#[must_use]
pub fn user_agent() -> String {
    format!("alter-zero/{}", env!("CARGO_PKG_VERSION"))
}

/// What this client can do for a server, the same in both eras.
///
/// - `elicitation`: it asks the user what a server wants to know, on a form
///   or by a link (`docs/extensions/mcp-elicitation.md`). Both modes are
///   named, since an empty object means forms alone.
/// - `extensions`: the ones it speaks, [`TASKS_EXTENSION`] and
///   [`SKILLS_EXTENSION`]. A server may use an extension only with a client
///   that named it.
///
/// Nothing else: no `sampling`, no `roots`.
#[must_use]
pub fn client_capabilities() -> Value {
    json!({
        "elicitation": {"form": {}, "url": {}},
        "extensions": {
            SKILLS_EXTENSION: {},
            TASKS_EXTENSION: {},
        },
    })
}

/// The `_meta` object every modern (2026-07-28) request carries: the
/// protocol version, this client's identity, and what it can do
/// ([`client_capabilities`]). Servers MUST NOT infer capabilities from prior
/// requests, so it is on every one, never elided.
#[must_use]
pub fn request_meta(version: &str) -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": version,
        "io.modelcontextprotocol/clientInfo": client_info(),
        "io.modelcontextprotocol/clientCapabilities": client_capabilities(),
    })
}

/// Fold the modern `_meta` into a request's params. `Null` params become the
/// bare `{"_meta": …}` object — modern params are required, because `_meta`
/// is.
#[must_use]
pub fn with_meta(params: Value, version: &str) -> Value {
    let mut params = match params {
        params @ Value::Object(_) => params,
        _ => json!({}),
    };
    params["_meta"] = request_meta(version);
    params
}

/// The `server/discover` params — nothing but the `_meta`.
#[must_use]
pub fn discover_params(version: &str) -> Value {
    with_meta(Value::Null, version)
}

/// Parse a `server/discover` result into the server's identity and its
/// advertised `supportedVersions`. The identity's `serverInfo` rides
/// `result._meta` in this revision — never a top-level field — and the
/// settled `protocol_version` is stamped from `negotiated`, the version the
/// probe succeeded under.
#[must_use]
pub fn parse_discover(result: &Value, negotiated: &str) -> (ServerIdentity, Vec<String>) {
    let info = result
        .get("_meta")
        .and_then(|meta| meta.get("io.modelcontextprotocol/serverInfo"));
    let field = |v: Option<&Value>, key: &str| {
        v.and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let supported = result
        .get("supportedVersions")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    (
        ServerIdentity {
            protocol_version: negotiated.to_string(),
            name: field(info, "name"),
            version: field(info, "version"),
            ..declared(result)
        },
        supported,
    )
}

/// The half of an identity both eras spell alike: the server's capabilities,
/// its extensions and its instructions.
fn declared(result: &Value) -> ServerIdentity {
    let mut capabilities: Vec<String> = result
        .get("capabilities")
        .and_then(Value::as_object)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default();
    capabilities.sort();
    let skills = extension(result, SKILLS_EXTENSION);
    ServerIdentity {
        capabilities,
        instructions: result
            .get("instructions")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        tools_list_changed: promises_changes(result, "tools"),
        prompts_list_changed: promises_changes(result, "prompts"),
        resources_list_changed: promises_changes(result, "resources"),
        tasks: extension(result, TASKS_EXTENSION).is_some(),
        skills: skills.is_some(),
        skill_directories: skills
            .and_then(|settings| settings.get("directoryRead"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        ..ServerIdentity::default()
    }
}

/// Is this one of the 2026-07-28 error codes (`-32020` header mismatch,
/// `-32021` missing client capability, `-32022` unsupported protocol
/// version)? Era detection keys on this **allowlist**: any other error from
/// a first modern request means a legacy server — they answer unknown
/// pre-`initialize` requests with implementation-defined errors (commonly
/// `-32601`), so the fallback must never hang off one specific code.
#[must_use]
pub const fn is_modern_error(code: i64) -> bool {
    // -32020 HeaderMismatch, -32021 MissingRequiredClientCapability,
    // -32022 UnsupportedProtocolVersion — a contiguous allocation.
    matches!(code, -32022..=-32020)
}

/// The `supported` version list out of an `UnsupportedProtocolVersion`
/// (`-32022`) error's data — how a server names what it *does* speak.
#[must_use]
pub fn unsupported_versions(error: &RpcError) -> Option<Vec<String>> {
    if error.code != -32022 {
        return None;
    }
    error
        .data
        .as_ref()?
        .get("supported")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
}

/// The newest revision both sides speak, from a server's advertised list —
/// `None` when nothing overlaps. [`SUPPORTED_VERSIONS`] is newest-first, so
/// the first hit wins.
#[must_use]
pub fn choose_version(supported: &[String]) -> Option<&'static str> {
    SUPPORTED_VERSIONS
        .iter()
        .find(|version| supported.iter().any(|s| s == *version))
        .copied()
}

/// The `initialize` request params — the legacy handshake, proposing
/// `version`: what this client is and what it can do
/// ([`client_capabilities`]).
#[must_use]
pub fn initialize_params_for(version: &str) -> Value {
    json!({
        "protocolVersion": version,
        "capabilities": client_capabilities(),
        "clientInfo": client_info(),
    })
}

/// [`initialize_params_for`] at the newest legacy revision — the ordinary
/// fallback proposal.
#[must_use]
pub fn initialize_params() -> Value {
    initialize_params_for(LEGACY_PROTOCOL_VERSION)
}

/// What the `initialize` response tells us about the server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerIdentity {
    /// The protocol revision the server settled on (echoed on later
    /// streamable-HTTP requests).
    pub protocol_version: String,
    pub name: String,
    pub version: String,
    /// The capability keys the server advertises (`tools`, `resources`,
    /// `prompts`, …), in alphabetical order.
    pub capabilities: Vec<String>,
    /// The server's optional usage instructions — shown in the detail page
    /// and carried by the `<system-reminder>` (`mcp::instructions_section`).
    pub instructions: Option<String>,
    /// `capabilities.tools.listChanged`: the server says when its tools
    /// change — what the client opens a change stream for (`docs/extensions/mcp.md`).
    pub tools_list_changed: bool,
    /// `capabilities.prompts.listChanged`: the same promise for its prompts
    /// (`docs/extensions/mcp-prompts.md`).
    pub prompts_list_changed: bool,
    /// `capabilities.resources.listChanged`: the same for its resources and
    /// their templates (`docs/extensions/mcp-resources.md`). Skills are
    /// served as resources and have no notification of their own.
    pub resources_list_changed: bool,
    /// The server speaks [`TASKS_EXTENSION`]: any of its tool calls may come
    /// back as a job.
    pub tasks: bool,
    /// The server speaks [`SKILLS_EXTENSION`]: it may have skills to list.
    pub skills: bool,
    /// That extension's `directoryRead`: `resources/directory/read` lists
    /// what a skill whose files aren't in its manifest has beside it.
    pub skill_directories: bool,
}

impl ServerIdentity {
    /// Does the server advertise `capability` (`tools`, `prompts`, …)?
    #[must_use]
    pub fn offers(&self, capability: &str) -> bool {
        self.capabilities.iter().any(|name| name == capability)
    }
}

/// What a server's answer to `server/discover` or `initialize` says of its
/// extensions' settings: the object declared under `name`. Declaring one is
/// naming it with an object, empty or not.
fn extension<'a>(result: &'a Value, name: &str) -> Option<&'a Map<String, Value>> {
    result
        .get("capabilities")?
        .get("extensions")?
        .get(name)?
        .as_object()
}

/// Do a result's `capabilities` promise to say when `list` (`tools`,
/// `prompts`, `resources`) changes?
fn promises_changes(result: &Value, list: &str) -> bool {
    result
        .get("capabilities")
        .and_then(|capabilities| capabilities.get(list))
        .and_then(|list| list.get("listChanged"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// The notification a server sends when its tool list changed.
pub const TOOLS_LIST_CHANGED: &str = "notifications/tools/list_changed";

/// The notification a server sends when its prompt list changed.
pub const PROMPTS_LIST_CHANGED: &str = "notifications/prompts/list_changed";

/// The notification a server sends when its resources or their templates
/// changed.
pub const RESOURCES_LIST_CHANGED: &str = "notifications/resources/list_changed";

/// What either side says to give a request up: ours, when the user or the
/// clock did, and a legacy server's, when it stopped waiting for the user.
pub const CANCELLED: &str = "notifications/cancelled";

/// What a legacy server says once the user is done with a page it sent them
/// to ([`completed_elicitation`](super::completed_elicitation)).
pub const ELICITATION_COMPLETE: &str = "notifications/elicitation/complete";

/// A notification's method — a message with a `method` and no `id` — when
/// `message` is one.
///
/// A reader thread asks this of every message a server sends, a 5 MB tool
/// result included, so the message's top level is read first, passing over
/// every other value without building it. Only a message that could be a
/// notification is then read whole — a few hundred bytes, as a notification
/// is — and the answer is that whole read's.
#[must_use]
pub fn notification_method(message: &str) -> Option<String> {
    let top = TopLevel::of(message)?;
    let could_be = top.reparsed || (top.has_method() && top.id.is_none());
    if !could_be {
        return None;
    }
    let value: Value = serde_json::from_str(message.trim()).ok()?;
    if value.get("id").is_some() {
        return None;
    }
    value.get("method")?.as_str().map(str::to_string)
}

/// A server's own request when `message` is one: [`parse_incoming`]'s
/// [`Incoming::Request`], for a reader that answers requests and passes
/// every other message on. Read like [`notification_method`]: the top level
/// first, the whole message only when it could be a request.
#[must_use]
pub fn server_request(message: &str) -> Option<ServerRequest> {
    let top = TopLevel::of(message)?;
    let could_be = top.reparsed || (top.has_method() && top.id.is_some_and(|id| !is_null(id)));
    if !could_be {
        return None;
    }
    match parse_incoming(message)? {
        Incoming::Request(asked) => Some(asked),
        _ => None,
    }
}

/// `serde_json`'s raw-value token. With the `raw_value` feature on, a
/// `Value` parse reads an object whose **first** key is this as the JSON its
/// string holds, so such a message means whatever that string says.
const RAW_VALUE_TOKEN: &str = "$serde_json::private::RawValue";

/// What a message's top level says about who sent it, read without building
/// any of it: the fields that tell one kind of message from another, each
/// still text. Every value is passed over as it is scanned, so a 5 MB result
/// costs one pass over its bytes and no allocation.
///
/// Passing over a value checks less than parsing it: an array nested deeper
/// than a `Value` parse allows, a lone surrogate escape or a number too
/// large for an `f64` all pass. So the top level only ever says that a
/// message is an answer, whose result is read by whoever asked for it, or
/// rules it **out** as anything else; a message it leaves in is read whole,
/// and the whole read decides.
///
/// A repeated key reads the way a `Value` keeps it, the last one winning.
#[derive(Debug, Default)]
struct TopLevel<'a> {
    method: Option<&'a RawValue>,
    id: Option<&'a RawValue>,
    error: Option<&'a RawValue>,
    result: Option<&'a RawValue>,
    /// The first key is [`RAW_VALUE_TOKEN`]: the keys say nothing, and the
    /// whole read decides.
    reparsed: bool,
}

impl<'a> TopLevel<'a> {
    /// `message`'s top level — `None` when it is not a JSON object.
    fn of(message: &'a str) -> Option<Self> {
        serde_json::from_str(message.trim()).ok()
    }

    /// Is its `method` a string?
    fn has_method(&self) -> bool {
        self.method
            .is_some_and(|method| method.get().starts_with('"'))
    }

    /// The [`Incoming::Response`] it is, when it answers a request of ours
    /// with anything but an error.
    fn answer(&self) -> Option<Incoming> {
        let refused = self.error.is_some_and(|error| !is_null(error));
        if self.reparsed || self.has_method() || refused {
            return None;
        }
        let id = serde_json::from_str(self.id?.get()).ok()?;
        let result = self
            .result
            .map_or_else(|| Value::Null.into(), JsonText::from);
        Some(Incoming::Response {
            id: request_id(&id)?,
            result: Ok(result),
        })
    }
}

fn is_null(raw: &RawValue) -> bool {
    raw.get() == "null"
}

impl<'de> Deserialize<'de> for TopLevel<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Keys;
        impl<'de> Visitor<'de> for Keys {
            type Value = TopLevel<'de>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a JSON-RPC message")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<TopLevel<'de>, A::Error> {
                let mut top = TopLevel::default();
                let mut first = true;
                while let Some(key) = map.next_key::<Key>()? {
                    if std::mem::take(&mut first) && key == Key::RawValueToken {
                        top.reparsed = true;
                    }
                    let field = match key {
                        Key::Method => &mut top.method,
                        Key::Id => &mut top.id,
                        Key::Error => &mut top.error,
                        Key::Result => &mut top.result,
                        Key::RawValueToken | Key::Other => {
                            map.next_value::<IgnoredAny>()?;
                            continue;
                        }
                    };
                    *field = Some(map.next_value()?);
                }
                Ok(top)
            }
        }
        deserializer.deserialize_map(Keys)
    }
}

/// A top-level key, as far as [`TopLevel`] cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    Method,
    Id,
    Error,
    Result,
    RawValueToken,
    Other,
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Name;
        impl Visitor<'_> for Name {
            type Value = Key;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a key")
            }

            fn visit_str<E: de::Error>(self, key: &str) -> Result<Key, E> {
                Ok(match key {
                    "method" => Key::Method,
                    "id" => Key::Id,
                    "error" => Key::Error,
                    "result" => Key::Result,
                    RAW_VALUE_TOKEN => Key::RawValueToken,
                    _ => Key::Other,
                })
            }
        }
        deserializer.deserialize_str(Name)
    }
}

/// The `subscriptions/listen` params (2026-07-28) asking for the change
/// notifications this client acts on, of those the server promised — it MUST
/// NOT send a kind the client did not ask for. `None` when it promised none:
/// there is nothing to listen for.
#[must_use]
pub fn listen_params(identity: &ServerIdentity) -> Option<Value> {
    let kinds: Map<String, Value> = [
        ("toolsListChanged", identity.tools_list_changed),
        ("promptsListChanged", identity.prompts_list_changed),
        ("resourcesListChanged", identity.resources_list_changed),
    ]
    .into_iter()
    .filter(|(_, promised)| *promised)
    .map(|(kind, _)| (kind.to_string(), Value::Bool(true)))
    .collect();
    (!kinds.is_empty()).then(|| json!({"notifications": kinds}))
}

/// Parse an `initialize` result.
#[must_use]
pub fn parse_initialize(result: &Value) -> ServerIdentity {
    let info = result.get("serverInfo");
    let field = |v: Option<&Value>, key: &str| {
        v.and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    ServerIdentity {
        protocol_version: field(Some(result), "protocolVersion"),
        name: field(info, "name"),
        version: field(info, "version"),
        ..declared(result)
    }
}

/// One tool a server offers, as `tools/list` described it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpToolInfo {
    /// The server's own (raw) tool name — what `tools/call` sends back.
    pub name: String,
    pub description: String,
    /// The tool's JSON-Schema input **as the server sent it** (a missing or
    /// non-object one replaced by the empty object schema) — what the
    /// `/mcp` page and the `x-mcp-header` mirror read. The model is offered
    /// the repaired copy [`model_input_schema`] makes, never this. Its text,
    /// since a tool is kept for as long as its server is connected.
    pub input_schema: JsonText,
}

/// A tool the server listed that the model is **not** offered, and why — set
/// aside at connect, named on the `/mcp` server page, so one broken
/// definition costs only itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExcludedTool {
    pub name: String,
    pub reason: String,
}

/// The entries a page of a list holds under `key`, each as `read` makes it
/// out, and the `nextCursor` when the listing continues. An empty string is
/// a cursor like any other (2026-07-28: it "MUST NOT be treated as the end of
/// results"); only an absent one ends the list.
///
/// Each entry is built, read and let go of before the next. Built whole, a
/// page of tools is nine times its text, and the heap of the thread that did
/// it keeps the room (`docs/performance/memory.md`). One that can't be read
/// costs only itself.
pub(super) fn page_entries<T>(
    page: &JsonText,
    key: &str,
    mut read: impl FnMut(&Value) -> Option<T>,
) -> (Vec<T>, Option<String>) {
    let fields = page_fields(page);
    let entries: Vec<&RawValue> = fields
        .get(key)
        .and_then(|list| serde_json::from_str(list.get()).ok())
        .unwrap_or_default();
    let entries = entries
        .into_iter()
        .filter_map(|entry| read(&serde_json::from_str(entry.get()).ok()?))
        .collect();
    let next = fields
        .get("nextCursor")
        .and_then(|cursor| serde_json::from_str(cursor.get()).ok());
    (entries, next)
}

/// A page's own fields, each still text; none of what is no object.
fn page_fields(page: &JsonText) -> HashMap<String, &RawValue> {
    page.read().unwrap_or_default()
}

/// [`result_type_problem`] for a page of a list.
#[must_use]
pub fn page_problem(page: &JsonText) -> Option<String> {
    let kind = page_fields(page).remove("resultType")?.get();
    // One that can't be read is none that is known.
    let kind = serde_json::from_str(kind).unwrap_or_else(|_| kind.into());
    unknown_result_type(Some(&kind))
}

/// Parse one `tools/list` page: the tools plus the `nextCursor` when the
/// listing continues.
#[must_use]
pub fn parse_tools_page(page: &JsonText) -> (Vec<McpToolInfo>, Option<String>) {
    page_entries(page, "tools", parse_tool)
}

fn parse_tool(item: &Value) -> Option<McpToolInfo> {
    Some(McpToolInfo {
        name: item.get("name").and_then(Value::as_str)?.to_string(),
        description: item
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .chars()
            .take(MAX_TOOL_DESCRIPTION_CHARS)
            .collect(),
        input_schema: match item.get("inputSchema") {
            Some(schema @ Value::Object(_)) => schema.into(),
            _ => json!({"type": "object", "properties": {}}).into(),
        },
    })
}

/// Why a tool of [`task_only_tools`] is not offered to the model.
pub const TASK_ONLY_PROBLEM: &str = "it only runs as an experimental task of the 2025-11-25 \
     protocol, which is not supported; try a newer version of the server";

/// The tools on one `tools/list` page that only run as the experimental tasks
/// of the 2025-11-25 revision (`execution.taskSupport` is `required`). A
/// client that doesn't have those must not call them
/// (`docs/extensions/mcp-tasks.md` *What is left out*).
#[must_use]
pub fn task_only_tools(page: &JsonText) -> Vec<String> {
    let (names, _) = page_entries(page, "tools", |tool| {
        let support = tool.pointer("/execution/taskSupport")?.as_str()?;
        let name = tool.get("name")?.as_str()?;
        (support == "required").then(|| name.to_string())
    });
    names
}

/// What a folded root combinator adds to the front of the tool's description
/// ([`model_input_schema`]) — the one fact the flat object loses.
pub const FOLDED_SCHEMA_NOTE: &str =
    "Arguments come in one of several shapes; pass the parameters one of them needs.";

/// A tool's input schema **as the model is offered it** — every request
/// carries it as the function's `parameters`, so a shape a provider refuses
/// fails every turn, not just this tool's calls. The server's own schema
/// stays on [`McpToolInfo`] (the `/mcp` page and the `x-mcp-header` mirror
/// read it); this is the repaired copy:
///
/// - the root is always `{"type": "object", "properties": {…}}` — both API
///   families insist on the pair, and MCP requires the type anyway;
/// - `$schema` goes (a dialect tag no function-calling API reads, which
///   some refuse as an unknown keyword), as do a `required` that is not a
///   list of names and every `x-mcp-header` annotation (transport metadata,
///   [`strip_header_annotations`](crate::mcp::strip_header_annotations));
/// - a root `oneOf`/`anyOf`/`allOf` — refused at the top of a schema by
///   Anthropic — folds into the one object: every branch's properties, and
///   required what `allOf` requires or what *every* alternative requires.
///   For alternatives the returned note says so, for the caller to put at
///   the front of the description.
///
/// Everything else passes through in the server's order, so the same
/// listing always yields the same bytes (the prompt-cache prefix).
#[must_use]
pub fn model_input_schema(schema: &Value) -> (Value, Option<&'static str>) {
    let mut source = match super::headers::strip_header_annotations(schema) {
        Value::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    source.shift_remove("$schema");
    source.shift_remove("type");
    let mut properties = match source.shift_remove("properties") {
        Some(Value::Object(properties)) => properties,
        _ => serde_json::Map::new(),
    };
    let mut required = string_list(source.shift_remove("required"));
    let mut note = None;
    for key in ["allOf", "anyOf", "oneOf"] {
        let Some(branches) = source.shift_remove(key) else {
            continue;
        };
        let branches = match branches {
            Value::Array(branches) => branches,
            _ => Vec::new(),
        };
        let mut shared: Option<Vec<String>> = None;
        for branch in &branches {
            let branch_required = string_list(branch.get("required").cloned());
            if let Some(Value::Object(more)) = branch.get("properties") {
                for (name, property) in more {
                    properties
                        .entry(name.clone())
                        .or_insert_with(|| property.clone());
                }
            }
            if key == "allOf" {
                extend_unique(&mut required, branch_required);
            } else {
                shared = Some(match shared {
                    None => branch_required,
                    Some(so_far) => so_far
                        .into_iter()
                        .filter(|name| branch_required.contains(name))
                        .collect(),
                });
            }
        }
        if key != "allOf" {
            extend_unique(&mut required, shared.unwrap_or_default());
            if !branches.is_empty() {
                note = Some(FOLDED_SCHEMA_NOTE);
            }
        }
    }
    let mut out = serde_json::Map::new();
    out.insert("type".to_string(), Value::String("object".to_string()));
    out.insert("properties".to_string(), Value::Object(properties));
    if !required.is_empty() {
        out.insert(
            "required".to_string(),
            Value::Array(required.into_iter().map(Value::String).collect()),
        );
    }
    out.extend(source);
    (Value::Object(out), note)
}

/// The names in a `required` value — anything that is not a string dropped.
fn string_list(value: Option<Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .into_iter()
            .filter_map(|item| match item {
                Value::String(name) => Some(name),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Append `more` to `list`, skipping names already in it.
fn extend_unique(list: &mut Vec<String>, more: Vec<String>) {
    for name in more {
        if !list.contains(&name) {
            list.push(name);
        }
    }
}

/// The levels a tool's schema may nest. It is read again out of the
/// definition a request carries, which holds it two levels in, and JSON is
/// read to 127.
const MAX_SCHEMA_LEVELS: usize = 125;

/// Does `value` hold an array or an object more than `levels` deep, itself
/// the first?
fn nests_past(value: &Value, levels: usize) -> bool {
    match value {
        Value::Array(items) => levels == 0 || items.iter().any(|item| nests_past(item, levels - 1)),
        Value::Object(fields) => {
            levels == 0 || fields.values().any(|field| nests_past(field, levels - 1))
        }
        _ => false,
    }
}

/// Why a tool can't be offered at all — `None` when its schema is usable
/// once [`model_input_schema`] has repaired it. Three things no repair
/// fixes: a schema nested deeper than it can be read again
/// (`MAX_SCHEMA_LEVELS`), a root that declares a type other than `object`
/// (the arguments the model would send could never be what the tool takes),
/// and a parameter whose name Anthropic refuses (`^[a-zA-Z0-9_.-]{1,64}$`,
/// the stricter of the two API families) — such a tool is left out by name
/// rather than failing every request it rides in.
#[must_use]
pub fn input_schema_problem(schema: &Value) -> Option<String> {
    if nests_past(schema, MAX_SCHEMA_LEVELS) {
        return Some(format!(
            "its input schema nests too deep (over {MAX_SCHEMA_LEVELS} levels)"
        ));
    }
    match schema.get("type") {
        None | Some(Value::Null) => {}
        Some(Value::String(kind)) if kind == "object" => {}
        Some(Value::Array(kinds)) if kinds.iter().any(|kind| kind == "object") => {}
        Some(other) => {
            return Some(format!("its input schema has type {other}, not \"object\""));
        }
    }
    let (schema, _) = model_input_schema(schema);
    let properties = schema.get("properties").and_then(Value::as_object)?;
    properties
        .keys()
        .find(|name| !is_model_parameter_name(name))
        .map(|name| {
            format!(
                "its parameter \"{name}\" has a name model APIs refuse \
                 (letters, digits, '_', '.', '-'; at most 64)"
            )
        })
}

/// `^[a-zA-Z0-9_.-]{1,64}$` — the parameter names every model API accepts.
fn is_model_parameter_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// A list request's params for one page (`tools/list`, `prompts/list`).
#[must_use]
pub fn list_params(cursor: Option<&str>) -> Value {
    match cursor {
        Some(cursor) => json!({"cursor": cursor}),
        None => Value::Null,
    }
}

/// The `tools/call` params. `arguments` must be an object; anything else the
/// model sent is wrapped defensively so the request stays schema-valid.
#[must_use]
pub fn call_params(tool: &str, arguments: &Value) -> Value {
    let arguments = match arguments {
        Value::Object(_) => arguments.clone(),
        Value::Null => json!({}),
        other => json!({"value": other}),
    };
    json!({"name": tool, "arguments": arguments})
}

/// A `tools/call` result mapped for the cell and the model: the text, the
/// error flag, and a first image content item as a `data:` URL (riding
/// [`crate::llm::tools::ToolOutcome::image`], the `read` tool's channel).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallOutcome {
    pub text: String,
    pub ok: bool,
    pub image: Option<String>,
}

/// Map a `tools/call` result. Text items are their text, in order (a lone
/// one — the overwhelmingly common shape — verbatim); `structuredContent`
/// stands in when nothing else came. Binary content is **described, never
/// dumped**: the first image rides [`CallOutcome::image`] (the `read`
/// tool's channel, so a vision model sees it) under a `[image: …]` line, and
/// a second image, audio, a blob resource — base64 that would spend the
/// output budget on noise — each leave a one-line placeholder, while a
/// resource link says where it points and an embedded text resource is its
/// text. `isError` flips the cell red.
///
/// The `resultType` rules (2026-07-28): absent means complete (an earlier
/// server), `input_required` is a recoverable failure here
/// ([`unanswered_input`]) — the caller answers what it can before it gets
/// this far — and anything else is invalid ([`result_type_problem`]), never
/// a silent empty success.
#[must_use]
pub fn parse_call_result(result: &Value) -> CallOutcome {
    let fail = |text: String| CallOutcome {
        text,
        ok: false,
        image: None,
    };
    if let Some(problem) = unanswered_input(result).or_else(|| result_type_problem(result)) {
        return fail(problem);
    }
    let ok = !result
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let content = result.get("content").and_then(Value::as_array);
    let mut image = None;
    let text = match content {
        Some(items) => {
            let mut texts: Vec<String> = Vec::new();
            for item in items {
                if let Some(text) = content_text(item, Some(&mut image)) {
                    texts.push(text);
                }
            }
            // A lone item is its text as it is, not a copy of it joined to
            // nothing — the common shape, and a large result's whole size.
            if texts.len() == 1 {
                texts.pop().unwrap_or_default()
            } else {
                texts.join("\n")
            }
        }
        None => String::new(),
    };
    let text = if text.trim().is_empty() {
        match result.get("structuredContent") {
            Some(structured) if !structured.is_null() => {
                serde_json::to_string_pretty(structured).unwrap_or_else(|_| "{}".to_string())
            }
            _ if ok => "(no content)".to_string(),
            _ => "tool call failed".to_string(),
        }
    } else {
        text
    };
    CallOutcome { text, ok, image }
}

/// One content item as the model reads it — see [`parse_call_result`].
/// `image` takes the first image's `data:` URL, or is `None` where a
/// picture has nowhere to go and is only named (a prompt's,
/// [`parse_prompt_result`](super::parse_prompt_result)).
pub(super) fn content_text(item: &Value, image: Option<&mut Option<String>>) -> Option<String> {
    let field = |key: &str| item.get(key).and_then(Value::as_str);
    let mime = || field("mimeType").unwrap_or("unknown type");
    match field("type") {
        Some("text") => field("text").map(str::to_string),
        Some("image") => {
            let data = field("data")?;
            let why_not = match image {
                Some(image @ None) => {
                    *image = Some(format!("data:{};base64,{data}", mime()));
                    return Some(format!("[image: {}]", mime()));
                }
                Some(Some(_)) => "only the first image is shown",
                None => "not sent",
            };
            Some(format!(
                "[image: {}, {} — {why_not}]",
                mime(),
                encoded_size(data)
            ))
        }
        Some("audio") => Some(format!(
            "[audio: {}, {} — not supported here]",
            mime(),
            encoded_size(field("data").unwrap_or_default())
        )),
        Some("resource_link") => {
            let uri = field("uri").unwrap_or_default();
            let name = field("title").or_else(|| field("name")).unwrap_or(uri);
            let mut line = format!("[resource link: {name} — {uri}");
            if let Some(mime) = field("mimeType") {
                line.push_str(&format!(" ({mime})"));
            }
            line.push(']');
            if let Some(description) = field("description").filter(|d| !d.trim().is_empty()) {
                line.push_str(&format!(" {}", description.trim()));
            }
            Some(line)
        }
        Some("resource") => {
            let resource = item.get("resource")?;
            let uri = resource
                .get("uri")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if let Some(text) = resource.get("text").and_then(Value::as_str) {
                return Some(format!("[resource: {uri}]\n{text}"));
            }
            let mime = resource
                .get("mimeType")
                .and_then(Value::as_str)
                .unwrap_or("unknown type");
            let blob = resource
                .get("blob")
                .and_then(Value::as_str)
                .unwrap_or_default();
            Some(format!(
                "[resource: {uri} ({mime}), {} of binary data — not shown]",
                encoded_size(blob)
            ))
        }
        // An item of a kind this client doesn't know: kept as JSON so the
        // model still sees what arrived, with any long string (a payload,
        // most likely) cut down to its length.
        _ => Some(
            serde_json::to_string_pretty(&elide_long_strings(item))
                .unwrap_or_else(|_| "{}".to_string()),
        ),
    }
}

/// The decoded size of a base64 payload, for a placeholder line.
pub(super) fn encoded_size(base64: &str) -> String {
    byte_size((base64.trim().len() / 4 * 3) as u64)
}

/// A size as people read one: `7.7 KB`.
#[must_use]
pub fn byte_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes == 1 {
        "1 byte".to_string()
    } else {
        format!("{bytes} bytes")
    }
}

/// `value` with every string over 1 KiB replaced by a note of its length.
fn elide_long_strings(value: &Value) -> Value {
    match value {
        Value::String(text) if text.len() > 1024 => {
            Value::String(format!("[{} characters]", text.chars().count()))
        }
        Value::Array(items) => Value::Array(items.iter().map(elide_long_strings).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| (key.clone(), elide_long_strings(value)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// How much of a body is searched for a web page's title — every page that
/// has one names it in its head.
const PAGE_HEAD_BYTES: usize = 16 * 1024;

/// The most of a web page's title a message carries.
const PAGE_TITLE_MAX_CHARS: usize = 80;

/// A response body as one bounded line for an error message — the answer's
/// own words, white space flattened and cut at `max` characters. A **web
/// page** is described instead, by its title (`a web page titled "403
/// Forbidden"`): an HTML document is what a gateway, a firewall or a
/// website's own error handler answers with, and printed whole its markup
/// buried the one thing it says (`docs/extensions/mcp.md`).
#[must_use]
pub fn body_line(body: &str, max: usize) -> String {
    if let Some(page) = web_page(body) {
        return page;
    }
    let flat: String = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        flat
    } else {
        let head: String = flat.chars().take(max).collect();
        format!("{head}…")
    }
}

/// `body` in words when it is an HTML document: `a web page titled "…"`, or
/// `a web page` when its head names no title. `None` for anything else —
/// JSON, plain text, XML — which is the answer's own words.
fn web_page(body: &str) -> Option<String> {
    let mut end = body.len().min(PAGE_HEAD_BYTES);
    while !body.is_char_boundary(end) {
        end -= 1;
    }
    let head = body[..end].trim_start();
    // ASCII lowercasing moves no byte, so an offset found in the copy is the
    // same offset in the original.
    let lower = head.to_ascii_lowercase();
    let is_page = lower.starts_with('<')
        && ["<!doctype html", "<html", "<head", "<body", "<title"]
            .iter()
            .any(|tag| lower.contains(tag));
    if !is_page {
        return None;
    }
    let title = lower
        .find("<title")
        .and_then(|open| {
            let start = open + lower[open..].find('>')? + 1;
            let end = start + lower[start..].find("</title")?;
            Some(&head[start..end])
        })
        .map(|title| {
            // The handful of entities a title really carries; `&amp;` last,
            // so `&amp;lt;` stays the `&lt;` it spells.
            let mut text = title.to_string();
            for (entity, character) in [
                ("&lt;", "<"),
                ("&gt;", ">"),
                ("&quot;", "\""),
                ("&#39;", "'"),
                ("&apos;", "'"),
                ("&nbsp;", " "),
                ("&amp;", "&"),
            ] {
                text = text.replace(entity, character);
            }
            text.split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .filter(|title| !title.is_empty());
    Some(match title {
        Some(title) if title.chars().count() > PAGE_TITLE_MAX_CHARS => {
            let cut: String = title.chars().take(PAGE_TITLE_MAX_CHARS).collect();
            format!("a web page titled \"{cut}…\"")
        }
        Some(title) => format!("a web page titled \"{title}\""),
        None => "a web page".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `notification_method` answered when it parsed the whole message.
    fn notification_method_by_tree(message: &str) -> Option<String> {
        let value: Value = serde_json::from_str(message.trim()).ok()?;
        if value.get("id").is_some() {
            return None;
        }
        value.get("method")?.as_str().map(str::to_string)
    }

    #[test]
    fn notification_method_reads_what_the_whole_message_says() {
        let big = format!(
            r#"{{"jsonrpc":"2.0","id":3,"result":{{"text":"{}"}}}}"#,
            "x".repeat(4096)
        );
        let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
        let cases = [
            r#"{"jsonrpc":"2.0","method":"notifications/message","params":{"level":"info"}}"#,
            r#"{"method":"notifications/tools/list_changed"}"#,
            r#"  {"method":"notifications\/progress"}  "#,
            r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
            r#"{"id":null,"method":"x"}"#,
            r#"{"method":7}"#,
            r#"{"method":null}"#,
            r#"{"method":{"nested":"x"}}"#,
            r#"{"method":"first","method":"last"}"#,
            r#"{"method":"first","method":2}"#,
            r#"{"method":"m","params":{"v":1e400}}"#,
            r#"{"method":"m","params":{"v":-0.5e-3,"w":18446744073709551615}}"#,
            r#"{"method":"escaped key"}"#,
            r#"{"method":"m","params":"\ud800"}"#,
            r#"{"method":"m"} trailing"#,
            r#"{"method":"m","#,
            r#"["method","m"]"#,
            r#""method""#,
            "null",
            "",
            &big,
            &format!(r#"{{"method":"m","params":{deep}}}"#),
        ];
        for message in cases {
            assert_eq!(
                notification_method(message),
                notification_method_by_tree(message),
                "{message:.80}"
            );
        }
    }

    /// What a gateway answers a request it turns away with — nginx's page,
    /// byte for byte.
    const FORBIDDEN_PAGE: &str = "<html>\r\n<head><title>403 Forbidden</title></head>\r\n\
        <body>\r\n<center><h1>403 Forbidden</h1></center>\r\n</body>\r\n</html>\r\n";

    #[test]
    fn a_body_reads_as_one_bounded_line() {
        assert_eq!(body_line("a\n  b\t c", 10), "a b c");
        assert_eq!(body_line("abcdef", 3), "abc…");
        assert_eq!(body_line("", 10), "");
        // The server's own words stay its own: JSON and XML are text.
        assert_eq!(
            body_line("{\"error\":\n  \"nope\"}", 200),
            "{\"error\": \"nope\"}"
        );
        let xml = "<?xml version=\"1.0\"?><Error><Code>AccessDenied</Code></Error>";
        assert_eq!(body_line(xml, 200), xml);
    }

    #[test]
    fn a_web_page_is_described_by_its_title_never_dumped() {
        // Markup isn't an answer: a gateway's page printed whole buried the
        // one thing it says under its tags.
        assert_eq!(
            body_line(FORBIDDEN_PAGE, 200),
            "a web page titled \"403 Forbidden\""
        );
        // Whatever the case, the attributes and the white space around it —
        // and with the handful of entities a title really carries.
        let page = "\n<!DOCTYPE html>\n<HTML lang=\"en\"><Head>\n<TITLE id=\"t\">\n  Attention Required! &amp;\n  Cloudflare&#39;s &lt;check&gt;\n</TITLE>";
        assert_eq!(
            body_line(page, 200),
            "a web page titled \"Attention Required! & Cloudflare's <check>\""
        );
        // An entity outside that handful stays as written.
        assert_eq!(
            body_line("<html><title>caf&eacute;</title></html>", 200),
            "a web page titled \"caf&eacute;\""
        );
        // No title, or an empty one: still a page, and still not dumped.
        assert_eq!(
            body_line("<html><body>nope</body></html>", 200),
            "a web page"
        );
        assert_eq!(
            body_line("<!doctype html><title> </title><p>x</p>", 200),
            "a web page"
        );
        // A page's title is its own bounded line.
        let long = format!("<html><title>{}</title></html>", "x".repeat(300));
        assert_eq!(
            body_line(&long, 200),
            format!("a web page titled \"{}…\"", "x".repeat(80))
        );
        // Text that merely mentions a tag is text.
        assert_eq!(
            body_line("error: expected <html> here", 200),
            "error: expected <html> here"
        );
    }

    /// A change notification is told apart from everything else a server
    /// sends — a response, its own request — by its method and the `id` it
    /// lacks.
    #[test]
    fn notifications_are_read_by_method() {
        assert_eq!(
            notification_method(r#"{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}"#)
                .as_deref(),
            Some(TOOLS_LIST_CHANGED)
        );
        assert_eq!(
            notification_method(
                r#"{"jsonrpc":"2.0","method":"notifications/tools/list_changed","params":{"_meta":{"io.modelcontextprotocol/subscriptionId":3}}}"#
            )
            .as_deref(),
            Some(TOOLS_LIST_CHANGED)
        );
        assert_eq!(
            notification_method(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#),
            None
        );
        assert_eq!(
            notification_method(r#"{"jsonrpc":"2.0","id":1,"result":{}}"#),
            None
        );
        assert_eq!(notification_method("not json"), None);
        assert_eq!(
            notification_method(
                r#"{"jsonrpc":"2.0","method":"notifications/prompts/list_changed"}"#
            )
            .as_deref(),
            Some(PROMPTS_LIST_CHANGED)
        );
    }

    /// A subscription names the lists this client reads and the server
    /// promised to announce, no other: a server may refuse a filter naming
    /// one it doesn't keep.
    #[test]
    fn a_subscription_asks_for_what_was_promised() {
        let promising = |capabilities: Value| {
            listen_params(&parse_initialize(
                &serde_json::json!({"capabilities": capabilities}),
            ))
        };
        let changing = serde_json::json!({"listChanged": true});
        assert_eq!(
            promising(serde_json::json!({"tools": changing, "prompts": {}})),
            Some(serde_json::json!({"notifications": {"toolsListChanged": true}}))
        );
        assert_eq!(
            promising(serde_json::json!({"prompts": changing})),
            Some(serde_json::json!({"notifications": {"promptsListChanged": true}}))
        );
        assert_eq!(
            promising(serde_json::json!({
                "tools": changing, "prompts": changing, "resources": changing
            })),
            Some(serde_json::json!({
                "notifications": {
                    "toolsListChanged": true,
                    "promptsListChanged": true,
                    "resourcesListChanged": true
                }
            }))
        );
        assert_eq!(promising(serde_json::json!({"tools": {}})), None);
        // `completions` is a capability whose list this client doesn't read.
        assert_eq!(
            promising(serde_json::json!({"completions": changing})),
            None
        );
    }

    /// [`notification_method`] as it was when it read every message whole —
    /// what reading the top level first must still answer.
    fn notification_method_whole(message: &str) -> Option<String> {
        let value: Value = serde_json::from_str(message.trim()).ok()?;
        if value.get("id").is_some() {
            return None;
        }
        value.get("method")?.as_str().map(str::to_string)
    }

    /// [`parse_incoming`] as it was when it copied the result out, but for
    /// what may be a request's id, which was anything then.
    fn parse_incoming_copying(text: &str) -> Option<Incoming> {
        let value: Value = serde_json::from_str(text.trim()).ok()?;
        let error = value.get("error").filter(|error| !error.is_null());
        if let Some(method) = value.get("method").and_then(Value::as_str) {
            return Some(match value.get("id").filter(|id| is_request_id(id)) {
                Some(id) => Incoming::Request(ServerRequest {
                    id: id.clone(),
                    method: method.to_string(),
                    params: value.get("params").cloned().unwrap_or(Value::Null),
                }),
                None => Incoming::Other,
            });
        }
        let Some(id) = value.get("id").and_then(request_id) else {
            return Some(match error {
                Some(error) if value.get("id").is_none_or(Value::is_null) => {
                    Incoming::OrphanError(rpc_error(error))
                }
                _ => Incoming::Other,
            });
        };
        if let Some(error) = error {
            return Some(Incoming::Response {
                id,
                result: Err(rpc_error(error)),
            });
        }
        Some(Incoming::Response {
            id,
            result: Ok(value.get("result").unwrap_or(&Value::Null).into()),
        })
    }

    /// `incoming` once whoever asked has read its result. A result that
    /// can't be read makes it none, as it did the message while that was
    /// read whole.
    fn once_read(incoming: Option<Incoming>) -> Option<Incoming> {
        let mut incoming = incoming?;
        if let Incoming::Response { result: Ok(it), .. } = &mut incoming {
            *it = it.read::<Value>().ok()?.into();
        }
        Some(incoming)
    }

    /// The messages a reader meets — requests, answers, notifications — and
    /// the ones it must not take for any of them.
    fn message_corpus() -> Vec<String> {
        let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
        let mut corpus: Vec<String> = [
            // A server's requests of us.
            r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":"p1","method":"roots/list","params":{}}"#,
            r#"{"method":"ping","id":0}"#,
            r#"{"method":"ping","id":-3.5}"#,
            r#"{"method":"ping","id":""}"#,
            // What has no id a request can have.
            r#"{"method":"ping","id":{"nested":[1,2]}}"#,
            r#"{"method":"ping","id":[1]}"#,
            r#"{"method":"ping","id":false}"#,
            // Answers, in both orders the SDKs write them.
            r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
            r#"{"result":{"content":[{"type":"text","text":"a\nb \"c\" é"}]},"jsonrpc":"2.0","id":2}"#,
            r#"{"jsonrpc":"2.0","id":"5","result":[1,2]}"#,
            r#"{"jsonrpc":"2.0","id":5.0,"result":null}"#,
            r#"{"jsonrpc":"2.0","id":7}"#,
            r#"{"jsonrpc":"2.0","id":-1,"result":{}}"#,
            r#"{"jsonrpc":"2.0","id":1.5,"result":{}}"#,
            r#"{"jsonrpc":"2.0","id":" 9 ","result":true}"#,
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"no such method","data":{"x":1}}}"#,
            r#"{"jsonrpc":"2.0","id":1,"error":null,"result":{"ok":true}}"#,
            r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"parse error"}}"#,
            r#"{"jsonrpc":"2.0","error":{"code":-32600}}"#,
            r#"{"jsonrpc":"2.0","id":"x","error":{"code":1,"message":"m"}}"#,
            // Notifications.
            r#"{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/tools/list_changed","params":{"_meta":{"io.modelcontextprotocol/subscriptionId":3}}}"#,
            r#"{"method":"notifications/progress","params":{"progressToken":1,"progress":0.5,"total":1e3}}"#,
            // `"id": null` beside a method: neither a notification nor a
            // request.
            r#"{"jsonrpc":"2.0","id":null,"method":"notifications/tools/list_changed"}"#,
            // A method that is not a string.
            r#"{"method":5}"#,
            r#"{"method":null}"#,
            r#"{"method":{"name":"notifications/tools/list_changed"}}"#,
            r#"{"method":["notifications/tools/list_changed"]}"#,
            r#"{"id":1,"method":true}"#,
            // A repeated key: the last one counts.
            r#"{"method":"a","method":"b"}"#,
            r#"{"method":"a","method":1}"#,
            r#"{"method":1,"method":"b"}"#,
            r#"{"id":1,"id":null,"method":"m"}"#,
            r#"{"id":null,"id":2,"method":"m"}"#,
            r#"{"id":1,"result":1,"result":2}"#,
            // An escaped key is the key it spells.
            r#"{"method":"notifications/x"}"#,
            r#"{"id":1,"method":"ping"}"#,
            r#"{"me\thod":"x"}"#,
            // A method only nested inside something else.
            r#"{"jsonrpc":"2.0","id":1,"result":{"method":"notifications/tools/list_changed"}}"#,
            r#"{"params":{"method":"x"}}"#,
            r#"{"result":{"method":"x","id":3}}"#,
            // The white space a line can carry around a message.
            "  {\"method\":\"notifications/x\"}  ",
            "\t{\"method\":\"notifications/x\"}\r",
            "\u{a0}{\"method\":\"notifications/x\"}\u{2003}",
            "{ \"method\" : \"notifications/x\" , \"params\" : [ ] }",
            // Not an object.
            "[]",
            r#"[{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}]"#,
            r#""notifications/tools/list_changed""#,
            "42",
            "true",
            "null",
            // Not JSON.
            "",
            "   ",
            "not json",
            "{",
            r#"{"method":"x""#,
            r#"{"method":"x",}"#,
            r#"{"method":"x"} trailing"#,
            r#"{"method":"x"}{"method":"y"}"#,
            r#"{method:"x"}"#,
            r#"{"method":"x","params":[1,]}"#,
            r#"{"id":1,"result":{"a":tru}}"#,
            // What a whole parse refuses and a pass over it does not — a lone
            // surrogate, a number past `f64`: the whole read decides.
            r#"{"method":"m","params":"\ud800"}"#,
            r#"{"method":"m","params":1e400}"#,
            r#"{"id":1,"result":"\udc00"}"#,
            r#"{"method":"ping","id":1,"params":{"x":-1e999}}"#,
            r#"{"method":"m","params":{"\ud800":1}}"#,
            r#"{"method":"m\ud800"}"#,
            // The key `serde_json` reads an object's string as JSON for.
            r#"{"$serde_json::private::RawValue":"{\"method\":\"notifications/tools/list_changed\"}"}"#,
            r#"{"$serde_json::private::RawValue":"{\"id\":7,\"method\":\"ping\"}"}"#,
            r#"{"$serde_json::private::RawValue":"{\"id\":7,\"result\":{\"ok\":1}}"}"#,
            r#"{"$serde_json::private::RawValue":"not json"}"#,
            r#"{"$serde_json::private::RawValue":"[1]","method":"m"}"#,
            r#"{"method":"m","$serde_json::private::RawValue":"[1]"}"#,
            r#"{"method":"m","params":{"$serde_json::private::RawValue":"oops"}}"#,
            r#"{"method":"m","params":{"$serde_json::private::RawValue":"{\"a\":1}"}}"#,
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        // Nested deeper than a whole parse goes.
        corpus.push(format!(r#"{{"method":"m","params":{deep}}}"#));
        corpus.push(format!(r#"{{"method":"m","id":1,"params":{deep}}}"#));
        corpus.push(format!(r#"{{"id":1,"result":{deep}}}"#));
        corpus.push(format!(r#"{{"method":{deep}}}"#));
        corpus.push(format!(r#"{{"id":{deep},"method":"m"}}"#));
        corpus
    }

    /// A reader asks every message whether it is a notification or the
    /// server's own request, reading its top level and passing over the
    /// rest — and must answer exactly what reading it whole did, whatever
    /// the message. The answer to a request has its result handed on
    /// unread, and read it is the same answer.
    #[test]
    fn a_message_read_by_its_top_level_answers_what_a_whole_read_did() {
        for message in message_corpus() {
            assert_eq!(
                notification_method(&message),
                notification_method_whole(&message),
                "{message}"
            );
            let whole = match parse_incoming_copying(&message) {
                Some(Incoming::Request(asked)) => Some(asked),
                _ => None,
            };
            assert_eq!(server_request(&message), whole, "{message}");
            assert_eq!(
                once_read(parse_incoming(&message)),
                parse_incoming_copying(&message),
                "{message}"
            );
        }
        // The corpus reaches every answer.
        let notifications = message_corpus()
            .iter()
            .filter(|message| notification_method(message).is_some())
            .count();
        let requests = message_corpus()
            .iter()
            .filter(|message| server_request(message).is_some())
            .count();
        assert!(notifications >= 8, "{notifications}");
        assert!(requests >= 7, "{requests}");
    }

    /// A result goes to whoever asked for it as the text it came as, even
    /// one that can't be read: it is still what the server answered, and the
    /// request is over.
    #[test]
    fn an_answers_result_is_handed_on_unread() {
        let result = |message: &str| match parse_incoming(message) {
            Some(Incoming::Response { id: 1, result }) => result.expect("no error"),
            other => panic!("{message}: {other:?}"),
        };
        let spaced = result(r#"{"id":1, "result" : { "a" : [ 1, 2 ] } }"#);
        assert_eq!(spaced.as_str(), r#"{ "a" : [ 1, 2 ] }"#);
        assert_eq!(result(r#"{"id":1}"#).as_str(), "null");
        let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
        for unreadable in [r#""\ud800""#, "1e400", &deep] {
            let result = result(&format!(r#"{{"id":1,"result":{unreadable}}}"#));
            assert_eq!(result.as_str(), unreadable);
            assert!(result.read::<Value>().is_err(), "{unreadable}");
        }
    }

    /// `serde_json` still reads an object whose first key is its raw-value
    /// token as the JSON that key's string holds — the one way a message's
    /// keys can say nothing about it, which the top-level read hands to a
    /// whole read ([`RAW_VALUE_TOKEN`]).
    #[test]
    fn the_raw_value_token_is_still_read_as_the_json_it_holds() {
        let reparsed: Value =
            serde_json::from_str(&format!(r#"{{"{RAW_VALUE_TOKEN}":"[1,{{\"a\":2}}]"}}"#))
                .expect("parses");
        assert_eq!(reparsed, json!([1, {"a": 2}]));
        assert_eq!(
            notification_method(&format!(
                r#"{{"{RAW_VALUE_TOKEN}":"{{\"method\":\"notifications/tools/list_changed\"}}"}}"#
            ))
            .as_deref(),
            Some(TOOLS_LIST_CHANGED)
        );
    }

    /// `capabilities.tools.listChanged` and `capabilities.prompts.listChanged`
    /// — the server's promise to say when each list changes — are read in
    /// both eras, apart from each other.
    #[test]
    fn a_server_promising_changes_says_so_in_either_era() {
        let legacy = parse_initialize(&serde_json::json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {"tools": {"listChanged": true}},
            "serverInfo": {"name": "s", "version": "1"}
        }));
        assert!(legacy.tools_list_changed && !legacy.prompts_list_changed);
        let (modern, _) = parse_discover(
            &serde_json::json!({"capabilities": {
                "tools": {}, "prompts": {"listChanged": true}
            }}),
            "2026-07-28",
        );
        assert!(modern.prompts_list_changed && !modern.tools_list_changed);
        assert!(!modern.resources_list_changed);
        let quiet = parse_initialize(&serde_json::json!({"capabilities": {"tools": {}}}));
        assert!(!quiet.tools_list_changed && !quiet.prompts_list_changed);
        for identity in [
            parse_initialize(
                &serde_json::json!({"capabilities": {"resources": {"listChanged": true}}}),
            ),
            parse_discover(
                &serde_json::json!({"capabilities": {"resources": {"listChanged": true}}}),
                "2026-07-28",
            )
            .0,
        ] {
            assert!(identity.resources_list_changed && !identity.tools_list_changed);
        }
    }

    /// A server names the extensions it speaks under its capabilities, in
    /// either era. Only what it declared is used: `skills/list` sent to a
    /// server that never named the extension is a call it doesn't know.
    #[test]
    fn a_server_names_the_extensions_it_speaks() {
        // Vercel's own `server/discover`, cut to what matters here.
        let (vercel, _) = parse_discover(
            &json!({"capabilities": {
                "tools": {"listChanged": false},
                "resources": {"listChanged": true},
                "extensions": {"io.modelcontextprotocol/skills": {"directoryRead": true}}
            }}),
            PROTOCOL_VERSION,
        );
        assert!(vercel.skills && vercel.skill_directories && !vercel.tasks);
        let tasks = parse_initialize(&json!({"capabilities": {
            "extensions": {"io.modelcontextprotocol/tasks": {}, "com.example/other": {}}
        }}));
        assert!(tasks.tasks && !tasks.skills && !tasks.skill_directories);
        // Supabase names none, and a malformed declaration is none.
        for capabilities in [
            json!({"tools": {}}),
            json!({"extensions": null}),
            json!({"extensions": ["io.modelcontextprotocol/tasks"]}),
            json!({"extensions": {"io.modelcontextprotocol/tasks": null}}),
        ] {
            let identity = parse_initialize(&json!({"capabilities": capabilities}));
            assert!(!identity.tasks && !identity.skills, "{identity:?}");
        }
    }

    #[test]
    fn requests_and_notifications_frame_correctly() {
        assert_eq!(
            request(1, "initialize", json!({"a": 1})),
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"a": 1}})
        );
        assert_eq!(
            request(2, "tools/list", Value::Null),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})
        );
        assert_eq!(
            notification("notifications/initialized", Value::Null),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
        );
    }

    #[test]
    fn incoming_splits_responses_errors_and_noise() {
        assert_eq!(
            parse_incoming(r#"{"jsonrpc":"2.0","id":3,"result":{"ok":true}}"#),
            Some(Incoming::Response {
                id: 3,
                result: Ok(json!({"ok": true}).into()),
            })
        );
        assert_eq!(
            parse_incoming(r#"{"jsonrpc":"2.0","id":4,"error":{"code":-32601,"message":"nope"}}"#),
            Some(Incoming::Response {
                id: 4,
                result: Err(RpcError {
                    code: -32601,
                    message: "nope".to_string(),
                    data: None,
                }),
            })
        );
        // A notification and a server→client request are Other.
        assert_eq!(
            parse_incoming(r#"{"jsonrpc":"2.0","method":"notifications/progress"}"#),
            Some(Incoming::Other)
        );
        // A server→client request is one of its own — a legacy server's
        // `ping` must be answered, with its id as it came.
        assert_eq!(
            parse_incoming(r#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#),
            Some(Incoming::Request(ServerRequest {
                id: json!(9),
                method: "ping".to_string(),
                params: Value::Null,
            }))
        );
        // Its params come with it: an `elicitation/create` is all params.
        assert_eq!(
            parse_incoming(
                r#"{"jsonrpc":"2.0","id":"e-1","method":"elicitation/create",
                    "params":{"message":"Which branch?"}}"#
            ),
            Some(Incoming::Request(ServerRequest {
                id: json!("e-1"),
                method: "elicitation/create".to_string(),
                params: json!({"message": "Which branch?"}),
            }))
        );
        assert_eq!(parse_incoming("not json"), None);
    }

    /// Real servers stretch JSON-RPC in ways that cost a whole connect when
    /// read strictly: Go structs serialize `"error": null` beside a result,
    /// some libraries echo the id as a string or a float, and transport-level
    /// errors (a body that failed to parse, a missing header) carry `id: null`.
    #[test]
    fn incoming_reads_the_shapes_real_servers_send() {
        assert_eq!(
            parse_incoming(r#"{"jsonrpc":"2.0","id":2,"result":{"ok":1},"error":null}"#),
            Some(Incoming::Response {
                id: 2,
                result: Ok(json!({"ok": 1}).into()),
            })
        );
        for raw in [
            r#"{"jsonrpc":"2.0","id":"5","result":{}}"#,
            r#"{"jsonrpc":"2.0","id":5.0,"result":{}}"#,
        ] {
            assert!(
                matches!(parse_incoming(raw), Some(Incoming::Response { id: 5, .. })),
                "{raw}"
            );
        }
        assert_eq!(
            parse_incoming(
                r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}"#
            ),
            Some(Incoming::OrphanError(RpcError {
                code: -32700,
                message: "Parse error".to_string(),
                data: None,
            }))
        );
    }

    /// The id of a server's request is kept and sent back, so it has to be
    /// one: a number or a string, of a length an id has.
    #[test]
    fn a_servers_request_has_an_id_that_is_one() {
        let asks = |id: &Value| {
            let ping = json!({"jsonrpc": "2.0", "id": id, "method": "ping"}).to_string();
            assert!(parse_incoming(&ping).is_some());
            server_request(&ping).map(|asked| asked.id)
        };
        for id in [json!(0), json!(-1), json!("q-1"), json!("x".repeat(1024))] {
            assert_eq!(asks(&id), Some(id));
        }
        for id in [
            json!("x".repeat(1025)),
            json!({"a": 1}),
            json!([1]),
            json!(true),
        ] {
            assert_eq!(asks(&id), None);
        }
    }

    /// Nor does the answer to a request repeat all of what it asked for.
    #[test]
    fn an_answer_names_only_so_much_of_a_method() {
        let asked = ServerRequest {
            id: json!(1),
            method: "sampling/createMessage".repeat(1000),
            params: Value::Null,
        };
        let answer = server_request_answer(&asked)
            .expect("nobody has to think")
            .to_string();
        assert!(answer.contains("sampling/createMessage"), "{answer}");
        assert!(answer.len() < 1000, "{answer}");
    }

    /// A legacy server waits for an answer to what it asks: `ping` gets one at
    /// once, what this client never offered is refused by name, and a
    /// question for the user is left for the user.
    #[test]
    fn a_server_request_is_answered_or_left_for_the_user() {
        let asked = |id: Value, method: &str| ServerRequest {
            id,
            method: method.to_string(),
            params: Value::Null,
        };
        assert_eq!(
            server_request_answer(&asked(json!("p-1"), "ping")),
            Some(json!({"jsonrpc": "2.0", "id": "p-1", "result": {}}))
        );
        let refused = server_request_answer(&asked(json!(7), "roots/list")).expect("answered");
        assert_eq!(refused["id"], json!(7));
        assert_eq!(refused["error"]["code"], json!(-32601));
        assert!(
            refused["error"]["message"]
                .as_str()
                .is_some_and(|message| message.contains("roots/list"))
        );
        assert_eq!(
            server_request_answer(&asked(json!(8), ELICITATION_CREATE)),
            None
        );
    }

    #[test]
    fn a_server_response_carries_the_answer_or_the_refusal() {
        assert_eq!(
            server_response(&json!(8), Ok(json!({"action": "decline"}))),
            json!({"jsonrpc": "2.0", "id": 8, "result": {"action": "decline"}})
        );
        assert_eq!(
            server_response(
                &json!("e"),
                Err(RpcError {
                    code: -32602,
                    message: "no".to_string(),
                    data: Some(json!({"mode": "x"})),
                })
            ),
            json!({"jsonrpc": "2.0", "id": "e",
                   "error": {"code": -32602, "message": "no", "data": {"mode": "x"}}})
        );
    }

    /// A server that needs a capability this client didn't declare says
    /// which (`-32021`'s `requiredCapabilities`) — the message the model
    /// reads names it instead of a bare code.
    #[test]
    fn a_missing_capability_error_names_the_capability() {
        let error = RpcError {
            code: -32021,
            message: "Missing required client capability".to_string(),
            data: Some(json!({"requiredCapabilities": {"elicitation": {}, "sampling": {}}})),
        };
        let shown = error.to_string();
        assert!(
            shown.contains("elicitation") && shown.contains("sampling"),
            "{shown}"
        );
        // An extension is named by its own identifier: "extensions" alone
        // says nothing about which one.
        let error = RpcError {
            code: -32021,
            message: "Missing required client capability".to_string(),
            data: Some(json!({"requiredCapabilities": {
                "sampling": {},
                "extensions": {"com.example/checkout": {}, "io.modelcontextprotocol/ui": {}}
            }})),
        };
        assert_eq!(
            error.to_string(),
            "Missing required client capability (code -32021) — it needs: sampling, \
             com.example/checkout, io.modelcontextprotocol/ui"
        );
    }

    #[test]
    fn the_user_agent_is_the_client_info_as_a_product() {
        // One identity, two layers: what `clientInfo` tells the server in
        // the protocol, the `User-Agent` tells whatever stands in front of
        // it, as HTTP's `name/version` product.
        let info = client_info();
        assert_eq!(
            user_agent(),
            format!(
                "{}/{}",
                info["name"].as_str().unwrap(),
                info["version"].as_str().unwrap()
            )
        );
        assert_eq!(
            user_agent(),
            format!("alter-zero/{}", env!("CARGO_PKG_VERSION"))
        );
    }

    /// The two things a server may ask of this client, form and link, and the
    /// two extensions it speaks: an elicitation capability with no modes
    /// named would mean forms alone, and an extension not named is one a
    /// server MUST NOT use.
    #[test]
    fn the_client_declares_elicitation_tasks_and_skills_in_both_eras() {
        let declared = json!({
            "elicitation": {"form": {}, "url": {}},
            "extensions": {
                "io.modelcontextprotocol/skills": {},
                "io.modelcontextprotocol/tasks": {}
            }
        });
        assert_eq!(client_capabilities(), declared);
        assert_eq!(
            request_meta(PROTOCOL_VERSION)["io.modelcontextprotocol/clientCapabilities"],
            declared
        );
        assert_eq!(initialize_params()["capabilities"], declared);
    }

    #[test]
    fn initialize_params_name_this_client() {
        // The handshake fallback proposes the newest *legacy* revision — the
        // modern one has no initialize to ride.
        let params = initialize_params();
        assert_eq!(params["protocolVersion"], LEGACY_PROTOCOL_VERSION);
        assert_eq!(params["clientInfo"]["name"], "alter-zero");
        assert_eq!(
            initialize_params_for("2025-03-26")["protocolVersion"],
            "2025-03-26"
        );
    }

    #[test]
    fn the_modern_revision_leads_and_the_legacy_fallback_is_named() {
        assert_eq!(PROTOCOL_VERSION, "2026-07-28");
        assert_eq!(LEGACY_PROTOCOL_VERSION, "2025-11-25");
        assert_eq!(SUPPORTED_VERSIONS[0], PROTOCOL_VERSION);
        assert!(SUPPORTED_VERSIONS.contains(&LEGACY_PROTOCOL_VERSION));
    }

    #[test]
    fn modern_meta_rides_every_request() {
        let params = with_meta(json!({"name": "t", "arguments": {}}), PROTOCOL_VERSION);
        assert_eq!(
            params["_meta"]["io.modelcontextprotocol/protocolVersion"],
            "2026-07-28"
        );
        assert_eq!(
            params["_meta"]["io.modelcontextprotocol/clientInfo"]["name"],
            "alter-zero"
        );
        // What this client can do rides every request: a server MUST NOT
        // remember it from an earlier one.
        assert_eq!(
            params["_meta"]["io.modelcontextprotocol/clientCapabilities"],
            client_capabilities()
        );
        assert_eq!(params["name"], "t");
        // Null params still become the bare `{"_meta": …}` object — modern
        // params are required, because `_meta` is.
        let bare = discover_params(PROTOCOL_VERSION);
        assert!(bare.get("_meta").is_some());
        assert_eq!(bare.as_object().unwrap().len(), 1);
    }

    #[test]
    fn discover_results_parse_identity_and_versions() {
        let (identity, supported) = parse_discover(
            &json!({
                "resultType": "complete",
                "supportedVersions": ["2026-07-28", "2025-11-25"],
                "capabilities": {"tools": {}, "prompts": {}},
                "_meta": {"io.modelcontextprotocol/serverInfo":
                    {"name": "vercel", "version": "2.0"}},
                "instructions": " deploy things ",
                "ttlMs": 3600000, "cacheScope": "public"
            }),
            PROTOCOL_VERSION,
        );
        assert_eq!(identity.protocol_version, "2026-07-28");
        assert_eq!(identity.name, "vercel");
        assert_eq!(identity.version, "2.0");
        assert_eq!(identity.capabilities, ["prompts", "tools"]);
        assert_eq!(identity.instructions.as_deref(), Some("deploy things"));
        assert_eq!(supported, ["2026-07-28", "2025-11-25"]);
        // serverInfo is never a top-level field in this revision — a result
        // without the _meta parses to an empty identity, not a panic.
        let (bare, none) = parse_discover(&json!({"supportedVersions": []}), PROTOCOL_VERSION);
        assert_eq!(bare.name, "");
        assert!(none.is_empty());
    }

    #[test]
    fn modern_errors_are_an_allowlist() {
        assert!(is_modern_error(-32020));
        assert!(is_modern_error(-32021));
        assert!(is_modern_error(-32022));
        // A legacy server's implementation-defined answers are NOT modern —
        // the spec forbids keying the fallback to one specific code.
        assert!(!is_modern_error(-32601));
        assert!(!is_modern_error(-32602));
        assert!(!is_modern_error(-32000));
    }

    #[test]
    fn unsupported_version_errors_name_the_servers_list() {
        let error = RpcError {
            code: -32022,
            message: "Unsupported protocol version".to_string(),
            data: Some(json!({"supported": ["2025-11-25", "2025-06-18"],
                              "requested": "2026-07-28"})),
        };
        assert_eq!(
            unsupported_versions(&error),
            Some(vec!["2025-11-25".to_string(), "2025-06-18".to_string()])
        );
        assert_eq!(
            unsupported_versions(&RpcError {
                code: -32601,
                message: "x".to_string(),
                data: None,
            }),
            None
        );
        // The wire parse keeps the data, so the list survives the transport.
        match parse_incoming(
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32022,"message":"no",
                "data":{"supported":["2025-11-25"],"requested":"x"}}}"#,
        ) {
            Some(Incoming::Response {
                result: Err(error), ..
            }) => {
                assert_eq!(
                    unsupported_versions(&error),
                    Some(vec!["2025-11-25".to_string()])
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
        // The newest mutual revision wins; nothing shared is None.
        assert_eq!(
            choose_version(&["2025-06-18".to_string(), "2025-11-25".to_string()]),
            Some("2025-11-25")
        );
        assert_eq!(choose_version(&["2099-01-01".to_string()]), None);
        assert_eq!(choose_version(&[]), None);
    }

    /// "A `resultType` of any value unrecognized by the client MUST be
    /// considered invalid" — a task handle or a future value must never
    /// read as a silent `(no content)` success.
    #[test]
    fn an_unknown_result_type_is_invalid() {
        let outcome = parse_call_result(&json!({
            "resultType": "task",
            "task": {"taskId": "t1"}
        }));
        assert!(!outcome.ok);
        assert!(outcome.text.contains("task"), "{}", outcome.text);
        assert_eq!(
            result_type_problem(&json!({"resultType": "complete"})),
            None
        );
        assert_eq!(result_type_problem(&json!({})), None);
        assert!(result_type_problem(&json!({"resultType": "later"})).is_some());
    }

    /// What is left of an `input_required` result once nothing more can be
    /// sent back: the request failed, and the words say at whose hands.
    #[test]
    fn input_nothing_answers_says_what_was_asked() {
        assert_eq!(
            unanswered_input(&json!({
                "resultType": "input_required",
                "inputRequests": {"a": {"method": "roots/list"},
                                  "b": {"method": "sampling/createMessage"}}
            }))
            .as_deref(),
            Some(
                "the server asked for input this app can't provide \
                 (roots/list, sampling/createMessage)"
            )
        );
        assert_eq!(
            unanswered_input(&json!({"resultType": "input_required", "requestState": "s"}))
                .as_deref(),
            Some("the server kept asking for the request to be repeated")
        );
        // What this app can ask the user for is only left over when the
        // server had it, and wanted more each time.
        let more = json!({"method": "elicitation/create", "params": {"message": "Again?"}});
        assert_eq!(
            unanswered_input(&json!({
                "resultType": "input_required",
                "inputRequests": {"a": more}
            }))
            .as_deref(),
            Some("the server kept asking for more input")
        );
        assert_eq!(
            unanswered_input(&json!({
                "resultType": "input_required",
                "inputRequests": {"a": more, "b": {"method": "roots/list"}}
            }))
            .as_deref(),
            Some("the server asked for input this app can't provide (roots/list)")
        );
        assert_eq!(unanswered_input(&json!({"resultType": "complete"})), None);
        assert_eq!(unanswered_input(&json!({})), None);
    }

    /// An `input_required` result says what the server wants before it goes
    /// on, each request under the key its answer goes back under, and the
    /// state to hand back. One carrying only `requestState` is a server
    /// asking to be asked again (load shedding).
    #[test]
    fn input_required_reads_the_requests_and_the_state() {
        assert_eq!(
            input_required(&json!({"resultType": "input_required", "requestState": "s1"})),
            Some(InputRequired {
                requests: Vec::new(),
                state: Some("s1".to_string()),
            })
        );
        assert_eq!(
            input_required(&json!({
                "resultType": "input_required",
                "inputRequests": {
                    "who": {"method": "elicitation/create", "params": {"message": "Who?"}},
                    "where": {"method": "roots/list"}
                },
                "requestState": "s2"
            })),
            Some(InputRequired {
                requests: vec![
                    InputRequest {
                        key: "who".to_string(),
                        method: "elicitation/create".to_string(),
                        params: json!({"message": "Who?"}),
                    },
                    InputRequest {
                        key: "where".to_string(),
                        method: "roots/list".to_string(),
                        params: Value::Null,
                    },
                ],
                state: Some("s2".to_string()),
            })
        );
        // Neither half: nothing to answer and nothing to hand back, which is
        // a malformed result rather than a reason to ask again.
        let neither = input_required(&json!({"resultType": "input_required"})).expect("reads");
        assert!(neither.requests.is_empty() && neither.state.is_none());
        assert!(!neither.can_retry());
        assert_eq!(input_required(&json!({"resultType": "complete"})), None);
    }

    /// The retry is the same request again with the answers beside it and the
    /// state echoed exactly, and with neither where the server gave none (the
    /// multi-round-trip rules).
    #[test]
    fn a_retry_carries_the_answers_and_the_state() {
        let call = call_params("t", &json!({"a": 1}));
        assert_eq!(
            retry_params(&call, &Map::new(), Some("s1")),
            json!({"name": "t", "arguments": {"a": 1}, "requestState": "s1"})
        );
        let answers = json!({"who": {"action": "decline"}});
        assert_eq!(
            retry_params(&call, answers.as_object().unwrap(), None),
            json!({"name": "t", "arguments": {"a": 1},
                   "inputResponses": {"who": {"action": "decline"}}})
        );
    }

    #[test]
    fn an_input_required_result_fails_recoverably() {
        let outcome = parse_call_result(&json!({
            "resultType": "input_required",
            "inputRequests": {"login": {"method": "elicitation/create"}},
            "requestState": "s"
        }));
        assert!(!outcome.ok);
        assert!(outcome.text.contains("input"), "{}", outcome.text);
        // A modern complete result is the ordinary path, extra fields and
        // all; an absent resultType means complete (the compat rule).
        let ok = parse_call_result(&json!({
            "resultType": "complete",
            "content": [{"type": "text", "text": "hi"}]
        }));
        assert!(ok.ok);
        assert_eq!(ok.text, "hi");
    }

    #[test]
    fn initialize_result_parses_identity_and_capabilities() {
        let identity = parse_initialize(&json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {"tools": {"listChanged": true}, "resources": {}},
            "serverInfo": {"name": "deepwiki", "version": "1.2.0"},
            "instructions": "  be nice  "
        }));
        assert_eq!(identity.protocol_version, "2025-03-26");
        assert_eq!(identity.name, "deepwiki");
        assert_eq!(identity.version, "1.2.0");
        assert_eq!(identity.capabilities, ["resources", "tools"]);
        assert_eq!(identity.instructions.as_deref(), Some("be nice"));
        assert_eq!(
            parse_initialize(&json!({})),
            ServerIdentity {
                protocol_version: String::new(),
                ..Default::default()
            }
        );
    }

    #[test]
    fn tools_pages_parse_and_chain() {
        let (tools, cursor) = parse_tools_page(
            &json!({
                "tools": [
                    {"name": "ask_question", "description": "Ask.",
                     "inputSchema": {"type": "object", "properties": {"q": {"type": "string"}},
                                      "required": ["q"]}},
                    {"name": "bare"}
                ],
                "nextCursor": "page2"
            })
            .into(),
        );
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0].name, "ask_question");
        assert_eq!(tools[0].input_schema.value()["required"], json!(["q"]));
        // A missing schema normalizes to an empty object schema.
        assert_eq!(
            tools[1].input_schema,
            json!({"type": "object", "properties": {}}).into()
        );
        assert_eq!(cursor.as_deref(), Some("page2"));
        assert_eq!(list_params(cursor.as_deref()), json!({"cursor": "page2"}));
        assert_eq!(list_params(None), Value::Null);
    }

    /// A page is read an entry at a time, so one that can't be costs only
    /// itself, and a page that is no page holds nothing.
    #[test]
    fn a_page_gives_up_only_the_entries_it_cant_read() {
        let page = |text: &str| {
            let raw: &RawValue = serde_json::from_str(text).expect("JSON");
            JsonText::from(raw)
        };
        let deep = format!(
            r#"{{"name":"deep","x":{}{}}}"#,
            "[".repeat(200),
            "]".repeat(200)
        );
        let (tools, next) = parse_tools_page(&page(&format!(
            r#"{{"tools":[{{"name":"a"}},{{"name":"cut\ud83d"}},{deep},7,{{"name":"b"}}],"nextCursor":"2"}}"#
        )));
        let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
        assert_eq!(next.as_deref(), Some("2"));
        for (text, next) in [
            ("null", None),
            (r#"[{"name":"a"}]"#, None),
            (r#"{"tools":"none"}"#, None),
            (r#"{"tools":{"name":"a"},"nextCursor":"2"}"#, Some("2")),
            (r#"{"tools":null,"nextCursor":2}"#, None),
        ] {
            let (tools, cursor) = parse_tools_page(&page(text));
            assert!(tools.is_empty(), "{text}");
            assert_eq!(cursor.as_deref(), next, "{text}");
        }
    }

    /// What a page says it is, is what any result says
    /// ([`result_type_problem`]).
    #[test]
    fn a_pages_result_type_is_read_like_any_results() {
        for result in [
            json!({"tools": []}),
            json!({"resultType": null}),
            json!({"resultType": "complete"}),
            json!({"resultType": "input_required"}),
            json!({"resultType": "later"}),
            json!({"resultType": 3}),
            json!([]),
        ] {
            assert_eq!(
                page_problem(&JsonText::from(&result)),
                result_type_problem(&result),
                "{result}"
            );
        }
        let unreadable: &RawValue =
            serde_json::from_str(r#"{"resultType":"\ud800"}"#).expect("JSON");
        assert!(page_problem(&unreadable.into()).is_some());
    }

    /// The schema rides **every** request as the function's `parameters`,
    /// so a shape a provider refuses fails every turn, not just the call:
    /// the root must say `type: "object"` and carry `properties` (both
    /// OpenAI- and Anthropic-shaped APIs insist), whatever the server left out.
    #[test]
    fn the_model_schema_always_has_an_object_root_with_properties() {
        let cases = [
            (json!({}), json!({"type": "object", "properties": {}})),
            (json!(null), json!({"type": "object", "properties": {}})),
            (json!(true), json!({"type": "object", "properties": {}})),
            (
                json!({"properties": {"q": {"type": "string"}}}),
                json!({"type": "object", "properties": {"q": {"type": "string"}}}),
            ),
            (
                json!({"type": "object"}),
                json!({"type": "object", "properties": {}}),
            ),
            (
                json!({"type": ["object", "null"], "properties": null}),
                json!({"type": "object", "properties": {}}),
            ),
        ];
        for (input, want) in cases {
            assert_eq!(model_input_schema(&input).0, want, "{input}");
        }
    }

    #[test]
    fn the_model_schema_drops_what_providers_refuse_and_keeps_the_rest() {
        let (schema, note) = model_input_schema(&json!({
            "$schema": "http://json-schema.org/draft-07/schema#",
            "type": "object",
            "properties": {"q": {"type": "string", "format": "uri"}},
            "required": ["q", 7],
            "additionalProperties": false
        }));
        assert_eq!(note, None);
        assert_eq!(
            schema,
            json!({
                "type": "object",
                "properties": {"q": {"type": "string", "format": "uri"}},
                "required": ["q"],
                "additionalProperties": false
            })
        );
        let (schema, _) = model_input_schema(&json!({"type": "object", "required": "q"}));
        assert_eq!(schema, json!({"type": "object", "properties": {}}));
    }

    /// Anthropic refuses `oneOf`/`anyOf`/`allOf` at the top of a tool's
    /// schema, so the branches fold into one object — every branch's
    /// properties, required only where every alternative requires it — and
    /// the description says the shapes are alternatives.
    #[test]
    fn root_combinators_fold_into_one_object() {
        let (schema, note) = model_input_schema(&json!({
            "type": "object",
            "oneOf": [
                {"properties": {"id": {"type": "string"}, "kind": {"type": "string"}},
                 "required": ["id", "kind"]},
                {"properties": {"url": {"type": "string"}, "kind": {"type": "string"}},
                 "required": ["url", "kind"]}
            ]
        }));
        assert_eq!(
            schema,
            json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string"},
                    "kind": {"type": "string"},
                    "url": {"type": "string"}
                },
                "required": ["kind"]
            })
        );
        assert!(note.is_some_and(|note| note.contains("one of")));
        // allOf: every branch applies, so everything any branch requires is
        // required.
        let (schema, _) = model_input_schema(&json!({
            "allOf": [
                {"properties": {"a": {"type": "string"}}, "required": ["a"]},
                {"properties": {"b": {"type": "integer"}}, "required": ["b"]}
            ]
        }));
        assert_eq!(schema["required"], json!(["a", "b"]));
        assert_eq!(schema["type"], "object");
    }

    /// What can't be repaired is refused, by tool and with the reason, so
    /// one broken tool never takes the rest of the session down with it.
    #[test]
    fn a_tool_whose_input_can_never_be_an_object_is_refused() {
        assert!(input_schema_problem(&json!({"type": "object"})).is_none());
        assert!(input_schema_problem(&json!({})).is_none());
        let refused = input_schema_problem(&json!({"type": "string"})).expect("refused");
        assert!(refused.contains("string"), "{refused}");
        // A parameter name Anthropic refuses (`^[a-zA-Z0-9_.-]{1,64}$`).
        let refused = input_schema_problem(&json!({
            "type": "object",
            "properties": {"file path": {"type": "string"}}
        }))
        .expect("refused");
        assert!(refused.contains("file path"), "{refused}");
        let long = "p".repeat(65);
        assert!(
            input_schema_problem(&json!({"type": "object", "properties": {long: {}}})).is_some()
        );
    }

    /// Only a tool that says it runs as an old task and in no other way is
    /// one. What is no such word, or no tool, is none.
    #[test]
    fn the_tools_that_only_run_as_an_old_task_are_told_apart() {
        let page = json!({"tools": [
            {"name": "plain"},
            {"name": "never", "execution": {"taskSupport": "forbidden"}},
            {"name": "either", "execution": {"taskSupport": "optional"}},
            {"name": "only", "execution": {"taskSupport": "required"}},
            {"name": "odd", "execution": {"taskSupport": true}},
            {"name": "odder", "execution": "required"},
            {"execution": {"taskSupport": "required"}}
        ]});
        assert_eq!(task_only_tools(&page.into()), ["only"]);
        assert!(task_only_tools(&json!({}).into()).is_empty());
    }

    #[test]
    fn a_huge_description_is_capped() {
        // Claude Code's cap since 2.1.296 — a description long enough to
        // carry real usage notes, short of a wiki page.
        assert_eq!(MAX_TOOL_DESCRIPTION_CHARS, 4096);
        let long = "x".repeat(MAX_TOOL_DESCRIPTION_CHARS + 100);
        let (tools, _) =
            parse_tools_page(&json!({"tools": [{"name": "t", "description": long}]}).into());
        assert_eq!(
            tools[0].description.chars().count(),
            MAX_TOOL_DESCRIPTION_CHARS
        );
    }

    #[test]
    fn call_params_keep_objects_and_wrap_everything_else() {
        assert_eq!(
            call_params("ask", &json!({"q": "hi"})),
            json!({"name": "ask", "arguments": {"q": "hi"}})
        );
        assert_eq!(
            call_params("ask", &Value::Null),
            json!({"name": "ask", "arguments": {}})
        );
        assert_eq!(
            call_params("ask", &json!([1])),
            json!({"name": "ask", "arguments": {"value": [1]}})
        );
    }

    #[test]
    fn call_results_map_text_errors_and_images() {
        let lone = parse_call_result(&json!({"content": [{"type": "text", "text": "hello"}]}));
        assert_eq!(lone.text, "hello");
        assert!(lone.ok);
        assert!(lone.image.is_none());

        let err = parse_call_result(&json!({
            "isError": true,
            "content": [{"type": "text", "text": "boom"}]
        }));
        assert_eq!(err.text, "boom");
        assert!(!err.ok);

        let multi = parse_call_result(&json!({"content": [
            {"type": "text", "text": "a"},
            {"type": "text", "text": "b"}
        ]}));
        assert_eq!(multi.text, "a\nb");

        let image = parse_call_result(&json!({"content": [
            {"type": "image", "data": "AAAA", "mimeType": "image/png"}
        ]}));
        assert_eq!(image.image.as_deref(), Some("data:image/png;base64,AAAA"));
        assert_eq!(image.text, "[image: image/png]");

        let structured = parse_call_result(&json!({
            "content": [],
            "structuredContent": {"result": "ok"}
        }));
        assert!(structured.text.contains("\"result\""));

        let empty = parse_call_result(&json!({}));
        assert_eq!(empty.text, "(no content)");
        let empty_err = parse_call_result(&json!({"isError": true}));
        assert_eq!(empty_err.text, "tool call failed");
    }

    /// Binary content never reaches the model as base64 text: a second
    /// image, audio and a blob resource are named in one line each, a link
    /// says where it points, and an embedded text resource is its text.
    #[test]
    fn non_text_content_is_described_never_dumped() {
        let base64 = "QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFB".repeat(40);
        let outcome = parse_call_result(&json!({"content": [
            {"type": "image", "data": "AAAA", "mimeType": "image/png"},
            {"type": "image", "data": base64, "mimeType": "image/jpeg"},
            {"type": "audio", "data": base64, "mimeType": "audio/wav"},
            {"type": "resource_link", "uri": "file:///r/a.txt", "name": "a.txt",
             "mimeType": "text/plain"},
            {"type": "resource", "resource": {"uri": "file:///r/b.md", "text": "# B"}},
            {"type": "resource", "resource": {"uri": "file:///r/c.bin", "blob": base64,
             "mimeType": "application/octet-stream"}}
        ]}));
        assert!(outcome.ok);
        assert_eq!(outcome.image.as_deref(), Some("data:image/png;base64,AAAA"));
        assert!(!outcome.text.contains("QUFB"), "{}", outcome.text);
        assert!(
            outcome.text.contains("[image: image/jpeg"),
            "{}",
            outcome.text
        );
        assert!(
            outcome.text.contains("[audio: audio/wav"),
            "{}",
            outcome.text
        );
        assert!(outcome.text.contains("a.txt") && outcome.text.contains("file:///r/a.txt"));
        assert!(outcome.text.contains("# B"), "{}", outcome.text);
        assert!(outcome.text.contains("file:///r/c.bin"), "{}", outcome.text);
    }

    /// 2026-07-28: "an empty string is a valid cursor and thus MUST NOT be
    /// treated as the end of results".
    #[test]
    fn an_empty_cursor_continues_the_listing() {
        let (_, cursor) = parse_tools_page(&json!({"tools": [], "nextCursor": ""}).into());
        assert_eq!(cursor.as_deref(), Some(""));
        let (_, cursor) = parse_tools_page(&json!({"tools": []}).into());
        assert_eq!(cursor, None);
    }
}
