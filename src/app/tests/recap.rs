//! The conversation recap on `App` — who may ask for one and when, whose
//! answer lands, and what lets go of one (`docs/slash-commands/recap.md`).

use super::*;
use crate::recap::{
    DEFAULT_AUTO_RECAP, NoRecap, RECAP_MIN_TURNS, RECAP_TURNS_BETWEEN, RECAP_WINDOW, Recap,
    RecapAnswer, RecapRequest, RecapTrigger,
};

/// A conversation that moved on far enough to be recapped unasked.
fn worked() -> App {
    let mut app = App::new();
    more_turns(&mut app, RECAP_MIN_TURNS);
    app
}

fn more_turns(app: &mut App, count: usize) {
    for n in 1..=count {
        exchange(app, &format!("step {n}"), &format!("Step {n} is done."));
    }
}

fn written(round: u64) -> RecapAnswer {
    RecapAnswer {
        round,
        recap: Ok(Recap {
            summary: "The steps are done.".to_string(),
            next_action: Some("Run the tests.".to_string()),
            timestamp: String::new(),
            secs: 0,
        }),
        usage: None,
    }
}

fn busy() -> NoRecap {
    NoRecap {
        reason: "HTTP 503".to_string(),
        try_again: true,
    }
}

fn failed(round: u64) -> RecapAnswer {
    RecapAnswer {
        round,
        recap: Err(busy()),
        usage: None,
    }
}

/// Whether a recap nobody asked for is wanted now, and so waited for.
fn wanted(app: &App) -> bool {
    app.recap_wait().is_some()
}

/// `/recap` typed and run: what it asks.
fn asked_for(app: &mut App) -> RecapRequest {
    type_str(app, "/recap");
    match app.on_key(key(KeyCode::Enter)) {
        Action::Recap(request) => request,
        other => panic!("not a request: {other:?}"),
    }
}

/// …and the round it asks in.
fn asked(app: &mut App) -> u64 {
    asked_for(app).round()
}

/// What `/recap` says when it asks for nothing.
fn refused(app: &mut App) -> Action {
    type_str(app, "/recap");
    let action = app.on_key(key(KeyCode::Enter));
    assert!(app.input.is_empty(), "the command was run");
    action
}

// ===== the command =====

#[test]
fn the_palette_lists_recap_after_resume() {
    // Both bring a user back into work already done; and coming second,
    // `/recap` takes no letters `/resume` had.
    let at = |name: &str| COMMANDS.iter().position(|c| c.name == name);
    let recap = at("recap").expect("/recap is registered");
    assert_eq!(Some(recap), at("resume").map(|resume| resume + 1));
    assert_eq!(COMMANDS[recap].effect, CommandEffect::Recap);
    let mut app = App::new();
    let highlighted = |app: &App| app.highlighted_command().map(|c| c.name.into_owned());
    type_str(&mut app, "/re");
    assert_eq!(highlighted(&app).as_deref(), Some("resume"));
    type_str(&mut app, "c");
    assert_eq!(highlighted(&app).as_deref(), Some("recap"));
}

#[test]
fn slash_recap_asks_about_what_was_said() {
    // One exchange is enough for a user who asks.
    let mut app = App::new();
    exchange(&mut app, "fix CI", "Fixed.");
    type_str(&mut app, "/recap");
    let Action::Recap(request) = app.on_key(key(KeyCode::Enter)) else {
        panic!("a request");
    };
    assert_eq!(request.exchanges().len(), 1);
    assert_eq!(request.exchanges()[0].asked, "fix CI");
    assert_eq!(request.exchanges()[0].answered, "Fixed.");
    assert!(app.recapping() && app.recap_stands());
    assert!(app.input.is_empty());
    assert!(!app.turn_active(), "it is no turn: the composer stays free");
}

#[test]
fn a_recap_reads_the_goal_as_it_was_last_edited() {
    // The editor sends no message: the cell it leaves is the only place the
    // new objective stands, so a recap that missed it would tell the old one.
    let mut app = App::new();
    let enter = |app: &mut App, draft: &str| {
        type_str(app, draft);
        app.on_key(key(KeyCode::Enter))
    };
    enter(&mut app, "/goal port the parser");
    exchange(&mut app, "port the parser", "Half of it is ported.");
    enter(&mut app, "/goal edit");
    app.on_key(ctrl('u'));
    let Action::GoalChanged(cell) = enter(&mut app, "port the lexer instead") else {
        panic!("the goal is edited");
    };
    app.record_local_message(&cell);
    let Action::Recap(request) = enter(&mut app, "/recap") else {
        panic!("a request");
    };
    let asked: Vec<&str> = request.exchanges().iter().map(|e| &*e.asked).collect();
    assert_eq!(asked, ["port the parser", "port the lexer instead"]);
}

#[test]
fn a_recap_of_a_long_conversation_carries_its_title() {
    // The request holds the newest exchanges only, and the title says what
    // they are the end of — whether or not the row shows it.
    let mut app = App::new();
    more_turns(&mut app, RECAP_WINDOW + 1);
    app.restore_thread_title(Some("Port the parser".to_string()));
    app.settings.thread_title = false;
    type_str(&mut app, "/recap");
    let Action::Recap(request) = app.on_key(key(KeyCode::Enter)) else {
        panic!("a request");
    };
    assert!(
        request.prompt().contains("title: Port the parser]"),
        "{}",
        request.prompt()
    );
}

#[test]
fn recap_mid_turn_is_rejected_with_a_toast() {
    let mut app = worked();
    app.record_user_message("one more");
    app.begin_stream();
    assert_eq!(
        refused(&mut app),
        Action::Toast(RECAP_BUSY_NOTICE.to_string())
    );
    assert!(app.turn_active(), "the running turn is untouched");
}

#[test]
fn recap_with_nothing_said_is_rejected_with_a_toast() {
    let nothing = Action::Toast(RECAP_EMPTY_NOTICE.to_string());
    let mut app = App::new();
    assert_eq!(refused(&mut app), nothing);
    // A `!` command says nothing to the agent, and its output is not read.
    app.record_message(Role::Shell, "cargo test");
    assert_eq!(refused(&mut app), nothing);
    assert!(!app.recapping());
}

#[test]
fn one_recap_is_written_at_a_time() {
    let mut app = worked();
    let round = asked(&mut app);
    assert_eq!(
        refused(&mut app),
        Action::Toast(RECAP_RUNNING_NOTICE.to_string())
    );
    assert!(app.recapping());
    assert!(matches!(
        app.apply_recap(written(round)),
        RecapOutcome::Landed(..)
    ));
}

#[test]
fn recap_in_an_agents_session_is_rejected_with_a_toast() {
    // It tells the main conversation and lands there, which that view does
    // not show. Only leaving it out of the list would send what was typed to
    // the agent, as a message.
    let mut app = worked();
    app.open_agent_view("a1");
    let elsewhere = Action::Toast("/recap works in the main conversation".to_string());
    assert_eq!(refused(&mut app), elsewhere);
    assert!(!app.recapping());
    // The lead being at work is not what stands in the way.
    app.begin_stream();
    assert_eq!(refused(&mut app), elsewhere);
}

// ===== the answer =====

#[test]
fn a_recap_is_recorded_where_the_conversation_stands() {
    let mut app = worked();
    app.set_clock(|| STAMP.to_string());
    let round = asked(&mut app);
    let before = (
        app.history.len(),
        app.history_generation(),
        app.history_epoch(),
    );
    let RecapOutcome::Landed(RecapTrigger::Command, recap) = app.apply_recap(written(round)) else {
        panic!("it landed");
    };
    assert_eq!(recap.timestamp, STAMP);
    assert_eq!(app.history.last(), Some(&HistoryItem::Recap(recap)));
    assert_eq!(
        (
            app.history.len(),
            app.history_generation(),
            app.history_epoch()
        ),
        (before.0 + 1, before.1, before.2),
        "the history only grew"
    );
    assert!(!app.recapping() && !app.recap_stands());
    assert_eq!(app.apply_recap(written(round)), RecapOutcome::Stale);
}

#[test]
fn a_recap_says_how_long_it_took_to_write() {
    // The boundary's clock, as the strip's row read it to the end: whole
    // seconds, so the cell never says less than the row it stands in for did.
    let ms = Duration::from_millis;
    let mut app = worked();
    app.set_recap_elapsed(ms(9_000));
    assert_eq!(app.recap_elapsed(), None, "nothing is being written");
    let round = asked(&mut app);
    assert_eq!(
        app.recap_elapsed(),
        Some(Duration::ZERO),
        "it starts at zero"
    );
    app.set_recap_elapsed(ms(4_900));
    assert_eq!(app.recap_elapsed(), Some(ms(4_900)));
    let RecapOutcome::Landed(_, recap) = app.apply_recap(written(round)) else {
        panic!("it landed");
    };
    assert_eq!(recap.secs, 4);
    assert_eq!(app.history.last(), Some(&HistoryItem::Recap(recap)));
    assert_eq!(app.recap_elapsed(), None);
}

#[test]
fn each_recap_is_timed_from_its_own_start() {
    let mut app = worked();
    asked(&mut app);
    app.set_recap_elapsed(Duration::from_secs(40));
    app.on_key(key(KeyCode::Esc));
    assert_eq!(app.recap_elapsed(), None, "let go of");
    asked(&mut app);
    assert_eq!(app.recap_elapsed(), Some(Duration::ZERO));
}

#[test]
fn one_nobody_asked_for_is_timed_out_of_sight() {
    // The strip shows nothing of it while it is written, and the cell it
    // leaves reads like any other's.
    let mut app = worked();
    let round = app.away_recap_request().expect("one is wanted").round();
    app.set_recap_elapsed(Duration::from_secs(7));
    assert_eq!(app.recap_elapsed(), None);
    let RecapOutcome::Landed(RecapTrigger::Away, recap) = app.apply_recap(written(round)) else {
        panic!("it landed");
    };
    assert_eq!(recap.secs, 7);
}

#[test]
fn a_failure_records_nothing_and_says_who_asked() {
    let mut app = worked();
    let round = asked(&mut app);
    let before = app.history.len();
    assert_eq!(
        app.apply_recap(failed(round)),
        RecapOutcome::Failed(RecapTrigger::Command, busy())
    );
    assert_eq!(app.history.len(), before);
    assert!(!app.recapping(), "and another can be asked for");
    let round = app.away_recap_request().expect("wanted").round();
    assert_eq!(
        app.apply_recap(failed(round)),
        RecapOutcome::Failed(RecapTrigger::Away, busy())
    );
}

#[test]
fn only_the_newest_requests_answer_lands() {
    let mut app = worked();
    let older = asked(&mut app);
    app.on_key(key(KeyCode::Esc));
    let newer = asked(&mut app);
    assert!(newer > older);
    assert_eq!(app.apply_recap(written(older)), RecapOutcome::Stale);
    assert!(app.recapping(), "the newer one is still on its way");
    assert!(matches!(
        app.apply_recap(written(newer)),
        RecapOutcome::Landed(..)
    ));
}

// ===== what lets go of one =====

#[test]
fn whatever_starts_next_lets_go_of_a_recap() {
    // Its answer would tell a conversation that has moved on.
    let starts: [fn(&mut App); 4] = [
        |app| {
            app.record_user_message("go on");
            app.begin_stream();
        },
        |app| app.begin_shell("ls"),
        |app| app.begin_compact(false),
        |app| {
            type_str(app, "/clear");
            assert_eq!(app.on_key(key(KeyCode::Enter)), Action::Clear);
        },
    ];
    for start in starts {
        let mut app = worked();
        let round = asked(&mut app);
        start(&mut app);
        assert!(!app.recap_stands() && !app.recapping());
        // Nor once that is over.
        app.finish_stream();
        app.end_turn(1);
        assert!(!app.recap_stands());
        assert_eq!(app.apply_recap(written(round)), RecapOutcome::Stale);
        assert!(
            !app.history
                .iter()
                .any(|item| matches!(item, HistoryItem::Recap(_)))
        );
    }
}

#[test]
fn a_start_that_stops_a_recap_says_so_once() {
    // The user is waiting for the recap they asked for, and may have sent the
    // next message on their way back to it, or done nothing at all: a
    // subagent's end starts a turn by itself.
    let starts: [fn(&mut App); 3] = [
        App::begin_stream,
        |app| app.begin_shell("ls"),
        |app| app.begin_compact(false),
    ];
    for start in starts {
        let mut app = worked();
        asked(&mut app);
        assert!(!app.take_overtaken_recap());
        start(&mut app);
        assert!(app.take_overtaken_recap());
        assert!(!app.take_overtaken_recap(), "it was said");
        // One nobody asked for goes the way it came.
        let mut app = worked();
        assert!(app.away_recap_request().is_some());
        start(&mut app);
        assert!(!app.take_overtaken_recap());
    }
    // What stops it on purpose needs no word: Esc, and leaving the
    // conversation it would have told.
    let mut app = worked();
    asked(&mut app);
    app.on_key(key(KeyCode::Esc));
    app.begin_stream();
    assert!(!app.take_overtaken_recap());
    let mut app = worked();
    asked(&mut app);
    type_str(&mut app, "/clear");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::Clear);
    app.begin_stream();
    assert!(!app.take_overtaken_recap());
}

#[test]
fn a_notice_of_the_same_step_stands_over_a_stopped_recaps() {
    // A message can hide a secret from the agent on its way out, or find a
    // skill that will not load, and there is room for one notice.
    let hid = "Hid the value of <secret:TOKEN> from the agent";
    let mut app = worked();
    asked(&mut app);
    app.show_toast(hid, ToastKind::Info);
    app.begin_stream();
    assert!(!app.take_overtaken_recap());
    let mut app = worked();
    asked(&mut app);
    app.begin_stream();
    app.show_toast(hid, ToastKind::Info);
    assert!(!app.take_overtaken_recap());
    // One from a step before gives way, as any does to the next.
    let mut app = worked();
    asked(&mut app);
    app.show_toast("Copied last message to clipboard", ToastKind::Info);
    assert!(!app.take_overtaken_recap());
    app.begin_stream();
    assert!(app.take_overtaken_recap());
}

#[test]
fn esc_lets_go_of_a_recap_before_it_does_anything_else() {
    let mut app = worked();
    let round = asked(&mut app);
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(!app.recapping() && !app.backtrack.primed);
    assert_eq!(app.apply_recap(written(round)), RecapOutcome::Stale);
    app.on_key(key(KeyCode::Esc));
    assert!(app.backtrack.primed, "the next one is Esc's own again");

    // A draft is no reason to keep writing, and is kept.
    let mut app = worked();
    asked(&mut app);
    type_str(&mut app, "a draft");
    app.on_key(key(KeyCode::Esc));
    assert!(!app.recapping());
    assert_eq!(app.input.text(), "a draft");
}

#[test]
fn an_open_band_or_view_takes_esc_first() {
    let mut app = worked();
    asked(&mut app);
    type_str(&mut app, "/");
    app.on_key(key(KeyCode::Esc));
    assert!(app.recapping(), "it closed the palette");
    app.input.clear();
    app.open_agent_view("a1");
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::LeaveAgentView);
    assert!(app.recapping(), "it left the agent's session");
}

#[test]
fn a_goal_is_told_with_how_it_stands() {
    let mut app = worked();
    assert!(!asked_for(&mut app).prompt().contains("<goal"));
    app.drop_recap();
    let mut goal = crate::goal::Goal::new("port every page".to_string());
    goal.status = crate::goal::GoalStatus::Paused;
    app.restore_goal(Some(goal), false);
    let prompt = asked_for(&mut app).prompt();
    assert!(
        prompt.contains("<goal status=\"paused\">\nport every page\n</goal>"),
        "{prompt}"
    );
}

// ===== one nobody asked for =====

#[test]
fn a_recap_is_wanted_once_there_is_something_to_have_forgotten() {
    // Whether its user is away is for the timer to say
    // (`recap::AwayTimer`): this is whether there is a reason to wait.
    assert!(wanted(&worked()));
    let mut short = App::new();
    more_turns(&mut short, RECAP_MIN_TURNS - 1);
    assert!(!wanted(&short), "too short to have forgotten");
}

#[test]
fn a_recap_waits_until_nothing_is_left_to_happen() {
    // A turn, or a subagent whose end starts one: what would be told is
    // about to change.
    let mut app = worked();
    app.begin_stream();
    assert!(!wanted(&app));
    app.finish_stream();
    app.end_turn(1);
    assert!(wanted(&app));

    let mut app = worked();
    app.start_agent_group(/*background=*/ true, &agent_specs(true));
    assert!(!wanted(&app));

    // Nor one another process is having, nor one whose startup review is
    // still to be answered.
    let mut app = worked();
    app.show_open_elsewhere();
    assert!(!wanted(&app));
    let mut app = worked();
    app.open_config_review(vec![servers_page()]);
    assert!(!wanted(&app));
}

/// The startup review's page over one new server.
fn servers_page() -> ReviewPage {
    let server = ReviewItem {
        key: ReviewKey::Server {
            source: "/repo/.mcp.json".to_string(),
            name: "gh".to_string(),
        },
        title: "gh · stdio".to_string(),
        detail: vec!["npx -y gh".to_string()],
        change: None,
        checked: true,
    };
    ReviewPage::new(
        ReviewKind::McpServers,
        vec![ReviewSection {
            scope: None,
            path: "~/repo/.mcp.json".to_string(),
            items: vec![server],
        }],
    )
}

#[test]
fn a_shell_left_running_does_not_hold_a_recap_off() {
    // A dev server runs for as long as the session does: waiting for its end
    // would be no recap at all.
    let mut app = worked();
    app.bg_started("bash_1", "npm run dev", None, true, None);
    assert!(wanted(&app));
}

#[test]
fn the_wait_is_as_long_as_the_row_says() {
    let mut app = worked();
    assert_eq!(app.recap_wait(), Some(DEFAULT_AUTO_RECAP));
    app.settings_mut().auto_recap_secs = 90;
    assert_eq!(app.recap_wait(), Some(Duration::from_secs(90)));
}

#[test]
fn auto_recap_at_never_leaves_only_the_command() {
    let mut app = worked();
    app.settings_mut().auto_recap_secs = 0;
    assert_eq!(app.recap_wait(), None);
    assert_eq!(app.away_recap_request(), None);
    asked(&mut app);
    assert!(app.recap_stands());
}

#[test]
fn a_recap_nobody_asked_for_shows_nothing_until_it_lands() {
    let mut app = worked();
    let round = app.away_recap_request().expect("wanted").round();
    assert!(app.recap_stands());
    assert!(!app.recapping(), "no row, and Esc keeps its meaning");
    assert!(wanted(&app), "still the one wanted");
    assert!(
        matches!(
            app.apply_recap(written(round)),
            RecapOutcome::Landed(RecapTrigger::Away, _)
        ),
        "and it is no use of the conversation (docs/sessions/resume.md)"
    );
    assert!(!wanted(&app), "it was just said");
    more_turns(&mut app, RECAP_TURNS_BETWEEN);
    assert!(wanted(&app), "until the work moved on");
}

#[test]
fn a_user_who_types_lets_go_of_a_recap_nobody_asked_for() {
    let mut app = worked();
    let round = app.away_recap_request().expect("wanted").round();
    app.drop_unasked_recap();
    assert!(!app.recap_stands());
    assert_eq!(app.apply_recap(written(round)), RecapOutcome::Stale);

    // Turning the row off too.
    let mut app = worked();
    app.away_recap_request().expect("wanted");
    app.settings_mut().auto_recap_secs = 0;
    assert!(!app.recap_stands());
}

#[test]
fn leaving_again_asks_again() {
    // The first absence's recap was let go when its user typed something, so
    // none is being written when they leave a second time.
    let mut app = worked();
    let first = app.away_recap_request().expect("wanted").round();
    app.drop_unasked_recap();
    let second = app.away_recap_request().expect("wanted again").round();
    assert_eq!(app.apply_recap(written(first)), RecapOutcome::Stale);
    assert!(matches!(
        app.apply_recap(written(second)),
        RecapOutcome::Landed(..)
    ));
}

#[test]
fn one_the_user_asked_for_is_theirs_whatever_they_type() {
    let mut app = worked();
    let round = asked(&mut app);
    assert_eq!(
        app.away_recap_request(),
        None,
        "one is already being written"
    );
    app.drop_unasked_recap();
    assert!(app.recapping());
    assert!(matches!(
        app.apply_recap(written(round)),
        RecapOutcome::Landed(..)
    ));
}

#[test]
fn a_user_back_early_can_ask_at_once() {
    // The one being written while they were away is let go, not in the way.
    let mut app = worked();
    let unasked = app.away_recap_request().expect("wanted").round();
    app.drop_unasked_recap();
    let round = asked(&mut app);
    assert_eq!(app.apply_recap(written(unasked)), RecapOutcome::Stale);
    assert!(matches!(
        app.apply_recap(written(round)),
        RecapOutcome::Landed(..)
    ));
}
