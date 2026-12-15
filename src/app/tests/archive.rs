//! `/archive`: put the conversation away and start a new one, asked first
//! (`docs/sessions/archive.md`).

use super::*;

/// An app with a conversation and the `/archive` confirmation open.
fn archive_app() -> App {
    let mut app = App::new();
    exchange(&mut app, "explain the parser", "It is a Pratt parser.");
    type_chars(&mut app, "/archive");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::OpenArchiveConfirm);
    app
}

/// The highlighted row's index.
fn selected(app: &App) -> usize {
    app.archive_confirm
        .as_ref()
        .expect("the page is open")
        .selected
}

// ===== the /archive command =====

#[test]
fn the_palette_lists_archive_right_before_resume() {
    // The command that puts a conversation away lists beside the one that
    // brings it back.
    let resume = COMMANDS
        .iter()
        .position(|c| c.name == "resume")
        .expect("/resume is registered");
    let cmd = &COMMANDS[resume - 1];
    assert_eq!(cmd.name, "archive");
    assert_eq!(
        cmd.description,
        "Archive the conversation and start a new one"
    );
    assert_eq!(cmd.effect, CommandEffect::Archive);
}

#[test]
fn slash_a_still_reaches_archive_before_agents() {
    // Keep the established /a shortcut when /agents joins the palette.
    let commands = App::new().commands();
    let matches = matching_commands(&commands, "a");
    let names: Vec<&str> = matches.iter().map(|c| c.name.as_ref()).collect();
    assert_eq!(names, ["archive", "agents"]);
    let mut app = App::new();
    exchange(&mut app, "explain the parser", "It is a Pratt parser.");
    type_chars(&mut app, "/a");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::OpenArchiveConfirm);
}

#[test]
fn slash_archive_with_nothing_said_is_rejected_with_a_toast() {
    // A conversation with no input of the user's never lists in /resume, so
    // it could not be found in the archive either: /fork's rule.
    let mut app = App::new();
    app.record_system_message("a notice is not the user's input");
    type_chars(&mut app, "/archive");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(ARCHIVE_EMPTY_NOTICE.to_string()),
    );
    assert!(app.archive_confirm.is_none(), "no page over nothing");
    assert!(app.input.is_empty(), "the /archive token was consumed");
    assert_eq!(ARCHIVE_EMPTY_NOTICE, "Nothing to archive");
}

#[test]
fn slash_archive_opens_the_confirmation_on_no() {
    let mut app = App::new();
    exchange(&mut app, "explain the parser", "It is a Pratt parser.");
    let history = app.history.len();
    let generation = app.history_generation();
    type_chars(&mut app, "/archive");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::OpenArchiveConfirm);
    assert!(app.archive_confirm.is_some(), "the pure open happened");
    assert_eq!(selected(&app), 0, "opens on the first row");
    assert_eq!(
        app.highlighted_archive_choice(),
        Some(ArchiveChoice::Keep),
        "the first row keeps the conversation"
    );
    assert!(app.input.is_empty(), "the /archive token was consumed");
    assert!(app.command_menu.is_none(), "the palette closed");
    // Asking changes nothing: the conversation goes only on a Yes, once the
    // loop has moved its file.
    assert_eq!(app.history.len(), history);
    assert_eq!(app.history_generation(), generation);
}

#[test]
fn slash_archive_works_mid_turn() {
    // Like /clear it may stop a running turn — the page says so — so it
    // opens mid-turn, and the turn streams on while the question is up.
    let mut app = App::new();
    app.record_user_message("explain the parser");
    app.begin_stream();
    app.push_chunk("streaming…");
    type_chars(&mut app, "/archive");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::OpenArchiveConfirm);
    assert!(app.archive_confirm.is_some());
    assert!(app.is_streaming(), "the turn was not touched");
}

#[test]
fn opening_abandons_the_bands_that_share_the_composer() {
    let mut app = App::new();
    app.record_user_message("hello");
    app.shortcuts_open = true;
    app.open_archive_confirm();
    assert!(!app.shortcuts_open);
    assert!(app.command_menu.is_none());
    assert!(app.file_search.is_none());
    assert!(app.archive_confirm.is_some());
}

#[test]
fn the_answers_are_no_then_yes() {
    assert_eq!(
        ArchiveChoice::ALL,
        [ArchiveChoice::Keep, ArchiveChoice::Archive]
    );
    assert_eq!(ArchiveChoice::Keep.label(), "No, don't archive");
    assert_eq!(ArchiveChoice::Archive.label(), "Yes, archive");
}

// ===== the key grammar (the /export page's: navigation, no text entry) =====

#[test]
fn up_and_down_wrap_at_the_ends() {
    let mut app = archive_app();
    assert_eq!(app.on_key(key(KeyCode::Down)), Action::None);
    assert_eq!(selected(&app), 1, "↓ reaches Yes");
    assert_eq!(
        app.highlighted_archive_choice(),
        Some(ArchiveChoice::Archive)
    );
    app.on_key(key(KeyCode::Down));
    assert_eq!(selected(&app), 0, "↓ past the last wraps to the first");
    app.on_key(key(KeyCode::Up));
    assert_eq!(selected(&app), 1, "↑ from the first wraps to the last");
}

#[test]
fn home_and_end_jump() {
    let mut app = archive_app();
    app.on_key(key(KeyCode::End));
    assert_eq!(selected(&app), 1);
    app.on_key(key(KeyCode::Home));
    assert_eq!(selected(&app), 0);
}

#[test]
fn enter_on_no_closes_the_page_and_keeps_the_conversation() {
    let mut app = archive_app();
    let history = app.history.len();
    let generation = app.history_generation();
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::CloseArchiveConfirm);
    assert!(app.archive_confirm.is_none(), "the answer closes the page");
    assert_eq!(app.history.len(), history);
    assert_eq!(app.history_generation(), generation);
}

#[test]
fn enter_on_yes_hands_the_loop_the_archive_and_changes_nothing_yet() {
    // The conversation is wiped only once the loop has moved its file: a
    // move that fails keeps it on screen.
    let mut app = archive_app();
    let history = app.history.len();
    let generation = app.history_generation();
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::ArchiveConversation);
    assert!(app.archive_confirm.is_none(), "the answer closes the page");
    assert_eq!(app.history.len(), history);
    assert_eq!(app.history_generation(), generation);
}

#[test]
fn a_digit_jumps_to_its_answer_and_picks_it() {
    let mut app = archive_app();
    assert_eq!(
        app.on_key(key(KeyCode::Char('2'))),
        Action::ArchiveConversation
    );
    assert!(app.archive_confirm.is_none());

    let mut app = archive_app();
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Char('1'))),
        Action::CloseArchiveConfirm
    );
    assert!(app.archive_confirm.is_none());

    // A digit past the rows names nothing and is ignored.
    let mut app = archive_app();
    assert_eq!(app.on_key(key(KeyCode::Char('3'))), Action::None);
    assert_eq!(app.on_key(key(KeyCode::Char('9'))), Action::None);
    assert!(
        app.archive_confirm.is_some(),
        "an ignored digit keeps the page"
    );
    assert_eq!(selected(&app), 0);
}

#[test]
fn esc_and_ctrl_c_close_the_page_as_no_does() {
    let mut app = archive_app();
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CloseArchiveConfirm);
    assert!(app.archive_confirm.is_none());

    let mut app = archive_app();
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.on_key(ctrl('c')), Action::CloseArchiveConfirm);
    assert!(
        app.archive_confirm.is_none(),
        "Ctrl+C closes the page, never the app"
    );
}

#[test]
fn the_page_owns_every_other_key() {
    // No text entry: a printable key never reaches the composer draft
    // underneath — `y` and `n` included, which are not answers here — and
    // the global Ctrl+O never opens the overlay over it.
    let mut app = archive_app();
    for code in [
        KeyCode::Char('y'),
        KeyCode::Char('n'),
        KeyCode::Char(' '),
        KeyCode::Backspace,
        KeyCode::Tab,
        KeyCode::Left,
        KeyCode::Right,
    ] {
        assert_eq!(app.on_key(key(code)), Action::None, "{code:?}");
        assert!(app.archive_confirm.is_some(), "{code:?} closed the page");
    }
    assert_eq!(app.on_key(ctrl('o')), Action::None);
    assert_eq!(app.view, View::Conversation);
    assert!(app.input.is_empty(), "nothing reached the composer");
}

#[test]
fn the_page_blanks_the_ctrl_b_hint_it_would_swallow() {
    // Asked mid-turn, the page owns every key, so the running cell above it
    // must not advertise a Ctrl+B it would swallow (docs/tools/background.md).
    let mut app = App::new();
    app.record_user_message("explain the parser");
    app.begin_stream();
    app.start_tool("Bash", "sleep 100", None);
    app.set_command_elapsed(Some(std::time::Duration::from_secs(5)));
    assert!(app.background_hint_elapsed().is_some());
    app.open_archive_confirm();
    assert_eq!(app.background_hint_elapsed(), None);
    app.close_archive_confirm();
    assert!(app.background_hint_elapsed().is_some());
}

// ===== the archive, once the loop has moved the file =====

#[test]
fn conversation_archived_wipes_the_conversation_as_clear_does() {
    let mut app = App::new();
    exchange(&mut app, "explain the parser", "It is a Pratt parser.");
    app.record_user_message("and the lexer?");
    app.begin_stream();
    app.push_chunk("The lexer…");
    let generation = app.history_generation();
    app.conversation_archived();
    assert!(app.history.is_empty(), "the conversation went");
    assert!(app.history_generation() > generation, "the caches rekey");
    assert!(!app.turn_active(), "the running turn went with it");
    assert!(!app.is_streaming());
}
