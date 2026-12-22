//! The main conversation's title on `App` — the request a message asks, the
//! answer it applies, its rounds and its epochs (`docs/screen/thread-title.md`).

use super::*;
use crate::thread_title::TitleAnswer;

fn named(round: u64, title: &str) -> TitleAnswer {
    TitleAnswer {
        round,
        title: Some(title.to_string()),
    }
}

/// A conversation asked about chess and titled by its answer.
fn chess() -> App {
    let mut app = App::new();
    app.record_user_message("who is the current world chess champ");
    let request = app.thread_title_request().expect("a message to name");
    assert!(app.apply_thread_title(named(request.round(), "Current world chess champion")));
    app
}

#[test]
fn a_new_conversation_has_no_title_and_asks_for_none() {
    let mut app = App::new();
    assert_eq!(app.thread_title(), None);
    assert_eq!(
        app.thread_title_request(),
        None,
        "nothing said, nothing to name"
    );
}

#[test]
fn the_first_message_asks_for_a_title_from_the_users_words() {
    let mut app = App::new();
    app.record_user_message("who is the current world chess champ");
    let request = app.thread_title_request().expect("a message to name");
    assert_eq!(request.messages(), ["who is the current world chess champ"]);
    assert_eq!(request.current(), None, "nothing named yet");
}

#[test]
fn only_the_users_own_messages_are_read() {
    // The replies, a `!` command and the notices are not what the user
    // asked; a conversation is named by its user's words.
    let mut app = App::new();
    exchange(
        &mut app,
        "fix the login redirect loop",
        "Looking at auth.rs",
    );
    app.record_message(Role::Shell, "cargo test");
    app.record_message(Role::System, "a notice");
    app.record_user_message("it still loops after the fix");
    let request = app.thread_title_request().unwrap();
    assert_eq!(
        request.messages(),
        [
            "fix the login redirect loop",
            "it still loops after the fix"
        ]
    );
}

#[test]
fn the_answer_is_the_title_the_rule_shows() {
    let app = chess();
    assert_eq!(app.thread_title(), Some("Current world chess champion"));
}

#[test]
fn the_next_message_asks_again_carrying_the_current_title() {
    let mut app = chess();
    app.record_user_message("and who was before him?");
    let request = app.thread_title_request().unwrap();
    assert_eq!(request.current(), Some("Current world chess champion"));
    assert_eq!(
        request.messages(),
        [
            "who is the current world chess champ",
            "and who was before him?"
        ]
    );
}

#[test]
fn only_the_newest_requests_answer_applies() {
    let mut app = App::new();
    app.record_user_message("fix the login redirect loop");
    let older = app.thread_title_request().unwrap();
    app.record_user_message("actually, write the release notes first");
    let newer = app.thread_title_request().unwrap();
    assert!(newer.round() > older.round());
    assert!(!app.apply_thread_title(named(older.round(), "Fix login redirect loop")));
    assert_eq!(
        app.thread_title(),
        None,
        "an older round's answer is dropped"
    );
    assert!(app.apply_thread_title(named(newer.round(), "Write release notes")));
    assert!(
        !app.apply_thread_title(named(older.round(), "Fix login redirect loop")),
        "however late it lands"
    );
    assert_eq!(app.thread_title(), Some("Write release notes"));
}

#[test]
fn an_answer_with_no_title_keeps_the_title() {
    let mut app = chess();
    app.record_user_message("and who was before him?");
    let request = app.thread_title_request().unwrap();
    let failed = TitleAnswer {
        round: request.round(),
        title: None,
    };
    assert!(!app.apply_thread_title(failed));
    assert_eq!(app.thread_title(), Some("Current world chess champion"));
}

#[test]
fn a_conversation_never_named_shows_no_title_after_a_failure() {
    let mut app = App::new();
    app.record_user_message("hi");
    let request = app.thread_title_request().unwrap();
    let failed = TitleAnswer {
        round: request.round(),
        title: None,
    };
    assert!(!app.apply_thread_title(failed));
    assert_eq!(app.thread_title(), None);
}

#[test]
fn a_recapitalized_answer_keeps_the_title_as_it_was() {
    // A model that re-cases or re-spaces the same title must not make the
    // chip flicker: the current one stays, and nothing is redrawn.
    let mut app = chess();
    app.record_user_message("and who was before him?");
    let request = app.thread_title_request().unwrap();
    assert!(!app.apply_thread_title(named(request.round(), "current World chess  champion")));
    assert_eq!(app.thread_title(), Some("Current world chess champion"));
}

#[test]
fn a_new_subject_renames_the_conversation() {
    let mut app = chess();
    app.record_user_message("now write me a haiku about rust");
    let request = app.thread_title_request().unwrap();
    assert!(app.apply_thread_title(named(request.round(), "Haiku about Rust")));
    assert_eq!(app.thread_title(), Some("Haiku about Rust"));
}

#[test]
fn clear_takes_the_title_and_the_answer_in_flight_with_it() {
    let mut app = chess();
    app.record_user_message("and who was before him?");
    let in_flight = app.thread_title_request().unwrap();
    app.clear_conversation();
    assert_eq!(
        app.thread_title(),
        None,
        "the title went with its conversation"
    );
    assert!(!app.apply_thread_title(named(in_flight.round(), "Chess champions")));
    assert_eq!(
        app.thread_title(),
        None,
        "an answer asked before /clear never names the new conversation"
    );
    app.record_user_message("write a haiku about rust");
    let fresh = app.thread_title_request().unwrap();
    assert_eq!(fresh.current(), None, "named from scratch");
    assert_eq!(fresh.messages(), ["write a haiku about rust"]);
}

#[test]
fn a_rewind_takes_the_title_with_it() {
    let mut app = chess();
    app.on_key(key(KeyCode::Esc)); // arm
    app.on_key(key(KeyCode::Esc)); // preview the newest message
    app.on_key(key(KeyCode::Enter)); // rewind: the message is back in the composer
    assert_eq!(app.input.text(), "who is the current world chess champ");
    assert_eq!(app.thread_title(), None);
}

#[test]
fn the_setting_off_asks_nothing_and_hides_the_title_until_it_is_back_on() {
    let mut app = chess();
    app.settings_mut().thread_title = false;
    assert_eq!(app.thread_title(), None, "hidden");
    app.record_user_message("and who was before him?");
    assert_eq!(app.thread_title_request(), None, "no request while off");
    app.settings_mut().thread_title = true;
    assert_eq!(
        app.thread_title(),
        Some("Current world chess champion"),
        "the same conversation keeps its name"
    );
}

#[test]
fn an_undone_first_message_takes_its_title_back() {
    // Esc before anything streamed puts the message back in the composer:
    // the conversation is as it was before it — untitled.
    let mut app = App::new();
    app.record_user_message("who is the current world chess champ");
    let request = app.thread_title_request().unwrap();
    app.begin_stream();
    assert!(app.apply_thread_title(named(request.round(), "Current world chess champion")));
    assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
    assert_eq!(app.thread_title(), None);
}

#[test]
fn an_undone_message_restores_the_title_before_it_and_drops_its_answer() {
    let mut app = App::new();
    exchange(&mut app, "who is the current world chess champ", "Gukesh.");
    let first = app.thread_title_request().unwrap();
    app.apply_thread_title(named(first.round(), "Current world chess champion"));
    app.record_user_message("now write me a haiku about rust");
    let renamed = app.thread_title_request().unwrap();
    app.begin_stream();
    assert!(app.apply_thread_title(named(renamed.round(), "Haiku about Rust")));
    assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
    assert_eq!(
        app.thread_title(),
        Some("Current world chess champion"),
        "the title the conversation had before the undone message"
    );

    // The same, with the answer still on its way when the undo lands.
    app.record_user_message("now write me a haiku about rust");
    let in_flight = app.thread_title_request().unwrap();
    app.begin_stream();
    assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
    assert!(!app.apply_thread_title(named(in_flight.round(), "Haiku about Rust")));
    assert_eq!(app.thread_title(), Some("Current world chess champion"));
}

#[test]
fn an_undo_keeps_a_title_its_message_was_never_asked_for() {
    // With the row off when the message was sent, no request followed it:
    // the title is the earlier message's, and the undo leaves it be.
    let mut app = App::new();
    exchange(&mut app, "who is the current world chess champ", "Gukesh.");
    let first = app.thread_title_request().unwrap();
    app.apply_thread_title(named(first.round(), "Current world chess champion"));
    app.settings_mut().thread_title = false;
    app.record_user_message("now write me a haiku about rust");
    assert_eq!(app.thread_title_request(), None);
    app.settings_mut().thread_title = true;
    app.begin_stream();
    assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
    assert_eq!(app.thread_title(), Some("Current world chess champion"));
}

#[test]
fn a_prompt_a_hook_refused_never_names_the_conversation() {
    // A `UserPromptSubmit` refusal erases the prompt from the conversation
    // (docs/extensions/hooks.md): whatever was asked after it is withdrawn.
    let mut app = App::new();
    app.record_user_message("the deploy key is in vault/prod");
    let request = app.thread_title_request().unwrap();
    app.begin_stream();
    assert!(app.block_prompt("no secrets"));
    assert!(!app.apply_thread_title(named(request.round(), "Production deploy key")));
    assert_eq!(app.thread_title(), None);
}

#[test]
fn a_message_that_asked_for_no_title_leaves_the_last_ones_request_out() {
    // A message can be taken back before it has asked: an MCP prompt's
    // command asks only once its text is there (docs/extensions/mcp-prompts.md).
    let mut app = App::new();
    exchange(&mut app, "who is the current world chess champ", "Gukesh.");
    let request = app.thread_title_request().unwrap();
    app.record_user_message("/notes:plan");
    app.begin_stream();
    assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
    assert!(
        app.thread_title_request_stands(),
        "the answer still applies"
    );
    assert!(app.apply_thread_title(named(request.round(), "World chess champion")));

    // One that did takes its request with it.
    app.record_user_message("now a haiku");
    app.thread_title_request().unwrap();
    app.begin_stream();
    assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
    assert!(!app.thread_title_request_stands());
}

// --- what the rollout keeps (docs/screen/thread-title.md *Saved with the conversation*) ---

#[test]
fn a_resumed_conversation_comes_back_under_the_title_its_file_records() {
    let mut app = chess();
    app.load_session(Vec::new());
    assert_eq!(
        app.thread_title(),
        None,
        "the old conversation's went with it"
    );
    app.restore_thread_title(Some("Haiku about Rust".into()));
    assert_eq!(app.thread_title(), Some("Haiku about Rust"));
    // Its next message asks with the name it has, so a follow-up keeps it.
    app.record_user_message("make it rhyme");
    let request = app.thread_title_request().unwrap();
    assert_eq!(request.current(), Some("Haiku about Rust"));
}

#[test]
fn an_answer_from_before_a_resume_never_names_the_resumed_conversation() {
    let mut app = App::new();
    app.record_user_message("who is the current world chess champ");
    let in_flight = app.thread_title_request().unwrap();
    app.load_session(Vec::new());
    app.restore_thread_title(Some("Haiku about Rust".into()));
    assert!(!app.apply_thread_title(named(in_flight.round(), "Current world chess champion")));
    assert_eq!(app.thread_title(), Some("Haiku about Rust"));
}

#[test]
fn a_file_with_no_title_resumes_untitled() {
    let mut app = chess();
    app.load_session(Vec::new());
    app.restore_thread_title(None);
    assert_eq!(app.thread_title(), None);
}

#[test]
fn a_restored_title_is_cleaned_like_an_answer() {
    // The app writes the file, but one edited by hand or cut short must not
    // put a control sequence on the rule.
    let mut app = App::new();
    app.load_session(Vec::new());
    app.restore_thread_title(Some("Fix\u{1b}[2J the\nbuild.".into()));
    assert_eq!(app.thread_title(), Some("Fix [2J the build"));
    app.restore_thread_title(Some(" \n ".into()));
    assert_eq!(app.thread_title(), None, "nothing left is no title");
}

#[test]
fn the_title_recorded_is_the_conversations_whatever_the_setting_says() {
    // A session that turns the row off still saves the name its
    // conversation has, so it resumes with it.
    let mut app = chess();
    app.settings_mut().thread_title = false;
    assert_eq!(app.thread_title(), None, "hidden");
    assert_eq!(
        app.recorded_thread_title(),
        Some("Current world chess champion")
    );
}

#[test]
fn the_title_recorded_follows_a_message_taken_back() {
    let mut app = App::new();
    exchange(&mut app, "who is the current world chess champ", "Gukesh.");
    let first = app.thread_title_request().unwrap();
    app.apply_thread_title(named(first.round(), "Current world chess champion"));
    app.record_user_message("now write me a haiku about rust");
    let renamed = app.thread_title_request().unwrap();
    app.begin_stream();
    app.apply_thread_title(named(renamed.round(), "Haiku about Rust"));
    assert_eq!(app.recorded_thread_title(), Some("Haiku about Rust"));
    assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
    assert_eq!(
        app.recorded_thread_title(),
        Some("Current world chess champion")
    );
}

#[test]
fn a_rewound_conversation_records_no_title() {
    let mut app = chess();
    app.on_key(key(KeyCode::Esc)); // arm
    app.on_key(key(KeyCode::Esc)); // preview the newest message
    app.on_key(key(KeyCode::Enter)); // rewind: a conversation of its own
    assert_eq!(app.recorded_thread_title(), None);
}
