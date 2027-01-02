//! Announcements at the boundary (`docs/distribution/announcements.md`): the
//! day's request, the file, and sending an answer — everything
//! `announcements` (the pure half) leaves to the side that can read a clock,
//! draw an id, touch the file and spawn a thread. `tui::update`'s twin, with
//! its rules:
//!
//! - **Nothing happens unless they are on.** No config home, an environment
//!   that forbids them (`ALTER_ZERO_ANNOUNCEMENTS=0`) or the user's own saved
//!   `false` all resolve to `announcements_active() == false` before the file
//!   is read or anything spawned, and the first two make the `/settings` row
//!   *unavailable*. They are not telemetry's to turn off: the request says
//!   nothing about the reader, and an answer is the user's own doing.
//! - **One request a day, whatever happens to it**, after the first frame,
//!   and none from a headless run, which has no box to show a line over.
//! - **The loop writes the file; the workers only report**
//!   ([`AnnouncementsReport`]), so `announcements.json` has one writer thread.

use alter_zero::announcements::{ANSWER_VERSION, Announcement, Answer};
use alter_zero::app::{AnnouncementReply, ToastKind};

use super::workers::{spawn_announcement_answer, spawn_announcements_request};
use super::{Session, config, host};

/// What a worker came back with.
#[derive(Debug)]
pub(crate) enum AnnouncementsReport {
    /// The day's request: what is live now.
    Feed(Vec<Announcement>),
    /// An answer went, or why it didn't.
    Answer {
        announcement: String,
        result: Result<(), String>,
    },
}

/// The toast once an answer is in.
const ANSWER_SENT: &str = "Answer sent — thank you";
/// The toast for one that didn't go when its page is no longer there to say.
const ANSWER_FAILED: &str = "Answer failed: ";
/// The toast for a line put away, which says where it went.
const ANNOUNCEMENT_HIDDEN: &str = "Announcement hidden — /announcements shows it again";

impl Session<'_> {
    /// Show what is known already and ask for what isn't: once per launch,
    /// after the first frame is queued, and again as the `/settings` row
    /// turns on or a session left open reaches another day.
    pub(crate) fn start_announcements(&mut self) {
        if self.headless || !self.app.settings().announcements_active() {
            return;
        }
        self.list_announcements();
        let Some(path) = config::announcements_json_path() else {
            return;
        };
        let today = host::utc_day();
        self.announcements_attempted = Some(today.clone());
        if !config::load_announcements_file(Some(&path)).should_check(&today) {
            return;
        }
        // Marked before the spawn, not after the answer: "we tried today" is
        // the bound on a collector that never answers.
        config::update_announcements_file(Some(&path), |file| {
            file.last_check_day = Some(today);
        });
        spawn_announcements_request(
            config::announcements_collector(),
            self.announcements_tx.clone(),
        );
    }

    /// A turn start's day rollover — `update_day_check`'s twin.
    pub(crate) fn announcements_day_check(&mut self) {
        if self.announcements_attempted.as_deref() != Some(host::utc_day().as_str()) {
            self.start_announcements();
        }
    }

    /// The `/settings` **Announcements** row moved: record the choice and, if
    /// they were just turned on, take today's step.
    pub(crate) fn apply_announcements_setting(&mut self) {
        let enabled = self.app.settings().announcements;
        config::update_announcements_file(config::announcements_json_path().as_deref(), |file| {
            file.enabled = enabled;
        });
        self.start_announcements();
    }

    /// Hand the app the file's announcements that are for this install today.
    pub(crate) fn list_announcements(&mut self) {
        let file = config::load_announcements_file(config::announcements_json_path().as_deref());
        self.app.set_announcements(file.listed(
            &host::utc_day(),
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
        ));
    }

    /// A worker reported: keep it, and show what changed.
    pub(crate) fn on_announcements_report(&mut self, report: AnnouncementsReport) {
        let path = config::announcements_json_path();
        match report {
            AnnouncementsReport::Feed(live) => {
                config::update_announcements_file(path.as_deref(), |file| file.record_feed(live));
                self.list_announcements();
            }
            AnnouncementsReport::Answer {
                announcement,
                result,
            } => {
                let on_page = self.app.announcement_sending(&announcement);
                if result.is_ok() {
                    config::update_announcements_file(path.as_deref(), |file| {
                        file.record_answer(&announcement);
                    });
                }
                self.app.announcement_sent(&announcement, &result);
                match result {
                    Ok(()) => self.toast(ANSWER_SENT, ToastKind::Info),
                    // The page says why itself while it is open.
                    Err(_) if on_page => {}
                    Err(reason) => {
                        self.toast(format!("{ANSWER_FAILED}{reason}"), ToastKind::Error);
                    }
                }
            }
        }
        self.frame.schedule_frame();
    }

    /// Esc on the line over the box.
    pub(crate) fn hide_announcement(&mut self, id: &str) {
        self.mark_announcement_seen(id);
        self.toast(ANNOUNCEMENT_HIDDEN, ToastKind::Info);
    }

    /// Keep that `id` was put away, or read.
    pub(crate) fn mark_announcement_seen(&mut self, id: &str) {
        config::update_announcements_file(config::announcements_json_path().as_deref(), |file| {
            file.hide(id);
        });
    }

    /// Send an answer on a worker, under the id this install answers that
    /// announcement with: drawn now, or kept from an answer that went before
    /// and is being changed. With it goes the platform a ping names, and no
    /// other id.
    pub(crate) fn send_announcement_reply(&mut self, reply: AnnouncementReply) {
        // A stored secret typed into it left as its placeholder.
        self.toast_masked_secrets();
        let mut id = String::new();
        config::update_announcements_file(config::announcements_json_path().as_deref(), |file| {
            id = file.reply_id_or_mint(&reply.announcement, host::random_bytes());
        });
        let (distro, os_version) = super::telemetry::platform();
        spawn_announcement_answer(
            config::announcements_collector(),
            Answer {
                v: ANSWER_VERSION,
                announcement: reply.announcement,
                id,
                picks: reply.picks,
                text: reply.text,
                version: env!("CARGO_PKG_VERSION").to_string(),
                os: std::env::consts::OS.to_string(),
                arch: std::env::consts::ARCH.to_string(),
                distro,
                os_version,
            },
            self.announcements_tx.clone(),
        );
    }
}
