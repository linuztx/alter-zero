//! Spinner tips (`docs/screen/tips.md`): the dim `⎿  Tip: …` row that hangs off the
//! status line once a turn has run a few seconds — Claude Code's spinner tip.
//!
//! This is the pure half: the catalog the tips are drawn from, when a turn's
//! tip appears and moves on ([`tip_slot`]), and the per-user `tips.json` that
//! remembers the **Show tips** switch and where the walk through the catalog
//! left off ([`TipsFile`]). The walk itself runs on `App`
//! (`App::set_status_times`); the row is `ui::tips`; the file I/O is the
//! boundary's.

use std::borrow::Cow;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// How long a turn runs before its tip appears. A quick answer never flashes
/// one — the tip is for the user who is actually waiting — and three seconds
/// is the "a few seconds" the Ctrl+B hint already waits
/// (`TOOL_BACKGROUND_HINT_DELAY`, `docs/tools/background.md`), so the strip's two
/// delayed hints keep one pace.
pub const TIP_DELAY: Duration = Duration::from_secs(3);

/// How often the next tip takes the row, on the **turn's own clock** — the one
/// the status line shows — so the tip changes at 15 s, 30 s, 45 s and on, the
/// way the verb does every 30 s (`app::VERB_ROTATION`). The first is up from
/// [`TIP_DELAY`], twelve seconds: long enough to read its one row.
pub const TIP_ROTATION: Duration = Duration::from_secs(15);

/// The catalog, in the order it is walked (`docs/screen/tips.md` *The catalog*).
///
/// One sentence each, no trailing full stop, every one naming a key, a
/// command or a command-line form the app really has — keys in the `?`
/// band's spelling (`ctrl+o`, `shift+tab`, `alt+↑`), and the program in a
/// command line as the `{bin}` token, which [`for_program`] names. The
/// order interleaves the kinds so neighbours differ, and opens on `?`, the
/// tip that leads to every other key. The tests hold it to one row at 80
/// columns and to naming only `/commands` the palette lists.
pub const TIPS: &[&str] = &[
    "Press ? on an empty prompt to see the keyboard shortcuts",
    "Press ctrl+o to see the whole transcript and every tool's output",
    "Send a message while the model works to steer it in real time",
    "Run /resume to reopen a past conversation",
    "Type @ to insert a file path from this directory",
    "Press shift+tab to switch between manual, edit, auto and master",
    "Run /compact to summarize the conversation and free up context",
    "Start a message with ! to run a shell command yourself",
    "Press tab while the model works to queue a follow-up turn",
    "Run {bin} --continue to resume the last session here",
    "Press ctrl+t to change how hard a reasoning model thinks",
    "Ask for a task list on bigger jobs to track progress right here",
    "Press ctrl+v to paste an image from the clipboard",
    "Run /init to write an AGENTS.md guide for this project",
    "Press ctrl+b to move a running command to the background",
    "Type / and a skill's name to run it, or $ to mention it",
    "Double-tap esc on an empty prompt to rewind and edit a message",
    "Run /diff to review this repository's Git changes",
    "Press shift+enter or ctrl+j to start a new line",
    "Turn on Checkpoints in /settings so a rewind restores files too",
    "Press ctrl+r to search the messages you have sent before",
    "Ask the model to write a skill for a workflow you repeat",
    "Press ctrl+d to see the exact context the model receives",
    "Run /copy to copy the last reply, or /export for the whole chat",
    "Press alt+↑ to pull your last queued message back to edit it",
    "Run /model to switch models, or /login to add a provider",
    "Start a session with a prompt: {bin} \"fix the failing test\"",
    "Run /recap to see where the work stands and what comes next",
    "Press ↑ on an empty prompt to recall a message you sent before",
    "Run /theme to change the colour theme",
    "Define your own subagent types in .alter-zero/agents/<name>.md",
    "Run /spinner to restyle the spinner above this tip",
    "Run /skills to turn individual skills on or off",
    "Run /mcp to manage MCP servers, or {bin} mcp add to add one",
    "Run {bin} update to install the latest release",
    "Run /mascot to change the banner mascot",
    "Press tab on an empty prompt to take the message suggested there",
    "Run /settings to change retries, temperature, tools and more",
];

/// The file's name under the config home: `{config_home}/tips.json` — its
/// own file, per **user**, like `telemetry.json` and `update.json`
/// (`docs/config/per-directory-state.md`).
pub const TIPS_FILE_NAME: &str = "tips.json";

/// Seeds the **Show tips** row for a run (`0`/`false`/`no`/`off` = off, the
/// grammar every `ALTER_ZERO_*` flag uses) — never written back. The smoke
/// suite turns tips off with it, so a phase that holds a turn past the delay
/// sees the strip it asserts on.
pub const TIPS_ENV: &str = "ALTER_ZERO_TIPS";

/// Which tip slot a turn `elapsed` into is in: `None` before [`TIP_DELAY`],
/// then `0` until the turn's first [`TIP_ROTATION`], `1` until its second,
/// and so on. A turn shows one tip per slot (`App::set_status_times` draws it
/// the first frame its slot is on screen).
#[must_use]
pub fn tip_slot(elapsed: Duration) -> Option<u64> {
    if elapsed < TIP_DELAY {
        return None;
    }
    let slot = elapsed.as_millis() / TIP_ROTATION.as_millis();
    Some(u64::try_from(slot).unwrap_or(u64::MAX))
}

/// The catalog entry at `index`, **wrapping** — so a cursor written against
/// a longer catalog (an older or newer `tips.json`) still lands on a tip.
#[must_use]
pub fn tip(index: usize) -> &'static str {
    TIPS[index % TIPS.len()]
}

/// A catalog entry as the user reads it: a command line in it names the
/// program as it was run, `program` (`az`, `alter-zero`), the way the
/// help pages do (`cli::PROGRAM`, `docs/cli/cli.md` *The program's name*).
/// A tip with no command line comes back as it is.
#[must_use]
pub fn for_program<'a>(tip: &'a str, program: &str) -> Cow<'a, str> {
    if tip.contains(crate::cli::PROGRAM) {
        Cow::Owned(tip.replace(crate::cli::PROGRAM, program))
    } else {
        Cow::Borrowed(tip)
    }
}

/// What `tips.json` holds: the **Show tips** switch and the walk's position.
///
/// Every field is written on every save — a status file the user may open —
/// and every field is optional on the way in ([`Self::parse`] is lenient), so
/// a partial, hand-edited or corrupt file reads as the defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TipsFile {
    /// The user's standing choice — `true` until turned off (`/settings` →
    /// Show tips). [`TIPS_ENV`] can override it for a run without moving it.
    pub enabled: bool,
    /// The catalog index the next tip shown opens on — the walk carries on
    /// across sessions, so every tip comes round before any repeats. Taken
    /// modulo the catalog ([`tip`]).
    pub next: usize,
}

impl Default for TipsFile {
    fn default() -> Self {
        Self {
            enabled: true,
            next: 0,
        }
    }
}

impl TipsFile {
    /// Parse a `tips.json` body, best-effort: malformed, empty or
    /// wrongly-typed JSON yields the defaults — tips on, from the first — so
    /// a bad file costs at most a repeated tip.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    /// Serialize to pretty JSON for writing back — every field, always.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn a_tip_shows_at_three_seconds_and_changes_every_fifteen() {
        // The moments the design names (docs/screen/tips.md), read off the clock
        // the status line shows.
        let at = |secs| tip_slot(Duration::from_secs(secs));
        assert_eq!(at(0), None, "the status line alone");
        assert_eq!(at(3), Some(0), "the first tip");
        assert_eq!(at(14), Some(0));
        assert_eq!(at(15), Some(1), "the next one");
        assert_eq!(at(30), Some(2), "and on, every fifteen seconds");
    }

    #[test]
    fn no_slot_is_open_before_the_delay() {
        assert_eq!(tip_slot(Duration::ZERO), None);
        assert_eq!(tip_slot(TIP_DELAY - MS), None);
    }

    #[test]
    fn the_first_slot_opens_at_the_delay_and_the_rest_on_the_turns_clock() {
        assert_eq!(tip_slot(TIP_DELAY), Some(0));
        assert_eq!(tip_slot(TIP_ROTATION - MS), Some(0));
        assert_eq!(tip_slot(TIP_ROTATION), Some(1));
        assert_eq!(tip_slot(TIP_ROTATION * 2 - MS), Some(1));
        assert_eq!(tip_slot(TIP_ROTATION * 2), Some(2));
    }

    #[test]
    fn a_cursor_past_the_end_of_the_catalog_wraps() {
        // A `tips.json` written against a longer catalog must still land on
        // a tip, never panic.
        assert_eq!(tip(0), TIPS[0]);
        assert_eq!(tip(TIPS.len()), TIPS[0]);
        assert_eq!(tip(TIPS.len() * 3 + 1), TIPS[1]);
    }

    #[test]
    fn the_walk_opens_on_the_tip_that_leads_to_the_others() {
        // `?` lists every key — the one tip worth showing a first-run user
        // before any other (docs/screen/tips.md *The catalog*).
        assert!(TIPS[0].contains("?"), "{}", TIPS[0]);
    }

    #[test]
    fn the_catalog_has_no_blank_duplicate_or_full_stopped_tips() {
        assert!(TIPS.len() >= 20, "a catalog worth walking");
        for (i, tip) in TIPS.iter().enumerate() {
            assert_eq!(tip.trim(), *tip, "#{i} carries stray whitespace");
            assert!(!tip.is_empty(), "#{i} is empty");
            assert!(!tip.ends_with('.'), "#{i} ends in a full stop: {tip}");
            assert!(
                !TIPS[..i].contains(tip),
                "#{i} repeats an earlier tip: {tip}"
            );
        }
    }

    #[test]
    fn every_command_a_tip_names_is_in_the_palette() {
        // A renamed or retired command must not leave a tip pointing at
        // nothing: every whitespace-delimited `/word` a tip names is a
        // `COMMANDS` row (a path like `.alter-zero/agents` never starts a
        // token with `/`, so it is not mistaken for one, and a `/` on its own
        // is the key).
        for tip in TIPS {
            for token in tip.split_whitespace() {
                let Some(name) = token.strip_prefix('/') else {
                    continue;
                };
                let name = name.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
                assert!(
                    token == "/" || crate::app::COMMANDS.iter().any(|c| c.name == name),
                    "`/{name}` in {tip:?} is not a command"
                );
            }
        }
    }

    #[test]
    fn the_command_line_tips_name_the_program_as_it_was_run() {
        // A tip that shows a command line names the program the way the help
        // pages do (docs/cli/cli.md *The program's name*): as it was run.
        let resume = TIPS
            .iter()
            .position(|tip| tip.contains("--continue"))
            .expect("a tip for --continue");
        assert_eq!(
            for_program(TIPS[resume], "az"),
            "Run az --continue to resume the last session here"
        );
        assert_eq!(
            for_program(TIPS[resume], "alter-zero"),
            "Run alter-zero --continue to resume the last session here"
        );
        let named: Vec<String> = TIPS
            .iter()
            .map(|tip| for_program(tip, "az").into_owned())
            .collect();
        for tip in &named {
            assert!(!tip.contains(crate::cli::PROGRAM), "{tip:?}");
            assert!(
                !tip.split_whitespace().any(|word| word == "alter-zero"),
                "spells the command out rather than naming it as it was run: {tip:?}"
            );
        }
        for form in ["az --continue", "az \"fix", "az mcp add", "az update"] {
            assert!(
                named.iter().any(|tip| tip.contains(form)),
                "no tip shows `{form}`"
            );
        }
    }

    #[test]
    fn the_file_and_the_switch_have_their_documented_names() {
        assert_eq!(TIPS_FILE_NAME, "tips.json");
        assert_eq!(TIPS_ENV, "ALTER_ZERO_TIPS");
    }

    #[test]
    fn a_missing_or_corrupt_tips_file_reads_as_on_from_the_first_tip() {
        for text in ["", "not json", "[]", "{\"next\": \"seven\"}"] {
            let file = TipsFile::parse(text);
            assert!(file.enabled, "{text:?}");
            assert_eq!(file.next, 0, "{text:?}");
        }
    }

    #[test]
    fn a_partial_tips_file_keeps_the_defaults_it_does_not_name() {
        assert_eq!(
            TipsFile::parse(r#"{"next": 5}"#),
            TipsFile {
                enabled: true,
                next: 5
            }
        );
        assert_eq!(
            TipsFile::parse(r#"{"enabled": false}"#),
            TipsFile {
                enabled: false,
                next: 0
            }
        );
    }

    #[test]
    fn the_tips_file_writes_every_field_and_reads_back_the_same() {
        let file = TipsFile {
            enabled: false,
            next: 7,
        };
        let json = file.to_json();
        assert!(json.contains("\"enabled\": false"), "{json}");
        assert!(json.contains("\"next\": 7"), "{json}");
        assert_eq!(TipsFile::parse(&json), file);
    }
}
