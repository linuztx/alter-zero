//! The open-elsewhere notice: a conversation another alter-zero holds,
//! shown read-only with the notice in the composer's seat
//! (`docs/sessions/session-lock.md`, `docs/sessions/agent-center.md`).

use super::*;

/// An app showing the notice.
fn read_only_app() -> App {
    let mut app = App::new();
    app.show_open_elsewhere();
    app
}

// ===== the words =====

#[test]
fn the_notice_and_its_toasts_say_what_happened() {
    assert_eq!(
        OPEN_ELSEWHERE_TITLE,
        "This conversation is open in another app"
    );
    assert_eq!(STILL_OPEN_ELSEWHERE_NOTICE, "Still open in another app");
    assert_eq!(FORKED_NOTICE, "Forked into a new conversation");
}

// ===== opening and closing =====

#[test]
fn showing_it_abandons_the_bands_that_share_the_composer() {
    let mut app = App::new();
    app.shortcuts_open = true;
    app.show_open_elsewhere();
    assert!(app.open_elsewhere.is_some());
    assert!(!app.shortcuts_open);
    assert!(app.command_menu.is_none());
    assert!(app.file_search.is_none());
    assert!(app.skill_picker.is_none());
}

#[test]
fn loading_a_conversation_takes_the_notice_down() {
    // Every way out of the read-only view loads a conversation this process
    // now owns — a retry that took the lock, a fork, another pick — so the
    // load is what closes it, and the notice can never outlive the
    // conversation it was about. The read-only load shows it again after.
    let mut app = read_only_app();
    app.load_session(Vec::new());
    assert!(app.open_elsewhere.is_none());
}

// ===== the keys =====

#[test]
fn r_retries_and_f_forks_leaving_the_notice_to_the_boundary() {
    // Whether the retry took the conversation is the boundary's to find
    // out; until it loads one, the notice stays.
    let mut app = read_only_app();
    for (code, action) in [
        (KeyCode::Char('r'), Action::RetrySession),
        (KeyCode::Char('R'), Action::RetrySession),
        (KeyCode::Char('f'), Action::ForkSession),
        (KeyCode::Char('F'), Action::ForkSession),
    ] {
        assert_eq!(app.on_key(key(code)), action, "{code:?}");
        assert!(app.open_elsewhere.is_some(), "{code:?} closed the notice");
    }
}

#[test]
fn n_leaves_the_conversation_to_its_holder_and_starts_a_new_one_as_clear_does() {
    // The way out to a conversation of this process's own when the one on
    // screen is not coming free: `/clear`'s fresh slate, so the boundary
    // runs its Clear arm. Nothing is lost — the transcript is its holder's
    // — and a prompt held from the command line is the composer's again, to
    // send into the new conversation.
    for code in [KeyCode::Char('n'), KeyCode::Char('N')] {
        let mut app = read_only_app();
        app.history.push(HistoryItem::Message(Message {
            role: Role::User,
            text: "the other app's turn".to_string(),
            timestamp: String::new(),
            images: Vec::new(),
        }));
        app.hold_in_composer("fix the bug");
        assert_eq!(app.on_key(key(code)), Action::Clear, "{code:?}");
        assert!(app.open_elsewhere.is_none(), "{code:?} left the notice up");
        assert!(app.history.is_empty(), "{code:?} kept the transcript");
        assert_eq!(app.input.text(), "fix the bug", "{code:?} lost the draft");
    }
}

#[test]
fn esc_opens_the_resume_picker_over_the_notice() {
    // Codex's Esc opens its command center; here the conversations to go
    // to are the `/resume` picker's, and dismissing it comes back here.
    let mut app = read_only_app();
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::OpenResumePicker);
    assert!(app.open_elsewhere.is_some());
}

#[test]
fn q_and_ctrl_c_quit() {
    for event in [key(KeyCode::Char('q')), key(KeyCode::Char('Q')), ctrl('c')] {
        let mut app = read_only_app();
        assert_eq!(app.on_key(event), Action::Quit, "{event:?}");
    }
}

#[test]
fn ctrl_c_quits_over_a_held_draft_and_never_clears_it() {
    // The composer's Ctrl+C clears a draft before it quits; behind the
    // notice the draft is out of sight, so Ctrl+C quits at once.
    let mut app = read_only_app();
    app.hold_in_composer("fix the bug");
    assert_eq!(app.on_key(ctrl('c')), Action::Quit);
    assert_eq!(app.input.text(), "fix the bug");
}

#[test]
fn left_opens_the_center_over_a_notice_without_disturbing_a_held_draft() {
    let mut app = read_only_app();
    app.hold_in_composer("fix the bug");
    assert_eq!(app.on_key(alt(KeyCode::Left)), Action::None);
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::OpenAgentCenter);
    assert!(app.open_elsewhere.is_some());
    assert_eq!(app.input.text(), "fix the bug");
}

#[test]
fn the_notice_owns_every_other_key_and_nothing_reaches_the_draft() {
    let mut app = read_only_app();
    for code in [
        KeyCode::Char('x'),
        KeyCode::Char(' '),
        KeyCode::Char('/'),
        KeyCode::Char('?'),
        KeyCode::Char('!'),
        KeyCode::Char('@'),
        KeyCode::Enter,
        KeyCode::Tab,
        KeyCode::BackTab,
        KeyCode::Backspace,
        KeyCode::Up,
        KeyCode::Down,
        KeyCode::Right,
    ] {
        assert_eq!(app.on_key(key(code)), Action::None, "{code:?}");
        assert!(app.open_elsewhere.is_some(), "{code:?} closed the notice");
    }
    // A chord on a letter is not that letter.
    assert_eq!(app.on_key(ctrl('r')), Action::None, "Ctrl+R is not r");
    assert_eq!(app.on_key(ctrl('f')), Action::None, "Ctrl+F is not f");
    assert_eq!(app.on_key(ctrl('n')), Action::None, "Ctrl+N is not n");
    assert_eq!(app.on_key(alt(KeyCode::Char('q'))), Action::None);
    assert!(app.input.is_empty(), "nothing leaked into the composer");
    assert!(app.command_menu.is_none());
    assert!(!app.shortcuts_open);
}

#[test]
fn ctrl_o_and_ctrl_d_still_open_the_transcript_and_the_context() {
    // Reading is what the view is for — the modals' rule.
    let mut app = read_only_app();
    assert_eq!(app.on_key(ctrl('o')), Action::ToggleToolView);
    assert_eq!(app.view, View::ToolOutput);
    assert_eq!(app.on_key(ctrl('o')), Action::ToggleToolView);
    assert_eq!(app.view, View::Conversation);
    assert_eq!(app.on_key(ctrl('d')), Action::ToggleContextDebug);
    assert_eq!(app.view, View::ContextDebug);
    assert!(app.open_elsewhere.is_some());
}

#[test]
fn the_transcript_over_the_notice_is_a_look_and_its_esc_edits_nothing() {
    // Esc in the Ctrl+O transcript begins the edit-previous preview when
    // idle with a message to edit, and Enter rewinds to it. Over the notice
    // that would cut the holder's conversation on screen, recall its message
    // over the held draft, and queue the later messages' pictures — files
    // the holder's conversation still sends — for deletion. Esc closes the
    // look instead, back to the notice (docs/sessions/session-lock.md).
    let said = |role, text: &str, images: Vec<PathBuf>| {
        HistoryItem::Message(Message {
            role,
            text: text.to_string(),
            timestamp: String::new(),
            images,
        })
    };
    let mut app = App::new();
    app.load_session(vec![
        said(Role::User, "first", Vec::new()),
        said(Role::Assistant, "a", Vec::new()),
        said(Role::User, "[Image #1] second", vec!["/t/1.png".into()]),
        said(Role::Assistant, "b", Vec::new()),
    ]);
    app.show_open_elsewhere();
    app.hold_in_composer("fix the bug");

    assert_eq!(app.on_key(ctrl('o')), Action::ToggleToolView);
    let offers_an_edit = app.overlay_esc_backtracks();
    // The rewind's keys: Esc to the newest message, ← to an older one,
    // Enter to rewind to it.
    let actions: Vec<Action> = [KeyCode::Esc, KeyCode::Left, KeyCode::Enter]
        .into_iter()
        .map(|code| app.on_key(key(code)))
        .collect();

    assert_eq!(app.history.len(), 4, "the holder's conversation is whole");
    assert_eq!(app.input.text(), "fix the bug", "the held draft is kept");
    assert!(app.take_discarded_images().is_empty(), "no picture let go");
    assert!(!offers_an_edit, "the transcript's hint offers no edit");
    assert_eq!(
        actions,
        [
            Action::ToggleToolView,
            Action::OpenAgentCenter,
            Action::None
        ],
        "Esc closed the look, and the notice routed ← to the center"
    );
    assert_eq!(app.view, View::Conversation);
    assert!(app.open_elsewhere.is_some());
}

#[test]
fn the_startup_review_owns_the_keys_while_it_asks() {
    // Nothing may be decided around it (docs/config/config-review.md), and
    // a `--continue` boot can open both.
    use crate::trust::HookIdentity;
    let identity = HookIdentity {
        event: "Stop".to_string(),
        matcher: String::new(),
        command: "./x.sh".to_string(),
    };
    let item = ReviewItem {
        title: identity.label(),
        detail: vec!["./x.sh".to_string()],
        change: None,
        checked: true,
        key: ReviewKey::Hook {
            source: "/h/hooks.json".to_string(),
            identity,
        },
    };
    let mut app = read_only_app();
    app.open_config_review(vec![ReviewPage::new(
        ReviewKind::Hooks,
        vec![ReviewSection {
            scope: None,
            path: "~/x".to_string(),
            items: vec![item],
        }],
    )]);
    assert_ne!(app.on_key(key(KeyCode::Char('r'))), Action::RetrySession);
    assert!(app.config_review.is_some());
}

// ===== what waits while it is open =====

#[test]
fn a_held_prompt_waits_in_the_composer_for_its_return() {
    // A `--continue "…"` prompt is never sent into a conversation this
    // process doesn't own (codex's restore_user_message_to_composer).
    let mut app = read_only_app();
    app.hold_in_composer("now update the changelog");
    assert_eq!(app.input.text(), "now update the changelog");
    app.load_session(Vec::new());
    assert_eq!(
        app.input.text(),
        "now update the changelog",
        "there when the composer returns"
    );
}

#[test]
fn a_held_prompt_goes_after_a_draft_rather_than_over_it() {
    let mut app = read_only_app();
    app.input.set_text("a draft");
    app.hold_in_composer("the prompt");
    assert_eq!(app.input.text(), "a draft\nthe prompt");
}

#[test]
fn no_background_compaction_starts_on_a_conversation_shown_read_only() {
    // It is the other process's to compact, and a summary written here
    // would spend tokens on it.
    let mut app = App::new();
    exchange(&mut app, "hello", "hi");
    assert!(app.can_compact_idle());
    app.show_open_elsewhere();
    assert!(!app.can_compact_idle());
}

#[test]
fn an_open_notice_suppresses_the_ctrl_b_hint_clock_and_asks_no_animation() {
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Bash", "sleep 100", None);
    app.set_command_elapsed(Some(Duration::from_secs(5)));
    assert!(app.background_hint_elapsed().is_some());
    app.show_open_elsewhere();
    assert_eq!(app.background_hint_elapsed(), None);
    assert!(!read_only_app().wants_animation_frames(), "a still page");
}
