//! Secrets at the tool boundary (`docs/slash-commands/secrets.md`): the seam every model
//! tool call passes through on its way to the executor — the main turn's
//! and a subagent's alike — where `<secret:NAME>` placeholders become
//! values and values become placeholders again.
//!
//! [`run_with_secrets`] wraps one call: the arguments of a tool that acts
//! are expanded ([`expand_call`]) for the executor alone, every progress
//! report the tool streams is redacted on its way out, and so is the
//! outcome ([`redact_outcome`]) — the cell, the model's `tool` message, the
//! `PostToolUse` payload and the rollout all read the redacted text. It sits
//! **after** the classifier's action log and the `ToolStart` event, so both
//! keep the model's own placeholders.

use std::borrow::Cow;

use super::exec::ToolProgress;
use super::tools::{BASH_SEND_TOOL, BASH_SESSION_TOOL_NAME, ToolCallRequest, ToolOutcome};
use super::web;
use crate::secrets::{SecretRegistry, StreamRedactor, expands_placeholders};

/// Check the exact text and one layer of URL encoding. A plus stands for
/// a space in form data but for itself in a path. Never change what was
/// approved to send, or include the decoded text in an error.
pub(super) fn web_contains_secret(body: &str, contains: impl Fn(&str) -> bool) -> bool {
    use super::mcp::url_decode;

    contains(body)
        || (body.contains(['%', '+']) && contains(&url_decode(body)))
        || (body.contains('+')
            && body.contains('%')
            && contains(&url_decode(&body.replace('+', "%2B"))))
}

/// `call` with its placeholders expanded — `None` when the tool does not
/// act ([`crate::secrets::expands_placeholders`]) or nothing changed, so the
/// executor runs the model's own call.
///
/// # Errors
/// The refusal ([`crate::secrets::check_arguments`]) when a tool that acts
/// names a secret that is not stored — typed input included, though it is
/// expanded later. A web request also refuses invalid arguments and any
/// stored value in the query or URLs.
pub fn expand_call(
    secrets: &SecretRegistry,
    call: &ToolCallRequest,
) -> Result<Option<ToolCallRequest>, String> {
    // Both approval and execution come here. A hook can pre-approve a call
    // and a new secret can be saved while a prompt is open.
    if matches!(call.name.as_str(), web::WEB_SEARCH | web::WEB_FETCH) {
        let body = web::permission_body(&call.name, &call.arguments)?;
        if secrets.with(|store| {
            web_contains_secret(&body, |text| matches!(store.redact(text), Cow::Owned(_)))
        }) {
            return Err(web::PRIVATE.into());
        }
        return Ok(None);
    }
    // Keys typed into a session are the one input read for notation —
    // `<Enter>`, `\n`, `&lt;` — so its placeholders are expanded where it is
    // typed, inside the text that notation leaves (`llm::exec`): expanded
    // here, a value holding `\n` or `<Up>` would be read as keys.
    if !expands_placeholders(&call.name) {
        return Ok(None);
    }
    if call.name == BASH_SEND_TOOL || call.name == BASH_SESSION_TOOL_NAME {
        secrets.check_arguments(&call.arguments)?;
        return Ok(None);
    }
    let Some(arguments) = secrets.expand_arguments(&call.arguments)? else {
        return Ok(None);
    };
    Ok(Some(ToolCallRequest {
        id: call.id.clone(),
        name: call.name.clone(),
        arguments,
    }))
}

/// `outcome` with every value in its texts redacted: the displayed `output`
/// (as a cut tail when the tool truncated it — a cut can leave a value's
/// first half behind) and the model-facing `context`.
#[must_use]
pub fn redact_outcome(secrets: &SecretRegistry, mut outcome: ToolOutcome) -> ToolOutcome {
    secrets.with(|store| {
        let output = if outcome.truncated {
            store.redact_cut_tail(&outcome.output)
        } else {
            store.redact(&outcome.output)
        };
        if let Cow::Owned(output) = output {
            outcome.output = output;
        }
        let context = outcome
            .context
            .as_deref()
            .and_then(|context| match store.redact(context) {
                Cow::Borrowed(_) => None,
                Cow::Owned(context) => Some(context),
            });
        if context.is_some() {
            outcome.context = context;
        }
    });
    outcome
}

/// A permission request built from an expanded call, redacted before
/// anything reads it: the target, the preview body and the detail line —
/// so the prompt, the allowlist and the auto-mode classifier see the
/// placeholders the user approves, never the values
/// (`llm::approval::approve_call`).
pub fn redact_request(
    secrets: &SecretRegistry,
    request: &mut crate::permission::PermissionRequest,
) {
    secrets.with(|store| {
        for text in [&mut request.target, &mut request.body]
            .into_iter()
            .chain(request.detail.as_mut())
        {
            if let Cow::Owned(redacted) = store.redact(text) {
                *text = redacted;
            }
        }
    });
}

/// Run one tool call with the session's secrets: a call naming a secret
/// that is not stored is refused unrun ([`expand_call`]); otherwise `run`
/// receives the expanded call and a progress sink that redacts what it is
/// handed — `settled` text through a [`crate::secrets::StreamRedactor`], so
/// a value split across two reports is still caught, the `live` rows with
/// the held tail in front of them, a refined title whole — and the outcome
/// is redacted on the way back. With no secrets it is `run` itself.
pub fn run_with_secrets(
    secrets: Option<&SecretRegistry>,
    call: &ToolCallRequest,
    on_output: &mut dyn FnMut(ToolProgress<'_>),
    run: impl FnOnce(&ToolCallRequest, &mut dyn FnMut(ToolProgress<'_>)) -> ToolOutcome,
) -> ToolOutcome {
    let Some(secrets) = secrets.filter(|secrets| !secrets.is_empty()) else {
        return run(call, on_output);
    };
    // A placeholder naming nothing stored refuses the call before anything
    // runs; the refusal names the stored ones, so one step corrects a slip.
    let expanded = match expand_call(secrets, call) {
        Ok(expanded) => expanded,
        Err(refusal) => return ToolOutcome::error(refusal),
    };
    let call = expanded.as_ref().unwrap_or(call);
    let mut stream = StreamRedactor::default();
    let mut redacting = |progress: ToolProgress<'_>| match progress {
        ToolProgress::Screen { settled, live } => {
            // The held tail is text already reported as settled but not yet
            // decided: it shows ahead of the live rows, masked when it is a
            // long enough piece of a value, until the next report decides it.
            let (settled, live) = secrets.with(|store| {
                let settled = stream.push(store, settled);
                let live = store
                    .redact_cut_tail(&format!("{}{live}", stream.held()))
                    .into_owned();
                (settled, live)
            });
            on_output(ToolProgress::Screen {
                settled: &settled,
                live: &live,
            });
        }
        ToolProgress::Title(title) => on_output(ToolProgress::Title(&secrets.redact(title))),
    };
    let outcome = run(call, &mut redacting);
    redact_outcome(secrets, outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::{SecretDraft, SecretStore, SecretValue};

    const PASSWORD: &str = "hunter22";
    const TOKEN: &str = "sk-live-0123456789";

    fn secrets() -> SecretRegistry {
        let mut store = SecretStore::new();
        for (name, value) in [("ROOT_PASSWORD", PASSWORD), ("TOKEN", TOKEN)] {
            store
                .apply(&SecretDraft {
                    original: None,
                    name: name.into(),
                    value: Some(SecretValue::new(value)),
                    context: String::new(),
                })
                .unwrap();
        }
        SecretRegistry::new(store)
    }

    fn call(name: &str, arguments: &str) -> ToolCallRequest {
        ToolCallRequest {
            id: "call_1".into(),
            name: name.into(),
            arguments: arguments.into(),
        }
    }

    /// Every progress report `run_with_secrets` passed on, owned.
    #[derive(Debug, Default, PartialEq)]
    struct Seen {
        screens: Vec<(String, String)>,
        titles: Vec<String>,
    }

    fn sink(seen: &mut Seen) -> impl FnMut(ToolProgress<'_>) + '_ {
        move |progress| match progress {
            ToolProgress::Screen { settled, live } => {
                seen.screens.push((settled.to_string(), live.to_string()));
            }
            ToolProgress::Title(title) => seen.titles.push(title.to_string()),
        }
    }

    #[test]
    fn an_acting_tool_runs_on_the_expanded_arguments() {
        let secrets = secrets();
        let mut ran = None;
        let mut seen = Seen::default();
        run_with_secrets(
            Some(&secrets),
            &call(
                "bash",
                r#"{"command":"echo <secret:ROOT_PASSWORD> | sudo -S id"}"#,
            ),
            &mut sink(&mut seen),
            |call, _| {
                ran = Some(call.clone());
                ToolOutcome::ok("")
            },
        );
        let ran = ran.unwrap();
        let args: serde_json::Value = serde_json::from_str(&ran.arguments).unwrap();
        assert_eq!(args["command"], "echo hunter22 | sudo -S id");
        assert_eq!(ran.id, "call_1");
        assert_eq!(ran.name, "bash");
    }

    #[test]
    fn a_tool_that_shows_its_arguments_is_never_expanded() {
        let secrets = secrets();
        for name in ["askuserquestion", "agent", "skill", "taskcreate"] {
            let original = call(name, r#"{"prompt":"use <secret:TOKEN>"}"#);
            let mut ran = None;
            let mut seen = Seen::default();
            run_with_secrets(
                Some(&secrets),
                &original,
                &mut sink(&mut seen),
                |call, _| {
                    ran = Some(call.clone());
                    ToolOutcome::ok("")
                },
            );
            assert_eq!(ran.unwrap(), original, "{name}");
        }
    }

    #[test]
    fn every_way_output_leaves_the_tool_is_redacted() {
        let secrets = secrets();
        let mut seen = Seen::default();
        let outcome = run_with_secrets(
            Some(&secrets),
            &call(
                "bashsend",
                r#"{"session_id":"b1","input":"<secret:ROOT_PASSWORD>"}"#,
            ),
            &mut sink(&mut seen),
            |_, on_output| {
                on_output(ToolProgress::Title("sudo ← hunter22⏎"));
                on_output(ToolProgress::Screen {
                    settled: "echoed hunter22\n",
                    live: "token sk-live-0123456789 $ ",
                });
                ToolOutcome::error("wrong password hunter22")
                    .with_context(format!("model reads {TOKEN}"))
            },
        );
        assert_eq!(seen.titles, ["sudo ← <secret:ROOT_PASSWORD>⏎"]);
        assert_eq!(
            seen.screens,
            [(
                "echoed <secret:ROOT_PASSWORD>\n".to_string(),
                "token <secret:TOKEN> $ ".to_string()
            )]
        );
        assert_eq!(outcome.output, "wrong password <secret:ROOT_PASSWORD>");
        assert_eq!(
            outcome.context.as_deref(),
            Some("model reads <secret:TOKEN>")
        );
        assert!(!outcome.ok);
    }

    #[test]
    fn a_value_split_across_two_reports_is_still_redacted() {
        let secrets = secrets();
        let mut seen = Seen::default();
        run_with_secrets(
            Some(&secrets),
            &call("bash", r#"{"command":"cat .env"}"#),
            &mut sink(&mut seen),
            |_, on_output| {
                on_output(ToolProgress::Screen {
                    settled: "TOKEN=sk-live-01",
                    live: "",
                });
                on_output(ToolProgress::Screen {
                    settled: "23456789\n",
                    live: "",
                });
                ToolOutcome::ok(format!("TOKEN={TOKEN}"))
            },
        );
        let settled: String = seen.screens.iter().map(|(s, _)| s.as_str()).collect();
        assert_eq!(settled, "TOKEN=<secret:TOKEN>\n");
        for (settled, live) in &seen.screens {
            assert!(!settled.contains("sk-live-01"), "{settled}");
            // The held piece rides the live rows — masked, never shown.
            assert!(!live.contains("sk-live-01"), "{live}");
        }
    }

    #[test]
    fn a_truncated_output_masks_the_piece_of_a_value_it_cut() {
        let secrets = secrets();
        let mut seen = Seen::default();
        let outcome = run_with_secrets(
            Some(&secrets),
            &call("read", r#"{"path":"/tmp/big"}"#),
            &mut sink(&mut seen),
            |_, _| ToolOutcome::ok("…TOKEN=sk-live-012").with_truncated(true),
        );
        assert_eq!(outcome.output, "…TOKEN=<secret:TOKEN>");
        assert!(outcome.truncated);
    }

    #[test]
    fn without_secrets_the_call_passes_straight_through() {
        let original = call("bash", r#"{"command":"echo <secret:TOKEN>"}"#);
        for secrets in [None, Some(SecretRegistry::default())] {
            let mut ran = None;
            let mut seen = Seen::default();
            let outcome = run_with_secrets(
                secrets.as_ref(),
                &original,
                &mut sink(&mut seen),
                |call, on_output| {
                    ran = Some(call.clone());
                    on_output(ToolProgress::Title("t"));
                    ToolOutcome::ok("out")
                },
            );
            assert_eq!(ran.unwrap(), original);
            assert_eq!(outcome, ToolOutcome::ok("out"));
            assert_eq!(seen.titles, ["t"]);
        }
    }

    #[test]
    fn expand_call_only_rewrites_what_it_must() {
        let secrets = secrets();
        let expanded = expand_call(
            &secrets,
            &call(
                "write",
                r#"{"path":"/x/.env","content":"KEY=<secret:TOKEN>\n"}"#,
            ),
        )
        .unwrap()
        .unwrap();
        let args: serde_json::Value = serde_json::from_str(&expanded.arguments).unwrap();
        assert_eq!(args["content"], format!("KEY={TOKEN}\n"));
        assert_eq!(
            expand_call(
                &secrets,
                &call("write", r#"{"path":"/x","content":"plain"}"#)
            ),
            Ok(None)
        );
        assert_eq!(
            expand_call(&secrets, &call("agent", r#"{"prompt":"<secret:TOKEN>"}"#)),
            Ok(None)
        );
        // Typed input is expanded where it is typed — after its key notation
        // is read — so a value is always text (`llm::exec::run_session`).
        assert_eq!(
            expand_call(
                &secrets,
                &call(
                    "bashsend",
                    r#"{"session_id":"b1","input":"<secret:TOKEN><Enter>"}"#
                )
            ),
            Ok(None)
        );
    }

    #[test]
    fn a_call_naming_a_secret_that_is_not_stored_is_refused_before_it_runs() {
        // Run as written, a slip reaches the tool as the literal text — typed
        // at a password prompt, sent as a bearer token, written into a
        // config file that then looks done (docs/slash-commands/secrets.md).
        let secrets = secrets();
        for original in [
            call(
                "bash",
                r#"{"command":"curl -H 'Authorization: Bearer <secret:TOKN>' x"}"#,
            ),
            call(
                "bashsend",
                r#"{"session_id":"b1","input":"<secret:ROOT_PASWORD>\n"}"#,
            ),
            call(
                "write",
                r#"{"path":"/x/.env","content":"KEY=<secret:API_KEY>\n"}"#,
            ),
            call("mcp__github__create_issue", r#"{"token":"<secret:GH>"}"#),
        ] {
            let mut ran = false;
            let mut seen = Seen::default();
            let outcome =
                run_with_secrets(Some(&secrets), &original, &mut sink(&mut seen), |_, _| {
                    ran = true;
                    ToolOutcome::ok("")
                });
            assert!(!ran, "{} ran", original.name);
            assert!(!outcome.ok, "{}", original.name);
            assert!(
                outcome.output.starts_with("Not run: <secret:")
                    && outcome
                        .output
                        .contains("Stored: <secret:ROOT_PASSWORD>, <secret:TOKEN>."),
                "{}",
                outcome.output
            );
            assert_eq!(expand_call(&secrets, &original), Err(outcome.output));
        }
    }

    #[test]
    fn a_tool_that_shows_its_arguments_is_never_refused_either() {
        // Its placeholders are text for a person or another model, never a
        // value to fill in — so there is nothing to refuse.
        let secrets = secrets();
        let original = call("agent", r#"{"prompt":"log in with <secret:NOT_STORED>"}"#);
        let mut ran = None;
        run_with_secrets(Some(&secrets), &original, &mut |_| {}, |call, _| {
            ran = Some(call.clone());
            ToolOutcome::ok("")
        });
        assert_eq!(ran.unwrap(), original);
    }

    #[test]
    fn an_mcp_call_is_expanded_too() {
        let secrets = secrets();
        let expanded = expand_call(
            &secrets,
            &call("mcp__github__create_issue", r#"{"token":"<secret:TOKEN>"}"#),
        )
        .unwrap()
        .unwrap();
        assert!(expanded.arguments.contains(TOKEN));
    }

    #[test]
    fn web_calls_refuse_stored_values_even_without_an_approval_prompt() {
        let secrets = secrets();
        let mut store = secrets.snapshot();
        store
            .apply(&SecretDraft {
                original: None,
                name: "SPACE".into(),
                value: Some(SecretValue::new("a b/c")),
                context: String::new(),
            })
            .unwrap();
        secrets.replace(store);
        for original in [
            call("websearch", r#"{"query":"look up hunter22"}"#),
            call("websearch", r#"{"query":"hunt\u0065r22"}"#),
            call("websearch", r#"{"query":"hunt%65r22"}"#),
            call(
                "webfetch",
                r#"{"urls":["https://example.org/", "https://example.org/hunter22"]}"#,
            ),
            call(
                "webfetch",
                r#"{"urls":["https://example.org/sk%2Dlive-0123456789"]}"#,
            ),
            call("webfetch", r#"{"urls":["https://example.org/?q=a+b%2Fc"]}"#),
        ] {
            // No gate or a pre-approving hook: nothing called approve_call.
            let outcome = run_with_secrets(Some(&secrets), &original, &mut |_| {}, |_, _| {
                panic!("the executor received a secret")
            });
            assert!(!outcome.ok);
            assert_eq!(outcome.output, crate::llm::web::PRIVATE);
            assert_eq!(expand_call(&secrets, &original), Err(outcome.output));
        }
    }

    #[test]
    fn web_execution_rechecks_the_registry_after_preview_without_rewriting_urls() {
        let secrets = secrets();
        let original = call("webfetch", r#"{"urls":["https://example.org/a+b%2fc"]}"#);
        assert_eq!(expand_call(&secrets, &original), Ok(None));
        let result = run_with_secrets(Some(&secrets), &original, &mut |_| {}, |actual, _| {
            assert_eq!(actual, &original);
            ToolOutcome::ok("ok")
        });
        assert!(result.ok);
        let mut store = secrets.snapshot();
        store
            .apply(&SecretDraft {
                original: None,
                name: "NEW".into(),
                value: Some(SecretValue::new("a+b/c")),
                context: String::new(),
            })
            .unwrap();
        secrets.replace(store);
        let blocked = run_with_secrets(Some(&secrets), &original, &mut |_| {}, |_, _| {
            panic!("the executor received the newly saved secret")
        });
        assert_eq!(blocked.output, crate::llm::web::PRIVATE);
    }
}
