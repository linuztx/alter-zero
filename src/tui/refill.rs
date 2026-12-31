//! The scrollback behind a rebuilt screen, the loop's half of it
//! (`docs/architecture/scrollback-refill.md`).
//!
//! A purge rebuild paints the screen first and owes the terminal's
//! scrollback the rows above it (`InlineViewport::reflow_screen`). They are
//! rendered by the worker that renders the Ctrl+O transcript's, a few items
//! at a time ([`Session::feed_refill`]), and written a slice at a time
//! between the frames ([`Session::refill_scrollback`]), each due by the
//! clock. A key pressed meanwhile waits behind one slice, never behind the
//! conversation.

use std::io;
use std::time::{Duration, Instant};

use alter_zero::app::{App, HistoryItem, View};
use alter_zero::term;
use alter_zero::ui;

use super::Session;

/// How a scrollback is written: how much at a time, and how soon again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pace {
    /// About how many bytes one slice is, at most ([`Refill::written`]).
    slice: usize,
    /// How long after a slice the next one is due.
    every: Duration,
    /// How long after a key: what it did is on its way first, and so is the
    /// next one of somebody typing.
    after_key: Duration,
}

impl Pace {
    /// To a terminal that holds the writer up for as long as it is behind,
    /// as one on this machine does.
    const NEAR: Self = Self {
        slice: 64 * 1024,
        every: Duration::from_millis(4),
        after_key: Duration::ZERO,
    };

    /// To one at the other end of an ssh connection. That takes megabytes in
    /// before it holds anybody up, and whatever is written after them waits
    /// until they are through — a key's echo, for seconds. Half a megabyte a
    /// second is less than the line carries, as a rule, so a slice is gone by
    /// the time the next is written; and while somebody types there are none,
    /// so a slower line catches up.
    const FAR: Self = Self {
        slice: 16 * 1024,
        every: Duration::from_millis(32),
        after_key: Duration::from_millis(500),
    };
}

/// How long writing one slice may hold the loop up. A terminal that takes
/// longer over it is given less at a time.
const HELD_UP: Duration = Duration::from_millis(8);

/// The least a slice is cut down to, about a dozen rows.
const LEAST_SLICE: usize = 4 * 1024;

/// What the last rebuild left to be done for the scrollback.
pub(crate) struct Refill {
    /// Which rebuild that was. The worker's answer to an earlier one is
    /// dropped: its rows are the new one's too, or gone.
    round: u64,
    /// The rows being rendered, and the generation `App::history` had when
    /// they were asked for — `None` once the terminal has them all.
    rendering: Option<(u64, ui::ScrollbackRefill)>,
    pace: Pace,
    /// About how many bytes the next slice is.
    slice: usize,
    /// When it may go out.
    from: Instant,
}

impl Refill {
    /// Nothing owed yet, to the terminal this process was started in.
    pub(crate) fn new() -> Self {
        let far = term::over_ssh(|name| std::env::var_os(name));
        let pace = if far { Pace::FAR } else { Pace::NEAR };
        Self::at(pace, Instant::now())
    }

    const fn at(pace: Pace, now: Instant) -> Self {
        Self {
            round: 0,
            rendering: None,
            pace,
            slice: pace.slice,
            from: now,
        }
    }

    /// The user typed: the slices wait for what that does.
    pub(crate) fn hold(&mut self, now: Instant) {
        self.from = self.from.max(now + self.pace.after_key);
    }

    /// A slice is out as of `now`, and writing it took `took`.
    fn written(&mut self, now: Instant, took: Duration) {
        self.from = self.from.max(now + self.pace.every);
        if took > HELD_UP {
            self.slice = (self.slice / 2).max(LEAST_SLICE);
        } else if took < HELD_UP / 4 {
            self.slice = (self.slice * 2).min(self.pace.slice);
        }
    }
}

impl Session<'_> {
    /// The screen has been rebuilt, and `above` renders what goes over it:
    /// `None` where the terminal was given every row there is.
    pub(super) fn begin_refill(&mut self, above: Option<ui::ScrollbackRefill>) {
        let generation = self.app.history_generation();
        self.refill.round += 1;
        self.refill.rendering = above.map(|rows| (generation, rows));
    }

    /// Whether the rows a rebuild left above the screen are still being
    /// rendered.
    pub(crate) const fn refill_rendering(&self) -> bool {
        self.refill.rendering.is_some()
    }

    /// Whether what the scrollback is owed can't be written after all, and
    /// the screen has to be rebuilt again: the history was rewritten under
    /// the items still to be rendered, or a picture is on the screen that
    /// the rows passing under it would cut.
    pub(crate) fn refill_overtaken(&self) -> bool {
        let rewritten = self
            .refill
            .rendering
            .as_ref()
            .is_some_and(|(generation, rows)| {
                // An agent's own is cut only by a rebuild of its view.
                let standing = match self.app.viewed_agent() {
                    Some(run) => run.history.len(),
                    None => self.app.history_standing_since(*generation),
                };
                standing < rows.items_left()
            });
        rewritten || (self.term.owes_scrollback() && !self.term.can_refill_scrollback())
    }

    /// Hand the worker the next items to render, at the loop's bottom: each
    /// answer brings it here again.
    pub(crate) fn feed_refill(&mut self) {
        if self.refill_overtaken() {
            // The inline view's next frame rebuilds the screen, and begins
            // again. An overlay's return paints one.
            if self.app.view == View::Conversation {
                self.frame.schedule_frame();
            }
            return;
        }
        let (Some(worker), Some((_, rows))) = (&self.render_worker, &mut self.refill.rendering)
        else {
            return;
        };
        let width = self.term.screen().width;
        let replies = shown_replies(&self.app, &mut self.transcript, width);
        let jobs = rows.jobs(shown_history(&self.app), replies.as_ref());
        worker.send_scrollback(self.refill.round, jobs);
    }

    /// Rows back from the worker. With the last of them the terminal gets
    /// them all, and the slices can start.
    pub(crate) fn on_scrollback_rows(&mut self, round: u64, done: ui::RenderedScrollback) {
        if round != self.refill.round {
            return;
        }
        if let Some((_, rows)) = &mut self.refill.rendering {
            rows.accept(done);
        }
        let rendered = self
            .refill
            .rendering
            .take_if(|(_, rows)| rows.is_rendered());
        if let Some((_, rows)) = rendered {
            self.term.hand_scrollback(rows.finish());
        }
    }

    /// When the next slice is due, while there is one the terminal can take.
    pub(crate) fn refill_due(&self) -> Option<Instant> {
        (self.app.view == View::Conversation && self.term.takes_scrollback())
            .then_some(self.refill.from)
    }

    /// Write the next slice.
    pub(crate) fn refill_scrollback(&mut self) -> io::Result<()> {
        let started = Instant::now();
        self.term.refill_scrollback(self.refill.slice)?;
        let now = Instant::now();
        self.refill.written(now, now - started);
        Ok(())
    }

    /// Leaving the app: render what the worker has not, so the terminal is
    /// given back with the whole conversation in its scrollback
    /// (`InlineViewport::restore` writes it).
    pub(crate) fn settle_refill(&mut self) {
        if self.refill_overtaken() {
            return;
        }
        if let Some((_, rows)) = self.refill.rendering.take() {
            let width = self.term.screen().width;
            let replies = shown_replies(&self.app, &mut self.transcript, width);
            let rows = rows.render_now(shown_history(&self.app), replies.as_ref());
            self.term.hand_scrollback(rows);
        }
    }
}

/// The conversation on the inline screen, which the last rebuild wrote: the
/// viewed agent's, or the main one. Going from one to the other is a rebuild.
fn shown_history(app: &App) -> &[HistoryItem] {
    match app.viewed_agent() {
        Some(run) => &run.history,
        None => &app.history,
    }
}

/// Its replies, as far as the Ctrl+O page has them at `width`: an agent's own
/// page is made when it is opened, and kept nowhere.
fn shown_replies<'a>(
    app: &App,
    transcript: &'a mut ui::TranscriptCache,
    width: u16,
) -> Option<ui::ReplyRows<'a>> {
    match app.viewed_agent() {
        Some(_) => None,
        None => transcript.reply_rows(app, width),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_holds_the_slices_up_only_where_its_echo_would_wait_for_them() {
        let now = Instant::now();
        let mut far = Refill::at(Pace::FAR, now);
        far.hold(now);
        assert_eq!(far.from, now + Pace::FAR.after_key);
        // A slice that was out before the key puts the next off by less.
        far.written(now, Duration::ZERO);
        assert_eq!(far.from, now + Pace::FAR.after_key);
        // A terminal that pushes back holds the writer up itself.
        let mut near = Refill::at(Pace::NEAR, now);
        near.hold(now);
        assert_eq!(near.from, now);
        near.written(now, Duration::ZERO);
        assert_eq!(near.from, now + Pace::NEAR.every);
    }

    #[test]
    fn over_ssh_the_slices_come_to_half_a_megabyte_a_second() {
        // Enough that the longest rebuild is through in a few seconds, and
        // little enough that a line of four megabits keeps up with it.
        let a_second = |pace: Pace| pace.slice * 1000 / pace.every.as_millis() as usize;
        assert_eq!(a_second(Pace::FAR), 512 * 1000);
        assert!(a_second(Pace::NEAR) >= 10 * a_second(Pace::FAR));
    }

    #[test]
    fn over_ssh_nothing_goes_out_while_somebody_types() {
        // Two hundred characters a minute is a key every 300 ms. On a line
        // slower than the slices each key would find more of them ahead of it.
        assert!(Pace::FAR.after_key > Duration::from_millis(300));
    }

    #[test]
    fn a_terminal_that_holds_the_writer_up_is_given_less_at_a_time() {
        // A web terminal's relay, say, that takes a megabyte a second and
        // blocks the writer past that: a slice comes down to what it takes
        // in within HELD_UP, and a key never waits longer.
        let now = Instant::now();
        let mut refill = Refill::at(Pace::NEAR, now);
        let takes = |slice: usize| Duration::from_micros(slice as u64);
        for _ in 0..8 {
            refill.written(now, takes(refill.slice));
        }
        assert!(takes(refill.slice) <= HELD_UP, "{} bytes", refill.slice);
        // One that can't take even the least is still given that.
        for _ in 0..8 {
            refill.written(now, Duration::from_secs(1));
        }
        assert_eq!(refill.slice, LEAST_SLICE);
        // And one that has caught up is given more again, up to the pace.
        for _ in 0..8 {
            refill.written(now, Duration::ZERO);
        }
        assert_eq!(refill.slice, Pace::NEAR.slice);
    }
}
