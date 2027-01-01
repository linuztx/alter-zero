//! What a conversation is told about persistent mode: the instructions it
//! works by while the mode is on, the time it is given, the instructions that
//! take their place, and the line that takes them back. When they are said is
//! `app/mode_notes.rs`'s. See `docs/llm/persistent-mode.md` *What the model is
//! told*.

use std::fmt::Display;

use chrono::{DateTime, FixedOffset, TimeZone};

use crate::app::local_datetime;
use crate::context::internal_context;
use crate::llm::reasoning::{PersistentInstructions, TimeBudget};

/// What the model works by while the mode is on, where its own record says
/// nothing: every section of this app's own but the last, [`LIMITS`].
const INSTRUCTIONS: &str = include_str!("../prompts/persistent.md");

/// What the note ends on, whoever wrote the rest: longer work, but no wider a
/// licence.
const LIMITS: &str = "This mode changes how long you work, never what you may do: whatever \
     needed the user's approval before still does.";

/// The longest text of a record's that is taken: six times today's.
const INSTRUCTIONS_MAX_BYTES: usize = 32 * 1024;

/// What a record's text names that only codex has, so that the paragraph about
/// it is left out: its Up Next line, set with a tool nothing here offers, and
/// a date for every conversation alike, a day a year ahead.
const ONLY_IN_CODEX: [&str; 2] = ["`update_up_next`", "task deadline is"];

/// What a record's text calls the deadline its time budget gives, which a
/// model with no such budget never hears of.
const DEADLINE_GIVEN: &str = "system-provided deadline";

/// What a record calls something this app has too. Its clock is two tools: a
/// sleep of no time returns at once with the time. The last is what the one
/// that tells the user something used to go by.
const RENAMED: [(&str, &str); 5] = [
    ("`clock.curr_time`", "`sleep` with 0 seconds"),
    ("clock.curr_time", "`sleep` with 0 seconds"),
    ("`clock.sleep`", "`sleep`"),
    ("clock.sleep", "`sleep`"),
    (
        "functions.send_user_message_async",
        "functions.send_message_to_user_async",
    ),
];

/// How a record's text names a tool, and the one of those this app has. A
/// paragraph that uses another only [`WHEN_AVAILABLE`] holds here as well.
const CODEX_TOOLS: [&str; 2] = ["`functions.", "`clock."];
const OURS: &str = "`functions.send_message_to_user_async`";
const WHEN_AVAILABLE: &str = "when available";

/// What instructions open on where the conversation already works by others,
/// which it still carries.
const REPLACES: &str = "These persistent mode instructions replace all earlier persistent mode \
     instructions, with any time budget and deadline that came with them.";

/// What takes them back: said rather than left out, since the conversation
/// still carries them.
const TAKEN_BACK: &str = "Persistent mode is off for this conversation: its instructions no \
     longer apply, nor does any time budget or deadline it gave. Work as you did before it: do \
     what the user asks, then end your turn. The `sleep` and `send_message_to_user_async` tools \
     are gone.";

/// What takes back a deadline that nothing can say anew: the time a turn gets
/// is the record's to say, and this session could not read that.
const NO_DEADLINE: &str = "The task deadline given earlier no longer applies.";

/// A record's `text` as far as it holds in this app, its time `given` or not.
/// `None` for one that works through codex's tools: how it waits and what it
/// says meanwhile is what the mode is.
fn in_this_app(text: &str, given: bool) -> Option<String> {
    if text.len() > INSTRUCTIONS_MAX_BYTES {
        return None;
    }
    let text = RENAMED
        .iter()
        .fold(text.to_string(), |text, (theirs, ours)| {
            text.replace(theirs, ours)
        });
    let holds = |paragraph: &&str| {
        !ONLY_IN_CODEX.iter().any(|only| paragraph.contains(only))
            && (given || !paragraph.contains(DEADLINE_GIVEN))
    };
    let kept: Vec<&str> = text
        .trim()
        .split("\n\n")
        .map(str::trim_end)
        .filter(holds)
        .collect();
    let needs_codex = |paragraph: &&str| {
        let others = paragraph.replace(OURS, "");
        CODEX_TOOLS.iter().any(|tool| others.contains(tool)) && !others.contains(WHEN_AVAILABLE)
    };
    if kept.iter().any(needs_codex) {
        return None;
    }
    let text = kept.join("\n\n");
    (!text.is_empty()).then_some(text)
}

/// What the model is to make of the time its `record` gives a turn, if it
/// gives any that this app can keep.
fn time_given(record: &PersistentInstructions) -> Option<String> {
    in_this_app(&record.budget.as_ref()?.instructions, true)
}

/// What the model works by while the mode is on. `record` is what its own
/// record has it told, once this session has read that; without it, the app's
/// own instructions do.
fn instructions(record: Option<&PersistentInstructions>) -> String {
    let time = record.and_then(time_given);
    let text = record
        .and_then(|record| in_this_app(&record.text, time.is_some()))
        .unwrap_or_else(|| INSTRUCTIONS.trim_end().into());
    [Some(text), time, Some(LIMITS.into())]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn wrapped(text: &str) -> String {
    internal_context("persistent_mode", text)
}

/// The note that says the mode is `on`, with the [`instructions`] of it, or
/// off.
pub(crate) fn note(on: bool, record: Option<&PersistentInstructions>) -> String {
    if on {
        wrapped(&instructions(record))
    } else {
        wrapped(TAKEN_BACK)
    }
}

/// The note that puts the instructions of the model's own `record` in the
/// place of `told`, the note the conversation works by. `None` where that one
/// has them already.
pub(crate) fn replacement(told: &str, record: &PersistentInstructions) -> Option<String> {
    let instructions = instructions(Some(record));
    let note = wrapped(&format!("{REPLACES}\n\n{instructions}"));
    (told != wrapped(&instructions) && told != note).then_some(note)
}

/// The note that takes back a deadline this session cannot say anew.
pub(crate) fn no_deadline() -> String {
    wrapped(NO_DEADLINE)
}

/// `Thursday 2026-12-31 14:05:12 +08:00`: the day as the environment block
/// gives it (`docs/context/environment.md`), the time, and how far that is
/// from UTC, which is what a server's own clock tends to be in. Every time the
/// mode tells is told so.
pub(crate) fn clock<Tz: TimeZone>(at: &DateTime<Tz>) -> String
where
    Tz::Offset: Display,
{
    at.format("%A %Y-%m-%d %H:%M:%S %:z").to_string()
}

/// The host's clock as the app was handed it: plain functions, so the thread a
/// turn runs on reads the one its app does.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LocalClock {
    /// Unix seconds.
    pub(crate) now: fn() -> i64,
    /// How far the local time is from UTC at an instant, in seconds.
    pub(crate) offset: fn(i64) -> i32,
}

impl LocalClock {
    fn at(self, instant: i64) -> Option<DateTime<FixedOffset>> {
        local_datetime(instant, (self.offset)(instant))
    }

    /// The line that tells the time it is.
    fn says(self) -> Option<String> {
        let now = clock(&self.at((self.now)())?);
        Some(format!("{IT_IS_NOW}{now}."))
    }
}

/// What the line that tells the time opens on.
const IT_IS_NOW: &str = "It is now ";

/// What stands for the deadline in a record's sentence about it.
const DEADLINE_SLOT: &str = "{{ deadline }}";

/// What is said of a deadline where the conversation still carries another.
const REPLACES_DEADLINE: &str = "This replaces the previous task deadline.";

/// The deadline of one turn, and what gives it more time as it runs on
/// (`docs/llm/persistent-mode.md` *The time budget*).
#[derive(Debug, Clone)]
pub(crate) struct TurnDeadline {
    budget: TimeBudget,
    clock: LocalClock,
    /// When the turn began, or was last given as long again.
    since: i64,
}

impl TurnDeadline {
    /// The deadline of a turn that opens now, where the model's `record` gives
    /// it time.
    pub(crate) fn opening(record: &PersistentInstructions, clock: LocalClock) -> Option<Self> {
        time_given(record)?;
        Some(Self {
            budget: record.budget.clone()?,
            clock,
            since: (clock.now)(),
        })
    }

    /// The note that tells it, and the time. `earlier` is whether the
    /// conversation still goes by another.
    pub(crate) fn note(&self, earlier: bool) -> Option<String> {
        let due = self
            .clock
            .at(self.since.checked_add(self.budget.seconds.into())?)?;
        let mut deadline = self.budget.deadline.replace(DEADLINE_SLOT, &clock(&due));
        if earlier {
            deadline = format!("{deadline} {REPLACES_DEADLINE}");
        }
        Some(wrapped(&format!("{}\n{deadline}", self.clock.says()?)))
    }

    /// The note of a new one, once the turn has run as long as its first is
    /// good for. Asked before every request: one that comes after a long wait
    /// is given one deadline, from then, whatever the wait ran past.
    pub(crate) fn renewed(&mut self) -> Option<String> {
        let now = (self.clock.now)();
        let good_for = i64::from(self.budget.renewed_after?);
        if now.saturating_sub(self.since) < good_for {
            return None;
        }
        self.since = now;
        self.note(true)
    }
}

/// `told`, a deadline's note, once more: the same deadline at the time it is
/// now.
pub(crate) fn said_again(told: &str, clock: LocalClock) -> String {
    let stale = told.lines().find(|line| line.starts_with(IT_IS_NOW));
    match (stale, clock.says()) {
        (Some(stale), Some(now)) => told.replacen(stale, &now, 1),
        _ => told.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// A record that gives `text` and no time.
    fn saying(text: &str) -> PersistentInstructions {
        PersistentInstructions {
            text: text.into(),
            budget: None,
        }
    }

    /// A record in the live one's shape: what to do with the time, named as
    /// codex names it, and the sentence for the deadline.
    fn budgeted(text: &str) -> PersistentInstructions {
        PersistentInstructions {
            text: text.into(),
            budget: Some(TimeBudget {
                instructions: "Use your 24-hour time budget fully.\n\n\
                    You can use clock.curr_time to check current time."
                    .into(),
                deadline: "The task deadline is {{ deadline }}.".into(),
                seconds: 86_400,
                renewed_after: Some(43_200),
            }),
        }
    }

    #[test]
    fn the_notes_are_wrapped_as_the_apps_own_words() {
        // The goal's wrapper, naming this source: a user message the user did
        // not write has to say so.
        for on in [true, false] {
            let text = note(on, None);
            assert!(
                text.starts_with("<alter_zero_internal_context source=\"persistent_mode\">\n"),
                "{text}"
            );
            assert!(text.ends_with("\n</alter_zero_internal_context>"), "{text}");
        }
    }

    #[test]
    fn the_instructions_name_the_tools_the_mode_works_with() {
        let text = note(true, None);
        assert!(text.contains("Persistent mode is on"), "{text}");
        assert!(
            text.contains(&format!("`{}`", crate::llm::sleep::SLEEP_TOOL_NAME)),
            "{text}"
        );
        // And the one it tells the user things with, that a turn can go on
        // from (docs/llm/persistent-mode.md *Telling the user*).
        let message = format!("`{}`", crate::llm::send_message::SEND_MESSAGE_TOOL_NAME);
        assert!(text.contains(&message), "{text}");
        assert!(note(false, None).contains(&message), "gone with the mode");
        // Every request of the conversation carries them.
        assert!(crate::tokens::estimate(&text) < 700, "{}", text.len());
        let text = note(false, None);
        assert!(text.contains("Persistent mode is off"), "{text}");
        assert!(text.contains("no longer apply"), "{text}");
    }

    /// A record's instructions in the live one's shape: sections of short
    /// paragraphs, one of them about what only codex has and one about the
    /// time it gives.
    const RECORD: &str = "## Overview\n\nYou are now in persistent mode.\n\n\
        The system-provided deadline refreshes every 12 hours. Do not rush.\n\n\
        Respect any time limit that the user sets. \n\n## Misc\n\n\
        Keep the turn open and use sleep between checks.\n\n\
        Call `update_up_next` before sleep. Clear Up Next when active work resumes.\n\n\
        ## Communication\n\n\
        Use `functions.send_message_to_user_async` when available, or commentary otherwise.\n";

    #[test]
    fn a_models_own_instructions_go_ahead_of_the_apps() {
        let text = note(true, Some(&saying(RECORD)));
        for said in [
            "## Overview\n\nYou are now in persistent mode.\n\nRespect any time limit",
            "use sleep between checks.\n\n## Communication",
            "or commentary otherwise.",
            LIMITS,
        ] {
            assert!(text.contains(said), "{said:?} is missing from {text}");
        }
        assert!(!text.contains(INSTRUCTIONS.trim()), "one or the other");
    }

    #[test]
    fn a_paragraph_about_what_only_codex_has_is_left_out() {
        // Its Up Next line, set with a tool no model is offered here, and a
        // deadline where the record gives no time to set one by.
        let text = note(true, Some(&saying(RECORD)));
        for codex in ["update_up_next", "Up Next", "deadline"] {
            assert!(!text.contains(codex), "{codex:?} is still in {text}");
        }
    }

    #[test]
    fn a_models_time_budget_follows_its_instructions() {
        // As codex has it, in the model's own words
        // (docs/llm/persistent-mode.md *The time budget*). The paragraph on
        // the deadline has one to speak of now.
        let text = note(true, Some(&budgeted(RECORD)));
        for said in [
            "persistent mode.\n\nThe system-provided deadline refreshes every 12 hours.",
            "or commentary otherwise.\n\nUse your 24-hour time budget fully.\n\n",
        ] {
            assert!(text.contains(said), "{said:?} is missing from {text}");
        }
        assert!(
            text.contains(&format!("current time.\n\n{LIMITS}")),
            "{text}"
        );
        assert!(!text.contains("Up Next"), "{text}");
        // So has a model whose record gives time and nothing else.
        let text = note(true, Some(&budgeted("")));
        assert!(text.contains(INSTRUCTIONS.trim()), "{text}");
        assert!(
            text.contains("Use your 24-hour time budget fully."),
            "{text}"
        );
        assert!(!INSTRUCTIONS.contains("no deadline"), "which would deny it");
    }

    #[test]
    fn codexs_tools_go_by_what_this_app_calls_them() {
        // Its clock is two tools, and one here: a sleep of no time is the time.
        let text = note(true, Some(&budgeted("Use `clock.sleep` to wait.")));
        assert!(text.contains("Use `sleep` to wait."), "{text}");
        assert!(
            text.contains("You can use `sleep` with 0 seconds to check current time."),
            "{text}"
        );
        let ticked = saying("Read `clock.curr_time` after long periods of thinking.");
        let text = note(true, Some(&ticked));
        assert!(text.contains("Read `sleep` with 0 seconds after"), "{text}");
    }

    #[test]
    fn a_time_budget_this_app_cannot_keep_gives_no_time() {
        // What the model is told of the time, and the deadline it is given,
        // stand or fall together.
        let plain = note(true, Some(&saying(RECORD)));
        let endless = "Use it fully. ".repeat(INSTRUCTIONS_MAX_BYTES / 14 + 1);
        for unusable in ["", " \n\n", &endless, "Call `clock.alarm` to end on time."] {
            let mut record = budgeted(RECORD);
            record.budget.as_mut().unwrap().instructions = unusable.into();
            assert_eq!(note(true, Some(&record)), plain, "{} bytes", unusable.len());
            assert!(TurnDeadline::opening(&record, AT_NINE).is_none());
        }
        assert!(TurnDeadline::opening(&saying(RECORD), AT_NINE).is_none());
    }

    #[test]
    fn a_date_the_work_is_due_by_is_left_out_as_well() {
        // The shape of it in the records of the models that have no word of
        // the mode among their levels yet: a day a year ahead.
        for record in [saying, budgeted] {
            let dated = format!("{RECORD}\n\nThe task deadline is 2027-12-31 23:59:59 UTC.");
            assert_eq!(
                note(true, Some(&record(&dated))),
                note(true, Some(&record(RECORD)))
            );
        }
    }

    #[test]
    fn what_codex_used_to_call_the_message_tool_is_read_as_it() {
        // Those same records: what is said while work remains goes through
        // the tool under its old name.
        let old = "Because a `final` answer ends the turn, use \
             `functions.send_user_message_async` to deliver answers while useful work remains.";
        let text = note(true, Some(&saying(old)));
        let name = crate::llm::send_message::SEND_MESSAGE_TOOL_NAME;
        assert!(
            text.contains(&format!("use `functions.{name}` to")),
            "{text}"
        );
    }

    #[test]
    fn a_text_that_works_through_codexs_tools_leaves_the_apps_own() {
        // One that waits or asks through a tool no model is offered here.
        // Taking that paragraph out would take the point with it.
        let ours = note(true, None);
        for counts_on in [
            "Use `functions.request_user_input_async` to ask what you need to know.",
            "You can use `clock.alarm` to be woken at a time of day.",
        ] {
            let record = format!("## Overview\n\nYou are now in persistent mode.\n\n{counts_on}");
            assert_eq!(note(true, Some(&saying(&record))), ours, "{counts_on:?}");
        }
    }

    #[test]
    fn a_record_with_nothing_usable_leaves_the_apps_own() {
        let ours = note(true, None);
        assert!(ours.contains(LIMITS), "{ours}");
        let endless = "Keep at it. ".repeat(INSTRUCTIONS_MAX_BYTES / 12 + 1);
        for nothing in [
            "",
            " \n\n ",
            &endless,
            "Call `update_up_next` before sleep.",
        ] {
            assert_eq!(
                note(true, Some(&saying(nothing))),
                ours,
                "{} bytes",
                nothing.len()
            );
        }
        assert_eq!(note(false, Some(&budgeted(RECORD))), note(false, None));
    }

    #[test]
    fn what_ends_or_replaces_the_instructions_ends_the_time_they_gave() {
        // The conversation carries the budget and every deadline it was given
        // to its end, so whatever takes the instructions back names them too.
        let off = note(false, None);
        for over in ["instructions", "time budget", "deadline", "no longer apply"] {
            assert!(off.contains(over), "{over:?} is missing from {off}");
        }
        let told = note(true, Some(&budgeted(RECORD)));
        let other = replacement(&told, &saying(RECORD)).expect("it gives no time");
        for over in ["replace all earlier", "time budget", "deadline"] {
            assert!(other.contains(over), "{over:?} is missing from {other}");
        }
        assert!(!other.contains("24-hour"), "{other}");
        assert_eq!(replacement(&told, &budgeted(RECORD)), None, "told that");
    }

    // ===== the deadline =====

    thread_local! {
        /// The time [`AT_NINE`] tells.
        static NOW: Cell<i64> = const { Cell::new(NINE) };
    }

    /// Friday 2027-01-01 09:00:00 UTC.
    const NINE: i64 = 1_798_794_000;
    const HOUR: i64 = 3_600;

    /// A clock eight hours ahead of UTC that the tests move.
    const AT_NINE: LocalClock = LocalClock {
        now: || NOW.get(),
        offset: |_| 8 * 3_600,
    };

    #[test]
    fn a_turn_is_told_the_time_and_when_it_has_to_be_done() {
        let deadline = TurnDeadline::opening(&budgeted(RECORD), AT_NINE).expect("a budget");
        assert_eq!(
            deadline.note(false).as_deref(),
            Some(
                "<alter_zero_internal_context source=\"persistent_mode\">\n\
                 It is now Friday 2027-01-01 17:00:00 +08:00.\n\
                 The task deadline is Saturday 2027-01-02 17:00:00 +08:00.\n\
                 </alter_zero_internal_context>"
            )
        );
        // The one before it is still in the conversation.
        let again = deadline.note(true).expect("a date");
        assert!(
            again.contains("+08:00. This replaces the previous task deadline.\n"),
            "{again}"
        );
    }

    #[test]
    fn a_turn_that_runs_past_the_interval_is_given_as_long_again_from_then() {
        // codex's rule: on the first request at least that long after the
        // turn began or was last given more. However many were missed in a
        // long sleep, there is one, from now.
        let mut deadline = TurnDeadline::opening(&budgeted(RECORD), AT_NINE).expect("a budget");
        NOW.set(NINE + 12 * HOUR - 1);
        assert_eq!(deadline.renewed(), None);
        NOW.set(NINE + 31 * HOUR);
        let note = deadline.renewed().expect("due");
        assert!(
            note.contains("It is now Sunday 2027-01-03 00:00:00"),
            "{note}"
        );
        assert!(
            note.contains("is Monday 2027-01-04 00:00:00 +08:00. This replaces"),
            "{note}"
        );
        assert_eq!(deadline.renewed(), None, "counted from that one");
        NOW.set(NINE + 43 * HOUR);
        assert!(deadline.renewed().is_some());
    }

    #[test]
    fn a_deadline_without_an_interval_stands_for_the_whole_turn() {
        let mut record = budgeted(RECORD);
        record.budget.as_mut().unwrap().renewed_after = None;
        let mut deadline = TurnDeadline::opening(&record, AT_NINE).expect("a budget");
        NOW.set(NINE + 1_000 * HOUR);
        assert_eq!(deadline.renewed(), None);
    }

    #[test]
    fn a_deadline_said_again_is_the_same_one_at_another_time() {
        // What a turn is told once a summary took the note it opened on.
        let told = TurnDeadline::opening(&budgeted(RECORD), AT_NINE)
            .and_then(|deadline| deadline.note(true))
            .expect("a budget");
        NOW.set(NINE + 2 * HOUR);
        let again = said_again(&told, AT_NINE);
        assert!(
            again.contains("It is now Friday 2027-01-01 19:00:00"),
            "{again}"
        );
        assert!(
            again.contains("The task deadline is Saturday 2027-01-02 17:00:00 +08:00."),
            "{again}"
        );
        assert!(!again.contains("2027-01-01 17:00:00"), "{again}");
    }
}
