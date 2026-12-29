//! The inline `/skills` menu's state and key map (`docs/extensions/skills.md`).

use super::*;

use crate::skills::SkillMetadata;
use std::collections::BTreeSet;
use std::path::PathBuf;

fn meta(name: &str, description: &str) -> SkillMetadata {
    SkillMetadata {
        name: name.to_string(),
        description: description.to_string(),
        dir: PathBuf::from("/skills").join(name),
        path: PathBuf::from("/skills").join(name).join("SKILL.md"),
        plugin: None,
        mcp: None,
        invocation: crate::skills::SkillInvocation::default(),
    }
}

/// An app with the menu open over three skills, none turned off.
fn skills_app() -> App {
    let mut app = App::new();
    app.open_skills_menu(
        vec![
            meta("commit", "Write a commit message"),
            meta("dataviz", "Charts and dashboards"),
            meta("pdf", "Extract text from PDFs"),
        ],
        BTreeSet::new(),
        true,
        vec!["~/.claude/skills".to_string()],
    );
    app
}

fn space() -> KeyEvent {
    key(KeyCode::Char(' '))
}

#[test]
fn the_menu_lists_every_skill_with_its_state() {
    let app = skills_app();
    let rows = app.skill_menu_rows();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].name, "commit");
    assert_eq!(rows[0].description, "Write a commit message");
    assert!(rows.iter().all(|row| row.enabled), "all on by default");
}

#[test]
fn a_row_says_what_to_type_for_its_skill() {
    // docs/input/slash-skills.md: `/name` where that runs the skill, and the
    // mention where it doesn't — the model's own skill, and one whose name a
    // command keeps.
    let kept = |name: &str, user: bool, model: bool| SkillMetadata {
        mcp: None,
        invocation: crate::skills::SkillInvocation { user, model },
        ..meta(name, "d")
    };
    let mut app = App::new();
    app.open_skills_menu(
        vec![
            meta("commit", "d"),
            kept("deploy", true, false),
            kept("house-rules", false, true),
            meta("init", "d"),
            kept("retired", false, false),
        ],
        BTreeSet::new(),
        true,
        Vec::new(),
    );
    let typed: Vec<String> = app
        .skill_menu_rows()
        .into_iter()
        .map(|row| row.typed)
        .collect();
    assert_eq!(
        typed,
        ["/commit", "/deploy", "$house-rules", "$init", "retired"]
    );
}

#[test]
fn a_servers_skills_row_says_where_it_is() {
    let info = crate::mcp::parse_skill(&serde_json::json!({"skill": {
        "uri": "skill://pdf/SKILL.md",
        "frontmatter": {"name": "pdf", "description": "Fill in PDF forms"},
        "resources": "dynamic",
    }}));
    let served = crate::mcp::McpSkill {
        server: "my docs".to_string(),
        info: std::sync::Arc::new(info.expect("a skill")),
    };
    let mut app = App::new();
    app.open_skills_menu(
        vec![
            meta("commit", "Write a commit message"),
            SkillMetadata::served("my_docs:pdf".to_string(), served),
        ],
        BTreeSet::new(),
        true,
        Vec::new(),
    );
    let rows = app.skill_menu_rows();
    assert_eq!(rows[0].served_by, None);
    assert_eq!(
        rows[1].served_by,
        Some(("my docs".to_string(), "skill://pdf/SKILL.md".to_string()))
    );
    assert_eq!(rows[1].typed, "/my_docs:pdf");
    // A search finds what a server serves by the server's name.
    app.on_key(key(KeyCode::Char('d')));
    app.on_key(key(KeyCode::Char('o')));
    assert_eq!(app.skill_menu_rows().len(), 1);
}

#[test]
fn a_disabled_skill_still_lists_showing_its_state() {
    // The whole point of the menu: a skill you turned off is exactly the one
    // you need to see to turn back on.
    let mut app = App::new();
    app.open_skills_menu(
        vec![meta("commit", "d"), meta("pdf", "d")],
        ["pdf".to_string()].into_iter().collect(),
        true,
        Vec::new(),
    );
    let rows = app.skill_menu_rows();
    assert_eq!(rows.len(), 2, "both listed");
    assert!(rows[0].enabled);
    assert!(!rows[1].enabled, "pdf reads as off");
}

#[test]
fn enter_toggles_the_highlighted_skill_and_reports_it() {
    let mut app = skills_app();
    let action = app.on_key(key(KeyCode::Enter));
    assert_eq!(
        action,
        Action::SkillToggled {
            name: "commit".to_string(),
            enabled: false,
        }
    );
    // The menu's own copy moved, so the row updates in the same frame rather
    // than waiting for the loop to hand the state back.
    assert!(!app.skill_menu_rows()[0].enabled);
    // …and again turns it back on.
    let action = app.on_key(key(KeyCode::Enter));
    assert_eq!(
        action,
        Action::SkillToggled {
            name: "commit".to_string(),
            enabled: true,
        }
    );
    assert!(app.skill_menu_rows()[0].enabled);
}

#[test]
fn space_toggles_too_and_never_reaches_the_search() {
    // The `/settings` menu's rule: space is the second toggle key, so a plain
    // space can't become a query character.
    let mut app = skills_app();
    assert!(matches!(app.on_key(space()), Action::SkillToggled { .. }));
    assert!(
        app.skills_menu.as_ref().expect("open").query.is_empty(),
        "the space never landed in the query"
    );
}

#[test]
fn the_menu_stays_open_across_toggles() {
    // Several skills get set in one visit — the menu is not a one-shot.
    let mut app = skills_app();
    app.on_key(key(KeyCode::Enter));
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Enter));
    assert!(app.skills_menu.is_some(), "still open");
    let rows = app.skill_menu_rows();
    assert!(!rows[0].enabled && !rows[1].enabled && rows[2].enabled);
}

#[test]
fn typing_narrows_the_list_by_name_or_description() {
    let mut app = skills_app();
    for c in "chart".chars() {
        app.on_key(key(KeyCode::Char(c)));
    }
    let rows = app.skill_menu_rows();
    assert_eq!(rows.len(), 1, "matched on the description: {rows:?}");
    assert_eq!(rows[0].name, "dataviz");
}

#[test]
fn a_toggle_under_a_search_names_the_row_it_shows() {
    // The action must name the *filtered* row, not the same index in the
    // unfiltered list — the classic off-by-a-filter bug.
    let mut app = skills_app();
    for c in "pdf".chars() {
        app.on_key(key(KeyCode::Char(c)));
    }
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::SkillToggled {
            name: "pdf".to_string(),
            enabled: false,
        }
    );
}

#[test]
fn esc_clears_the_query_first_then_closes() {
    let mut app = skills_app();
    app.on_key(key(KeyCode::Char('p')));
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(
        app.skills_menu
            .as_ref()
            .expect("still open")
            .query
            .is_empty(),
        "the first Esc only cleared the query"
    );
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::CloseSkillsMenu);
    assert!(app.skills_menu.is_none());
}

#[test]
fn ctrl_c_closes_the_menu_rather_than_quitting() {
    let mut app = skills_app();
    assert_eq!(
        app.on_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        Action::CloseSkillsMenu
    );
    assert!(app.skills_menu.is_none());
}

#[test]
fn the_selection_clamps_to_the_filtered_rows() {
    let mut app = skills_app();
    app.on_key(key(KeyCode::End));
    assert_eq!(app.skills_menu.as_ref().expect("open").selected, 2);
    // Narrowing to one row must not leave the highlight past the end.
    for c in "commit".chars() {
        app.on_key(key(KeyCode::Char(c)));
    }
    assert_eq!(app.skills_menu.as_ref().expect("open").selected, 0);
    assert_eq!(app.highlighted_skill().expect("a row").name, "commit");
}

#[test]
fn an_empty_menu_toggles_nothing() {
    // No skills discovered: the menu still opens (it names where one goes),
    // but Enter has nothing to flip and must not panic.
    let mut app = App::new();
    app.open_skills_menu(Vec::new(), BTreeSet::new(), true, vec!["~/x".to_string()]);
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert!(app.skill_menu_rows().is_empty());
    assert!(app.skills_menu.is_some(), "still open");
}

#[test]
fn opening_the_menu_abandons_the_bands_it_replaces() {
    // It takes the composer, so the palette / `?` band / file picker that were
    // using it must go — the `/settings` menu's rule.
    let mut app = App::new();
    app.on_key(key(KeyCode::Char('?')));
    assert!(app.shortcuts_open);
    app.open_skills_menu(vec![meta("commit", "d")], BTreeSet::new(), true, Vec::new());
    assert!(!app.shortcuts_open);
    assert!(app.command_menu.is_none() && app.file_search.is_none());
}

#[test]
fn the_session_off_note_rides_the_menu() {
    // The rows still browse and toggle with the /settings switch off; the note
    // is what stops that reading as "my toggles do nothing".
    let mut app = App::new();
    app.open_skills_menu(
        vec![meta("commit", "d")],
        BTreeSet::new(),
        false,
        Vec::new(),
    );
    assert!(!app.skills_menu.as_ref().expect("open").session_enabled);
}

#[test]
fn the_enabled_count_counts_the_skills_that_are_on() {
    // The header's `{n} skills · {k} enabled` — every skill starts on, and a
    // toggle moves the count in the same frame as the row.
    let mut app = skills_app();
    let menu = app.skills_menu.as_ref().expect("open");
    assert_eq!((menu.skills.len(), menu.enabled_count()), (3, 3));
    app.on_key(key(KeyCode::Enter));
    let menu = app.skills_menu.as_ref().expect("still open");
    assert_eq!(menu.enabled_count(), 2, "commit went off");
}

#[test]
fn the_enabled_count_ignores_a_disabled_name_not_installed_here() {
    // `skills.json` keeps a disabled name this checkout doesn't have (the same
    // file serves another machine where it does exist), so counting
    // `skills - disabled` would report one skill fewer on than is.
    let mut app = App::new();
    app.open_skills_menu(
        vec![meta("commit", "d"), meta("pdf", "d")],
        ["pdf".to_string(), "elsewhere-only".to_string()]
            .into_iter()
            .collect(),
        true,
        Vec::new(),
    );
    assert_eq!(
        app.skills_menu.as_ref().expect("open").enabled_count(),
        1,
        "only pdf is off here"
    );
}

#[test]
fn arrows_wrap_the_selection_at_both_ends() {
    let mut app = skills_app();
    app.on_key(key(KeyCode::Up));
    assert_eq!(
        app.skills_menu.as_ref().unwrap().selected,
        2,
        "Up from the first row wraps to the last"
    );
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.skills_menu.as_ref().unwrap().selected,
        0,
        "Down from the last row wraps back to the first"
    );
}
