//! Announcements at the boundary (`docs/distribution/announcements.md`): the
//! file, the day's look at the collector, and an answer's way there —
//! everything `announcements` (the pure half) and `App` leave to the side
//! that can read a clock, draw entropy, touch the file and spawn a thread.
//! `tui::telemetry`'s and `tui::update`'s sibling, under the same rules:
//!
//! - **Nothing happens unless announcements are active**, which takes
//!   telemetry being on: with either off the collector is never asked and the
//!   file's line never shown (`SessionSettings::announcements_active`).
//! - **Never before the telemetry notice.** It is what tells the user that
//!   the app asks for these, so [`Session::announcements_tick`] runs behind
//!   `tui::telemetry`, which commits it, and looks for it in the file.
//! - **After the first frame, on a worker.** What an earlier look brought
//!   back is in the file, so a line can be up in the first frame without the
//!   network having any part in it.
//! - **The loop writes the file; the workers only report**
//!   ([`AnnouncementEvent`]). What `App` did is a [`Change`] it has applied to
//!   its own copy; the file gets the same one over whatever another session
//!   wrote there, and what comes of it goes back to `App`.

use alter_zero::announcements::{
    self, Announcement, AnnouncementsFile, Answer, AnswerError, Change,
};

use super::{Session, config, host};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What a worker brings back from the collector.
pub(crate) enum AnnouncementEvent {
    /// What was live on `day`, or `None` when it wasn't reached.
    Feed {
        day: String,
        said: Option<Vec<Announcement>>,
    },
    /// Its word on the answer sent under `round`.
    Answered {
        round: u64,
        result: Result<(), AnswerError>,
    },
}

impl Session<'_> {
    /// What the file knows, before the first frame.
    pub(crate) fn seed_announcements(&mut self) {
        if self.app.settings().announcements_active() {
            let path = config::announcements_json_path();
            let file = config::load_announcements_file(path.as_deref());
            self.hand_over_announcements(file);
        }
    }

    /// The day's look, once per launch and behind the telemetry notice.
    pub(crate) fn start_announcements(&mut self) {
        self.announcements_tick();
    }

    /// A turn start's day rollover, `telemetry_day_check`'s twin: a date read
    /// and a string compare on the common path.
    pub(crate) fn announcements_day_check(&mut self) {
        if self.announcements_attempted.as_deref() != Some(host::utc_day().as_str()) {
            self.announcements_tick();
        }
    }

    /// The `/settings` **Announcements** row moved: record it, and look for
    /// news if that turned them on.
    pub(crate) fn apply_announcements_setting(&mut self) {
        let enabled = self.app.settings().announcements;
        config::update_announcements_file(config::announcements_json_path().as_deref(), |file| {
            file.enabled = enabled;
        });
        self.announcements_tick();
    }

    /// The one path to a look nobody asked for. Silent when announcements
    /// are off, so its callers need no guard: Telemetry turned on in
    /// `/settings` comes through here too.
    pub(crate) fn announcements_tick(&mut self) {
        if self.headless || !self.app.settings().announcements_active() {
            return;
        }
        let file = config::load_announcements_file(config::announcements_json_path().as_deref());
        let today = host::utc_day();
        let due = file.should_check(&today, VERSION);
        // Today's day comes with it, for a line still up from yesterday.
        self.hand_over_announcements(file);
        let told = config::load_telemetry_file(config::telemetry_json_path().as_deref());
        if due && !told.notice_due() {
            self.ask_for_announcements(today);
        }
    }

    /// `/announcements`: the page opens on the file as it is now, since
    /// another session may have answered, and the collector is asked whether
    /// there is more — the user asked, so whatever the day.
    pub(crate) fn open_announcements(&mut self) {
        let file = config::load_announcements_file(config::announcements_json_path().as_deref());
        self.hand_over_announcements(file);
        self.app.open_announcements();
        self.ask_for_announcements(host::utc_day());
    }

    fn ask_for_announcements(&mut self, day: String) {
        let Some(url) = announcements::feed_url(&config::telemetry_endpoint()) else {
            return self.app.announcements_checked(false);
        };
        // Marked before the answer: this is the session's one try today.
        self.announcements_attempted = Some(day.clone());
        let tx = self.announcements_tx.clone();
        std::thread::spawn(move || {
            let said = announcements::fetch_feed(&url, VERSION).ok();
            let _ = tx.send(AnnouncementEvent::Feed { day, said });
        });
    }

    /// The user answered: give the answer its id, which the file keeps before
    /// anything is sent so that trying again changes this answer rather than
    /// adding one, and send it on a worker.
    pub(crate) fn answer_announcement(
        &mut self,
        round: u64,
        id: &str,
        choices: &[usize],
        text: &str,
    ) {
        let Some(url) = announcements::answers_url(&config::telemetry_endpoint()) else {
            return self.on_announcement_event(AnnouncementEvent::Answered {
                round,
                result: Err(AnswerError::Unreachable),
            });
        };
        let mut response = String::new();
        config::update_announcements_file(config::announcements_json_path().as_deref(), |file| {
            response = file.response_or_mint(id, host::random_bytes());
        });
        let answer = Answer::new(id, &response, choices, text, self.announcing_platform());
        let tx = self.announcements_tx.clone();
        std::thread::spawn(move || {
            let result = announcements::send_answer(&url, &answer);
            let _ = tx.send(AnnouncementEvent::Answered { round, result });
        });
        // Its words no longer hold what the user typed if that was a secret.
        self.toast_masked_secrets();
    }

    /// A worker is back.
    pub(crate) fn on_announcement_event(&mut self, event: AnnouncementEvent) {
        match event {
            AnnouncementEvent::Feed { day, said } => {
                let answered = said.is_some();
                if let Some(said) = said {
                    let path = config::announcements_json_path();
                    let file = config::update_announcements_file(path.as_deref(), |file| {
                        file.receive(said, &day, VERSION);
                    });
                    self.hand_over_announcements(file);
                }
                self.app.announcements_checked(answered);
            }
            AnnouncementEvent::Answered { round, result } => {
                let back = self.app.announcement_answered(round, result);
                if let Some(change) = &back.change {
                    self.record_announcement(change);
                }
                if let Some(toast) = back.toast {
                    self.toast(toast.text, toast.kind);
                }
            }
        }
        self.frame.schedule_frame();
    }

    /// Write down what `App` already knows, and take in what another session
    /// has written since.
    pub(crate) fn record_announcement(&mut self, change: &Change) {
        let path = config::announcements_json_path();
        let file = config::update_announcements_file(path.as_deref(), |file| file.apply(change));
        self.hand_over_announcements(file);
    }

    /// A line goes up as soon as there is a place for it — asked at every
    /// loop bottom, where a turn has ended, a page closed or the box emptied.
    pub(crate) fn raise_announcement(&mut self) {
        let up = self.app.announcement_line().is_some();
        if let Some(change) = self.app.raise_announcement() {
            self.record_announcement(&change);
        }
        if !up && self.app.announcement_line().is_some() {
            self.frame.schedule_frame();
        }
    }

    fn hand_over_announcements(&mut self, file: AnnouncementsFile) {
        let here = self.announcing_platform();
        self.app.set_announcements(file, here, &host::utc_day());
    }

    /// This machine, read off it once.
    fn announcing_platform(&self) -> alter_zero::telemetry::Platform {
        self.app
            .announcement_platform()
            .cloned()
            .unwrap_or_else(super::telemetry::platform)
    }
}
