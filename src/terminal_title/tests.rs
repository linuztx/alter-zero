//! The terminal title's text and wire format (docs/screen/terminal-title.md).

use super::*;

#[test]
fn the_first_title_saves_the_shell_and_each_change_writes_once() {
    let mut titles = Titles::default();
    let mode = Mode::default();
    let cwd = Some("~/src/project/");
    assert_eq!(titles.update(mode, None, None), None);
    assert_eq!(
        titles.update(mode, None, cwd).as_deref(),
        Some("\x1b[22;0t\x1b]0;project\x07")
    );
    let thread = Some("Fix café receipts");
    assert_eq!(
        titles.update(mode, thread, cwd).as_deref(),
        Some("\x1b]0;Fix café receipts | project\x07")
    );
    assert_eq!(titles.update(mode, thread, cwd), None);
    assert_eq!(titles.update(mode, thread, Some(r"C:\other\project")), None);
    assert_eq!(
        titles.update(mode, thread, Some("src/fork")).as_deref(),
        Some("\x1b]0;Fix café receipts | fork\x07")
    );
    assert_eq!(
        titles.update(mode, None, cwd).as_deref(),
        Some("\x1b]0;project\x07")
    );
    assert_eq!(titles.restore().as_deref(), Some("\x1b]0;\x07\x1b[23;0t"));
    assert_eq!(titles.restore(), None);
}

#[test]
fn thread_only_and_off_release_the_title_when_nothing_is_left() {
    let mut titles = Titles::default();
    let cwd = Some("private/project");
    let name = Some("Renamed");
    for mode in [Mode::Thread, Mode::Off] {
        assert_eq!(titles.update(mode, None, cwd), None);
        assert_eq!(titles.update(Mode::Off, name, cwd), None);
        assert_eq!(
            titles.update(Mode::Thread, name, cwd).as_deref(),
            Some("\x1b[22;0t\x1b]0;Renamed\x07")
        );
        assert_eq!(
            titles.update(mode, None, cwd).as_deref(),
            Some("\x1b]0;\x07\x1b[23;0t")
        );
        assert_eq!(titles.restore(), None);
    }
}

#[test]
fn neither_part_can_terminate_the_escape_or_reorder_the_text() {
    let mut titles = Titles::default();
    assert_eq!(
        titles
            .update(
                Mode::default(),
                Some("Test\x07\x1b]52;c;bad\u{9c}\n\u{202e}done"),
                Some("/tmp/\u{061c}p\u{2066}r\u{200b}o\x1b\x07  j")
            )
            .as_deref(),
        Some("\x1b[22;0t\x1b]0;Test ]52;c;bad done | pro j\x07")
    );
    assert_eq!(
        titles.update(Mode::default(), Some("Test ]52;c;bad done"), Some("pro j")),
        None
    );
}

#[test]
fn the_terminal_clips_only_after_48_characters_and_counts_the_ellipsis() {
    let mut titles = Titles::default();
    let exact = "界".repeat(48);
    assert_eq!(
        titles.update(Mode::Thread, Some(&exact), None),
        Some(format!("\x1b[22;0t\x1b]0;{exact}\x07"))
    );
    let longer = format!("{exact}a");
    assert_eq!(
        titles.update(Mode::Thread, Some(&longer), None),
        Some(format!("\x1b]0;{}…\x07", "界".repeat(47)))
    );
    // A change beyond the visible prefix leaves the terminal alone.
    assert_eq!(
        titles.update(Mode::Thread, Some(&format!("{exact}b")), None),
        None
    );
}

#[test]
fn a_project_cannot_hide_a_thread_or_expose_its_parent_path() {
    let mut titles = Titles::default();
    let long = "界".repeat(80);
    let thread = format!("{}…", "界".repeat(47));
    let mode = Mode::default();
    assert_eq!(
        titles.update(mode, Some(&long), Some("/private/user@host")),
        Some(format!("\x1b[22;0t\x1b]0;{thread}\x07"))
    );
    assert_eq!(titles.update(mode, Some(&long), Some("/")), None);
    assert_eq!(
        titles.update(mode, Some(&long), Some(&format!("/secret/{long}"))),
        Some(format!("\x1b]0;{thread} | {}…\x07", "界".repeat(23)))
    );
}

#[test]
fn environment_modes_accept_flags_and_leave_unknown_values_unset() {
    for (value, mode) in [
        ("1", Mode::ThreadAndProject),
        (" YeS ", Mode::ThreadAndProject),
        ("thread", Mode::Thread),
        ("0", Mode::Off),
        (" OFF ", Mode::Off),
    ] {
        assert_eq!(Mode::from_env(value), Some(mode));
    }
    assert_eq!(Mode::from_env("unknown"), None);
}
