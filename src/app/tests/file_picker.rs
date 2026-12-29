//! The `@` file picker (`docs/input/file-search.md`).

use super::*;
use crate::mcp::ResourceMention;

// ===== `@` file picker (docs/input/file-search.md) =====

#[test]
fn typing_at_opens_the_file_picker() {
    let mut app = App::new();
    type_str(&mut app, "see @al");
    assert!(app.file_search.is_some());
    assert_eq!(app.file_search_query().as_deref(), Some("al"));
}

#[test]
fn the_file_picker_does_not_open_for_an_email() {
    let mut app = App::new();
    type_str(&mut app, "mail@host");
    assert!(app.file_search.is_none());
    assert_eq!(app.file_search_query(), None);
}

#[test]
fn esc_dismisses_the_file_picker_and_stays_dismissed_in_the_token() {
    let mut app = App::new();
    type_str(&mut app, "@a");
    assert!(app.file_search.is_some());
    assert_eq!(app.on_key(key(KeyCode::Esc)), Action::None);
    assert!(app.file_search.is_none());
    // Editing within the same token does not reopen it (sticky, like the palette).
    type_str(&mut app, "b");
    assert!(app.file_search.is_none());
}

#[test]
fn stale_file_matches_are_dropped() {
    let mut app = App::new();
    type_str(&mut app, "@ab");
    app.set_file_matches("a", vec![fm("axe")], false); // results for the OLD query
    assert!(app.file_search.as_ref().unwrap().matches.is_empty());
    app.set_file_matches("ab", vec![fm("abc")], false); // results for the live query
    assert_eq!(app.file_search.as_ref().unwrap().matches.len(), 1);
}

#[test]
fn file_matches_remember_whether_the_walk_stopped_short() {
    // A walk that reached its cap saw only part of the workspace: the picker
    // keeps that beside the matches, so its count can say the list may be
    // missing entries (docs/input/file-search.md).
    let mut app = App::new();
    type_str(&mut app, "@x");
    app.set_file_matches("x", vec![fm("x1")], true);
    assert!(app.file_search.as_ref().unwrap().truncated);
    // A later walk that saw everything clears it…
    app.set_file_matches("x", vec![fm("x1")], false);
    assert!(!app.file_search.as_ref().unwrap().truncated);
    // …and a stale result changes nothing, the flag included.
    app.set_file_matches("old", vec![fm("x1")], true);
    assert!(!app.file_search.as_ref().unwrap().truncated);
}

#[test]
fn a_shrinking_result_refresh_clamps_the_file_selection() {
    // An async refresh can come back with fewer matches than the row the
    // highlight sits on — the highlight must be pulled back in bounds or
    // Tab/Enter accept nothing (and the render highlights no row).
    let mut app = App::new();
    type_str(&mut app, "@x");
    app.set_file_matches("x", vec![fm("x1"), fm("x2"), fm("x3")], false);
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down)); // highlight the third match
    assert_eq!(app.file_search.as_ref().unwrap().selected, 2);
    app.set_file_matches("x", vec![fm("x9")], false); // the list shrank to one
    assert_eq!(app.file_search.as_ref().unwrap().selected, 0, "clamped");
    assert_eq!(
        app.highlighted_file().map(|m| m.path.as_str()),
        Some("x9"),
        "the highlight lands on a real row"
    );
}

#[test]
fn an_empty_result_refresh_leaves_a_harmless_selection() {
    let mut app = App::new();
    type_str(&mut app, "@x");
    app.set_file_matches("x", vec![fm("x1"), fm("x2")], false);
    app.on_key(key(KeyCode::Down));
    app.set_file_matches("x", Vec::new(), false); // everything filtered away
    assert_eq!(app.file_search.as_ref().unwrap().selected, 0);
    assert!(app.highlighted_file().is_none(), "nothing to accept");
    assert_eq!(
        app.on_key(key(KeyCode::Tab)),
        Action::None,
        "Tab with no match falls through harmlessly"
    );
}

/// The servers' resources, as `(name, server and URI)`.
fn offering(app: &mut App, resources: &[(&str, &str)]) {
    app.set_resource_mentions(
        resources
            .iter()
            .map(|(label, target)| ResourceMention {
                label: (*label).to_string(),
                target: (*target).to_string(),
            })
            .collect(),
    );
}

#[test]
fn a_servers_resources_follow_the_files() {
    // docs/extensions/mcp-resources.md
    let mut app = App::new();
    offering(
        &mut app,
        &[
            ("readme", "docs:lib://readme"),
            ("The spring bill", "shop:bill://4711"),
        ],
    );
    type_str(&mut app, "see @rea");
    assert!(
        app.file_search.as_ref().unwrap().resources.is_empty(),
        "nothing to choose from before the files are in, or the rows would move"
    );
    app.set_file_matches("rea", vec![fm("README.md")], false);
    let targets = |app: &App| -> Vec<String> {
        app.file_search
            .as_ref()
            .unwrap()
            .resources
            .iter()
            .map(|resource| resource.target.clone())
            .collect()
    };
    assert_eq!(targets(&app), ["docs:lib://readme"]);
    assert_eq!(app.highlighted_file().unwrap().path, "README.md");
    assert!(app.highlighted_resource().is_none());
    // One list to move through, wrapping at its ends.
    app.on_key(key(KeyCode::Down));
    assert!(app.highlighted_file().is_none());
    assert_eq!(app.highlighted_resource().unwrap().label, "readme");
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.highlighted_file().unwrap().path, "README.md");
    app.on_key(key(KeyCode::Up));
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.input.text(), "see @docs:lib://readme ");
    assert!(app.file_search.is_none());
}

#[test]
fn a_resource_is_found_by_what_it_is_called() {
    let mut app = App::new();
    offering(
        &mut app,
        &[
            ("Waybill", "shop:doc://4711"),
            ("readme", "docs:lib://readme"),
            ("Bill", "shop:doc://4712"),
        ],
    );
    type_str(&mut app, "@bill");
    app.set_file_matches("bill", Vec::new(), false);
    let fs = app.file_search.as_ref().unwrap();
    let found: Vec<&str> = fs.resources.iter().map(|r| r.target.as_str()).collect();
    assert_eq!(found, ["shop:doc://4712", "shop:doc://4711"]);
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(app.input.text(), "@shop:doc://4712 ");
    // One with a space in it holds together, as a path does.
    offering(&mut app, &[("Notes", "docs:file:///my notes.md")]);
    app.input.clear();
    type_str(&mut app, "@notes");
    app.set_file_matches("notes", Vec::new(), false);
    app.on_key(key(KeyCode::Enter));
    assert_eq!(app.input.text(), "\"@docs:file:///my notes.md\" ");
}

#[test]
fn resources_that_arrive_while_the_picker_is_open_join_it() {
    let mut app = App::new();
    offering(&mut app, &[("b", "docs:x://b")]);
    type_str(&mut app, "@x");
    app.set_file_matches("x", vec![fm("x1")], false);
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.highlighted_resource().unwrap().label, "b");
    // Another lands above the highlighted one, which keeps the highlight.
    offering(&mut app, &[("a", "docs:x://a"), ("b", "docs:x://b")]);
    assert_eq!(app.highlighted_resource().unwrap().label, "b");
    // Its server gone, the highlight stays on a row there is.
    offering(&mut app, &[]);
    assert_eq!(app.highlighted_file().unwrap().path, "x1");
}

#[test]
fn the_file_picker_stays_closed_in_shell_mode() {
    let mut app = App::new();
    type_str(&mut app, "!ls @a");
    assert!(app.shell_mode);
    assert!(app.file_search.is_none());
}

#[test]
fn accepting_a_path_with_spaces_quotes_it() {
    let mut app = App::new();
    type_str(&mut app, "@my");
    app.set_file_matches("my", vec![fm("my docs/notes.md")], false);
    app.on_key(key(KeyCode::Enter));
    assert_eq!(app.input.text(), "\"my docs/notes.md\" ");
}
