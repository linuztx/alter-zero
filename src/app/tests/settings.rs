//! The inline `/settings` menu's state and key map (`docs/config/settings.md`).

use super::*;

use crate::permission::PermissionMode;
use crate::settings::{SettingAvailability, SettingKey};

/// An app with the settings menu open and a permission gate present (the
/// ordinary session shape).
fn settings_app() -> App {
    let mut app = App::new();
    app.set_permission_mode(Some(PermissionMode::Manual));
    app.open_settings();
    app
}

fn space() -> KeyEvent {
    key(KeyCode::Char(' '))
}

fn type_query(app: &mut App, text: &str) {
    for c in text.chars() {
        app.on_key(key(KeyCode::Char(c)));
    }
}

/// The labels of the rows the menu currently lists.
fn labels(app: &App) -> Vec<&'static str> {
    app.setting_rows().iter().map(|r| r.label).collect()
}

#[test]
fn the_menu_opens_listing_every_setting_from_the_top() {
    let app = settings_app();
    assert!(app.settings_picker.is_some());
    assert_eq!(app.setting_rows().len(), SettingKey::ALL.len());
    assert_eq!(
        app.highlighted_setting().map(|r| r.key),
        Some(SettingKey::HideThinking),
        "opens on the first row"
    );
}

#[test]
fn opening_abandons_the_bands_that_share_the_composer() {
    // The menu replaces the composer, so the palette / `?` band / `@` picker
    // that hang off it go — the `/model` picker's rule.
    let mut app = App::new();
    app.shortcuts_open = true;
    type_chars(&mut app, "/set");
    assert!(app.command_menu.is_some());
    app.open_settings();
    assert!(app.command_menu.is_none());
    assert!(!app.shortcuts_open);
    assert!(app.file_search.is_none());
}

#[test]
fn the_rows_show_the_live_values() {
    let mut app = settings_app();
    let rows = app.setting_rows();
    let value = |key: SettingKey| {
        rows.iter()
            .find(|r| r.key == key)
            .map(|r| r.value.clone())
            .unwrap()
    };
    assert_eq!(value(SettingKey::HideThinking), "on");
    assert_eq!(value(SettingKey::ErrorRetry), "3");
    assert_eq!(value(SettingKey::PermissionMode), "manual");

    // A change anywhere in the session is reflected without the menu storing
    // anything of its own.
    app.set_permission_mode(Some(PermissionMode::Master));
    assert_eq!(
        app.setting_rows()
            .iter()
            .find(|r| r.key == SettingKey::PermissionMode)
            .unwrap()
            .value,
        "master"
    );
}

#[test]
fn up_and_down_move_the_selection_wrapping_at_the_ends() {
    let mut app = settings_app();
    assert_eq!(app.on_key(key(KeyCode::Up)), Action::None);
    assert_eq!(
        app.highlighted_setting().map(|r| r.key),
        SettingKey::ALL.last().copied(),
        "Up from the first row wraps to the last"
    );
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.highlighted_setting().map(|r| r.key),
        Some(SettingKey::HideThinking),
        "Down from the last row wraps back to the first"
    );
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.highlighted_setting().map(|r| r.key),
        Some(SettingKey::Verbose)
    );
    app.on_key(key(KeyCode::End));
    assert_eq!(
        app.highlighted_setting().map(|r| r.key),
        SettingKey::ALL.last().copied()
    );
    app.on_key(key(KeyCode::Home));
    assert_eq!(
        app.highlighted_setting().map(|r| r.key),
        Some(SettingKey::HideThinking)
    );
}

#[test]
fn arrows_on_an_empty_filtered_list_do_nothing() {
    let mut app = settings_app();
    for c in "zzzz".chars() {
        app.on_key(key(KeyCode::Char(c)));
    }
    assert!(app.setting_rows().is_empty(), "nothing matches zzzz");
    app.on_key(key(KeyCode::Up));
    app.on_key(key(KeyCode::Down));
    assert!(app.highlighted_setting().is_none());
    assert_eq!(app.settings_picker.as_ref().unwrap().selected, 0);
}

#[test]
fn enter_and_space_both_cycle_the_highlighted_setting() {
    for press in [key(KeyCode::Enter), space()] {
        let mut app = settings_app();
        assert_eq!(
            app.on_key(press),
            Action::SettingChanged(SettingKey::HideThinking)
        );
        assert!(!app.settings().hide_thinking, "the value moved");
        assert!(
            app.settings_picker.is_some(),
            "the menu stays open so several knobs can be set in one visit"
        );
    }
}

#[test]
fn the_permission_row_routes_through_the_shift_tab_path() {
    // One state, two doors: cycling here must produce the same action
    // Shift+Tab does, so the gate, the persisted project entry and the
    // queued-request sweep all still happen.
    let mut app = settings_app();
    type_query(&mut app, "permission");
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SetPermissionMode(PermissionMode::Edit)
    );
    assert_eq!(app.permission_mode(), Some(PermissionMode::Edit));
}

#[test]
fn changing_an_unavailable_setting_says_why_it_cannot_instead() {
    // The host can't run checkpoints — the row says `unavailable`, and a press
    // of any key that would change it raises a toast rather than silently
    // doing nothing.
    let mut app = settings_app();
    // The directory had turned checkpoints on; this host can't serve them.
    app.settings_mut().checkpoints = true;
    app.set_setting_availability(SettingAvailability {
        checkpoints: false,
        hooks: true,
        skills: true,
        mcp: true,
        native_tools: true,
        imagegen: true,
        images: true,
        terminal_title: true,
        telemetry: true,
        update_check: true,
        announcements: true,
    });
    type_query(&mut app, "checkpoint");
    let row = app.highlighted_setting().unwrap();
    assert!(!row.available);
    assert_eq!(row.value, "unavailable");
    let reason = row.key.unavailable_reason().expect("a reason");
    for press in [
        key(KeyCode::Enter),
        space(),
        key(KeyCode::Left),
        key(KeyCode::Right),
    ] {
        assert_eq!(
            app.on_key(press),
            Action::Toast(format!("Can't change Checkpoints: {reason}"))
        );
    }
    assert!(app.settings().checkpoints, "the preference is untouched");
}

#[test]
fn typing_filters_on_the_label_and_the_description() {
    let mut app = settings_app();
    type_query(&mut app, "retry");
    assert_eq!(labels(&app), vec!["Error retry"]);
    assert_eq!(
        app.highlighted_setting().map(|r| r.key),
        Some(SettingKey::ErrorRetry),
        "the highlight re-seats on the narrowed list"
    );

    // The description is matched too, so a user who knows the concept but not
    // our label still finds the row.
    app.on_key(key(KeyCode::Esc));
    type_query(&mut app, "agents.md");
    assert_eq!(labels(&app), vec!["Project docs"]);

    // The row that folds scratchpad edits into the collapsed line says so
    // (docs/tools/tool-groups.md *Scratchpad edits*).
    app.on_key(key(KeyCode::Esc));
    type_query(&mut app, "scratchpad");
    assert_eq!(labels(&app), vec!["Verbose output"]);
}

#[test]
fn typing_a_one_word_setting_name_highlights_that_setting() {
    // The search matches descriptions too, so a description that names
    // another row puts itself first for a user typing that row's name — the
    // Verbose output row listing MCP calls took `mcp` from the MCP switch
    // (smoke Phase 152).
    for &key in SettingKey::ALL.iter() {
        let label = key.label();
        if label.contains(' ') {
            continue;
        }
        let mut app = settings_app();
        type_query(&mut app, &label.to_lowercase());
        assert_eq!(
            app.highlighted_setting().map(|r| r.key),
            Some(key),
            "typing {label:?} lists {:?}",
            labels(&app)
        );
    }
}

#[test]
fn the_search_is_case_insensitive_and_backspace_pops_it() {
    let mut app = settings_app();
    type_query(&mut app, "TOOLS");
    let shouted = labels(&app);
    assert_eq!(shouted, vec!["Tools"]);
    for _ in 0..5 {
        app.on_key(key(KeyCode::Backspace));
    }
    assert_eq!(
        labels(&app).len(),
        SettingKey::ALL.len(),
        "back to everything"
    );
    type_query(&mut app, "tools");
    assert_eq!(labels(&app), shouted, "case makes no difference");
}

#[test]
fn space_cycles_rather_than_typing_even_mid_search() {
    // Space is the cycle key everywhere in this menu — which is exactly why a
    // setting label can never need one to be found.
    let mut app = settings_app();
    type_query(&mut app, "tools");
    assert_eq!(
        app.on_key(space()),
        Action::SettingChanged(SettingKey::Tools)
    );
    assert!(!app.settings().tools);
    assert_eq!(labels(&app), vec!["Tools"], "the query survived");
}

#[test]
fn a_query_matching_nothing_lists_nothing_and_enter_is_inert() {
    let mut app = settings_app();
    type_query(&mut app, "zzz");
    assert!(app.setting_rows().is_empty());
    assert!(app.highlighted_setting().is_none());
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
}

#[test]
fn esc_clears_a_query_first_then_closes() {
    let mut app = settings_app();
    type_query(&mut app, "tools");
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(
        app.settings_picker.is_some(),
        "the first Esc cleared the query"
    );
    assert_eq!(labels(&app).len(), SettingKey::ALL.len());
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CloseSettings);
    assert!(app.settings_picker.is_none());
}

#[test]
fn ctrl_c_closes_the_menu_and_never_quits() {
    let mut app = settings_app();
    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(app.on_key(ctrl_c), Action::CloseSettings);
    assert!(app.settings_picker.is_none());
}

#[test]
fn the_menu_owns_every_key_while_open() {
    // Ctrl+O, Ctrl+D, Shift+Tab and Ctrl+T all do something drastic in the
    // composer; none of them may fire out from under an open menu (the
    // `/model` rule).
    let mut app = settings_app();
    for k in [
        KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL),
        KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL),
        KeyEvent::new(KeyCode::BackTab, KeyModifiers::NONE),
        KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL),
    ] {
        assert_eq!(app.on_key(k), Action::None, "{k:?} leaked out of the menu");
        assert_eq!(app.view, View::Conversation);
        assert!(app.settings_picker.is_some());
    }
}

#[test]
fn the_slash_command_opens_it() {
    let mut app = App::new();
    type_chars(&mut app, "/settings");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::OpenSettings);
}

#[test]
fn the_settings_command_works_mid_turn() {
    // Like `/model` and `/login` it only replaces the composer — the running
    // turn streams on its own thread, untouched.
    let mut app = App::new();
    app.begin_stream();
    type_chars(&mut app, "/settings");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::OpenSettings);
}

#[test]
fn auto_compaction_obeys_the_setting() {
    // The one knob whose whole effect is a pure gate: with it off the loop's
    // idle check never fires, however full the window is.
    let mut app = App::new();
    app.record_user_message("a long-running conversation");
    app.set_context_window(Some(1_000));
    app.begin_stream();
    app.apply_usage(&crate::stream::TokenUsage {
        input: 950,
        ..crate::stream::TokenUsage::default()
    });
    app.finish_stream();
    app.end_turn(1);
    assert_eq!(
        app.compaction_window(),
        Some(1_000),
        "the turn compacts against the window"
    );
    app.settings_mut().auto_compact = false;
    assert_eq!(app.compaction_window(), None);
}

#[test]
fn the_permission_row_with_no_gate_says_why_it_cannot_change() {
    // `ALTER_ZERO_PERMISSIONS=0`: there is no mode to change, so the row
    // answers as any unavailable one does and names what turned it off.
    let mut app = settings_app();
    app.set_permission_mode(None);
    type_query(&mut app, "permission");
    for press in [key(KeyCode::Enter), key(KeyCode::Right)] {
        match app.on_key(press) {
            Action::Toast(text) => {
                assert!(text.starts_with("Can't change Permission mode: "), "{text}");
                assert!(text.contains("ALTER_ZERO_PERMISSIONS"), "{text}");
            }
            other => panic!("expected an explanatory toast, got {other:?}"),
        }
    }
    assert_eq!(app.permission_mode(), None);
}

// --- ←/→ along the values a row offers (docs/config/settings.md *Keys*) ---

#[test]
fn left_and_right_move_the_highlighted_setting_and_stop_at_its_ends() {
    // The strip on screen has ends, as the /effort slider does; Enter is the
    // key that comes round.
    let mut app = settings_app();
    type_query(&mut app, "retry");
    let changed = Action::SettingChanged(SettingKey::ErrorRetry);
    assert_eq!(app.on_key(key(KeyCode::Right)), changed);
    assert_eq!(app.settings().error_retry, 5, "on from 3");
    assert_eq!(app.on_key(key(KeyCode::Right)), changed);
    assert_eq!(app.settings().error_retry, 10);
    assert_eq!(app.on_key(key(KeyCode::Right)), Action::None, "the end");
    assert_eq!(app.settings().error_retry, 10);
    assert_eq!(app.on_key(key(KeyCode::Left)), changed, "and back");
    assert_eq!(app.settings().error_retry, 5);
    assert_eq!(app.on_key(key(KeyCode::Enter)), changed);
    assert_eq!(app.on_key(key(KeyCode::Enter)), changed);
    assert_eq!(app.settings().error_retry, 0, "Enter wraps past 10");
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::None, "the start");
    assert_eq!(app.settings().error_retry, 0);
    assert_eq!(labels(&app), vec!["Error retry"], "the search is untouched");
}

#[test]
fn left_from_manual_never_reaches_master() {
    // The posture steps through the same Shift+Tab path the cycle does, and
    // an arrow that wrapped would hand the session every permission at once.
    let mut app = settings_app();
    type_query(&mut app, "permission");
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::None);
    assert_eq!(app.permission_mode(), Some(PermissionMode::Manual));
    for mode in [
        PermissionMode::Edit,
        PermissionMode::Auto,
        PermissionMode::Master,
    ] {
        assert_eq!(
            app.on_key(key(KeyCode::Right)),
            Action::SetPermissionMode(mode)
        );
        assert_eq!(app.permission_mode(), Some(mode));
    }
    assert_eq!(app.on_key(key(KeyCode::Right)), Action::None, "the end");
    assert_eq!(
        app.on_key(key(KeyCode::Left)),
        Action::SetPermissionMode(PermissionMode::Auto)
    );
}

#[test]
fn an_arrow_moves_verbose_output_as_whole_as_enter_does() {
    // The row has work to do in the pure core whichever key moved it: the
    // open group's reads are cells of their own from here
    // (docs/tools/tool-groups.md).
    let mut app = settings_app();
    app.start_tool("Read", "a.rs", None);
    app.end_tool("1 a", true);
    app.place_resolved_tool();
    assert!(app.tool_group_range().is_some(), "a group is open");
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(key(KeyCode::Left)),
        Action::SettingChanged(SettingKey::Verbose)
    );
    assert!(app.settings().verbose);
    assert_eq!(app.tool_group_range(), None, "let go");
}

#[test]
fn arrows_with_nothing_listed_are_inert() {
    let mut app = settings_app();
    type_query(&mut app, "zzz");
    for code in [KeyCode::Left, KeyCode::Right] {
        assert_eq!(app.on_key(key(code)), Action::None);
    }
}
