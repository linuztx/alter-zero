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
use alter_zero::term::ssh::{self, SshLine};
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

    /// To one at the other end of an ssh connection. That takes about a
    /// megabyte in before it holds anybody up, and whatever is written after
    /// it waits until it is through — a key's echo, for a second and more.
    /// Half a megabyte a second is less than the line carries, as a rule, so
    /// a slice is gone by the time the next is written; and while somebody
    /// types there are none, so a slower line catches up.
    const FAR: Self = Self {
        slice: 16 * 1024,
        every: Duration::from_millis(32),
        after_key: Duration::from_millis(500),
    };

    /// The same where the kernel says how the connection is doing
    /// ([`SshLine`]). A slice then waits for the line to have room, however
    /// slow it is, and they need not come slower than a quick one takes them.
    /// Two megabytes a second is short of the quickest: the connection may
    /// end at a host in between, and the slow part of the way lie behind it.
    const WATCHED: Self = Self {
        every: Duration::from_millis(8),
        ..Self::FAR
    };
}

/// How long writing one slice may hold the loop up. A terminal that takes
/// longer over it is given less at a time.
const HELD_UP: Duration = Duration::from_millis(8);

/// The least a slice is cut down to, about a dozen rows.
const LEAST_SLICE: usize = 4 * 1024;

/// How soon a line that is full is looked at again: each time twice as long
/// after the last, up to the longest.
const FIRST_LOOK: Duration = Duration::from_millis(8);
const LAST_LOOK: Duration = Duration::from_millis(128);

/// How long a line can be full before it is given a slice all the same.
const FULL_FOR_GOOD: Duration = Duration::from_secs(1);

/// What the last rebuild left to be done for the scrollback.
pub(crate) struct Refill {
    /// Which rebuild that was. The worker's answer to an earlier one is
    /// dropped: its rows are the new one's too, or gone.
    round: u64,
    /// The rows being rendered, and the generation `App::history` had when
    /// they were asked for — `None` once the terminal has them all.
    rendering: Option<(u64, ui::ScrollbackRefill)>,
    /// How they are written, looked into once there are any
    /// ([`pace`](Self::pace)): in most sessions there never are.
    pace: Option<Pace>,
    /// The connection the slices go down, over ssh, for as long as the kernel
    /// says how it is doing.
    line: Option<SshLine>,
    /// How soon to look at it again while it is full, and since when it is.
    look: Duration,
    full_since: Option<Instant>,
    /// About how many bytes the next slice is.
    slice: usize,
    /// When it may go out, as far as the last one goes, and when the user
    /// last typed.
    from: Instant,
    typed: Instant,
}

impl Refill {
    /// Nothing owed yet.
    pub(crate) fn new() -> Self {
        let now = Instant::now();
        Self {
            round: 0,
            rendering: None,
            pace: None,
            line: None,
            look: FIRST_LOOK,
            full_since: None,
            slice: 0,
            from: now,
            typed: now,
        }
    }

    /// The pace for the terminal this process was started in. How far off
    /// that is, the first to ask finds out.
    fn pace(&mut self) -> Pace {
        if let Some(pace) = self.pace {
            return pace;
        }
        let var = |name: &str| std::env::var_os(name);
        self.line = var("SSH_CONNECTION").and_then(|names| SshLine::named(names.to_str()?));
        self.take_pace(if self.line.is_some() {
            Pace::WATCHED
        } else if ssh::over_ssh(var) || ssh::under_sshd() {
            Pace::FAR
        } else {
            Pace::NEAR
        })
    }

    fn take_pace(&mut self, pace: Pace) -> Pace {
        self.slice = pace.slice;
        *self.pace.insert(pace)
    }

    /// The user typed: the slices wait for what that does.
    pub(crate) fn hold(&mut self, now: Instant) {
        self.typed = now;
    }

    /// When the next slice is due.
    fn due(&mut self) -> Instant {
        self.from.max(self.typed + self.pace().after_key)
    }

    /// Whether the line has room for a slice at `now`, by what the kernel
    /// says of it: that it is `full`, or isn't, or nothing. If it is, it is
    /// looked at again a little later.
    ///
    /// One that is full for good is carrying something else as well, and is
    /// given a slice every so often. One the kernel says nothing about is
    /// given the pace of a slow one from then on.
    fn has_room(&mut self, full: Option<bool>, now: Instant) -> bool {
        let since = *self.full_since.get_or_insert(now);
        if full == Some(true) && now - since < FULL_FOR_GOOD {
            self.from = now + self.look;
            self.look = (self.look * 2).min(LAST_LOOK);
            return false;
        }
        if full.is_none() {
            self.line = None;
            self.take_pace(Pace::FAR);
        }
        self.look = FIRST_LOOK;
        self.full_since = None;
        true
    }

    /// A slice is out as of `now`, and writing it took `took`.
    fn written(&mut self, now: Instant, took: Duration) {
        let pace = self.pace();
        self.from = now + pace.every;
        if took > HELD_UP {
            self.slice = (self.slice / 2).max(LEAST_SLICE);
        } else if took < HELD_UP / 4 {
            self.slice = (self.slice * 2).min(pace.slice);
        }
    }
}

impl Session<'_> {
    /// The screen has been rebuilt, and `above` renders what goes over it:
    /// `None` where nothing is left to render. The scrollback can be owed
    /// rows all the same, which the terminal was given.
    pub(super) fn begin_refill(&mut self, above: Option<ui::ScrollbackRefill>) {
        let generation = self.app.history_generation();
        self.refill.round += 1;
        self.refill.rendering = above.map(|rows| (generation, rows));
        self.refill.full_since = None;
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
    pub(crate) fn refill_due(&mut self) -> Option<Instant> {
        (self.app.view == View::Conversation && self.term.takes_scrollback())
            .then(|| self.refill.due())
    }

    /// Write the next slice.
    pub(crate) fn refill_scrollback(&mut self) -> io::Result<()> {
        if let Some(line) = &mut self.refill.line {
            let full = line.is_full();
            if !self.refill.has_room(full, Instant::now()) {
                return Ok(());
            }
        }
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
        loop {
            // What can't be written any more is in the rebuild the next frame
            // would have made, so that is made now. Not under an overlay,
            // which only an error leaves up: the screen to rebuild isn't the
            // one shown.
            if self.refill_overtaken()
                && (self.app.view != View::Conversation || self.repaint_active_view().is_err())
            {
                return;
            }
            let Some((_, rows)) = self.refill.rendering.take() else {
                return;
            };
            let width = self.term.screen().width;
            let replies = shown_replies(&self.app, &mut self.transcript, width);
            let rows = rows.render_now(shown_history(&self.app), replies.as_ref());
            self.term.hand_scrollback(rows);
            // Once more: with a picture among them that is drawn over the
            // cells, they can't be written either.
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

    /// A refill at `pace` that has written nothing yet as of `now`.
    fn refill_at(pace: Pace, now: Instant) -> Refill {
        let mut refill = Refill::new();
        refill.take_pace(pace);
        (refill.from, refill.typed) = (now, now);
        refill
    }

    #[test]
    fn a_key_holds_the_slices_up_only_where_its_echo_would_wait_for_them() {
        let now = Instant::now();
        let mut far = refill_at(Pace::FAR, now);
        far.hold(now);
        assert_eq!(far.due(), now + Pace::FAR.after_key);
        // A slice that was out before the key puts the next off by less.
        far.written(now, Duration::ZERO);
        assert_eq!(far.due(), now + Pace::FAR.after_key);
        // A terminal that pushes back holds the writer up itself.
        let mut near = refill_at(Pace::NEAR, now);
        near.hold(now);
        assert_eq!(near.due(), now);
        near.written(now, Duration::ZERO);
        assert_eq!(near.due(), now + Pace::NEAR.every);
    }

    #[test]
    fn the_first_slice_there_is_finds_the_pace() {
        // Rows can be owed with none of them left to render: those the newest
        // two screens have over the one that shows. A pace looked into where
        // the rendering starts is missing then, and the slices were of no
        // bytes, one right after the other.
        let now = Instant::now();
        let mut refill = Refill::new();
        refill.due();
        assert!(refill.slice >= LEAST_SLICE, "{} bytes", refill.slice);
        refill.written(now, Duration::ZERO);
        assert!(refill.due() > now);
    }

    #[test]
    fn the_key_a_rebuild_comes_of_holds_its_slices_up_as_well() {
        // The first one looks into how far off the terminal is, and the Enter
        // that asked for it was pressed before that was known.
        let enter = Instant::now();
        let mut refill = Refill::new();
        refill.hold(enter);
        assert_eq!(refill.pace, None, "nobody has asked yet");
        refill.pace = Some(Pace::FAR);
        assert_eq!(refill.due(), enter + Pace::FAR.after_key);
    }

    #[test]
    fn over_ssh_the_slices_come_to_half_a_megabyte_a_second() {
        // Enough that the longest rebuild is through in a few seconds, and
        // little enough that a line of four megabits keeps up with it.
        let a_second = |pace: Pace| pace.slice * 1000 / pace.every.as_millis() as usize;
        assert_eq!(a_second(Pace::FAR), 512 * 1000);
        assert!(a_second(Pace::NEAR) >= 10 * a_second(Pace::FAR));
        // Down a line that is watched they can come faster: they stop where
        // it does.
        assert_eq!(a_second(Pace::WATCHED), 4 * a_second(Pace::FAR));
    }

    #[test]
    fn a_line_that_is_full_is_given_nothing_more_for_now() {
        // Whatever is written while it is full waits in the server's socket,
        // and the next key's echo behind it.
        let now = Instant::now();
        let mut refill = refill_at(Pace::WATCHED, now);
        assert!(refill.has_room(Some(false), now));
        assert_eq!(refill.from, now, "a slice goes out");
        assert!(!refill.has_room(Some(true), now));
        let first = refill.from - now;
        assert!(first <= Pace::WATCHED.every, "looked at again soon");
        // Each look is later than the last, up to a point, so that a
        // connection standing still costs next to nothing to watch…
        let (mut at, mut last, mut looks) = (refill.from, first, 1);
        while !refill.has_room(Some(true), at) {
            let after = refill.from - at;
            assert!(after > last || after == LAST_LOOK);
            (at, last, looks) = (refill.from, after, looks + 1);
        }
        assert!(looks < 20, "looked at {looks} times");
        // …and one that stays full is carrying something else as well, a copy
        // over the same connection, say: a slice goes out all the same, now
        // and then. A line that is merely slow gets through what it has long
        // before, at sixteen kilobytes a second and up.
        let waited = (at - now).as_millis();
        assert!((1000..1300).contains(&waited), "after {waited} ms");
        assert!(!refill.has_room(Some(true), at));
        assert_eq!(refill.from - at, first, "and the next is waited for afresh");
        // One that has room again is given the next slice at once.
        assert!(refill.has_room(Some(false), refill.from));
        assert_eq!(refill.pace, Some(Pace::WATCHED));
    }

    #[test]
    fn a_line_nobody_can_see_is_taken_for_a_slow_one() {
        // A session in a tmux that is attached over another connection now.
        let now = Instant::now();
        let mut refill = refill_at(Pace::WATCHED, now);
        assert!(refill.has_room(None, now), "a slice goes out");
        assert_eq!(refill.pace, Some(Pace::FAR), "and the next by the clock");
        assert!(refill.line.is_none(), "without looking again");
    }

    #[test]
    fn over_ssh_nothing_goes_out_while_somebody_types() {
        // Two hundred characters a minute is a key every 300 ms. On a line
        // slower than the slices each key would find more of them ahead of it.
        for pace in [Pace::FAR, Pace::WATCHED] {
            assert!(pace.after_key > Duration::from_millis(300));
        }
    }

    #[test]
    fn a_terminal_that_holds_the_writer_up_is_given_less_at_a_time() {
        // A web terminal's relay, say, that takes a megabyte a second and
        // blocks the writer past that: a slice comes down to what it takes
        // in within HELD_UP, and a key never waits longer.
        let now = Instant::now();
        let mut refill = refill_at(Pace::NEAR, now);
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
