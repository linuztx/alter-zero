//! The announcement line and the `/announcements` page
//! (`docs/distribution/announcements.md`).

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::*;
use crate::announcements::{AnnouncementsFile, AnswerError, parse_feed};
use crate::telemetry::Platform;
use crate::ui::announcements_view::announcement_line_row;
use crate::ui::theme::{
    ai_color, ask_picked_color, error_color, link_url_color, model_id_color, model_meta_color,
    model_selected_color, tool_dim_color,
};
use crate::ui::wrap::cols;

const WIDTH: u16 = 64;
/// A terminal tall enough for any page.
const TALL: u16 = 200;

const POLL: &str = r#"{"id":"pollpollpoll","kind":"poll","title":"What should we build next?",
    "options":["Voice input","Vim keys"],"other":true,"closes_on":"2027-01-09"}"#;
const MANY: &str = r#"{"id":"manymanymany","kind":"poll","title":"Which do you use?",
    "options":["One","Two","Three"],"multiple":true,"comment":true}"#;
const LONG: &str = r#"{"id":"longlonglong","kind":"poll","title":"Pick one",
    "options":["1","2","3","4","5","6","7","8"],"other":true}"#;
const YES_NO: &str = r#"{"id":"yesnoyesno00","kind":"yes_no","title":"Do you want Vim keys?",
    "comment":true}"#;
const NOTE: &str = r#"{"id":"notenotenote","kind":"note","title":"0.27 is out",
    "body":"Voice input is here.\n\nThank you for asking for it.",
    "link":"https://alterzero.dev/news","comment":true}"#;
const TEXT: &str = r#"{"id":"texttexttext","kind":"text","title":"What is missing?"}"#;

fn told(items: &[&str]) -> App {
    let mut app = with_session();
    let feed = format!(r#"{{"v":1,"announcements":[{}]}}"#, items.join(","));
    let mut file = AnnouncementsFile::default();
    let today = "2027-01-02";
    file.receive(parse_feed(&feed).expect("a feed"), today, "0.26.0");
    let platform = Platform::new("0.26.0", "linux", "x86_64", Some("ubuntu"), Some("24.04"));
    app.set_announcements(file, platform, today);
    app
}

fn open(items: &[&str]) -> App {
    let mut app = told(items);
    app.open_announcements();
    app
}

fn press(app: &mut App, code: KeyCode) -> crate::app::Action {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn type_in(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

fn page_at(app: &App, width: u16, height: u16) -> Vec<String> {
    announcements_view_lines(app, width, height)
        .iter()
        .map(|line| plain(line).trim_end().to_string())
        .collect()
}

/// The page's rows between its rules.
fn page(app: &App) -> Vec<String> {
    let mut rows = page_at(app, WIDTH, TALL);
    let rule = "─".repeat(WIDTH.into());
    assert_eq!(rows.remove(0), rule);
    assert_eq!(rows.pop(), Some(rule));
    rows
}

/// The ink of the span that says `text`.
#[track_caller]
fn ink(app: &App, text: &str) -> Color {
    announcements_view_lines(app, WIDTH, TALL)
        .iter()
        .flat_map(|line| line.spans.clone())
        .find(|span| span.content.contains(text))
        .unwrap_or_else(|| panic!("{text:?} is drawn"))
        .style
        .fg
        .expect("in an ink")
}

// ===== the line =====

fn line(app: &App, width: u16) -> String {
    plain(&announcement_line_row(app, width))
}

fn up(items: &[&str]) -> App {
    let mut app = told(items);
    app.raise_announcement();
    app
}

#[test]
fn the_line_says_who_asks_what_and_how_to_answer() {
    assert_eq!(
        line(&up(&[POLL]), 90),
        "  ● Alter Zero asks: What should we build next?  /announcements to answer"
    );
    assert_eq!(
        line(&up(&[NOTE]), 90),
        "  ● Alter Zero says: 0.27 is out  /announcements to read"
    );
    assert_eq!(line(&told(&[POLL]), 90), "", "nothing is up yet");
}

#[test]
fn a_narrow_line_gives_up_who_asks_then_the_verb_then_the_end_of_the_title() {
    let app = up(&[POLL]);
    let whole = cols(&line(&app, 90)) as u16;
    // Two columns are kept clear at its end, as at its start.
    assert!(line(&app, whole + 2).contains("Alter Zero asks"));
    let narrower = [
        (
            whole + 1,
            "  ● What should we build next?  /announcements to answer",
        ),
        (
            58,
            "  ● What should we build next?  /announcements to answer",
        ),
        (57, "  ● What should we build next?  /announcements"),
        (48, "  ● What should we build next?  /announcements"),
        (47, "  ● What should we build nex…  /announcements"),
        (30, "  ● What sh…  /announcements"),
    ];
    for (width, row) in narrower {
        assert_eq!(line(&app, width), row, "at {width}");
    }
    for width in 1..=whole {
        let row = line(&app, width);
        assert!(cols(&row) <= usize::from(width), "at {width}: {row:?}");
        // Against its word, where there is room for any of one.
        assert!(width < 24 || !row.contains(" …"), "at {width}: {row:?}");
    }
}

#[test]
fn the_line_wears_a_system_notices_bullet_and_a_hints_command() {
    let row = announcement_line_row(&up(&[POLL]), 90);
    let style = |text: &str| {
        row.spans
            .iter()
            .find(|span| span.content.contains(text))
            .expect("drawn")
            .style
    };
    assert_eq!(style("●").fg, Some(model_selected_color()));
    assert_eq!(style("asks").fg, Some(tool_dim_color()));
    assert_eq!(style("What should").fg, Some(ai_color()));
    assert!(style("What should").add_modifier.contains(Modifier::BOLD));
    assert_eq!(style("/announcements").fg, Some(model_selected_color()));
    assert_eq!(style("to answer").fg, Some(tool_dim_color()));
}

#[test]
fn the_line_has_the_toasts_seat_and_gives_it_up_for_one() {
    let mut app = up(&[POLL]);
    assert_eq!(toast_rows(&app), 1);
    let seat = |app: &App| {
        let height = live_height_of(app, 90);
        let area = Rect::new(0, 0, 90, height);
        let mut buf = buffer(90, height);
        render_live(area, &mut buf, app);
        (row(&buf, 0, 90).trim_end().to_string(), height)
    };
    let (shown, height) = seat(&app);
    assert!(shown.starts_with("  ● Alter Zero asks:"), "{shown}");
    app.show_toast("Theme: dark", ToastKind::Info);
    assert_eq!(seat(&app), ("  Theme: dark".to_string(), height));
    app.clear_toast();
    assert_eq!(seat(&app).0, shown, "the box never moved for either");
}

/// The conversation view's region at `width` on a tall terminal.
fn live_height_of(app: &App, width: u16) -> u16 {
    let rows = crate::ui::layout::live_rows(app, width, 40);
    crate::ui::layout::live_height_for(app.composer(), width, 40, &rows)
}

// ===== the page =====

#[test]
fn closed_it_builds_nothing() {
    assert!(announcements_view_lines(&told(&[POLL]), WIDTH, TALL).is_empty());
    assert_eq!(announcements_page_height(&told(&[POLL]), WIDTH, TALL), None);
}

#[test]
fn a_poll_lists_its_answers_over_what_is_sent_with_one() {
    let mut app = open(&[POLL]);
    assert_eq!(
        page(&app),
        [
            "  What should we build next?",
            "  A question from the Alter Zero team · closes Jan 9",
            "",
            "    1. Voice input",
            "    2. Vim keys",
            "    3. Something else, in my own words",
            "",
            "  Sent with your answer: your country, Linux (Ubuntu 24.04),",
            "  x86_64 and version 0.26.0. No name, no install id.",
            "",
            "  ↑/↓ to choose · Esc to skip",
        ]
    );
    assert_eq!(ink(&app, "Voice input"), model_id_color(), "none is chosen");
    press(&mut app, KeyCode::Down);
    let rows = page(&app);
    assert_eq!(rows[3], "  ❯ 1. Voice input");
    assert_eq!(
        rows.last().expect("the hint"),
        "  Enter to send · ↑/↓ to navigate · Esc to skip"
    );
}

#[test]
fn several_answers_are_boxes_to_tick() {
    let mut app = open(&[MANY]);
    let rows = page(&app);
    assert_eq!(rows[3], "  ❯ 1. [ ] One", "where Space goes");
    assert_eq!(
        rows.last().expect("the hint"),
        "  Space to choose · Tab to comment · Esc to skip"
    );
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(
        page(&app),
        [
            "  Which do you use?",
            "  A question from the Alter Zero team",
            "",
            "    1. [ ] One",
            "  ❯ 2. [✔] Two",
            "    3. [ ] Three",
            "",
            "  Sent with your answer: your country, Linux (Ubuntu 24.04),",
            "  x86_64 and version 0.26.0. No name, no install id.",
            "",
            "  Enter to send · Space to choose · Tab to comment · Esc to skip",
        ]
    );
    let narrow = page_at(&app, WIDTH - 1, TALL);
    assert_eq!(
        narrow[narrow.len() - 2],
        "  Enter to send · Space to choose · Esc to skip",
        "a clause goes whole, and never how to send or to leave"
    );
    assert_eq!(ink(&app, "[✔]"), ask_picked_color());
}

#[test]
fn a_yes_or_no_is_answered_by_its_letter() {
    assert_eq!(
        page(&open(&[YES_NO])),
        [
            "  Do you want Vim keys?",
            "  A question from the Alter Zero team",
            "",
            "    y  Yes",
            "    n  No",
            "",
            "  Sent with your answer: your country, Linux (Ubuntu 24.04),",
            "  x86_64 and version 0.26.0. No name, no install id.",
            "",
            "  y or n to answer · Tab to comment · Esc to skip",
        ]
    );
}

#[test]
fn a_note_is_its_words_and_its_link_with_nothing_to_send() {
    let app = open(&[NOTE]);
    assert_eq!(
        page(&app),
        [
            "  0.27 is out",
            "  From the Alter Zero team",
            "",
            "  Voice input is here.",
            "",
            "  Thank you for asking for it.",
            "",
            "  https://alterzero.dev/news",
            "",
            "  Enter to close · Tab to reply · c to copy link",
        ]
    );
    assert_eq!(ink(&app, "Voice input"), ai_color(), "what it has to say");
    assert_eq!(ink(&app, "From the"), model_meta_color());
    let lines = announcements_view_lines(&app, WIDTH, TALL);
    let link = lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .find(|span| span.content.contains("https"))
        .expect("the link");
    assert_eq!(link.style.fg, Some(link_url_color()));
    assert_eq!(
        crate::links::style_link(&link.style).as_deref(),
        Some("https://alterzero.dev/news")
    );
}

#[test]
fn a_reply_is_written_in_a_field() {
    let mut app = open(&[TEXT]);
    let field = |app: &App| page(app)[3].clone();
    assert_eq!(field(&app), "  ❯ Type your answer");
    assert_eq!(ink(&app, "Type your answer"), model_meta_color());
    assert!(
        page(&app)
            .last()
            .expect("the hint")
            .ends_with("Enter to send · Shift+Enter for a new line · Esc to skip")
    );
    type_in(&mut app, "More themes");
    assert_eq!(field(&app), "  ❯ More themes");
    assert_eq!(ink(&app, "More themes"), ai_color());
}

#[test]
fn words_beside_an_answer_show_which_one_they_go_with() {
    // The `❯` is where the keys are, in the field; the row they were written
    // for keeps the accent and is marked.
    let mut app = open(&[POLL]);
    press(&mut app, KeyCode::Char('3'));
    type_in(&mut app, "A mode for my phone");
    let rows = page(&app);
    assert_eq!(
        rows[3..8],
        [
            "    1. Voice input",
            "    2. Vim keys",
            "    3. Something else, in my own words ✔",
            "",
            "  ❯ A mode for my phone",
        ]
    );
    assert_eq!(ink(&app, "Something else"), model_selected_color());
    assert_eq!(
        rows.last().expect("the hint"),
        "  Enter to send · Shift+Enter for a new line · Esc to go back"
    );
    // Back on the rows the words stay in sight, out of the accent, until a
    // row they don't go with is chosen.
    press(&mut app, KeyCode::Esc);
    assert_eq!(page(&app)[5], "  ❯ 3. Something else, in my own words");
    assert_eq!(page(&app)[7], "    A mode for my phone");
    assert_eq!(ink(&app, "A mode for"), model_id_color());
    press(&mut app, KeyCode::Up);
    assert!(!page(&app).join("\n").contains("A mode for"));
}

#[test]
fn an_answer_given_before_is_marked_and_said_to_change() {
    let mut app = open(&[YES_NO]);
    let crate::app::Action::AnswerAnnouncement { round, .. } = press(&mut app, KeyCode::Char('n'))
    else {
        panic!("sent");
    };
    let rows = page(&app);
    assert_eq!(rows[rows.len() - 3], "  Sending…");
    assert_eq!(rows[rows.len() - 1], "  Esc to close");
    app.announcement_answered(round, Ok(()));
    app.open_announcements();
    let rows = page(&app);
    assert_eq!(rows[3..5], ["    y  Yes", "  ❯ n  No ✔"]);
    let words: Vec<&str> = rows.iter().flat_map(|row| row.split_whitespace()).collect();
    assert!(
        words
            .join(" ")
            .contains("no install id. Sending again changes your answer."),
        "{rows:#?}"
    );
    assert!(rows.last().expect("the hint").ends_with("Esc to close"));
}

#[test]
fn what_went_wrong_is_over_the_hint_in_red() {
    let mut app = open(&[YES_NO]);
    let crate::app::Action::AnswerAnnouncement { round, .. } = press(&mut app, KeyCode::Char('y'))
    else {
        panic!("sent");
    };
    app.announcement_answered(round, Err(AnswerError::Unreachable));
    let rows = page(&app);
    assert_eq!(
        rows[rows.len() - 3],
        "  Couldn't send it: no connection to the server"
    );
    assert_eq!(ink(&app, "Couldn't send"), error_color());
}

#[test]
fn a_page_of_several_says_which_one_this_is() {
    let mut app = open(&[POLL, YES_NO]);
    assert_eq!(
        page(&app)[1],
        "  A question from the Alter Zero team · closes Jan 9 · 1 of 2"
    );
    press(&mut app, KeyCode::Right);
    assert_eq!(
        page(&app)[1],
        "  A question from the Alter Zero team · 2 of 2"
    );
    let wide = page_at(&app, 120, TALL);
    assert!(
        wide[wide.len() - 2].contains("←/→ for the others"),
        "{wide:#?}"
    );
}

#[test]
fn a_page_with_nothing_on_it_says_what_it_is_waiting_for() {
    let mut app = open(&[]);
    let said = |app: &App| page(app)[2].clone();
    assert_eq!(page(&app)[0], "  Announcements");
    assert_eq!(said(&app), "  Checking for announcements…");
    app.announcements_checked(true);
    assert_eq!(said(&app), "  No announcements");
    assert_eq!(page(&app)[4], "  Esc to close");
    app.announcements_checked(false);
    assert_eq!(said(&app), "  Couldn't check for announcements");
    assert_eq!(ink(&app, "Couldn't check"), error_color());
}

#[test]
fn nothing_the_maintainer_wrote_is_cut() {
    let title = "A title that is long enough to need a second row of its own, and then some";
    let option = "An answer that is long enough to need a second row of its own, and then some";
    let long = format!(
        r#"{{"id":"longlonglong","kind":"poll","title":"{title}","options":["{option}","b"]}}"#
    );
    let app = open(&[&long]);
    let rows = page(&app);
    assert_eq!(
        rows[..2],
        [
            "  A title that is long enough to need a second row of its own,",
            "  and then some",
        ]
    );
    assert_eq!(
        rows[4..7],
        [
            "    1. An answer that is long enough to need a second row of",
            "       its own, and then some",
            "    2. b",
        ]
    );
    let lines = announcements_view_lines(&app, WIDTH, TALL);
    assert!(wears_the_title_dress(&lines[1]) && wears_the_title_dress(&lines[2]));
}

// ===== geometry =====

/// Every page there is, in the states a user meets.
fn every_page() -> Vec<(String, App)> {
    let mut pages = Vec::new();
    for item in [POLL, MANY, LONG, YES_NO, NOTE, TEXT] {
        let kind = item.split('"').nth(3).expect("an id").to_string();
        pages.push((format!("{kind} opened"), open(&[item])));
        let mut app = open(&[item]);
        press(&mut app, KeyCode::End);
        press(&mut app, KeyCode::Tab);
        type_in(&mut app, "hi");
        pages.push((format!("{kind} written on"), app));
        let mut app = open(&[item]);
        press(&mut app, KeyCode::Enter);
        pages.push((format!("{kind} after Enter"), app));
    }
    pages.push(("nothing".to_string(), open(&[])));
    pages
}

#[test]
fn every_page_hugs_its_frame_and_fits_the_width() {
    for (what, app) in every_page() {
        for width in [24, 40, WIDTH, 120] {
            for height in [6, 12, 16, 20, TALL] {
                let lines = announcements_view_lines(&app, width, height);
                if lines.is_empty() {
                    continue; // Enter put the note away
                }
                let what = format!("{what} at {width}×{height}");
                assert_frame_hugs_content(&what, &lines);
                assert!(wears_the_title_dress(&lines[1]), "{what}");
                let rows = page_at(&app, width, height);
                for pair in rows.windows(2) {
                    assert!(pair != ["", ""], "{what}: {rows:#?}");
                }
                for row in &rows {
                    assert!(cols(row) <= usize::from(width), "{what}: {row:?}");
                }
                assert_eq!(
                    announcements_page_height(&app, width, height),
                    Some((rows.len() as u16).min(height)),
                    "{what}"
                );
            }
        }
    }
}

#[test]
fn a_short_terminal_scrolls_the_answers_and_keeps_the_rest() {
    let mut app = open(&[LONG]);
    for _ in 0..5 {
        press(&mut app, KeyCode::Down);
    }
    let whole = page_at(&app, WIDTH, TALL);
    assert_eq!(whole.len(), 19);
    assert_eq!(page_at(&app, WIDTH, 19), whole, "all nine where they fit");
    let five = page_at(&app, WIDTH, 18);
    assert_eq!(
        five[3..10],
        [
            "  ↑ 2 more above",
            "    3. 3",
            "    4. 4",
            "  ❯ 5. 5",
            "    6. 6",
            "    7. 7",
            "  ↓ 2 more below",
        ]
    );
    let three = page_at(&app, WIDTH, 14);
    assert_eq!(three.len(), 13);
    assert_eq!(three[3], "  ↑ 3 more above");
    // Shorter still it keeps its foot, the answers and what is sent with
    // them, and its top goes to scrollback (docs/architecture/view-flow.md).
    assert_eq!(page_at(&app, WIDTH, 8), three);
    let flow = view_flow(&app, WIDTH, 8, usize::MAX).expect("it flows");
    assert_eq!(flow.lines.len(), 5);
}

#[test]
fn the_field_scrolls_rather_than_push_the_answers_off() {
    let mut app = open(&[TEXT]);
    for n in 0..20 {
        type_in(&mut app, &format!("line {n}"));
        app.on_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL));
    }
    type_in(&mut app, "the end");
    let rows = page(&app);
    let field: Vec<&String> = rows[3..].iter().take_while(|row| !row.is_empty()).collect();
    assert_eq!(field.len(), 6);
    assert_eq!(field[5], "    the end");
    // A terminal too short for that takes the field's rows first.
    let short = page_at(&app, WIDTH, 11);
    assert_eq!(short.len(), 11, "{short:#?}");
    assert!(short.iter().any(|row| row == "  ❯ the end"), "{short:#?}");
}

/// What the cursor sits on over the painted page, and what is left of it.
fn caret(app: &App, width: u16, height: u16) -> (String, String) {
    let region = announcements_page_height(app, width, height).expect("open");
    let area = Rect::new(0, 0, width, region);
    let mut buf = buffer(width, region);
    render_live(area, &mut buf, app);
    let (x, y) = cursor_position(area, app);
    let before = row(&buf, y, width).chars().take(x.into()).collect();
    (buf[(x, y)].symbol().to_string(), before)
}

#[test]
fn the_caret_is_in_the_field_and_hidden_on_the_rows() {
    for height in [TALL, 12, 9] {
        let mut app = open(&[POLL]);
        assert!(!cursor_visible(&app), "nothing to type into");
        assert!(caret(&app, WIDTH, height).1.ends_with("Esc to skip"));
        press(&mut app, KeyCode::Down);
        assert_eq!(caret(&app, WIDTH, height).0, "❯", "its seat, unseen");
        press(&mut app, KeyCode::Char('3'));
        assert!(cursor_visible(&app));
        type_in(&mut app, "a phone");
        assert_eq!(caret(&app, WIDTH, height).1, "  ❯ a phone", "{height}");
    }
}
