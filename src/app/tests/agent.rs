//! The `Agent` tool's roster, groups, and notices (`docs/agents/agent-tool.md`).

use super::*;

#[test]
fn the_init_prompt_generates_agents_md_and_spares_an_existing_one() {
    // The canned prompt *is* the feature — everything after the submit is
    // the normal turn machinery. Like codex's prompt_for_init_command.md, it
    // asks the model to generate AGENTS.md and to leave an existing one
    // alone, and it adds what to do then: codex's leaves the model to guess.
    assert!(INIT_PROMPT.contains("AGENTS.md"));
    assert!(
        INIT_PROMPT.contains("do not overwrite"),
        "the prompt guards an existing AGENTS.md"
    );
    assert!(
        INIT_PROMPT.contains("say so and stop"),
        "the prompt says how the turn ends when there is nothing to write"
    );
    assert!(
        INIT_PROMPT.contains("Read the repository first"),
        "the guide is written from what the repository shows"
    );
}

#[test]
fn set_user_instructions_stores_the_agents_md_section() {
    // The boundary injects the rendered AGENTS.md section (the
    // set_system_prompt pattern); everyone deriving context reads it and the
    // derivation wraps it into the `<system-reminder>`. See docs/context/project-doc.md.
    let mut app = App::new();
    assert_eq!(app.user_instructions, None);
    let section =
        "Contents of /repo/AGENTS.md (project instructions, checked into the codebase):\n\nguide";
    app.set_user_instructions(Some(section.to_string()));
    assert_eq!(app.user_instructions.as_deref(), Some(section));
    app.set_user_instructions(None);
    assert_eq!(app.user_instructions, None);
}

#[test]
fn set_listings_stores_the_reminders_listing_sections() {
    // The skills and agent-type sections, rendered at the boundary
    // (`subagents::listing_sections`) and wrapped by the derivation behind
    // the instructions. See docs/extensions/skills.md, docs/agents/subagents.md.
    let mut app = App::new();
    assert_eq!(app.listings, None);
    let sections = "The following skills are available for use with the Skill tool:\n\n- x: X";
    app.set_listings(Some(sections.to_string()));
    assert_eq!(app.listings.as_deref(), Some(sections));
    app.set_listings(None);
    assert_eq!(app.listings, None);
}

#[test]
fn agent_batch_seeds_the_roster_and_the_live_group() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    assert_eq!(app.agents().len(), 2);
    assert_eq!(app.agents()[0].description, "Fetch Warsaw weather");
    assert_eq!(app.visible_agents().len(), 2);
    let live = app.agent_group().expect("group live");
    assert_eq!(live.ids, vec!["a1", "a2"]);
    assert!(!live.background);
}

#[test]
fn a_hook_note_that_beats_its_agents_launch_waits_for_it() {
    // An agent's thread runs its SubagentStart hooks as soon as it spawns —
    // before the lead announces the launch — and the two channels race at
    // the loop, so the hooks' note can reach the roster ahead of its agent.
    // It waits for the agent rather than being dropped (docs/extensions/hooks.md *The
    // hook-run cell*); anything else for an id the roster does not list is
    // still dropped (a chunk racing a sweep).
    let mut app = App::new();
    app.begin_stream();
    let report = crate::hooks::HookReport {
        event: "SubagentStart".to_string(),
        hooks: Vec::new(),
        warnings: vec!["hooks.json: a warning".to_string()],
    };
    let note = StreamEvent::HookNote {
        label: "SubagentStart hook".to_string(),
        text: String::new(),
        report: Some(report.clone()),
    };
    assert_eq!(app.apply_agent_event("a2", &note), None);
    assert_eq!(
        app.apply_agent_event("a2", &StreamEvent::Chunk("stray".into())),
        None
    );
    app.start_agent_group(false, &agent_specs(false));
    let notes = |agent: &AgentRun| -> Vec<Option<crate::hooks::HookReport>> {
        agent
            .history
            .iter()
            .filter_map(|item| match item {
                HistoryItem::HookNote(note) => Some(note.report.clone()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(notes(&app.agents()[1]), vec![Some(report)], "on its agent");
    assert!(notes(&app.agents()[0]).is_empty(), "and only on its own");
    assert_eq!(app.agents()[1].tokens, 0, "the stray chunk was dropped");
    // Delivered once: a second announcement finds nothing waiting.
    app.start_agent_group(false, &agent_specs(false));
    assert!(notes(&app.agents()[3]).is_empty());
}

#[test]
fn finish_agent_group_snapshots_the_roster_around_the_outputs() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    // a1 streams a tool round + a final reply on the agent channel.
    for event in [
        StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "curl wttr.in".into(),
            detail: None,
            arguments: None,
        },
        StreamEvent::ToolEnd {
            output: "+19°C".into(),
            ok: true,
            truncated: false,
            run: crate::stream::ToolRun::default(),
        },
        StreamEvent::Chunk("Warsaw is 19°C.".into()),
        StreamEvent::StreamDone,
    ] {
        app.apply_agent_event("a1", &event);
    }
    let group = app.finish_agent_group(
        false,
        &[
            AgentCallDone {
                id: "a1".into(),
                output: "Warsaw is 19°C.".into(),
                ok: true,
            },
            AgentCallDone {
                id: "a2".into(),
                output: AGENT_STOPPED_OUTPUT.into(),
                ok: false,
            },
        ],
    );
    assert!(app.agent_group().is_none(), "live cell cleared");
    assert!(matches!(
        app.history.last(),
        Some(HistoryItem::AgentGroup(_))
    ));
    assert_eq!(group.agents.len(), 2);
    assert_eq!(group.agents[0].status, crate::agents::AgentStatus::Done);
    assert_eq!(group.agents[0].tool_uses, 1);
    assert_eq!(group.agents[0].result, "Warsaw is 19°C.");
    assert_eq!(group.agents[0].tool_headers, vec!["Bash(curl wttr.in)"]);
    assert_eq!(group.agents[0].output, "Warsaw is 19°C.");
    assert!(!group.ok(), "a2 never finished — the cell is red");
}

#[test]
fn interrupt_resolves_a_live_agent_group_locally() {
    let mut app = App::new();
    app.record_user_message("go");
    app.begin_stream();
    app.push_chunk("spawning ");
    app.flush_streaming_segment();
    app.start_agent_group(false, &agent_specs(false));
    let Some(InterruptedTurn::Kept { agents, notice, .. }) = app.interrupt_turn(0) else {
        panic!("a live group forces the keep path");
    };
    let group = agents.expect("the group resolved with the turn");
    assert!(group.agents.iter().all(|entry| {
        entry.status == crate::agents::AgentStatus::Interrupted
            && entry.output == AGENT_STOPPED_OUTPUT
    }));
    assert_eq!(notice, Some(INTERRUPT_NOTICE));
    assert!(app.agent_group().is_none());
    // The roster entries settled too (they linger until swept).
    assert!(app.agents().iter().all(|run| run.status.is_final()));
}

#[test]
fn a_live_agent_group_blocks_the_interrupt_undo() {
    let mut app = App::new();
    app.record_user_message("go");
    app.begin_stream();
    // Nothing streamed, but a group is live: undo would orphan it.
    app.start_agent_group(false, &agent_specs(false));
    assert!(matches!(
        app.interrupt_turn(0),
        Some(InterruptedTurn::Kept { .. })
    ));
}

#[test]
fn a_background_agent_completion_returns_its_notice() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(true, &agent_specs(true));
    app.finish_agent_group(
        true,
        &[
            AgentCallDone {
                id: "a1".into(),
                output: "launched a1".into(),
                ok: true,
            },
            AgentCallDone {
                id: "a2".into(),
                output: "launched a2".into(),
                ok: true,
            },
        ],
    );
    // The cell is green and description-only; the roster keeps running.
    assert!(app.agents().iter().all(|run| !run.status.is_final()));
    // a1 finishes later, on the agent channel.
    app.apply_agent_event("a1", &StreamEvent::Chunk("28°C".into()));
    let notice = app
        .apply_agent_event("a1", &StreamEvent::StreamDone)
        .expect("a background settle owes a notice");
    assert_eq!(notice.id, "a1");
    assert!(notice.ok());
    assert_eq!(notice.result, "28°C");
    assert!(
        notice
            .headline()
            .starts_with("Agent \"Fetch Warsaw weather\" finished")
    );
    // Settling updates the recorded group entry for the Ctrl+O cell.
    let generation = app.history_generation();
    app.record_agent_notice(&notice);
    app.settle_agent_completion(&notice);
    assert!(app.history_generation() > generation);
    let Some((index, HistoryItem::AgentGroup(group))) = app
        .history
        .iter()
        .enumerate()
        .find(|(_, item)| matches!(item, HistoryItem::AgentGroup(_)))
    else {
        panic!("group recorded");
    };
    // …in place, so what came before the group still stands.
    assert_eq!(app.history_standing_since(generation), index);
    assert_eq!(group.agents[0].status, crate::agents::AgentStatus::Done);
    assert_eq!(group.agents[0].result, "28°C");
    assert_eq!(
        group.agents[0].output, "launched a1",
        "the wire result never changes"
    );
}

#[test]
fn enter_views_an_agent_and_the_composer_chats_with_it() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::ViewAgent("a1".to_string())
    );
    assert_eq!(app.agent_view.as_deref(), Some("a1"));
    // Typing + Enter chats with the viewed agent. Whether the message joins
    // its queue or starts a continuation is the registry's call, so the key
    // arm only hands the boundary the text (docs/input/queue.md) — the composer is
    // consumed and nothing is claimed on the transcript yet.
    app.input = TextArea::from_text("and humidity?");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::AgentChat {
            id: "a1".to_string(),
            text: "and humidity?".to_string()
        }
    );
    assert_eq!(app.input.text(), "");
    let run = app.agent("a1").unwrap();
    assert!(
        !run.history.iter().any(|item| matches!(
            item,
            HistoryItem::Message(m) if m.text == "and humidity?"
        )),
        "the boundary records it once the registry says how it landed"
    );
    // Esc with an empty composer leaves the view.
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::LeaveAgentView);
    assert!(app.agent_view.is_none());
}

#[test]
fn an_agent_session_view_reports_the_viewed_agents_lost_connection() {
    // Inside a session view the strip is that agent's (docs/llm/offline.md): its
    // wait shows there, and the main turn's wait does not.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.set_offline("main.example", 2);
    app.apply_agent_event(
        "a1",
        &StreamEvent::Offline {
            host: "agent.example".into(),
            attempts: 5,
        },
    );
    assert_eq!(
        app.offline().map(|info| info.host.as_str()),
        Some("main.example")
    );
    app.open_agent_view("a1");
    let viewed = app.offline().expect("the viewed agent is waiting");
    assert_eq!(viewed.host, "agent.example");
    assert_eq!(viewed.attempts, 5);
    app.open_agent_view("a2");
    assert_eq!(app.offline(), None, "a2 is not waiting on anything");
}

#[test]
fn enter_on_main_from_an_agent_view_returns_to_the_main_session() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.open_agent_view("a1");
    // ↓ inside the view opens the roster selection on the **viewed** agent's
    // row (entering it was a pick — `docs/agents/agent-tool.md`); ↑ steps up to
    // `● main`, whose Enter leaves the view.
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.agent_selection(), Some(1));
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.agent_selection(), Some(0));
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::LeaveAgentView);
    assert!(app.agent_view.is_none());
    assert_eq!(app.agent_selection(), None);
}

#[test]
fn down_reopens_the_roster_on_the_last_picked_agent() {
    // The roster remembers where the user was: ↓ walks onto an agent, Enter
    // opens its session — and the next ↓ comes back to *that* row rather
    // than restarting at `● main` (the user-reported flow: stepping between
    // several agents shouldn't cost two keys every time).
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.agent_selection(), Some(0), "the first ↓ opens on main");
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.agent_selection(),
        Some(2),
        "…and walks to the 2nd agent"
    );
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::ViewAgent("a2".to_string())
    );
    assert_eq!(app.agent_selection(), None, "Enter hands back the keys");
    // The remembered row is where ↓ resumes.
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.agent_selection(), Some(2));
    // Esc leaves it remembered too — the selection is a cursor, not a mode.
    app.on_key(key(KeyCode::Esc));
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.agent_selection(), Some(2));
    // Walking back onto `● main` forgets it: ↓ opens on main again.
    app.on_key(key(KeyCode::Up));
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.agent_selection(), Some(0));
    app.on_key(key(KeyCode::Esc));
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.agent_selection(), Some(0));
}

#[test]
fn the_remembered_row_falls_back_to_main_when_its_agent_is_gone() {
    // A remembered agent that has been swept off the roster can't be
    // selected — ↓ falls back to the `● main` row instead of a stale index.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.agent_selection(), Some(2));
    app.on_key(key(KeyCode::Esc));
    app.remove_agent("a2");
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.agent_selection(), Some(0));
}

#[test]
fn x_interrupts_the_agent_and_a_second_x_clears_the_lingering_row() {
    // `x` on a running agent stops it — and the row **stays**, red, for the
    // stopped linger (30s) so the user sees what they stopped; a second `x`
    // is the clear that removes it. See `docs/agents/agent-tool.md`.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(true, &agent_specs(true));
    app.finish_agent_group(
        true,
        &[
            AgentCallDone {
                id: "a1".into(),
                output: "launched".into(),
                ok: true,
            },
            AgentCallDone {
                id: "a2".into(),
                output: "launched".into(),
                ok: true,
            },
        ],
    );
    let Some(AgentStop::Stopped(notice)) = app.stop_agent("a1") else {
        panic!("a live agent was stopped");
    };
    let notice = notice.expect("a background stop owes a notice");
    assert_eq!(notice.status, crate::agents::AgentStatus::Interrupted);
    assert!(notice.headline().contains("was stopped by user"));
    let run = app.agent("a1").expect("the stopped row stays listed");
    assert_eq!(run.status, crate::agents::AgentStatus::Interrupted);
    assert_eq!(
        run.linger(),
        crate::agents::AGENT_STOPPED_LINGER,
        "a user stop keeps its own 30s window"
    );
    assert_eq!(app.visible_agents().len(), 2, "the red row stays");
    // The second `x` clears it.
    assert_eq!(app.stop_agent("a1"), Some(AgentStop::Cleared));
    assert_eq!(app.visible_agents().len(), 1, "the cleared row left");
    assert_eq!(app.stop_agent("a1"), None, "nothing left to stop or clear");
}

#[test]
fn clearing_the_viewed_agent_closes_its_session_view() {
    // The session view renders *from* the roster entry, so a clear that drops
    // the entry takes the screen with it (the boundary repaints the main
    // conversation) — leaving the agent's transcript up over a roster that no
    // longer lists it, and marks no session as in view, is the broken middle
    // state. The stop before it changes nothing: that row is still there.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(true, &agent_specs(true));
    app.open_agent_view("a1");
    assert!(matches!(app.stop_agent("a1"), Some(AgentStop::Stopped(_))));
    assert_eq!(
        app.agent_view.as_deref(),
        Some("a1"),
        "the stop leaves the view open on the red row"
    );
    assert_eq!(app.stop_agent("a1"), Some(AgentStop::Cleared));
    assert!(app.agent_view.is_none(), "the clear closed the view");
    assert_eq!(app.visible_agents().len(), 1);
}

#[test]
fn x_clears_a_naturally_finished_row_too() {
    // A done agent lingers green; `x` on it is the same clear (the hint
    // reads `x to clear` for every settled row).
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(true, &agent_specs(true));
    app.apply_agent_event("a1", &StreamEvent::Chunk("done".into()));
    app.apply_agent_event("a1", &StreamEvent::StreamDone);
    let run = app.agent("a1").expect("listed");
    assert!(run.status.is_final());
    assert_eq!(
        run.linger(),
        crate::agents::AGENT_LINGER,
        "a natural finish wears its own linger window"
    );
    assert_eq!(app.stop_agent("a1"), Some(AgentStop::Cleared));
    assert_eq!(app.visible_agents().len(), 1);
}

#[test]
fn a_naturally_finished_agent_lingers_long_enough_to_be_read() {
    // The green row is the roster's only evidence the agent ran until its
    // group cell commits — swept in a few seconds it can vanish before the
    // user has read it (and, mid-group, before the group cell exists). A
    // natural finish keeps the same 30s window a user stop earns; only the
    // reason differs. See `docs/agents/agent-tool.md`.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(true, &agent_specs(true));
    app.apply_agent_event("a1", &StreamEvent::Chunk("done".into()));
    app.apply_agent_event("a1", &StreamEvent::StreamDone);
    let run = app.agent("a1").expect("listed");
    assert!(run.status.is_final(), "the run settled");
    assert!(
        run.linger() >= std::time::Duration::from_secs(30),
        "a finished row must stay long enough to be read, got {:?}",
        run.linger()
    );
}

#[test]
fn up_from_the_main_row_steps_back_onto_the_shell_indicator() {
    // The ↓ walk is composer → shell indicator → roster; ↑ must walk the
    // same path back up (the user-requested flow): from `● main` it lands
    // on the footer's lit `{n} shell` segment — not straight back in the
    // textarea — and a second ↑ dismisses the indicator to the composer.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.bg_started("b1", "ping google.com", None, true, None);
    // ↓ lights the indicator; a second ↓ enters the roster.
    app.on_key(key(KeyCode::Down));
    assert!(app.background_focused(), "↓ lights the shell indicator");
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.agent_selection(), Some(0));
    assert!(!app.background_focused());
    // ↑ from `● main` steps back onto the indicator…
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.agent_selection(), None);
    assert!(
        app.background_focused(),
        "↑ from the main row lands on the shell indicator"
    );
    // …and a second ↑ returns to the composer.
    app.on_key(key(KeyCode::Up));
    assert!(!app.background_focused());
    assert_eq!(app.agent_selection(), None);
}

#[test]
fn up_from_the_main_row_without_shells_returns_to_the_composer() {
    // With no shell running there is no indicator to land on — ↑ from
    // `● main` exits the selection to the composer, as before.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.agent_selection(),
        Some(0),
        "no shells: ↓ goes straight to the roster"
    );
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.agent_selection(), None);
    assert!(
        !app.background_focused(),
        "nothing to land on — back to the composer"
    );
}

#[test]
fn agent_notice_texts_humanize_the_runtime() {
    // `362s` reads as `6m 2s` in both the rendered headline and the
    // model-facing context note (the format_elapsed contract — the
    // user-report fix); under a minute stays the bare seconds.
    let notice = crate::app::AgentNotice {
        id: "a1".into(),
        description: "Count 1-100 with sleep".into(),
        status: crate::agents::AgentStatus::Done,
        secs: 362,
        result: "done".into(),
        timestamp: String::new(),
        user_messages: Vec::new(),
        resumed: false,
    };
    assert_eq!(
        notice.headline(),
        "Agent \"Count 1-100 with sleep\" finished · 6m 2s"
    );
    assert!(
        notice.context_text().contains("completed in 6m 2s"),
        "{}",
        notice.context_text()
    );
    // The note names the agent's id beside its task: `agentsend` continues
    // the conversation it reports on (docs/agents/agent-tools.md).
    assert!(
        notice
            .context_text()
            .starts_with("[background agent] Agent \"Count 1-100 with sleep\" (a1) completed"),
        "{}",
        notice.context_text()
    );
    let quick = crate::app::AgentNotice { secs: 35, ..notice };
    assert_eq!(
        quick.headline(),
        "Agent \"Count 1-100 with sleep\" finished · 35s"
    );
}

#[test]
fn the_agent_view_keeps_the_full_composer() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.open_agent_view("a1");
    // The slash palette opens like in the main session…
    app.on_key(key(KeyCode::Char('/')));
    assert!(
        app.command_menu.is_some(),
        "the palette opens in an agent view"
    );
    app.on_key(key(KeyCode::Esc)); // dismiss the palette
    app.on_key(key(KeyCode::Backspace)); // empty the composer again
    // …the `?` shortcuts band toggles…
    app.on_key(key(KeyCode::Char('?')));
    assert!(app.shortcuts_open);
    app.on_key(key(KeyCode::Esc));
    assert!(!app.shortcuts_open);
    // …Ctrl+R opens the history search…
    app.on_key(ctrl('r'));
    assert!(app.history_search.is_some());
    app.on_key(key(KeyCode::Esc));
    // …and Ctrl+O / Ctrl+D toggle their overlays (showing the agent's
    // transcript/context — the view stays an agent view underneath).
    assert_eq!(app.on_key(ctrl('o')), Action::ToggleToolView);
    assert_eq!(app.view, View::ToolOutput);
    assert_eq!(app.on_key(ctrl('o')), Action::ToggleToolView);
    assert_eq!(app.on_key(ctrl('d')), Action::ToggleContextDebug);
    assert_eq!(app.view, View::ContextDebug);
    assert_eq!(app.on_key(ctrl('d')), Action::ToggleContextDebug);
    assert_eq!(app.agent_view.as_deref(), Some("a1"), "the view survived");
    // A leading `!` stays literal chat text — no shell mode in an agent
    // session (the draft chats with the agent).
    app.on_key(key(KeyCode::Char('!')));
    assert!(!app.shell_mode);
    assert_eq!(app.input.text(), "!");
}

#[test]
fn clear_wipes_the_roster_and_the_live_group() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    // Type the command so the palette opens (a direct set bypasses it);
    // mid-turn /clear is a kill, agents included.
    for c in "/clear".chars() {
        app.on_key(key(KeyCode::Char(c)));
    }
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::Clear);
    assert!(app.agents().is_empty());
    assert!(app.agent_group().is_none());
    assert!(app.agent_view.is_none());
}

// ===== The agent session view's `/copy` and thinking (docs/agents/agent-view-streaming.md) =====

#[test]
fn last_assistant_text_follows_the_viewed_agent() {
    // `/copy` copies what the screen shows: inside an agent session view the
    // screen is that AGENT's conversation, so the last assistant message is
    // its own — not the lead's, which the user isn't looking at (the
    // reported bug, docs/agents/agent-view-streaming.md).
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("the lead's answer");
    app.finish_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.apply_agent_event("a1", &StreamEvent::Chunk("the agent's answer".into()));
    app.apply_agent_event("a1", &StreamEvent::StreamDone);
    assert_eq!(
        app.last_assistant_text().as_deref(),
        Some("the lead's answer"),
        "the main view copies the main conversation"
    );
    app.open_agent_view("a1");
    assert_eq!(
        app.last_assistant_text().as_deref(),
        Some("the agent's answer"),
        "the agent view copies the agent's"
    );
    // …and `/copy` through the palette carries it.
    for c in "/copy".chars() {
        app.on_key(key(KeyCode::Char(c)));
    }
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Copy("the agent's answer".to_string())
    );
}

#[test]
fn the_context_gauge_follows_the_viewed_agent() {
    // The footer's gauge describes the conversation ON SCREEN
    // (docs/agents/agent-context-gauge.md): the main session's reading while the
    // main view is up, the viewed agent's own once its session view opens —
    // each against its own window, each its last frame's `input`.
    let mut app = App::new();
    app.set_context_window(Some(1_000_000));
    app.record_user_message("hello");
    app.begin_stream();
    app.apply_usage(&usage_of(23_000, 700));
    app.start_agent_group(false, &agent_specs(false));
    app.apply_agent_event(
        "a1",
        &crate::stream::StreamEvent::Usage(usage_of(64_000, 900)),
    );
    assert_eq!(app.context_gauge(), Some((23_000, 1_000_000)));
    app.set_agent_context_window(Some(1_000_000));
    app.open_agent_view("a1");
    assert_eq!(
        app.context_gauge(),
        Some((64_000, 1_000_000)),
        "the agent's own, not the lead's"
    );
    app.close_agent_view();
    assert_eq!(app.context_gauge(), Some((23_000, 1_000_000)));
}

#[test]
fn a_viewed_agent_with_no_known_window_has_no_gauge() {
    // A type pinned to another model runs against a window this session may
    // not know: no gauge — exactly as the main footer hides its own without a
    // window — rather than the lead's denominator under the agent's count.
    let mut app = App::new();
    app.set_context_window(Some(1_000_000));
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.apply_agent_event(
        "a1",
        &crate::stream::StreamEvent::Usage(usage_of(64_000, 900)),
    );
    app.set_agent_context_window(None);
    app.open_agent_view("a1");
    assert_eq!(app.context_gauge(), None);
}

#[test]
fn the_viewed_agents_pinned_model_shows_only_inside_its_view() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.set_agent_model(Some("kimi-k3".to_string()));
    assert_eq!(app.viewed_agent_model(), None, "no view, no agent model");
    app.open_agent_view("a1");
    assert_eq!(app.viewed_agent_model(), Some("kimi-k3"));
    app.set_agent_model(None);
    assert_eq!(
        app.viewed_agent_model(),
        None,
        "an inheriting type runs on the session's model"
    );
}

#[test]
fn an_agent_with_nothing_to_copy_reports_the_empty_case() {
    // A freshly launched agent has only its prompt (a *user* message) — the
    // empty path, not the lead's answer leaking through the view.
    let mut app = App::new();
    app.begin_stream();
    app.push_chunk("the lead's answer");
    app.finish_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.open_agent_view("a1");
    assert!(app.last_assistant_text().is_none());
    // …and `/copy` there reports it with the main view's info toast.
    for c in "/copy".chars() {
        app.on_key(key(KeyCode::Char(c)));
    }
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(COPY_EMPTY_NOTICE.to_string())
    );
}

#[test]
fn an_agents_thinking_phase_settles_onto_its_own_transcript() {
    // The main session's shape (docs/rendering/thinking-stream.md), on the agent's
    // transcript: the buffer opens only when the boundary asks (the display
    // gate), the deltas accumulate, and the settle records the cell AHEAD of
    // the reply it preceded.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.apply_agent_event("a1", &StreamEvent::ThinkingChunk("unseen".into()));
    assert!(
        app.agent_reasoning("a1").is_none(),
        "no phase open — the delta is counted and dropped"
    );
    app.begin_agent_reasoning("a1");
    app.apply_agent_event("a1", &StreamEvent::ThinkingChunk("weighing it".into()));
    assert_eq!(app.agent_reasoning("a1"), Some("weighing it"));
    let settled = app
        .finish_agent_reasoning("a1", 3)
        .expect("a phase with text settles");
    assert_eq!(settled.text, "weighing it");
    assert_eq!(settled.secs, 3);
    app.apply_agent_event("a1", &StreamEvent::Chunk("the answer".into()));
    app.apply_agent_event("a1", &StreamEvent::StreamDone);
    let history = &app.agent("a1").expect("listed").history;
    let kinds: Vec<&str> = history
        .iter()
        .map(|item| match item {
            HistoryItem::Message(m) if m.role == Role::User => "user",
            HistoryItem::Message(_) => "assistant",
            HistoryItem::Reasoning(_) => "reasoning",
            HistoryItem::Summary(_) => "summary",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["user", "reasoning", "assistant", "summary"]);
}

#[test]
fn withdrawing_an_agents_failed_attempt_reports_what_went() {
    // The session view runs the withdrawal ahead of the fold to learn what
    // its screen must give back (docs/llm/offline.md *A connection lost
    // mid-reply*); the roster's cache hears of it, and an agent that streamed
    // nothing — or is not on the roster — has nothing to give.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    assert_eq!(app.withdraw_agent_attempt("a1"), Withdrawn::default());
    app.apply_agent_event("a1", &StreamEvent::Chunk("Half a rep".into()));
    let generation = app.agents_generation();
    assert_eq!(
        app.withdraw_agent_attempt("a1"),
        Withdrawn {
            records: 0,
            live: true
        }
    );
    assert!(app.agents_generation() > generation);
    assert_eq!(app.agent("a1").expect("listed").streaming, None);
    assert_eq!(app.withdraw_agent_attempt("nobody"), Withdrawn::default());
}

#[test]
fn an_empty_agent_thinking_phase_records_nothing() {
    // A provider that opens and closes a phase without a delta: no
    // `Thought for 0s` noise (the main session's rule).
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.begin_agent_reasoning("a1");
    assert!(app.finish_agent_reasoning("a1", 0).is_none());
    let history = &app.agent("a1").expect("listed").history;
    assert_eq!(history.len(), 1, "only the prompt: {history:?}");
}

// ===== chatting with a running agent: its own mid-turn queue (docs/input/queue.md) =====

#[test]
fn a_message_typed_into_a_running_agents_session_waits_on_its_queue() {
    // The boundary asks the registry, not the roster — only the registry
    // knows whether the loop is still running — and a queued message shows
    // above the box until that loop's next round boundary takes it.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    let generation = app.agents_generation();
    app.queue_agent_chat("a1", "also check Manila");
    assert_eq!(
        app.agent("a1").expect("the row").queued,
        ["also check Manila"]
    );
    assert!(
        app.agents_generation() > generation,
        "the transcript cache is told the agent's view changed"
    );
}

#[test]
fn the_agents_round_boundary_delivers_its_queued_message() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.queue_agent_chat("a1", "also check Manila");
    app.apply_agent_event(
        "a1",
        &crate::stream::StreamEvent::Steered {
            text: "also check Manila".to_string(),
        },
    );
    let run = app.agent("a1").expect("the row");
    assert!(run.queued.is_empty());
    assert!(
        matches!(
            run.history.last(),
            Some(HistoryItem::Message(m))
                if m.role == Role::User && m.text == "also check Manila"
        ),
        "it lands on that agent's transcript, not the main one"
    );
    assert!(
        !app.history.iter().any(|item| matches!(
            item,
            HistoryItem::Message(m) if m.text == "also check Manila"
        )),
        "the main conversation is untouched"
    );
}

#[test]
fn a_message_reaches_an_agents_transcript_by_exactly_one_path() {
    // Two things can put a user-role message on an agent's transcript: the
    // continuation recorder (`agent_chat` — the run carries the message, so
    // nothing will announce it) and the delivery echo. A caller that uses
    // both records it twice, permanently — in history, the rollout, the
    // context replay and every rebuild. That is what routing a
    // subagent-launched shell's completion note through the seam *and*
    // `agent_chat` used to do (`docs/input/queue.md`), so the queue path must
    // record nothing until the echo arrives.
    let note = "[background] Background command \"npm test\" completed.";
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.queue_agent_chat("a1", note);
    app.apply_agent_event(
        "a1",
        &crate::stream::StreamEvent::Steered {
            text: note.to_string(),
        },
    );
    let landed = app
        .agent("a1")
        .expect("the row")
        .history
        .iter()
        .filter(|item| matches!(item, HistoryItem::Message(m) if m.text == note))
        .count();
    assert_eq!(landed, 1, "the echo records it, and only the echo");
}

#[test]
fn a_foreground_groups_resolution_settles_its_members_live_calls() {
    // A member the group settles from the call's outcome — its own terminal
    // event never arrived (a killed loop returns without one; the offline
    // dummy scripts none at all) — must settle the way every other settle
    // does: its running call and the `⎿ Waiting…` sibling behind it resolved
    // onto the transcript (docs/input/interrupt.md), its queue cleared. Flipping
    // the status alone left a *finished* agent still owning live cells, so its
    // session view previewed a `⎿ Running…` that could never resolve and the
    // next chat continuation's batch queued behind it.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    for event in [
        StreamEvent::ToolBatch(vec![
            ToolCallSummary {
                name: "Bash".into(),
                args: "sleep 30".into(),
            },
            ToolCallSummary {
                name: "Read".into(),
                args: "main.rs".into(),
            },
        ]),
        StreamEvent::ToolStart {
            name: "Bash".into(),
            args: "sleep 30".into(),
            detail: None,
            arguments: None,
        },
    ] {
        app.apply_agent_event("a1", &event);
    }
    assert_eq!(app.agent("a1").unwrap().tool_queue.len(), 2, "mid-round");
    app.finish_agent_group(
        false,
        &[
            AgentCallDone {
                id: "a1".into(),
                output: AGENT_STOPPED_OUTPUT.into(),
                ok: false,
            },
            AgentCallDone {
                id: "a2".into(),
                output: AGENT_STOPPED_OUTPUT.into(),
                ok: false,
            },
        ],
    );
    let run = app.agent("a1").expect("the roster entry");
    assert_eq!(run.status, crate::agents::AgentStatus::Interrupted);
    assert!(
        run.tool_queue.is_empty(),
        "a settled agent owns no live cells: {:?}",
        run.tool_queue
    );
    let resolved: Vec<(&str, ToolStatus, &str)> = run
        .history
        .iter()
        .filter_map(|item| match item {
            HistoryItem::Tool(tool) => {
                Some((tool.name.as_str(), tool.status, tool.output.as_str()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        resolved,
        vec![
            (
                "Bash",
                ToolStatus::Failed,
                crate::app::INTERRUPT_TOOL_OUTPUT
            ),
            (
                "Read",
                ToolStatus::Failed,
                crate::app::INTERRUPT_TOOL_OUTPUT
            ),
        ],
        "the running call and its waiting sibling resolved onto its transcript"
    );
}

// ===== the agent view's follow-up queue: Tab, one level down (docs/input/queue.md) =====

#[test]
fn tab_in_an_agent_view_queues_a_follow_up_for_that_agent() {
    // The bug this pins: Tab read the *main* session's `is_streaming()` and
    // pushed onto the *main* session's `queued`, so a message typed into a
    // subagent's session ran as a follow-up turn of the lead conversation.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.open_agent_view("a1");
    let generation = app.agents_generation();
    app.input = TextArea::from_text("also add Elixir");
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert_eq!(app.input.text(), "", "Tab consumes the composer like Enter");
    assert_eq!(
        app.agent("a1").expect("the row").followups,
        ["also add Elixir"],
        "it queues a follow-up turn for the viewed agent"
    );
    assert!(
        app.queued.is_empty() && app.steered.is_empty(),
        "the main session's queue is untouched"
    );
    assert!(
        app.agents_generation() > generation,
        "the transcript cache is told the agent's view changed"
    );
}

#[test]
fn each_tab_in_an_agent_view_opens_its_own_follow_up_turn() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.open_agent_view("a1");
    for text in ["first", "second"] {
        app.input = TextArea::from_text(text);
        app.on_key(key(KeyCode::Tab));
    }
    assert_eq!(
        app.agent("a1").expect("the row").followups,
        ["first", "second"],
        "one entry per Tab, in submission order"
    );
}

#[test]
fn tab_in_an_agent_view_whose_agent_settled_is_a_no_op() {
    // The main session's rule one level down: Tab only queues against a
    // *running* turn, and an idle Tab keeps the draft (docs/input/queue.md).
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.apply_agent_event("a1", &StreamEvent::StreamDone);
    app.open_agent_view("a1");
    app.input = TextArea::from_text("too late");
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert!(app.agent("a1").expect("the row").followups.is_empty());
    assert!(app.queued.is_empty(), "and never the main session's queue");
    assert_eq!(app.input.text(), "too late", "the draft survives");
}

#[test]
fn the_agent_view_dispatches_one_follow_up_per_settle() {
    // `take_agent_followup` is what the boundary drains at the agent's settle
    // — one entry per turn, exactly like `drain_next_batch` (docs/input/queue.md).
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.open_agent_view("a1");
    for text in ["first", "second"] {
        app.input = TextArea::from_text(text);
        app.on_key(key(KeyCode::Tab));
    }
    assert_eq!(app.take_agent_followup("a1").as_deref(), Some("first"));
    assert_eq!(app.take_agent_followup("a1").as_deref(), Some("second"));
    assert_eq!(app.take_agent_followup("a1"), None, "drained");
}

#[test]
fn alt_up_in_an_agent_view_pulls_back_that_agents_follow_up() {
    // …and never a main-session batch, which is what it used to reach.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.queued.push_back(batch(&["a main follow-up"]));
    app.open_agent_view("a1");
    app.input = TextArea::from_text("also add Elixir");
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.on_key(alt(KeyCode::Up)), Action::None);
    assert_eq!(app.input.text(), "also add Elixir", "back in the composer");
    assert!(app.agent("a1").expect("the row").followups.is_empty());
    assert_eq!(
        app.queued.len(),
        1,
        "the main session's batch stayed queued"
    );
}

#[test]
fn alt_up_in_an_agent_view_never_reaches_the_main_queue() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.queued.push_back(batch(&["a main follow-up"]));
    app.open_agent_view("a1");
    assert_eq!(app.on_key(alt(KeyCode::Up)), Action::None);
    assert_eq!(app.input.text(), "", "nothing came back");
    assert_eq!(app.queued.len(), 1, "the main batch is untouched");
}

#[test]
fn stopping_an_agent_drops_its_follow_ups() {
    // Its loop is cancelled, so no continuation will ever run them — the rule
    // `interrupt` already applies to the steered rows (docs/input/queue.md).
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.open_agent_view("a1");
    app.input = TextArea::from_text("never mind");
    app.on_key(key(KeyCode::Tab));
    app.stop_agent("a1");
    assert!(app.agent("a1").expect("the row").followups.is_empty());
}

#[test]
fn alt_up_in_an_agent_view_reaches_its_unread_steered_message() {
    // With no follow-up left, Alt+Up asks for the message the agent's loop
    // has not read yet — the main session's fall-through to
    // `Action::ReclaimSteered`, one level down. Only the registry knows
    // whether it can still be taken back, so the key only asks.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.open_agent_view("a1");
    app.queue_agent_chat("a1", "also check Manila");
    assert_eq!(
        app.on_key(alt(KeyCode::Up)),
        Action::ReclaimAgentChat {
            id: "a1".to_string()
        }
    );
    // The boundary's answer puts it back in the composer and drops the row.
    app.recall_agent_chat("a1", "also check Manila");
    assert_eq!(app.input.text(), "also check Manila");
    assert!(app.agent("a1").expect("the row").queued.is_empty());
}

#[test]
fn alt_up_in_an_agent_view_prefers_the_follow_up_queue() {
    // The deliberate backlog first, exactly as the main session prefers
    // `queued` over its steered messages.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.open_agent_view("a1");
    app.queue_agent_chat("a1", "steered");
    app.input = TextArea::from_text("a follow up");
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.on_key(alt(KeyCode::Up)), Action::None);
    assert_eq!(app.input.text(), "a follow up");
    assert_eq!(
        app.agent("a1").expect("the row").queued,
        ["steered"],
        "the steered row is untouched"
    );
}

#[test]
fn a_nested_tool_header_splits_back_into_its_name_and_path() {
    // `tool_header_text` writes the Ctrl+O agent cell's nested `Name(args)`
    // one-liners; `file_tool_header` is its inverse for the three file tools,
    // so the cell can show a recorded header's path by the session's rule
    // (docs/tools/tools.md "Path display") without ui re-parsing the grammar.
    for (name, path) in [
        ("Write", "/home/u/repo/a.py"),
        ("Read", "/home/u/x (copy).py"),
        ("Edit", ""),
    ] {
        let text = agent::tool_header_text(name, path);
        assert_eq!(text, format!("{name}({path})"));
        assert_eq!(agent::file_tool_header(&text), Some((name, path)), "{text}");
    }
    // Every other tool's header renders as recorded — including one whose
    // name or args carry parentheses of their own.
    assert_eq!(agent::file_tool_header("Bash(echo (hi))"), None);
    assert_eq!(
        agent::file_tool_header(r#"deepwiki - ask_question (MCP)({"q":"x"})"#),
        None
    );
    assert_eq!(agent::file_tool_header("Write(a.py"), None, "unclosed");
    assert_eq!(
        agent::file_tool_header("Writer(a.py)"),
        None,
        "a prefix is not the name"
    );
}

#[test]
fn an_agents_command_clock_is_injected_per_agent_and_cleared_per_frame() {
    // The per-agent twin of `set_agent_thinking`/`clear_agent_thinking`
    // (docs/agents/agent-view-streaming.md): before a draw the boundary clears
    // every agent's command elapsed and re-injects the running commands'
    // from their own clocks, so a command that resolved (its clock is gone)
    // drops its `(Ns)` instead of freezing it, and one agent's clock never
    // reaches another's footer.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.set_agent_command_elapsed("a1", Duration::from_secs(9));
    assert_eq!(
        app.agent("a1").expect("listed").command_elapsed,
        Some(Duration::from_secs(9))
    );
    assert_eq!(
        app.agent("a2").expect("listed").command_elapsed,
        None,
        "only the named agent's clock is set"
    );
    app.set_agent_command_elapsed("zz", Duration::from_secs(1));
    app.clear_agent_command_elapsed();
    assert_eq!(
        app.agent("a1").expect("listed").command_elapsed,
        None,
        "the per-frame clear drops every clock"
    );
}

#[test]
fn an_agent_launch_carries_the_call_it_answers_into_the_group_record() {
    // The launch's spec names the provider's id and the model's verbatim
    // arguments; the group resolving in the announced round carries both,
    // plus the round's batch, onto its record (docs/llm/prompt-caching.md).
    let arguments = r#"{"description":"Fetch","prompt":"p","subagent_type":"explore"}"#;
    let mut app = App::new();
    app.begin_stream();
    app.open_round(vec![crate::stream::RoundCall {
        id: "call_agent".to_string(),
        name: "agent".to_string(),
        arguments: arguments.to_string(),
        via_toolcall: false,
    }]);
    let batch = app.open_round_batch().expect("a round is open");
    app.start_agent_group(
        false,
        &[AgentSpec {
            id: "a1".to_string(),
            description: "Fetch".to_string(),
            agent_type: "explore".to_string(),
            prompt: "p".to_string(),
            background: false,
            call_id: Some("call_agent".to_string()),
            arguments: Some(arguments.to_string()),
        }],
    );
    let group = app.finish_agent_group(
        false,
        &[AgentCallDone {
            id: "a1".to_string(),
            output: "framed".to_string(),
            ok: true,
        }],
    );
    assert_eq!(group.batch, Some(batch));
    assert_eq!(group.agents[0].call_id.as_deref(), Some("call_agent"));
    assert_eq!(group.agents[0].arguments.as_deref(), Some(arguments));
    assert!(
        matches!(app.history.last(), Some(HistoryItem::AgentGroup(recorded)) if recorded == &group),
        "{:?}",
        app.history
    );
}

// --- The lead's companions (`docs/agents/agent-tools.md`) ---

/// A background group of the two test agents, launched and resolved — the
/// state `agentsend`/`agentoutput`/`agentkill` find a roster in.
fn launched_background_agents() -> App {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(true, &agent_specs(true));
    app.finish_agent_group(
        true,
        &[
            AgentCallDone {
                id: "a1".into(),
                output: "launched a1".into(),
                ok: true,
            },
            AgentCallDone {
                id: "a2".into(),
                output: "launched a2".into(),
                ok: true,
            },
        ],
    );
    app
}

#[test]
fn an_observed_settle_owes_no_notice_but_still_updates_its_group_entry() {
    // An `agentoutput` waiting on the agent already handed the lead its
    // outcome — a notice would repeat it.
    let mut app = launched_background_agents();
    app.apply_agent_event("a1", &StreamEvent::Chunk("28°C".into()));
    let notice = app.apply_agent_settled("a1", &StreamEvent::StreamDone, true);
    assert!(notice.is_none(), "observed: nothing owed");
    assert_eq!(
        app.agent("a1").map(|run| run.status),
        Some(crate::agents::AgentStatus::Done)
    );
    let Some(HistoryItem::AgentGroup(group)) = app
        .history
        .iter()
        .find(|item| matches!(item, HistoryItem::AgentGroup(_)))
    else {
        panic!("group recorded");
    };
    assert_eq!(
        group.agents[0].status,
        crate::agents::AgentStatus::Done,
        "the Ctrl+O cell learns the outcome all the same"
    );
    assert_eq!(group.agents[0].result, "28°C");
    // Unobserved, it is the ordinary background completion.
    app.apply_agent_event("a2", &StreamEvent::Chunk("31°C".into()));
    assert!(
        app.apply_agent_settled("a2", &StreamEvent::StreamDone, false)
            .is_some()
    );
}

#[test]
fn the_leads_stop_settles_the_row_without_claiming_the_user_stopped_it() {
    let mut app = launched_background_agents();
    app.apply_agent_event("a1", &StreamEvent::Chunk("working".into()));
    assert!(app.stop_agent_by_lead("a1"));
    let run = app.agent("a1").expect("still on the roster");
    assert_eq!(run.status, crate::agents::AgentStatus::Interrupted);
    assert!(!run.stopped_by_user, "the user's `x to clear` is not owed");
    assert_eq!(run.linger(), crate::agents::AGENT_LINGER);
    assert!(!app.stop_agent_by_lead("a1"), "nothing left to stop");
    assert!(!app.stop_agent_by_lead("nope"));
}

#[test]
fn a_stopped_agents_prompts_leave_the_screen_and_the_rest_stay() {
    // A stopped agent will never run what it asked to (`docs/tools/permissions.md`):
    // its open prompt closes — the next queued one opening in its place — and
    // its queued ones drop, all released like any abandoned request. Another
    // agent's stay put.
    let asked_by = |id: &str, agent: &str| crate::permission::PermissionRequest {
        id: id.into(),
        kind: crate::permission::PermissionKind::Bash,
        target: "ls".into(),
        body: String::new(),
        detail: None,
        agent: Some("general-purpose".into()),
        agent_id: Some(agent.into()),
        why_asked: None,
        skill: None,
    };
    let mut app = launched_background_agents();
    app.open_permission(asked_by("p1", "a1"));
    app.open_permission(asked_by("p2", "a2"));
    app.open_permission(asked_by("p3", "a1"));
    assert!(app.stop_agent_by_lead("a1"));
    assert_eq!(
        app.permission().map(|prompt| prompt.request.id.as_str()),
        Some("p2"),
        "the other agent's prompt opens in its place"
    );
    assert!(
        app.pending_permissions().is_empty(),
        "a1's queued one dropped"
    );
    let mut released = app.take_abandoned_permissions();
    released.sort();
    assert_eq!(released, ["p1", "p3"]);
    // The user's `x` withdraws them the same way.
    assert!(matches!(
        app.stop_agent("a2"),
        Some(crate::app::AgentStop::Stopped(_))
    ));
    assert!(app.permission().is_none());
    assert_eq!(app.take_abandoned_permissions(), ["p2"]);
}

#[test]
fn a_resumed_agent_reopens_its_row_and_owes_the_lead_its_answer() {
    // A *foreground* agent's settle is carried by its group, not a notice —
    // but once its group has resolved, a follow-up's answer can only reach
    // the lead as one.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.apply_agent_event("a1", &StreamEvent::Chunk("28°C".into()));
    assert!(
        app.apply_agent_event("a1", &StreamEvent::StreamDone)
            .is_none()
    );
    app.resume_agent("a1", "Fetch Warsaw weather", "general-purpose", "p");
    app.apply_agent_event(
        "a1",
        &StreamEvent::Steered {
            text: "and tomorrow?".into(),
        },
    );
    let run = app.agent("a1").expect("on the roster");
    assert_eq!(run.status, crate::agents::AgentStatus::Running);
    assert!(
        matches!(
            run.history.last(),
            Some(HistoryItem::Message(m)) if m.role == Role::User && m.text == "and tomorrow?"
        ),
        "the lead's message lands on the agent's transcript"
    );
    app.apply_agent_event("a1", &StreamEvent::Chunk("31°C".into()));
    let notice = app
        .apply_agent_event("a1", &StreamEvent::StreamDone)
        .expect("the follow-up's answer is noticed");
    assert_eq!(notice.result, "31°C");
}

#[test]
fn a_swept_agent_comes_back_with_its_whole_transcript() {
    let mut app = launched_background_agents();
    app.apply_agent_event("a1", &StreamEvent::Chunk("28°C".into()));
    let _ = app.apply_agent_event("a1", &StreamEvent::StreamDone);
    let transcript = app.agent("a1").unwrap().history.clone();
    app.remove_agent("a1");
    assert!(app.agent("a1").is_none(), "swept off the roster");
    app.resume_agent("a1", "Fetch Warsaw weather", "general-purpose", "p");
    let run = app.agent("a1").expect("back on the roster");
    assert_eq!(run.history, transcript, "with everything it said");
    assert!(run.background);
}

#[test]
fn an_agent_long_retired_comes_back_on_its_prompt_alone() {
    let mut app = App::new();
    app.resume_agent("a9", "Search the repo", "explore", "Find the parser");
    let run = app
        .agent("a9")
        .expect("rebuilt from what the registry kept");
    assert_eq!(run.description, "Search the repo");
    assert_eq!(run.agent_type, "explore");
    assert!(run.background, "its answer is owed to the lead");
    assert!(
        matches!(
            run.history.as_slice(),
            [HistoryItem::Message(m)] if m.text == "Find the parser"
        ),
        "{:?}",
        run.history
    );
}

#[test]
fn retirement_keeps_only_the_newest_swept_agents() {
    let mut app = App::new();
    let specs: Vec<AgentSpec> = (0..=crate::agents::AGENT_RETAINED_MAX)
        .map(|n| AgentSpec {
            id: format!("a{n}"),
            description: format!("task {n}"),
            agent_type: crate::agents::GENERAL_PURPOSE.to_string(),
            prompt: "p".into(),
            background: true,
            call_id: None,
            arguments: None,
        })
        .collect();
    app.begin_stream();
    app.start_agent_group(true, &specs);
    for spec in &specs {
        app.remove_agent(&spec.id);
    }
    assert_eq!(app.retired_agents.len(), crate::agents::AGENT_RETAINED_MAX);
    assert!(
        !app.retired_agents.iter().any(|run| run.id == "a0"),
        "the oldest is let go"
    );
    app.clear_conversation();
    assert!(app.retired_agents.is_empty(), "/clear forgets them all");
}

// --- The user's own messages to an agent (`docs/agents/agent-tools.md`) ---

#[test]
fn a_message_the_user_typed_into_an_agent_is_named_in_its_notice() {
    // The user chatted with a background agent in its session view: the
    // lead's notice must say the user wrote it — the lead never did.
    let mut app = launched_background_agents();
    app.queue_agent_chat("a1", "also check Manila");
    app.apply_agent_event(
        "a1",
        &StreamEvent::Steered {
            text: "also check Manila".into(),
        },
    );
    app.apply_agent_event("a1", &StreamEvent::Chunk("31°C".into()));
    let notice = app
        .apply_agent_event("a1", &StreamEvent::StreamDone)
        .expect("a background settle owes a notice");
    assert_eq!(notice.user_messages, ["also check Manila"]);
    let text = notice.context_text();
    assert!(
        text.contains("The user messaged this agent directly")
            && text.contains("- also check Manila"),
        "{text}"
    );
}

#[test]
fn the_leads_own_follow_up_is_never_attributed_to_the_user() {
    let mut app = launched_background_agents();
    app.apply_agent_event("a1", &StreamEvent::StreamDone);
    app.resume_agent("a1", "Fetch Warsaw weather", "general-purpose", "p");
    app.apply_agent_event(
        "a1",
        &StreamEvent::Steered {
            text: "and tomorrow?".into(),
        },
    );
    let notice = app
        .apply_agent_event("a1", &StreamEvent::StreamDone)
        .expect("noticed");
    assert!(notice.user_messages.is_empty(), "the lead sent it");
    assert!(!notice.context_text().contains("The user messaged"));
}

#[test]
fn a_user_chat_with_a_settled_foreground_agent_owes_the_lead_a_notice() {
    // A foreground agent's answer reaches the lead through its group — but
    // a chat the user starts once that group resolved has no other way
    // back, and without it the lead never learns the conversation happened.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    for id in ["a1", "a2"] {
        app.apply_agent_event(id, &StreamEvent::StreamDone);
    }
    app.finish_agent_group(
        false,
        &[
            AgentCallDone {
                id: "a1".into(),
                output: "done".into(),
                ok: true,
            },
            AgentCallDone {
                id: "a2".into(),
                output: "done".into(),
                ok: true,
            },
        ],
    );
    app.agent_chat("a1", "and tomorrow?");
    let run = app.agent("a1").expect("on the roster");
    assert_eq!(run.status, crate::agents::AgentStatus::Running);
    app.apply_agent_event("a1", &StreamEvent::Chunk("31°C".into()));
    let notice = app
        .apply_agent_event("a1", &StreamEvent::StreamDone)
        .expect("the user's conversation is reported to the lead");
    assert_eq!(notice.user_messages, ["and tomorrow?"]);
    assert_eq!(notice.result, "31°C");
}

#[test]
fn a_foreground_agent_steered_in_its_live_group_resolves_with_the_group() {
    // Still inside its group: the group's result carries the answer (and
    // names the user's messages itself), so no notice is owed.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.queue_agent_chat("a1", "also check Manila");
    app.apply_agent_event(
        "a1",
        &StreamEvent::Steered {
            text: "also check Manila".into(),
        },
    );
    assert!(
        app.apply_agent_event("a1", &StreamEvent::StreamDone)
            .is_none()
    );
}

#[test]
fn each_notice_names_only_the_messages_its_own_run_answered() {
    let mut app = launched_background_agents();
    app.queue_agent_chat("a1", "also check Manila");
    app.apply_agent_event(
        "a1",
        &StreamEvent::Steered {
            text: "also check Manila".into(),
        },
    );
    let first = app
        .apply_agent_event("a1", &StreamEvent::StreamDone)
        .expect("noticed");
    assert_eq!(first.user_messages, ["also check Manila"]);
    app.agent_chat("a1", "and Cebu?");
    let second = app
        .apply_agent_event("a1", &StreamEvent::StreamDone)
        .expect("noticed");
    assert_eq!(second.user_messages, ["and Cebu?"]);
}

#[test]
fn a_user_stop_after_a_chat_names_the_chat() {
    let mut app = launched_background_agents();
    app.queue_agent_chat("a1", "also check Manila");
    app.apply_agent_event(
        "a1",
        &StreamEvent::Steered {
            text: "also check Manila".into(),
        },
    );
    let Some(AgentStop::Stopped(Some(notice))) = app.stop_agent("a1") else {
        panic!("a running background agent's stop owes a notice");
    };
    assert_eq!(notice.user_messages, ["also check Manila"]);
}

#[test]
fn the_notice_lists_each_user_message_under_the_outcome() {
    let notice = crate::app::AgentNotice {
        id: "a1".into(),
        description: "Fetch weather".into(),
        status: crate::agents::AgentStatus::Done,
        secs: 35,
        result: "31°C".into(),
        timestamp: String::new(),
        user_messages: vec!["also check Manila".into(), "two\nlines".into()],
        resumed: false,
    };
    assert_eq!(
        notice.context_text(),
        "[background agent] Agent \"Fetch weather\" (a1) completed in 35s.\n\
         The user messaged this agent directly in its session view — these \
         came from the user, not from you:\n\
         - also check Manila\n\
         - two\n  lines\n\
         Final response:\n31°C"
    );
}

// --- A settled agent the user starts again (`docs/agents/agent-tools.md`) ---

/// A lone foreground agent that failed inside the lead's turn, its group
/// already resolved with the failure — where the lead goes on without it.
fn failed_foreground_agent() -> App {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false)[..1]);
    app.set_agent_runtime("a1", std::time::Duration::from_secs(42));
    assert!(
        app.apply_agent_event("a1", &StreamEvent::Error("502 Bad Gateway".into()))
            .is_none(),
        "its group's result carries the failure"
    );
    app.finish_agent_group(
        false,
        &[AgentCallDone {
            id: "a1".into(),
            output: "[agent failed: 502 Bad Gateway]".into(),
            ok: false,
        }],
    );
    app
}

#[test]
fn a_user_message_that_resumes_a_failed_agent_tells_the_lead_at_once() {
    // The reported gap: the lead read `[agent failed: …]` and went on, then
    // the user messaged the agent in its session view and it took its task
    // up again — and the lead heard nothing until that run ended, so it went
    // on believing the agent had failed. The message that brings a settled
    // agent back owes the lead a notice when the run starts.
    let mut app = failed_foreground_agent();
    let notice = app
        .agent_chat("a1", "the gateway is back, carry on")
        .expect("a settled agent the user resumed owes the lead a notice");
    assert!(notice.resumed);
    assert_eq!(notice.id, "a1");
    assert_eq!(
        notice.status,
        crate::agents::AgentStatus::Failed,
        "how the run before it ended — what the lead last heard"
    );
    assert_eq!(notice.user_messages, ["the gateway is back, carry on"]);
    assert_eq!(
        notice.headline(),
        "Agent \"Fetch Warsaw weather\" was resumed by user"
    );
    let text = notice.context_text();
    assert!(
        text.starts_with(
            "[background agent] Agent \"Fetch Warsaw weather\" (a1) is running again: \
             the user resumed it after it failed."
        ),
        "{text}"
    );
    assert!(text.contains("- the gateway is back, carry on"), "{text}");
    assert!(!text.contains("Final response"), "no answer yet: {text}");
    assert_eq!(
        app.agent("a1").expect("on the roster").status,
        crate::agents::AgentStatus::Running,
        "the continuation runs"
    );
}

#[test]
fn reviving_a_finished_agent_tells_the_lead_too() {
    // Not only a failure goes stale: a finished agent the user keeps talking
    // to is working again, and the lead — holding its answer — must not take
    // the files it touches as settled.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false)[..1]);
    app.apply_agent_event("a1", &StreamEvent::Chunk("31°C".into()));
    app.apply_agent_event("a1", &StreamEvent::StreamDone);
    app.finish_agent_group(
        false,
        &[AgentCallDone {
            id: "a1".into(),
            output: "31°C".into(),
            ok: true,
        }],
    );
    let notice = app
        .agent_chat("a1", "and tomorrow?")
        .expect("a finished agent the user resumed owes the lead a notice");
    assert!(notice.resumed);
    assert_eq!(notice.status, crate::agents::AgentStatus::Done);
    assert!(
        notice.context_text().contains("after it finished."),
        "{}",
        notice.context_text()
    );
}

#[test]
fn a_resume_the_lead_still_waits_on_is_carried_by_its_group() {
    // A member of a foreground group still waiting: the lead's wait loop
    // takes the resumed run's answer as the member's result, naming the
    // user's message itself — a notice would tell it twice.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.apply_agent_event("a1", &StreamEvent::Error("502 Bad Gateway".into()));
    assert!(app.agent_chat("a1", "carry on").is_none());
    assert_eq!(
        app.agent("a1").expect("on the roster").status,
        crate::agents::AgentStatus::Running,
        "the run still starts"
    );
}

#[test]
fn a_message_landing_after_the_agent_settled_tells_the_lead_it_resumed() {
    // Typed while the agent wrote its last reply: queued, unread when the run
    // settled, and the agent's own thread starts the next run with it
    // (docs/input/queue.md). The lead heard the agent finish, so it must hear that
    // the user started it again.
    let mut app = launched_background_agents();
    app.queue_agent_chat("a1", "also check Manila");
    let finished = app
        .apply_agent_event("a1", &StreamEvent::StreamDone)
        .expect("a background settle owes a notice");
    assert!(!finished.resumed);
    let notice = app
        .apply_agent_event(
            "a1",
            &StreamEvent::Steered {
                text: "also check Manila".into(),
            },
        )
        .expect("the user's message started it again");
    assert!(notice.resumed);
    assert_eq!(notice.status, crate::agents::AgentStatus::Done);
    assert_eq!(notice.user_messages, ["also check Manila"]);
    assert!(
        notice.context_text().contains("after it finished."),
        "{}",
        notice.context_text()
    );
}

#[test]
fn the_leads_own_resume_owes_it_no_resume_notice() {
    // `agentsend` started the run: the lead knows.
    let mut app = launched_background_agents();
    app.apply_agent_event("a1", &StreamEvent::StreamDone);
    app.resume_agent("a1", "Fetch Warsaw weather", "general-purpose", "p");
    assert!(
        app.apply_agent_event(
            "a1",
            &StreamEvent::Steered {
                text: "and tomorrow?".into(),
            },
        )
        .is_none()
    );
}

#[test]
fn a_message_of_the_leads_read_too_late_tells_it_the_agent_works_again() {
    // `agentsend` to an agent writing its last reply waits for a round that
    // never comes, so its own thread starts the next run with it
    // (docs/input/queue.md). Told of the end alone, the lead would take what it
    // just asked for as done.
    let steered = || StreamEvent::Steered {
        text: "and the docs".into(),
    };
    let mut app = launched_background_agents();
    for _ in 0..2 {
        let finished = app.apply_agent_event("a1", &StreamEvent::StreamDone);
        assert!(!finished.expect("a background settle owes a notice").resumed);
        let notice = app
            .apply_agent_event("a1", &steered())
            .expect("it is at work again");
        assert!(notice.resumed);
        assert!(notice.user_messages.is_empty());
        let headline = notice.headline();
        assert_eq!(headline, "Agent \"Fetch Warsaw weather\" is running again");
        let text = notice.context_text();
        assert!(
            text.contains("is running again: it had something left to read when it finished."),
            "{text}"
        );
        assert!(!text.contains("the user"), "{text}");
        // One it starts itself it knows of, and only that one.
        app.apply_agent_event("a1", &StreamEvent::StreamDone);
        app.resume_agent("a1", "Fetch Warsaw weather", "general-purpose", "p");
        assert!(app.apply_agent_event("a1", &steered()).is_none());
    }
}

#[test]
fn an_agent_whose_end_owes_no_notice_owes_none_of_going_on() {
    // The lead had its answer as the call's result, and would never hear of
    // the end of what it was told had begun.
    let mut app = failed_foreground_agent();
    let note = StreamEvent::Steered {
        text: "[background] note".into(),
    };
    assert!(app.apply_agent_event("a1", &note).is_none());
}

#[test]
fn a_chat_with_an_agent_still_at_work_owes_no_resume_notice() {
    // Nothing settled, so the lead's picture — the agent working on its task
    // — still holds; the answer's notice names the message.
    let mut app = launched_background_agents();
    assert!(app.agent_chat("a1", "also check Manila").is_none());
}

#[test]
fn a_resume_leaves_the_recorded_group_entry_as_its_last_run_ended() {
    // The Ctrl+O cell keeps the outcome the lead read until the resumed run
    // reports its own: a resume is no outcome.
    let mut app = failed_foreground_agent();
    let notice = app.agent_chat("a1", "carry on").expect("owed");
    let generation = app.history_generation();
    app.settle_agent_completion(&notice);
    assert_eq!(app.history_generation(), generation, "nothing to re-render");
    let Some(HistoryItem::AgentGroup(group)) = app
        .history
        .iter()
        .find(|item| matches!(item, HistoryItem::AgentGroup(_)))
    else {
        panic!("group recorded");
    };
    assert_eq!(group.agents[0].status, crate::agents::AgentStatus::Failed);
    assert_eq!(group.agents[0].secs, 42);
}

#[test]
fn the_note_on_a_subagent_says_what_became_of_it_for_auto_modes_reviewer() {
    use crate::agents::AgentStatus;
    use crate::background::{Ended, Ending};
    for (status, resumed, how) in [
        (AgentStatus::Done, false, Ending::Agent(AgentStatus::Done)),
        (
            AgentStatus::Failed,
            false,
            Ending::Agent(AgentStatus::Failed),
        ),
        (AgentStatus::Failed, true, Ending::Resumed),
    ] {
        let notice = crate::app::AgentNotice {
            id: "a1".into(),
            description: "Build the frontend".into(),
            status,
            secs: 0,
            result: String::new(),
            timestamp: String::new(),
            user_messages: Vec::new(),
            resumed,
        };
        let note = notice.note_to_lead();
        assert_eq!(note.text, notice.context_text());
        let what = "Build the frontend".to_string();
        assert_eq!(note.ended, Some(Ended { what, how }));
    }
}

#[test]
fn a_resume_notice_says_the_agent_works_again_and_quotes_the_user() {
    let notice = |status| crate::app::AgentNotice {
        id: "a1".into(),
        description: "Build the frontend".into(),
        status,
        secs: 0,
        result: String::new(),
        timestamp: String::new(),
        user_messages: vec!["the API key is set now".into()],
        resumed: true,
    };
    assert_eq!(
        notice(crate::agents::AgentStatus::Failed).context_text(),
        "[background agent] Agent \"Build the frontend\" (a1) is running again: the \
         user resumed it after it failed. It continues its own conversation, and you \
         will be notified with its final response when it finishes. Leave its task to \
         it — don't redo the work or launch another agent for it; if you need its \
         result to go on, agentoutput with `wait` blocks until it finishes.\n\
         The user messaged this agent directly in its session view — these came from \
         the user, not from you:\n\
         - the API key is set now"
    );
    for (status, after) in [
        (crate::agents::AgentStatus::Done, "after it finished."),
        (
            crate::agents::AgentStatus::Interrupted,
            "after it was stopped.",
        ),
    ] {
        let text = notice(status).context_text();
        assert!(text.contains(after), "{text}");
    }
    assert_eq!(
        notice(crate::agents::AgentStatus::Done).headline(),
        "Agent \"Build the frontend\" was resumed by user"
    );
}

#[test]
fn an_agents_summary_records_when_its_turn_finished() {
    // A subagent's receipt reads like the main turn's
    // (docs/screen/status-indicator.md *The finish time*): the instant its
    // StreamDone landed, read on the local clock, whether or not its
    // session view is open.
    const FINISHED_AT: i64 = 1_797_635_645; // 2026-12-18 23:14:05 UTC
    let mut app = App::new();
    app.set_unix_clock(|| FINISHED_AT);
    app.set_local_offset(|_| 0);
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.apply_agent_event("a1", &StreamEvent::Chunk("the answer".into()));
    app.apply_agent_event("a1", &StreamEvent::StreamDone);
    let summary = app
        .agent("a1")
        .expect("listed")
        .history
        .iter()
        .find_map(|item| match item {
            HistoryItem::Summary(summary) => Some(summary.clone()),
            _ => None,
        })
        .expect("the turn ended on a summary");
    assert_eq!(summary.finished_at, Some(FINISHED_AT));
    assert_eq!(summary.timestamp, "11:14 PM");
}
