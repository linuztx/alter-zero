//! `/goal`: the command, its `/goal ` list, its two pages, and the turn
//! bookkeeping that keeps a goal going (`docs/slash-commands/goal.md`).

use super::*;
use crate::goal::{GOAL_NOTE_OPEN, Goal, GoalSlot, GoalStatus, MAX_OBJECTIVE_CHARS};

/// An app whose goal (id 1, `ship the release`) stands at `status`.
fn goal_app(status: GoalStatus) -> App {
    let mut app = App::new();
    app.goal = Some(Goal {
        status,
        ..Goal::new(1, "ship the release", None)
    });
    app
}

/// The goal's status (panics without one).
fn status(app: &App) -> GoalStatus {
    app.goal.as_ref().expect("a goal is set").status
}

/// The `/goal ` list as the band shows it: the controls' words and the
/// highlighted row, or `None` while it is hidden.
fn list(app: &App) -> Option<(Vec<&'static str>, Option<usize>)> {
    app.goal_list().map(|list| {
        let words = list.controls.iter().map(|control| control.word()).collect();
        (words, list.highlighted)
    })
}

/// Run `text` through the composer's Enter.
fn run(app: &mut App, text: &str) -> Action {
    type_chars(app, text);
    app.on_key(key(KeyCode::Enter))
}

/// Run one model turn that finishes normally, `secs` long, calling the
/// tool `tool` first when given.
fn finished_turn(app: &mut App, tool: Option<&str>, secs: u64) {
    app.begin_stream();
    if let Some(name) = tool {
        app.start_tool(name, "", None);
        app.end_tool("done", true);
    }
    app.push_chunk("worked on it");
    app.finish_stream();
    app.end_turn(secs);
}

/// Hand out the due goal turn and run it, as the loop does.
fn goal_turn(app: &mut App, tool: Option<&str>) {
    let note = app.take_goal_continuation().expect("a goal turn is due");
    app.record_hook_note(GOAL_NOTE_LABEL, &note, None);
    finished_turn(app, tool, 1);
}

// ===== the command =====

#[test]
fn the_palette_lists_goal_right_after_usage() {
    let usage = COMMANDS
        .iter()
        .position(|c| c.name == "usage")
        .expect("/usage is registered");
    let cmd = &COMMANDS[usage + 1];
    assert_eq!(cmd.name, "goal");
    assert_eq!(
        cmd.description,
        "Set or view the goal for a long-running task"
    );
    assert_eq!(cmd.effect, CommandEffect::Goal);
}

#[test]
fn slash_g_reaches_goal_alone() {
    let commands = App::new().commands();
    let names: Vec<&str> = matching_commands(&commands, "g")
        .iter()
        .map(|c| c.name.as_ref())
        .collect();
    assert_eq!(names, ["goal"]);
}

#[test]
fn an_objective_sets_an_active_goal_without_a_message() {
    let mut app = App::new();
    assert_eq!(
        run(&mut app, "/goal make the smoke suite pass"),
        Action::GoalChanged("Goal set: make the smoke suite pass".to_string()),
    );
    let goal = app.goal.as_ref().expect("the goal was set");
    assert_eq!(goal.objective, "make the smoke suite pass");
    assert_eq!(goal.status, GoalStatus::Active);
    assert_eq!((goal.tokens_used, goal.seconds_used), (0, 0));
    assert_eq!(goal.token_budget, None);
    assert!(app.history.is_empty(), "the command is no message");
    assert!(app.input.is_empty(), "the draft was consumed");
    assert_eq!(
        app.input_history.up().as_deref(),
        Some("/goal make the smoke suite pass"),
        "↑ brings the command back",
    );
}

#[test]
fn the_objective_is_trimmed_and_may_span_lines() {
    let mut app = App::new();
    type_chars(&mut app, "/goal   first line");
    app.on_key(alt(KeyCode::Enter));
    type_chars(&mut app, "second line  ");
    assert!(matches!(
        app.on_key(key(KeyCode::Enter)),
        Action::GoalChanged(_)
    ));
    assert_eq!(
        app.goal.as_ref().map(|goal| goal.objective.as_str()),
        Some("first line\nsecond line"),
    );
}

#[test]
fn a_control_is_only_the_whole_argument() {
    let mut app = goal_app(GoalStatus::Complete);
    assert_eq!(
        run(&mut app, "/goal pause the build first"),
        Action::GoalChanged("Goal set: pause the build first".to_string()),
    );
    assert_eq!(status(&app), GoalStatus::Active);
}

#[test]
fn the_command_runs_mid_turn_rather_than_steering() {
    let mut app = App::new();
    app.record_user_message("explain the parser");
    app.begin_stream();
    assert_eq!(
        run(&mut app, "/goal ship it"),
        Action::GoalChanged("Goal set: ship it".to_string()),
    );
    assert!(app.is_streaming(), "the turn was not touched");
    assert!(app.queued.is_empty(), "nothing queued");
    assert_eq!(roles(&app), [Role::User], "nothing steered");
}

#[test]
fn tab_mid_turn_never_queues_a_goal_draft() {
    let mut app = App::new();
    app.record_user_message("explain the parser");
    app.begin_stream();
    type_chars(&mut app, "/goal ship it");
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert!(app.queued.is_empty(), "a command is never a queued message");
    assert_eq!(app.input.text(), "/goal ship it");
}

#[test]
fn a_new_objective_over_an_unfinished_goal_asks_first() {
    for unfinished in [
        GoalStatus::Active,
        GoalStatus::Paused,
        GoalStatus::Blocked,
        GoalStatus::BudgetLimited,
    ] {
        let mut app = goal_app(unfinished);
        assert_eq!(run(&mut app, "/goal start over"), Action::OpenGoalPage);
        assert_eq!(
            app.goal_page,
            Some(GoalPage::Replace(GoalReplace {
                objective: "start over".to_string(),
                selected: 0,
            })),
        );
        assert_eq!(status(&app), unfinished, "asking changes nothing");
        assert!(app.input.is_empty());
    }
}

#[test]
fn a_complete_goal_is_replaced_without_asking() {
    let mut app = goal_app(GoalStatus::Complete);
    assert_eq!(
        run(&mut app, "/goal next thing"),
        Action::GoalChanged("Goal set: next thing".to_string()),
    );
    let goal = app.goal.as_ref().expect("a goal");
    assert_eq!(goal.objective, "next thing");
    assert_eq!(goal.status, GoalStatus::Active);
    assert_ne!(goal.id, 1, "a new objective is a new goal");
}

#[test]
fn an_overlong_objective_is_refused_and_kept() {
    let mut app = App::new();
    let objective = "x".repeat(MAX_OBJECTIVE_CHARS + 1);
    let draft = format!("/goal {objective}");
    app.input = TextArea::from_text(&draft);
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(format!(
            "Can't set the goal: the objective is over {MAX_OBJECTIVE_CHARS} characters"
        )),
    );
    assert!(app.goal.is_none());
    assert_eq!(app.input.text(), draft, "the draft stays to be cut");
}

#[test]
fn a_pasted_objective_arrives_whole() {
    let mut app = App::new();
    type_chars(&mut app, "/goal ");
    let pasted = "follow the plan in notes.md\n".repeat(60);
    app.on_paste(&pasted);
    assert_ne!(app.input.text(), format!("/goal {pasted}"), "a placeholder");
    assert!(matches!(
        app.on_key(key(KeyCode::Enter)),
        Action::GoalChanged(_)
    ));
    assert_eq!(
        app.goal.as_ref().map(|goal| goal.objective.as_str()),
        Some(pasted.trim()),
    );
}

#[test]
fn goal_is_unavailable_in_an_agents_view() {
    let mut app = App::new();
    app.agent_view = Some("agent-1".into());
    assert_eq!(
        run(&mut app, "/goal ship it"),
        Action::Toast(GOAL_AGENT_VIEW_NOTICE.to_string()),
    );
    assert!(app.goal.is_none());
    assert_eq!(app.input.text(), "/goal ship it", "the draft stays");
    assert_eq!(
        GOAL_AGENT_VIEW_NOTICE,
        "/goal is unavailable in an agent's view"
    );
}

#[test]
fn the_draft_is_a_shell_command_in_shell_mode() {
    let mut app = App::new();
    type_chars(&mut app, "!/goal ship it");
    assert!(app.shell_mode);
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::RunShell("/goal ship it".to_string()),
    );
    assert!(app.goal.is_none());
}

// ===== bare /goal: the summary =====

#[test]
fn bare_goal_without_a_goal_toasts_how_to_set_one() {
    let mut app = App::new();
    assert_eq!(
        run(&mut app, "/goal"),
        Action::Toast(GOAL_UNSET_NOTICE.to_string())
    );
    assert_eq!(
        GOAL_UNSET_NOTICE,
        "No goal is set — /goal <objective> to set one"
    );
}

#[test]
fn bare_goal_commits_the_summary() {
    let mut app = goal_app(GoalStatus::Active);
    if let Some(goal) = app.goal.as_mut() {
        goal.tokens_used = 12_500;
        goal.seconds_used = 372;
    }
    assert_eq!(
        run(&mut app, "/goal"),
        Action::Notice(
            "Goal\n\
             Status: active\n\
             Objective: ship the release\n\
             Time used: 6m 12s\n\
             Tokens used: 12.5k\n\
             \n\
             Commands: /goal edit, /goal pause, /goal clear"
                .to_string()
        ),
    );
    assert!(app.input.is_empty());
}

#[test]
fn the_summary_names_the_budget_and_the_commands_the_status_takes() {
    let mut app = goal_app(GoalStatus::BudgetLimited);
    if let Some(goal) = app.goal.as_mut() {
        goal.token_budget = Some(80_000);
        goal.tokens_used = 80_000;
    }
    let Action::Notice(summary) = run(&mut app, "/goal") else {
        panic!("a summary");
    };
    assert!(summary.contains("Status: limited by budget\n"), "{summary}");
    assert!(
        summary.contains("Tokens used: 80k\nToken budget: 80k\n"),
        "{summary}"
    );
    assert!(
        summary.ends_with("Commands: /goal edit, /goal clear"),
        "{summary}"
    );
    for (paused_like, label) in [
        (GoalStatus::Paused, "paused"),
        (GoalStatus::Blocked, "stalled"),
    ] {
        let mut app = goal_app(paused_like);
        let Action::Notice(summary) = run(&mut app, "/goal") else {
            panic!("a summary");
        };
        assert!(summary.contains(&format!("Status: {label}\n")), "{summary}");
        assert!(
            summary.ends_with("Commands: /goal edit, /goal resume, /goal clear"),
            "{summary}"
        );
    }
}

#[test]
fn the_summary_counts_the_running_turns_time() {
    let mut app = goal_app(GoalStatus::Active);
    app.record_user_message("go on");
    app.begin_stream();
    app.set_status_times(Duration::from_secs(30), None);
    let Action::Notice(summary) = run(&mut app, "/goal") else {
        panic!("a summary");
    };
    assert!(summary.contains("Time used: 30s\n"), "{summary}");
}

// ===== the controls =====

#[test]
fn pause_resume_and_clear_say_so() {
    let mut app = goal_app(GoalStatus::Active);
    assert_eq!(
        run(&mut app, "/goal pause"),
        Action::GoalChanged(GOAL_PAUSED_NOTICE.to_string())
    );
    assert_eq!(status(&app), GoalStatus::Paused);
    assert_eq!(app.take_goal_continuation(), None, "a paused goal waits");
    assert_eq!(
        run(&mut app, "/goal RESUME"),
        Action::GoalChanged(GOAL_RESUMED_NOTICE.to_string())
    );
    assert_eq!(status(&app), GoalStatus::Active);
    assert_eq!(
        run(&mut app, "/goal clear"),
        Action::GoalChanged(GOAL_CLEARED_NOTICE.to_string())
    );
    assert!(app.goal.is_none());
    assert_eq!(
        (GOAL_PAUSED_NOTICE, GOAL_RESUMED_NOTICE, GOAL_CLEARED_NOTICE),
        ("Goal paused", "Goal resumed", "Goal cleared"),
    );
}

#[test]
fn resume_takes_a_stalled_or_achieved_goal_back_up() {
    for status_before in [GoalStatus::Blocked, GoalStatus::Complete] {
        let mut app = goal_app(status_before);
        assert_eq!(
            run(&mut app, "/goal resume"),
            Action::GoalChanged(GOAL_RESUMED_NOTICE.to_string())
        );
        assert_eq!(status(&app), GoalStatus::Active);
    }
}

#[test]
fn a_control_the_goal_cannot_take_is_refused() {
    let refused = |before: GoalStatus, text: &str| {
        let mut app = goal_app(before);
        let action = run(&mut app, text);
        assert_eq!(status(&app), before, "{text}: nothing changed");
        action
    };
    assert_eq!(
        refused(GoalStatus::Paused, "/goal pause"),
        Action::Toast("Can't pause the goal: it is already paused".to_string()),
    );
    assert_eq!(
        refused(GoalStatus::Complete, "/goal pause"),
        Action::Toast("Can't pause the goal: it is complete".to_string()),
    );
    assert_eq!(
        refused(GoalStatus::Blocked, "/goal pause"),
        Action::Toast("Can't pause the goal: it is stalled".to_string()),
    );
    assert_eq!(
        refused(GoalStatus::Active, "/goal resume"),
        Action::Toast("Can't resume the goal: it is already active".to_string()),
    );
}

#[test]
fn a_goal_that_spent_its_budget_does_not_resume() {
    for status_before in [GoalStatus::BudgetLimited, GoalStatus::Complete] {
        let mut app = goal_app(status_before);
        if let Some(goal) = app.goal.as_mut() {
            goal.token_budget = Some(1_000);
            goal.tokens_used = 1_000;
        }
        assert_eq!(
            run(&mut app, "/goal resume"),
            Action::Toast("Can't resume the goal: it used its token budget".to_string()),
        );
        assert_eq!(status(&app), status_before);
    }
}

#[test]
fn a_control_without_a_goal_is_refused() {
    for text in ["/goal pause", "/goal resume", "/goal edit"] {
        let mut app = App::new();
        assert_eq!(
            run(&mut app, text),
            Action::Toast(GOAL_UNSET_NOTICE.to_string()),
            "{text}"
        );
        assert!(app.input.is_empty(), "{text}: the command was consumed");
    }
    let mut app = App::new();
    assert_eq!(
        run(&mut app, "/goal clear"),
        Action::Toast("No goal to clear".to_string())
    );
}

// ===== the /goal list =====

#[test]
fn the_list_waits_for_the_space() {
    let mut app = App::new();
    type_chars(&mut app, "/goal");
    assert_eq!(list(&app), None, "the palette shows `/goal` itself");
    assert_eq!(
        app.highlighted_command().map(|c| c.effect),
        Some(CommandEffect::Goal)
    );
}

#[test]
fn a_space_lists_the_four_controls_with_none_highlighted() {
    let mut app = App::new();
    type_chars(&mut app, "/goal ");
    assert_eq!(
        list(&app),
        Some((vec!["clear", "edit", "pause", "resume"], None))
    );
    assert!(
        app.command_menu.is_some(),
        "the list rides the palette's band"
    );
    assert_eq!(app.highlighted_command(), None);
}

#[test]
fn a_typed_letter_filters_and_highlights_its_match() {
    let mut app = App::new();
    type_chars(&mut app, "/goal p");
    assert_eq!(list(&app), Some((vec!["pause"], Some(0))));
    app.on_key(key(KeyCode::Backspace));
    assert_eq!(
        list(&app),
        Some((vec!["clear", "edit", "pause", "resume"], None)),
        "back to the bare list, nothing highlighted"
    );
    type_chars(&mut app, "RE");
    assert_eq!(list(&app), Some((vec!["resume"], Some(0))), "any case");
}

#[test]
fn a_word_no_control_starts_with_hides_the_list() {
    let mut app = App::new();
    type_chars(&mut app, "/goal fix");
    assert_eq!(list(&app), None);
    assert!(app.command_menu.is_none());
}

#[test]
fn a_second_word_hides_the_list() {
    let mut app = App::new();
    type_chars(&mut app, "/goal pause ");
    assert_eq!(list(&app), None);
    type_chars(&mut app, "now");
    assert_eq!(list(&app), None);
}

#[test]
fn arrows_move_onto_the_list_and_wrap() {
    let mut app = App::new();
    type_chars(&mut app, "/goal ");
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        list(&app).and_then(|l| l.1),
        Some(0),
        "↓ lands on the first"
    );
    app.on_key(key(KeyCode::Down));
    assert_eq!(list(&app).and_then(|l| l.1), Some(1));
    app.on_key(key(KeyCode::Up));
    app.on_key(key(KeyCode::Up));
    assert_eq!(list(&app).and_then(|l| l.1), Some(3), "↑ wraps to the last");

    let mut app = App::new();
    type_chars(&mut app, "/goal ");
    app.on_key(key(KeyCode::Up));
    assert_eq!(list(&app).and_then(|l| l.1), Some(3), "↑ lands on the last");
}

#[test]
fn enter_with_nothing_highlighted_runs_the_draft_as_typed() {
    let mut app = goal_app(GoalStatus::Active);
    type_chars(&mut app, "/goal ");
    assert!(matches!(
        app.on_key(key(KeyCode::Enter)),
        Action::Notice(summary) if summary.starts_with("Goal\n")
    ));
    assert_eq!(
        status(&app),
        GoalStatus::Active,
        "a bare Enter never clears"
    );
    assert!(app.input.is_empty());
    assert!(app.command_menu.is_none());
}

#[test]
fn enter_on_a_highlighted_row_runs_that_control() {
    let mut app = goal_app(GoalStatus::Active);
    assert_eq!(
        run(&mut app, "/goal pa"),
        Action::GoalChanged(GOAL_PAUSED_NOTICE.to_string())
    );
    assert_eq!(status(&app), GoalStatus::Paused);

    let mut app = goal_app(GoalStatus::Active);
    type_chars(&mut app, "/goal ");
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::GoalChanged(GOAL_CLEARED_NOTICE.to_string())
    );
    assert!(app.goal.is_none());
    assert!(app.command_menu.is_none());
}

#[test]
fn tab_completes_the_highlighted_word_and_runs_nothing() {
    let mut app = goal_app(GoalStatus::Active);
    type_chars(&mut app, "/goal ");
    for _ in 0..3 {
        app.on_key(key(KeyCode::Down));
    }
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert_eq!(app.input.text(), "/goal pause");
    assert_eq!(status(&app), GoalStatus::Active, "nothing ran");
    assert_eq!(list(&app), Some((vec!["pause"], Some(0))));
}

#[test]
fn tab_with_nothing_highlighted_completes_the_first_word() {
    let mut app = goal_app(GoalStatus::Active);
    type_chars(&mut app, "/goal ");
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert_eq!(app.input.text(), "/goal clear");
    assert!(app.goal.is_some(), "nothing ran");
}

#[test]
fn tab_keeps_the_command_as_typed() {
    let mut app = App::new();
    type_chars(&mut app, "/GOAL r");
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.input.text(), "/GOAL resume");
}

#[test]
fn esc_hides_the_list_until_the_next_edit() {
    let mut app = App::new();
    type_chars(&mut app, "/goal ");
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert_eq!(list(&app), None);
    assert_eq!(app.input.text(), "/goal ", "the draft is untouched");
    type_chars(&mut app, "p");
    assert_eq!(
        list(&app),
        Some((vec!["pause"], Some(0))),
        "an edit reshows it"
    );
}

#[test]
fn esc_on_the_list_never_interrupts_the_turn() {
    let mut app = App::new();
    app.record_user_message("explain the parser");
    app.begin_stream();
    type_chars(&mut app, "/goal ");
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(app.is_streaming());
}

#[test]
fn tab_on_goal_in_the_palette_completes_the_command() {
    let mut app = App::new();
    type_chars(&mut app, "/go");
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert_eq!(app.input.text(), "/goal ");
    assert_eq!(
        list(&app),
        Some((vec!["clear", "edit", "pause", "resume"], None)),
        "straight into the list"
    );
}

#[test]
fn tab_runs_every_other_command_from_the_palette() {
    let mut app = App::new();
    type_chars(&mut app, "/sett");
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::OpenSettings);
}

#[test]
fn enter_on_goal_in_the_palette_shows_the_goal() {
    let mut app = App::new();
    type_chars(&mut app, "/go");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(GOAL_UNSET_NOTICE.to_string())
    );
    assert!(app.input.is_empty());
}

#[test]
fn the_list_stays_closed_in_shell_mode() {
    let mut app = App::new();
    type_chars(&mut app, "!/goal ");
    assert_eq!(list(&app), None);
}

// ===== Replace goal? =====

/// An app whose active goal a new objective asks to replace.
fn replace_app() -> App {
    let mut app = goal_app(GoalStatus::Active);
    if let Some(goal) = app.goal.as_mut() {
        goal.tokens_used = 9_000;
    }
    assert_eq!(run(&mut app, "/goal start over"), Action::OpenGoalPage);
    app
}

#[test]
fn the_answers_keep_first() {
    assert_eq!(
        ReplaceChoice::ALL,
        [ReplaceChoice::Keep, ReplaceChoice::Replace]
    );
    // Codex's words, the safe answer first (the confirmations' rule).
    assert_eq!(ReplaceChoice::Keep.label(), "Cancel");
    assert_eq!(ReplaceChoice::Replace.label(), "Replace current goal");
}

#[test]
fn enter_straight_away_keeps_the_goal() {
    let mut app = replace_app();
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::CloseGoalPage);
    assert!(app.goal_page.is_none());
    let goal = app.goal.as_ref().expect("kept");
    assert_eq!((goal.id, goal.objective.as_str()), (1, "ship the release"));
}

#[test]
fn replace_sets_the_new_goal_afresh() {
    let mut app = replace_app();
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::GoalChanged("Goal set: start over".to_string())
    );
    assert!(app.goal_page.is_none());
    let goal = app.goal.as_ref().expect("replaced");
    assert_eq!(goal.objective, "start over");
    assert_eq!(goal.status, GoalStatus::Active);
    assert_eq!(goal.tokens_used, 0, "the accounting starts over");
    assert_ne!(goal.id, 1);
    assert!(app.take_goal_continuation().is_some(), "it starts at once");
}

#[test]
fn the_replace_page_takes_the_confirmation_keys() {
    let mut app = replace_app();
    assert_eq!(
        app.on_key(key(KeyCode::Char('2'))),
        Action::GoalChanged("Goal set: start over".to_string())
    );

    let mut app = replace_app();
    app.on_key(key(KeyCode::Up));
    assert_eq!(
        app.goal_page,
        Some(GoalPage::Replace(GoalReplace {
            objective: "start over".to_string(),
            selected: 1,
        })),
        "↑ wraps"
    );
    assert_eq!(
        app.on_key(key(KeyCode::Esc)),
        Action::CloseGoalPage,
        "Esc keeps"
    );
    assert_eq!(app.goal.as_ref().map(|goal| goal.id), Some(1));

    let mut app = replace_app();
    assert_eq!(app.on_key(ctrl('c')), Action::CloseGoalPage);
    assert!(app.goal_page.is_none());
}

// ===== Edit goal =====

/// The editor's text (panics when the editor is not open).
fn editor_text(app: &App) -> String {
    match &app.goal_page {
        Some(GoalPage::Edit(editor)) => editor.field.text().to_string(),
        other => panic!("expected the editor, got {other:?}"),
    }
}

#[test]
fn goal_edit_opens_the_editor_on_the_objective() {
    let mut app = goal_app(GoalStatus::Active);
    assert_eq!(run(&mut app, "/goal edit"), Action::OpenGoalPage);
    assert_eq!(editor_text(&app), "ship the release");
    let Some(GoalPage::Edit(editor)) = &app.goal_page else {
        unreachable!()
    };
    assert_eq!(
        editor.field.cursor(),
        "ship the release".len(),
        "caret at the end"
    );
    assert!(app.command_menu.is_none());
}

#[test]
fn the_editor_saves_the_objective_and_keeps_the_rest() {
    let mut app = goal_app(GoalStatus::Paused);
    if let Some(goal) = app.goal.as_mut() {
        goal.tokens_used = 4_000;
        goal.seconds_used = 60;
    }
    run(&mut app, "/goal edit");
    type_chars(&mut app, " today");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::GoalChanged("Goal updated: ship the release today".to_string())
    );
    assert!(app.goal_page.is_none());
    let goal = app.goal.as_ref().expect("still set");
    assert_eq!(goal.objective, "ship the release today");
    assert_eq!(goal.status, GoalStatus::Paused, "the status stands");
    assert_eq!(
        (goal.id, goal.tokens_used, goal.seconds_used),
        (1, 4_000, 60)
    );
    assert_eq!(app.take_goal_continuation(), None);
}

#[test]
fn the_editor_takes_a_finished_goal_back_up() {
    for finished in [GoalStatus::BudgetLimited, GoalStatus::Complete] {
        let mut app = goal_app(finished);
        run(&mut app, "/goal edit");
        app.on_key(key(KeyCode::Enter));
        assert_eq!(status(&app), GoalStatus::Active, "{finished:?}");
        assert!(app.take_goal_continuation().is_some(), "{finished:?}");
    }
}

#[test]
fn the_editor_edits_like_a_field() {
    let mut app = goal_app(GoalStatus::Active);
    run(&mut app, "/goal edit");
    app.on_key(key(KeyCode::Backspace));
    app.on_key(alt(KeyCode::Enter));
    type_chars(&mut app, "x");
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT));
    type_chars(&mut app, "y");
    assert_eq!(editor_text(&app), "ship the releas\nx\ny");
    app.on_key(key(KeyCode::Home));
    type_chars(&mut app, "-");
    assert_eq!(editor_text(&app), "ship the releas\nx\n-y");
    app.on_key(ctrl('u'));
    assert_eq!(editor_text(&app), "", "Ctrl+U empties the field");
}

#[test]
fn an_empty_objective_is_never_saved() {
    let mut app = goal_app(GoalStatus::Active);
    run(&mut app, "/goal edit");
    app.on_key(ctrl('u'));
    type_chars(&mut app, "   ");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert!(app.goal_page.is_some(), "the page stays");
    assert_eq!(
        app.goal.as_ref().map(|goal| goal.objective.as_str()),
        Some("ship the release")
    );
}

#[test]
fn esc_and_ctrl_c_leave_the_editor_without_a_change() {
    for leave in [key(KeyCode::Esc), ctrl('c')] {
        let mut app = goal_app(GoalStatus::Active);
        run(&mut app, "/goal edit");
        type_chars(&mut app, " now");
        assert_eq!(app.on_key(leave), Action::CloseGoalPage);
        assert!(app.goal_page.is_none());
        assert_eq!(
            app.goal.as_ref().map(|goal| goal.objective.as_str()),
            Some("ship the release")
        );
    }
}

#[test]
fn a_paste_lands_in_the_editor_up_to_the_limit() {
    let mut app = goal_app(GoalStatus::Active);
    run(&mut app, "/goal edit");
    app.on_key(ctrl('u'));
    app.on_paste(&"y".repeat(MAX_OBJECTIVE_CHARS + 10));
    assert_eq!(editor_text(&app).chars().count(), MAX_OBJECTIVE_CHARS);
    assert!(app.input.is_empty(), "never the composer underneath");
    type_chars(&mut app, "z");
    assert_eq!(
        editor_text(&app).chars().count(),
        MAX_OBJECTIVE_CHARS,
        "typing stops at the limit too"
    );
}

#[test]
fn opening_a_page_closes_the_bands() {
    let mut app = goal_app(GoalStatus::Active);
    app.shortcuts_open = true;
    assert_eq!(app.open_goal_editor(), Action::OpenGoalPage);
    assert!(!app.shortcuts_open);
    assert!(app.command_menu.is_none());
    assert!(app.goal_page.is_some());
}

// ===== goal turns =====

#[test]
fn a_set_goal_is_due_at_once_and_its_note_carries_the_objective() {
    let mut app = App::new();
    run(&mut app, "/goal make <it> fast");
    let note = app.take_goal_continuation().expect("due at once");
    assert!(note.starts_with(GOAL_NOTE_OPEN), "{note}");
    assert!(note.contains("make &lt;it&gt; fast"), "{note}");
    assert_eq!(app.take_goal_continuation(), None, "handed out once");
}

#[test]
fn a_turn_that_finishes_continues_an_active_goal() {
    let mut app = goal_app(GoalStatus::Active);
    app.record_user_message("go");
    finished_turn(&mut app, None, 5);
    assert!(app.take_goal_continuation().is_some());
}

#[test]
fn nothing_continues_a_goal_that_is_not_active() {
    for status_now in [
        GoalStatus::Paused,
        GoalStatus::Blocked,
        GoalStatus::BudgetLimited,
        GoalStatus::Complete,
    ] {
        let mut app = goal_app(status_now);
        app.record_user_message("go");
        finished_turn(&mut app, None, 5);
        assert_eq!(app.take_goal_continuation(), None, "{status_now:?}");
    }
    let mut app = App::new();
    app.record_user_message("go");
    finished_turn(&mut app, None, 5);
    assert_eq!(app.take_goal_continuation(), None, "no goal");
}

#[test]
fn a_goal_the_model_completed_mid_turn_does_not_continue() {
    let mut app = goal_app(GoalStatus::Active);
    app.record_user_message("go");
    app.begin_stream();
    let mut slot = app.goal_slot();
    slot.run_tool(crate::goal::UPDATE_GOAL_TOOL, r#"{"status":"complete"}"#)
        .expect("complete");
    app.adopt_goal(slot);
    app.finish_stream();
    app.end_turn(3);
    assert_eq!(status(&app), GoalStatus::Complete);
    assert_eq!(app.take_goal_continuation(), None);
}

#[test]
fn an_interrupt_pauses_an_active_goal() {
    let mut app = goal_app(GoalStatus::Active);
    app.record_user_message("go");
    app.begin_stream();
    app.push_chunk("half a thought");
    app.interrupt_turn(4);
    assert!(app.pause_goal_for_interrupt());
    assert_eq!(status(&app), GoalStatus::Paused);
    assert_eq!(app.take_goal_continuation(), None);
    assert!(
        !app.pause_goal_for_interrupt(),
        "only an active goal pauses"
    );
}

#[test]
fn a_failed_turn_stalls_an_active_goal() {
    let mut app = goal_app(GoalStatus::Active);
    app.record_user_message("go");
    app.begin_stream();
    app.fail_stream("connection reset");
    assert_eq!(status(&app), GoalStatus::Blocked);
    assert_eq!(app.take_goal_continuation(), None);

    let mut app = goal_app(GoalStatus::Paused);
    app.record_user_message("go");
    app.begin_stream();
    app.fail_stream("connection reset");
    assert_eq!(
        status(&app),
        GoalStatus::Paused,
        "only an active goal stalls"
    );
}

#[test]
fn three_goal_turns_without_a_tool_call_stall_the_goal() {
    let mut app = goal_app(GoalStatus::Active);
    app.record_user_message("go");
    finished_turn(&mut app, None, 1);
    goal_turn(&mut app, None);
    goal_turn(&mut app, None);
    assert_eq!(status(&app), GoalStatus::Active, "two idle turns go on");
    goal_turn(&mut app, None);
    assert_eq!(status(&app), GoalStatus::Blocked, "the third stalls it");
    assert_eq!(app.take_goal_continuation(), None);
}

#[test]
fn a_tool_call_or_the_users_turn_resets_the_count() {
    let mut app = goal_app(GoalStatus::Active);
    app.record_user_message("go");
    finished_turn(&mut app, None, 1);
    goal_turn(&mut app, None);
    goal_turn(&mut app, None);
    goal_turn(&mut app, Some("Bash"));
    goal_turn(&mut app, None);
    goal_turn(&mut app, None);
    assert_eq!(status(&app), GoalStatus::Active, "the Bash call reset it");
    // A user turn in between (a queued message goes before the goal) resets
    // it too.
    app.record_user_message("keep going");
    finished_turn(&mut app, None, 1);
    goal_turn(&mut app, None);
    goal_turn(&mut app, None);
    assert_eq!(status(&app), GoalStatus::Active);
}

#[test]
fn a_goal_tool_alone_is_no_work() {
    let mut app = goal_app(GoalStatus::Active);
    app.record_user_message("go");
    finished_turn(&mut app, None, 1);
    for _ in 0..3 {
        goal_turn(&mut app, Some("GetGoal"));
    }
    assert_eq!(status(&app), GoalStatus::Blocked);
}

#[test]
fn a_resumed_goal_starts_a_fresh_count() {
    let mut app = goal_app(GoalStatus::Active);
    app.record_user_message("go");
    finished_turn(&mut app, None, 1);
    goal_turn(&mut app, None);
    goal_turn(&mut app, None);
    goal_turn(&mut app, None);
    assert_eq!(status(&app), GoalStatus::Blocked);
    run(&mut app, "/goal resume");
    goal_turn(&mut app, None);
    assert_eq!(
        status(&app),
        GoalStatus::Active,
        "one idle turn after a resume"
    );
}

// ===== accounting =====

#[test]
fn usage_counts_uncached_input_and_output_while_active() {
    let mut app = goal_app(GoalStatus::Active);
    app.record_user_message("go");
    app.begin_stream();
    app.apply_usage(&crate::stream::TokenUsage {
        input: 10_000,
        cached: 8_000,
        output: 500,
        ..crate::stream::TokenUsage::default()
    });
    assert_eq!(app.goal.as_ref().map(|goal| goal.tokens_used), Some(2_500));

    let mut app = goal_app(GoalStatus::Paused);
    app.record_user_message("go");
    app.begin_stream();
    app.apply_usage(&usage_of(10_000, 500));
    assert_eq!(
        app.goal.as_ref().map(|goal| goal.tokens_used),
        Some(0),
        "a paused goal counts nothing"
    );
}

#[test]
fn reaching_the_budget_stops_the_goal() {
    let mut app = goal_app(GoalStatus::Active);
    if let Some(goal) = app.goal.as_mut() {
        goal.token_budget = Some(2_000);
    }
    app.record_user_message("go");
    app.begin_stream();
    app.apply_usage(&usage_of(1_500, 600));
    assert_eq!(status(&app), GoalStatus::BudgetLimited);
    app.finish_stream();
    app.end_turn(2);
    assert_eq!(app.take_goal_continuation(), None);
}

#[test]
fn a_turns_time_counts_toward_the_goal_it_began_with() {
    let mut app = goal_app(GoalStatus::Active);
    app.record_user_message("go");
    finished_turn(&mut app, None, 42);
    assert_eq!(app.goal.as_ref().map(|goal| goal.seconds_used), Some(42));

    let mut app = goal_app(GoalStatus::Active);
    app.record_user_message("go");
    app.begin_stream();
    app.interrupt_turn(7);
    assert_eq!(
        app.goal.as_ref().map(|goal| goal.seconds_used),
        Some(7),
        "an interrupted turn's time counts"
    );

    let mut app = goal_app(GoalStatus::Paused);
    app.record_user_message("go");
    finished_turn(&mut app, None, 42);
    assert_eq!(
        app.goal.as_ref().map(|goal| goal.seconds_used),
        Some(0),
        "a paused goal's clock stands still"
    );
}

// ===== the tools' copy =====

#[test]
fn the_slot_carries_the_goal_and_the_next_id() {
    let mut app = App::new();
    run(&mut app, "/goal first");
    run(&mut app, "/goal clear");
    let slot = app.goal_slot();
    assert_eq!(slot.goal, None);
    assert!(slot.next_id > 0, "an id once given is never given again");
}

#[test]
fn adopting_a_status_keeps_the_apps_accounting() {
    let mut app = goal_app(GoalStatus::Active);
    let mut slot = app.goal_slot();
    if let Some(goal) = app.goal.as_mut() {
        goal.tokens_used = 777;
    }
    slot.run_tool(crate::goal::UPDATE_GOAL_TOOL, r#"{"status":"blocked"}"#)
        .expect("blocked");
    app.adopt_goal(slot);
    let goal = app.goal.as_ref().expect("still set");
    assert_eq!(goal.status, GoalStatus::Blocked);
    assert_eq!(goal.tokens_used, 777, "the app's count stands");
}

#[test]
fn adopting_a_goal_the_model_created_takes_it_whole() {
    let mut app = App::new();
    let mut slot = app.goal_slot();
    slot.run_tool(
        crate::goal::CREATE_GOAL_TOOL,
        r#"{"objective":"port the parser","token_budget":5000}"#,
    )
    .expect("created");
    app.adopt_goal(slot.clone());
    let goal = app.goal.as_ref().expect("adopted");
    assert_eq!(goal.objective, "port the parser");
    assert_eq!(goal.token_budget, Some(5_000));
    assert_eq!(app.goal_slot().next_id, slot.next_id, "ids move on");
    run(&mut app, "/goal clear");
    run(&mut app, "/goal another");
    assert_ne!(
        app.goal.as_ref().map(|goal| goal.id),
        Some(slot.next_id - 1)
    );
}

#[test]
fn adopting_a_cleared_slot_never_undoes_the_users_goal() {
    // The slot a tool call worked on predates a goal the user set since:
    // a slot without a goal is no instruction to drop one.
    let mut app = goal_app(GoalStatus::Active);
    app.adopt_goal(GoalSlot::default());
    assert!(app.goal.is_some());
}

// ===== sessions =====

#[test]
fn a_restored_active_goal_comes_back_paused() {
    let mut app = App::new();
    app.restore_goal(Some(Goal::new(4, "ship it", None)));
    assert_eq!(status(&app), GoalStatus::Paused);
    assert_eq!(
        app.take_goal_continuation(),
        None,
        "reopening spends nothing"
    );
    assert!(
        app.goal_slot().next_id > 4,
        "ids move past the restored one"
    );

    let mut app = App::new();
    app.restore_goal(Some(Goal {
        status: GoalStatus::Complete,
        ..Goal::new(2, "done", None)
    }));
    assert_eq!(status(&app), GoalStatus::Complete);
}

#[test]
fn clear_drops_the_goal() {
    let mut app = goal_app(GoalStatus::Active);
    run(&mut app, "/goal edit");
    app.clear_conversation();
    assert!(app.goal.is_none());
    assert!(app.goal_page.is_none());
    assert_eq!(app.take_goal_continuation(), None);
}
