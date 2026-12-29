//! The `/resume` session picker (`docs/sessions/resume.md`).

use std::path::Path;

use super::*;

// --- session info (the footer under the box; see docs/screen/footer.md) ---

#[test]
fn session_info_is_unset_by_default() {
    // The unit-test default: no footer until the I/O boundary injects the
    // display strings (the set_clock pattern).
    assert!(App::new().session.is_none());
}

#[test]
fn set_session_info_stores_the_display_strings() {
    let mut app = App::new();
    app.set_session_info("dummy_model_name", "~/alter-zero");
    let session = app.session.as_ref().expect("session info stored");
    assert_eq!(session.model, "dummy_model_name");
    assert_eq!(session.cwd, "~/alter-zero");
    // The offline demo has no provider behind it.
    assert_eq!(session.provider, None);
}

#[test]
fn the_sessions_provider_is_one_clean_line_and_goes_with_its_model() {
    // Whose model it is, for the footer (docs/screen/footer.md). It is a key
    // of the user's file: a control character would be measured as a column
    // and painted as none, or read by the terminal as an escape.
    let provider = |app: &App| app.session.as_ref().and_then(|s| s.provider.clone());
    let mut app = App::new();
    app.set_model_provider(Some("nowhere".into()));
    assert!(app.session.is_none(), "no session, nothing to name");
    app.set_session_info("gpt-6.1-terra", "~/alter-zero");
    app.set_model_provider(Some("chatgpt_codex".into()));
    assert_eq!(provider(&app).as_deref(), Some("chatgpt_codex"));
    app.set_model_provider(Some(" team\tproxy\u{1b}[2J\n".into()));
    assert_eq!(provider(&app).as_deref(), Some("team proxy [2J"));
    app.set_model_provider(Some("\u{7}".into()));
    assert_eq!(provider(&app), None, "a blank name is no name");
    // Another model is not shown as the last one's provider's.
    app.set_model_provider(Some("chatgpt_codex".into()));
    app.set_session_info("kimi-k3", "~/alter-zero");
    assert_eq!(provider(&app), None);
}

#[test]
fn the_git_branch_is_unset_until_the_boundary_reads_one() {
    // The footer's `⎇ {branch}` (docs/screen/footer.md): the boundary reads
    // the checkout's HEAD and injects what it names; the pure core never
    // touches the filesystem, so a bare `App` names none.
    let mut app = App::new();
    assert_eq!(app.git_branch(), None);
    app.set_git_branch(Some("feat/two-row-footer".to_string()));
    assert_eq!(app.git_branch(), Some("feat/two-row-footer"));
    // A detached HEAD, or a directory outside any checkout, names none.
    app.set_git_branch(None);
    assert_eq!(app.git_branch(), None);
}

#[test]
fn resume_at_seats_arrow_browsing_at_the_entry() {
    let mut history = history_of(&["oldest", "middle", "newest"]);
    history.resume_at(1);
    // Browsing resumes as if "middle" had just been recalled: ↑ steps to
    // the entry older than it (codex's shared history cursor on accept).
    assert!(history.should_navigate("middle", "middle".len()));
    assert_eq!(history.up(), Some("oldest".to_string()));
}

#[test]
fn slash_resume_runs_to_open_the_picker_when_idle() {
    let mut app = App::new();
    type_chars(&mut app, "/resume");
    assert_eq!(app.on_key(key(KeyCode::Enter)), Action::OpenResumePicker);
    assert!(app.input.is_empty(), "running a command clears the draft");
}

#[test]
fn open_resume_picker_enters_the_view_and_disarms_a_primed_backtrack() {
    let mut app = App::new();
    app.backtrack.primed = true;
    app.open_resume_picker(vec![summary("a.jsonl", "hello")], "/repo".into());
    assert_eq!(app.view, View::ResumePicker);
    assert!(!app.backtrack.primed, "any view swap disarms the gesture");
    let picker = app.resume_picker.as_ref().expect("picker state is open");
    assert_eq!(picker.selected, 0);
    assert!(picker.query.is_empty());
    // The defaults: filter Cwd, sort Updated, focus on the Filter control.
    assert_eq!(picker.filter, ResumeFilter::Cwd);
    assert_eq!(picker.sort, ResumeSort::Updated);
    assert_eq!(picker.focus, ResumeControl::Filter);
}

#[test]
fn the_cwd_filter_hides_other_directories_until_toggled_to_all() {
    // The Filter control's default, Cwd, lists only sessions recorded in
    // the picker's own cwd; → on the focused Filter control switches to All
    // (and back), reseating the selection.
    let mut app = picker_app(&[("a", "here one"), ("b", "here two")]);
    {
        let picker = app.resume_picker.as_mut().unwrap();
        picker.sessions.push(crate::session::SessionSummary {
            path: PathBuf::from("c"),
            updated_secs: 10,
            created_secs: 10,
            cwd: "/elsewhere".into(),
            preview: "other repo".into(),
            ..crate::session::SessionSummary::default()
        });
    }
    let picker = app.resume_picker.as_ref().unwrap();
    assert_eq!(picker.matches().len(), 2, "Cwd default hides /elsewhere");
    app.on_key(key(KeyCode::Down)); // move off the top
    app.on_key(key(KeyCode::Right)); // toggle the focused Filter control
    let picker = app.resume_picker.as_ref().unwrap();
    assert_eq!(picker.filter, ResumeFilter::All);
    assert_eq!(picker.matches().len(), 3, "All shows every session");
    assert_eq!(picker.selected, 0, "a mode change reseats the selection");
    app.on_key(key(KeyCode::Left)); // toggle back
    assert_eq!(
        app.resume_picker.as_ref().unwrap().filter,
        ResumeFilter::Cwd
    );
}

/// A session at `path` recorded in `cwd`, in the repository `repo` (`None`:
/// a file from before sessions recorded one).
fn recorded(path: &str, cwd: &str, repo: Option<&str>) -> crate::session::SessionSummary {
    crate::session::SessionSummary {
        path: PathBuf::from(path),
        cwd: cwd.into(),
        preview: path.into(),
        repo: repo.map(Into::into),
        ..crate::session::SessionSummary::default()
    }
}

/// A picker opened in `/repo/app`, inside the checkout at `/repo` whose
/// repository is `/repo/.git`, over sessions from here, a subdirectory of
/// the checkout, another worktree of the repository, another repository, an
/// older file from inside the checkout and one from outside it.
fn checkout_app() -> App {
    let mut app = App::new();
    app.open_resume_picker(
        vec![
            recorded("here", "/repo/app", Some("/repo/.git")),
            recorded("sub", "/repo/app/src", Some("/repo/.git")),
            recorded("worktree", "/work/repo-fix", Some("/repo/.git")),
            recorded("other", "/elsewhere", Some("/elsewhere/.git")),
            recorded("old-inside", "/repo/docs", None),
            recorded("old-outside", "/repository", None),
        ],
        "/repo/app".into(),
    );
    app.resume_picker.as_mut().unwrap().repo = Some(ResumeRepo {
        repo: "/repo/.git".into(),
        root: "/repo".into(),
    });
    app
}

/// The paths the picker lists, in order.
fn listed(app: &App) -> Vec<String> {
    app.resume_picker
        .as_ref()
        .unwrap()
        .matches()
        .iter()
        .map(|session| session.path.display().to_string())
        .collect()
}

#[test]
fn the_repo_filter_lists_every_session_of_this_repository() {
    // Between Cwd and All: every session that recorded this repository —
    // from any directory of any of its worktrees — and, from before
    // sessions recorded one, those that ran inside this checkout.
    let mut app = checkout_app();
    assert_eq!(listed(&app), ["here"], "Cwd, the default");
    app.on_key(key(KeyCode::Right));
    assert_eq!(
        app.resume_picker.as_ref().unwrap().filter,
        ResumeFilter::Repo
    );
    assert_eq!(listed(&app), ["here", "sub", "worktree", "old-inside"]);
    app.on_key(key(KeyCode::Right));
    assert_eq!(listed(&app).len(), 6, "All");
    app.on_key(key(KeyCode::Right));
    assert_eq!(
        app.resume_picker.as_ref().unwrap().filter,
        ResumeFilter::Cwd,
        "→ wraps around"
    );
    app.on_key(key(KeyCode::Left));
    assert_eq!(
        app.resume_picker.as_ref().unwrap().filter,
        ResumeFilter::All,
        "← goes back the other way"
    );
}

#[test]
fn outside_a_checkout_the_filter_offers_no_repo() {
    // With no repository to compare, the Filter control is Cwd and All.
    let mut app = checkout_app();
    app.resume_picker.as_mut().unwrap().repo = None;
    app.on_key(key(KeyCode::Right));
    assert_eq!(
        app.resume_picker.as_ref().unwrap().filter,
        ResumeFilter::All
    );
    app.on_key(key(KeyCode::Left));
    app.on_key(key(KeyCode::Left));
    assert_eq!(
        app.resume_picker.as_ref().unwrap().filter,
        ResumeFilter::All
    );
}

/// A picker over two sessions, `a` and `b`, and one archived, `z`.
fn archive_app() -> App {
    let mut app = picker_app(&[("a", "one"), ("b", "two"), ("z", "put away")]);
    app.resume_picker.as_mut().unwrap().sessions[2].archived = true;
    app
}

/// The toolbar control the picker's Tab focus is on.
fn focus(app: &App) -> ResumeControl {
    app.resume_picker.as_ref().unwrap().focus
}

#[test]
fn the_status_control_switches_between_the_active_and_the_archived_sessions() {
    // Archived sessions stay out of the list until the Status control,
    // which Tab reaches between Filter and Sort, switches to them.
    let mut app = archive_app();
    assert_eq!(
        app.resume_picker.as_ref().unwrap().status,
        ResumeStatus::Active
    );
    assert_eq!(listed(&app), ["a", "b"]);
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Tab));
    assert_eq!(focus(&app), ResumeControl::Status);
    app.on_key(key(KeyCode::Right));
    let picker = app.resume_picker.as_ref().unwrap();
    assert_eq!(picker.status, ResumeStatus::Archived);
    assert_eq!(picker.selected, 0, "a switch reseats the selection");
    assert_eq!(listed(&app), ["z"]);
    app.on_key(key(KeyCode::Left));
    assert_eq!(listed(&app), ["a", "b"]);
    // Three controls: Tab goes round them, and BackTab the other way.
    app.on_key(key(KeyCode::Tab));
    assert_eq!(focus(&app), ResumeControl::Sort);
    app.on_key(key(KeyCode::Tab));
    assert_eq!(focus(&app), ResumeControl::Filter);
    app.on_key(key(KeyCode::BackTab));
    assert_eq!(focus(&app), ResumeControl::Sort);
}

/// An archived session at `path` as the boundary lists it, aged `secs`
/// (updated) and `secs + 7_000` (created) at the listing's clock.
fn archived_summary(path: &str, preview: &str, secs: u64) -> crate::session::SessionSummary {
    crate::session::SessionSummary {
        updated_secs: secs,
        created_secs: secs + 7_000,
        archived: true,
        ..summary(path, preview)
    }
}

#[test]
fn the_archive_is_listed_on_the_first_switch_to_archived() {
    // An open lists the active sessions only: the archived ones are asked
    // for when the Status control first turns to them, once a picker.
    let mut app = picker_app(&[("a", "one"), ("b", "two")]);
    app.on_key(key(KeyCode::Tab));
    assert_eq!(
        app.on_key(key(KeyCode::Right)),
        Action::ListArchivedSessions
    );
    assert_eq!(
        app.resume_picker.as_ref().unwrap().status,
        ResumeStatus::Archived
    );
    assert!(listed(&app).is_empty(), "nothing listed until the answer");
    assert_eq!(app.on_key(key(KeyCode::Left)), Action::None);
    assert_eq!(
        app.on_key(key(KeyCode::Right)),
        Action::None,
        "asked once a picker"
    );
}

#[test]
fn the_archive_joins_the_picker_aged_by_the_open_scans_clock() {
    // Listed later than the open's scan, the archived sessions' ages are
    // moved back to that scan's clock, which every row's age counts from
    // and the expanded row dates them by.
    let mut app = picker_app(&[("a", "one")]);
    app.resume_picker.as_mut().unwrap().now = 1_000_000;
    app.on_key(key(KeyCode::Tab));
    app.on_key(key(KeyCode::Right));
    app.set_archived_sessions(
        vec![
            archived_summary("archived/z", "put away", 400),
            archived_summary("archived/y", "just now", 30),
        ],
        1_000_100,
    );
    assert_eq!(listed(&app), ["archived/y", "archived/z"]);
    let picker = app.resume_picker.as_ref().unwrap();
    let z = picker
        .sessions
        .iter()
        .find(|session| session.path == Path::new("archived/z"))
        .unwrap();
    assert_eq!((z.updated_secs, z.created_secs), (300, 7_300));
    let y = picker
        .sessions
        .iter()
        .find(|session| session.path == Path::new("archived/y"))
        .unwrap();
    assert_eq!(y.updated_secs, 0, "touched since the open: now");
    app.on_key(key(KeyCode::Left));
    assert_eq!(listed(&app), ["a"], "the active list as it was");
}

#[test]
fn a_session_archived_before_the_archive_is_listed_lists_once() {
    // Put away from this picker before its archive was listed, a session
    // is in the listing too: it shows once, as the picker already has it.
    let mut app = picker_app(&[("a", "one"), ("b", "two")]);
    app.session_moved(Path::new("a"), PathBuf::from("archived/a"), true);
    app.on_key(key(KeyCode::Tab));
    assert_eq!(
        app.on_key(key(KeyCode::Right)),
        Action::ListArchivedSessions
    );
    app.set_archived_sessions(
        vec![
            archived_summary("archived/a", "one", 300),
            archived_summary("archived/old", "older", 9_000),
        ],
        0,
    );
    assert_eq!(listed(&app), ["archived/a", "archived/old"]);
}

#[test]
fn an_expanded_row_reads_the_first_archived_session_once_it_is_listed() {
    // Expanded, the highlighted row needs its latest messages: under an
    // Archived list just arrived, that is the first archived session.
    let mut app = picker_app(&[("a", "one")]);
    app.on_key(ctrl('e'));
    app.set_resume_excerpt(Path::new("a"), excerpt("done"));
    app.on_key(key(KeyCode::Tab));
    assert_eq!(
        app.on_key(key(KeyCode::Right)),
        Action::ListArchivedSessions
    );
    assert_eq!(
        app.set_archived_sessions(vec![archived_summary("archived/z", "put away", 300)], 0),
        Some(PathBuf::from("archived/z"))
    );
    // With no picker open, an answer changes nothing.
    app.close_resume_picker();
    assert_eq!(
        app.set_archived_sessions(vec![archived_summary("archived/z", "put away", 300)], 0),
        None
    );
}

#[test]
fn ctrl_a_archives_the_highlighted_session_and_restores_an_archived_one() {
    // The boundary moves the file; the picker says which. Under Archived,
    // Ctrl+A puts the session back, and Enter puts it back and resumes it.
    let mut app = archive_app();
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(ctrl('a')),
        Action::ArchiveSession(PathBuf::from("b"))
    );
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::ResumeSession(PathBuf::from("b"))
    );
    app.resume_picker.as_mut().unwrap().status = ResumeStatus::Archived;
    app.resume_picker.as_mut().unwrap().selected = 0;
    assert_eq!(
        app.on_key(ctrl('a')),
        Action::UnarchiveSession {
            path: PathBuf::from("z"),
            resume: false,
        }
    );
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::UnarchiveSession {
            path: PathBuf::from("z"),
            resume: true,
        }
    );
    assert_eq!(app.view, View::ResumePicker, "the picker stays up");
    // An empty list has nothing to archive.
    let mut app = picker_app(&[]);
    assert_eq!(app.on_key(ctrl('a')), Action::None);
    assert!(app.resume_picker.as_ref().unwrap().query.is_empty());
}

#[test]
fn a_moved_session_leaves_its_list_and_the_highlight_keeps_its_row() {
    // Archived, a session moves to the other list under its new path. The
    // highlight stays on its row, where the next session now is, or on the
    // new last row.
    let mut app = archive_app();
    app.session_moved(Path::new("a"), PathBuf::from("archived/a"), true);
    assert_eq!(listed(&app), ["b"]);
    assert_eq!(app.resume_picker.as_ref().unwrap().selected, 0);
    app.resume_picker.as_mut().unwrap().status = ResumeStatus::Archived;
    assert_eq!(listed(&app), ["archived/a", "z"]);
    app.on_key(key(KeyCode::Down));
    app.session_moved(Path::new("z"), PathBuf::from("2026/z"), false);
    assert_eq!(listed(&app), ["archived/a"]);
    assert_eq!(app.resume_picker.as_ref().unwrap().selected, 0);
    // A path the picker doesn't list changes nothing.
    app.session_moved(Path::new("gone"), PathBuf::from("x"), false);
    assert_eq!(listed(&app), ["archived/a"]);
}

#[test]
fn a_moved_session_keeps_what_was_read_of_it_and_the_next_one_is_read() {
    // The latest messages read for the expanded row follow the session to
    // its new path, and the session highlighted after the move is read in
    // turn. A read still out for the moved file is let go: its answer, for
    // a path that is gone, is dropped.
    let mut app = archive_app();
    app.on_key(ctrl('e'));
    app.set_resume_excerpt(Path::new("a"), excerpt("done"));
    assert_eq!(
        app.session_moved(Path::new("a"), PathBuf::from("archived/a"), true),
        Some(PathBuf::from("b"))
    );
    let picker = app.resume_picker.as_ref().unwrap();
    assert_eq!(
        picker.excerpts.get(Path::new("archived/a")),
        Some(&excerpt("done"))
    );
    assert!(!picker.excerpts.contains_key(Path::new("a")));
    assert_eq!(
        app.session_moved(Path::new("b"), PathBuf::from("archived/b"), true),
        None,
        "nothing is left to read"
    );
    assert_eq!(app.resume_picker.as_ref().unwrap().reading, None);
    assert_eq!(
        app.set_resume_excerpt(Path::new("b"), excerpt("late")),
        None
    );
    assert!(app.resume_picker.as_ref().unwrap().excerpts.len() == 1);
}

/// The notice in the picker's search line, if any.
fn notice(app: &App) -> Option<&ResumeNotice> {
    app.resume_picker.as_ref().unwrap().notice.as_ref()
}

#[test]
fn a_refused_move_shows_until_the_next_key() {
    // The boundary's reason for not moving a session takes the search
    // line's place until the next key, which then does what it always does.
    let mut app = archive_app();
    app.set_resume_picker_error("This conversation is open in another app");
    assert_eq!(
        notice(&app),
        Some(&ResumeNotice {
            text: "This conversation is open in another app".into(),
            failed: true,
        })
    );
    app.on_key(key(KeyCode::Char('t')));
    assert_eq!(notice(&app), None);
    assert_eq!(app.resume_picker.as_ref().unwrap().query, "t");
    app.close_resume_picker();
    app.set_resume_picker_error("too late");
    assert!(app.resume_picker.is_none());
}

#[test]
fn a_move_says_what_it_did_until_the_next_key() {
    // A moved session leaves the list it was in, so the search line says
    // where it went, by its title, until the next key.
    let mut app = archive_app();
    app.session_moved(Path::new("a"), PathBuf::from("archived/a"), true);
    assert_eq!(
        notice(&app),
        Some(&ResumeNotice {
            text: "Archived “one”".into(),
            failed: false,
        })
    );
    app.on_key(key(KeyCode::Down));
    assert_eq!(notice(&app), None);
    app.session_moved(Path::new("z"), PathBuf::from("2026/z"), false);
    assert_eq!(
        notice(&app).map(|notice| notice.text.as_str()),
        Some("Restored “put away”")
    );
    // A path the picker doesn't list says nothing.
    app.on_key(key(KeyCode::Down));
    app.session_moved(Path::new("gone"), PathBuf::from("x"), false);
    assert_eq!(notice(&app), None);
}

#[test]
fn a_move_names_a_titled_session_by_its_title() {
    // The notice calls the session what its row does
    // (docs/screen/thread-title.md).
    let mut app = archive_app();
    app.resume_picker.as_mut().unwrap().sessions[0].title = Some("Say hello".into());
    app.session_moved(Path::new("a"), PathBuf::from("archived/a"), true);
    assert_eq!(
        notice(&app).map(|notice| notice.text.as_str()),
        Some("Archived “Say hello”")
    );
}

/// The open transcript preview of the picker.
fn preview(app: &App) -> &ResumePreview {
    app.resume_picker
        .as_ref()
        .and_then(|picker| picker.preview.as_ref())
        .expect("a transcript preview is open")
}

#[test]
fn ctrl_t_opens_the_highlighted_sessions_transcript_and_asks_for_it() {
    // The preview shows at once, reading; the transcript needs the file, so
    // the boundary is asked for it. The picker stays up under it.
    let mut app = picker_app(&[("a", "one"), ("b", "two")]);
    app.on_key(key(KeyCode::Down));
    assert_eq!(
        app.on_key(ctrl('t')),
        Action::LoadResumeTranscript(PathBuf::from("b"))
    );
    assert_eq!(app.view, View::ResumePicker);
    let open = preview(&app);
    assert_eq!(open.path, PathBuf::from("b"));
    assert_eq!(open.state, ResumePreviewState::Loading);
    assert!(open.follow, "it opens on where the conversation left off");
    // An empty list has nothing to show.
    let mut app = picker_app(&[]);
    assert_eq!(app.on_key(ctrl('t')), Action::None);
    assert!(app.resume_picker.as_ref().unwrap().preview.is_none());
}

#[test]
fn the_preview_takes_only_the_transcript_it_asked_for() {
    // The boundary's answer is kept when it is for the session previewed;
    // an answer for anything else — a stray path, a preview closed since, a
    // picker closed since — is dropped, and says so.
    let mut app = picker_app(&[("a", "one"), ("b", "two")]);
    app.on_key(ctrl('t'));
    assert!(!app.set_resume_preview(Path::new("b"), ResumePreviewState::Ready));
    assert_eq!(preview(&app).state, ResumePreviewState::Loading);
    assert!(app.set_resume_preview(Path::new("a"), ResumePreviewState::Unreadable));
    assert_eq!(preview(&app).state, ResumePreviewState::Unreadable);
    app.on_key(key(KeyCode::Esc));
    assert!(!app.set_resume_preview(Path::new("a"), ResumePreviewState::Ready));
    app.close_resume_picker();
    assert!(!app.set_resume_preview(Path::new("a"), ResumePreviewState::Ready));
}

#[test]
fn the_preview_scrolls_like_the_transcript_pager() {
    // ↑/↓, PageUp/PageDown, Home/End scroll it, from the end it opens on;
    // ←/→ step between its entries, which only the draw knows, so they wait
    // for it. Nothing scrolls before the transcript is there.
    let mut app = picker_app(&[("a", "one")]);
    app.on_key(ctrl('t'));
    app.on_key(key(KeyCode::Up));
    app.on_key(key(KeyCode::Left));
    assert!(preview(&app).follow, "nothing to scroll while it is read");
    assert!(preview(&app).moves.is_empty());
    app.set_resume_preview(Path::new("a"), ResumePreviewState::Ready);
    app.settle_resume_preview_scroll(20);
    assert_eq!(preview(&app).scroll, 20);
    app.on_key(key(KeyCode::Up));
    assert_eq!((preview(&app).scroll, preview(&app).follow), (19, false));
    app.on_key(key(KeyCode::PageUp));
    assert_eq!(preview(&app).scroll, 9);
    app.on_key(key(KeyCode::Home));
    assert_eq!(preview(&app).scroll, 0);
    app.on_key(key(KeyCode::Right));
    assert_eq!(preview(&app).scroll, 0, "a step waits for the draw");
    app.resolve_resume_preview_moves(&[0, 5, 12], 20);
    app.settle_resume_preview_scroll(20);
    assert_eq!(preview(&app).scroll, 5);
    app.on_key(key(KeyCode::Right));
    app.on_key(key(KeyCode::Left));
    app.resolve_resume_preview_moves(&[0, 5, 12], 20);
    assert_eq!(preview(&app).scroll, 5, "each press lands in turn");
    app.on_key(key(KeyCode::End));
    app.settle_resume_preview_scroll(20);
    assert_eq!((preview(&app).scroll, preview(&app).follow), (20, true));
    app.on_key(key(KeyCode::PageDown));
    app.settle_resume_preview_scroll(20);
    assert_eq!(preview(&app).scroll, 20);
}

#[test]
fn esc_q_and_ctrl_t_go_back_to_the_list_as_it_was() {
    // Back on the list, the search and the highlight are as they were.
    for back in [key(KeyCode::Esc), key(KeyCode::Char('q')), ctrl('t')] {
        let mut app = picker_app(&[("a", "one"), ("b", "two")]);
        app.on_key(key(KeyCode::Char('o')));
        app.on_key(ctrl('t'));
        assert_eq!(app.on_key(back), Action::None);
        let picker = app.resume_picker.as_ref().unwrap();
        assert!(picker.preview.is_none(), "{back:?}");
        assert_eq!(picker.query, "o");
        assert_eq!(app.view, View::ResumePicker);
    }
    // Ctrl+C leaves the picker from the preview too.
    let mut app = picker_app(&[("a", "one")]);
    app.on_key(ctrl('t'));
    assert_eq!(app.on_key(ctrl('c')), Action::CloseResumePicker);
    assert_eq!(app.view, View::Conversation);
}

#[test]
fn enter_in_the_preview_resumes_the_session_it_shows() {
    // An archived one is put back first, as Enter on its row does.
    let mut app = archive_app();
    app.on_key(key(KeyCode::Down));
    app.on_key(ctrl('t'));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::ResumeSession(PathBuf::from("b"))
    );
    let mut app = archive_app();
    app.resume_picker.as_mut().unwrap().status = ResumeStatus::Archived;
    app.on_key(ctrl('t'));
    assert_eq!(
        app.on_key(key(KeyCode::Enter)),
        Action::UnarchiveSession {
            path: PathBuf::from("z"),
            resume: true,
        }
    );
}

#[test]
fn the_lists_keys_rest_while_the_preview_is_up() {
    // Typing and pasting search nothing, and the row keys — density,
    // expansion, archiving — wait for the list.
    let mut app = picker_app(&[("a", "one")]);
    app.on_key(ctrl('t'));
    for pressed in [key(KeyCode::Char('x')), ctrl('o'), ctrl('e'), ctrl('a')] {
        assert_eq!(app.on_key(pressed), Action::None, "{pressed:?}");
    }
    app.paste_into_resume_search("pasted");
    let picker = app.resume_picker.as_ref().unwrap();
    assert!(picker.query.is_empty());
    assert_eq!(picker.density, ResumeDensity::default());
    assert!(!picker.expanded);
    assert!(picker.preview.is_some());
}

#[test]
fn the_search_also_matches_a_sessions_id_branch_and_directory() {
    // A session is found by more than its first message: its id (the one
    // `--resume {id}` takes), the branch it began on, and where it ran —
    // case-insensitively, like the preview.
    let mut app = picker_app(&[("a", "fix the wrap"), ("b", "add a command")]);
    {
        let picker = app.resume_picker.as_mut().unwrap();
        picker.filter = ResumeFilter::All;
        picker.sessions[0].id = "0f4c2a9e-7b1d".into();
        picker.sessions[1].branch = Some("feat/rename".into());
        picker.sessions.push(crate::session::SessionSummary {
            path: PathBuf::from("c"),
            cwd: "/srv/website".into(),
            preview: "deploy it".into(),
            ..crate::session::SessionSummary::default()
        });
    }
    let found = |app: &mut App, query: &str| -> Vec<PathBuf> {
        let picker = app.resume_picker.as_mut().unwrap();
        picker.query = query.into();
        picker
            .matches()
            .iter()
            .map(|session| session.path.clone())
            .collect()
    };
    assert_eq!(found(&mut app, "0F4C2A"), [PathBuf::from("a")], "the id");
    assert_eq!(
        found(&mut app, "rename"),
        [PathBuf::from("b")],
        "the branch"
    );
    assert_eq!(found(&mut app, "website"), [PathBuf::from("c")], "the cwd");
    assert_eq!(found(&mut app, "wrap"), [PathBuf::from("a")], "the preview");
}

#[test]
fn the_search_matches_a_sessions_title_and_what_was_asked() {
    // A titled row shows its title, so the search finds it by that — and
    // still by the first message the title replaced on the row, which is
    // what the user may remember (docs/screen/thread-title.md).
    let mut app = picker_app(&[("a", "who is the current world chess champ"), ("b", "hi")]);
    app.resume_picker.as_mut().unwrap().sessions[1].title = Some("Say hello".into());
    assert_eq!(found(&mut app, "HELLO"), ["b"], "the title");
    assert_eq!(found(&mut app, "hi"), ["b"], "what was asked");
    assert_eq!(found(&mut app, "chess"), ["a"], "an untitled row's message");
}

/// The rows the picker lists for `query`.
fn found(app: &mut App, query: &str) -> Vec<String> {
    app.resume_picker.as_mut().unwrap().query = query.into();
    listed(app)
}

#[test]
fn the_search_skips_the_part_of_a_directory_every_row_shares() {
    // Under Cwd every row ran in the picker's own directory, so its path
    // tells none apart: typing part of it finds no row by its directory.
    // Where the rows span several, what sets a directory apart is found,
    // and the start they all share is not.
    let mut app = picker_app(&[("a", "one"), ("b", "two")]);
    assert!(found(&mut app, "repo").is_empty(), "every row's directory");
    {
        let picker = app.resume_picker.as_mut().unwrap();
        picker.filter = ResumeFilter::All;
        picker.sessions[0].cwd = "/home/u/site".into();
        picker.sessions[1].cwd = "/home/u/api/sub".into();
    }
    assert!(found(&mut app, "home").is_empty(), "the shared start");
    assert_eq!(found(&mut app, "sub"), ["b"]);
    assert_eq!(found(&mut app, "SITE"), ["a"]);
    // As the platform joins a path's parts.
    let nested = format!("api{}sub", std::path::MAIN_SEPARATOR);
    assert_eq!(found(&mut app, &nested), ["b"]);
}

#[test]
fn the_search_finds_a_session_by_the_start_of_its_id() {
    // Ids begin with the clock in hex, so a run of hex digits inside one
    // is chance, and so are the first few, which most ids share: an id is
    // found by its start, four characters or more.
    let mut app = picker_app(&[("a", "one"), ("b", "two")]);
    {
        let picker = app.resume_picker.as_mut().unwrap();
        picker.sessions[0].id = "18a2b3c4d5e6f708-1f2b".into();
        picker.sessions[1].id = "18a2b3c4ffffffff-2a".into();
    }
    assert_eq!(found(&mut app, "18a2"), ["a", "b"]);
    assert_eq!(found(&mut app, "18A2B3C4D"), ["a"]);
    assert!(found(&mut app, "fff").is_empty(), "inside an id");
    assert!(found(&mut app, "18a").is_empty(), "too short to tell");
}

#[test]
fn esc_clears_the_search_and_keeps_the_highlighted_session() {
    // Esc on a query hands back the whole list without losing the place:
    // the session highlighted under the query stays highlighted.
    let mut app = picker_app(&[("a", "alpha"), ("b", "beta one"), ("c", "beta two")]);
    type_chars(&mut app, "beta");
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Esc));
    let picker = app.resume_picker.as_ref().unwrap();
    assert!(picker.query.is_empty());
    assert_eq!(
        picker.matches()[picker.selected].path,
        PathBuf::from("c"),
        "{picker:?}"
    );
}

#[test]
fn ctrl_p_and_ctrl_n_move_the_highlight_like_the_arrows() {
    // The composer's own Ctrl+P/Ctrl+N: they move, and never type into the
    // search.
    let mut app = picker_app(&[("a", "one"), ("b", "two"), ("c", "three")]);
    app.on_key(ctrl('n'));
    app.on_key(ctrl('n'));
    assert_eq!(app.resume_picker.as_ref().unwrap().selected, 2);
    app.on_key(ctrl('p'));
    let picker = app.resume_picker.as_ref().unwrap();
    assert_eq!(picker.selected, 1);
    assert!(picker.query.is_empty());
}

#[test]
fn ctrl_o_switches_the_picker_between_one_line_and_two_line_rows() {
    // The picker opens dense, a line a session with its age first, as the
    // list always was; Ctrl+O makes it comfortable and back, each switch
    // handed to the boundary to remember, and the picker stays up.
    let mut app = picker_app(&[("a", "hello")]);
    assert_eq!(
        app.resume_picker.as_ref().unwrap().density,
        ResumeDensity::Dense
    );
    assert_eq!(
        app.on_key(ctrl('o')),
        Action::SaveResumeDensity(ResumeDensity::Comfortable)
    );
    assert_eq!(app.view, View::ResumePicker);
    assert_eq!(
        app.resume_picker.as_ref().unwrap().density,
        ResumeDensity::Comfortable
    );
    assert_eq!(
        app.on_key(ctrl('o')),
        Action::SaveResumeDensity(ResumeDensity::Dense)
    );
}

#[test]
fn the_density_is_remembered_by_name() {
    use crate::app::{Look, LookFile};
    assert_eq!(ResumeDensity::Dense.name(), "dense");
    assert_eq!(ResumeDensity::Comfortable.name(), "comfortable");
    assert_eq!(
        ResumeDensity::from_name("Dense"),
        Some(ResumeDensity::Dense)
    );
    assert_eq!(ResumeDensity::from_name("tiny"), None);
    let file = LookFile::<ResumeDensity>::parse(r#"{"density":"dense"}"#);
    assert_eq!(file.last, Some(ResumeDensity::Dense));
    assert_eq!(<ResumeDensity as Look>::KEY, "density");
}

/// A read excerpt of one assistant line.
fn excerpt(text: &str) -> ResumeExcerpt {
    ResumeExcerpt::Read(vec![crate::session::ExcerptLine {
        role: Role::Assistant,
        text: text.into(),
        first: true,
    }])
}

#[test]
fn ctrl_e_expands_the_highlighted_session_and_asks_for_its_latest_messages() {
    // Expanding shows the session's details at once; its latest messages
    // need the file, so the boundary is asked to read them. Ctrl+E again
    // folds the row back and asks for nothing.
    let mut app = picker_app(&[("a", "one"), ("b", "two")]);
    assert_eq!(
        app.on_key(ctrl('e')),
        Action::LoadResumeExcerpt(PathBuf::from("a"))
    );
    let picker = app.resume_picker.as_ref().unwrap();
    assert!(picker.expanded);
    assert_eq!(picker.reading, Some(PathBuf::from("a")));
    assert_eq!(app.on_key(ctrl('e')), Action::None);
    assert!(!app.resume_picker.as_ref().unwrap().expanded);
    assert_eq!(app.view, View::ResumePicker, "the picker stays up");
}

#[test]
fn the_expanded_row_reads_one_session_at_a_time_and_keeps_what_it_read() {
    // Holding ↓ over an expanded list starts no pile of reads: while one is
    // out, moving asks for nothing; its answer is kept, and the session
    // highlighted by then is asked for next. A session read once shows at
    // once when the highlight comes back to it.
    let mut app = picker_app(&[("a", "one"), ("b", "two"), ("c", "three")]);
    app.on_key(ctrl('e'));
    assert_eq!(app.on_key(key(KeyCode::Down)), Action::None);
    assert_eq!(
        app.set_resume_excerpt(Path::new("a"), excerpt("done")),
        Some(PathBuf::from("b"))
    );
    assert_eq!(
        app.set_resume_excerpt(Path::new("b"), ResumeExcerpt::Unreadable),
        None
    );
    assert_eq!(app.on_key(key(KeyCode::Up)), Action::None);
    let picker = app.resume_picker.as_ref().unwrap();
    assert_eq!(picker.reading, None);
    assert_eq!(picker.excerpts.get(Path::new("a")), Some(&excerpt("done")));
    assert_eq!(
        picker.excerpts.get(Path::new("b")),
        Some(&ResumeExcerpt::Unreadable)
    );
    assert_eq!(
        app.on_key(key(KeyCode::Down)),
        Action::None,
        "b was read already"
    );
    assert_eq!(
        app.on_key(key(KeyCode::Down)),
        Action::LoadResumeExcerpt(PathBuf::from("c"))
    );
}

#[test]
fn an_answer_for_a_session_not_being_read_is_dropped() {
    // Only the read in flight is answered: anything else — a stray path, or
    // a picker that has closed since — is never applied.
    let mut app = picker_app(&[("a", "one")]);
    app.on_key(ctrl('e'));
    assert_eq!(
        app.set_resume_excerpt(Path::new("elsewhere"), excerpt("stray")),
        None
    );
    let picker = app.resume_picker.as_ref().unwrap();
    assert!(picker.excerpts.is_empty());
    assert_eq!(picker.reading, Some(PathBuf::from("a")));
    app.close_resume_picker();
    assert_eq!(
        app.set_resume_excerpt(Path::new("a"), excerpt("late")),
        None
    );
}

#[test]
fn page_keys_move_the_picker_by_the_sessions_its_list_shows() {
    // The boundary says at each draw how many sessions the list holds, and
    // PageUp/PageDown move that many, so a page skips none unseen; until it
    // has drawn, they move the tool view's ten.
    let paths: Vec<String> = (0..30).map(|n| format!("s{n}")).collect();
    let sessions: Vec<(&str, &str)> = paths.iter().map(|p| (p.as_str(), p.as_str())).collect();
    let mut app = picker_app(&sessions);
    let selected = |app: &App| app.resume_picker.as_ref().unwrap().selected;
    app.on_key(key(KeyCode::PageDown));
    assert_eq!(selected(&app), 10);
    app.set_resume_page(4);
    app.on_key(key(KeyCode::PageDown));
    assert_eq!(selected(&app), 14);
    app.on_key(key(KeyCode::PageUp));
    app.on_key(key(KeyCode::PageUp));
    assert_eq!(selected(&app), 6);
    app.set_resume_page(0);
    app.on_key(key(KeyCode::PageUp));
    assert_eq!(selected(&app), 5, "a page is at least one session");
}

#[test]
fn a_search_that_changes_the_highlight_asks_for_the_new_one() {
    // Typing (or pasting) into the search reseats the highlight; expanded,
    // the session it lands on is read like any other.
    let mut app = picker_app(&[("a", "alpha"), ("b", "beta")]);
    app.on_key(ctrl('e'));
    app.set_resume_excerpt(Path::new("a"), excerpt("done"));
    assert_eq!(
        app.on_key(key(KeyCode::Char('b'))),
        Action::LoadResumeExcerpt(PathBuf::from("b"))
    );
    let mut app = picker_app(&[("a", "alpha"), ("b", "beta")]);
    app.on_key(ctrl('e'));
    app.set_resume_excerpt(Path::new("a"), excerpt("done"));
    app.paste_into_resume_search("beta");
    assert_eq!(app.resume_excerpt_request(), Some(PathBuf::from("b")));
    assert_eq!(app.resume_excerpt_request(), None, "already being read");
}

#[test]
fn interrupt_undo_stops_at_a_resumed_sessions_trailing_user_message() {
    // A rollout can end with a user message (quit mid-turn before any
    // reply); resuming installs it as the history tail. A NEW submission
    // undone by an early Esc must pull back only its own message — not
    // merge the resumed conversation's tail into the composer and drop it
    // from history.
    let mut app = App::new();
    app.record_user_message("old");
    let items = std::mem::take(&mut app.history);
    app.load_session(items);
    app.record_user_message("new");
    app.begin_stream();
    assert_eq!(app.interrupt_turn(0), Some(InterruptedTurn::Undone));
    assert_eq!(app.input.text(), "new");
    assert_eq!(roles(&app), vec![Role::User], "the resumed tail survives");
    assert_eq!(message_at(&app, 0).text, "old");
}

// --- a resumed receipt's finish time (docs/screen/status-indicator.md) ---

fn finished_summary(finished_at: Option<i64>, timestamp: &str) -> HistoryItem {
    HistoryItem::Summary(TurnSummary {
        verb: "Hatched",
        secs: 3,
        timestamp: timestamp.to_string(),
        shells: 0,
        mcp_tasks: 0,
        tokens: 0,
        estimated: 0,
        cached: 0,
        cache_write: 0,
        finished_at,
    })
}

#[test]
fn a_resumed_receipt_names_the_day_it_finished_on() {
    // 2026-12-18 23:14:05 UTC, resumed a day and a minute later.
    const FINISHED_AT: i64 = 1_797_635_645;
    let mut app = App::new();
    app.set_unix_clock(|| FINISHED_AT + 86_460);
    app.set_local_offset(|_| 0);
    app.load_session(vec![
        finished_summary(Some(FINISHED_AT), "11:14 PM"),
        finished_summary(Some(FINISHED_AT + 86_400), "11:14 PM"),
        finished_summary(None, "03:20 AM"),
    ]);
    let stamps: Vec<&str> = app
        .history
        .iter()
        .map(|item| match item {
            HistoryItem::Summary(summary) => summary.timestamp.as_str(),
            other => panic!("only summaries were loaded: {other:?}"),
        })
        .collect();
    assert_eq!(
        stamps,
        ["Dec 18 at 11:14 PM", "11:14 PM", "03:20 AM"],
        "yesterday's finish names its day, today's reads the clock alone, \
         and a receipt recorded before the finish time keeps its stamp"
    );
}

#[test]
fn the_finish_clock_reads_a_previewed_conversation_as_a_resumed_one() {
    // The /resume picker's Ctrl+T preview renders a rollout on a worker,
    // never installed: the clock it takes along reads the receipts the way
    // load_session would.
    const FINISHED_AT: i64 = 1_797_635_645;
    let mut app = App::new();
    assert!(
        app.finish_clock().is_none(),
        "no Unix clock, nothing to read"
    );
    app.set_unix_clock(|| FINISHED_AT + 86_460);
    app.set_local_offset(|_| 0);
    let clock = app.finish_clock().expect("the Unix clock was injected");
    let mut items = vec![
        finished_summary(Some(FINISHED_AT), "11:14 PM"),
        finished_summary(None, "03:20 AM"),
    ];
    clock.read(&mut items);
    assert_eq!(
        items,
        vec![
            finished_summary(Some(FINISHED_AT), "Dec 18 at 11:14 PM"),
            finished_summary(None, "03:20 AM"),
        ]
    );
}
