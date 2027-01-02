//! Collapsed read/search groups (`docs/tools/tool-groups.md`): which calls join
//! one, how far a group runs through the history, what it counts, and how
//! the open group is held and closed.

use super::*;
use crate::settings::SettingKey;

/// A call as its record keeps it once resolved.
fn resolved(name: &str, args: &str, ok: bool) -> ToolCall {
    let mut app = App::new();
    app.start_tool(name, args, None);
    app.end_tool("out", ok).expect("a running call")
}

fn tool(name: &str, args: &str) -> HistoryItem {
    HistoryItem::Tool(resolved(name, args, true))
}

fn assistant(text: &str) -> HistoryItem {
    HistoryItem::Message(Message {
        role: Role::Assistant,
        text: text.to_string(),
        timestamp: String::new(),
        images: Vec::new(),
        queued: false,
        answering: Vec::new(),
    })
}

fn thought() -> HistoryItem {
    HistoryItem::Reasoning(Reasoning {
        text: "let me look further".to_string(),
        secs: 2,
        tokens: 10,
        timestamp: String::new(),
    })
}

#[test]
fn a_read_and_a_command_that_only_reads_join_a_group() {
    assert_eq!(
        group_kind(
            &resolved("Read", "src/main.rs", true),
            &PathDisplay::VERBATIM
        ),
        Some(GroupKind::Read)
    );
    assert_eq!(
        group_kind(&resolved("Bash", "ls -la", true), &PathDisplay::VERBATIM),
        Some(GroupKind::List)
    );
    assert_eq!(
        group_kind(
            &resolved("Bash", "grep -rn todo src", true),
            &PathDisplay::VERBATIM
        ),
        Some(GroupKind::Search)
    );
    assert_eq!(
        group_kind(
            &resolved("Bash", "cat about.py", true),
            &PathDisplay::VERBATIM
        ),
        Some(GroupKind::Read)
    );
}

#[test]
fn a_command_that_is_no_read_joins_a_group_as_a_shell_command() {
    // `pwd` is no read by `read_kind`, so `pwd && ls -la` is a command too.
    for command in [
        "python3 about.py",
        "rm -rf build",
        "cargo test",
        "pwd && ls -la",
    ] {
        assert_eq!(
            group_kind(&resolved("Bash", command, true), &PathDisplay::VERBATIM),
            Some(GroupKind::Command),
            "{command}"
        );
    }
}

/// A session tool's call (`docs/tools/bash-tools.md`) as its record keeps it:
/// display `name`, the header it showed, its verbatim `arguments`.
fn session_call(name: &str, args: &str, arguments: &str, ok: bool, output: &str) -> ToolCall {
    let mut app = App::new();
    app.start_tool(name, args, Some(arguments));
    app.end_tool(output, ok).expect("a running call")
}

#[test]
fn powershell_grouping_does_not_interpret_posix_reads_or_trailing_ampersands() {
    let paths = &PathDisplay::VERBATIM;
    for (command, wait, expected) in [
        ("ls -la", 10, Some(GroupKind::Command)),
        ("Get-Date &", 10, Some(GroupKind::Command)),
        ("Get-Date", 0, None),
    ] {
        let args =
            serde_json::json!({"command": command, "wait": wait, "description": "Show the date."});
        let call = session_call(
            "PowerShell",
            command,
            &args.to_string(),
            true,
            "Exit code: 0",
        );
        assert_eq!(group_kind(&call, paths), expected, "{command}");
        assert_eq!(group_description(&call).as_deref(), Some("Show the date"));
    }
    let no_args = resolved("PowerShell", "Get-Date &", true);
    assert_eq!(group_kind(&no_args, paths), Some(GroupKind::Command));
    for (name, kind) in [
        ("PowerShellWait", GroupKind::SessionWait),
        ("PowerShellKill", GroupKind::SessionKill),
        ("PowerShellList", GroupKind::SessionList),
    ] {
        assert_eq!(group_kind(&resolved(name, "", true), paths), Some(kind));
    }
}

#[test]
fn the_session_tools_join_a_group_as_the_steps_they_take() {
    for (name, arguments, kind) in [
        (
            "BashSend",
            r#"{"session_id":"b1","input":"y<Enter>"}"#,
            GroupKind::SessionSend,
        ),
        ("BashWait", r#"{"session_id":"b1"}"#, GroupKind::SessionWait),
        ("BashKill", r#"{"session_id":"b1"}"#, GroupKind::SessionKill),
        ("BashList", "{}", GroupKind::SessionList),
        // And a persistent turn's look at the clock.
        ("CurrentTime", "{}", GroupKind::Clock),
        // The legacy tool is the step its call does now.
        (
            "BashSession",
            r#"{"session_id":"b1","kill":true}"#,
            GroupKind::SessionKill,
        ),
        (
            "BashSession",
            r#"{"session_id":"b1","input":"q"}"#,
            GroupKind::SessionSend,
        ),
        (
            "BashSession",
            r#"{"session_id":"b1"}"#,
            GroupKind::SessionWait,
        ),
    ] {
        let call = session_call(name, "./configure.sh", arguments, true, "Exit code: 0");
        assert_eq!(
            group_kind(&call, &PathDisplay::VERBATIM),
            Some(kind),
            "{name} {arguments}"
        );
    }
}

#[test]
fn every_other_call_keeps_its_own_cell() {
    for (name, args) in [
        ("Write", "a.py"),
        ("Edit", "a.py"),
        ("Agent", "explore the repo"),
        ("AgentOutput", "a7k2m9x4q"),
        // What the agent told the user, on screen as a reply.
        ("SendUserMessage", "Publish to production?"),
        // A name that only looks like an MCP call's: no ` - ` between a
        // server and a tool.
        ("Deepwiki (MCP)", "{}"),
    ] {
        assert_eq!(
            group_kind(&resolved(name, args, true), &PathDisplay::VERBATIM),
            None,
            "{name}({args})"
        );
    }
}

#[test]
fn an_image_read_keeps_its_own_cell_so_its_picture_still_draws() {
    // An image `read` is drawn as a picture under its cell (docs/rendering/images.md);
    // folded into a group's one line it would draw nothing at all.
    for path in ["shot.png", "/tmp/Photo.JPG", "logo.webp", "anim.gif"] {
        assert_eq!(
            group_kind(&resolved("Read", path, true), &PathDisplay::VERBATIM),
            None,
            "{path}"
        );
    }
    // A text file is still a read, whatever its name resembles.
    assert_eq!(
        group_kind(
            &resolved("Read", "png-notes.md", true),
            &PathDisplay::VERBATIM
        ),
        Some(GroupKind::Read)
    );
}

#[test]
fn a_background_launch_never_joins_a_group() {
    // Its cell is the `Running in the background (↓ to manage)` row — a
    // process left running, not a read that finished.
    for arguments in [
        r#"{"command":"tail -f server.log","wait":0}"#,
        r#"{"command":"ls -R /","run_in_background":true}"#,
        // A command that runs something starts in the background the same
        // three ways.
        r#"{"command":"npm run dev","wait":0}"#,
        r#"{"command":"npm run dev","run_in_background":true}"#,
        r#"{"command":"npm run dev &"}"#,
    ] {
        let mut app = App::new();
        let command = serde_json_command(arguments);
        app.start_tool("Bash", &command, Some(arguments));
        let call = app.current_tool().unwrap().clone();
        assert_eq!(
            group_kind(&call, &PathDisplay::VERBATIM),
            None,
            "{arguments}"
        );
    }
    // A record without its arguments still says so by its command's `&`.
    for command in ["ls &", "npm run dev &"] {
        assert_eq!(
            group_kind(&resolved("Bash", command, true), &PathDisplay::VERBATIM),
            None,
            "{command}"
        );
    }
}

/// The `command` of a bash call's arguments.
fn serde_json_command(arguments: &str) -> String {
    serde_json::from_str::<serde_json::Value>(arguments).unwrap()["command"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn a_shell_command_the_user_ran_is_never_grouped() {
    let mut app = App::new();
    app.begin_shell("ls -la");
    let call = app.current_tool().unwrap().clone();
    assert_eq!(group_kind(&call, &PathDisplay::VERBATIM), None);
}

#[test]
fn a_read_that_ran_stays_in_its_group_whatever_its_exit() {
    // A search that found nothing exits 1; a missing file fails the read.
    // Either way the read happened, and the model reads the error — the
    // reference absorbs it, and Ctrl+O keeps the output.
    assert!(is_group_member(
        &resolved("Bash", "grep -rn nope src", false),
        &PathDisplay::VERBATIM
    ));
    assert!(is_group_member(
        &resolved("Read", "missing.rs", false),
        &PathDisplay::VERBATIM
    ));
}

#[test]
fn a_refused_interrupted_or_backgrounded_read_keeps_its_own_cell() {
    let refused = {
        let mut app = App::new();
        app.start_tool("Bash", "ls -la", None);
        app.reject_tool("User rejected ls -la", "The user doesn't want to proceed")
            .unwrap()
    };
    assert!(
        !is_group_member(&refused, &PathDisplay::VERBATIM),
        "a refusal is the user's record"
    );

    let interrupted = {
        let mut app = App::new();
        app.start_tool("Read", "a.rs", None);
        app.end_tool(INTERRUPT_TOOL_OUTPUT, false).unwrap()
    };
    assert!(!is_group_member(&interrupted, &PathDisplay::VERBATIM));

    let errored = {
        let mut app = App::new();
        app.start_tool("Read", "a.rs", None);
        app.end_tool(ERROR_TOOL_OUTPUT, false).unwrap()
    };
    assert!(!is_group_member(&errored, &PathDisplay::VERBATIM));

    let never_run = {
        let mut app = App::new();
        app.start_tool("Read", "a.rs", None);
        app.end_tool(crate::llm::agent::TOOL_LIMIT_OUTPUT, false)
            .unwrap()
    };
    assert!(
        !is_group_member(&never_run, &PathDisplay::VERBATIM),
        "it never ran"
    );

    let backgrounded = {
        let mut app = App::new();
        app.start_tool("Bash", "grep -rn x /", None);
        app.background_tool("launched").unwrap()
    };
    assert!(!is_group_member(&backgrounded, &PathDisplay::VERBATIM));
}

#[test]
fn a_command_or_session_step_that_ran_stays_in_its_group_whatever_its_exit() {
    // A test run that fails exits 101; the model read the failure, and the
    // line counts it (`docs/tools/tool-groups.md` *Failures*).
    assert!(is_group_member(
        &resolved("Bash", "cargo test", false),
        &PathDisplay::VERBATIM
    ));
    assert!(is_group_member(
        &session_call(
            "BashWait",
            "cargo build",
            r#"{"session_id":"b1"}"#,
            false,
            "Exit code: 101\nerror"
        ),
        &PathDisplay::VERBATIM
    ));
}

#[test]
fn a_refused_or_backgrounded_command_keeps_its_own_cell() {
    let refused = {
        let mut app = App::new();
        app.start_tool("Bash", "rm -rf build", None);
        app.reject_tool("User rejected rm -rf build", "The user doesn't want to")
            .unwrap()
    };
    assert!(!is_group_member(&refused, &PathDisplay::VERBATIM));
    let refused_input = {
        let mut app = App::new();
        app.start_tool("BashSend", "sudo apt ← hunter2⏎", None);
        app.reject_tool("User rejected the input", "no").unwrap()
    };
    assert!(!is_group_member(&refused_input, &PathDisplay::VERBATIM));
    let backgrounded = {
        let mut app = App::new();
        app.start_tool("Bash", "cargo build", None);
        app.background_tool("launched").unwrap()
    };
    assert!(
        !is_group_member(&backgrounded, &PathDisplay::VERBATIM),
        "Ctrl+B left it running: its cell is the process"
    );
}

#[test]
fn the_records_own_reason_decides_whether_a_failed_call_ran() {
    use crate::stream::ToolErrorKind;
    // It ran and failed — even with a note the model alone read beside its
    // report, which the refusal check took for a refusal's longer text.
    let mut noted = resolved("Bash", "server & curl localhost", false);
    noted.context_output = Some(format!("Exit code: 7\n{}", crate::llm::tools::REAPED_NOTE));
    noted.run.error_kind = Some(ToolErrorKind::ToolError);
    assert!(is_group_member(&noted, &PathDisplay::VERBATIM));
    // Anything else the record names never ran or never finished.
    for kind in [
        ToolErrorKind::TimedOut,
        ToolErrorKind::Interrupted,
        ToolErrorKind::Rejected,
        ToolErrorKind::ClassifierDenied,
        ToolErrorKind::HookBlocked,
        ToolErrorKind::ApprovalRequired,
        ToolErrorKind::ToolCallLimit,
        ToolErrorKind::BackendError,
    ] {
        let mut call = resolved("Bash", "cargo test", false);
        call.run.error_kind = Some(kind);
        assert!(!is_group_member(&call, &PathDisplay::VERBATIM), "{kind:?}");
    }
}

#[test]
fn a_group_runs_through_commands_and_session_steps() {
    let send = HistoryItem::Tool(session_call(
        "BashSend",
        "./configure.sh ← y⏎",
        r#"{"session_id":"b1","input":"y<Enter>"}"#,
        true,
        "Exit code: 0\ndone",
    ));
    let items = vec![
        tool("Read", "a.rs"),
        tool("Bash", "./configure.sh"),
        send,
        assistant("Installed."),
    ];
    assert_eq!(group_run(&items, &PathDisplay::VERBATIM), Some(3));
}

#[test]
fn a_group_counts_every_command_and_each_session_once() {
    let wait = |id: &str| {
        session_call(
            "BashWait",
            "cargo build",
            &format!(r#"{{"session_id":"{id}"}}"#),
            true,
            "Exit code: 0",
        )
    };
    let calls = [
        resolved("Bash", "cargo build", true),
        resolved("Bash", "cargo test", false),
        session_call(
            "BashSend",
            "python3 ← 1⏎",
            r#"{"session_id":"b1","input":"1<Enter>"}"#,
            true,
            "Running (session b1, waiting for input)\n>>>",
        ),
        session_call(
            "BashSend",
            "python3 ← 2⏎",
            r#"{"session_id":"b1","input":"2<Enter>"}"#,
            true,
            "Running (session b1, waiting for input)\n>>>",
        ),
        wait("b1"),
        wait("b2"),
        session_call(
            "BashKill",
            "npm run dev",
            r#"{"session_id":"b2"}"#,
            true,
            "Stopped (session b2)",
        ),
        session_call("BashList", "", "{}", true, "No running sessions."),
    ];
    let counts = group_counts(calls.iter(), &[], &PathDisplay::VERBATIM);
    assert_eq!(
        counts,
        GroupCounts {
            commands: 2,
            failed: 1,
            sends: 1,
            waits: 2,
            kills: 1,
            session_lists: 1,
            ..GroupCounts::default()
        }
    );
    assert!(!counts.is_empty());
    let listed = [session_call("BashList", "", "{}", true, "x")];
    assert!(
        !group_counts(listed.iter(), &[], &PathDisplay::VERBATIM).is_empty(),
        "a listing of the sessions is something to show"
    );
}

#[test]
fn a_failed_command_counts_once_however_many_of_its_steps_saw_it() {
    // A long build: `bash` hands it back still running past its wait, two
    // waits on it, the last of which sees it fail — one failure, the
    // session's. A command that exited in its own call is one of its own.
    let calls = [
        session_call(
            "Bash",
            "cargo build",
            r#"{"command":"cargo build"}"#,
            true,
            "Running (session b1)\nCompiling",
        ),
        session_call(
            "BashWait",
            "cargo build",
            r#"{"session_id":"b1"}"#,
            false,
            "Exit code: 101\nerror",
        ),
        session_call(
            "BashSend",
            "cargo build ← <C-c>",
            r#"{"session_id":"b1","input":"<C-c>"}"#,
            false,
            "Exit code: 101",
        ),
        resolved("Bash", "false", false),
        // A read's failure is its answer: `grep` found nothing.
        resolved("Bash", "grep -rn nope .", false),
    ];
    let counts = group_counts(calls.iter(), &[], &PathDisplay::VERBATIM);
    assert_eq!((counts.commands, counts.failed), (2, 2));
    assert_eq!(counts.searches, 1);
}

#[test]
fn a_read_s_late_exit_counts_no_failure_wherever_its_launch_is() {
    // A search past its `wait`: `bash` hands it back still running, and the
    // `bashwait` that sees it end reads `grep`'s exit 1 — no match, the same
    // answer it would have been inside the first call, so no failure.
    let paths = PathDisplay::VERBATIM;
    let search = session_call(
        "Bash",
        "grep -rn missing .",
        r#"{"command":"grep -rn missing .","wait":10}"#,
        true,
        "Running (session b1)",
    );
    let waited = session_call(
        "BashWait",
        "grep -rn missing .",
        r#"{"session_id":"b1"}"#,
        false,
        "Exit code: 1",
    );
    let history = vec![
        HistoryItem::Tool(search.clone()),
        HistoryItem::Tool(waited.clone()),
    ];
    let counts = group_counts([&search, &waited], &history, &paths);
    assert_eq!((counts.searches, counts.waits, counts.failed), (1, 1, 0));
    // The model said something between the two, so the wait is a group of
    // its own: its session's launch is found where it is in the conversation.
    let narrated = vec![
        HistoryItem::Tool(search),
        assistant("The search is still running."),
        HistoryItem::Tool(waited.clone()),
    ];
    let alone = group_counts([&waited], &narrated, &paths);
    assert_eq!((alone.waits, alone.failed), (1, 0));
    // A command's session is still a command's: a build that failed did.
    let build = session_call(
        "Bash",
        "cargo build",
        r#"{"command":"cargo build"}"#,
        true,
        "Running (session b2)\nCompiling",
    );
    let built = session_call(
        "BashWait",
        "cargo build",
        r#"{"session_id":"b2"}"#,
        false,
        "Exit code: 101",
    );
    let history = vec![
        HistoryItem::Tool(build),
        assistant("Still building."),
        HistoryItem::Tool(built.clone()),
    ];
    assert_eq!(group_counts([&built], &history, &paths).failed, 1);
    // So is a session no call in the conversation started — one from before
    // a rewind, or a subagent's: nothing says it was a read.
    assert_eq!(group_counts([&waited], &[], &paths).failed, 1);
}

#[test]
fn a_command_s_description_is_cleaned_for_a_one_row_headline() {
    let described = |description: &str| {
        let arguments = serde_json::json!({ "command": "pwd", "description": description });
        session_call("Bash", "pwd", &arguments.to_string(), true, "Exit code: 0")
    };
    for (description, headline) in [
        (
            "Showing current directory and list its contents",
            Some("Showing current directory and list its contents"),
        ),
        ("  Run the\n  test suite.  ", Some("Run the test suite")),
        ("Build it…", Some("Build it")),
        ("Build it...", Some("Build it")),
        ("Show\u{1b}[31m it\u{7}", Some("Show[31m it")),
        ("   ", None),
        ("…", None),
    ] {
        assert_eq!(
            group_description(&described(description)).as_deref(),
            headline,
            "{description:?}"
        );
    }
    // Only a `bash` call carries one, and only in its verbatim arguments.
    assert_eq!(group_description(&resolved("Bash", "pwd", true)), None);
    let read = session_call(
        "Read",
        "a.rs",
        r#"{"path":"a.rs","description":"Read the file"}"#,
        true,
        "1 a",
    );
    assert_eq!(group_description(&read), None);
}

#[test]
fn a_group_runs_through_task_calls_hook_notes_and_thoughts() {
    let task = HistoryItem::TaskCall(crate::app::TaskCallRecord {
        name: "TaskUpdate".to_string(),
        args: "1".to_string(),
        arguments: String::new(),
        output: String::new(),
        ok: true,
        timestamp: String::new(),
        tasks: crate::tasks::TaskStore::default(),
        batch: None,
        call_id: None,
        position: None,
    });
    let items = vec![
        tool("Read", "a.rs"),
        task,
        thought(),
        tool("Bash", "ls -la"),
        thought(),
        assistant("Here is what I found."),
        tool("Read", "b.rs"),
    ];
    assert_eq!(
        group_run(&items, &PathDisplay::VERBATIM),
        Some(5),
        "up to the reply, trailing thought included"
    );
    assert_eq!(
        group_run(&items[5..], &PathDisplay::VERBATIM),
        None,
        "a reply is no group"
    );
    assert_eq!(
        group_run(&items[6..], &PathDisplay::VERBATIM),
        Some(1),
        "a lone read is a group"
    );
}

#[test]
fn a_hook_note_runs_through_a_group_only_while_it_has_no_cell() {
    // A cell-less note has nothing inline to interrupt the group's line; a
    // note carrying the hooks' cell (docs/extensions/hooks.md *The hook-run cell*) is a
    // cell of its own, which the group's line must land above.
    let note = |report: Option<crate::hooks::HookReport>| {
        HistoryItem::HookNote(crate::app::HookNote {
            label: "SessionStart hook".to_string(),
            text: "context".to_string(),
            report,
            timestamp: String::new(),
        })
    };
    let cell = crate::hooks::HookReport {
        event: "SessionStart".to_string(),
        hooks: Vec::new(),
        warnings: vec!["hooks.json: a warning".to_string()],
    };
    let quiet = vec![tool("Read", "a.rs"), note(None), tool("Read", "b.rs")];
    assert_eq!(group_run(&quiet, &PathDisplay::VERBATIM), Some(3));
    let shown = vec![tool("Read", "a.rs"), note(Some(cell)), tool("Read", "b.rs")];
    assert_eq!(
        group_run(&shown, &PathDisplay::VERBATIM),
        Some(1),
        "the cell ends the group"
    );
}

#[test]
fn a_call_that_is_not_a_read_ends_the_group() {
    let items = vec![
        tool("Read", "a.rs"),
        tool("Edit", "a.rs"),
        tool("Read", "a.rs"),
    ];
    assert_eq!(group_run(&items, &PathDisplay::VERBATIM), Some(1));
    assert_eq!(group_run(&items[1..], &PathDisplay::VERBATIM), None);
}

#[test]
fn a_group_counts_each_file_once_and_every_search_and_listing() {
    let calls = [
        resolved("Read", "a.py", true),
        resolved("Read", "a.py", true),
        resolved("Bash", "cat b.py", true),
        resolved("Bash", "grep -rn x src", true),
        resolved("Bash", "rg y", true),
        resolved("Bash", "ls -la", true),
    ];
    let counts = group_counts(calls.iter(), &[], &PathDisplay::VERBATIM);
    assert_eq!(
        counts,
        GroupCounts {
            searches: 2,
            reads: 2,
            lists: 1,
            ..GroupCounts::default()
        }
    );
}

// ===== the open group on App =====

#[test]
fn a_resolved_read_is_held_in_the_open_group() {
    let mut app = App::new();
    app.start_tool("Read", "a.rs", None);
    app.end_tool("1 a", true);
    assert_eq!(app.place_resolved_tool(), ToolPlacement::Held);
    assert_eq!(app.tool_group_range(), Some(0..1));
    app.start_tool("Bash", "ls -la", None);
    app.end_tool("Exit code: 0\na.rs", true);
    assert_eq!(app.place_resolved_tool(), ToolPlacement::Held);
    assert_eq!(app.tool_group_range(), Some(0..2), "one group, two calls");
}

#[test]
fn a_call_that_is_no_read_closes_the_group_ahead_of_its_own_cell() {
    let mut app = App::new();
    app.start_tool("Read", "a.rs", None);
    app.end_tool("1 a", true);
    app.place_resolved_tool();
    app.start_tool("Write", "a.rs", None);
    app.end_tool("Wrote 1 line to a.rs", true);
    assert_eq!(
        app.place_resolved_tool(),
        ToolPlacement::Commit { closed: Some(0..1) }
    );
    assert_eq!(app.tool_group_range(), None, "closed");
}

#[test]
fn a_shell_command_and_its_session_steps_are_held_in_the_open_group() {
    let mut app = App::new();
    app.start_tool("Read", "a.rs", None);
    app.end_tool("1 a", true);
    app.place_resolved_tool();
    app.start_tool("Bash", "cargo test", Some(r#"{"command":"cargo test"}"#));
    app.end_tool("Exit code: 101\nFAILED", false);
    assert_eq!(app.place_resolved_tool(), ToolPlacement::Held);
    app.start_tool("BashWait", "cargo test", Some(r#"{"session_id":"b1"}"#));
    app.end_tool("Exit code: 0", true);
    assert_eq!(app.place_resolved_tool(), ToolPlacement::Held);
    assert_eq!(app.tool_group_range(), Some(0..3), "one group, three calls");
}

#[test]
fn a_background_launch_closes_the_group_ahead_of_its_own_cell() {
    let mut app = App::new();
    app.start_tool("Bash", "cargo build", Some(r#"{"command":"cargo build"}"#));
    app.end_tool("Exit code: 0", true);
    app.place_resolved_tool();
    app.start_tool(
        "Bash",
        "npm run dev",
        Some(r#"{"command":"npm run dev","wait":0}"#),
    );
    app.background_tool("launched");
    assert_eq!(
        app.place_resolved_tool(),
        ToolPlacement::Commit { closed: Some(0..1) }
    );
}

/// An App with a `bash` launch of `./configure.sh`, described `description`,
/// resolved at its first prompt in session `b1` and held in the open group.
fn wizard_launched(description: &str) -> App {
    let mut app = App::new();
    app.begin_stream();
    let arguments = serde_json::json!({ "command": "./configure.sh", "description": description });
    app.start_tool("Bash", "./configure.sh", Some(&arguments.to_string()));
    app.end_tool(
        "Running (session b1, waiting for input)\nProject name:",
        true,
    );
    assert_eq!(app.place_resolved_tool(), ToolPlacement::Held);
    app
}

#[test]
fn a_described_command_on_the_hint_row_is_the_group_s_headline() {
    let app = wizard_launched("Run the setup wizard.");
    assert_eq!(
        app.group_headline(true).as_deref(),
        Some("Run the setup wizard")
    );
    // A command with none keeps the clauses.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("Bash", "make", Some(r#"{"command":"make"}"#));
    app.end_tool("Exit code: 0", true);
    app.place_resolved_tool();
    assert_eq!(app.group_headline(true), None);
}

#[test]
fn a_read_keeps_the_clauses_even_when_it_was_described() {
    // Its clause and its row already say what it does.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool(
        "Bash",
        "grep -rn todo .",
        Some(r#"{"command":"grep -rn todo .","description":"Find the TODOs"}"#),
    );
    app.end_tool("Exit code: 0\n./a.rs:1: todo", true);
    app.place_resolved_tool();
    assert_eq!(app.group_headline(true), None);
}

#[test]
fn a_session_step_takes_the_description_of_the_launch_that_started_it() {
    let mut app = wizard_launched("Run the setup wizard");
    app.start_tool(
        "BashSend",
        "./configure.sh ← demo⏎",
        Some(r#"{"session_id":"b1","input":"demo<Enter>"}"#),
    );
    // Running, it is the row's newest value; the launch is held.
    app.advance_group_hint(std::time::Duration::ZERO);
    app.advance_group_hint(GROUP_HINT_HOLD);
    assert_eq!(
        app.group_hint(true).map(|item| item.target().to_string()),
        Some("./configure.sh ← demo⏎".to_string())
    );
    assert_eq!(
        app.group_headline(true).as_deref(),
        Some("Run the setup wizard")
    );
    // A step on a session the group did not start has no launch to borrow.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("BashWait", "cargo build", Some(r#"{"session_id":"b9"}"#));
    app.end_tool("Exit code: 0", true);
    app.place_resolved_tool();
    assert_eq!(app.group_headline(true), None);
}

/// [`wizard_launched`]'s App with a `name` step on its session `b1` resolved
/// with `output` and held — the row's newest value once a hold has passed.
fn stepped(description: &str, name: &str, arguments: &str, output: &str) -> App {
    let mut app = wizard_launched(description);
    app.advance_group_hint(std::time::Duration::ZERO);
    app.start_tool(name, "npm run dev", Some(arguments));
    app.end_tool(output, true);
    assert_eq!(app.place_resolved_tool(), ToolPlacement::Held);
    app.advance_group_hint(GROUP_HINT_HOLD);
    app
}

#[test]
fn a_wait_borrows_the_launch_s_description_and_a_stop_never_does() {
    // A wait goes on with what the launch started; a stop ends it, so the
    // launch's "Start the dev server" over `$ npm run dev (stopped)` would
    // say the opposite of what happened.
    let waited = stepped(
        "Start the dev server",
        "BashWait",
        r#"{"session_id":"b1"}"#,
        "Running (session b1)\nready",
    );
    assert_eq!(
        waited.group_headline(true).as_deref(),
        Some("Start the dev server")
    );
    let stopped = stepped(
        "Start the dev server",
        "BashKill",
        r#"{"session_id":"b1"}"#,
        "Stopped (session b1)",
    );
    assert_eq!(
        stopped
            .group_hint(true)
            .map(|item| item.target().to_string()),
        Some("npm run dev".to_string()),
        "the stop is the row's value"
    );
    assert_eq!(stopped.group_headline(true), None);
}

#[test]
fn a_refused_read_closes_the_group_too() {
    let mut app = App::new();
    app.start_tool("Read", "a.rs", None);
    app.end_tool("1 a", true);
    app.place_resolved_tool();
    app.start_tool("Bash", "ls -la", None);
    app.reject_tool("User rejected ls -la", "no");
    assert_eq!(
        app.place_resolved_tool(),
        ToolPlacement::Commit { closed: Some(0..1) }
    );
}

// ===== scratchpad edits: a write or edit in the session's scratchpad =====

/// The session's scratchpad in these tests.
const PAD: &str = if cfg!(windows) {
    r"C:\tmp\alter-zero-0\s1\scratchpad"
} else {
    "/tmp/alter-zero-0/s1/scratchpad"
};

const PROJECT_FILE: &str = if cfg!(windows) {
    r"C:\home\u\proj\main.py"
} else {
    "/home/u/proj/main.py"
};

/// A path policy that knows [`PAD`].
fn pad_paths() -> PathDisplay {
    PathDisplay::VERBATIM.with_scratchpad(Some(PAD.into()))
}

/// A `name` call on `args` resolved with `output`.
fn resolved_with(name: &str, args: &str, ok: bool, output: &str) -> ToolCall {
    let mut app = App::new();
    app.start_tool(name, args, None);
    app.end_tool(output, ok).expect("a running call")
}

fn pad_file(name: &str) -> String {
    std::path::Path::new(PAD).join(name).display().to_string()
}

#[test]
fn a_write_or_edit_in_the_scratchpad_joins_a_group_as_an_edit() {
    let paths = pad_paths();
    let write = resolved_with("Write", &pad_file("guess.py"), true, "Wrote 55 lines to x");
    assert_eq!(group_kind(&write, &paths), Some(GroupKind::ScratchpadEdit));
    assert!(is_group_member(&write, &paths));
    let edit = resolved_with("Edit", &pad_file("guess.py"), true, "Updated x (+2 -1)");
    assert_eq!(group_kind(&edit, &paths), Some(GroupKind::ScratchpadEdit));
    // Anywhere else a write keeps its cell: the user's own files are no
    // scratch work.
    for path in [PROJECT_FILE, "main.py", PAD] {
        let write = resolved_with("Write", path, true, "Wrote 1 line to x");
        assert_eq!(group_kind(&write, &paths), None, "{path}");
    }
}

#[test]
fn a_failed_scratchpad_edit_keeps_its_own_cell() {
    let paths = pad_paths();
    let failed = resolved_with("Edit", &pad_file("guess.py"), false, "old_string not found");
    assert!(
        !is_group_member(&failed, &paths),
        "an edit that did not happen was not made"
    );
}

#[test]
fn a_scratchpad_edit_counts_the_lines_its_cell_reports() {
    for (output, added, removed) in [
        ("Wrote 55 lines to guess.py\n 1 a", 55, 0),
        ("Wrote 1 line to guess.py\n1 a", 1, 0),
        ("Updated guess.py (+2 -1)\n3 -a\n3 +b", 2, 1),
        // The pre-rename head old rollouts still carry.
        ("Created guess.py (4 lines)\n1 a", 4, 0),
        ("No changes to guess.py", 0, 0),
        ("something else", 0, 0),
    ] {
        let tool = resolved_with("Write", &pad_file("guess.py"), true, output);
        assert_eq!(edit_lines(&tool), EditLines { added, removed }, "{output}");
    }
}

#[test]
fn a_group_counts_its_scratchpad_edits_and_their_lines() {
    let paths = pad_paths();
    let calls = [
        resolved_with("Read", "a.rs", true, "1 a"),
        resolved_with("Write", &pad_file("guess.py"), true, "Wrote 55 lines to x"),
        resolved_with("Edit", &pad_file("guess.py"), true, "Updated x (+2 -1)"),
    ];
    let counts = group_counts(calls.iter(), &[], &paths);
    assert_eq!((counts.reads, counts.edits), (1, 2));
    assert_eq!(
        counts.lines,
        EditLines {
            added: 57,
            removed: 1
        }
    );
    assert!(!counts.is_empty());
}

#[test]
fn a_scratchpad_edit_extends_a_run_of_reads() {
    let paths = pad_paths();
    let write = resolved_with("Write", &pad_file("x.py"), true, "Wrote 2 lines to x");
    let items = vec![
        tool("Read", "a.rs"),
        HistoryItem::Tool(write),
        assistant("done"),
    ];
    assert_eq!(group_run(&items, &paths), Some(2));
    // A scratchpad moved off the layout (ALTER_ZERO_SCRATCHPAD_DIR) is known
    // only to the session whose it is.
    let moved_pad = std::path::Path::new(if cfg!(windows) {
        r"C:\home\u\scratch"
    } else {
        "/home/u/scratch"
    });
    let moved = resolved_with(
        "Write",
        &moved_pad.join("x.py").to_string_lossy(),
        true,
        "Wrote 2 lines to x",
    );
    let items = vec![tool("Read", "a.rs"), HistoryItem::Tool(moved)];
    assert_eq!(group_run(&items, &PathDisplay::VERBATIM), Some(1));
    let knows = PathDisplay::VERBATIM.with_scratchpad(Some(moved_pad.to_path_buf()));
    assert_eq!(group_run(&items, &knows), Some(2));
}

#[test]
fn a_resolved_scratchpad_edit_is_held_in_the_open_group() {
    let mut app = App::new();
    app.set_path_display(pad_paths());
    app.begin_stream();
    app.start_tool("Write", &pad_file("guess.py"), None);
    app.end_tool("Wrote 55 lines to guess.py", true);
    assert_eq!(app.place_resolved_tool(), ToolPlacement::Held);
}

#[test]
fn an_unresolved_write_counts_the_content_it_carries() {
    // Before it runs, a write's lines are its own content: the arguments a
    // live round announced, or the draft that streamed them.
    let mut app = App::new();
    let path = pad_file("x.py");
    let arguments = serde_json::json!({"file_path": path, "content": "a\nb\nc\n"}).to_string();
    app.start_tool("Write", &path, Some(&arguments));
    let queued = app.tool_queue().front().expect("running").clone();
    assert_eq!(
        pending_edit_lines(&queued, None),
        EditLines {
            added: 3,
            removed: 0
        }
    );
    let mut bare = queued.clone();
    bare.arguments = None;
    assert_eq!(
        pending_edit_lines(&bare, Some("a\nb")),
        EditLines {
            added: 2,
            removed: 0
        }
    );
    // An edit's lines are its diff, which only running it reports.
    bare.name = "Edit".to_string();
    assert_eq!(pending_edit_lines(&bare, None), EditLines::default());
}

/// The model has sent the whole path but not yet finished the content.
fn write_draft_arguments(path: &str) -> String {
    format!(r#"{{"file_path":{},"content":"a"#, serde_json::json!(path))
}

/// One streamed piece of a `write` under slot 0.
fn write_piece(name: &str, arguments: &str) -> crate::stream::ToolCallFragment {
    crate::stream::ToolCallFragment {
        index: 0,
        name: name.to_string(),
        arguments: arguments.to_string(),
    }
}

#[test]
fn a_streaming_write_ends_the_group_only_once_its_path_is_no_scratch_work() {
    let mut app = App::new();
    app.set_path_display(pad_paths());
    app.begin_stream();
    app.push_tool_call_fragment(&write_piece("write", r#"{"pa"#));
    assert!(!app.draft_ends_group(), "nothing says yet where it writes");
    app.push_tool_call_fragment(&write_piece(
        "",
        &format!(r#"th":{},"con"#, serde_json::json!(PROJECT_FILE)),
    ));
    assert!(
        app.draft_ends_group(),
        "a write into the project is no read"
    );
    assert_eq!(app.group_drafts().count(), 0);

    let mut app = App::new();
    app.set_path_display(pad_paths());
    app.begin_stream();
    let arguments = write_draft_arguments(&pad_file("g.py"));
    app.push_tool_call_fragment(&write_piece("write", &arguments));
    assert!(
        !app.draft_ends_group(),
        "a scratchpad write joins the group"
    );
    assert_eq!(app.group_drafts().count(), 1);
    assert_eq!(
        app.group_hint(true).map(|item| item.target()),
        Some(pad_file("g.py").as_str())
    );
}

#[test]
fn a_streaming_write_behind_the_round_s_other_calls_ends_no_group_yet() {
    // The model asks for a command, a read and a write in one round. The two
    // ahead of the write have yet to run, and join the group when they do:
    // closed as soon as the write's path was out, the run went to scrollback
    // as two lines, and the next resize redrew it as the one it is.
    let piece = |index: usize, name: &str, arguments: &str| crate::stream::ToolCallFragment {
        index,
        name: name.to_string(),
        arguments: arguments.to_string(),
    };
    let project = write_draft_arguments(PROJECT_FILE);
    let scratch = write_draft_arguments(&pad_file("g.py"));
    for first in [
        piece(0, "bash", r#"{"command":"cargo test"}"#),
        piece(0, "read", r#"{"file_path":"/x/a.rs"}"#),
        piece(0, "write", &scratch),
    ] {
        let mut app = App::new();
        app.set_path_display(pad_paths());
        app.begin_stream();
        app.push_tool_call_fragment(&first);
        app.push_tool_call_fragment(&piece(1, "write", &project));
        assert!(!app.draft_ends_group(), "{} goes first", first.name);
        // The write that ends it is the next round's first call.
        app.start_tool_batch(&[]);
        app.push_tool_call_fragment(&piece(0, "write", &project));
        assert!(app.draft_ends_group(), "and then nothing does");
    }
}

#[test]
fn verbose_output_leaves_a_scratchpad_write_its_own_cell() {
    let mut app = App::new();
    app.set_path_display(pad_paths());
    app.settings_mut().verbose = true;
    app.begin_stream();
    let arguments = write_draft_arguments(&pad_file("g.py"));
    app.push_tool_call_fragment(&write_piece("write", &arguments));
    assert_eq!(app.group_drafts().count(), 0);
    assert!(app.group_hint(true).is_none());
}

#[test]
fn closing_the_group_hands_back_everything_it_held() {
    let mut app = App::new();
    app.start_tool("Read", "a.rs", None);
    app.end_tool("1 a", true);
    app.place_resolved_tool();
    // A thought the turn settled while the group was open is held with it.
    app.history.push(thought());
    assert_eq!(app.close_tool_group(), Some(0..2));
    assert_eq!(app.close_tool_group(), None, "only once");
}

#[test]
fn verbose_output_holds_nothing() {
    let mut app = App::new();
    app.settings_mut().verbose = true;
    app.start_tool("Read", "a.rs", None);
    app.end_tool("1 a", true);
    assert_eq!(
        app.place_resolved_tool(),
        ToolPlacement::Commit { closed: None }
    );
    assert_eq!(app.tool_group_range(), None);
}

#[test]
fn turning_verbose_on_lets_go_of_the_open_group() {
    // The held calls were never committed; the rebuild the row triggers
    // paints them as cells of their own.
    let mut app = App::new();
    app.start_tool("Read", "a.rs", None);
    app.end_tool("1 a", true);
    app.place_resolved_tool();
    app.open_settings();
    let at = SettingKey::ALL
        .iter()
        .position(|key| *key == SettingKey::Verbose)
        .unwrap();
    for _ in 0..at {
        app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    }
    assert_eq!(
        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        Action::SettingChanged(SettingKey::Verbose)
    );
    assert!(app.settings().verbose);
    assert_eq!(app.tool_group_range(), None);
}

/// Cycle the `/settings` **Verbose output** row with Enter.
fn cycle_verbose(app: &mut App) {
    app.open_settings();
    let at = SettingKey::ALL
        .iter()
        .position(|key| *key == SettingKey::Verbose)
        .unwrap();
    for _ in 0..at {
        app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    }
    assert_eq!(
        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        Action::SettingChanged(SettingKey::Verbose)
    );
}

/// An app mid-turn with **Verbose output** on, whose reads committed as cells
/// of their own: a reply, a read, a thought, a listing.
fn verbose_turn_with_reads() -> App {
    let mut app = App::new();
    app.settings_mut().verbose = true;
    app.begin_stream();
    app.history.push(assistant("Let me look around."));
    app.start_tool("Read", "a.rs", None);
    app.end_tool("1 a", true);
    assert_eq!(
        app.place_resolved_tool(),
        ToolPlacement::Commit { closed: None }
    );
    app.history.push(thought());
    app.start_tool("Bash", "ls -la", None);
    app.end_tool("x", true);
    app.place_resolved_tool();
    app
}

#[test]
fn turning_verbose_off_mid_turn_holds_the_reads_already_on_screen() {
    // The rebuild the row triggers paints them as the open group, and the
    // next read joins it — so a later rebuild draws the one line scrollback
    // will show, never a line for the reads before the switch and another
    // for the ones after it.
    let mut app = verbose_turn_with_reads();
    cycle_verbose(&mut app);
    assert!(!app.settings().verbose);
    assert_eq!(app.tool_group_range(), Some(1..4));
    // The row names the newest of them: the others were cells on screen.
    assert_eq!(
        app.group_hint(true).map(|item| item.target()),
        Some("ls -la")
    );
    app.start_tool("Read", "b.rs", None);
    app.end_tool("1 b", true);
    assert_eq!(app.place_resolved_tool(), ToolPlacement::Held);
    assert_eq!(app.tool_group_range(), Some(1..5));
}

#[test]
fn turning_verbose_off_holds_nothing_the_turn_has_moved_past() {
    // Between turns the rebuild draws the settled line itself.
    let mut app = verbose_turn_with_reads();
    app.end_turn(1);
    cycle_verbose(&mut app);
    assert_eq!(app.tool_group_range(), None, "no turn is running");
    // Reply text after the reads ended their group already.
    let mut app = verbose_turn_with_reads();
    app.push_chunk("It reads a.rs.");
    cycle_verbose(&mut app);
    assert_eq!(app.tool_group_range(), None, "the reply has begun");
    // So did a call of another kind.
    let mut app = verbose_turn_with_reads();
    app.start_tool("Write", "c.rs", None);
    cycle_verbose(&mut app);
    assert_eq!(app.tool_group_range(), None, "a write is running");
    let mut app = verbose_turn_with_reads();
    app.start_tool("Write", "c.rs", None);
    app.end_tool("Wrote 1 lines to c.rs", true);
    app.place_resolved_tool();
    cycle_verbose(&mut app);
    assert_eq!(app.tool_group_range(), None, "the write ended the run");
}

#[test]
fn turning_verbose_off_while_a_scratchpad_write_streams_holds_the_reads() {
    // A write into the scratchpad continues the run rather than ending it
    // (docs/tools/tool-groups.md *Scratchpad edits*): the reads it follows join it
    // in the open group. One anywhere else has ended the run.
    let mut app = verbose_turn_with_reads();
    app.set_path_display(pad_paths());
    app.push_tool_call_fragment(&write_piece(
        "write",
        &write_draft_arguments(&pad_file("g.py")),
    ));
    cycle_verbose(&mut app);
    assert_eq!(app.tool_group_range(), Some(1..4));
    let mut app = verbose_turn_with_reads();
    app.set_path_display(pad_paths());
    app.push_tool_call_fragment(&write_piece("write", &write_draft_arguments(PROJECT_FILE)));
    cycle_verbose(&mut app);
    assert_eq!(
        app.tool_group_range(),
        None,
        "a write elsewhere ended the run"
    );
}

#[test]
fn clearing_the_conversation_drops_the_group() {
    let mut app = App::new();
    app.start_tool("Read", "a.rs", None);
    app.end_tool("1 a", true);
    app.place_resolved_tool();
    app.clear_conversation();
    assert_eq!(app.tool_group_range(), None);
    assert_eq!(app.close_tool_group(), None);
}

// ===== the hint row: every call's value, in the order the calls ran =====

fn batch(calls: &[(&str, &str)]) -> Vec<crate::stream::ToolCallSummary> {
    calls
        .iter()
        .map(|(name, args)| crate::stream::ToolCallSummary {
            name: (*name).to_string(),
            args: (*args).to_string(),
        })
        .collect()
}

/// Run the queue's front call to its end and place it, the way the boundary
/// resolves each call of an announced batch.
fn run_front(app: &mut App) {
    let front = app.tool_queue().front().expect("a queued call");
    let (name, args) = (front.name.clone(), front.args.clone());
    app.start_tool(&name, &args, None);
    app.end_tool("out", true).expect("a running call");
    app.place_resolved_tool();
}

fn shown_hint(app: &App) -> Option<String> {
    app.group_hint(true).map(|item| item.target().to_string())
}

#[test]
fn a_parallel_batch_shows_each_calls_value_in_turn() {
    // docs/tools/tool-groups.md *The hint row*: a batch of reads resolves in
    // milliseconds, and a row that followed the newest call showed only the
    // last one's value. Each value holds the row for GROUP_HINT_HOLD, in the
    // order the calls ran, the first one first — and none is skipped, however
    // late a tick comes.
    let mut app = App::new();
    app.start_tool_batch(&batch(&[
        ("Read", "README.md"),
        ("Bash", "ls -la"),
        ("Bash", "grep -rn todo src"),
        ("Bash", "cat Cargo.toml"),
    ]));
    for _ in 0..4 {
        run_front(&mut app);
    }
    let t0 = Duration::from_secs(10);
    app.advance_group_hint(t0);
    assert_eq!(
        shown_hint(&app).as_deref(),
        Some("README.md"),
        "the first call first"
    );
    app.advance_group_hint(t0 + GROUP_HINT_HOLD - Duration::from_millis(1));
    assert_eq!(
        shown_hint(&app).as_deref(),
        Some("README.md"),
        "held for the whole hold"
    );
    app.advance_group_hint(t0 + GROUP_HINT_HOLD);
    assert_eq!(shown_hint(&app).as_deref(), Some("ls -la"), "then the next");
    app.advance_group_hint(t0 + GROUP_HINT_HOLD * 10);
    assert_eq!(
        shown_hint(&app).as_deref(),
        Some("grep -rn todo src"),
        "one step per hold, never a skip"
    );
    // The late tick starts the next hold, so its value gets the whole of it.
    app.advance_group_hint(t0 + GROUP_HINT_HOLD * 11 - Duration::from_millis(1));
    assert_eq!(shown_hint(&app).as_deref(), Some("grep -rn todo src"));
    app.advance_group_hint(t0 + GROUP_HINT_HOLD * 11);
    assert_eq!(shown_hint(&app).as_deref(), Some("cat Cargo.toml"));
    app.advance_group_hint(t0 + GROUP_HINT_HOLD * 40);
    assert_eq!(
        shown_hint(&app).as_deref(),
        Some("cat Cargo.toml"),
        "the last value stays on the row"
    );
}

#[test]
fn a_call_that_runs_after_the_hold_shows_at_once() {
    // A round at a time — the model takes seconds to write its next call —
    // so the newest call's value is on the row the moment it runs.
    let mut app = App::new();
    let t0 = Duration::from_secs(10);
    app.start_tool("Bash", "ls -la", None);
    app.advance_group_hint(t0);
    assert_eq!(
        shown_hint(&app).as_deref(),
        Some("ls -la"),
        "the running read"
    );
    app.end_tool("out", true).expect("running");
    app.place_resolved_tool();
    app.start_tool("Read", "a.rs", None);
    app.advance_group_hint(t0 + Duration::from_secs(3));
    assert_eq!(shown_hint(&app).as_deref(), Some("a.rs"));
}

#[test]
fn a_call_still_waiting_its_turn_is_not_shown_ahead_of_it() {
    let mut app = App::new();
    app.start_tool_batch(&batch(&[("Read", "a.rs"), ("Read", "b.rs")]));
    let t0 = Duration::from_secs(10);
    app.advance_group_hint(t0);
    assert_eq!(
        shown_hint(&app).as_deref(),
        Some("a.rs"),
        "the batch's first call, about to run"
    );
    app.start_tool("Read", "a.rs", None);
    app.advance_group_hint(t0 + GROUP_HINT_HOLD * 3);
    assert_eq!(
        shown_hint(&app).as_deref(),
        Some("a.rs"),
        "b.rs has not started"
    );
}

#[test]
fn a_new_group_starts_its_hints_from_its_own_first_call() {
    let mut app = App::new();
    let t0 = Duration::from_secs(10);
    app.start_tool_batch(&batch(&[("Read", "a.rs"), ("Read", "b.rs")]));
    run_front(&mut app);
    run_front(&mut app);
    app.advance_group_hint(t0);
    app.advance_group_hint(t0 + GROUP_HINT_HOLD);
    assert_eq!(shown_hint(&app).as_deref(), Some("b.rs"));
    // Reply text arrived and closed the group, then the next round read again.
    assert!(app.close_tool_group().is_some());
    app.start_tool_batch(&batch(&[("Read", "c.rs"), ("Read", "d.rs")]));
    run_front(&mut app);
    run_front(&mut app);
    app.advance_group_hint(t0 + GROUP_HINT_HOLD * 2);
    assert_eq!(
        shown_hint(&app).as_deref(),
        Some("c.rs"),
        "the new group's first call, not where the last one stopped"
    );
}

#[test]
fn the_prompts_still_frame_steps_through_the_held_calls_alone() {
    // A permission prompt about the next read shows the group at rest above
    // that call's own cell, so the row never names the call being asked
    // about.
    let mut app = App::new();
    app.start_tool_batch(&batch(&[("Read", "a.rs"), ("Bash", "ls -la")]));
    run_front(&mut app);
    let t0 = Duration::from_secs(10);
    app.advance_group_hint(t0);
    app.advance_group_hint(t0 + GROUP_HINT_HOLD * 5);
    assert_eq!(
        app.group_hint(false).map(|item| item.target()),
        Some("a.rs")
    );
}

#[test]
fn the_rows_next_step_is_due_a_hold_after_the_last() {
    // What a frame must be booked for while nothing else moves — the
    // permission prompt's still frame (`docs/performance/idle-cpu.md`): the
    // row steps a hold after its value went up, and holds still once it
    // shows its last value.
    let mut app = App::new();
    app.start_tool_batch(&batch(&[
        ("Read", "a.rs"),
        ("Read", "b.rs"),
        ("Read", "c.rs"),
    ]));
    for _ in 0..3 {
        run_front(&mut app);
    }
    let t0 = Duration::from_secs(10);
    app.advance_group_hint(t0);
    let ms = Duration::from_millis;
    assert_eq!(
        app.group_hint_step_in(true, t0 + ms(200)),
        Some(GROUP_HINT_HOLD - ms(200))
    );
    app.advance_group_hint(t0 + GROUP_HINT_HOLD);
    assert_eq!(
        app.group_hint_step_in(false, t0 + GROUP_HINT_HOLD),
        Some(GROUP_HINT_HOLD)
    );
    app.advance_group_hint(t0 + GROUP_HINT_HOLD * 2);
    assert_eq!(shown_hint(&app).as_deref(), Some("c.rs"));
    assert_eq!(
        app.group_hint_step_in(true, t0 + GROUP_HINT_HOLD * 2),
        None,
        "the last value holds the row"
    );
}

#[test]
fn the_prompts_still_frame_has_no_step_past_its_held_calls() {
    // The calls leading the queue step the strip's row, never the prompt's,
    // which shows the held calls alone.
    let mut app = App::new();
    app.start_tool_batch(&batch(&[("Read", "a.rs"), ("Read", "b.rs")]));
    run_front(&mut app);
    app.start_tool("Read", "b.rs", None);
    let t0 = Duration::from_secs(10);
    app.advance_group_hint(t0);
    assert_eq!(
        app.group_hint_step_in(true, t0),
        Some(GROUP_HINT_HOLD),
        "the strip's row goes on to the running read"
    );
    assert_eq!(
        app.group_hint_step_in(false, t0),
        None,
        "the prompt's shows its one held call"
    );
    assert_eq!(App::new().group_hint_step_in(true, t0), None, "no group");
}

#[test]
fn verbose_output_shows_no_hint() {
    let mut app = App::new();
    app.settings_mut().verbose = true;
    app.start_tool("Read", "a.rs", None);
    app.advance_group_hint(Duration::from_secs(1));
    assert!(app.group_hint(true).is_none());
}

// ===== MCP calls (docs/tools/tool-groups.md *MCP calls*) =====

/// The arguments the MCP fixtures send — the raw JSON a call's record keeps
/// as its summary (`llm::tools::summarize_call`).
const ASK: &str = r#"{"repoName":"linuztx/flaredantic","question":"What does it do?"}"#;

/// An MCP call as its record keeps it: the display name the loop records
/// (`{server} - {tool} (MCP)`), its raw arguments as both the summary and
/// the verbatim arguments.
fn mcp_call(server: &str, tool: &str, ok: bool, output: &str) -> ToolCall {
    let mut app = App::new();
    app.start_tool(&format!("{server} - {tool} (MCP)"), ASK, Some(ASK));
    app.end_tool(output, ok).expect("a running call")
}

#[test]
fn an_mcp_call_joins_a_group_as_a_call_of_its_own_kind() {
    // Any server's tool, a lookup as much as a write to an issue tracker —
    // the way any `bash` command joins, not only one that reads.
    for (server, tool) in [
        ("deepwiki", "ask_question"),
        ("linear", "create_issue"),
        ("plugin:context7:context7", "resolve-library-id"),
    ] {
        assert_eq!(
            group_kind(&mcp_call(server, tool, true, "ok"), &PathDisplay::VERBATIM),
            Some(GroupKind::Mcp),
            "{server} - {tool}"
        );
    }
}

#[test]
fn a_resource_read_joins_a_group_as_a_read_does() {
    // docs/extensions/mcp-resources.md
    let call = |name: &str, args: &str, ok: bool| {
        let mut app = App::new();
        app.start_tool(name, args, Some("{}"));
        app.end_tool("text", ok).expect("a running call")
    };
    let calls = [
        call("ListMcpResources", "", true),
        call("ListMcpResources", "docs", true),
        call("ReadMcpResource", "docs: a://1", true),
        call("ReadMcpResource", "docs: a://1", true),
        call("ReadMcpResource", "shop: a://1", true),
        // Not there: an answer, like any read's.
        call("ReadMcpResource", "docs: a://9", false),
    ];
    for call in &calls {
        assert!(is_group_member(call, &PathDisplay::VERBATIM), "{call:?}");
    }
    let counts = group_counts(calls.iter(), &[], &PathDisplay::VERBATIM);
    assert_eq!(
        counts,
        GroupCounts {
            resources: 3,
            resource_lists: 2,
            ..GroupCounts::default()
        }
    );
    for call in &calls {
        assert!(!group_counts([call], &[], &PathDisplay::VERBATIM).is_empty());
    }
}

#[test]
fn a_sleep_joins_a_group_and_counts_every_time() {
    // A persistent turn waits, looks, waits again: one line says so, not a
    // cell per nap (docs/llm/persistent-mode.md).
    let calls = [
        resolved("Bash", "curl -s status", true),
        resolved("Sleep", "2m", true),
        resolved("Bash", "curl -s status", true),
        resolved("Sleep", "2m", true),
    ];
    let paths = PathDisplay::VERBATIM;
    assert_eq!(group_kind(&calls[1], &paths), Some(GroupKind::Sleep));
    assert!(calls.iter().all(|call| is_group_member(call, &paths)));
    let counts = group_counts(calls.iter(), &[], &paths);
    assert_eq!((counts.commands, counts.sleeps), (2, 2));
    assert!(!group_counts([&calls[1]], &[], &paths).is_empty());
}

#[test]
fn a_sleep_that_never_slept_keeps_its_own_cell() {
    // No length to sleep, or the turn interrupted: "slept 1 time" would not
    // be true of either.
    let mut refused = resolved("Sleep", "", false);
    assert!(!is_group_member(&refused, &PathDisplay::VERBATIM));
    refused.run.error_kind = Some(crate::stream::ToolErrorKind::ToolError);
    assert!(!is_group_member(&refused, &PathDisplay::VERBATIM));
}

#[test]
fn an_mcp_call_that_ran_stays_in_its_group_whatever_its_outcome() {
    // The server's own error is an answer the model read, as a command's
    // exit code is (docs/tools/tool-groups.md *MCP calls*).
    assert!(is_group_member(
        &mcp_call("deepwiki", "ask_question", true, "It tunnels."),
        &PathDisplay::VERBATIM
    ));
    let mut failed = mcp_call("deepwiki", "ask_question", false, "Repository not found");
    assert!(
        is_group_member(&failed, &PathDisplay::VERBATIM),
        "a record from before the error kind is read as before"
    );
    failed.run.error_kind = Some(crate::stream::ToolErrorKind::ToolError);
    assert!(is_group_member(&failed, &PathDisplay::VERBATIM));
}

#[test]
fn an_mcp_call_that_never_ran_keeps_its_own_cell() {
    use crate::stream::ToolErrorKind;
    let refused = {
        let mut app = App::new();
        app.start_tool("deepwiki - ask_question (MCP)", ASK, Some(ASK));
        app.reject_tool(
            "User rejected Deepwiki - ask_question (MCP)",
            "The user doesn't want to proceed",
        )
        .unwrap()
    };
    assert!(
        !is_group_member(&refused, &PathDisplay::VERBATIM),
        "a refusal is the user's record"
    );
    for kind in [
        ToolErrorKind::TimedOut,
        ToolErrorKind::Interrupted,
        ToolErrorKind::Rejected,
        ToolErrorKind::ClassifierDenied,
        ToolErrorKind::HookBlocked,
        ToolErrorKind::ApprovalRequired,
        ToolErrorKind::ToolCallLimit,
        ToolErrorKind::BackendError,
    ] {
        let mut call = mcp_call("deepwiki", "ask_question", false, "stopped");
        call.run.error_kind = Some(kind);
        assert!(!is_group_member(&call, &PathDisplay::VERBATIM), "{kind:?}");
    }
}

#[test]
fn a_group_runs_through_mcp_calls_and_the_reads_around_them() {
    let items = vec![
        tool("Read", "a.rs"),
        HistoryItem::Tool(mcp_call("deepwiki", "ask_question", true, "It tunnels.")),
        thought(),
        tool("Bash", "grep -rn tunnel ."),
        HistoryItem::Tool(mcp_call(
            "deepwiki",
            "read_wiki_structure",
            true,
            "1. Overview",
        )),
        assistant("Found it."),
    ];
    assert_eq!(group_run(&items, &PathDisplay::VERBATIM), Some(5));
    assert_eq!(
        group_run(&items[1..], &PathDisplay::VERBATIM),
        Some(4),
        "a group can open on an MCP call"
    );
}

#[test]
fn a_group_counts_every_mcp_call_and_each_server_once_in_call_order() {
    let calls = [
        mcp_call("deepwiki", "ask_question", true, "It tunnels."),
        mcp_call("context7", "get-library-docs", true, "docs"),
        mcp_call("deepwiki", "ask_question", true, "It tunnels."),
        mcp_call(
            "deepwiki",
            "read_wiki_structure",
            false,
            "Repository not found",
        ),
        resolved("Read", "a.rs", true),
    ];
    let counts = group_counts(calls.iter(), &[], &PathDisplay::VERBATIM);
    assert_eq!(
        counts,
        GroupCounts {
            mcp_calls: 4,
            mcp_servers: vec!["deepwiki".to_string(), "context7".to_string()],
            mcp_failed: 1,
            reads: 1,
            ..GroupCounts::default()
        },
        "every call counts — the same question asked twice was asked twice — \
         and an MCP failure is no command's"
    );
    let lone = [mcp_call("deepwiki", "ask_question", true, "It tunnels.")];
    assert!(
        !group_counts(lone.iter(), &[], &PathDisplay::VERBATIM).is_empty(),
        "a lone MCP call is something to show"
    );
}

#[test]
fn a_resolved_mcp_call_is_held_in_the_open_group() {
    let mut app = App::new();
    app.start_tool("Read", "a.rs", None);
    app.end_tool("1 a", true);
    app.place_resolved_tool();
    app.start_tool("deepwiki - ask_question (MCP)", ASK, Some(ASK));
    app.end_tool("It tunnels.", true);
    assert_eq!(app.place_resolved_tool(), ToolPlacement::Held);
    app.start_tool("deepwiki - read_wiki_structure (MCP)", ASK, Some(ASK));
    app.end_tool("Repository not found", false);
    assert_eq!(
        app.place_resolved_tool(),
        ToolPlacement::Held,
        "a call that ran and failed joins too"
    );
    assert_eq!(app.tool_group_range(), Some(0..3), "one group, three calls");
}

#[test]
fn a_refused_mcp_call_closes_the_group_ahead_of_its_own_cell() {
    let mut app = App::new();
    app.start_tool("deepwiki - ask_question (MCP)", ASK, Some(ASK));
    app.end_tool("It tunnels.", true);
    app.place_resolved_tool();
    app.start_tool("deepwiki - ask_question (MCP)", ASK, Some(ASK));
    app.reject_tool(
        "User rejected Deepwiki - ask_question (MCP)",
        "The user doesn't want to proceed",
    );
    assert_eq!(
        app.place_resolved_tool(),
        ToolPlacement::Commit { closed: Some(0..1) }
    );
}

#[test]
fn an_mcp_call_on_the_hint_row_keeps_the_clauses() {
    // An MCP call carries no description of its own to stand in for them.
    let mut app = App::new();
    app.begin_stream();
    app.start_tool("deepwiki - ask_question (MCP)", ASK, Some(ASK));
    app.end_tool("It tunnels.", true);
    app.place_resolved_tool();
    assert!(app.group_hint(true).is_some(), "the call is on the row");
    assert_eq!(app.group_headline(true), None);
}

#[test]
fn verbose_output_holds_no_mcp_call() {
    let mut app = App::new();
    app.settings_mut().verbose = true;
    app.start_tool("deepwiki - ask_question (MCP)", ASK, Some(ASK));
    app.end_tool("It tunnels.", true);
    assert_eq!(
        app.place_resolved_tool(),
        ToolPlacement::Commit { closed: None }
    );
}
