//! The conversations the process runs in the background, as the one on
//! screen hears of them (`docs/sessions/background-conversations.md`): how
//! one reads, and what a change in it says.

use super::*;

use std::path::PathBuf;
use std::time::Duration;

/// What the boundary knows of conversation 4, whose turn would have run 75s.
fn facts() -> ConversationFacts {
    ConversationFacts {
        id: 4,
        runtime: Duration::from_secs(75),
        path: Some(PathBuf::from("/sessions/rollout-4.jsonl")),
        ..ConversationFacts::default()
    }
}

/// A conversation with a message, named `title`.
fn titled(title: &str) -> App {
    let mut app = App::new();
    app.record_user_message("port the theme picker to the new kit");
    app.restore_thread_title(Some(title.to_string()));
    app
}

/// A conversation whose turn launched two background agents and ended.
fn with_agents() -> App {
    let mut app = titled("Survey the tests");
    app.begin_stream();
    app.start_agent_group(true, &agent_specs(true));
    let launched = |id: &str| AgentCallDone {
        id: id.to_string(),
        output: "launched".to_string(),
        ok: true,
    };
    app.finish_agent_group(true, &[launched("a1"), launched("a2")]);
    app.end_turn(1);
    app
}

/// Conversation 4 under `title`, in `state`, as the boundary reported it.
fn reported(title: &str, state: ConversationState) -> BackgroundConversation {
    let busy = state != ConversationState::Ready;
    BackgroundConversation {
        id: 4,
        title: title.to_string(),
        state,
        runtime: Duration::from_secs(75),
        waiting: None,
        agents: 0,
        shells: 0,
        running: busy,
        turn_running: busy,
        failed: false,
        path: None,
    }
}

// ===== how one reads =====

#[test]
fn an_idle_conversation_reads_ready_under_its_title() {
    let summary = titled("Port the theme picker").background_summary(facts());
    assert_eq!(summary.id, 4);
    assert_eq!(summary.title, "Port the theme picker");
    assert_eq!(summary.state, ConversationState::Ready);
    assert_eq!(summary.runtime, Duration::ZERO, "no turn, no clock");
    assert!(!summary.running && !summary.turn_running && !summary.failed);
    assert_eq!(summary.waiting, None);
    assert_eq!(
        summary.path,
        Some(PathBuf::from("/sessions/rollout-4.jsonl"))
    );
}

#[test]
fn without_a_title_it_goes_by_its_first_message() {
    let mut app = App::new();
    app.record_user_message("fix   the wrap\nbug");
    assert_eq!(app.background_summary(facts()).title, "fix the wrap bug");
    assert_eq!(
        App::new().background_summary(facts()).title,
        CONVERSATION_UNTITLED,
        "nothing said yet"
    );
}

#[test]
fn a_turn_under_way_reads_working_on_its_clock() {
    let mut app = titled("Port the theme picker");
    app.begin_stream();
    let summary = app.background_summary(facts());
    assert_eq!(summary.state, ConversationState::Working);
    assert_eq!(summary.runtime, Duration::from_secs(75));
    assert!(summary.running && summary.turn_running);
}

#[test]
fn agents_and_a_summary_at_work_read_working() {
    let summary = with_agents().background_summary(facts());
    assert_eq!(summary.state, ConversationState::Working);
    assert_eq!(summary.agents, 2);
    assert!(summary.running);
    assert!(!summary.turn_running, "the turn that launched them ended");
    assert_eq!(summary.runtime, Duration::ZERO);
    let summarizing = titled("Port the theme picker").background_summary(ConversationFacts {
        summarizing: true,
        ..facts()
    });
    assert_eq!(summarizing.state, ConversationState::Working);
    assert!(summarizing.running);
}

#[test]
fn a_shell_alone_leaves_it_ready_but_running() {
    let mut app = titled("Serve the docs");
    app.bg_started("bash_1", "npm run docs", None, true, None);
    let summary = app.background_summary(facts());
    assert_eq!(summary.state, ConversationState::Ready);
    assert_eq!(summary.shells, 1);
    assert!(summary.running, "a shell keeps it open, and a quit asks");
}

#[test]
fn a_prompt_waiting_reads_needs_you_with_what_it_asks() {
    let mut app = titled("Port the theme picker");
    app.begin_stream();
    let summary = app.background_summary(ConversationFacts {
        waiting: Some("Bash command: cargo test".to_string()),
        ..facts()
    });
    assert_eq!(summary.state, ConversationState::NeedsYou);
    assert_eq!(summary.waiting.as_deref(), Some("Bash command: cargo test"));
    assert!(summary.running && summary.turn_running);
    assert!(!summary.failed);
}

#[test]
fn a_failed_turn_reads_needs_you_with_its_reason() {
    let summary = titled("Port the theme picker").background_summary(ConversationFacts {
        failure: Some("HTTP 429: rate limited".to_string()),
        ..facts()
    });
    assert_eq!(summary.state, ConversationState::NeedsYou);
    assert_eq!(
        summary.waiting.as_deref(),
        Some("Turn failed: HTTP 429: rate limited")
    );
    assert!(summary.failed);
    assert!(
        !summary.running,
        "nothing is under way: a quit need not ask"
    );
}

// ===== what a change says =====

#[test]
fn a_prompt_opening_says_the_conversation_needs_you() {
    let before = reported("Port the theme picker", ConversationState::Working);
    let after = reported("Port the theme picker", ConversationState::NeedsYou);
    assert_eq!(
        conversation_news(&before, &after),
        Some((
            "\"Port the theme picker\" needs you".to_string(),
            ToastKind::Info
        ))
    );
}

#[test]
fn a_failed_turn_says_why() {
    let before = reported("Port the theme picker", ConversationState::Working);
    let after = BackgroundConversation {
        waiting: Some("Turn failed: HTTP 429: rate limited".to_string()),
        failed: true,
        running: false,
        turn_running: false,
        ..reported("Port the theme picker", ConversationState::NeedsYou)
    };
    assert_eq!(
        conversation_news(&before, &after),
        Some((
            "\"Port the theme picker\" failed: HTTP 429: rate limited".to_string(),
            ToastKind::Error
        ))
    );
}

#[test]
fn work_ending_says_the_conversation_finished() {
    let before = reported("Port the theme picker", ConversationState::Working);
    let after = BackgroundConversation {
        shells: 1,
        running: true,
        ..reported("Port the theme picker", ConversationState::Ready)
    };
    assert_eq!(
        conversation_news(&before, &after),
        Some((
            "\"Port the theme picker\" finished".to_string(),
            ToastKind::Info
        )),
        "a shell left running is no reason to wait for it"
    );
}

#[test]
fn nothing_else_is_news() {
    use ConversationState::{NeedsYou, Ready, Working};
    for (from, to) in [
        (Working, Working),
        (Ready, Ready),
        (NeedsYou, NeedsYou),
        (NeedsYou, Working),
        (Ready, Working),
        // A prompt answered by nobody, closed with its turn: the
        // conversation was never left working.
        (NeedsYou, Ready),
    ] {
        let before = reported("Port the theme picker", from);
        let after = reported("Port the theme picker", to);
        assert_eq!(
            conversation_news(&before, &after),
            None,
            "{from:?} → {to:?}"
        );
    }
}

#[test]
fn a_long_title_is_cut_so_the_news_still_shows() {
    let title = "Port the theme picker to the page kit and every one of its siblings";
    let before = reported(title, ConversationState::Working);
    let after = reported(title, ConversationState::Ready);
    let (text, _) = conversation_news(&before, &after).expect("news");
    assert_eq!(text, "\"Port the theme picker to the page…\" finished");
}

#[test]
fn leaving_a_working_conversation_says_it_carries_on() {
    assert_eq!(
        left_working_notice(&reported("Fix the wrap bug", ConversationState::Working)),
        Some("\"Fix the wrap bug\" continues in the background".to_string())
    );
    assert_eq!(
        left_working_notice(&reported("Fix the wrap bug", ConversationState::Ready)),
        None
    );
}
