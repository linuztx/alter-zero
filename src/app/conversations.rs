//! The conversations the process runs in the background, as the one on
//! screen hears of them. See `docs/sessions/background-conversations.md`.
//!
//! Each background conversation is a whole session of its own, with its own
//! `App`. The boundary reads one at its loop bottom: [`App::background_summary`]
//! turns that `App` and what only the boundary knows of it
//! ([`ConversationFacts`]) into the row the agent command center lists
//! ([`BackgroundConversation`]). Comparing two readings,
//! [`conversation_news`] says what the conversation on screen is told in a
//! toast, and [`left_working_notice`] what a switch away from a working one
//! says.

use std::path::PathBuf;
use std::time::Duration;

use unicode_width::UnicodeWidthChar;

use super::*;

/// What a conversation goes by before anything has been said in it.
pub const CONVERSATION_UNTITLED: &str = "New conversation";

/// The toast a `/resume` raises when it left the working tree as it was,
/// rather than restore the conversation's last checkpoint under another
/// conversation still at work in it.
pub const CHECKPOINT_LEFT_NOTICE: &str = "Code left as it is — another conversation is running";

/// What a failed turn's row says it waits on, before the reason: herdr's
/// words for the same block (`docs/cli/herdr.md`).
const CONVERSATION_FAILED_PREFIX: &str = "Turn failed: ";

/// How much of a conversation's title a toast names, in columns: the rest is
/// cut, so the news after it still shows on one row.
const CONVERSATION_NEWS_TITLE_COLS: usize = 34;

/// What only the boundary knows of a background conversation: its clock,
/// its summary worker and its file, and what its open prompt asks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConversationFacts {
    /// The boundary's handle on its session.
    pub id: u64,
    /// How long its turn has run, by the boundary's clock.
    pub runtime: Duration,
    /// A background summary is being written for it
    /// (`docs/context/background-compaction.md`).
    pub summarizing: bool,
    /// What its open prompt asks, in one line: herdr's message for it
    /// (`herdr::activity`).
    pub waiting: Option<String>,
    /// Why its last turn failed, until it is shown or its next turn starts.
    pub failure: Option<String>,
    /// Its rollout file, once it has one.
    pub path: Option<PathBuf>,
}

impl App {
    /// This conversation as a row of the one on screen: named by its thread
    /// title, else its first message; needing you while a prompt waits or a
    /// failed turn hasn't been seen; working while a turn, an agent or a
    /// summary is under way; ready otherwise, a shell of its still running
    /// or not.
    #[must_use]
    pub fn background_summary(&self, facts: ConversationFacts) -> BackgroundConversation {
        let ConversationFacts {
            id,
            runtime,
            summarizing,
            waiting: prompt,
            failure,
            path,
        } = facts;
        let turn_running = self.turn_active();
        let shells = self.background().len();
        let agents = self
            .agents()
            .iter()
            .filter(|run| crate::herdr::agent_busy(run))
            .count();
        let prompted = prompt.is_some();
        let failed = !prompted && failure.is_some();
        let waiting = prompt
            .or_else(|| failure.map(|reason| format!("{CONVERSATION_FAILED_PREFIX}{reason}")));
        let working = turn_running || agents > 0 || summarizing;
        let state = if waiting.is_some() {
            ConversationState::NeedsYou
        } else if working {
            ConversationState::Working
        } else {
            ConversationState::Ready
        };
        let title = self
            .thread_title()
            .map(str::to_string)
            .or_else(|| crate::session::preview_of(&self.history))
            .unwrap_or_else(|| CONVERSATION_UNTITLED.to_string());
        BackgroundConversation {
            id,
            title,
            state,
            runtime: if turn_running {
                runtime
            } else {
                Duration::ZERO
            },
            waiting,
            agents,
            shells,
            running: working || prompted || shells > 0,
            turn_running,
            failed,
            path,
        }
    }
}

/// What the conversation on screen is told when a background one changes
/// from `before` to `after`: a prompt opening, a turn failing, its work
/// done. Anything else is no news.
#[must_use]
pub fn conversation_news(
    before: &BackgroundConversation,
    after: &BackgroundConversation,
) -> Option<(String, ToastKind)> {
    let name = news_name(&after.title);
    match (before.state, after.state) {
        (ConversationState::NeedsYou, _) => None,
        (_, ConversationState::NeedsYou) if after.failed => {
            let reason = after
                .waiting
                .as_deref()
                .map(|waiting| {
                    waiting
                        .strip_prefix(CONVERSATION_FAILED_PREFIX)
                        .unwrap_or(waiting)
                })
                .unwrap_or_default();
            Some((format!("{name} failed: {reason}"), ToastKind::Error))
        }
        (_, ConversationState::NeedsYou) => Some((format!("{name} needs you"), ToastKind::Info)),
        (ConversationState::Working, ConversationState::Ready) => {
            Some((format!("{name} finished"), ToastKind::Info))
        }
        _ => None,
    }
}

/// What a switch away from `left` says: that it carries on, while it works.
#[must_use]
pub fn left_working_notice(left: &BackgroundConversation) -> Option<String> {
    (left.state == ConversationState::Working)
        .then(|| format!("{} continues in the background", news_name(&left.title)))
}

/// `title` in double quotes, cut to [`CONVERSATION_NEWS_TITLE_COLS`]
/// columns on a `…` against its last word.
fn news_name(title: &str) -> String {
    let width = |ch: char| ch.width().unwrap_or(0);
    if title.chars().map(width).sum::<usize>() <= CONVERSATION_NEWS_TITLE_COLS {
        return format!("\"{title}\"");
    }
    let mut cut = String::new();
    let mut cols = 0;
    for ch in title.chars() {
        cols += width(ch);
        if cols >= CONVERSATION_NEWS_TITLE_COLS {
            break;
        }
        cut.push(ch);
    }
    format!("\"{}…\"", cut.trim_end())
}
