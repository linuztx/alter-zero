//! The inline modal for what an MCP server asks the user
//! (`docs/extensions/mcp-elicitation.md`): the state a pending
//! [`McpQuestion`] puts the composer into, and its key map.
//!
//! Built from the `AskUserQuestion` modal ([`super::ask`]), which asks the
//! same way for the agent, and queues with it and the permission prompt: it
//! **owns every key** while it is open, `ui::render_elicit` replaces the
//! whole live region with it, and the composer's draft is set aside until it
//! closes. A form's field is a page as a question is there — its options
//! numbered, or a text typed into [`App::input`] — with a review at the end
//! when there are several; a yes or no, and a page to visit, are a page of
//! two answers. Only an answer said out loud is one: Esc puts the question
//! away, which its server hears as neither.

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use super::*;
use crate::llm::mcp::McpQuestion;
use crate::mcp::{BLANK_AGAIN, ElicitAnswer, ElicitAsk, ElicitField, ElicitKind, ElicitUrl};

/// What one row of a page is, for the keys and the renderer both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElicitRow {
    /// The field's text, typed in place.
    Entry,
    /// The i-th option.
    Option(usize),
    /// Leaves a pick without an answer, where it may be.
    Empty,
    /// Confirms a pick of any number.
    Confirm,
    /// A yes: the whole form as it stands, or the page visited.
    Accept,
    /// A no to all of it.
    Decline,
}

/// What a field holds so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElicitDraft {
    /// Its text — but the one on screen, which is in [`App::input`].
    Typed(String),
    /// A text with nothing in it, which the user said is meant.
    Blank,
    /// The options picked, by their place.
    Picked(BTreeSet<usize>),
}

impl ElicitDraft {
    fn of(field: &ElicitField) -> Self {
        match &field.kind {
            ElicitKind::Choice { default, .. } => Self::Picked(default.iter().copied().collect()),
            ElicitKind::Choices { default, .. } => Self::Picked(default.iter().copied().collect()),
            ElicitKind::Text(_) | ElicitKind::Number(_) | ElicitKind::List { .. } => {
                Self::Typed(field.default_text())
            }
        }
    }

    /// The value it gives `field`; `None` leaves it out.
    ///
    /// # Errors
    /// What to change about it.
    pub fn value(&self, field: &ElicitField) -> Result<Option<Value>, String> {
        match self {
            Self::Typed(text) => field.typed(text),
            Self::Blank => Ok(field.blank()),
            Self::Picked(picked) => field.picked(&picked.iter().copied().collect::<Vec<_>>()),
        }
    }
}

/// A server's question, shown where the composer was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElicitPrompt {
    pub question: McpQuestion,
    /// The page on screen: a form's field by its place, then the review when
    /// there are several.
    pub tab: usize,
    /// The highlighted row, an index into [`rows`](Self::rows).
    pub row: usize,
    /// What each field holds so far, in the form's order.
    pub answers: Vec<ElicitDraft>,
    /// What to change about the field on screen, once it was confirmed as
    /// something the server can't be sent.
    pub problem: Option<String>,
    /// The composer's draft, given back when this closes.
    pub(super) saved: SavedDraft,
}

impl ElicitPrompt {
    /// The form's fields; a page to visit has none.
    #[must_use]
    pub fn fields(&self) -> &[ElicitField] {
        match &self.question.asked.ask {
            ElicitAsk::Form(fields) => fields,
            ElicitAsk::Url(_) => &[],
        }
    }

    /// The page the server sends the user to, when that is what it asks.
    #[must_use]
    pub fn url(&self) -> Option<&ElicitUrl> {
        match &self.question.asked.ask {
            ElicitAsk::Form(_) => None,
            ElicitAsk::Url(url) => Some(url),
        }
    }

    /// How many pages there are: one, or a page a field and the review.
    #[must_use]
    pub fn pages(&self) -> usize {
        match self.fields().len() {
            0 | 1 => 1,
            fields => fields + 1,
        }
    }

    /// Is the review of several answers on screen?
    #[must_use]
    pub fn on_review(&self) -> bool {
        self.pages() > 1 && self.tab == self.fields().len()
    }

    /// The field on screen, on a page that has one.
    #[must_use]
    pub fn field(&self) -> Option<&ElicitField> {
        self.fields().get(self.tab)
    }

    /// The rows of the page on screen, in their order.
    #[must_use]
    pub fn rows(&self) -> Vec<ElicitRow> {
        let mut rows = Vec::new();
        match self.field().map(|field| (field, &field.kind)) {
            Some((field, ElicitKind::Choice { options, .. })) => {
                rows.extend((0..options.len()).map(ElicitRow::Option));
                if !field.required {
                    rows.push(ElicitRow::Empty);
                }
            }
            Some((_, ElicitKind::Choices { options, .. })) => {
                rows.extend((0..options.len()).map(ElicitRow::Option));
                rows.push(ElicitRow::Confirm);
            }
            Some(_) => rows.push(ElicitRow::Entry),
            None => rows.push(ElicitRow::Accept),
        }
        rows.push(ElicitRow::Decline);
        rows
    }

    /// The digit that picks each of [`rows`](Self::rows), from 1 to 9: none
    /// on a page that is typed into, and none for the row that confirms, as
    /// on the `AskUserQuestion` modal.
    #[must_use]
    pub fn numbers(&self) -> Vec<Option<usize>> {
        let rows = self.rows();
        let typed = rows.contains(&ElicitRow::Entry);
        let mut next = 0;
        rows.iter()
            .map(|row| {
                if typed || *row == ElicitRow::Confirm {
                    return None;
                }
                next += 1;
                Some(next).filter(|digit| *digit <= 9)
            })
            .collect()
    }

    /// Is the text on screen what keys go to? Then the caret shows.
    #[must_use]
    pub fn typing(&self) -> bool {
        self.rows().get(self.row) == Some(&ElicitRow::Entry)
    }

    /// Does the field on screen take a pick of any number?
    fn picks_any(&self) -> bool {
        matches!(
            self.field().map(|field| &field.kind),
            Some(ElicitKind::Choices { .. })
        )
    }

    /// Does the text on screen take a second line? One with a format, a
    /// number and a list are a line each.
    #[must_use]
    pub fn takes_lines(&self) -> bool {
        matches!(
            self.field().map(|field| &field.kind),
            Some(ElicitKind::Text(text)) if text.format.is_none()
        )
    }

    /// The row a page opens on: what is picked already, or its first.
    fn first_row(&self) -> usize {
        match (self.picks_any(), self.answers.get(self.tab)) {
            (false, Some(ElicitDraft::Picked(picked))) => {
                picked.iter().next().copied().unwrap_or(0)
            }
            _ => 0,
        }
    }

    /// Every value the form has, or the first field that needs another one
    /// and what to change about it.
    fn values(&self) -> Result<Map<String, Value>, (usize, String)> {
        let mut values = Map::new();
        for (at, (field, draft)) in self.fields().iter().zip(&self.answers).enumerate() {
            if let Some(value) = draft.value(field).map_err(|problem| (at, problem))? {
                values.insert(field.key.clone(), value);
            }
        }
        Ok(values)
    }
}

impl App {
    /// The open question of an MCP server, if one waits on the user.
    #[must_use]
    pub const fn elicit(&self) -> Option<&ElicitPrompt> {
        self.elicit.as_ref()
    }

    /// Put an MCP server's question on screen, or behind the modal that is.
    pub fn open_elicit(&mut self, question: McpQuestion) {
        if self.modal_open() {
            self.pending_elicits.push_back(question);
            return;
        }
        let saved = self.make_room_for_modal();
        let answers = match &question.asked.ask {
            ElicitAsk::Form(fields) => fields.iter().map(ElicitDraft::of).collect(),
            ElicitAsk::Url(_) => Vec::new(),
        };
        let mut prompt = ElicitPrompt {
            question,
            tab: 0,
            row: 0,
            answers,
            problem: None,
            saved,
        };
        prompt.row = prompt.first_row();
        self.elicit = Some(prompt);
        self.seat_elicit_text();
    }

    /// Close the open question, the composer's draft back in its place.
    fn close_elicit(&mut self) -> Option<McpQuestion> {
        self.elicit.as_ref()?;
        // What was pasted into the field goes with it.
        self.take_elicit_text();
        let prompt = self.elicit.take()?;
        self.put_draft_back(&prompt.saved);
        Some(prompt.question)
    }

    /// Nobody waits for the question `id` any more — its server stopped
    /// asking, or its turn is over. Said only of one that was on screen, and
    /// by its words: the next the server asks may be in its place already.
    pub fn withdraw_elicit(&mut self, id: u64) {
        self.pending_elicits.retain(|question| question.id != id);
        if self
            .elicit
            .as_ref()
            .is_none_or(|prompt| prompt.question.id != id)
        {
            return;
        }
        if let Some(question) = self.close_elicit() {
            let asked = crate::llm::tools::flatten_one_line(&question.asked.message);
            let which = if asked.is_empty() {
                String::new()
            } else {
                format!(" to “{asked}”")
            };
            self.show_toast(
                format!("{} no longer needs an answer{which}", question.server),
                ToastKind::Info,
            );
        }
        self.open_next_pending();
    }

    /// `server` says the user is done on the page it calls `page`: hand back
    /// the questions that sent them there, now answered. Any other is one
    /// this app doesn't know, or knows to be over.
    pub fn finish_elicit_page(&mut self, server: &str, page: &str) -> Vec<McpQuestion> {
        let is_it = |question: &McpQuestion| {
            question.server == server
                && matches!(
                    &question.asked.ask,
                    ElicitAsk::Url(url) if url.id.as_deref() == Some(page)
                )
        };
        let (mut done, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending_elicits)
            .into_iter()
            .partition(is_it);
        self.pending_elicits = waiting.into();
        if self
            .elicit
            .as_ref()
            .is_some_and(|prompt| is_it(&prompt.question))
        {
            done.extend(self.close_elicit());
            self.open_next_pending();
        }
        done
    }

    /// Put away every question (`/clear`): one that is dropped tells whoever
    /// waits for it so.
    pub(super) fn discard_elicits(&mut self) {
        self.pending_elicits.clear();
        self.close_elicit();
    }

    /// Answer the open question, and put the next modal in its place.
    fn resolve_elicit(&mut self, answer: ElicitAnswer) -> Action {
        let Some(question) = self.close_elicit() else {
            return Action::None;
        };
        self.open_next_pending();
        Action::AnswerMcpQuestion { question, answer }
    }

    /// Say yes: with every value the form has, or — when one of them can't
    /// be sent — go to that field instead, and say what to change.
    fn accept_elicit(&mut self) -> Action {
        self.keep_elicit_text();
        let Some(prompt) = self.elicit.as_ref() else {
            return Action::None;
        };
        if prompt.url().is_some() {
            return self.resolve_elicit(ElicitAnswer::Accept(None));
        }
        match prompt.values() {
            Ok(values) => self.resolve_elicit(ElicitAnswer::Accept(Some(values))),
            Err((at, problem)) => {
                self.turn_elicit_to(at);
                if let Some(prompt) = self.elicit.as_mut() {
                    prompt.problem = Some(problem);
                }
                Action::None
            }
        }
    }

    /// The field on screen is confirmed: go on to the next page, or — it is
    /// the only one — say yes. One the server can't be sent stays, and says
    /// what to change.
    fn confirm_elicit_field(&mut self) -> Action {
        self.keep_elicit_text();
        let Some(prompt) = self.elicit.as_mut() else {
            return Action::None;
        };
        if let (Some(field), Some(draft)) = (prompt.field(), prompt.answers.get(prompt.tab))
            && let Err(problem) = draft.value(field)
        {
            // Said already, and confirmed all the same.
            let is_meant = problem == BLANK_AGAIN && prompt.problem.as_ref() == Some(&problem);
            if !is_meant {
                prompt.problem = Some(problem);
                return Action::None;
            }
            let tab = prompt.tab;
            prompt.answers[tab] = ElicitDraft::Blank;
        }
        if prompt.pages() == 1 {
            return self.accept_elicit();
        }
        let next = prompt.tab + 1;
        self.turn_elicit_to(next);
        Action::None
    }

    /// Show page `tab`, what is typed on this one kept.
    fn turn_elicit_to(&mut self, tab: usize) {
        self.keep_elicit_text();
        if let Some(prompt) = self.elicit.as_mut() {
            prompt.tab = tab.min(prompt.pages() - 1);
            prompt.row = prompt.first_row();
            prompt.problem = None;
        }
        self.seat_elicit_text();
    }

    /// Put the text of the field on screen where it is typed.
    fn seat_elicit_text(&mut self) {
        let text = match self
            .elicit
            .as_ref()
            .and_then(|prompt| prompt.answers.get(prompt.tab))
        {
            Some(ElicitDraft::Typed(text)) => text.clone(),
            _ => String::new(),
        };
        self.input.set_text_with_cursor(&text, text.len());
    }

    /// The text of the field on screen as it would be sent: a large paste
    /// whole, not its placeholder — and what was pasted into the draft set
    /// aside left with it (`docs/input/paste.md`).
    fn take_elicit_text(&mut self) -> String {
        let text = self.input.take();
        crate::paste::expand_pastes_consuming(&text, &mut self.pasted)
    }

    /// Keep what is typed on this page in the answers, and on screen. One
    /// that is meant to be empty stays so until something is typed.
    fn keep_elicit_text(&mut self) {
        let draft = self
            .elicit
            .as_ref()
            .and_then(|prompt| prompt.answers.get(prompt.tab));
        match draft {
            Some(ElicitDraft::Typed(_)) => {}
            Some(ElicitDraft::Blank) if !self.input.text().is_empty() => {}
            _ => return,
        }
        let cursor = self.input.cursor();
        let text = self.take_elicit_text();
        self.input.set_text_with_cursor(&text, cursor);
        if let Some(prompt) = self.elicit.as_mut() {
            let tab = prompt.tab;
            prompt.answers[tab] = ElicitDraft::Typed(text);
        }
    }

    /// Act on `row`, the highlighted one.
    fn activate_elicit_row(&mut self, row: ElicitRow) -> Action {
        let Some(prompt) = self.elicit.as_mut() else {
            return Action::None;
        };
        let any = prompt.picks_any();
        match (row, prompt.answers.get_mut(prompt.tab)) {
            (ElicitRow::Option(at), Some(ElicitDraft::Picked(picked))) if any => {
                if !picked.remove(&at) {
                    picked.insert(at);
                }
                prompt.problem = None;
                Action::None
            }
            (ElicitRow::Option(at), Some(ElicitDraft::Picked(picked))) => {
                *picked = BTreeSet::from([at]);
                self.confirm_elicit_field()
            }
            (ElicitRow::Empty, Some(ElicitDraft::Picked(picked))) => {
                picked.clear();
                self.confirm_elicit_field()
            }
            (ElicitRow::Entry | ElicitRow::Confirm, _) => self.confirm_elicit_field(),
            (ElicitRow::Accept, _) => self.accept_elicit(),
            (ElicitRow::Decline, _) => self.resolve_elicit(ElicitAnswer::Decline),
            (ElicitRow::Option(_) | ElicitRow::Empty, _) => Action::None,
        }
    }

    /// Keys while a server's question is open: all of them.
    ///
    /// ↑/↓ move through the rows, in a text of several lines through those
    /// first; Enter acts on the highlighted one, a digit on its own, Space
    /// ticks; Tab and Shift+Tab go round the pages, ←/→ along them where no
    /// text takes them; `c` copies a page's address. Esc and Ctrl+C put the
    /// question away, from everywhere.
    pub(super) fn on_key_elicit(&mut self, key: KeyEvent) -> Action {
        // The two views that show the conversation the question comes from
        // open over it, as over its sibling modals.
        if let Some(action) = self.on_key_overlay_toggle(key) {
            return action;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if key.code == KeyCode::Esc || (ctrl && key.code == KeyCode::Char('c')) {
            return self.resolve_elicit(ElicitAnswer::Cancel);
        }
        let Some(prompt) = self.elicit.as_ref() else {
            return Action::None;
        };
        let (rows, pages, tab) = (prompt.rows(), prompt.pages(), prompt.tab);
        let row = rows[prompt.row];
        let typing = prompt.typing();
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::BackTab => self.turn_elicit_to((tab + pages - 1) % pages),
            KeyCode::Tab if shift => self.turn_elicit_to((tab + pages - 1) % pages),
            KeyCode::Tab => self.turn_elicit_to((tab + 1) % pages),
            KeyCode::Enter if !(typing && shift && prompt.takes_lines()) => {
                return self.activate_elicit_row(row);
            }
            KeyCode::Up if !typing || self.input.cursor() == 0 => self.move_elicit_row(-1),
            KeyCode::Down if !typing || self.input.on_last_row() => self.move_elicit_row(1),
            _ if typing => self.type_into_elicit(key),
            KeyCode::Home => self.jump_elicit_row(0),
            KeyCode::End => self.jump_elicit_row(rows.len() - 1),
            KeyCode::Left => self.turn_elicit_to(tab.saturating_sub(1)),
            KeyCode::Right => self.turn_elicit_to(tab + 1),
            KeyCode::Char(_) if ctrl => {}
            // Typing beside a text goes on with it.
            KeyCode::Char(_) if rows.contains(&ElicitRow::Entry) => {
                self.jump_elicit_row(0);
                self.type_into_elicit(key);
            }
            KeyCode::Char('c') => {
                if let Some(url) = prompt.url() {
                    return Action::CopyLink(url.url.clone());
                }
            }
            KeyCode::Char(' ') => {
                if prompt.picks_any() && matches!(row, ElicitRow::Option(_)) {
                    return self.activate_elicit_row(row);
                }
            }
            KeyCode::Char(c) => {
                let digit = c.to_digit(10).map(|digit| digit as usize);
                let numbers = prompt.numbers();
                if let Some(at) = numbers
                    .iter()
                    .position(|number| digit.is_some() && *number == digit)
                {
                    self.jump_elicit_row(at);
                    return self.activate_elicit_row(rows[at]);
                }
            }
            _ => {}
        }
        Action::None
    }

    fn move_elicit_row(&mut self, step: isize) {
        if let Some(prompt) = self.elicit.as_mut() {
            prompt.row = wrap_step(prompt.row, prompt.rows().len(), step);
        }
    }

    fn jump_elicit_row(&mut self, row: usize) {
        if let Some(prompt) = self.elicit.as_mut() {
            prompt.row = row;
        }
    }

    /// A key for the text on screen, which edits as the composer does.
    fn type_into_elicit(&mut self, key: KeyEvent) {
        let Some(prompt) = self.elicit.as_mut() else {
            return;
        };
        let breaks_the_line = match key.code {
            KeyCode::Enter => true,
            KeyCode::Char('j') => key.modifiers.contains(KeyModifiers::CONTROL),
            _ => false,
        };
        if breaks_the_line && !prompt.takes_lines() {
            return;
        }
        prompt.problem = None;
        self.edit_amend(key);
    }

    /// A paste goes into the text on screen, on one line where the field is
    /// one, and nowhere on a page of answers.
    pub(super) fn paste_into_elicit(&mut self, pasted: &str) {
        let Some(prompt) = self.elicit.as_mut() else {
            return;
        };
        if !prompt.rows().contains(&ElicitRow::Entry) {
            return;
        }
        prompt.row = 0;
        prompt.problem = None;
        if prompt.takes_lines() {
            self.insert_paste_at_cursor(pasted);
        } else {
            self.insert_paste_at_cursor(&pasted.replace(['\r', '\n'], " "));
        }
    }
}
