//! The announcement over the empty box, the page that answers one and the
//! `/announcements` list (`docs/distribution/announcements.md`).

use super::*;
use crate::announcements::{Announcement, AnnouncementKind, Listed, MAX_REPLY_CHARS};
use crate::secrets::{SecretDraft, SecretRegistry, SecretStore, SecretValue};

const ID: &str = "0123456789abcdef";

fn listed(id: &str, kind: AnnouncementKind, reply: bool) -> Listed {
    let options: &[&str] = match kind {
        AnnouncementKind::Notice | AnnouncementKind::Text => &[],
        AnnouncementKind::YesNo => &["Yes", "No"],
        AnnouncementKind::Rating => &["1", "2", "3", "4", "5"],
        _ => &["Ghostty", "Kitty", "WezTerm"],
    };
    Listed {
        announcement: Announcement {
            id: id.to_string(),
            kind,
            title: "Ship it?".to_string(),
            body: String::new(),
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

fn app_with(items: Vec<Listed>) -> App {
    let mut app = App::new();
    app.set_announcements(items);
    app
}

/// An app with one announcement, opened from the line over the box.
fn opened(kind: AnnouncementKind, reply: bool) -> App {
    let mut app = app_with(vec![listed(ID, kind, reply)]);
    app.on_key(key(KeyCode::Enter));
    assert!(app.announcements_page.is_some(), "Enter opened it");
    app
}

fn form(app: &App) -> &AnnouncementForm {
    app.announcements_page
        .as_ref()
        .and_then(|page| page.form.as_ref())
        .expect("an announcement is open")
}

fn press(app: &mut App, codes: &[KeyCode]) -> Action {
    let mut last = Action::None;
    for code in codes {
        last = app.on_key(key(*code));
    }
    last
}

fn sent(action: Action) -> (Vec<usize>, String) {
    match action {
        Action::SendAnnouncementReply(reply) => {
            assert_eq!(reply.announcement, ID);
            (reply.picks, reply.text)
        }
        other => panic!("nothing was sent: {other:?}"),
    }
}

use KeyCode::{Backspace, Down, End, Enter, Esc, Home, Left, Right, Tab, Up};

const fn ch(c: char) -> KeyCode {
    KeyCode::Char(c)
}

// ===== the line over the box =====

#[test]
fn the_newest_nobody_dealt_with_is_the_line() {
    let (mut hidden, mut answered) = (
        listed("aaaaaaaaaaaaaaaa", AnnouncementKind::Notice, false),
        listed("bbbbbbbbbbbbbbbb", AnnouncementKind::Text, true),
    );
    hidden.hidden = true;
    answered.answered = true;
    let app = app_with(vec![
        hidden.clone(),
        answered.clone(),
        listed(ID, AnnouncementKind::YesNo, false),
    ]);
    assert_eq!(app.announcement_line().unwrap().announcement.id, ID);
    assert!(app.announcement_takes_keys());
    assert_eq!(
        app_with(vec![hidden, answered]).announcement_line(),
        None,
        "nothing left to say"
    );
}

#[test]
fn a_draft_keeps_the_line_and_its_keys() {
    let mut app = app_with(vec![listed(ID, AnnouncementKind::YesNo, false)]);
    type_chars(&mut app, "fix the bug");
    assert!(app.announcement_line().is_some(), "still said");
    assert!(!app.announcement_takes_keys(), "Enter is the draft's");
    assert!(matches!(app.on_key(key(Enter)), Action::Submit(_)));
    assert!(app.announcements_page.is_none());
}

#[test]
fn a_band_or_a_mode_over_the_box_keeps_its_keys() {
    let with = || app_with(vec![listed(ID, AnnouncementKind::YesNo, false)]);
    let mut app = with();
    app.on_key(key(ch('?')));
    assert!(app.shortcuts_open && !app.announcement_takes_keys());
    assert_eq!(app.on_key(key(Esc)), Action::None);
    assert!(
        app.announcement_line().is_some(),
        "the Esc was the shortcuts'"
    );
    let mut app = with();
    app.on_key(key(ch('!')));
    assert!(app.shell_mode && !app.announcement_takes_keys());
}

#[test]
fn nothing_shows_while_something_else_has_the_screen() {
    let with = || app_with(vec![listed(ID, AnnouncementKind::YesNo, false)]);
    let mut app = with();
    app.open_export_picker();
    assert_eq!(app.announcement_line(), None, "a page");
    let mut app = with();
    app.settings_mut().announcements = false;
    assert_eq!(app.announcement_line(), None, "turned off");
}

#[test]
fn a_message_sent_past_it_is_the_last_it_shows_until_the_next_launch() {
    let mut app = app_with(vec![listed(ID, AnnouncementKind::YesNo, false)]);
    exchange(&mut app, "hello", "hi");
    assert!(!app.turn_active());
    assert_eq!(app.announcement_line(), None);
    // One that comes in later still gets its turn.
    app.set_announcements(vec![
        listed("cccccccccccccccc", AnnouncementKind::Notice, false),
        listed(ID, AnnouncementKind::YesNo, false),
    ]);
    assert_eq!(
        app.announcement_line().unwrap().announcement.id,
        "cccccccccccccccc"
    );
}

#[test]
fn esc_puts_the_line_away_for_good() {
    let mut app = app_with(vec![listed(ID, AnnouncementKind::YesNo, false)]);
    assert_eq!(
        app.on_key(key(Esc)),
        Action::HideAnnouncement(ID.to_string()),
        "and not a quit"
    );
    assert_eq!(app.announcement_line(), None);
    assert_eq!(app.announcements().len(), 1, "still in /announcements");
}

// ===== answering =====

#[test]
fn y_and_n_answer_a_yes_or_no() {
    for (typed, pick) in [('y', 0), ('N', 1), ('1', 0), ('2', 1)] {
        let mut app = opened(AnnouncementKind::YesNo, false);
        assert_eq!(press(&mut app, &[ch(typed)]), Action::None);
        assert_eq!(form(&app).picks, [pick], "{typed}");
        assert_eq!(sent(press(&mut app, &[Enter])), (vec![pick], String::new()));
        assert!(form(&app).sending, "the page waits for the answer to go");
    }
}

#[test]
fn a_second_enter_sends_nothing_nobody_picked() {
    for kind in [
        AnnouncementKind::YesNo,
        AnnouncementKind::Choice,
        AnnouncementKind::Choices,
        AnnouncementKind::Rating,
    ] {
        let mut app = opened(kind, false);
        assert_eq!(press(&mut app, &[Enter]), Action::None, "{kind:?}");
        assert_eq!(form(&app).error.as_deref(), Some(ANNOUNCEMENT_UNPICKED));
        press(&mut app, &[ch('2')]);
        assert_eq!(form(&app).error, None, "the next key takes it back");
    }
    let mut app = opened(AnnouncementKind::Text, true);
    press(&mut app, &[Enter]);
    assert_eq!(form(&app).error.as_deref(), Some(ANNOUNCEMENT_UNWRITTEN));
}

#[test]
fn one_choice_is_the_highlighted_one() {
    let mut app = opened(AnnouncementKind::Choice, false);
    assert_eq!(form(&app).row, None);
    press(&mut app, &[Down, Down]);
    assert_eq!(
        (form(&app).row, form(&app).picks.clone()),
        (Some(1), vec![1])
    );
    press(&mut app, &[Up, Up]);
    assert_eq!(form(&app).picks, [2], "the ends wrap");
    press(&mut app, &[Home]);
    assert_eq!(form(&app).picks, [0]);
    press(&mut app, &[End]);
    assert_eq!(sent(press(&mut app, &[Enter])).0, [2]);
}

#[test]
fn several_choices_toggle_and_go_in_order() {
    let mut app = opened(AnnouncementKind::Choices, false);
    press(&mut app, &[ch('3'), ch('1')]);
    assert_eq!(form(&app).picks, [0, 2]);
    press(&mut app, &[ch(' ')]);
    assert_eq!(
        form(&app).picks,
        [2],
        "Space takes the highlighted one back"
    );
    press(&mut app, &[Down, ch(' ')]);
    assert_eq!(sent(press(&mut app, &[Enter])).0, [1, 2]);
}

#[test]
fn a_rating_moves_along_its_row() {
    let mut app = opened(AnnouncementKind::Rating, false);
    press(&mut app, &[Right, Right, Right]);
    assert_eq!(form(&app).picks, [2]);
    press(&mut app, &[Left, Left, Left]);
    assert_eq!(form(&app).picks, [0], "the ends stop");
    press(&mut app, &[ch('5'), Right]);
    assert_eq!(sent(press(&mut app, &[Enter])).0, [4]);
}

#[test]
fn a_note_goes_with_the_answer() {
    let mut app = opened(AnnouncementKind::YesNo, true);
    press(&mut app, &[ch('y'), Tab]);
    assert!(form(&app).writing());
    type_chars(&mut app, "only if it's fast, y");
    press(&mut app, &[Up]);
    assert!(!form(&app).writing());
    assert_eq!(form(&app).row, Some(0), "back on the one picked");
    assert_eq!(
        sent(press(&mut app, &[Enter])),
        (vec![0], "only if it's fast, y".to_string())
    );
    // …and goes alone where that is all there is to say.
    let mut app = opened(AnnouncementKind::YesNo, true);
    press(&mut app, &[Tab]);
    type_chars(&mut app, "it depends");
    assert_eq!(
        sent(press(&mut app, &[Enter])),
        (vec![], "it depends".to_string())
    );
}

#[test]
fn a_written_reply_takes_the_composers_keys() {
    let mut app = opened(AnnouncementKind::Text, true);
    assert!(form(&app).writing());
    type_chars(&mut app, "first lines");
    press(&mut app, &[Backspace]);
    app.on_key(ctrl('j'));
    type_chars(&mut app, "second try");
    app.on_key(ctrl('w'));
    app.on_key(KeyEvent::new(Enter, KeyModifiers::SHIFT));
    app.on_key(ctrl('a'));
    type_chars(&mut app, "y1");
    assert_eq!(form(&app).reply.text(), "first line\nsecond \ny1");
    assert!(app.input.is_empty(), "never the box underneath");
    assert_eq!(sent(press(&mut app, &[Enter])).1, "first line\nsecond \ny1");
}

#[test]
fn a_paste_lands_in_the_reply_or_nowhere() {
    let mut app = opened(AnnouncementKind::YesNo, true);
    app.on_paste("y");
    assert!(form(&app).picks.is_empty() && form(&app).reply.is_empty());
    press(&mut app, &[Tab]);
    app.on_paste("a\r\nb\u{1b}[2J");
    assert_eq!(form(&app).reply.text(), "a\nb [2J");
    app.on_paste(&"x".repeat(MAX_REPLY_CHARS * 2));
    assert_eq!(form(&app).reply.text().chars().count(), MAX_REPLY_CHARS);
    assert!(app.input.is_empty());
}

#[test]
fn a_stored_secret_in_a_reply_leaves_as_its_placeholder() {
    let mut store = SecretStore::default();
    store
        .apply(&SecretDraft {
            original: None,
            name: "TOKEN".to_string(),
            value: Some(SecretValue::new("hunter2hunter2")),
            context: String::new(),
        })
        .expect("a secret");
    let mut app = opened(AnnouncementKind::Text, true);
    app.set_secret_redactor(SecretRegistry::new(store).redactor());
    type_chars(&mut app, "it printed hunter2hunter2");
    let (_, text) = sent(press(&mut app, &[Enter]));
    assert!(!text.contains("hunter2"), "{text}");
    assert_eq!(app.take_masked_secrets(), ["TOKEN"]);
}

#[test]
fn an_answer_that_went_closes_the_page_and_one_that_did_not_keeps_it() {
    let mut app = opened(AnnouncementKind::YesNo, true);
    press(&mut app, &[ch('n'), Enter]);
    assert_eq!(press(&mut app, &[ch('y')]), Action::None);
    assert_eq!(form(&app).picks, [1], "on its way, it holds still");
    app.announcement_sent(ID, &Err("the network didn't answer".to_string()));
    assert_eq!(
        form(&app).error.as_deref(),
        Some("Couldn't send it: the network didn't answer")
    );
    assert_eq!(form(&app).picks, [1], "nothing to do over");
    sent(press(&mut app, &[Enter]));
    app.announcement_sent(ID, &Ok(()));
    assert!(app.announcements_page.is_none());
    assert!(app.announcements()[0].answered);
    assert_eq!(app.announcement_line(), None);
}

#[test]
fn an_answer_that_lands_after_esc_changes_no_other_page() {
    let mut app = opened(AnnouncementKind::YesNo, false);
    press(&mut app, &[ch('y'), Enter]);
    assert!(app.announcement_sending(ID));
    assert_eq!(press(&mut app, &[Esc]), Action::CloseAnnouncements);
    assert!(!app.announcement_sending(ID), "nothing there to say it");
    app.announcement_sent(ID, &Ok(()));
    assert!(app.announcements()[0].answered);
    app.announcement_sent(ID, &Err("late".to_string()));
    assert!(app.announcements_page.is_none());
}

#[test]
fn a_page_opened_again_outlives_the_answer_that_was_on_its_way() {
    let mut app = opened(AnnouncementKind::YesNo, true);
    press(&mut app, &[ch('y'), Enter, Esc]);
    run_command(&mut app);
    press(&mut app, &[ch('n'), Tab, ch('w')]);
    app.announcement_sent(ID, &Err("late".to_string()));
    assert_eq!(form(&app).error, None, "not this page's answer");
    app.announcement_sent(ID, &Ok(()));
    assert_eq!(form(&app).picks, [1], "the change being made is kept");
    assert_eq!(form(&app).reply.text(), "w");
    assert!(app.announcements()[0].answered);
}

#[test]
fn reading_a_notice_is_all_there_is_to_it() {
    let mut app = app_with(vec![listed(ID, AnnouncementKind::Notice, false)]);
    assert_eq!(
        app.on_key(key(Enter)),
        Action::ReadAnnouncement(ID.to_string())
    );
    assert!(app.announcements()[0].hidden);
    assert_eq!(press(&mut app, &[Enter]), Action::CloseAnnouncements);
    assert_eq!(app.announcement_line(), None);
}

#[test]
fn ctrl_c_closes_the_page_and_never_quits() {
    let mut app = opened(AnnouncementKind::Text, true);
    type_chars(&mut app, "half a thought");
    assert_eq!(app.on_key(ctrl('c')), Action::CloseAnnouncements);
    assert!(app.announcements_page.is_none());
    assert!(app.announcement_line().is_some(), "not answered yet");
}

// ===== /announcements =====

fn run_command(app: &mut App) -> Action {
    type_chars(app, "/announcements");
    app.on_key(key(Enter))
}

#[test]
fn the_command_opens_the_only_one_and_lists_several() {
    let mut app = app_with(vec![listed(ID, AnnouncementKind::YesNo, false)]);
    assert_eq!(run_command(&mut app), Action::None);
    assert_eq!(form(&app).listed.announcement.id, ID);
    assert!(app.input.is_empty(), "the command was consumed");
    assert_eq!(press(&mut app, &[Esc]), Action::CloseAnnouncements);

    let mut app = app_with(vec![
        listed("aaaaaaaaaaaaaaaa", AnnouncementKind::Text, true),
        listed(ID, AnnouncementKind::YesNo, false),
    ]);
    run_command(&mut app);
    let page = app.announcements_page.as_ref().unwrap();
    assert!(page.form.is_none() && page.listed);
    press(&mut app, &[Up, Enter]);
    assert_eq!(form(&app).listed.announcement.id, ID, "↑ wraps");
    assert_eq!(press(&mut app, &[Esc]), Action::None, "back to the list");
    press(&mut app, &[ch('1')]);
    assert_eq!(form(&app).kind(), AnnouncementKind::Text, "a digit opens");
    press(&mut app, &[Esc]);
    assert_eq!(press(&mut app, &[Esc]), Action::CloseAnnouncements);
}

#[test]
fn the_command_says_why_there_is_nothing() {
    let mut app = App::new();
    assert_eq!(
        run_command(&mut app),
        Action::Toast(ANNOUNCEMENTS_NONE.to_string())
    );
    let mut app = app_with(vec![listed(ID, AnnouncementKind::YesNo, false)]);
    app.settings_mut().announcements = false;
    assert_eq!(
        run_command(&mut app),
        Action::Toast(ANNOUNCEMENTS_OFF.to_string())
    );
}

#[test]
fn the_page_works_mid_turn_and_an_answer_can_be_changed() {
    let mut answered = listed(ID, AnnouncementKind::YesNo, false);
    answered.answered = true;
    let mut app = app_with(vec![answered]);
    app.begin_stream();
    run_command(&mut app);
    assert!(app.is_streaming());
    assert_eq!(sent(press(&mut app, &[ch('n'), Enter])).0, [1]);
}
