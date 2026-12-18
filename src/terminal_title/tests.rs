use super::*;

// ===== what the title says =====

#[test]
fn the_title_is_the_conversation_then_the_project() {
    assert_eq!(
        text(Some("Fix the wrap bug"), Some("~/src/alter-zero")).as_deref(),
        Some("Fix the wrap bug | alter-zero")
    );
}

#[test]
fn before_the_conversation_has_a_title_the_project_names_it() {
    assert_eq!(
        text(None, Some("~/src/alter-zero")).as_deref(),
        Some("alter-zero")
    );
    assert_eq!(text(Some("  \t"), Some("/srv/app")).as_deref(), Some("app"));
}

#[test]
fn nothing_to_name_is_no_title() {
    assert_eq!(text(None, None), None);
    assert_eq!(text(Some("\u{200b}"), None), None);
    assert_eq!(text(Some("Say hello"), None).as_deref(), Some("Say hello"));
}

#[test]
fn the_project_is_the_last_part_of_the_directory() {
    assert_eq!(project_name("~/src/alter-zero"), "alter-zero");
    assert_eq!(project_name("/srv/app/"), "app");
    assert_eq!(project_name("~"), "~");
    assert_eq!(project_name("/"), "/");
    assert_eq!(project_name(r"C:\Users\me\repo"), "repo");
}

// ===== a part cleaned and cut =====

#[test]
fn a_part_cannot_carry_an_escape_or_a_line_break() {
    // A title comes from the model: nothing in it may end the OSC early,
    // start another escape or reorder what the terminal shows.
    let dirty = "Fix\x07 the\x1b]0;pwned\x1b\\ wrap\n\tbug\u{202e}\u{200b}";
    assert_eq!(sanitize(dirty, 80), "Fix the]0;pwned\\ wrap bug");
    assert!(!sanitize(dirty, 80).chars().any(char::is_control));
}

#[test]
fn a_long_part_is_cut_on_an_ellipsis_against_its_word() {
    let long = "Investigate the flaky integration test in the payment service";
    let cut = sanitize(long, THREAD_MAX_CHARS);
    assert_eq!(cut.chars().count(), THREAD_MAX_CHARS);
    assert!(cut.ends_with('…'), "{cut}");
    assert!(!cut.ends_with(" …"), "{cut}");
    assert_eq!(sanitize("exactly", 7), "exactly", "a fit is never cut");
}

#[test]
fn a_long_project_name_is_cut_too() {
    let title = text(
        Some("Say hello"),
        Some("~/a-very-long-project-directory-name"),
    )
    .unwrap();
    assert_eq!(title, "Say hello | a-very-long-project-dir…");
}

#[test]
fn the_title_follows_the_rows_that_say_what_is_shown() {
    let mut app = App::new();
    assert_eq!(title(&app), None, "no working directory yet");
    app.set_session_info("gpt-5.5", "~/src/alter-zero");
    assert_eq!(title(&app).as_deref(), Some("alter-zero"));
    app.settings_mut().terminal_title = false;
    assert_eq!(title(&app), None, "the Terminal title row off");
}

// ===== the escapes =====

#[test]
fn the_title_is_an_osc_0_ended_by_bel() {
    assert_eq!(set_escape("a | b"), "\x1b]0;a | b\x07");
}

#[test]
fn the_first_title_saves_the_terminals_own() {
    let mut titles = Titles::default();
    assert_eq!(
        titles.update(Some("alter-zero".into())).as_deref(),
        Some("\x1b[22;0t\x1b]0;alter-zero\x07")
    );
    assert_eq!(
        titles
            .update(Some("Say hello | alter-zero".into()))
            .as_deref(),
        Some("\x1b]0;Say hello | alter-zero\x07"),
        "saved once"
    );
}

#[test]
fn an_unchanged_title_is_never_written_again() {
    let mut titles = Titles::default();
    assert_eq!(titles.update(None), None, "nothing wanted, nothing shown");
    assert!(titles.update(Some("x".into())).is_some());
    assert_eq!(titles.update(Some("x".into())), None);
}

#[test]
fn turning_the_title_off_puts_the_terminals_own_back() {
    let mut titles = Titles::default();
    titles.update(Some("x".into()));
    assert_eq!(
        titles.update(None).as_deref(),
        Some("\x1b]0;\x07\x1b[23;0t")
    );
    assert_eq!(
        titles.update(Some("y".into())).as_deref(),
        Some("\x1b[22;0t\x1b]0;y\x07"),
        "on again saves it again"
    );
}

#[test]
fn the_quit_restores_only_a_title_it_wrote() {
    let mut titles = Titles::default();
    assert_eq!(titles.restore(), None);
    titles.update(Some("x".into()));
    assert_eq!(titles.restore().as_deref(), Some("\x1b]0;\x07\x1b[23;0t"));
    assert_eq!(titles.restore(), None, "once");
}
