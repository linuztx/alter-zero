//! [`DummyAi`]'s playback: the startup pause, the streamed turn, the cancel
//! (`docs/testing/dummy-backend.md`).

use std::path::PathBuf;
use std::time::Duration;

use tokio::sync::mpsc::unbounded_channel;

use super::*;

#[test]
fn dummy_ai_reports_its_model_name() {
    // The footer under the input box names the active backend's model
    // (see docs/screen/footer.md); the dummy reports its placeholder id.
    assert_eq!(DummyAi::default().model_name(), "dummy_model_name");
}

#[test]
fn an_unpaced_demo_takes_none_of_its_pauses() {
    // A test that asserts what a demo does plays it unpaced, so its outcome
    // never waits on how loaded the machine is: a pause is not taken at all,
    // however long the demo would hold it. A paced one still is.
    use crate::stream::dummy::Pace;
    let cancel = CancelToken::new();
    let started = std::time::Instant::now();
    Pace::UNPACED.nap(Duration::from_secs(600), &cancel);
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "an unpaced pause slept"
    );
    let started = std::time::Instant::now();
    Pace::WATCHED.nap(Duration::from_millis(40), &cancel);
    assert!(started.elapsed() >= Duration::from_millis(40));
}

#[test]
fn a_zero_chunk_delay_takes_every_pause_out_of_a_demo() {
    // A headless run has nobody watching it stream, and asks for no delay
    // between chunks. The scripted thinking and the tool that "runs" kept
    // their pauses anyway, so each of those runs sat through 3.6 s of them.
    use crate::stream::dummy::Pace;
    let dummy = DummyAi::default();
    assert_eq!(dummy.pace, Pace::WATCHED);
    let quick = dummy.clone().with_chunk_delay(Duration::from_millis(1));
    assert_eq!(quick.pace, Pace::WATCHED, "a quick demo is still watched");
    let none = dummy.with_chunk_delay(Duration::ZERO);
    assert_eq!(none.pace, Pace::UNPACED);
}

#[test]
fn a_demo_without_pauses_still_waits_its_startup_delay() {
    // The startup delay is a knob of its own (`ALTER_ZERO_STARTUP_DELAY_MS`):
    // taking the demo's pauses out must not take it with them.
    let delay = Duration::from_millis(60);
    let (tx, mut rx) = unbounded_channel();
    let start = std::time::Instant::now();
    let handle = DummyAi::with_startup_delay(delay)
        .with_chunk_delay(Duration::ZERO)
        .spawn("hi".to_string(), vec![], vec![], tx, CancelToken::new());
    rx.blocking_recv().expect("a first event arrives");
    assert!(start.elapsed() >= delay, "the startup delay was dropped");
    handle.join().unwrap();
}

#[test]
fn a_pause_ends_on_time_however_long_each_sleep_really_takes() {
    // A pause is slept in short slices, so a cancel is noticed, and a machine
    // may hold each one far longer than asked: a hosted macOS runner holds a
    // 20 ms sleep for some 95 ms. Counting the sleep asked for rather than the
    // time gone by stretched every demo there to five times its length.
    use crate::stream::dummy::next_slice;
    let pause = Duration::from_millis(450);
    let play = |held: Duration| {
        let mut gone = Duration::ZERO;
        while let Some(slice) = next_slice(pause, gone) {
            assert!(
                slice <= Duration::from_millis(20),
                "a cancel waits: {slice:?}"
            );
            gone += held.max(slice);
        }
        gone
    };
    assert_eq!(play(Duration::ZERO), pause, "sleeps that end when asked");
    let held = Duration::from_millis(95);
    let gone = play(held);
    assert!(
        gone >= pause && gone < pause + held,
        "a pause overruns by its last slice at most: {gone:?}"
    );
}

#[test]
fn dummy_ai_waits_the_startup_delay_before_the_first_chunk() {
    // The dummy pauses before streaming so the status indicator (spinner,
    // ticking timer, `↑ N tokens` for the just-sent input) is visible
    // first. Use a short, deterministic delay; assert the first event only
    // arrives after it (a lower bound — the thread genuinely sleeps).
    let delay = Duration::from_millis(150);
    let (tx, mut rx) = unbounded_channel();
    let start = std::time::Instant::now();
    let handle = DummyAi::with_startup_delay(delay).spawn(
        "hi".to_string(),
        vec![],
        vec![],
        tx,
        CancelToken::new(),
    );
    let first = rx.blocking_recv().expect("a first event arrives");
    assert!(
        start.elapsed() >= delay,
        "the first chunk waits out the startup delay"
    );
    assert!(
        matches!(first, StreamEvent::Chunk(_)),
        "streaming still opens with reply text"
    );
    while rx.blocking_recv().is_some() {} // drain the rest
    handle.join().unwrap();
}

#[test]
fn a_cancel_during_the_startup_delay_streams_nothing() {
    // Esc during the pre-stream pause must reap the thread at once — the
    // interruptible nap returns early and no events are sent.
    let (tx, mut rx) = unbounded_channel();
    let cancel = CancelToken::new();
    let backend = DummyAi::with_startup_delay(Duration::from_secs(30));
    let handle = backend.spawn("hello".to_string(), vec![], vec![], tx, cancel.clone());
    cancel.cancel();
    handle.join().unwrap();
    assert!(
        rx.try_recv().is_err(),
        "a cancel during the delay streams nothing"
    );
}

#[test]
fn dummy_ai_emits_all_chunks_and_tool_calls_then_done() {
    let (tx, mut rx) = unbounded_channel();
    let prompt = "hi".to_string();
    let expected = dummy_response(&prompt);
    // Zero startup delay so this content test stays fast.
    let handle = DummyAi::with_startup_delay(Duration::ZERO).spawn(
        prompt,
        vec![],
        vec![],
        tx,
        CancelToken::new(),
    );

    let mut streamed = String::new();
    let mut saw_done = false;
    let mut tool_batches = 0;
    let mut batched_calls = 0;
    let mut tool_starts = 0;
    let mut tool_ends = 0;
    let mut tool_output_chunks = 0;
    let mut think_starts = 0;
    let mut think_chunks = 0;
    let mut think_ends = 0;
    let mut tool_call_deltas = 0;
    // `blocking_recv` waits for each delayed event (no runtime here, so it's
    // allowed); `None` means the backend dropped its sender.
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::Chunk(c) => streamed.push_str(&c),
            StreamEvent::ToolBatch(items) => {
                tool_batches += 1;
                batched_calls = items.len();
            }
            StreamEvent::ToolStart { .. } => tool_starts += 1,
            StreamEvent::ToolEnd { .. } => tool_ends += 1,
            StreamEvent::ToolOutput(_) => tool_output_chunks += 1,
            StreamEvent::ToolScreen { .. } | StreamEvent::ToolTitle(_) => {
                panic!("the default demo runs no terminal session")
            }
            StreamEvent::AgentBatch { .. } | StreamEvent::AgentGroupDone { .. } => {}
            StreamEvent::RoundCalls(_) => {}
            StreamEvent::HookNote { .. } | StreamEvent::PromptBlocked { .. } => {}
            StreamEvent::ThinkingStart => think_starts += 1,
            StreamEvent::ThinkingChunk(_) => think_chunks += 1,
            StreamEvent::ThinkingEnd => think_ends += 1,
            StreamEvent::ToolCallDelta(_) => tool_call_deltas += 1,
            // The default demo never touches the task list; the tasks demo
            // has its own suite coverage (docs/tools/task-tools.md).
            StreamEvent::TaskCall { .. } => {}
            StreamEvent::StreamDone => {
                saw_done = true;
                break;
            }
            StreamEvent::Retrying { .. } => panic!("the dummy never retries"),
            StreamEvent::Offline { .. } => panic!("the dummy never loses a connection"),
            StreamEvent::Usage(_) => panic!("the dummy never reports usage"),
            StreamEvent::CompactionStart { .. }
            | StreamEvent::CompactionWaiting { .. }
            | StreamEvent::CompactionSwap { .. }
            | StreamEvent::CompactionLanded { .. }
            | StreamEvent::CompactionUsage(_) => panic!("the default demo never compacts"),
            StreamEvent::Permission(_) => {
                panic!("no gate attached — the dummy never asks")
            }
            StreamEvent::AskUser(_) => {
                panic!("no ask gate attached — the dummy never questions")
            }
            StreamEvent::GoalRequest(_) => panic!("the demo never changes conversation goals"),
            StreamEvent::ToolBackgrounded { .. } => {
                panic!("the dummy never backgrounds a tool")
            }
            StreamEvent::ToolRejected { .. } => {
                panic!("no gate attached — nothing is ever rejected")
            }
            // The file tools' two-text resolution (`docs/tools/tools.md`) — the
            // ask tool needs a gate, but a `write`/`edit` ack does not: it
            // closes its call exactly as a `ToolEnd` does.
            StreamEvent::ToolAnswered {
                display, result, ..
            } => {
                assert!(!display.is_empty(), "the cell keeps the numbered body");
                assert!(!result.is_empty(), "the model reads the ack");
                tool_ends += 1;
            }
            StreamEvent::ToolNote(_) => {
                panic!("no gate attached — the classifier never speaks")
            }
            StreamEvent::Steered { .. } => panic!("nothing was queued into this turn"),
            StreamEvent::NoticeDelivered { .. } => {
                panic!("no registry attached — there is no board to read")
            }
            StreamEvent::Error(e) => panic!("dummy never errors, got {e:?}"),
        }
    }
    handle.join().unwrap();

    assert!(saw_done, "stream must end with StreamDone");
    assert_eq!(streamed, expected, "chunks still reconstruct the reply");
    assert!(tool_starts >= 1, "the dummy streams at least one tool call");
    assert_eq!(
        tool_starts, tool_ends,
        "every tool that starts also resolves"
    );
    assert!(
        tool_output_chunks >= 1,
        "the dummy streams live tool output (docs/tools/tool-streaming.md)"
    );
    assert_eq!(
        tool_batches, 1,
        "the dummy announces its parallel batch once"
    );
    assert!(
        batched_calls >= 2,
        "the announced batch has several parallel calls"
    );
    assert!(
        tool_call_deltas >= 1,
        "the dummy generates each tool call first (ticking the tally)"
    );
    assert_eq!(think_starts, 1, "the dummy thinks once");
    assert!(think_chunks >= 1, "reasoning deltas stream while thinking");
    assert_eq!(
        think_starts, think_ends,
        "every think that starts also ends"
    );
}

#[test]
fn dummy_ai_acknowledges_attached_images_it_was_spawned_with() {
    // The typed image channel reaches the backend: spawning with two paths
    // makes the dummy open its reply with the acknowledgement.
    let (tx, mut rx) = unbounded_channel();
    let images = vec![PathBuf::from("/tmp/a.png"), PathBuf::from("/tmp/b.png")];
    let handle = DummyAi::with_startup_delay(Duration::ZERO).spawn(
        "describe".to_string(),
        images,
        vec![],
        tx,
        CancelToken::new(),
    );
    let mut streamed = String::new();
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::Chunk(c) => streamed.push_str(&c),
            StreamEvent::StreamDone => break,
            _ => {}
        }
    }
    handle.join().unwrap();
    assert!(
        streamed.starts_with("Looking at your 2 images. "),
        "the dummy acknowledges the two images up front, got {streamed:?}"
    );
}

#[test]
fn dummy_ai_sends_nothing_when_cancelled_before_it_starts() {
    let (tx, mut rx) = unbounded_channel();
    let cancel = CancelToken::new();
    cancel.cancel();
    DummyAi::default()
        .spawn("hello".to_string(), vec![], vec![], tx, cancel)
        .join()
        .unwrap();
    // Cancelled before the first chunk → no Chunk and no StreamDone arrive.
    assert!(
        rx.try_recv().is_err(),
        "a cancelled backend streams nothing"
    );
}

#[test]
fn the_dummy_takes_a_queued_message_once_its_tool_round_resolves() {
    // The offline mirror of a real round boundary (docs/input/queue.md): a message
    // queued while the scripted turn runs is announced once the turn's tool
    // round has resolved — every call of its batch, since `run_agent` reads
    // its pending inputs only after the round's last result — and not at the
    // end of the turn, so the whole mid-turn queue is drivable with no
    // network. Taking it between two calls of one batch recorded the message
    // inside a round the model never saw it in.
    let queue = crate::steer::SteerQueue::new();
    queue.push("also check the tests");
    let (tx, mut rx) = unbounded_channel();
    let handle = DummyAi::with_startup_delay(Duration::ZERO)
        .with_steer(queue.clone())
        .spawn("hi".to_string(), vec![], vec![], tx, CancelToken::new());

    let mut steered_after = None;
    let mut batch = 0;
    let mut resolved = 0;
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::ToolBatch(calls) => batch = calls.len(),
            StreamEvent::ToolEnd { .. } | StreamEvent::ToolAnswered { .. } => resolved += 1,
            StreamEvent::Steered { text } => steered_after = Some((text, resolved)),
            _ => {}
        }
    }
    handle.join().expect("dummy thread");
    assert!(batch > 1, "the default turn runs a parallel batch");
    assert_eq!(
        steered_after,
        Some(("also check the tests".to_string(), batch)),
        "taken once the whole batch resolved — never between its calls"
    );
    assert!(
        queue.is_empty(),
        "and drained, so the turn end reclaims nothing"
    );
}

#[test]
fn the_dummy_loads_the_skill_a_message_opens_on() {
    // The skill is one of the user's own, read from its folder the way a real
    // turn reads it (docs/input/slash-skills.md).
    let dir = tempfile::tempdir().expect("tempdir");
    let dummy = DummyAi::default().with_skills(release_skill(dir.path(), "The release steps."));
    // Each message of a queued batch starts its own, and a skill loads once.
    let events = play_messages(
        &dummy,
        &["first things first", "/release the beta", "/release"],
    );
    let bodies = answers(&events);
    assert_eq!(bodies.len(), 1, "{events:?}");
    assert!(bodies[0].contains("The release steps."), "{bodies:?}");
    assert_eq!(events.last(), Some(&StreamEvent::StreamDone));
    // A mention is the scripted demo's to answer.
    let events = play_messages(&dummy, &["what does /release do"]);
    assert!(
        answers(&events)
            .iter()
            .all(|body| !body.contains("The release steps."))
    );
}

#[test]
fn the_dummy_hides_a_secret_in_the_skill_it_loads() {
    // What the loader answers is recorded in the session's file, so a stored
    // value leaves it here as it does in a real turn
    // (docs/slash-commands/secrets.md).
    use crate::secrets::{SecretDraft, SecretRegistry, SecretStore, SecretValue};
    let mut store = SecretStore::new();
    store
        .apply(&SecretDraft {
            original: None,
            name: "SHOP_KEY".into(),
            value: Some(SecretValue::new("hunter22")),
            context: String::new(),
        })
        .expect("the secret");
    let (board, _rx) = unbounded_channel();
    let dir = tempfile::tempdir().expect("tempdir");
    let dummy = DummyAi::default()
        .with_background(
            crate::background::BackgroundRegistry::new(board, std::env::temp_dir())
                .with_secrets(SecretRegistry::new(store)),
        )
        .with_skills(release_skill(dir.path(), "Sign in with hunter22."));
    let events = play_messages(&dummy, &["/release the beta"]);
    let bodies = answers(&events);
    assert!(
        bodies[0].contains("Sign in with <secret:SHOP_KEY>."),
        "{bodies:?}"
    );
    assert!(!format!("{events:?}").contains("hunter22"), "{events:?}");
}

/// The skills found under `root`, once it holds `release` with `body`.
fn release_skill(root: &std::path::Path, body: &str) -> crate::skills::SkillRegistry {
    let folder = root.join("release");
    std::fs::create_dir(&folder).expect("the skill's folder");
    std::fs::write(
        folder.join(crate::skills::SKILL_FILE_NAME),
        format!("---\ndescription: Release the shop\n---\n{body}\n"),
    )
    .expect("the skill");
    let (found, _) = crate::llm::skill::discover_skills(&[root.to_path_buf()]);
    crate::skills::SkillRegistry::new(found)
}

/// The whole of a turn `messages` open, played on `dummy` without a pause.
fn play_messages(dummy: &DummyAi, messages: &[&str]) -> Vec<StreamEvent> {
    let queue = crate::steer::SteerQueue::new();
    queue.open_with(messages.iter().map(|text| (*text).to_string()).collect());
    let (tx, mut rx) = unbounded_channel();
    dummy
        .clone()
        .unpaced()
        .with_steer(queue)
        .spawn(messages.join("\n"), vec![], vec![], tx, CancelToken::new())
        .join()
        .expect("dummy thread");
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

/// What each call of `events` answered the model with.
fn answers(events: &[StreamEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            StreamEvent::ToolAnswered { result, .. } => Some(result.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn the_dummy_reads_the_notice_board_once_its_tool_round_resolves() {
    // The offline mirror of `run_agent`'s board take (docs/tools/background.md): a
    // background note posted while the scripted turn runs is read once the
    // turn's tool round resolves and announced with its number — ahead of
    // any queued message, the real loop's order — so a notice that lands
    // mid-turn settles in the offline demo exactly where a real model would
    // have read it: after the batch, never between its calls.
    let (bg_tx, _bg_rx) = unbounded_channel();
    let board = crate::background::BackgroundRegistry::new(bg_tx, std::env::temp_dir());
    let seq = board.post_notice("[background] note".to_string(), true);
    let queue = crate::steer::SteerQueue::new();
    queue.push("also check the tests");
    let (tx, mut rx) = unbounded_channel();
    let handle = DummyAi::with_startup_delay(Duration::ZERO)
        .with_steer(queue)
        .with_background(board.clone())
        .spawn("hi".to_string(), vec![], vec![], tx, CancelToken::new());
    let mut order = Vec::new();
    let mut batch = 0;
    let mut resolved = 0;
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::ToolBatch(calls) => batch = calls.len(),
            StreamEvent::ToolEnd { .. } | StreamEvent::ToolAnswered { .. } => resolved += 1,
            StreamEvent::NoticeDelivered { seq } => order.push(format!("notice {seq} @{resolved}")),
            StreamEvent::Steered { text } => order.push(format!("steered {text} @{resolved}")),
            _ => {}
        }
    }
    handle.join().expect("dummy thread");
    assert!(batch > 1, "the default turn runs a parallel batch");
    assert_eq!(
        order,
        vec![
            format!("notice {seq} @{batch}"),
            format!("steered also check the tests @{batch}")
        ],
        "read once the whole batch resolved, the notice before the user's message"
    );
    assert!(
        board.take_pending_notices().is_empty(),
        "and taken, so the turn end owes no follow-up for it"
    );
}

#[test]
fn the_dummy_queues_a_chat_message_into_a_running_agent() {
    // The offline mirror of `LlmBackend::spawn_agent_chat` (docs/input/queue.md):
    // the registry decides, and a running agent's session takes the message
    // onto its queue for the next round boundary. Without this the agent
    // view's own queue had no offline coverage at all — the dummy declined
    // every chat.
    let (agent_tx, _agent_rx) = unbounded_channel();
    let registry = crate::agents::AgentRegistry::new(agent_tx);
    let (id, _cancel) = registry.register(crate::agents::GENERAL_PURPOSE);
    let dummy = DummyAi::with_startup_delay(Duration::ZERO).with_agents(registry.clone());
    assert_eq!(
        dummy.spawn_agent_chat(&id, "also add Elixir", false),
        crate::stream::AgentChatDelivery::Queued
    );
    assert_eq!(registry.take_pending_texts(&id), vec!["also add Elixir"]);
}

#[test]
fn the_dummy_declines_a_chat_with_no_subagents_attached() {
    let dummy = DummyAi::with_startup_delay(Duration::ZERO);
    assert_eq!(
        dummy.spawn_agent_chat("a1", "hello", false),
        crate::stream::AgentChatDelivery::Declined
    );
}

#[test]
fn the_dummys_chat_continuation_ends_as_its_settle_naming_its_run() {
    // docs/agents/agent-tools.md *One notice per answer*: a run's end reaches the
    // loop as its settle, which names the run its notice is tagged with. The
    // demo's scripted runs sent their end on the channel and settled after
    // it — an end naming no run, which the loop tagged with whichever run
    // was going when it folded it: after a restart, the next one.
    use crate::agents::{AgentEvent, AgentRegistry, GENERAL_PURPOSE};
    let (agent_tx, mut agent_rx) = unbounded_channel();
    let registry = AgentRegistry::new(agent_tx);
    let (id, _cancel) = registry.register(GENERAL_PURPOSE);
    registry.settle(
        &id,
        Ok("first".into()),
        vec![crate::llm::ChatMessage::user("p")],
        None,
    );
    let dummy = DummyAi::with_startup_delay(Duration::ZERO)
        .unpaced()
        .with_agents(registry.clone());
    assert_eq!(
        dummy.spawn_agent_chat(&id, "and the docs", false),
        crate::stream::AgentChatDelivery::Started
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let (event, observed, run) = loop {
        match agent_rx.try_recv() {
            Ok(AgentEvent::Settled {
                event,
                observed,
                run,
                ..
            }) => break (event, observed, run),
            Ok(AgentEvent::Stream {
                event: StreamEvent::StreamDone,
                ..
            }) => panic!("the continuation's end went out apart from its settle, naming no run"),
            Ok(_) => {}
            Err(_) => {
                assert!(std::time::Instant::now() < deadline, "never ended");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    };
    assert!(matches!(event, StreamEvent::StreamDone), "{event:?}");
    assert!(!observed, "nothing waited on it, so it owes a notice");
    assert_eq!(run, 1, "the continuation is the agent's second run");
}

#[test]
fn a_scripted_run_settles_with_its_end_unless_a_stop_came_first() {
    // Every demo run ends the way the live forwarder ends one: its end goes
    // out through the registry's settle, naming the run. A run a stop came
    // first to settles with no end to send — the stop settled its row.
    use super::super::dummy::agent::settle_scripted_run;
    use crate::agents::{AgentEvent, AgentRegistry, GENERAL_PURPOSE};
    let (agent_tx, mut agent_rx) = unbounded_channel();
    let registry = AgentRegistry::new(agent_tx);
    let (id, cancel) = registry.register(GENERAL_PURPOSE);
    settle_scripted_run(&registry, &id, Ok("done".into()), &cancel);
    assert!(registry.is_done(&id));
    assert!(
        matches!(
            agent_rx.try_recv(),
            Ok(AgentEvent::Settled {
                event: StreamEvent::StreamDone,
                observed: false,
                run: 0,
                ..
            })
        ),
        "the end goes out with its settle, naming the run"
    );
    let (stopped, cancel) = registry.register(GENERAL_PURPOSE);
    let _ = registry.kill(&stopped);
    settle_scripted_run(&registry, &stopped, Ok("late".into()), &cancel);
    assert!(agent_rx.try_recv().is_err(), "a stopped run sends no end");
}

#[test]
fn dummy_ai_paces_its_chunks_by_the_configured_chunk_delay() {
    // A delayed receiver can read two buffered chunks back to back. Observe
    // the sender at each pause instead, before it can send the next event.
    let delay = Duration::from_millis(60);
    let (tx, mut rx) = unbounded_channel();
    let mut pauses = Vec::new();
    let events = vec![
        StreamEvent::Chunk("first".into()),
        StreamEvent::Chunk("second".into()),
        StreamEvent::StreamDone,
    ];
    DummyAi::default().with_chunk_delay(delay).replay(
        events,
        &tx,
        &CancelToken::new(),
        |duration| {
            let Ok(StreamEvent::Chunk(text)) = rx.try_recv() else {
                panic!("expected a chunk before each pause");
            };
            assert!(rx.is_empty(), "the next event must wait for the pause");
            pauses.push((text, duration));
        },
    );
    assert_eq!(pauses, [("first".into(), delay), ("second".into(), delay)]);
    assert!(matches!(rx.try_recv(), Ok(StreamEvent::StreamDone)));
}

#[test]
fn the_follow_up_demo_works_its_agent_through_the_real_companions() {
    // docs/agents/agent-tools.md, offline: the lead launches a background agent,
    // waits on it, sends it a follow-up that resumes its conversation, waits
    // again and lists it — every companion call resolved by the REAL
    // executor (the dummy-backend rule: offline cells carry live output), and
    // both waits observed, so neither answer is noticed a second time.
    use crate::agents::{AGENT_FOLLOW_UP_MARK, AgentEvent};
    let (agent_tx, mut agent_rx) = unbounded_channel();
    let registry = crate::agents::AgentRegistry::new(agent_tx);
    let (tx, mut rx) = unbounded_channel();
    let handle = DummyAi::with_startup_delay(Duration::ZERO)
        .with_agents(registry.clone())
        .spawn(
            "send an agent a follow-up".to_string(),
            vec![],
            vec![],
            tx,
            CancelToken::new(),
        );
    let mut calls: Vec<(String, String, bool)> = Vec::new();
    let mut running = None;
    let mut launched = None;
    // What the first wait's cell streamed while the agent worked.
    let mut streamed = String::new();
    while let Some(event) = rx.blocking_recv() {
        match event {
            StreamEvent::AgentGroupDone { agents, .. } => {
                launched = agents.first().map(|done| done.output.clone());
            }
            StreamEvent::ToolStart { name, .. } => running = Some(name),
            StreamEvent::ToolScreen { settled, .. } if calls.is_empty() => {
                streamed.push_str(&settled);
            }
            StreamEvent::ToolEnd { output, ok, .. } => {
                calls.push((running.take().expect("started"), output, ok));
            }
            _ => {}
        }
    }
    handle.join().expect("dummy thread");
    let launched = launched.expect("the launch resolved");
    assert!(launched.contains("launched as a"), "{launched}");
    let names: Vec<&str> = calls.iter().map(|(name, _, _)| name.as_str()).collect();
    assert_eq!(
        names,
        ["AgentOutput", "AgentSend", "AgentOutput", "AgentList"]
    );
    assert!(calls.iter().all(|(_, _, ok)| *ok), "{calls:?}");
    assert!(calls[0].1.starts_with("Done (agent a"), "{}", calls[0].1);
    // What the agent said before its call is listed ahead of it, and the
    // first wait streamed both as they happened (docs/agents/agent-progress.md).
    let steps = "Agent: I'll read the top of the changelog first.\n\
                 Bash(head -12 CHANGELOG.md)\n";
    assert!(calls[0].1.contains(steps), "{}", calls[0].1);
    assert_eq!(streamed, steps, "the first wait streamed both lines");
    assert!(calls[1].1.contains("resumed"), "{}", calls[1].1);
    assert!(
        calls[2].1.contains(AGENT_FOLLOW_UP_MARK),
        "the second report marks where the follow-up arrived: {}",
        calls[2].1
    );
    assert!(calls[3].1.starts_with("1 agent:"), "{}", calls[3].1);
    let mut observed = 0;
    let mut resumed = false;
    let mut steered = false;
    // The agent channel carries the words ahead of the call, as a live
    // run's does: what a foreground group's row reads (`Agent: …`).
    let mut said = String::new();
    let mut said_before_call = None;
    while let Ok(event) = agent_rx.try_recv() {
        match event {
            AgentEvent::Stream {
                event: StreamEvent::Chunk(text),
                ..
            } if said_before_call.is_none() => said.push_str(&text),
            AgentEvent::Stream {
                event: StreamEvent::ToolBatch(_),
                ..
            } if said_before_call.is_none() => said_before_call = Some(said.clone()),
            AgentEvent::Settled { observed: true, .. } => observed += 1,
            AgentEvent::Settled {
                observed: false, ..
            } => {
                panic!("an answer the lead read was owed a notice anyway");
            }
            AgentEvent::Resumed { .. } => resumed = true,
            AgentEvent::Stream {
                event: StreamEvent::Steered { .. },
                ..
            } => steered = true,
            _ => {}
        }
    }
    assert_eq!(observed, 2, "both waits reported their answer");
    assert!(resumed, "the roster is told of the continuation");
    assert!(steered, "…whose first round announces the message");
    assert_eq!(
        said_before_call.as_deref(),
        Some("I'll read the top of the changelog first.")
    );
}
