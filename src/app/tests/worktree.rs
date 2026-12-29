//! The `/worktree` page (`docs/sessions/worktree.md`): its gates, its
//! screens and keys, what it asks of the loop, and the answers it takes — an
//! answer from an older round dropped, never applied.

use std::path::{Path, PathBuf};

use super::*;
use crate::worktree::Worktree;

const MAIN: &str = "/home/me/dev/app";
const LINKED: &str = "/home/me/.alter-zero/worktrees/1a2b/app";
const RELEASE: &str = "/home/me/dev/app-release";
const HEAD: &str = "3f2c1d9e8b7a6f5e4d3c2b1a0f9e8d7c6b5a4f3e";
const ROLLOUT: &str = "/home/me/.alter-zero/sessions/2026/12/01/rollout-a.jsonl";

fn checkout(path: &str) -> WorktreeCheckout {
    WorktreeCheckout {
        worktree: Worktree {
            path: PathBuf::from(path),
            head: Some(HEAD.into()),
            ..Worktree::default()
        },
        display: path.replace("/home/me", "~"),
        changed: Some(0),
        unreachable: 0,
        conversation: None,
    }
}

/// The repository the tests read: the session in `src/` of the main
/// checkout (on `main`, two paths changed), a detached worktree with a
/// conversation recorded in it, and a locked checkout of a release branch.
fn repo() -> WorktreeRepo {
    let mut main = checkout(MAIN);
    main.worktree.main = true;
    main.worktree.branch = Some("main".into());
    main.changed = Some(2);
    let mut linked = checkout(LINKED);
    linked.worktree.detached = true;
    linked.conversation = Some(WorktreeConversation {
        path: PathBuf::from(ROLLOUT),
        cwd: PathBuf::from(LINKED).join("lib"),
        name: "Fix the login form".into(),
        age: "2h ago".into(),
    });
    let mut release = checkout(RELEASE);
    release.worktree.branch = Some("release/2.0".into());
    release.worktree.locked = Some(String::new());
    WorktreeRepo {
        current: PathBuf::from(MAIN),
        prefix: "src".into(),
        head: HEAD.into(),
        changed: 2,
        name: "app".into(),
        checkouts: vec![main, linked, release],
    }
}

/// `/worktree` run from the composer of an app with a conversation: the
/// page open on `Reading the repository…`, and the round it asked under.
fn opened() -> (App, u64) {
    let mut app = App::new();
    exchange(&mut app, "fix the login form", "Done.");
    type_chars(&mut app, "/worktree");
    let Action::ReadWorktrees { round } = app.on_key(key(KeyCode::Enter)) else {
        panic!("the page asks the loop to read the repository");
    };
    (app, round)
}

/// …and the repository read: the menu open on it.
fn menu_app() -> App {
    let (mut app, round) = opened();
    assert_eq!(app.worktree_read(round, Ok(repo())), Action::None);
    app
}

/// …and **Browse worktrees** picked.
fn browse_app() -> App {
    let mut app = menu_app();
    assert_eq!(app.on_key(key(KeyCode::Char('3'))), Action::None);
    app
}

/// …and checkout `row`'s actions open.
fn actions_app(row: usize) -> App {
    let mut app = browse_app();
    app.on_key(key(KeyCode::Home));
    for _ in 0..row {
        app.on_key(key(KeyCode::Down));
    }
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert!(
        matches!(screen(&app), WorktreeScreen::Actions { row: open, .. } if open == row),
        "{:?}",
        screen(&app)
    );
    app
}

fn screen(app: &App) -> WorktreeScreen {
    app.worktree_page.as_ref().expect("the page is open").screen
}

fn page(app: &App) -> &WorktreePage {
    app.worktree_page.as_ref().expect("the page is open")
}

/// The actions listed for checkout `row`, with what stops each.
fn actions(app: &App, row: usize) -> Vec<(WorktreeAction, Option<&'static str>)> {
    app.worktree_action_rows(row)
        .into_iter()
        .map(|row| (row.item, row.disabled))
        .collect()
}

/// Press the digit of `action` on the actions screen of checkout `row`.
fn pick(app: &mut App, row: usize, action: WorktreeAction) -> Action {
    let index = app
        .worktree_action_rows(row)
        .iter()
        .position(|listed| listed.item == action)
        .expect("the action is listed");
    let digit = char::from_digit(u32::try_from(index).unwrap() + 1, 10).unwrap();
    app.on_key(key(KeyCode::Char(digit)))
}

// ===== the /worktree command and its gates =====

#[test]
fn the_palette_lists_worktree_right_after_fork() {
    let fork = COMMANDS
        .iter()
        .position(|c| c.name == "fork")
        .expect("/fork is registered");
    let cmd = &COMMANDS[fork + 1];
    assert_eq!(cmd.name, "worktree");
    assert_eq!(
        cmd.description,
        "Work in a separate git worktree of this repository"
    );
    assert_eq!(cmd.effect, CommandEffect::Worktree);
}

#[test]
fn slash_worktree_opens_the_page_reading_the_repository() {
    let (app, _) = opened();
    assert_eq!(screen(&app), WorktreeScreen::Reading);
    assert!(page(&app).repo.is_none());
    assert!(app.input.is_empty(), "the /worktree token was consumed");
    assert!(app.command_menu.is_none(), "the palette closed");
}

#[test]
fn only_a_repository_slow_to_answer_is_waited_for_on_the_page() {
    let ms = std::time::Duration::from_millis;
    let (mut app, round) = opened();
    assert!(!app.worktree_page_shown(), "it would only flash");
    assert_eq!(app.worktree_page_in(), Some(WORKTREE_HEAD_START));
    app.set_worktree_elapsed(WORKTREE_HEAD_START - ms(1));
    assert!(!app.worktree_page_shown());
    assert_eq!(app.worktree_page_in(), Some(ms(1)));
    app.set_worktree_elapsed(WORKTREE_HEAD_START);
    assert!(app.worktree_page_shown());
    assert_eq!(app.worktree_page_in(), None, "it is there");

    app.on_key(key(KeyCode::Esc));
    app.set_worktree_elapsed(WORKTREE_HEAD_START);
    assert!(!app.worktree_page_shown(), "closed, there is no page");
    assert_eq!(app.worktree_read(round, Ok(repo())), Action::None);
    assert_eq!(app.worktree_page_in(), None);
}

#[test]
fn the_menu_is_shown_the_moment_the_repository_is_read() {
    let app = menu_app();
    assert!(app.worktree_page_shown());
    assert_eq!(app.worktree_page_in(), None);
}

#[test]
fn slash_worktree_mid_turn_is_a_toast() {
    let mut app = App::new();
    app.record_user_message("fix the login form");
    app.begin_stream();
    type_chars(&mut app, "/worktree");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(WORKTREE_BUSY_NOTICE.to_string())
    );
    assert!(app.worktree_page.is_none());
    assert!(app.turn_active(), "the running turn is untouched");
}

#[test]
fn slash_worktree_with_a_background_shell_running_is_a_toast() {
    let mut app = app_with_shells(&["npm run dev"]);
    type_chars(&mut app, "/worktree");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(WORKTREE_BACKGROUND_NOTICE.to_string())
    );
    assert!(app.worktree_page.is_none());
    // The shell gone, the page opens.
    app.bg_exited("bash_1", Some(0), false);
    type_chars(&mut app, "/worktree");
    assert!(matches!(
        app.on_key(key(KeyCode::Enter)),
        Action::ReadWorktrees { .. }
    ));
}

#[test]
fn slash_worktree_with_a_servers_task_running_is_a_toast() {
    // The switch builds the session anew, its MCP servers with it, and the
    // task's result has nobody to come to (docs/extensions/mcp-tasks.md).
    let mut app = App::new();
    app.mcp_task_started("m1", "docs - render", None);
    type_chars(&mut app, "/worktree");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(WORKTREE_TASKS_NOTICE.to_string())
    );
    assert!(app.worktree_page.is_none());
}

#[test]
fn slash_worktree_waits_for_background_agents_to_finish() {
    let mut app = App::new();
    app.record_user_message("check the weather");
    app.begin_stream();
    app.start_agent_group(true, &agent_specs(true));
    let launched = |id: &str| AgentCallDone {
        id: id.into(),
        output: format!("launched {id}"),
        ok: true,
    };
    app.finish_agent_group(true, &[launched("a1"), launched("a2")]);
    app.finish_stream();
    app.end_turn(3);
    assert!(!app.turn_active());
    type_chars(&mut app, "/worktree");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(WORKTREE_BACKGROUND_NOTICE.to_string())
    );
    // Both agents done, nothing runs in this checkout any more.
    for id in ["a1", "a2"] {
        app.apply_agent_event(id, &StreamEvent::StreamDone);
    }
    type_chars(&mut app, "/worktree");
    assert!(matches!(
        app.on_key(key(KeyCode::Enter)),
        Action::ReadWorktrees { .. }
    ));
}

// ===== reading the repository =====

#[test]
fn the_repository_read_opens_the_menu() {
    let app = menu_app();
    assert_eq!(screen(&app), WorktreeScreen::Menu { selected: 0 });
    assert_eq!(page(&app).repo, Some(repo()));
    assert!(
        app.worktree_menu_rows()
            .iter()
            .all(|row| row.disabled.is_none()),
        "a conversation to carry, so every choice is open"
    );
}

#[test]
fn a_failed_read_closes_the_page_with_its_reason() {
    let (mut app, round) = opened();
    assert_eq!(
        app.worktree_read(round, Err("Not inside a git repository".into())),
        Action::Toast("Not inside a git repository".into())
    );
    assert!(app.worktree_page.is_none(), "the composer is back");
}

#[test]
fn a_read_for_an_older_round_is_dropped() {
    let (mut app, first) = opened();
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CloseWorktreePage);
    type_chars(&mut app, "/worktree");
    let Action::ReadWorktrees { round: second } = app.on_key(key(KeyCode::Enter)) else {
        panic!("reopened");
    };
    assert_ne!(first, second);
    assert_eq!(app.worktree_read(first, Ok(repo())), Action::None);
    assert_eq!(
        screen(&app),
        WorktreeScreen::Reading,
        "the old read is dropped"
    );
    app.worktree_read(second, Ok(repo()));
    assert_eq!(screen(&app), WorktreeScreen::Menu { selected: 0 });
}

#[test]
fn a_read_after_the_page_closed_is_dropped() {
    let (mut app, round) = opened();
    app.on_key(ctrl('c'));
    assert_eq!(app.worktree_read(round, Ok(repo())), Action::None);
    assert_eq!(
        app.worktree_read(round, Err("Not inside a git repository".into())),
        Action::None,
        "no toast for a page nobody is looking at"
    );
    assert!(app.worktree_page.is_none());
}

// ===== the menu =====

#[test]
fn menu_keys_move_and_wrap() {
    let mut app = menu_app();
    app.on_key(key(KeyCode::Up));
    assert_eq!(screen(&app), WorktreeScreen::Menu { selected: 2 });
    app.on_key(key(KeyCode::Down));
    assert_eq!(screen(&app), WorktreeScreen::Menu { selected: 0 });
    app.on_key(key(KeyCode::End));
    assert_eq!(screen(&app), WorktreeScreen::Menu { selected: 2 });
    app.on_key(key(KeyCode::Home));
    assert_eq!(screen(&app), WorktreeScreen::Menu { selected: 0 });
}

#[test]
fn continue_makes_a_worktree_at_head_to_carry_the_conversation() {
    let mut app = menu_app();
    let before = page(&app).round;
    let Action::CreateWorktree { round, source } = app.on_key(key(KeyCode::Enter)) else {
        panic!("Enter on Continue makes a worktree");
    };
    assert!(round > before, "a new request, a new round");
    assert_eq!(page(&app).round, round);
    assert_eq!(
        source,
        WorktreeSource {
            repo: PathBuf::from(MAIN),
            head: HEAD.into(),
            prefix: "src".into(),
            name: "app".into(),
        }
    );
    assert_eq!(screen(&app), WorktreeScreen::Creating { carry: true });
}

#[test]
fn a_new_conversation_makes_a_worktree_too() {
    let mut app = menu_app();
    assert!(matches!(
        app.on_key(key(KeyCode::Char('2'))),
        Action::CreateWorktree { .. }
    ));
    assert_eq!(screen(&app), WorktreeScreen::Creating { carry: false });
}

#[test]
fn continue_is_dimmed_before_anything_was_said() {
    let mut app = App::new();
    type_chars(&mut app, "/worktree");
    let Action::ReadWorktrees { round } = app.on_key(key(KeyCode::Enter)) else {
        panic!("the page opens on an empty conversation too");
    };
    app.worktree_read(round, Ok(repo()));
    let rows = app.worktree_menu_rows();
    assert_eq!(rows[0].item, WorktreeChoice::Continue);
    assert_eq!(rows[0].disabled, Some("nothing to continue yet"));
    assert_eq!(rows[1].disabled, None);
    assert_eq!(
        screen(&app),
        WorktreeScreen::Menu { selected: 1 },
        "the highlight opens on the first choice that can be made"
    );
    // Neither its digit nor Enter on it does anything.
    assert_eq!(app.on_key(key(KeyCode::Char('1'))), Action::None);
    app.on_key(key(KeyCode::Up));
    assert_eq!(screen(&app), WorktreeScreen::Menu { selected: 0 });
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(screen(&app), WorktreeScreen::Menu { selected: 0 });
}

#[test]
fn esc_on_the_menu_closes_the_page() {
    let mut app = menu_app();
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CloseWorktreePage);
    assert!(app.worktree_page.is_none());
}

// ===== creating a worktree =====

fn created() -> WorktreeCreated {
    WorktreeCreated {
        checkout: PathBuf::from("/home/me/.alter-zero/worktrees/9e0f/app"),
        dir: PathBuf::from("/home/me/.alter-zero/worktrees/9e0f/app/src"),
    }
}

#[test]
fn the_made_worktree_takes_the_session_with_this_conversation() {
    let mut app = menu_app();
    let Action::CreateWorktree { round, .. } = app.on_key(key(KeyCode::Enter)) else {
        panic!("creating");
    };
    let Action::SwitchWorktree(switch) = app.worktree_created(round, Ok(created())) else {
        panic!("the session moves into the new worktree");
    };
    assert!(app.worktree_page.is_none(), "the page closes on a switch");
    assert_eq!(switch.dir, created().dir);
    assert_eq!(switch.fallback, created().checkout);
    assert_eq!(switch.conversation, SwitchConversation::Carry);
    assert_eq!(
        switch.notice(Path::new("/home/me/dev/app/src"), &switch.dir),
        "Working directory changed to /home/me/.alter-zero/worktrees/9e0f/app/src: a new \
         worktree of this repository at 3f2c1d9 (detached HEAD). Changes not committed in \
         /home/me/dev/app were not copied. Paths and command output above refer to the \
         previous working directory, /home/me/dev/app/src. Create a branch (git switch -c \
         <name>) before committing work you want to keep."
    );
}

#[test]
fn a_new_conversation_in_a_clean_repository_says_nothing_of_changes() {
    let (mut app, round) = opened();
    let mut clean = repo();
    clean.changed = 0;
    app.worktree_read(round, Ok(clean));
    let Action::CreateWorktree { round, .. } = app.on_key(key(KeyCode::Char('2'))) else {
        panic!("creating");
    };
    let Action::SwitchWorktree(switch) = app.worktree_created(round, Ok(created())) else {
        panic!("switching");
    };
    assert_eq!(switch.conversation, SwitchConversation::New);
    // The notice names the directory the session landed in.
    assert_eq!(
        switch.notice(Path::new("/home/me/dev/app/src"), &created().checkout),
        "Working directory changed to /home/me/.alter-zero/worktrees/9e0f/app: a new worktree \
         of this repository at 3f2c1d9 (detached HEAD). Paths and command output above refer \
         to the previous working directory, /home/me/dev/app/src. Create a branch (git switch \
         -c <name>) before committing work you want to keep."
    );
}

#[test]
fn esc_while_creating_returns_to_the_menu_and_discards_the_late_worktree() {
    let mut app = menu_app();
    app.on_key(key(KeyCode::Down));
    let Action::CreateWorktree { round, .. } = app.on_key(key(KeyCode::Enter)) else {
        panic!("creating");
    };
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CancelWorktreeJob);
    assert_eq!(
        screen(&app),
        WorktreeScreen::Menu { selected: 1 },
        "back on the choice that made it"
    );
    assert_ne!(
        page(&app).round,
        round,
        "the creation's answer is no longer awaited"
    );
    // git finished anyway: what it made is removed, and nothing moves.
    assert_eq!(
        app.worktree_created(round, Ok(created())),
        Action::DiscardWorktree(created().checkout)
    );
    assert_eq!(screen(&app), WorktreeScreen::Menu { selected: 1 });
    assert_eq!(
        app.worktree_created(round, Err("killed".into())),
        Action::None
    );
    assert_eq!(page(&app).error, None, "a stale failure says nothing");
}

#[test]
fn keys_other_than_esc_wait_while_creating() {
    let mut app = menu_app();
    app.on_key(key(KeyCode::Enter));
    for code in [KeyCode::Enter, KeyCode::Down, KeyCode::Char('3')] {
        assert_eq!(app.on_key(key(code)), Action::None);
        assert_eq!(screen(&app), WorktreeScreen::Creating { carry: true });
    }
}

#[test]
fn a_failed_creation_returns_to_the_menu_with_git_s_words() {
    let mut app = menu_app();
    let Action::CreateWorktree { round, .. } = app.on_key(key(KeyCode::Enter)) else {
        panic!("creating");
    };
    let error = "fatal: could not create directory of '/home/me/.alter-zero/worktrees/9e0f/app'";
    assert_eq!(app.worktree_created(round, Err(error.into())), Action::None);
    assert_eq!(screen(&app), WorktreeScreen::Menu { selected: 0 });
    assert_eq!(page(&app).error.as_deref(), Some(error));
    // Said until the next key.
    app.on_key(key(KeyCode::Down));
    assert_eq!(page(&app).error, None);
}

#[test]
fn ctrl_c_while_creating_closes_and_discards_the_late_worktree() {
    let mut app = menu_app();
    let Action::CreateWorktree { round, .. } = app.on_key(key(KeyCode::Enter)) else {
        panic!("creating");
    };
    assert_eq!(app.on_key(ctrl('c')), Action::CloseWorktreePage);
    assert!(app.worktree_page.is_none());
    assert_eq!(
        app.worktree_created(round, Ok(created())),
        Action::DiscardWorktree(created().checkout)
    );
}

// ===== browsing =====

#[test]
fn browsing_opens_past_this_checkout() {
    let app = browse_app();
    assert_eq!(screen(&app), WorktreeScreen::Browse { selected: 1 });
}

#[test]
fn browsing_from_a_linked_checkout_opens_on_the_main_one() {
    let (mut app, round) = opened();
    let mut linked = repo();
    linked.current = PathBuf::from(LINKED);
    app.worktree_read(round, Ok(linked));
    app.on_key(key(KeyCode::Char('3')));
    assert_eq!(screen(&app), WorktreeScreen::Browse { selected: 0 });
}

#[test]
fn browse_keys_move_and_wrap_without_digits() {
    let mut app = browse_app();
    app.on_key(key(KeyCode::Down));
    assert_eq!(screen(&app), WorktreeScreen::Browse { selected: 2 });
    app.on_key(key(KeyCode::Down));
    assert_eq!(screen(&app), WorktreeScreen::Browse { selected: 0 });
    app.on_key(key(KeyCode::Up));
    assert_eq!(screen(&app), WorktreeScreen::Browse { selected: 2 });
    // The rows are not numbered: a digit is nothing here.
    assert_eq!(app.on_key(key(KeyCode::Char('1'))), Action::None);
    assert_eq!(screen(&app), WorktreeScreen::Browse { selected: 2 });
}

#[test]
fn esc_steps_back_one_screen_at_a_time() {
    let mut app = actions_app(1);
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert_eq!(screen(&app), WorktreeScreen::Browse { selected: 1 });
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert_eq!(
        screen(&app),
        WorktreeScreen::Menu { selected: 2 },
        "back on Browse worktrees"
    );
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CloseWorktreePage);
    assert!(app.worktree_page.is_none());
}

#[test]
fn ctrl_c_closes_the_page_from_any_screen() {
    for mut app in [opened().0, menu_app(), browse_app(), actions_app(1)] {
        assert_eq!(app.on_key(ctrl('c')), Action::CloseWorktreePage);
        assert!(app.worktree_page.is_none());
        assert!(!app.turn_active(), "Ctrl+C on the page never quits");
    }
}

// ===== a checkout's actions =====

#[test]
fn a_linked_checkout_offers_every_action() {
    let app = actions_app(1);
    assert_eq!(
        actions(&app, 1),
        vec![
            (WorktreeAction::Continue, None),
            (WorktreeAction::Resume, None),
            (WorktreeAction::New, None),
            (WorktreeAction::Copy, None),
            (WorktreeAction::Remove, None),
        ]
    );
    assert_eq!(
        screen(&app),
        WorktreeScreen::Actions {
            row: 1,
            selected: 0
        }
    );
}

#[test]
fn this_checkout_can_only_be_copied() {
    let app = actions_app(0);
    assert_eq!(
        actions(&app, 0),
        vec![
            (WorktreeAction::Continue, Some("this checkout")),
            (WorktreeAction::New, Some("this checkout")),
            (WorktreeAction::Copy, None),
            (WorktreeAction::Remove, Some("it holds the repository")),
        ],
        "no conversation recorded there, so no Resume"
    );
    assert_eq!(
        screen(&app),
        WorktreeScreen::Actions {
            row: 0,
            selected: 2
        },
        "the highlight opens on the first action that can be taken"
    );
}

#[test]
fn a_linked_checkout_the_session_is_in_is_not_removed_from_under_it() {
    let (mut app, round) = opened();
    let mut linked = repo();
    linked.current = PathBuf::from(LINKED);
    app.worktree_read(round, Ok(linked));
    assert_eq!(
        actions(&app, 1),
        vec![
            (WorktreeAction::Continue, Some("this checkout")),
            (WorktreeAction::Resume, Some("this checkout")),
            (WorktreeAction::New, Some("this checkout")),
            (WorktreeAction::Copy, None),
            (WorktreeAction::Remove, Some("this checkout")),
        ]
    );
}

#[test]
fn a_locked_checkout_cannot_be_removed() {
    let app = actions_app(2);
    assert_eq!(
        actions(&app, 2).last(),
        Some(&(WorktreeAction::Remove, Some("locked")))
    );
}

#[test]
fn a_missing_checkout_can_only_be_copied_or_removed() {
    let (mut app, round) = opened();
    let mut missing = repo();
    missing.checkouts[1].worktree.prunable =
        Some("gitdir file points to non-existent location".into());
    app.worktree_read(round, Ok(missing));
    assert_eq!(
        actions(&app, 1),
        vec![
            (WorktreeAction::Continue, Some("missing")),
            (WorktreeAction::Resume, Some("missing")),
            (WorktreeAction::New, Some("missing")),
            (WorktreeAction::Copy, None),
            (WorktreeAction::Remove, None),
        ]
    );
}

#[test]
fn continuing_there_lands_in_the_same_subdirectory() {
    let mut app = actions_app(2);
    let Action::SwitchWorktree(switch) = pick(&mut app, 2, WorktreeAction::Continue) else {
        panic!("the session moves");
    };
    assert!(app.worktree_page.is_none());
    assert_eq!(switch.dir, PathBuf::from(RELEASE).join("src"));
    assert_eq!(switch.fallback, PathBuf::from(RELEASE));
    assert_eq!(switch.conversation, SwitchConversation::Carry);
    // On a branch, there is nothing to advise. The directory reads as the
    // platform writes it: `app-release\src` on Windows, from the join above.
    assert_eq!(
        switch.notice(Path::new("/home/me/dev/app/src"), &switch.dir),
        format!(
            "Working directory changed to {}: another checkout of this repository \
             (release/2.0). Paths and command output above refer to the previous working \
             directory, /home/me/dev/app/src.",
            switch.dir.display()
        )
    );
}

#[test]
fn from_the_top_of_a_checkout_the_switch_lands_at_the_top() {
    let (mut app, round) = opened();
    let mut top = repo();
    top.prefix = String::new();
    app.worktree_read(round, Ok(top));
    app.on_key(key(KeyCode::Char('3')));
    app.on_key(key(KeyCode::Enter));
    let Action::SwitchWorktree(switch) = pick(&mut app, 1, WorktreeAction::New) else {
        panic!("the session moves");
    };
    assert_eq!(switch.dir, PathBuf::from(LINKED));
    assert_eq!(switch.conversation, SwitchConversation::New);
    assert_eq!(
        switch.notice(Path::new(MAIN), &switch.dir),
        "Working directory changed to /home/me/.alter-zero/worktrees/1a2b/app: another \
         checkout of this repository (detached at 3f2c1d9). Paths and command output above \
         refer to the previous working directory, /home/me/dev/app. Create a branch (git \
         switch -c <name>) before committing work you want to keep."
    );
}

#[test]
fn resuming_runs_where_the_conversation_was_recorded() {
    let mut app = actions_app(1);
    let Action::SwitchWorktree(switch) = pick(&mut app, 1, WorktreeAction::Resume) else {
        panic!("the session moves");
    };
    assert_eq!(switch.dir, PathBuf::from(LINKED).join("lib"));
    assert_eq!(switch.fallback, PathBuf::from(LINKED));
    assert_eq!(
        switch.conversation,
        SwitchConversation::Resume(PathBuf::from(ROLLOUT))
    );
}

#[test]
fn copying_a_path_keeps_the_page_open() {
    let mut app = actions_app(1);
    let before = screen(&app);
    assert_eq!(
        pick(&mut app, 1, WorktreeAction::Copy),
        Action::CopyWorktreePath(PathBuf::from(LINKED))
    );
    assert_eq!(screen(&app), before);
}

#[test]
fn a_dimmed_action_does_nothing() {
    let mut app = actions_app(0);
    assert_eq!(pick(&mut app, 0, WorktreeAction::Continue), Action::None);
    app.on_key(key(KeyCode::Home));
    assert_eq!(
        screen(&app),
        WorktreeScreen::Actions {
            row: 0,
            selected: 0
        }
    );
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(
        screen(&app),
        WorktreeScreen::Actions {
            row: 0,
            selected: 0
        }
    );
}

// ===== removing a checkout =====

#[test]
fn remove_asks_first_with_cancel_highlighted() {
    let mut app = actions_app(1);
    assert_eq!(pick(&mut app, 1, WorktreeAction::Remove), Action::None);
    assert_eq!(
        screen(&app),
        WorktreeScreen::Confirm {
            row: 1,
            selected: 0
        }
    );
    // Cancel goes back to the actions, on Remove.
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(
        screen(&app),
        WorktreeScreen::Actions {
            row: 1,
            selected: 4
        }
    );
    // …and so does Esc.
    pick(&mut app, 1, WorktreeAction::Remove);
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert_eq!(
        screen(&app),
        WorktreeScreen::Actions {
            row: 1,
            selected: 4
        }
    );
}

/// Checkout `row` confirmed for removal: the app and the round asked under.
fn removing_app(row: usize) -> (App, u64) {
    let mut app = actions_app(row);
    pick(&mut app, row, WorktreeAction::Remove);
    let Action::RemoveWorktree { round, path } = app.on_key(key(KeyCode::Char('2'))) else {
        panic!("the second answer removes it");
    };
    assert_eq!(path, repo().checkouts[row].worktree.path);
    assert_eq!(page(&app).round, round);
    assert_eq!(screen(&app), WorktreeScreen::Removing { row });
    (app, round)
}

#[test]
fn a_removed_checkout_leaves_the_list() {
    let (mut app, round) = removing_app(1);
    assert_eq!(app.worktree_removed(round, Ok(())), Action::None);
    let listed: Vec<PathBuf> = page(&app)
        .repo
        .as_ref()
        .unwrap()
        .checkouts
        .iter()
        .map(|checkout| checkout.worktree.path.clone())
        .collect();
    assert_eq!(listed, [PathBuf::from(MAIN), PathBuf::from(RELEASE)]);
    assert_eq!(screen(&app), WorktreeScreen::Browse { selected: 1 });
}

#[test]
fn removing_the_last_row_keeps_the_highlight_on_the_list() {
    let (mut app, round) = opened();
    let mut unlocked = repo();
    unlocked.checkouts[2].worktree.locked = None;
    app.worktree_read(round, Ok(unlocked));
    app.on_key(key(KeyCode::Char('3')));
    app.on_key(key(KeyCode::End));
    app.on_key(key(KeyCode::Enter));
    pick(&mut app, 2, WorktreeAction::Remove);
    let Action::RemoveWorktree { round, .. } = app.on_key(key(KeyCode::Char('2'))) else {
        panic!("removing");
    };
    app.worktree_removed(round, Ok(()));
    assert_eq!(screen(&app), WorktreeScreen::Browse { selected: 1 });
}

#[test]
fn a_failed_removal_returns_to_the_actions_with_git_s_words() {
    let (mut app, round) = removing_app(1);
    let error = "fatal: '/home/me/.alter-zero/worktrees/1a2b/app' contains modified or \
                 untracked files, use --force to delete it";
    assert_eq!(app.worktree_removed(round, Err(error.into())), Action::None);
    assert_eq!(
        screen(&app),
        WorktreeScreen::Actions {
            row: 1,
            selected: 4
        }
    );
    assert_eq!(page(&app).error.as_deref(), Some(error));
    assert_eq!(page(&app).repo.as_ref().unwrap().checkouts.len(), 3);
}

#[test]
fn keys_wait_while_removing_but_ctrl_c_closes() {
    let (mut app, round) = removing_app(1);
    for code in [KeyCode::Esc, KeyCode::Enter, KeyCode::Up] {
        assert_eq!(app.on_key(key(code)), Action::None);
        assert_eq!(screen(&app), WorktreeScreen::Removing { row: 1 });
    }
    assert_eq!(app.on_key(ctrl('c')), Action::CloseWorktreePage);
    assert_eq!(app.worktree_removed(round, Ok(())), Action::None);
    assert!(app.worktree_page.is_none());
}
