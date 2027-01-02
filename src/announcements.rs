//! Announcements — what the maintainer has to say to everyone, and what a
//! user answers (`docs/distribution/announcements.md`).
//!
//! This module is the pure half: the feed the collector serves
//! ([`parse_feed`]), who an announcement is for ([`Announcement::is_for`]),
//! the per-user `announcements.json` that remembers what is live and what
//! became of it ([`AnnouncementsFile`]), and the answer on the wire
//! ([`Answer`], the *whole* body, pinned by a test). No clock, no entropy and
//! no filesystem: the boundary (`tui::announcements`) reads the UTC date,
//! draws the random bytes and does the read-modify-write over the file. The
//! two requests, [`fetch_feed`] and [`send_answer`], are what its worker
//! threads call.
//!
//! The collector is a server on the internet whose words are drawn on a
//! terminal, so everything it says passes one gate (`Announcement::clean`)
//! whether it came from the network or from the file.

use std::collections::HashSet;
use std::fmt;
use std::io::Read as _;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;

use crate::telemetry::Platform;
use crate::thread_title::plain_line;
use crate::update::parse_version;

/// The file's name under the config home: `{config_home}/announcements.json`,
/// per user like `telemetry.json` (`docs/config/per-directory-state.md`).
pub const ANNOUNCEMENTS_FILE_NAME: &str = "announcements.json";

/// The app's own on/off switch for a run (`0`/`false`/`no`/`off` = off).
/// Seeds the `/settings` row; never written back.
pub const ANNOUNCEMENTS_ENV: &str = "ALTER_ZERO_ANNOUNCEMENTS";

/// The shape of the feed and of an answer, sent as `v` by both sides.
const WIRE_VERSION: u32 = 1;

/// How many different days an announcement's line is up before the app stops
/// showing it: someone who saw it on three days and never opened it has
/// answered. `/announcements` still has it while it is live.
pub const SHOWN_DAYS_MAX: usize = 3;

/// The longest answer in characters, as the collector takes it.
pub const ANSWER_TEXT_MAX: usize = 2000;

/// How many random bytes a response id is made of, hex on the wire.
pub const RESPONSE_ID_BYTES: usize = 16;

// What a page takes, as the website's form holds its writer to
// (`telemetry/src/announcements.js`).
const TITLE_MAX: usize = 120;
const BODY_MAX: usize = 1000;
const LINK_MAX: usize = 300;
const OPTION_MAX: usize = 80;
const OPTIONS: std::ops::RangeInclusive<usize> = 2..=8;
const ID_LEN: usize = 12;
/// The most announcements one feed is read for.
const FEED_MAX: usize = 10;
/// The most bytes of one: ten at every cap are a third of it.
const FEED_MAX_BYTES: u64 = 256 * 1024;
/// The most records the file keeps.
const RECORDS_MAX: usize = 50;

/// What an announcement asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnouncementKind {
    /// Nothing: news, to be read.
    Note,
    /// A yes or a no.
    YesNo,
    /// One of its answers, or several.
    Poll,
    /// Words.
    Text,
}

/// One thing the maintainer has to say, as it may be drawn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Announcement {
    pub id: String,
    pub kind: AnnouncementKind,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub body: String,
    /// A whole `https` address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// A poll's answers, or a yes or no's two.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// Whether several answers of a poll can be picked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub multiple: bool,
    /// Whether a poll takes an answer in the user's own words.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub other: bool,
    /// Whether words can be added to it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub comment: bool,
    /// The systems it is for, as `std::env::consts::OS` names them; none is
    /// all of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub systems: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_version: Option<String>,
    /// The last UTC day it is shown, `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closes_on: Option<String>,
}

impl Announcement {
    /// Whether it asks something, which a note doesn't.
    #[must_use]
    pub fn asks(&self) -> bool {
        self.kind != AnnouncementKind::Note
    }

    /// How many rows there are to choose from, `something else` among them.
    #[must_use]
    pub fn choices(&self) -> usize {
        self.options.len() + usize::from(self.other)
    }

    /// Whether choosing row `at` takes the user's own words: it is the one
    /// past the listed answers.
    #[must_use]
    pub fn is_other(&self, at: usize) -> bool {
        self.other && at == self.options.len()
    }

    /// Whether words can be sent with it at all.
    #[must_use]
    pub fn takes_words(&self) -> bool {
        self.comment || self.other || self.kind == AnnouncementKind::Text
    }

    /// Whether it is for an install on `os` running `version`. Decided here
    /// rather than by the collector, which serves everyone the same feed and
    /// so never learns who was shown what.
    #[must_use]
    pub fn is_for(&self, os: &str, version: &str) -> bool {
        let version = parse_version(version);
        let holds = |bound: &Option<String>, fits: fn(std::cmp::Ordering) -> bool| {
            bound
                .as_deref()
                .is_none_or(|bound| match (&version, parse_version(bound)) {
                    (Some(version), Some(bound)) => fits(version.cmp(&bound)),
                    _ => false,
                })
        };
        (self.systems.is_empty() || self.systems.iter().any(|system| system == os))
            && holds(&self.min_version, std::cmp::Ordering::is_ge)
            && holds(&self.max_version, std::cmp::Ordering::is_le)
    }

    /// Whether its last day isn't over on `today` (UTC, `YYYY-MM-DD`).
    #[must_use]
    pub fn is_open(&self, today: &str) -> bool {
        self.closes_on.as_deref().is_none_or(|last| last >= today)
    }

    /// The gate: what it says made safe to draw and no longer than a page
    /// takes, or `None` for one this version can't show as it was meant.
    fn clean(mut self) -> Option<Self> {
        let id = self.id.as_bytes();
        if id.len() != ID_LEN
            || !id
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        {
            return None;
        }
        self.title = first_chars(&plain_line(&self.title), TITLE_MAX);
        if self.title.is_empty() {
            return None;
        }
        self.body = first_chars(&plain_text(&self.body), BODY_MAX);
        self.link = match self.link {
            Some(link) => Some(plain_link(&link)?),
            None => None,
        };
        let poll = self.kind == AnnouncementKind::Poll;
        self.options = match self.kind {
            AnnouncementKind::Poll => self
                .options
                .iter()
                .map(|option| first_chars(&plain_line(option), OPTION_MAX))
                .collect(),
            // `y` and `n` are its keys, so these are its words.
            AnnouncementKind::YesNo => vec!["Yes".to_string(), "No".to_string()],
            AnnouncementKind::Note | AnnouncementKind::Text => Vec::new(),
        };
        if poll
            && (!OPTIONS.contains(&self.options.len()) || self.options.iter().any(String::is_empty))
        {
            return None;
        }
        self.multiple &= poll;
        self.other &= poll;
        // A reply is words already.
        self.comment &= self.kind != AnnouncementKind::Text;
        self.closes_on = self.closes_on.filter(|day| parts_of_day(day).is_some());
        Some(self)
    }
}

/// Untrusted text of several lines as it may be painted: each line plain, and
/// never two blank ones together.
fn plain_text(raw: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in raw.split('\n').map(plain_line) {
        if !line.is_empty() || lines.last().is_some_and(|last| !last.is_empty()) {
            lines.push(line);
        }
    }
    lines.join("\n").trim_end().to_string()
}

/// `raw` as the address it opens, if that is a whole `https` one: a host in
/// another alphabet in its `xn--` spelling, and none with a name before an
/// `@`, which only ever hides the host.
fn plain_link(raw: &str) -> Option<String> {
    let url = url::Url::parse(raw).ok()?;
    let sound = url.scheme() == "https"
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.as_str().chars().count() <= LINK_MAX;
    sound.then(|| url.into())
}

fn first_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The month, from 0, and the day of a `YYYY-MM-DD`.
fn parts_of_day(day: &str) -> Option<(usize, u8)> {
    let digits = day.bytes().enumerate().all(|(at, b)| match at {
        4 | 7 => b == b'-',
        _ => b.is_ascii_digit(),
    });
    if day.len() != 10 || !digits {
        return None;
    }
    let month = day[5..7].parse::<usize>().ok()?.checked_sub(1)?;
    let number = day[8..].parse().ok()?;
    (month < MONTHS.len() && (1..=31).contains(&number)).then_some((month, number))
}

/// A `YYYY-MM-DD` as a page says it: `Jan 9`.
#[must_use]
pub fn day_label(day: &str) -> String {
    parts_of_day(day).map_or_else(
        || day.to_string(),
        |(month, number)| format!("{} {number}", MONTHS[month]),
    )
}

/// Read the feed: the announcements this version can show, newest first as
/// they were served. One it can't is left out alone. `None` for a body that
/// is no feed at all — a captive portal answers `200` too — which must not
/// pass for an empty one.
#[must_use]
pub fn parse_feed(body: &str) -> Option<Vec<Announcement>> {
    #[derive(Deserialize)]
    struct Feed {
        v: u32,
        #[serde(deserialize_with = "each_that_reads")]
        announcements: Vec<Announcement>,
    }
    let feed: Feed = serde_json::from_str(body).ok()?;
    (feed.v == WIRE_VERSION).then(|| cleaned(feed.announcements))
}

fn cleaned(said: Vec<Announcement>) -> Vec<Announcement> {
    said.into_iter()
        .filter_map(Announcement::clean)
        .take(FEED_MAX)
        .collect()
}

/// A list without the entries that don't read as one of its kind, so what a
/// later version added costs only itself.
fn each_that_reads<'de, D, T>(from: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let entries: Vec<Box<RawValue>> = Vec::deserialize(from)?;
    Ok(entries
        .iter()
        .filter_map(|entry| serde_json::from_str(entry.get()).ok())
        .collect())
}

/// What became of an announcement on this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// An answer was sent and taken.
    Answered,
    /// The question was put away. Nothing was sent.
    Skipped,
    /// The note was read. Nothing was sent.
    Read,
}

/// What `announcements.json` remembers of one announcement.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub id: String,
    /// The UTC days its line was up, at most [`SHOWN_DAYS_MAX`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shown: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<Outcome>,
    /// The id its answer is sent under: random, drawn for this announcement
    /// alone and never the install id, so a changed answer replaces itself
    /// while nothing ties two answers together
    /// ([`AnnouncementsFile::response_or_mint`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response: Option<String>,
    /// The answer that was sent: the rows, and the words.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<usize>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
}

/// One thing that became of an announcement. The app applies it to the copy
/// it reads and the boundary to the file, so the two can't say different
/// things ([`AnnouncementsFile::apply`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Its line was up on `day`.
    Shown { id: String, day: String },
    /// The user put the question away, or read the note.
    Settled { id: String, outcome: Outcome },
    /// The collector took this answer to it.
    Answered {
        id: String,
        choices: Vec<usize>,
        text: String,
    },
    /// The collector says it is over.
    Closed { id: String },
}

/// What `announcements.json` holds: the switch, the last check, what is live
/// (so a launch can show its line on the first frame) and what became of each.
///
/// Every field is optional on the way in and an entry that doesn't read is
/// left out alone, so neither a hand edit nor a later version's file can turn
/// back on what the user turned off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnnouncementsFile {
    /// The user's standing choice (`/settings` → Announcements).
    pub enabled: bool,
    /// The UTC day (`YYYY-MM-DD`) of the last check that was answered, and
    /// the version that made it ([`Self::should_check`]).
    pub last_check_day: Option<String>,
    pub last_check_version: Option<String>,
    /// The feed as last received, newest first.
    #[serde(deserialize_with = "each_that_reads")]
    pub live: Vec<Announcement>,
    /// One record for each announcement something became of, oldest first.
    #[serde(deserialize_with = "each_that_reads")]
    pub records: Vec<Record>,
}

impl Default for AnnouncementsFile {
    fn default() -> Self {
        Self {
            enabled: true,
            last_check_day: None,
            last_check_version: None,
            live: Vec::new(),
            records: Vec::new(),
        }
    }
}

impl AnnouncementsFile {
    /// Parse the file, best-effort: one that is no such JSON at all is a
    /// fresh one.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut file: Self = serde_json::from_str(text).unwrap_or_default();
        file.live = cleaned(std::mem::take(&mut file.live));
        file
    }

    /// Serialize to pretty JSON for writing back.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// Whether the collector is asked again: once a UTC day, and once more
    /// from a new version, since an announcement can be for one.
    #[must_use]
    pub fn should_check(&self, today: &str, version: &str) -> bool {
        self.last_check_day.as_deref() != Some(today)
            || self.last_check_version.as_deref() != Some(version)
    }

    /// The collector answered on `today`: what is live now is `said`. A
    /// record outlives its announcement, so that one reopened isn't asked
    /// twice; past `RECORDS_MAX` the oldest that isn't live goes first.
    pub fn receive(&mut self, said: Vec<Announcement>, today: &str, version: &str) {
        self.last_check_day = Some(today.to_string());
        self.last_check_version = Some(version.to_string());
        self.live = said;
        let live: HashSet<&str> = self.live.iter().map(|one| one.id.as_str()).collect();
        let mut over = self.records.len().saturating_sub(RECORDS_MAX);
        self.records.retain(|record| {
            let goes = over > 0 && !live.contains(record.id.as_str());
            over -= usize::from(goes);
            !goes
        });
    }

    /// Write `change` down.
    pub fn apply(&mut self, change: &Change) {
        match change {
            Change::Shown { id, day } => self.record_shown(id, day),
            Change::Settled { id, outcome } => self.settle(id, *outcome),
            Change::Answered { id, choices, text } => self.answer(id, choices, text),
            Change::Closed { id } => self.close(id),
        }
    }

    /// The collector says `id` is over.
    fn close(&mut self, id: &str) {
        self.live.retain(|one| one.id != id);
    }

    /// What is remembered of `id`.
    #[must_use]
    pub fn record(&self, id: &str) -> Option<&Record> {
        self.records.iter().find(|record| record.id == id)
    }

    fn record_mut(&mut self, id: &str) -> &mut Record {
        let at = self
            .records
            .iter()
            .position(|record| record.id == id)
            .unwrap_or_else(|| {
                self.records.push(Record {
                    id: id.to_string(),
                    ..Record::default()
                });
                self.records.len() - 1
            });
        &mut self.records[at]
    }

    /// Whether the user has yet to deal with `id`.
    #[must_use]
    pub fn is_waiting(&self, id: &str) -> bool {
        self.record(id)
            .is_none_or(|record| record.outcome.is_none())
    }

    /// Whether `id` may have its line up on `today`: it is still waiting, and
    /// this is one of its first [`SHOWN_DAYS_MAX`] days.
    #[must_use]
    pub fn line_due(&self, id: &str, today: &str) -> bool {
        self.is_waiting(id)
            && self.record(id).is_none_or(|record| {
                record.shown.len() < SHOWN_DAYS_MAX || record.shown.iter().any(|day| day == today)
            })
    }

    /// The line of `id` was up on `today`.
    fn record_shown(&mut self, id: &str, today: &str) {
        if self.line_due(id, today) {
            let shown = &mut self.record_mut(id).shown;
            if shown.iter().all(|day| day != today) {
                shown.push(today.to_string());
            }
        }
    }

    /// The user dealt with `id` without an answer. One they had answered
    /// before stays answered.
    fn settle(&mut self, id: &str, outcome: Outcome) {
        let record = self.record_mut(id);
        if record.outcome != Some(Outcome::Answered) {
            record.outcome = Some(outcome);
        }
    }

    /// The collector took this answer to `id`.
    fn answer(&mut self, id: &str, choices: &[usize], text: &str) {
        let record = self.record_mut(id);
        record.outcome = Some(Outcome::Answered);
        record.choices = choices.to_vec();
        record.text = text.to_string();
    }

    /// The id an answer to `id` is sent under, drawn from `random` the first
    /// time. Kept before the answer goes, so a try whose reply was lost is
    /// sent again as the same answer.
    pub fn response_or_mint(&mut self, id: &str, random: [u8; RESPONSE_ID_BYTES]) -> String {
        self.record_mut(id)
            .response
            .get_or_insert_with(|| random.iter().map(|b| format!("{b:02x}")).collect())
            .clone()
    }
}

/// The body of an answer, **all** of it: which announcement, under which
/// response id, what was picked and written, and the platform a ping names.
/// The collector adds the country the connection came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Answer {
    v: u32,
    announcement: String,
    response: String,
    /// Rows from 0, [`Announcement::is_other`]'s included.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    choices: Vec<usize>,
    #[serde(skip_serializing_if = "String::is_empty")]
    text: String,
    #[serde(flatten)]
    platform: Platform,
}

impl Answer {
    #[must_use]
    pub fn new(
        announcement: &str,
        response: &str,
        choices: &[usize],
        text: &str,
        platform: Platform,
    ) -> Self {
        Self {
            v: WIRE_VERSION,
            announcement: announcement.to_string(),
            response: response.to_string(),
            choices: choices.to_vec(),
            text: text.trim().to_string(),
            platform,
        }
    }

    /// The request body.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string())
    }
}

/// Why an answer wasn't taken, worded to follow `Couldn't send it: `.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerError {
    /// The maintainer closed or deleted the announcement.
    Closed,
    /// The network this came from is over the collector's limit.
    Busy,
    /// Any other answer than a yes.
    Refused(u16),
    /// No answer at all.
    Unreachable,
}

impl fmt::Display for AnswerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed => f.write_str("it has closed"),
            Self::Busy => f.write_str("too many answers from this network, try again in a minute"),
            Self::Refused(status) => write!(f, "the server answered {status}"),
            Self::Unreachable => f.write_str("no connection to the server"),
        }
    }
}

/// What the collector's `status` says of an answer.
///
/// # Errors
/// Any status but a `2xx`.
pub const fn answer_verdict(status: u16) -> Result<(), AnswerError> {
    match status {
        200..=299 => Ok(()),
        404 | 410 => Err(AnswerError::Closed),
        429 => Err(AnswerError::Busy),
        _ => Err(AnswerError::Refused(status)),
    }
}

/// Where the feed is, beside the ping at `ping`: a fork's collector or a
/// test's stand-in serves the three together. `None` for an endpoint of
/// another shape, which has nothing to ask.
#[must_use]
pub fn feed_url(ping: &str) -> Option<String> {
    beside(ping, "announcements")
}

/// Where answers go ([`feed_url`]'s rule).
#[must_use]
pub fn answers_url(ping: &str) -> Option<String> {
    beside(ping, "answers")
}

fn beside(ping: &str, route: &str) -> Option<String> {
    let base = ping.trim_end_matches('/').strip_suffix("/ping")?;
    Some(format!("{base}/{route}"))
}

/// Ask the collector what is live. The request names nothing but the version
/// that every request of the app's names ([`crate::telemetry::user_agent`]).
///
/// # Errors
/// The transport error, a non-`2xx` status, or a body that is no feed.
pub fn fetch_feed(url: &str, version: &str) -> Result<Vec<Announcement>, String> {
    let client =
        crate::llm::http_client(crate::llm::openai::NET_OP_TIMEOUT).map_err(|e| e.to_string())?;
    let response = client
        .get(url)
        .header("user-agent", crate::telemetry::user_agent(version))
        .send()
        .map_err(|e| e.to_string())?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("{url} answered {status}"));
    }
    let mut body = String::new();
    response
        .take(FEED_MAX_BYTES)
        .read_to_string(&mut body)
        .map_err(|e| e.to_string())?;
    parse_feed(&body).ok_or_else(|| format!("{url} served no feed"))
}

/// Send one answer.
///
/// # Errors
/// Why the collector didn't take it ([`AnswerError`]).
pub fn send_answer(url: &str, answer: &Answer) -> Result<(), AnswerError> {
    let client = crate::llm::http_client(crate::llm::openai::NET_OP_TIMEOUT)
        .map_err(|_| AnswerError::Unreachable)?;
    let response = client
        .post(url)
        .header("content-type", "application/json")
        .header(
            "user-agent",
            crate::telemetry::user_agent(&answer.platform.version),
        )
        .body(answer.to_json())
        .send()
        .map_err(|_| AnswerError::Unreachable)?;
    answer_verdict(response.status().as_u16())
}

#[cfg(test)]
mod tests;
