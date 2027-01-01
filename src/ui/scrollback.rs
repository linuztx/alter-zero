//! A purge rebuild, the screen first (`docs/architecture/scrollback-refill.md`).
//!
//! A rebuild writes the whole conversation again, and it used to render every
//! row of it — ten thousand, in a long one — before the terminal was sent the
//! first. The screen shows a few dozen. [`repaint_screen`] renders those, and
//! leaves the rows above them to a [`ScrollbackRefill`]: jobs for a worker,
//! built from the Ctrl+O transcript's ([`TranscriptJob`](super::TranscriptJob)),
//! whose rows go to the terminal as one [`ScrollbackRows`] when all are in.
//!
//! The jobs go newest first. A rebuild keeps so many rows and no more, the
//! newest ones, so where the oldest kept row falls is known only once all the
//! rows under it are rendered.
//!
//! A reply the Ctrl+O page has rendered is copied from it, on the screen and
//! above ([`ReplyRows`]): it looks the same in both, and is most of the work.

use std::collections::VecDeque;

use ratatui::text::Line;

use super::cached_lines::CachedLines;
use super::conversation::{
    Step, banner_tail, keep_last_rows, newest_rows, push_step, settled_reply_rows, step_at,
    step_starts,
};
use super::palette::{active_theme, with_theme};
use super::stream_render::StreamRender;
use super::transcript::ReplyRows;
use crate::app::{HistoryItem, PathDisplay, Theme};
use crate::links::{TargetDisplay, target_display, with_target_display};

/// How many jobs may be out: the worker has the next one at hand, and a
/// rebuild that another overtakes leaves little behind.
const JOBS_OUT: usize = 2;

/// How many steps of the conversation one job takes. Each job costs the loop
/// a wake, and most items are a few rows; but the items go as copies, and
/// one can be a whole file.
const JOB_STEPS: usize = 8;

/// What a purge rebuild is rendered from.
#[derive(Clone, Copy)]
pub struct Rebuild<'a> {
    /// The conversation, as far as it has reached scrollback
    /// ([`committed_history`](super::committed_history)).
    pub history: &'a [HistoryItem],
    /// The reply in flight, while one streams.
    pub streaming: Option<&'a str>,
    /// The width the rows wrap at.
    pub width: u16,
    /// How many rows to keep: the newest ones.
    pub max_rows: usize,
    /// How the working directory's paths read.
    pub paths: &'a PathDisplay,
    /// The `/settings` **Verbose output** row.
    pub verbose: bool,
    /// The replies that are rendered already, at this width and in the
    /// active theme
    /// ([`TranscriptCache::reply_rows`](super::TranscriptCache::reply_rows)).
    pub replies: Option<&'a ReplyRows<'a>>,
}

/// What a purge rebuild writes above the live region: its newest rows, at
/// least `rows` of them where it has that many, and what renders the ones
/// above — `None` when there are none.
///
/// The finished history comes first, then the rows of the reply in flight
/// that won't change any more, which `render` is left as having committed.
/// Those are the newest, so the cap takes from the history before it.
#[must_use]
pub fn repaint_screen(
    rebuild: &Rebuild<'_>,
    render: &mut StreamRender,
    rows: usize,
) -> (Vec<Line<'static>>, Option<ScrollbackRefill>) {
    let &Rebuild {
        history,
        streaming,
        width,
        max_rows,
        paths,
        verbose,
        ..
    } = rebuild;
    let reply = settled_reply_rows(streaming, render, width);
    let mut steps = step_starts(history, paths, verbose);
    let wanted = rows.min(max_rows).saturating_sub(reply.len());
    let (mut tail, left) = newest_rows(rebuild, &steps, wanted);
    tail.extend(reply);
    let tail = keep_last_rows(tail, max_rows);
    let room = max_rows - tail.len();
    if left == 0 || room == 0 {
        return (tail, None);
    }
    let end = steps.get(left).copied().unwrap_or(history.len());
    steps.truncate(left);
    let above = ScrollbackRefill {
        end,
        unsent: left,
        unrendered: left,
        steps,
        out: 0,
        room,
        rows: ScrollbackRows::default(),
        banner: Vec::new(),
        verbose,
        look: Look {
            width,
            paths: paths.clone(),
            theme: active_theme(),
            links: target_display(),
        },
    };
    (tail, Some(above))
}

/// The rows above a rebuilt screen, on their way: [`jobs`](Self::jobs) for a
/// worker, [`accept`](Self::accept) for what it answers, in the order it was
/// asked, and [`finish`](Self::finish) once everything
/// [is rendered](Self::is_rendered).
pub struct ScrollbackRefill {
    /// The first item of each step above the screen, oldest first.
    steps: Vec<usize>,
    /// The item under the last of them, where the screen's own rows start.
    end: usize,
    /// How many of `steps`, counted from the oldest, no job has taken.
    unsent: usize,
    /// How many of them have no rows yet: the ones above, and any a job is
    /// out for.
    unrendered: usize,
    /// How many jobs are out.
    out: usize,
    /// How many rows the cap leaves above the ones rendered.
    room: usize,
    rows: ScrollbackRows,
    /// What stands over all of them, cap or no cap.
    banner: Vec<Line<'static>>,
    verbose: bool,
    look: Look,
}

/// What an item's rows depend on besides the item. The theme and the look of
/// a link are the thread's, so a job carries the ones its rebuild had.
#[derive(Clone)]
struct Look {
    width: u16,
    paths: PathDisplay,
    theme: Theme,
    links: TargetDisplay,
}

impl ScrollbackRefill {
    /// Put `banner` over the conversation, a blank row between them
    /// ([`banner_tail`](super::banner_tail)).
    pub fn under(&mut self, banner: Vec<Line<'static>>) {
        self.banner = banner;
    }

    /// The jobs to hand out now, out of `history` as it stands: whatever was
    /// added to it since the rebuild changes none of them. The `replies` that
    /// are rendered already go along as they are.
    #[must_use]
    pub fn jobs(
        &mut self,
        history: &[HistoryItem],
        replies: Option<&ReplyRows<'_>>,
    ) -> Vec<ScrollbackJob> {
        let mut jobs = Vec::new();
        while self.out < JOBS_OUT && self.unsent > 0 && self.room > 0 {
            jobs.push(self.next_job(history, replies));
            self.out += 1;
        }
        jobs
    }

    /// The job of the newest steps not handed out yet.
    fn next_job(
        &mut self,
        history: &[HistoryItem],
        replies: Option<&ReplyRows<'_>>,
    ) -> ScrollbackJob {
        let replies = replies.filter(|rows| rows.are_in(self.look.width, self.look.theme));
        let mut work = Vec::new();
        while self.unsent > 0 && work.len() < JOB_STEPS {
            let end = self.steps.get(self.unsent).copied().unwrap_or(self.end);
            self.unsent -= 1;
            let start = self.steps[self.unsent];
            // As far as the step went at the rebuild: where a reply being
            // written had the screen to itself, the last one may have been
            // a group that has another read since.
            let history = &history[..end];
            if let Some(reply) = replies.and_then(|rows| rows.of(history, start)) {
                work.push(Work::Reply(reply));
                continue;
            }
            work.push(
                match step_at(history, start, &self.look.paths, self.verbose).0 {
                    Step::Item => Work::Item(Box::new(history[start].clone())),
                    step => {
                        let mut rows = Vec::new();
                        let Look { width, paths, .. } = &self.look;
                        push_step(history, start, step, *width, paths, &mut rows);
                        Work::Rows(rows)
                    }
                },
            );
        }
        ScrollbackJob {
            work,
            look: self.look.clone(),
        }
    }

    /// Take a job's rows in above the ones already here. The jobs are
    /// answered in the order they were handed out.
    pub fn accept(&mut self, done: RenderedScrollback) {
        self.out = self.out.saturating_sub(1);
        self.unrendered = self.unrendered.saturating_sub(done.steps);
        let over = done.rows.len().saturating_sub(self.room);
        self.room -= done.rows.len() - over;
        self.rows.put_above(done.rows, over);
    }

    /// Whether every row there is room for is here.
    #[must_use]
    pub const fn is_rendered(&self) -> bool {
        self.unrendered == 0 || self.room == 0
    }

    /// How many items, from the conversation's first, are still to be
    /// rendered. A history rewritten below that
    /// ([`App::history_standing_since`](crate::app::App::history_standing_since))
    /// no longer has what the screen was rebuilt from.
    #[must_use]
    pub fn items_left(&self) -> usize {
        if self.is_rendered() {
            return 0;
        }
        let under = self.steps.get(self.unrendered);
        under.copied().unwrap_or(self.end)
    }

    /// Everything above the screen, the banner first.
    #[must_use]
    pub fn finish(mut self) -> ScrollbackRows {
        let mut banner = CachedLines::default();
        banner.extend(banner_tail(self.banner, Vec::new()));
        self.rows.put_above(banner, 0);
        self.rows
    }

    /// [`finish`](Self::finish) without the worker, whose answers are not
    /// waited for: what is not here yet is rendered on the spot. For leaving
    /// the app.
    #[must_use]
    pub fn render_now(
        mut self,
        history: &[HistoryItem],
        replies: Option<&ReplyRows<'_>>,
    ) -> ScrollbackRows {
        self.unsent = self.unrendered;
        while !self.is_rendered() {
            let done = self.next_job(history, replies).run();
            self.accept(done);
        }
        self.finish()
    }
}

/// Some of the steps above a rebuilt screen, for a worker to render.
pub struct ScrollbackJob {
    /// Newest first, as they were taken.
    work: Vec<Work>,
    look: Look,
}

/// One step of a [`ScrollbackJob`].
enum Work {
    /// A collapsed group's line, or a parallel run's: it counts over the
    /// whole history, which the loop has, and there is nothing to it.
    Rows(Vec<Line<'static>>),
    /// An item alone, which may be a file through the grammar.
    Item(Box<HistoryItem>),
    /// A reply that has been through it.
    Reply(CachedLines),
}

impl ScrollbackJob {
    /// Render the steps: the rows a rebuild would have rendered on the loop,
    /// compacted on the thread that rendered them.
    #[must_use]
    pub fn run(self) -> RenderedScrollback {
        let Look {
            width,
            paths,
            theme,
            links,
        } = self.look;
        let steps = self.work.len();
        let mut rows = CachedLines::default();
        with_theme(theme, || {
            with_target_display(links, || {
                for work in self.work.into_iter().rev() {
                    match work {
                        Work::Rows(ready) => rows.extend(ready),
                        Work::Reply(ready) => rows.append(ready),
                        Work::Item(item) => {
                            let item = std::slice::from_ref(&*item);
                            let mut lines = Vec::new();
                            push_step(item, 0, Step::Item, width, &paths, &mut lines);
                            rows.extend(lines);
                        }
                    }
                }
            });
        });
        RenderedScrollback { steps, rows }
    }
}

/// A [`ScrollbackJob`]'s rows, for [`ScrollbackRefill::accept`].
pub struct RenderedScrollback {
    /// How many steps they are.
    steps: usize,
    rows: CachedLines,
}

/// Rendered rows on their way into the terminal's scrollback, oldest first.
/// Kept compact, and let go a chunk at a time as they are written: a long
/// conversation's are thousands (`docs/performance/memory.md`).
#[derive(Default)]
pub struct ScrollbackRows {
    /// Each with how many of its rows, from its first, are not to be written
    /// or have been.
    chunks: VecDeque<(CachedLines, usize)>,
}

impl ScrollbackRows {
    /// Whether every row has been taken.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// Put `rows` above the ones here, but for the first `over` of them.
    fn put_above(&mut self, rows: CachedLines, over: usize) {
        if over < rows.len() {
            self.chunks.push_front((rows, over));
        }
    }
}

impl Iterator for ScrollbackRows {
    type Item = Line<'static>;

    fn next(&mut self) -> Option<Self::Item> {
        let (rows, at) = self.chunks.front_mut()?;
        let row = rows.owned_range(*at..*at + 1).pop();
        *at += 1;
        if *at >= rows.len() {
            self.chunks.pop_front();
        }
        row
    }
}

impl From<Vec<Line<'static>>> for ScrollbackRows {
    fn from(lines: Vec<Line<'static>>) -> Self {
        let mut rows = CachedLines::default();
        rows.extend(lines);
        let mut above = Self::default();
        above.put_above(rows, 0);
        above
    }
}
