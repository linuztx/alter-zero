//! The offline permission demos (`docs/tools/permissions.md`).

use std::time::Duration;

use tokio::sync::mpsc::unbounded_channel;

use super::*;

#[test]
fn a_parallel_permission_prompt_asks_for_each_command_in_turn() {
    // The offline mirror of a real batch of gated `bash` calls
    // (docs/tools/permissions.md): both commands are announced up front, each
    // asks before it starts, and the next request follows the previous
    // cell's resolution with **no scripted pause** — the back-to-back
    // prompt timing the covering machinery has to survive. Manual, the mode
    // the smoke suite drives these demos in.
    let gate = crate::permission::PermissionGate::new();
    gate.set_mode(crate::permission::PermissionMode::Manual);
    let dummy = DummyAi::with_startup_delay(Duration::ZERO).with_permissions(gate.clone());
    let (tx, mut rx) = unbounded_channel();
    let handle = dummy.spawn(
        "parallel permission demo".to_string(),
        vec![],
        vec![],
        tx,
        CancelToken::new(),
    );
    let mut order = Vec::new();
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::ToolBatch(items) => order.push(format!("batch:{}", items.len())),
            StreamEvent::Permission(req) => {
                assert_eq!(req.kind, crate::permission::PermissionKind::Bash);
                assert!(
                    req.detail.as_deref().is_some_and(|d| !d.is_empty()),
                    "each command carries its own description"
                );
                order.push(format!("ask:{}", req.target));
                gate.resolve(&req.id, crate::permission::PermissionDecision::Approve);
            }
            StreamEvent::ToolStart { args, .. } => order.push(format!("start:{args}")),
            StreamEvent::ToolEnd { ok, .. } => order.push(format!("end:{ok}")),
            StreamEvent::Chunk(_) => {}
            StreamEvent::StreamDone => {
                order.push("done".to_string());
                break;
            }
            other => panic!("unexpected event in the demo: {other:?}"),
        }
    }
    handle.join().unwrap();
    assert_eq!(
        order,
        vec![
            "batch:2",
            "ask:sudo whoami",
            "start:sudo whoami",
            "end:false",
            "ask:ping -c 4 google.com",
            "start:ping -c 4 google.com",
            "end:true",
            "done",
        ],
        "two gated calls, asked and resolved in order"
    );
}

#[test]
fn the_auto_demo_classifies_instead_of_asking_in_auto_mode() {
    // The offline mirror of auto mode (docs/tools/permissions.md): with the
    // gate in `Auto`, the read-only listing takes the fast path — no
    // classifier, no note — the heuristic classifier stands in for the user
    // on the test run, which runs with the ToolNote riding it, the delete
    // rejects with the classifier texts, and NO Permission event is ever
    // raised.
    let gate = crate::permission::PermissionGate::new();
    gate.set_mode(crate::permission::PermissionMode::Auto);
    let dummy = DummyAi::with_startup_delay(Duration::ZERO).with_permissions(gate.clone());
    let (tx, mut rx) = unbounded_channel();
    let handle = dummy.spawn(
        "auto permission demo".to_string(),
        vec![],
        vec![],
        tx,
        CancelToken::new(),
    );
    let mut order = Vec::new();
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::ToolBatch(items) => order.push(format!("batch:{}", items.len())),
            StreamEvent::ToolStart { args, .. } => order.push(format!("start:{args}")),
            StreamEvent::ToolNote(note) => order.push(format!("note:{note}")),
            StreamEvent::ToolEnd { ok, .. } => order.push(format!("end:{ok}")),
            StreamEvent::ToolRejected {
                display, result, ..
            } => {
                assert!(
                    display.starts_with("Denied by auto mode classifier"),
                    "got {display}"
                );
                assert!(
                    result.contains("was not executed"),
                    "the model reads the denial: {result}"
                );
                order.push("rejected".to_string());
            }
            StreamEvent::Permission(req) => {
                panic!("auto mode must never raise a prompt: {req:?}")
            }
            StreamEvent::Chunk(_) => {}
            StreamEvent::StreamDone => {
                order.push("done".to_string());
                break;
            }
            other => panic!("unexpected event in the demo: {other:?}"),
        }
    }
    handle.join().unwrap();
    assert_eq!(
        order,
        vec![
            "batch:3",
            "start:ls -la",
            "end:true",
            "start:pytest -q",
            "note:Allowed by auto mode classifier",
            "end:true",
            "start:rm -rf /tmp/scratch",
            "rejected",
            "done",
        ],
        "the fast path and the classifier decided every call without the user"
    );
}

#[test]
fn the_auto_demo_still_asks_outside_auto_mode() {
    // The same prompt under `Manual` goes to the user — so smoke can
    // start the demo, flip Shift+Tab, and watch the difference.
    let gate = crate::permission::PermissionGate::new();
    gate.set_mode(crate::permission::PermissionMode::Manual);
    let dummy = DummyAi::with_startup_delay(Duration::ZERO).with_permissions(gate.clone());
    let (tx, mut rx) = unbounded_channel();
    let handle = dummy.spawn(
        "auto permission demo".to_string(),
        vec![],
        vec![],
        tx,
        CancelToken::new(),
    );
    let mut asked = 0;
    let mut notes = 0;
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::Permission(req) => {
                asked += 1;
                gate.resolve(&req.id, crate::permission::PermissionDecision::Approve);
            }
            StreamEvent::ToolNote(_) => notes += 1,
            StreamEvent::StreamDone => break,
            _ => {}
        }
    }
    handle.join().unwrap();
    assert_eq!(
        asked, 3,
        "every command prompts in manual mode, the read-only one too"
    );
    assert_eq!(notes, 0, "no classifier note when the user approved");
}

#[test]
fn the_auto_demo_runs_everything_silently_in_master_mode() {
    let gate = crate::permission::PermissionGate::new();
    gate.set_mode(crate::permission::PermissionMode::Master);
    let dummy = DummyAi::with_startup_delay(Duration::ZERO).with_permissions(gate.clone());
    let (tx, mut rx) = unbounded_channel();
    let handle = dummy.spawn(
        "auto permission demo".to_string(),
        vec![],
        vec![],
        tx,
        CancelToken::new(),
    );
    let mut ends = 0;
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::Permission(req) => panic!("master mode never asks: {req:?}"),
            StreamEvent::ToolRejected { display, .. } => {
                panic!("master mode never rejects: {display}")
            }
            StreamEvent::ToolNote(note) => panic!("…and never notes: {note}"),
            StreamEvent::ToolEnd { .. } => ends += 1,
            StreamEvent::StreamDone => break,
            _ => {}
        }
    }
    handle.join().unwrap();
    assert_eq!(ends, 3, "every call ran unasked");
}

#[test]
fn a_staggered_permission_demo_asks_a_tall_write_then_a_tiny_one() {
    // The offline mirror of the reported gap-under-the-prompt shape
    // (docs/tools/permissions.md): a batch of two gated `write`s whose prompts
    // differ wildly in height — the first's body is long enough to cap on
    // any sane terminal (the prompt fills it), the second's is a single
    // line — with **no scripted pause** between the first cell's
    // resolution and the second request, so the loop sees the pinned
    // modal region shrink hard inside one frame gap (the smoke suite's
    // staggered-prompt phase drives this end to end). Manual, so the writes
    // ask — auto, the default, would run them.
    let gate = crate::permission::PermissionGate::new();
    gate.set_mode(crate::permission::PermissionMode::Manual);
    let dummy = DummyAi::with_startup_delay(Duration::ZERO).with_permissions(gate.clone());
    let (tx, mut rx) = unbounded_channel();
    let handle = dummy.spawn(
        "staggered permission demo".to_string(),
        vec![],
        vec![],
        tx,
        CancelToken::new(),
    );
    let mut order = Vec::new();
    let mut body_lines = Vec::new();
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::ToolBatch(items) => order.push(format!("batch:{}", items.len())),
            StreamEvent::Permission(req) => {
                assert_eq!(req.kind, crate::permission::PermissionKind::Write);
                body_lines.push(req.body.lines().count());
                order.push(format!("ask:{}", req.target));
                gate.resolve(&req.id, crate::permission::PermissionDecision::Approve);
            }
            StreamEvent::ToolStart { args, .. } => order.push(format!("start:{args}")),
            // An approved `write` resolves with the two-text split the live
            // executor sends: the numbered body stays on the cell, the model
            // reads the one-line ack (`docs/tools/tools.md`).
            StreamEvent::ToolAnswered {
                display, result, ..
            } => {
                assert!(display.starts_with("Wrote "), "the cell keeps the body");
                assert!(
                    result.starts_with("File created successfully at: "),
                    "the model reads the ack: {result}"
                );
                order.push("end:true".to_string());
            }
            StreamEvent::Chunk(_) => {}
            StreamEvent::StreamDone => {
                order.push("done".to_string());
                break;
            }
            other => panic!("unexpected event in the demo: {other:?}"),
        }
    }
    handle.join().unwrap();
    assert_eq!(
        order,
        vec![
            "batch:2",
            "ask:big_module.py",
            "start:big_module.py",
            "end:true",
            "ask:tiny_note.py",
            "start:tiny_note.py",
            "end:true",
            "done",
        ],
        "two gated writes, asked and resolved in order"
    );
    assert!(
        body_lines[0] >= 50,
        "the first prompt's body caps any sane terminal, got {} lines",
        body_lines[0]
    );
    assert_eq!(body_lines[1], 1, "the second prompt is a single line");
}

#[test]
fn the_ask_demo_raises_the_questions_and_resolves_with_the_answers() {
    // The offline `AskUserQuestion` round trip (`docs/tools/ask.md`): the intro
    // streams, the call is announced, the AskUser request raises the modal,
    // and the submitted answers resolve the cell green via ToolAnswered —
    // the display and the model-facing JSON both built by the real mapping.
    let gate = crate::ask::AskGate::new();
    let dummy = DummyAi::with_startup_delay(Duration::ZERO).with_ask(gate.clone());
    let (tx, mut rx) = unbounded_channel();
    let handle = dummy.spawn(
        "ask me some questions".to_string(),
        vec![],
        vec![],
        tx,
        CancelToken::new(),
    );
    let mut saw_batch = false;
    let mut answered: Option<(String, String)> = None;
    let mut closing = String::new();
    let mut asked = false;
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::ToolBatch(items) => {
                saw_batch = true;
                assert_eq!(items.len(), 1);
                assert_eq!(items[0].name, "AskUserQuestion");
                assert!(
                    items[0].args.contains("coffee"),
                    "the header summarizes the first question: {}",
                    items[0].args
                );
            }
            StreamEvent::AskUser(request) => {
                asked = true;
                assert_eq!(request.questions.len(), 3, "the demo's three questions");
                assert!(request.questions[1].multi_select);
                assert!(request.questions[2].has_previews());
                gate.resolve(
                    &request.id,
                    crate::ask::AskDecision::Submitted(vec![crate::ask::AskAnswer {
                        question: request.questions[0].question.clone(),
                        labels: vec!["Black".to_string()],
                        notes: None,
                        preview: None,
                    }]),
                );
            }
            StreamEvent::ToolStart { name, .. } => assert_eq!(name, "AskUserQuestion"),
            StreamEvent::ToolAnswered {
                display, result, ..
            } => {
                answered = Some((display, result));
            }
            StreamEvent::Chunk(c) => {
                if answered.is_some() {
                    closing.push_str(&c);
                }
            }
            StreamEvent::StreamDone => break,
            other => panic!("unexpected event in the ask demo: {other:?}"),
        }
    }
    handle.join().unwrap();
    assert!(saw_batch && asked, "the call was announced and asked");
    let (display, result) = answered.expect("the submission resolved the cell");
    assert!(
        display.starts_with(crate::ask::ANSWERED_HEADLINE),
        "got {display}"
    );
    assert!(display.contains("→ Black"), "got {display}");
    let value: serde_json::Value = serde_json::from_str(&result).unwrap();
    assert_eq!(
        value["answers"]["What's your favorite way to drink coffee?"],
        "Black"
    );
    assert!(
        closing
            .trim_end()
            .ends_with(crate::stream::dummy::script::HANDOFF),
        "the demo closes on the hand-off: {closing}"
    );
}

#[test]
fn declining_the_ask_demo_resolves_red_and_still_closes_the_turn() {
    let gate = crate::ask::AskGate::new();
    let dummy = DummyAi::with_startup_delay(Duration::ZERO).with_ask(gate.clone());
    let (tx, mut rx) = unbounded_channel();
    let handle = dummy.spawn(
        "ask me a question".to_string(),
        vec![],
        vec![],
        tx,
        CancelToken::new(),
    );
    let mut rejected = None;
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::AskUser(request) => {
                gate.resolve(&request.id, crate::ask::AskDecision::Declined);
            }
            StreamEvent::ToolRejected {
                display, result, ..
            } => rejected = Some((display, result)),
            StreamEvent::StreamDone => break,
            _ => {}
        }
    }
    handle.join().unwrap();
    let (display, result) = rejected.expect("a decline resolves the cell red");
    assert!(
        display.starts_with(crate::ask::DECLINED_HEADLINE),
        "got {display}"
    );
    assert!(
        result.contains("STOP"),
        "the model reads stop-and-wait: {result}"
    );
}

#[test]
fn a_timed_out_ask_demo_carries_on_without_the_user() {
    // Nobody answered before the idle clock ran out (docs/tools/ask.md): the cell
    // resolves red with the timeout headline, the model reads keep-working,
    // and the demo's closing says it carried on rather than stopping.
    let gate = crate::ask::AskGate::new();
    let dummy = DummyAi::with_startup_delay(Duration::ZERO).with_ask(gate.clone());
    let (tx, mut rx) = unbounded_channel();
    let handle = dummy.spawn(
        "ask me a question".to_string(),
        vec![],
        vec![],
        tx,
        CancelToken::new(),
    );
    let mut rejected = None;
    let mut closing = String::new();
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::AskUser(request) => gate.resolve(
                &request.id,
                crate::ask::AskDecision::TimedOut {
                    answers: Vec::new(),
                    after: Duration::from_secs(600),
                },
            ),
            StreamEvent::ToolRejected {
                display, result, ..
            } => rejected = Some((display, result)),
            StreamEvent::Chunk(c) if rejected.is_some() => closing.push_str(&c),
            StreamEvent::StreamDone => break,
            _ => {}
        }
    }
    handle.join().unwrap();
    let (display, result) = rejected.expect("a timeout resolves the cell red");
    assert!(
        display.starts_with(crate::ask::TIMED_OUT_HEADLINE),
        "got {display}"
    );
    assert!(result.contains("Continue working with"), "got {result}");
    assert!(
        closing.contains("carrying on without you"),
        "the demo says it went on alone: {closing}"
    );
    assert!(
        !closing.contains("safest"),
        "the demo narrates what the model was told, nothing more: {closing}"
    );
    assert!(
        closing
            .trim_end()
            .ends_with(crate::stream::dummy::script::HANDOFF),
        "the demo closes on the hand-off: {closing}"
    );
}

/// A headless run's gate (docs/cli/headless.md): manual, and nobody to answer.
fn unattended_gate() -> crate::permission::PermissionGate {
    let gate = crate::permission::PermissionGate::new();
    gate.set_mode(crate::permission::PermissionMode::Manual);
    gate.set_unattended();
    gate
}

/// A token that cancels itself after `after` — so a demo that waits on a
/// gate nobody answers fails the test instead of hanging it.
fn watchdog(after: Duration) -> CancelToken {
    let cancel = CancelToken::new();
    let fire = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(after);
        fire.cancel();
    });
    cancel
}

#[test]
fn an_unattended_gate_refuses_the_demos_calls_without_asking() {
    // Nobody can answer a headless run's prompt, so the demo's gated calls
    // are refused the way the real approve seam refuses them: no request
    // raised, each refusal kept for the run's `permission_denials`.
    let gate = unattended_gate();
    let dummy = DummyAi::with_startup_delay(Duration::ZERO)
        .unpaced()
        .with_permissions(gate.clone());
    let (tx, mut rx) = unbounded_channel();
    let handle = dummy.spawn(
        "parallel permission demo".to_string(),
        vec![],
        vec![],
        tx,
        watchdog(Duration::from_secs(10)),
    );
    let mut rejected = Vec::new();
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::Permission(request) => panic!("a request was raised: {request:?}"),
            StreamEvent::ToolRejected { display, .. } => rejected.push(display),
            StreamEvent::StreamDone => break,
            _ => {}
        }
    }
    handle.join().unwrap();
    assert_eq!(
        rejected,
        vec![crate::permission::UNATTENDED_DISPLAY.to_string(); 2]
    );
    let refused: Vec<(String, String)> = gate
        .take_unattended_refusals()
        .into_iter()
        .map(|refusal| (refusal.tool_name, refusal.request.target))
        .collect();
    assert_eq!(
        refused,
        vec![
            ("bash".to_string(), "sudo whoami".to_string()),
            ("bash".to_string(), "ping -c 4 google.com".to_string()),
        ]
    );
}

#[test]
fn an_unattended_gate_refuses_the_demo_subagents_call_too() {
    // The subagent's request goes out on the agent channel, where a headless
    // run's loop has no prompt to show: the gate refuses it before it is sent.
    use crate::agents::{AgentEvent, AgentRegistry};
    let gate = unattended_gate();
    let (agent_tx, mut agent_rx) = unbounded_channel();
    let registry = AgentRegistry::new(agent_tx);
    let dummy = DummyAi::with_startup_delay(Duration::ZERO)
        .unpaced()
        .with_permissions(gate.clone())
        .with_agents(registry);
    let (tx, mut rx) = unbounded_channel();
    // Played at a person's pace, the demo — its narration, the agent's
    // 3.5 s pre-roll, the rest of the narration once the agent is done —
    // takes some twelve seconds, and a loaded macOS runner stretched that
    // past a 60 s watchdog. Its pauses say nothing about the refusals, so
    // the test plays it unpaced: this watchdog is a bound only an unpaced
    // run can meet, and a pause that creeps back into the path breaks it.
    let handle = dummy.spawn(
        "launch a subagent that needs permission".to_string(),
        vec![],
        vec![],
        tx,
        watchdog(Duration::from_secs(10)),
    );
    let mut done = false;
    while let Some(event) = rx.blocking_recv() {
        if matches!(event, StreamEvent::StreamDone) {
            done = true;
            break;
        }
    }
    handle.join().unwrap();
    assert!(done, "the demo ran to its end, not to the watchdog");
    while let Ok(event) = agent_rx.try_recv() {
        if let AgentEvent::Stream {
            event: StreamEvent::Permission(request),
            ..
        } = event
        {
            panic!("the subagent raised a request: {request:?}");
        }
    }
    // Both of the agent's gated commands, each named as its own.
    let refused: Vec<(String, String, Option<String>)> = gate
        .take_unattended_refusals()
        .into_iter()
        .map(|refusal| {
            (
                refusal.tool_name,
                refusal.request.target,
                refusal.request.agent,
            )
        })
        .collect();
    let agent = Some("general-purpose".to_string());
    assert_eq!(
        refused,
        vec![
            ("bash".to_string(), "ls -la".to_string(), agent.clone()),
            ("bash".to_string(), "pwd".to_string(), agent),
        ]
    );
}
