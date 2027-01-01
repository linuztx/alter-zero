//! The MCP **I/O boundary** (`docs/extensions/mcp.md`): the three transports, the
//! per-server connect sequence, the OAuth flow, and the session-owned
//! [`McpManager`] registry. The pure protocol/config/naming vocabulary this
//! drives is [`crate::mcp`]; this module is what actually spawns processes,
//! speaks HTTP, and holds live connections.
//!
//! Verified hermetically: the tests spawn scripted `sh` stdio servers and
//! `std::net::TcpListener` HTTP fixtures — no network.

mod client;
mod files;
mod manager;
mod oauth;
mod question;
mod transport;
mod waiting;

pub use self::client::{
    ConnectError, Connection, connect, connect_with_helper, list_prompts, list_resources,
    list_skills,
};
pub use self::files::write_config_file;
#[cfg(test)]
pub(crate) use self::manager::{
    Answer, JOB_CALL, Requests, Shelf, board, completed, pin, resource_specs, seen, spawn_server,
    started, stdio_entry, working,
};
pub use self::manager::{
    DEFAULT_STARTUP_TIMEOUT, DEFAULT_TOOL_TIMEOUT, LIST_RESOURCES_DISPLAY, LIST_RESOURCES_TOOL,
    McpCaller, McpEvent, McpHold, McpManager, McpSources, McpTaskEnd, McpTaskOutcome, McpTaskStart,
    McpTaskTicket, PromptError, READ_RESOURCE_DISPLAY, READ_RESOURCE_TOOL, TASK_KILL_DISPLAY,
    TASK_KILL_TOOL, TASK_OUTPUT_DISPLAY, TASK_OUTPUT_TOOL, called_task, is_mcp_task_tool,
    is_resource_tool, reaches_a_server, task_wait_ms,
};
pub(crate) use self::manager::{ToApprove, handed_over_task};
pub use self::oauth::{
    AUTH_FLOW_TIMEOUT, AuthError, AuthProgress, AuthServerMeta, ClientChange, ClientIdentity,
    ClientRequest, DEFAULT_CALLBACK_PORT, EnteredClient, RefreshFailure, SignIn, StoredClient,
    StoredTokens, b64url, build_authorize_url, challenge_resource_metadata, client_lookup,
    client_request_for, client_summary, client_to_keep, connect_bearer, discover,
    forget_entered_client, forget_entered_record, form_encode, keep_entered_client, load_client,
    load_client_secret, load_tokens, parse_client_store, parse_redirect, parse_token_store,
    pkce_and_state, provider_authorize_params, record_client, record_entered_client,
    record_entry_secret, record_tokens, redirect_param, refresh_failure_kind, refresh_grant,
    refresh_if_stale, refresh_params, register_client, run_auth_flow, save_client,
    save_client_secret, save_tokens, tokens_fresh, url_decode, url_encode, validate_issuer,
    with_offline_access,
};
pub use self::question::McpQuestion;
pub use self::transport::{
    HttpTransport, RemoteHeaders, ServerEar, ServerReply, SseTransport, StdioTransport, Transport,
    TransportError,
};
