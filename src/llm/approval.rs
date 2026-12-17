//! The permission gate's backend half (`docs/tools/permissions.md`): turn a tool call
//! into the [`PermissionRequest`] the prompt shows, and block the tool thread on
//! the user's answer.
//!
//! Boundary code — building an `edit`/`write` preview means reading the file it
//! would change — but the preview itself is the same pure rendering the finished
//! cell uses ([`crate::llm::tools::render_numbered_content`] /
//! [`render_numbered_diff`]), so the
//! prompt shows exactly what the resulting cell will.

use tokio::sync::mpsc::UnboundedSender;

use super::hooks::{HookPermissionVerdict, HookSink};
use super::tools::{
    self, BashArgs, EditArgs, SessionArgs, ToolCallRequest, WriteArgs, render_numbered_content,
    render_numbered_diff,
};
use crate::permission::{
    Approval, CHECK_FAILED_AGAIN_DISPLAY, CHECK_FAILED_AGAIN_RESULT, CHECK_FAILED_DISPLAY,
    CHECK_FAILED_RESULT, CLASSIFIER_ALLOWED_NOTE, ClassifierVerdict, PermissionDecision,
    PermissionGate, PermissionKind, PermissionMode, PermissionRequest, SCRATCHPAD_ALLOWED_NOTE,
    UNATTENDED_DISPLAY, UNATTENDED_RESULT, UNATTENDED_WEB_RESULT, check_failed_display,
    classifier_denial_result, classifier_denied_display, denial_result, denied_display,
    explain_display, explain_result,
};
use crate::stream::{CancelToken, StreamEvent};

/// The display + model-facing texts used when a turn is cancelled out from
/// under a waiting request — the call never ran, and the events go to an
/// already-swapped channel, so this is only ever a well-formed placeholder.
const CANCELLED_DISPLAY: &str = "Interrupted by user";

/// The **auto mode classifier** seam ([`approve_call`]'s `classify`
/// parameter): given the request (the command in `target`, the model's
/// description in `detail`), return the safety verdict — or `Err` when the
/// classifier itself failed (a request its retries could not get through, a
/// reply that was no verdict), which falls back to the ordinary prompt; the
/// error's text is what that prompt then shows
/// ([`PermissionRequest::check_failure`]). The real implementation is
/// [`crate::llm::classifier::SafetyClassifier`]; tests inject scripts. (The
/// explicit lifetime keeps the trait object borrow-friendly — a bare alias
/// would default it to `'static`, refusing the backend's stack closures.)
pub type ClassifyCommand<'a> = dyn Fn(&PermissionRequest) -> Result<ClassifierVerdict, String> + 'a;

/// Resolve a web tool name to its ordered provider list (`docs/tools/web.md`),
/// an MCP wire name to the server's description
/// ([`crate::llm::mcp::McpManager::tool_description`]), or a session id
/// to the command being run (`docs/tools/interactive-shell.md`). A missing
/// description leaves the MCP row out. A missing session cannot receive
/// input. A missing provider list prevents the web request.
pub type DescribeTool<'a> = dyn Fn(&str) -> Option<String> + 'a;

/// What the user is being asked to approve for `call`, or `None` when the tool
/// needs no approval — a `read`, an unknown tool, or an `edit` that cannot
/// apply (it will fail without touching the file, so there is nothing to
/// approve). Unavailable or malformed web calls have no preview either.
/// [`approve_call`] rejects those calls before consulting the rules.
/// The caller stamps the empty `id` from the gate.
///
/// A `write` over an **existing** file is an [`PermissionKind::Edit`]: it shows
/// the diff, exactly like the `Updated {path} (+A -D)` cell it will produce.
#[must_use]
pub fn permission_request(
    call: &ToolCallRequest,
    agent: Option<&str>,
    describe: Option<&DescribeTool<'_>>,
) -> Option<PermissionRequest> {
    checked_request(call, agent, describe).ok().flatten()
}

/// An invalid or unavailable web operation must be refused. Returning the
/// ordinary `None` here would let the call run without approval.
fn checked_request(
    call: &ToolCallRequest,
    agent: Option<&str>,
    describe: Option<&DescribeTool<'_>>,
) -> Result<Option<PermissionRequest>, String> {
    use super::web::{WEB_FETCH, WEB_SEARCH, permission_body};
    if matches!(call.name.as_str(), WEB_SEARCH | WEB_FETCH) {
        let providers = describe
            .and_then(|f| f(&call.name))
            .filter(|names| !names.trim().is_empty())
            .ok_or_else(|| format!("{} is unavailable", tools::display_name(&call.name)))?;
        return Ok(Some(PermissionRequest {
            id: String::new(),
            kind: PermissionKind::Web,
            target: format!("{} via {providers}", tools::display_name(&call.name)),
            body: permission_body(&call.name, &call.arguments)?,
            detail: None,
            agent: agent.map(str::to_string),
            agent_id: None,
            check_failure: None,
        }));
    }
    Ok(other_request(call, agent, describe))
}

fn other_request(
    call: &ToolCallRequest,
    agent: Option<&str>,
    describe: Option<&DescribeTool<'_>>,
) -> Option<PermissionRequest> {
    let agent = agent.map(str::to_string);
    match call.name.as_str() {
        "write" => {
            let args: WriteArgs = tools::parse_args(&call.arguments).ok()?;
            let old = std::fs::read_to_string(&args.file_path).ok();
            let (kind, body) = match &old {
                Some(old) => (
                    PermissionKind::Edit,
                    render_numbered_diff(&tools::diff_lines(old, &args.content)),
                ),
                None => (
                    PermissionKind::Write,
                    render_numbered_content(&args.content),
                ),
            };
            Some(PermissionRequest {
                id: String::new(),
                kind,
                target: args.file_path,
                body,
                detail: None,
                agent,
                agent_id: None,
                check_failure: None,
            })
        }
        "edit" => {
            let args: EditArgs = tools::parse_args(&call.arguments).ok()?;
            let old = std::fs::read_to_string(&args.file_path).ok()?;
            let result =
                tools::apply_edit(&old, &args.old_string, &args.new_string, args.replace_all)
                    .ok()?;
            Some(PermissionRequest {
                id: String::new(),
                kind: PermissionKind::Edit,
                target: args.file_path,
                body: render_numbered_diff(&tools::diff_lines(&old, &result.new_content)),
                detail: None,
                agent,
                agent_id: None,
                check_failure: None,
            })
        }
        "bash" | tools::POWERSHELL_TOOL => {
            let args: BashArgs = tools::parse_args(&call.arguments).ok()?;
            Some(PermissionRequest {
                id: String::new(),
                kind: if call.name == tools::POWERSHELL_TOOL {
                    PermissionKind::PowerShell
                } else {
                    PermissionKind::Bash
                },
                target: args.command,
                body: String::new(),
                detail: args
                    .description
                    .map(|d| d.trim().to_string())
                    .filter(|d| !d.is_empty()),
                agent,
                agent_id: None,
                check_failure: None,
            })
        }
        // Typing into a running session asks like a command does
        // (`docs/tools/bash-tools.md`) — what is typed there runs just the same.
        // Wait, kill and list companions never ask: a wait only reads, a kill
        // ends a command the model started (the ↓ manager's stop asks nothing
        // either), a list only names them — so they fall through to
        // the no-prompt arm below by name.
        tools::BASH_SEND_TOOL => {
            let args: tools::SendArgs = tools::parse_args(&call.arguments).ok()?;
            session_request(&args.session_id, &args.input, agent, describe)
        }
        // The legacy tool: only a call that types something asks.
        tools::BASH_SESSION_TOOL_NAME => {
            let args: SessionArgs = tools::parse_args(&call.arguments).ok()?;
            session_request(
                &args.session_id,
                args.input.as_deref().unwrap_or_default(),
                agent,
                describe,
            )
        }
        // An MCP call asks too (`docs/extensions/mcp.md`): the wire name is the target
        // (the rule key option 2 remembers), the arguments the one-line
        // `key: "value"` form the resulting cell header shows — so the prompt
        // and the cell name the call identically — and the detail the
        // server's own description of the tool.
        name if crate::mcp::is_mcp_tool(name) => Some(PermissionRequest {
            id: String::new(),
            kind: PermissionKind::Mcp,
            target: name.to_string(),
            body: crate::mcp::pretty_args(&call.arguments),
            detail: describe
                .and_then(|describe| describe(name))
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty()),
            agent,
            agent_id: None,
            check_failure: None,
        }),
        _ => None,
    }
}

/// What typing `input` into session `id` asks the user — `None` when it
/// types nothing, or only a lone Ctrl+C, which interrupts rather than runs
/// anything; or when nothing answers to the id (there is nothing to type
/// into, and so nothing to approve).
fn session_request(
    id: &str,
    input: &str,
    agent: Option<String>,
    describe: Option<&DescribeTool<'_>>,
) -> Option<PermissionRequest> {
    let parts = crate::pty::keys::parse_input(input);
    if parts.is_empty() || crate::pty::keys::is_interrupt(&parts) {
        return None;
    }
    let id = id.trim().to_string();
    let command = match describe {
        Some(describe) => Some(describe(&id)?),
        None => None,
    };
    Some(PermissionRequest {
        id: String::new(),
        kind: PermissionKind::Session,
        target: id,
        body: crate::pty::keys::display_input(input),
        detail: command,
        agent,
        agent_id: None,
        check_failure: None,
    })
}

fn invalid_request(refusal: String) -> Approval {
    Approval::Reject {
        display: refusal.clone(),
        result: refusal,
        kind: crate::stream::ToolErrorKind::ToolError,
    }
}

/// [`crate::llm::agent::run_agent`]'s `approve` seam: consult the session
/// rules, and when they don't already cover the call, raise the prompt and
/// **block this thread** until the user answers (or the turn is cancelled).
///
/// In [`PermissionMode::Auto`] uncovered commands, single-provider web
/// requests, MCP calls and input to interactive sessions go to the **classifier**
/// (`docs/tools/permissions.md`). An allowed verdict runs the call with
/// the [`CLASSIFIER_ALLOWED_NOTE`] on its cell, a denial rejects it with the
/// classifier's reason on both texts, and a classifier *failure* falls
/// through to the ordinary prompt below, which says what the check said —
/// unless the turn was cancelled out from under it, which resolves like a
/// reaped gate wait.
///
/// With no `gate`, calls bypass ordinary permissions. A request that can
/// reach several web providers needs explicit consent even in master mode,
/// so disabling permissions prevents it from running.
#[must_use]
#[allow(clippy::too_many_arguments)] // the gate's full seam set (docs/extensions/hooks.md)
pub fn approve_call(
    gate: Option<&PermissionGate>,
    classify: Option<&ClassifyCommand<'_>>,
    describe: Option<&DescribeTool<'_>>,
    hooks: &dyn HookSink,
    force_ask: bool,
    tx: &UnboundedSender<StreamEvent>,
    cancel: &CancelToken,
    agent: Option<&str>,
    call: &ToolCallRequest,
    secrets: Option<&crate::secrets::SecretRegistry>,
) -> Approval {
    use super::web::{WEB_FETCH, WEB_SEARCH};
    if gate.is_none() && !matches!(call.name.as_str(), WEB_SEARCH | WEB_FETCH) {
        return Approval::Allow;
    }
    // The preview is of the call that will actually run: an `edit` whose
    // `old_string` holds a placeholder only applies once expanded, and one
    // that could not be previewed would never ask. What the prompt, the
    // allowlist and the classifier then read is redacted back to the
    // placeholders — a file the call touches may already hold a value
    // (docs/slash-commands/secrets.md).
    let expanded = match secrets.map(|secrets| super::secret_exec::expand_call(secrets, call)) {
        // A placeholder naming nothing stored: nothing of the call may run,
        // so there is nothing to ask — and a refusal decided here cannot be
        // overtaken by a secret saved between the answer and the run.
        Some(Err(refusal)) => return invalid_request(refusal),
        Some(Ok(expanded)) => expanded,
        None => None,
    };
    let mut request = match checked_request(expanded.as_ref().unwrap_or(call), agent, describe) {
        Ok(Some(request)) => request,
        Ok(None) => return Approval::Allow,
        Err(refusal) => return invalid_request(refusal),
    };
    let needs_consent = request.needs_web_consent();
    let Some(gate) = gate else {
        if !needs_consent {
            return Approval::Allow;
        }
        return Approval::Reject {
            display: "Multiple web providers need approval. Enable permissions or configure \
                      one provider in tools.toml"
                .into(),
            result: "This request can reach multiple web providers. It needs the user's approval, \
                     but permissions are disabled. Do not retry or work around this refusal. \
                     Tell the user to enable permissions or configure one provider in tools.toml."
                .into(),
            kind: crate::stream::ToolErrorKind::ApprovalRequired,
        };
    };
    // expand_call rejected any web payload containing a secret.
    // Its target is trusted configuration and must stay the same rule key.
    if let Some(secrets) = secrets
        && request.kind != PermissionKind::Web
    {
        super::secret_exec::redact_request(secrets, &mut request);
    }
    // A `PreToolUse` hook's `permissionDecision: "ask"` means *put this to the
    // user* — so the standing allowlist is skipped for this call, which is the
    // whole point of a hook saying it (`docs/extensions/hooks.md`).
    // A web grant covers the destinations. A policy hook can still refuse
    // a particular payload before it goes to those destinations.
    let covered = !force_ask && gate.allows(&request);
    if covered && !needs_consent {
        return Approval::Allow;
    }
    // A command that provably only reads runs without auto mode's classifier
    // — Claude Code's read-only fast path (docs/tools/permissions.md): no round
    // trip, no tokens, and no note, the `read` tool's own posture. It sits
    // with the standing rules, which answer the same "may this run unasked?"
    // without a model; a forced ask still asks, and the asking modes keep
    // asking — only auto's machine reviewer is skipped.
    if !force_ask
        && gate.mode() == PermissionMode::Auto
        && request.kind == PermissionKind::Bash
        && reads_only(&request.target, std::env::current_dir().ok().as_deref())
    {
        return Approval::Allow;
    }
    // The session scratchpad (docs/tools/scratchpad.md) sits with the standing rules
    // rather than beside the classifier: a `write`/`edit` under the session's
    // own temp directory changes nothing of the user's, and the system prompt
    // sends every temporary file there — so it resolves here, before the
    // prompt, wearing the note that says no human approved it. A forced ask
    // still asks, exactly as it overrides the allowlist above.
    if !force_ask && gate.scratchpad_covers(&request) {
        return Approval::AllowNoted {
            note: SCRATCHPAD_ALLOWED_NOTE.to_string(),
        };
    }
    // `PermissionRequest` (docs/extensions/hooks.md) sits exactly where the auto-mode
    // classifier does — after the standing rules, before the user — because it
    // answers the same question: *may this run without asking?* A hook that
    // abstains falls through to the classifier and then the prompt, unchanged.
    match hooks.permission_request(call, cancel) {
        Some(HookPermissionVerdict::Allow { note }) if !needs_consent => {
            return Approval::AllowNoted { note };
        }
        Some(HookPermissionVerdict::Deny { display, result }) => {
            return Approval::Reject {
                display,
                result,
                kind: crate::stream::ToolErrorKind::HookBlocked,
            };
        }
        _ if covered => return Approval::Allow,
        _ => {}
    }
    // …and the classifier: `ask` means *a human decides* (Claude Code's ask
    // overrides even bypassPermissions), so auto mode's machine reviewer is
    // skipped along with the allowlist and the call goes to the prompt. The
    // PermissionRequest hook above still answers first. For multiple web
    // providers only an explicit human choice can authorize the request.
    let mut check_failure = None;
    if !force_ask
        && !needs_consent
        && gate.mode() == PermissionMode::Auto
        && matches!(
            request.kind,
            PermissionKind::Bash
                | PermissionKind::PowerShell
                | PermissionKind::Mcp
                | PermissionKind::Web
                | PermissionKind::Session
        )
        && let Some(classify) = classify
    {
        match classify(&request) {
            Ok(ClassifierVerdict { allow: true, .. }) => {
                return Approval::AllowNoted {
                    note: CLASSIFIER_ALLOWED_NOTE.to_string(),
                };
            }
            Ok(ClassifierVerdict { reason, .. }) => {
                let reason = Some(reason.trim()).filter(|r| !r.is_empty());
                return Approval::Reject {
                    display: classifier_denied_display(reason),
                    result: classifier_denial_result(reason),
                    kind: crate::stream::ToolErrorKind::ClassifierDenied,
                };
            }
            // An Esc mid-classification resolves like a reaped gate wait —
            // never a prompt raised into a turn that is being torn down.
            Err(_) if cancel.is_cancelled() => {
                return Approval::Reject {
                    display: CANCELLED_DISPLAY.to_string(),
                    result: denial_result(None),
                    kind: crate::stream::ToolErrorKind::Interrupted,
                };
            }
            // The classifier failed (a request its retries could not get
            // through, a reply that was no verdict twice): fall back to
            // asking the user — the safe posture, and the one that still
            // works offline. What it said is kept: the prompt shows it, and
            // with nobody to ask, the refusal below says the check failed
            // rather than ruled, and why.
            Err(error) => check_failure = Some(error),
        }
    }
    // What the check said rides the request from here on: the refusal
    // below and the prompt after it both say it (docs/tools/permissions.md).
    request.check_failure = check_failure;
    // Nobody to ask — a headless run (docs/cli/headless.md): everything that
    // could decide without a human has had its say above, so the call is
    // refused here, before a prompt exists — no request, no wait, and no
    // `Notification`, since nobody is shown anything. The gate keeps the
    // refusal for the run's report.
    if gate.refuses_unattended(|| crate::permission::UnattendedRefusal {
        request: request.clone(),
        tool_name: call.name.clone(),
        tool_use_id: call.id.clone(),
        tool_input: call.arguments.clone(),
    }) {
        let (display, result) = match &request.check_failure {
            None if needs_consent => (UNATTENDED_DISPLAY.to_string(), UNATTENDED_WEB_RESULT),
            None => (UNATTENDED_DISPLAY.to_string(), UNATTENDED_RESULT),
            // A failed check is no verdict: the call may be retried once…
            Some(error) if gate.first_check_failure(&request) => (
                check_failed_display(CHECK_FAILED_DISPLAY, error),
                CHECK_FAILED_RESULT,
            ),
            // …and after that the model is told to stop.
            Some(error) => (
                check_failed_display(CHECK_FAILED_AGAIN_DISPLAY, error),
                CHECK_FAILED_AGAIN_RESULT,
            ),
        };
        return Approval::Reject {
            display,
            result: result.to_string(),
            kind: crate::stream::ToolErrorKind::ApprovalRequired,
        };
    }
    request.id = gate.next_id();
    // `Notification(permission_prompt)` waits for the screen (`docs/extensions/hooks.md`):
    // the moment a human is actually being asked — which `PermissionRequest`,
    // consulted before the classifier, cannot say — is when the loop opens
    // the prompt, not now: a request can queue behind another and be settled
    // there unseen. Registered before the request is sent, so the loop cannot
    // open it first.
    if let Some(notify) = hooks.permission_prompt(call, cancel) {
        gate.on_shown(&request.id, notify);
    }
    let _ = tx.send(StreamEvent::Permission(request.clone()));
    let decision = gate.wait(&request.id, cancel);
    // Whatever the prompt never showed for is dropped with it.
    gate.forget_shown(&request.id);
    match decision {
        Some(PermissionDecision::Approve) => Approval::Allow,
        Some(PermissionDecision::ApproveAlways) => {
            gate.remember(&request);
            Approval::Allow
        }
        // Tab's amended rejection: the typed instructions ride BOTH texts —
        // the cell's second line (the transcript's only record of them) and
        // the model's tool result (docs/tools/permissions.md).
        Some(PermissionDecision::Deny(feedback)) => Approval::Reject {
            display: denied_display(&request, feedback.as_deref()),
            result: denial_result(feedback.as_deref()),
            kind: crate::stream::ToolErrorKind::Rejected,
        },
        Some(PermissionDecision::Explain) => Approval::Reject {
            display: explain_display(),
            result: explain_result(&request),
            kind: crate::stream::ToolErrorKind::Rejected,
        },
        // The cancel that reaps a waiting thread (Esc, `/clear`, quit)
        // resolves the same way: nothing runs. The turn is being torn down, so
        // these texts only ever reach an abandoned channel.
        None => Approval::Reject {
            display: CANCELLED_DISPLAY.to_string(),
            result: denial_result(None),
            kind: crate::stream::ToolErrorKind::Interrupted,
        },
    }
}

/// Whether `command`, run in `cwd`, provably only reads
/// ([`crate::read_only::is_read_only`]) — the auto-mode fast path above. A
/// `git` command in a directory laid out as a **bare repository** is the one
/// exception the words cannot see: that directory's own `config` decides
/// what any git command runs (`core.fsmonitor`), so it goes to the
/// classifier like any command it cannot vouch for.
fn reads_only(command: &str, cwd: Option<&std::path::Path>) -> bool {
    if !crate::read_only::is_read_only(command) {
        return false;
    }
    let runs_git = command.split_whitespace().any(|word| word == "git");
    !(runs_git && cwd.is_some_and(looks_like_bare_repo))
}

/// Whether `dir` is laid out as a bare git repository — a `HEAD` file beside
/// `objects/` or `refs/`, with no regular `.git/HEAD` of a working tree.
fn looks_like_bare_repo(dir: &std::path::Path) -> bool {
    if dir.join(".git").join("HEAD").is_file() {
        return false;
    }
    dir.join("HEAD").is_file() && (dir.join("objects").is_dir() || dir.join("refs").is_dir())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::hooks::NoHooks;
    use super::*;

    fn call(name: &str, args: &str) -> ToolCallRequest {
        ToolCallRequest {
            id: "c".to_string(),
            name: name.to_string(),
            arguments: args.to_string(),
        }
    }

    #[test]
    fn a_read_never_asks() {
        assert!(permission_request(&call("read", r#"{"path":"a.txt"}"#), None, None).is_none());
        assert!(permission_request(&call("nonsense", "{}"), None, None).is_none());
    }

    #[test]
    fn web_requests_show_all_recipients_and_the_payload() {
        let describe = |_: &str| Some("keenable → exa".to_string());
        for (name, args, expected, payload) in [
            (
                "websearch",
                r#"{"query":"Rust docs"}"#,
                "WebSearch",
                "Rust docs",
            ),
            (
                "webfetch",
                r#"{"urls":["https://a.org","https://b.org"]}"#,
                "WebFetch",
                "https://a.org\nhttps://b.org",
            ),
        ] {
            let request = permission_request(&call(name, args), Some("review"), Some(&describe))
                .expect("web requests transmit data");
            assert_eq!(request.target, format!("{expected} via keenable → exa"));
            assert_eq!(request.body, payload);
            assert_eq!(request.agent.as_deref(), Some("review"));
        }
    }

    #[test]
    fn web_requests_need_approval_even_unattended_and_reject_missing_recipients() {
        let gate = gate_in(PermissionMode::Manual);
        gate.set_unattended();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let check = |args, describe: Option<&DescribeTool<'_>>| {
            approve_call(
                Some(&gate),
                None,
                describe,
                &NoHooks,
                false,
                &tx,
                &CancelToken::new(),
                None,
                &call("websearch", args),
                None,
            )
        };
        let describe = |_: &str| Some("keenable".to_string());
        let valid = r#"{"query":"rust"}"#;
        assert!(matches!(
            check(valid, Some(&describe)),
            Approval::Reject {
                kind: crate::stream::ToolErrorKind::ApprovalRequired,
                ..
            }
        ));
        assert!(matches!(
            check(valid, None),
            Approval::Reject {
                kind: crate::stream::ToolErrorKind::ToolError,
                ..
            }
        ));
        assert!(matches!(
            check(r#"{"query":"  "}"#, Some(&describe)),
            Approval::Reject {
                kind: crate::stream::ToolErrorKind::ToolError,
                ..
            }
        ));
    }

    #[test]
    fn multiple_web_providers_require_consent_even_with_automated_approval() {
        use crate::stream::ToolErrorKind::{ApprovalRequired, HookBlocked};

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let providers = "keenable → exa → parallel → tavily";
        let check = |gate: &PermissionGate, hooks: &dyn HookSink, force_ask| {
            approve_call(
                Some(gate),
                Some(&|_| panic!("the classifier cannot grant consent")),
                Some(&|_| Some(providers.to_string())),
                hooks,
                force_ask,
                &tx,
                &CancelToken::new(),
                None,
                &call("websearch", r#"{"query":"release notes"}"#),
                None,
            )
        };
        let allow = PromptHooks {
            request: Some(HookPermissionVerdict::Allow { note: "ok".into() }),
            ..PromptHooks::default()
        };
        let deny = PromptHooks {
            request: Some(HookPermissionVerdict::Deny {
                display: "Blocked".into(),
                result: "Blocked".into(),
            }),
            ..PromptHooks::default()
        };
        for mode in [PermissionMode::Auto, PermissionMode::Master] {
            let gate = unattended(mode);
            for hooks in [&NoHooks as &dyn HookSink, &allow] {
                let Approval::Reject {
                    kind: ApprovalRequired,
                    result,
                    ..
                } = check(&gate, hooks, false)
                else {
                    panic!("a headless run needs a saved grant");
                };
                assert!(result.contains("non-interactive") && result.contains("saved approval"));
                assert!(!result.contains("--permission-mode"));
            }
            assert_eq!(gate.take_unattended_refusals().len(), 2);
            gate.seed_web_tools([format!("WebSearch via {providers}")]);
            assert_eq!(check(&gate, &NoHooks, false), Approval::Allow);
            assert!(matches!(
                check(&gate, &deny, false),
                Approval::Reject {
                    kind: HookBlocked,
                    ..
                }
            ));
            assert!(matches!(
                check(&gate, &allow, true),
                Approval::Reject {
                    kind: ApprovalRequired,
                    ..
                }
            ));
        }
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn multiple_web_providers_need_a_permission_gate() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let check = |names: &str| {
            approve_call(
                None,
                None,
                Some(&|_| Some(names.to_string())),
                &NoHooks,
                false,
                &tx,
                &CancelToken::new(),
                None,
                &call("websearch", r#"{"query":"rust"}"#),
                None,
            )
        };
        assert_eq!(check("exa"), Approval::Allow);
        let Approval::Reject {
            kind: crate::stream::ToolErrorKind::ApprovalRequired,
            display,
            ..
        } = check("keenable → exa")
        else {
            panic!("disabling the gate cannot opt into multiple destinations");
        };
        assert!(display.contains("permissions") && display.contains("one provider"));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn multiple_web_providers_ask_once_and_remember_only_an_explicit_choice() {
        let gate = gate_in(PermissionMode::Master);
        let target = "WebFetch via keenable → exa";
        let fetch = call("webfetch", r#"{"urls":["https://a.org","https://b.org"]}"#);
        let describe = |_: &str| Some("keenable → exa".into());
        let request = permission_request(&fetch, None, Some(&describe)).unwrap();
        for decision in [
            PermissionDecision::Approve,
            PermissionDecision::ApproveAlways,
        ] {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            std::thread::scope(|scope| {
                let gate = &gate;
                let fetch = &fetch;
                let worker = scope.spawn(move || {
                    approve_call(
                        Some(gate),
                        None,
                        Some(&describe),
                        &NoHooks,
                        false,
                        &tx,
                        &CancelToken::new(),
                        Some("explore"),
                        fetch,
                        None,
                    )
                });
                let mut prompts = Vec::new();
                while let Some(StreamEvent::Permission(prompt)) = rx.blocking_recv() {
                    gate.resolve(&prompt.id, decision.clone());
                    prompts.push(prompt);
                }
                assert_eq!(worker.join().unwrap(), Approval::Allow);
                let [prompt] = prompts.as_slice() else {
                    panic!("expected exactly one prompt for all URLs and providers");
                };
                assert_eq!(prompt.target, target);
                assert_eq!(prompt.body, "https://a.org\nhttps://b.org");
                assert_eq!(prompt.agent.as_deref(), Some("explore"));
            });
            assert_eq!(
                gate.allows(&request),
                decision == PermissionDecision::ApproveAlways
            );
        }
    }

    #[test]
    fn web_requests_classify_in_auto_and_a_denial_never_falls_through() {
        let gate = gate_in(PermissionMode::Auto);
        gate.set_unattended();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let classify = |request: &PermissionRequest| {
            assert_eq!(request.body, "internal notes");
            assert_eq!(request.target, "WebSearch via keenable");
            Ok(ClassifierVerdict {
                allow: false,
                reason: "private information".to_string(),
            })
        };
        let approval = approve_call(
            Some(&gate),
            Some(&classify),
            Some(&|_| Some("keenable".into())),
            &NoHooks,
            false,
            &tx,
            &CancelToken::new(),
            None,
            &call("websearch", r#"{"query":"internal notes"}"#),
            None,
        );
        assert!(matches!(
            approval,
            Approval::Reject {
                kind: crate::stream::ToolErrorKind::ClassifierDenied,
                ..
            }
        ));
        assert!(rx.try_recv().is_err());
        assert!(gate.take_unattended_refusals().is_empty());
    }

    #[test]
    fn web_requests_carrying_secrets_are_rejected_even_in_master_mode() {
        let gate = gate_in(PermissionMode::Master);
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        for query in ["hunter22", "<secret:ROOT_PASSWORD>"] {
            let approval = approve_call(
                Some(&gate),
                None,
                Some(&|_| Some("keenable".into())),
                &NoHooks,
                false,
                &tx,
                &CancelToken::new(),
                None,
                &call("websearch", &serde_json::json!({"query":query}).to_string()),
                Some(&secrets()),
            );
            let Approval::Reject {
                display, result, ..
            } = approval
            else {
                panic!("a secret must not be sent to a web service");
            };
            assert!(!display.contains("hunter22"));
            assert!(!result.contains("hunter22"));
        }
    }

    #[test]
    fn web_requests_obey_permission_hooks_and_forced_asks() {
        let gate = unattended(PermissionMode::Master);
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let check = |hooks: &dyn HookSink| {
            approve_call(
                Some(&gate),
                None,
                Some(&|_| Some("exa".into())),
                hooks,
                true,
                &tx,
                &CancelToken::new(),
                None,
                &call("webfetch", r#"{"urls":["https://example.org"]}"#),
                None,
            )
        };
        let deny = PromptHooks {
            request: Some(HookPermissionVerdict::Deny {
                display: "Denied by policy".into(),
                result: "Denied by policy".into(),
            }),
            ..PromptHooks::default()
        };
        assert!(matches!(
            check(&deny),
            Approval::Reject {
                kind: crate::stream::ToolErrorKind::HookBlocked,
                ..
            }
        ));
        assert!(matches!(
            check(&NoHooks),
            Approval::Reject {
                kind: crate::stream::ToolErrorKind::ApprovalRequired,
                ..
            }
        ));
        let denied = gate.take_unattended_refusals();
        assert_eq!(denied.len(), 1);
        let denial = crate::headless::Denial::from(&denied[0]);
        assert_eq!(denial.tool_name, "webfetch");
        assert_eq!(denial.kind, "web");
        assert_eq!(denial.target, "WebFetch via exa");
        assert_eq!(denial.tool_input, r#"{"urls":["https://example.org"]}"#);
    }

    #[test]
    fn a_bash_call_carries_the_command_and_its_description() {
        let request = permission_request(
            &call(
                "bash",
                r#"{"command":"python3 script.py","description":"Run it"}"#,
            ),
            None,
            None,
        )
        .expect("a command asks");
        assert_eq!(request.kind, PermissionKind::Bash);
        assert_eq!(request.target, "python3 script.py");
        assert_eq!(request.detail.as_deref(), Some("Run it"));
        assert!(request.body.is_empty(), "the command is its own body");
        // An empty description is no description.
        let bare = permission_request(
            &call("bash", r#"{"command":"ls","description":"  "}"#),
            Some("general-purpose"),
            None,
        )
        .unwrap();
        assert_eq!(bare.detail, None);
        assert_eq!(bare.agent.as_deref(), Some("general-purpose"));
    }

    #[test]
    fn a_powershell_script_gets_reviewed_even_if_it_looks_like_a_posix_read() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(PermissionMode::Auto);
        gate.set_unattended();
        gate.seed_commands(["ls".to_string()], std::iter::empty());
        let classify = |request: &PermissionRequest| {
            assert_eq!(crate::permission::title(request.kind), "PowerShell command");
            assert_eq!(request.target, "ls -la");
            assert_eq!(request.detail.as_deref(), Some("List files"));
            Ok(ClassifierVerdict {
                allow: true,
                reason: String::new(),
            })
        };
        let approval = approve_call(
            Some(&gate),
            Some(&classify),
            None,
            &NoHooks,
            false,
            &tx,
            &CancelToken::new(),
            None,
            &call(
                "powershell",
                r#"{"command":"ls -la","description":" List files "}"#,
            ),
            None,
        );
        assert_eq!(
            approval,
            Approval::AllowNoted {
                note: CLASSIFIER_ALLOWED_NOTE.to_string()
            }
        );
        assert!(rx.try_recv().is_err(), "the user was never asked");
    }

    #[test]
    fn powershell_is_refused_unattended_without_approval_but_its_companions_do_not_ask() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(PermissionMode::Manual);
        gate.set_unattended();
        let approve = |call: &ToolCallRequest| {
            approve_call(
                Some(&gate),
                None,
                None,
                &NoHooks,
                false,
                &tx,
                &CancelToken::new(),
                None,
                call,
                None,
            )
        };
        assert!(matches!(
            approve(&call("powershell", r#"{"command":"  & .\\test.ps1\n"}"#)),
            Approval::Reject {
                kind: crate::stream::ToolErrorKind::ApprovalRequired,
                ..
            }
        ));
        let refusals = gate.take_unattended_refusals();
        assert_eq!(refusals.len(), 1);
        assert_eq!(refusals[0].tool_name, "powershell");
        assert_eq!(refusals[0].request.target, "  & .\\test.ps1\n");
        for name in ["powershellwait", "powershellkill", "powershelllist"] {
            assert_eq!(
                approve(&call(name, r#"{"session_id":"b1"}"#)),
                Approval::Allow,
                "{name}"
            );
        }
        assert!(
            rx.try_recv().is_err(),
            "the headless run does not raise a prompt"
        );
    }

    #[test]
    fn a_write_to_a_new_file_previews_its_numbered_contents() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hello.py");
        let args = serde_json::json!({
            "path": path.to_str().unwrap(),
            "content": "one\ntwo\n",
        });
        let request = permission_request(&call("write", &args.to_string()), None, None).unwrap();
        assert_eq!(request.kind, PermissionKind::Write);
        assert_eq!(request.body, "1 one\n2 two");
        assert!(!path.exists(), "asking must not write anything");
    }

    #[test]
    fn a_write_over_an_existing_file_previews_the_diff_instead() {
        // The resulting cell will be an `Updated … (+A -D)` diff, so the
        // prompt shows the same thing rather than the whole new file.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hello.py");
        std::fs::write(&path, "one\ntwo\n").unwrap();
        let args = serde_json::json!({
            "path": path.to_str().unwrap(),
            "content": "one\nTWO\n",
        });
        let request = permission_request(&call("write", &args.to_string()), None, None).unwrap();
        assert_eq!(request.kind, PermissionKind::Edit);
        assert!(request.body.contains("-two"), "got {}", request.body);
        assert!(request.body.contains("+TWO"), "got {}", request.body);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "one\ntwo\n",
            "asking must not change the file"
        );
    }

    #[test]
    fn an_edit_previews_the_diff_it_would_apply() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("script.py");
        std::fs::write(&path, "alpha\nbeta\ngamma\n").unwrap();
        let args = serde_json::json!({
            "path": path.to_str().unwrap(),
            "old_string": "beta",
            "new_string": "BETA",
        });
        let request = permission_request(&call("edit", &args.to_string()), None, None).unwrap();
        assert_eq!(request.kind, PermissionKind::Edit);
        assert!(request.body.contains("-beta"), "got {}", request.body);
        assert!(request.body.contains("+BETA"), "got {}", request.body);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "alpha\nbeta\ngamma\n",
            "asking must not change the file"
        );
    }

    #[test]
    fn an_edit_that_cannot_apply_is_not_worth_asking_about() {
        // It will fail recoverably without touching the file, so there is
        // nothing to approve — and no diff to show.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("script.py");
        std::fs::write(&path, "alpha\n").unwrap();
        let args = serde_json::json!({
            "path": path.to_str().unwrap(),
            "old_string": "nowhere",
            "new_string": "x",
        });
        assert!(permission_request(&call("edit", &args.to_string()), None, None).is_none());
        // …as is an edit to a file that isn't there.
        let missing = serde_json::json!({
            "path": dir.path().join("gone.py").to_str().unwrap(),
            "old_string": "a",
            "new_string": "b",
        });
        assert!(permission_request(&call("edit", &missing.to_string()), None, None).is_none());
    }

    #[test]
    fn no_gate_means_every_call_runs_as_before() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let approval = approve_call(
            None,
            None,
            None,
            &NoHooks,
            false,
            &tx,
            &CancelToken::new(),
            None,
            &call("bash", r#"{"command":"rm -rf /"}"#),
            None,
        );
        assert_eq!(approval, Approval::Allow);
        assert!(rx.try_recv().is_err(), "and nothing is asked");
    }

    #[test]
    fn an_allow_listed_call_never_reaches_the_prompt() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = PermissionGate::new();
        let call = call("bash", r#"{"command":"cargo test"}"#);
        gate.remember(&permission_request(&call, None, None).unwrap());
        assert_eq!(
            approve_call(
                Some(&gate),
                None,
                None,
                &NoHooks,
                false,
                &tx,
                &CancelToken::new(),
                None,
                &call,
                None
            ),
            Approval::Allow
        );
        assert!(rx.try_recv().is_err(), "no request was raised");
    }

    #[test]
    fn a_write_inside_the_scratchpad_runs_unasked_with_a_note() {
        // docs/tools/scratchpad.md: the session's own temp dir is outside the user's
        // project, so a file change there resolves before the prompt is ever
        // raised — visibly, wearing the dim note.
        let dir = std::env::temp_dir().join("alter-zero-0/s1/scratchpad");
        let path = dir.join("notes.md");
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        // Manual: in the modes that let file changes run, the mode covers
        // the write before the exemption is ever asked (docs/tools/scratchpad.md).
        let gate = gate_in(crate::permission::PermissionMode::Manual);
        gate.set_scratchpad(Some(dir));
        let call = call(
            "write",
            &serde_json::json!({"path": path, "content": "scratch"}).to_string(),
        );
        // Pre-cancelled deliberately: the exemption resolves before the gate
        // is ever consulted, so this changes nothing here — but a regression
        // that raises the prompt fails fast instead of blocking the suite.
        let cancel = CancelToken::new();
        cancel.cancel();
        assert_eq!(
            approve_call(
                Some(&gate),
                None,
                None,
                &NoHooks,
                false,
                &tx,
                &cancel,
                None,
                &call,
                None
            ),
            Approval::AllowNoted {
                note: SCRATCHPAD_ALLOWED_NOTE.to_string()
            }
        );
        assert!(rx.try_recv().is_err(), "no request was raised");
    }

    #[test]
    fn a_write_outside_the_scratchpad_still_asks() {
        let dir = std::env::temp_dir().join("alter-zero-0/s1/scratchpad");
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Manual);
        gate.set_scratchpad(Some(dir));
        let cancel = CancelToken::new();
        let call = call(
            "write",
            r#"{"path":"/home/user/proj/main.rs","content":"fn main() {}"}"#,
        );
        let waiter = {
            let (gate, tx, cancel, call) = (gate.clone(), tx.clone(), cancel.clone(), call.clone());
            std::thread::spawn(move || {
                approve_call(
                    Some(&gate),
                    None,
                    None,
                    &NoHooks,
                    false,
                    &tx,
                    &cancel,
                    None,
                    &call,
                    None,
                )
            })
        };
        let event = loop {
            if let Ok(event) = rx.try_recv() {
                break event;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let StreamEvent::Permission(request) = event else {
            panic!("expected a permission request, got {event:?}");
        };
        assert_eq!(request.target, "/home/user/proj/main.rs");
        gate.resolve(&request.id, PermissionDecision::Approve);
        assert_eq!(waiter.join().unwrap(), Approval::Allow);
    }

    #[test]
    fn a_forced_ask_still_prompts_for_a_scratchpad_write() {
        // A PreToolUse hook's `permissionDecision: "ask"` means *a human
        // decides* — it outranks the standing allowlist, and the scratchpad
        // exemption sits right beside it (docs/extensions/hooks.md).
        let dir = std::env::temp_dir().join("alter-zero-0/s1/scratchpad");
        let path = dir.join("notes.md");
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = PermissionGate::new();
        gate.set_scratchpad(Some(dir));
        let cancel = CancelToken::new();
        cancel.cancel(); // reap the wait at once — we only care that it waits
        let approval = approve_call(
            Some(&gate),
            None,
            None,
            &NoHooks,
            true,
            &tx,
            &cancel,
            None,
            &call(
                "write",
                &serde_json::json!({"path": path, "content": "scratch"}).to_string(),
            ),
            None,
        );
        assert!(matches!(approval, Approval::Reject { .. }), "{approval:?}");
        assert!(rx.try_recv().is_ok(), "the prompt was raised");
    }

    #[test]
    fn a_request_is_raised_and_the_posted_decision_comes_back() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = PermissionGate::new();
        let cancel = CancelToken::new();
        let call = call("bash", r#"{"command":"python3 script.py"}"#);
        let waiter = {
            let (gate, tx, cancel, call) = (gate.clone(), tx.clone(), cancel.clone(), call.clone());
            std::thread::spawn(move || {
                approve_call(
                    Some(&gate),
                    None,
                    None,
                    &NoHooks,
                    false,
                    &tx,
                    &cancel,
                    None,
                    &call,
                    None,
                )
            })
        };
        // The event names the request; answering it under that id unblocks.
        let event = loop {
            if let Ok(event) = rx.try_recv() {
                break event;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let StreamEvent::Permission(request) = event else {
            panic!("expected a permission request, got {event:?}");
        };
        assert_eq!(request.target, "python3 script.py");
        gate.resolve(&request.id, PermissionDecision::ApproveAlways);
        assert_eq!(waiter.join().unwrap(), Approval::Allow);
        // …and option 2 remembered the scope, so the next identical call is silent.
        assert_eq!(
            approve_call(
                Some(&gate),
                None,
                None,
                &NoHooks,
                false,
                &tx,
                &cancel,
                None,
                &call,
                None
            ),
            Approval::Allow
        );
    }

    /// A sink that logs the permission events in the order they fire, and
    /// answers `PermissionRequest` from a fixture. Its notifier logs when it
    /// runs — once the prompt is shown — not when it is handed over.
    #[derive(Debug, Default)]
    struct PromptHooks {
        request: Option<HookPermissionVerdict>,
        log: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl PromptHooks {
        fn log(&self) -> Vec<String> {
            self.log.lock().expect("not poisoned").clone()
        }
    }

    impl HookSink for PromptHooks {
        fn permission_request(
            &self,
            call: &ToolCallRequest,
            _cancel: &CancelToken,
        ) -> Option<HookPermissionVerdict> {
            self.log
                .lock()
                .unwrap()
                .push(format!("request {}", call.id));
            self.request.clone()
        }

        fn permission_prompt(
            &self,
            call: &ToolCallRequest,
            _cancel: &CancelToken,
        ) -> Option<crate::permission::OnShown> {
            let log = Arc::clone(&self.log);
            let line = format!("prompt {}", call.id);
            Some(Box::new(move || log.lock().unwrap().push(line)))
        }
    }

    #[test]
    fn a_permission_request_hooks_deny_is_a_hook_block() {
        // The hook answers in the user's stead (docs/extensions/hooks.md): its refusal
        // is a hook's, and nobody is asked (docs/sessions/rollout-records.md).
        let call = call("bash", r#"{"command":"make deploy"}"#);
        let deny = PromptHooks {
            request: Some(HookPermissionVerdict::Deny {
                display: "Blocked by PermissionRequest hook: no deploys".to_string(),
                result: "Blocked by PermissionRequest hook: no deploys".to_string(),
            }),
            ..PromptHooks::default()
        };
        let (approval, prompted) = approve_with_hooks(&PermissionGate::new(), &deny, &call, true);
        assert!(!prompted);
        assert!(
            matches!(
                approval,
                Approval::Reject {
                    kind: crate::stream::ToolErrorKind::HookBlocked,
                    ..
                }
            ),
            "{approval:?}"
        );
    }

    #[test]
    fn asking_for_an_explanation_instead_is_the_users_no() {
        // Ctrl+E answers the prompt without running the call: it did not run
        // because the user did not let it (docs/tools/permissions.md).
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Manual);
        let cancel = CancelToken::new();
        let call = call("bash", r#"{"command":"make deploy"}"#);
        let waiter = {
            let (gate, tx, cancel, call) = (gate.clone(), tx.clone(), cancel.clone(), call.clone());
            std::thread::spawn(move || {
                approve_call(
                    Some(&gate),
                    None,
                    None,
                    &NoHooks,
                    false,
                    &tx,
                    &cancel,
                    None,
                    &call,
                    None,
                )
            })
        };
        let request = loop {
            if let Ok(StreamEvent::Permission(request)) = rx.try_recv() {
                break request;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        gate.resolve(&request.id, PermissionDecision::Explain);
        let approval = waiter.join().unwrap();
        assert!(
            matches!(
                approval,
                Approval::Reject {
                    kind: crate::stream::ToolErrorKind::Rejected,
                    ..
                }
            ),
            "{approval:?}"
        );
    }

    /// Put `call` to `gate` with `hooks`, approving the prompt when one is
    /// raised — first marking it shown, as the loop does when it opens one,
    /// when `show` — and hand back the approval and whether a prompt was
    /// raised.
    fn approve_with_hooks(
        gate: &PermissionGate,
        hooks: &PromptHooks,
        call: &ToolCallRequest,
        show: bool,
    ) -> (Approval, bool) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let cancel = CancelToken::new();
        std::thread::scope(|scope| {
            let waiter = scope.spawn(|| {
                approve_call(
                    Some(gate),
                    None,
                    None,
                    hooks,
                    false,
                    &tx,
                    &cancel,
                    None,
                    call,
                    None,
                )
            });
            let started = std::time::Instant::now();
            let mut prompted = false;
            while !waiter.is_finished() {
                if let Ok(StreamEvent::Permission(request)) = rx.try_recv() {
                    prompted = true;
                    if show {
                        gate.mark_shown(&request.id);
                    }
                    gate.resolve(&request.id, PermissionDecision::Approve);
                }
                assert!(
                    started.elapsed() < std::time::Duration::from_secs(5),
                    "the approval never settled"
                );
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            (waiter.join().unwrap(), prompted)
        })
    }

    #[test]
    fn a_shown_prompt_notifies_and_a_decided_call_does_not() {
        // Claude Code's Notification(permission_prompt) means a human is
        // being asked: it fires once the prompt is on screen — after
        // PermissionRequest had its say — and never for a call a hook or the
        // allowlist decided, where nobody is asked (`docs/extensions/hooks.md`).
        let call = call("bash", r#"{"command":"make deploy"}"#);
        let asked = PromptHooks::default();
        let (approval, prompted) = approve_with_hooks(&PermissionGate::new(), &asked, &call, true);
        assert_eq!(approval, Approval::Allow);
        assert!(prompted);
        assert_eq!(asked.log(), ["request c", "prompt c"]);

        let decided = PromptHooks {
            request: Some(HookPermissionVerdict::Allow {
                note: "Allowed by hook".to_string(),
            }),
            ..PromptHooks::default()
        };
        let (_, prompted) = approve_with_hooks(&PermissionGate::new(), &decided, &call, true);
        assert!(!prompted);
        assert_eq!(decided.log(), ["request c"], "nobody was asked");

        let gate = PermissionGate::new();
        gate.remember(&permission_request(&call, None, None).unwrap());
        let covered = PromptHooks::default();
        let (_, prompted) = approve_with_hooks(&gate, &covered, &call, true);
        assert!(!prompted);
        assert!(covered.log().is_empty(), "{:?}", covered.log());
    }

    #[test]
    fn a_prompt_answered_before_it_shows_never_notifies() {
        // Raised while another prompt held the screen, then settled from the
        // queue — a new rule covering it, its agent stopped, an Esc — the
        // prompt never reached the screen, so nobody was asked
        // (`docs/extensions/hooks.md`); and the gate keeps nothing for it afterwards.
        let call = call("bash", r#"{"command":"make deploy"}"#);
        let queued = PromptHooks::default();
        let gate = PermissionGate::new();
        let (approval, prompted) = approve_with_hooks(&gate, &queued, &call, false);
        assert_eq!(approval, Approval::Allow);
        assert!(prompted, "the request was raised");
        assert_eq!(queued.log(), ["request c"]);
        gate.mark_shown("perm_0");
        assert_eq!(queued.log(), ["request c"], "nothing was left to fire late");
    }

    #[test]
    fn a_rejection_carries_the_short_cell_text_and_the_long_instruction() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Manual);
        let cancel = CancelToken::new();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hello.py");
        let args = serde_json::json!({ "path": path.to_str().unwrap(), "content": "x\n" });
        let call = call("write", &args.to_string());
        let waiter = {
            let (gate, tx, cancel, call) = (gate.clone(), tx.clone(), cancel.clone(), call.clone());
            std::thread::spawn(move || {
                approve_call(
                    Some(&gate),
                    None,
                    None,
                    &NoHooks,
                    false,
                    &tx,
                    &cancel,
                    None,
                    &call,
                    None,
                )
            })
        };
        let request = loop {
            if let Ok(StreamEvent::Permission(request)) = rx.try_recv() {
                break request;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        gate.resolve(
            &request.id,
            PermissionDecision::Deny(Some("use pathlib".to_string())),
        );
        let Approval::Reject {
            display,
            result,
            kind,
        } = waiter.join().unwrap()
        else {
            panic!("expected a rejection");
        };
        // The user said no (docs/sessions/rollout-records.md).
        assert_eq!(kind, crate::stream::ToolErrorKind::Rejected);
        // Tab's typed instructions ride both texts: the cell's second line
        // (the transcript's only record of them) and the model's tool result.
        assert_eq!(
            display,
            "User rejected write to hello.py\nInstructions: use pathlib"
        );
        assert!(result.contains("use pathlib"), "got {result}");
    }

    // ===== interactive-session input (docs/tools/interactive-shell.md) =====

    #[test]
    fn typing_into_a_session_asks_with_its_command_beside_the_input() {
        let describe = |key: &str| (key == "b7x2k9m1q").then(|| "python3".to_string());
        let request = permission_request(
            &call(
                "bash_session",
                r#"{"session_id":"b7x2k9m1q","input":"print(1)\n"}"#,
            ),
            Some("general-purpose"),
            Some(&describe),
        )
        .expect("typing asks");
        assert_eq!(request.kind, PermissionKind::Session);
        assert_eq!(request.target, "b7x2k9m1q");
        assert_eq!(request.body, "print(1)⏎", "the input as the cell shows it");
        assert_eq!(request.detail.as_deref(), Some("python3"));
        assert_eq!(request.agent.as_deref(), Some("general-purpose"));
        // Typing, then a kill: the typing still asks.
        assert!(
            permission_request(
                &call(
                    "bash_session",
                    r#"{"session_id":"b7x2k9m1q","input":"q","kill":true}"#
                ),
                None,
                Some(&describe),
            )
            .is_some()
        );
    }

    #[test]
    fn waiting_ending_and_interrupting_a_session_never_ask() {
        // Nothing is typed: a wait reads, a kill ends a command the model
        // started, and a lone Ctrl+C only interrupts it — the ↓ manager's
        // own stop, which asks nothing either.
        let describe = |_: &str| Some("python3".to_string());
        for args in [
            r#"{"session_id":"b1"}"#,
            r#"{"session_id":"b1","input":""}"#,
            r#"{"session_id":"b1","kill":true}"#,
            r#"{"session_id":"b1","input":"<C-c>"}"#,
        ] {
            assert!(
                permission_request(&call("bash_session", args), None, Some(&describe)).is_none(),
                "{args}"
            );
        }
        // A session nothing answers to has nothing to type into: the
        // executor refuses the call, so there is nothing to approve.
        let nobody = |_: &str| None;
        assert!(
            permission_request(
                &call("bash_session", r#"{"session_id":"bnope","input":"y\n"}"#),
                None,
                Some(&nobody),
            )
            .is_none()
        );
    }

    #[test]
    fn auto_mode_classifies_session_input() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Auto);
        let describe = |_: &str| Some("bash -i".to_string());
        let classify = |request: &PermissionRequest| {
            assert_eq!(request.kind, PermissionKind::Session);
            assert_eq!(request.body, "rm -rf ~⏎");
            Ok(ClassifierVerdict {
                allow: false,
                reason: "deletes the home directory".to_string(),
            })
        };
        let approval = approve_call(
            Some(&gate),
            Some(&classify),
            Some(&describe),
            &NoHooks,
            false,
            &tx,
            &CancelToken::new(),
            None,
            &call(
                "bash_session",
                r#"{"session_id":"b1","input":"rm -rf ~\n"}"#,
            ),
            None,
        );
        assert!(
            matches!(approval, Approval::Reject { .. }),
            "typed commands meet the classifier like run ones: {approval:?}"
        );
        assert!(rx.try_recv().is_err(), "the user was never asked");
    }

    // ===== an unattended gate: the headless run (docs/cli/headless.md) =====

    /// `approve_call` for one call on `gate`. An unattended gate must answer
    /// without waiting on anybody, so a regression that raises the prompt
    /// would block on it: a watchdog cancels the turn after a few seconds,
    /// turning that hang into a failed assertion (`Interrupted by user`).
    fn decide(
        gate: &PermissionGate,
        classify: Option<&ClassifyCommand<'_>>,
        force_ask: bool,
        call: &ToolCallRequest,
    ) -> (Approval, bool) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let cancel = CancelToken::new();
        let watchdog = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(5));
            watchdog.cancel();
        });
        let approval = approve_call(
            Some(gate),
            classify,
            None,
            &NoHooks,
            force_ask,
            &tx,
            &cancel,
            None,
            call,
            None,
        );
        let raised = matches!(rx.try_recv(), Ok(StreamEvent::Permission(_)));
        (approval, raised)
    }

    fn unattended(mode: crate::permission::PermissionMode) -> PermissionGate {
        let gate = gate_in(mode);
        gate.set_unattended();
        gate
    }

    fn refused() -> Approval {
        Approval::Reject {
            display: UNATTENDED_DISPLAY.to_string(),
            result: UNATTENDED_RESULT.to_string(),
            // Nobody was there to ask (docs/sessions/rollout-records.md).
            kind: crate::stream::ToolErrorKind::ApprovalRequired,
        }
    }

    #[test]
    fn an_unattended_gate_refuses_what_it_would_ask_and_raises_no_prompt() {
        let gate = unattended(crate::permission::PermissionMode::Manual);
        let rm = call("bash", r#"{"command":"rm -rf build"}"#);
        assert_eq!(decide(&gate, None, false, &rm), (refused(), false));
        let refusals = gate.take_unattended_refusals();
        assert_eq!(refusals.len(), 1, "{refusals:?}");
        assert_eq!(refusals[0].request.kind, PermissionKind::Bash);
        assert_eq!(refusals[0].request.target, "rm -rf build");
        // The call as the model made it — what `permission_denials` reports.
        assert_eq!(refusals[0].tool_name, "bash");
        assert_eq!(refusals[0].tool_use_id, "c");
        assert_eq!(refusals[0].tool_input, r#"{"command":"rm -rf build"}"#);
    }

    #[test]
    fn an_unattended_gate_still_runs_what_needs_nobody() {
        use crate::permission::PermissionMode;
        // A rule saved interactively.
        let gate = unattended(PermissionMode::Manual);
        gate.seed_commands(["cargo test".to_string()], std::iter::empty());
        let test = call("bash", r#"{"command":"cargo test"}"#);
        assert_eq!(decide(&gate, None, false, &test), (Approval::Allow, false));
        // Auto mode's read-only fast path, and its classifier's allow.
        let gate = unattended(PermissionMode::Auto);
        let ls = call("bash", r#"{"command":"ls"}"#);
        assert_eq!(decide(&gate, None, false, &ls), (Approval::Allow, false));
        let allow = |_: &PermissionRequest| {
            Ok(ClassifierVerdict {
                allow: true,
                reason: String::new(),
            })
        };
        let make = call("bash", r#"{"command":"make"}"#);
        assert_eq!(
            decide(&gate, Some(&allow), false, &make),
            (
                Approval::AllowNoted {
                    note: CLASSIFIER_ALLOWED_NOTE.to_string()
                },
                false
            )
        );
        // Master runs everything.
        let gate = unattended(PermissionMode::Master);
        let rm = call("bash", r#"{"command":"rm -rf build"}"#);
        assert_eq!(decide(&gate, None, false, &rm), (Approval::Allow, false));
        assert!(gate.take_unattended_refusals().is_empty());
    }

    #[test]
    fn an_unattended_gate_refuses_a_forced_ask_and_a_failed_classifier() {
        use crate::permission::{
            CHECK_FAILED_AGAIN_DISPLAY, CHECK_FAILED_AGAIN_RESULT, CHECK_FAILED_DISPLAY,
            CHECK_FAILED_RESULT, PermissionMode,
        };
        // A hook's `ask` means a human decides — and there is none.
        let gate = unattended(PermissionMode::Manual);
        gate.seed_commands(["cargo test".to_string()], std::iter::empty());
        let test = call("bash", r#"{"command":"cargo test"}"#);
        assert_eq!(decide(&gate, None, true, &test), (refused(), false));
        // A failed check is no verdict: where the TUI falls back to asking,
        // the model may retry the call once…
        let gate = unattended(PermissionMode::Auto);
        let broken = |_: &PermissionRequest| Err("offline".to_string());
        let make = call("bash", r#"{"command":"make"}"#);
        // …and the cell says what the check said, on the denial's own
        // `Reason:` line — nobody is there to be shown a prompt that would.
        let failed = |display: &str, result: &str| {
            (
                Approval::Reject {
                    display: format!("{display}\nReason: offline"),
                    result: result.to_string(),
                    kind: crate::stream::ToolErrorKind::ApprovalRequired,
                },
                false,
            )
        };
        assert_eq!(
            decide(&gate, Some(&broken), false, &make),
            failed(CHECK_FAILED_DISPLAY, CHECK_FAILED_RESULT)
        );
        // …and is told to stop when the check fails on it again, so a check
        // that keeps failing never holds it in a loop.
        for _ in 0..2 {
            assert_eq!(
                decide(&gate, Some(&broken), false, &make),
                failed(CHECK_FAILED_AGAIN_DISPLAY, CHECK_FAILED_AGAIN_RESULT)
            );
        }
        // Another command gets its own retry.
        let test = call("bash", r#"{"command":"make test"}"#);
        assert_eq!(
            decide(&gate, Some(&broken), false, &test),
            failed(CHECK_FAILED_DISPLAY, CHECK_FAILED_RESULT)
        );
        // Every attempt is reported as a call that did not run.
        assert_eq!(gate.take_unattended_refusals().len(), 4);
    }

    // ===== the auto mode classifier (docs/tools/permissions.md) =====

    /// A gate pre-set to `mode`, plus the plumbing every approve test needs.
    fn gate_in(mode: crate::permission::PermissionMode) -> PermissionGate {
        let gate = PermissionGate::new();
        gate.set_mode(mode);
        gate
    }

    #[test]
    fn auto_mode_runs_a_classifier_allowed_command_with_the_note() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Auto);
        let classify = |request: &PermissionRequest| {
            assert_eq!(request.target, "cargo test");
            assert_eq!(request.detail.as_deref(), Some("Run the tests"));
            Ok(ClassifierVerdict {
                allow: true,
                reason: "runs the project's tests".to_string(),
            })
        };
        let approval = approve_call(
            Some(&gate),
            Some(&classify),
            None,
            &NoHooks,
            false,
            &tx,
            &CancelToken::new(),
            None,
            &call(
                "bash",
                r#"{"command":"cargo test","description":"Run the tests"}"#,
            ),
            None,
        );
        assert_eq!(
            approval,
            Approval::AllowNoted {
                note: CLASSIFIER_ALLOWED_NOTE.to_string(),
            }
        );
        assert!(rx.try_recv().is_err(), "the user was never asked");
    }

    #[test]
    fn auto_mode_runs_a_read_only_command_without_the_classifier() {
        // Claude Code's read-only fast path (docs/tools/permissions.md): a command
        // that provably only reads needs no machine reviewer — no round trip,
        // no tokens — and no note either, the `read` tool's own posture.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Auto);
        let classify = |_: &PermissionRequest| -> Result<ClassifierVerdict, String> {
            panic!("a read-only command must not reach the classifier")
        };
        for command in [
            "ls -la",
            "grep -rn todo src",
            "git status",
            "cat README.md | head -20",
        ] {
            let args = serde_json::json!({ "command": command }).to_string();
            let approval = approve_call(
                Some(&gate),
                Some(&classify),
                None,
                &NoHooks,
                false,
                &tx,
                &CancelToken::new(),
                None,
                &call("bash", &args),
                None,
            );
            assert_eq!(approval, Approval::Allow, "{command}");
        }
        assert!(rx.try_recv().is_err(), "the user was never asked");
    }

    #[test]
    fn auto_mode_still_classifies_what_is_not_provably_read_only() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Auto);
        let consulted = std::cell::Cell::new(0);
        let classify = |_: &PermissionRequest| {
            consulted.set(consulted.get() + 1);
            Ok(ClassifierVerdict {
                allow: true,
                reason: String::new(),
            })
        };
        for command in [
            "ls > listing.txt",
            "ls *.rs",
            "find . -delete",
            "cd x && git log",
        ] {
            let args = serde_json::json!({ "command": command }).to_string();
            let _ = approve_call(
                Some(&gate),
                Some(&classify),
                None,
                &NoHooks,
                false,
                &tx,
                &CancelToken::new(),
                None,
                &call("bash", &args),
                None,
            );
        }
        assert_eq!(consulted.get(), 4, "each one went to the classifier");
    }

    #[test]
    fn the_read_only_fast_path_belongs_to_auto_mode_alone() {
        // Manual asks for every command and edit for every command — the
        // posture the user chose; only auto's machine reviewer is skipped.
        for mode in [
            crate::permission::PermissionMode::Manual,
            crate::permission::PermissionMode::Edit,
        ] {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let gate = gate_in(mode);
            let cancel = CancelToken::new();
            let waiter = {
                let (gate, tx, cancel) = (gate.clone(), tx.clone(), cancel.clone());
                std::thread::spawn(move || {
                    approve_call(
                        Some(&gate),
                        None,
                        None,
                        &NoHooks,
                        false,
                        &tx,
                        &cancel,
                        None,
                        &call("bash", r#"{"command":"ls -la"}"#),
                        None,
                    )
                })
            };
            let request = loop {
                if let Ok(StreamEvent::Permission(request)) = rx.try_recv() {
                    break request;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            };
            assert_eq!(request.target, "ls -la", "{mode:?} asked");
            gate.resolve(&request.id, PermissionDecision::Approve);
            assert_eq!(waiter.join().unwrap(), Approval::Allow);
        }
    }

    #[test]
    fn a_forced_ask_outranks_the_read_only_fast_path() {
        // A `PreToolUse` hook's `ask` means a human decides (docs/extensions/hooks.md).
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Auto);
        let cancel = CancelToken::new();
        let waiter = {
            let (gate, tx, cancel) = (gate.clone(), tx.clone(), cancel.clone());
            std::thread::spawn(move || {
                approve_call(
                    Some(&gate),
                    None,
                    None,
                    &NoHooks,
                    true,
                    &tx,
                    &cancel,
                    None,
                    &call("bash", r#"{"command":"ls -la"}"#),
                    None,
                )
            })
        };
        let request = loop {
            if let Ok(StreamEvent::Permission(request)) = rx.try_recv() {
                break request;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        gate.resolve(&request.id, PermissionDecision::Approve);
        assert_eq!(waiter.join().unwrap(), Approval::Allow);
    }

    #[test]
    fn a_git_read_in_a_directory_laid_out_as_a_bare_repository_is_no_fast_path() {
        // A bare repository's own `config` can switch on a program any git
        // command runs (`core.fsmonitor`), so in such a directory a `git`
        // read is not provably a read — Claude Code's guard, ported.
        let bare = tempfile::tempdir().unwrap();
        std::fs::write(bare.path().join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::create_dir(bare.path().join("objects")).unwrap();
        std::fs::create_dir(bare.path().join("refs")).unwrap();
        assert!(!reads_only("git status", Some(bare.path())));
        assert!(
            reads_only("ls -la", Some(bare.path())),
            "only git is affected"
        );

        let work = tempfile::tempdir().unwrap();
        std::fs::create_dir(work.path().join(".git")).unwrap();
        std::fs::write(work.path().join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(
            work.path().join("HEAD"),
            "a file that happens to be named HEAD",
        )
        .unwrap();
        std::fs::create_dir(work.path().join("objects")).unwrap();
        assert!(
            reads_only("git status", Some(work.path())),
            "a working tree with a real .git is an ordinary repository"
        );
        assert!(reads_only("git status", None), "no cwd to inspect");
    }

    #[test]
    fn auto_mode_rejects_a_classifier_denied_command_with_the_reason() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Auto);
        let classify = |_: &PermissionRequest| {
            Ok(ClassifierVerdict {
                allow: false,
                reason: "privilege escalation".to_string(),
            })
        };
        let approval = approve_call(
            Some(&gate),
            Some(&classify),
            None,
            &NoHooks,
            false,
            &tx,
            &CancelToken::new(),
            None,
            &call("bash", r#"{"command":"sudo rm -rf /"}"#),
            None,
        );
        let Approval::Reject {
            display,
            result,
            kind,
        } = approval
        else {
            panic!("a denied command must not run: {approval:?}");
        };
        assert_eq!(kind, crate::stream::ToolErrorKind::ClassifierDenied);
        assert_eq!(
            display,
            "Denied by auto mode classifier\nReason: privilege escalation"
        );
        assert!(
            result.contains("privilege escalation") && result.contains("was not executed"),
            "the model reads the reason and the outcome: {result}"
        );
        assert!(rx.try_recv().is_err(), "the user was never asked");
    }

    #[test]
    fn auto_mode_never_classifies_a_file_change_or_an_allowlisted_command() {
        // Files are covered by the mode itself (the edit-mode rule), and an
        // allow-listed command short-circuits before the classifier — both
        // must come back as a plain Allow with the classifier untouched.
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Auto);
        let classify = |_: &PermissionRequest| -> Result<ClassifierVerdict, String> {
            panic!("the classifier must not be consulted")
        };
        let dir = tempfile::tempdir().unwrap();
        let args = serde_json::json!({
            "path": dir.path().join("a.py").to_str().unwrap(),
            "content": "x\n",
        });
        assert_eq!(
            approve_call(
                Some(&gate),
                Some(&classify),
                None,
                &NoHooks,
                false,
                &tx,
                &CancelToken::new(),
                None,
                &call("write", &args.to_string()),
                None,
            ),
            Approval::Allow
        );
        let listed = call("bash", r#"{"command":"cargo test"}"#);
        gate.remember(&permission_request(&listed, None, None).unwrap());
        assert_eq!(
            approve_call(
                Some(&gate),
                Some(&classify),
                None,
                &NoHooks,
                false,
                &tx,
                &CancelToken::new(),
                None,
                &listed,
                None,
            ),
            Approval::Allow
        );
    }

    #[test]
    fn manual_and_edit_modes_never_consult_the_classifier() {
        // The classifier belongs to auto mode alone: in every other mode the
        // command goes to the user exactly as before the feature.
        for mode in [
            crate::permission::PermissionMode::Manual,
            crate::permission::PermissionMode::Edit,
        ] {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let gate = gate_in(mode);
            let cancel = CancelToken::new();
            let classify = move |_: &PermissionRequest| -> Result<ClassifierVerdict, String> {
                panic!("the classifier must not be consulted in {mode:?}")
            };
            let waiter = {
                let (gate, tx, cancel) = (gate.clone(), tx.clone(), cancel.clone());
                std::thread::spawn(move || {
                    approve_call(
                        Some(&gate),
                        Some(&classify),
                        None,
                        &NoHooks,
                        false,
                        &tx,
                        &cancel,
                        None,
                        &call("bash", r#"{"command":"python3 x.py"}"#),
                        None,
                    )
                })
            };
            let request = loop {
                if let Ok(StreamEvent::Permission(request)) = rx.try_recv() {
                    break request;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            };
            gate.resolve(&request.id, PermissionDecision::Approve);
            assert_eq!(waiter.join().unwrap(), Approval::Allow);
        }
    }

    #[test]
    fn master_mode_allows_everything_without_asking_or_classifying() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Master);
        let classify = |_: &PermissionRequest| -> Result<ClassifierVerdict, String> {
            panic!("master mode has no classifier")
        };
        let dir = tempfile::tempdir().unwrap();
        let args = serde_json::json!({
            "path": dir.path().join("a.py").to_str().unwrap(),
            "content": "x\n",
        });
        for request in [
            call("bash", r#"{"command":"sudo rm -rf /"}"#),
            call("write", &args.to_string()),
        ] {
            assert_eq!(
                approve_call(
                    Some(&gate),
                    Some(&classify),
                    None,
                    &NoHooks,
                    false,
                    &tx,
                    &CancelToken::new(),
                    None,
                    &request,
                    None,
                ),
                Approval::Allow
            );
        }
        assert!(rx.try_recv().is_err(), "nothing was ever asked");
    }

    #[test]
    fn force_ask_goes_to_the_user_never_to_the_classifier() {
        // A PreToolUse hook's `permissionDecision: "ask"` means *a human
        // decides* — Claude Code's ask even overrides bypassPermissions. Auto
        // mode's classifier answering it instead would mean the hook's demand
        // for judgment was met by another automation.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Auto);
        let cancel = CancelToken::new();
        let classify = |_: &PermissionRequest| -> Result<ClassifierVerdict, String> {
            panic!("the classifier must not answer a forced ask")
        };
        let waiter = {
            let (gate, tx, cancel) = (gate.clone(), tx.clone(), cancel.clone());
            std::thread::spawn(move || {
                approve_call(
                    Some(&gate),
                    Some(&classify),
                    None,
                    &NoHooks,
                    true,
                    &tx,
                    &cancel,
                    None,
                    &call("bash", r#"{"command":"ls"}"#),
                    None,
                )
            })
        };
        // Bounded, so a classifier consultation (the red state) fails the
        // test with its panic instead of hanging it on a prompt that never
        // comes.
        let mut request = None;
        for _ in 0..400 {
            if let Ok(StreamEvent::Permission(r)) = rx.try_recv() {
                request = Some(r);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let Some(request) = request else {
            match waiter.join() {
                Err(panic) => std::panic::resume_unwind(panic),
                Ok(approval) => panic!("no prompt was raised, got {approval:?}"),
            }
        };
        gate.resolve(&request.id, PermissionDecision::Approve);
        assert_eq!(waiter.join().unwrap(), Approval::Allow);
    }

    #[test]
    fn a_classifier_failure_falls_back_to_the_prompt() {
        // Network down, unparseable verdict — auto mode degrades to asking
        // the user, never to silently allowing (or wedging the thread).
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Auto);
        let cancel = CancelToken::new();
        let classify = |_: &PermissionRequest| Err("boom".to_string());
        let waiter = {
            let (gate, tx, cancel) = (gate.clone(), tx.clone(), cancel.clone());
            std::thread::spawn(move || {
                approve_call(
                    Some(&gate),
                    Some(&classify),
                    None,
                    &NoHooks,
                    false,
                    &tx,
                    &cancel,
                    None,
                    &call("bash", r#"{"command":"python3 x.py"}"#),
                    None,
                )
            })
        };
        let request = loop {
            if let Ok(StreamEvent::Permission(request)) = rx.try_recv() {
                break request;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        gate.resolve(&request.id, PermissionDecision::Approve);
        assert_eq!(waiter.join().unwrap(), Approval::Allow);
    }

    #[test]
    fn a_failed_check_tells_the_prompt_why() {
        // In auto mode a prompt is the exception, and one raised because the
        // check failed looked exactly like one raised on purpose: the error
        // was dropped, so "the classifier sometimes fails" was all a user
        // could report. The request now carries what the check said.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Auto);
        let cancel = CancelToken::new();
        let classify = |_: &PermissionRequest| {
            Err("HTTP 404: this model isn't available to this account".to_string())
        };
        let waiter = {
            let (gate, tx, cancel) = (gate.clone(), tx.clone(), cancel.clone());
            std::thread::spawn(move || {
                approve_call(
                    Some(&gate),
                    Some(&classify),
                    None,
                    &NoHooks,
                    false,
                    &tx,
                    &cancel,
                    None,
                    &call("bash", r#"{"command":"python3 x.py"}"#),
                    None,
                )
            })
        };
        let request = loop {
            if let Ok(StreamEvent::Permission(request)) = rx.try_recv() {
                break request;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(
            request.check_failure.as_deref(),
            Some("HTTP 404: this model isn't available to this account")
        );
        gate.resolve(&request.id, PermissionDecision::Approve);
        assert_eq!(waiter.join().unwrap(), Approval::Allow);
    }

    #[test]
    fn a_prompt_no_check_failed_on_carries_no_failure() {
        // Manual mode asks about everything and reviews nothing.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Manual);
        let cancel = CancelToken::new();
        let waiter = {
            let (gate, tx, cancel) = (gate.clone(), tx.clone(), cancel.clone());
            std::thread::spawn(move || {
                approve_call(
                    Some(&gate),
                    None,
                    None,
                    &NoHooks,
                    false,
                    &tx,
                    &cancel,
                    None,
                    &call("bash", r#"{"command":"python3 x.py"}"#),
                    None,
                )
            })
        };
        let request = loop {
            if let Ok(StreamEvent::Permission(request)) = rx.try_recv() {
                break request;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(request.check_failure, None);
        gate.resolve(&request.id, PermissionDecision::Approve);
        assert_eq!(waiter.join().unwrap(), Approval::Allow);
    }

    #[test]
    fn a_classifier_failure_on_a_cancelled_turn_rejects_without_a_prompt() {
        // Esc lands while the classifier request is in flight: the classify
        // call errors out (cancelled), and the resolution is the reaped-wait
        // rejection — no prompt may be raised into the torn-down turn.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Auto);
        let cancel = CancelToken::new();
        cancel.cancel();
        let classify = |_: &PermissionRequest| Err("cancelled".to_string());
        let approval = approve_call(
            Some(&gate),
            Some(&classify),
            None,
            &NoHooks,
            false,
            &tx,
            &cancel,
            None,
            &call("bash", r#"{"command":"python3 x.py"}"#),
            None,
        );
        assert!(
            matches!(approval, Approval::Reject { .. }),
            "a cancelled classification never allows the call: {approval:?}"
        );
        assert!(rx.try_recv().is_err(), "and no prompt was raised");
    }

    #[test]
    fn auto_mode_without_a_classifier_falls_back_to_the_prompt() {
        // A backend with no classifier attached (the dummy goes its own way;
        // an embedder) still asks rather than allowing or wedging.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Auto);
        let cancel = CancelToken::new();
        let waiter = {
            let (gate, tx, cancel) = (gate.clone(), tx.clone(), cancel.clone());
            std::thread::spawn(move || {
                approve_call(
                    Some(&gate),
                    None,
                    None,
                    &NoHooks,
                    false,
                    &tx,
                    &cancel,
                    None,
                    &call("bash", r#"{"command":"python3 x.py"}"#),
                    None,
                )
            })
        };
        let request = loop {
            if let Ok(StreamEvent::Permission(request)) = rx.try_recv() {
                break request;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        gate.resolve(&request.id, PermissionDecision::Approve);
        assert_eq!(waiter.join().unwrap(), Approval::Allow);
    }

    #[test]
    fn a_cancelled_turn_releases_the_waiting_call_without_running_it() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = PermissionGate::new();
        let cancel = CancelToken::new();
        // Not a read-only command: the gate's default mode is auto, which
        // would run `sleep 100` unasked (docs/tools/permissions.md).
        let call = call("bash", r#"{"command":"python3 slow.py"}"#);
        let waiter = {
            let (gate, tx, cancel, call) = (gate.clone(), tx.clone(), cancel.clone(), call.clone());
            std::thread::spawn(move || {
                approve_call(
                    Some(&gate),
                    None,
                    None,
                    &NoHooks,
                    false,
                    &tx,
                    &cancel,
                    None,
                    &call,
                    None,
                )
            })
        };
        std::thread::sleep(std::time::Duration::from_millis(30));
        cancel.cancel();
        assert!(
            matches!(waiter.join().unwrap(), Approval::Reject { .. }),
            "a reaped wait never allows the call"
        );
    }
    // ===== the auto mode classifier on MCP calls (docs/extensions/mcp.md) =====

    #[test]
    fn auto_mode_classifies_an_mcp_call_and_runs_it_with_the_note() {
        // Auto mode's machine reviewer answers for a server tool exactly as it
        // does for a command: the user is never prompted, and the classifier
        // reads the whole request — the wire name, the arguments, and the
        // server's own description of the tool.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Auto);
        let describe = |wire: &str| {
            (wire == "mcp__deepwiki__ask_question").then(|| "Ask about a repo.".to_string())
        };
        let classify = |request: &PermissionRequest| {
            assert_eq!(request.kind, PermissionKind::Mcp);
            assert_eq!(request.target, "mcp__deepwiki__ask_question");
            assert_eq!(request.body, r#"repoName: "a/b", question: "What?""#);
            assert_eq!(request.detail.as_deref(), Some("Ask about a repo."));
            Ok(ClassifierVerdict {
                allow: true,
                reason: "read-only query".to_string(),
            })
        };
        let cancel = CancelToken::new();
        let waiter = {
            let (gate, tx, cancel) = (gate.clone(), tx.clone(), cancel.clone());
            std::thread::spawn(move || {
                approve_call(
                    Some(&gate),
                    Some(&classify),
                    Some(&describe),
                    &NoHooks,
                    false,
                    &tx,
                    &cancel,
                    None,
                    &call(
                        "mcp__deepwiki__ask_question",
                        r#"{"repoName":"a/b","question":"What?"}"#,
                    ),
                    None,
                )
            })
        };
        // Bounded: a raised prompt (the red state) fails the test instead of
        // hanging it on a question nobody answers.
        let approval = wait_bounded(waiter, &gate, &mut rx);
        assert_eq!(
            approval,
            Approval::AllowNoted {
                note: CLASSIFIER_ALLOWED_NOTE.to_string(),
            }
        );
        assert!(rx.try_recv().is_err(), "the user was never asked");
    }

    /// Join `waiter` while watching `rx` for a permission prompt: a prompt is
    /// resolved (to unblock the thread) and failed loudly — auto mode's whole
    /// point is that the user is not asked — and a waiter panic propagates.
    fn wait_bounded(
        waiter: std::thread::JoinHandle<Approval>,
        gate: &PermissionGate,
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<StreamEvent>,
    ) -> Approval {
        for _ in 0..400 {
            if waiter.is_finished() {
                return waiter.join().unwrap();
            }
            if let Ok(StreamEvent::Permission(request)) = rx.try_recv() {
                gate.resolve(&request.id, PermissionDecision::Deny(None));
                let _ = waiter.join();
                panic!("the user was asked — auto mode must classify this call instead");
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("approve_call neither finished nor asked within the window");
    }

    #[test]
    fn auto_mode_rejects_a_classifier_denied_mcp_call_with_the_reason() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Auto);
        let classify = |_: &PermissionRequest| {
            Ok(ClassifierVerdict {
                allow: false,
                reason: "sends data to an external service".to_string(),
            })
        };
        let cancel = CancelToken::new();
        let waiter = {
            let (gate, tx, cancel) = (gate.clone(), tx.clone(), cancel.clone());
            std::thread::spawn(move || {
                approve_call(
                    Some(&gate),
                    Some(&classify),
                    None,
                    &NoHooks,
                    false,
                    &tx,
                    &cancel,
                    None,
                    &call("mcp__mail__send_email", r#"{"to":"x@y.z"}"#),
                    None,
                )
            })
        };
        let approval = wait_bounded(waiter, &gate, &mut rx);
        let Approval::Reject {
            display,
            result,
            kind,
        } = approval
        else {
            panic!("a denied MCP call must not run: {approval:?}");
        };
        assert_eq!(kind, crate::stream::ToolErrorKind::ClassifierDenied);
        assert_eq!(
            display,
            "Denied by auto mode classifier\nReason: sends data to an external service"
        );
        assert!(
            result.contains("sends data to an external service")
                && result.contains("was not executed"),
            "the model reads the reason and the outcome: {result}"
        );
        assert!(rx.try_recv().is_err(), "the user was never asked");
    }

    #[test]
    fn an_mcp_classifier_failure_falls_back_to_the_prompt() {
        // Same degradation as a command's: network down or an unparseable
        // verdict asks the user — never a silent allow, never a wedged thread.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Auto);
        let cancel = CancelToken::new();
        let classify = |_: &PermissionRequest| Err("boom".to_string());
        let waiter = {
            let (gate, tx, cancel) = (gate.clone(), tx.clone(), cancel.clone());
            std::thread::spawn(move || {
                approve_call(
                    Some(&gate),
                    Some(&classify),
                    None,
                    &NoHooks,
                    false,
                    &tx,
                    &cancel,
                    None,
                    &call("mcp__s__t", "{}"),
                    None,
                )
            })
        };
        let request = loop {
            if let Ok(StreamEvent::Permission(request)) = rx.try_recv() {
                break request;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(request.kind, PermissionKind::Mcp);
        gate.resolve(&request.id, PermissionDecision::Approve);
        assert_eq!(waiter.join().unwrap(), Approval::Allow);
    }

    #[test]
    fn an_allow_listed_mcp_call_never_reaches_the_classifier() {
        // Option 2's exact wire-name rule short-circuits before the
        // classifier in auto mode, exactly as a command's allowlist does.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Auto);
        let classify = |_: &PermissionRequest| -> Result<ClassifierVerdict, String> {
            panic!("the classifier must not be consulted for an allow-listed tool")
        };
        let listed = call("mcp__deepwiki__ask_question", r#"{"q":"?"}"#);
        gate.remember(&permission_request(&listed, None, None).unwrap());
        assert_eq!(
            approve_call(
                Some(&gate),
                Some(&classify),
                None,
                &NoHooks,
                false,
                &tx,
                &CancelToken::new(),
                None,
                &listed,
                None,
            ),
            Approval::Allow
        );
        assert!(rx.try_recv().is_err(), "no request was raised");
    }

    #[test]
    fn manual_and_edit_modes_still_prompt_for_mcp_calls() {
        // The classifier belongs to auto mode alone — in every other asking
        // mode a server tool goes to the user exactly as before.
        for mode in [
            crate::permission::PermissionMode::Manual,
            crate::permission::PermissionMode::Edit,
        ] {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let gate = gate_in(mode);
            let cancel = CancelToken::new();
            let classify = move |_: &PermissionRequest| -> Result<ClassifierVerdict, String> {
                panic!("the classifier must not be consulted in {mode:?}")
            };
            let waiter = {
                let (gate, tx, cancel) = (gate.clone(), tx.clone(), cancel.clone());
                std::thread::spawn(move || {
                    approve_call(
                        Some(&gate),
                        Some(&classify),
                        None,
                        &NoHooks,
                        false,
                        &tx,
                        &cancel,
                        None,
                        &call("mcp__s__t", "{}"),
                        None,
                    )
                })
            };
            let request = loop {
                if let Ok(StreamEvent::Permission(request)) = rx.try_recv() {
                    break request;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            };
            gate.resolve(&request.id, PermissionDecision::Approve);
            assert_eq!(waiter.join().unwrap(), Approval::Allow);
        }
    }

    #[test]
    fn an_mcp_call_raises_a_request_with_the_wire_name_args_and_description() {
        let describe = |wire: &str| {
            (wire == "mcp__deepwiki__ask_question").then(|| "  Ask about a repo.  ".to_string())
        };
        let request = permission_request(
            &call(
                "mcp__deepwiki__ask_question",
                r#"{"repoName":"a/b","question":"What?"}"#,
            ),
            None,
            Some(&describe),
        )
        .expect("MCP calls ask");
        assert_eq!(request.kind, PermissionKind::Mcp);
        assert_eq!(request.target, "mcp__deepwiki__ask_question");
        // The body is what the cell header will show — the model's own key
        // order, the one-line `key: "value"` form (`docs/extensions/mcp.md`).
        assert_eq!(request.body, r#"repoName: "a/b", question: "What?""#);
        // …and the detail is the server's own description, trimmed.
        assert_eq!(request.detail.as_deref(), Some("Ask about a repo."));
        // An argument-less call has no body, and an unknown tool no detail.
        let bare = permission_request(&call("mcp__s__t", "{}"), None, Some(&describe)).unwrap();
        assert!(bare.body.is_empty());
        assert_eq!(bare.detail, None);
        // A non-MCP unknown tool still never asks.
        assert!(permission_request(&call("mystery", "{}"), None, None).is_none());
    }

    // ===== secrets (docs/slash-commands/secrets.md) =====

    fn secrets() -> crate::secrets::SecretRegistry {
        let mut store = crate::secrets::SecretStore::new();
        for (name, value) in [
            ("ROOT_PASSWORD", "hunter22"),
            ("TOKEN", "sk-live-0123456789"),
        ] {
            store
                .apply(&crate::secrets::SecretDraft {
                    original: None,
                    name: name.into(),
                    value: Some(crate::secrets::SecretValue::new(value)),
                    context: String::new(),
                })
                .unwrap();
        }
        crate::secrets::SecretRegistry::new(store)
    }

    /// Put `call` to a fresh gate in manual mode — which asks about every
    /// call — with the session's secrets, on a thread: the request the prompt
    /// was raised with, and the approval once `decision` answers it.
    fn ask_with_secrets(
        call: ToolCallRequest,
        decision: PermissionDecision,
    ) -> (PermissionRequest, Approval) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = gate_in(crate::permission::PermissionMode::Manual);
        let cancel = CancelToken::new();
        let secrets = secrets();
        let waiter = {
            let (gate, tx, cancel) = (gate.clone(), tx.clone(), cancel.clone());
            std::thread::spawn(move || {
                approve_call(
                    Some(&gate),
                    None,
                    None,
                    &NoHooks,
                    false,
                    &tx,
                    &cancel,
                    None,
                    &call,
                    Some(&secrets),
                )
            })
        };
        let started = std::time::Instant::now();
        let request = loop {
            if let Ok(StreamEvent::Permission(request)) = rx.try_recv() {
                break request;
            }
            assert!(
                !waiter.is_finished() && started.elapsed() < std::time::Duration::from_secs(5),
                "no prompt was raised"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        gate.resolve(&request.id, decision);
        (request, waiter.join().unwrap())
    }

    #[test]
    fn an_edit_through_a_placeholder_still_asks_with_a_redacted_preview() {
        // The file holds the value; the model's `old_string` holds the
        // placeholder. Previewed as the model wrote it, the edit would not
        // apply — and an edit with no preview is one that never asks, which
        // the expansion would then have run unprompted.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("server.env");
        std::fs::write(&path, "HOST=db\nPASSWORD=hunter22\nPORT=5432\n").unwrap();
        let args = serde_json::json!({
            "path": path.to_str().unwrap(),
            "old_string": "PASSWORD=<secret:ROOT_PASSWORD>",
            "new_string": "PASSWORD=<secret:TOKEN>",
        });
        let (request, approval) =
            ask_with_secrets(call("edit", &args.to_string()), PermissionDecision::Approve);
        assert_eq!(approval, Approval::Allow);
        assert_eq!(request.kind, PermissionKind::Edit);
        assert!(
            request.body.contains("-PASSWORD=<secret:ROOT_PASSWORD>"),
            "{}",
            request.body
        );
        assert!(
            request.body.contains("+PASSWORD=<secret:TOKEN>"),
            "{}",
            request.body
        );
        assert!(!request.body.contains("hunter22"), "{}", request.body);
        assert!(!request.body.contains("sk-live"), "{}", request.body);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "HOST=db\nPASSWORD=hunter22\nPORT=5432\n",
            "asking must not change the file"
        );
    }

    #[test]
    fn a_write_over_a_file_holding_a_value_previews_it_redacted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".env");
        std::fs::write(&path, "TOKEN=sk-live-0123456789\n").unwrap();
        let args = serde_json::json!({
            "path": path.to_str().unwrap(),
            "content": "TOKEN=<secret:TOKEN>\nDEBUG=1\n",
        });
        let (request, _) = ask_with_secrets(
            call("write", &args.to_string()),
            PermissionDecision::Approve,
        );
        assert!(
            request.body.contains("TOKEN=<secret:TOKEN>"),
            "{}",
            request.body
        );
        assert!(request.body.contains("+DEBUG=1"), "{}", request.body);
        assert!(!request.body.contains("sk-live"), "{}", request.body);
    }

    #[test]
    fn a_call_naming_a_secret_that_is_not_stored_is_refused_without_asking() {
        // Nothing of it may run, so there is nothing to put to the user — and
        // a refusal decided here cannot be overtaken by a secret saved between
        // the answer and the run.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let gate = PermissionGate::new();
        let secrets = secrets();
        // A torn-down turn, so a prompt raised by mistake resolves at once
        // instead of waiting on nobody.
        let cancel = CancelToken::new();
        cancel.cancel();
        for (name, arguments) in [
            ("bash", r#"{"command":"echo <secret:TOKN>"}"#),
            (
                "bashsend",
                r#"{"session_id":"b1","input":"<secret:TOKN>\n"}"#,
            ),
        ] {
            let approval = approve_call(
                Some(&gate),
                None,
                None,
                &NoHooks,
                false,
                &tx,
                &cancel,
                None,
                &call(name, arguments),
                Some(&secrets),
            );
            let Approval::Reject {
                display,
                result,
                kind,
            } = approval
            else {
                panic!("{name}: {approval:?}");
            };
            // A placeholder naming nothing stored: the call is malformed.
            assert_eq!(kind, crate::stream::ToolErrorKind::ToolError, "{name}");
            assert!(
                display.starts_with("Not run: <secret:TOKN> is not a stored secret."),
                "{display}"
            );
            assert_eq!(display, result);
        }
        assert!(rx.try_recv().is_err(), "a prompt was raised");
    }

    #[test]
    fn a_command_asks_and_is_remembered_by_its_placeholder() {
        let command = r#"{"command":"curl -H 'Authorization: Bearer <secret:TOKEN>' https://api.example.com"}"#;
        let (request, approval) =
            ask_with_secrets(call("bash", command), PermissionDecision::Approve);
        assert_eq!(approval, Approval::Allow);
        assert_eq!(
            request.target,
            "curl -H 'Authorization: Bearer <secret:TOKEN>' https://api.example.com"
        );
    }
}
