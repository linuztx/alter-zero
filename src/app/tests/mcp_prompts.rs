//! The prompts MCP servers offer as slash commands
//! (`docs/extensions/mcp-prompts.md`).

use super::*;
use crate::mcp::{McpPromptArgument, McpPromptInfo, McpPromptServer, McpServerStatus};

fn prompt(name: &str, arguments: &[(&str, bool)]) -> McpPromptInfo {
    McpPromptInfo {
        name: name.to_string(),
        title: None,
        description: format!("What {name} does"),
        arguments: arguments
            .iter()
            .map(|(name, required)| McpPromptArgument {
                name: (*name).to_string(),
                description: String::new(),
                required: *required,
            })
            .collect(),
    }
}

fn server(name: &str, prompts: Vec<McpPromptInfo>) -> McpPromptServer {
    McpPromptServer {
        name: name.to_string(),
        status: McpServerStatus::Connected,
        prompts,
    }
}

/// A server with one prompt of each kind: none of its arguments, a required
/// one, only an optional one.
fn everything() -> McpPromptServer {
    server(
        "everything",
        vec![
            prompt("args-prompt", &[("city", true), ("state", false)]),
            prompt("simple-prompt", &[]),
            prompt("topic-prompt", &[("topic", false)]),
        ],
    )
}

fn app_with(servers: Vec<McpPromptServer>) -> App {
    let mut app = App::new();
    app.set_mcp_prompts(servers);
    app
}

/// `everything` beside `vercel` and its one prompt.
fn prompts_app() -> App {
    app_with(vec![
        everything(),
        server("vercel", vec![prompt("vercel_help", &[])]),
    ])
}

/// The palette's rows for what is typed, by name.
fn rows(app: &App) -> Vec<String> {
    let query = command_query(app.input.text()).expect("a bare /token");
    matching_commands(&app.commands(), query)
        .iter()
        .map(|command| command.name.to_string())
        .collect()
}

/// Type `draft` into an empty box and press Enter.
fn enter(app: &mut App, draft: &str) -> Action {
    type_str(app, draft);
    app.on_key(key(KeyCode::Enter))
}

fn ran(action: Action) -> McpPromptRun {
    match action {
        Action::RunMcpPrompt(run) => run,
        other => panic!("no prompt ran: {other:?}"),
    }
}

/// A run's arguments as `name=value`.
fn given(run: &McpPromptRun) -> Vec<String> {
    run.arguments
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect()
}

/// The band's argument names, the highlighted one marked.
fn band(app: &App) -> Option<Vec<String>> {
    let band = app.prompt_arguments()?;
    Some(
        band.arguments()
            .iter()
            .enumerate()
            .map(|(index, argument)| {
                let mark = if band.selected == index { "→" } else { "" };
                format!("{mark}{}", argument.name)
            })
            .collect(),
    )
}

/// Three arguments and none needed, like Vercel's `get_project_status`.
fn status_app() -> App {
    let arguments = ["projectId", "includeDeployments", "includeDomains"];
    app_with(vec![server(
        "vercel",
        vec![prompt(
            "get_project_status",
            &arguments.map(|name| (name, false)),
        )],
    )])
}

/// The argument the band highlights, and what the box holds after the
/// command with a `|` at the caret.
fn filling(app: &App) -> (String, String) {
    let band = app.prompt_arguments().expect("the band is up");
    let name = band.arguments()[band.selected].name.clone();
    let mut draft = app.input.text().to_string();
    draft.insert(app.input.cursor(), '|');
    let (_, typed) = draft.split_once(' ').expect("a command, then a space");
    (name, typed.to_string())
}

fn is_filling(app: &App, name: &str, typed: &str) {
    assert_eq!(filling(app), (name.to_string(), typed.to_string()));
}

// ===== the palette =====

#[test]
fn every_prompt_is_a_row_after_the_built_in_commands() {
    let app = prompts_app();
    let commands = app.commands();
    let names: Vec<&str> = commands.iter().map(|c| c.name.as_ref()).collect();
    let (built_in, prompts) = names.split_at(COMMANDS.len());
    assert!(
        COMMANDS
            .iter()
            .map(|c| c.name.as_ref())
            .eq(built_in.iter().copied())
    );
    assert_eq!(
        prompts,
        [
            "everything:args-prompt",
            "everything:simple-prompt",
            "everything:topic-prompt",
            "vercel:vercel_help",
        ]
    );
    let help = commands.last().unwrap();
    assert_eq!(help.description, "What vercel_help does");
    assert!(matches!(&help.effect, CommandEffect::McpPrompt(c) if c.server == "vercel"));
}

#[test]
fn a_prompt_is_found_by_its_whole_name_or_its_own() {
    for (typed, expected) in [
        ("/vercel", vec!["vercel:vercel_help"]),
        ("/VERCEL:V", vec!["vercel:vercel_help"]),
        ("/simple", vec!["everything:simple-prompt"]),
        ("/Topic-P", vec!["everything:topic-prompt"]),
        // Not from its middle: a letter or two would list everything.
        ("/prompt", vec![]),
    ] {
        let mut app = prompts_app();
        type_str(&mut app, typed);
        assert_eq!(rows(&app), expected, "{typed}");
    }
}

#[test]
fn a_built_in_stays_ahead_of_every_prompt() {
    let mut app = app_with(vec![server(
        "compass",
        vec![prompt("compact", &[]), prompt("clear", &[])],
    )]);
    type_str(&mut app, "/c");
    let listed = rows(&app);
    let built_in = listed.iter().filter(|name| !name.contains(':')).count();
    assert!(built_in > 1, "{listed:?}");
    assert_eq!(listed[built_in..], ["compass:compact", "compass:clear"]);
    app.input.clear();
    // The name typed whole is still the app's own command.
    type_str(&mut app, "/clear");
    assert_eq!(rows(&app), ["clear", "compass:clear"]);
}

#[test]
fn a_slash_in_a_prompts_name_is_part_of_it() {
    // A second `/` makes a path of any other draft (`/etc/hosts`).
    let mut app = app_with(vec![server("notes", vec![prompt("daily/plan", &[])])]);
    type_str(&mut app, "/notes:daily/p");
    assert!(app.command_menu.is_some());
    assert_eq!(rows(&app), ["notes:daily/plan"]);
}

#[test]
fn a_name_typed_whole_is_highlighted_first() {
    let mut app = app_with(vec![server(
        "s",
        vec![prompt("plan-week", &[]), prompt("Plan", &[])],
    )]);
    for (typed, expected) in [
        ("/s:pla", ["s:plan-week", "s:Plan"]),
        ("/s:plan", ["s:Plan", "s:plan-week"]),
        ("/plan", ["s:Plan", "s:plan-week"]),
    ] {
        type_str(&mut app, typed);
        assert_eq!(rows(&app), expected, "{typed}");
        app.on_key(ctrl('c'));
    }
    assert_eq!(ran(enter(&mut app, "/s:plan")).command.prompt.name, "Plan");
}

#[test]
fn enter_on_a_row_runs_a_prompt_that_needs_nothing() {
    for typed in ["/ver", "/simple", "/topic"] {
        let mut app = prompts_app();
        let run = ran(enter(&mut app, typed));
        assert_eq!(run.text, format!("/{}", run.command.name));
        assert!(run.arguments.is_empty());
        assert!(app.input.is_empty() && app.command_menu.is_none());
        // What ran is what ↑ brings back, not the letters that found it.
        app.on_key(key(KeyCode::Up));
        assert_eq!(app.input.text(), run.text);
    }
}

#[test]
fn enter_on_a_prompt_that_needs_an_argument_writes_it_into_the_box() {
    let mut app = prompts_app();
    assert_eq!(enter(&mut app, "/args"), Action::None);
    assert_eq!(app.input.text(), "/everything:args-prompt ");
    assert_eq!(app.input.cursor(), app.input.text().len());
    assert!(app.command_menu.is_none());
    assert_eq!(band(&app).unwrap(), ["→city", "state"]);
    let run = ran(enter(&mut app, "Paris"));
    assert_eq!(run.text, "/everything:args-prompt Paris");
    assert_eq!(given(&run), ["city=Paris"]);
}

#[test]
fn tab_writes_in_any_prompt_that_takes_an_argument() {
    for (typed, filled) in [
        ("/args", "/everything:args-prompt "),
        ("/topic", "/everything:topic-prompt "),
    ] {
        let mut app = prompts_app();
        type_str(&mut app, typed);
        assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
        assert_eq!(app.input.text(), filled);
    }
    // One that takes none has nothing to write, so it runs.
    let mut app = prompts_app();
    type_str(&mut app, "/simple");
    ran(app.on_key(key(KeyCode::Tab)));
}

#[test]
fn an_open_palette_follows_the_servers() {
    let mut app = app_with(vec![everything()]);
    type_str(&mut app, "/everything");
    app.on_key(key(KeyCode::Down));
    let highlighted = |app: &App| app.highlighted_command().map(|c| c.name.into_owned());
    assert_eq!(highlighted(&app).unwrap(), "everything:simple-prompt");
    // Another server's rows land above it: Enter still runs the row that
    // was highlighted.
    app.set_mcp_prompts(vec![
        server("everything-else", vec![prompt("one", &[])]),
        everything(),
    ]);
    assert_eq!(highlighted(&app).unwrap(), "everything:simple-prompt");
    // Its server goes, and the highlight stays on a row there is.
    app.set_mcp_prompts(vec![server("everything-else", vec![prompt("one", &[])])]);
    assert_eq!(highlighted(&app).unwrap(), "everything-else:one");
    app.set_mcp_prompts(Vec::new());
    assert_eq!(highlighted(&app), None);
}

/// A server whose prompts are called `names`, each needing one argument.
fn asking(names: &[&str]) -> Vec<McpPromptServer> {
    let prompts = names.iter().map(|name| prompt(name, &[("topic", true)]));
    vec![server("s", prompts.collect())]
}

#[test]
fn a_changed_list_keeps_the_highlight_on_its_prompt() {
    let mut app = app_with(asking(&["a_b"]));
    type_str(&mut app, "/s:a");
    // One that reads the same as a command, listed ahead of it.
    app.set_mcp_prompts(asking(&["a b", "a_b"]));
    app.on_key(key(KeyCode::Enter));
    type_str(&mut app, "tides");
    let run = ran(app.on_key(key(KeyCode::Enter)));
    assert_eq!(run.command.prompt.name, "a_b");
}

#[test]
fn a_changed_list_keeps_the_command_in_the_box_on_its_prompt() {
    let mut app = app_with(asking(&["a_b"]));
    type_str(&mut app, "/s:a");
    app.on_key(key(KeyCode::Enter));
    type_str(&mut app, "tides");
    app.set_mcp_prompts(asking(&["a b", "a_b"]));
    let run = ran(app.on_key(key(KeyCode::Enter)));
    assert_eq!(run.command.prompt.name, "a_b");
}

// ===== typing a command =====

#[test]
fn a_typed_command_runs_with_what_follows_it() {
    for (typed, text, arguments) in [
        (
            "/everything:args-prompt Paris",
            "/everything:args-prompt Paris",
            vec!["city=Paris"],
        ),
        // The name as the server has it, however it was typed.
        (
            "/EveryThing:Args-Prompt  \"New York\" TX or so ",
            "/everything:args-prompt  \"New York\" TX or so",
            vec!["city=New York", "state=TX or so"],
        ),
        (
            "/everything:topic-prompt how do I deploy this?",
            "/everything:topic-prompt how do I deploy this?",
            vec!["topic=how do I deploy this?"],
        ),
        (
            "/everything:topic-prompt ",
            "/everything:topic-prompt",
            vec![],
        ),
        // A prompt with no arguments keeps the words: the model reads them.
        (
            "/vercel:vercel_help for a Rust app",
            "/vercel:vercel_help for a Rust app",
            vec![],
        ),
    ] {
        let mut app = prompts_app();
        let run = ran(enter(&mut app, typed));
        assert_eq!(run.text, text);
        assert_eq!(given(&run), arguments, "{typed}");
        assert!(app.input.is_empty());
        app.on_key(key(KeyCode::Up));
        assert_eq!(app.input.text(), text);
    }
}

#[test]
fn a_dismissed_palette_still_runs_the_name_in_the_box() {
    let mut app = prompts_app();
    type_str(&mut app, "/vercel:vercel_help");
    app.on_key(key(KeyCode::Esc));
    assert!(app.command_menu.is_none());
    ran(app.on_key(key(KeyCode::Enter)));
}

#[test]
fn a_missing_argument_is_named_and_the_command_stays() {
    let mut app = app_with(vec![server(
        "s",
        vec![prompt("p", &[("a", true), ("b", true), ("c", false)])],
    )]);
    for (typed, notice) in [
        ("/s:p ", "Missing arguments: a, b"),
        ("/s:p one", "Missing argument: b"),
        ("/s:p c=x", "Missing arguments: a, b"),
    ] {
        assert_eq!(
            enter(&mut app, typed),
            Action::Toast(notice.to_string()),
            "{typed}"
        );
        assert_eq!(app.input.text(), typed);
        app.on_key(ctrl('c'));
    }
}

#[test]
fn a_prompt_that_runs_takes_down_the_toast_that_said_it_couldnt() {
    let refused = |app: &mut App, typed: &str, by: KeyCode| {
        type_str(app, typed);
        match app.on_key(key(by)) {
            Action::Toast(why) => app.show_toast(why, ToastKind::Info),
            other => panic!("{typed} was not refused: {other:?}"),
        }
    };
    // An argument it lacked.
    let mut app = prompts_app();
    refused(&mut app, "/everything:args-prompt ", KeyCode::Enter);
    ran(enter(&mut app, "Paris"));
    assert!(app.toast().is_none(), "it has its city now");

    // A turn in its way, for a row of the palette and for a typed command.
    for (typed, by) in [
        ("/vercel:vercel_help", KeyCode::Enter),
        ("/everything:args-prompt Paris", KeyCode::Enter),
        ("/everything:args-prompt Paris", KeyCode::Tab),
    ] {
        let mut app = prompts_app();
        app.begin_stream();
        refused(&mut app, typed, by);
        app.finish_stream();
        app.end_turn(0);
        ran(enter(&mut app, ""));
        assert!(app.toast().is_none(), "{typed}: the turn is over");
    }

    // A server that was still connecting.
    let mut app = app_with(vec![McpPromptServer {
        status: McpServerStatus::Pending,
        ..server("vercel", Vec::new())
    }]);
    refused(&mut app, "/vercel:vercel_help", KeyCode::Enter);
    app.set_mcp_prompts(vec![server("vercel", vec![prompt("vercel_help", &[])])]);
    ran(enter(&mut app, ""));
    assert!(app.toast().is_none(), "it is connected");

    // Another command's toast is not this one's to take down.
    app.show_toast(COPY_OK_NOTICE, ToastKind::Info);
    ran(enter(&mut app, "/vercel:vercel_help"));
    assert_eq!(app.toast().unwrap().text, COPY_OK_NOTICE);
}

#[test]
fn a_command_its_server_cant_run_says_why_and_stays() {
    let down = |name: &str, status: McpServerStatus| McpPromptServer {
        name: name.to_string(),
        status,
        prompts: Vec::new(),
    };
    let mut app = app_with(vec![
        everything(),
        down("vercel", McpServerStatus::NeedsAuth),
        down("slow", McpServerStatus::Pending),
    ]);
    for (typed, notice) in [
        // As a bare word, where the palette has no row to run…
        ("/vercel:help", "vercel needs authentication — /mcp"),
        ("/everything:nope", "everything has no prompt named nope"),
        // …and with arguments, where there is no palette.
        ("/slow:help me", "slow is still connecting"),
        (
            "/everything:nope please",
            "everything has no prompt named nope",
        ),
    ] {
        assert_eq!(
            enter(&mut app, typed),
            Action::Toast(notice.to_string()),
            "{typed}"
        );
        assert_eq!(app.input.text(), typed);
        app.on_key(ctrl('c'));
    }
}

#[test]
fn a_running_turn_takes_no_prompt_by_any_key() {
    let busy = "/everything:args-prompt is disabled while a task is in progress";
    for press in [KeyCode::Enter, KeyCode::Tab] {
        let mut app = prompts_app();
        app.begin_stream();
        type_str(&mut app, "/everything:args-prompt Paris");
        assert_eq!(app.on_key(key(press)), Action::Toast(busy.to_string()));
        assert_eq!(app.input.text(), "/everything:args-prompt Paris");
        assert!(app.queued.is_empty() && app.steered.is_empty());
    }
    // On a row too, and the palette stays as it was.
    let mut app = prompts_app();
    app.begin_stream();
    assert_eq!(
        enter(&mut app, "/ver"),
        Action::Toast("/vercel:vercel_help is disabled while a task is in progress".to_string())
    );
    assert_eq!(app.input.text(), "/ver");
    assert!(app.command_menu.is_some());
    // Writing one in runs nothing, so that goes on.
    app.on_key(ctrl('c'));
    assert_eq!(enter(&mut app, "/args"), Action::None);
    assert_eq!(app.input.text(), "/everything:args-prompt ");
}

#[test]
fn an_agents_session_has_no_prompts_and_says_where_they_run() {
    let mut app = prompts_app();
    app.agent_view = Some("a1".to_string());
    assert_eq!(
        app.commands().len(),
        COMMANDS.len() - 2,
        "/goal's rule, and /recap's"
    );
    let elsewhere = Action::Toast(PROMPT_AGENT_VIEW_NOTICE.to_string());
    for typed in ["/vercel:vercel_help", "/everything:args-prompt Paris"] {
        assert_eq!(enter(&mut app, typed), elsewhere, "{typed}");
        assert_eq!(app.input.text(), typed);
        assert!(band(&app).is_none());
        app.input.clear();
    }
}

#[test]
fn only_a_servers_name_makes_it_a_command() {
    let mut app = prompts_app();
    for typed in [
        "/home/me/notes is broken",
        "/unknown:thing do it",
        "/vercel help me",
        "see /vercel:vercel_help for more",
    ] {
        assert_eq!(enter(&mut app, typed), Action::Submit(typed.to_string()));
    }
    // A `!` command is the shell's, whatever it looks like.
    assert_eq!(
        enter(&mut app, "!/vercel:vercel_help x"),
        Action::RunShell("/vercel:vercel_help x".to_string())
    );
}

#[test]
fn shift_enter_starts_a_line_of_the_arguments() {
    let mut app = prompts_app();
    type_str(&mut app, "/everything:topic-prompt");
    assert!(app.command_menu.is_some());
    assert_eq!(app.on_key(alt(KeyCode::Enter)), Action::None);
    let run = ran(enter(&mut app, "one\ntwo"));
    assert_eq!(given(&run), ["topic=one\ntwo"]);
    assert_eq!(run.text, "/everything:topic-prompt\none\ntwo");
}

#[test]
fn a_paste_counts_as_its_text_and_a_picture_goes_along() {
    let mut app = prompts_app();
    type_str(&mut app, "/everything:topic-prompt ");
    let body = "line of a log\n".repeat(200);
    app.on_paste(&body);
    assert_eq!(app.pasted.len(), 1, "a placeholder in the box");
    app.attach_image(PathBuf::from("shot.png"));
    let run = ran(app.on_key(key(KeyCode::Enter)));
    assert_eq!(run.arguments.len(), 1);
    assert!(
        run.arguments[0]
            .1
            .starts_with("line of a log\nline of a log")
    );
    assert!(run.text.contains(body.trim_end()));
    let images = app.take_submission_images();
    assert_eq!(
        images,
        [("[Image #1]".to_string(), PathBuf::from("shot.png"))]
    );
    assert!(app.take_discarded_images().is_empty());
}

#[test]
fn a_typed_secret_is_masked_in_the_command_and_its_arguments() {
    use crate::secrets::{SecretDraft, SecretRegistry, SecretStore, SecretValue};
    let mut store = SecretStore::new();
    store
        .apply(&SecretDraft {
            original: None,
            name: "TOKEN".into(),
            value: Some(SecretValue::new("typed private value")),
            context: String::new(),
        })
        .unwrap();
    let mut app = prompts_app();
    app.set_secret_redactor(SecretRegistry::new(store).redactor());
    // Two words of the value would be two arguments; its placeholder is one.
    let run = ran(enter(
        &mut app,
        "/everything:args-prompt typed private value",
    ));
    assert_eq!(run.text, "/everything:args-prompt <secret:TOKEN>");
    assert_eq!(given(&run), ["city=<secret:TOKEN>"]);
    assert_eq!(app.take_masked_secrets(), ["TOKEN"]);
}

// ===== beside the skills (docs/input/slash-skills.md) =====

/// `vercel`'s prompts beside `skills`.
fn app_with_both(skills: Vec<SkillMetadata>) -> App {
    let mut app = app_with(vec![server(
        "vercel",
        vec![
            prompt("deploy", &[("target", false)]),
            prompt("vercel_help", &[]),
        ],
    )]);
    app.set_skills(skills);
    app
}

#[test]
fn the_prompts_list_after_the_skills() {
    // A server connects, and changes its list, while the palette is open:
    // its rows come last, where they move no other.
    let mut app = app_with_both(vec![skill("vercel-notes", "House rules")]);
    type_str(&mut app, "/vercel");
    assert_eq!(
        rows(&app),
        ["vercel-notes", "vercel:deploy", "vercel:vercel_help"]
    );
}

#[test]
fn a_skill_keeps_its_name_over_a_servers_prompt() {
    // What a server offers changes while the app runs, and what a message
    // does must not. A plugin's skill and a server's prompt are both named
    // for whose they are, so the two can meet.
    let mut app = app_with_both(vec![skill("vercel:deploy", "Ship it")]);
    type_str(&mut app, "/vercel:deploy");
    assert_eq!(rows(&app), ["vercel:deploy"], "one row for the name");
    assert_eq!(
        app.highlighted_command().map(|row| row.effect),
        Some(CommandEffect::Skill)
    );
    type_str(&mut app, " the site");
    assert_eq!(band(&app), None, "a message has no arguments to name");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Submit("/vercel:deploy the site".to_string())
    );

    // Like any message it waits its turn behind one that is running.
    app.begin_stream();
    type_str(&mut app, "/vercel:deploy the site");
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert_eq!(app.queued.len(), 1);
}

#[test]
fn a_skill_named_after_a_server_is_no_prompt_it_lacks() {
    let mut app = app_with_both(vec![skill("vercel:logs", "Read the logs")]);
    assert_eq!(
        enter(&mut app, "/vercel:logs of today"),
        Action::Submit("/vercel:logs of today".to_string())
    );
}

#[test]
fn a_skill_the_user_cant_start_leaves_a_prompt_its_name() {
    let mut app = app_with_both(vec![models_skill("vercel:deploy")]);
    let run = ran(enter(&mut app, "/vercel:deploy preview"));
    assert_eq!(run.command.name, "vercel:deploy");
    assert_eq!(given(&run), ["target=preview"]);
}

// ===== the band that names the arguments =====

#[test]
fn the_band_names_the_arguments_and_follows_the_caret() {
    let mut app = prompts_app();
    type_str(&mut app, "/everything:args-prompt");
    assert!(band(&app).is_none(), "the palette is still up");
    type_str(&mut app, " ");
    assert_eq!(band(&app).unwrap(), ["→city", "state"]);
    type_str(&mut app, "Paris");
    assert_eq!(band(&app).unwrap(), ["→city", "state"]);
    type_str(&mut app, " ");
    assert_eq!(band(&app).unwrap(), ["city", "→state"]);
    for _ in 0..3 {
        app.on_key(key(KeyCode::Left));
    }
    assert_eq!(band(&app).unwrap(), ["→city", "state"]);
    // Back in the name there is no argument to name.
    app.on_key(key(KeyCode::Home));
    assert!(band(&app).is_none());
    // Nor for a prompt that takes none.
    app.on_key(ctrl('c'));
    type_str(&mut app, "/vercel:vercel_help now");
    assert!(band(&app).is_none());
}

#[test]
fn esc_puts_the_band_away_until_the_next_edit() {
    let mut app = prompts_app();
    app.begin_stream();
    type_str(&mut app, "/everything:args-prompt P");
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(band(&app).is_none());
    // The arrows are the box's again.
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.input.cursor(), 0);
    app.on_key(key(KeyCode::End));
    // The next one means what it always does.
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::Interrupt);
    type_str(&mut app, "a");
    assert_eq!(band(&app).unwrap(), ["→city", "state"]);
}

#[test]
fn the_arrows_go_round_the_arguments() {
    let mut app = status_app();
    type_str(&mut app, "/vercel:get_project_status ");
    is_filling(&app, "projectId", "|");
    for (press, name, typed) in [
        (
            key(KeyCode::Down),
            "includeDeployments",
            "includeDeployments=|",
        ),
        (key(KeyCode::Down), "includeDomains", "includeDomains=|"),
        // Round to the first, where a word needs no name and the box is as
        // it was.
        (key(KeyCode::Down), "projectId", "|"),
        (key(KeyCode::Up), "includeDomains", "includeDomains=|"),
        (ctrl('p'), "includeDeployments", "includeDeployments=|"),
        (ctrl('n'), "includeDomains", "includeDomains=|"),
    ] {
        assert_eq!(app.on_key(press), Action::None);
        is_filling(&app, name, typed);
    }
    // What is typed next is the highlighted one's.
    type_str(&mut app, "true");
    let run = ran(app.on_key(key(KeyCode::Enter)));
    assert_eq!(given(&run), ["includeDomains=true"]);
}

#[test]
fn the_arrows_reach_what_was_typed_and_keep_it() {
    let mut app = status_app();
    type_str(&mut app, "/vercel:get_project_status blog");
    // The next one in order needs only a space.
    app.on_key(key(KeyCode::Down));
    is_filling(&app, "includeDeployments", "blog |");
    type_str(&mut app, "true");
    app.on_key(key(KeyCode::Up));
    is_filling(&app, "projectId", "blog| true");
    type_str(&mut app, "-2");
    app.on_key(key(KeyCode::Up));
    is_filling(&app, "includeDomains", "blog-2 true |");
    app.on_key(key(KeyCode::Up));
    is_filling(&app, "includeDeployments", "blog-2 true| ");
    let run = ran(app.on_key(key(KeyCode::Enter)));
    assert_eq!(given(&run), ["projectId=blog-2", "includeDeployments=true"]);
}

#[test]
fn the_arrows_stop_inside_a_values_quotes() {
    let mut app = prompts_app();
    type_str(
        &mut app,
        "/everything:args-prompt \"New York\" \"Lone Star\"",
    );
    app.on_key(key(KeyCode::Up));
    is_filling(&app, "city", "\"New York|\" \"Lone Star\"");
    type_str(&mut app, "!");
    app.on_key(key(KeyCode::Down));
    is_filling(&app, "state", "\"New York!\" \"Lone Star|\"");
    type_str(&mut app, "s");
    let run = ran(app.on_key(key(KeyCode::Enter)));
    assert_eq!(given(&run), ["city=New York!", "state=Lone Stars"]);
}

#[test]
fn a_value_of_several_rows_is_moved_through_first() {
    let mut app = prompts_app();
    type_str(&mut app, "/everything:args-prompt Paris a");
    for line in ["bc", "de"] {
        app.on_key(alt(KeyCode::Enter));
        type_str(&mut app, line);
    }
    app.on_key(key(KeyCode::Left));
    is_filling(&app, "state", "Paris a\nbc\nd|e");
    app.on_key(key(KeyCode::Up));
    is_filling(&app, "state", "Paris a\nb|c\nde");
    // The row above is not all the state's, so the city is next.
    app.on_key(key(KeyCode::Up));
    is_filling(&app, "city", "Paris| a\nbc\nde");
    app.on_key(key(KeyCode::Down));
    is_filling(&app, "state", "Paris a\nbc\nde|");
    // On its last row ↓ leaves at once, wherever in it the caret is.
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Down));
    is_filling(&app, "city", "Paris| a\nbc\nde");
    // Rows the box wraps count too, once it has been drawn.
    app.on_key(key(KeyCode::Down));
    let rows = app.input.wrapped_rows(30).len();
    assert_eq!(rows, 4, "the command's own row wraps");
    app.on_key(key(KeyCode::Up));
    is_filling(&app, "state", "Paris a\nbc|\nde");
}

#[test]
fn the_arrows_leave_a_lone_argument_alone() {
    let mut app = prompts_app();
    type_str(&mut app, "/everything:topic-prompt how so");
    app.on_key(key(KeyCode::Left));
    for code in [KeyCode::Up, KeyCode::Down] {
        assert_eq!(app.on_key(key(code)), Action::None);
        is_filling(&app, "topic", "how s|o");
    }
}

#[test]
fn a_recalled_command_is_browsed_past_until_the_arrows_are_the_bands() {
    let mut app = prompts_app();
    submit(&mut app, "earlier message");
    type_str(&mut app, "/everything:args-prompt Paris TX");
    app.on_key(ctrl('c'));
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.input.text(), "/everything:args-prompt Paris TX");
    assert!(band(&app).is_none());
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.input.text(), "earlier message");
    // A step into it makes it a draft, back at its end too.
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Left));
    is_filling(&app, "state", "Paris T|X");
    app.on_key(key(KeyCode::Up));
    app.on_key(key(KeyCode::Up));
    is_filling(&app, "state", "Paris TX|");
}

#[test]
fn the_arrows_never_stop_inside_a_paste() {
    let mut app = status_app();
    let paste = format!("{} end", "word ".repeat(300));
    type_str(&mut app, "/vercel:get_project_status ");
    app.on_paste(&paste);
    let draft = app.input.text().to_string();
    assert!(!draft.contains("word"), "a placeholder: {draft}");
    // Its text is every argument's, and only its two ends can be typed at.
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.input.text(), draft);
    is_filling(
        &app,
        "projectId",
        &format!("|{}", &draft["/vercel:get_project_status ".len()..]),
    );
    type_str(&mut app, "first ");
    let run = ran(app.on_key(key(KeyCode::Enter)));
    assert!(
        run.text.ends_with(" end"),
        "the paste is whole: {}",
        run.text
    );
    assert_eq!(given(&run)[0], "projectId=first");
    // After its name, where it has one, or the name would be changed.
    type_str(&mut app, "/vercel:get_project_status projectId=");
    app.on_paste(&paste);
    app.on_key(key(KeyCode::Up));
    type_str(&mut app, "x");
    let run = ran(app.on_key(key(KeyCode::Enter)));
    assert_eq!(given(&run)[0], "projectId=xword");
}

#[test]
fn a_name_with_nothing_after_it_is_not_sent() {
    let mut app = status_app();
    type_str(&mut app, "/vercel:get_project_status ");
    app.on_key(key(KeyCode::Down));
    // Enter here may be meant to choose the argument, not to go without it.
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast("Missing value: includeDeployments".to_string())
    );
    is_filling(&app, "includeDeployments", "includeDeployments=|");
    // Nothing, said outright, is a value.
    type_str(&mut app, "\"\"");
    let run = ran(app.on_key(key(KeyCode::Enter)));
    assert_eq!(given(&run), ["includeDeployments="]);
}

#[test]
fn a_mention_takes_the_bands_place() {
    let mut app = prompts_app();
    type_str(&mut app, "/everything:args-prompt @sr");
    assert!(app.file_search.is_some());
    assert!(band(&app).is_none());
    app.on_key(key(KeyCode::Esc));
    assert_eq!(band(&app).unwrap(), ["→city", "state"]);
}

#[test]
fn the_band_goes_with_its_server() {
    let mut app = prompts_app();
    type_str(&mut app, "/everything:args-prompt ");
    assert!(band(&app).is_some());
    app.set_mcp_prompts(Vec::new());
    assert!(band(&app).is_none());
    app.set_mcp_prompts(vec![everything()]);
    assert!(band(&app).is_some(), "and comes back with it");
}

// ===== the turn =====

/// `text`'s command run as the boundary runs it: the message recorded, the
/// turn open, the prompt on its way.
fn loading(text: &str) -> (App, std::sync::Arc<crate::mcp::McpPromptCommand>) {
    let mut app = prompts_app();
    let run = ran(enter(&mut app, text));
    app.record_user_message(&run.text);
    app.begin_stream();
    app.begin_prompt_load(&run.command.server);
    (app, run.command)
}

/// What history holds, one line an item.
fn recorded(app: &App) -> Vec<String> {
    app.history
        .iter()
        .map(|item| match item {
            HistoryItem::Message(m) => format!("{:?}: {}", m.role, m.text),
            HistoryItem::HookNote(note) => format!("note: {}", note.label),
            other => format!("{other:?}"),
        })
        .collect()
}

const COMMAND: &str = "/everything:args-prompt Paris";

#[test]
fn a_prompts_text_is_recorded_beside_its_command() {
    let (mut app, command) = loading(COMMAND);
    assert_eq!(app.loading_prompt(), Some("everything"));
    let before = app.status.as_ref().unwrap().tokens;
    let block = app.record_prompt(&command, "What's weather in Paris?");
    assert_eq!(
        block,
        "<mcp_prompt server=\"everything\" name=\"args-prompt\">\n\
         What's weather in Paris?\n</mcp_prompt>"
    );
    assert_eq!(app.loading_prompt(), None);
    assert_eq!(
        recorded(&app),
        [
            "User: /everything:args-prompt Paris",
            "note: /everything:args-prompt (MCP)",
        ]
    );
    let HistoryItem::HookNote(note) = &app.history[1] else {
        panic!("no note");
    };
    assert_eq!(note.text, block);
    assert!(note.has_cell(), "it has a row of its own");
    let status = app.status.as_ref().unwrap();
    assert!(status.tokens > before, "it counts as what went up");
    assert_eq!(status.arrow, TokenArrow::Up);
}

#[test]
fn esc_before_the_reply_takes_the_command_back_whole() {
    for arrived in [false, true] {
        let (mut app, command) = loading(COMMAND);
        if arrived {
            app.record_prompt(&command, "What's weather in Paris?");
        }
        let generation = app.history_generation();
        assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
        assert!(app.history.is_empty(), "{:?}", recorded(&app));
        assert!(app.history_generation() > generation);
        assert_eq!(app.input.text(), COMMAND);
        assert_eq!(app.loading_prompt(), None);
        assert_eq!(given(&ran(app.on_key(key(KeyCode::Enter)))), ["city=Paris"]);
    }
}

#[test]
fn esc_after_the_reply_began_keeps_the_prompt() {
    let (mut app, command) = loading(COMMAND);
    app.record_prompt(&command, "What's weather in Paris?");
    app.push_chunk("It is");
    assert!(matches!(
        app.interrupt_turn(1),
        Some(InterruptedTurn::Kept { .. })
    ));
    assert_eq!(app.history.len(), 4, "{:?}", recorded(&app));
}

#[test]
fn a_hook_that_refuses_the_command_takes_its_text_too() {
    let (mut app, command) = loading(COMMAND);
    app.record_prompt(&command, "What's weather in Paris?");
    app.record_hook_note("SessionStart hook", "the build id is ZX-4417", None);
    assert!(app.block_prompt("no weather"));
    assert_eq!(
        recorded(&app),
        [
            "note: SessionStart hook",
            "Error: Prompt blocked by UserPromptSubmit hook: no weather",
        ]
    );
    assert_eq!(app.input.text(), COMMAND);
}

#[test]
fn a_prompt_that_fails_to_load_returns_the_command_and_says_why() {
    let (mut app, command) = loading(COMMAND);
    // Typed while it loaded: ↑ has it, like any draft something displaced.
    type_str(&mut app, "and Rome");
    assert!(app.fail_prompt(&command, "Invalid arguments for prompt args-prompt"));
    assert_eq!(
        recorded(&app),
        ["Error: Failed to load /everything:args-prompt: \
             Invalid arguments for prompt args-prompt"]
    );
    assert_eq!(app.input.text(), COMMAND);
    assert_eq!(app.input_history.up().as_deref(), Some("and Rome"));
    assert!(!app.turn_active() && !app.is_streaming());
    assert_eq!(app.loading_prompt(), None);
    // An answer that comes after the turn is over changes nothing.
    assert!(!app.fail_prompt(&command, "late"));
    assert_eq!(app.history.len(), 1);
}

#[test]
fn a_loading_prompt_never_outlives_its_turn() {
    let ends: [fn(&mut App); 2] = [
        |app| {
            app.interrupt_turn(0);
        },
        App::clear_conversation,
    ];
    let next: [fn(&mut App); 3] = [
        App::begin_stream,
        |app| app.begin_compact(false),
        |app| app.begin_shell("ls"),
    ];
    for end in ends {
        for begin in next {
            let (mut app, _) = loading(COMMAND);
            end(&mut app);
            begin(&mut app);
            assert_eq!(app.loading_prompt(), None);
        }
    }
}

#[test]
fn esc_while_loading_takes_the_command_back_whatever_came_after_it() {
    // Kept, the command would reach the model as chat, without its text.
    let (mut app, _) = loading(COMMAND);
    assert!(matches!(enter(&mut app, "and Rome"), Action::Steer(_)));
    type_str(&mut app, "then Oslo");
    app.on_key(key(KeyCode::Tab));
    app.record_message(Role::Error, "Failed to paste image: no image");
    type_str(&mut app, "a draft");
    assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
    assert_eq!(recorded(&app), ["Error: Failed to paste image: no image"]);
    assert_eq!(app.input.text(), COMMAND);
    assert_eq!(app.input_history.up().as_deref(), Some("a draft"));
    // What was sent behind it goes out on its own, as after a failed load.
    assert_eq!(app.steered, ["and Rome"]);
    assert_eq!(app.queued.len(), 1);
}

#[test]
fn a_command_is_taken_back_from_under_what_was_noted_meanwhile() {
    for arrived in [false, true] {
        let (mut app, command) = loading(COMMAND);
        app.record_message(Role::Error, "Failed to paste image: no image");
        app.record_message(Role::System, "! needs a command");
        let why = if arrived {
            app.record_prompt(&command, "What's weather in Paris?");
            assert!(app.block_prompt("no weather"));
            "Prompt blocked by UserPromptSubmit hook: no weather"
        } else {
            assert!(app.fail_prompt(&command, "no such city"));
            "Failed to load /everything:args-prompt: no such city"
        };
        assert_eq!(
            recorded(&app),
            [
                "Error: Failed to paste image: no image".to_string(),
                "System: ! needs a command".to_string(),
                format!("Error: {why}"),
            ]
        );
        assert_eq!(app.input.text(), COMMAND);
    }
}

/// A command sent with a picture, and typed while it loads: a draft with a
/// picture of its own and a paste long enough to collapse. Returns the draft
/// as ↑ brings it back.
fn drafting_while_loading() -> (App, std::sync::Arc<crate::mcp::McpPromptCommand>, String) {
    let mut app = prompts_app();
    type_str(&mut app, COMMAND);
    type_str(&mut app, " ");
    app.attach_image("sent.png".into());
    let run = ran(app.on_key(key(KeyCode::Enter)));
    let images = app.take_submission_images();
    app.record_user_message_with_images(
        &run.text,
        images.into_iter().map(|(_, path)| path).collect(),
    );
    app.begin_stream();
    app.begin_prompt_load(&run.command.server);
    let paste = "x".repeat(crate::paste::LARGE_PASTE_CHAR_THRESHOLD + 1);
    app.on_paste(&paste);
    app.attach_image("draft.png".into());
    (app, run.command, format!("{paste}[Image #1]"))
}

/// The box holds the command and its picture again, and the draft it
/// displaced is a recall away, its paste whole and its picture let go.
fn assert_returned(app: &mut App, draft: &str) {
    assert_eq!(app.input.text(), format!("{COMMAND} [Image #1]"));
    assert_eq!(app.images, [("[Image #1]".into(), "sent.png".into())]);
    assert_eq!(
        app.take_discarded_images(),
        [std::path::PathBuf::from("draft.png")],
        "the draft's own picture"
    );
    assert_eq!(app.input_history.up().as_deref(), Some(draft));
}

#[test]
fn a_command_returns_to_the_draft_an_open_question_keeps() {
    use crate::permission::{PermissionDecision, PermissionKind, PermissionRequest};
    let (mut app, command, draft) = drafting_while_loading();
    app.open_permission(PermissionRequest {
        id: "p1".into(),
        kind: PermissionKind::Bash,
        target: "make".into(),
        body: String::new(),
        detail: None,
        agent: None,
        agent_id: None,
        check_failure: None,
    });
    app.on_key(key(KeyCode::Tab));
    type_str(&mut app, "not this one");
    assert!(app.fail_prompt(&command, "no such city"));
    assert_eq!(app.input.text(), "not this one", "the answer under way");
    let Action::ResolvePermission { decision, .. } = app.on_key(key(KeyCode::Enter)) else {
        panic!("not answered");
    };
    assert_eq!(
        decision,
        PermissionDecision::Deny(Some("not this one".into()))
    );
    assert_returned(&mut app, &draft);
}

#[test]
fn a_command_returns_to_the_draft_the_ask_modal_keeps() {
    use crate::ask::{AskDecision, AskOption, AskQuestion, AskRequest};
    let option = |label: &str| AskOption {
        label: label.into(),
        description: String::new(),
        preview: None,
    };
    let (mut app, command, draft) = drafting_while_loading();
    app.open_ask(AskRequest {
        id: "a1".into(),
        questions: vec![AskQuestion {
            question: "Which city?".into(),
            header: "City".into(),
            options: vec![option("Rome"), option("Oslo")],
            multi_select: false,
        }],
    });
    // The Other field, with a paste that collapses in it too.
    app.on_key(key(KeyCode::Up));
    app.on_key(key(KeyCode::Up));
    app.on_key(key(KeyCode::Enter));
    let answer = "y".repeat(crate::paste::LARGE_PASTE_CHAR_THRESHOLD + 2);
    app.paste_into_ask(&answer);
    assert!(app.fail_prompt(&command, "no such city"));
    let Action::ResolveAsk {
        decision: AskDecision::Submitted(answers),
        ..
    } = app.on_key(key(KeyCode::Enter))
    else {
        panic!("not answered");
    };
    assert_eq!(answers[0].labels, [answer]);
    assert_returned(&mut app, &draft);
}

#[test]
fn a_command_that_returns_ends_a_history_search() {
    let (mut app, command, draft) = drafting_while_loading();
    app.on_key(ctrl('r'));
    type_str(&mut app, "every");
    assert!(app.fail_prompt(&command, "no such city"));
    assert!(app.history_search.is_none());
    assert_returned(&mut app, &draft);
}
