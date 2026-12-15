//! `/goal`: the argument band, the command's forms, its notices and toasts,
//! and its two pages. See `docs/slash-commands/goal.md`.

use super::*;
use crate::goal::{Goal, GoalStatus};

/// The names the band offers right now, in order.
fn offered(app: &App) -> Vec<&'static str> {
    app.goal_band_matches().iter().map(|c| c.name).collect()
}

/// Put `text` in the composer (caret at its end) and press Enter.
fn enter(app: &mut App, text: &str) -> Action {
    app.input = TextArea::from_text(text);
    app.on_key(key(KeyCode::Enter))
}

/// An app whose goal is `objective`, set through the real command.
fn app_with_goal(objective: &str) -> App {
    let mut app = App::new();
    let action = enter(&mut app, &format!("/goal {objective}"));
    assert!(matches!(action, Action::GoalChanged(_)), "{action:?}");
    app
}

/// The goal itself, to set up a state the commands can't reach directly.
fn goal_mut(app: &mut App) -> &mut Goal {
    app.goal.as_mut().expect("a goal")
}

fn status(app: &App) -> GoalStatus {
    app.goal().expect("a goal").status
}

// ===== the argument band =====

#[test]
fn typing_goal_and_a_space_offers_the_four_controls() {
    let mut app = App::new();
    type_chars(&mut app, "/goal ");
    assert!(app.goal_band_active());
    assert_eq!(offered(&app), ["clear", "edit", "pause", "resume"]);
    // The palette closed at the space; the band is the only one open.
    assert!(app.command_menu.is_none());
}

#[test]
fn the_band_filters_by_the_typed_prefix_ignoring_case() {
    let mut app = App::new();
    type_chars(&mut app, "/goal PA");
    assert_eq!(offered(&app), ["pause"]);
    app.input = TextArea::from_text("/goal r");
    assert_eq!(offered(&app), ["resume"]);
    app.input = TextArea::from_text("/goal e");
    assert_eq!(offered(&app), ["edit"]);
}

#[test]
fn the_band_closes_when_nothing_matches_so_an_objective_is_never_covered() {
    let mut app = App::new();
    type_chars(&mut app, "/goal improve the parser");
    assert!(!app.goal_band_active());
    assert!(offered(&app).is_empty());
    app.input = TextArea::from_text("/goal x");
    assert!(!app.goal_band_active());
}

#[test]
fn the_band_shows_only_while_the_caret_is_in_the_first_word() {
    let mut app = App::new();
    type_chars(&mut app, "/goal pause ");
    assert!(!app.goal_band_active(), "a space after the word ends it");
    let mut app = App::new();
    type_chars(&mut app, "/goal pa");
    app.on_key(key(KeyCode::Home));
    assert!(!app.goal_band_active(), "the caret left the word");
    app.on_key(key(KeyCode::End));
    assert!(app.goal_band_active());
}

#[test]
fn the_band_needs_the_command_and_a_space() {
    for text in [
        "/goal",
        "/goalx",
        "/go al",
        "goal ",
        "x /goal ",
        "/goal\nclear",
    ] {
        let mut app = App::new();
        app.input = TextArea::from_text(text);
        assert!(!app.goal_band_active(), "{text:?}");
    }
}

#[test]
fn the_band_stays_shut_in_shell_mode() {
    let mut app = App::new();
    type_chars(&mut app, "!/goal ");
    assert!(app.shell_mode);
    assert!(!app.goal_band_active());
}

#[test]
fn tab_completes_the_highlighted_control_with_no_trailing_space() {
    let mut app = App::new();
    type_chars(&mut app, "/goal pa");
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert_eq!(app.input.text(), "/goal pause");
    assert_eq!(app.input.cursor(), "/goal pause".len());
    assert!(!app.goal_band_active(), "the band stays shut over the word");
    assert!(app.goal().is_none(), "Tab only completes");
}

#[test]
fn tab_replaces_the_whole_first_word_and_keeps_the_tail() {
    let mut app = App::new();
    app.input = TextArea::from_text("/goal pax tail");
    // The caret after `pa`: the prefix is what precedes it.
    for _ in 0.." x tail".len() {
        app.on_key(key(KeyCode::Left));
    }
    assert_eq!(offered(&app), ["pause"]);
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.input.text(), "/goal pause tail");
    assert_eq!(app.input.cursor(), "/goal pause".len());
}

#[test]
fn arrows_move_the_highlight_and_wrap_at_the_ends() {
    let mut app = App::new();
    type_chars(&mut app, "/goal ");
    assert_eq!(app.goal_band_selected(), 0);
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.goal_band_selected(), 1);
    app.on_key(key(KeyCode::Up));
    app.on_key(key(KeyCode::Up));
    assert_eq!(
        app.goal_band_selected(),
        3,
        "↑ from the first wraps to the last"
    );
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.goal_band_selected(),
        0,
        "↓ from the last wraps to the first"
    );
    app.on_key(key(KeyCode::Up));
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.input.text(), "/goal resume");
}

#[test]
fn the_highlight_starts_over_when_the_filter_changes() {
    let mut app = App::new();
    type_chars(&mut app, "/goal ");
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.goal_band_selected(), 2);
    type_chars(&mut app, "r");
    assert_eq!(offered(&app), ["resume"]);
    assert_eq!(app.goal_band_selected(), 0);
}

#[test]
fn esc_closes_the_band_until_the_text_changes() {
    let mut app = App::new();
    type_chars(&mut app, "/goal p");
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(!app.goal_band_active());
    assert_eq!(app.input.text(), "/goal p", "Esc keeps the draft");
    type_chars(&mut app, "a");
    assert!(app.goal_band_active(), "an edit opens it again");
}

#[test]
fn esc_with_the_band_open_mid_turn_only_closes_it() {
    let mut app = App::new();
    app.begin_stream();
    type_chars(&mut app, "/goal ");
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(app.turn_active(), "the turn keeps running");
}

#[test]
fn enter_submits_the_draft_as_typed_never_the_highlight() {
    let mut app = App::new();
    type_chars(&mut app, "/goal pa");
    assert!(app.goal_band_active());
    let action = app.on_key(key(KeyCode::Enter));
    assert_eq!(
        action,
        Action::GoalChanged("Goal active · \"pa\"".to_string())
    );
    assert_eq!(app.goal().unwrap().objective, "pa");
}

#[test]
fn palette_tab_on_goal_completes_the_command_and_opens_the_band() {
    let mut app = App::new();
    type_chars(&mut app, "/go");
    assert_eq!(
        app.highlighted_command().map(|c| c.effect),
        Some(CommandEffect::Goal)
    );
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert_eq!(app.input.text(), "/goal ");
    assert!(app.command_menu.is_none());
    assert!(app.goal_band_active());
}

#[test]
fn palette_enter_on_goal_runs_the_bare_command() {
    let mut app = App::new();
    type_chars(&mut app, "/goal");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(GOAL_NONE_NOTICE.to_string())
    );
    assert!(app.input.is_empty());
}

// ===== reading the command =====

#[test]
fn parse_goal_command_reads_controls_and_objectives() {
    use GoalCommand::*;
    let cases: &[(&str, Option<GoalCommand>)] = &[
        ("/goal", Some(Summary)),
        ("/goal   ", Some(Summary)),
        ("/goal clear", Some(Clear)),
        ("/goal edit", Some(Edit)),
        ("/goal PAUSE", Some(Pause)),
        ("/goal  Resume ", Some(Resume)),
        ("/goal\tclear", Some(Clear)),
        (
            "/goal pause the build",
            Some(Set("pause the build".to_string())),
        ),
        (
            "/goal  fix the bug\nand test it ",
            Some(Set("fix the bug\nand test it".to_string())),
        ),
        ("/goal\nclear", Some(Clear)),
        ("/goalx", None),
        ("/go", None),
        ("goal x", None),
        (" /goal x", None),
    ];
    for (text, want) in cases {
        assert_eq!(&parse_goal_command(text), want, "{text:?}");
    }
}

// ===== the forms =====

#[test]
fn setting_a_goal_activates_it_with_a_notice() {
    let mut app = App::new();
    let action = enter(&mut app, "/goal Add retries to the upload client");
    assert_eq!(
        action,
        Action::GoalChanged("Goal active · \"Add retries to the upload client\"".to_string())
    );
    let goal = app.goal().unwrap();
    assert_eq!(goal.objective, "Add retries to the upload client");
    assert_eq!(goal.status, GoalStatus::Active);
    assert!(app.input.is_empty());
    assert_eq!(
        app.input_history.up().as_deref(),
        Some("/goal Add retries to the upload client"),
        "the draft is recalled with ↑ like a message"
    );
}

#[test]
fn a_long_objective_is_cut_in_the_notice_but_kept_whole() {
    let mut app = App::new();
    let objective = "word ".repeat(80);
    let Action::GoalChanged(notice) = enter(&mut app, &format!("/goal {objective}")) else {
        panic!("expected a goal change");
    };
    assert!(notice.ends_with("…\""), "{notice}");
    assert!(notice.chars().count() < 240, "{notice}");
    assert_eq!(app.goal().unwrap().objective, objective.trim());
}

#[test]
fn an_objective_past_the_limit_is_refused() {
    let mut app = App::new();
    let objective = "x".repeat(crate::goal::MAX_OBJECTIVE_CHARS + 1);
    assert_eq!(
        enter(&mut app, &format!("/goal {objective}")),
        Action::Toast(GOAL_TOO_LONG_NOTICE.to_string())
    );
    assert!(app.goal().is_none());
}

#[test]
fn a_bare_goal_with_no_goal_says_how_to_start_one() {
    let mut app = App::new();
    assert_eq!(
        enter(&mut app, "/goal "),
        Action::Toast(GOAL_NONE_NOTICE.to_string())
    );
}

#[test]
fn a_bare_goal_commits_the_summary_and_the_commands_that_apply() {
    let mut app = app_with_goal("Ship it");
    goal_mut(&mut app).tokens_used = 38_200;
    goal_mut(&mut app).time_used_seconds = 250;
    assert_eq!(
        enter(&mut app, "/goal"),
        Action::Notice(
            "Goal active · \"Ship it\"\n\
             Time used: 4m 10s · Tokens used: 38.2k\n\
             Commands: /goal edit, /goal pause, /goal clear"
                .to_string()
        )
    );
    goal_mut(&mut app).token_budget = Some(80_000);
    goal_mut(&mut app).status = GoalStatus::Paused;
    let Action::Notice(paused) = enter(&mut app, "/goal") else {
        panic!("expected the summary");
    };
    assert!(
        paused.contains("Tokens used: 38.2k · Token budget: 80k"),
        "{paused}"
    );
    assert!(
        paused.ends_with("Commands: /goal edit, /goal resume, /goal clear"),
        "{paused}"
    );
    goal_mut(&mut app).status = GoalStatus::Complete;
    let Action::Notice(done) = enter(&mut app, "/goal") else {
        panic!("expected the summary");
    };
    assert!(done.starts_with("Goal complete · "), "{done}");
    assert!(
        done.ends_with("Commands: /goal edit, /goal clear"),
        "{done}"
    );
}

#[test]
fn clear_removes_the_goal_or_says_there_is_none() {
    let mut app = app_with_goal("Ship it");
    assert_eq!(
        enter(&mut app, "/goal clear"),
        Action::GoalChanged("Goal cleared".to_string())
    );
    assert!(app.goal().is_none());
    assert_eq!(
        enter(&mut app, "/goal clear"),
        Action::Toast(GOAL_CLEAR_NONE_NOTICE.to_string())
    );
}

#[test]
fn pause_and_resume_move_the_status_or_say_why_not() {
    let mut app = App::new();
    assert_eq!(
        enter(&mut app, "/goal pause"),
        Action::Toast("Can't pause: no goal is set".to_string())
    );
    assert_eq!(
        enter(&mut app, "/goal resume"),
        Action::Toast("Can't resume: no goal is set".to_string())
    );
    let mut app = app_with_goal("Ship it");
    assert_eq!(
        enter(&mut app, "/goal resume"),
        Action::Toast("Can't resume: the goal is already active".to_string())
    );
    goal_mut(&mut app).time_used_seconds = 250;
    assert_eq!(
        enter(&mut app, "/goal pause"),
        Action::GoalChanged("Goal paused · \"Ship it\" · 4m 10s".to_string())
    );
    assert_eq!(status(&app), GoalStatus::Paused);
    assert_eq!(
        enter(&mut app, "/goal pause"),
        Action::Toast("Can't pause: the goal is already paused".to_string())
    );
    assert_eq!(
        enter(&mut app, "/goal RESUME"),
        Action::GoalChanged("Goal active · \"Ship it\" · 4m 10s".to_string())
    );
    assert_eq!(status(&app), GoalStatus::Active);
    goal_mut(&mut app).status = GoalStatus::Complete;
    assert_eq!(
        enter(&mut app, "/goal pause"),
        Action::Toast("Can't pause: the goal is complete".to_string())
    );
}

#[test]
fn a_budgeted_goal_names_its_tokens_in_the_notice() {
    let mut app = app_with_goal("Ship it");
    goal_mut(&mut app).token_budget = Some(80_000);
    goal_mut(&mut app).tokens_used = 1_500;
    assert_eq!(
        enter(&mut app, "/goal pause"),
        Action::GoalChanged("Goal paused · \"Ship it\" · 1.5k/80k tokens".to_string())
    );
}

#[test]
fn goal_commands_run_mid_turn_instead_of_steering_or_queueing() {
    let mut app = app_with_goal("Ship it");
    app.begin_stream();
    assert_eq!(
        enter(&mut app, "/goal pause"),
        Action::GoalChanged("Goal paused · \"Ship it\"".to_string())
    );
    assert!(app.turn_active(), "pausing never interrupts the turn");
    assert!(app.queued.is_empty());
    // Tab, which would queue a message, runs a goal draft too — once the
    // band, which offers the word the caret ends, has taken its own Tab.
    app.input = TextArea::from_text("/goal resume");
    assert!(app.goal_band_active());
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert_eq!(app.input.text(), "/goal resume");
    assert_eq!(
        app.on_key(key(KeyCode::Tab)),
        Action::GoalChanged("Goal active · \"Ship it\"".to_string())
    );
    assert!(app.queued.is_empty());
    assert!(app.input.is_empty());
}

#[test]
fn a_goal_draft_in_shell_mode_is_a_shell_command() {
    let mut app = App::new();
    type_chars(&mut app, "!/goal clear");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::RunShell("/goal clear".to_string())
    );
}

// ===== replacing a goal =====

#[test]
fn setting_over_an_unfinished_goal_asks_first_with_keep_highlighted() {
    let mut app = app_with_goal("Old");
    assert_eq!(enter(&mut app, "/goal New"), Action::None);
    let page = app.goal_page.as_ref().expect("the replace page");
    assert_eq!(page.replacement(), Some("New"));
    assert_eq!(app.highlighted_goal_choice(), Some(GoalReplaceChoice::Keep));
    // Enter straight away keeps the old goal.
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert!(app.goal_page.is_none());
    assert_eq!(app.goal().unwrap().objective, "Old");
}

#[test]
fn replacing_starts_the_new_goal_from_nothing() {
    let mut app = app_with_goal("Old");
    goal_mut(&mut app).tokens_used = 9_000;
    enter(&mut app, "/goal New");
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.highlighted_goal_choice(),
        Some(GoalReplaceChoice::Replace)
    );
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::GoalChanged("Goal active · \"New\"".to_string())
    );
    let goal = app.goal().unwrap();
    assert_eq!((goal.objective.as_str(), goal.tokens_used), ("New", 0));
    assert!(app.goal_page.is_none());
}

#[test]
fn the_replace_page_takes_digits_and_closes_on_esc_and_ctrl_c() {
    let mut app = app_with_goal("Old");
    enter(&mut app, "/goal New");
    assert_eq!(
        app.on_key(key(KeyCode::Char('2'))),
        Action::GoalChanged("Goal active · \"New\"".to_string())
    );
    for close in [key(KeyCode::Esc), ctrl('c')] {
        enter(&mut app, "/goal Newer");
        assert!(app.goal_page.is_some());
        assert_eq!(app.on_key(close), Action::None);
        assert!(app.goal_page.is_none());
        assert_eq!(app.goal().unwrap().objective, "New");
    }
}

#[test]
fn a_complete_goal_is_replaced_without_asking() {
    let mut app = app_with_goal("Old");
    goal_mut(&mut app).status = GoalStatus::Complete;
    assert_eq!(
        enter(&mut app, "/goal New"),
        Action::GoalChanged("Goal active · \"New\"".to_string())
    );
    assert!(app.goal_page.is_none());
}

// ===== editing a goal =====

#[test]
fn edit_opens_the_objective_in_a_field() {
    let mut app = App::new();
    assert_eq!(
        enter(&mut app, "/goal edit"),
        Action::Toast("Can't edit: no goal is set".to_string())
    );
    let mut app = app_with_goal("Old words");
    assert_eq!(enter(&mut app, "/goal edit"), Action::None);
    let page = app.goal_page.as_ref().expect("the edit page");
    assert_eq!(page.field().map(TextArea::text), Some("Old words"));
}

#[test]
fn saving_an_edit_keeps_the_status_and_usage() {
    let mut app = app_with_goal("Old");
    goal_mut(&mut app).tokens_used = 9_000;
    goal_mut(&mut app).status = GoalStatus::Paused;
    enter(&mut app, "/goal edit");
    type_chars(&mut app, " and more");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::GoalChanged("Goal paused · \"Old and more\"".to_string()),
        "tokens are named only against a budget"
    );
    let goal = app.goal().unwrap();
    assert_eq!(goal.objective, "Old and more");
    assert_eq!((goal.status, goal.tokens_used), (GoalStatus::Paused, 9_000));
    assert!(app.goal_page.is_none());
}

#[test]
fn an_edit_of_a_finished_goal_makes_it_active_again() {
    let mut app = app_with_goal("Old");
    goal_mut(&mut app).status = GoalStatus::Complete;
    enter(&mut app, "/goal edit");
    type_chars(&mut app, "!");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::GoalChanged("Goal active · \"Old!\"".to_string())
    );
}

#[test]
fn the_edit_field_refuses_a_blank_objective_and_breaks_lines() {
    let mut app = app_with_goal("Old");
    enter(&mut app, "/goal edit");
    for _ in 0..3 {
        app.on_key(key(KeyCode::Backspace));
    }
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(GOAL_EDIT_EMPTY_NOTICE.to_string())
    );
    assert!(app.goal_page.is_some(), "the page stays to be fixed");
    type_chars(&mut app, "a");
    app.on_key(alt(KeyCode::Enter));
    type_chars(&mut app, "b");
    assert_eq!(
        app.goal_page
            .as_ref()
            .and_then(GoalPage::field)
            .map(TextArea::text),
        Some("a\nb")
    );
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(app.goal_page.is_none());
    assert_eq!(app.goal().unwrap().objective, "Old", "Esc saves nothing");
}

#[test]
fn a_paste_lands_in_the_edit_field() {
    let mut app = app_with_goal("Old");
    enter(&mut app, "/goal edit");
    app.paste_into_goal_edit(" pasted");
    assert_eq!(
        app.goal_page
            .as_ref()
            .and_then(GoalPage::field)
            .map(TextArea::text),
        Some("Old pasted")
    );
}

// ===== accounting (docs/slash-commands/goal.md *Usage accounting*) =====

fn usage(input: u64, cached: u64, output: u64) -> crate::stream::TokenUsage {
    crate::stream::TokenUsage {
        input,
        cached,
        output,
        ..crate::stream::TokenUsage::default()
    }
}

/// End the running turn `secs` in, its reply `reply` (none when empty).
fn finish_turn(app: &mut App, reply: &str, secs: u64) {
    if !reply.is_empty() {
        app.push_chunk(reply);
    }
    app.finish_stream();
    app.end_turn(secs);
}

/// Run one continuation turn the way the loop does, replying `reply`.
fn continuation(app: &mut App, reply: &str) {
    assert!(app.goal_wants_continuation());
    app.record_goal_continuation();
    app.begin_stream();
    finish_turn(app, reply, 1);
}

fn spent(app: &App) -> (u64, u64) {
    let goal = app.goal().expect("a goal");
    (goal.tokens_used, goal.time_used_seconds)
}

#[test]
fn a_goal_turn_charges_its_uncached_input_and_its_output() {
    let mut app = app_with_goal("Ship it");
    app.begin_stream();
    app.apply_usage(&usage(10_000, 8_000, 500));
    app.apply_usage(&usage(12_000, 10_000, 300));
    finish_turn(&mut app, "done", 42);
    assert_eq!(spent(&app), (2_500 + 2_300, 42));
}

#[test]
fn a_paused_goal_is_charged_nothing() {
    let mut app = app_with_goal("Ship it");
    enter(&mut app, "/goal pause");
    app.begin_stream();
    app.apply_usage(&usage(1_000, 0, 100));
    finish_turn(&mut app, "done", 30);
    assert_eq!(spent(&app), (0, 0));
}

#[test]
fn a_pause_mid_turn_charges_what_was_spent_and_nothing_after() {
    let mut app = app_with_goal("Ship it");
    app.begin_stream();
    app.set_status_times(Duration::from_secs(10), None);
    app.apply_usage(&usage(1_000, 0, 0));
    enter(&mut app, "/goal pause");
    app.apply_usage(&usage(5_000, 0, 0));
    finish_turn(&mut app, "done", 30);
    assert_eq!(spent(&app), (1_000, 10));
}

#[test]
fn a_goal_set_mid_turn_adopts_the_turn_from_then_on() {
    let mut app = App::new();
    app.begin_stream();
    app.set_status_times(Duration::from_secs(5), None);
    app.apply_usage(&usage(1_000, 0, 0));
    enter(&mut app, "/goal Ship it");
    app.apply_usage(&usage(2_000, 0, 0));
    finish_turn(&mut app, "done", 20);
    assert_eq!(spent(&app), (2_000, 15));
}

#[test]
fn a_resume_mid_turn_does_not_bill_the_paused_stretch() {
    let mut app = app_with_goal("Ship it");
    app.begin_stream();
    app.set_status_times(Duration::from_secs(10), None);
    enter(&mut app, "/goal pause");
    app.set_status_times(Duration::from_secs(25), None);
    enter(&mut app, "/goal resume");
    finish_turn(&mut app, "done", 40);
    assert_eq!(spent(&app).1, 10 + 15);
}

#[test]
fn the_goals_time_runs_with_the_turn_it_is_charged_for() {
    assert_eq!(App::new().goal_time_used(), 0);
    let mut app = app_with_goal("Ship it");
    goal_mut(&mut app).time_used_seconds = 60;
    assert_eq!(app.goal_time_used(), 60);
    app.begin_stream();
    app.set_status_times(Duration::from_secs(5), None);
    assert_eq!(
        app.goal_time_used(),
        65,
        "the running turn counts as it goes"
    );
    enter(&mut app, "/goal pause");
    app.set_status_times(Duration::from_secs(9), None);
    assert_eq!(app.goal_time_used(), 65, "a paused goal's clock stops");
    enter(&mut app, "/goal resume");
    app.set_status_times(Duration::from_secs(11), None);
    assert_eq!(app.goal_time_used(), 67, "and starts again from the resume");
    finish_turn(&mut app, "done", 12);
    assert_eq!(app.goal_time_used(), 68);
}

#[test]
fn reaching_the_budget_limits_the_goal_and_stops_the_loop() {
    let mut app = app_with_goal("Ship it");
    goal_mut(&mut app).token_budget = Some(1_000);
    app.begin_stream();
    app.apply_usage(&usage(1_200, 0, 0));
    assert_eq!(status(&app), GoalStatus::BudgetLimited);
    finish_turn(&mut app, "done", 3);
    assert_eq!(
        spent(&app),
        (1_200, 3),
        "a limited goal still pays its turn"
    );
    assert!(!app.goal_wants_continuation());
}

// ===== what ends the loop =====

#[test]
fn a_failed_turn_leaves_an_active_goal_stalled() {
    let mut app = app_with_goal("Ship it");
    app.begin_stream();
    app.set_status_times(Duration::from_secs(4), None);
    app.fail_stream("boom");
    assert_eq!(status(&app), GoalStatus::Blocked);
    assert_eq!(spent(&app).1, 4);
    assert_eq!(
        app.take_goal_notice(),
        None,
        "the strip says it, not a notice"
    );
}

#[test]
fn an_interrupt_pauses_an_active_goal_and_says_so() {
    let mut app = app_with_goal("Ship it");
    app.begin_stream();
    app.push_chunk("partial");
    app.interrupt_turn(7);
    assert_eq!(status(&app), GoalStatus::Paused);
    assert_eq!(spent(&app).1, 7);
    assert_eq!(
        app.take_goal_notice().as_deref(),
        Some("Goal paused · \"Ship it\" · 7s")
    );
    assert_eq!(app.take_goal_notice(), None);
}

#[test]
fn an_interrupt_leaves_a_goal_that_is_not_active_alone() {
    let mut app = app_with_goal("Ship it");
    enter(&mut app, "/goal pause");
    app.begin_stream();
    app.push_chunk("partial");
    app.interrupt_turn(7);
    assert_eq!(status(&app), GoalStatus::Paused);
    assert_eq!(app.take_goal_notice(), None);
}

#[test]
fn three_empty_continuation_turns_stall_the_goal() {
    let mut app = app_with_goal("Ship it");
    for round in 1..=3 {
        continuation(&mut app, "");
        let want = if round < 3 {
            GoalStatus::Active
        } else {
            GoalStatus::Blocked
        };
        assert_eq!(status(&app), want, "after {round}");
    }
    assert!(!app.goal_wants_continuation());
}

#[test]
fn any_activity_or_a_user_turn_starts_the_count_over() {
    let mut app = app_with_goal("Ship it");
    continuation(&mut app, "");
    continuation(&mut app, "");
    continuation(&mut app, "progress");
    continuation(&mut app, "");
    continuation(&mut app, "");
    exchange(&mut app, "keep going", "ok");
    continuation(&mut app, "");
    continuation(&mut app, "");
    enter(&mut app, "/goal pause");
    enter(&mut app, "/goal resume");
    continuation(&mut app, "");
    continuation(&mut app, "");
    assert_eq!(status(&app), GoalStatus::Active);
}

#[test]
fn the_model_completing_the_goal_charges_what_was_spent_first() {
    let mut app = app_with_goal("Ship it");
    app.begin_stream();
    app.set_status_times(Duration::from_secs(12), None);
    app.apply_usage(&usage(100, 0, 0));
    app.apply_goal_change(crate::goal::GoalChange::Status(GoalStatus::Complete));
    app.apply_usage(&usage(900, 0, 0));
    finish_turn(&mut app, "done", 30);
    assert_eq!(status(&app), GoalStatus::Complete);
    assert_eq!(spent(&app), (100, 12));
    assert!(!app.goal_wants_continuation());
}

#[test]
fn a_goal_the_model_creates_lands_only_where_there_is_none_unfinished() {
    let mut app = App::new();
    app.begin_stream();
    let created =
        |objective: &str| crate::goal::GoalChange::Created(Goal::new(objective).expect("valid"));
    app.apply_goal_change(created("First"));
    assert_eq!(app.goal().unwrap().objective, "First");
    app.apply_usage(&usage(50, 0, 0));
    assert_eq!(spent(&app).0, 50, "it adopts the turn that made it");
    app.apply_goal_change(created("Second"));
    assert_eq!(app.goal().unwrap().objective, "First");
}

// ===== continuation turns =====

#[test]
fn a_continuation_needs_an_active_goal_and_nothing_running() {
    assert!(!App::new().goal_wants_continuation());
    let mut app = app_with_goal("Ship it");
    assert!(app.goal_wants_continuation());
    app.begin_stream();
    assert!(!app.goal_wants_continuation(), "a turn is running");
    finish_turn(&mut app, "done", 1);
    assert!(app.goal_wants_continuation());
    enter(&mut app, "/goal pause");
    assert!(!app.goal_wants_continuation());
}

#[test]
fn the_continuation_prompt_is_a_note_the_model_reads_verbatim() {
    let mut app = app_with_goal("Ship it");
    app.record_goal_continuation();
    let Some(HistoryItem::HookNote(note)) = app.history.last() else {
        panic!("expected the continuation note");
    };
    assert_eq!(note.label, GOAL_NOTE_LABEL);
    assert!(note.report.is_none(), "no cell");
    assert!(note.text.starts_with(crate::goal::CONTINUATION_LEAD));
    assert!(note.text.contains("<objective>\nShip it\n</objective>"));
}

// ===== the goal's life with the conversation =====

#[test]
fn clear_starts_the_conversation_without_a_goal() {
    let mut app = app_with_goal("Ship it");
    app.begin_stream();
    app.clear_conversation();
    assert!(app.goal().is_none());
    assert!(!app.goal_wants_continuation());
}

#[test]
fn a_restored_active_goal_comes_back_paused() {
    let mut app = App::new();
    app.restore_goal(Some(Goal::new("Ship it").unwrap()));
    assert_eq!(status(&app), GoalStatus::Paused);
    assert!(!app.goal_wants_continuation());
    app.restore_goal(None);
    assert!(app.goal().is_none());
}

#[test]
fn every_change_to_the_goal_moves_its_revision() {
    let mut app = App::new();
    let mut last = app.goal_revision();
    let mut moved = |app: &App, what: &str| {
        assert!(app.goal_revision() > last, "{what}");
        last = app.goal_revision();
    };
    enter(&mut app, "/goal Ship it");
    moved(&app, "set");
    app.begin_stream();
    app.apply_usage(&usage(10, 0, 0));
    moved(&app, "a charge");
    finish_turn(&mut app, "done", 2);
    moved(&app, "the turn's time");
    enter(&mut app, "/goal pause");
    moved(&app, "pause");
    enter(&mut app, "/goal clear");
    moved(&app, "clear");
}

#[test]
fn a_conversation_a_goal_began_can_be_forked_and_archived() {
    // `/goal` is the user's input: once its first continuation is recorded
    // the conversation lists in `/resume` under the objective
    // (`session::preview_of`), so `/fork` and `/archive` take it — even
    // with the goal cleared since, as the listing still does.
    let mut app = app_with_goal("Ship the parser");
    app.record_goal_continuation();
    enter(&mut app, "/goal clear");
    type_chars(&mut app, "/fork");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::ForkConversation);
    type_chars(&mut app, "/archive");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::OpenArchiveConfirm);
}
