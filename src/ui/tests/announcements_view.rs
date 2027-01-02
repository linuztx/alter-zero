//! The announcements page and the line over the empty box
//! (`docs/distribution/announcements.md`).

use super::*;
use crate::announcements::{Announcement, AnnouncementKind, Listed};
use crate::ui::announcements_view::{
    announcement_lines, announcement_rows, announcements_page_height, announcements_view_lines,
};
use crate::ui::theme::{
    ANNOUNCEMENT_SENT_WITH, error_color, model_meta_color, model_selected_color, system_color,
    tip_color, tool_ok_color,
};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

const ID: &str = "0123456789abcdef";
const TALL: u16 = 200;
const WIDTH: u16 = 80;

pub(super) fn item(kind: AnnouncementKind, reply: bool) -> Listed {
    let options: &[&str] = match kind {
        AnnouncementKind::Notice | AnnouncementKind::Text => &[],
        AnnouncementKind::YesNo => &["Yes", "No"],
        AnnouncementKind::Rating => &["1", "2", "3", "4", "5"],
        _ => &["Ghostty", "Kitty", "Another terminal"],
    };
    Listed {
        announcement: Announcement {
            id: ID.to_string(),
            kind,
            title: "Would you use a plugin marketplace?".to_string(),
            body: "One place to browse and install.".to_string(),
            options: options.iter().map(ToString::to_string).collect(),
            reply: reply || kind == AnnouncementKind::Text,
            os: Vec::new(),
            min_version: None,
            ends: "2027-01-16".to_string(),
        },
        hidden: false,
        answered: false,
    }
}

fn press(app: &mut App, codes: &[KeyCode]) {
    for &code in codes {
        app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
    }
}

fn type_in(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, &[KeyCode::Char(c)]);
    }
}

fn with(items: Vec<Listed>) -> App {
    let mut app = with_session();
    app.set_announcements(items);
    app
}

/// One announcement, open.
pub(super) fn open(kind: AnnouncementKind, reply: bool) -> App {
    let mut app = with(vec![item(kind, reply)]);
    press(&mut app, &[KeyCode::Enter]);
    app
}

fn page(app: &App, width: u16, height: u16) -> Vec<String> {
    announcements_view_lines(app, width, height)
        .iter()
        .map(|line| plain(line).trim_end().to_string())
        .collect()
}

/// Every state the page is in, each over its own app.
fn states() -> Vec<(&'static str, App)> {
    use KeyCode::{Char, Enter, Tab};
    let mut noted = open(AnnouncementKind::YesNo, true);
    press(&mut noted, &[Char('y'), Tab]);
    type_in(&mut noted, "only if it is fast");
    let mut refused = open(AnnouncementKind::Choice, false);
    press(&mut refused, &[Enter]);
    let mut failed = open(AnnouncementKind::YesNo, false);
    press(&mut failed, &[Char('y'), Enter]);
    failed.announcement_sent(ID, &Err("the network didn't answer".to_string()));
    let mut sending = open(AnnouncementKind::Rating, false);
    press(&mut sending, &[Char('4'), Enter]);
    let mut listed = with(vec![
        item(AnnouncementKind::Notice, false),
        item(AnnouncementKind::Text, true),
    ]);
    type_in(&mut listed, "/announcements");
    press(&mut listed, &[Enter]);
    vec![
        ("a notice", open(AnnouncementKind::Notice, false)),
        ("a yes or no", open(AnnouncementKind::YesNo, false)),
        ("one with a note", noted),
        ("a choice", open(AnnouncementKind::Choice, true)),
        ("several choices", open(AnnouncementKind::Choices, true)),
        ("a rating", open(AnnouncementKind::Rating, true)),
        ("a written reply", open(AnnouncementKind::Text, true)),
        ("a refusal", refused),
        ("one that did not go", failed),
        ("one on its way", sending),
        ("the list", listed),
    ]
}

// ===== the line =====

#[test]
fn the_line_says_who_asks_and_what_its_keys_do() {
    let app = with(vec![item(AnnouncementKind::YesNo, false)]);
    let lines = announcement_lines(&app, WIDTH);
    assert_eq!(
        lines.iter().map(plain).collect::<Vec<_>>(),
        [
            "● Would you use a plugin marketplace?",
            "  ⎿  A question from the author · Enter to answer · Esc to hide",
        ]
    );
    assert_eq!(lines[0].spans[0].style.fg, Some(system_color()));
    assert_eq!(lines[1].spans.last().unwrap().style.fg, Some(tip_color()));
    let app = with(vec![item(AnnouncementKind::Notice, false)]);
    assert_eq!(
        plain(&announcement_lines(&app, WIDTH)[1]),
        "  ⎿  News from the author · Enter to read · Esc to hide"
    );
}

#[test]
fn over_a_draft_the_line_names_the_command() {
    let mut app = with(vec![item(AnnouncementKind::YesNo, false)]);
    type_in(&mut app, "fix");
    assert_eq!(
        plain(&announcement_lines(&app, WIDTH)[1]),
        "  ⎿  A question from the author · /announcements to answer"
    );
}

#[test]
fn a_narrow_line_gives_up_whole_clauses_and_never_a_row() {
    let app = with(vec![item(AnnouncementKind::YesNo, false)]);
    for width in 1..=WIDTH {
        let lines = announcement_lines(&app, width);
        assert_eq!(lines.len(), 2, "at {width}");
        for line in &lines {
            assert!(line.width() <= usize::from(width), "at {width}: {line:?}");
        }
    }
    assert_eq!(
        plain(&announcement_lines(&app, 40)[1]),
        "  ⎿  Enter to answer · Esc to hide"
    );
    assert_eq!(plain(&announcement_lines(&app, 30)[1]), "  ⎿  Esc to hide");
}

#[test]
fn the_line_stands_over_the_box_and_the_region_makes_room_for_it() {
    let app = with(vec![item(AnnouncementKind::YesNo, false)]);
    assert_eq!(announcement_rows(&app, WIDTH), 2);
    let quiet = with(Vec::new());
    assert_eq!(announcement_rows(&quiet, WIDTH), 0);
    let hang = |app: &App| crate::ui::hang_rows(app, WIDTH);
    assert_eq!(hang(&app), hang(&quiet) + 2);

    let area = Rect::new(0, 0, WIDTH, 8);
    let mut buf = Buffer::empty(area);
    crate::ui::render_live(area, &mut buf, &app);
    let rows: Vec<String> = (0..8).map(|y| row(&buf, y, WIDTH)).collect();
    assert!(rows[0].starts_with("● Would you use"), "{rows:#?}");
    assert!(rows[1].starts_with("  ⎿  A question"), "{rows:#?}");
    assert_eq!(rows[2].trim(), "", "a gap over the box");
    assert!(rows[3].starts_with('─'), "{rows:#?}");
    assert!(rows[4].starts_with('❯'), "{rows:#?}");
    assert_eq!(cursor_position(area, &app), (2, 4));
}

// ===== the page =====

#[test]
fn every_state_hugs_its_frame_in_the_title_dress() {
    for (what, app) in states() {
        for width in [40, WIDTH] {
            let lines = announcements_view_lines(&app, width, TALL);
            assert_frame_hugs_content(what, &lines);
            assert!(wears_the_title_dress(&lines[1]), "{what}: {lines:?}");
            for line in &lines {
                assert!(line.width() <= usize::from(width), "{what}: {line:?}");
            }
        }
    }
}

#[test]
fn a_yes_or_no_reads_top_to_bottom() {
    let mut app = open(AnnouncementKind::YesNo, true);
    press(&mut app, &[KeyCode::Char('y')]);
    let rule = "─".repeat(usize::from(WIDTH));
    assert_eq!(
        page(&app, WIDTH, TALL),
        [
            rule.as_str(),
            "  Would you use a plugin marketplace?",
            "  From the author of Alter Zero · open until Jan 16",
            "",
            "  One place to browse and install.",
            "",
            "  ❯ 1. Yes ✓",
            "    2. No",
            "",
            "    Add a note, if you like",
            "",
            "  Sent with your app version, system and country, and nothing else about you",
            "",
            "  y/n answer  tab note  enter send  esc close",
            rule.as_str(),
        ]
    );
}

#[test]
fn a_notice_only_says_what_it_says() {
    let app = open(AnnouncementKind::Notice, false);
    let texts = page(&app, WIDTH, TALL);
    assert_eq!(texts[2], "  From the author of Alter Zero");
    assert_eq!(texts[texts.len() - 2], "  esc close");
    assert!(!texts.iter().any(|t| t.contains("Sent with")), "{texts:#?}");
}

#[test]
fn the_marks_say_what_is_picked() {
    let mut app = open(AnnouncementKind::Choices, false);
    press(&mut app, &[KeyCode::Char('2')]);
    let lines = announcements_view_lines(&app, WIDTH, TALL);
    let texts: Vec<String> = lines.iter().map(plain).collect();
    let at = texts.iter().position(|t| t.contains("Ghostty")).unwrap();
    assert_eq!(texts[at], "    1. ◯ Ghostty");
    assert_eq!(texts[at + 1], "  ❯ 2. ✔ Kitty");
    let mark = |line: &Line<'static>| {
        line.spans
            .iter()
            .find(|span| matches!(span.content.as_ref(), "✔" | "◯"))
            .and_then(|span| span.style.fg)
    };
    assert_eq!(mark(&lines[at]), Some(model_meta_color()));
    assert_eq!(mark(&lines[at + 1]), Some(tool_ok_color()));

    let mut app = open(AnnouncementKind::Rating, false);
    press(&mut app, &[KeyCode::Char('4')]);
    let lines = announcements_view_lines(&app, WIDTH, TALL);
    let row = lines
        .iter()
        .find(|line| plain(line).contains(" 1  2 "))
        .expect("the chips");
    let lit: Vec<&str> = row
        .spans
        .iter()
        .filter(|span| span.style.bg.is_some())
        .map(|span| span.content.as_ref())
        .collect();
    assert_eq!(lit, [" 4 "]);
}

#[test]
fn a_long_choice_and_a_long_question_wrap_whole() {
    let mut long = item(AnnouncementKind::Choice, false);
    long.announcement.title = "Which of these would make you open it more often on a small \
                               screen while you are away from your desk?"
        .to_string();
    long.announcement.options[1] = "A phone client that follows a session started on the desk \
                                    and answers its prompts"
        .to_string();
    let mut app = with(vec![long.clone()]);
    press(&mut app, &[KeyCode::Enter, KeyCode::Char('2')]);
    for width in [30, 44, WIDTH] {
        let texts = page(&app, width, TALL);
        let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let all = words(&texts.join(" "));
        assert!(all.contains(&words(&long.announcement.title)), "{texts:#?}");
        assert!(
            all.contains(&format!("2. {} ✓", words(&long.announcement.options[1]))),
            "{texts:#?}"
        );
    }
}

#[test]
fn why_nothing_went_is_red_and_an_answer_on_its_way_says_so() {
    let find = |app: &App, needle: &str| {
        announcements_view_lines(app, WIDTH, TALL)
            .iter()
            .flat_map(|line| line.spans.clone())
            .find(|span| span.content.contains(needle))
            .unwrap_or_else(|| panic!("missing {needle}"))
            .style
            .fg
    };
    let apps: std::collections::HashMap<_, _> = states().into_iter().collect();
    assert_eq!(
        find(&apps["a refusal"], "Pick an answer first"),
        Some(error_color())
    );
    assert_eq!(
        find(&apps["one that did not go"], "Couldn't send it"),
        Some(error_color())
    );
    assert_eq!(
        find(&apps["one on its way"], "Sending…"),
        Some(model_meta_color())
    );
}

#[test]
fn the_hint_names_the_keys_of_what_has_them() {
    let hint = |app: &App| {
        let texts = page(app, WIDTH, TALL);
        texts[texts.len() - 2].trim().to_string()
    };
    let apps: std::collections::HashMap<_, _> = states().into_iter().collect();
    for (what, says) in [
        ("a choice", "↑↓ navigate  tab note  enter send  esc close"),
        (
            "several choices",
            "↑↓ navigate  space mark  tab note  enter send  esc close",
        ),
        ("a rating", "1-5 rate  tab note  enter send  esc close"),
        ("a written reply", "ctrl+j newline  enter send  esc close"),
        (
            "one with a note",
            "ctrl+j newline  tab choices  enter send  esc close",
        ),
        ("one on its way", "esc close"),
        ("the list", "↑↓ navigate  enter open  esc close"),
    ] {
        assert_eq!(hint(&apps[what]), says, "{what}");
    }
}

#[test]
fn the_list_says_what_became_of_each() {
    let mut read = item(AnnouncementKind::Notice, false);
    read.hidden = true;
    let mut answered = item(AnnouncementKind::Text, true);
    answered.answered = true;
    let mut app = with(vec![item(AnnouncementKind::YesNo, false), read, answered]);
    type_in(&mut app, "/announcements");
    press(&mut app, &[KeyCode::Enter]);
    let lines = announcements_view_lines(&app, WIDTH, TALL);
    let texts: Vec<String> = lines.iter().map(plain).collect();
    assert_eq!(texts[4], "  ❯ 1. Would you use a plugin marketplace?");
    assert_eq!(
        texts[5],
        "    2. Would you use a plugin marketplace? · read"
    );
    assert_eq!(
        texts[6],
        "    3. Would you use a plugin marketplace? · answered"
    );
    assert_eq!(lines[4].spans[1].style.fg, Some(model_selected_color()));
}

#[test]
fn a_short_terminal_keeps_the_answer_and_its_keys() {
    for (what, app) in states() {
        let whole = page(&app, WIDTH, TALL);
        for height in 1..=30_u16 {
            let texts = page(&app, WIDTH, height);
            assert!(texts.len() <= whole.len(), "{what} at {height}");
            assert_eq!(
                texts[texts.len() - 2],
                whole[whole.len() - 2],
                "{what} at {height}: the hint stays"
            );
            if usize::from(height) >= whole.len() {
                assert_eq!(texts, whole, "{what} at {height}");
            }
        }
    }
    let app = open(AnnouncementKind::YesNo, false);
    // What goes with an answer outlasts who asks and the details.
    let short = page(&app, WIDTH, 10);
    assert!(short.len() <= 10, "{short:#?}");
    assert!(
        short.iter().any(|t| t.contains(ANNOUNCEMENT_SENT_WITH)),
        "{short:#?}"
    );
    let short = page(&app, WIDTH, 8);
    assert!(short.len() <= 8, "{short:#?}");
    assert!(short.iter().any(|t| t.contains("2. No")), "{short:#?}");
    assert!(short[1].contains("Would you use"), "{short:#?}");
}

#[test]
fn the_caret_is_in_the_reply_and_hidden_on_the_choices() {
    let mut app = open(AnnouncementKind::YesNo, true);
    assert!(!crate::ui::cursor_visible(&app));
    press(&mut app, &[KeyCode::Tab]);
    type_in(&mut app, "two\nwords".split('\n').next().unwrap());
    app.on_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL));
    type_in(&mut app, "words");
    assert!(crate::ui::cursor_visible(&app));
    let height = announcements_page_height(&app, WIDTH, 40).expect("open");
    let area = Rect::new(0, 0, WIDTH, height);
    let mut buf = Buffer::empty(area);
    crate::ui::render_live(area, &mut buf, &app);
    let (x, y) = cursor_position(area, &app);
    assert_eq!(row(&buf, y, WIDTH).trim_end(), "    words");
    assert_eq!(x, 9);
    assert_eq!(row(&buf, y - 1, WIDTH).trim_end(), "  ❯ two");
}

#[test]
fn a_long_reply_scrolls_in_its_field() {
    let mut app = open(AnnouncementKind::Text, true);
    for n in 0..20 {
        type_in(&mut app, &format!("line {n}"));
        app.on_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL));
    }
    type_in(&mut app, "the end");
    let texts = page(&app, WIDTH, TALL);
    assert!(texts.iter().any(|t| t == "    the end"), "{texts:#?}");
    assert!(texts.len() < 20, "{texts:#?}");
}
