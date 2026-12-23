//! The scenario registry: how a prompt picks the demo the dummy plays
//! (`docs/testing/dummy-backend.md`).

use super::super::dummy::scenario::{Cue, Play, SCENARIOS, select};
use super::super::dummy::script::HANDOFF;
use super::*;
use crate::llm::tools::{ToolCallRequest, ToolOutcome};

/// A prompt that must select each [`SCENARIOS`] entry, in the same order.
///
/// This is the registry's coupling to its tests: adding a scenario without an
/// example fails [`every_scenario_is_reachable_by_its_example`] on the length
/// check, and an example that lands on an *earlier* entry — the shadowing a
/// hand-written `if`/`else` chain used to hide — fails it on the name.
const EXAMPLES: &[&str] = &[
    "/dataviz chart the visits",
    "launch a subagent that needs permission",
    "ask me some questions",
    "auto permission demo",
    "parallel permission demo",
    "staggered permission demo",
    "permission demo",
    crate::context::SUMMARIZATION_PROMPT,
    "hook demo: block my prompt",
    "show me the hooks demo",
    "send an agent a follow-up",
    "launch a subagent that streams a table",
    "show me a table",
    "stream some markdown to me",
    "call agents for weather",
    "run three pings in parallel",
    "draft a game in your scratchpad",
    "show me a diff",
    "demo the todo tool and finish every task",
    "demo the todo tool i want to see how it works",
    "load a skill for me",
    "show me tool search",
    "refresh the package databases with pacman",
    "run some shell commands",
    "run an interactive installer",
    "explore the project for me",
    "hello there",
];

/// The cue `prompt` makes in a session that has a `dataviz` skill: a message
/// that opens with its `/name` starts it (`docs/input/slash-skills.md`).
fn cue(prompt: &str, images: usize) -> Cue {
    let started = (crate::skills::opening_skill_name(prompt) == Some("dataviz")).then(|| {
        (
            skill_call("dataviz"),
            ToolOutcome::ok(crate::skills::SKILL_LOADED_DISPLAY).with_context("The dataviz steps."),
        )
    });
    Cue::new(prompt, images).with_skills(started.into_iter().collect())
}

/// The app's call for the skill `name`.
fn skill_call(name: &str) -> ToolCallRequest {
    ToolCallRequest {
        id: "app000001".to_string(),
        name: crate::skills::SKILL_TOOL_NAME.to_string(),
        arguments: serde_json::json!({ "name": name }).to_string(),
    }
}

/// Select for `prompt` as the dummy would with everything attached (the
/// permission gate, the ask gate, the subagent registry and the skills — the
/// app's default posture).
fn gated(prompt: &str) -> &'static str {
    select(&cue(prompt, 0), true, true, true).name
}

/// Select for `prompt` as the dummy would with nothing attached — the
/// `turn_events` path, where the gated, asked and agent demos are
/// unreachable.
fn ungated(prompt: &str) -> &'static str {
    select(&Cue::new(prompt, 0), false, false, false).name
}

#[test]
fn every_scenario_is_reachable_by_its_example() {
    // The registry is ordered, so an entry can be shadowed by an earlier one
    // whose cue is a superset — "staggered permission demo" also mentions
    // "permission". Each entry's example must select *it*, which is what
    // makes adding one safe: a shadowed scenario fails here instead of
    // silently never playing again.
    assert_eq!(
        EXAMPLES.len(),
        SCENARIOS.len(),
        "every scenario needs an example prompt that selects it"
    );
    for (example, scenario) in EXAMPLES.iter().zip(SCENARIOS) {
        assert_eq!(
            gated(example),
            scenario.name,
            "{}'s example prompt selects a different scenario",
            scenario.name,
        );
    }
}

#[test]
fn scenario_names_are_unique() {
    // The name is the registry's key — in the docs, in these tests, and in
    // the smoke suite's prompts. A duplicate makes the reachability test
    // above pass while the wrong entry plays.
    let mut names: Vec<&str> = SCENARIOS.iter().map(|s| s.name).collect();
    names.sort_unstable();
    let count = names.len();
    names.dedup();
    assert_eq!(count, names.len(), "duplicate scenario name: {names:?}");
}

#[test]
fn selection_always_resolves_to_a_scenario() {
    // `select` is total: the last entry matches anything, so no prompt can
    // fall off the end of the registry. (The empty prompt is the extreme.)
    for prompt in ["", "hello there", "!@#$", "tell me about compaction"] {
        assert!(
            SCENARIOS.iter().any(|s| s.name == ungated(prompt)),
            "{prompt:?} resolved outside the registry"
        );
    }
}

#[test]
fn the_last_scenario_really_catches_everything() {
    // `select` ends in `unwrap_or(last)`, and `turn_events` documents its
    // gated arm as unreachable. Both rest on two properties of the last
    // entry that nothing at the call site can see: it matches **any** cue,
    // and it is a `Script`, so a gate-free session can always play it.
    //
    // The fallback actively hides the first one — narrow that entry's cue and
    // `select` keeps returning it, now for prompts it just rejected, with
    // every other test still green. So assert both here, where breaking
    // either names the reason.
    let last = SCENARIOS.last().expect("the registry is never empty");
    for prompt in [
        "",
        "hello there",
        "!@#$",
        crate::context::SUMMARIZATION_PROMPT,
    ] {
        assert!(
            (last.selects)(&Cue::new(prompt, 0)),
            "the catch-all rejected {prompt:?} — `select`'s fallback would \
             return it anyway, silently answering a cue it does not match"
        );
    }
    assert!(
        matches!(last.play, Play::Script(_)),
        "the catch-all must be playable with no gate attached"
    );
}

#[test]
fn a_gated_scenario_is_only_selected_when_a_gate_is_attached() {
    // The permission demos block on the gate, so they are unreachable
    // without one: the same prompt then falls through to a scripted turn.
    // This is what keeps `turn_events` — which has no gate — able to answer
    // *any* prompt (docs/tools/permissions.md).
    for prompt in [
        "auto permission demo",
        "parallel permission demo",
        "staggered permission demo",
        "permission demo",
    ] {
        assert!(
            matches!(
                select(&Cue::new(prompt, 0), true, true, true).play,
                Play::Gated(_)
            ),
            "{prompt:?} should reach a gated demo when a gate is attached"
        );
        assert!(
            matches!(
                select(&Cue::new(prompt, 0), false, false, false).play,
                Play::Script(_)
            ),
            "{prompt:?} must fall through to a script with no gate attached"
        );
    }
}

#[test]
fn the_agent_demo_is_only_selected_when_the_registry_is_attached() {
    // The subagent demo streams its agent's round on the registry's channel
    // (`docs/agents/agent-view-streaming.md`) — without one there is nowhere to send
    // it, so selection skips it and the prompt falls through to a script,
    // exactly like the gated demos. Its cue also mentions "table", so the
    // fall-through lands on the table demo it deliberately outranks.
    let prompt = "launch a subagent that streams a table";
    assert!(
        matches!(
            select(&Cue::new(prompt, 0), false, false, true).play,
            Play::Agent(_)
        ),
        "{prompt:?} should reach the agent demo when the registry is attached"
    );
    assert_eq!(
        select(&Cue::new(prompt, 0), true, true, false).name,
        "table",
        "with no registry it falls through to the next matching script"
    );
}

#[test]
fn the_ask_demo_is_only_selected_when_an_ask_gate_is_attached() {
    // The ask demo blocks on the ask gate (`docs/tools/ask.md`) — without one it
    // would park forever, so selection skips it and the prompt falls through
    // to a scripted turn, exactly like the permission demos above.
    let prompt = "ask me some questions";
    assert!(
        matches!(
            select(&Cue::new(prompt, 0), false, true, false).play,
            Play::Asked(_)
        ),
        "{prompt:?} should reach the ask demo when the ask gate is attached \
         (the permission gate is irrelevant to it)"
    );
    assert!(
        matches!(
            select(&Cue::new(prompt, 0), true, false, false).play,
            Play::Script(_)
        ),
        "{prompt:?} must fall through to a script with no ask gate attached"
    );
}

#[test]
fn the_cue_matches_words_case_insensitively_but_markers_exactly() {
    // Word cues ("table", "agents") are matched against the lowercased
    // prompt, so the user can type however they like; the `/compact`
    // request is recognized by an exact leading marker, because it is
    // generated text and a fuzzy match there would hijack a real question
    // about the same subject.
    let cue = Cue::new("Show Me A TABLE", 0);
    assert!(cue.mentions("table"));
    assert!(!cue.starts_with("Show me"), "the marker match is exact");
    assert!(cue.starts_with("Show Me"));
    assert_eq!(gated("SHOW ME A TABLE"), "table");
}

#[test]
fn every_user_facing_script_acknowledges_attached_images() {
    // The dummy has no vision, so a turn carrying Ctrl+V images opens by
    // acknowledging them — visible proof the typed image channel reached
    // the backend (docs/input/image-paste.md). Every scripted scenario the user
    // can talk to must do it; the one exception is the `/compact`
    // summarization request, which the loop builds itself and never
    // attaches images to. A new scenario that forgets fails here.
    let mut checked = 0;
    for (example, scenario) in EXAMPLES.iter().zip(SCENARIOS) {
        let Play::Script(script) = scenario.play else {
            continue; // a gated demo streams live; it has no script to inspect
        };
        if scenario.name == "compact" || scenario.name == "prompt-block" {
            continue; // prompt-block streams nothing: the loop's notice IS the demo
        }
        let events = script(&cue(example, 2));
        assert!(
            chunk_text(&events).starts_with("Looking at your 2 images. "),
            "{} does not acknowledge attached images",
            scenario.name,
        );
        checked += 1;
    }
    assert!(checked >= 3, "the walk found the scripted scenarios");
}

#[test]
fn every_user_facing_script_hands_the_user_off_to_a_real_model() {
    // A session on the dummy has no model behind it, and the two commands
    // that fix that are `/login` and `/model`. Whichever demo the user
    // stumbles into must say so — otherwise the offline first run is a dead
    // end that never explains itself (`docs/testing/dummy-backend.md`). The
    // `/compact` request is exempt for the same reason as the image
    // acknowledgement: the loop builds it, and its summary is never rendered.
    for (example, scenario) in EXAMPLES.iter().zip(SCENARIOS) {
        let Play::Script(script) = scenario.play else {
            continue; // a gated demo streams live; it has no script to inspect
        };
        if scenario.name == "compact" || scenario.name == "prompt-block" {
            continue; // prompt-block streams nothing: the loop's notice IS the demo
        }
        let text = chunk_text(&script(&cue(example, 0)));
        assert!(
            text.trim_end().ends_with(HANDOFF),
            "{} doesn't close on the /login → /model hand-off: {text}",
            scenario.name,
        );
    }
}

#[test]
fn the_download_demo_keeps_its_finished_bars_below_the_moving_ones() {
    // docs/tools/tool-streaming.md *The window follows what is still moving*: the
    // shape the running window exists for — pacman's small databases finish
    // early and sit below the bars still downloading — every frame replacing
    // the last, and the report the real formatter's frame over the final
    // screen (the dummy-backend rule, docs/testing/dummy-backend.md).
    let scenario = SCENARIOS
        .iter()
        .find(|s| s.name == "download")
        .expect("the download demo is registered");
    let Play::Script(script) = scenario.play else {
        panic!("the download demo is a script");
    };
    let events = script(&Cue::new("refresh the package databases with pacman", 0));
    let frames: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::ToolScreen { settled, live } => {
                assert!(settled.is_empty(), "everything stays in reach: {settled:?}");
                Some(live.as_str())
            }
            _ => None,
        })
        .collect();
    assert!(
        frames.len() >= 12,
        "the bars move long enough to outlast the active span: {} frames",
        frames.len()
    );
    assert!(
        frames
            .iter()
            .all(|f| f.matches(" core ").count() == 1 && f.lines().count() == 5),
        "one row per bar under the heading, every frame: {frames:?}"
    );
    let shaped = frames
        .iter()
        .filter(|f| {
            let rows: Vec<&str> = f.lines().collect();
            rows[3].ends_with("100%") && rows[4].ends_with("100%") && !rows[1].ends_with("100%")
        })
        .count();
    assert!(
        shaped >= 8,
        "the finished small bars sit below the moving ones for most of the demo: \
         {shaped} of {} frames",
        frames.len()
    );
    let last = frames.last().expect("frames");
    assert!(
        last.lines().skip(1).all(|row| row.ends_with("100%")),
        "every bar finishes: {last}"
    );
    let (output, ok) = events
        .iter()
        .find_map(|e| match e {
            StreamEvent::ToolEnd { output, ok, .. } => Some((output.as_str(), *ok)),
            _ => None,
        })
        .expect("the call resolves");
    assert!(ok);
    assert!(
        output.starts_with("Exit code: 0\n") && output.contains(last),
        "the report is the real formatter's frame over the final screen: {output}"
    );
}

#[test]
fn the_interactive_demo_answers_prompts_through_a_session() {
    // docs/tools/bash-tools.md: a `bash` launch that stops at a prompt, the
    // answers typed one per round with `bashsend`, and an exit the last
    // answer causes — each
    // result the real report formatter's, so the offline cells are the live
    // ones (the dummy-backend rule, docs/testing/dummy-backend.md).
    use crate::pty::report::{Status, View, Waiting, report};
    let scenario = SCENARIOS
        .iter()
        .find(|s| s.name == "interactive")
        .expect("the interactive demo is registered");
    let Play::Script(script) = scenario.play else {
        panic!("the interactive demo is a script");
    };
    let events = script(&Cue::new("run an interactive installer", 0));
    let starts: Vec<(&str, &str)> = events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::ToolStart {
                name, arguments, ..
            } => Some((name.as_str(), arguments.as_deref().unwrap_or_default())),
            _ => None,
        })
        .collect();
    assert_eq!(starts.len(), 3, "a launch and two answers: {starts:?}");
    assert_eq!(starts[0].0, "Bash");
    assert!(
        !starts[0].1.contains("tty"),
        "every command has a terminal: {}",
        starts[0].1
    );
    assert!(starts[1..].iter().all(|(name, _)| *name == "BashSend"));
    assert!(
        starts[1..].iter().all(|(_, args)| args.contains("<Enter>")),
        "answers press Enter by name, the way the schema teaches: {starts:?}"
    );
    // Each answer's header names the command it goes to, as the real
    // executor refines it once it knows the session.
    let titles: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::ToolTitle(title) => Some(title.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        titles,
        vec!["./configure.sh ← demo⏎", "./configure.sh ← y⏎"],
        "{events:?}"
    );
    // One call a round, each announced — the model reads before it answers.
    let batches = events
        .iter()
        .filter(|e| matches!(e, StreamEvent::ToolBatch(calls) if calls.len() == 1))
        .count();
    assert_eq!(batches, 3);
    let ends: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::ToolEnd { output, ok, .. } => {
                assert!(ok, "every step succeeds: {output}");
                Some(output.as_str())
            }
            _ => None,
        })
        .collect();
    let lines = |text: &str| View::Lines {
        text: text.to_string(),
        omitted: 0,
        at: String::new(),
    };
    let waiting = Status::Running {
        waiting: Waiting::Input,
    };
    assert_eq!(
        ends[0],
        report("b7x2k9m1q", waiting, &lines("Project name:"))
    );
    assert_eq!(
        ends[1],
        report(
            "b7x2k9m1q",
            waiting,
            &lines("Project name: demo\nInstall into ./demo? [Y/n]")
        )
    );
    assert!(ends[2].starts_with("Exit code: 0\n"), "{}", ends[2]);
    // The last answer's install bar streams as the live cell's screen: one
    // row replaced frame by frame, never a frame per row
    // (docs/tools/interactive-shell.md).
    let third = events
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e, StreamEvent::ToolStart { .. }))
        .nth(2)
        .map(|(i, _)| i)
        .expect("a third call");
    let frames: Vec<&str> = events[third..]
        .iter()
        .take_while(|e| !matches!(e, StreamEvent::ToolEnd { .. }))
        .filter_map(|e| match e {
            StreamEvent::ToolScreen { settled, live } => {
                assert!(settled.is_empty(), "everything stays in reach: {settled:?}");
                Some(live.as_str())
            }
            _ => None,
        })
        .collect();
    assert!(frames.len() >= 3, "the bar moves: {frames:?}");
    assert!(
        frames
            .iter()
            .all(|live| live.matches("Installing").count() == 1),
        "one bar row per frame: {frames:?}"
    );
    let last = frames.last().expect("frames");
    assert!(
        ends[2].contains(last),
        "the last frame is what the report says: {last:?} in {}",
        ends[2]
    );
}

#[test]
fn the_scratchpad_demo_writes_then_edits_a_file_in_the_sessions_scratchpad() {
    // docs/tools/tool-groups.md *Scratchpad edits*: a `write` generated the way a
    // live model generates one — its arguments in token-sized pieces, so it
    // streams into the group's line — then a one-line `edit`, both into the
    // session's own scratchpad and resolving with the executor's reports.
    let scenario = SCENARIOS
        .iter()
        .find(|s| s.name == "scratchpad")
        .expect("the scratchpad demo is registered");
    let Play::Script(script) = scenario.play else {
        panic!("the scratchpad demo is a script");
    };
    let dir = std::path::PathBuf::from(if cfg!(windows) {
        r"C:\tmp\alter-zero-7\s9\scratchpad"
    } else {
        "/tmp/alter-zero-7/s9/scratchpad"
    });
    let events =
        script(&Cue::new("draft a game in your scratchpad", 0).with_scratchpad(Some(dir.clone())));
    let file = dir.join("guess_the_number.py").display().to_string();
    let starts: Vec<(&str, &str)> = events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::ToolStart { name, args, .. } => Some((name.as_str(), args.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(
        starts,
        vec![("Write", file.as_str()), ("Edit", file.as_str())]
    );
    // The write streams: many argument pieces under one slot before its batch.
    let write_pieces = events
        .iter()
        .take_while(|e| !matches!(e, StreamEvent::ToolBatch(_)))
        .filter(|e| matches!(e, StreamEvent::ToolCallDelta(piece) if piece.name.is_empty()))
        .count();
    assert!(write_pieces > 10, "only {write_pieces} pieces");
    // Both resolve with the executor's reports — a new file, then a one-line
    // change.
    let reports: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::ToolAnswered { display, .. } => display.lines().next(),
            _ => None,
        })
        .collect();
    assert_eq!(reports.len(), 2, "{reports:?}");
    assert!(reports[0].starts_with("Wrote 25 lines to "), "{reports:?}");
    assert!(reports[1].ends_with("(+1 -1)"), "{reports:?}");
    // Without a scratchpad the demo still writes into one by its layout.
    let events = script(&Cue::new("draft a game in your scratchpad", 0));
    let path = events
        .iter()
        .find_map(|e| match e {
            StreamEvent::ToolStart { args, .. } => Some(args.clone()),
            _ => None,
        })
        .expect("a call");
    assert!(
        crate::scratchpad::is_session_scratchpad(std::path::Path::new(&path)),
        "{path}"
    );
}

#[test]
fn the_explore_demo_reads_its_way_in_and_then_runs_one_command() {
    // docs/tools/tool-groups.md: the offline demo of the collapsed group — a
    // listing, a thought, a parallel round of a search and two reads, then a
    // command that runs something. Every call before the last is a read and
    // nothing is said between them, so the group stays open across all three
    // rounds; the last call is no read, so it joins the group as a shell
    // command, and the reply closes it.
    let scenario = SCENARIOS
        .iter()
        .find(|s| s.name == "explore")
        .expect("the explore demo is registered");
    let Play::Script(script) = scenario.play else {
        panic!("the explore demo is a script");
    };
    let events = script(&Cue::new("explore the project for me", 0));
    let starts: Vec<(&str, &str)> = events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::ToolStart { name, args, .. } => Some((name.as_str(), args.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(
        starts,
        vec![
            ("Bash", "ls -la"),
            ("Bash", "grep -rn 'card()' ."),
            ("Read", "about.py"),
            ("Bash", "head -n 20 README.md"),
            ("Bash", "python3 about.py"),
        ]
    );
    let reads =
        |name: &str, args: &str| name == "Read" || crate::read_only::read_kind(args).is_some();
    let (last, before) = starts.split_last().expect("calls");
    assert!(
        before.iter().all(|(name, args)| reads(name, args)),
        "every call before the last joins the group: {before:?}"
    );
    assert!(
        !reads(last.0, last.1),
        "the last call is a shell command: {last:?}"
    );
    // Three rounds, the middle one a parallel batch.
    let batches: Vec<usize> = events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::ToolBatch(calls) => Some(calls.len()),
            _ => None,
        })
        .collect();
    assert_eq!(batches, vec![1, 3, 1]);
    // Nothing is said from the first call to the last one, so nothing closes
    // the group early — but the model thinks between the first two rounds,
    // and the thought settles inside the open group.
    let first = events
        .iter()
        .position(|e| matches!(e, StreamEvent::ToolBatch(_)))
        .expect("a batch");
    let last_start = events
        .iter()
        .rposition(|e| matches!(e, StreamEvent::ToolStart { .. }))
        .expect("a start");
    assert!(
        !events[first..last_start]
            .iter()
            .any(|e| matches!(e, StreamEvent::Chunk(_))),
        "no reply text between the reads"
    );
    // Two thoughts: one between the first two rounds, one after the parallel
    // round — the pause a live model takes before its next call, in which the
    // row steps through each of the round's values (docs/tools/tool-groups.md *The
    // hint row*).
    let thoughts: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e, StreamEvent::ThinkingStart))
        .map(|(i, _)| i)
        .collect();
    let batches_at: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e, StreamEvent::ToolBatch(_)))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(thoughts.len(), 2, "{events:?}");
    assert!(batches_at[0] < thoughts[0] && thoughts[0] < batches_at[1]);
    assert!(batches_at[1] < thoughts[1] && thoughts[1] < batches_at[2]);
    // Every call resolves green with the real executor's output.
    let ends: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::ToolEnd { output, ok, .. } => {
                assert!(ok, "every call succeeds: {output}");
                Some(output.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(ends.len(), 5);
    assert!(
        ends[2].trim_start().starts_with("1 #!/usr/bin/env python3"),
        "the read is the executor's numbered gutter: {}",
        ends[2]
    );
    assert!(
        ends[1].contains("about.py:10:def card() -> str:"),
        "the search finds what the read shows: {}",
        ends[1]
    );
}

#[test]
fn the_shell_demo_runs_the_users_example_then_answers_a_wizard_as_one_group() {
    // docs/tools/tool-groups.md *Shell commands*: `pwd && ls -la` described as the
    // user described it, then a wizard launched with `bash` and answered
    // twice with `bashsend`. Replayed into an App the way the boundary folds
    // a turn, every call is held in one open group; while each is the row's
    // value the headline is its command's own words — the wizard's kept over
    // what is typed into it — and the group settles as its clauses.
    let scenario = SCENARIOS
        .iter()
        .find(|s| s.name == "shell")
        .expect("the shell demo is registered");
    let Play::Script(script) = scenario.play else {
        panic!("the shell demo is a script");
    };
    let events = script(&Cue::new("run some shell commands", 0));
    let mut app = crate::app::App::new();
    app.begin_stream();
    let mut now = std::time::Duration::ZERO;
    let mut headlines = Vec::new();
    for event in &events {
        match event {
            StreamEvent::ToolStart {
                name,
                args,
                arguments,
                ..
            } => app.start_tool(name, args, arguments.as_deref()),
            StreamEvent::ToolTitle(title) => app.set_tool_title(title),
            StreamEvent::ToolEnd { output, ok, .. } => {
                assert!(ok, "every call succeeds: {output}");
                app.end_tool(output, *ok).expect("a running call");
                assert_eq!(
                    app.place_resolved_tool(),
                    crate::app::ToolPlacement::Held,
                    "{output}"
                );
                // Each value holds the row for its turn (docs/tools/tool-groups.md
                // *The hint row*), so the call just held is the row's value.
                app.advance_group_hint(now);
                now += crate::app::GROUP_HINT_HOLD;
                headlines.push(app.group_headline(false));
            }
            _ => {}
        }
    }
    assert_eq!(
        headlines,
        [
            Some("Showing current directory and list its contents".to_string()),
            Some("Run the setup wizard".to_string()),
            Some("Run the setup wizard".to_string()),
            Some("Run the setup wizard".to_string()),
        ],
        "each call heads the cell with its command's own words"
    );
    let range = app.close_tool_group().expect("one group held every call");
    assert_eq!(range, 0..app.history.len());
    let lines =
        crate::ui::tool_group_lines(&app.history, range, 100, &crate::app::PathDisplay::VERBATIM);
    let text: String = lines[0].spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(
        text,
        "Ran 2 shell commands, typed into 1 session (ctrl+o to expand)"
    );
    // Two thoughts, after the first command and after the first answer — the
    // pauses a smoke phase reads the live cell in — and nothing said between
    // the calls, so nothing closes the group early.
    let thoughts = events
        .iter()
        .filter(|e| matches!(e, StreamEvent::ThinkingStart))
        .count();
    assert_eq!(thoughts, 2);
    let first_start = events
        .iter()
        .position(|e| matches!(e, StreamEvent::ToolStart { .. }))
        .expect("a call");
    let last_end = events
        .iter()
        .rposition(|e| matches!(e, StreamEvent::ToolEnd { .. }))
        .expect("an end");
    assert!(
        !events[first_start..last_end]
            .iter()
            .any(|e| matches!(e, StreamEvent::Chunk(_))),
        "no reply text between the calls"
    );
}

#[test]
fn the_tasks_demo_drives_a_real_store_through_the_whole_lifecycle() {
    // The dummy-backend rule (docs/testing/dummy-backend.md): scripted calls resolve
    // with the real executor's output. The tasks demo drives a live
    // `TaskStore`, so its result strings and snapshots are byte-for-byte the
    // live path's (docs/tools/task-tools.md).
    let scenario = SCENARIOS
        .iter()
        .find(|s| s.name == "tasks")
        .expect("the tasks demo is registered");
    let Play::Script(script) = scenario.play else {
        panic!("the tasks demo is a script");
    };
    let events = script(&Cue::new("demo the todo tool", 0));
    let calls: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::TaskCall {
                name,
                output,
                ok,
                tasks,
                ..
            } => Some((name.clone(), output.clone(), *ok, tasks.clone())),
            _ => None,
        })
        .collect();
    assert!(
        calls.len() >= 6,
        "creates + links + status flips: {calls:?}"
    );
    assert!(calls.iter().all(|(_, _, ok, _)| *ok), "a demo never errs");
    assert_eq!(calls[0].0, "TaskCreate");
    assert_eq!(
        calls[0].1,
        "Task #1 created successfully: Set up the project structure"
    );
    assert_eq!(calls[0].3.tasks().len(), 1, "snapshots grow call by call");
    // No visible tool cells anywhere in the script — the checklist is the
    // whole display.
    assert!(
        !events.iter().any(|e| matches!(
            e,
            StreamEvent::ToolBatch(_) | StreamEvent::ToolStart { .. } | StreamEvent::ToolEnd { .. }
        )),
        "task calls script no cell events"
    );
    // The final snapshot: #1 completed, #2 in progress (blocked only by the
    // completed #1, so effectively unblocked), #3 pending blocked by #2.
    let last = &calls.last().unwrap().3;
    use crate::tasks::TaskStatus;
    assert_eq!(last.get(1).unwrap().status, TaskStatus::Completed);
    assert_eq!(last.get(2).unwrap().status, TaskStatus::InProgress);
    assert_eq!(last.get(3).unwrap().status, TaskStatus::Pending);
    assert_eq!(last.open_blockers(last.get(3).unwrap()), vec![2]);
    assert_eq!(
        last.running_form(),
        Some("Writing the core logic"),
        "the spinner override ends the demo on the active task's label"
    );
}

#[test]
fn the_finished_twin_ends_with_every_task_ticked() {
    // The end state the `tasks` demo deliberately doesn't reach: a list with
    // nothing left. Its turn shows the all-green checklist to the very end
    // (the payoff), and the loop sweeps it at the *next* turn's start — so
    // the offline suite can drive the reported stale-list bug
    // (`docs/tools/task-tools.md`).
    let scenario = SCENARIOS
        .iter()
        .find(|s| s.name == "tasks-finished")
        .expect("the finished-tasks demo is registered");
    let Play::Script(script) = scenario.play else {
        panic!("the finished-tasks demo is a script");
    };
    let events = script(&Cue::new("demo the todo tool and finish every task", 0));
    let snapshots: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::TaskCall { ok, tasks, .. } => Some((*ok, tasks.clone())),
            _ => None,
        })
        .collect();
    assert!(snapshots.iter().all(|(ok, _)| *ok), "a demo never errs");
    let last = &snapshots.last().expect("the demo runs task calls").1;
    use crate::tasks::TaskStatus;
    assert!(!last.tasks().is_empty(), "the demo plans real work");
    assert!(
        last.tasks()
            .iter()
            .all(|t| t.status == TaskStatus::Completed),
        "the turn ends all-✔: {:?}",
        last.tasks()
    );
    assert_eq!(
        last.running_form(),
        None,
        "nothing is in progress, so the spinner keeps the turn's own verb"
    );
}

#[test]
fn the_tool_search_demo_loads_deferred_tools_through_the_real_search() {
    // docs/tools/tool-search.md: the `ToolSearch` cell over the line the
    // search writes, and the schemas the model reads behind it, both from
    // `run_tool_search` over a demo catalog, so the demo can never show a
    // cell the live tool wouldn't (docs/testing/dummy-backend.md).
    let scenario = SCENARIOS
        .iter()
        .find(|s| s.name == "tool-search")
        .expect("the tool search demo is registered");
    let Play::Script(script) = scenario.play else {
        panic!("the tool search demo is a script");
    };
    let events = script(&Cue::new("show me tool search", 0));
    let started: Vec<(&str, &str)> = events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::ToolStart { name, args, .. } => Some((name.as_str(), args.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(started, [("ToolSearch", "github issue")]);
    let (display, result) = events
        .iter()
        .find_map(|e| match e {
            StreamEvent::ToolAnswered {
                display, result, ..
            } => Some((display.as_str(), result.as_str())),
            _ => None,
        })
        .expect("the search is answered");
    assert_eq!(display, "Loaded 2 tools");
    assert!(
        result.contains("<function>") && result.contains("mcp__github__get_issue"),
        "{result}"
    );
    assert!(
        result.ends_with(
            "These tools are now loaded and stay in context. Call them whenever you need \
             them, in later turns too; do not load them again."
        ),
        "{result}"
    );
}

#[test]
fn the_skills_demo_answers_with_what_a_live_first_load_sends() {
    // docs/extensions/skills.md: the cell's one row over the body the model
    // reads, closing on the load-once line a live first load ends with, so
    // Ctrl+D shows offline what a real call sends
    // (docs/testing/dummy-backend.md).
    let scenario = SCENARIOS
        .iter()
        .find(|s| s.name == "skills")
        .expect("the skills demo is registered");
    let Play::Script(script) = scenario.play else {
        panic!("the skills demo is a script");
    };
    let events = script(&Cue::new("load a skill for me", 0));
    let (display, result) = events
        .iter()
        .find_map(|e| match e {
            StreamEvent::ToolAnswered {
                display, result, ..
            } => Some((display.as_str(), result.as_str())),
            _ => None,
        })
        .expect("the skill is answered");
    assert_eq!(display, crate::skills::SKILL_LOADED_DISPLAY);
    assert!(
        result.starts_with("Base directory for this skill: "),
        "{result}"
    );
    assert!(
        result.ends_with(
            "Skill dataviz is now loaded and stays in context. \
             Follow the instructions above; do not load it again."
        ),
        "{result}"
    );
}

#[test]
fn a_dollar_mention_of_the_demo_skill_selects_the_skills_demo() {
    // The composer's `$` picker inserts mentions like `$dataviz`
    // (docs/input/skill-mentions.md); a prompt carrying one must play the skills
    // demo even when the word "skill" never appears, so the offline dummy
    // answers the mention the way a live model would — by loading the skill.
    assert_eq!(gated("use $dataviz to chart this"), "skills");
}

#[test]
fn a_skill_started_by_its_name_is_loaded_before_the_reply() {
    // `/dataviz …` (docs/input/slash-skills.md): the app makes the call, so
    // the cell is there before the model has said a word, holding what the
    // loader answered and the body the model reads.
    let scenario = SCENARIOS.iter().find(|s| s.name == "skill-start");
    let Some(Play::Script(script)) = scenario.map(|s| s.play) else {
        panic!("the skill-start demo is a script");
    };
    let events = script(&cue("/dataviz chart the visits", 0));
    let StreamEvent::ToolStart {
        name,
        args,
        arguments,
        ..
    } = &events[0]
    else {
        panic!("the call comes first: {events:?}");
    };
    assert_eq!((name.as_str(), args.as_str()), ("Skill", "dataviz"));
    assert_eq!(arguments.as_deref(), Some(r#"{"name":"dataviz"}"#));
    let StreamEvent::ToolAnswered {
        display, result, ..
    } = &events[1]
    else {
        panic!("then its answer: {events:?}");
    };
    assert_eq!(display, crate::skills::SKILL_LOADED_DISPLAY);
    assert_eq!(result, "The dataviz steps.");
    assert_eq!(events.last(), Some(&StreamEvent::StreamDone));
    // One that does not load ends the turn as it would live.
    let failed = (skill_call("gone"), ToolOutcome::error("no such file"));
    let events = script(&Cue::new("/gone", 0).with_skills(vec![failed]));
    assert!(
        matches!(
            &events[..],
            [
                StreamEvent::ToolStart { .. },
                StreamEvent::ToolEnd { ok: false, output, .. },
                StreamEvent::Error(message),
            ] if output == "no such file"
                && message == "Failed to load the skill gone, so the model wasn't asked: no such file"
        ),
        "{events:?}"
    );
    // Whatever the words after the name are a cue to, the skill was asked for,
    // and only the start of a message asks.
    assert_eq!(gated("/dataviz show me a table"), "skill-start");
    for words in ["chart it, /dataviz style", "what is /dataviz"] {
        assert_ne!(gated(words), "skill-start", "{words}");
    }
}

#[test]
fn the_init_prompt_never_selects_the_file_change_demo() {
    // `/init` submits a canned prompt about authoring AGENTS.md as an
    // ordinary user turn (`docs/slash-commands/init.md`). The file-change demo's cue is the
    // vocabulary that prompt lives in, so — like the `agents.md` guard above
    // it — this pins that the prompt still falls through to the default turn
    // instead of being answered with a scripted `Write` of fizzbuzz.
    assert_eq!(gated(crate::app::INIT_PROMPT), "tools");
}

#[test]
fn turn_events_plays_the_scenario_the_registry_selects() {
    // `turn_events` is the ungated entry point, so it must agree with the
    // registry rather than keep a second copy of the dispatch — the drift
    // this refactor removes.
    for prompt in [
        "hello there",
        "show me a table",
        "run three pings in parallel",
        "call agents for weather",
        crate::context::SUMMARIZATION_PROMPT,
    ] {
        let cue = Cue::new(prompt, 0);
        let Play::Script(script) = select(&cue, false, false, false).play else {
            panic!("{prompt:?} selected a gated demo with no gate attached");
        };
        assert_eq!(
            turn_events(prompt, 0),
            script(&cue),
            "turn_events disagrees with the registry for {prompt:?}"
        );
    }
}
