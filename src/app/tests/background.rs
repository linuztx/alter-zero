//! Background shells and the ↓ manager band (`docs/tools/background.md`).

use super::*;
use crate::background::Stopper;
use crate::llm::mcp::{McpTaskEnd, McpTaskOutcome};

// --- `!` shell commands (docs/input/shell-command.md — codex's bang shell mode,
// with the absorbed `!` prefix: the bang becomes the prompt, not text) ---

#[test]
fn shell_query_strips_a_leading_bang_keeping_the_rest_verbatim() {
    assert_eq!(shell_query("!ls -la"), Some("ls -la"));
    assert_eq!(shell_query("!"), Some(""), "a lone ! is empty shell mode");
    assert_eq!(shell_query("! echo hi"), Some(" echo hi"), "spaces kept");
    assert_eq!(shell_query("!/usr/bin/env"), Some("/usr/bin/env"));
}

#[test]
fn shell_query_is_none_without_a_leading_bang() {
    assert_eq!(shell_query(""), None);
    assert_eq!(shell_query("ls"), None);
    assert_eq!(shell_query("ask !ls"), None, "the ! must lead");
    assert_eq!(shell_query("/clear"), None);
}

#[test]
fn esc_on_an_empty_shell_composer_exits_the_mode_instead_of_quitting() {
    let mut app = App::new();
    type_query(&mut app, "!");
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(!app.shell_mode, "Esc exits shell mode (codex)");
    // A second Esc, now out of the mode, quits as usual.
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::Quit);
}

#[test]
fn question_mark_types_into_shell_mode_not_the_band() {
    let mut app = App::new();
    type_query(&mut app, "!");
    type_query(&mut app, "?");
    assert!(!app.shortcuts_open, "`?` is a shell character here");
    assert_eq!(app.input.text(), "?");
}

#[test]
fn the_shell_command_is_trimmed_before_running() {
    let mut app = App::new();
    type_query(&mut app, "!  ls -la  ");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::RunShell("ls -la".to_string())
    );
}

#[test]
fn searching_from_shell_mode_previews_plainly_and_esc_restores_the_mode() {
    let mut app = App::new();
    submit(&mut app, "git status");
    type_query(&mut app, "!pw");
    app.on_key(ctrl('r'));
    assert!(!app.shell_mode, "previews show raw text, outside the mode");
    type_query(&mut app, "git");
    assert_eq!(app.input.text(), "git status");
    app.on_key(key(KeyCode::Esc));
    assert!(app.shell_mode, "cancel restores the shell-mode draft");
    assert_eq!(app.input.text(), "pw");
}

#[test]
fn accepting_a_bang_match_restores_shell_mode() {
    let mut app = App::new();
    type_query(&mut app, "!echo hello");
    app.on_key(key(KeyCode::Enter));
    app.on_key(ctrl('r'));
    type_query(&mut app, "echo");
    app.on_key(key(KeyCode::Enter)); // accept "!echo hello"
    assert!(app.shell_mode, "the accepted !entry re-enters the mode");
    assert_eq!(app.input.text(), "echo hello");
}

#[test]
fn bg_started_lists_the_shell_for_the_footer_and_the_manager() {
    let mut app = App::new();
    assert!(app.background().is_empty());
    app.bg_started("bash_1", "ping x.com", Some("Ping x".into()), true, None);
    assert_eq!(app.background().len(), 1);
    let shell = &app.background()[0];
    assert_eq!(shell.id, "bash_1");
    assert_eq!(shell.command, "ping x.com");
    assert_eq!(shell.description.as_deref(), Some("Ping x"));
    assert!(shell.from_model);
}

#[test]
fn bg_output_appends_and_caps_the_tail_on_line_boundaries() {
    let mut app = app_with_shells(&["cmd"]);
    app.bg_output("bash_1", "hello\n");
    app.bg_output("bash_1", "world\n");
    assert_eq!(app.background()[0].output, "hello\nworld\n");
    // Overflow the cap: the retained tail starts on a line boundary.
    let long = "x".repeat(1024);
    for _ in 0..32 {
        app.bg_output("bash_1", &format!("{long}\n"));
    }
    let tail = &app.background()[0].output;
    assert!(tail.len() <= 16 * 1024, "tail stays capped: {}", tail.len());
    assert!(
        !tail.starts_with('x') || tail.split('\n').next().unwrap().len() == 1024,
        "the tail opens on a whole line"
    );
    // Output for an unknown id is dropped, not panicking.
    app.bg_output("nope", "zzz");
}

#[test]
fn bg_output_keeps_whole_lines_when_the_byte_cap_splits_a_character() {
    let mut app = app_with_shells(&["cmd"]);
    // The 16 KiB cut falls inside a three-byte character on the first line.
    app.bg_output("bash_1", &format!("{}\nlast\n", "界".repeat(6000)));
    assert_eq!(app.background()[0].output, "last\n");
}

#[test]
fn a_long_single_line_in_a_completion_keeps_only_whole_characters() {
    let mut app = app_with_shells(&["cmd"]);
    app.bg_output("bash_1", &"界".repeat(2000));
    let completion = app.bg_exited("bash_1", Some(0), false).expect("completes");
    assert_eq!(completion.output_tail, "界".repeat(4096 / "界".len()));
}

#[test]
fn bg_screen_replaces_the_shells_output_with_the_screen_as_it_stands() {
    // A TTY session's screen is sent whole each time
    // (docs/tools/interactive-shell.md): the details box shows what a
    // terminal would, so each screen replaces the last rather than
    // appending to it.
    let mut app = app_with_shells(&["python3 -q"]);
    app.bg_screen("bash_1", "Python 3.11\n>>>");
    assert_eq!(app.background()[0].output, "Python 3.11\n>>>");
    app.bg_screen("bash_1", ">>> 1+1\n2\n>>>");
    assert_eq!(app.background()[0].output, ">>> 1+1\n2\n>>>");
    // Its completion notice snapshots the last screen, like any tail.
    let completion = app.bg_exited("bash_1", Some(0), false).expect("completes");
    assert_eq!(completion.output_tail, ">>> 1+1\n2\n>>>");
    // A screen for an unknown id is dropped, not panicking.
    app.bg_screen("nope", "zzz");
}

#[test]
fn a_shells_output_is_on_screen_only_while_its_details_page_shows() {
    // A shell's output is drawn in one place, its ↓ details page's output
    // box, so a chunk arriving anywhere else changes nothing on screen and
    // must not cost a frame: a chatty background shell kept an idle app
    // drawing empty frames at the frame cap (docs/performance/idle-cpu.md).
    let mut app = app_with_shells(&["tail -f a.log", "tail -f b.log"]);
    assert!(
        !app.bg_output_shown("bash_1"),
        "the composer shows no shell's output"
    );
    app.open_background_view();
    assert!(
        !app.bg_output_shown("bash_1"),
        "the list names the shells but shows none of their output"
    );
    app.on_key(key(KeyCode::Enter)); // details of bash_1
    assert!(app.bg_output_shown("bash_1"), "its details page tails it");
    assert!(
        !app.bg_output_shown("bash_2"),
        "another shell's output is not on this page"
    );
    assert!(!app.bg_output_shown("nope"), "an unknown id is never shown");
    assert_eq!(
        app.watched_background_shell()
            .map(|shell| shell.id.as_str()),
        Some("bash_1"),
        "the page's runtime clock watches the same shell"
    );

    // An overlay on the alternate screen hides the page without closing
    // it; its return repaints the region whole, so nothing is owed now.
    app.view = View::ToolOutput;
    assert!(!app.bg_output_shown("bash_1"), "under Ctrl+O");
    app.view = View::Conversation;
    assert!(app.bg_output_shown("bash_1"));

    // A modal replaces the whole region, the page included.
    app.open_permission(PermissionRequest {
        id: "p1".to_string(),
        kind: crate::permission::PermissionKind::Write,
        target: "hello.py".to_string(),
        body: String::new(),
        detail: None,
        agent: None,
        agent_id: None,
        why_asked: None,
        skill: None,
    });
    assert!(
        matches!(
            app.background_view,
            Some(BackgroundView::Details { ref id }) if id == "bash_1"
        ),
        "the prompt covers the details page without closing it"
    );
    assert!(
        !app.bg_output_shown("bash_1"),
        "under the permission prompt"
    );
    app.on_key(key(KeyCode::Esc)); // the prompt answers no and closes
    assert!(!app.modal_open());
    assert!(app.bg_output_shown("bash_1"), "the page is back");

    app.on_key(key(KeyCode::Left)); // back to the list
    assert!(!app.bg_output_shown("bash_1"));
    assert!(app.watched_background_shell().is_none());
    app.on_key(key(KeyCode::Enter));
    app.close_background_view();
    assert!(!app.bg_output_shown("bash_1"));
    assert!(app.watched_background_shell().is_none());
}

#[test]
fn bg_exited_finishes_the_shell_and_returns_its_completion() {
    let mut app = App::new();
    app.set_unix_clock(|| 1_766_100_000);
    app.bg_started("bash_1", "ping x.com", Some("Ping x".into()), true, None);
    app.bg_output("bash_1", "64 bytes\n");
    app.set_background_runtime("bash_1", Duration::from_secs(49));
    assert!(app.finished_shells().is_empty(), "it is still running");
    let completion = app.bg_exited("bash_1", Some(0), false).expect("completes");
    assert!(app.background().is_empty(), "nothing runs any more");
    // The ↓ manager goes on listing it, with how it ended, how long it ran
    // and what it printed.
    assert_eq!(app.finished_shells().len(), 1);
    let shell = &app.finished_shells()[0];
    assert_eq!(shell.command, "ping x.com");
    assert_eq!(shell.description.as_deref(), Some("Ping x"));
    assert_eq!(
        shell.ended,
        Some(ShellEnd {
            code: Some(0),
            killed: false,
            at: Some(1_766_100_000),
        })
    );
    assert_eq!(shell.runtime, Duration::from_secs(49));
    assert_eq!(shell.output_lines().collect::<Vec<_>>(), ["64 bytes"]);
    assert_eq!(app.background_shell("bash_1"), Some(shell));
    assert_eq!(completion.id, "bash_1");
    assert_eq!(completion.code, Some(0));
    assert_eq!(completion.stopper, None);
    assert!(completion.from_model);
    assert_eq!(completion.output_tail, "64 bytes");
    assert_eq!(completion.display_description(), "Ping x");
    // An unknown id (already swept by /clear) owes nothing.
    assert!(app.bg_exited("bash_1", Some(0), false).is_none());
}

#[test]
fn a_finished_shell_keeps_the_output_its_page_shows() {
    // Up to 16 KiB of a running shell's output is kept so its page can follow
    // it. Nothing scrolls a finished one's, so the rows the page shows are
    // all that stays (docs/tools/background.md).
    let finished = |output: &str| {
        let mut app = app_with_shells(&["cmd"]);
        app.bg_output("bash_1", output);
        app.bg_exited("bash_1", Some(0), false);
        app.finished_shells()[0].clone()
    };
    let numbered = |lines: std::ops::Range<usize>| -> Vec<String> {
        lines.map(|i| format!("line {i}")).collect()
    };
    let lines = |shell: &BackgroundShell| -> Vec<String> {
        shell.output_lines().map(str::to_string).collect()
    };

    let short = finished("one\n\ntwo\n");
    assert_eq!(lines(&short), ["one", "", "two"]);
    assert!(!short.output_trimmed, "all of it is there");
    assert_eq!(short.most_lines, 3);

    let long = finished(&(numbered(0..40).join("\n") + "\n"));
    assert_eq!(lines(&long), numbered(30..40));
    assert!(long.output_trimmed, "the page says there was more");
    assert_eq!(long.most_lines, 10);
    assert!(
        long.output.capacity() < 2 * long.output.len(),
        "the running shell's buffer went with it"
    );

    // A blank first row is a row of the page, not the output's blank start.
    let gap = finished(&format!("a\nb\n\n{}\n", numbered(0..9).join("\n")));
    assert_eq!(
        lines(&gap).split_off(1),
        [vec![String::new()], numbered(0..9)].concat()
    );
    assert!(gap.output_trimmed);

    // A program that cleared its screen on the way out leaves what is there.
    let mut app = app_with_shells(&["top"]);
    app.bg_screen("bash_1", &numbered(0..30).join("\n"));
    app.bg_screen("bash_1", "bye");
    app.bg_exited("bash_1", Some(0), false);
    let top = &app.finished_shells()[0];
    assert_eq!(lines(top), ["bye"]);
    assert!(top.is_screen);
    assert_eq!(top.most_lines, 1, "no rows held for what is gone");
}

#[test]
fn finished_shells_are_kept_newest_first() {
    let mut app = app_with_shells(&["a", "b", "c", "d"]);
    app.bg_exited("bash_3", Some(0), false);
    app.bg_exited("bash_1", Some(1), false);
    let running: Vec<&str> = app.background().iter().map(|shell| &*shell.id).collect();
    assert_eq!(running, ["bash_2", "bash_4"], "oldest first");
    let finished = |app: &App| -> Vec<String> {
        let shells = app.finished_shells().iter();
        shells.map(|shell| shell.id.clone()).collect()
    };
    assert_eq!(finished(&app), ["bash_1", "bash_3"]);
    // Only so many are kept, and the oldest go first.
    let more: Vec<String> = (0..70).map(|i| format!("more_{i}")).collect();
    finish_shells(&mut app, &more);
    let finished = finished(&app);
    assert_eq!(finished.len(), 64);
    assert_eq!(finished[..2], ["more_69", "more_68"]);
    assert_eq!(finished.last().unwrap(), "more_6");
}

/// Start and finish a shell for each of `ids`, in that order.
fn finish_shells(app: &mut App, ids: &[impl AsRef<str>]) {
    for id in ids {
        let id = id.as_ref();
        app.bg_started(id, id, None, true, None);
        app.bg_exited(id, Some(0), false);
    }
}

#[test]
fn a_loaded_conversation_lists_the_shells_it_was_recorded_with() {
    // The rollout has them in the order they ended
    // (docs/sessions/rollout-records.md).
    let mut app = app_with_shells(&["a", "b", "c"]);
    app.bg_output("bash_1", "built\n");
    app.bg_exited("bash_1", Some(0), false);
    app.bg_exited("bash_2", Some(1), false);
    let recorded: Vec<BackgroundShell> = app.finished_shells().iter().rev().cloned().collect();

    let mut resumed = App::new();
    resumed.load_session(Vec::new());
    resumed.restore_finished_shells(recorded);
    assert_eq!(resumed.finished_shells(), app.finished_shells());
    assert!(resumed.background().is_empty(), "nothing is running");
    // The list opens for a shell that runs, so the next one to start is what
    // brings them within reach, under the list's last row.
    resumed.on_key(key(KeyCode::Down));
    assert!(!resumed.background_focused());
    resumed.bg_started("bash_4", "npm run dev", None, true, None);
    for code in [KeyCode::Down, KeyCode::Enter, KeyCode::Down, KeyCode::Enter] {
        resumed.on_key(key(code));
    }
    assert_eq!(
        resumed.background_view,
        Some(BackgroundView::Earlier { selected: 0 })
    );
}

#[test]
fn a_quit_lists_the_shells_it_stops() {
    // No loop is left to hear them end, and which server was running is what
    // a resume is most likely to be asked.
    let mut app = app_with_shells(&["server", "watch"]);
    app.set_unix_clock(|| 1_766_677_000);
    app.set_background_runtime("bash_1", Duration::from_secs(90));
    app.stop_background_shells();
    assert!(app.background().is_empty());
    let stopped: Vec<(&str, u64, Option<ShellEnd>)> = app
        .finished_shells()
        .iter()
        .map(|shell| (shell.id.as_str(), shell.runtime.as_secs(), shell.ended))
        .collect();
    let end = Some(ShellEnd {
        code: None,
        killed: true,
        at: Some(1_766_677_000),
    });
    assert_eq!(stopped, [("bash_2", 0, end), ("bash_1", 90, end)]);
}

#[test]
fn a_finished_shell_changes_no_more() {
    // An event racing the exit: the page tells how the shell ended.
    let mut app = app_with_shells(&["cmd"]);
    app.bg_output("bash_1", "done\n");
    app.set_background_runtime("bash_1", Duration::from_secs(3));
    app.bg_exited("bash_1", Some(0), false);
    let before = app.finished_shells()[0].clone();
    app.bg_output("bash_1", "late\n");
    app.bg_screen("bash_1", "later");
    app.set_background_runtime("bash_1", Duration::from_secs(9));
    assert_eq!(app.finished_shells()[0], before);
    assert!(app.bg_exited("bash_1", Some(1), true).is_none());
    assert_eq!(app.finished_shells().len(), 1);
}

#[test]
fn completion_notice_headline_covers_every_outcome() {
    let mut notice = BackgroundNotice {
        kind: BgKind::Shell,
        description: "Ping x".into(),
        id: "bash_1".into(),
        code: Some(0),
        stopper: None,
        output_tail: String::new(),
        answers: None,
        note: None,
        origin: None,
        waiting: false,
        timestamp: String::new(),
    };
    assert!(notice.ok());
    assert_eq!(
        notice.headline(),
        "Background command \"Ping x\" completed (exit code 0)"
    );
    notice.code = Some(2);
    assert!(!notice.ok());
    assert_eq!(
        notice.headline(),
        "Background command \"Ping x\" failed (exit code 2)"
    );
    notice.stopper = Some(Stopper::User);
    assert_eq!(
        notice.headline(),
        "Background command \"Ping x\" was stopped by the user"
    );
    notice.stopper = Some(Stopper::Agent);
    assert_eq!(
        notice.headline(),
        "Background command \"Ping x\" was stopped by an agent"
    );
    // It heeded the signal and exited clean, which is no success of its own.
    notice.code = Some(0);
    assert!(!notice.ok());
    notice.stopper = None;
    notice.code = None;
    assert_eq!(
        notice.headline(),
        "Background command \"Ping x\" was terminated by a signal"
    );
}

#[test]
fn completion_notice_context_text_carries_the_tail() {
    let notice = BackgroundNotice {
        kind: BgKind::Shell,
        description: "Ping x".into(),
        id: "bash_1".into(),
        code: Some(0),
        stopper: None,
        output_tail: "line1\nline2".into(),
        answers: None,
        note: None,
        origin: None,
        waiting: false,
        timestamp: String::new(),
    };
    assert_eq!(
        notice.context_text(),
        "[background] Background command \"Ping x\" completed (exit code 0).\n\
         Final output (tail):\nline1\nline2"
    );
    let silent = BackgroundNotice {
        output_tail: String::new(),
        answers: None,
        ..notice
    };
    assert!(silent.context_text().ends_with("(no output)"));
}

/// How the registry remembers a shell of the lead's that ended in `code`.
fn ended(code: Option<i32>, stopper: Option<Stopper>) -> crate::background::EndedSession {
    crate::background::EndedSession {
        code,
        stopper,
        told: Vec::new(),
        reader: None,
        stranded: false,
    }
}

#[test]
fn a_shell_an_agent_stopped_is_not_the_users_doing() {
    // Its `Exited` says that it was stopped, and the registry by whom.
    let mut app = App::new();
    app.bg_started("b1", "npm run dev", Some("Dev server".into()), true, None);
    let completion = app.bg_exited("b1", None, true).expect("completes");
    let completion = completion.ended_as(&ended(None, Some(Stopper::Agent)));
    let headline = "Background command \"Dev server\" was stopped by an agent";
    assert_eq!(
        completion.context_text(),
        format!("[background] {headline}.\nFinal output (tail):\n(no output)")
    );
    let notice = app.record_background_notice(&completion);
    assert_eq!(notice.headline(), headline);
    assert!(!notice.ok());
    assert_eq!(
        notice.context_text(),
        completion.context_text(),
        "every later turn repeats the note word for word"
    );

    app.bg_started("b2", "npm run dev", None, true, None);
    let completion = app.bg_exited("b2", None, true).expect("completes");
    let completion = completion.ended_as(&ended(None, Some(Stopper::User)));
    assert!(
        completion
            .context_text()
            .contains("was stopped by the user")
    );
}

#[test]
fn the_note_on_a_completion_says_what_is_over_for_auto_modes_reviewer() {
    // By what it is called in the conversation: a command nobody described,
    // by its text (docs/tools/permissions.md).
    use crate::background::{BgOrigin, Ended, Ending};
    let of = |description: Option<&str>, origin: Option<BgOrigin>| {
        let mut app = App::new();
        app.bg_started("b1", "npm test", description.map(Into::into), true, origin);
        app
    };
    let exit = |app: &mut App| app.bg_exited("b1", Some(1), false).expect("completes");
    for (description, what) in [(Some("The tests"), "The tests"), (None, "npm test")] {
        let completion = exit(&mut of(description, None));
        let note = completion.note_to_model();
        assert_eq!(note.text, completion.context_text());
        assert_eq!(
            note.ended,
            Some(Ended {
                what: what.to_string(),
                how: Ending::Work {
                    kind: BgKind::Shell,
                    code: Some(1),
                    stopper: None,
                },
            })
        );
    }
    // One that asks for input goes on, and a subagent's is no action of this
    // conversation's.
    let waiting = of(None, None).bg_waiting("b1").expect("it asks");
    assert_eq!(waiting.note_to_model().ended, None);
    let origin = BgOrigin {
        agent_id: "a7k2m9x4q".into(),
        agent_type: "general-purpose".into(),
    };
    let subagents = exit(&mut of(None, Some(origin)));
    assert_eq!(subagents.note_to_model().ended, None);
}

#[test]
fn a_notice_tells_the_model_what_stopped_with_the_command() {
    use crate::llm::tools::{REAPED_NOTE, SUBSTITUTION_NOTE};
    let mut app = App::new();
    let mut noticed = |command: &str, ended: crate::background::EndedSession| {
        app.bg_started("b1", command, Some("Up".into()), true, None);
        app.bg_output("b1", "ready\n");
        let completion = app.bg_exited("b1", ended.code, false).expect("completes");
        let completion = completion.ended_as(&ended);
        let notice = app.record_background_notice(&completion);
        assert_eq!(notice.context_text(), completion.context_text());
        assert!(
            !notice.headline().contains("Note"),
            "the user's cell is one line"
        );
        notice.context_text()
    };
    let done = "[background] Background command \"Up\" completed (exit code 0).\n\
                Final output (tail):\nready";

    // Its words say that it starts a server and waits for something else.
    let by_words = noticed("npm run dev & npm test", ended(Some(0), None));
    assert_eq!(by_words, format!("{done}\n\n{REAPED_NOTE}"));
    let cut = noticed("make > >(tee log)", ended(Some(0), None));
    assert_eq!(cut, format!("{done}\n\n{SUBSTITUTION_NOTE}"));

    // They say nothing of what a script starts, but the monitor found it.
    let found = crate::background::EndedSession {
        stranded: true,
        ..ended(Some(0), None)
    };
    assert_eq!(
        noticed("./up.sh", found),
        format!("{done}\n\n{REAPED_NOTE}")
    );
    assert_eq!(noticed("npm test", ended(Some(0), None)), done);

    // One that was stopped was to end with all it started.
    let stopped = noticed("npm run dev & npm test", ended(None, Some(Stopper::User)));
    assert!(!stopped.contains("Note"), "{stopped}");
}

#[test]
fn a_session_waiting_for_input_is_noticed_and_stays_listed() {
    // A background session that stopped to ask something (docs/tools/bash-tools.md)
    // is still running: the notice names its session so the model can answer
    // it, and the shell keeps its row in the manager.
    let mut app = App::new();
    app.bg_started("b1", "npm create vite", Some("Scaffold".into()), true, None);
    app.bg_screen("b1", "Need to install create-vite. Ok to proceed? (y)");
    let waiting = app.bg_waiting("b1").expect("a running shell");
    assert!(waiting.waiting);
    assert!(waiting.from_model);
    assert_eq!(app.background().len(), 1, "it is still running");
    assert_eq!(
        waiting.context_text(),
        "[background] Background command \"Scaffold\" is waiting for input \
         (session b1).\nScreen (tail):\n\
         Need to install create-vite. Ok to proceed? (y)\n\
         Answer it with bashsend, or stop it with bashkill."
    );
    let notice = app.record_background_notice(&waiting);
    assert!(notice.waiting);
    assert!(!notice.ok());
    assert_eq!(
        notice.headline(),
        "Background command \"Scaffold\" is waiting for input"
    );
    assert_eq!(notice.context_text(), waiting.context_text());
    assert!(
        app.bg_waiting("gone").is_none(),
        "an unknown id owes nothing"
    );
}

#[test]
fn a_subagent_launched_shell_is_attributed_end_to_end() {
    // The origin flows launch → shell list → completion → notice: the
    // details page knows whose shell it is, the headline reads
    // `· from the {type} agent`, and the context note says who launched it
    // (docs/agents/agent-tool.md).
    let mut app = App::new();
    let origin = crate::background::BgOrigin {
        agent_id: "a7k2m9x4q".into(),
        agent_type: "general-purpose".into(),
    };
    app.bg_started(
        "b1",
        "for i in $(seq 1 100); do echo $i; sleep 1; done",
        Some("Count 1-100".into()),
        true,
        Some(origin.clone()),
    );
    assert_eq!(app.background()[0].origin.as_ref(), Some(&origin));
    let completion = app.bg_exited("b1", Some(0), false).expect("completes");
    assert_eq!(
        completion.origin.as_ref(),
        Some(&origin),
        "the completion carries the launcher for the boundary's routing"
    );
    let notice = app.record_background_notice(&completion);
    assert_eq!(notice.origin.as_deref(), Some("general-purpose"));
    assert_eq!(
        notice.headline(),
        "Background command \"Count 1-100\" completed (exit code 0) \
         · from the general-purpose agent"
    );
    assert!(
        notice
            .context_text()
            .contains("(launched by the general-purpose agent)"),
        "{}",
        notice.context_text()
    );
    assert_eq!(
        completion.context_text(),
        notice.context_text(),
        "the board note and the recorded notice never diverge"
    );
}

#[test]
fn completion_context_text_matches_the_recorded_notices() {
    // The Exited arm posts the completion's context note to the registry
    // board the moment it lands, so the in-flight agent can inject it into
    // its next round (docs/tools/background.md); the settle later records a
    // BackgroundNotice for the same completion. Both must read
    // identically, or the model would see one text mid-turn and a
    // different one in every later turn's derived context.
    let mut app = App::new();
    app.bg_started(
        "bash_1",
        "python3 server.py",
        Some("Start the API".into()),
        true,
        None,
    );
    app.bg_output("bash_1", "listening on 8888\n");
    let completion = app.bg_exited("bash_1", None, false).unwrap();
    let notice = app.record_background_notice(&completion);
    assert_eq!(completion.context_text(), notice.context_text());
    assert!(
        completion
            .context_text()
            .contains("was terminated by a signal"),
        "a signal death reads as terminated: {}",
        completion.context_text()
    );
}

#[test]
fn record_background_notice_lands_in_history_stamped() {
    let mut app = App::new();
    app.set_clock(|| "01:02 PM".to_string());
    app.bg_started("bash_1", "ping x.com", None, true, None);
    let completion = app.bg_exited("bash_1", Some(0), false).unwrap();
    let notice = app.record_background_notice(&completion);
    assert_eq!(
        notice.description, "ping x.com",
        "falls back to the command"
    );
    assert_eq!(notice.timestamp, "01:02 PM");
    assert_eq!(
        app.history.last(),
        Some(&HistoryItem::Background(notice)),
        "the notice is a history item — it repaints and rides the context"
    );
}

#[test]
fn completions_defer_and_drain_in_arrival_order() {
    let mut app = app_with_shells(&["a", "b"]);
    let first = app.bg_exited("bash_1", Some(0), false).unwrap();
    let second = app.bg_exited("bash_2", Some(1), false).unwrap();
    app.defer_bg_completion(first.clone(), Some(1));
    // A subagent's shell: its note went to that agent's own queue, so no
    // board note carries it to the main model.
    app.defer_bg_completion(second.clone(), None);
    assert_eq!(
        app.take_pending_bg_completions(),
        vec![
            Held {
                seq: Some(1),
                notice: first
            },
            Held {
                seq: None,
                notice: second
            },
        ]
    );
    assert!(app.take_pending_bg_completions().is_empty(), "drained once");
}

#[test]
fn a_delivered_completion_is_taken_by_its_board_number() {
    // The agent read one of the held notes (`StreamEvent::NoticeDelivered`):
    // exactly that completion settles there, where the model has it, and the
    // rest keep waiting for theirs — or for the turn's end
    // (docs/tools/background.md).
    let mut app = app_with_shells(&["a", "b"]);
    let first = app.bg_exited("bash_1", Some(0), false).unwrap();
    let second = app.bg_exited("bash_2", Some(1), false).unwrap();
    app.defer_bg_completion(first.clone(), Some(4));
    app.defer_bg_completion(second.clone(), Some(5));
    assert_eq!(app.take_delivered_bg_completion(5), Some(second));
    assert_eq!(app.take_delivered_bg_completion(5), None, "taken once");
    assert_eq!(app.take_delivered_bg_completion(9), None, "not one of ours");
    assert_eq!(
        app.take_pending_bg_completions(),
        vec![Held {
            seq: Some(4),
            notice: first
        }],
        "the undelivered one still waits"
    );
}

#[test]
fn a_delivered_agent_notice_is_taken_by_its_board_number() {
    let mut app = App::new();
    let notice = |id: &str| AgentNotice {
        id: id.to_string(),
        description: format!("task {id}"),
        status: AgentStatus::Done,
        secs: 3,
        result: "done".to_string(),
        timestamp: String::new(),
        user_messages: Vec::new(),
        resumed: false,
    };
    app.defer_agent_notice(notice("a1"), Some(2));
    app.defer_agent_notice(notice("a2"), Some(3));
    assert_eq!(app.take_delivered_agent_notice(2), Some(notice("a1")));
    assert_eq!(app.take_delivered_agent_notice(2), None, "taken once");
    assert!(app.has_pending_agent_notices(), "a2 still waits");
    assert_eq!(
        app.take_pending_agent_notices(),
        vec![Held {
            seq: Some(3),
            notice: notice("a2")
        }]
    );
}

#[test]
fn down_reaches_the_manager_only_while_a_shell_is_running() {
    let mut app = App::new();
    // Before any shell: ↓ keeps its old meaning (a cursor no-op here).
    app.on_key(key(KeyCode::Down));
    assert!(!app.background_focused());
    assert!(app.background_view.is_none());
    app.bg_started("bash_1", "ping x.com", None, true, None);
    // ↓ highlights the footer's indicator first; Enter opens the band.
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Enter));
    assert_eq!(
        app.background_view,
        Some(BackgroundView::List { selected: 0 })
    );
    // Once every shell has finished the footer carries no count, so ↓ has
    // nothing to light up — and no hidden way into the manager either, whose
    // finished shells are for whoever comes to see to one that runs.
    app.close_background_view();
    app.bg_exited("bash_1", Some(0), false);
    assert_eq!(app.finished_shells().len(), 1);
    app.on_key(key(KeyCode::Down));
    assert!(!app.background_focused());
    app.on_key(key(KeyCode::Enter));
    assert!(
        app.background_view.is_none(),
        "no indicator on screen, no keybinding"
    );
}

#[test]
fn down_highlights_the_footer_shell_indicator_before_opening_the_manager() {
    let mut app = app_with_shells(&["a"]);
    app.on_key(key(KeyCode::Down));
    assert!(
        app.background_focused(),
        "↓ lights up the footer's shell count first"
    );
    assert!(
        app.background_view.is_none(),
        "…and opens no band until Enter"
    );
    // A second ↓ keeps the highlight — there is only the one indicator.
    app.on_key(key(KeyCode::Down));
    assert!(app.background_focused());
    assert!(app.background_view.is_none());
    // Enter opens the manager band and drops the highlight.
    app.on_key(key(KeyCode::Enter));
    assert_eq!(
        app.background_view,
        Some(BackgroundView::List { selected: 0 })
    );
    assert!(!app.background_focused(), "the band replaces the highlight");
}

#[test]
fn the_overlay_globals_clear_the_shell_highlight_on_their_way_past() {
    // Ctrl+O and Ctrl+D are dispatched *above* the composer, so the
    // highlight has to clear as they pass — otherwise the transcript /
    // context overlay is returned from onto a stale lit indicator (the
    // footer isn't even painted under the overlay) whose Enter would then
    // open the band. This pins the routing: moving the focus handler below
    // those globals breaks it.
    for global in [ctrl('o'), ctrl('d')] {
        let mut app = app_with_shells(&["a"]);
        app.on_key(key(KeyCode::Down));
        assert!(app.background_focused(), "precondition: lit");
        app.on_key(global);
        assert!(
            !app.background_focused(),
            "{global:?} returned from the overlay onto a stale highlight"
        );
        assert_ne!(app.view, View::Conversation, "…and it still opened");
    }
}

#[test]
fn any_other_key_clears_the_shell_highlight_and_still_acts() {
    let mut app = app_with_shells(&["a"]);
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Char('h')));
    assert!(!app.background_focused(), "typing dismisses the highlight");
    assert_eq!(app.input.text(), "h", "…and the key still types");
}

#[test]
fn the_last_shell_exiting_clears_the_shell_highlight() {
    let mut app = app_with_shells(&["a", "b"]);
    app.on_key(key(KeyCode::Down));
    app.bg_exited("bash_1", Some(0), false);
    assert!(
        app.background_focused(),
        "one shell still runs — the indicator stays"
    );
    app.bg_exited("bash_2", Some(0), false);
    assert!(
        !app.background_focused(),
        "the indicator went with the last shell"
    );
}

#[test]
fn down_with_a_draft_or_in_shell_mode_never_opens_the_manager() {
    let mut app = App::new();
    app.bg_started("bash_1", "ping x.com", None, true, None);
    app.input = TextArea::from_text("draft");
    app.on_key(key(KeyCode::Down));
    assert!(
        app.background_view.is_none() && !app.background_focused(),
        "a draft keeps ↓ for the cursor"
    );
    app.input.clear();
    app.on_key(key(KeyCode::Char('!')));
    app.on_key(key(KeyCode::Down));
    assert!(
        app.background_view.is_none() && !app.background_focused(),
        "shell mode keeps ↓ too"
    );
}

#[test]
fn the_highlight_stays_on_its_shell_while_others_exit() {
    // The highlight was only an index: a command finishing above it slid it
    // onto the next one, and `x` stopped a shell nobody had chosen.
    for (exits, highlighted) in [
        ("bash_1", "bash_2"), // one above it
        ("bash_1", "bash_3"),
        ("bash_3", "bash_2"), // one below it
    ] {
        let mut app = app_with_shells(&["a", "b", "c"]);
        app.open_background_view();
        let row = |app: &App| {
            let mut running = app.background().iter();
            running
                .position(|shell| shell.id == highlighted)
                .expect("running")
        };
        for _ in 0..row(&app) {
            app.on_key(key(KeyCode::Down));
        }
        app.bg_exited(exits, Some(0), false);
        assert_eq!(
            app.background_view,
            Some(BackgroundView::List {
                selected: row(&app)
            }),
            "{highlighted} highlighted as {exits} exits"
        );
        assert_eq!(
            app.on_key(key(KeyCode::Char('x'))),
            Action::KillBackground(highlighted.into()),
            "x, {highlighted} highlighted as {exits} exits"
        );
        app.on_key(key(KeyCode::Enter));
        assert_eq!(
            app.watched_background_shell().map(|shell| &*shell.id),
            Some(highlighted),
            "Enter, {highlighted} highlighted as {exits} exits"
        );
    }
}

#[test]
fn the_highlight_goes_with_a_shell_that_ends_to_the_finished_ones_row() {
    // Left where it was it would be on the next command, and a second `x`,
    // pressed because the first seemed to do nothing, would stop that too.
    for (row, id) in ["bash_1", "bash_2", "bash_3"].into_iter().enumerate() {
        let mut app = app_with_shells(&["a", "b", "c"]);
        app.open_background_view();
        for _ in 0..row {
            app.on_key(key(KeyCode::Down));
        }
        assert_eq!(
            app.on_key(key(KeyCode::Char('x'))),
            Action::KillBackground(id.into())
        );
        app.bg_exited(id, None, true);
        assert_eq!(
            app.background_view,
            Some(BackgroundView::List { selected: 2 }),
            "{id}: the row under the two that still run"
        );
        assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::None, "{id}");
        // Enter twice, and its page is open.
        app.on_key(key(KeyCode::Enter));
        app.on_key(key(KeyCode::Enter));
        let watched = app.watched_background_shell().map(|shell| &*shell.id);
        assert_eq!(watched, Some(id));
    }
}

#[test]
fn the_highlight_stays_on_the_finished_shells_row_as_shells_come_and_go() {
    // The row is under the running ones, so each that starts or ends moves
    // it. A new one must not slip in under the highlight for `x` to stop.
    let mut app = app_with_shells(&["a", "b", "c"]);
    app.bg_exited("bash_1", Some(0), false);
    app.open_background_view();
    app.on_key(key(KeyCode::Up)); // wraps onto the last row
    let still_on_it = |app: &mut App| {
        let selected = app.background().len();
        assert_eq!(app.background_view, Some(BackgroundView::List { selected }));
        assert_eq!(app.on_key(key(KeyCode::Char('x'))), Action::None);
    };
    still_on_it(&mut app);
    app.bg_started("bash_4", "d", None, true, None);
    still_on_it(&mut app);
    for id in ["bash_3", "bash_2", "bash_4"] {
        app.bg_exited(id, Some(0), false);
        still_on_it(&mut app);
    }
    assert!(app.background().is_empty());
    app.bg_started("bash_5", "e", None, true, None);
    still_on_it(&mut app);
    // One highlighted among the running stays put as another joins the end.
    app.on_key(key(KeyCode::Up));
    app.bg_started("bash_6", "f", None, true, None);
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::KillBackground("bash_5".into())
    );
}

#[test]
fn the_highlight_stays_on_its_finished_shell_as_another_joins_them() {
    let mut app = app_with_shells(&["server"]);
    finish_shells(&mut app, &["done_1", "done_2"]);
    app.background_view = Some(BackgroundView::Earlier { selected: 1 }); // done_1
    app.bg_exited("bash_1", Some(0), false);
    assert_eq!(
        app.background_view,
        Some(BackgroundView::Earlier { selected: 2 }),
        "a row down: the newest is the first"
    );
    app.on_key(key(KeyCode::Enter));
    let watched = app.watched_background_shell().map(|shell| &*shell.id);
    assert_eq!(watched, Some("done_1"));
}

#[test]
fn the_oldest_finished_shell_takes_its_highlight_and_its_page_with_it() {
    // The page of a shell that is gone has nothing to show: drawn as a list,
    // it would still take the details page's keys.
    let oldest = Some(BackgroundView::Earlier { selected: 63 });
    for view in [
        oldest.clone(),
        Some(BackgroundView::Details {
            id: "done_0".to_string(),
        }),
    ] {
        let mut app = app_with_shells(&["server"]);
        let done: Vec<String> = (0..64).map(|i| format!("done_{i}")).collect();
        finish_shells(&mut app, &done);
        app.background_view = view;
        app.bg_exited("bash_1", Some(0), false); // takes its place among the 64
        assert!(app.background_shell("done_0").is_none());
        assert_eq!(app.background_view, oldest, "the last row there is now");
    }
}

#[test]
fn a_details_page_stays_on_its_shell_as_it_ends() {
    // The end of the output is what the page was opened for, so it does not
    // go away with the shell.
    let mut app = app_with_shells(&["a", "b"]);
    app.open_background_view();
    app.on_key(key(KeyCode::Enter)); // details of bash_1
    app.bg_output("bash_1", "error: no such file\n");
    app.bg_exited("bash_1", Some(1), false);
    let watched = app.watched_background_shell().expect("still on its page");
    assert_eq!(watched.id, "bash_1");
    assert_eq!(watched.ended.as_ref().and_then(|end| end.code), Some(1));
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::None,
        "there is nothing left to stop"
    );
    assert!(app.watched_background_shell().is_some());
    // ← goes back to its row, which is among the finished ones now.
    app.on_key(key(KeyCode::Left));
    assert_eq!(
        app.background_view,
        Some(BackgroundView::Earlier { selected: 0 })
    );
}

#[test]
fn ctrl_b_moves_only_a_running_command_to_the_background() {
    let mut app = App::new();
    assert_eq!(app.on_key(ctrl('b')), Action::None, "idle: nothing to move");
    // A running model bash call can move.
    app.begin_stream();
    app.start_tool("Bash", "ping x.com", None);
    assert!(app.can_move_to_background());
    assert_eq!(app.on_key(ctrl('b')), Action::MoveToBackground);
    app.end_tool("done", true);
    // A running non-command tool can't.
    app.start_tool("Read", "src/main.rs", None);
    assert!(!app.can_move_to_background());
    assert_eq!(app.on_key(ctrl('b')), Action::None);
}

#[test]
fn ctrl_b_hands_off_a_powershell_launch_or_wait_but_not_kill_or_list() {
    for (name, hands_off) in [
        ("PowerShell", true),
        ("PowerShellWait", true),
        ("PowerShellKill", false),
        ("PowerShellList", false),
    ] {
        let mut app = App::new();
        app.begin_stream();
        app.start_tool(name, "Get-Date", None);
        assert_eq!(app.can_move_to_background(), hands_off, "{name}");
        let expected = if hands_off {
            Action::MoveToBackground
        } else {
            Action::None
        };
        assert_eq!(app.on_key(ctrl('b')), expected, "{name}");
    }
}

#[test]
fn ctrl_b_ends_a_session_calls_wait_too() {
    // A `bash_session` call waiting on its session polls the same latch: the
    // wait ends and the session keeps running (docs/tools/interactive-shell.md).
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("BashSession", "b7x2k9m1q", None);
    assert!(app.can_move_to_background());
    assert_eq!(app.on_key(ctrl('b')), Action::MoveToBackground);
}

#[test]
fn ctrl_b_ends_an_agentoutput_wait_too() {
    // A waiting `agentoutput` polls the same latch: the wait ends and the
    // agent runs on (docs/agents/agent-tools.md). Its siblings return at once, so
    // there is nothing for the key to end.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("AgentOutput", "Fetch profile", None);
    assert!(app.can_move_to_background());
    assert_eq!(app.on_key(ctrl('b')), Action::MoveToBackground);
    for name in ["AgentSend", "AgentKill", "AgentList"] {
        let mut app = App::new();
        app.begin_stream();
        app.start_tool(name, "Fetch profile", None);
        assert!(!app.can_move_to_background(), "{name}");
    }
}

#[test]
fn ctrl_b_ends_a_wait_for_a_servers_task_too() {
    // The task runs on, at its server (docs/extensions/mcp-tasks.md).
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("McpTaskOutput", "docs - render", None);
    assert!(app.can_move_to_background());
    assert_eq!(app.on_key(ctrl('b')), Action::MoveToBackground);
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("McpTaskKill", "docs - render", None);
    assert!(!app.can_move_to_background());
}

#[test]
fn ctrl_b_ends_a_sleep_too() {
    // A persistent turn asleep between checks (docs/llm/persistent-mode.md):
    // the turn goes on from there, as after any wait the key ends.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Sleep", "2m", None);
    assert!(app.can_move_to_background());
    assert_eq!(app.on_key(ctrl('b')), Action::MoveToBackground);
}

#[test]
fn ctrl_b_moves_a_running_shell_turn_too() {
    let mut app = App::new();
    app.begin_shell("ping x.com");
    assert!(app.can_move_to_background());
    assert_eq!(app.on_key(ctrl('b')), Action::MoveToBackground);
}

#[test]
fn the_open_manager_band_suppresses_the_ctrl_b_hint_clock() {
    // The band owns every key while open, so Ctrl+B does nothing there — the
    // delayed `(ctrl+b to run in background)` hint this clock gates must not
    // advertise it (the permission-prompt rule; docs/tools/background.md). The
    // running cell itself stays visible above the band, hintless.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Bash", "sleep 100", None);
    app.set_command_elapsed(Some(Duration::from_secs(5)));
    assert!(app.background_hint_elapsed().is_some());
    app.bg_started("bash_1", "sleep 200", None, true, None);
    app.open_background_view();
    assert_eq!(
        app.background_hint_elapsed(),
        None,
        "the band swallows Ctrl+B"
    );
    app.close_background_view();
    assert!(
        app.background_hint_elapsed().is_some(),
        "the hint clock returns when the band closes"
    );
}

#[test]
fn an_open_inline_picker_suppresses_the_ctrl_b_hint_clock() {
    // The `/model`, `/login`, `/settings`, `/hooks` and `/skills` pickers own
    // every key while open too (`on_key`'s dispatch), so the running cell they
    // now keep visible above themselves must not advertise a Ctrl+B they would
    // swallow — the band's rule (docs/tools/background.md). Every composer-replacing
    // picker belongs on this list; the two newest were the ones that grew it.
    let hint_clock_off = |open: fn(&mut App)| {
        let mut app = App::new();
        app.begin_stream();
        app.start_tool("Bash", "sleep 100", None);
        app.set_command_elapsed(Some(Duration::from_secs(5)));
        assert!(app.background_hint_elapsed().is_some());
        open(&mut app);
        assert_eq!(
            app.background_hint_elapsed(),
            None,
            "the picker swallows Ctrl+B"
        );
    };
    hint_clock_off(|app| app.open_model_picker("a"));
    hint_clock_off(|app| {
        app.open_key_onboarding(Vec::new(), Vec::new(), Vec::new(), "~/.alter-zero/.env")
    });
    hint_clock_off(App::open_settings);
    hint_clock_off(|app| {
        app.open_hooks_menu(crate::hooks::HooksOverview::default(), None, true);
    });
    hint_clock_off(|app| {
        app.open_skills_menu(Vec::new(), Default::default(), true, Vec::new());
    });
}

#[test]
fn clear_conversation_wipes_the_background_state() {
    let mut app = app_with_shells(&["a"]);
    let completion = app.bg_exited("bash_1", Some(0), false).unwrap();
    app.bg_started("bash_2", "b", None, false, None);
    app.defer_bg_completion(completion, Some(1));
    // Run /clear the real way: type it (the palette opens) and Enter.
    for c in "/clear".chars() {
        app.on_key(key(KeyCode::Char(c)));
    }
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::Clear);
    assert!(app.background().is_empty());
    assert!(
        app.finished_shells().is_empty(),
        "the new slate ran nothing"
    );
    assert!(app.background_view.is_none());
    assert!(app.take_pending_bg_completions().is_empty());
    // The registry stops `bash_2` and says so once the slate is wiped: the
    // shell was the old conversation's.
    assert!(app.bg_exited("bash_2", None, true).is_none());
    assert!(app.finished_shells().is_empty());
    app.on_key(key(KeyCode::Down));
    assert!(
        !app.background_focused(),
        "no indicator left to light after the slate is wiped"
    );
}

#[test]
fn set_background_runtime_targets_one_shell() {
    let mut app = app_with_shells(&["a", "b"]);
    app.set_background_runtime("bash_2", Duration::from_secs(7));
    assert_eq!(app.background()[0].runtime, Duration::ZERO);
    assert_eq!(app.background()[1].runtime, Duration::from_secs(7));
    app.set_background_runtime("nope", Duration::from_secs(9)); // no panic
}

#[test]
fn the_manager_band_owns_every_key_while_open() {
    let mut app = app_with_shells(&["a"]);
    app.open_background_view();
    // Typing does not reach the composer.
    app.on_key(key(KeyCode::Char('h')));
    assert!(app.input.is_empty());
    // Enter does not submit — it navigates to the details page instead.
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert!(matches!(
        app.background_view,
        Some(BackgroundView::Details { .. })
    ));
}

#[test]
fn down_steps_onto_the_shell_indicator_then_into_the_roster() {
    let mut app = App::new();
    app.bg_started("b1", "sleep 99", None, true, None);
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    assert_eq!(app.on_key(key(KeyCode::Down)), Action::None);
    assert!(app.background_focused(), "shells first");
    assert_eq!(app.on_key(key(KeyCode::Down)), Action::None);
    assert!(!app.background_focused());
    assert_eq!(app.agent_selection(), Some(0), "then the roster's main row");
    assert_eq!(app.on_key(key(KeyCode::Down)), Action::None);
    assert_eq!(app.agent_selection(), Some(1));
    // x on the selected agent stops it.
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::StopAgent("a1".to_string())
    );
    // Esc dismisses the selection.
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert_eq!(app.agent_selection(), None);
}

#[test]
fn a_finished_shell_is_no_stop_on_the_way_to_the_roster() {
    // The stop is the footer's count, which goes with the last shell.
    let mut app = App::new();
    app.bg_started("b1", "sleep 99", None, true, None);
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    app.bg_exited("b1", Some(0), false);
    app.on_key(key(KeyCode::Down));
    assert!(!app.background_focused());
    assert_eq!(app.agent_selection(), Some(0), "straight to the main row");
    // …and ↑ straight back.
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.agent_selection(), None);
    assert!(!app.background_focused());
}

#[test]
fn down_opens_the_roster_directly_without_shells() {
    let mut app = App::new();
    app.begin_stream();
    app.start_agent_group(false, &agent_specs(false));
    assert_eq!(app.on_key(key(KeyCode::Down)), Action::None);
    assert_eq!(app.agent_selection(), Some(0));
    // ↑ from the main row exits the selection.
    assert_eq!(app.on_key(key(KeyCode::Up)), Action::None);
    assert_eq!(app.agent_selection(), None);
}

#[test]
fn a_live_foreground_group_enables_ctrl_b() {
    let mut app = App::new();
    app.begin_stream();
    assert!(!app.can_move_to_background(), "nothing runs yet");
    app.start_agent_group(false, &agent_specs(false));
    assert!(
        app.can_move_to_background(),
        "a foreground group's wait reads the latch"
    );
    app.finish_agent_group(
        false,
        &[
            AgentCallDone {
                id: "a1".into(),
                output: "r1".into(),
                ok: true,
            },
            AgentCallDone {
                id: "a2".into(),
                output: "r2".into(),
                ok: true,
            },
        ],
    );
    assert!(
        !app.can_move_to_background(),
        "resolved — nothing to hand over"
    );
    // A background group never offers the hand-off (it is already there).
    app.start_agent_group(true, &agent_specs(true));
    assert!(!app.can_move_to_background());
}

#[test]
fn the_manager_stays_open_as_its_last_shell_ends() {
    // It used to close: a manager of running shells had nothing left to show
    // but `No shells running`. Now it leads to the shell that ended, how it
    // ended is what the user is looking at, and Esc is the user's. That one
    // closes it for good: it opens again for the next shell that runs.
    let mut app = app_with_shells(&["a", "b"]);
    app.open_background_view();
    app.bg_exited("bash_1", Some(0), false);
    app.bg_exited("bash_2", None, true);
    assert_eq!(
        app.background_view,
        Some(BackgroundView::List { selected: 0 }),
        "on the finished ones' row, the only one left"
    );
    app.on_key(key(KeyCode::Enter));
    assert_eq!(
        app.background_view,
        Some(BackgroundView::Earlier { selected: 0 }),
        "which still leads to them"
    );
    for code in [KeyCode::Esc, KeyCode::Down, KeyCode::Enter] {
        app.on_key(key(code));
        assert!(app.background_view.is_none(), "{code:?}");
    }
}

#[test]
fn the_command_clock_stays_readable_where_the_hint_gate_is_blanked() {
    // Two readers of one injected clock: `background_hint_elapsed` is the
    // Ctrl+B hint's *gate*, blanked wherever the key is swallowed (above),
    // while `command_elapsed` answers what `set_command_elapsed` set — the
    // *display*, the running cell's `+N lines (Ns)` footer — which the band
    // and every picker keep on screen above themselves, still counting
    // (docs/tools/tool-streaming.md).
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Bash", "sleep 100", None);
    assert_eq!(app.command_elapsed(), None, "no clock injected yet");
    app.set_command_elapsed(Some(Duration::from_secs(5)));
    assert_eq!(app.command_elapsed(), Some(Duration::from_secs(5)));
    app.bg_started("bash_1", "sleep 200", None, true, None);
    app.open_background_view();
    assert_eq!(
        app.background_hint_elapsed(),
        None,
        "the band swallows Ctrl+B"
    );
    assert_eq!(
        app.command_elapsed(),
        Some(Duration::from_secs(5)),
        "the display clock keeps counting under the band"
    );
    app.close_background_view();
    app.open_settings();
    assert_eq!(
        app.background_hint_elapsed(),
        None,
        "the picker swallows Ctrl+B"
    );
    assert_eq!(
        app.command_elapsed(),
        Some(Duration::from_secs(5)),
        "the display clock keeps counting under a picker"
    );
    app.set_command_elapsed(None);
    assert_eq!(app.command_elapsed(), None, "cleared with the command");
}

// --- a call an MCP server keeps as a task, once it goes on in the background
// (docs/extensions/mcp-tasks.md): listed with the shells ---

/// How a server's task ended, with what it left behind.
fn task_end(how: McpTaskOutcome, text: &str) -> McpTaskEnd {
    McpTaskEnd {
        how,
        text: text.to_string(),
        image: false,
        answers: None,
    }
}

/// An app with one server's task in the background, `m1`.
fn app_with_a_task() -> App {
    let mut app = App::new();
    app.mcp_task_started("m1", "docs - render", None);
    app
}

#[test]
fn a_servers_task_is_listed_with_the_shells() {
    let mut app = app_with_shells(&["npm run dev"]);
    app.mcp_task_started("m1", "docs - render", Some("Queued"));
    let kinds: Vec<(&str, BgKind)> = app
        .background()
        .iter()
        .map(|job| (job.command.as_str(), job.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("npm run dev", BgKind::Shell),
            ("docs - render", BgKind::McpTask)
        ]
    );
    let task = &app.background()[1];
    assert_eq!(task.id, "m1");
    assert!(task.from_model, "its end starts the turn that reports it");
    assert_eq!(task.output_lines().collect::<Vec<_>>(), ["Queued"]);
    // One the server says nothing of yet has nothing to show.
    app.mcp_task_started("m2", "docs - index", None);
    assert_eq!(app.background()[2].output_lines().count(), 0);
}

#[test]
fn what_a_server_says_of_a_task_is_kept_as_a_log() {
    let mut app = App::new();
    app.mcp_task_started("m1", "docs - render", Some("Queued"));
    app.mcp_task_news("m1", "Rendering page 1 of 12\n");
    app.mcp_task_news("m1", "Rendering page 2 of 12");
    // A task that is gone says nothing.
    app.mcp_task_news("m2", "Rendering page 3 of 12");
    assert_eq!(
        app.background()[0].output_lines().collect::<Vec<_>>(),
        ["Queued", "Rendering page 1 of 12", "Rendering page 2 of 12"]
    );
}

#[test]
fn a_servers_task_ends_with_its_result_under_what_it_said() {
    let mut app = App::new();
    app.set_unix_clock(|| 1_766_100_000);
    app.mcp_task_started("m1", "docs - render", Some("Queued"));
    app.set_background_runtime("m1", Duration::from_secs(65));
    let end = task_end(McpTaskOutcome::Done, "Rendered 12 pages.\nSee out.pdf.");
    let completion = app.mcp_task_ended("m1", &end).expect("it was listed");
    assert!(app.background().is_empty());
    let task = &app.finished_shells()[0];
    assert_eq!(task.kind, BgKind::McpTask);
    assert_eq!(task.runtime, Duration::from_secs(65));
    assert_eq!(
        task.ended,
        Some(ShellEnd {
            code: Some(0),
            killed: false,
            at: Some(1_766_100_000),
        })
    );
    assert_eq!(
        task.output_lines().collect::<Vec<_>>(),
        ["Queued", "Rendered 12 pages.", "See out.pdf."]
    );
    assert_eq!(completion.kind, BgKind::McpTask);
    assert!(completion.from_model);
    assert_eq!(completion.output_tail, end.text);
    // Swept meanwhile, by `/clear`: nothing is owed.
    assert!(app.mcp_task_ended("m1", &end).is_none());
}

#[test]
fn a_notice_says_how_a_servers_task_ended() {
    for (how, ok, headline) in [
        (
            McpTaskOutcome::Done,
            true,
            "MCP task \"docs - render\" completed",
        ),
        (
            McpTaskOutcome::Failed,
            false,
            "MCP task \"docs - render\" failed",
        ),
        (
            McpTaskOutcome::Stopped,
            false,
            "MCP task \"docs - render\" was stopped",
        ),
        (
            McpTaskOutcome::Unknown,
            false,
            "MCP task \"docs - render\" has an unknown outcome",
        ),
    ] {
        let mut app = app_with_a_task();
        let completion = app.mcp_task_ended("m1", &task_end(how, "Why.")).unwrap();
        let notice = app.record_background_notice(&completion);
        assert_eq!(notice.headline(), headline);
        assert_eq!(notice.ok(), ok, "{how:?}");
        assert_eq!(
            notice.context_text(),
            format!("[background] {headline} (task m1).\nWhy."),
            "the model reads which it was, by the id it was given, and why it ended so"
        );
        assert_eq!(completion.context_text(), notice.context_text());
    }
}

#[test]
fn a_notice_keeps_what_the_user_answered_and_the_model_is_not_told() {
    // Of a yes the model reads what the server makes of it, as with a call
    // that waited (docs/extensions/mcp-elicitation.md).
    let mut app = app_with_a_task();
    let end = McpTaskEnd {
        answers: Some("User accepted “Deploy it?”".to_string()),
        ..task_end(McpTaskOutcome::Done, "Deployed.")
    };
    let completion = app.mcp_task_ended("m1", &end).unwrap();
    let notice = app.record_background_notice(&completion);
    assert_eq!(notice.answers, end.answers);
    assert_eq!(
        notice.context_text(),
        "[background] MCP task \"docs - render\" completed (task m1).\nDeployed."
    );
}

#[test]
fn the_model_reads_the_whole_result_of_a_servers_task() {
    // A shell's note shows the end of its output, whose whole is in a file.
    // A task's result is what the call came to, and is nowhere else.
    let mut app = app_with_a_task();
    let result: String = (0..500)
        .map(|i| format!("Page {i} of the report\n"))
        .collect();
    let end = task_end(McpTaskOutcome::Done, &result);
    let completion = app.mcp_task_ended("m1", &end).unwrap();
    assert_eq!(completion.output_tail, result);
    let text = completion.context_text();
    assert!(text.contains("Page 0 of the report\n"), "{text}");
    assert!(text.ends_with("Page 499 of the report"), "{text}");
    // The page keeps its few rows, and says there was more.
    let kept = &app.finished_shells()[0];
    assert_eq!(kept.output_lines().count(), 10);
    assert!(kept.output_trimmed);
    // A result of nothing says so.
    let mut app = app_with_a_task();
    let end = task_end(McpTaskOutcome::Done, "\n");
    let text = app.mcp_task_ended("m1", &end).unwrap().context_text();
    assert!(
        text.ends_with("completed (task m1).\n(no output)"),
        "{text}"
    );
}

#[test]
fn a_task_that_returned_a_picture_says_how_to_see_it() {
    let mut app = app_with_a_task();
    let end = McpTaskEnd {
        image: true,
        ..task_end(McpTaskOutcome::Done, "Page 1:")
    };
    let text = app.mcp_task_ended("m1", &end).unwrap().context_text();
    assert_eq!(
        text,
        "[background] MCP task \"docs - render\" completed (task m1).\nPage 1:\n\n\
         [It returned a picture too: mcptaskoutput shows it, with task_id m1.]"
    );
    // The page has no picture to show and no tool to name.
    let kept = &app.finished_shells()[0];
    assert_eq!(kept.output_lines().collect::<Vec<_>>(), ["Page 1:"]);
}

/// The model calls `docs`' `render` with `arguments`, and the server keeps
/// the call as the task this app calls `id`.
fn call_kept_as_a_task(app: &mut App, id: &str, arguments: &str) {
    app.start_tool("docs - render (MCP)", arguments, Some(arguments));
    app.background_tool(&format!(
        "It goes on in the background: {id}. You are notified."
    ));
    app.mcp_task_started(id, "docs - render", None);
}

#[test]
fn a_task_is_known_by_what_its_call_was_given() {
    // Two calls of one tool read alike but for that. The cells have it, as
    // the model wrote it: a secret's placeholder and not the secret.
    let mut app = App::new();
    call_kept_as_a_task(&mut app, "m1a2b3c4d", r#"{"scene":"intro"}"#);
    call_kept_as_a_task(
        &mut app,
        "m5e6f7g8h",
        r#"{"scene":"outro","key":"<secret:RENDER>"}"#,
    );
    let given = |app: &App, id: &str| app.mcp_task_arguments(id);
    assert_eq!(
        given(&app, "m1a2b3c4d").as_deref(),
        Some(r#"scene: "intro""#)
    );
    assert_eq!(
        given(&app, "m5e6f7g8h").as_deref(),
        Some(r#"scene: "outro", key: "<secret:RENDER>""#)
    );
    // Over, it is still known by it.
    let end = task_end(McpTaskOutcome::Done, "Rendered.");
    app.mcp_task_ended("m1a2b3c4d", &end).unwrap();
    assert_eq!(
        given(&app, "m1a2b3c4d").as_deref(),
        Some(r#"scene: "intro""#)
    );
}

#[test]
fn a_task_whose_call_says_nothing_of_it_is_known_by_its_name_alone() {
    // One called with nothing, one whose cell is no longer in the
    // conversation, and a background command that happens to print its id.
    let mut app = App::new();
    call_kept_as_a_task(&mut app, "m1a2b3c4d", "{}");
    assert_eq!(app.mcp_task_arguments("m1a2b3c4d"), None);
    app.mcp_task_started("m5e6f7g8h", "docs - render", None);
    assert_eq!(app.mcp_task_arguments("m5e6f7g8h"), None);
    app.start_tool("Bash", "echo m5e6f7g8h", None);
    app.background_tool("m5e6f7g8h");
    assert_eq!(app.mcp_task_arguments("m5e6f7g8h"), None);
}

#[test]
fn a_quit_leaves_a_servers_tasks_running() {
    // They are the server's, which goes on with them
    // (docs/extensions/mcp-tasks.md *Leaving and coming back*): a quit stops the shells alone.
    let mut app = app_with_shells(&["npm run dev"]);
    app.mcp_task_started("m1", "docs - render", None);
    app.stop_background_shells();
    let ids = |jobs: &mut dyn Iterator<Item = &BackgroundShell>| -> Vec<String> {
        jobs.map(|job| job.id.clone()).collect()
    };
    assert_eq!(ids(&mut app.background().iter()), ["m1"]);
    assert_eq!(ids(&mut app.finished_shells().iter()), ["bash_1"]);
}

#[test]
fn x_stops_a_servers_task_too() {
    let mut app = app_with_a_task();
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Enter));
    assert_eq!(
        app.on_key(key(KeyCode::Char('x'))),
        Action::KillBackground("m1".to_string())
    );
}

#[test]
fn a_turn_counts_the_servers_tasks_it_leaves_running() {
    let mut app = app_with_shells(&["npm run dev"]);
    app.mcp_task_started("m1", "docs - render", None);
    app.mcp_task_started("m2", "docs - index", None);
    app.begin_stream();
    let summary = app.end_turn(22).expect("a summary");
    assert_eq!((summary.shells, summary.mcp_tasks), (1, 2));
}
