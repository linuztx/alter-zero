//! The announcement line and the `/announcements` page
//! (`docs/distribution/announcements.md`).

use super::*;
use crate::announcements::{
    ANSWER_TEXT_MAX, AnnouncementsFile, AnswerError, Change, Outcome, parse_feed,
};
use crate::secrets::{SecretDraft, SecretRegistry, SecretStore, SecretValue};
use crate::settings::SettingKey;
use crate::telemetry::Platform;

const TODAY: &str = "2027-01-02";

const YES_NO: &str = r#"{"id":"yesnoyesno00","kind":"yes_no","title":"Vim keys?"}"#;
const POLL: &str = r#"{"id":"pollpollpoll","kind":"poll","title":"What next?",
    "options":["Voice input","Vim keys"]}"#;
const POLL_OTHER: &str = r#"{"id":"pollpollpoll","kind":"poll","title":"What next?",
    "options":["Voice input","Vim keys"],"other":true}"#;
const POLL_COMMENT: &str = r#"{"id":"pollpollpoll","kind":"poll","title":"What next?",
    "options":["Voice input","Vim keys"],"comment":true}"#;
const POLL_MANY: &str = r#"{"id":"pollpollpoll","kind":"poll","title":"Which?",
    "options":["One","Two","Three"],"multiple":true,"other":true}"#;
const NOTE: &str = r#"{"id":"notenotenote","kind":"note","title":"0.27 is out"}"#;
const NOTE_COMMENT: &str =
    r#"{"id":"notenotenote","kind":"note","title":"0.27 is out","comment":true}"#;
const TEXT: &str = r#"{"id":"texttexttext","kind":"text","title":"What is missing?"}"#;

fn file(items: &[&str]) -> AnnouncementsFile {
    let feed = format!(r#"{{"v":1,"announcements":[{}]}}"#, items.join(","));
    let mut file = AnnouncementsFile::default();
    file.receive(parse_feed(&feed).expect("a feed"), TODAY, "0.26.0");
    file
}

fn platform() -> Platform {
    Platform::new("0.26.0", "linux", "x86_64", Some("ubuntu"), Some("24.04"))
}

fn hand_over(app: &mut App, file: AnnouncementsFile) {
    app.set_announcements(file, platform(), TODAY);
}

/// An idle app that knows of these.
fn told(items: &[&str]) -> App {
    let mut app = App::new();
    hand_over(&mut app, file(items));
    app
}

/// …with the page open on the first.
fn open(items: &[&str]) -> App {
    let mut app = told(items);
    app.open_announcements();
    app
}

fn line(app: &App) -> Option<&str> {
    app.announcement_line().map(|one| one.title.as_str())
}

fn press(app: &mut App, code: KeyCode) -> Action {
    app.on_key(key(code))
}

fn type_in(app: &mut App, text: &str) {
    for c in text.chars() {
        assert_eq!(press(app, KeyCode::Char(c)), Action::None, "{c:?} is typed");
    }
}

/// The answer an action sends: its rows and its words.
#[track_caller]
fn sent(action: Action) -> (Vec<usize>, String) {
    match action {
        Action::AnswerAnnouncement { choices, text, .. } => (choices, text),
        other => panic!("nothing was sent: {other:?}"),
    }
}

fn problem(app: &App) -> Option<&str> {
    app.announcements_page.as_ref()?.problem.as_deref()
}

/// Which one is on the page, and of how many.
fn place(app: &App) -> (usize, usize) {
    let page = app.announcements_page.as_ref().expect("the page is open");
    page.place()
}

fn shown(app: &App) -> &str {
    let page = app.announcements_page.as_ref().expect("the page is open");
    &page.current().expect("one is on it").0.title
}

/// Its line going up today, as the file has it.
fn shown_today(id: &str) -> Option<Change> {
    Some(Change::Shown {
        id: id.into(),
        day: TODAY.into(),
    })
}

fn settled(id: &str, outcome: Outcome) -> Action {
    Action::RecordAnnouncement(Change::Settled {
        id: id.into(),
        outcome,
    })
}

/// The collector's word on `round` comes back: what goes in the file, and
/// what is said about it.
fn comes_back(
    app: &mut App,
    round: u64,
    result: Result<(), AnswerError>,
) -> (Option<Change>, String) {
    let back = app.announcement_answered(round, result);
    (
        back.change,
        back.toast.map_or_else(String::new, |toast| toast.text),
    )
}

// ===== the line =====

#[test]
fn a_line_goes_up_over_an_idle_empty_box() {
    let mut app = told(&[YES_NO]);
    assert_eq!(line(&app), None, "nothing is up until it arrives");
    assert_eq!(app.raise_announcement(), shown_today("yesnoyesno00"));
    assert_eq!(line(&app), Some("Vim keys?"));
    assert_eq!(
        app.raise_announcement(),
        None,
        "its day is written down once"
    );
    assert_eq!(App::new().raise_announcement(), None, "nothing to say");
}

#[test]
fn a_line_still_up_on_another_day_counts_that_day_too() {
    // A session left open for a week, whose line nobody answers.
    let mut app = App::new();
    let mut days = file(&[YES_NO]);
    let mut up = |day: &str| {
        app.set_announcements(days.clone(), platform(), day);
        let change = app.raise_announcement();
        if let Some(change) = &change {
            days.apply(change);
        }
        (change.is_some(), line(&app).is_some())
    };
    assert_eq!(up("2027-01-02"), (true, true));
    assert_eq!(up("2027-01-02"), (false, true));
    assert_eq!(up("2027-01-03"), (true, true));
    assert_eq!(up("2027-01-09"), (true, true));
    assert_eq!(up("2027-01-10"), (false, false), "three days were enough");
}

#[test]
fn it_never_arrives_under_a_hand_that_is_typing() {
    let mut app = told(&[YES_NO]);
    type_chars(&mut app, "fix the");
    assert_eq!(app.raise_announcement(), None);
    app.input.clear();
    app.begin_stream();
    assert_eq!(app.raise_announcement(), None, "nor into a turn");
    app.finish_stream();
    app.end_turn(1);
    app.open_discord_page();
    assert_eq!(app.raise_announcement(), None, "nor behind a page");
    app.close_discord_page();
    app.view = View::ToolOutput;
    assert_eq!(app.raise_announcement(), None, "nor under an overlay");
    app.view = View::Conversation;
    assert!(app.raise_announcement().is_some());
}

#[test]
fn once_up_it_stays_while_the_user_types_and_takes_no_key() {
    let mut app = told(&[YES_NO]);
    app.raise_announcement();
    // y is its answer on the page, and a letter here.
    type_chars(&mut app, "yes");
    assert_eq!(app.input.text(), "yes");
    assert_eq!(line(&app), Some("Vim keys?"));
}

#[test]
fn it_stands_aside_for_a_turn_a_page_and_an_overlay() {
    let mut app = told(&[YES_NO]);
    app.raise_announcement();
    app.begin_stream();
    assert_eq!(line(&app), None);
    app.finish_stream();
    app.end_turn(1);
    assert_eq!(line(&app), Some("Vim keys?"));
    app.open_discord_page();
    assert_eq!(line(&app), None);
    app.close_discord_page();
    app.view = View::ContextDebug;
    assert_eq!(line(&app), None);
    app.view = View::Conversation;
    assert_eq!(line(&app), Some("Vim keys?"));
}

#[test]
fn either_switch_takes_it_down_at_once() {
    for key in [SettingKey::Announcements, SettingKey::Telemetry] {
        let mut app = told(&[YES_NO]);
        app.raise_announcement();
        assert!(app.settings_mut().cycle(key));
        assert_eq!(line(&app), None, "{key:?}");
        assert_eq!(app.raise_announcement(), None, "{key:?}");
    }
}

#[test]
fn the_newest_waiting_one_is_said_first_and_the_next_once_it_is_dealt_with() {
    let mut app = told(&[YES_NO, NOTE]);
    app.raise_announcement();
    assert_eq!(line(&app), Some("Vim keys?"));
    app.open_announcements();
    press(&mut app, KeyCode::Esc);
    app.on_key(ctrl('c'));
    assert_eq!(line(&app), None, "gone for good");
    assert_eq!(app.raise_announcement(), shown_today("notenotenote"));
    assert_eq!(line(&app), Some("0.27 is out"));
}

#[test]
fn what_is_for_others_or_over_is_never_said() {
    let mac = r#"{"id":"aaaaaaaaaaaa","kind":"note","title":"Macs","systems":["macos"]}"#;
    let later = r#"{"id":"bbbbbbbbbbbb","kind":"note","title":"New","min_version":"0.27.0"}"#;
    let over = r#"{"id":"cccccccccccc","kind":"note","title":"Old","closes_on":"2027-01-01"}"#;
    let mut app = told(&[mac, later, over]);
    assert_eq!(app.raise_announcement(), None);
    app.open_announcements();
    assert!(
        app.announcements_page
            .as_ref()
            .expect("open")
            .current()
            .is_none()
    );
}

#[test]
fn a_fourth_day_is_not_asked_for() {
    let mut told = file(&[YES_NO]);
    for day in ["2026-12-20", "2026-12-21", "2026-12-28"] {
        told.apply(&Change::Shown {
            id: "yesnoyesno00".into(),
            day: day.into(),
        });
    }
    let mut app = App::new();
    hand_over(&mut app, told);
    assert_eq!(app.raise_announcement(), None);
    app.open_announcements();
    assert_eq!(shown(&app), "Vim keys?", "the command still has it");
}

// ===== the command =====

#[test]
fn slash_announcements_opens_the_page_on_what_waits() {
    let mut app = told(&[NOTE, YES_NO]);
    app.open_announcements();
    press(&mut app, KeyCode::Enter);
    app.on_key(ctrl('c'));
    type_chars(&mut app, "/announcements");
    assert_eq!(press(&mut app, KeyCode::Enter), Action::OpenAnnouncements);
    assert!(app.input.is_empty() && app.command_menu.is_none());
    assert_eq!(
        shown(&app),
        "Vim keys?",
        "the newest is read, this one waits"
    );
    let page = app.announcements_page.as_ref().expect("open");
    assert_eq!(page.news, FeedCheck::Running, "the loop asks for more");
    assert_eq!(page.place(), (1, 2), "and the other is still there");
}

#[test]
fn slash_a_still_archives() {
    let names: Vec<&str> = COMMANDS
        .iter()
        .map(|command| command.name.as_ref())
        .filter(|name| name.starts_with('a'))
        .collect();
    assert_eq!(names, ["archive", "announcements"]);
}

#[test]
fn the_page_says_why_there_is_nothing_when_it_is_off() {
    let mut app = told(&[YES_NO]);
    app.settings_mut().cycle(SettingKey::Announcements);
    type_chars(&mut app, "/announcements");
    assert_eq!(
        press(&mut app, KeyCode::Enter),
        Action::Toast("Announcements are off — turn them on in /settings".into())
    );
    app.settings_mut().cycle(SettingKey::Telemetry);
    type_chars(&mut app, "/announcements");
    assert_eq!(
        press(&mut app, KeyCode::Enter),
        Action::Toast("Announcements need telemetry, and it is off".into())
    );
    assert!(app.announcements_page.is_none());
}

#[test]
fn a_page_with_nothing_on_it_fills_as_the_news_comes_in() {
    let mut app = open(&[]);
    let news = |app: &App| app.announcements_page.as_ref().expect("open").news;
    assert_eq!(news(&app), FeedCheck::Running);
    assert_eq!(press(&mut app, KeyCode::Char('y')), Action::None);
    hand_over(&mut app, file(&[YES_NO]));
    app.announcements_checked(true);
    assert_eq!(shown(&app), "Vim keys?");
    assert_eq!(news(&app), FeedCheck::Done);

    let mut app = open(&[]);
    app.announcements_checked(false);
    assert_eq!(news(&app), FeedCheck::Failed);
    assert_eq!(press(&mut app, KeyCode::Enter), Action::CloseAnnouncements);
    app.announcements_checked(true);
    assert!(
        app.announcements_page.is_none(),
        "news opens nothing itself"
    );
}

#[test]
fn news_never_takes_the_place_of_what_is_being_read() {
    // A key that answers is never one frame away from answering another.
    let mut app = open(&[YES_NO]);
    hand_over(&mut app, file(&[POLL, YES_NO]));
    app.announcements_checked(true);
    assert_eq!((shown(&app), place(&app)), ("Vim keys?", (1, 2)));
    // Not even one that was closed while it was open.
    hand_over(&mut app, file(&[POLL]));
    assert_eq!((shown(&app), place(&app)), ("Vim keys?", (1, 2)));
    press(&mut app, KeyCode::Right);
    assert_eq!(shown(&app), "What next?", "news comes last");
}

#[test]
fn one_that_was_reworded_is_read_as_it_is_now() {
    let mut app = open(&[YES_NO, POLL]);
    hand_over(
        &mut app,
        file(&[YES_NO, &POLL.replace("What next?", "What now?")]),
    );
    press(&mut app, KeyCode::Right);
    assert_eq!(shown(&app), "What now?");
}

// ===== answering =====

#[test]
fn nothing_is_chosen_until_the_user_chooses_it() {
    // The Enter that opened the page, pressed twice, must not answer.
    for question in [YES_NO, POLL, POLL_COMMENT] {
        let mut app = open(&[question]);
        assert_eq!(press(&mut app, KeyCode::Enter), Action::None, "{question}");
        assert_eq!(problem(&app), Some("Choose an answer first"), "{question}");
        press(&mut app, KeyCode::Down);
        assert_eq!(problem(&app), None, "a key answers the complaint");
        let action = press(&mut app, KeyCode::Enter);
        assert_eq!(sent(action), (vec![0], String::new()), "{question}");
    }
}

#[test]
fn words_without_an_answer_send_the_keys_back_to_the_rows() {
    let many = r#"{"id":"pollpollpoll","kind":"poll","title":"Which?",
        "options":["One","Two"],"multiple":true,"comment":true}"#;
    for (question, asks_for, choose) in [
        (POLL_COMMENT, "Choose an answer first", KeyCode::Down),
        (many, "Choose at least one with Space", KeyCode::Char(' ')),
    ] {
        let mut app = open(&[question]);
        press(&mut app, KeyCode::Tab);
        type_in(&mut app, "because");
        assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
        assert_eq!(problem(&app), Some(asks_for));
        press(&mut app, choose);
        let action = press(&mut app, KeyCode::Enter);
        assert_eq!(sent(action), (vec![0], "because".into()), "{asks_for}");
    }
}

#[test]
fn y_and_n_answer_at_once() {
    for (pressed, row) in [('y', 0), ('n', 1), ('Y', 0), ('N', 1)] {
        let mut app = open(&[YES_NO]);
        let action = press(&mut app, KeyCode::Char(pressed));
        assert_eq!(sent(action), (vec![row], String::new()), "{pressed}");
        assert!(app.announcements_page.is_some(), "open until it is taken");
        assert!(app.announcement_sending());
    }
}

#[test]
fn a_digit_answers_a_poll_and_so_do_the_arrows_and_enter() {
    let mut app = open(&[POLL]);
    assert_eq!(
        press(&mut app, KeyCode::Char('9')),
        Action::None,
        "no such row"
    );
    assert_eq!(press(&mut app, KeyCode::Char('0')), Action::None);
    let action = press(&mut app, KeyCode::Char('2'));
    assert_eq!(sent(action), (vec![1], String::new()));

    let mut app = open(&[POLL]);
    press(&mut app, KeyCode::Up);
    let action = press(&mut app, KeyCode::Enter);
    assert_eq!(
        sent(action),
        (vec![1], String::new()),
        "↑ wraps to the last"
    );
}

#[test]
fn several_answers_are_ticked_and_sent_together() {
    let mut app = open(&[POLL_MANY]);
    assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
    assert_eq!(problem(&app), Some("Choose at least one with Space"));
    press(&mut app, KeyCode::Char('3'));
    assert_eq!(problem(&app), None, "a key answers the complaint");
    press(&mut app, KeyCode::Home);
    press(&mut app, KeyCode::Char(' '));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char(' '));
    press(&mut app, KeyCode::Char(' '));
    let action = press(&mut app, KeyCode::Enter);
    assert_eq!(sent(action), (vec![0, 2], String::new()));
}

#[test]
fn something_else_takes_the_users_own_words() {
    let mut app = open(&[POLL_OTHER]);
    assert_eq!(
        press(&mut app, KeyCode::Char('3')),
        Action::None,
        "it needs words first"
    );
    assert!(app.announcement_text().is_some(), "so the field is open");
    assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
    assert_eq!(problem(&app), Some("Write your answer first"));
    type_in(&mut app, "A yes 1");
    let action = press(&mut app, KeyCode::Enter);
    assert_eq!(sent(action), (vec![2], "A yes 1".into()));

    // Typing on its row starts it too, as on the agent's own questions.
    let mut app = open(&[POLL_OTHER]);
    press(&mut app, KeyCode::End);
    type_in(&mut app, "hi");
    let action = press(&mut app, KeyCode::Enter);
    assert_eq!(sent(action), (vec![2], "hi".into()));
}

#[test]
fn words_for_something_else_never_go_with_another_answer() {
    let mut app = open(&[POLL_OTHER]);
    press(&mut app, KeyCode::Char('3'));
    type_in(&mut app, "on second thought");
    press(&mut app, KeyCode::Esc);
    assert!(app.announcement_text().is_none());
    let action = press(&mut app, KeyCode::Char('1'));
    assert_eq!(sent(action), (vec![0], String::new()));
}

#[test]
fn ticking_something_else_opens_its_field() {
    let mut app = open(&[POLL_MANY]);
    press(&mut app, KeyCode::Char('1'));
    press(&mut app, KeyCode::Char('4'));
    type_in(&mut app, "mine");
    let action = press(&mut app, KeyCode::Enter);
    assert_eq!(sent(action), (vec![0, 3], "mine".into()));
}

#[test]
fn tab_adds_a_few_words_to_an_answer() {
    let mut app = open(&[POLL_COMMENT]);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Tab);
    type_in(&mut app, "1 day, yes");
    let action = press(&mut app, KeyCode::Enter);
    assert_eq!(sent(action), (vec![0], "1 day, yes".into()));
    // With no comment to make there is nowhere to go.
    let mut app = open(&[POLL]);
    press(&mut app, KeyCode::Tab);
    assert!(app.announcement_text().is_none());
}

#[test]
fn leaving_the_field_keeps_its_words() {
    for leave in [KeyCode::Esc, KeyCode::Tab, KeyCode::BackTab] {
        let mut app = open(&[POLL_COMMENT]);
        press(&mut app, KeyCode::Tab);
        type_in(&mut app, "hi");
        assert_eq!(press(&mut app, leave), Action::None, "{leave:?}");
        assert!(app.announcements_page.is_some(), "{leave:?}");
        let action = press(&mut app, KeyCode::Char('1'));
        assert_eq!(sent(action), (vec![0], "hi".into()), "{leave:?}");
    }
    // ↑ from its first character, as on every modal with a field.
    let mut app = open(&[POLL_COMMENT]);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Up);
    assert_eq!(press(&mut app, KeyCode::Char('2')), {
        Action::AnswerAnnouncement {
            round: 1,
            id: "pollpollpoll".into(),
            choices: vec![1],
            text: String::new(),
        }
    });
}

#[test]
fn a_reply_is_written_in_a_field_of_several_lines() {
    let mut app = open(&[TEXT]);
    assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
    assert_eq!(problem(&app), Some("Write your answer first"));
    type_in(&mut app, "y");
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT));
    app.on_key(ctrl('j'));
    type_in(&mut app, "done");
    app.on_key(ctrl('w'));
    type_in(&mut app, "n");
    let action = press(&mut app, KeyCode::Enter);
    assert_eq!(sent(action), (vec![], "y\n\nn".into()));
}

#[test]
fn a_reply_longer_than_the_collector_takes_is_not_cut() {
    let mut app = open(&[TEXT]);
    app.on_paste(&"é".repeat(ANSWER_TEXT_MAX + 1));
    assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
    assert_eq!(
        problem(&app),
        Some("Too long by 1 character"),
        "the words are theirs to choose between"
    );
    press(&mut app, KeyCode::Backspace);
    let (_, text) = sent(press(&mut app, KeyCode::Enter));
    assert_eq!(text.chars().count(), ANSWER_TEXT_MAX);
}

#[test]
fn a_paste_goes_into_the_field_and_never_into_the_draft() {
    let mut app = open(&[POLL_COMMENT]);
    app.on_paste("lost");
    assert!(app.input.is_empty(), "the draft isn't on screen");
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Tab);
    app.on_paste("one\r\ntwo\u{7}");
    let action = press(&mut app, KeyCode::Enter);
    assert_eq!(sent(action), (vec![0], "one\ntwo".into()));
    assert!(app.input.is_empty());
}

#[test]
fn a_stored_secret_typed_into_an_answer_stays_here() {
    let mut app = open(&[TEXT]);
    let mut store = SecretStore::new();
    store
        .apply(&SecretDraft {
            original: None,
            name: "GH_TOKEN".into(),
            value: Some(SecretValue::new("ghp_abcdefghijklmnop")),
            context: String::new(),
        })
        .expect("a valid secret");
    app.set_secret_redactor(SecretRegistry::new(store).redactor());
    app.on_paste("my token is ghp_abcdefghijklmnop");
    let (_, text) = sent(press(&mut app, KeyCode::Enter));
    assert!(!text.contains("ghp_"), "{text}");
    assert_eq!(app.take_masked_secrets(), ["GH_TOKEN"]);
}

// ===== leaving =====

#[test]
fn esc_skips_a_question_and_goes_on_to_the_next() {
    let mut app = open(&[YES_NO, POLL]);
    assert_eq!(
        press(&mut app, KeyCode::Esc),
        settled("yesnoyesno00", Outcome::Skipped)
    );
    assert_eq!(shown(&app), "What next?");
    press(&mut app, KeyCode::Esc);
    assert!(app.announcements_page.is_none(), "the last one closes it");
}

#[test]
fn a_note_is_read_by_either_key() {
    for code in [KeyCode::Enter, KeyCode::Esc] {
        let mut app = open(&[NOTE]);
        assert_eq!(
            press(&mut app, code),
            settled("notenotenote", Outcome::Read),
            "{code:?}"
        );
        assert!(app.announcements_page.is_none());
    }
}

#[test]
fn a_note_that_takes_a_reply_sends_one() {
    let mut app = open(&[NOTE_COMMENT]);
    press(&mut app, KeyCode::Tab);
    type_in(&mut app, "Great");
    assert_eq!(
        sent(press(&mut app, KeyCode::Enter)),
        (vec![], "Great".into())
    );
    // An empty one is no reply: the note is just read.
    let mut app = open(&[NOTE_COMMENT]);
    press(&mut app, KeyCode::Tab);
    assert_eq!(
        press(&mut app, KeyCode::Enter),
        settled("notenotenote", Outcome::Read)
    );
}

#[test]
fn ctrl_c_closes_the_page_and_leaves_the_question_waiting() {
    let mut app = open(&[YES_NO]);
    assert_eq!(app.on_key(ctrl('c')), Action::CloseAnnouncements);
    assert!(app.announcements_page.is_none());
    assert!(app.raise_announcement().is_some(), "its line comes back");
}

#[test]
fn what_was_written_and_not_sent_is_there_when_the_page_opens_again() {
    let mut app = open(&[TEXT]);
    type_in(&mut app, "half a thought");
    press(&mut app, KeyCode::Esc);
    assert!(app.announcements_page.is_none());
    app.open_announcements();
    assert_eq!(
        app.announcement_text().expect("its field").text(),
        "half a thought"
    );
}

#[test]
fn an_answer_opened_again_is_changed_rather_than_skipped() {
    let mut answered = file(&[POLL_COMMENT]);
    answered.apply(&Change::Answered {
        id: "pollpollpoll".into(),
        choices: vec![1],
        text: "hjkl".into(),
    });
    let mut app = App::new();
    hand_over(&mut app, answered);
    app.open_announcements();
    let page = app.announcements_page.as_ref().expect("open");
    let (_, draft) = page.current().expect("one");
    assert_eq!(
        (draft.row, draft.text.text()),
        (Some(1), "hjkl"),
        "as it was given"
    );
    assert_eq!(press(&mut app, KeyCode::Esc), Action::CloseAnnouncements);

    app.open_announcements();
    press(&mut app, KeyCode::Up);
    let action = press(&mut app, KeyCode::Enter);
    assert_eq!(sent(action), (vec![0], "hjkl".into()));
}

// ===== what the collector said =====

/// Press y and hand back the round it went under.
fn answer_yes(app: &mut App) -> u64 {
    match press(app, KeyCode::Char('y')) {
        Action::AnswerAnnouncement { round, .. } => round,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_taken_answer_closes_the_page_with_a_thank_you() {
    let mut app = open(&[YES_NO]);
    let round = answer_yes(&mut app);
    // While it goes there is one thing to do, which is to leave.
    assert_eq!(press(&mut app, KeyCode::Char('n')), Action::None);
    assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
    let (change, said) = comes_back(&mut app, round, Ok(()));
    assert_eq!(
        change,
        Some(Change::Answered {
            id: "yesnoyesno00".into(),
            choices: vec![0],
            text: String::new(),
        })
    );
    assert_eq!(said, "Answer sent — thank you");
    assert!(app.announcements_page.is_none());
    assert_eq!(app.raise_announcement(), None, "it is answered");
}

#[test]
fn a_taken_answer_goes_on_to_the_next_question() {
    let mut app = open(&[YES_NO, POLL, TEXT]);
    let round = answer_yes(&mut app);
    let (change, _) = comes_back(&mut app, round, Ok(()));
    assert_eq!((shown(&app), place(&app)), ("What next?", (2, 3)));
    assert!(!app.announcement_sending());
    // The file that comes back with the answer in it moves none of them.
    let mut answered = file(&[YES_NO, POLL, TEXT]);
    answered.apply(&change.expect("for the file"));
    hand_over(&mut app, answered);
    assert_eq!((shown(&app), place(&app)), ("What next?", (2, 3)));
}

#[test]
fn the_next_question_may_be_one_that_was_passed_over() {
    let mut app = open(&[POLL, YES_NO]);
    press(&mut app, KeyCode::Right);
    let round = answer_yes(&mut app);
    comes_back(&mut app, round, Ok(()));
    assert_eq!((shown(&app), place(&app)), ("What next?", (1, 2)));
}

#[test]
fn a_failure_stays_on_the_page_with_the_words_kept() {
    let mut app = open(&[TEXT]);
    type_in(&mut app, "words");
    let Action::AnswerAnnouncement { round, .. } = press(&mut app, KeyCode::Enter) else {
        panic!("sent");
    };
    let back = comes_back(&mut app, round, Err(AnswerError::Unreachable));
    assert_eq!(back, (None, String::new()), "the page says it");
    assert_eq!(
        problem(&app),
        Some("Couldn't send it: no connection to the server")
    );
    let (_, text) = sent(press(&mut app, KeyCode::Enter));
    assert_eq!(text, "words", "Enter tries again");
    let back = comes_back(&mut app, round, Err(AnswerError::Busy));
    assert_eq!(back, (None, String::new()), "a round already over");
    assert!(app.announcement_sending());
}

#[test]
fn leaving_while_it_goes_still_says_how_it_went() {
    for (result, said) in [
        (Ok(()), "Answer sent — thank you"),
        (
            Err(AnswerError::Refused(503)),
            "Sending your answer failed: the server answered 503",
        ),
    ] {
        let mut app = open(&[YES_NO]);
        let round = answer_yes(&mut app);
        assert_eq!(press(&mut app, KeyCode::Esc), Action::CloseAnnouncements);
        // Opened again it is still on its way, and not to be sent twice.
        app.open_announcements();
        assert!(app.announcement_sending());
        assert_eq!(press(&mut app, KeyCode::Char('n')), Action::None);
        app.on_key(ctrl('c'));
        assert_eq!(comes_back(&mut app, round, result).1, said);
        assert!(app.announcements_page.is_none());
    }
}

#[test]
fn one_that_closed_meanwhile_says_so_and_moves_on() {
    let mut app = open(&[YES_NO, NOTE]);
    let round = answer_yes(&mut app);
    let (change, said) = comes_back(&mut app, round, Err(AnswerError::Closed));
    assert_eq!(
        change,
        Some(Change::Closed {
            id: "yesnoyesno00".into()
        })
    );
    assert_eq!(said, "That one closed before your answer arrived");
    assert_eq!(shown(&app), "0.27 is out");
    app.on_key(ctrl('c'));
    app.open_announcements();
    assert_eq!(app.announcements_page.expect("open").place(), (1, 1));
}

// ===== more than one =====

#[test]
fn left_and_right_go_through_them_keeping_what_was_picked() {
    let mut app = open(&[POLL, YES_NO]);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Right);
    assert_eq!(shown(&app), "Vim keys?");
    press(&mut app, KeyCode::Right);
    assert_eq!(shown(&app), "Vim keys?", "it has an end");
    press(&mut app, KeyCode::Left);
    assert_eq!(shown(&app), "What next?");
    let action = press(&mut app, KeyCode::Enter);
    assert_eq!(
        sent(action),
        (vec![0], String::new()),
        "the first was picked"
    );
}

#[test]
fn the_others_are_a_step_away_from_a_field_with_nothing_in_it() {
    let mut app = open(&[TEXT, YES_NO]);
    press(&mut app, KeyCode::Right);
    assert_eq!(shown(&app), "Vim keys?");
    press(&mut app, KeyCode::Left);
    type_in(&mut app, "ab");
    press(&mut app, KeyCode::Left);
    type_in(&mut app, "c");
    assert_eq!(app.announcement_text().expect("its field").text(), "acb");
}

#[test]
fn c_copies_the_link_where_there_is_one() {
    let linked = r#"{"id":"notenotenote","kind":"note","title":"t","link":"https://a.dev/x","comment":true}"#;
    let mut app = open(&[linked]);
    assert_eq!(
        press(&mut app, KeyCode::Char('c')),
        Action::CopyLink("https://a.dev/x".into())
    );
    press(&mut app, KeyCode::Tab);
    type_in(&mut app, "c");
    let mut app = open(&[NOTE]);
    assert_eq!(press(&mut app, KeyCode::Char('c')), Action::None);
}

#[test]
fn the_page_takes_every_key_and_the_bands_close_under_it() {
    let mut app = told(&[YES_NO]);
    app.shortcuts_open = true;
    app.open_announcements();
    assert!(!app.shortcuts_open);
    for c in ['?', '/', '@', '!', 'x'] {
        assert_eq!(press(&mut app, KeyCode::Char(c)), Action::None, "{c:?}");
    }
    assert!(app.input.is_empty() && app.command_menu.is_none() && !app.shell_mode);
    app.set_command_elapsed(Some(Duration::from_secs(9)));
    assert_eq!(
        app.background_hint_elapsed(),
        None,
        "ctrl+b is the page's too"
    );
}
