//! `/cd` in the composer (`docs/sessions/cd.md`): its palette row, its gates,
//! the path it hands the loop, how long the command stands while the loop
//! looks at it, the directories listed under that path, and the draft a
//! refusal keeps and a move takes.

use std::path::Path;

use super::*;

/// `draft` typed and sent.
fn enter(app: &mut App, draft: &str) -> Action {
    type_str(app, draft);
    app.on_key(key(KeyCode::Enter))
}

fn change(path: &str) -> Action {
    Action::ChangeDirectory(path.into())
}

/// An app with a turn running.
fn busy() -> App {
    let mut app = App::new();
    app.record_user_message("fix the login form");
    app.begin_stream();
    app
}

// ===== the palette =====

#[test]
fn the_palette_lists_cd_right_after_worktree() {
    let worktree = COMMANDS
        .iter()
        .position(|c| c.name == "worktree")
        .expect("/worktree is registered");
    let cmd = &COMMANDS[worktree + 1];
    assert_eq!(cmd.name, "cd");
    assert_eq!(cmd.description, "Change the working directory");
    assert_eq!(cmd.effect, CommandEffect::Cd);
    assert_eq!(
        matching_commands(COMMANDS, "c")[0].name,
        "clear",
        "what `/c` and Enter ran before, they still do"
    );
}

#[test]
fn typed_in_full_the_row_goes_home() {
    let mut app = App::new();
    assert_eq!(enter(&mut app, "/cd"), change(""));
    assert!(app.command_menu.is_none(), "the palette closed");
}

#[test]
fn picked_from_the_list_the_row_waits_for_a_path() {
    let mut app = App::new();
    type_str(&mut app, "/c");
    for _ in COMMANDS {
        if app
            .highlighted_command()
            .is_some_and(|c| c.effect == CommandEffect::Cd)
        {
            break;
        }
        app.on_key(key(KeyCode::Down));
    }
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(app.input.text(), "/cd ");
    assert!(app.command_menu.is_none(), "the path is typed next");
    assert_eq!(enter(&mut app, "src"), change("src"));

    let mut app = App::new();
    type_str(&mut app, "/cd");
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert_eq!(app.input.text(), "/cd ", "Tab always writes it in");
}

// ===== the command =====

#[test]
fn everything_after_the_command_is_one_path() {
    for (draft, path) in [
        ("/cd src", "src"),
        ("/cd   ~/My Project  ", "~/My Project"),
        ("/CD ../api", "../api"),
        ("/cd -", "-"),
        ("/cd ", ""),
    ] {
        let mut app = App::new();
        assert_eq!(enter(&mut app, draft), change(path), "{draft:?}");
        assert_eq!(
            app.input.text(),
            draft,
            "it stays in the box until the move is certain"
        );
    }
    for draft in ["/cdx src", "cd src", "please /cd src"] {
        let mut app = App::new();
        assert_eq!(enter(&mut app, draft), Action::Submit(draft.into()));
    }
}

#[test]
fn a_pasted_path_is_read_whole() {
    let long = format!(
        "/srv/{}",
        "x".repeat(crate::paste::LARGE_PASTE_CHAR_THRESHOLD)
    );
    let mut app = App::new();
    type_str(&mut app, "/cd ");
    app.on_paste(&long);
    assert_ne!(app.input.text(), format!("/cd {long}"), "shown shortened");
    assert_eq!(app.on_key(key(KeyCode::Enter)), change(&long));
}

#[test]
fn a_move_takes_the_command_out_of_the_box_and_into_the_input_history() {
    let mut app = App::new();
    enter(&mut app, "/cd ~/dev/api ");
    app.settle_cd();
    assert!(app.input.is_empty());
    assert_eq!(app.take_unpersisted_inputs(), ["/cd ~/dev/api"]);

    enter(&mut app, "/cd");
    app.settle_cd();
    assert!(app.input.is_empty());
    assert!(
        app.take_unpersisted_inputs().is_empty(),
        "a bare one is kept no more than the palette's other commands"
    );
}

#[test]
fn in_shell_mode_it_is_a_command_line() {
    let mut app = App::new();
    assert_eq!(
        enter(&mut app, "!/cd src"),
        Action::RunShell("/cd src".into())
    );
}

// ===== its gates =====

#[test]
fn it_waits_for_the_turn_and_is_never_sent_to_it() {
    let mut app = busy();
    for code in [KeyCode::Enter, KeyCode::Tab] {
        app.input.clear();
        type_str(&mut app, "/cd src");
        assert_eq!(
            app.on_key(key(code)),
            Action::Toast(CD_BUSY_NOTICE.into()),
            "{code:?}"
        );
        assert_eq!(app.input.text(), "/cd src", "kept for when it is over");
    }
    app.input.clear();
    assert_eq!(
        enter(&mut app, "/cd"),
        Action::Toast(CD_BUSY_NOTICE.into()),
        "from the palette too"
    );
    assert!(app.queued.is_empty(), "no message behind the turn");
    assert!(app.steered.is_empty(), "and none into it");
}

#[test]
fn tab_on_a_path_with_nothing_running_does_nothing() {
    let mut app = App::new();
    type_str(&mut app, "/cd src");
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert_eq!(app.input.text(), "/cd src");
}

#[test]
fn it_waits_for_background_shells() {
    let mut app = app_with_shells(&["npm run dev"]);
    assert_eq!(
        enter(&mut app, "/cd src"),
        Action::Toast(CD_BACKGROUND_NOTICE.into())
    );
    app.bg_exited("bash_1", Some(0), false);
    assert_eq!(app.on_key(key(KeyCode::Enter)), change("src"));
}

#[test]
fn it_waits_for_a_servers_tasks() {
    // A move starts the MCP servers anew, and a task's result would have
    // nobody to come to (docs/extensions/mcp-tasks.md).
    let mut app = App::new();
    app.mcp_task_started("m1", "docs - render", None);
    assert_eq!(
        enter(&mut app, "/cd src"),
        Action::Toast(CD_TASKS_NOTICE.into())
    );
    assert_eq!(app.input.text(), "/cd src", "kept for when it is over");
}

#[test]
fn it_waits_for_background_agents() {
    let mut app = busy();
    app.start_agent_group(true, &agent_specs(true));
    let launched = |id: &str| AgentCallDone {
        id: id.into(),
        output: format!("launched {id}"),
        ok: true,
    };
    app.finish_agent_group(true, &[launched("a1"), launched("a2")]);
    app.finish_stream();
    app.end_turn(3);
    assert_eq!(
        enter(&mut app, "/cd src"),
        Action::Toast(CD_BACKGROUND_NOTICE.into())
    );
    for id in ["a1", "a2"] {
        app.apply_agent_event(id, &StreamEvent::StreamDone);
    }
    // In a finished agent's view it is still the command, as its palette
    // row says, and not a message to the agent.
    app.agent_view = Some("a1".into());
    assert_eq!(app.on_key(key(KeyCode::Enter)), change("src"));
}

// ===== while its directory is looked at =====

/// `draft` sent, and the loop looking at the directory it names.
fn sent(draft: &str) -> App {
    let mut app = App::new();
    assert!(matches!(enter(&mut app, draft), Action::ChangeDirectory(_)));
    app.begin_cd();
    app
}

#[test]
fn a_command_sent_stands_while_the_box_holds_it_as_it_was_sent() {
    let mut app = sent("/cd src");
    assert!(app.cd_stands());
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None, "asked once");
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::End));
    assert!(app.cd_stands(), "the caret changes nothing");

    type_str(&mut app, "x");
    assert!(!app.cd_stands(), "an edit lets go of it");
    app.on_key(key(KeyCode::Backspace));
    assert_eq!(app.input.text(), "/cd src");
    assert!(!app.cd_stands(), "written again, it is still to be sent");
    assert_eq!(app.on_key(key(KeyCode::Enter)), change("src"));

    let mut app = sent("/cd src");
    app.on_paste("/app");
    assert!(!app.cd_stands(), "a paste is an edit");
}

#[test]
fn esc_lets_go_of_the_command_sent_and_leaves_it_in_the_box() {
    let mut app = sent("/cd src");
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(!app.cd_stands());
    assert_eq!(app.input.text(), "/cd src");
    assert_eq!(app.on_key(key(KeyCode::Enter)), change("src"), "sent again");

    let mut app = typing("s");
    app.on_key(key(KeyCode::Enter));
    app.begin_cd();
    assert_eq!(listed(&app), ["scripts", "src"]);
    app.on_key(key(KeyCode::Esc));
    assert!(!app.cd_stands());
    assert_eq!(listed(&app), NONE, "one press for all it has under way");
}

#[test]
fn ctrl_c_clears_the_command_sent_for_good() {
    let mut app = sent("/cd src");
    assert_eq!(app.on_key(ctrl('c')), Action::None);
    assert!(app.input.is_empty() && !app.cd_stands());
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.input.text(), "/cd src", "recalled");
    assert!(!app.cd_stands(), "and still to be sent");
}

#[test]
fn an_answer_takes_the_command_or_leaves_it_to_be_sent_again() {
    let mut app = sent("/cd src");
    app.settle_cd();
    assert!(app.input.is_empty() && !app.cd_stands());

    let mut app = sent("/cd nope");
    app.drop_cd();
    assert_eq!(app.input.text(), "/cd nope");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        change("nope"),
        "it may be there by now"
    );
}

#[test]
fn an_answer_waits_for_the_box_to_be_back() {
    let mut app = sent("/cd src");
    assert!(app.cd_can_land());
    app.on_key(ctrl('o'));
    assert!(!app.cd_can_land(), "the transcript is being read");
    app.on_key(ctrl('o'));
    assert!(app.cd_can_land() && app.cd_stands());

    app.record_user_message("fix the login form");
    app.on_key(ctrl('r'));
    type_str(&mut app, "zzz");
    assert!(!app.cd_can_land(), "the search has the box");
    app.on_key(key(KeyCode::Esc));
    assert!(app.cd_can_land() && app.cd_stands(), "its draft is back");
}

#[test]
fn a_turn_started_since_holds_the_session_where_it_is() {
    let mut app = sent("/cd src");
    assert_eq!(app.cd_refusal(), None);
    app.begin_stream();
    assert_eq!(app.cd_refusal(), Some(CD_BUSY_NOTICE));
}

#[test]
fn only_a_directory_slow_to_answer_is_said() {
    let mut app = sent("/cd src");
    let ms = std::time::Duration::from_millis;
    assert!(!app.cd_is_slow());
    assert_eq!(app.cd_row_in(), Some(CD_HEAD_START));
    app.set_cd_elapsed(CD_HEAD_START - ms(1));
    assert!(!app.cd_is_slow());
    assert_eq!(app.cd_row_in(), Some(ms(1)));
    app.set_cd_elapsed(CD_HEAD_START);
    assert!(app.cd_is_slow());
    assert_eq!(app.cd_row_in(), None, "it is there");

    app.on_key(key(KeyCode::Esc));
    app.set_cd_elapsed(CD_HEAD_START);
    assert!(
        !app.cd_is_slow(),
        "of a command let go of there is nothing to say"
    );
    assert_eq!(app.cd_row_in(), None);
}

// ===== what the conversation is told =====

#[test]
fn a_conversation_brought_along_is_told_where_it_was() {
    assert_eq!(
        moved_notice(
            Path::new("/home/me/dev/app"),
            Path::new("/home/me/dev/api"),
            "."
        ),
        "Working directory changed to /home/me/dev/api. Paths and command output above refer to \
         the previous working directory, /home/me/dev/app."
    );
}

#[test]
fn what_it_is_told_can_be_told_from_any_other_notice() {
    let [app, api] = ["/home/me/dev/app", "/home/me/dev/api"].map(Path::new);
    assert!(is_moved_notice(&moved_notice(app, api, ".")));
    // `/worktree` says what the directory is, and may say more after it.
    let checkout = moved_notice(app, api, ": another checkout of this repository (main).");
    assert!(is_moved_notice(&format!("{checkout} Create a branch.")));
    for other in [
        "Working directory changed to ~/dev/api",
        "Model set to x",
        "",
    ] {
        assert!(!is_moved_notice(other), "{other:?}");
    }
}

// ===== the directories under its path =====

/// `/cd ` and `path` typed, with the loop answering each folder the band asks
/// for.
fn typing(path: &str) -> App {
    let mut app = App::new();
    type_on(&mut app, "/cd ");
    type_on(&mut app, path);
    app
}

fn type_on(app: &mut App, text: &str) {
    for ch in text.chars() {
        type_str(app, &ch.to_string());
        read_folder(app);
    }
}

/// The loop's side: read the folder the band waits for.
fn read_folder(app: &mut App) {
    let Some(folder) = app.cd_folder_to_read().map(str::to_string) else {
        return;
    };
    let names: &[&str] = match folder.as_str() {
        "" => &[".git", "docs", "scripts", "src"],
        "src/" => &["app", "ui"],
        _ => &[],
    };
    let names = names.iter().map(|name| (*name).to_string()).collect();
    app.set_cd_directories(&folder, names, false);
}

/// The band's directories, empty while it is closed.
fn listed(app: &App) -> Vec<&str> {
    app.cd_rows().map(|rows| rows.names).unwrap_or_default()
}

fn picked(app: &App) -> Option<usize> {
    app.cd_rows().and_then(|rows| rows.picked)
}

const NONE: [&str; 0] = [];

#[test]
fn the_directories_the_path_can_go_on_to_are_listed_under_it() {
    let mut app = App::new();
    type_str(&mut app, "/cd");
    assert_eq!(app.cd_folder_to_read(), None, "the palette's row still");
    type_str(&mut app, " ");
    assert_eq!(app.cd_folder_to_read(), Some(""), "the session's own");
    assert_eq!(listed(&app), NONE, "nothing until it is read");
    read_folder(&mut app);
    assert_eq!(listed(&app), ["docs", "scripts", "src"]);
    assert_eq!(picked(&app), None, "Enter still goes home");

    type_str(&mut app, "s");
    assert_eq!(app.cd_folder_to_read(), None, "read once");
    assert_eq!(listed(&app), ["scripts", "src"]);
    type_str(&mut app, "x");
    assert_eq!(listed(&app), NONE, "closed where nothing goes on from it");
    app.on_key(key(KeyCode::Backspace));
    assert_eq!(listed(&app), ["scripts", "src"]);
}

#[test]
fn each_folder_is_read_as_the_path_reaches_it() {
    let mut app = typing("src");
    type_str(&mut app, "/");
    assert_eq!(app.cd_folder_to_read(), Some("src/"));
    assert_eq!(listed(&app), ["src"], "the band holds still until then");
    for code in [KeyCode::Down, KeyCode::Up, KeyCode::Tab] {
        assert_eq!(app.on_key(key(code)), Action::None, "{code:?}");
        assert_eq!(picked(&app), None, "with nothing in it to pick: {code:?}");
        assert_eq!(app.input.text(), "/cd src/", "{code:?}");
    }
    app.set_cd_directories("", vec!["late".into()], false);
    assert_eq!(listed(&app), ["src"], "an answer for a folder it has left");
    read_folder(&mut app);
    assert_eq!(listed(&app), ["app", "ui"]);
}

#[test]
fn a_name_begun_while_its_folder_is_read_filters_the_answer() {
    let mut app = typing("src");
    type_str(&mut app, "/u");
    read_folder(&mut app);
    assert_eq!(listed(&app), ["ui"]);
}

#[test]
fn enter_goes_to_the_row_the_arrows_picked() {
    let mut app = typing("");
    app.on_key(key(KeyCode::Down));
    assert_eq!(picked(&app), Some(0));
    app.on_key(key(KeyCode::Up));
    assert_eq!(picked(&app), Some(2), "round to the last");
    app.on_key(ctrl('n'));
    assert_eq!(picked(&app), Some(0), "and back");

    let mut app = typing("s");
    app.on_key(key(KeyCode::Up));
    assert_eq!(picked(&app), Some(1), "from nothing picked, the last");
    assert_eq!(app.on_key(key(KeyCode::Enter)), change("src/"));
    assert_eq!(app.input.text(), "/cd src/", "the box says where it goes");
}

#[test]
fn until_one_is_picked_enter_goes_where_the_path_says() {
    assert_eq!(typing("").on_key(key(KeyCode::Enter)), change(""));
    assert_eq!(typing("s").on_key(key(KeyCode::Enter)), change("s"));
    let mut app = typing("");
    app.on_key(key(KeyCode::Down));
    type_on(&mut app, "s");
    assert_eq!(picked(&app), None, "typing on lets go of the row");
    assert_eq!(app.on_key(key(KeyCode::Enter)), change("s"));
}

#[test]
fn tab_writes_in_the_row_picked_or_the_first() {
    let mut app = typing("S");
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.input.text(), "/cd scripts/", "spelled as it is on disk");

    let mut app = typing("s");
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert_eq!(app.input.text(), "/cd src/");
    read_folder(&mut app);
    assert_eq!(listed(&app), ["app", "ui"], "and goes on from there");
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.input.text(), "/cd src/app/");
    assert_eq!(app.on_key(key(KeyCode::Enter)), change("src/app/"));
}

#[test]
fn tab_goes_into_a_folder_that_dots_or_a_tilde_name() {
    for (path, into) in [("..", "../"), ("../..", "../../"), ("~", "~/")] {
        let mut app = typing(path);
        assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
        assert_eq!(app.input.text(), format!("/cd {into}"));
        assert_eq!(app.cd_folder_to_read(), Some(into));
    }
    let mut app = typing("a~");
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.input.text(), "/cd a~");
}

#[test]
fn esc_puts_the_band_away_until_the_next_edit() {
    let mut app = typing("s");
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert_eq!(listed(&app), NONE);
    assert_eq!(app.input.text(), "/cd s", "the path stays");
    type_on(&mut app, "r");
    assert_eq!(listed(&app), ["src"]);
}

#[test]
fn the_band_is_for_a_path_being_typed() {
    let mut app = typing("s");
    app.on_key(key(KeyCode::Left));
    assert_eq!(listed(&app), NONE, "the caret is inside it");
    app.on_key(key(KeyCode::End));
    assert_eq!(listed(&app), ["scripts", "src"]);
    app.on_key(ctrl('c'));
    assert_eq!(listed(&app), NONE, "the draft is gone");

    let mut app = App::new();
    enter(&mut app, "/cd s");
    app.settle_cd();
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.input.text(), "/cd s", "recalled");
    assert_eq!(app.cd_folder_to_read(), None, "the arrows are history's");
    type_on(&mut app, "r");
    assert_eq!(listed(&app), ["src"], "typed on, it is a path again");

    for draft in ["!/cd ", "/cd @", "cd ", "/cdx "] {
        let mut app = App::new();
        type_str(&mut app, draft);
        assert_eq!(app.cd_folder_to_read(), None, "{draft:?}");
    }
}

#[test]
fn a_path_can_be_written_while_a_turn_runs() {
    let mut app = busy();
    type_on(&mut app, "/cd s");
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(CD_BUSY_NOTICE.into())
    );
    assert_eq!(app.input.text(), "/cd s", "nothing was written in");
    assert_eq!(picked(&app), Some(0), "and the row is still picked");
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert_eq!(app.input.text(), "/cd scripts/");
}
