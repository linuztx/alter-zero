//! `/goal`'s app side (`docs/slash-commands/goal.md`): the command idle and
//! mid-turn, the notes it records or owes to the turn's end, the goal turns
//! and the prompt each opens on, the budget and the no-progress breaker, the
//! pauses Esc and errors make, the tool call's mirror, and the rewinds.

use super::*;
use crate::goal::{
    BlockReason, DEFAULT_GOAL_TURNS, GOAL_TOOL_DISPLAY, GoalEvent, GoalStatus, MAX_OBJECTIVE_CHARS,
    PauseReason,
};

/// Press `code` over `draft`, put straight into the composer.
fn press_on(app: &mut App, draft: &str, code: KeyCode) -> Action {
    app.input = TextArea::from_text(draft);
    app.on_key(key(code))
}

/// The goal notes `action` says the command recorded — empty for any other
/// action.
fn recorded(action: &Action) -> Vec<GoalEvent> {
    match action {
        Action::Goal { notes, .. } => notes.iter().map(|note| note.event).collect(),
        _ => Vec::new(),
    }
}

/// The events of `notes`, in order.
fn events_of(notes: &[GoalNote]) -> Vec<GoalEvent> {
    notes.iter().map(|note| note.event).collect()
}

/// The events of every goal note in history, oldest first.
fn events(app: &App) -> Vec<GoalEvent> {
    app.history
        .iter()
        .filter_map(|item| match item {
            HistoryItem::Goal(note) => Some(note.event),
            _ => None,
        })
        .collect()
}

/// An idle app whose goal `objective` was just set.
fn with_goal(objective: &str) -> App {
    let mut app = App::new();
    let action = press_on(&mut app, &format!("/goal {objective}"), KeyCode::Enter);
    assert_eq!(recorded(&action), [GoalEvent::Set { replaced: false }]);
    app
}

/// The live goal's status.
fn status(app: &App) -> Option<GoalStatus> {
    app.goal().map(|goal| goal.status)
}

/// Finish the running turn the boundary's way: `reply` streamed (nothing when
/// empty), the summary recorded after `secs`, then the goal settled.
fn finish_turn(app: &mut App, reply: &str, secs: u64) -> Vec<GoalNote> {
    if !reply.is_empty() {
        app.push_chunk(reply);
    }
    app.finish_stream();
    app.end_turn(secs);
    app.settle_goal()
}

/// One whole goal turn: begun, `reply` streamed, ended after `secs`, settled.
fn goal_turn(app: &mut App, reply: &str, secs: u64) -> Vec<GoalNote> {
    app.begin_goal_turn().expect("a goal turn is due");
    app.begin_stream();
    finish_turn(app, reply, secs)
}

/// The agent's `updategoal` call reporting `status`, resolved `ok` or not.
fn goal_call(app: &mut App, status: &str, ok: bool) {
    let arguments = format!(r#"{{"status":"{status}"}}"#);
    app.start_tool(GOAL_TOOL_DISPLAY, status, Some(&arguments));
    app.end_tool("answer", ok);
}

// ===== the command =====

#[test]
fn enter_on_a_goal_draft_sets_the_goal_and_records_its_note() {
    let mut app = App::new();
    let action = press_on(&mut app, "/goal Fix the importer", KeyCode::Enter);
    let Action::Goal { notes, toast } = &action else {
        panic!("a goal command, not a message: {action:?}");
    };
    assert_eq!(*toast, None, "idle, the note says it");
    assert_eq!(events_of(notes), [GoalEvent::Set { replaced: false }]);
    assert!(
        notes[0].text.is_empty(),
        "the first turn's prompt carries it"
    );
    let goal = app.goal().expect("the goal is set");
    assert_eq!(goal.objective, "Fix the importer");
    assert_eq!(goal.status, GoalStatus::Active);
    assert_eq!(goal.max_turns, DEFAULT_GOAL_TURNS);
    assert_eq!(notes[0].goal.as_ref(), Some(goal));
    assert_eq!(events(&app), [GoalEvent::Set { replaced: false }]);
    assert!(app.input.is_empty());
    assert!(
        app.goal_turn_due(),
        "idle with an active goal: its turn is due"
    );
    // ↑ recalls the command as it was typed.
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.input.text(), "/goal Fix the importer");
}

#[test]
fn tab_on_a_goal_draft_is_the_command_too() {
    let mut app = App::new();
    let action = press_on(&mut app, "/Goal Fix the importer", KeyCode::Tab);
    assert_eq!(recorded(&action), [GoalEvent::Set { replaced: false }]);
    assert_eq!(
        app.goal().map(|goal| goal.objective.as_str()),
        Some("Fix the importer")
    );
}

#[test]
fn a_goal_draft_mid_turn_is_never_steered_or_queued() {
    let mut app = App::new();
    app.record_user_message("hi");
    app.begin_stream();
    for code in [KeyCode::Enter, KeyCode::Tab] {
        let action = press_on(&mut app, "/goal Fix it", code);
        assert!(
            matches!(action, Action::Goal { .. }),
            "{code:?}: {action:?}"
        );
    }
    assert!(app.queued.is_empty(), "never queued");
    assert!(app.steered.is_empty(), "never steered");
}

#[test]
fn a_goal_set_mid_turn_owes_its_note_to_the_turns_end() {
    let mut app = App::new();
    app.record_user_message("hi");
    app.begin_stream();
    let action = press_on(&mut app, "/goal Fix it", KeyCode::Enter);
    assert_eq!(
        action,
        Action::Goal {
            notes: Vec::new(),
            toast: Some(GOAL_SET_MID_TURN_NOTICE.to_string()),
        },
        "nothing records mid-turn"
    );
    assert!(events(&app).is_empty());
    assert_eq!(
        status(&app),
        Some(GoalStatus::Active),
        "the goal is set now"
    );
    assert!(!app.goal_turn_due(), "a turn is running");
    let settled = finish_turn(&mut app, "Hello.", 3);
    assert_eq!(events_of(&settled), [GoalEvent::Set { replaced: false }]);
    assert_eq!(events(&app), [GoalEvent::Set { replaced: false }]);
    assert!(
        matches!(app.history.last(), Some(HistoryItem::Goal(_))),
        "the note follows the turn's summary"
    );
    assert_eq!(
        app.goal().map(|goal| goal.turns),
        Some(0),
        "not a goal turn"
    );
    assert!(app.goal_turn_due());
}

#[test]
fn in_shell_mode_a_goal_draft_is_a_command_line() {
    let mut app = App::new();
    type_str(&mut app, "!/goal x");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::RunShell("/goal x".to_string())
    );
    assert!(app.goal().is_none());
}

#[test]
fn a_queued_follow_up_goes_before_the_next_goal_turn() {
    let mut app = with_goal("Fix it");
    app.queued.push_back(batch(&["and the docs"]));
    assert!(!app.goal_turn_due());
}

#[test]
fn pause_resume_and_clear_record_their_notes_when_idle() {
    let mut app = with_goal("Fix it");
    let paused = press_on(&mut app, "/goal pause", KeyCode::Enter);
    let Action::Goal { notes, toast: None } = &paused else {
        panic!("{paused:?}");
    };
    assert_eq!(events_of(notes), [GoalEvent::Paused(PauseReason::User)]);
    assert_eq!(
        notes[0].text,
        GoalEvent::Paused(PauseReason::User).agent_text(),
        "the agent is told"
    );
    assert_eq!(status(&app), Some(GoalStatus::Paused));
    assert!(!app.goal_turn_due());
    let resumed = press_on(&mut app, "/goal Resume", KeyCode::Enter);
    assert_eq!(recorded(&resumed), [GoalEvent::Resumed { granted: 0 }]);
    assert!(app.goal_turn_due());
    let cleared = press_on(&mut app, "/goal clear", KeyCode::Enter);
    let Action::Goal { notes, .. } = &cleared else {
        panic!("{cleared:?}");
    };
    assert_eq!(events_of(notes), [GoalEvent::Cleared]);
    assert_eq!(notes[0].goal, None);
    assert_eq!(notes[0].text, GoalEvent::Cleared.agent_text());
    assert!(app.goal().is_none());
    assert_eq!(
        events(&app),
        [
            GoalEvent::Set { replaced: false },
            GoalEvent::Paused(PauseReason::User),
            GoalEvent::Resumed { granted: 0 },
            GoalEvent::Cleared,
        ]
    );
}

#[test]
fn pause_resume_and_clear_mid_turn_apply_now_and_note_later() {
    let mut app = with_goal("Fix it");
    app.begin_goal_turn().expect("due");
    app.begin_stream();
    for (draft, toast, live) in [
        (
            "/goal pause",
            GOAL_PAUSED_MID_TURN_NOTICE,
            Some(GoalStatus::Paused),
        ),
        (
            "/goal resume",
            GOAL_RESUMED_MID_TURN_NOTICE,
            Some(GoalStatus::Active),
        ),
        ("/goal clear", GOAL_CLEARED_MID_TURN_NOTICE, None),
    ] {
        assert_eq!(
            press_on(&mut app, draft, KeyCode::Enter),
            Action::Goal {
                notes: Vec::new(),
                toast: Some(toast.to_string()),
            },
            "{draft}"
        );
        assert_eq!(status(&app), live, "{draft}");
    }
    let settled = finish_turn(&mut app, "Working.", 2);
    assert_eq!(
        events_of(&settled),
        [
            GoalEvent::Paused(PauseReason::User),
            GoalEvent::Resumed { granted: 0 },
            GoalEvent::Cleared,
        ]
    );
    assert!(!app.goal_turn_due());
}

#[test]
fn a_control_word_with_more_after_it_is_an_objective() {
    let mut app = with_goal("Fix it");
    let action = press_on(&mut app, "/goal pause the cron job", KeyCode::Enter);
    assert_eq!(recorded(&action), [GoalEvent::Set { replaced: true }]);
    assert_eq!(
        app.goal().map(|goal| goal.objective.as_str()),
        Some("pause the cron job")
    );
}

#[test]
fn a_new_goal_after_an_achieved_one_replaces_nothing() {
    let mut app = with_goal("Fix it");
    app.begin_goal_turn().expect("due");
    app.begin_stream();
    goal_call(&mut app, "complete", true);
    finish_turn(&mut app, "Done.", 4);
    let action = press_on(&mut app, "/goal Ship it", KeyCode::Enter);
    assert_eq!(recorded(&action), [GoalEvent::Set { replaced: false }]);
}

#[test]
fn a_command_the_goal_cannot_take_toasts_why_and_changes_nothing() {
    let mut app = App::new();
    for draft in ["/goal pause", "/goal resume", "/goal clear"] {
        assert_eq!(
            press_on(&mut app, draft, KeyCode::Enter),
            Action::Toast(GOAL_NONE_NOTICE.to_string()),
            "{draft}"
        );
    }
    assert!(app.history.is_empty());
    let mut app = with_goal("Fix it");
    assert_eq!(
        press_on(&mut app, "/goal resume", KeyCode::Enter),
        Action::Toast("The goal is already running.".to_string())
    );
    assert_eq!(events(&app), [GoalEvent::Set { replaced: false }]);
}

#[test]
fn an_objective_over_the_limit_is_refused_and_its_draft_kept() {
    let mut app = App::new();
    let draft = format!("/goal {}", "x".repeat(MAX_OBJECTIVE_CHARS + 1));
    assert_eq!(
        press_on(&mut app, &draft, KeyCode::Enter),
        Action::Toast(GOAL_TOO_LONG_NOTICE.to_string())
    );
    assert_eq!(app.input.text(), draft, "the draft stays to be cut down");
    assert!(app.goal().is_none());
    assert_eq!(MAX_OBJECTIVE_CHARS, 4_000, "the notice names the limit");
    let draft = format!("/goal {}", "x".repeat(MAX_OBJECTIVE_CHARS));
    assert!(matches!(
        press_on(&mut app, &draft, KeyCode::Enter),
        Action::Goal { .. }
    ));
}

#[test]
fn a_draft_with_a_picture_is_refused_and_kept() {
    let mut app = App::new();
    app.input = TextArea::from_text("/goal Match this ");
    app.attach_image(PathBuf::from("/tmp/shot.png"));
    let draft = app.input.text().to_string();
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(GOAL_PICTURE_NOTICE.to_string())
    );
    assert_eq!(app.input.text(), draft);
    assert!(app.goal().is_none());
}

#[test]
fn the_bare_command_shows_the_goal_or_starts_typing_one() {
    let mut app = App::new();
    type_str(&mut app, "/goal");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(GOAL_EMPTY_NOTICE.to_string())
    );
    assert_eq!(app.input.text(), "/goal ", "the objective is next to type");
    let mut app = with_goal("Fix the importer\n  and its tests");
    goal_turn(&mut app, "Working.", 252);
    assert_eq!(
        press_on(&mut app, "/goal status", KeyCode::Enter),
        Action::Toast(
            "Goal active · 1 of 20 turns · 4m 12s: Fix the importer and its tests".into()
        )
    );
    press_on(&mut app, "/goal pause", KeyCode::Enter);
    type_str(&mut app, "/goal");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(
            "Goal paused · 1 of 20 turns · 4m 12s: Fix the importer and its tests".into()
        )
    );
}

#[test]
fn the_palette_lists_the_command() {
    let goal = COMMANDS
        .iter()
        .find(|command| command.name == "goal")
        .expect("a /goal row");
    assert_eq!(goal.effect, CommandEffect::Goal);
}

// ===== goal turns and their prompts =====

#[test]
fn a_goal_turn_counts_itself_and_opens_on_its_prompt() {
    let mut app = with_goal("Fix the importer");
    let note = app.begin_goal_turn().expect("due");
    assert_eq!(note.event, GoalEvent::Turn { full: true });
    assert!(
        note.text
            .starts_with("[Goal turn 1 of 20] The user set a goal with /goal."),
        "{}",
        note.text
    );
    assert!(
        note.text
            .contains("<objective>\nFix the importer\n</objective>"),
        "{}",
        note.text
    );
    assert_eq!(note.goal.as_ref().map(|goal| goal.turns), Some(1));
    assert_eq!(app.goal().map(|goal| goal.turns), Some(1));
    assert!(matches!(app.history.last(), Some(HistoryItem::Goal(last)) if *last == note));
    assert!(App::new().begin_goal_turn().is_none(), "no goal, no turn");
}

#[test]
fn turns_in_between_open_on_the_short_prompt_until_something_refreshes_it() {
    let mut app = with_goal("Fix it");
    goal_turn(&mut app, "One.", 5);
    let second = app.begin_goal_turn().expect("due");
    assert_eq!(second.event, GoalEvent::Turn { full: false });
    assert!(
        second
            .text
            .starts_with("[Goal turn 2 of 20] Continue working toward the goal."),
        "{}",
        second.text
    );
    app.begin_stream();
    finish_turn(&mut app, "Two.", 5);
    // A compaction left the full prompt behind: the next turn reads it again.
    app.history.push(HistoryItem::Compaction(Compaction {
        summary: "s".into(),
        timestamp: String::new(),
        before: 0,
        after: 0,
        auto: true,
        secs: 0,
        kept: 0,
        background: true,
    }));
    let third = app.begin_goal_turn().expect("due");
    assert_eq!(third.event, GoalEvent::Turn { full: true });
    assert!(
        third.text.starts_with(
            "[Goal turn 3 of 20] Continue working toward the goal the user set with /goal."
        ),
        "{}",
        third.text
    );
    app.begin_stream();
    // A turn that ran a tool: three that only talk would block the goal.
    app.start_tool("Read", "f", None);
    app.end_tool("x", true);
    finish_turn(&mut app, "Three.", 5);
    // A resumed goal reads it again too, and says why.
    let paused = press_on(&mut app, "/goal pause", KeyCode::Enter);
    assert_eq!(recorded(&paused), [GoalEvent::Paused(PauseReason::User)]);
    press_on(&mut app, "/goal resume", KeyCode::Enter);
    let fourth = app.begin_goal_turn().expect("due");
    assert!(
        fourth
            .text
            .starts_with("[Goal turn 4 of 20] The user resumed the goal."),
        "{}",
        fourth.text
    );
    app.begin_stream();
    finish_turn(&mut app, "Four.", 5);
    // …and so does a replaced one.
    press_on(&mut app, "/goal Ship it", KeyCode::Enter);
    let first = app.begin_goal_turn().expect("due");
    assert!(
        first
            .text
            .starts_with("[Goal turn 1 of 20] The user replaced the goal with /goal"),
        "{}",
        first.text
    );
}

#[test]
fn the_budgets_last_turn_asks_for_a_wrap_up_then_the_goal_runs_out() {
    let mut app = with_goal("Fix it");
    app.goal.as_mut().expect("set").max_turns = 2;
    assert!(goal_turn(&mut app, "One.", 5).is_empty());
    let last = app.begin_goal_turn().expect("due");
    assert!(
        last.text
            .contains("This is the goal's last turn: its 2 turns run out when it ends."),
        "{}",
        last.text
    );
    app.begin_stream();
    let settled = finish_turn(&mut app, "Two.", 5);
    assert_eq!(events_of(&settled), [GoalEvent::Limited]);
    assert!(settled[0].text.is_empty(), "the last turn's prompt said it");
    assert_eq!(status(&app), Some(GoalStatus::Limited));
    assert!(!app.goal_turn_due());
    let resumed = press_on(&mut app, "/goal resume", KeyCode::Enter);
    assert_eq!(
        recorded(&resumed),
        [GoalEvent::Resumed {
            granted: DEFAULT_GOAL_TURNS
        }]
    );
    assert_eq!(
        app.goal().map(|goal| goal.max_turns),
        Some(2 + DEFAULT_GOAL_TURNS)
    );
    let next = app.begin_goal_turn().expect("due");
    assert!(
        next.text
            .starts_with("[Goal turn 3 of 22] The user resumed the goal."),
        "{}",
        next.text
    );
}

#[test]
fn a_goal_takes_its_budget_from_the_goal_turns_row() {
    // The row is read when a goal is set and kept in it, so a change reaches
    // the next goal and leaves this one's limit alone.
    let mut app = App::new();
    app.settings_mut().goal_turns = 5;
    press_on(&mut app, "/goal Fix it", KeyCode::Enter);
    assert_eq!(app.goal().map(|goal| goal.max_turns), Some(5));
    app.settings_mut().goal_turns = 50;
    assert_eq!(app.goal().map(|goal| goal.max_turns), Some(5));
    // 0 is no limit.
    app.settings_mut().goal_turns = 0;
    press_on(&mut app, "/goal Ship it", KeyCode::Enter);
    assert_eq!(app.goal().map(|goal| goal.max_turns), Some(0));
}

#[test]
fn a_fresh_budget_comes_from_the_goal_turns_row() {
    let mut app = with_goal("Fix it");
    app.goal.as_mut().expect("set").max_turns = 1;
    assert_eq!(
        events_of(&goal_turn(&mut app, "One.", 5)),
        [GoalEvent::Limited]
    );
    app.settings_mut().goal_turns = 5;
    let resumed = press_on(&mut app, "/goal resume", KeyCode::Enter);
    assert_eq!(recorded(&resumed), [GoalEvent::Resumed { granted: 5 }]);
    assert_eq!(app.goal().map(|goal| goal.max_turns), Some(6));
}

#[test]
fn a_spent_goal_resumed_under_a_zero_row_runs_without_a_limit() {
    // The row's 0 is no limit for a fresh budget too: the goal runs on with
    // none, never granted zero turns and stopped again at once.
    let mut app = with_goal("Fix it");
    app.goal.as_mut().expect("set").max_turns = 1;
    assert_eq!(
        events_of(&goal_turn(&mut app, "One.", 5)),
        [GoalEvent::Limited]
    );
    app.settings_mut().goal_turns = 0;
    let resumed = press_on(&mut app, "/goal resume", KeyCode::Enter);
    assert_eq!(recorded(&resumed), [GoalEvent::Resumed { granted: 0 }]);
    assert_eq!(app.goal().map(|goal| goal.max_turns), Some(0));
    assert!(app.goal_turn_due());
    assert!(goal_turn(&mut app, "Two.", 5).is_empty());
    assert_eq!(status(&app), Some(GoalStatus::Active));
}

#[test]
fn three_goal_turns_in_a_row_that_do_nothing_block_the_goal() {
    let mut app = with_goal("Fix it");
    assert!(goal_turn(&mut app, "", 1).is_empty());
    assert!(goal_turn(&mut app, "", 1).is_empty());
    let settled = goal_turn(&mut app, "", 1);
    assert_eq!(
        events_of(&settled),
        [GoalEvent::Blocked(BlockReason::Stalled)]
    );
    assert_eq!(
        settled[0].text,
        GoalEvent::Blocked(BlockReason::Stalled).agent_text()
    );
    assert_eq!(status(&app), Some(GoalStatus::Blocked));
    assert!(!app.goal_turn_due());
}

#[test]
fn three_goal_turns_in_a_row_that_only_talk_block_the_goal() {
    // A turn that runs no tool moved nothing, however much it said: a loop
    // that only talks — "done" in prose instead of the tool, a question with
    // nobody there to answer — stops after three turns rather than running
    // out its budget, or never stopping with no limit.
    let mut app = with_goal("Fix it");
    assert!(goal_turn(&mut app, "I'll start with the importer.", 1).is_empty());
    assert!(goal_turn(&mut app, "All done!", 1).is_empty());
    let settled = goal_turn(&mut app, "Which database should I use?", 1);
    assert_eq!(
        events_of(&settled),
        [GoalEvent::Blocked(BlockReason::Stalled)]
    );
    assert_eq!(status(&app), Some(GoalStatus::Blocked));
}

#[test]
fn a_tool_call_or_a_steered_message_is_progress() {
    let mut app = with_goal("Fix it");
    goal_turn(&mut app, "", 1);
    goal_turn(&mut app, "", 1);
    // A tool call…
    app.begin_goal_turn().expect("due");
    app.begin_stream();
    app.start_tool("Read", "f", None);
    app.end_tool("x", true);
    assert!(finish_turn(&mut app, "", 1).is_empty());
    assert_eq!(app.goal().map(|goal| goal.idle_turns), Some(0));
    goal_turn(&mut app, "", 1);
    goal_turn(&mut app, "", 1);
    // …or a message the user steered into the turn.
    app.begin_goal_turn().expect("due");
    app.begin_stream();
    app.record_user_message("also check the flags");
    assert!(finish_turn(&mut app, "", 1).is_empty());
    assert_eq!(status(&app), Some(GoalStatus::Active));
}

#[test]
fn time_and_tokens_add_up_the_goals_own_turns() {
    let mut app = with_goal("Fix it");
    app.begin_goal_turn().expect("due");
    app.begin_stream();
    app.apply_usage(&usage_of(1_000, 234));
    finish_turn(&mut app, "One.", 41);
    let Some(HistoryItem::Summary(first)) = app
        .history
        .iter()
        .rev()
        .find(|item| matches!(item, HistoryItem::Summary(_)))
    else {
        panic!("the turn's summary");
    };
    let tokens = first.tokens;
    assert!(tokens > 0);
    // The user's own turn in between is not charged.
    app.record_user_message("hi");
    app.begin_stream();
    finish_turn(&mut app, "Hello.", 100);
    goal_turn(&mut app, "Two.", 19);
    let goal = app.goal().expect("set");
    assert_eq!(goal.turns, 2);
    assert_eq!(goal.secs, 60);
    assert_eq!(goal.tokens, tokens as u64);
}

// ===== pauses =====

#[test]
fn esc_pauses_an_active_goal() {
    let mut app = with_goal("Fix it");
    app.begin_goal_turn().expect("due");
    app.begin_stream();
    app.push_chunk("Working");
    assert!(app.interrupt_turn(3).is_some());
    assert_eq!(status(&app), Some(GoalStatus::Paused));
    let settled = app.settle_goal();
    assert_eq!(
        events_of(&settled),
        [GoalEvent::Paused(PauseReason::Interrupted)]
    );
    assert_eq!(
        settled[0].text,
        GoalEvent::Paused(PauseReason::Interrupted).agent_text()
    );
    assert_eq!(
        app.goal().map(|goal| goal.turns),
        Some(1),
        "it still counts"
    );
    assert!(!app.goal_turn_due());
}

#[test]
fn esc_on_the_users_own_turn_pauses_an_active_goal_too() {
    let mut app = with_goal("Fix it");
    app.record_user_message("hi");
    app.begin_stream();
    app.push_chunk("Part");
    app.interrupt_turn(1);
    assert_eq!(status(&app), Some(GoalStatus::Paused));
    assert_eq!(
        events_of(&app.settle_goal()),
        [GoalEvent::Paused(PauseReason::Interrupted)]
    );
}

#[test]
fn an_esc_that_takes_the_message_back_pauses_the_goal_too() {
    let mut app = with_goal("Fix it");
    app.record_user_message("hi");
    app.begin_stream();
    assert_eq!(app.interrupt_turn(1), Some(InterruptedTurn::Undone));
    assert_eq!(app.input.text(), "hi");
    assert_eq!(status(&app), Some(GoalStatus::Paused));
    assert!(!app.goal_turn_due(), "nothing starts behind the Esc");
}

#[test]
fn a_failed_request_pauses_an_active_goal() {
    let mut app = with_goal("Fix it");
    app.begin_goal_turn().expect("due");
    app.begin_stream();
    assert!(app.fail_stream("connection reset").is_some());
    let settled = app.settle_goal();
    assert_eq!(
        events_of(&settled),
        [GoalEvent::Paused(PauseReason::Failed)]
    );
    assert_eq!(status(&app), Some(GoalStatus::Paused));
}

#[test]
fn an_interrupt_leaves_a_stopped_goal_alone() {
    let mut app = with_goal("Fix it");
    press_on(&mut app, "/goal pause", KeyCode::Enter);
    app.record_user_message("hi");
    app.begin_stream();
    app.push_chunk("Part");
    app.interrupt_turn(1);
    assert!(app.settle_goal().is_empty());
    assert_eq!(status(&app), Some(GoalStatus::Paused));
}

// ===== the agent's call =====

#[test]
fn a_green_goal_call_is_mirrored_now_and_its_note_owed() {
    let mut app = with_goal("Fix it");
    app.begin_goal_turn().expect("due");
    app.begin_stream();
    goal_call(&mut app, "complete", true);
    assert_eq!(
        status(&app),
        Some(GoalStatus::Complete),
        "the footer sees it at once"
    );
    assert!(!events(&app).contains(&GoalEvent::Achieved), "owed");
    let settled = finish_turn(&mut app, "Done.", 30);
    assert_eq!(events_of(&settled), [GoalEvent::Achieved]);
    assert!(settled[0].text.is_empty(), "its own call's answer said it");
    let goal = settled[0].goal.as_ref().expect("the goal after it");
    assert_eq!(
        (goal.turns, goal.secs),
        (1, 30),
        "the achieved line sums the last turn too"
    );
    assert!(!app.goal_turn_due());
}

#[test]
fn blocked_and_paused_calls_stop_the_goal() {
    for (status_word, event, after) in [
        (
            "blocked",
            GoalEvent::Blocked(BlockReason::Agent),
            GoalStatus::Blocked,
        ),
        (
            "paused",
            GoalEvent::Paused(PauseReason::Agent),
            GoalStatus::Paused,
        ),
    ] {
        let mut app = with_goal("Fix it");
        app.begin_goal_turn().expect("due");
        app.begin_stream();
        goal_call(&mut app, status_word, true);
        let settled = finish_turn(&mut app, "Stopping.", 3);
        assert_eq!(events_of(&settled), [event], "{status_word}");
        assert!(settled[0].text.is_empty());
        assert_eq!(status(&app), Some(after));
    }
}

#[test]
fn a_red_goal_call_changes_nothing() {
    let mut app = with_goal("Fix it");
    app.begin_goal_turn().expect("due");
    app.begin_stream();
    goal_call(&mut app, "complete", false);
    assert_eq!(status(&app), Some(GoalStatus::Active));
    assert!(finish_turn(&mut app, "Hm.", 3).is_empty());
}

#[test]
fn a_goal_replaced_mid_goal_turn_is_not_charged_for_that_turn() {
    let mut app = with_goal("Old");
    app.begin_goal_turn().expect("due");
    app.begin_stream();
    press_on(&mut app, "/goal New", KeyCode::Enter);
    let settled = finish_turn(&mut app, "Hm.", 9);
    assert_eq!(events_of(&settled), [GoalEvent::Set { replaced: true }]);
    let goal = app.goal().expect("the new goal");
    assert_eq!(
        (goal.objective.as_str(), goal.turns, goal.secs),
        ("New", 0, 0)
    );
    assert!(app.goal_turn_due());
}

#[test]
fn a_call_the_old_turn_makes_after_a_mid_turn_set_leaves_the_new_goal_alone() {
    // The running turn was started for the goal before: its report is about
    // that one, which the user has just replaced — never the new goal, whose
    // first turn has not run.
    for status_word in ["complete", "blocked", "paused"] {
        let mut app = with_goal("Old");
        app.begin_goal_turn().expect("due");
        app.begin_stream();
        press_on(&mut app, "/goal New", KeyCode::Enter);
        goal_call(&mut app, status_word, true);
        assert_eq!(status(&app), Some(GoalStatus::Active), "{status_word}");
        let settled = finish_turn(&mut app, "Done.", 9);
        assert_eq!(
            events_of(&settled),
            [GoalEvent::Set { replaced: true }],
            "{status_word}"
        );
        assert!(app.goal_turn_due(), "the new goal's first turn starts");
    }
    // A goal set during the user's own turn, with none before it: that turn
    // knew of no goal at all.
    let mut app = App::new();
    app.record_user_message("hello");
    app.begin_stream();
    press_on(&mut app, "/goal New", KeyCode::Enter);
    goal_call(&mut app, "complete", true);
    assert_eq!(status(&app), Some(GoalStatus::Active));
}

#[test]
fn the_tool_keeps_the_turns_goal_until_a_goal_set_mid_turn_settles() {
    // What the boundary asks before it syncs the tool's goal: a goal set
    // mid-turn is not the running turn's, so the tool answers that turn
    // from the goal it was started for until the turn ends.
    let mut app = with_goal("Old");
    assert!(!app.goal_set_mid_turn(), "between turns the tool follows");
    app.begin_goal_turn().expect("due");
    app.begin_stream();
    press_on(&mut app, "/goal pause", KeyCode::Enter);
    assert!(!app.goal_set_mid_turn(), "a pause is the same goal's");
    press_on(&mut app, "/goal New", KeyCode::Enter);
    assert!(app.goal_set_mid_turn());
    finish_turn(&mut app, "Done.", 1);
    assert!(
        !app.goal_set_mid_turn(),
        "settled: the tool follows the new goal"
    );
}

#[test]
fn with_tools_off_a_goal_is_refused_and_its_draft_kept() {
    // The agent could never report the goal done without its tool: each
    // turn would run to the budget for nothing.
    let mut app = App::new();
    app.settings_mut().tools = false;
    let action = press_on(&mut app, "/goal Fix it", KeyCode::Enter);
    assert_eq!(action, Action::Toast(GOAL_NO_TOOLS_NOTICE.to_string()));
    assert!(app.goal().is_none());
    assert_eq!(
        app.input.text(),
        "/goal Fix it",
        "kept for when tools are on"
    );
    // A stopped goal does not resume without them either; the rest works.
    let mut app = with_goal("Fix it");
    press_on(&mut app, "/goal pause", KeyCode::Enter);
    app.settings_mut().tools = false;
    let action = press_on(&mut app, "/goal resume", KeyCode::Enter);
    assert_eq!(action, Action::Toast(GOAL_NO_TOOLS_NOTICE.to_string()));
    assert_eq!(status(&app), Some(GoalStatus::Paused));
    let action = press_on(&mut app, "/goal clear", KeyCode::Enter);
    assert_eq!(recorded(&action), [GoalEvent::Cleared]);
}

#[test]
fn a_goal_running_when_tools_go_off_pauses_at_the_turns_end() {
    let mut app = with_goal("Fix it");
    app.begin_goal_turn().expect("due");
    app.begin_stream();
    // The /settings Tools row, turned off while the goal turn runs.
    app.settings_mut().tools = false;
    let settled = finish_turn(&mut app, "Working.", 3);
    assert_eq!(
        events_of(&settled),
        [GoalEvent::Paused(PauseReason::ToolsOff)]
    );
    assert!(
        settled[0].text.starts_with("[Goal paused]"),
        "the agent is told"
    );
    assert_eq!(status(&app), Some(GoalStatus::Paused));
    assert!(!app.goal_turn_due());
    // A turn that ends with the goal already stopped notes nothing more.
    app.record_user_message("and now?");
    app.begin_stream();
    assert!(finish_turn(&mut app, "Waiting.", 1).is_empty());
}

// ===== rewinds =====

#[test]
fn a_resumed_conversation_brings_its_goal_back_paused() {
    let mut app = with_goal("Fix it");
    goal_turn(&mut app, "One.", 5);
    app.begin_goal_turn().expect("due");
    let mut resumed = App::new();
    resumed.load_session(app.history.clone());
    let goal = resumed.goal().expect("restored");
    assert_eq!(
        goal.status,
        GoalStatus::Paused,
        "nothing starts on its own after a resume"
    );
    assert_eq!(goal.turns, 2);
    assert!(!resumed.goal_turn_due());
    // The boundary raises the toast that says how to continue it — a toast
    // the app raised itself would never expire.
    assert_eq!(resumed.goal_restored_notice(), Some(GOAL_RESTORED_NOTICE));
    assert_eq!(resumed.toast(), None);
    assert_eq!(App::new().goal_restored_notice(), None, "no goal, no toast");
}

#[test]
fn a_reload_notes_the_pause_it_puts_on_a_running_goal() {
    // The session quit mid goal turn: the goal comes back paused, and the
    // agent reads that it no longer runs — its context still ends on a goal
    // turn's prompt saying the next would start on its own.
    let mut app = with_goal("Fix it");
    goal_turn(&mut app, "One.", 5);
    app.begin_goal_turn().expect("due");
    let mut resumed = App::new();
    resumed.load_session(app.history.clone());
    let Some(HistoryItem::Goal(note)) = resumed.history.last() else {
        panic!("no note: {:?}", resumed.history.last());
    };
    assert_eq!(note.event, GoalEvent::Paused(PauseReason::Reloaded));
    assert!(note.text.starts_with("[Goal paused]"), "{}", note.text);
    assert_eq!(
        note.goal.as_ref().map(|goal| (goal.status, goal.turns)),
        Some((GoalStatus::Paused, 2))
    );
    // A goal that was stopped already comes back as it was, with no note.
    let mut paused = with_goal("Fix it");
    press_on(&mut paused, "/goal pause", KeyCode::Enter);
    let mut again = App::new();
    again.load_session(paused.history.clone());
    assert_eq!(events(&again), events(&paused));
}

#[test]
fn a_second_reload_starts_from_the_pause_the_first_noted() {
    // The session quit with the goal running, between its turns.
    let mut app = with_goal("Fix it");
    goal_turn(&mut app, "One.", 5);
    let mut resumed = App::new();
    resumed.load_session(app.history.clone());
    assert_eq!(status(&resumed), Some(GoalStatus::Paused));
    // The user's own turn after it is not the old goal turn's: a later
    // reload charges it nothing.
    resumed.record_user_message("what now?");
    resumed.begin_stream();
    finish_turn(&mut resumed, "Your call.", 100);
    let mut again = App::new();
    again.load_session(resumed.history.clone());
    let goal = again.goal().expect("restored");
    assert_eq!(
        (goal.status, goal.turns, goal.secs),
        (GoalStatus::Paused, 1, 5)
    );
}

#[test]
fn a_green_call_after_the_last_note_still_counts_on_a_resume() {
    // The session quit before the turn's end recorded the Achieved note.
    let mut app = with_goal("Fix it");
    app.begin_goal_turn().expect("due");
    app.begin_stream();
    goal_call(&mut app, "complete", true);
    let mut resumed = App::new();
    resumed.load_session(app.history.clone());
    assert_eq!(status(&resumed), Some(GoalStatus::Complete));
}

#[test]
fn clear_drops_the_goal_with_the_conversation() {
    let mut app = with_goal("Fix it");
    type_str(&mut app, "/clear");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::Clear);
    assert!(app.goal().is_none());
}

#[test]
fn a_backtrack_restores_the_goal_as_it_was_there() {
    let mut app = App::new();
    app.record_user_message("first");
    app.begin_stream();
    finish_turn(&mut app, "Hi.", 1);
    press_on(&mut app, "/goal Fix it", KeyCode::Enter);
    goal_turn(&mut app, "One.", 1);
    app.record_user_message("second");
    app.begin_stream();
    finish_turn(&mut app, "Ok.", 1);
    press_on(&mut app, "/goal clear", KeyCode::Enter);
    assert!(app.goal().is_none());
    // Esc-Esc back to the second message: the goal was set and active there.
    app.on_key(key(KeyCode::Esc));
    app.on_key(key(KeyCode::Esc));
    let action = app.on_key(key(KeyCode::Enter));
    assert!(matches!(action, Action::ConfirmBacktrack), "{action:?}");
    let goal = app.goal().expect("restored");
    assert_eq!(goal.objective, "Fix it");
    assert_eq!(goal.status, GoalStatus::Paused, "and stays put");
    assert_eq!(goal.secs, 1, "the turn after its last note counts");
    // …and the pause is noted where the rewound conversation now ends, so
    // the agent reads it before the message the user sends again.
    assert_eq!(
        events(&app).last(),
        Some(&GoalEvent::Paused(PauseReason::Rewound))
    );
}
