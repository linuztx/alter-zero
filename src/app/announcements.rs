//! What the maintainer has to say, as the user meets it: the line above the
//! box and the `/announcements` page. See
//! `docs/distribution/announcements.md`.
//!
//! The line never takes a key. It arrives only over an idle, empty box
//! ([`App::raise_announcement`]), so it can't surprise a hand that is typing,
//! and stands aside for a turn, a page and an overlay.
//!
//! The page replaces the composer as the `/secrets` form does, with a field
//! of its own — never [`App::input`]'s draft. Its rows are the agent's
//! question modal's ([`super::ask`]): a digit picks, a last row takes the
//! user's own words. What the user does is a [`Change`], applied here to the
//! app's copy and handed to the boundary for the file; an answer is an
//! [`Action::AnswerAnnouncement`] the boundary sends, and
//! [`App::announcement_answered`] hears how it went.

use std::collections::BTreeSet;

use super::*;
use crate::announcements::{
    ANSWER_TEXT_MAX, Announcement, AnnouncementKind, AnnouncementsFile, AnswerError, Change,
    Outcome, Record,
};
use crate::telemetry::Platform;

/// The toast over an answer the collector took.
const SENT_NOTICE: &str = "Answer sent — thank you";
/// …and over one it no longer takes.
const CLOSED_NOTICE: &str = "That one closed before your answer arrived";

/// What `/announcements` says where it can't open.
const NO_TELEMETRY_NOTICE: &str = "Announcements need telemetry, and it is off";
const FORBIDDEN_NOTICE: &str = "ALTER_ZERO_ANNOUNCEMENTS turned announcements off";
const OFF_NOTICE: &str = "Announcements are off — turn them on in /settings";

/// What the page says to an Enter that can't send.
const PICK_ONE: &str = "Choose an answer first";
const PICK_SOME: &str = "Choose at least one with Space";
const NEEDS_WORDS: &str = "Write your answer first";

/// What the app knows of announcements: the boundary's file and what this
/// session adds to it.
#[derive(Debug, Default)]
pub(super) struct AnnouncementState {
    file: AnnouncementsFile,
    /// What an answer says of this machine, and who an announcement is for.
    platform: Option<Platform>,
    /// The UTC day, `YYYY-MM-DD`.
    today: String,
    /// The one whose line went up.
    line: Option<String>,
    /// What was picked and written and not sent, by announcement.
    drafts: Vec<(String, AnnouncementDraft)>,
    /// The answers on their way.
    sending: Vec<SentAnswer>,
    /// The last round handed out.
    rounds: u64,
}

#[derive(Debug)]
struct SentAnswer {
    round: u64,
    id: String,
    choices: Vec<usize>,
    text: String,
}

/// How the collector's word on an answer leaves things: what goes into the
/// file, and what the boundary says over the box.
#[derive(Debug, Default)]
pub struct AnswerBack {
    pub change: Option<Change>,
    pub toast: Option<Toast>,
}

/// What is picked and written on the page for one announcement.
#[derive(Debug, Clone, Default)]
pub struct AnnouncementDraft {
    /// The highlighted row, `None` until the user picks one: the Enter that
    /// opened the page, pressed twice, must not send an answer nobody chose.
    /// Rows to tick start on the first, where Enter alone sends nothing.
    pub row: Option<usize>,
    /// The rows that are ticked; on a question that takes one answer, the one
    /// given before.
    pub picked: BTreeSet<usize>,
    /// The words: *something else*'s, the comment or the reply.
    pub text: TextArea,
    /// Whether keys go to the words.
    pub typing: bool,
}

impl AnnouncementDraft {
    /// The answer on record, to be looked at or changed.
    fn given(one: &Announcement, record: &Record) -> Self {
        let rows = one.choices();
        let picked: BTreeSet<usize> = record
            .choices
            .iter()
            .copied()
            .filter(|at| *at < rows)
            .collect();
        Self {
            row: picked.first().copied(),
            picked,
            text: TextArea::from_text(&record.text),
            typing: false,
        }
    }

    /// The rows this answers `one` with.
    fn choices(&self, one: &Announcement) -> Vec<usize> {
        match one.kind {
            AnnouncementKind::Note | AnnouncementKind::Text => Vec::new(),
            AnnouncementKind::Poll if one.multiple => self.picked.iter().copied().collect(),
            AnnouncementKind::YesNo | AnnouncementKind::Poll => self.row.into_iter().collect(),
        }
    }

    /// Whether `one` has what it asks for in rows: one chosen, or none to
    /// choose from.
    #[must_use]
    pub fn has_chosen(&self, one: &Announcement) -> bool {
        one.choices() == 0 || !self.choices(one).is_empty()
    }

    /// ↑ or ↓ among `rows` of them. From none, ↓ goes to the first and ↑ to
    /// the last, as over `/cd`'s band.
    fn step(&mut self, rows: usize, delta: isize) {
        self.row = Some(match self.row {
            Some(row) => wrap_step(row, rows, delta),
            None if delta < 0 => rows - 1,
            None => 0,
        });
    }

    /// Whether the words are the answer itself, rather than a comment on it.
    fn needs_words(&self, one: &Announcement) -> bool {
        one.kind == AnnouncementKind::Text
            || self.choices(one).into_iter().any(|at| one.is_other(at))
    }

    /// Whether the words go with the answer as it stands: what was written
    /// for *something else* never goes with another row.
    #[must_use]
    pub fn sends_words(&self, one: &Announcement) -> bool {
        one.comment || self.needs_words(one)
    }

    /// Whether it says nothing that isn't there when `one` is opened afresh.
    fn is_untouched(&self, one: &Announcement) -> bool {
        self.row == one.multiple.then_some(0) && self.picked.is_empty() && self.text.is_empty()
    }
}

/// How the page's own look for news is going.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FeedCheck {
    #[default]
    Running,
    Done,
    Failed,
}

/// The open `/announcements` page.
#[derive(Debug, Default)]
pub struct AnnouncementsPage {
    /// What ←/→ go through: the ones still waiting, then the rest, each
    /// newest first, as the page opened. They keep those places while it is
    /// open, so that no news can put another question under a key that
    /// answers this one.
    items: Vec<Announcement>,
    at: usize,
    draft: AnnouncementDraft,
    /// Why the last key didn't send, or the last answer didn't arrive.
    pub problem: Option<String>,
    /// Said where there is nothing to show.
    pub news: FeedCheck,
}

impl AnnouncementsPage {
    /// The one on the page, and what is picked and written for it.
    #[must_use]
    pub fn current(&self) -> Option<(&Announcement, &AnnouncementDraft)> {
        self.items.get(self.at).map(|one| (one, &self.draft))
    }

    /// Which one that is, from 1, and of how many.
    #[must_use]
    pub fn place(&self) -> (usize, usize) {
        ((self.at + 1).min(self.items.len()), self.items.len())
    }
}

impl AnnouncementState {
    /// Whether `id`'s line may be up: it is live and waiting, and this is one
    /// of its days.
    fn line_due(&self, id: &str) -> bool {
        self.file.line_due(id, &self.today)
    }

    /// What is live for this install, newest first.
    fn live(&self) -> impl Iterator<Item = &Announcement> {
        self.file.live.iter().filter(|one| {
            one.is_open(&self.today)
                && self
                    .platform
                    .as_ref()
                    .is_some_and(|here| one.is_for(&here.os, &here.version))
        })
    }

    /// Whether `id` can still be dealt with and has yet to be.
    fn is_waiting(&self, id: &str) -> bool {
        self.file.is_waiting(id) && self.live().any(|one| one.id == id)
    }

    /// The page's items.
    fn items(&self) -> Vec<Announcement> {
        let (mut items, dealt_with): (Vec<_>, Vec<_>) = self
            .live()
            .cloned()
            .partition(|one| self.file.is_waiting(&one.id));
        items.extend(dealt_with);
        items
    }

    /// What the page opens on for `one`: what this session left there, else
    /// the answer on record.
    fn take_draft(&mut self, one: &Announcement) -> AnnouncementDraft {
        let left = self.drafts.iter().position(|(id, _)| *id == one.id);
        let mut draft = match (left, self.file.record(&one.id)) {
            (Some(at), _) => self.drafts.swap_remove(at).1,
            (None, Some(record)) => AnnouncementDraft::given(one, record),
            (None, None) => AnnouncementDraft::default(),
        };
        draft.typing = one.kind == AnnouncementKind::Text;
        if one.multiple {
            draft.row.get_or_insert(0);
        }
        draft
    }

    fn is_sending(&self, id: &str) -> bool {
        self.sending.iter().any(|sent| sent.id == id)
    }
}

impl App {
    /// The boundary's hand-over: the file as it is now, this machine, and the
    /// UTC day. Called before the first frame and after every change.
    pub fn set_announcements(&mut self, file: AnnouncementsFile, platform: Platform, today: &str) {
        let state = &mut self.announcements;
        state.file = file;
        state.platform = Some(platform);
        state.today = today.to_string();
        let mut now = self.announcements.items();
        let Some(page) = &mut self.announcements_page else {
            return;
        };
        if page.items.is_empty() {
            page.items = now;
            return self.turn_to_announcement(0);
        }
        // The one on the page stays as it is under the eyes that are on it,
        // even closed. The others are as they are now, each in its place, and
        // what is new comes last.
        let mut items = Vec::with_capacity(now.len() + 1);
        for (at, one) in std::mem::take(&mut page.items).into_iter().enumerate() {
            let known = now.iter().position(|new| new.id == one.id);
            let known = known.map(|new| now.remove(new));
            if at == page.at {
                page.at = items.len();
                items.push(one);
            } else {
                items.extend(known);
            }
        }
        items.append(&mut now);
        page.items = items;
    }

    /// What an answer would say of this machine, for the page to show.
    #[must_use]
    pub const fn announcement_platform(&self) -> Option<&Platform> {
        self.announcements.platform.as_ref()
    }

    /// The announcement whose line is above the box, or `None` while it has
    /// none: over the composer alone, and not while a turn runs.
    #[must_use]
    pub fn announcement_line(&self) -> Option<&Announcement> {
        let state = &self.announcements;
        let id = state.line.as_deref()?;
        if !self.may_announce() || !state.line_due(id) {
            return None;
        }
        state.live().find(|one| one.id == id)
    }

    /// Put a line up if one is due, and say what goes into the file for it:
    /// today, the first time it is up today. A new one arrives only over an
    /// empty box; one already up stays while the user types, since a row that
    /// came and went with the draft would move the box. Asked before the
    /// first frame and at every loop bottom.
    pub fn raise_announcement(&mut self) -> Option<Change> {
        if !self.may_announce() {
            return None;
        }
        if self.announcement_line().is_none() {
            let state = &self.announcements;
            let next = if self.input.is_empty() {
                state.live().find(|one| state.line_due(&one.id))
            } else {
                None
            };
            self.announcements.line = next.map(|one| one.id.clone());
        }
        let state = &mut self.announcements;
        let id = state.line.clone()?;
        let known = state.file.record(&id);
        if known.is_some_and(|record| record.shown.contains(&state.today)) {
            return None;
        }
        let change = Change::Shown {
            id,
            day: state.today.clone(),
        };
        state.file.apply(&change);
        Some(change)
    }

    /// Whether the line has anywhere to be: the composer is on screen with
    /// nothing running over it.
    fn may_announce(&self) -> bool {
        self.settings.announcements_active()
            && self.view == View::Conversation
            && self.status.is_none()
            && self.agent_view.is_none()
            && !self.modal_open()
            && !self.page_open()
    }

    /// Why `/announcements` can't open, as a toast.
    pub(super) fn announcements_refusal(&self) -> Option<&'static str> {
        if !self.settings.telemetry_active() {
            Some(NO_TELEMETRY_NOTICE)
        } else if !self.settings.availability.announcements {
            Some(FORBIDDEN_NOTICE)
        } else if !self.settings.announcements {
            Some(OFF_NOTICE)
        } else {
            None
        }
    }

    /// Open the page on the newest one that waits, or on the newest when
    /// none does. Abandons any `?` band / palette / file picker (they share
    /// the composer the page takes over) — every picker's open rule.
    pub fn open_announcements(&mut self) {
        self.shortcuts_open = false;
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.backtrack = Backtrack::default();
        self.announcements_page = Some(AnnouncementsPage {
            items: self.announcements.items(),
            ..AnnouncementsPage::default()
        });
        self.turn_to_announcement(0);
    }

    /// Dismiss the page. What was written on it is there when it opens again.
    pub fn close_announcements(&mut self) {
        self.keep_announcement_draft();
        self.announcements_page = None;
    }

    /// The page's look for news is over: `answered`, or the collector wasn't
    /// reached. What it found came through [`set_announcements`].
    ///
    /// [`set_announcements`]: App::set_announcements
    pub fn announcements_checked(&mut self, answered: bool) {
        if let Some(page) = &mut self.announcements_page {
            page.news = if answered {
                FeedCheck::Done
            } else {
                FeedCheck::Failed
            };
        }
    }

    /// Whether the answer to the one on the page is on its way.
    #[must_use]
    pub fn announcement_sending(&self) -> bool {
        self.announcement_on_page()
            .is_some_and(|one| self.announcements.is_sending(&one.id))
    }

    /// What became of the one on the page before.
    #[must_use]
    pub fn announcement_outcome(&self) -> Option<Outcome> {
        let one = self.announcement_on_page()?;
        self.announcements.file.record(&one.id)?.outcome
    }

    /// The page's text while keys go to it.
    #[must_use]
    pub fn announcement_text(&self) -> Option<&TextArea> {
        let (_, draft) = self.announcements_page.as_ref()?.current()?;
        (draft.typing && !self.announcement_sending()).then_some(&draft.text)
    }

    fn announcement_on_page(&self) -> Option<&Announcement> {
        Some(self.announcements_page.as_ref()?.current()?.0)
    }

    /// The collector's word on the answer sent under `round`. One it took
    /// goes on to the next question, or closes the page; any other failure
    /// stays on the page with everything kept, and is a toast once the user
    /// has left. A round already over says nothing.
    pub fn announcement_answered(
        &mut self,
        round: u64,
        result: Result<(), AnswerError>,
    ) -> AnswerBack {
        let sending = &mut self.announcements.sending;
        let Some(at) = sending.iter().position(|sent| sent.round == round) else {
            return AnswerBack::default();
        };
        let SentAnswer {
            id, choices, text, ..
        } = sending.swap_remove(at);
        let on_page = self.announcement_on_page().is_some_and(|one| one.id == id);
        let (change, toast) = match result {
            Ok(()) => {
                let change = Change::Answered {
                    id: id.clone(),
                    choices,
                    text,
                };
                (change, (SENT_NOTICE, ToastKind::Info))
            }
            Err(AnswerError::Closed) => (
                Change::Closed { id: id.clone() },
                (CLOSED_NOTICE, ToastKind::Error),
            ),
            Err(error) => {
                let mut back = AnswerBack::default();
                match self.announcements_page.as_mut().filter(|_| on_page) {
                    Some(page) => page.problem = Some(format!("Couldn't send it: {error}")),
                    None => {
                        back.toast = Some(Toast {
                            text: format!("Sending your answer failed: {error}"),
                            kind: ToastKind::Error,
                        });
                    }
                }
                return back;
            }
        };
        self.announcements.file.apply(&change);
        self.announcements.drafts.retain(|(one, _)| *one != id);
        if let Some(page) = self.announcements_page.as_mut().filter(|_| on_page) {
            page.draft = AnnouncementDraft::default();
            self.next_announcement();
        }
        AnswerBack {
            change: Some(change),
            toast: Some(Toast {
                text: toast.0.to_string(),
                kind: toast.1,
            }),
        }
    }

    /// Put the page on its `at`-th announcement, as this session left it.
    fn turn_to_announcement(&mut self, at: usize) {
        self.keep_announcement_draft();
        let Some(page) = &mut self.announcements_page else {
            return;
        };
        page.at = at;
        page.problem = None;
        page.draft = page
            .items
            .get(at)
            .map(|one| self.announcements.take_draft(one))
            .unwrap_or_default();
    }

    fn keep_announcement_draft(&mut self) {
        let Some(page) = &mut self.announcements_page else {
            return;
        };
        let draft = std::mem::take(&mut page.draft);
        if let Some(one) = page.items.get(page.at)
            && !draft.is_untouched(one)
        {
            self.announcements.drafts.push((one.id.clone(), draft));
        }
    }

    /// On to the next one still waiting, past the end to the ones that were
    /// passed over, or close the page.
    fn next_announcement(&mut self) {
        let Some(page) = &self.announcements_page else {
            return;
        };
        let count = page.items.len();
        let next = (1..count)
            .map(|step| (page.at + step) % count)
            .find(|at| self.announcements.is_waiting(&page.items[*at].id));
        match next {
            Some(at) => self.turn_to_announcement(at),
            None => self.close_announcements(),
        }
    }

    /// Keys while the page is open. Owns **every** key (routed at the top of
    /// [`on_key`](App::on_key)).
    pub(super) fn on_key_announcements(&mut self, key: KeyEvent) -> Action {
        // Ctrl+C closes the page (never quits — the picker family's rule)
        // and leaves the question waiting.
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.close_announcements();
            return Action::CloseAnnouncements;
        }
        let sending = self.announcement_sending();
        let Some(page) = &mut self.announcements_page else {
            return Action::None;
        };
        let (at, count) = (page.at, page.items.len());
        let Some(one) = page.items.get(at).filter(|_| !sending) else {
            // Nothing to answer, or nothing to do until it has been: leaving
            // is the one key.
            let leaves = key.code == KeyCode::Esc || (key.code == KeyCode::Enter && !sending);
            if leaves {
                self.close_announcements();
                return Action::CloseAnnouncements;
            }
            return Action::None;
        };
        page.problem = None;
        if page.draft.typing {
            return self.on_key_announcement_text(key);
        }
        let ctrl_or_alt = key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let (rows, draft) = (one.choices(), &mut page.draft);
        match key.code {
            KeyCode::Esc => return self.leave_announcement(),
            KeyCode::Enter => return self.send_announcement(),
            KeyCode::Up if rows > 0 => draft.step(rows, -1),
            KeyCode::Down if rows > 0 => draft.step(rows, 1),
            KeyCode::Home if rows > 0 => draft.row = Some(0),
            KeyCode::End if rows > 0 => draft.row = Some(rows - 1),
            KeyCode::Left if at > 0 => self.turn_to_announcement(at - 1),
            KeyCode::Right if at + 1 < count => self.turn_to_announcement(at + 1),
            KeyCode::Tab if one.comment => draft.typing = true,
            KeyCode::Char(c) if !ctrl_or_alt => {
                let row = match (one.kind, c) {
                    (AnnouncementKind::YesNo, 'y' | 'Y') => Some(0),
                    (AnnouncementKind::YesNo, 'n' | 'N') => Some(1),
                    (AnnouncementKind::Poll, '1'..='9') => Some(c as usize - '1' as usize),
                    _ => None,
                };
                if let Some(row) = row.filter(|row| *row < rows) {
                    draft.row = Some(row);
                    return if one.multiple {
                        self.tick_announcement();
                        Action::None
                    } else {
                        self.send_announcement()
                    };
                }
                if c == ' ' && one.multiple {
                    self.tick_announcement();
                } else if let Some(other) = draft.row.filter(|row| one.is_other(*row)) {
                    // Typing beside *something else* is what it is for.
                    if one.multiple {
                        draft.picked.insert(other);
                    }
                    draft.typing = true;
                    return self.on_key_announcement_text(key);
                } else if let Some(link) = one.link.as_ref().filter(|_| matches!(c, 'c' | 'C')) {
                    return Action::CopyLink(link.clone());
                }
            }
            _ => {}
        }
        Action::None
    }

    /// Tick the highlighted row, or take its tick away. *Something else*
    /// opens its field, which has to be filled.
    fn tick_announcement(&mut self) {
        let Some(page) = &mut self.announcements_page else {
            return;
        };
        let (one, draft) = (&page.items[page.at], &mut page.draft);
        if let Some(row) = draft.row
            && !draft.picked.remove(&row)
        {
            draft.picked.insert(row);
            draft.typing = one.is_other(row);
        }
    }

    /// Keys while they go to the words: Enter sends, Shift+Enter and Ctrl+J
    /// break the line, and Tab, ↑ from the first character or Esc go back to
    /// the rows — where there are any.
    fn on_key_announcement_text(&mut self, key: KeyEvent) -> Action {
        let Some(page) = &mut self.announcements_page else {
            return Action::None;
        };
        let (at, count) = (page.at, page.items.len());
        let (one, draft) = (&page.items[at], &mut page.draft);
        let reply = one.kind == AnnouncementKind::Text;
        let breaks_line = key
            .modifiers
            .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT | KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Enter if !breaks_line => return self.send_announcement(),
            KeyCode::Esc if reply => return self.leave_announcement(),
            KeyCode::Tab | KeyCode::BackTab if reply => {}
            KeyCode::Esc | KeyCode::Tab | KeyCode::BackTab => draft.typing = false,
            KeyCode::Up if !reply && draft.text.cursor() == 0 => draft.typing = false,
            // With nothing in the field to move through, the arrows reach the
            // other announcements from a reply too.
            KeyCode::Left if reply && draft.text.is_empty() && at > 0 => {
                self.turn_to_announcement(at - 1);
            }
            KeyCode::Right if reply && draft.text.is_empty() && at + 1 < count => {
                self.turn_to_announcement(at + 1);
            }
            _ => self.edit_announcement_text(|app| app.edit_amend(key)),
        }
        Action::None
    }

    /// Edit the page's words with what edits [`App::input`]: they take its
    /// place for the edit, the draft's pastes and pictures put aside so that
    /// no edit here can touch a placeholder of theirs.
    fn edit_announcement_text(&mut self, edit: impl FnOnce(&mut Self)) {
        let Some(page) = &mut self.announcements_page else {
            return;
        };
        let words = std::mem::take(&mut page.draft.text);
        let draft = std::mem::replace(&mut self.input, words);
        let pasted = std::mem::take(&mut self.pasted);
        let images = std::mem::take(&mut self.images);
        edit(self);
        self.pasted = pasted;
        self.images = images;
        let words = std::mem::replace(&mut self.input, draft);
        if let Some(page) = &mut self.announcements_page {
            page.draft.text = words;
        }
    }

    /// A paste into the page: into its words while they have the keys, and
    /// nowhere otherwise. Written out whatever its length, since what is sent
    /// is what the page shows.
    pub(super) fn paste_into_announcement(&mut self, pasted: &str) {
        if self.announcement_text().is_some() {
            let pasted = crate::paste::plain_paste(pasted);
            self.edit_announcement_text(|app| app.input.insert_str(&pasted));
        }
    }

    /// Esc: a question is skipped and a note read, once; one already dealt
    /// with is only put away.
    fn leave_announcement(&mut self) -> Action {
        let Some(one) = self.announcement_on_page() else {
            return Action::None;
        };
        if self.announcement_outcome().is_some() {
            self.close_announcements();
            return Action::CloseAnnouncements;
        }
        let change = Change::Settled {
            id: one.id.clone(),
            outcome: if one.asks() {
                Outcome::Skipped
            } else {
                Outcome::Read
            },
        };
        self.announcements.file.apply(&change);
        self.next_announcement();
        Action::RecordAnnouncement(change)
    }

    /// Enter: send the answer as it stands, or say what it lacks.
    fn send_announcement(&mut self) -> Action {
        let Some(page) = &mut self.announcements_page else {
            return Action::None;
        };
        let (one, draft) = (&page.items[page.at], &mut page.draft);
        let choices = draft.choices(one);
        let text = if draft.sends_words(one) {
            draft.text.text().trim().to_string()
        } else {
            String::new()
        };
        if one.kind == AnnouncementKind::Note && text.is_empty() {
            return self.leave_announcement();
        }
        if !draft.has_chosen(one) {
            // Choosing is done on the rows, so a comment gives up the keys.
            draft.typing = false;
            let asks_for = if one.multiple { PICK_SOME } else { PICK_ONE };
            page.problem = Some(asks_for.to_string());
            return Action::None;
        }
        if draft.needs_words(one) && text.is_empty() {
            // The first time, the field is the answer to the key.
            if draft.typing {
                page.problem = Some(NEEDS_WORDS.to_string());
            }
            draft.typing = true;
            return Action::None;
        }
        let id = one.id.clone();
        // A stored secret's value never leaves in an answer either.
        let text = self.redact_typed(text);
        let over = text.chars().count().saturating_sub(ANSWER_TEXT_MAX);
        if over > 0 {
            let s = if over == 1 { "" } else { "s" };
            if let Some(page) = &mut self.announcements_page {
                page.problem = Some(format!("Too long by {over} character{s}"));
            }
            return Action::None;
        }
        let state = &mut self.announcements;
        state.rounds += 1;
        state.sending.push(SentAnswer {
            round: state.rounds,
            id: id.clone(),
            choices: choices.clone(),
            text: text.clone(),
        });
        Action::AnswerAnnouncement {
            round: state.rounds,
            id,
            choices,
            text,
        }
    }
}
