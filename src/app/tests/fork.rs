//! `/fork` — continue in a copy of the conversation (`docs/sessions/fork.md`).

use std::path::Path;

use super::*;

#[test]
fn the_palette_lists_fork_right_after_resume() {
    // The two commands that move to another conversation sit together.
    let names: Vec<&str> = COMMANDS.iter().map(|c| c.name.as_ref()).collect();
    let resume = names.iter().position(|n| *n == "resume").expect("/resume");
    assert_eq!(names[resume + 1], "fork");
    let fork = &COMMANDS[resume + 1];
    assert_eq!(fork.description, "Continue in a copy of this chat");
    assert_eq!(fork.effect, CommandEffect::Fork);
}

#[test]
fn slash_fork_forks_the_conversation_when_idle() {
    let mut app = App::new();
    app.record_user_message("hello");
    type_str(&mut app, "/fork");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::ForkConversation);
    assert!(app.input.is_empty());
    assert!(app.command_menu.is_none());
}

#[test]
fn slash_fork_mid_turn_is_rejected_with_a_toast() {
    // Codex disables /fork while a task runs: the copy would be cut in the
    // middle of a reply that is still streaming into the original.
    let mut app = App::new();
    app.record_user_message("hello");
    app.begin_stream();
    type_str(&mut app, "/fork");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(FORK_BUSY_NOTICE.to_string()),
    );
    assert!(app.turn_active(), "the running turn is untouched");
}

#[test]
fn slash_fork_with_nothing_said_is_rejected_with_a_toast() {
    // Codex: "A thread must contain at least one turn before it can be
    // forked." A copy of nothing is a new conversation, which is /clear.
    let mut app = App::new();
    type_str(&mut app, "/fork");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(FORK_EMPTY_NOTICE.to_string()),
    );
}

/// The pictures the message at `index` carries.
fn pictures(app: &App, index: usize) -> Vec<PathBuf> {
    let HistoryItem::Message(message) = &app.history[index] else {
        panic!("item {index} is a message: {:?}", app.history[index]);
    };
    message.images.clone()
}

#[test]
fn a_forks_pictures_are_pointed_at_files_of_its_own() {
    // Each conversation deletes the pictures its rewinds let go of
    // (docs/input/image-paste.md), so the copy names files of its own.
    let mut app = App::new();
    app.record_user_message_with_images(
        "look at [Image #1] and [Image #2]",
        vec![
            PathBuf::from("/paste/a/1.png"),
            PathBuf::from("/paste/a/2.png"),
        ],
    );
    app.record_user_message("no picture here");
    let before = app.history_generation();
    app.own_pictures(|path| Some(Path::new("/paste/b").join(path.file_name()?)));
    assert_eq!(
        pictures(&app, 0),
        vec![
            PathBuf::from("/paste/b/1.png"),
            PathBuf::from("/paste/b/2.png")
        ]
    );
    assert!(pictures(&app, 1).is_empty());
    assert_ne!(
        app.history_generation(),
        before,
        "history changed in place, so every cache keyed on it renders afresh"
    );
}

#[test]
fn a_picture_that_cannot_be_owned_keeps_its_path() {
    // A picture already gone has nothing to copy: the model is told it is
    // unavailable, as it would have been in the original.
    let mut app = App::new();
    app.record_user_message_with_images("[Image #1]", vec![PathBuf::from("/gone/1.png")]);
    let before = app.history_generation();
    app.own_pictures(|_| None);
    assert_eq!(pictures(&app, 0), vec![PathBuf::from("/gone/1.png")]);
    assert_eq!(app.history_generation(), before, "nothing moved");
}

#[test]
fn a_conversation_without_pictures_keeps_its_generation() {
    let mut app = App::new();
    app.record_user_message("hello");
    let before = app.history_generation();
    app.own_pictures(|path| unreachable!("no picture to own: {}", path.display()));
    assert_eq!(app.history_generation(), before);
}
