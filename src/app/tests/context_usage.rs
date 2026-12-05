//! The `/context` page (`docs/context/context-usage.md`).

use super::*;

use std::sync::Arc;

use crate::context_usage::{Breakdown, Category, ToolDefinition, UsageLedger};
use crate::stream::TokenUsage;

/// A tool definition whose schema is `size` bytes of `x`.
fn tool(name: &str, size: usize) -> ToolDefinition {
    ToolDefinition {
        name: name.to_string(),
        schema: "x".repeat(size),
    }
}

#[test]
fn the_tool_schemas_estimate_is_what_rides_every_request_beside_the_messages() {
    // Handed to a turn with the gauge, so the compaction measure counts the
    // schemas beside a list it estimates whole (docs/context/background-compaction.md).
    let mut app = App::new();
    assert_eq!(app.tools_estimate(), 0);
    app.set_tool_definitions(Arc::from(vec![tool("bash", 4_000)]));
    let one = app.tools_estimate();
    assert!(one > 0);
    app.set_tool_definitions(Arc::from(vec![tool("bash", 4_000), tool("read", 2_000)]));
    assert!(app.tools_estimate() > one);
}

/// An app with a system prompt, a tool set and a short conversation.
fn session() -> App {
    let mut app = App::new();
    app.set_system_prompt(Some("# System prompt\n\nBe terse.".to_string()));
    app.set_tool_definitions(Arc::from(vec![tool("bash", 4_000), tool("read", 2_000)]));
    app.record_user_message("hello there");
    app
}

/// The page's highlighted row.
fn selected(app: &App) -> ContextUsageRow {
    app.context_usage
        .as_ref()
        .expect("the page is open")
        .selected
}

/// The open page's tokens for `category` (0 when the window holds none).
fn tokens(app: &App, category: Category) -> usize {
    app.context_usage
        .as_ref()
        .expect("the page is open")
        .breakdown
        .slice(category)
        .map_or(0, |slice| slice.tokens)
}

// ===== the command =====

#[test]
fn the_palette_lists_context_right_after_compact() {
    let names: Vec<&str> = COMMANDS.iter().map(|c| c.name.as_ref()).collect();
    let context = names
        .iter()
        .position(|n| *n == "context")
        .expect("/context is registered");
    assert_eq!(
        names[context - 1],
        "compact",
        "the window's two commands sit together"
    );
    assert_eq!(
        COMMANDS[context].description,
        "Show what fills the context window"
    );
    assert_eq!(COMMANDS[context].effect, CommandEffect::Context);
}

#[test]
fn slash_context_opens_the_page_idle_and_mid_turn() {
    for mid_turn in [false, true] {
        let mut app = session();
        if mid_turn {
            app.begin_stream();
        }
        app.shortcuts_open = true;
        type_str(&mut app, "/context");
        assert_eq!(
            app.on_key(key(KeyCode::Enter)),
            Action::OpenContextUsage,
            "mid-turn {mid_turn}"
        );
        assert!(app.context_usage.is_some(), "mid-turn {mid_turn}");
        assert!(app.input.is_empty(), "the command token is consumed");
        assert!(app.command_menu.is_none());
        assert!(!app.shortcuts_open, "the bands sharing the composer close");
    }
}

#[test]
fn the_page_opens_on_the_largest_category() {
    // The first answer on screen is "what is using my context?".
    let mut app = session();
    app.open_context_usage();
    assert_eq!(
        selected(&app),
        ContextUsageRow::Slice(Category::SystemTools)
    );
    // A conversation that outweighs everything else is what it opens on.
    let mut app = App::new();
    app.record_user_message(&"word ".repeat(400));
    app.open_context_usage();
    assert_eq!(selected(&app), ContextUsageRow::Slice(Category::Messages));
}

#[test]
fn the_page_counts_the_window_the_session_sends() {
    let mut app = session();
    app.set_user_instructions(Some(format!(
        "{}\n\nContents of /repo/AGENTS.md (project instructions, checked into the codebase):\n\nUse TDD.",
        crate::project_doc::INSTRUCTIONS_PREAMBLE
    )));
    app.set_listings(Some(crate::skills::skill_section("- dataviz: Charts")));
    app.open_context_usage();
    let page = app.context_usage.as_ref().expect("open");
    let order: Vec<Category> = page.breakdown.slices.iter().map(|s| s.category).collect();
    assert_eq!(
        order,
        [
            Category::SystemPrompt,
            Category::SystemTools,
            Category::ProjectDocs,
            Category::Skills,
            Category::Messages,
        ]
    );
    // The tool schemas are counted as sent, the messages as derived.
    assert_eq!(
        tokens(&app, Category::SystemTools),
        count_tokens(&"x".repeat(4_000)) + count_tokens(&"x".repeat(2_000))
    );
    assert_eq!(
        tokens(&app, Category::Messages),
        count_tokens("hello there")
    );
}

// ===== the rows =====

#[test]
fn the_conversations_parts_name_what_the_user_did_not_type() {
    // An app notice rides as user-role text merged with the next typed
    // message; the page counts it apart, from the origins the derivation
    // notes, instead of as something the user said.
    let mut app = session();
    app.history.push(HistoryItem::Message(Message {
        role: Role::System,
        text: "Copied last message to clipboard".to_string(),
        timestamp: String::new(),
        images: Vec::new(),
    }));
    app.record_user_message("next");
    app.open_context_usage();
    let page = app.context_usage.as_ref().expect("open");
    let parts = &page
        .breakdown
        .slice(Category::Messages)
        .expect("listed")
        .parts;
    let notices = parts
        .iter()
        .find(|part| part.label == "App notices")
        .expect("the notice is its own part");
    assert_eq!(
        notices.tokens,
        count_tokens("[system] Copied last message to clipboard")
    );
    assert!(parts.iter().any(|part| part.label == "Your messages"));
}

#[test]
fn the_rows_are_the_slices_then_the_room_left() {
    let mut app = session();
    app.open_context_usage();
    let slices = vec![
        ContextUsageRow::Slice(Category::SystemPrompt),
        ContextUsageRow::Slice(Category::SystemTools),
        ContextUsageRow::Slice(Category::Messages),
    ];
    // No window known: nothing to say about the room left.
    assert_eq!(app.context_usage_rows(), slices);
    assert_eq!(app.context_usage_window(), None);
    assert_eq!(app.context_usage_threshold(), None);
    // A window: the free space, then the headroom auto-compact keeps.
    app.set_context_window(Some(200_000));
    let mut with_room = slices.clone();
    with_room.extend([ContextUsageRow::Free, ContextUsageRow::AutoCompact]);
    assert_eq!(app.context_usage_rows(), with_room);
    assert_eq!(app.context_usage_window(), Some(200_000));
    // The line a running turn swaps a summary in at — background
    // compaction's ceiling, the window less 15% (docs/context/background-compaction.md).
    assert_eq!(app.context_usage_threshold(), Some(170_000));
    // Auto compact off: no headroom is kept, so there is no row for it.
    app.settings.auto_compact = false;
    let mut free_only = slices;
    free_only.push(ContextUsageRow::Free);
    assert_eq!(app.context_usage_rows(), free_only);
    assert_eq!(app.context_usage_threshold(), None);
}

// ===== keys =====

#[test]
fn arrows_move_the_highlight_wrapping_and_home_end_jump() {
    let mut app = session();
    app.set_context_window(Some(200_000));
    app.open_context_usage();
    let rows = app.context_usage_rows();
    app.context_usage.as_mut().expect("open").selected = rows[0];
    assert_eq!(app.on_key(key(KeyCode::Down)), Action::None);
    assert_eq!(selected(&app), rows[1]);
    app.on_key(key(KeyCode::Up));
    app.on_key(key(KeyCode::Up));
    assert_eq!(
        selected(&app),
        *rows.last().expect("rows"),
        "↑ wraps to the last"
    );
    app.on_key(key(KeyCode::Down));
    assert_eq!(selected(&app), rows[0], "↓ wraps to the first");
    app.on_key(key(KeyCode::End));
    assert_eq!(selected(&app), *rows.last().expect("rows"));
    app.on_key(key(KeyCode::Home));
    assert_eq!(selected(&app), rows[0]);
}

#[test]
fn esc_and_ctrl_c_close_the_page() {
    for close in [key(KeyCode::Esc), ctrl('c')] {
        let mut app = session();
        app.open_context_usage();
        assert_eq!(app.on_key(close), Action::CloseContextUsage);
        assert!(app.context_usage.is_none());
        assert_eq!(app.view, View::Conversation, "Ctrl+C never quits from here");
    }
}

#[test]
fn ctrl_d_opens_the_raw_context_over_the_open_page() {
    // The two read-only overlays show what the page measures, so they pass
    // through — the permission prompt's rule — and the page waits behind.
    let mut app = session();
    app.open_context_usage();
    assert_eq!(app.on_key(ctrl('d')), Action::ToggleContextDebug);
    assert_eq!(app.view, View::ContextDebug);
    assert!(app.context_usage.is_some(), "the page stays open behind it");
    app.on_key(key(KeyCode::Esc));
    assert_eq!(app.view, View::Conversation);
    assert!(app.context_usage.is_some(), "and is there on the way back");
    assert_eq!(app.on_key(ctrl('o')), Action::ToggleToolView);
    assert_eq!(app.view, View::ToolOutput);
}

#[test]
fn the_transcript_over_the_page_never_arms_a_rewind() {
    // Ctrl+O from the page is a look at the transcript, not a way into the
    // Esc-Esc backtrack: its idle Esc began the preview, whose Enter rewound
    // the conversation (and, with checkpoints, the files) under a page that
    // stayed open over the recalled draft. Esc goes back to the page.
    let mut app = session();
    app.open_context_usage();
    app.on_key(ctrl('o'));
    assert_eq!(app.view, View::ToolOutput);
    assert!(
        !app.overlay_esc_backtracks(),
        "the hint must not offer a rewind"
    );
    app.on_key(key(KeyCode::Esc));
    assert_eq!(app.backtrack.selected, None, "no preview began");
    assert_eq!(app.view, View::Conversation, "Esc closed the transcript");
    assert!(app.context_usage.is_some(), "back on the page");
    assert_eq!(app.history.len(), 1, "nothing was rewound");
}

#[test]
fn every_other_key_is_swallowed() {
    let mut app = session();
    app.open_context_usage();
    let before = selected(&app);
    for code in [
        KeyCode::Char('x'),
        KeyCode::Char('/'),
        KeyCode::Enter,
        KeyCode::Tab,
        KeyCode::Backspace,
    ] {
        assert_eq!(app.on_key(key(code)), Action::None, "{code:?}");
    }
    assert!(app.input.is_empty(), "nothing reached the composer");
    assert!(app.context_usage.is_some());
    assert_eq!(selected(&app), before);
}

#[test]
fn the_page_blanks_the_ctrl_b_hint_it_would_swallow() {
    let mut app = session();
    app.set_command_elapsed(Some(std::time::Duration::from_secs(9)));
    assert!(app.background_hint_elapsed().is_some());
    app.open_context_usage();
    assert_eq!(app.background_hint_elapsed(), None);
}

// ===== live =====

#[test]
fn refresh_recounts_when_the_conversation_moves_and_only_then() {
    let mut app = session();
    app.open_context_usage();
    // A sentinel in place of the count: an unchanged window keeps it.
    let sentinel = Breakdown::default();
    app.context_usage.as_mut().expect("open").breakdown = sentinel.clone();
    app.refresh_context_usage();
    assert_eq!(
        app.context_usage.as_ref().expect("open").breakdown,
        sentinel,
        "nothing changed, nothing was recounted"
    );
    // A message lands: the next refresh counts it — as the derivation sends
    // it, merged into the user entry before it (the join costs a token).
    app.record_user_message("and another thing");
    app.refresh_context_usage();
    assert_eq!(
        tokens(&app, Category::Messages),
        count_tokens("hello there\n\nand another thing")
    );
}

#[test]
fn a_new_tool_set_recounts_and_the_same_one_does_not() {
    let mut app = session();
    app.open_context_usage();
    let sentinel = Breakdown::default();
    app.context_usage.as_mut().expect("open").breakdown = sentinel.clone();
    // The boundary pulls the set every loop bottom: the same content is no
    // change, whatever handle it arrives in.
    app.set_tool_definitions(Arc::from(vec![tool("bash", 4_000), tool("read", 2_000)]));
    app.refresh_context_usage();
    assert_eq!(
        app.context_usage.as_ref().expect("open").breakdown,
        sentinel
    );
    // An MCP server connected.
    app.set_tool_definitions(Arc::from(vec![
        tool("bash", 4_000),
        tool("read", 2_000),
        tool("mcp__deepwiki__ask_question", 600),
    ]));
    app.refresh_context_usage();
    assert_eq!(
        tokens(&app, Category::McpTools),
        count_tokens(&"x".repeat(600))
    );
}

#[test]
fn a_highlight_whose_row_is_gone_moves_to_the_largest() {
    let mut app = session();
    app.set_context_window(Some(200_000));
    app.open_context_usage();
    app.context_usage.as_mut().expect("open").selected = ContextUsageRow::AutoCompact;
    app.settings.auto_compact = false;
    app.refresh_context_usage();
    assert_eq!(
        selected(&app),
        ContextUsageRow::Slice(Category::SystemTools)
    );
}

#[test]
fn the_highlight_follows_the_largest_slice_until_the_user_moves_it() {
    // The pure core counts the page as it opens and the boundary hands the
    // tool set over right after: a highlight that stayed on what was largest
    // a moment before the tools were known opened on the system prompt
    // (smoke Phase 144).
    let mut app = App::new();
    app.set_system_prompt(Some("# System prompt\n\nBe terse.".to_string()));
    app.record_user_message("hello there");
    app.open_context_usage();
    assert_eq!(
        selected(&app),
        ContextUsageRow::Slice(Category::SystemPrompt)
    );
    app.set_tool_definitions(Arc::from(vec![tool("bash", 4_000)]));
    app.refresh_context_usage();
    assert_eq!(
        selected(&app),
        ContextUsageRow::Slice(Category::SystemTools)
    );
    // Once the user picks a row, a recount leaves the highlight on it.
    app.on_key(key(KeyCode::Up));
    let picked = selected(&app);
    assert_eq!(picked, ContextUsageRow::Slice(Category::SystemPrompt));
    app.set_tool_definitions(Arc::from(vec![tool("bash", 8_000)]));
    app.refresh_context_usage();
    assert_eq!(selected(&app), picked);
}

#[test]
fn a_clear_recounts_to_an_empty_conversation() {
    let mut app = session();
    app.open_context_usage();
    app.clear_conversation();
    app.refresh_context_usage();
    assert_eq!(tokens(&app, Category::Messages), 0);
    assert!(
        tokens(&app, Category::SystemTools) > 0,
        "the fixed costs ride the first request regardless"
    );
}

// ===== inside an agent session view =====

#[test]
fn inside_an_agent_view_the_page_is_the_agents_window() {
    let mut app = session();
    app.set_context_window(Some(200_000));
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.set_agent_system_prompt(Some("You are a subagent.".to_string()));
    app.set_agent_tool_definitions(Arc::from(vec![tool("read", 500)]));
    app.set_agent_context_window(Some(100_000));
    app.open_agent_view("a1");
    app.open_context_usage();
    // Its own prompt, its own tools, its own transcript (its launch prompt).
    assert_eq!(
        tokens(&app, Category::SystemPrompt),
        count_tokens("You are a subagent.")
    );
    assert_eq!(
        tokens(&app, Category::SystemTools),
        count_tokens(&"x".repeat(500))
    );
    assert_eq!(
        tokens(&app, Category::Messages),
        count_tokens("What is the weather in Warsaw?")
    );
    // Its own window, and the headroom it compacts at: a subagent compacts
    // against its own window too (docs/context/background-compaction.md *Subagents*).
    assert_eq!(app.context_usage_window(), Some(100_000));
    assert_eq!(
        app.context_usage_threshold(),
        Some(crate::compaction::ceiling(100_000))
    );
    assert!(
        app.context_usage_rows()
            .contains(&ContextUsageRow::AutoCompact)
    );
    // Leaving the view, the next refresh counts the lead's window again.
    app.close_agent_view();
    app.refresh_context_usage();
    assert_eq!(
        tokens(&app, Category::SystemTools),
        count_tokens(&"x".repeat(4_000)) + count_tokens(&"x".repeat(2_000))
    );
}

#[test]
fn inside_an_agent_view_the_tools_its_transcript_loaded_ride_with_its_own() {
    // Tool search splits a subagent's tools as it does the lead's
    // (docs/tools/tool-search.md *Subagents*): what its own transcript loaded
    // rides its next request, and the rest is held back.
    let mut app = session();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.set_agent_tool_definitions(Arc::from(vec![tool("read", 500)]));
    app.set_agent_deferred_tool_definitions(Arc::from(vec![
        tool("taskcreate", 900),
        tool("mcp__github__create_issue", 1_500),
    ]));
    for event in [
        StreamEvent::ToolStart {
            name: "ToolSearch".into(),
            args: "select:taskcreate".into(),
            detail: None,
            arguments: Some(r#"{"query":"select:taskcreate"}"#.into()),
        },
        StreamEvent::ToolAnswered {
            display: "Loaded 1 tool: taskcreate".into(),
            result: "Loaded: taskcreate\nThey are in your tool list now — call them directly."
                .into(),
            truncated: false,
            run: crate::stream::ToolRun::default(),
        },
    ] {
        app.apply_agent_event("a1", &event);
    }
    app.open_agent_view("a1");
    app.open_context_usage();
    assert_eq!(
        tokens(&app, Category::SystemTools),
        count_tokens(&"x".repeat(500)) + count_tokens(&"x".repeat(900)),
        "the loaded tool rides the agent's request"
    );
    let held = app
        .context_usage
        .as_ref()
        .and_then(|page| page.breakdown.held_back)
        .expect("the server's tool still waits");
    assert_eq!(held.tools, 1);
    assert_eq!(held.tokens, count_tokens(&"x".repeat(1_500)));
}

// ===== the usage ledgers =====

#[test]
fn usage_frames_feed_the_last_request_and_the_ledger() {
    let mut app = App::new();
    assert_eq!(app.last_usage(), None);
    assert_eq!(app.usage_since_launch(), UsageLedger::default());
    app.begin_stream();
    let first = TokenUsage {
        input: 9_000,
        output: 300,
        cached: 8_000,
        cache_write: 500,
        reasoning: 0,
    };
    let second = TokenUsage {
        input: 10_000,
        output: 200,
        cached: 9_000,
        ..TokenUsage::default()
    };
    app.apply_usage(&first);
    app.apply_usage(&second);
    assert_eq!(app.last_usage(), Some(second));
    assert_eq!(
        app.usage_since_launch(),
        UsageLedger {
            requests: 2,
            input: 19_000,
            output: 500,
            cached: 17_000,
            cache_write: 500,
        }
    );
    // A `/clear` is a new conversation, not a refund: the ledger stays,
    // while the last request — a fact about the conversation that went —
    // goes with it.
    app.clear_conversation();
    assert_eq!(app.last_usage(), None);
    assert_eq!(app.usage_since_launch().requests, 2);
}

#[test]
fn a_replaced_conversation_takes_its_last_request_with_it() {
    // "Last request" describes what the provider was last sent. A /resume
    // load, a rewind and a compaction each replace the conversation on
    // screen, so it would describe one that is gone — after a compaction,
    // the summarizer's own request. The session's spend stays.
    let frame = TokenUsage {
        input: 4_000,
        output: 40,
        cached: 3_000,
        ..TokenUsage::default()
    };
    let with_frame = || {
        let mut app = session();
        app.begin_stream();
        app.apply_usage(&frame);
        app.finish_stream();
        app.record_user_message("and one more");
        assert_eq!(app.last_usage(), Some(frame));
        app
    };
    let mut resumed = with_frame();
    resumed.load_session(vec![]);
    assert_eq!(resumed.last_usage(), None, "a /resume load");
    let mut rewound = with_frame();
    rewound.backtrack.selected = Some(0);
    rewound.confirm_backtrack();
    assert_eq!(rewound.last_usage(), None, "a rewind");
    let mut compacted = with_frame();
    compacted.begin_compact(false);
    compacted.apply_usage(&frame);
    compacted.push_chunk("gist");
    compacted.finish_compact(0);
    assert_eq!(compacted.last_usage(), None, "a compaction");
    assert_eq!(
        compacted.usage_since_launch().requests,
        2,
        "the summarizer's request is still spend"
    );
}

#[test]
fn a_subagents_frames_feed_its_own_ledger_and_the_sessions() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    let frame = TokenUsage {
        input: 4_000,
        output: 100,
        cached: 1_000,
        ..TokenUsage::default()
    };
    app.apply_agent_event("a1", &StreamEvent::Usage(frame));
    let run = app.agent("a1").expect("a1 is on the roster");
    assert_eq!(run.last_usage, Some(frame));
    assert_eq!(run.usage.requests, 1);
    assert_eq!(run.usage.input, 4_000);
    assert_eq!(
        app.usage_since_launch().input,
        4_000,
        "since launch counts every request the session made"
    );
    assert_eq!(
        app.last_usage(),
        None,
        "the lead's own last request is its own"
    );
}

#[test]
fn a_subagents_summary_is_spend_since_launch_and_nothing_else() {
    // Its background summary was billed (docs/context/background-compaction.md
    // *Subagents*): the session's ledger and the agent's own have it, and
    // neither the agent's last request nor the lead's moves.
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    let frame = TokenUsage {
        input: 9_000,
        output: 400,
        ..TokenUsage::default()
    };
    app.apply_agent_event("a1", &StreamEvent::CompactionUsage(frame));
    let run = app.agent("a1").expect("a1 is on the roster");
    assert_eq!(run.last_usage, None);
    assert_eq!((run.usage.requests, run.usage.input), (1, 9_000));
    assert_eq!(app.usage_since_launch().input, 9_000);
    assert_eq!(app.last_usage(), None);
}

// ===== counted in the provider's tokens (docs/context/token-estimate.md) =====

/// Teach `app` that its provider counts the conversation's growth at three
/// halves of the estimate: two usage frames around `added`.
fn teach_three_halves(app: &mut App, added: &str) {
    app.begin_stream();
    let (first, _) = app.estimate_context();
    app.apply_usage(&usage_of(first + 1_000, 0));
    app.record_user_message(added);
    let (second, _) = app.estimate_context();
    app.apply_usage(&usage_of(first + 1_000 + (second - first) * 3 / 2, 0));
}

#[test]
fn the_page_counts_in_what_the_providers_reports_taught() {
    // Its total then reads like the footer's gauge, which is kept in the
    // provider's own count.
    let mut app = session();
    teach_three_halves(&mut app, &"word ".repeat(600));
    let calibration = app.context_calibration();
    assert!(calibration.ratio_permille() > 1_400, "{calibration:?}");
    app.open_context_usage();
    let raw = |size| count_tokens(&"x".repeat(size)) as u64;
    assert_eq!(
        tokens(&app, Category::SystemTools) as u64,
        calibration.correct(raw(4_000)) + calibration.correct(raw(2_000))
    );
}

#[test]
fn a_lesson_from_the_provider_recounts_the_open_page() {
    // Nothing in the window moved — how it is counted did.
    let mut app = session();
    app.begin_stream();
    let (first, _) = app.estimate_context();
    app.apply_usage(&usage_of(first + 1_000, 0));
    app.record_user_message(&"word ".repeat(600));
    app.open_context_usage();
    let before = tokens(&app, Category::SystemTools);
    let (second, _) = app.estimate_context();
    app.apply_usage(&usage_of(first + 1_000 + (second - first) * 3 / 2, 0));
    app.refresh_context_usage();
    assert!(tokens(&app, Category::SystemTools) > before);
}

// ===== tool search (docs/tools/tool-search.md) =====

#[test]
fn a_deferred_tool_the_conversation_loaded_is_counted_with_the_tools_the_request_carries() {
    let mut app = session();
    app.set_deferred_tool_definitions(Arc::from(vec![
        tool("taskcreate", 900),
        tool("mcp__github__create_issue", 1_500),
    ]));
    app.open_context_usage();
    let before = tokens(&app, Category::SystemTools);
    let held = app
        .context_usage
        .as_ref()
        .and_then(|page| page.breakdown.held_back)
        .expect("both wait");
    assert_eq!(held.tools, 2);
    // The model loads the task tools.
    app.begin_stream();
    app.start_tool(
        "ToolSearch",
        "select:taskcreate",
        Some(r#"{"query":"select:taskcreate"}"#),
    );
    app.answer_tool(
        "Loaded 1 tool: taskcreate",
        "Loaded: taskcreate\nThey are in your tool list now — call them directly.",
    );
    app.end_turn(1);
    app.refresh_context_usage();
    assert_eq!(
        tokens(&app, Category::SystemTools),
        before + count_tokens(&"x".repeat(900)),
        "the loaded tool rides the request now"
    );
    let held = app
        .context_usage
        .as_ref()
        .and_then(|page| page.breakdown.held_back)
        .expect("the server's tool still waits");
    assert_eq!(held.tools, 1);
    assert_eq!(held.tokens, count_tokens(&"x".repeat(1_500)));
}

#[test]
fn the_gauge_estimated_whole_counts_the_deferred_tools_the_conversation_loaded() {
    // The gauge stands in for a turn's first request in the compaction
    // measure (docs/context/background-compaction.md), so a whole estimate
    // counts the loaded tools that request carries, as the page does.
    let estimate = |deferred: Vec<ToolDefinition>| {
        let mut app = session();
        app.set_deferred_tool_definitions(Arc::from(deferred));
        app.begin_stream();
        app.start_tool(
            "ToolSearch",
            "select:taskcreate",
            Some(r#"{"query":"select:taskcreate"}"#),
        );
        app.answer_tool(
            "Loaded 1 tool: taskcreate",
            "Loaded: taskcreate\nThey are in your tool list now — call them directly.",
        );
        app.end_turn(1);
        app.estimate_context().0
    };
    let loaded = estimate(vec![
        tool("taskcreate", 900),
        tool("mcp__github__create_issue", 1_500),
    ]);
    // The same conversation with nothing deferred loads nothing.
    let inline = estimate(Vec::new());
    assert_eq!(
        loaded - inline,
        u64::try_from(count_tokens(&"x".repeat(900))).unwrap()
    );
}
