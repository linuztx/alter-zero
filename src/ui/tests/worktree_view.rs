//! The `/worktree` page's screens (`docs/sessions/worktree.md`).

use std::path::PathBuf;

use super::*;
use crate::app::{
    WORKTREE_HEAD_START, WorktreeCheckout, WorktreeConversation, WorktreePage, WorktreeRepo,
    WorktreeScreen,
};
use crate::ui::theme::{model_meta_color, model_selected_color, toast_error_color};
use crate::ui::wrap::cols;
use crate::worktree::Worktree;

const HEAD: &str = "3f2c1d9e8b7a6f5e4d3c2b1a0f9e8d7c6b5a4f3e";
const LINKED: &str = "/home/me/.alter-zero/worktrees/1a2b/app";

fn checkout(path: &str) -> WorktreeCheckout {
    WorktreeCheckout {
        worktree: Worktree {
            path: PathBuf::from(path),
            head: Some(HEAD.into()),
            ..Worktree::default()
        },
        display: path.replace("/home/me", "~"),
        changed: Some(0),
        unreachable: 0,
        conversation: None,
    }
}

/// The session in the main checkout (on `main`, two files changed); a
/// detached worktree with a change, two commits no branch reaches and a
/// conversation recorded in it; a locked checkout of a release branch.
fn repo() -> WorktreeRepo {
    let mut main = checkout("/home/me/dev/app");
    main.worktree.main = true;
    main.worktree.branch = Some("main".into());
    main.changed = Some(2);
    let mut linked = checkout(LINKED);
    linked.worktree.detached = true;
    linked.changed = Some(1);
    linked.unreachable = 2;
    linked.conversation = Some(WorktreeConversation {
        path: PathBuf::from("/home/me/.alter-zero/sessions/rollout-a.jsonl"),
        cwd: PathBuf::from(LINKED),
        name: "Fix the login form".into(),
        age: "2h ago".into(),
    });
    let mut release = checkout("/home/me/dev/app-release");
    release.worktree.branch = Some("release/2.0".into());
    release.worktree.locked = Some(String::new());
    WorktreeRepo {
        current: PathBuf::from("/home/me/dev/app"),
        prefix: String::new(),
        head: HEAD.into(),
        changed: 2,
        name: "app".into(),
        checkouts: vec![main, linked, release],
    }
}

/// An app with a conversation, the page on `screen` over `repo`.
fn page_on(screen: WorktreeScreen, repo: Option<WorktreeRepo>) -> App {
    let mut app = with_session();
    app.record_user_message("fix the login form");
    app.worktree_page = Some(WorktreePage {
        screen,
        repo,
        round: 1,
        error: None,
        elapsed: WORKTREE_HEAD_START,
    });
    app
}

/// `/worktree` just run, its repository read for `elapsed`.
pub(super) fn reading_for(elapsed: Duration) -> App {
    let mut app = page_on(WorktreeScreen::Reading, None);
    app.set_worktree_elapsed(elapsed);
    app
}

fn on(screen: WorktreeScreen) -> App {
    page_on(screen, Some(repo()))
}

/// One app per screen, the page's whole range.
fn every_screen() -> Vec<(&'static str, App)> {
    vec![
        ("reading", page_on(WorktreeScreen::Reading, None)),
        ("menu", on(WorktreeScreen::Menu { selected: 0 })),
        ("creating", on(WorktreeScreen::Creating { carry: true })),
        ("browse", on(WorktreeScreen::Browse { selected: 1 })),
        // The main checkout has nothing more to say under the list.
        (
            "browse, a quiet row",
            on(WorktreeScreen::Browse { selected: 0 }),
        ),
        (
            "actions",
            on(WorktreeScreen::Actions {
                row: 1,
                selected: 0,
            }),
        ),
        (
            "confirm",
            on(WorktreeScreen::Confirm {
                row: 1,
                selected: 0,
            }),
        ),
        ("removing", on(WorktreeScreen::Removing { row: 1 })),
    ]
}

fn texts(app: &App, width: u16) -> Vec<String> {
    worktree_view_lines(app, width, 200)
        .iter()
        .map(plain)
        .collect()
}

#[track_caller]
fn assert_shows(texts: &[String], expect: &str) {
    assert!(
        texts.iter().any(|t| t.contains(expect)),
        "{expect:?} is on the page: {texts:#?}"
    );
}

/// The line whose text contains `needle`.
fn line_with<'a>(lines: &'a [Line<'static>], needle: &str) -> &'a Line<'static> {
    lines
        .iter()
        .find(|line| plain(line).contains(needle))
        .unwrap_or_else(|| panic!("a row with {needle:?}"))
}

/// The foreground of the span whose text contains `needle`.
fn ink_of(line: &Line<'_>, needle: &str) -> Option<Color> {
    line.spans
        .iter()
        .find(|span| span.content.contains(needle))
        .and_then(|span| span.style.fg)
}

// ===== every screen =====

#[test]
fn closed_builds_nothing() {
    assert!(worktree_view_lines(&with_session(), 80, 200).is_empty());
    assert_eq!(worktree_page_height(&with_session(), 80, 200), None);
}

#[test]
fn every_screen_hugs_its_rules_and_stacks_no_blank_rows() {
    for (name, app) in every_screen() {
        for width in [30u16, 80] {
            let lines = worktree_view_lines(&app, width, 200);
            assert_frame_hugs_content(&format!("{name} at {width}"), &lines);
            let texts: Vec<String> = lines.iter().map(|l| plain(l).trim_end().into()).collect();
            for pair in texts.windows(2) {
                assert!(
                    !(pair[0].is_empty() && pair[1].is_empty()),
                    "{name} at {width} stacked two blank rows: {texts:#?}"
                );
            }
        }
    }
}

#[test]
fn no_screen_outruns_a_narrow_terminal() {
    for (name, app) in every_screen() {
        for width in [16u16, 24, 40, 80] {
            for line in worktree_view_lines(&app, width, 200) {
                assert!(
                    cols(&plain(&line)) <= usize::from(width),
                    "{name} at {width}: {:?} overflows",
                    plain(&line)
                );
            }
        }
    }
}

#[test]
fn every_screen_opens_on_the_title() {
    for (name, app) in every_screen() {
        let lines = worktree_view_lines(&app, 80, 200);
        assert!(wears_the_title_dress(&lines[1]), "{name}: {:?}", lines[1]);
    }
}

#[test]
fn height_is_the_line_count_clamped_to_the_terminal() {
    let app = on(WorktreeScreen::Menu { selected: 0 });
    let lines = worktree_view_lines(&app, 80, 200).len() as u16;
    assert_eq!(worktree_page_height(&app, 80, 200), Some(lines));
    assert_eq!(worktree_page_height(&app, 80, 5), Some(5));
}

#[test]
fn render_paints_the_lines_and_seats_the_hidden_cursor_on_the_marker() {
    let app = on(WorktreeScreen::Menu { selected: 1 });
    let height = worktree_page_height(&app, 80, 200).unwrap();
    let mut buf = buffer(80, height);
    render_worktree_page(buf.area, &mut buf, &app);
    let painted: Vec<String> = (0..height).map(|y| row(&buf, y, 80)).collect();
    assert!(painted[0].starts_with('─'), "{painted:#?}");
    assert!(
        painted.iter().any(|r| r.contains("Browse worktrees")),
        "{painted:#?}"
    );
    assert!(!cursor_visible(&app), "no text entry, no cursor");
    let marker = (0..height)
        .find(|&y| row(&buf, y, 80).trim_start().starts_with('❯'))
        .expect("the highlighted row wears the marker");
    assert!(row(&buf, marker, 80).contains("Start a new conversation"));
    assert_eq!(
        cursor_position(Rect::new(0, 0, 80, height), &app),
        (2, marker)
    );
}

#[test]
fn the_page_flows_like_its_family() {
    let app = on(WorktreeScreen::Confirm {
        row: 1,
        selected: 0,
    });
    let page = worktree_view_lines(&app, 80, 6).len();
    assert!(page > 6, "the confirmation can't shed its warnings");
    let flow = crate::ui::view_flow(&app, 80, 6, 1000).expect("flows on a 6-row terminal");
    assert_eq!(flow.lines.len(), page - 6, "the skipped top flows");
}

// ===== reading and the waits =====

#[test]
fn reading_says_so_and_how_to_leave() {
    let texts = texts(&page_on(WorktreeScreen::Reading, None), 80);
    assert_shows(&texts, "Worktrees");
    assert_shows(&texts, "Reading the repository…");
    assert_shows(&texts, "esc close");
}

#[test]
fn creating_names_the_commit_and_how_to_cancel() {
    let texts = texts(&on(WorktreeScreen::Creating { carry: false }), 80);
    assert_shows(&texts, "Creating a worktree at 3f2c1d9…");
    assert_shows(&texts, "esc cancel");
}

#[test]
fn removing_names_the_checkout() {
    let texts = texts(&on(WorktreeScreen::Removing { row: 1 }), 80);
    assert_shows(&texts, "Removing ~/.alter-zero/worktrees/1a2b/app…");
    assert_shows(&texts, "ctrl+c close");
}

// ===== the menu =====

#[test]
fn the_menu_names_this_checkout_and_its_three_choices() {
    let texts = texts(&on(WorktreeScreen::Menu { selected: 0 }), 80);
    assert_shows(&texts, "~/dev/app · main at 3f2c1d9");
    for expect in [
        "❯ 1. Continue this conversation",
        "  2. Start a new conversation",
        "  3. Browse worktrees",
        "↑↓ navigate  enter select  esc close",
    ] {
        assert_shows(&texts, expect);
    }
}

#[test]
fn the_menu_says_uncommitted_changes_stay_here() {
    let dirty = texts(&on(WorktreeScreen::Menu { selected: 0 }), 120);
    assert_shows(
        &dirty,
        "A new worktree checks out 3f2c1d9 with a detached HEAD.",
    );
    assert_shows(&dirty, "The uncommitted changes here (2 files) stay here.");
    let mut clean = repo();
    clean.changed = 0;
    let clean = texts(
        &page_on(WorktreeScreen::Menu { selected: 0 }, Some(clean)),
        120,
    );
    assert!(
        !clean.iter().any(|t| t.contains("uncommitted")),
        "nothing to warn about: {clean:#?}"
    );
}

#[test]
fn the_menu_describes_the_highlighted_choice() {
    let carry = texts(&on(WorktreeScreen::Menu { selected: 0 }), 120);
    assert_shows(&carry, "carries this conversation into it");
    let fresh = texts(&on(WorktreeScreen::Menu { selected: 1 }), 120);
    assert_shows(&fresh, "starts a new conversation there");
    let browse = texts(&on(WorktreeScreen::Menu { selected: 2 }), 120);
    assert_shows(&browse, "The 3 checkouts of this repository");
}

#[test]
fn the_highlight_lights_its_row() {
    let lines = worktree_view_lines(&on(WorktreeScreen::Menu { selected: 1 }), 80, 200);
    let lit = line_with(&lines, "Start a new conversation");
    assert_eq!(
        ink_of(lit, "Start a new conversation"),
        Some(model_selected_color())
    );
    let unlit = line_with(&lines, "Browse worktrees");
    assert_ne!(
        ink_of(unlit, "Browse worktrees"),
        Some(model_selected_color())
    );
}

#[test]
fn a_dimmed_choice_says_why() {
    let mut app = page_on(WorktreeScreen::Menu { selected: 1 }, Some(repo()));
    app.history.clear();
    let lines = worktree_view_lines(&app, 80, 200);
    let dimmed = line_with(&lines, "Continue this conversation");
    assert!(
        plain(dimmed).contains("(nothing to continue yet)"),
        "{dimmed:?}"
    );
    assert_eq!(
        ink_of(dimmed, "Continue this conversation"),
        Some(model_meta_color())
    );
}

#[test]
fn a_failure_is_said_in_red_until_the_next_key() {
    let mut app = on(WorktreeScreen::Menu { selected: 0 });
    let error = "fatal: could not create work tree dir";
    app.worktree_page.as_mut().unwrap().error = Some(error.into());
    let lines = worktree_view_lines(&app, 80, 200);
    assert_eq!(
        ink_of(line_with(&lines, error), error),
        Some(toast_error_color())
    );
}

// ===== browsing =====

#[test]
fn every_checkout_is_listed_with_what_it_has_checked_out() {
    let texts = texts(&on(WorktreeScreen::Browse { selected: 1 }), 100);
    assert_shows(&texts, "The 3 checkouts of this repository");
    for expect in [
        "  ~/dev/app  main · this checkout · 2 changed",
        "❯ ~/.alter-zero/worktrees/1a2b/app  detached at 3f2c1d9 · 1 changed",
        "  ~/dev/app-release  release/2.0 · locked",
        "↑↓ navigate  enter open  esc back",
    ] {
        assert_shows(&texts, expect);
    }
}

#[test]
fn a_missing_checkout_says_so() {
    let mut gone = repo();
    gone.checkouts[2].worktree.prunable = Some("gitdir file points to nowhere".into());
    gone.checkouts[2].changed = None;
    let texts = texts(
        &page_on(WorktreeScreen::Browse { selected: 0 }, Some(gone)),
        100,
    );
    assert_shows(&texts, "~/dev/app-release  release/2.0 · missing · locked");
}

#[test]
fn the_highlighted_checkout_tells_its_conversation_and_its_lost_commits() {
    let texts = texts(&on(WorktreeScreen::Browse { selected: 1 }), 120);
    assert_shows(
        &texts,
        "Latest conversation: \"Fix the login form\", 2h ago.",
    );
    assert_shows(&texts, "2 commits on no branch.");
}

#[test]
fn a_long_list_windows_round_the_highlight_on_a_short_terminal() {
    let mut many = repo();
    for i in 0..40 {
        many.checkouts.push(checkout(&format!(
            "/home/me/.alter-zero/worktrees/{i:04x}/app"
        )));
    }
    let app = page_on(WorktreeScreen::Browse { selected: 20 }, Some(many));
    let lines = worktree_view_lines(&app, 80, 16);
    assert!(lines.len() <= 16, "{} rows", lines.len());
    let texts: Vec<String> = lines.iter().map(plain).collect();
    assert_shows(&texts, "❯ ~/.alter-zero/worktrees/0011/app");
    assert_shows(&texts, "more above");
    assert_shows(&texts, "more below");
    assert_shows(&texts, "↑↓ navigate  enter open  esc back");
    assert_frame_hugs_content("windowed", &lines);
    // A tall terminal lists them all.
    assert_eq!(
        worktree_view_lines(&app, 80, 200)
            .iter()
            .filter(|line| plain(line).contains("/app"))
            .count(),
        43
    );
}

// ===== a checkout's actions =====

#[test]
fn actions_name_the_checkout_and_dim_what_cannot_be_done() {
    let texts = texts(
        &on(WorktreeScreen::Actions {
            row: 0,
            selected: 2,
        }),
        100,
    );
    assert_shows(&texts, "~/dev/app · main");
    for expect in [
        "  1. Continue this conversation there  (this checkout)",
        "  2. Start a new conversation there  (this checkout)",
        "❯ 3. Copy its path",
        "  4. Remove this worktree  (it holds the repository)",
        "↑↓ navigate  enter select  esc back",
    ] {
        assert_shows(&texts, expect);
    }
}

#[test]
fn each_action_is_described_under_the_list() {
    let describe = |selected| texts(&on(WorktreeScreen::Actions { row: 1, selected }), 120);
    assert_shows(&describe(0), "carries this conversation on there");
    assert_shows(&describe(1), "resumes \"Fix the login form\" (2h ago)");
    assert_shows(&describe(2), "starts a new conversation there");
    assert_shows(
        &describe(3),
        "Copies /home/me/.alter-zero/worktrees/1a2b/app",
    );
    assert_shows(
        &describe(4),
        "git refuses while it has modified or untracked files",
    );
}

// ===== removing =====

#[test]
fn the_confirmation_warns_and_defaults_to_cancel() {
    let texts = texts(
        &on(WorktreeScreen::Confirm {
            row: 1,
            selected: 0,
        }),
        120,
    );
    for expect in [
        "Remove this worktree?",
        "~/.alter-zero/worktrees/1a2b/app",
        "Its ignored files, such as build output and .env files, go with it.",
        "2 commits on no branch would be lost.",
        "❯ 1. Cancel",
        "  2. Remove this worktree",
        "↑↓ navigate  enter select  esc cancel",
    ] {
        assert_shows(&texts, expect);
    }
}

#[test]
fn the_confirmation_counts_one_commit_alone_and_skips_none() {
    let mut one = repo();
    one.checkouts[1].unreachable = 1;
    let texts_one = texts(
        &page_on(
            WorktreeScreen::Confirm {
                row: 1,
                selected: 0,
            },
            Some(one),
        ),
        120,
    );
    assert_shows(&texts_one, "1 commit on no branch would be lost.");
    let none = texts(
        &on(WorktreeScreen::Confirm {
            row: 2,
            selected: 0,
        }),
        120,
    );
    assert!(
        !none.iter().any(|t| t.contains("would be lost")),
        "{none:#?}"
    );
}

#[test]
fn confirming_a_missing_checkout_says_git_forgets_it() {
    let mut gone = repo();
    gone.checkouts[1].worktree.prunable = Some("gitdir file points to nowhere".into());
    let texts = texts(
        &page_on(
            WorktreeScreen::Confirm {
                row: 1,
                selected: 0,
            },
            Some(gone),
        ),
        120,
    );
    assert_shows(
        &texts,
        "Its directory is gone already: git forgets the checkout.",
    );
    assert!(
        !texts.iter().any(|t| t.contains("ignored files")),
        "{texts:#?}"
    );
}

#[test]
fn a_lone_checkout_is_not_said_to_come_first() {
    let mut lone = repo();
    lone.checkouts.truncate(1);
    let app = page_on(WorktreeScreen::Browse { selected: 0 }, Some(lone));
    let texts = texts(&app, 80);
    assert_shows(&texts, "The one checkout of this repository.");
    assert!(
        !texts.iter().any(|text| text.contains("first")),
        "{texts:#?}"
    );
}

// ===== the read's head start =====

#[test]
fn the_composer_stays_until_the_repository_is_slow_to_answer() {
    // Outside a repository git says so in milliseconds, and a page opened
    // for them would close again at once: a flicker.
    let area = Rect::new(0, 0, 80, 24);
    let paint = |app: &App| {
        let mut buf = Buffer::empty(area);
        render_live(area, &mut buf, app);
        buf
    };
    let quick = reading_for(WORKTREE_HEAD_START - Duration::from_millis(1));
    let mut composer = reading_for(Duration::ZERO);
    composer.worktree_page = None;
    assert!(paint(&quick) == paint(&composer), "nothing of it is drawn");
    assert_eq!(worktree_page_height(&quick, 80, 24), None);
    assert!(view_flow_signature(&quick, 80, 4, 100).is_none());
    assert!(cursor_visible(&quick));
    assert_eq!(
        cursor_position(area, &quick),
        cursor_position(area, &composer)
    );

    let slow = reading_for(WORKTREE_HEAD_START);
    assert!(paint(&slow) != paint(&composer));
    assert!(worktree_page_height(&slow, 80, 24).is_some());
    assert!(!cursor_visible(&slow));
}
