//! The startup review's state and key map (`docs/config/config-review.md`).

use super::*;

use crate::trust::HookIdentity;

fn hook_item(command: &str) -> ReviewItem {
    hook_at("/home/u/.alter-zero/hooks.json", command)
}

fn hook_at(source: &str, command: &str) -> ReviewItem {
    ReviewItem {
        key: ReviewKey::Hook {
            source: source.to_string(),
            identity: HookIdentity {
                event: "Stop".to_string(),
                matcher: String::new(),
                command: command.to_string(),
            },
        },
        title: "Stop".to_string(),
        detail: vec![command.to_string()],
        change: None,
        checked: true,
    }
}

fn server_item(name: &str) -> ReviewItem {
    ReviewItem {
        key: ReviewKey::Server {
            source: "/repo/.mcp.json".to_string(),
            name: name.to_string(),
            fingerprint: "fixture".into(),
        },
        title: format!("{name} · stdio"),
        detail: vec![format!("npx -y {name}")],
        change: None,
        checked: true,
    }
}

fn hooks_page(commands: &[&str]) -> ReviewPage {
    ReviewPage::new(
        ReviewKind::Hooks,
        vec![ReviewSection {
            scope: Some("User".to_string()),
            path: "~/.alter-zero/hooks.json".to_string(),
            items: commands.iter().map(|c| hook_item(c)).collect(),
        }],
    )
}

fn servers_page(names: &[&str]) -> ReviewPage {
    ReviewPage::new(
        ReviewKind::McpServers,
        vec![ReviewSection {
            scope: None,
            path: "~/repo/.mcp.json".to_string(),
            items: names.iter().map(|n| server_item(n)).collect(),
        }],
    )
}

fn page(app: &App) -> &ReviewPage {
    app.config_review
        .as_ref()
        .and_then(|review| review.pages.first())
        .expect("a review page is open")
}

fn checked(app: &App) -> Vec<bool> {
    page(app).items().map(|item| item.checked).collect()
}

fn answer_page(app: &mut App, code: KeyCode) -> ReviewAnswer {
    let Action::ReviewAnswered(answer) = app.on_key(key(code)) else {
        panic!("{code:?} should answer the visible page");
    };
    answer
}

#[test]
fn a_review_opens_on_its_first_item_with_everything_selected() {
    let mut app = App::new();
    app.shortcuts_open = true;
    type_chars(&mut app, "/he");
    assert!(app.command_menu.is_some());
    app.open_config_review(vec![
        hooks_page(&["./a.sh", "./b.sh"]),
        servers_page(&["gh"]),
    ]);
    // The review replaces the composer, so the bands sharing it go.
    assert!(app.command_menu.is_none());
    assert!(!app.shortcuts_open);
    let review = app.config_review.as_ref().expect("the review is open");
    assert_eq!(review.total, 2);
    assert_eq!(review.pages.len(), 2);
    assert_eq!(page(&app).kind, ReviewKind::Hooks);
    assert_eq!(page(&app).selected, 0);
    // Everything starts selected (Claude Code's default).
    assert_eq!(checked(&app), vec![true, true]);
}

#[test]
fn a_review_with_nothing_to_decide_opens_nothing() {
    let mut app = App::new();
    app.open_config_review(Vec::new());
    assert!(app.config_review.is_none());
    // A page with no items is nothing to decide either.
    app.open_config_review(vec![hooks_page(&[])]);
    assert!(app.config_review.is_none());
}

#[test]
fn space_toggles_the_highlighted_item_only() {
    let mut app = App::new();
    app.open_config_review(vec![hooks_page(&["./a.sh", "./b.sh"])]);
    assert_eq!(app.on_key(key(KeyCode::Char(' '))), Action::None);
    assert_eq!(checked(&app), vec![false, true]);
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Char(' ')));
    assert_eq!(checked(&app), vec![false, false]);
    app.on_key(key(KeyCode::Char(' ')));
    assert_eq!(checked(&app), vec![false, true]);
    // On an action row Space selects nothing.
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Char(' ')));
    assert_eq!(checked(&app), vec![false, true]);
    assert!(app.config_review.is_some(), "Space never answers the page");
}

#[test]
fn the_arrows_walk_the_items_then_the_two_actions_wrapping_at_the_ends() {
    let mut app = App::new();
    app.open_config_review(vec![hooks_page(&["./a.sh", "./b.sh"])]);
    let at = |app: &App| page(app).selected;
    for expected in [1, 2, 3, 0] {
        app.on_key(key(KeyCode::Down));
        assert_eq!(at(&app), expected);
    }
    app.on_key(key(KeyCode::Up));
    assert_eq!(
        at(&app),
        3,
        "↑ from the first item wraps to the last action"
    );
    app.on_key(key(KeyCode::Home));
    assert_eq!(at(&app), 0);
    app.on_key(key(KeyCode::End));
    assert_eq!(at(&app), 3);
    assert_eq!(page(&app).action_at(3), Some(ReviewChoice::Decline));
    assert_eq!(page(&app).action_at(2), Some(ReviewChoice::Confirm));
    assert_eq!(page(&app).action_at(1), None, "an item row is no action");
}

#[test]
fn enter_on_an_item_confirms_the_selection() {
    let mut app = App::new();
    app.open_config_review(vec![hooks_page(&["./a.sh", "./b.sh"])]);
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Char(' ')));
    let Action::ReviewAnswered(answer) = app.on_key(key(KeyCode::Enter)) else {
        panic!("Enter answers the page");
    };
    assert_eq!(answer.kind, ReviewKind::Hooks);
    assert!(answer.confirmed);
    let choices: Vec<bool> = answer.choices.iter().map(|(_, on)| *on).collect();
    assert_eq!(choices, vec![true, false]);
    assert_eq!(answer.choices[1].0, hook_item("./b.sh").key);
    assert!(
        app.config_review.is_none(),
        "the last page closes the review"
    );
}

#[test]
fn enter_on_the_first_action_confirms_and_on_the_second_declines() {
    let mut app = App::new();
    app.open_config_review(vec![servers_page(&["gh"])]);
    app.on_key(key(KeyCode::Down));
    let Action::ReviewAnswered(answer) = app.on_key(key(KeyCode::Enter)) else {
        panic!("Enter on the first action answers the page");
    };
    assert!(answer.confirmed);
    assert_eq!(answer.kind, ReviewKind::McpServers);

    let mut app = App::new();
    app.open_config_review(vec![servers_page(&["gh"])]);
    app.on_key(key(KeyCode::End));
    let Action::ReviewAnswered(answer) = app.on_key(key(KeyCode::Enter)) else {
        panic!("Enter on the second action answers the page");
    };
    assert!(!answer.confirmed);
    // The choices still report each item, so the boundary knows what the
    // decline covered.
    assert_eq!(answer.choices.len(), 1);
}

#[test]
fn esc_declines_the_page() {
    let mut app = App::new();
    app.open_config_review(vec![hooks_page(&["./a.sh"])]);
    let Action::ReviewAnswered(answer) = app.on_key(key(KeyCode::Esc)) else {
        panic!("Esc answers the page");
    };
    assert!(!answer.confirmed);
    assert!(app.config_review.is_none());
}

#[test]
fn ctrl_c_quits_without_answering_anything() {
    // The way out of a review the user did not mean to face: nothing is
    // decided — Esc on the servers page would record every server disabled
    // — so nothing it asked about runs, and the next launch asks again.
    let mut app = App::new();
    app.open_config_review(vec![hooks_page(&["./a.sh"]), servers_page(&["gh"])]);
    assert_eq!(
        app.on_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        Action::Quit
    );
}

#[test]
fn ctrl_c_closes_a_review_the_user_opened_like_a_picker() {
    // Opened on purpose — **Hooks** turned on in `/settings` — the review is
    // a picker the user asked for, and its Ctrl+C closes it the pickers'
    // way: nothing answered, nothing recorded, the session goes on.
    let mut app = App::new();
    app.open_requested_review(vec![hooks_page(&["./a.sh"])]);
    assert!(app.config_review.as_ref().is_some_and(|r| r.requested));
    assert_eq!(
        app.on_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        Action::None
    );
    assert!(app.config_review.is_none());
    // The startup review is not one the user asked for.
    app.open_config_review(vec![hooks_page(&["./a.sh"])]);
    assert!(app.config_review.as_ref().is_some_and(|r| !r.requested));
}

#[test]
fn answering_a_page_moves_on_to_the_next() {
    let mut app = App::new();
    app.open_config_review(vec![hooks_page(&["./a.sh"]), servers_page(&["gh", "docs"])]);
    let Action::ReviewAnswered(first) = app.on_key(key(KeyCode::Enter)) else {
        panic!("Enter answers the hooks page");
    };
    assert_eq!(first.kind, ReviewKind::Hooks);
    let review = app
        .config_review
        .as_ref()
        .expect("the servers page follows");
    assert_eq!(review.total, 2, "the counter keeps the review's whole size");
    assert_eq!(review.pages.len(), 1);
    assert_eq!(page(&app).kind, ReviewKind::McpServers);
    assert_eq!(page(&app).selected, 0);
    let Action::ReviewAnswered(second) = app.on_key(key(KeyCode::Esc)) else {
        panic!("Esc answers the servers page");
    };
    assert_eq!(second.kind, ReviewKind::McpServers);
    assert!(app.config_review.is_none());
}

#[test]
fn the_review_owns_every_other_key() {
    let mut app = App::new();
    app.open_config_review(vec![hooks_page(&["./a.sh"])]);
    for code in [
        KeyCode::Char('x'),
        KeyCode::Char('/'),
        KeyCode::Tab,
        KeyCode::Left,
    ] {
        assert_eq!(app.on_key(key(code)), Action::None, "{code:?}");
    }
    assert!(app.input.is_empty(), "nothing reached the composer");
    assert!(app.command_menu.is_none());
    assert!(app.config_review.is_some());
}

#[test]
fn a_server_answer_keeps_the_reviews_origin_if_a_replacement_needs_another_page() {
    let answer = |requested| {
        let mut app = App::new();
        let pages = vec![servers_page(&["probe"])];
        if requested {
            app.open_requested_review(pages);
        } else {
            app.open_config_review(pages);
        }
        app.on_key(key(KeyCode::Enter))
    };
    for requested in [false, true] {
        let Action::ReviewAnswered(answer) = answer(requested) else {
            panic!("Enter must answer the server page");
        };
        assert_eq!(answer.requested, requested);
        assert_eq!(answer.choices[0].0, server_item("probe").key);
    }
}

#[test]
fn a_page_opened_over_an_open_review_queues_behind_it_once() {
    let mut app = App::new();
    app.open_config_review(vec![servers_page(&["gh"])]);
    app.open_config_review(vec![hooks_page(&["./a.sh"])]);
    let review = app.config_review.as_ref().expect("still open");
    assert_eq!(review.total, 2);
    assert_eq!(
        page(&app).kind,
        ReviewKind::McpServers,
        "the page on screen stays"
    );
    // A page of a kind already queued is not asked twice, but gains new keys.
    app.open_requested_review(vec![hooks_page(&["./a.sh", "./b.sh", "./b.sh"])]);
    assert_eq!(app.config_review.as_ref().map(|r| r.pages.len()), Some(2));
    assert_eq!(
        answer_page(&mut app, KeyCode::Enter).kind,
        ReviewKind::McpServers
    );
    let hooks = answer_page(&mut app, KeyCode::Enter);
    assert_eq!(hooks.kind, ReviewKind::Hooks);
    assert!(!hooks.requested);
    assert_eq!(
        hooks.choices,
        [
            (hook_item("./a.sh").key, true),
            (hook_item("./b.sh").key, true)
        ]
    );
    assert!(app.config_review.is_none());
}

#[test]
fn a_batch_opens_one_page_per_kind_and_asks_about_each_key_once() {
    let mut app = App::new();
    app.open_requested_review(vec![
        servers_page(&["gh", "gh"]),
        hooks_page(&[]),
        servers_page(&["gh", "docs"]),
    ]);
    let review = app.config_review.as_ref().unwrap();
    assert_eq!((review.position(), review.total), (1, 1));
    assert_eq!(page(&app), &servers_page(&["gh", "docs"]));
    assert!(matches!(
        app.on_key(key(KeyCode::Enter)),
        Action::ReviewAnswered(_)
    ));
}

#[test]
fn a_plugin_finishing_over_hooks_keeps_the_visible_selection_and_groups_new_keys_for_later() {
    let mut app = App::new();
    app.open_requested_review(vec![hooks_page(&["./a.sh", "./run.sh"])]);
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Char(' ')));
    let visible = page(&app).clone();

    let path = "/plugins/demo/hooks.json";
    let plugin = ReviewSection {
        scope: Some("Plugin demo".into()),
        path: path.into(),
        items: vec![hook_at(path, "./run.sh")],
    };
    let mut incoming = hooks_page(&["./run.sh", "./b.sh"]);
    incoming.sections.push(plugin.clone());
    app.open_requested_review(vec![incoming.clone()]);
    app.open_requested_review(vec![incoming, hooks_page(&["./c.sh"])]);
    assert_eq!(app.config_review.as_ref().unwrap().pages.len(), 1);
    assert_eq!(page(&app), &visible);

    // Enter on the unticked item still confirms just the original selection.
    let answer = answer_page(&mut app, KeyCode::Enter);
    assert!(answer.confirmed && answer.requested);
    assert_eq!(
        answer.choices,
        [
            (hook_item("./a.sh").key, true),
            (hook_item("./run.sh").key, false)
        ]
    );
    let mut follow_up = hooks_page(&["./b.sh", "./c.sh"]);
    follow_up.sections.push(plugin);
    assert_eq!(page(&app), &follow_up);
    let review = app.config_review.as_ref().unwrap();
    assert_eq!((review.position(), review.total), (2, 2));
    assert!(answer_page(&mut app, KeyCode::Esc).requested);
    assert!(app.config_review.is_none());
}

#[test]
fn a_stale_mcp_answer_neither_enables_nor_disables_unseen_servers() {
    // Same source and name, but not the entry the user saw.
    let mut incoming = servers_page(&["probe", "docs"]);
    let replacement = &mut incoming.sections[0].items[0];
    let ReviewKey::Server { fingerprint, .. } = &mut replacement.key else {
        unreachable!();
    };
    *fingerprint = "changed".into();
    replacement.detail = vec!["new-probe".into()];
    replacement.change = Some(ItemChange::Parts(vec!["the command line".into()]));

    for (move_to, press, confirmed) in [
        (KeyCode::Home, KeyCode::Enter, true),
        (KeyCode::Down, KeyCode::Enter, true),
        (KeyCode::End, KeyCode::Enter, false),
        (KeyCode::Home, KeyCode::Esc, false),
    ] {
        let mut app = App::new();
        app.open_config_review(vec![servers_page(&["probe"])]);
        app.on_key(key(move_to));
        app.open_requested_review(vec![incoming.clone()]);
        let answer = answer_page(&mut app, press);
        assert_eq!(answer.confirmed, confirmed);
        assert!(!answer.requested);
        assert_eq!(answer.choices, [(server_item("probe").key, true)]);

        // The boundary can also re-offer a replacement on applying the old answer.
        app.open_config_review(vec![incoming.clone()]);
        assert_eq!(page(&app), &incoming);
        app.on_key(key(KeyCode::Char(' ')));
        let fresh = answer_page(&mut app, KeyCode::Enter);
        assert!(!fresh.requested);
        assert_eq!(
            fresh.choices[0],
            (incoming.sections[0].items[0].key.clone(), false)
        );
        assert!(app.config_review.is_none());
    }
}

#[test]
fn a_plugin_can_extend_both_pages_without_displacing_the_next_or_repeating_old_keys() {
    let mut app = App::new();
    app.open_config_review(vec![hooks_page(&["a"]), servers_page(&["one"])]);
    app.open_requested_review(vec![hooks_page(&["b"]), servers_page(&["two"])]);
    let review = app.config_review.as_ref().unwrap();
    assert_eq!(review.pages.len(), 2);
    assert_eq!((review.position(), review.total), (1, 3));
    assert_eq!(
        answer_page(&mut app, KeyCode::Enter).choices,
        [(hook_item("a").key, true)]
    );
    assert_eq!(page(&app), &servers_page(&["one", "two"]));
    app.open_requested_review(vec![hooks_page(&["b", "c"])]);
    answer_page(&mut app, KeyCode::Enter);
    assert_eq!(page(&app), &hooks_page(&["b", "c"]));
    let review = app.config_review.as_ref().unwrap();
    assert_eq!((review.position(), review.total), (3, 3));
    answer_page(&mut app, KeyCode::Enter);
    assert!(app.config_review.is_none());
}

#[test]
fn a_page_counts_its_new_and_changed_items() {
    let mut changed = hook_item("./b.sh");
    changed.change = Some(ItemChange::Was("./old.sh".to_string()));
    let page = ReviewPage::new(
        ReviewKind::Hooks,
        vec![ReviewSection {
            scope: None,
            path: "~/x".to_string(),
            items: vec![hook_item("./a.sh"), changed],
        }],
    );
    assert_eq!(page.counts(), (1, 1));
    assert_eq!(page.item_count(), 2);
}
