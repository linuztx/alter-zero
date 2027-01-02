//! Announcements: what the author tells or asks everyone, and the answers
//! people choose to send back (`docs/distribution/announcements.md`).
//!
//! This module is the pure half, [`crate::telemetry`]'s shape: what an
//! [`Announcement`] may hold once it is read ([`parse_feed`]), the
//! `announcements.json` format ([`AnnouncementsFile`]) with what was
//! answered or put away, and the wire body of an [`Answer`]. The boundary
//! (`tui::announcements`) owns the clock, the entropy, the file and the two
//! requests, which are the impure functions here ([`fetch_feed`],
//! [`send_answer`]).
//!
//! Two promises shape it. Reading announcements says nothing about the
//! reader: the request carries the app's version in its `User-Agent`, as the
//! update check's does, and who an announcement is for is decided here, not
//! by the collector. And an answer is its own: it goes under an id drawn for
//! that one announcement, never the install id, so nothing ties it to the
//! daily pings or to another answer.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;

use crate::telemetry::INSTALL_ID_BYTES;

/// The file's name under the config home.
pub const ANNOUNCEMENTS_FILE_NAME: &str = "announcements.json";

/// The on/off switch for a run, in the grammar every `ALTER_ZERO_*` flag
/// uses. Seeds the `/settings` row; never written back.
pub const ANNOUNCEMENTS_ENV: &str = "ALTER_ZERO_ANNOUNCEMENTS";

/// Overrides [`DEFAULT_COLLECTOR`] for a run: a fork's own collector, or the
/// smoke suite's stub.
pub const COLLECTOR_ENV: &str = "ALTER_ZERO_ANNOUNCEMENTS_URL";

/// Where announcements are read and answered: the collector in `telemetry/`.
pub const DEFAULT_COLLECTOR: &str = "https://alter-zero-telemetry.linuztx.workers.dev";

/// The shape of an [`Answer`]'s body, sent as `v`.
pub const ANSWER_VERSION: u32 = 1;

/// What the collector publishes at most, and what is read at most: a feed
/// that says more came from somewhere else.
pub const MAX_TITLE_CHARS: usize = 120;
/// The most characters an announcement's details run to.
pub const MAX_BODY_CHARS: usize = 600;
/// The most characters one choice runs to.
pub const MAX_OPTION_CHARS: usize = 80;
/// The most choices a poll has, one digit each.
pub const MAX_OPTIONS: usize = 8;
/// The most characters a written reply runs to.
pub const MAX_REPLY_CHARS: usize = 2000;
/// The most announcements read from one feed.
pub const MAX_LIVE: usize = 5;
/// The most bytes read of a feed.
const MAX_FEED_BYTES: u64 = 64 * 1024;
/// How many announcements the file remembers having shown.
const MAX_SEEN: usize = 50;

/// What an announcement asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnouncementKind {
    /// Nothing: it only says something.
    Notice,
    /// Yes or no.
    YesNo,
    /// One of its choices.
    Choice,
    /// Any of its choices.
    Choices,
    /// One of five.
    Rating,
    /// A written reply.
    Text,
}

/// One announcement, as the collector hands it out and the file keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Announcement {
    /// The collector's id for it: 16 hex characters.
    pub id: String,
    /// What it asks for.
    pub kind: AnnouncementKind,
    /// The question, or the headline.
    pub title: String,
    /// The details under it; empty for none.
    #[serde(default)]
    pub body: String,
    /// The choices an answer's picks count into.
    #[serde(default)]
    pub options: Vec<String>,
    /// Whether it takes a written reply.
    #[serde(default)]
    pub reply: bool,
    /// The systems it is for (`std::env::consts::OS`); empty for all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub os: Vec<String>,
    /// The oldest app version it is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_version: Option<String>,
    /// The last UTC day it shows (`YYYY-MM-DD`).
    pub ends: String,
}

impl Announcement {
    /// The announcement as the screen may have it: one line of title, what a
    /// terminal acts on or a reader can't see taken out, and nothing past the
    /// limits. `None` for one this build can't show or answer.
    fn tidied(mut self) -> Option<Self> {
        let sized = |text: &str, max: usize| (1..=max).contains(&text.chars().count());
        self.title = visible(&self.title).replace('\n', " ").trim().to_string();
        self.body = visible(&self.body).trim().to_string();
        for option in &mut self.options {
            *option = visible(option).replace('\n', " ").trim().to_string();
        }
        let choices = match self.kind {
            AnnouncementKind::Notice | AnnouncementKind::Text => 0..=0,
            AnnouncementKind::YesNo => 2..=2,
            AnnouncementKind::Rating => 5..=5,
            AnnouncementKind::Choice | AnnouncementKind::Choices => 2..=MAX_OPTIONS,
        };
        let id = self.id.len() == 16 && self.id.bytes().all(|b| b.is_ascii_hexdigit());
        let day = self.ends.len() == 10
            && self.ends.bytes().enumerate().all(|(i, b)| {
                if i == 4 || i == 7 {
                    b == b'-'
                } else {
                    b.is_ascii_digit()
                }
            });
        let fits = id
            && day
            && sized(&self.title, MAX_TITLE_CHARS)
            && self.body.chars().count() <= MAX_BODY_CHARS
            && choices.contains(&self.options.len())
            && self
                .options
                .iter()
                .all(|option| sized(option, MAX_OPTION_CHARS));
        // A question whose only answer is a written one takes one, whatever
        // the feed says; a notice takes none.
        match self.kind {
            AnnouncementKind::Text => self.reply = true,
            AnnouncementKind::Notice => self.reply = false,
            _ => {}
        }
        fits.then_some(self)
    }

    /// Whether it is for this install on `today` (a UTC `YYYY-MM-DD`).
    #[must_use]
    pub fn is_for(&self, today: &str, version: &str, os: &str) -> bool {
        self.ends.as_str() >= today
            && (self.os.is_empty() || self.os.iter().any(|name| name == os))
            && self
                .min_version
                .as_deref()
                .is_none_or(|oldest| !crate::update::is_newer(version, oldest))
    }

    /// Whether it asks anything.
    #[must_use]
    pub fn asks(&self) -> bool {
        self.kind != AnnouncementKind::Notice
    }
}

/// `text` without what a terminal would act on or a reader can't see: control
/// characters but a newline, and the marks that hide or reorder the text
/// around them. The collector refuses to publish one; a feed from anywhere
/// else is still only ever text on the screen.
fn visible(text: &str) -> String {
    text.chars()
        .filter(|&c| {
            c == '\n'
                || !(c.is_control()
                    || matches!(c,
                        '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
                        | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
                        | '\u{e0000}'..='\u{e0fff}'))
        })
        .collect()
}

/// A list read one entry at a time, keeping those this build can read: an
/// announcement of a kind it has never heard of costs itself, not the list,
/// and in the file not the switch beside it.
fn readable<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<Announcement>, D::Error> {
    let entries = Vec::<Box<RawValue>>::deserialize(de)?;
    Ok(entries
        .iter()
        .filter_map(|entry| serde_json::from_str::<Announcement>(entry.get()).ok())
        .filter_map(Announcement::tidied)
        .take(MAX_LIVE)
        .collect())
}

/// The announcements in a `GET /v1/announcements` body, those this build can
/// show. `None` for a body that is no feed at all.
#[must_use]
pub fn parse_feed(body: &str) -> Option<Vec<Announcement>> {
    #[derive(Deserialize)]
    struct Feed {
        #[serde(deserialize_with = "readable")]
        announcements: Vec<Announcement>,
    }
    serde_json::from_str::<Feed>(body)
        .ok()
        .map(|feed| feed.announcements)
}

/// What became of an announcement here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Seen {
    id: String,
    /// Put away, or a notice that was read: the line above the box is done.
    hidden: bool,
    answered: bool,
    /// The id the answer went, or will go, under.
    reply_id: Option<String>,
}

/// An announcement and what became of it, as the app lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The announcement.
    pub announcement: Announcement,
    /// Put away, or read.
    pub hidden: bool,
    /// Answered, which a second answer changes.
    pub answered: bool,
}

/// What `announcements.json` holds.
///
/// Every field is optional on the way in ([`Self::parse`]), so an old,
/// partial or hand-edited file costs at most a question asked again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnnouncementsFile {
    /// The user's standing choice (`/settings` → Announcements).
    pub enabled: bool,
    /// The UTC day of the last request, whatever came of it.
    pub last_check_day: Option<String>,
    /// The announcements the last one brought.
    #[serde(deserialize_with = "readable")]
    live: Vec<Announcement>,
    seen: Vec<Seen>,
}

impl Default for AnnouncementsFile {
    fn default() -> Self {
        Self {
            enabled: true,
            last_check_day: None,
            live: Vec::new(),
            seen: Vec::new(),
        }
    }
}

impl AnnouncementsFile {
    /// Parse an `announcements.json` body, best-effort.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    /// Serialize to pretty JSON for writing back.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// Whether today's request is still to go.
    #[must_use]
    pub fn should_check(&self, today: &str) -> bool {
        self.last_check_day.as_deref() != Some(today)
    }

    /// Keep what a request brought.
    pub fn record_feed(&mut self, live: Vec<Announcement>) {
        self.live = live;
    }

    /// The announcements for this install on `today`, newest first as the
    /// collector lists them.
    #[must_use]
    pub fn listed(&self, today: &str, version: &str, os: &str) -> Vec<Listed> {
        self.live
            .iter()
            .filter(|announcement| announcement.is_for(today, version, os))
            .map(|announcement| {
                let seen = self.seen.iter().find(|seen| seen.id == announcement.id);
                Listed {
                    announcement: announcement.clone(),
                    hidden: seen.is_some_and(|seen| seen.hidden),
                    answered: seen.is_some_and(|seen| seen.answered),
                }
            })
            .collect()
    }

    /// What is kept of the announcement `id`, made when there is nothing.
    /// The oldest goes once [`MAX_SEEN`] are kept: it ended long ago.
    fn seen_mut(&mut self, id: &str) -> &mut Seen {
        let at = self
            .seen
            .iter()
            .position(|seen| seen.id == id)
            .unwrap_or_else(|| {
                if self.seen.len() >= MAX_SEEN {
                    self.seen.remove(0);
                }
                self.seen.push(Seen {
                    id: id.to_string(),
                    ..Seen::default()
                });
                self.seen.len() - 1
            });
        &mut self.seen[at]
    }

    /// Put the announcement `id` away, or note a notice as read.
    pub fn hide(&mut self, id: &str) {
        self.seen_mut(id).hidden = true;
    }

    /// Note that the collector took an answer to `id`.
    pub fn record_answer(&mut self, id: &str) {
        self.seen_mut(id).answered = true;
    }

    /// The id this install answers `id` under, drawn from `random` the first
    /// time. It is kept, so an answer sent again (its reply was lost, or the
    /// user changed their mind) replaces the first rather than counting twice.
    pub fn reply_id_or_mint(&mut self, id: &str, random: [u8; INSTALL_ID_BYTES]) -> String {
        let seen = self.seen_mut(id);
        match &seen.reply_id {
            Some(kept) if crate::telemetry::is_valid_install_id(kept) => kept.clone(),
            _ => seen
                .reply_id
                .insert(random.iter().map(|b| format!("{b:02x}")).collect())
                .clone(),
        }
    }
}

/// The body of an answer: **all** of it. What was picked and written, and the
/// platform a daily ping names; the country is the collector's to see, as it
/// is for a ping. `an_answer_carries_exactly_these_fields` pins it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Answer {
    /// [`ANSWER_VERSION`].
    pub v: u32,
    /// The [`Announcement::id`] it answers.
    pub announcement: String,
    /// [`AnnouncementsFile::reply_id_or_mint`].
    pub id: String,
    /// The choices picked, by their place in [`Announcement::options`].
    pub picks: Vec<usize>,
    /// The written reply; left out when there is none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// `CARGO_PKG_VERSION`.
    pub version: String,
    /// `std::env::consts::OS`.
    pub os: String,
    /// `std::env::consts::ARCH`.
    pub arch: String,
    /// [`crate::telemetry::Ping::distro`]'s value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distro: Option<String>,
    /// [`crate::telemetry::Ping::os_version`]'s value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub os_version: Option<String>,
}

/// What the environment says about announcements for this run, from the raw
/// value of [`ANNOUNCEMENTS_ENV`]; `None` defers to the file.
#[must_use]
pub fn enabled_by_env(value: Option<&str>) -> Option<bool> {
    crate::update::enabled_by_env(value)
}

/// Ask `collector` for what is live: the boundary function the worker thread
/// calls. Nothing rides the request but the app's version.
///
/// # Errors
/// The transport error, a status that is no success, or a body that is no
/// feed, as text. The caller drops it: there is nothing to act on.
pub fn fetch_feed(collector: &str, version: &str) -> Result<Vec<Announcement>, String> {
    use std::io::Read;
    let client =
        crate::llm::http_client(crate::llm::openai::NET_OP_TIMEOUT).map_err(|e| e.to_string())?;
    let response = client
        .get(format!("{collector}/v1/announcements"))
        .header("user-agent", crate::telemetry::user_agent(version))
        .send()
        .map_err(|e| e.to_string())?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("collector answered {status}"));
    }
    let mut body = String::new();
    response
        .take(MAX_FEED_BYTES)
        .read_to_string(&mut body)
        .map_err(|e| e.to_string())?;
    parse_feed(&body).ok_or_else(|| "collector answered no feed".to_string())
}

/// Send one answer.
///
/// # Errors
/// Why it didn't go, in words for the page it came from, which keeps it.
pub fn send_answer(collector: &str, answer: &Answer) -> Result<(), String> {
    let offline = |_| "the network didn't answer".to_string();
    let response = crate::llm::http_client(crate::llm::openai::NET_OP_TIMEOUT)
        .map_err(|e| e.to_string())?
        .post(format!("{collector}/v1/answers"))
        .header("content-type", "application/json")
        .header("user-agent", crate::telemetry::user_agent(&answer.version))
        .body(serde_json::to_string(answer).map_err(|e| e.to_string())?)
        .send()
        .map_err(offline)?;
    refusal(response.status().as_u16()).map_or(Ok(()), Err)
}

/// Why an answer the collector replied `status` to didn't go; `None` for one
/// that did.
fn refusal(status: u16) -> Option<String> {
    Some(match status {
        200..=299 => return None,
        404 | 410 => "the question is closed".to_string(),
        429 => "too many answers from your network, try again in a minute".to_string(),
        _ => format!("the server answered {status}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdef";
    const TODAY: &str = "2027-01-02";

    fn feed(entries: &str) -> Vec<Announcement> {
        parse_feed(&format!("{{\"announcements\":[{entries}]}}")).expect("a feed")
    }

    fn poll(extra: &str) -> String {
        format!(
            r#"{{"id":"{ID}","kind":"yes_no","title":"Ship it?","body":"Either way.","options":["Yes","No"],"reply":true,"ends":"2027-01-16"{extra}}}"#
        )
    }

    fn kept(entries: &str) -> AnnouncementsFile {
        let mut file = AnnouncementsFile::default();
        file.record_feed(feed(entries));
        file
    }

    #[test]
    fn a_feed_reads_into_what_the_page_shows() {
        let live = feed(&poll(r#","os":["linux"],"min_version":"0.26.0""#));
        assert_eq!(
            live,
            [Announcement {
                id: ID.to_string(),
                kind: AnnouncementKind::YesNo,
                title: "Ship it?".to_string(),
                body: "Either way.".to_string(),
                options: vec!["Yes".to_string(), "No".to_string()],
                reply: true,
                os: vec!["linux".to_string()],
                min_version: Some("0.26.0".to_string()),
                ends: "2027-01-16".to_string(),
            }]
        );
        for junk in ["", "{}", "[]", "<html>", r#"{"announcements":7}"#] {
            assert_eq!(parse_feed(junk), None, "{junk:?}");
        }
    }

    #[test]
    fn one_this_build_cannot_show_costs_itself_and_not_the_rest() {
        let strange = [
            r#"{"id":"0123456789abcdef","kind":"raffle","title":"Win","ends":"2027-01-16"}"#,
            r#"{"id":"../../etc","kind":"notice","title":"Hi","ends":"2027-01-16"}"#,
            r#"{"id":"0123456789abcdef","kind":"notice","title":"","ends":"2027-01-16"}"#,
            r#"{"id":"0123456789abcdef","kind":"notice","title":"Hi","ends":"soon"}"#,
            r#"{"id":"0123456789abcdef","kind":"choice","title":"Pick","options":["One"],"ends":"2027-01-16"}"#,
            r#"{"id":"0123456789abcdef","kind":"rating","title":"Rate","options":["1","2"],"ends":"2027-01-16"}"#,
            "7",
        ];
        for entry in strange {
            assert_eq!(feed(entry), [], "{entry}");
            assert_eq!(feed(&format!("{entry},{}", poll(""))).len(), 1, "{entry}");
        }
        let long = "x".repeat(MAX_TITLE_CHARS + 1);
        assert_eq!(
            feed(&format!(
                r#"{{"id":"{ID}","kind":"notice","title":"{long}","ends":"2027-01-16"}}"#
            )),
            []
        );
        let many = vec![poll(""); MAX_LIVE + 3].join(",");
        assert_eq!(feed(&many).len(), MAX_LIVE);
    }

    #[test]
    fn nothing_a_terminal_acts_on_reaches_the_screen() {
        let live = feed(
            r#"{"id":"0123456789abcdef","kind":"choice","title":"A\u001b[2Jb\nc","body":"one\n\u202etwo\u0007","options":["x\ny","z\u200b"],"ends":"2027-01-16"}"#,
        );
        assert_eq!(live[0].title, "A[2Jb c");
        assert_eq!(live[0].body, "one\ntwo");
        assert_eq!(live[0].options, ["x y", "z"]);
    }

    #[test]
    fn who_it_is_for_is_decided_here() {
        let one = &feed(&poll(r#","os":["macos","linux"],"min_version":"0.26.0""#))[0];
        assert!(one.is_for(TODAY, "0.26.0", "linux"));
        assert!(one.is_for("2027-01-16", "0.27.1", "macos"), "its last day");
        assert!(!one.is_for("2027-01-17", "0.26.0", "linux"), "over");
        assert!(!one.is_for(TODAY, "0.25.9", "linux"), "too old a build");
        assert!(!one.is_for(TODAY, "0.26.0", "windows"));
        let all = &feed(&poll(""))[0];
        assert!(all.is_for(TODAY, "0.1.0", "freebsd"));
    }

    #[test]
    fn the_file_keeps_the_switch_whatever_else_it_holds() {
        for text in ["", "{", "[]", "null"] {
            assert_eq!(AnnouncementsFile::parse(text), AnnouncementsFile::default());
        }
        assert!(AnnouncementsFile::default().enabled);
        // A newer build's kind in the list must not turn it back on.
        let newer = AnnouncementsFile::parse(
            r#"{"enabled":false,"last_check_day":"2027-01-02","live":[{"kind":"raffle"}]}"#,
        );
        assert!(!newer.enabled);
        assert!(!newer.should_check(TODAY));
        assert!(newer.should_check("2027-01-03"));

        let mut file = kept(&poll(""));
        file.hide(ID);
        file.record_answer(ID);
        file.reply_id_or_mint(ID, [7; INSTALL_ID_BYTES]);
        assert_eq!(AnnouncementsFile::parse(&file.to_json()), file);
    }

    #[test]
    fn what_became_of_one_is_kept_by_its_id() {
        let mut file = kept(&poll(""));
        let state = |file: &AnnouncementsFile| {
            let listed = file.listed(TODAY, "0.26.0", "linux");
            (listed[0].hidden, listed[0].answered)
        };
        assert_eq!(state(&file), (false, false));
        file.hide(ID);
        assert_eq!(state(&file), (true, false));
        file.record_answer(ID);
        assert_eq!(state(&file), (true, true));
        // The next day's feed lists it again and it stays answered.
        file.record_feed(feed(&poll("")));
        assert_eq!(state(&file), (true, true));
        assert_eq!(file.listed("2027-02-01", "0.26.0", "linux"), []);
    }

    #[test]
    fn what_is_kept_of_old_ones_is_bounded() {
        let mut file = AnnouncementsFile::default();
        for n in 0..MAX_SEEN + 5 {
            file.hide(&format!("{n:016x}"));
        }
        assert_eq!(file.seen.len(), MAX_SEEN);
        assert!(
            file.seen
                .iter()
                .all(|seen| seen.id != format!("{:016x}", 0))
        );
    }

    #[test]
    fn an_answer_goes_under_one_id_of_its_own() {
        let mut file = AnnouncementsFile::default();
        let first = file.reply_id_or_mint(ID, [0xab; INSTALL_ID_BYTES]);
        assert_eq!(first, "ab".repeat(INSTALL_ID_BYTES));
        assert_eq!(
            file.reply_id_or_mint(ID, [1; INSTALL_ID_BYTES]),
            first,
            "sent again, it replaces"
        );
        let other = file.reply_id_or_mint("fedcba9876543210", [2; INSTALL_ID_BYTES]);
        assert_ne!(other, first, "nothing ties two answers together");
    }

    #[test]
    fn an_answer_carries_exactly_these_fields() {
        let mut answer = Answer {
            v: ANSWER_VERSION,
            announcement: ID.to_string(),
            id: "ab".repeat(INSTALL_ID_BYTES),
            picks: vec![0],
            text: "Only if it's fast".to_string(),
            version: "0.26.0".to_string(),
            os: "linux".to_string(),
            arch: "x86_64".to_string(),
            distro: Some("arch".to_string()),
            os_version: None,
        };
        assert_eq!(
            serde_json::to_string(&answer).unwrap(),
            r#"{"v":1,"announcement":"0123456789abcdef","id":"abababababababababababababababab","picks":[0],"text":"Only if it's fast","version":"0.26.0","os":"linux","arch":"x86_64","distro":"arch"}"#
        );
        answer.text.clear();
        assert!(!serde_json::to_string(&answer).unwrap().contains("text"));
    }

    #[test]
    fn a_refused_answer_says_why() {
        assert_eq!(refusal(204), None);
        assert_eq!(refusal(410).as_deref(), Some("the question is closed"));
        assert!(refusal(429).unwrap().contains("try again"));
        assert!(refusal(500).unwrap().contains("500"));
    }

    #[test]
    fn the_environment_can_turn_them_off_for_a_run() {
        assert_eq!(enabled_by_env(None), None);
        assert_eq!(enabled_by_env(Some("0")), Some(false));
        assert_eq!(enabled_by_env(Some("off")), Some(false));
        assert_eq!(enabled_by_env(Some("1")), Some(true));
    }

    #[test]
    fn the_collector_is_the_one_the_ping_goes_to() {
        assert!(crate::telemetry::DEFAULT_ENDPOINT.starts_with(DEFAULT_COLLECTOR));
        assert!(DEFAULT_COLLECTOR.starts_with("https://"));
    }
}
