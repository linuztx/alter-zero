//! The announcements nobody has dealt with yet: the line over the empty box,
//! the page that answers one, and the list behind `/announcements`. See
//! `docs/distribution/announcements.md`.
//!
//! The page is `/secrets`' ([`super::secrets`]): a list, and a form over it
//! whose text is its own, never [`App::input`], so a draft in the box is
//! untouched and a pasted reply can't land in it. Two rules are this
//! module's. The line takes Enter and Esc only over an **empty, idle** box
//! with nothing open ([`App::announcement_takes_keys`]), so it never takes a
//! key meant for a prompt. And nothing is picked until the user picks it: an
//! answer a page opened on would be counted as an opinion.

use super::*;
use crate::announcements::{AnnouncementKind, Listed, MAX_REPLY_CHARS};
use crate::textarea::TextArea;

/// What a question's page says when Enter has nothing to send.
pub const ANNOUNCEMENT_UNPICKED: &str = "Pick an answer first";
/// The same, over a question that only takes a written reply.
pub const ANNOUNCEMENT_UNWRITTEN: &str = "Write a reply first";
/// `/announcements` with none live.
pub const ANNOUNCEMENTS_NONE: &str = "No announcements right now";
/// `/announcements` while they are off.
pub const ANNOUNCEMENTS_OFF: &str = "Announcements are off — turn them on in /settings";

/// An answer on its way to the boundary, which adds the platform and the id
/// it goes under ([`crate::announcements::Answer`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnouncementReply {
    /// The announcement it answers.
    pub announcement: String,
    /// The choices picked, in order.
    pub picks: Vec<usize>,
    /// The written reply, the stored secrets in it masked.
    pub text: String,
}

/// One announcement, open.
#[derive(Debug, Clone)]
pub struct AnnouncementForm {
    /// What it is, and what became of it before.
    pub listed: Listed,
    /// The highlighted row: a choice, or past the last of them the reply.
    /// `None` where one answer is asked for and none is picked yet: there
    /// the highlighted choice **is** the answer, so the page opens on none
    /// and a second Enter can't send a first choice nobody made.
    pub row: Option<usize>,
    /// The choices picked, in order.
    pub picks: Vec<usize>,
    /// The written reply.
    pub reply: TextArea,
    /// The answer is on its way; the page takes no key but Esc.
    pub sending: bool,
    /// Why the last Enter sent nothing, or what it sent didn't go.
    pub error: Option<String>,
}

impl AnnouncementForm {
    fn new(listed: Listed) -> Self {
        let row = match listed.announcement.kind {
            AnnouncementKind::Text | AnnouncementKind::Choices | AnnouncementKind::Rating => {
                Some(0)
            }
            AnnouncementKind::Notice | AnnouncementKind::YesNo | AnnouncementKind::Choice => None,
        };
        Self {
            listed,
            row,
            picks: Vec::new(),
            reply: TextArea::new(),
            sending: false,
            error: None,
        }
    }

    pub(super) const fn kind(&self) -> AnnouncementKind {
        self.listed.announcement.kind
    }

    /// Whether the highlighted choice is the answer: a list that takes one.
    const fn takes_one(&self) -> bool {
        matches!(
            self.kind(),
            AnnouncementKind::YesNo | AnnouncementKind::Choice
        )
    }

    /// How many rows the choices take: a rating's five share one.
    #[must_use]
    pub fn choice_rows(&self) -> usize {
        match self.kind() {
            AnnouncementKind::Notice | AnnouncementKind::Text => 0,
            AnnouncementKind::Rating => 1,
            _ => self.listed.announcement.options.len(),
        }
    }

    /// Every row ↑/↓ reach.
    fn rows(&self) -> usize {
        self.choice_rows() + usize::from(self.listed.announcement.reply)
    }

    /// Whether the reply has the keys.
    #[must_use]
    pub fn writing(&self) -> bool {
        self.listed.announcement.reply && self.row == Some(self.choice_rows())
    }

    /// Pick `choice`, or take it back where several go.
    fn pick(&mut self, choice: usize) {
        self.error = None;
        match self.kind() {
            AnnouncementKind::Choices => {
                match self.picks.binary_search(&choice) {
                    Ok(at) => {
                        self.picks.remove(at);
                    }
                    Err(at) => self.picks.insert(at, choice),
                }
                self.row = Some(choice);
            }
            AnnouncementKind::Rating => self.picks = vec![choice],
            _ => self.highlight(choice),
        }
    }

    /// Move the highlight to `row`, which answers with it where one answer
    /// is asked for.
    fn highlight(&mut self, row: usize) {
        self.row = Some(row);
        if self.takes_one() && row < self.choice_rows() {
            self.picks = vec![row];
            self.error = None;
        }
    }

    /// Move the highlight `delta` rows, wrapping; the first move over a list
    /// with none enters it from the end it moves from.
    fn step(&mut self, delta: isize) {
        let rows = self.rows();
        if rows == 0 {
            return;
        }
        self.highlight(match self.row {
            Some(row) => wrap_step(row, rows, delta),
            None if delta > 0 => 0,
            None => rows - 1,
        });
    }

    /// From the choices to the reply, and from there back to the choice
    /// picked, never to another.
    fn switch(&mut self) {
        if !self.listed.announcement.reply || self.choice_rows() == 0 {
            return;
        }
        self.row = if self.writing() {
            match self.picks.first() {
                Some(&picked) if self.kind() != AnnouncementKind::Rating => Some(picked),
                None if self.takes_one() => None,
                _ => Some(0),
            }
        } else {
            Some(self.choice_rows())
        };
    }

    /// The choice a key names: its digit, or `y` and `n` where those are the
    /// choices.
    fn named_by(&self, c: char) -> Option<usize> {
        if self.kind() == AnnouncementKind::YesNo {
            match c.to_ascii_lowercase() {
                'y' => return Some(0),
                'n' => return Some(1),
                _ => {}
            }
        }
        let digit = usize::try_from(c.to_digit(10)?).ok()?;
        (1..=self.listed.announcement.options.len())
            .contains(&digit)
            .then(|| digit - 1)
    }

    /// Keep the reply to what the collector takes.
    fn write(&mut self, text: &str) {
        let room = MAX_REPLY_CHARS.saturating_sub(self.reply.text().chars().count());
        let fits: String = text.chars().take(room).collect();
        self.reply.insert_str(&fits);
        self.error = None;
    }
}

/// The open page: one announcement, or the list of them.
#[derive(Debug, Clone, Default)]
pub struct AnnouncementsPage {
    /// The list's highlighted row.
    pub selected: usize,
    /// The announcement open over it.
    pub form: Option<AnnouncementForm>,
    /// Whether the list is behind the form, for Esc to go back to.
    pub listed: bool,
}

impl App {
    /// The announcements for this install, newest first.
    #[must_use]
    pub fn announcements(&self) -> &[Listed] {
        &self.announcements
    }

    /// Inject them: at startup, and whenever the day's request brings more or
    /// something becomes of one. An open page keeps what is being answered.
    pub fn set_announcements(&mut self, listed: Vec<Listed>) {
        self.announcements = listed;
        if let Some(page) = &mut self.announcements_page {
            page.selected = page
                .selected
                .min(self.announcements.len().saturating_sub(1));
        }
    }

    /// The announcement the line over the box says: the newest that was
    /// neither answered nor put away. `None` while anything else has the
    /// screen (a turn, a page, the tasks left over, an agent's session) and,
    /// once a message has been sent past it, until the next launch: the line
    /// is for the moment before the work starts, not for the pause after
    /// every reply.
    #[must_use]
    pub fn announcement_line(&self) -> Option<&Listed> {
        if self.view != View::Conversation
            || self.agent_view.is_some()
            || self.turn_active()
            || self.is_streaming()
            || self.recapping()
            || self.modal_open()
            || self.page_open()
            || !self.tasks().is_empty()
            || !self.settings.announcements_active()
        {
            return None;
        }
        self.announcements.iter().find(|listed| {
            !listed.hidden
                && !listed.answered
                && !self.passed_announcements.contains(&listed.announcement.id)
        })
    }

    /// Whether Enter opens the line's announcement and Esc puts it away: only
    /// over a box with nothing in it and nothing hanging off it. What the
    /// line's hint offers follows this.
    #[must_use]
    pub fn announcement_takes_keys(&self) -> bool {
        self.input.is_empty()
            && !self.shell_mode
            && !self.shortcuts_open
            && !self.backtrack.primed
            && !self.background_focus
            && self.agent_selection.is_none()
            && self.history_search.is_none()
            && self.announcement_line().is_some()
    }

    /// A turn is starting: the line has been worked past.
    pub(super) fn pass_announcement(&mut self) {
        if let Some(listed) = self.announcement_line() {
            let id = listed.announcement.id.clone();
            self.passed_announcements.push(id);
        }
    }

    /// Enter on the line.
    pub(super) fn open_announcement_line(&mut self) -> Action {
        let Some(listed) = self.announcement_line().cloned() else {
            return Action::None;
        };
        self.open_announcements_page(AnnouncementsPage::default());
        self.show_announcement(listed)
    }

    /// Esc on the line: it goes for good, and stays in `/announcements`.
    pub(super) fn hide_announcement_line(&mut self) -> Action {
        let Some(listed) = self.announcement_line() else {
            return Action::None;
        };
        let id = listed.announcement.id.clone();
        self.mark_announcement(&id, |listed| listed.hidden = true);
        Action::HideAnnouncement(id)
    }

    /// `/announcements`: the only one opens at once, several open on their
    /// list, and with none to show a toast says why.
    pub(super) fn run_announcements(&mut self) -> Action {
        if !self.settings.announcements_active() {
            return Action::Toast(ANNOUNCEMENTS_OFF.to_string());
        }
        match self.announcements.as_slice() {
            [] => Action::Toast(ANNOUNCEMENTS_NONE.to_string()),
            [one] => {
                let one = one.clone();
                self.open_announcements_page(AnnouncementsPage::default());
                self.show_announcement(one)
            }
            _ => {
                self.open_announcements_page(AnnouncementsPage {
                    listed: true,
                    ..AnnouncementsPage::default()
                });
                Action::None
            }
        }
    }

    /// Every page's open rule: what shares the composer's place goes.
    fn open_announcements_page(&mut self, page: AnnouncementsPage) {
        self.shortcuts_open = false;
        self.command_menu = None;
        self.file_search = None;
        self.skill_picker = None;
        self.backtrack = Backtrack::default();
        self.announcements_page = Some(page);
    }

    /// Open `listed` on the page. A notice has nothing to answer, so being
    /// open is all there is to do with it.
    fn show_announcement(&mut self, listed: Listed) -> Action {
        let id = listed.announcement.id.clone();
        let unread = !listed.announcement.asks() && !listed.hidden;
        if let Some(page) = &mut self.announcements_page {
            page.form = Some(AnnouncementForm::new(listed));
        }
        if unread {
            self.mark_announcement(&id, |listed| listed.hidden = true);
            return Action::ReadAnnouncement(id);
        }
        Action::None
    }

    fn mark_announcement(&mut self, id: &str, mark: impl FnOnce(&mut Listed)) {
        if let Some(listed) = self
            .announcements
            .iter_mut()
            .find(|listed| listed.announcement.id == id)
        {
            mark(listed);
        }
    }

    /// Close the page, and what was written on it with it.
    pub fn close_announcements(&mut self) {
        self.announcements_page = None;
    }

    /// Whether the page is open on `id`, whose answer is on its way: it says
    /// itself what comes of it.
    #[must_use]
    pub fn announcement_sending(&self, id: &str) -> bool {
        self.announcements_page
            .as_ref()
            .and_then(|page| page.form.as_ref())
            .is_some_and(|form| form.sending && form.listed.announcement.id == id)
    }

    /// The boundary sent the answer to `id`, or couldn't. Sent, its page
    /// closes; refused, the page keeps the answer and says why. One opened
    /// again meanwhile isn't that answer's page, and goes on as it was.
    pub fn announcement_sent(&mut self, id: &str, result: &Result<(), String>) {
        let form = self
            .announcements_page
            .as_mut()
            .and_then(|page| page.form.as_mut())
            .filter(|form| form.sending && form.listed.announcement.id == id);
        match result {
            Ok(()) => {
                if form.is_some() {
                    self.close_announcements();
                }
                self.mark_announcement(id, |listed| listed.answered = true);
            }
            Err(reason) => {
                if let Some(form) = form {
                    form.sending = false;
                    form.error = Some(format!("Couldn't send it: {reason}"));
                }
            }
        }
    }

    /// Keys while the page is open: it owns **every** one (routed at the top
    /// of [`App::on_key`]). Ctrl+C closes it and never quits.
    pub(super) fn on_key_announcements(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.close_announcements();
            return Action::CloseAnnouncements;
        }
        let in_form = self
            .announcements_page
            .as_ref()
            .is_some_and(|page| page.form.is_some());
        if in_form {
            self.on_key_announcement(key)
        } else {
            self.on_key_announcement_list(key)
        }
    }

    /// The list: ↑/↓ wrap, Home/End jump, a digit or Enter opens, Esc closes.
    fn on_key_announcement_list(&mut self, key: KeyEvent) -> Action {
        let rows = self.announcements.len();
        let Some(page) = self.announcements_page.as_mut() else {
            return Action::None;
        };
        match key.code {
            KeyCode::Esc => {
                self.close_announcements();
                return Action::CloseAnnouncements;
            }
            KeyCode::Up if rows > 0 => page.selected = wrap_step(page.selected, rows, -1),
            KeyCode::Down if rows > 0 => page.selected = wrap_step(page.selected, rows, 1),
            KeyCode::Home => page.selected = 0,
            KeyCode::End => page.selected = rows.saturating_sub(1),
            KeyCode::Char(c) => {
                let Some(row) = c
                    .to_digit(10)
                    .and_then(|digit| usize::try_from(digit).ok())
                    .and_then(|digit| digit.checked_sub(1))
                    .filter(|row| *row < rows)
                else {
                    return Action::None;
                };
                page.selected = row;
                return self.open_listed(row);
            }
            KeyCode::Enter => {
                let row = page.selected;
                return self.open_listed(row);
            }
            _ => {}
        }
        Action::None
    }

    fn open_listed(&mut self, row: usize) -> Action {
        match self.announcements.get(row).cloned() {
            Some(listed) => self.show_announcement(listed),
            None => Action::None,
        }
    }

    /// One announcement's keys: on the choices, `y`/`n` and digits pick, ↑/↓
    /// (←/→ along a rating) move, Space marks one of several, Tab turns to
    /// the reply and Enter sends; on the reply, the composer's keys. Esc goes
    /// back to the list, or closes.
    fn on_key_announcement(&mut self, key: KeyEvent) -> Action {
        let Some(page) = self.announcements_page.as_mut() else {
            return Action::None;
        };
        let Some(form) = page.form.as_mut() else {
            return Action::None;
        };
        if key.code == KeyCode::Esc {
            if page.listed {
                page.form = None;
                return Action::None;
            }
            self.close_announcements();
            return Action::CloseAnnouncements;
        }
        if form.sending {
            return Action::None;
        }
        if form.kind() == AnnouncementKind::Notice {
            if key.code == KeyCode::Enter {
                self.close_announcements();
                return Action::CloseAnnouncements;
            }
            return Action::None;
        }
        if form.writing() {
            return self.on_key_announcement_reply(key);
        }
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let rating = form.kind() == AnnouncementKind::Rating;
        match key.code {
            KeyCode::Enter => return self.send_announcement_reply(),
            KeyCode::Up => form.step(-1),
            KeyCode::Down => form.step(1),
            KeyCode::Home => form.highlight(0),
            KeyCode::End => form.highlight(form.choice_rows() - 1),
            KeyCode::Tab | KeyCode::BackTab => form.switch(),
            KeyCode::Left | KeyCode::Right if rating => {
                let last = form.listed.announcement.options.len() - 1;
                let at = form.picks.first().copied();
                form.pick(match (key.code, at) {
                    (KeyCode::Left, Some(at)) => at.saturating_sub(1),
                    (KeyCode::Left, None) => last,
                    (_, Some(at)) => (at + 1).min(last),
                    (_, None) => 0,
                });
            }
            KeyCode::Char(' ') if plain && !rating => {
                if let Some(row) = form.row {
                    form.pick(row);
                }
            }
            KeyCode::Char(c) if plain => {
                if let Some(choice) = form.named_by(c) {
                    form.pick(choice);
                }
            }
            _ => {}
        }
        Action::None
    }

    /// The reply's keys: the composer's editing, Enter sends and Ctrl+J (or
    /// Shift/Alt+Enter) starts a line. ↑ off its first row goes back to the
    /// choices.
    fn on_key_announcement_reply(&mut self, key: KeyEvent) -> Action {
        let Some(form) = self
            .announcements_page
            .as_mut()
            .and_then(|page| page.form.as_mut())
        else {
            return Action::None;
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let newline = key
            .modifiers
            .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Enter if newline => form.write("\n"),
            KeyCode::Char('j') if ctrl => form.write("\n"),
            KeyCode::Enter => return self.send_announcement_reply(),
            KeyCode::Tab | KeyCode::BackTab => form.switch(),
            KeyCode::Up if form.choice_rows() > 0 && form.reply.on_first_row() => form.switch(),
            KeyCode::Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                form.write(c.encode_utf8(&mut [0; 4]));
            }
            _ => {
                if edit_text(&mut form.reply, key) {
                    form.error = None;
                }
            }
        }
        Action::None
    }

    /// Enter: what is picked and written goes to the boundary, and the page
    /// waits for it. Nothing to send says so instead.
    fn send_announcement_reply(&mut self) -> Action {
        let Some(text) = self
            .announcements_page
            .as_ref()
            .and_then(|page| page.form.as_ref())
            .map(|form| form.reply.text().trim().to_string())
        else {
            return Action::None;
        };
        // A stored secret typed here leaves as its placeholder, as it would
        // in a message (docs/slash-commands/secrets.md *What the user types*).
        let text: String = self
            .redact_typed(text)
            .chars()
            .take(MAX_REPLY_CHARS)
            .collect();
        let Some(form) = self
            .announcements_page
            .as_mut()
            .and_then(|page| page.form.as_mut())
        else {
            return Action::None;
        };
        if form.picks.is_empty() && text.is_empty() {
            let missing = if form.choice_rows() == 0 {
                ANNOUNCEMENT_UNWRITTEN
            } else {
                ANNOUNCEMENT_UNPICKED
            };
            form.error = Some(missing.to_string());
            return Action::None;
        }
        form.sending = true;
        form.error = None;
        Action::SendAnnouncementReply(AnnouncementReply {
            announcement: form.listed.announcement.id.clone(),
            picks: form.picks.clone(),
            text,
        })
    }

    /// A paste while the page is open: into the reply when it has the keys,
    /// else nowhere, and never the box underneath. What a terminal would act
    /// on is left out.
    pub(super) fn paste_into_announcement(&mut self, pasted: &str) {
        if let Some(form) = self
            .announcements_page
            .as_mut()
            .and_then(|page| page.form.as_mut())
            && form.writing()
            && !form.sending
        {
            let text: String = pasted
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                .replace(|c: char| c.is_control() && !matches!(c, '\n' | '\t'), " ");
            form.write(&text);
        }
    }
}

/// Delete `span` of `text`.
fn kill(text: &mut TextArea, span: std::ops::Range<usize>) {
    text.replace_range(span, "");
}

/// The composer's cursor and kill keys over a page's own text. `true` when
/// the key was one.
fn edit_text(text: &mut TextArea, key: KeyEvent) -> bool {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let word = ctrl || alt;
    match key.code {
        KeyCode::Backspace if word => kill(text, text.prev_word_boundary()..text.cursor()),
        KeyCode::Delete if word => kill(text, text.cursor()..text.next_word_boundary()),
        KeyCode::Backspace => text.delete_backward(),
        KeyCode::Char('h') if ctrl => text.delete_backward(),
        KeyCode::Delete => text.delete_forward(),
        KeyCode::Left if word => text.move_word_left(),
        KeyCode::Right if word => text.move_word_right(),
        KeyCode::Left => text.move_left(),
        KeyCode::Right => text.move_right(),
        KeyCode::Up => text.move_up(),
        KeyCode::Down => text.move_down(),
        KeyCode::Home => text.move_home(),
        KeyCode::End => text.move_end(),
        KeyCode::Char('a') if ctrl => text.move_home(),
        KeyCode::Char('e') if ctrl => text.move_end(),
        KeyCode::Char('b') if ctrl => text.move_left(),
        KeyCode::Char('f') if ctrl => text.move_right(),
        KeyCode::Char('b') if alt => text.move_word_left(),
        KeyCode::Char('f') if alt => text.move_word_right(),
        KeyCode::Char('w') if ctrl => kill(text, text.prev_unix_word_boundary()..text.cursor()),
        KeyCode::Char('u') if ctrl => kill(text, text.cursor_line_start()..text.cursor()),
        KeyCode::Char('k') if ctrl => kill(text, text.cursor()..text.cursor_kill_end()),
        KeyCode::Char('d') if alt => kill(text, text.cursor()..text.next_word_boundary()),
        _ => return false,
    }
    true
}
