//! The per-server connect sequence (`docs/extensions/mcp.md`): build the transport,
//! detect the server's era — a modern (2026-07-28) `server/discover` probe
//! first, falling back to the legacy `initialize` handshake when the server
//! answers with anything but a modern error — then drain `tools/list`; with
//! the streamable-HTTP → legacy-SSE fallback for a bare-`url` config, and a
//! 401 resolving as **NeedsAuth** for the OAuth flow.
//!
//! **Nothing here is remembered between connects.** The era and the
//! revision are re-derived from the server every time, because they are
//! facts about the server *now*: a remembered `legacy` verdict skipped the
//! probe against a dual-era server, which answers the handshake happily —
//! so the revision it reported (and the `/mcp` page showed) stayed a
//! revision behind the server it was talking to, for good. And since the
//! fallback arm is "anything that is not a modern error", one probe that
//! merely timed out — a proxy blip, a server still booting — wrote that
//! verdict just as permanently.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::json_text::JsonText;
use crate::mcp::{
    ExcludedTool, LEGACY_PROTOCOL_VERSION, MAX_SERVER_SKILLS, McpPromptInfo, McpResourceInfo,
    McpResourceTemplate, McpServerConfig, McpSkillInfo, McpToolInfo, PROTOCOL_VERSION, ParamHeader,
    ServerIdentity, TASK_ONLY_PROBLEM, choose_version, discover_params, initialize_params_for,
    input_schema_problem, is_modern_error, list_params, page_problem, param_headers,
    parse_discover, parse_initialize, parse_prompts_page, parse_resources_page, parse_skills_page,
    parse_templates_page, parse_tools_page, result_type_problem, task_only_tools,
    unsupported_versions,
};
use crate::stream::CancelToken;

use super::transport::{
    HttpTransport, MAX_MESSAGE_BYTES, RemoteHeaders, SseTransport, StdioTransport, Transport,
    TransportError,
};

/// The page/entry caps one of a server's lists is read under (codex's
/// `MAX_MCP_CATALOG_ITEMS` posture — a runaway cursor must terminate).
const MAX_LIST_PAGES: usize = 100;
const MAX_LIST_ITEMS: usize = 2048;

/// The most its pages may hold together: what one message may. All of a list
/// is kept while its server is connected, and pages are for splitting it, not
/// for making it larger.
const MAX_LIST_BYTES: usize = MAX_MESSAGE_BYTES;

/// The largest pagination cursor sent back — an opaque token has no reason
/// to be bigger, and a server growing it page by page is not paging.
pub(super) const MAX_CURSOR_BYTES: usize = 64 * 1024;

/// The modern probe's deadline slice. A modern server answers
/// `server/discover` at once and a legacy one errors it at once, so the
/// slice only matters for a server that answers *nothing* (which JSON-RPC
/// forbids but the spec's era recipe plans for) — the remaining budget still
/// has to cover the legacy handshake that follows.
const MODERN_PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Why a connect failed, as the manager records it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectError {
    /// The server wants OAuth. Carries the `WWW-Authenticate` challenge when
    /// one was sent (the discovery seed).
    NeedsAuth(Option<String>),
    /// Everything else, with the story the `✘ failed` detail row shows.
    Failed(String),
}

impl ConnectError {
    fn from_transport(e: TransportError) -> Self {
        match e {
            TransportError::NeedsAuth(challenge) => Self::NeedsAuth(challenge),
            other => Self::Failed(other.to_string()),
        }
    }
}

/// Why a handshake over streamable HTTP failed: a [`ConnectError`], or the
/// one refusal the spec says to answer by trying the legacy HTTP+SSE
/// transport (`400`/`404`/`405` to `initialize`, no modern error body —
/// `TransportError::HttpRefused`). Kept apart so the fallback keys on what
/// happened rather than on the words a message happens to use.
enum Handshake {
    Error(ConnectError),
    Refused(String),
}

impl From<ConnectError> for Handshake {
    fn from(error: ConnectError) -> Self {
        Self::Error(error)
    }
}

impl Handshake {
    /// A refusal no fallback answered is an ordinary failure.
    fn settle(self) -> ConnectError {
        match self {
            Self::Error(error) => error,
            Self::Refused(detail) => ConnectError::Failed(detail),
        }
    }
}

/// What is left of a connect's budget — every step draws on the one
/// deadline, so the whole sequence, not each request, is what it bounds.
fn left(until: Instant) -> Duration {
    until.saturating_duration_since(Instant::now())
}

/// A connected server: its live transport, identity, and tool list. The
/// revision this connect settled on rides `identity.protocol_version` — it
/// is the server's own answer, never a remembered one.
pub struct Connection {
    pub transport: Transport,
    pub identity: ServerIdentity,
    pub tools: Vec<McpToolInfo>,
    /// The tools the server listed that can't be offered to the model
    /// ([`crate::mcp::input_schema_problem`],
    /// [`crate::mcp::task_only_tools`]) — set aside here, by name and
    /// with the reason, so one broken definition never rides every request.
    pub excluded: Vec<ExcludedTool>,
}

/// Connect one server end to end. `bearer` is the stored OAuth access token
/// when one exists; `deadline` bounds the whole sequence — the probe, the
/// handshake, every page of the listing and an SSE fallback all draw on it.
/// A stdio server launches detached through the `setsid` binary, or attached
/// where there is none; [`connect_with_helper`] names this binary for the
/// tier that re-execs it.
pub fn connect(
    config: &McpServerConfig,
    bearer: Option<String>,
    cwd: Option<&std::path::Path>,
    deadline: Duration,
    cancel: &CancelToken,
) -> Result<Connection, ConnectError> {
    connect_with_helper(config, bearer, cwd, None, deadline, cancel)
}

/// [`connect`] with `detach_helper` — this binary, resolved at the boundary
/// (`std::env::current_exe`) — for the launch tier that re-execs it, which is
/// what keeps a stdio server off the TUI's terminal where no `setsid` binary
/// exists (macOS, minimal images; `docs/tools/tty-detach.md`).
pub fn connect_with_helper(
    config: &McpServerConfig,
    bearer: Option<String>,
    cwd: Option<&std::path::Path>,
    detach_helper: Option<&std::path::Path>,
    deadline: Duration,
    cancel: &CancelToken,
) -> Result<Connection, ConnectError> {
    let until = Instant::now() + deadline;
    match config {
        McpServerConfig::Stdio {
            command,
            args,
            env,
            cwd: own,
        } => {
            // The server's own working directory, when its entry names one
            // (a plugin's server starts in its plugin's root); the session's
            // otherwise.
            let cwd = own.as_deref().map(std::path::Path::new).or(cwd);
            let transport = StdioTransport::spawn(command, args, env, cwd, detach_helper)
                .map_err(ConnectError::from_transport)?;
            // Fold the child's stderr into a handshake failure so a crashing
            // server explains itself (`npx` printing a download error, say) —
            // read once the handshake has failed, when there is something in
            // it (read at spawn, it was empty every time).
            let stderr = transport.stderr_handle();
            handshake(Transport::Stdio(transport), until, cancel).map_err(|e| match e.settle() {
                ConnectError::Failed(detail) => {
                    // A beat for the reader to catch the server's last words.
                    std::thread::sleep(Duration::from_millis(50));
                    let stderr = stderr.lock().map(|s| s.clone()).unwrap_or_default();
                    let tail = stderr.trim();
                    if tail.is_empty() || detail.contains(tail) {
                        ConnectError::Failed(detail)
                    } else {
                        ConnectError::Failed(format!("{detail} ({tail})"))
                    }
                }
                other => other,
            })
        }
        McpServerConfig::Http {
            url,
            headers,
            sse_fallback,
            ..
        } => {
            let remote = RemoteHeaders {
                headers: headers.clone(),
                bearer: bearer.clone(),
            };
            let http = HttpTransport::new(url.clone(), remote.clone());
            match handshake(Transport::Http(http), until, cancel) {
                Ok(connection) => Ok(connection),
                // The spec's compat recipe: a bare-`url` config whose
                // streamable POST is refused retries the same URL as a
                // legacy SSE server. A 401 is NOT a refusal — it is an
                // answer (authenticate first) — and neither is a 403 or a
                // 5xx. Both answers are kept when the fallback fails too:
                // the first is usually the one that explains.
                Err(Handshake::Refused(detail)) if *sse_fallback => {
                    match connect_sse(url, remote, until, cancel) {
                        Ok(connection) => Ok(connection),
                        Err(Handshake::Error(ConnectError::NeedsAuth(challenge))) => {
                            Err(ConnectError::NeedsAuth(challenge))
                        }
                        Err(sse) => Err(ConnectError::Failed(format!(
                            "{detail}; as a legacy SSE server: {}",
                            match sse.settle() {
                                ConnectError::Failed(why) => why,
                                ConnectError::NeedsAuth(_) => "authentication required".into(),
                            }
                        ))),
                    }
                }
                Err(e) => Err(e.settle()),
            }
        }
        McpServerConfig::Sse { url, headers, .. } => connect_sse(
            url,
            RemoteHeaders {
                headers: headers.clone(),
                bearer,
            },
            until,
            cancel,
        )
        .map_err(Handshake::settle),
    }
}

fn connect_sse(
    url: &str,
    remote: RemoteHeaders,
    until: Instant,
    cancel: &CancelToken,
) -> Result<Connection, Handshake> {
    let transport = SseTransport::connect(url, remote, left(until), cancel)
        .map_err(ConnectError::from_transport)?;
    handshake(Transport::Sse(transport), until, cancel)
}

/// The protocol sequence over an open transport: era detection (the spec's
/// own recipe — probe modern, allowlist the modern error codes, anything
/// else is a legacy server), then the era's handshake, then the tools drain.
/// It runs in full at **every** connect: the era is a property of the server
/// as it is right now, and a server that gains (or drops) modern support
/// between launches has to be believed the next time we ask, not the last.
fn handshake(
    mut transport: Transport,
    until: Instant,
    cancel: &CancelToken,
) -> Result<Connection, Handshake> {
    // The legacy HTTP+SSE transport predates the modern era by definition —
    // its servers speak 2024-11-05 — so only stdio and streamable HTTP probe.
    if matches!(transport, Transport::Sse(_)) {
        return legacy_handshake(transport, LEGACY_PROTOCOL_VERSION, until, cancel);
    }
    transport.set_modern(PROTOCOL_VERSION);
    let probe = transport.request(
        "server/discover",
        discover_params(PROTOCOL_VERSION),
        MODERN_PROBE_TIMEOUT.min(left(until)),
        cancel,
    );
    let legacy_version = match probe {
        Ok(result) if result_type_problem(&result).is_some() => {
            let problem = result_type_problem(&result).unwrap_or_default();
            return Err(ConnectError::Failed(format!("server/discover: {problem}")).into());
        }
        // Every modern answer names the revisions the server speaks. One that
        // doesn't may be an older server's, which meets any method it doesn't
        // know with an empty result: the older handshake is asked for, and
        // only a server that has none is taken at its word.
        Ok(result) if !result["supportedVersions"].is_array() => {
            transport.set_legacy();
            match initialize(&transport, LEGACY_PROTOCOL_VERSION, until, cancel) {
                Err(TransportError::Rpc(_) | TransportError::HttpRefused(_)) => {
                    transport.set_modern(PROTOCOL_VERSION);
                    let (identity, _) = parse_discover(&result, PROTOCOL_VERSION);
                    return Ok(finish(transport, identity, until, cancel)?);
                }
                answered => {
                    let version = LEGACY_PROTOCOL_VERSION;
                    return greet(transport, answered, version, until, cancel);
                }
            }
        }
        Ok(result) => {
            // A modern server. Its identity rides the discover result
            // (`serverInfo` in the `_meta`) — and so does the list of
            // revisions it actually speaks, which is the whole point of
            // asking: the settled revision is the newest **it names** that
            // we share, not the one we happened to propose. A list that
            // shares nothing modern with us is a server whose next request
            // would be refused, so it goes on through the handshake at the
            // revision it *did* name.
            let (identity, supported) = parse_discover(&result, PROTOCOL_VERSION);
            match choose_version(&supported) {
                Some(version) if version != PROTOCOL_VERSION => version,
                // Either it named our revision, or it named none we know —
                // and it answered a request sent under ours, which is the
                // spec's own definition of accepting it.
                _ => return Ok(finish(transport, identity, until, cancel)?),
            }
        }
        // Auth outranks era: the server wants credentials before it will
        // tell us anything — answer that first (era detection runs again on
        // the authenticated reconnect, like every other connect).
        Err(e @ (TransportError::NeedsAuth(_) | TransportError::Cancelled)) => {
            return Err(ConnectError::from_transport(e).into());
        }
        Err(TransportError::Rpc(error)) if is_modern_error(error.code) => {
            // A modern server that doesn't speak our modern revision names
            // what it does support (-32022): a shared legacy revision falls
            // back to the handshake proposing exactly that; nothing shared
            // is a genuine mismatch worth its words.
            let supported = unsupported_versions(&error).unwrap_or_default();
            match choose_version(&supported) {
                Some(version) if version != PROTOCOL_VERSION => version,
                _ => {
                    let mut why = format!("the server rejected the modern handshake: {error}");
                    if !supported.is_empty() {
                        why.push_str(&format!(" (it supports: {})", supported.join(", ")));
                    }
                    return Err(ConnectError::Failed(why).into());
                }
            }
        }
        // Everything else — a legacy error code (commonly -32601), an HTTP
        // refusal, a probe nothing answered — is a legacy server. The spec
        // forbids keying this on one specific code.
        Err(_) => LEGACY_PROTOCOL_VERSION,
    };
    legacy_handshake(transport, legacy_version, until, cancel)
}

/// The legacy handshake: `initialize` (proposing `version`) →
/// `notifications/initialized`, the server's settled revision echoed on
/// later streamable-HTTP requests. Both are safe to send twice, and go
/// again when they got no answer or one that says try again
/// ([`Transport::request_retrying`]) — a server still starting behind its
/// gateway must not read `✘ failed` for one bad moment. The era probe before
/// them is not: whatever it meets, this handshake is what comes next.
fn legacy_handshake(
    mut transport: Transport,
    version: &str,
    until: Instant,
    cancel: &CancelToken,
) -> Result<Connection, Handshake> {
    transport.set_legacy();
    let answered = initialize(&transport, version, until, cancel);
    greet(transport, answered, version, until, cancel)
}

/// Ask a server spoken to as an older one to begin, at `version`.
fn initialize(
    transport: &Transport,
    version: &str,
    until: Instant,
    cancel: &CancelToken,
) -> Result<Value, TransportError> {
    let params = initialize_params_for(version);
    transport.request_retrying("initialize", params, left(until), cancel)
}

/// The rest of the legacy handshake, from what `initialize` at `version`
/// `answered`.
fn greet(
    transport: Transport,
    answered: Result<Value, TransportError>,
    version: &str,
    until: Instant,
    cancel: &CancelToken,
) -> Result<Connection, Handshake> {
    let result = match answered {
        Ok(result) => result,
        // The one answer the legacy-SSE fallback is for.
        Err(TransportError::HttpRefused(detail)) => {
            return Err(Handshake::Refused(format!(
                "server refused the request: {detail}"
            )));
        }
        Err(e) => return Err(ConnectError::from_transport(e).into()),
    };
    let mut identity = parse_initialize(&result);
    if let Transport::Http(http) = &transport {
        http.set_protocol_version(&identity.protocol_version);
    }
    transport
        .notify_retrying(
            "notifications/initialized",
            Value::Null,
            left(until),
            cancel,
        )
        .map_err(ConnectError::from_transport)?;
    // What the *server* answered is the settled revision — including when
    // it answered nothing at all (a pre-`protocolVersion` server), where the
    // proposal we sent is the only revision either side ever named. Filled
    // in after the header above deliberately: a server that named none gets
    // no `MCP-Protocol-Version` echoed back at it.
    if identity.protocol_version.trim().is_empty() {
        identity.protocol_version = version.to_string();
    }
    Ok(finish(transport, identity, until, cancel)?)
}

/// The `tools/list` drain over a settled transport — both eras end here. A
/// server whose capabilities name no `tools` (one serving only resources or
/// prompts) has nothing to list, so it isn't asked: it connects with none.
/// What else it offers is not the connect's business: [`list_prompts`] and
/// its siblings ask for it once the tools are in use.
fn finish(
    transport: Transport,
    identity: ServerIdentity,
    until: Instant,
    cancel: &CancelToken,
) -> Result<Connection, ConnectError> {
    let lists_tools =
        identity.capabilities.is_empty() || identity.capabilities.iter().any(|c| c == "tools");
    let (tools, excluded) = if lists_tools {
        list_tools(&transport, until, cancel)?
    } else {
        (Vec::new(), Vec::new())
    };
    Ok(Connection {
        transport,
        identity,
        tools,
        excluded,
    })
}

/// List a settled transport's tools — every page — set aside the ones the
/// model can't be offered, and arm the transport's `x-mcp-header` mirror
/// with the rest's declarations. What a connect ends on, and what a call
/// refused with `-32020 HeaderMismatch` runs again before its one retry
/// (the spec's "SHOULD call `tools/list` to check for changes").
pub(super) fn list_tools(
    transport: &Transport,
    until: Instant,
    cancel: &CancelToken,
) -> Result<(Vec<McpToolInfo>, Vec<ExcludedTool>), ConnectError> {
    // Tasks of the 2025-11-25 kind are a tool's own to ask for. Those of
    // today are the server's, so nothing a modern tool says of them counts.
    // What a tool says stays with it: a reading that starts over drops both.
    let tools = drain(
        transport,
        "tools/list",
        |page| {
            let task_only = if transport.is_modern() {
                Vec::new()
            } else {
                task_only_tools(page)
            };
            let (tools, next) = parse_tools_page(page);
            let tools = tools.into_iter().map(|tool| {
                let is_task_only = task_only.contains(&tool.name);
                (tool, is_task_only)
            });
            (tools.collect(), next)
        },
        |(tool, _)| &tool.name,
        until,
        cancel,
    )?;
    let (tools, excluded, declarations) =
        set_aside_unusable(tools, transport.mirrors_param_headers());
    transport.set_param_headers(declarations);
    Ok((tools, excluded))
}

/// List a settled transport's prompts — every page. Asked once the server is
/// connected, and only of one that declares them
/// (`docs/extensions/mcp-prompts.md`).
pub fn list_prompts(
    transport: &Transport,
    until: Instant,
    cancel: &CancelToken,
) -> Result<Vec<McpPromptInfo>, ConnectError> {
    drain(
        transport,
        "prompts/list",
        parse_prompts_page,
        |prompt| &prompt.name,
        until,
        cancel,
    )
}

/// List a settled transport's resources and the templates of more — every
/// page of both (`docs/extensions/mcp-resources.md`). Asked like
/// [`list_prompts`]. Templates that can't be read cost nothing but
/// themselves.
pub fn list_resources(
    transport: &Transport,
    until: Instant,
    cancel: &CancelToken,
) -> Result<(Vec<McpResourceInfo>, Vec<McpResourceTemplate>), ConnectError> {
    let resources = drain(
        transport,
        "resources/list",
        parse_resources_page,
        |resource| &resource.uri,
        until,
        cancel,
    )?;
    let templates = drain(
        transport,
        "resources/templates/list",
        parse_templates_page,
        |template| &template.uri_template,
        until,
        cancel,
    )
    .unwrap_or_default();
    Ok((resources, templates))
}

/// List a settled transport's skills — every page, as many of them as a
/// session takes from one server (`docs/extensions/mcp-skills.md`). Asked
/// like [`list_prompts`], and only of a server that declares the extension.
pub fn list_skills(
    transport: &Transport,
    until: Instant,
    cancel: &CancelToken,
) -> Result<Vec<McpSkillInfo>, ConnectError> {
    let mut skills = drain(
        transport,
        "skills/list",
        parse_skills_page,
        |skill| &skill.uri,
        until,
        cancel,
    )?;
    skills.truncate(MAX_SERVER_SKILLS);
    Ok(skills)
}

/// Read one of a server's lists to its end, page by page, each entry once by
/// its name. A page that got no answer, or one that says try again, is asked
/// for again ([`Transport::request_page`]); a cursor the server no
/// longer takes — the list changed under it — starts the reading over, once.
/// What goes past a cap isn't taken: the list is what came before it.
fn drain<T>(
    transport: &Transport,
    method: &str,
    mut parse: impl FnMut(&JsonText) -> (Vec<T>, Option<String>),
    name: fn(&T) -> &String,
    until: Instant,
    cancel: &CancelToken,
) -> Result<Vec<T>, ConnectError> {
    let mut entries: Vec<T> = Vec::new();
    let mut listed: HashSet<String> = HashSet::new();
    let mut cursor: Option<String> = None;
    // Every cursor sent so far: a server that hands back one it already
    // gave — not only the one just used — has started a cycle, and would
    // otherwise be paged through until `MAX_LIST_PAGES`.
    let mut sent: HashSet<String> = HashSet::new();
    let mut restarted = false;
    let mut room = MAX_LIST_BYTES;
    for page_number in 0..MAX_LIST_PAGES {
        let page = match transport.request_page(
            method,
            list_params(cursor.as_deref()),
            left(until),
            cancel,
        ) {
            Ok(page) => page,
            // A server that doesn't do this list at all says so with
            // method-not-found: it has none, and hasn't failed.
            Err(TransportError::Rpc(error)) if error.code == -32601 && page_number == 0 => {
                break;
            }
            Err(TransportError::Rpc(error))
                if error.code == -32602 && cursor.is_some() && !restarted =>
            {
                restarted = true;
                entries.clear();
                listed.clear();
                sent.clear();
                cursor = None;
                room = MAX_LIST_BYTES;
                continue;
            }
            Err(e) => return Err(ConnectError::from_transport(e)),
        };
        if let Some(problem) = page_problem(&page) {
            return Err(ConnectError::Failed(format!("{method}: {problem}")));
        }
        let size = page.as_str().len();
        // The first page was let in as a message.
        if cursor.is_some() && size > room {
            break;
        }
        room = room.saturating_sub(size);
        let (page_entries, next) = parse(&page);
        // An entry a later page lists again is the same entry.
        entries.extend(
            page_entries
                .into_iter()
                .filter(|entry| listed.insert(name(entry).clone())),
        );
        if entries.len() > MAX_LIST_ITEMS {
            entries.truncate(MAX_LIST_ITEMS);
            break;
        }
        match next {
            Some(next) if next.len() <= MAX_CURSOR_BYTES && sent.insert(next.clone()) => {
                cursor = Some(next);
            }
            // The end — or a cursor too large to be honest, or one already
            // sent.
            _ => break,
        }
    }
    Ok(entries)
}

/// Split a listing into the tools the model can be offered and the ones that
/// can't be: those no repair makes usable ([`input_schema_problem`]) and those
/// marked as [`task_only_tools`]. When the transport mirrors
/// `x-mcp-header` parameters (`mirror`), each usable tool's declarations come
/// with it, a tool whose annotations break the rules being one the client MUST
/// refuse ([`param_headers`]).
fn set_aside_unusable(
    tools: Vec<(McpToolInfo, bool)>,
    mirror: bool,
) -> (
    Vec<McpToolInfo>,
    Vec<ExcludedTool>,
    HashMap<String, Vec<ParamHeader>>,
) {
    let mut usable = Vec::with_capacity(tools.len());
    let mut excluded = Vec::new();
    let mut declarations = HashMap::new();
    for (tool, is_task_only) in tools {
        let schema = tool.input_schema.value();
        let problem = is_task_only
            .then(|| TASK_ONLY_PROBLEM.to_string())
            .or_else(|| input_schema_problem(&schema))
            .map(Err)
            .unwrap_or_else(|| {
                if mirror {
                    param_headers(&schema)
                } else {
                    Ok(Vec::new())
                }
            });
        match problem {
            Ok(headers) => {
                if !headers.is_empty() {
                    declarations.insert(tool.name.clone(), headers);
                }
                usable.push(tool);
            }
            Err(reason) => excluded.push(ExcludedTool {
                name: tool.name,
                reason,
            }),
        }
    }
    (usable, excluded, declarations)
}

// Windows runs the test executable itself as the stdio server. Both sets
// of tests use this harness; no shell, interpreter or build-time binary is
// needed. Unix retains its existing scripted fixtures.
#[cfg(all(test, windows))]
pub(super) mod stdio_fixture {
    use super::{Duration, McpServerConfig, Value};
    use serde_json::json;
    use std::io::BufRead;
    use std::path::Path;

    const CHILD_ENV: &str = "ALTER_ZERO_TEST_MCP_STDIO";
    const CLIENT_CHILD: &str = "llm::mcp::client::stdio_fixture::windows_stdio_fixture";

    pub fn config(test: &str, case: &str, args: &[&str]) -> McpServerConfig {
        McpServerConfig::Stdio {
            command: std::env::current_exe()
                .unwrap()
                .into_os_string()
                .into_string()
                .unwrap(),
            args: ["--exact", test, "--nocapture", "--", case]
                .into_iter()
                .chain(args.iter().copied())
                .map(str::to_owned)
                .collect(),
            env: [(CHILD_ENV.to_string(), "1".to_string())].into(),
            cwd: None,
        }
    }

    pub fn client_config(case: &str, args: &[&str]) -> McpServerConfig {
        config(CLIENT_CHILD, case, args)
    }

    pub fn canned(lines: &[&str], mark_on_eof: Option<&Path>) -> McpServerConfig {
        let lines = serde_json::to_string(lines).unwrap();
        let marker = mark_on_eof.map_or("", |path| path.to_str().unwrap());
        // Leave later arguments uninterpreted: one test appends a literal
        // `${VAR}` to prove the manager did not expand it.
        client_config("canned", &[&lines, marker])
    }

    pub fn args() -> Option<impl Iterator<Item = String>> {
        std::env::var_os(CHILD_ENV)?;
        // libtest may already have written a "test …" prefix. The protocol
        // reader ignores harness chatter, but our first JSON frame needs its
        // own line. println! flushes each newline before the stdin wait.
        println!();
        Some(std::env::args().skip_while(|arg| arg != "--").skip(1))
    }

    pub fn drain() {
        std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink()).unwrap();
    }

    pub fn serve(mut handle: impl FnMut(&str, &Value)) {
        for line in std::io::stdin().lock().lines() {
            let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
            if let Some(method) = request["method"].as_str() {
                handle(method, &request);
            }
        }
    }

    pub fn answer(request: &Value, result: Value) {
        println!(
            "{}",
            json!({"jsonrpc":"2.0", "id":request["id"], "result":result})
        );
    }

    pub fn method_not_found(request: &Value) {
        println!(
            "{}",
            json!({"jsonrpc":"2.0", "id":request["id"],
            "error":{"code":-32601,"message":"method not found"}})
        );
    }

    pub fn discover(capabilities: Value) -> Value {
        json!({"resultType":"complete", "supportedVersions":[super::PROTOCOL_VERSION],
            "capabilities":capabilities, "ttlMs":0, "cacheScope":"public"})
    }

    pub fn tools(names: &[&str]) -> Value {
        json!({"resultType":"complete", "tools": names.iter()
            .map(|name| json!({"name":name,"inputSchema":{"type":"object"}}))
            .collect::<Vec<_>>()})
    }

    #[test]
    fn windows_stdio_fixture() {
        let Some(mut args) = args() else { return };
        match args.next().unwrap().as_str() {
            "canned" => {
                let lines: Vec<String> = serde_json::from_str(&args.next().unwrap()).unwrap();
                for line in lines {
                    println!("{line}");
                }
                drain();
                let marker = args.next().unwrap();
                if !marker.is_empty() {
                    std::fs::write(marker, "closed").unwrap();
                }
            }
            "stalled" => {
                eprintln!("npm warn: still downloading");
                drain();
            }
            "dead" => {
                eprintln!("install failed");
                std::process::exit(3);
            }
            "slow-pages" => serve(|method, request| match method {
                "server/discover" => answer(request, discover(json!({"tools":{}}))),
                "tools/list" => {
                    std::thread::sleep(Duration::from_millis(400));
                    let mut page = tools(&[]);
                    page["nextCursor"] = json!(format!("p{}", request["id"]));
                    answer(request, page);
                }
                _ => {}
            }),
            "repeated-cursor" => serve(|method, request| match method {
                "server/discover" => answer(request, discover(json!({"tools":{}}))),
                "tools/list" => {
                    let (mut page, next) = match request["params"]["cursor"].as_str() {
                        Some("B") => (tools(&["three", "one"]), ""),
                        Some("") => (tools(&["two"]), "B"),
                        None => (tools(&["one"]), "B"),
                        cursor => panic!("unexpected cursor: {cursor:?}"),
                    };
                    page["nextCursor"] = json!(next);
                    answer(request, page);
                }
                _ => {}
            }),
            "older-versions" => serve(|method, request| match method {
                "server/discover" => {
                    let mut probe = discover(json!({"tools":{}}));
                    probe["supportedVersions"] = json!(["2025-11-25", "2025-06-18"]);
                    answer(request, probe);
                }
                "initialize" => answer(
                    request,
                    json!({"protocolVersion":"2025-11-25",
                    "capabilities":{"tools":{}}, "serverInfo":{"name":"picky","version":"9"}}),
                ),
                "tools/list" => answer(request, tools(&["echo"])),
                _ => {}
            }),
            case => panic!("unknown MCP client fixture: {case}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::transport::fixture::{LONG, http_fixture, result_for, write_json};
    use super::*;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Some older servers meet every method they don't know with an empty
    /// result. To the probe that says nothing: whether a server is an older
    /// one shows in whether it has the older handshake.
    #[test]
    fn a_probe_answered_without_versions_leaves_the_era_open() {
        for older in [true, false] {
            let (asked, asks) = std::sync::mpsc::channel();
            let url = http_fixture(move |seen, stream| {
                let _ = asked.send(seen.rpc_method().to_string());
                let answer = match seen.rpc_method() {
                    "initialize" if older => json!({
                        "protocolVersion": "2025-11-25",
                        "capabilities": {"tools": {}},
                        "serverInfo": {"name": "loose", "version": "1"}
                    }),
                    "initialize" => {
                        let refusal = json!({
                            "jsonrpc": "2.0",
                            "id": seen.body["id"],
                            "error": {"code": -32601, "message": "Method not found"}
                        });
                        return write_json(stream, "404 Not Found", "", &refusal);
                    }
                    "tools/list" => json!({"tools": [
                        {"name": "echo", "inputSchema": {"type": "object"}}
                    ]}),
                    _ => json!({}),
                };
                write_json(stream, "200 OK", "", &result_for(seen, answer));
            });
            let config = McpServerConfig::Http {
                url,
                headers: Default::default(),
                sse_fallback: true,
                oauth: None,
            };
            let connection =
                connect(&config, None, None, LONG, &CancelToken::new()).expect("connected");
            assert_eq!(connection.tools.len(), 1);
            let settled = if older {
                "2025-11-25"
            } else {
                PROTOCOL_VERSION
            };
            assert_eq!(connection.identity.protocol_version, settled);
            assert_eq!(connection.transport.is_modern(), !older);
            let asks: Vec<String> = asks.try_iter().collect();
            let greeted: &[&str] = if older {
                &["notifications/initialized"]
            } else {
                &[]
            };
            let expected = [&["server/discover", "initialize"], greeted, &["tools/list"]].concat();
            assert_eq!(asks, expected);
        }
    }

    /// A canned streamable-HTTP MCP server on a real socket: answers each
    /// POST by matching the request's method. Returns its URL.
    fn spawn_http_fixture() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                let mut content_length = 0usize;
                // Request line + headers.
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
                        break;
                    }
                    if let Some(rest) = header.to_ascii_lowercase().strip_prefix("content-length:")
                    {
                        content_length = rest.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; content_length];
                let _ = reader.read_exact(&mut body);
                let body = String::from_utf8_lossy(&body).to_string();
                let id = serde_json::from_str::<Value>(&body)
                    .ok()
                    .and_then(|v| v.get("id").and_then(Value::as_u64));
                let method = serde_json::from_str::<Value>(&body)
                    .ok()
                    .and_then(|v| v.get("method").and_then(Value::as_str).map(str::to_string))
                    .unwrap_or_default();
                let respond = |stream: &mut std::net::TcpStream,
                               status: &str,
                               extra: &str,
                               body: &str| {
                    let response = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                };
                match method.as_str() {
                    "initialize" => {
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "result": {
                                "protocolVersion": "2025-06-18",
                                "capabilities": {"tools": {}},
                                "serverInfo": {"name": "fixture", "version": "0.1"}
                            }
                        })
                        .to_string();
                        respond(&mut stream, "200 OK", "Mcp-Session-Id: sess-1\r\n", &body);
                    }
                    "notifications/initialized" => {
                        let _ = stream.write_all(
                            b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                    "tools/list" => {
                        // The response rides an SSE body — the streamable
                        // transport must drain it to the matching id.
                        let message = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "result": {"tools": [
                                {"name": "ask_question", "description": "Ask.",
                                 "inputSchema": {"type": "object", "properties": {"q": {"type": "string"}}}}
                            ]}
                        });
                        let body = format!("event: message\ndata: {message}\n\n");
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = stream.write_all(response.as_bytes());
                    }
                    "tools/call" => {
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "result": {"content": [{"type": "text", "text": "hello from fixture"}]}
                        })
                        .to_string();
                        respond(&mut stream, "200 OK", "", &body);
                    }
                    _ => {
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "error": {"code": -32601, "message": "unknown"}
                        })
                        .to_string();
                        respond(&mut stream, "200 OK", "", &body);
                    }
                }
            }
        });
        format!("http://127.0.0.1:{port}/mcp")
    }

    #[test]
    fn streamable_http_connects_and_lists_tools() {
        let url = spawn_http_fixture();
        let config = McpServerConfig::Http {
            url,
            headers: Default::default(),
            sse_fallback: false,
            oauth: None,
        };
        let cancel = CancelToken::new();
        let connection =
            connect(&config, None, None, Duration::from_secs(10), &cancel).expect("connect");
        assert_eq!(connection.identity.name, "fixture");
        assert_eq!(connection.identity.capabilities, ["tools"]);
        // The modern probe met -32601, so the legacy handshake ran and the
        // server's settled revision is the one on record.
        assert_eq!(connection.identity.protocol_version, "2025-06-18");
        assert_eq!(connection.tools.len(), 1);
        assert_eq!(connection.tools[0].name, "ask_question");
        // A call round-trips too.
        let result = connection
            .transport
            .request(
                "tools/call",
                crate::mcp::call_params("ask_question", &serde_json::json!({"q": "hi"})),
                Duration::from_secs(10),
                &cancel,
            )
            .expect("call");
        let outcome = crate::mcp::parse_call_result(&result);
        assert_eq!(outcome.text, "hello from fixture");
        assert!(outcome.ok);
    }

    /// A strict MODERN streamable-HTTP fixture: every request must carry the
    /// `Mcp-Method` header and the `_meta` version block (400 + a modern
    /// error otherwise), `tools/call` must carry `Mcp-Name` — so a green
    /// connect + call *proves* the client sends the 2026-07-28 request
    /// metadata.
    fn spawn_modern_http_fixture() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let mut content_length = 0usize;
                let mut method_header = String::new();
                let mut name_header = String::new();
                let mut version_header = String::new();
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
                        break;
                    }
                    let lower = header.to_ascii_lowercase();
                    if let Some(rest) = lower.strip_prefix("content-length:") {
                        content_length = rest.trim().parse().unwrap_or(0);
                    }
                    if let Some(rest) = lower.strip_prefix("mcp-method:") {
                        method_header = rest.trim().to_string();
                    }
                    if let Some(rest) = lower.strip_prefix("mcp-name:") {
                        name_header = rest.trim().to_string();
                    }
                    if let Some(rest) = lower.strip_prefix("mcp-protocol-version:") {
                        version_header = rest.trim().to_string();
                    }
                }
                let mut body = vec![0u8; content_length];
                let _ = reader.read_exact(&mut body);
                let body = String::from_utf8_lossy(&body).to_string();
                let parsed = serde_json::from_str::<Value>(&body).unwrap_or_default();
                let id = parsed.get("id").and_then(Value::as_u64);
                let method = parsed
                    .get("method")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let meta_version = parsed
                    .get("params")
                    .and_then(|p| p.get("_meta"))
                    .and_then(|m| m.get("io.modelcontextprotocol/protocolVersion"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let respond = |stream: &mut std::net::TcpStream, status: &str, body: &str| {
                    let response = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                };
                // The strictness: modern metadata or a modern refusal.
                if method_header != method
                    || meta_version != "2026-07-28"
                    || version_header != meta_version
                    || (method == "tools/call" && name_header.is_empty())
                {
                    let body = serde_json::json!({
                        "jsonrpc": "2.0", "id": id,
                        "error": {"code": -32020, "message": "header mismatch"}
                    })
                    .to_string();
                    respond(&mut stream, "400 Bad Request", &body);
                    continue;
                }
                match method.as_str() {
                    "server/discover" => {
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "result": {
                                "resultType": "complete",
                                "supportedVersions": ["2026-07-28"],
                                "capabilities": {"tools": {}},
                                "ttlMs": 60000, "cacheScope": "public",
                                "_meta": {"io.modelcontextprotocol/serverInfo":
                                    {"name": "modern-http", "version": "1"}}
                            }
                        })
                        .to_string();
                        respond(&mut stream, "200 OK", &body);
                    }
                    "tools/list" => {
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "result": {"resultType": "complete", "tools": [
                                {"name": "greet", "description": "Greet.",
                                 "inputSchema": {"type": "object", "properties": {}}}
                            ], "ttlMs": 60000, "cacheScope": "public"}
                        })
                        .to_string();
                        respond(&mut stream, "200 OK", &body);
                    }
                    "tools/call" => {
                        // Echo the Mcp-Name header back so the test can pin
                        // its derivation.
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "result": {"resultType": "complete", "content": [
                                {"type": "text", "text": format!("named {name_header}")}
                            ]}
                        })
                        .to_string();
                        respond(&mut stream, "200 OK", &body);
                    }
                    _ => {
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "error": {"code": -32601, "message": "unknown"}
                        })
                        .to_string();
                        respond(&mut stream, "404 Not Found", &body);
                    }
                }
            }
        });
        format!("http://127.0.0.1:{port}/mcp")
    }

    #[test]
    fn a_modern_http_server_connects_statelessly_with_request_metadata() {
        let url = spawn_modern_http_fixture();
        let config = McpServerConfig::Http {
            url,
            headers: Default::default(),
            sse_fallback: false,
            oauth: None,
        };
        let cancel = CancelToken::new();
        let connection =
            connect(&config, None, None, Duration::from_secs(10), &cancel).expect("connect");
        assert_eq!(connection.identity.name, "modern-http");
        assert_eq!(connection.identity.protocol_version, "2026-07-28");
        assert_eq!(connection.tools.len(), 1);
        // A call carries the Mcp-Name header (the fixture echoes it back).
        let result = connection
            .transport
            .request(
                "tools/call",
                crate::mcp::call_params("greet", &serde_json::json!({})),
                Duration::from_secs(10),
                &cancel,
            )
            .expect("call");
        assert_eq!(crate::mcp::parse_call_result(&result).text, "named greet");
    }

    /// A modern-only server that speaks an *older* revision than ours names
    /// it in `-32022`'s data; a server whose list overlaps ours on a legacy
    /// revision gets the `initialize` handshake proposing exactly that.
    #[test]
    fn an_unsupported_version_error_negotiates_the_fallback() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let mut content_length = 0usize;
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
                        break;
                    }
                    if let Some(rest) = header.to_ascii_lowercase().strip_prefix("content-length:")
                    {
                        content_length = rest.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; content_length];
                let _ = reader.read_exact(&mut body);
                let parsed = serde_json::from_str::<Value>(&String::from_utf8_lossy(&body))
                    .unwrap_or_default();
                let id = parsed.get("id").and_then(Value::as_u64);
                let method = parsed
                    .get("method")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let proposed = parsed
                    .get("params")
                    .and_then(|p| p.get("protocolVersion"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let respond = |stream: &mut std::net::TcpStream, status: &str, body: &str| {
                    let response = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                };
                match method.as_str() {
                    "server/discover" => {
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "error": {"code": -32022, "message": "Unsupported protocol version",
                                      "data": {"supported": ["2025-06-18"],
                                               "requested": "2026-07-28"}}
                        })
                        .to_string();
                        respond(&mut stream, "400 Bad Request", &body);
                    }
                    "initialize" => {
                        // Echo the client's proposal back through
                        // serverInfo.version so the test can pin it.
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "result": {
                                "protocolVersion": "2025-06-18",
                                "capabilities": {"tools": {}},
                                "serverInfo": {"name": "negotiated", "version": proposed}
                            }
                        })
                        .to_string();
                        respond(&mut stream, "200 OK", &body);
                    }
                    "notifications/initialized" => {
                        let _ = stream.write_all(
                            b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                    _ => {
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "result": {"tools": []}
                        })
                        .to_string();
                        respond(&mut stream, "200 OK", &body);
                    }
                }
            }
        });
        let config = McpServerConfig::Http {
            url: format!("http://127.0.0.1:{port}/mcp"),
            headers: Default::default(),
            sse_fallback: false,
            oauth: None,
        };
        let cancel = CancelToken::new();
        let connection =
            connect(&config, None, None, Duration::from_secs(10), &cancel).expect("connect");
        assert_eq!(connection.identity.name, "negotiated");
        // The fallback proposed the exact revision the server named.
        assert_eq!(connection.identity.version, "2025-06-18");
        assert_eq!(connection.identity.protocol_version, "2025-06-18");
    }

    /// A legacy server whose session dies under us: it mints `s1`, serves
    /// the handshake and the listing, then 404s any request carrying `s1` —
    /// a server restart or an idle timeout, from the client's side. The
    /// spec's answer is a fresh `initialize`, and the request replays.
    #[test]
    fn an_expired_session_re_initializes_and_replays_the_request() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let mut minted = 0u32;
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let mut content_length = 0usize;
                let mut session = String::new();
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
                        break;
                    }
                    let lower = header.to_ascii_lowercase();
                    if let Some(rest) = lower.strip_prefix("content-length:") {
                        content_length = rest.trim().parse().unwrap_or(0);
                    }
                    if let Some(rest) = lower.strip_prefix("mcp-session-id:") {
                        session = rest.trim().to_string();
                    }
                }
                let mut body = vec![0u8; content_length];
                let _ = reader.read_exact(&mut body);
                let parsed = serde_json::from_str::<Value>(&String::from_utf8_lossy(&body))
                    .unwrap_or_default();
                let id = parsed.get("id").and_then(Value::as_u64);
                let method = parsed
                    .get("method")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let respond = |stream: &mut std::net::TcpStream,
                               status: &str,
                               extra: &str,
                               body: &str| {
                    let response = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                };
                // Only `s1` is dead; the session minted by the re-handshake
                // works, so a replay must succeed.
                if session == "s1" {
                    respond(&mut stream, "404 Not Found", "", "session not found");
                    continue;
                }
                match method.as_str() {
                    "server/discover" => {
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "error": {"code": -32601, "message": "method not found"}
                        })
                        .to_string();
                        respond(&mut stream, "200 OK", "", &body);
                    }
                    "initialize" => {
                        minted += 1;
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "result": {
                                "protocolVersion": "2025-11-25",
                                "capabilities": {"tools": {}},
                                "serverInfo": {"name": "sessioned", "version": "1"}
                            }
                        })
                        .to_string();
                        respond(
                            &mut stream,
                            "200 OK",
                            &format!("Mcp-Session-Id: s{minted}\r\n"),
                            &body,
                        );
                    }
                    "notifications/initialized" => {
                        let _ = stream.write_all(
                            b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                    "tools/list" => {
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "result": {"tools": [{"name": "ping",
                                "inputSchema": {"type": "object", "properties": {}}}]}
                        })
                        .to_string();
                        respond(&mut stream, "200 OK", "", &body);
                    }
                    _ => {
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "result": {"content": [{"type": "text", "text": "survived"}]}
                        })
                        .to_string();
                        respond(&mut stream, "200 OK", "", &body);
                    }
                }
            }
        });
        let config = McpServerConfig::Http {
            url: format!("http://127.0.0.1:{port}/mcp"),
            headers: Default::default(),
            sse_fallback: false,
            oauth: None,
        };
        let cancel = CancelToken::new();
        let connection =
            connect(&config, None, None, Duration::from_secs(10), &cancel).expect("connect");
        assert_eq!(connection.identity.name, "sessioned");
        // The call goes out under the now-dead `s1`; without the recovery it
        // fails outright instead of re-handshaking and replaying.
        let result = connection
            .transport
            .request(
                "tools/call",
                crate::mcp::call_params("ping", &serde_json::json!({})),
                Duration::from_secs(10),
                &cancel,
            )
            .expect("the request survives its session expiring");
        assert_eq!(crate::mcp::parse_call_result(&result).text, "survived");
    }

    #[test]
    fn every_connect_re_probes_the_servers_era() {
        // Era detection costs a round trip, and the spec allows remembering
        // the verdict across restarts — but a remembered `legacy` verdict is
        // exactly what left a dual-era server reported a revision behind
        // itself, for good: it answers the handshake happily, so the wrong
        // guess never fails and never corrects itself. The verdict is a fact
        // about the server *now*, so we pay the probe every time.
        use std::sync::atomic::{AtomicUsize, Ordering};
        let probes = std::sync::Arc::new(AtomicUsize::new(0));
        let probes_t = std::sync::Arc::clone(&probes);
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let mut content_length = 0usize;
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
                        break;
                    }
                    if let Some(rest) = header.to_ascii_lowercase().strip_prefix("content-length:")
                    {
                        content_length = rest.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; content_length];
                let _ = reader.read_exact(&mut body);
                let parsed = serde_json::from_str::<Value>(&String::from_utf8_lossy(&body))
                    .unwrap_or_default();
                let id = parsed.get("id").and_then(Value::as_u64);
                let method = parsed
                    .get("method")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let respond = |stream: &mut std::net::TcpStream, body: &str| {
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                };
                match method.as_str() {
                    "server/discover" => {
                        probes_t.fetch_add(1, Ordering::SeqCst);
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "error": {"code": -32601, "message": "method not found"}
                        })
                        .to_string();
                        respond(&mut stream, &body);
                    }
                    "initialize" => {
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "result": {
                                "protocolVersion": "2025-11-25",
                                "capabilities": {"tools": {}},
                                "serverInfo": {"name": "cached", "version": "1"}
                            }
                        })
                        .to_string();
                        respond(&mut stream, &body);
                    }
                    "notifications/initialized" => {
                        let _ = stream.write_all(
                            b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                    _ => {
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id, "result": {"tools": []}
                        })
                        .to_string();
                        respond(&mut stream, &body);
                    }
                }
            }
        });
        let config = McpServerConfig::Http {
            url: format!("http://127.0.0.1:{port}/mcp"),
            headers: Default::default(),
            sse_fallback: false,
            oauth: None,
        };
        let cancel = CancelToken::new();
        let first =
            connect(&config, None, None, Duration::from_secs(10), &cancel).expect("first connect");
        assert_eq!(probes.load(Ordering::SeqCst), 1);
        assert_eq!(first.identity.protocol_version, "2025-11-25");
        drop(first);
        // The next connect asks again — nothing carried over.
        let second =
            connect(&config, None, None, Duration::from_secs(10), &cancel).expect("second connect");
        assert_eq!(
            probes.load(Ordering::SeqCst),
            2,
            "the era must be re-detected at every connect"
        );
        assert_eq!(second.identity.name, "cached");
        assert_eq!(second.identity.protocol_version, "2025-11-25");
    }

    /// A 401 server resolves as NeedsAuth with the challenge captured.
    #[test]
    fn a_401_resolves_as_needs_auth() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok() && line.trim() != "" {
                    line.clear();
                }
                let _ = stream.write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Bearer resource_metadata=\"https://x/.well-known/oauth-protected-resource\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        });
        let config = McpServerConfig::Http {
            url: format!("http://127.0.0.1:{port}/mcp"),
            headers: Default::default(),
            sse_fallback: false,
            oauth: None,
        };
        let cancel = CancelToken::new();
        match connect(&config, None, None, Duration::from_secs(10), &cancel) {
            Err(ConnectError::NeedsAuth(challenge)) => {
                assert!(challenge.unwrap().contains("resource_metadata"));
            }
            Err(other) => panic!("unexpected error: {other:?}"),
            Ok(_) => panic!("unexpectedly connected"),
        }
    }

    /// What a gateway answers in a server's place — nginx's page for
    /// `status`, byte for byte, under its status line.
    fn gateway_page(status: u16) -> (String, String) {
        let reason = match status {
            403 => "Forbidden",
            502 => "Bad Gateway",
            503 => "Service Temporarily Unavailable",
            other => panic!("no page for {other}"),
        };
        let page = format!(
            "<html>\r\n<head><title>{status} {reason}</title></head>\r\n<body>\r\n\
             <center><h1>{status} {reason}</h1></center>\r\n</body>\r\n</html>\r\n"
        );
        (format!("{status} {reason}"), page)
    }

    /// What a request meets in place of a scripted fixture's answer.
    #[derive(Clone, Copy)]
    enum Trouble {
        /// A gateway's web page under this status.
        Page(u16),
        /// The connection closed without a word.
        Hangup,
    }

    /// Each request a scripted fixture saw: its JSON-RPC method beside the
    /// `User-Agent` it carried.
    type SeenRequests = std::sync::Arc<std::sync::Mutex<Vec<(String, Option<String>)>>>;

    /// The methods a scripted fixture was asked, in order.
    fn methods(seen: &SeenRequests) -> Vec<String> {
        let seen = seen.lock().unwrap();
        seen.iter().map(|(method, _)| method.clone()).collect()
    }

    /// A legacy streamable-HTTP server on a real socket, each request first
    /// passing `trouble` — handed its method, how many times that method has
    /// now been asked, and the `User-Agent` it carried — which may put
    /// something in the answer's place. Returns its URL and what every
    /// request carried.
    fn spawn_scripted_http_fixture(
        trouble: impl Fn(&str, usize, Option<&str>) -> Option<Trouble> + Send + 'static,
    ) -> (String, SeenRequests) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        let seen = SeenRequests::default();
        let record = std::sync::Arc::clone(&seen);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let (mut content_length, mut agent) = (0usize, None);
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
                        break;
                    }
                    let Some((name, value)) = header.split_once(':') else {
                        continue;
                    };
                    match name.to_ascii_lowercase().as_str() {
                        "content-length" => content_length = value.trim().parse().unwrap_or(0),
                        "user-agent" => agent = Some(value.trim().to_string()),
                        _ => {}
                    }
                }
                let mut body = vec![0u8; content_length];
                let _ = reader.read_exact(&mut body);
                let message = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
                let id = message.get("id").cloned().unwrap_or(Value::Null);
                let method = message["method"].as_str().unwrap_or_default().to_string();
                let asked = {
                    let mut record = record.lock().unwrap();
                    record.push((method.clone(), agent.clone()));
                    record.iter().filter(|(asked, _)| *asked == method).count()
                };
                let respond = |stream: &mut std::net::TcpStream,
                               status: &str,
                               content_type: &str,
                               body: &str| {
                    let response = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                };
                match trouble(&method, asked, agent.as_deref()) {
                    Some(Trouble::Page(status)) => {
                        let (status, page) = gateway_page(status);
                        respond(&mut stream, &status, "text/html", &page);
                        continue;
                    }
                    Some(Trouble::Hangup) => continue,
                    None => {}
                }
                let result = match method.as_str() {
                    "initialize" => serde_json::json!({
                        "protocolVersion": "2025-06-18",
                        "capabilities": {"tools": {}},
                        "serverInfo": {"name": "scripted", "version": "0.1"}
                    }),
                    "notifications/initialized" => {
                        respond(&mut stream, "202 Accepted", "application/json", "");
                        continue;
                    }
                    "tools/list" => serde_json::json!({"tools": [
                        {"name": "ask_question", "description": "Ask.",
                         "inputSchema": {"type": "object", "properties": {}}}
                    ]}),
                    "tools/call" => {
                        serde_json::json!({"content": [{"type": "text", "text": "through"}]})
                    }
                    _ => {
                        let body = serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "error": {"code": -32601, "message": "unknown"}
                        })
                        .to_string();
                        respond(&mut stream, "200 OK", "application/json", &body);
                        continue;
                    }
                };
                let body =
                    serde_json::json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string();
                respond(&mut stream, "200 OK", "application/json", &body);
            }
        });
        (format!("http://127.0.0.1:{port}/mcp"), seen)
    }

    /// [`spawn_scripted_http_fixture`] behind a gateway that turns away any
    /// request naming no client — no `User-Agent`, a firewall's stock rule —
    /// with a 403 web page, before the server is asked anything.
    fn spawn_gated_http_fixture() -> (String, SeenRequests) {
        spawn_scripted_http_fixture(|_, _, agent| agent.is_none().then_some(Trouble::Page(403)))
    }

    /// Every request names this client, so a gateway that refuses requests
    /// naming none — which answered the connect with a 403 web page, the
    /// server never asked — lets the whole session through.
    #[test]
    fn a_gateway_that_refuses_unnamed_clients_lets_every_request_through() {
        let (url, seen) = spawn_gated_http_fixture();
        let config = McpServerConfig::Http {
            url,
            headers: Default::default(),
            sse_fallback: false,
            oauth: None,
        };
        let cancel = CancelToken::new();
        let connection = connect(&config, None, None, Duration::from_secs(10), &cancel)
            .unwrap_or_else(|e| panic!("the gateway turned the connect away: {e:?}"));
        assert_eq!(connection.identity.name, "scripted");
        assert_eq!(connection.tools.len(), 1);
        let result = connection
            .transport
            .request(
                "tools/call",
                crate::mcp::call_params("ask_question", &serde_json::json!({})),
                Duration::from_secs(10),
                &cancel,
            )
            .expect("call");
        assert_eq!(crate::mcp::parse_call_result(&result).text, "through");
        assert_eq!(
            methods(&seen),
            [
                "server/discover",
                "initialize",
                "notifications/initialized",
                "tools/list",
                "tools/call"
            ]
        );
        let seen = seen.lock().unwrap();
        let ours = crate::mcp::user_agent();
        for (method, agent) in seen.iter() {
            assert_eq!(agent.as_deref(), Some(ours.as_str()), "{method}");
        }
    }

    /// An entry whose `headers` name a client of their own — for a server
    /// that gates on one — sends that, never ours beside it.
    #[test]
    fn an_entry_s_own_user_agent_is_the_one_sent() {
        let (url, seen) = spawn_gated_http_fixture();
        let config = McpServerConfig::Http {
            url,
            headers: [("User-Agent".to_string(), "their-client/2".to_string())].into(),
            sse_fallback: false,
            oauth: None,
        };
        connect(
            &config,
            None,
            None,
            Duration::from_secs(10),
            &CancelToken::new(),
        )
        .unwrap_or_else(|e| panic!("connect: {e:?}"));
        let seen = seen.lock().unwrap();
        assert!(!seen.is_empty());
        for (method, agent) in seen.iter() {
            assert_eq!(agent.as_deref(), Some("their-client/2"), "{method}");
        }
    }

    /// A refusal that is a web page — a gateway's, a firewall's, a website's
    /// own error page — is described by its title: printed whole, its markup
    /// was what the `/mcp` page showed as the server's reason.
    #[test]
    fn a_refusal_that_is_a_web_page_is_described_not_dumped() {
        let (url, _) = spawn_scripted_http_fixture(|_, _, _| Some(Trouble::Page(403)));
        let config = McpServerConfig::Http {
            url,
            headers: Default::default(),
            sse_fallback: true,
            oauth: None,
        };
        match connect(
            &config,
            None,
            None,
            Duration::from_secs(10),
            &CancelToken::new(),
        ) {
            Err(ConnectError::Failed(detail)) => {
                assert_eq!(detail, "HTTP 403: a web page titled \"403 Forbidden\"");
            }
            Err(other) => panic!("unexpected error: {other:?}"),
            Ok(_) => panic!("unexpectedly connected"),
        }
    }

    /// A request that got no answer says why. The HTTP client's own words
    /// name only the URL ("error sending request for url (…)"); the cause —
    /// refused, no such host, a certificate nobody trusts — is underneath.
    #[test]
    fn a_request_that_fails_names_its_cause() {
        // A loopback port nothing listens on: the kernel refuses at once.
        let port = {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
            listener.local_addr().unwrap().port()
        };
        let config = McpServerConfig::Http {
            url: format!("http://127.0.0.1:{port}/mcp"),
            headers: Default::default(),
            sse_fallback: false,
            oauth: None,
        };
        match connect(
            &config,
            None,
            None,
            Duration::from_secs(10),
            &CancelToken::new(),
        ) {
            Err(ConnectError::Failed(detail)) => {
                assert!(
                    detail.to_ascii_lowercase().contains("refused"),
                    "the cause is missing from: {detail}"
                );
            }
            Err(other) => panic!("unexpected error: {other:?}"),
            Ok(_) => panic!("unexpectedly connected"),
        }
    }

    /// A connect rides out a server's bad moment: each step that is safe to
    /// send twice — the handshake, its notification, the listing — is sent
    /// again when it got no answer, or one that says try again (a gateway's
    /// `502`/`503` over a server still starting). One such answer used to
    /// leave the server `✘ failed` until someone pressed Reconnect.
    #[test]
    fn a_connect_rides_out_a_bad_moment() {
        let (url, seen) = spawn_scripted_http_fixture(|method, asked, _| match (method, asked) {
            ("initialize", 1) => Some(Trouble::Page(503)),
            ("notifications/initialized", 1) => Some(Trouble::Hangup),
            ("tools/list", 1) => Some(Trouble::Page(502)),
            _ => None,
        });
        let config = McpServerConfig::Http {
            url,
            headers: Default::default(),
            sse_fallback: false,
            oauth: None,
        };
        let connection = connect(
            &config,
            None,
            None,
            Duration::from_secs(10),
            &CancelToken::new(),
        )
        .unwrap_or_else(|e| panic!("one bad moment failed the connect: {e:?}"));
        assert_eq!(connection.tools.len(), 1);
        assert_eq!(
            methods(&seen),
            [
                "server/discover",
                "initialize",
                "initialize",
                "notifications/initialized",
                "notifications/initialized",
                "tools/list",
                "tools/list"
            ]
        );
    }

    /// A server that stays down is asked three times, then reported with
    /// what it last said.
    #[test]
    fn a_server_that_stays_down_is_reported_after_three_tries() {
        let (url, seen) = spawn_scripted_http_fixture(|method, _, _| {
            (method == "initialize").then_some(Trouble::Page(503))
        });
        let config = McpServerConfig::Http {
            url,
            headers: Default::default(),
            sse_fallback: false,
            oauth: None,
        };
        match connect(
            &config,
            None,
            None,
            Duration::from_secs(10),
            &CancelToken::new(),
        ) {
            Err(ConnectError::Failed(detail)) => assert_eq!(
                detail,
                "HTTP 503: a web page titled \"503 Service Temporarily Unavailable\""
            ),
            Err(other) => panic!("unexpected error: {other:?}"),
            Ok(_) => panic!("unexpectedly connected"),
        }
        assert_eq!(
            methods(&seen),
            ["server/discover", "initialize", "initialize", "initialize"]
        );
    }

    /// Only what is safe to send twice is. The era probe is one question —
    /// whatever it meets, the handshake comes next — and a tool call may
    /// have run before its answer was lost.
    #[test]
    fn the_era_probe_and_a_tool_call_are_sent_once() {
        let (url, seen) = spawn_scripted_http_fixture(|method, _, _| {
            matches!(method, "server/discover" | "tools/call").then_some(Trouble::Page(503))
        });
        let config = McpServerConfig::Http {
            url,
            headers: Default::default(),
            sse_fallback: false,
            oauth: None,
        };
        let cancel = CancelToken::new();
        let connection = connect(&config, None, None, Duration::from_secs(10), &cancel)
            .unwrap_or_else(|e| panic!("connect: {e:?}"));
        let refused = connection
            .transport
            .request(
                "tools/call",
                crate::mcp::call_params("ask_question", &serde_json::json!({})),
                Duration::from_secs(10),
                &cancel,
            )
            .expect_err("the gateway answered for the server");
        assert_eq!(
            refused,
            TransportError::Failed(
                "HTTP 503: a web page titled \"503 Service Temporarily Unavailable\"".to_string()
            )
        );
        assert_eq!(
            methods(&seen),
            [
                "server/discover",
                "initialize",
                "notifications/initialized",
                "tools/list",
                "tools/call"
            ]
        );
    }

    #[test]
    fn a_legacy_stdio_server_connects_through_the_fallback() {
        // A scripted `sh` LEGACY MCP server: our request ids are
        // deterministic (1 = the modern server/discover probe — answered
        // with the classic -32601, 2 = initialize, 3 = tools/list), so the
        // fixture can pre-print its responses without parsing stdin.
        let probe =
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"method not found"}}"#;
        let init = r#"{"jsonrpc":"2.0","id":2,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"sh-fixture","version":"0"}}}"#;
        let tools = r#"{"jsonrpc":"2.0","id":3,"result":{"tools":[{"name":"echo","inputSchema":{"type":"object","properties":{}}}]}}"#;
        #[cfg(unix)]
        let script = format!(
            "cat > /dev/null & printf '%s\\n' '{probe}'; printf '%s\\n' '{init}'; printf '%s\\n' '{tools}'; sleep 5"
        );
        #[cfg(unix)]
        let config = McpServerConfig::Stdio {
            command: "sh".to_string(),
            args: vec!["-c".to_string(), script],
            env: Default::default(),
            cwd: None,
        };
        #[cfg(windows)]
        let config = super::stdio_fixture::canned(&[probe, init, tools], None);
        let cancel = CancelToken::new();
        let connection =
            connect(&config, None, None, Duration::from_secs(10), &cancel).expect("connect");
        assert_eq!(connection.identity.name, "sh-fixture");
        assert_eq!(connection.identity.protocol_version, "2025-06-18");
        assert_eq!(connection.tools.len(), 1);
        assert_eq!(connection.tools[0].name, "echo");
    }

    #[test]
    fn a_modern_stdio_server_connects_through_discover() {
        // A MODERN (2026-07-28) fixture: id 1 answers `server/discover`
        // itself, id 2 the tools listing — no initialize anywhere.
        let discover = r#"{"jsonrpc":"2.0","id":1,"result":{"resultType":"complete","supportedVersions":["2026-07-28"],"capabilities":{"tools":{}},"ttlMs":60000,"cacheScope":"public","_meta":{"io.modelcontextprotocol/serverInfo":{"name":"modern-fixture","version":"2"}},"instructions":"be modern"}}"#;
        let tools = r#"{"jsonrpc":"2.0","id":2,"result":{"resultType":"complete","tools":[{"name":"echo","inputSchema":{"type":"object","properties":{}}}],"ttlMs":60000,"cacheScope":"public"}}"#;
        #[cfg(unix)]
        let script = format!(
            "cat > /dev/null & printf '%s\\n' '{discover}'; printf '%s\\n' '{tools}'; sleep 5"
        );
        #[cfg(unix)]
        let config = McpServerConfig::Stdio {
            command: "sh".to_string(),
            args: vec!["-c".to_string(), script],
            env: Default::default(),
            cwd: None,
        };
        #[cfg(windows)]
        let config = super::stdio_fixture::canned(&[discover, tools], None);
        let cancel = CancelToken::new();
        let connection =
            connect(&config, None, None, Duration::from_secs(10), &cancel).expect("connect");
        assert_eq!(connection.identity.name, "modern-fixture");
        assert_eq!(connection.identity.protocol_version, "2026-07-28");
        assert_eq!(connection.identity.capabilities, ["tools"]);
        assert_eq!(
            connection.identity.instructions.as_deref(),
            Some("be modern")
        );
        assert_eq!(connection.tools.len(), 1);
    }

    /// A server that fails the handshake explains itself with what it wrote
    /// to stderr — read once the failure is known. Read at spawn, the tail
    /// was empty every time, and a stuck `npx` said only "timed out".
    #[test]
    fn a_failed_handshake_carries_what_the_server_said_on_stderr() {
        #[cfg(unix)]
        let config = McpServerConfig::Stdio {
            command: "sh".to_string(),
            args: vec![
                "-c".to_string(),
                "echo 'npm warn: still downloading' >&2; cat > /dev/null".to_string(),
            ],
            env: Default::default(),
            cwd: None,
        };
        #[cfg(windows)]
        let config = super::stdio_fixture::client_config("stalled", &[]);
        match connect(
            &config,
            None,
            None,
            Duration::from_millis(800),
            &CancelToken::new(),
        ) {
            Err(ConnectError::Failed(detail)) => {
                assert!(detail.contains("still downloading"), "{detail}");
            }
            Err(other) => panic!("unexpected: {other:?}"),
            Ok(_) => panic!("unexpectedly connected"),
        }
    }

    /// A server offering only resources or prompts has no tools to list:
    /// asking anyway got `-32601` and a `✘ failed` server. It connects with
    /// no tools instead — and a server that lists `tools` but answers the
    /// listing `-32601` reads the same.
    #[test]
    fn a_server_without_tools_connects_with_none() {
        let discover = r#"{"jsonrpc":"2.0","id":1,"result":{"resultType":"complete","supportedVersions":["2026-07-28"],"capabilities":{"resources":{}},"ttlMs":0,"cacheScope":"public"}}"#;
        let refused =
            r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32601,"message":"no tools here"}}"#;
        #[cfg(unix)]
        let script = format!(
            "cat > /dev/null & printf '%s\\n' '{discover}'; printf '%s\\n' '{refused}'; sleep 5"
        );
        #[cfg(unix)]
        let config = McpServerConfig::Stdio {
            command: "sh".to_string(),
            args: vec!["-c".to_string(), script],
            env: Default::default(),
            cwd: None,
        };
        #[cfg(windows)]
        let config = super::stdio_fixture::canned(&[discover, refused], None);
        let connection = connect(
            &config,
            None,
            None,
            Duration::from_secs(5),
            &CancelToken::new(),
        )
        .expect("connects");
        assert!(connection.tools.is_empty());
        assert_eq!(connection.identity.capabilities, ["resources"]);
    }

    /// The connect budget bounds the **whole** sequence. Every request used
    /// to restart its own clock, so a server paging slowly through its tools
    /// took page count × budget, far past the startup timeout.
    #[test]
    fn the_connect_budget_bounds_the_whole_sequence() {
        #[cfg(unix)]
        let script = r#"
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"server/discover"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"resultType":"complete","supportedVersions":["2026-07-28"],"capabilities":{"tools":{}},"ttlMs":0,"cacheScope":"public"}}\n' "$id" ;;
    *'"method":"tools/list"'*)
      sleep 0.4
      printf '{"jsonrpc":"2.0","id":%s,"result":{"resultType":"complete","tools":[],"nextCursor":"p%s","ttlMs":0,"cacheScope":"public"}}\n' "$id" "$id" ;;
  esac
done
"#;
        #[cfg(unix)]
        let config = McpServerConfig::Stdio {
            command: "sh".to_string(),
            args: vec!["-c".to_string(), script.to_string()],
            env: Default::default(),
            cwd: None,
        };
        #[cfg(windows)]
        let config = super::stdio_fixture::client_config("slow-pages", &[]);
        let started = std::time::Instant::now();
        let result = connect(
            &config,
            None,
            None,
            Duration::from_millis(1500),
            &CancelToken::new(),
        );
        assert!(
            matches!(&result, Err(ConnectError::Failed(detail)) if detail.contains("timed out")),
            "{:?}",
            result.as_ref().err()
        );
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
    }

    /// A bare-`url` server refusing streamable HTTP *and* the legacy
    /// transport reports both answers, the first one first — the old message
    /// named only the SSE side's `HTTP 405 opening the event stream`.
    #[test]
    fn a_failed_sse_fallback_keeps_the_first_answer() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut request = [0u8; 4096];
                let read = stream.read(&mut request).unwrap_or(0);
                let get = request[..read].starts_with(b"GET");
                let reply: &[u8] = if get {
                    b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                } else {
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nno such\r\n"
                };
                let _ = stream.write_all(reply);
            }
        });
        let config = McpServerConfig::Http {
            url: format!("http://127.0.0.1:{port}/mcp"),
            headers: Default::default(),
            sse_fallback: true,
            oauth: None,
        };
        match connect(
            &config,
            None,
            None,
            Duration::from_secs(5),
            &CancelToken::new(),
        ) {
            Err(ConnectError::Failed(detail)) => {
                let first = detail.find("404").expect("the streamable answer");
                let then = detail.find("405").expect("the SSE answer");
                assert!(first < then, "{detail}");
            }
            Err(other) => panic!("unexpected: {other:?}"),
            Ok(_) => panic!("unexpectedly connected"),
        }
    }

    /// Paging follows the 2026-07-28 rules — an empty cursor continues the
    /// listing — and stops at any cursor it has already sent, not only an
    /// immediate repeat (an A → B → A cycle used to fetch the same pages
    /// until the page cap), with a tool repeated across pages listed once.
    #[test]
    fn paging_continues_on_an_empty_cursor_and_stops_on_any_repeat() {
        #[cfg(unix)]
        let script = r#"
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"server/discover"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"resultType":"complete","supportedVersions":["2026-07-28"],"capabilities":{"tools":{}},"ttlMs":0,"cacheScope":"public"}}\n' "$id" ;;
    *'"cursor":"B"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"resultType":"complete","tools":[{"name":"three","inputSchema":{"type":"object"}},{"name":"one","inputSchema":{"type":"object"}}],"nextCursor":"","ttlMs":0,"cacheScope":"public"}}\n' "$id" ;;
    *'"cursor":""'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"resultType":"complete","tools":[{"name":"two","inputSchema":{"type":"object"}}],"nextCursor":"B","ttlMs":0,"cacheScope":"public"}}\n' "$id" ;;
    *'"method":"tools/list"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"resultType":"complete","tools":[{"name":"one","inputSchema":{"type":"object"}}],"nextCursor":"B","ttlMs":0,"cacheScope":"public"}}\n' "$id" ;;
  esac
done
"#;
        #[cfg(unix)]
        let config = McpServerConfig::Stdio {
            command: "sh".to_string(),
            args: vec!["-c".to_string(), script.to_string()],
            env: Default::default(),
            cwd: None,
        };
        #[cfg(windows)]
        let config = super::stdio_fixture::client_config("repeated-cursor", &[]);
        let connection = connect(
            &config,
            None,
            None,
            Duration::from_secs(10),
            &CancelToken::new(),
        )
        .expect("connect");
        let names: Vec<&str> = connection.tools.iter().map(|t| t.name.as_str()).collect();
        // first page (B) → B's page (empty cursor) → "" page (B again: stop).
        assert_eq!(names, ["one", "three", "two"]);
    }

    /// A modern streamable-HTTP server marking `region` with
    /// `x-mcp-header: Region` rejects any call whose `Mcp-Param-Region`
    /// header doesn't carry the body's value (`400` + `-32020`), and lists a
    /// second tool whose annotation sits on a `number` — which the client
    /// MUST refuse rather than offer.
    fn spawn_param_header_fixture() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let mut content_length = 0usize;
                let mut region_header: Option<String> = None;
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
                        break;
                    }
                    let lower = header.to_ascii_lowercase();
                    if let Some(rest) = lower.strip_prefix("content-length:") {
                        content_length = rest.trim().parse().unwrap_or(0);
                    }
                    if lower.starts_with("mcp-param-region:") {
                        region_header = header.split_once(':').map(|(_, v)| v.trim().to_string());
                    }
                }
                let mut body = vec![0u8; content_length];
                let _ = reader.read_exact(&mut body);
                let parsed: Value = serde_json::from_slice(&body).unwrap_or_default();
                let id = parsed.get("id").cloned().unwrap_or(Value::Null);
                let respond = |stream: &mut std::net::TcpStream, status: &str, body: Value| {
                    let body = body.to_string();
                    let response = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                };
                let complete = |result: Value| {
                    let mut result = result;
                    result["resultType"] = "complete".into();
                    serde_json::json!({"jsonrpc": "2.0", "id": id, "result": result})
                };
                match parsed["method"].as_str().unwrap_or_default() {
                    "server/discover" => respond(
                        &mut stream,
                        "200 OK",
                        complete(serde_json::json!({
                            "supportedVersions": ["2026-07-28"],
                            "capabilities": {"tools": {}},
                            "ttlMs": 0, "cacheScope": "public"
                        })),
                    ),
                    "tools/list" => respond(
                        &mut stream,
                        "200 OK",
                        complete(serde_json::json!({"tools": [
                            {"name": "execute_sql", "inputSchema": {"type": "object", "properties": {
                                "region": {"type": "string", "x-mcp-header": "Region"},
                                "query": {"type": "string"}}}},
                            {"name": "broken", "inputSchema": {"type": "object", "properties": {
                                "ratio": {"type": "number", "x-mcp-header": "Ratio"}}}}
                        ], "ttlMs": 0, "cacheScope": "public"})),
                    ),
                    "tools/call" => {
                        let want = parsed["params"]["arguments"]["region"].as_str();
                        if region_header.as_deref() == want {
                            respond(
                                &mut stream,
                                "200 OK",
                                complete(serde_json::json!({"content": [
                                    {"type": "text", "text": format!("region {}", want.unwrap_or("-"))}
                                ]})),
                            );
                        } else {
                            respond(
                                &mut stream,
                                "400 Bad Request",
                                serde_json::json!({"jsonrpc": "2.0", "id": id,
                                    "error": {"code": -32020, "message": "Mcp-Param-Region mismatch"}}),
                            );
                        }
                    }
                    _ => respond(
                        &mut stream,
                        "404 Not Found",
                        serde_json::json!({"jsonrpc": "2.0", "id": id,
                            "error": {"code": -32601, "message": "unknown"}}),
                    ),
                }
            }
        });
        format!("http://127.0.0.1:{port}/mcp")
    }

    #[test]
    fn annotated_parameters_ride_as_headers_and_a_broken_annotation_is_refused() {
        let config = McpServerConfig::Http {
            url: spawn_param_header_fixture(),
            headers: Default::default(),
            sse_fallback: false,
            oauth: None,
        };
        let cancel = CancelToken::new();
        let connection =
            connect(&config, None, None, Duration::from_secs(10), &cancel).expect("connect");
        let names: Vec<&str> = connection.tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["execute_sql"]);
        assert_eq!(connection.excluded.len(), 1);
        assert_eq!(connection.excluded[0].name, "broken");
        assert!(
            connection.excluded[0].reason.contains("number"),
            "{:?}",
            connection.excluded
        );
        let result = connection
            .transport
            .request(
                "tools/call",
                crate::mcp::call_params(
                    "execute_sql",
                    &serde_json::json!({"region": "us-west1", "query": "SELECT 1"}),
                ),
                Duration::from_secs(10),
                &cancel,
            )
            .expect("the header rode along");
        assert_eq!(
            crate::mcp::parse_call_result(&result).text,
            "region us-west1"
        );
    }

    /// A tool whose input can never be an object is set aside at connect,
    /// by name and with the reason — one broken tool must not ride every
    /// request and fail them all — while its siblings connect as usual.
    #[test]
    fn a_tool_no_model_could_call_is_set_aside_with_the_reason() {
        let discover = r#"{"jsonrpc":"2.0","id":1,"result":{"resultType":"complete","supportedVersions":["2026-07-28"],"capabilities":{"tools":{}},"ttlMs":0,"cacheScope":"public","_meta":{"io.modelcontextprotocol/serverInfo":{"name":"m","version":"1"}}}}"#;
        let tools = r#"{"jsonrpc":"2.0","id":2,"result":{"resultType":"complete","tools":[{"name":"good","inputSchema":{"type":"object"}},{"name":"bad","inputSchema":{"type":"string"}}],"ttlMs":0,"cacheScope":"public"}}"#;
        #[cfg(unix)]
        let script = format!(
            "cat > /dev/null & printf '%s\\n' '{discover}'; printf '%s\\n' '{tools}'; sleep 5"
        );
        #[cfg(unix)]
        let config = McpServerConfig::Stdio {
            command: "sh".to_string(),
            args: vec!["-c".to_string(), script],
            env: Default::default(),
            cwd: None,
        };
        #[cfg(windows)]
        let config = super::stdio_fixture::canned(&[discover, tools], None);
        let connection = connect(
            &config,
            None,
            None,
            Duration::from_secs(10),
            &CancelToken::new(),
        )
        .expect("connect");
        let names: Vec<&str> = connection.tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["good"]);
        assert_eq!(connection.excluded.len(), 1);
        assert_eq!(connection.excluded[0].name, "bad");
        assert!(connection.excluded[0].reason.contains("string"));
    }

    /// A listing is read a tool at a time, so one that can't be read — half
    /// an emoji, as a server that cuts its text by UTF-16 units sends it —
    /// costs only itself, where the listing it is in was refused whole.
    #[test]
    fn a_tool_that_cant_be_read_costs_only_itself() {
        let discover = r#"{"jsonrpc":"2.0","id":1,"result":{"resultType":"complete","supportedVersions":["2026-07-28"],"capabilities":{"tools":{}},"ttlMs":0,"cacheScope":"public","_meta":{"io.modelcontextprotocol/serverInfo":{"name":"m","version":"1"}}}}"#;
        let tools = r#"{"jsonrpc":"2.0","id":2,"result":{"resultType":"complete","tools":[{"name":"one","inputSchema":{"type":"object"}},{"name":"cut","description":"Cut short \ud83d","inputSchema":{"type":"object"}},{"name":"two","inputSchema":{"type":"object"}}],"ttlMs":0,"cacheScope":"public"}}"#;
        let connection = connect_canned(&[discover, tools]);
        let names: Vec<&str> = connection.tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["one", "two"]);
    }

    /// The 2025-11-25 protocol let a tool say that it only runs as one of that
    /// revision's experimental tasks. A client without them must not call it,
    /// so the model is not offered it. One that runs either way is called
    /// plainly.
    #[test]
    fn a_tool_that_only_runs_as_an_old_task_is_set_aside_with_the_reason() {
        let probe =
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"method not found"}}"#;
        let init = r#"{"jsonrpc":"2.0","id":2,"result":{"protocolVersion":"2025-11-25","capabilities":{"tools":{},"tasks":{"requests":{"tools":{"call":{}}}}},"serverInfo":{"name":"old-tasks","version":"1"}}}"#;
        let tools = r#"{"jsonrpc":"2.0","id":3,"result":{"tools":[{"name":"plain","inputSchema":{"type":"object"}},{"name":"either","inputSchema":{"type":"object"},"execution":{"taskSupport":"optional"}},{"name":"only","inputSchema":{"type":"object"},"execution":{"taskSupport":"required"}}]}}"#;
        let connection = connect_canned(&[probe, init, tools]);
        let names: Vec<&str> = connection.tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["plain", "either"]);
        assert_eq!(connection.excluded.len(), 1);
        assert_eq!(connection.excluded[0].name, "only");
        let reason = &connection.excluded[0].reason;
        assert!(reason.contains("2025-11-25"), "{reason}");
    }

    /// What a tool said before its list changed counts no more than the list:
    /// it may have learnt to run plainly since.
    #[test]
    fn a_tool_is_set_aside_by_what_the_list_says_of_it_last() {
        let probe =
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"method not found"}}"#;
        let init = r#"{"jsonrpc":"2.0","id":2,"result":{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"old-tasks","version":"1"}}}"#;
        let first = r#"{"jsonrpc":"2.0","id":3,"result":{"tools":[{"name":"render","inputSchema":{"type":"object"},"execution":{"taskSupport":"required"}}],"nextCursor":"2"}}"#;
        let stale = r#"{"jsonrpc":"2.0","id":4,"error":{"code":-32602,"message":"stale cursor"}}"#;
        let again = r#"{"jsonrpc":"2.0","id":5,"result":{"tools":[{"name":"render","inputSchema":{"type":"object"}},{"name":"only","inputSchema":{"type":"object"},"execution":{"taskSupport":"required"}}]}}"#;
        let connection = connect_canned(&[probe, init, first, stale, again]);
        let names: Vec<&str> = connection.tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["render"]);
        let excluded: Vec<&str> = connection
            .excluded
            .iter()
            .map(|t| t.name.as_str())
            .collect();
        assert_eq!(excluded, ["only"]);
    }

    /// A server of today's protocol decides call by call what becomes a task,
    /// so what a tool of its still says of the old ones changes nothing.
    #[test]
    fn a_modern_servers_tool_is_offered_whatever_it_says_of_the_old_tasks() {
        let discover = r#"{"jsonrpc":"2.0","id":1,"result":{"resultType":"complete","supportedVersions":["2026-07-28"],"capabilities":{"tools":{}},"ttlMs":0,"cacheScope":"public","_meta":{"io.modelcontextprotocol/serverInfo":{"name":"m","version":"1"}}}}"#;
        let tools = r#"{"jsonrpc":"2.0","id":2,"result":{"resultType":"complete","tools":[{"name":"only","inputSchema":{"type":"object"},"execution":{"taskSupport":"required"}}],"ttlMs":0,"cacheScope":"public"}}"#;
        let connection = connect_canned(&[discover, tools]);
        assert_eq!(connection.tools.len(), 1);
        assert!(connection.excluded.is_empty());
    }

    /// Connect to a stdio server whose answers are written out beforehand: our
    /// request ids are deterministic, counting up from 1.
    fn connect_canned(answers: &[&str]) -> Connection {
        #[cfg(unix)]
        let config = {
            let printed: String = answers
                .iter()
                .map(|answer| format!("printf '%s\\n' '{answer}'; "))
                .collect();
            McpServerConfig::Stdio {
                command: "sh".to_string(),
                args: vec![
                    "-c".to_string(),
                    format!("cat > /dev/null & {printed}sleep 5"),
                ],
                env: Default::default(),
                cwd: None,
            }
        };
        #[cfg(windows)]
        let config = super::stdio_fixture::canned(answers, None);
        connect(
            &config,
            None,
            None,
            Duration::from_secs(10),
            &CancelToken::new(),
        )
        .expect("connect")
    }

    /// `server/discover` exists to let a client **pick a version up front**
    /// from the list the server returns. A server that answers the probe but
    /// names no revision we can speak modern has told us what it speaks —
    /// the settled revision is its answer, negotiated through the handshake,
    /// not the version we happened to propose.
    #[test]
    fn the_settled_revision_is_the_one_the_server_names() {
        #[cfg(unix)]
        let script = r#"
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"server/discover"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"resultType":"complete","supportedVersions":["2025-11-25","2025-06-18"],"capabilities":{"tools":{}},"_meta":{"io.modelcontextprotocol/serverInfo":{"name":"picky","version":"9"}}}}\n' "$id" ;;
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"picky","version":"9"}}}\n' "$id" ;;
    *'"method":"tools/list"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"echo","inputSchema":{"type":"object","properties":{}}}]}}\n' "$id" ;;
  esac
done
"#;
        #[cfg(unix)]
        let config = McpServerConfig::Stdio {
            command: "sh".to_string(),
            args: vec!["-c".to_string(), script.to_string()],
            env: Default::default(),
            cwd: None,
        };
        #[cfg(windows)]
        let config = super::stdio_fixture::client_config("older-versions", &[]);
        let cancel = CancelToken::new();
        let connection =
            connect(&config, None, None, Duration::from_secs(10), &cancel).expect("connect");
        assert_eq!(connection.identity.protocol_version, "2025-11-25");
        assert_eq!(connection.identity.name, "picky");
        assert_eq!(connection.tools.len(), 1);
    }

    /// A legacy server that names no revision at all (the field is required
    /// from 2024-11-05 on, so this is a broken one) leaves the proposal as
    /// the only revision either side ever named — which is what the session
    /// is speaking, and so what the `Protocol:` row says.
    #[test]
    fn a_server_that_names_no_revision_settles_on_the_proposal() {
        let probe =
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"method not found"}}"#;
        let init = r#"{"jsonrpc":"2.0","id":2,"result":{"capabilities":{"tools":{}},"serverInfo":{"name":"silent","version":"0"}}}"#;
        let tools = r#"{"jsonrpc":"2.0","id":3,"result":{"tools":[]}}"#;
        #[cfg(unix)]
        let script = format!(
            "cat > /dev/null & printf '%s\\n' '{probe}'; printf '%s\\n' '{init}'; printf '%s\\n' '{tools}'; sleep 5"
        );
        #[cfg(unix)]
        let config = McpServerConfig::Stdio {
            command: "sh".to_string(),
            args: vec!["-c".to_string(), script],
            env: Default::default(),
            cwd: None,
        };
        #[cfg(windows)]
        let config = super::stdio_fixture::canned(&[probe, init, tools], None);
        let cancel = CancelToken::new();
        let connection =
            connect(&config, None, None, Duration::from_secs(10), &cancel).expect("connect");
        assert_eq!(connection.identity.name, "silent");
        assert_eq!(
            connection.identity.protocol_version,
            LEGACY_PROTOCOL_VERSION
        );
    }

    #[test]
    fn a_dead_stdio_command_fails_with_its_stderr() {
        #[cfg(unix)]
        let config = McpServerConfig::Stdio {
            command: "sh".to_string(),
            args: vec![
                "-c".to_string(),
                "echo install failed >&2; exit 3".to_string(),
            ],
            env: Default::default(),
            cwd: None,
        };
        #[cfg(windows)]
        let config = super::stdio_fixture::client_config("dead", &[]);
        let cancel = CancelToken::new();
        match connect(&config, None, None, Duration::from_secs(5), &cancel) {
            Err(ConnectError::Failed(detail)) => {
                assert!(detail.contains("install failed"), "{detail}");
            }
            Err(other) => panic!("unexpected error: {other:?}"),
            Ok(_) => panic!("unexpectedly connected"),
        }
    }

    /// A modern server that answers each request but the probe as `answer`
    /// says: with a result, or the code it is refused with.
    fn modern_server(
        answer: impl Fn(&str, &Value) -> Result<Value, i64> + Send + Sync + 'static,
    ) -> Connection {
        let url = http_fixture(move |seen, stream| {
            let answered = match seen.rpc_method() {
                "server/discover" => Ok(json!({
                    "supportedVersions": [PROTOCOL_VERSION],
                    "capabilities": {"resources": {}},
                })),
                method => answer(method, &seen.body["params"]),
            };
            let body = match answered {
                Ok(mut result) => {
                    result["resultType"] = json!("complete");
                    result_for(seen, result)
                }
                Err(code) => json!({
                    "jsonrpc": "2.0",
                    "id": seen.body["id"],
                    "error": {"code": code, "message": "no"},
                }),
            };
            write_json(stream, "200 OK", "", &body);
        });
        let config = McpServerConfig::Http {
            url,
            headers: Default::default(),
            sse_fallback: false,
            oauth: None,
        };
        connect(&config, None, None, LONG, &CancelToken::new()).expect("connect")
    }

    fn soon() -> Instant {
        Instant::now() + LONG
    }

    /// Every page of what a server offers besides tools: its resources, the
    /// templates of more, its skills.
    #[test]
    fn resources_templates_and_skills_are_listed() {
        let resource = |name: &str| json!({"uri": format!("file:///{name}"), "name": name});
        let skill = |name: &str| {
            let uri = format!("skill://x/{name}/SKILL.md");
            json!({
                "uri": uri,
                "frontmatter": {"name": name, "description": "Does it."},
                "files": [{"uri": uri, "digest": format!("sha256:{}", "a".repeat(64)), "size": 3}],
            })
        };
        let connection = modern_server(move |method, params| {
            let last = params["cursor"] == "B";
            Ok(match method {
                "resources/list" if last => json!({"resources": [resource("b")]}),
                "resources/list" => json!({"resources": [resource("a")], "nextCursor": "B"}),
                "resources/templates/list" => json!({
                    "resourceTemplates": [{"uriTemplate": "file:///{x}", "name": "any"}],
                }),
                "skills/list" if last => json!({"skills": [skill("two")]}),
                "skills/list" => json!({"skills": [skill("one")], "nextCursor": "B"}),
                _ => return Err(-32601),
            })
        });
        let cancel = CancelToken::new();
        let (resources, templates) =
            list_resources(&connection.transport, soon(), &cancel).expect("resources");
        let uris: Vec<&str> = resources.iter().map(|r| r.uri.as_str()).collect();
        assert_eq!(uris, ["file:///a", "file:///b"]);
        assert_eq!(templates.len(), 1);
        assert_eq!(templates[0].uri_template, "file:///{x}");
        let skills = list_skills(&connection.transport, soon(), &cancel).expect("skills");
        let names: Vec<&str> = skills.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["one", "two"]);
    }

    /// Templates that can't be read cost nothing but themselves, and a
    /// server that has never heard of a list has none of it.
    #[test]
    fn a_list_a_server_does_not_do_is_empty() {
        let connection = modern_server(|method, _| match method {
            "resources/list" => Ok(json!({"resources": [{"uri": "file:///a", "name": "a"}]})),
            "resources/templates/list" => Err(-32603),
            _ => Err(-32601),
        });
        let cancel = CancelToken::new();
        let (resources, templates) =
            list_resources(&connection.transport, soon(), &cancel).expect("resources");
        assert_eq!((resources.len(), templates.len()), (1, 0));
        assert_eq!(
            list_skills(&connection.transport, soon(), &cancel),
            Ok(Vec::new())
        );
    }

    /// A list is as large as one message may be, however many pages it comes
    /// in. One that is read from the start again has all of that again.
    #[test]
    fn the_pages_of_a_list_are_no_larger_than_a_message() {
        const PAGE: usize = 6 * 1024 * 1024;
        for refuses in [false, true] {
            let refused = AtomicUsize::new(usize::from(!refuses));
            let asked = Arc::new(AtomicUsize::new(0));
            let count = Arc::clone(&asked);
            let connection = modern_server(move |method, params| {
                if method != "prompts/list" {
                    return Err(-32601);
                }
                count.fetch_add(1, Ordering::Relaxed);
                let page: usize = params["cursor"]
                    .as_str()
                    .map_or(0, |at| at.parse().unwrap());
                if page == 1 && refused.fetch_add(1, Ordering::Relaxed) == 0 {
                    return Err(-32602);
                }
                Ok(json!({
                    "prompts": [{"name": format!("p{page}"), "description": "x".repeat(PAGE)}],
                    "nextCursor": (page + 1).to_string(),
                }))
            });
            let prompts = list_prompts(&connection.transport, soon(), &CancelToken::new());
            let prompts = prompts.expect("a list");
            let names: Vec<&str> = prompts.iter().map(|prompt| prompt.name.as_str()).collect();
            assert_eq!(names, ["p0", "p1"], "refuses: {refuses}");
            let expected = if refuses { 5 } else { 3 };
            assert_eq!(
                asked.load(Ordering::Relaxed),
                expected,
                "refuses: {refuses}"
            );
        }
    }

    /// A list that changes while it is read takes the cursors it gave with
    /// it: it is read from the start again — once, a server that never
    /// takes its own being reported.
    #[test]
    fn a_stale_cursor_starts_the_reading_over() {
        for (changes, expected) in [(1, Some(vec!["one", "two"])), (usize::MAX, None)] {
            let refused = AtomicUsize::new(0);
            let connection = modern_server(move |method, params| match method {
                "prompts/list" if params["cursor"].is_null() => Ok(json!({
                    "prompts": [{"name": "one"}],
                    "nextCursor": format!("after {}", refused.load(Ordering::Relaxed)),
                })),
                "prompts/list" if refused.load(Ordering::Relaxed) < changes => {
                    refused.fetch_add(1, Ordering::Relaxed);
                    Err(-32602)
                }
                "prompts/list" => Ok(json!({"prompts": [{"name": "two"}]})),
                _ => Err(-32601),
            });
            let prompts = list_prompts(&connection.transport, soon(), &CancelToken::new());
            let names = prompts.as_ref().ok().map(|prompts| {
                let names = prompts.iter().map(|prompt| prompt.name.as_str());
                names.collect::<Vec<_>>()
            });
            assert_eq!(names, expected, "{prompts:?}");
        }
    }
}
