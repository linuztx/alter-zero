//! What an interactive-session call tells the model
//! (`docs/tools/interactive-shell.md`): one **frame line** saying what state the
//! session is in, over the output since the model's previous look — or, for a
//! full-screen program, its screen.
//!
//! ```text
//! Running (session b7x2k9m1q, waiting for input)
//! >>> import math; print(math.pi)
//! 3.141592653589793
//! >>>
//! ```
//!
//! At a password prompt — the terminal reading a line with echo off — the
//! frame says so instead (`waiting for a password — only bashsend can type
//! it`), telling the model what is asked and that only it can answer: the
//! user has no way into the session, so a password the model was not given
//! is one to ask the user for.
//!
//! An exited session reports exactly what a plain `bash` call does
//! (`Exit code: N` over the output — [`crate::llm::tools::format_exec_output`]),
//! so the two read alike and the cell renders both the same way; a session the
//! model stopped says so rather than wearing a signal's red
//! (`Stopped (session …)`). The frames are also what the cell's display
//! reframe parses ([`parse_frame`]), so the wording lives in one place.

use super::screen::{MAX_HIGHLIGHTS, Snapshot};

/// The most a session report carries. Past it the **tail** is kept — the
/// newest lines and the prompt are what an interactive step is about — and
/// the report says how many lines it left out.
pub const SESSION_OUTPUT_MAX_BYTES: usize = 32 * 1024;

/// Where the session stands at the end of the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Still running; `waiting` says what for, when it sits at a prompt.
    Running { waiting: Waiting },
    /// Exited by itself — `None` when a signal ended it.
    Exited(Option<i32>),
    /// Ended by the call's own `kill`.
    Stopped,
}

/// What a running session waits for at the end of a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waiting {
    /// Nothing: it is at work, or quiet between lines.
    No,
    /// Input, at a prompt — the terminal awaiting keys, quiet.
    Input,
    /// A password: the terminal reads a line with echo off, so what is typed
    /// there does not show (`pty::spawn::LineMode::hides_input`).
    Password,
}

impl Waiting {
    /// What a session waits for when it sits at a prompt (`at_prompt`) —
    /// a password when its terminal hides what it reads (`password`).
    #[must_use]
    pub fn of(at_prompt: bool, password: bool) -> Self {
        match (at_prompt, password) {
            (false, _) => Self::No,
            (true, false) => Self::Input,
            (true, true) => Self::Password,
        }
    }
}

/// What the session showed since the previous look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum View {
    /// The transcript: new lines, how many unread ones were dropped, and
    /// the line the terminal's cursor is on (`at` — empty for a pipe, or at
    /// the start of a fresh line) — what a look that found nothing new
    /// re-reads to the model, so a prompt it is still waiting at is named.
    Lines {
        text: String,
        omitted: usize,
        at: String,
    },
    /// A full-screen program's current screen, under the lines printed
    /// before it took over (`before` — empty when there were none), of which
    /// `omitted` were dropped unread.
    Screen {
        before: String,
        omitted: usize,
        snapshot: Snapshot,
    },
    /// A command's whole output **as data** — tabs and trailing spaces as
    /// written, both ends kept past the cap (`pty::fold::HeadTail`,
    /// `docs/tools/bash-tools.md`): what a command that exits inside its own launch
    /// reports, exactly what a plain call's pipe returned.
    Data { text: String },
}

/// A parsed frame line — what the cell's display reframe needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame<'a> {
    Running { session: &'a str, waiting: Waiting },
    Stopped { session: &'a str },
}

/// The frame line's opening words for a session still running, and for one
/// the call stopped — [`parse_frame`] reads the same constants back.
const RUNNING_PREFIX: &str = "Running (session ";
const STOPPED_PREFIX: &str = "Stopped (session ";
/// The clause a settled prompt adds to the running frame.
const WAITING_CLAUSE: &str = ", waiting for input";
/// The clause a password prompt adds instead: what is asked for, and who can
/// answer it — only the model, through `bashsend`. The user has no way into
/// the session, so a password the model was not given is one to ask for in
/// chat; told only that typed input is hidden, a model sent the user to
/// "enter it in the terminal prompt" (`docs/tools/bash-tools.md`).
const PASSWORD_CLAUSE: &str = ", waiting for a password — only bashsend can type it";
/// The password clause before it said who can type — still read back, so a
/// session recorded with it keeps its state row after a `/resume`.
const OLD_PASSWORD_CLAUSE: &str = ", waiting for a password — typed input is hidden";

/// Appended when a call's `input` was the empty string: nothing was typed,
/// so the call was a pure wait — which a model that sent `""` to press Enter
/// cannot tell from a report that looks like any other.
pub const EMPTY_INPUT_NOTE: &str = "[Nothing was typed: `input` was empty, so this call \
     only waited. To press Enter, send <Enter>.]";

/// Appended to a report when the call typed text a line-reading prompt has
/// not received — no Enter after it (`pty::keys::leaves_line_open`).
pub const UNSUBMITTED_NOTE: &str = "[Typed but not submitted: this prompt reads whole lines. \
     Send <Enter> to submit it — and end each answer with <Enter> so it goes in one call.]";

/// Appended when a call's `kill` came with input the program answered by
/// asking for more: the program is left running, since it is waiting on the
/// model rather than done.
pub const NOT_KILLED_NOTE: &str = "[Not killed: it is waiting for more input. Answer it, or \
     send kill without input to end it anyway.]";

/// Appended when the typed text held codes a terminal writes to a program —
/// colour, mode switches, erases — which no keyboard sends and which were
/// left out (`pty::keys::strip_output_codes`): what they were, and how keys
/// are named instead.
#[must_use]
pub fn dropped_codes_note(codes: &[String]) -> String {
    format!(
        "[Not typed: {} — codes a terminal sends to a program, not keys. Name keys in \
         angle brackets: <Enter>, <Esc>, <C-o>.]",
        codes.join(" ")
    )
}

/// Appended when the input was read as **HTML-escaped** — `&lt;Esc&gt;` for
/// `<Esc>` (`pty::keys::html_escaped`): what it was read as, and how to
/// write it, since text sent escaped in an earlier call went in as written.
pub const HTML_ESCAPED_NOTE: &str = "[Read as HTML-escaped: &lt; as <, &gt; as >, &amp; as &. \
     Write them as themselves — escaped text in other calls was typed as written.]";

/// Appended when a call typed into a session that had already exited — it
/// ended while the model was writing the call, before any note could say so
/// (`docs/tools/bash-tools.md` *One notice per exit*): the report is its exit, and
/// the keys went nowhere.
pub const EXITED_BEFORE_INPUT_NOTE: &str = "[Nothing was typed: the session had already \
     exited — its final output is above.]";

/// Appended when a kill found the session already exited, the same way.
pub const EXITED_BEFORE_KILL_NOTE: &str = "[Nothing to stop: the session had already \
     exited — its final output is above.]";

/// Appended when the session the call named was stopped by the user (the ↓
/// manager's `x`), before the call reached it or as it waited: killed by a
/// signal, and no more said, reads as a crash.
pub const USER_STOPPED_NOTE: &str = "[The user stopped this session.]";

/// Appended when an agent's `bashkill` stopped it, the same way.
pub const AGENT_STOPPED_NOTE: &str = "[An agent stopped this session with bashkill.]";

/// Appended when the user pressed Ctrl+B on a call waiting on its session:
/// the wait ended early, the command did not.
pub const WAIT_ENDED_NOTE: &str = "[The user ended this wait early; the command keeps \
     running. Carry on, and check on it later.]";

/// What the model is told the first time a command outlives the `bash` call
/// that started it (`docs/tools/bash-tools.md`): where the session goes next — in
/// its text only, since the cell's state row says it for the user.
#[must_use]
pub fn continued_note(session: &str) -> String {
    format!(
        "[Still running as session {session}: bashsend types into it, bashwait waits for \
         more, bashkill stops it.]"
    )
}

/// One running session, as `bashlist` names it (`docs/tools/bash-tools.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    pub command: String,
    pub running_for: std::time::Duration,
    pub waiting: Waiting,
}

/// The longest a `bashlist` row shows of a command — one line, cut.
const LISTED_COMMAND_CHARS: usize = 80;

/// `bashlist`'s report: every running session — id, command, how long it has
/// run, and whether it waits for input — oldest first.
#[must_use]
pub fn list(sessions: &[Listed]) -> String {
    if sessions.is_empty() {
        return "No sessions are running.".to_string();
    }
    let rows: Vec<String> = sessions
        .iter()
        .map(|session| {
            let command: String = session
                .command
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let command = match command.char_indices().nth(LISTED_COMMAND_CHARS) {
                Some((cut, _)) => format!("{}…", &command[..cut]),
                None => command,
            };
            // The frame's own clauses: a password prompt learned of from
            // the list says who can type it, as the report does.
            let waiting = match session.waiting {
                Waiting::No => "",
                Waiting::Input => WAITING_CLAUSE,
                Waiting::Password => PASSWORD_CLAUSE,
            };
            format!(
                "- {}: {command} — running {}{waiting}",
                session.id,
                elapsed(session.running_for)
            )
        })
        .collect();
    let head = match sessions.len() {
        1 => "1 session running:".to_string(),
        n => format!("{n} sessions running:"),
    };
    format!("{head}\n{}", rows.join("\n"))
}

/// `4m 12s`, `58s`, `1h 3m` — how long a session has run.
fn elapsed(duration: std::time::Duration) -> String {
    let secs = duration.as_secs();
    let (hours, minutes, seconds) = (secs / 3600, secs / 60 % 60, secs % 60);
    if hours > 0 {
        format!("{hours}h {minutes}m")
    } else if minutes > 0 {
        format!("{minutes}m {seconds}s")
    } else {
        format!("{seconds}s")
    }
}

/// The model-facing result of a session call (see the module docs).
#[must_use]
pub fn report(session: &str, status: Status, view: &View) -> String {
    let body = body(view);
    match status {
        Status::Exited(code) => crate::llm::tools::format_exec_output(code, &body),
        Status::Running { waiting } => {
            let clause = match waiting {
                Waiting::No => "",
                Waiting::Input => WAITING_CLAUSE,
                Waiting::Password => PASSWORD_CLAUSE,
            };
            format!(
                "{RUNNING_PREFIX}{session}{clause})\n{}",
                or_nothing_new(body, view)
            )
        }
        Status::Stopped => format!("{STOPPED_PREFIX}{session})\n{}", or_nothing_new(body, view)),
    }
}

/// A running or stopped session's body, never blank: a look that found
/// nothing says so rather than ending on its frame line — naming the line
/// the terminal is still at, when it is on one (a prompt the model may have
/// lost track of across its polls).
fn or_nothing_new(body: String, view: &View) -> String {
    if !body.trim().is_empty() {
        return body;
    }
    match view {
        View::Lines { at, .. } if !at.trim().is_empty() => {
            format!("(no new output — still at: {})", at.trim())
        }
        _ => "(no new output)".to_string(),
    }
}

/// The text under the frame: the new lines (tail-capped, dropped lines
/// counted on a marker line at the top) or the screen.
fn body(view: &View) -> String {
    match view {
        View::Data { text } => text.clone(),
        View::Lines { text, omitted, .. } => {
            printed_lines(text, *omitted, SESSION_OUTPUT_MAX_BYTES)
        }
        View::Screen {
            before,
            omitted,
            snapshot,
        } => {
            let (rows, columns) = snapshot.size;
            let (line, column) = snapshot.cursor;
            // Where typing lands, quoted — or that nothing shows it.
            let cursor = match &snapshot.cursor_text {
                _ if snapshot.cursor_hidden => "cursor hidden".to_string(),
                Some(text) => format!("cursor at line {line}, column {column} \u{2014} \"{text}\""),
                None => format!("cursor at line {line}, column {column}"),
            };
            let head = format!("Screen ({rows}x{columns}, {cursor}):");
            let mut screen = if snapshot.rows.is_empty() {
                format!("{head} (blank)")
            } else {
                format!("{head}\n{}", snapshot.rows.join("\n"))
            };
            if !snapshot.highlights.is_empty() {
                screen.push('\n');
                screen.push_str(&highlights_note(&snapshot.highlights));
            }
            if before.trim().is_empty() {
                screen
            } else {
                let before = printed_lines(before, *omitted, SESSION_OUTPUT_MAX_BYTES / 2);
                format!("{before}\n{screen}")
            }
        }
    }
}

/// The end of `text` that fits in `max_bytes`, under a line that counts the
/// lines above it, `omitted` more before `text` included — and, where the
/// last line alone is too long, under one that counts what that lacks.
fn printed_lines(text: &str, omitted: usize, max_bytes: usize) -> String {
    let (kept, dropped, cut) = keep_tail(text, max_bytes);
    let mut out = String::new();
    if omitted + dropped > 0 {
        let above = count(omitted + dropped, "earlier line");
        out.push_str(&format!("[… {above} not shown]\n"));
    }
    if cut > 0 {
        out.push_str(&super::fold::cut_mark(0, cut, None));
        out.push('\n');
    }
    out + kept
}

/// What a screen highlights, under it: `[Highlighted: line 2 "banana"]` —
/// which item a curses menu has selected, which button has the focus, what
/// the rows' text cannot say (`pty::screen`). Past [`MAX_HIGHLIGHTS`], an
/// ellipsis.
fn highlights_note(highlights: &[(u16, String)]) -> String {
    let mut named: Vec<String> = highlights
        .iter()
        .take(MAX_HIGHLIGHTS)
        .map(|(line, text)| format!("line {line} \"{text}\""))
        .collect();
    if highlights.len() > MAX_HIGHLIGHTS {
        named.push("…".to_string());
    }
    format!("[Highlighted: {}]", named.join("; "))
}

/// `n` of a thing: `1 line`, `2 lines`.
pub(super) fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// Where a byte-capped shell output tail begins, in reports, the background
/// manager and completion notices. Round up to a character boundary before
/// looking for a whole line, which may begin right there. If the last line
/// alone is too long, keep its end: the line break that finishes it, when
/// there is one, is no place to begin.
pub(crate) fn tail_start(text: &str, max_bytes: usize) -> usize {
    if text.len() <= max_bytes {
        return 0;
    }
    let cut = text.ceil_char_boundary(text.len() - max_bytes);
    if text[..cut].ends_with('\n') {
        return cut;
    }
    let tail = &text[cut..];
    tail.strip_suffix('\n')
        .unwrap_or(tail)
        .find('\n')
        .map_or(cut, |nl| cut + nl + 1)
}

/// The tail of `text` that fits in `max_bytes`, how many lines were left out
/// in front of it, and how many characters of its first line where that is
/// cut. A mark for what a long line lacks stays with the end of the line,
/// though that takes a few bytes more.
fn keep_tail(text: &str, max_bytes: usize) -> (&str, usize, usize) {
    let last_line = |text: &str| text.rfind('\n').map_or(0, |nl| nl + 1);
    let start = tail_start(text, max_bytes);
    let start = match text[..start].strip_suffix('\n').map(last_line) {
        Some(above) if super::fold::line_cuts(&text[above..start]).next().is_some() => above,
        _ => start,
    };
    let above = &text[..start];
    let cut = above[last_line(above)..].chars().count();
    (&text[start..], above.matches('\n').count(), cut)
}

/// Parse a report's first line back into its [`Frame`] — `None` for anything
/// else, an `Exit code: N` frame included (the plain `bash` reframe handles
/// that one).
#[must_use]
pub fn parse_frame(line: &str) -> Option<Frame<'_>> {
    if let Some(rest) = line.strip_prefix(RUNNING_PREFIX) {
        let inner = rest.strip_suffix(')')?;
        let (session, waiting) = if let Some(session) = inner.strip_suffix(WAITING_CLAUSE) {
            (session, Waiting::Input)
        } else if let Some(session) = inner
            .strip_suffix(PASSWORD_CLAUSE)
            .or_else(|| inner.strip_suffix(OLD_PASSWORD_CLAUSE))
        {
            (session, Waiting::Password)
        } else {
            (inner, Waiting::No)
        };
        return is_session_id(session).then_some(Frame::Running { session, waiting });
    }
    let session = line.strip_prefix(STOPPED_PREFIX)?.strip_suffix(')')?;
    is_session_id(session).then_some(Frame::Stopped { session })
}

/// A session id as the registry mints them: a short run of ASCII letters
/// and digits — which is what keeps a sentence that happens to open with
/// `Running (` from parsing as a frame.
fn is_session_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> View {
        View::Lines {
            text: text.to_string(),
            omitted: 0,
            at: String::new(),
        }
    }

    #[test]
    fn the_list_names_every_running_session_and_what_it_waits_for() {
        use std::time::Duration;
        assert_eq!(list(&[]), "No sessions are running.");
        let sessions = [
            Listed {
                id: "b7x2k9m1q".to_string(),
                command: "npm run dev".to_string(),
                running_for: Duration::from_secs(252),
                waiting: Waiting::No,
            },
            Listed {
                id: "b3vqd0sq1".to_string(),
                command: "python3\n  -q".to_string(),
                running_for: Duration::from_secs(63),
                waiting: Waiting::Input,
            },
            Listed {
                id: "b9".to_string(),
                command: "sudo apt update".to_string(),
                running_for: Duration::from_secs(3700),
                waiting: Waiting::Password,
            },
        ];
        assert_eq!(
            list(&sessions),
            "3 sessions running:\n\
             - b7x2k9m1q: npm run dev — running 4m 12s\n\
             - b3vqd0sq1: python3 -q — running 1m 3s, waiting for input\n\
             - b9: sudo apt update — running 1h 1m, waiting for a password — only bashsend \
             can type it"
        );
        let long = Listed {
            command: "x".repeat(200),
            ..sessions[0].clone()
        };
        let row = list(std::slice::from_ref(&long));
        assert!(row.starts_with("1 session running:\n"), "{row}");
        assert!(row.contains(&format!("{}…", "x".repeat(80))), "{row}");
    }

    #[test]
    fn the_continued_note_names_the_three_companions() {
        let note = continued_note("b7x2k9m1q");
        for tool in ["bashsend", "bashwait", "bashkill", "b7x2k9m1q"] {
            assert!(note.contains(tool), "{tool}: {note}");
        }
    }

    #[test]
    fn a_session_waiting_at_a_prompt_says_so_over_its_output() {
        assert_eq!(
            report(
                "b7x2k9m1q",
                Status::Running {
                    waiting: Waiting::Input
                },
                &lines(">>>")
            ),
            "Running (session b7x2k9m1q, waiting for input)\n>>>"
        );
    }

    #[test]
    fn a_busy_session_is_just_running() {
        assert_eq!(
            report(
                "b7x2k9m1q",
                Status::Running {
                    waiting: Waiting::No
                },
                &lines("Compiling…")
            ),
            "Running (session b7x2k9m1q)\nCompiling…"
        );
    }

    #[test]
    fn nothing_new_is_said_out_loud() {
        assert_eq!(
            report(
                "s1",
                Status::Running {
                    waiting: Waiting::No
                },
                &lines("")
            ),
            "Running (session s1)\n(no new output)"
        );
    }

    #[test]
    fn nothing_new_names_the_line_the_session_is_still_at() {
        // A model polling a program that waits on it should not have to
        // remember what it was asked: the prompt is re-read to it.
        let view = View::Lines {
            text: String::new(),
            omitted: 0,
            at: "Full name: ".to_string(),
        };
        assert_eq!(
            report(
                "s1",
                Status::Running {
                    waiting: Waiting::Input
                },
                &view
            ),
            "Running (session s1, waiting for input)\n(no new output — still at: Full name:)"
        );
        // New output needs no reminder.
        let view = View::Lines {
            text: "Age: ".to_string(),
            omitted: 0,
            at: "Age: ".to_string(),
        };
        assert_eq!(
            report(
                "s1",
                Status::Running {
                    waiting: Waiting::Input
                },
                &view
            ),
            "Running (session s1, waiting for input)\nAge: "
        );
    }

    #[test]
    fn an_exited_session_reports_like_a_plain_bash_call() {
        assert_eq!(
            report("s1", Status::Exited(Some(0)), &lines("bye")),
            "Exit code: 0\nbye"
        );
        assert_eq!(
            report("s1", Status::Exited(Some(3)), &lines("")),
            "Exit code: 3\n(no output)"
        );
        assert_eq!(
            report("s1", Status::Exited(None), &lines("")),
            "Exit code: killed by signal\n(no output)"
        );
    }

    #[test]
    fn a_stopped_session_says_it_was_stopped() {
        assert_eq!(
            report("s1", Status::Stopped, &lines("^C")),
            "Stopped (session s1)\n^C"
        );
        assert_eq!(
            report("s1", Status::Stopped, &lines("")),
            "Stopped (session s1)\n(no new output)"
        );
    }

    #[test]
    fn dropped_lines_are_counted_at_the_top() {
        let view = View::Lines {
            text: "tail".to_string(),
            omitted: 1500,
            at: String::new(),
        };
        assert_eq!(
            report(
                "s1",
                Status::Running {
                    waiting: Waiting::No
                },
                &view
            ),
            "Running (session s1)\n[… 1500 earlier lines not shown]\ntail"
        );
    }

    #[test]
    fn one_dropped_line_is_one_line() {
        let view = View::Lines {
            text: "tail".to_string(),
            omitted: 1,
            at: String::new(),
        };
        assert_eq!(body(&view), "[… 1 earlier line not shown]\ntail");
    }

    #[test]
    fn a_tail_cut_inside_a_character_preserves_the_next_line_or_the_last_line_end() {
        assert_eq!(keep_tail("界界\nok", 4), ("ok", 1, 0));
        assert_eq!(keep_tail("界界", 4), ("界", 0, 1));
    }

    #[test]
    fn a_tail_keeps_a_whole_line_that_begins_at_the_cut() {
        assert_eq!(keep_tail("old\nabc\n", 4), ("abc\n", 1, 0));
        assert_eq!(keep_tail("old\nabc", 3), ("abc", 1, 0));
    }

    #[test]
    fn a_mark_stays_with_the_end_of_the_line_it_stands_in() {
        // The end alone would read as a line of its own, and what a cut left
        // of a secret's value there as nothing of one.
        let mark = "[… 3072 characters omitted]\n";
        let text = format!("one\nstart of it\n{mark}its end\ntwo");
        for max in ["its end\ntwo".len(), "its end\ntwo".len() + 3] {
            let kept = format!("{mark}its end\ntwo");
            assert_eq!(keep_tail(&text, max), (kept.as_str(), 2, 0), "{max}");
        }
        assert_eq!(keep_tail(&text, "two".len()), ("two", 4, 0));
    }

    #[test]
    fn a_tail_keeps_the_end_of_a_long_last_line_that_is_finished() {
        // The line break that ends it is part of it: a tail that began after
        // it would be empty.
        assert_eq!(keep_tail("old\nabcdef\n", 4), ("def\n", 1, 3));
        assert_eq!(keep_tail("界界\n", 5), ("界\n", 0, 1));
    }

    #[test]
    fn an_oversized_update_keeps_its_tail_and_counts_the_rest() {
        let text: String = (0..20_000).map(|i| format!("line {i}\n")).collect();
        let out = report(
            "s1",
            Status::Running {
                waiting: Waiting::Input,
            },
            &lines(text.trim_end()),
        );
        assert!(out.len() <= SESSION_OUTPUT_MAX_BYTES + 200, "{}", out.len());
        assert!(out.ends_with("line 19999"), "the newest line survives");
        let marker = out.lines().nth(1).expect("a marker line");
        assert!(
            marker.starts_with("[… ") && marker.ends_with(" earlier lines not shown]"),
            "{marker}"
        );
        let dropped: usize = marker
            .trim_start_matches("[… ")
            .split(' ')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let kept = out.lines().count() - 2;
        assert_eq!(dropped + kept, 20_000, "every line is kept or counted");
    }

    #[test]
    fn a_last_line_too_long_for_a_report_says_what_it_lacks() {
        // Thai, with a vowel sign and a tone on every letter: nine bytes a
        // column.
        let line = format!("START{}END", "ที่".repeat(5_000));
        let status = Status::Running {
            waiting: Waiting::Input,
        };
        for (text, omitted, above) in [
            (line.clone(), 0, ""),
            (format!("one\n{line}"), 0, "[… 1 earlier line not shown]\n"),
            (line.clone(), 3, "[… 3 earlier lines not shown]\n"),
        ] {
            let out = report(
                "s1",
                status,
                &View::Lines {
                    text,
                    omitted,
                    at: String::new(),
                },
            );
            let rest = out
                .strip_prefix(&format!("Running (session s1, waiting for input)\n{above}"))
                .unwrap_or_else(|| panic!("{}", &out[..200.min(out.len())]));
            let (mark, end) = rest.split_once('\n').expect("a mark on a line of its own");
            assert!(end.ends_with("END") && line.ends_with(end));
            assert!(end.len() <= SESSION_OUTPUT_MAX_BYTES);
            let missing = line.chars().count() - end.chars().count();
            assert_eq!(mark, format!("[… {missing} characters omitted]"));
            // The mark says that the line was cut there: what may be left of
            // a secret's value at the cut is masked (docs/slash-commands/secrets.md).
            assert_eq!(super::super::fold::line_cuts(&out).count(), 1);
        }
    }

    #[test]
    fn a_full_screen_program_says_what_is_missing_above_its_screen() {
        let printed: String = (0..4_000).map(|i| format!("line {i}\n")).collect();
        let view = View::Screen {
            before: printed.trim_end().to_string(),
            omitted: 7,
            snapshot: Snapshot {
                rows: vec!["~".to_string()],
                cursor: (1, 1),
                size: (40, 120),
                alternate: true,
                highlights: Vec::new(),
                cursor_text: None,
                cursor_hidden: false,
            },
        };
        let out = body(&view);
        let (mark, rest) = out.split_once('\n').unwrap();
        let (before, screen) = rest.split_once("\nScreen (").unwrap();
        assert!(before.ends_with("line 3999"), "{before}");
        assert!(screen.ends_with("\n~"));
        let missing = 4_000 + 7 - before.lines().count();
        assert_eq!(mark, format!("[… {missing} earlier lines not shown]"));
    }

    #[test]
    fn a_full_screen_program_shows_its_screen() {
        let view = View::Screen {
            before: String::new(),
            omitted: 0,
            snapshot: Snapshot {
                rows: vec!["~".to_string(), String::new(), "-- INSERT --".to_string()],
                cursor: (1, 5),
                size: (40, 120),
                alternate: true,
                highlights: Vec::new(),
                cursor_text: None,
                cursor_hidden: false,
            },
        };
        assert_eq!(
            report(
                "s1",
                Status::Running {
                    waiting: Waiting::Input
                },
                &view
            ),
            "Running (session s1, waiting for input)\n\
             Screen (40x120, cursor at line 1, column 5):\n~\n\n-- INSERT --"
        );
    }

    #[test]
    fn the_heading_quotes_the_cursors_line_or_says_it_is_hidden() {
        let screen = |cursor_text: Option<&str>, cursor_hidden| View::Screen {
            before: String::new(),
            omitted: 0,
            snapshot: Snapshot {
                rows: vec!["File Name to Write: notes.txt".to_string()],
                cursor: (1, 30),
                size: (40, 120),
                alternate: true,
                highlights: Vec::new(),
                cursor_text: cursor_text.map(str::to_string),
                cursor_hidden,
            },
        };
        let running = Status::Running {
            waiting: Waiting::Input,
        };
        assert!(
            report(
                "s1",
                running,
                &screen(Some("File Name to Write: notes.txt\u{2038}"), false)
            )
            .contains(
                "Screen (40x120, cursor at line 1, column 30 \u{2014} \
                 \"File Name to Write: notes.txt\u{2038}\"):"
            )
        );
        assert!(
            report("s1", running, &screen(None, true)).contains("Screen (40x120, cursor hidden):")
        );
    }

    fn menu(highlights: Vec<(u16, String)>) -> View {
        View::Screen {
            before: String::new(),
            omitted: 0,
            snapshot: Snapshot {
                rows: vec!["  apple".into(), "  banana".into(), "  cherry".into()],
                cursor: (2, 3),
                size: (40, 120),
                alternate: true,
                highlights,
                cursor_text: None,
                cursor_hidden: false,
            },
        }
    }

    #[test]
    fn a_screen_names_what_it_highlights_under_it() {
        // Which item a curses menu has selected is colour alone: the rows'
        // text cannot say it, so the report does.
        let out = report(
            "s1",
            Status::Running {
                waiting: Waiting::Input,
            },
            &menu(vec![(2, "banana".into())]),
        );
        assert_eq!(
            out,
            "Running (session s1, waiting for input)\n\
             Screen (40x120, cursor at line 2, column 3):\n  apple\n  banana\n  cherry\n\
             [Highlighted: line 2 \"banana\"]"
        );
        let out = report(
            "s1",
            Status::Running {
                waiting: Waiting::Input,
            },
            &menu(vec![(1, "PID USER".into()), (3, "68 root".into())]),
        );
        assert!(
            out.ends_with("[Highlighted: line 1 \"PID USER\"; line 3 \"68 root\"]"),
            "{out}"
        );
        let plain = report(
            "s1",
            Status::Running {
                waiting: Waiting::Input,
            },
            &menu(Vec::new()),
        );
        assert!(!plain.contains("Highlighted"), "{plain}");
    }

    #[test]
    fn highlights_past_the_most_are_left_at_an_ellipsis() {
        let many = (1..=u16::try_from(MAX_HIGHLIGHTS).unwrap() + 1)
            .map(|line| (line, format!("row {line}")))
            .collect();
        let out = report(
            "s1",
            Status::Running {
                waiting: Waiting::Input,
            },
            &menu(many),
        );
        let note = out.lines().last().unwrap();
        assert_eq!(note.matches("line ").count(), MAX_HIGHLIGHTS, "{note}");
        assert!(note.ends_with("; …]"), "{note}");
    }

    #[test]
    fn an_empty_screen_says_so() {
        let view = View::Screen {
            before: String::new(),
            omitted: 0,
            snapshot: Snapshot {
                rows: Vec::new(),
                cursor: (1, 1),
                size: (40, 120),
                alternate: true,
                highlights: Vec::new(),
                cursor_text: None,
                cursor_hidden: false,
            },
        };
        assert_eq!(
            report(
                "s1",
                Status::Running {
                    waiting: Waiting::Input
                },
                &view
            ),
            "Running (session s1, waiting for input)\n\
             Screen (40x120, cursor at line 1, column 1): (blank)"
        );
    }

    #[test]
    fn lines_printed_before_a_full_screen_program_took_over_come_first() {
        // `git commit` prints its hints, then opens the editor: the model sees
        // both, in the order they happened.
        let view = View::Screen {
            before: "hint: Waiting for your editor to close the file...".to_string(),
            omitted: 0,
            snapshot: Snapshot {
                rows: vec!["~".to_string()],
                cursor: (1, 1),
                size: (40, 120),
                alternate: true,
                highlights: Vec::new(),
                cursor_text: None,
                cursor_hidden: false,
            },
        };
        assert_eq!(
            report(
                "s1",
                Status::Running {
                    waiting: Waiting::Input
                },
                &view
            ),
            "Running (session s1, waiting for input)\n\
             hint: Waiting for your editor to close the file...\n\
             Screen (40x120, cursor at line 1, column 1):\n~"
        );
    }

    #[test]
    fn a_password_prompt_is_named_as_one() {
        // What the model is asked for, and who can answer it: only the model,
        // through bashsend — the user has no way into the session, so a
        // password it was not given is one to ask the user for in chat.
        // Told only that typed input is hidden, a model sent the user to
        // "enter it in the terminal prompt" (docs/tools/bash-tools.md).
        let out = report(
            "s1",
            Status::Running {
                waiting: Waiting::Password,
            },
            &lines("Sorry, try again.\n[sudo] password for u:"),
        );
        assert_eq!(
            out,
            "Running (session s1, waiting for a password — only bashsend can type it)\n\
             Sorry, try again.\n[sudo] password for u:"
        );
        assert_eq!(
            parse_frame(out.lines().next().unwrap()),
            Some(Frame::Running {
                session: "s1",
                waiting: Waiting::Password
            })
        );
    }

    #[test]
    fn a_password_frame_in_the_older_wording_still_parses() {
        // A session recorded before the clause said who can type still shows
        // its state row after a `/resume`.
        assert_eq!(
            parse_frame("Running (session b1, waiting for a password — typed input is hidden)"),
            Some(Frame::Running {
                session: "b1",
                waiting: Waiting::Password
            })
        );
    }

    #[test]
    fn a_prompt_waits_for_a_password_when_its_terminal_hides_what_it_reads() {
        assert_eq!(Waiting::of(false, true), Waiting::No, "not at a prompt yet");
        assert_eq!(Waiting::of(true, false), Waiting::Input);
        assert_eq!(Waiting::of(true, true), Waiting::Password);
    }

    #[test]
    fn frames_parse_back() {
        assert_eq!(
            parse_frame("Running (session b7x2k9m1q, waiting for input)"),
            Some(Frame::Running {
                session: "b7x2k9m1q",
                waiting: Waiting::Input
            })
        );
        assert_eq!(
            parse_frame("Running (session s1)"),
            Some(Frame::Running {
                session: "s1",
                waiting: Waiting::No
            })
        );
        assert_eq!(
            parse_frame("Stopped (session s1)"),
            Some(Frame::Stopped { session: "s1" })
        );
        assert_eq!(parse_frame("Exit code: 0"), None);
        assert_eq!(parse_frame("Running (a marathon)"), None);
        assert_eq!(parse_frame("Running (session )"), None);
    }

    #[test]
    fn every_report_frame_round_trips() {
        for status in [
            Status::Running {
                waiting: Waiting::Input,
            },
            Status::Running {
                waiting: Waiting::Password,
            },
            Status::Running {
                waiting: Waiting::No,
            },
            Status::Stopped,
        ] {
            let out = report("b7x2k9m1q", status, &lines("x"));
            let first = out.lines().next().unwrap();
            assert!(parse_frame(first).is_some(), "{first}");
        }
    }
}
