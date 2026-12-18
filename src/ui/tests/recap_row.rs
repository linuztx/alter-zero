//! The strip's row while `/recap` is written (`docs/sessions/recap.md`
//! *While it is written*): what it says, how it is dressed, and the strip
//! reserving exactly the rows it paints.

use super::*;
use crate::app::RecapTrigger;
use crate::ui::recap_row::{recap_row_lines, recap_rows};
use crate::ui::theme::{tool_dim_color, tool_running_color};

/// An idle conversation with a `/recap` being written.
fn recapping() -> App {
    let mut app = App::new();
    app.record_user_message("fix the build");
    app.begin_stream();
    app.push_chunk("Fixed");
    app.finish_stream();
    app.end_turn(1);
    app.recap_request(RecapTrigger::Manual).expect("a request");
    app
}

#[test]
fn a_recap_being_written_says_so_with_a_running_bullet() {
    let app = recapping();
    let lines = recap_row_lines(&app, 80);
    let texts: Vec<String> = lines.iter().map(plain).collect();
    assert_eq!(texts, vec!["● Recapping…".to_string()]);
    let spans = &lines[0].spans;
    assert_eq!(
        spans[0].style.fg,
        Some(tool_running_color()),
        "the bullet runs"
    );
    assert_eq!(
        spans[1].style.fg,
        Some(tool_dim_color()),
        "the words are dim"
    );
}

#[test]
fn no_row_without_a_manual_recap_in_flight() {
    let mut app = App::new();
    app.record_user_message("fix the build");
    app.begin_stream();
    app.finish_stream();
    app.end_turn(1);
    assert_eq!(recap_rows(&app, 80), 0);
    app.recap_request(RecapTrigger::Automatic)
        .expect("a request");
    assert_eq!(recap_rows(&app, 80), 0, "an automatic recap is unseen");
}

#[test]
fn the_strip_reserves_and_paints_the_row_above_the_box() {
    let app = recapping();
    let width = 60;
    assert_eq!(recap_rows(&app, width), 1);
    let rows = hang_rows(&app, width);
    assert_eq!(rows, 1, "the row is the strip's one hanging row");
    let h = live_height(&app.input, width, 24, false, 0, rows, 0, 0, 0, 0, 0);
    let mut buf = buffer(width, h);
    render_live(buf.area, &mut buf, &app);
    assert_eq!(row(&buf, 0, width).trim_end(), "● Recapping…");
    assert_eq!(
        row(&buf, 1, width).trim_end(),
        "",
        "a gap clears the box's rule"
    );
    assert!(row(&buf, 2, width).starts_with('─'));
}

#[test]
fn the_row_blinks_while_it_is_written() {
    let app = recapping();
    assert!(app.wants_animation_frames());
    assert!(crate::ui::animation_frame_in(&app).is_some());
}
