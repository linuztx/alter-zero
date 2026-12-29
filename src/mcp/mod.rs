//! MCP (Model Context Protocol) — the **pure** half (`docs/extensions/mcp.md`).
//!
//! Everything the boundary client ([`crate::llm::mcp`]) and the `/mcp`
//! manager need *except* the I/O: the config-file format, the
//! `mcp__{server}__{tool}` naming contract, the JSON-RPC protocol shapes,
//! the SSE frame parser both HTTP transports share, and the snapshot/status
//! vocabulary the UI renders. Every rule here is unit-testable from fixtures
//! — the `hooks` split exactly.
//!
//! - `config`   — the `mcpServers` file parse, scopes, per-project disabled
//!   sets (the `skills.json` pattern).
//! - `names`    — wire names (`mcp__server__tool`), display names
//!   (`{server} - {tool} (MCP)`), and the batch label the live strip shows.
//! - `protocol` — JSON-RPC framing, `initialize`, `tools/list`,
//!   `tools/call` shapes and result mapping.
//! - `prompts`  — `prompts/list` and `prompts/get`, the slash command each
//!   prompt becomes and the arguments typed after it
//!   (`docs/extensions/mcp-prompts.md`).
//! - `resources` — `resources/list`, their templates and `resources/read`
//!   (`docs/extensions/mcp-resources.md`).
//! - `skills`   — the Skills extension's entries, and the checks a skill's
//!   files pass before the model reads one (`docs/extensions/mcp-skills.md`).
//! - `yaml`     — the frontmatter a skill's file is checked by, read whole.
//! - `elicitation` — what a server asks the user in the middle of its work,
//!   and the rules an answer has to keep (`docs/extensions/mcp-elicitation.md`).
//! - `tasks`    — a tool call its server runs as a job, and what the server
//!   says about it (`docs/extensions/mcp-tasks.md`).
//! - `headers`  — the streamable-HTTP header value encoding and the
//!   `x-mcp-header` parameter mirror.
//! - `sse`      — the Server-Sent-Events parser.
//! - `status`   — the per-server snapshot the UI consumes, glyphs/labels,
//!   parameter listings, and the render-time argument pretty-printers.

mod config;
mod elicitation;
mod headers;
mod instructions;
mod names;
mod prompts;
mod protocol;
mod resources;
mod skills;
mod sse;
mod status;
mod tasks;
mod yaml;

pub use self::config::{
    McpFile, McpScope, McpServerConfig, McpServerEntry, McpWriteError, OAuthClientConfig,
    expand_config, expand_vars, merge_project_scopes, merge_scopes, parse_disabled, parse_mcp_file,
    parse_server_entry, record_disabled, record_server, remove_server, render_server,
    resolve_config,
};
pub(crate) use self::elicitation::BLANK_AGAIN;
pub use self::elicitation::{
    ElicitAnswer, ElicitAsk, ElicitCount, ElicitField, ElicitFormat, ElicitKind, ElicitNumber,
    ElicitOption, ElicitSaid, ElicitText, ElicitUrl, Elicitation, answers_in,
    completed_elicitation, parse_elicitation, required_urls,
};
pub use self::headers::{
    MCP_PARAM_HEADER_PREFIX, ParamHeader, X_MCP_HEADER_KEY, header_value, param_header_values,
    param_headers, strip_header_annotations,
};
pub use self::instructions::{
    INSTRUCTIONS_HEADER, INSTRUCTIONS_PREAMBLE, MAX_INSTRUCTIONS_CHARS, instructions_section,
};
pub use self::names::{
    MAX_WIRE_NAME_LEN, MCP_DISPLAY_SUFFIX, MCP_TOOL_PREFIX, batch_label, capitalize_display,
    capitalize_server, display_from_wire, display_server, display_tool, is_mcp_display_name,
    is_mcp_tool, is_unlisted_request, label_from_wire, normalize_name, parse_wire_name,
    resource_read_name, server_name_problems, servers_label, skill_lookup_name, tool_display_name,
    tool_label, tool_wire_name, validate_server_name, wire_from_display, wire_names,
};
pub(crate) use self::prompts::one_line;
pub use self::prompts::{
    MAX_PROMPT_BYTES, McpPromptArgument, McpPromptCommand, McpPromptInfo, McpPromptMatch,
    McpPromptServer, McpPrompts, is_prompt_label, parse_prompt_result, parse_prompts_page,
    prompt_block, prompt_block_lines, prompt_params,
};
pub use self::protocol::{
    CANCELLED, CallOutcome, ELICITATION_COMPLETE, ELICITATION_CREATE, ExcludedTool,
    FOLDED_SCHEMA_NOTE, Incoming, InputRequest, InputRequired, LEGACY_PROTOCOL_VERSION,
    MAX_TOOL_DESCRIPTION_CHARS, McpToolInfo, PROMPTS_LIST_CHANGED, PROTOCOL_VERSION,
    RESOURCES_LIST_CHANGED, RpcError, SKILLS_EXTENSION, SUPPORTED_VERSIONS, ServerIdentity,
    ServerRequest, TASK_ONLY_PROBLEM, TASKS_EXTENSION, TOOLS_LIST_CHANGED, body_line, byte_size,
    call_params, choose_version, client_capabilities, discover_params, initialize_params,
    initialize_params_for, input_required, input_schema_problem, is_modern_error, list_params,
    listen_params, model_input_schema, notification, notification_method, page_problem,
    parse_call_result, parse_discover, parse_incoming, parse_initialize, parse_tools_page, request,
    request_meta, result_type_problem, retry_params, server_request, server_request_answer,
    server_response, task_only_tools, unanswered_input, unsupported_versions, user_agent,
    with_meta,
};
pub use self::resources::{
    DIRECTORY_MIME_TYPE, DirectoryList, McpResourceInfo, McpResourceTemplate, ResourceContent,
    ResourceMention, ResourceShelf, linked_uris, matching_mentions, parse_content,
    parse_read_result, parse_resources_page, parse_templates_page, read_params, resource_list,
    writes_uri,
};
pub use self::skills::{
    HeldSkill, MAX_SERVER_SKILLS, MAX_SKILL_BYTES, MAX_SKILL_FILES, McpSkill, McpSkillFile,
    McpSkillFiles, McpSkillInfo, file_content, held_skill, is_skill_file, parse_skill,
    parse_skills_page, skill_address, skill_block, skill_names, skill_params,
};
pub use self::sse::{EventTooLarge, SseEvent, SseParser};
pub use self::status::{
    McpAuthState, McpClientRequest, McpClientSource, McpEntryClient, McpServerSnapshot,
    McpServerStatus, ToolParameter, auth_state, issuer_display, issuer_host, oauth_redirect_uri,
    pretty_args, tool_parameters,
};
pub use self::tasks::{
    McpTask, McpTaskState, TASK_POLL, created_task, parse_task, task_answers, task_params,
};
