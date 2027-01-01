//! A rebuild's rows, the screen's first and the rest by jobs
//! (`docs/architecture/scrollback-refill.md`).

use super::message::segmented_history;
use super::transcript::{job_fixture, warm_through_jobs};
use super::*;
use crate::app::Theme;
use crate::links::{TargetDisplay, with_target_display};
use crate::ui::assistant::fed_lines;

static PATHS: PathDisplay = PathDisplay::VERBATIM;

/// A conversation of every kind of step, several screens long.
fn long_history() -> Vec<HistoryItem> {
    (0..6).flat_map(|_| segmented_history()).collect()
}

/// `count` replies of two lines each, which are three rows apiece.
fn replies(count: usize) -> Vec<HistoryItem> {
    (0..count)
        .map(|i| msg(Role::Assistant, &format!("reply {i}\nits second line")))
        .collect()
}

fn rebuild(history: &[HistoryItem]) -> Rebuild<'_> {
    Rebuild {
        history,
        streaming: None,
        width: 40,
        max_rows: 10_000,
        paths: &PATHS,
        verbose: true,
        replies: None,
    }
}

fn banner() -> Vec<Line<'static>> {
    vec![Line::raw("LOGO"), Line::raw("hello")]
}

/// What a rebuild wrote when it wrote everything at once.
fn whole(rebuild: &Rebuild<'_>) -> Vec<Line<'static>> {
    let (tail, above) = repaint_screen(rebuild, &mut StreamRender::new(), rebuild.max_rows);
    assert!(above.is_none(), "rows left over a rebuild asked for whole");
    banner_tail(banner(), tail)
}

/// Run a refill to its end on this thread, the loop's way: hand the jobs
/// out, render them, take them back.
fn refilled(refill: ScrollbackRefill, history: &[HistoryItem]) -> Vec<Line<'static>> {
    refilled_with(refill, history, None)
}

/// [`refilled`], the transcript's rows of the replies at hand.
fn refilled_with(
    mut refill: ScrollbackRefill,
    history: &[HistoryItem],
    replies: Option<&ReplyRows<'_>>,
) -> Vec<Line<'static>> {
    refill.under(banner());
    while !refill.is_rendered() {
        let jobs = refill.jobs(history, replies);
        assert!(!jobs.is_empty(), "rows to render and no job for them");
        for job in jobs {
            refill.accept(job.run());
        }
    }
    refill.finish().collect()
}

#[test]
fn the_screens_rows_and_the_ones_above_them_are_the_whole_rebuild() {
    // The rows are the same however they are come by — the screen's on the
    // loop, the rest by jobs, the banner over them — whatever the screen or
    // the cap cuts through: a group, an exec cell, a parallel run.
    let history = long_history();
    let reply = "the reply in flight\n\nits second paragraph\nand a line still grow";
    for verbose in [true, false] {
        for (streaming, width) in [(None, 24), (Some(reply), 80)] {
            for max_rows in [1, 40, 10_000] {
                for rows in [1, 5, 33] {
                    let rebuild = Rebuild {
                        streaming,
                        width,
                        max_rows,
                        verbose,
                        ..rebuild(&history)
                    };
                    let case = format!("{verbose} {width} {max_rows} {rows}");
                    let (tail, above) = repaint_screen(&rebuild, &mut StreamRender::new(), rows);
                    assert!(tail.len() >= rows.min(max_rows), "{case}: a screenful");
                    if max_rows == 10_000 || max_rows <= rows {
                        assert_eq!(above.is_some(), max_rows > rows, "{case}: rows above");
                    }
                    let mut all = match above {
                        Some(refill) => refilled(refill, &history),
                        None => banner_tail(banner(), Vec::new()),
                    };
                    all.extend(tail);
                    assert_eq!(all, whole(&rebuild), "{case}");
                }
            }
        }
    }
}

#[test]
fn a_rebuild_renders_no_more_than_the_screens_rows_before_it_paints() {
    // The lag after a rewind: every row of a long conversation was rendered,
    // its code highlighted, before the terminal was sent the first of them.
    let history = replies(200);
    let before = fed_lines();
    let (tail, above) = repaint_screen(&rebuild(&history), &mut StreamRender::new(), 30);
    let fed = fed_lines() - before;
    assert_eq!(tail.len(), 30);
    assert!(
        fed <= 20,
        "rendered {fed} reply lines for a screen of 30 rows"
    );
    assert!(above.is_some(), "the rest is still to come");
}

#[test]
fn the_jobs_stop_where_the_cap_does() {
    // A conversation far past the cap: its oldest replies are never rendered
    // to be thrown away.
    let history = replies(1_000);
    let capped = Rebuild {
        max_rows: 120,
        ..rebuild(&history)
    };
    let before = fed_lines();
    let (tail, above) = repaint_screen(&capped, &mut StreamRender::new(), 30);
    let rows = refilled(above.expect("rows above the screen"), &history);
    let fed = fed_lines() - before;
    assert_eq!(rows.len() + tail.len(), 120 + banner().len() + 1);
    assert!(
        fed <= 400,
        "rendered {fed} of 2,000 reply lines for 120 rows"
    );
}

#[test]
fn a_job_renders_in_the_theme_the_rebuild_was_asked_in() {
    // The theme and the links' look are the loop thread's; the worker's own
    // would paint the scrollback in the default ones.
    let mut history = vec![msg(Role::Assistant, "see [the docs](https://example.com)")];
    history.extend(long_history());
    let asked = rebuild(&history);
    let ((tail, above), expected) = with_theme(Theme::Latte, || {
        with_target_display(TargetDisplay::Hidden, || {
            let screen = repaint_screen(&asked, &mut StreamRender::new(), 10);
            (screen, whole(&asked))
        })
    });
    let mut rows = refilled(above.expect("rows above the screen"), &history);
    rows.extend(tail);
    assert_eq!(rows, expected);
}

#[test]
fn the_steps_stay_the_rebuilds_own_while_the_conversation_goes_on() {
    // One read, under a reply that had the whole screen when it was rebuilt.
    // The stream broke off, the retry read a second file, and the two are one
    // group by the time the first is rendered.
    let read = |path: &str| HistoryItem::Tool(tool("Read", path, ToolStatus::Ok, "1 x"));
    let history = vec![msg(Role::User, "look around"), read("a.rs")];
    let reply = "a line of the reply\n".repeat(20);
    let asked = Rebuild {
        verbose: false,
        streaming: Some(&reply),
        ..rebuild(&history)
    };
    let expected = whole(&asked);
    let (tail, above) = repaint_screen(&asked, &mut StreamRender::new(), 5);
    let refill = above.expect("rows above the screen");
    let mut grown = history.clone();
    grown.push(read("b.rs"));
    let mut rows = refilled(refill, &grown);
    rows.extend(tail);
    assert_eq!(rows, expected);
}

#[test]
fn a_refill_says_which_items_it_still_has_to_read() {
    // A rewind that cuts under them has taken what it was rendering: the
    // screen has to be rebuilt instead.
    let history = replies(200);
    let (_, above) = repaint_screen(&rebuild(&history), &mut StreamRender::new(), 30);
    let mut refill = above.expect("rows above the screen");
    assert_eq!(refill.items_left(), 190, "the screen took the last ten");
    let jobs = refill.jobs(&history, None);
    assert_eq!(refill.items_left(), 190, "handed out is not rendered");
    let mut left = refill.items_left();
    for job in jobs {
        refill.accept(job.run());
        assert!(refill.items_left() < left, "each job took some");
        left = refill.items_left();
    }
    let _ = refilled(refill, &history);
}

#[test]
fn what_is_left_can_be_rendered_on_the_spot() {
    // Leaving the app: the rows go into the scrollback before the terminal
    // is given back, and nothing waits for the worker, jobs out or not.
    let history = long_history();
    let asked = rebuild(&history);
    let (tail, above) = repaint_screen(&asked, &mut StreamRender::new(), 10);
    let mut refill = above.expect("rows above the screen");
    refill.under(banner());
    let mut jobs = refill.jobs(&history, None).into_iter();
    refill.accept(jobs.next().expect("a job").run());
    let mut rows: Vec<Line<'static>> = refill.render_now(&history, None).collect();
    rows.extend(tail);
    assert_eq!(rows, whole(&asked));
}

#[test]
fn a_rebuild_takes_the_replies_the_transcript_has() {
    // A reply is the grammar's work and looks the same on the Ctrl+O page,
    // which has it rendered. Every rebuild put them all through it again.
    let app = job_fixture();
    let mut transcript = TranscriptCache::new();
    warm_through_jobs(&mut transcript, &app, 40);
    for verbose in [true, false] {
        for quitting in [false, true] {
            let plain = Rebuild {
                verbose,
                ..rebuild(&app.history)
            };
            let expected = whole(&plain);
            let replies = transcript.reply_rows(&app, 40);
            let asked = Rebuild {
                replies: replies.as_ref(),
                ..plain
            };
            let before = fed_lines();
            let (tail, above) = repaint_screen(&asked, &mut StreamRender::new(), 30);
            let mut above = above.expect("rows above the screen");
            let mut rows: Vec<Line<'static>> = if quitting {
                above.under(banner());
                above.render_now(&app.history, replies.as_ref()).collect()
            } else {
                refilled_with(above, &app.history, replies.as_ref())
            };
            assert_eq!(fed_lines(), before, "a reply was rendered again");
            rows.extend(tail);
            assert_eq!(rows, expected);
        }
    }
}

#[test]
fn a_reply_the_transcript_has_not_got_to_is_rendered() {
    // Right behind a resize or a `/resume` it is still at its first items.
    let app = job_fixture();
    let mut transcript = TranscriptCache::new();
    assert!(transcript.reply_rows(&app, 40).is_none(), "nothing yet");
    for job in transcript.warm_jobs(&app, 40) {
        assert!(transcript.accept(job.run()));
    }
    let plain = rebuild(&app.history);
    let replies = transcript.reply_rows(&app, 40);
    let asked = Rebuild {
        replies: replies.as_ref(),
        ..plain
    };
    let (tail, above) = repaint_screen(&asked, &mut StreamRender::new(), 30);
    let above = above.expect("rows above the screen");
    let mut rows = refilled_with(above, &app.history, replies.as_ref());
    rows.extend(tail);
    assert_eq!(rows, whole(&plain));
}

#[test]
fn replies_made_for_another_look_are_not_taken() {
    // The page is rendered again at a new width or in a new theme on its own
    // time, and a refill goes on in the look its screen was painted in.
    let app = job_fixture();
    let mut transcript = TranscriptCache::new();
    warm_through_jobs(&mut transcript, &app, 40);
    assert!(transcript.reply_rows(&app, 41).is_none(), "another width's");
    let asked = rebuild(&app.history);
    let ((tail, above), expected) = with_theme(Theme::Latte, || {
        assert!(transcript.reply_rows(&app, 40).is_none(), "another theme's");
        (
            repaint_screen(&asked, &mut StreamRender::new(), 30),
            whole(&asked),
        )
    });
    let replies = transcript.reply_rows(&app, 40);
    assert!(replies.is_some(), "the page is as it was");
    let above = above.expect("rows above the screen");
    let mut rows = refilled_with(above, &app.history, replies.as_ref());
    rows.extend(tail);
    assert_eq!(rows, expected);
}
