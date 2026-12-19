//! The slash-command palette and its effects (`/clear`, `/copy`, `/init` —
//! `docs/slash-commands/init.md`).

use super::*;

#[test]
fn diff_command_is_available_for_review() {
    let app = App::new();
    let commands = app.commands();
    let matches = matching_commands(&commands, "diff");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].name, "diff");
}

#[test]
fn a_slash_closes_the_band_and_opens_the_palette() {
    // The band and the palette never show together.
    let mut app = App::new();
    app.on_key(key(KeyCode::Char('?')));
    app.on_key(key(KeyCode::Char('/')));
    assert!(!app.shortcuts_open);
    assert!(app.command_menu.is_some());
    assert_eq!(app.input.text(), "/");
}

#[test]
fn command_query_detects_a_bare_slash_token() {
    assert_eq!(command_query("/"), Some(""));
    assert_eq!(command_query("/cl"), Some("cl"));
    assert_eq!(command_query("/clear"), Some("clear"));
}

#[test]
fn command_query_is_none_for_non_command_input() {
    assert_eq!(command_query(""), None);
    assert_eq!(command_query("hello"), None);
    assert_eq!(command_query("ask /clear"), None); // not at the start
    assert_eq!(command_query("/clear me"), None); // past a space → args, not a token
    assert_eq!(command_query("/a\nb"), None); // a newline ends the token too
}

#[test]
fn the_command_registry_is_non_empty_with_unique_lowercase_names() {
    assert!(!COMMANDS.is_empty());
    let mut seen = std::collections::HashSet::new();
    for c in COMMANDS {
        assert!(!c.name.is_empty());
        assert!(
            !c.name.starts_with('/'),
            "names are stored without the slash"
        );
        assert_eq!(c.name, c.name.to_lowercase(), "names are lowercase");
        assert!(
            seen.insert(c.name.as_ref()),
            "duplicate command /{}",
            c.name
        );
    }
}

#[test]
fn palette_descriptions_are_concise_and_product_name_free() {
    // The palette's descriptions never carry the product name — "Exit
    // alter-zero" said nothing "Exit the app" doesn't — and stay inside the
    // 53 columns a standard 80-column terminal leaves past the description
    // column (the `→` marker's two and the name column's 25 come first), so
    // the default view shows each command on one row (narrower terminals
    // wrap instead of clipping — `ui::command_menu_lines`).
    for cmd in COMMANDS {
        assert!(
            !cmd.description.to_lowercase().contains("alter-zero"),
            "/{} mentions the product name: {:?}",
            cmd.name,
            cmd.description
        );
        assert!(
            cmd.description.len() <= 53,
            "/{}'s description outgrows the 80-column room: {:?}",
            cmd.name,
            cmd.description
        );
    }
    let desc = |name: &str| {
        COMMANDS
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("/{name} is registered"))
            .description
            .as_ref()
    };
    assert_eq!(desc("quit"), "Exit the app");
    // The hooks browser is also where a hook's trust changes
    // (docs/config/config-review.md), so it says so in the palette.
    assert_eq!(
        desc("hooks"),
        "Browse hooks and trust or stop trusting each one"
    );
    // `/trust` is gone: hooks and project MCP servers are asked about at
    // startup instead, and managed in `/hooks` and `/mcp`
    // (docs/config/config-review.md).
    assert!(
        COMMANDS.iter().all(|c| c.name != "trust"),
        "/trust is no longer a command"
    );
    // `/login` has three ways in, and a description naming only a key sends
    // someone with a local server looking for one (docs/providers/local-models.md).
    assert_eq!(
        desc("login"),
        "Sign in, add an API key, or connect a local model"
    );
}

#[test]
fn matching_commands_filters_by_name_prefix_case_insensitively() {
    assert_eq!(
        matching_commands(COMMANDS, "").len(),
        COMMANDS.len(),
        "an empty query lists everything"
    );
    let hits = matching_commands(COMMANDS, "CO");
    assert!(hits.iter().any(|c| c.name == "copy"));
    assert!(
        hits.iter().all(|c| c.name.starts_with("co")),
        "every match shares the prefix"
    );
}

#[test]
fn typing_a_slash_opens_the_command_palette_at_the_top() {
    let mut app = App::new();
    app.on_key(key(KeyCode::Char('/')));
    let menu = app.command_menu.as_ref().expect("the palette is open");
    assert_eq!(menu.selected, 0);
    assert_eq!(
        app.highlighted_command().map(|c| c.name.into_owned()),
        Some("clear".to_string()),
        "the list opens on /clear"
    );
}

#[test]
fn help_is_no_longer_a_command() {
    // The palette is the command list: every command, what it does, and a
    // `(n/total)` counter saying how many there are. `/help` only printed
    // the same list into scrollback, so it is gone — the registry carries no
    // row for it, and typing it matches nothing, so Enter is swallowed like
    // any other miss rather than sent to the model as a message.
    assert!(
        COMMANDS.iter().all(|c| c.name != "help"),
        "/help is no longer a command"
    );
    let mut app = App::new();
    type_chars(&mut app, "/help");
    assert!(app.command_menu.is_some(), "the palette is open");
    assert!(app.highlighted_command().is_none(), "and matches nothing");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(app.input.text(), "/help", "the draft stays");
}

#[test]
fn backspacing_the_slash_closes_the_palette() {
    let mut app = App::new();
    app.on_key(key(KeyCode::Char('/')));
    assert!(app.command_menu.is_some());
    app.on_key(key(KeyCode::Backspace));
    assert!(app.command_menu.is_none(), "removing the slash closes it");
}

#[test]
fn esc_closes_the_palette_instead_of_quitting() {
    let mut app = App::new();
    app.on_key(key(KeyCode::Char('/')));
    assert_eq!(
        app.on_key(key(KeyCode::Esc)),
        Action::None,
        "esc dismisses the palette, it does not quit"
    );
    assert!(app.command_menu.is_none());
}

#[test]
fn leaving_and_re_entering_command_mode_reopens_the_palette() {
    let mut app = App::new();
    app.on_key(key(KeyCode::Char('/')));
    app.on_key(key(KeyCode::Esc)); // dismissed
    app.on_key(key(KeyCode::Backspace)); // delete '/', input now empty
    assert!(app.command_menu.is_none());
    app.on_key(key(KeyCode::Char('/'))); // re-enter command mode
    assert!(
        app.command_menu.is_some(),
        "re-entering reopens the palette"
    );
}

// --- /goal arguments (docs/slash-commands/goal.md) ---

#[test]
fn tab_on_goal_completes_the_command_then_the_selected_control() {
    for query in ["/go", "/goal", "/GOAL"] {
        let mut app = App::new();
        type_chars(&mut app, query);
        assert_eq!(app.highlighted_command().unwrap().name, "goal");
        assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
        assert_eq!(app.input.text(), "/goal ");
        assert_eq!(app.input.cursor(), "/goal ".len());
        app.on_key(key(KeyCode::Down));
        app.on_key(ctrl('n'));
        assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
        assert_eq!(app.input.text(), "/goal pause");
        assert_eq!(app.input.cursor(), "/goal pause".len());
    }
}

#[test]
fn codex_repeated_o_spelling_uses_the_same_goal_and_controls() {
    let mut app = App::new();
    type_chars(&mut app, "/goooal");
    assert!(matches!(
        app.on_key(key(KeyCode::Enter)),
        Action::LocalNotice(_)
    ));
    type_chars(&mut app, "/gOoOal review the release");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Submit("review the release".into())
    );
    type_chars(&mut app, "/gooooal p");
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.input.text(), "/gooooal pause");
    assert!(matches!(
        app.on_key(key(KeyCode::Enter)),
        Action::GoalChanged(_)
    ));
    assert_eq!(app.goal().unwrap().status, crate::goal::GoalStatus::Paused);
}

#[test]
fn goal_controls_wrap_and_tab_never_queues_or_steers_them() {
    for (keys, expected) in [
        (vec![], "clear"),
        (vec![key(KeyCode::Down)], "edit"),
        (vec![ctrl('p'), key(KeyCode::Up)], "pause"),
        (vec![key(KeyCode::Up)], "resume"),
        (vec![ctrl('p'), ctrl('n')], "clear"),
    ] {
        let mut app = App::new();
        app.begin_stream();
        app.on_paste("/goal ");
        for event in keys {
            app.on_key(event);
        }
        assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
        assert_eq!(app.input.text(), format!("/goal {expected}"));
        assert!(app.queued.is_empty() && app.steered.is_empty());
        let action = app.on_key(key(KeyCode::Enter));
        assert!(!matches!(action, Action::Submit(_) | Action::Steer(_)));
        assert!(app.input.is_empty() && app.queued.is_empty() && app.steered.is_empty());
        assert!(app.turn_active());
    }
}

#[test]
fn goal_tab_replaces_the_first_argument_at_the_caret_preserving_the_tail() {
    let mut app = App::new();
    app.on_paste("/goal   PA例 details\nnext line");
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.input.text(), "/goal   PA例 details\nnext line");
    app.on_key(key(KeyCode::Up));
    app.on_key(key(KeyCode::Home));
    for _ in 0.."/goal   PA".len() {
        app.on_key(key(KeyCode::Right));
    }
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.input.text(), "/goal   pause details\nnext line");
    assert_eq!(app.input.cursor(), "/goal   pause".len());
}

#[test]
fn goal_escape_dismisses_a_completion_before_interrupt_and_an_edit_reopens_it() {
    let mut app = App::new();
    app.begin_stream();
    type_chars(&mut app, "/goal r");
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert_eq!(app.input.text(), "/goal r");
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::Interrupt);
    type_chars(&mut app, "E");
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.input.text(), "/goal resume");
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::Interrupt);
}

#[test]
fn ctrl_c_interrupts_running_goals_only_after_clearing_the_draft() {
    let mut app = App::new();
    type_chars(&mut app, "/goal inspect the release");
    app.on_key(key(KeyCode::Enter));
    assert_eq!(app.on_key(ctrl('c')), Action::Quit, "idle");
    app.begin_stream();
    type_chars(&mut app, "/goal r");
    assert_eq!(app.on_key(ctrl('c')), Action::None, "clear the draft first");
    assert!(app.input.is_empty());
    assert_eq!(app.on_key(ctrl('c')), Action::Interrupt);
    type_chars(&mut app, "/goal pause");
    app.on_key(key(KeyCode::Enter));
    assert_eq!(app.on_key(ctrl('c')), Action::Quit, "paused");

    let mut app = App::new();
    app.begin_stream();
    assert_eq!(app.on_key(ctrl('c')), Action::Quit, "ordinary turn");
}

#[test]
fn recalling_an_abandoned_goal_does_not_trap_history_navigation() {
    let mut app = App::new();
    app.input_history.record("earlier message");
    type_chars(&mut app, "/goal p");
    app.on_key(ctrl('c'));
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.input.text(), "/goal p");
    app.on_key(key(KeyCode::Up));
    assert_eq!(app.input.text(), "earlier message");
    app.on_key(key(KeyCode::Down));
    type_chars(&mut app, "a");
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.input.text(), "/goal pause");
}

#[test]
fn bare_goal_and_goal_space_submit_the_same_literal_command() {
    let mut app = App::new();
    type_chars(&mut app, "/goal");
    let summary = app.on_key(key(KeyCode::Enter));
    assert!(app.input.is_empty());
    type_chars(&mut app, "/goal ");
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.on_key(key(KeyCode::Enter)), summary);
    assert!(app.input.is_empty());
}

#[test]
fn goal_enter_submits_a_partial_or_multiline_objective_literally() {
    for objective in ["c", "clear the backlog", "edit\nmy plan", "pause for a day"] {
        let mut app = App::new();
        app.on_paste(&format!("/goal {objective}"));
        assert_eq!(
            app.on_key(key(KeyCode::Enter)),
            Action::Submit(objective.into())
        );
    }
    let mut app = App::new();
    app.begin_stream();
    type_chars(&mut app, "/goal test every command");
    assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
    assert!(app.queued.is_empty(), "Tab never queues raw slash text");
    assert_eq!(app.input.text(), "/goal test every command");
}

#[test]
fn goal_tab_never_cuts_through_a_paste_placeholder() {
    let mut app = App::new();
    type_chars(&mut app, "/goal pa");
    app.on_paste(&"x".repeat(crate::paste::LARGE_PASTE_CHAR_THRESHOLD + 1));
    let draft = app.input.text().to_owned();
    app.on_key(key(KeyCode::Home));
    for _ in 0.."/goal pa".len() {
        app.on_key(key(KeyCode::Right));
    }
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.input.text(), draft);
    assert_eq!(app.pasted.len(), 1);
}

#[test]
fn goal_mentions_and_multiline_input_keep_their_own_keys() {
    let mut app = App::new();
    type_chars(&mut app, "/goal @s");
    app.set_file_matches("s", vec![fm("src/main.rs")], false);
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(app.input.text(), "/goal src/main.rs ");
    for newline in [
        ctrl('j'),
        alt(KeyCode::Enter),
        KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT),
    ] {
        let mut app = App::new();
        type_chars(&mut app, "/goal");
        assert_eq!(app.on_key(newline), Action::None);
        assert!(app.command_menu.is_none());
        type_chars(&mut app, "re");
        app.on_key(key(KeyCode::Tab));
        assert_eq!(app.input.text(), "/goal\nre");
    }
}

#[test]
fn only_a_leading_goal_in_the_main_composer_is_a_command() {
    for draft in [
        " /goal clear",
        "try /goal clear",
        "/goals pause",
        "/gal pause",
        "/goalo pause",
        "/clear me",
    ] {
        let mut app = App::new();
        type_chars(&mut app, draft);
        assert_eq!(
            app.on_key(key(KeyCode::Enter)),
            Action::Submit(draft.into())
        );
    }
    let mut app = App::new();
    type_chars(&mut app, "!/goal pause");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::RunShell("/goal pause".into())
    );
    app.agent_view = Some("child".into());
    assert!(matching_commands(&app.commands(), "goal").is_empty());
    for draft in ["/goal", "/goal clear"] {
        type_chars(&mut app, draft);
        assert_eq!(
            app.on_key(key(KeyCode::Enter)),
            Action::AgentChat {
                id: "child".into(),
                text: draft.into()
            }
        );
    }
}

// --- /init (docs/slash-commands/init.md) ---

#[test]
fn the_palette_lists_init_with_a_concise_description() {
    // Codex's description carried the product name ("…instructions for
    // alter-zero"); the palette keeps its descriptions concise and
    // product-name-free.
    let init = COMMANDS
        .iter()
        .position(|c| c.name == "init")
        .expect("/init is registered");
    let cmd = &COMMANDS[init];
    assert_eq!(cmd.description, "Create an AGENTS.md contributor guide");
    assert_eq!(cmd.effect, CommandEffect::Init);
    // Codex's palette adjacency: Init lists immediately before Compact
    // (its enum order) — the documented order, pinned like MENU_MAX_ROWS.
    let compact = COMMANDS
        .iter()
        .position(|c| c.name == "compact")
        .expect("/compact is registered");
    assert_eq!(init + 1, compact, "/init lists right before /compact");
}

#[test]
fn slash_init_submits_the_canned_prompt_when_idle() {
    // Codex's /init is submit_user_message(INIT_PROMPT): the whole canned
    // prompt goes out as a regular user turn — echoed as the ❯ message,
    // recorded, checkpointed — and the model's tool loop does the work.
    // Trailing whitespace is trimmed: the file's final newline would wrap
    // into an empty last line that message_lines pads into a stray
    // full-width dark row under the ❯ cell (codex trims the same way at
    // render time, its display_lines' trim_end_matches).
    let mut app = App::new();
    type_str(&mut app, "/init");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Submit(INIT_PROMPT.trim_end().to_string())
    );
    assert!(app.input.is_empty());
    assert!(app.command_menu.is_none());
}

#[test]
fn opening_the_search_closes_the_palette_and_canceling_keeps_it_closed() {
    let mut app = searchable_app(&["git status"]);
    app.input = TextArea::new();
    type_query(&mut app, "/he"); // typing a bare /token opens the palette
    assert!(app.command_menu.is_some());
    app.on_key(ctrl('r'));
    assert!(app.command_menu.is_none(), "search owns the keys");
    app.on_key(key(KeyCode::Esc));
    assert_eq!(app.input.text(), "/he");
    assert!(app.command_menu.is_none(), "cancel restores the draft only");
}

#[test]
fn a_previewed_slash_token_does_not_open_the_palette_but_accepting_does() {
    let mut app = App::new();
    // A bare /token can enter the history via Ctrl+C's composer-clear.
    app.input = TextArea::from_text("/clear");
    app.on_key(ctrl('c'));
    app.on_key(ctrl('r'));
    type_query(&mut app, "clear");
    assert_eq!(app.input.text(), "/clear");
    assert!(app.command_menu.is_none(), "previews never pop the palette");
    app.on_key(key(KeyCode::Enter));
    assert!(
        app.command_menu.is_some(),
        "accepting re-derives the palette, like ↑-recall"
    );
}

#[test]
fn the_palette_never_opens_in_shell_mode() {
    let mut app = App::new();
    type_query(&mut app, "!/he");
    assert!(app.shell_mode);
    assert_eq!(app.input.text(), "/he");
    assert!(
        app.command_menu.is_none(),
        "a /token inside a shell command is literal"
    );
}

#[test]
fn slash_resume_mid_turn_is_rejected_with_a_toast() {
    // Codex blocks /resume while a task runs (it swaps the whole
    // conversation) — the picker never opens over an active turn, and the
    // rejection is a transient toast, not a scrollback bullet.
    let mut app = App::new();
    app.begin_stream();
    type_chars(&mut app, "/resume");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast(RESUME_BUSY_NOTICE.to_string()),
    );
    assert_eq!(app.view, View::Conversation);
    assert!(app.resume_picker.is_none());
}

// --- /recap (docs/slash-commands/recap.md) ---

#[test]
fn recap_is_a_main_conversation_command_and_keeps_resume_first() {
    let mut app = App::new();
    let commands = app.commands();
    let matches = matching_commands(&commands, "re");
    assert_eq!(
        matches.iter().map(|c| c.name.as_ref()).collect::<Vec<_>>(),
        ["resume", "recap"]
    );
    app.open_agent_view("child");
    assert!(matching_commands(&app.commands(), "recap").is_empty());
    type_chars(&mut app, "/recap");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::AgentChat {
            id: "child".into(),
            text: "/recap".into(),
        }
    );
}

#[test]
fn recap_rejects_empty_and_active_conversations_without_sending_a_turn() {
    let mut app = App::new();
    app.record_local_message("Goal paused");
    type_chars(&mut app, "/recap");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast("Nothing to recap".into())
    );
    app.record_user_message("Check the parser");
    app.begin_stream();
    type_chars(&mut app, "/recap");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast("/recap is disabled while a task is in progress".into())
    );
    assert!(app.input.is_empty() && app.command_menu.is_none());
    assert!(app.queued.is_empty() && app.steered.is_empty());
}

#[test]
fn recap_runs_once_without_adding_a_user_turn() {
    let mut app = App::new();
    app.record_user_message("Check the parser");
    app.show_toast("Nothing to recap", ToastKind::Info);
    type_chars(&mut app, "/recap");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Recap("<pending_request>Check the parser</pending_request>".into())
    );
    assert!(app.input.is_empty() && app.command_menu.is_none());
    assert!(app.toast().is_none(), "progress replaces stale feedback");
    assert!(!app.turn_active());
    assert!(app.take_unpersisted_inputs().is_empty());
    type_chars(&mut app, "/recap");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Toast("A recap is already in progress".into())
    );
    assert_eq!(app.history.len(), 1);
}

#[test]
fn opening_the_picker_abandons_the_palette_and_shortcuts() {
    let mut app = App::new();
    app.shortcuts_open = true;
    app.open_model_picker("m1");
    assert!(!app.shortcuts_open);
    assert!(app.command_menu.is_none());
}

// ===== the per-tier speed commands (docs/llm/fast-mode.md) =====

fn fast_tier() -> ServiceTier {
    ServiceTier::new("priority", "Fast", "1.5x speed, increased usage")
}

fn ultrafast_tier() -> ServiceTier {
    ServiceTier::new("ultrafast", "Ultrafast", "The fastest available responses.")
}

fn two_tiers() -> Option<SpeedState> {
    SpeedState::new(vec![fast_tier(), ultrafast_tier()], None)
}

/// The palette rows that are speed tiers, by name.
fn tier_rows(app: &App) -> Vec<String> {
    app.commands()
        .iter()
        .filter(|c| matches!(c.effect, CommandEffect::ServiceTier(_)))
        .map(|c| c.name.to_string())
        .collect()
}

#[test]
fn the_registry_has_no_static_fast_command() {
    // Fast mode is a per-tier command derived from the model's listing
    // (codex's `SlashCommandItem::ServiceTier`): a model that lists no tier
    // gets no row, so the palette never offers a speed it cannot switch to.
    assert!(
        COMMANDS.iter().all(|c| c.name != "fast"),
        "the static registry carries no /fast"
    );
    assert!(
        !COMMANDS
            .iter()
            .any(|c| matches!(c.effect, CommandEffect::ServiceTier(_))),
        "no tier is hardcoded"
    );
    let app = App::new();
    assert_eq!(
        app.commands().len(),
        COMMANDS.len(),
        "no tier listed, no tier row"
    );
    assert!(tier_rows(&app).is_empty());
    assert!(matching_commands(&app.commands(), "fast").is_empty());
}

#[test]
fn every_listed_tier_becomes_a_command_right_after_model() {
    // Codex inserts its tier commands directly after /model, one per tier
    // the record lists, in the record's order; the row's description is
    // the backend's own cost statement for the tier.
    let mut app = App::new();
    app.set_speed(two_tiers());
    let commands = app.commands();
    let names: Vec<&str> = commands.iter().map(|c| c.name.as_ref()).collect();
    let model = names.iter().position(|n| *n == "model").expect("/model");
    assert_eq!(&names[model + 1..model + 3], ["fast", "ultrafast"]);
    assert_eq!(names.len(), COMMANDS.len() + 2);
    let fast = &commands[model + 1];
    assert_eq!(fast.description, "1.5x speed, increased usage");
    assert_eq!(fast.effect, CommandEffect::ServiceTier(fast_tier()));
    let ultrafast = &commands[model + 2];
    assert_eq!(ultrafast.description, "The fastest available responses.");
    assert_eq!(
        ultrafast.effect,
        CommandEffect::ServiceTier(ultrafast_tier())
    );
    // The filter sees them like any other row.
    let ultra: Vec<&SlashCommand> = matching_commands(&commands, "ULTRA");
    assert_eq!(ultra.len(), 1);
    assert_eq!(ultra[0].name, "ultrafast");
    // A switch to a model listing none takes the rows away again.
    app.set_speed(None);
    assert!(tier_rows(&app).is_empty());
    assert!(matching_commands(&app.commands(), "ultra").is_empty());
}

#[test]
fn a_tier_row_degrades_gracefully_on_a_record_that_says_less() {
    // A tier the record did not describe gets a generic description rather
    // than an empty column; a tier whose name cannot be a palette token
    // gets no row; a tier named after a built-in command never shadows it
    // (the built-in is the door to everything else).
    let bare = ServiceTier::new("priority", "Fast", "");
    let unusable = ServiceTier::new("x", "!!!", "");
    let clash = ServiceTier::new("y", "Model", "a tier that would shadow /model");
    let mut app = App::new();
    app.set_speed(SpeedState::new(vec![bare.clone(), unusable, clash], None));
    assert_eq!(tier_rows(&app), ["fast"]);
    let commands = app.commands();
    let fast = commands.iter().find(|c| c.name == "fast").unwrap();
    assert_eq!(fast.description, "Toggle fast mode");
    assert_eq!(fast.effect, CommandEffect::ServiceTier(bare));
    assert_eq!(
        commands.iter().filter(|c| c.name == "model").count(),
        1,
        "/model is listed once, and it is the built-in"
    );
    assert_eq!(
        commands.iter().find(|c| c.name == "model").unwrap().effect,
        CommandEffect::Model
    );
}

#[test]
fn set_speed_seeds_and_clears_the_state() {
    let mut app = App::new();
    assert!(app.speed.is_none(), "unknown/unsupported by default");
    app.set_speed(two_tiers());
    let state = app.speed.as_ref().expect("seeded");
    assert_eq!(state.tiers, vec![fast_tier(), ultrafast_tier()]);
    assert_eq!(
        state.tier, None,
        "standard until a tier command says otherwise"
    );
    app.set_speed(None);
    assert!(
        app.speed.is_none(),
        "a switch to a model listing no tier clears it"
    );
}

#[test]
fn a_tier_command_toggles_its_tier_and_hands_the_loop_the_selection() {
    // Codex's `toggle_service_tier_from_ui`: the command's tier when it is
    // not the selection, standard when it is — and another tier's command
    // switches straight to that tier, no standard step between.
    let mut app = App::new();
    app.set_speed(two_tiers());
    type_chars(&mut app, "/ultrafast");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SetSpeed(Some(ultrafast_tier())),
        "standard steps straight to ultrafast"
    );
    assert_eq!(
        app.speed.as_ref().unwrap().tier.as_deref(),
        Some("ultrafast")
    );
    assert_eq!(app.input.text(), "", "the command is consumed");
    assert!(app.command_menu.is_none(), "and the palette closed");
    type_chars(&mut app, "/fast");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SetSpeed(Some(fast_tier())),
        "ultrafast → fast directly"
    );
    type_chars(&mut app, "/fast");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SetSpeed(None),
        "the selected tier's own command is the way back to standard"
    );
    assert_eq!(app.speed.as_ref().unwrap().tier, None);
}

#[test]
fn a_tier_command_typed_on_a_model_listing_none_matches_nothing() {
    // No row, no run: the query matches no command, Enter is swallowed like
    // any other miss, and `/fast` is never sent to the model as a message.
    let mut app = App::new();
    app.set_session_info("dummy_model_name", "~/repo");
    type_chars(&mut app, "/fast");
    assert!(app.command_menu.is_some(), "the palette is open");
    assert!(app.highlighted_command().is_none());
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(app.input.text(), "/fast", "the draft stays");
    assert!(app.speed.is_none());
}

#[test]
fn a_tier_command_works_mid_turn_for_the_next_turn() {
    // Like /model and Ctrl+T, the switch never touches the running turn —
    // the tier simply rides the next request.
    let mut app = App::new();
    app.set_speed(two_tiers());
    app.begin_stream();
    type_chars(&mut app, "/fast");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SetSpeed(Some(fast_tier()))
    );
    assert!(app.turn_active(), "the turn keeps running underneath");
}

#[test]
fn slash_f_still_reaches_the_first_tier_ahead_of_fork() {
    // `/fork` lists behind the tiers (after `/effort`), so the `/f` + Enter a
    // fast-mode user already types keeps toggling `/fast`
    // (docs/sessions/fork.md).
    let mut app = App::new();
    app.set_speed(two_tiers());
    let commands = app.commands();
    let names: Vec<&str> = commands.iter().map(|c| c.name.as_ref()).collect();
    let fast = names.iter().position(|n| *n == "fast").expect("/fast");
    let fork = names.iter().position(|n| *n == "fork").expect("/fork");
    assert!(fast < fork, "{names:?}");
    type_chars(&mut app, "/f");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SetSpeed(Some(fast_tier()))
    );
}
