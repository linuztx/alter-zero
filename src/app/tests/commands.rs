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
    assert_eq!(command_query("/etc/hosts"), None); // a path, not a name
    assert_eq!(command_query("/etc/"), None); // from its second slash on
    assert_eq!(command_query("/src/main.rs:12"), None); // a line in one, too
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

/// A session on `model` with its fast tier selected.
fn on_fast(model: &str) -> App {
    let mut app = App::new();
    app.set_session_info(model, "~/repo");
    let tiers = crate::llm::fast_mode::tiers(model);
    app.set_speed(SpeedState::new(tiers, Some("fast".to_string())));
    assert!(app.speed.as_ref().is_some_and(SpeedState::is_fast));
    app
}

#[test]
fn a_paused_tier_stays_selected_and_the_toast_says_for_how_long_and_why() {
    // docs/llm/fast-mode.md *When a fast request is refused*: the turn went
    // on at standard speed and fast mode comes back by itself, so nothing
    // here is a failure or the user's to fix.
    use crate::llm::fast_mode::{News, Refusal};
    let mut app = on_fast("claude-opus-5-5");
    for (refusal, secs, text) in [
        (
            Refusal::Limited(None),
            60,
            "Fast mode paused for 1m: rate limit reached",
        ),
        (
            Refusal::Overloaded(None),
            150,
            "Fast mode paused for 2m 30s: the API is overloaded",
        ),
    ] {
        let toast = app.speed_refused(News::Paused(refusal, Duration::from_secs(secs)));
        assert_eq!(toast.text, text);
        assert_eq!(toast.kind, ToastKind::Info);
        assert!(app.speed.as_ref().is_some_and(SpeedState::is_fast));
    }
    // The pause itself is the clock's to end, so it is told rather than kept.
    app.set_speed_paused(true);
    assert!(app.speed.as_ref().is_some_and(|speed| speed.paused));
    app.set_speed_paused(false);
    assert!(app.speed.as_ref().is_some_and(|speed| !speed.paused));
}

#[test]
fn a_tier_refused_for_good_is_deselected_and_the_toast_says_why() {
    // The footer must not go on claiming a speed nothing is sent at.
    use crate::llm::fast_mode::{News, Refusal};
    for (model, refusal, text) in [
        (
            "claude-opus-5",
            Refusal::NoAccess,
            "Fast mode off: no access to it for claude-opus-5 on this account",
        ),
        (
            "claude-opus-5-5",
            Refusal::Unserved,
            "Fast mode off: claude-opus-5-5 doesn't take it here",
        ),
    ] {
        let mut app = on_fast(model);
        app.set_speed_paused(true);
        let toast = app.speed_refused(News::Off(refusal));
        assert_eq!(toast.text, text);
        assert_eq!(toast.kind, ToastKind::Error);
        let speed = app.speed.as_ref().expect("still offered");
        assert_eq!(speed.tier, None);
        assert!(!speed.paused);
        assert_eq!(tier_rows(&app), ["fast"], "/fast tries once more");
    }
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

#[test]
fn a_path_is_a_message() {
    // It used to sit in the box under "No matching commands", unsendable.
    let mut app = App::new();
    type_chars(&mut app, "/etc");
    assert!(
        app.command_menu.is_some(),
        "still a name, as far as it goes"
    );
    type_chars(&mut app, "/hosts");
    assert!(app.command_menu.is_none());
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Submit("/etc/hosts".to_string())
    );
}

// ===== skills in the palette (docs/input/slash-skills.md) =====

/// The palette rows that are skills, by name.
fn skill_rows(app: &App) -> Vec<String> {
    app.commands()
        .iter()
        .filter(|c| c.effect == CommandEffect::Skill)
        .map(|c| c.name.to_string())
        .collect()
}

/// The rows the draft's query matches, by name, in the order they list.
fn listed(app: &App) -> Vec<String> {
    let query = command_query(app.input.text()).expect("a command token");
    matching_commands(&app.commands(), query)
        .iter()
        .map(|c| c.name.to_string())
        .collect()
}

#[test]
fn skills_follow_the_commands_in_the_palette() {
    let app = app_with_skills(vec![
        skill("pdf", "Read PDFs"),
        skill("dataviz", "Charts and dashboards"),
    ]);
    let commands = app.commands();
    let (builtin, skills) = commands.split_at(COMMANDS.len());
    assert_eq!(builtin, COMMANDS, "every command, in its own order");
    let rows: Vec<(&str, &str)> = skills
        .iter()
        .map(|c| (c.name.as_ref(), c.description.as_ref()))
        .collect();
    assert_eq!(
        rows,
        [("pdf", "Read PDFs"), ("dataviz", "Charts and dashboards")],
        "in the order they were found"
    );
    assert_eq!(skill_rows(&app), ["pdf", "dataviz"]);
}

#[test]
fn a_skills_row_reads_as_one_line() {
    // A description may be a YAML block of several lines; the row is one.
    let app = app_with_skills(vec![skill("pdf", "Read PDFs.\nFill in\n  forms.")]);
    let row = app.commands().pop().expect("the skill's row");
    assert_eq!(row.description, "Read PDFs. Fill in forms.");
}

#[test]
fn the_palette_lists_only_the_skills_a_user_may_start() {
    let app = app_with_skills(vec![
        skill("commit", "Write a commit"),
        users_skill("deploy"),
        models_skill("house-style"),
    ]);
    assert_eq!(skill_rows(&app), ["commit", "deploy"]);
}

#[test]
fn a_skill_never_takes_a_commands_name() {
    // `/init` stays the command's and `$init` still mentions the skill. A
    // speed tier's row keeps its name the same way, while it is there.
    let mut app = app_with_skills(vec![
        skill("init", "Mine"),
        skill("Init", "A plugin author's capitals"),
        skill("goal", "Mine"),
        skill("fast", "Mine"),
        skill("commit", "Write a commit"),
    ]);
    assert_eq!(skill_rows(&app), ["fast", "commit"]);
    app.set_speed(two_tiers());
    assert_eq!(skill_rows(&app), ["commit"]);
    // `/goal` has no row in an agent's view, but the name is a command's.
    app.agent_view = Some("a1".to_string());
    assert!(!skill_rows(&app).contains(&"goal".to_string()));
}

#[test]
fn a_prefix_reaches_the_command_before_the_skill() {
    // `/com` and Enter have always run `/compact`, and still do.
    let mut app = app_with_skills(vec![skill("commit", "Write a commit")]);
    type_chars(&mut app, "/com");
    assert_eq!(listed(&app), ["compact", "commit"]);
    assert_eq!(
        app.highlighted_command().map(|c| c.effect),
        Some(CommandEffect::Compact)
    );
}

#[test]
fn a_plugins_skill_is_found_by_its_own_name_too() {
    // `commit-commands:commit` is what it is called and `commit` is what
    // people type.
    let app = app_with_skills(vec![
        skill("commit-commands:push", "Push"),
        skill("tools:Commit", "Write a commit"),
    ]);
    let commands = app.commands();
    let find = |query: &str| -> Vec<String> {
        matching_commands(&commands, query)
            .iter()
            .filter(|c| c.effect == CommandEffect::Skill)
            .map(|c| c.name.to_string())
            .collect()
    };
    assert_eq!(find("commit"), ["commit-commands:push", "tools:Commit"]);
    assert_eq!(find("tools:c"), ["tools:Commit"]);
    assert_eq!(find("pus"), ["commit-commands:push"]);
    assert!(find("commands").is_empty(), "only the start of either part");
}

#[test]
fn a_name_typed_in_full_comes_first() {
    // Enter is about to act on the first row, and one name is a prefix of
    // the other.
    let mut app = app_with_skills(vec![
        skill("commit-push", "Commit and push"),
        skill("commit", "Write a commit"),
    ]);
    type_chars(&mut app, "/commi");
    assert_eq!(listed(&app), ["commit-push", "commit"]);
    type_chars(&mut app, "t");
    assert_eq!(listed(&app), ["commit", "commit-push"]);
}

#[test]
fn enter_fills_in_a_skills_name_and_waits_for_the_rest() {
    let mut app = app_with_skills(vec![skill("dataviz", "Charts")]);
    type_chars(&mut app, "/dat");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(app.input.text(), "/dataviz ");
    assert_eq!(app.input.cursor(), "/dataviz ".len());
    assert!(app.command_menu.is_none(), "the list is out of the way");
    type_chars(&mut app, "the sales");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Submit("/dataviz the sales".to_string())
    );
}

#[test]
fn enter_on_a_name_typed_in_full_sends_it() {
    // There is nothing left to fill in, and a second Enter would be a
    // keypress that did nothing. Letter case is the lookup's to forgive.
    for draft in ["/dataviz", "/DataViz"] {
        let mut app = app_with_skills(vec![skill("dataviz", "Charts")]);
        type_chars(&mut app, draft);
        assert!(app.command_menu.is_some());
        assert_eq!(
            app.on_key(key(KeyCode::Enter)),
            Action::Submit(draft.to_string())
        );
        assert!(app.input.is_empty());
        assert!(
            app.command_menu.is_none(),
            "no palette is left holding the keys of an empty box"
        );
    }
}

#[test]
fn enter_acts_on_the_highlighted_row_not_the_typed_one() {
    // The whole name is typed, but ↓ moved on to its neighbour.
    let mut app = app_with_skills(vec![
        skill("commit", "Write a commit"),
        skill("commit-push", "Commit and push"),
    ]);
    type_chars(&mut app, "/commit");
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(app.input.text(), "/commit-push ");
}

#[test]
fn tab_always_fills_in_the_name() {
    for (draft, streaming) in [("/dat", false), ("/dataviz", false), ("/dataviz", true)] {
        let mut app = app_with_skills(vec![skill("dataviz", "Charts")]);
        if streaming {
            app.begin_stream();
        }
        type_chars(&mut app, draft);
        assert_eq!(app.on_key(key(KeyCode::Tab)), Action::None);
        assert_eq!(app.input.text(), "/dataviz ", "{draft}");
        assert!(app.command_menu.is_none());
        assert!(app.queued.is_empty(), "the list's Tab never queues");
    }
}

#[test]
fn a_modified_enter_adds_a_line_after_a_whole_name() {
    // What it does in any other message. On part of a name there is a row to
    // pick first, so it fills in the name as Enter does.
    for modifier in [KeyModifiers::SHIFT, KeyModifiers::ALT] {
        let enter = KeyEvent::new(KeyCode::Enter, modifier);
        let mut app = app_with_skills(vec![skill("dataviz", "Charts")]);
        type_chars(&mut app, "/dataviz");
        assert_eq!(app.on_key(enter), Action::None);
        assert_eq!(app.input.text(), "/dataviz\n");
        assert!(app.command_menu.is_none());

        let mut app = app_with_skills(vec![skill("dataviz", "Charts")]);
        type_chars(&mut app, "/dat");
        assert_eq!(app.on_key(enter), Action::None);
        assert_eq!(app.input.text(), "/dataviz ");
    }
}

#[test]
fn a_whole_name_steers_a_running_turn() {
    let mut app = app_with_skills(vec![skill("dataviz", "Charts")]);
    app.begin_stream();
    type_chars(&mut app, "/dataviz");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::Steer("/dataviz".to_string())
    );
    assert!(app.command_menu.is_none());
}

#[test]
fn a_whole_name_in_an_agents_view_goes_to_that_agent() {
    let mut app = app_with_skills(vec![skill("dataviz", "Charts")]);
    app.agent_view = Some("a1".to_string());
    type_chars(&mut app, "/dataviz");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::AgentChat {
            id: "a1".to_string(),
            text: "/dataviz".to_string()
        }
    );
    assert!(app.command_menu.is_none());
}

/// A `SKILL.md` in the folder `name` that could not be loaded.
fn broken_skill(name: &str) -> crate::skills::SkillError {
    crate::skills::SkillError {
        path: skill(name, "").path,
        message: "missing field `description`".to_string(),
    }
}

fn texts(messages: &[&str]) -> Vec<String> {
    messages.iter().map(|text| (*text).to_string()).collect()
}

#[test]
fn a_message_starts_the_skill_it_opens_on() {
    let app = app_with_skills(vec![
        skill("commit", "Write a commit"),
        users_skill("deploy"),
        models_skill("house-style"),
        skill("init", "A command has the name"),
    ]);
    let started = |messages: &[&str]| app.skills_started_by(&texts(messages));
    // A queued batch goes out as one turn, and each message starts its own.
    assert_eq!(
        started(&["/commit the parser", "then /commit", "/DEPLOY it"]),
        ["commit", "deploy"]
    );
    assert!(
        started(&[
            "/house-style",
            "/init again",
            "/etc/hosts",
            "commit",
            "/comit"
        ])
        .is_empty()
    );
}

#[test]
fn a_skill_that_went_as_the_turn_began_keeps_the_message_from_the_model() {
    // docs/input/slash-skills.md *When a skill does not load*: the turn looks
    // for skills as it starts, and the one the palette listed is gone.
    let mut app = app_with_skills(vec![
        skill("commit", "Write a commit"),
        users_skill("deploy"),
    ]);
    let sent = texts(&["/commit the parser"]);
    let had = app.skills_started_by(&sent);
    assert_eq!(app.missing_skill(&sent, &had, &[]), None, "it is there");
    app.set_skills(vec![users_skill("deploy")]);
    assert_eq!(
        app.missing_skill(&sent, &had, &[]).as_deref(),
        Some(
            "Failed to load the skill commit, so the model wasn't asked: \
             no skill you can start has that name any more"
        )
    );
    // The file itself says more than that it is gone…
    assert_eq!(
        app.missing_skill(&sent, &had, &[broken_skill("commit")])
            .as_deref(),
        Some(
            "Failed to load the skill commit, so the model wasn't asked: \
             missing field `description`"
        )
    );
    // …and says it again the next time, when nothing was listed before.
    assert!(
        app.missing_skill(&sent, &[], &[broken_skill("commit")])
            .is_some()
    );
    // One of a batch is enough.
    let batch = texts(&["/deploy it", "/commit"]);
    assert!(app.missing_skill(&batch, &had, &[]).is_some());
    // It may have been the only skill there was.
    app.set_skills(Vec::new());
    app.set_setting_availability(crate::settings::SettingAvailability {
        skills: false,
        ..Default::default()
    });
    assert!(app.missing_skill(&sent, &had, &[]).is_some());
}

#[test]
fn a_message_that_names_no_skill_of_the_users_is_only_words() {
    let mut app = app_with_skills(vec![skill("commit", "Write a commit")]);
    let missing = |app: &App, message: &str, broken: &str| {
        app.missing_skill(&texts(&[message]), &[], &[broken_skill(broken)])
    };
    // A typo, another skill's broken file, a command's name, a path.
    assert_eq!(missing(&app, "/comit now", "deploy"), None);
    assert_eq!(missing(&app, "/init the repo", "init"), None);
    assert_eq!(missing(&app, "/deploy/it", "deploy"), None);
    // A project's broken copy leaves the user's own to run.
    assert_eq!(missing(&app, "/commit now", "commit"), None);
    // With skills off, `/deploy` never meant one.
    assert!(missing(&app, "/deploy now", "deploy").is_some());
    app.settings.skills = false;
    assert_eq!(missing(&app, "/deploy now", "deploy"), None);
}

#[test]
fn skills_leaving_under_an_open_palette_leave_the_highlight_on_a_row() {
    // A queued turn starts while the user looks at the list, and its start
    // walks the skill folders again.
    let mut app = app_with_skills(vec![skill("alpha-one", "d"), skill("alpha-two", "d")]);
    type_chars(&mut app, "/alpha");
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.highlighted_command().expect("a row").name, "alpha-two");
    app.set_skills(vec![skill("alpha-one", "d")]);
    assert_eq!(app.highlighted_command().expect("a row").name, "alpha-one");
    // One the user dismissed stays dismissed.
    app.on_key(key(KeyCode::Esc));
    app.set_skills(vec![skill("alpha-one", "d"), skill("alpha-two", "d")]);
    assert!(app.command_menu.is_none());
}

#[test]
fn a_typo_of_a_skills_name_stays_in_the_box() {
    // As a mistyped command does: it is not a message worth sending.
    let mut app = app_with_skills(vec![skill("commit", "Write a commit")]);
    type_chars(&mut app, "/comit");
    assert!(listed(&app).is_empty());
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(app.input.text(), "/comit");
}
