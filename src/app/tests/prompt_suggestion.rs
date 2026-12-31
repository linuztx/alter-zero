//! The prompt suggestion on `App` — when one is asked for, whose answer
//! lands, when the empty box shows it, and Tab
//! (`docs/input/prompt-suggestion.md`).

use super::*;
use crate::prompt_suggestion::{SuggestionAnswer, SuggestionRequest};

/// A conversation whose turn has just ended on a question.
fn asked_back() -> App {
    let mut app = App::new();
    exchange(&mut app, "fix CI", "Fixed. Shall I push it?");
    app
}

fn answer(round: u64, suggestion: Option<&str>) -> SuggestionAnswer {
    SuggestionAnswer {
        round,
        suggestion: suggestion.map(str::to_string),
        usage: None,
    }
}

/// Ask for the suggestion that is due and answer it with `text`.
fn suggest(app: &mut App, text: &str) {
    let request = app.prompt_suggestion_request().expect("one is due");
    assert!(app.apply_prompt_suggestion(answer(request.round(), Some(text))));
}

/// …of a conversation that ended on a question.
fn suggested() -> App {
    let mut app = asked_back();
    suggest(&mut app, "yes, push it");
    app
}

fn backspace(app: &mut App, times: usize) {
    for _ in 0..times {
        app.on_key(key(KeyCode::Backspace));
    }
}

// ===== when one is asked for =====

#[test]
fn a_finished_turn_is_followed_by_one_request() {
    let mut app = App::new();
    assert_eq!(app.prompt_suggestion_request(), None, "nothing said yet");
    exchange(&mut app, "fix CI", "Fixed. Shall I push it?");
    let request: SuggestionRequest = app.prompt_suggestion_request().expect("one is due");
    assert_eq!(request.exchanges().len(), 1);
    assert_eq!(request.exchanges()[0].answered, "Fixed. Shall I push it?");
    assert!(app.prompt_suggestion_stands(), "it is being written");
    assert_eq!(app.prompt_suggestion_request(), None, "asked once");
    // Whatever comes of it, the turn is not asked about again.
    assert!(!app.apply_prompt_suggestion(answer(request.round(), None)));
    assert!(!app.prompt_suggestion_stands());
    assert_eq!(app.prompt_suggestion_request(), None);
    // The next one has its own, under a round of its own.
    exchange(&mut app, "yes, push it", "Pushed.");
    let next = app.prompt_suggestion_request().expect("one is due");
    assert!(next.round() > request.round());
}

#[test]
fn a_request_knows_what_the_agent_asked_and_what_was_picked() {
    // Without it, "ask me a question" was followed by "you didn't ask me a
    // question", dim in the box of the user who had just answered one.
    let mut app = App::new();
    app.record_user_message("ask me a question");
    app.begin_stream();
    app.start_tool(crate::llm::tools::ASK_TOOL_DISPLAY, "Coffee?", None);
    let picked = [crate::ask::AskAnswer {
        question: "How do you take your coffee?".into(),
        labels: vec!["Black".into()],
        notes: None,
        preview: None,
    }];
    app.answer_tool(
        &crate::ask::answered_display(&picked),
        &crate::ask::answered_result(&picked),
    );
    app.push_chunk("Black it is.");
    app.finish_stream();
    app.end_turn(1);
    let request = app.prompt_suggestion_request().expect("one is due");
    let exchange = &request.exchanges()[0];
    assert_eq!(exchange.asked, "ask me a question");
    assert!(
        exchange
            .questions
            .ends_with("· How do you take your coffee? → Black"),
        "{exchange:?}"
    );
    assert_eq!(exchange.answered, "Black it is.");
}

#[test]
fn a_turn_that_broke_off_is_followed_by_none() {
    // What comes next is the user's to say: they stopped it, or something
    // failed they have yet to look at.
    let mut app = App::new();
    app.record_user_message("fix CI");
    app.begin_stream();
    app.push_chunk("Looking at");
    app.interrupt_turn(1);
    assert_eq!(app.prompt_suggestion_request(), None, "stopped");
    app.record_user_message("go on");
    app.begin_stream();
    app.fail_stream("HTTP 503");
    assert_eq!(app.prompt_suggestion_request(), None, "failed");
}

#[test]
fn nothing_is_asked_while_something_still_runs() {
    // A subagent's end starts a turn by itself, and what comes next is not
    // the user's to say until it has.
    let mut app = asked_back();
    app.start_agent_group(/*background=*/ true, &agent_specs(true));
    assert_eq!(app.prompt_suggestion_request(), None);
    for id in ["a1", "a2"] {
        app.apply_agent_event(id, &StreamEvent::StreamDone);
    }
    assert!(app.prompt_suggestion_request().is_some(), "it waited");
}

#[test]
fn a_draft_already_typed_puts_the_request_off() {
    // Whoever types while the agent works knows what comes next: nothing is
    // paid for until the box is empty after all.
    let working = |draft: &str| {
        let mut app = App::new();
        app.record_user_message("fix CI");
        app.begin_stream();
        app.push_chunk("Fixed. Shall I push it?");
        type_str(&mut app, draft);
        app.finish_stream();
        app.end_turn(1);
        app
    };
    let mut app = working("no");
    assert_eq!(app.prompt_suggestion_request(), None, "the box is taken");
    backspace(&mut app, 2);
    assert!(app.prompt_suggestion_request().is_some(), "it is empty");
    assert_eq!(app.prompt_suggestion_request(), None, "once is enough");

    // A `!` is typed too, though the box holds no text for it.
    let mut app = working("!");
    assert_eq!(app.prompt_suggestion_request(), None);
    backspace(&mut app, 1);
    assert!(app.prompt_suggestion_request().is_some());

    // Sent, it moves past the turn that was never asked about.
    let mut app = working("no");
    app.on_key(key(KeyCode::Enter));
    app.record_user_message("no");
    app.begin_stream();
    app.push_chunk("All right.");
    app.interrupt_turn(1);
    assert_eq!(app.prompt_suggestion_request(), None);
}

#[test]
fn a_notice_leaves_the_suggestion_where_it_is() {
    // The app's own words are no part of the conversation.
    let mut app = suggested();
    let text = app.prompt_suggestion().map(str::to_string);
    app.record_message(Role::System, "Model set to other");
    app.record_message(Role::Error, "Failed to paste image: none");
    assert_eq!(app.prompt_suggestion().map(str::to_string), text);
}

#[test]
fn a_command_of_the_users_own_moves_past_the_suggestion() {
    // They may have just done what it says.
    let mut app = suggested();
    app.begin_shell("git push");
    app.end_tool("done", true);
    app.finish_stream();
    assert!(app.end_turn(1).is_none());
    assert_eq!(app.prompt_suggestion(), None);
    assert_eq!(app.prompt_suggestion_request(), None);
}

#[test]
fn a_compaction_leaves_the_suggestion_be() {
    // The conversation stands where it did: only what the model is sent of
    // it changed.
    let mut app = suggested();
    app.begin_compact(false);
    assert_eq!(app.prompt_suggestion(), None, "not under a running turn");
    app.finish_compact(1);
    assert_eq!(app.prompt_suggestion(), Some("yes, push it"));

    // One not asked for yet waits for it.
    let mut app = asked_back();
    app.begin_compact(true);
    assert_eq!(app.prompt_suggestion_request(), None);
    app.finish_compact(1);
    let round = app.prompt_suggestion_request().expect("one is due").round();

    // One that arrives during it shows once it is over.
    app.begin_compact(true);
    assert!(app.prompt_suggestion_stands());
    assert!(!app.apply_prompt_suggestion(answer(round, Some("yes, push it"))));
    app.finish_compact(1);
    assert_eq!(app.prompt_suggestion(), Some("yes, push it"));
}

#[test]
fn a_request_carries_the_goal_and_how_it_stands() {
    // What the user set out to do, which the last exchanges of a long run no
    // longer say.
    let mut app = App::new();
    let mut goal = crate::goal::Goal::new("port every page".to_string());
    goal.status = crate::goal::GoalStatus::Paused;
    app.restore_goal(Some(goal), false);
    exchange(&mut app, "how far are we", "Nine of twelve are ported.");
    let prompt = app
        .prompt_suggestion_request()
        .expect("one is due")
        .prompt();
    assert!(
        prompt.contains("<goal status=\"paused\">\nport every page\n</goal>"),
        "{prompt}"
    );
}

#[test]
fn the_setting_off_asks_nothing_and_shows_nothing() {
    let mut app = suggested();
    app.settings_mut().prompt_suggestions = false;
    assert_eq!(app.prompt_suggestion(), None);
    app.settings_mut().prompt_suggestions = true;
    assert_eq!(app.prompt_suggestion(), Some("yes, push it"));

    let mut app = asked_back();
    app.settings_mut().prompt_suggestions = false;
    assert_eq!(app.prompt_suggestion_request(), None);

    // Switched off while one is being written, it is let go of.
    let mut app = asked_back();
    app.prompt_suggestion_request().expect("one is due");
    app.settings_mut().prompt_suggestions = false;
    assert!(!app.prompt_suggestion_stands());
}

// ===== whose answer lands =====

#[test]
fn an_answer_lands_only_in_the_conversation_it_was_asked_about() {
    // The next message overtakes it…
    let mut app = asked_back();
    let first = app.prompt_suggestion_request().unwrap().round();
    exchange(&mut app, "yes, push it", "Pushed.");
    assert!(!app.prompt_suggestion_stands());
    assert!(!app.apply_prompt_suggestion(answer(first, Some("yes, push it"))));
    assert_eq!(app.prompt_suggestion(), None);
    // …an older round's says nothing for a newer one's…
    let second = app.prompt_suggestion_request().unwrap().round();
    assert!(!app.apply_prompt_suggestion(answer(first, Some("yes, push it"))));
    assert!(app.prompt_suggestion_stands());
    // …and a `/clear` leaves nothing for it to follow.
    type_str(&mut app, "/clear");
    app.on_key(key(KeyCode::Enter));
    assert!(!app.prompt_suggestion_stands());
    assert!(!app.apply_prompt_suggestion(answer(second, Some("tag it"))));
    assert_eq!(app.prompt_suggestion(), None);
}

#[test]
fn a_rewind_takes_the_suggestion_with_what_it_followed() {
    let mut app = suggested();
    app.on_key(key(KeyCode::Esc)); // arm
    app.on_key(key(KeyCode::Esc)); // preview the newest message
    app.on_key(key(KeyCode::Enter)); // rewind: the message is back in the box
    assert_eq!(app.input.text(), "fix CI");
    app.input.clear();
    assert_eq!(app.prompt_suggestion(), None);
}

// ===== when the box shows it =====

#[test]
fn typing_hides_the_suggestion_and_an_empty_box_shows_it_again() {
    let mut app = suggested();
    assert_eq!(app.prompt_suggestion(), Some("yes, push it"));
    assert!(app.input.is_empty(), "shown, not typed");
    type_str(&mut app, "no");
    assert_eq!(app.prompt_suggestion(), None);
    assert_eq!(app.input.text(), "no", "the user's words alone");
    backspace(&mut app, 1);
    assert_eq!(app.prompt_suggestion(), None, "there is a letter left");
    backspace(&mut app, 1);
    assert_eq!(app.prompt_suggestion(), Some("yes, push it"));
}

#[test]
fn the_box_holds_the_suggestion_until_there_is_a_draft() {
    // What the renderers size, wrap and seat the caret by: the suggestion with
    // the caret where typing starts, else the draft.
    let mut app = suggested();
    let text = app.prompt_suggestion().expect("one shows").to_string();
    assert_eq!(app.composer().text(), text);
    assert_eq!(app.composer().cursor(), 0);
    assert_eq!(app.input.text(), "", "nothing was typed");
    app.on_key(key(KeyCode::Char('n')));
    assert_eq!(app.composer().text(), "n");
    assert_eq!(app.composer().cursor(), 1);
}

#[test]
fn an_answer_that_lands_on_a_draft_waits_for_the_box_to_empty() {
    let mut app = asked_back();
    let round = app.prompt_suggestion_request().unwrap().round();
    type_str(&mut app, "n");
    assert!(app.prompt_suggestion_stands(), "typing lets go of nothing");
    assert!(
        !app.apply_prompt_suggestion(answer(round, Some("yes, push it"))),
        "nothing on screen changed"
    );
    assert_eq!(app.prompt_suggestion(), None);
    backspace(&mut app, 1);
    assert_eq!(app.prompt_suggestion(), Some("yes, push it"));
}

#[test]
fn a_box_that_is_not_the_conversations_shows_none() {
    // An agent's session, the user's shell and a history search each use the
    // box for something else.
    let mut app = suggested();
    app.open_agent_view("a1");
    assert_eq!(app.prompt_suggestion(), None);
    app.close_agent_view();
    type_str(&mut app, "!");
    assert!(app.shell_mode && app.input.is_empty());
    assert_eq!(app.prompt_suggestion(), None);
    backspace(&mut app, 1);
    assert_eq!(app.prompt_suggestion(), Some("yes, push it"));
    app.on_key(ctrl('r'));
    assert!(app.history_search.is_some());
    assert_eq!(app.prompt_suggestion(), None);
    app.on_key(key(KeyCode::Esc));
    assert_eq!(app.prompt_suggestion(), Some("yes, push it"));
}

// ===== Tab =====

#[test]
fn tab_puts_the_suggestion_in_the_box_as_the_users_own_words() {
    let mut app = suggested();
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert_eq!(app.input.text(), "yes, push it");
    assert_eq!(app.input.cursor(), "yes, push it".len(), "ready to go on");
    assert_eq!(app.prompt_suggestion(), None, "it is a draft now");
    type_str(&mut app, " to main");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Submit("yes, push it to main".to_string())
    );
}

#[test]
fn a_suggestion_taken_and_deleted_is_offered_again() {
    let mut app = suggested();
    app.on_key(key(KeyCode::Tab));
    backspace(&mut app, "yes, push it".len());
    assert_eq!(app.prompt_suggestion(), Some("yes, push it"));
}

#[test]
fn tab_opens_no_picker_over_a_path_in_the_suggestion() {
    let mut app = asked_back();
    suggest(&mut app, "now do @src/main.rs");
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert_eq!(app.input.text(), "now do @src/main.rs");
    assert!(app.file_search.is_none());
}

#[test]
fn enter_on_an_empty_box_sends_nothing() {
    // Only Tab takes a suggestion: a stray Enter must not speak for the user.
    let mut app = suggested();
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert!(app.input.is_empty());
    assert_eq!(app.prompt_suggestion(), Some("yes, push it"));
}

#[test]
fn no_other_key_takes_the_suggestion() {
    let mut app = suggested();
    let text = app.prompt_suggestion().map(str::to_string);
    for code in [
        KeyCode::Right,
        KeyCode::End,
        KeyCode::Home,
        KeyCode::BackTab,
    ] {
        app.on_key(key(code));
        assert_eq!(app.input.text(), "", "{code:?}");
        assert_eq!(
            app.prompt_suggestion().map(str::to_string),
            text,
            "{code:?}"
        );
    }
}

#[test]
fn tab_with_no_suggestion_does_what_it_did() {
    let mut app = asked_back();
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert!(app.input.is_empty());
    // Over a draft it is not the suggestion's key.
    let mut app = suggested();
    type_str(&mut app, "no");
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert_eq!(app.input.text(), "no");
}

// ===== what takes it away =====

#[test]
fn the_next_message_replaces_the_suggestion_and_an_undo_brings_it_back() {
    let mut app = suggested();
    app.record_user_message("no, wait");
    app.begin_stream();
    assert_eq!(app.prompt_suggestion(), None);
    // Esc before anything streamed: the conversation is as it was.
    assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
    assert_eq!(app.input.text(), "no, wait");
    assert_eq!(app.prompt_suggestion(), None);
    app.input.clear();
    assert_eq!(app.prompt_suggestion(), Some("yes, push it"));
}

#[test]
fn an_undo_asks_again_for_a_suggestion_its_message_overtook() {
    let mut app = asked_back();
    let first = app.prompt_suggestion_request().unwrap().round();
    app.record_user_message("no, wait");
    app.begin_stream();
    assert!(!app.prompt_suggestion_stands(), "its request was let go of");
    assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
    assert!(!app.apply_prompt_suggestion(answer(first, Some("late"))));
    // The message is back in the box, to be edited and sent again as likely
    // as not.
    assert_eq!(app.input.text(), "no, wait");
    assert_eq!(app.prompt_suggestion_request(), None);
    app.input.clear();
    let again = app.prompt_suggestion_request().expect("it is due again");
    assert!(again.round() > first);

    // So is one that a draft had put off, once that draft is taken back.
    let mut app = asked_back();
    type_str(&mut app, "no");
    assert_eq!(app.prompt_suggestion_request(), None);
    app.on_key(key(KeyCode::Enter));
    app.record_user_message("no");
    app.begin_stream();
    assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
    app.input.clear();
    assert!(app.prompt_suggestion_request().is_some());
}

#[test]
fn a_turn_kept_after_an_interrupt_leaves_no_older_suggestion_behind() {
    // The reply had begun, so the conversation moved on and stays moved on.
    let mut app = suggested();
    app.record_user_message("no, wait");
    app.begin_stream();
    app.push_chunk("All right");
    app.interrupt_turn(1);
    assert_eq!(app.prompt_suggestion(), None);
    assert_eq!(app.prompt_suggestion_request(), None);
}
