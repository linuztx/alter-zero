//! The status line's spinner styles as they are drawn
//! (`docs/screen/spinner.md`): the rules every style keeps, the pace each one
//! claims, and what each one is a picture of. The catalog is
//! `app::tests::spinner`, the picker page [`super::spinner_view`].

use std::collections::BTreeSet;

use super::*;
use crate::app::{Spinner, Theme};
use crate::ui::palette::with_theme;
use crate::ui::spinner::spinner_spans;
use crate::ui::theme::{
    SPINNER_ORBIT_PATH, SPINNER_ORBIT_STAY, STATUS_FRAME_INTERVAL, header_gradient_at,
    header_gradient_end, header_gradient_start, status_detail_color,
};
use crate::ui::wrap::cols;

/// The spans `spinner` opens the status line with at `ms`.
fn spans(spinner: Spinner, ms: u64) -> Vec<Span<'static>> {
    spinner_spans(spinner, Duration::from_millis(ms))
}

/// The frame those spans spell, one glyph a cell, without the separator
/// space they end in.
fn frame(spinner: Spinner, ms: u64) -> String {
    let text: String = spans(spinner, ms)
        .iter()
        .map(|span| span.content.as_ref())
        .collect();
    text.strip_suffix(' ')
        .unwrap_or_else(|| panic!("{spinner:?} at {ms} ms ends in its separator: {text:?}"))
        .to_string()
}

/// Every moment the loop would draw in twelve seconds, long enough for each
/// style to come round a few times.
fn draws() -> impl Iterator<Item = u64> {
    (0..12_000).step_by(STATUS_FRAME_INTERVAL.as_millis() as usize)
}

/// The dots a braille frame lights, as (column, row) from its top left. A
/// blank cell lights none.
fn dots(frame: &str) -> BTreeSet<(usize, usize)> {
    const BITS: [[u32; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];
    let mut lit = BTreeSet::new();
    for (cell, glyph) in frame.chars().enumerate().filter(|&(_, c)| c != ' ') {
        let bits = (glyph as u32)
            .checked_sub(0x2800)
            .filter(|bits| *bits <= 0xFF)
            .unwrap_or_else(|| panic!("{glyph:?} is not a braille cell: {frame:?}"));
        for (side, column) in BITS.iter().enumerate() {
            for (row, bit) in column.iter().enumerate() {
                if bits & bit != 0 {
                    lit.insert((cell * 2 + side, row));
                }
            }
        }
    }
    lit
}

/// The heights of a bar frame, in eighths of a cell.
fn bars(frame: &str) -> Vec<usize> {
    frame
        .chars()
        .map(|glyph| {
            let eighth = "▁▂▃▄▅▆▇█".chars().position(|bar| bar == glyph);
            eighth.unwrap_or_else(|| panic!("{glyph:?} is not a bar: {frame:?}")) + 1
        })
        .collect()
}

/// Whether `spinner` is drawn in block bars rather than braille dots.
fn is_barred(spinner: Spinner) -> bool {
    matches!(spinner, Spinner::Tide | Spinner::Tempo)
}

/// Everything a frame of `spinner` lights: its braille dots, or each eighth
/// of its bars.
fn ink(spinner: Spinner, ms: u64) -> BTreeSet<(usize, usize)> {
    let frame = frame(spinner, ms);
    if is_barred(spinner) {
        let stack = |(cell, height)| (0..height).map(move |eighth| (cell, eighth));
        bars(&frame)
            .into_iter()
            .enumerate()
            .flat_map(stack)
            .collect()
    } else {
        dots(&frame)
    }
}

/// The dots of a ball two dots square whose left column is `col` and whose
/// bottom row is `bottom`.
fn ball(col: usize, bottom: usize) -> BTreeSet<(usize, usize)> {
    [
        (col, bottom - 1),
        (col + 1, bottom - 1),
        (col, bottom),
        (col + 1, bottom),
    ]
    .into()
}

/// How bright `color` is, as the sum of its channels. The tests that read it
/// run under the default theme, whose ground is dark.
fn light(color: Option<Color>) -> u32 {
    let (r, g, b) = rgb_of(color.expect("a coloured cell"));
    u32::from(r) + u32::from(g) + u32::from(b)
}

// ===== the rules every style keeps =====

#[test]
fn every_frame_of_a_style_is_one_width_in_single_width_glyphs() {
    // A wide glyph would shear the verb and the metrics after it
    // (docs/rendering/table-streaming.md "Wide glyphs"), and a frame of a
    // different width would jitter them. Eight cells is the most a style may
    // take, so the picker's sample line still reads whole beside the list on
    // an 80-column terminal.
    for spinner in Spinner::ALL {
        let width = cols(&frame(spinner, 0));
        assert!((1..=8).contains(&width), "{spinner:?} is {width} cells");
        for ms in draws() {
            let frame = frame(spinner, ms);
            assert_eq!(cols(&frame), width, "{spinner:?} at {ms} ms: {frame:?}");
            assert_eq!(
                frame.chars().count(),
                width,
                "{spinner:?} at {ms} ms: a wide glyph in {frame:?}"
            );
        }
    }
}

#[test]
fn every_style_is_drawn_in_dots_or_bars_and_never_leaves_the_line_blank() {
    // Neither alphabet means anything else on screen, so no frame reads as
    // a cell's bullet, the footer's gauge or a task's box
    // (docs/architecture/tui-design.md *Glyphs*). An unlit cell is a plain
    // space: some fonts draw the blank braille cell as eight hollow dots.
    for spinner in Spinner::ALL {
        for ms in draws() {
            let frame = frame(spinner, ms);
            assert!(
                frame.chars().all(|c| {
                    c == ' ' || ('\u{2801}'..='\u{28FF}').contains(&c) || ('▁'..='▇').contains(&c)
                }),
                "{spinner:?} at {ms} ms: {frame:?}"
            );
            assert!(!frame.trim().is_empty(), "{spinner:?} at {ms} ms is blank");
        }
    }
}

#[test]
fn no_style_stands_still_long_enough_to_look_stuck() {
    // The spinner is what says a turn is alive, and in a theme whose colours
    // can't blend it says so by shape alone, so even the calmest style takes
    // a new shape well inside a second.
    for spinner in Spinner::ALL {
        let (mut last, mut since) = (frame(spinner, 0), 0);
        for ms in draws() {
            let now = frame(spinner, ms);
            if now != last {
                (last, since) = (now, ms);
            }
            assert!(
                ms - since <= 700,
                "{spinner:?} holds {last:?} from {since} ms to {ms} ms"
            );
        }
    }
}

/// How much of its picture `spinner` redraws a second: the ink that differs
/// from one draw to the next, over the ink it has lit on average.
fn turnover(spinner: Spinner) -> f64 {
    let pictures: Vec<_> = draws().map(|ms| ink(spinner, ms)).collect();
    let changed: usize = pictures
        .windows(2)
        .map(|pair| pair[0].symmetric_difference(&pair[1]).count())
        .sum();
    let lit: usize = pictures.iter().map(BTreeSet::len).sum();
    changed as f64 / lit as f64 / STATUS_FRAME_INTERVAL.as_secs_f64()
}

#[test]
fn each_style_moves_at_the_pace_its_description_names() {
    // Measured off the frames themselves and held to `gravity`, the steady
    // middle of the catalog (docs/screen/spinner.md *Pace*): a slow style
    // redraws less of itself a second than the ball's track does, a fast one
    // well over half as much again.
    let steady = turnover(Spinner::Gravity);
    for spinner in Spinner::ALL {
        let pace = turnover(spinner) / steady;
        let description = spinner.description();
        let range = if description.contains("slow") {
            0.0..0.95
        } else if description.contains("fast") {
            1.7..f64::INFINITY
        } else {
            0.6..1.6
        };
        assert!(
            range.contains(&pace),
            "{spinner:?} moves at {pace:.2} of gravity's pace, not {range:?}: {description:?}"
        );
    }
}

#[test]
fn every_cycle_closes_without_a_seam_however_long_the_turn_has_run() {
    // Whole-millisecond phases, so a frame an agentic turn draws hours in is
    // the very frame it drew in its first cycle, colour included. `tempo` is
    // not here: its beats take seven weeks to line up again.
    for (spinner, cycle) in [
        (Spinner::Tide, 3_400),
        (Spinner::Breath, 3_200),
        (Spinner::Helix, 3_000),
        (Spinner::Ripple, 2_800),
        (Spinner::Gravity, 2_400),
        (Spinner::Orbit, 2_000),
        (Spinner::Cradle, 1_600),
        (Spinner::Heartbeat, 1_200),
        (Spinner::Whirl, 1_440),
        (Spinner::Meteor, 1_100),
    ] {
        for ms in (0..cycle).step_by(20) {
            let first = spans(spinner, ms);
            for later in [ms + cycle, ms + cycle * 10_000] {
                assert_eq!(spans(spinner, later), first, "{spinner:?} at {later} ms");
            }
        }
    }
}

#[test]
fn the_ansi_theme_draws_every_style_in_the_terminals_own_inks() {
    // No blending there (docs/rendering/theme.md): the wash steps from cyan
    // to blue, and a fading light from either to the bright black.
    with_theme(Theme::Ansi, || {
        for spinner in Spinner::ALL {
            let inks: Vec<Color> = draws()
                .flat_map(|ms| spans(spinner, ms))
                .filter_map(|span| span.style.fg)
                .collect();
            for ink in &inks {
                assert!(
                    [Color::Cyan, Color::Blue, Color::DarkGray].contains(ink),
                    "{spinner:?}: {ink:?}"
                );
            }
            assert!(
                inks.contains(&Color::Cyan) && inks.contains(&Color::Blue),
                "{spinner:?} wears the wash from end to end"
            );
        }
    });
}

// ===== slow =====

#[test]
fn the_tide_rolls_one_way_in_a_low_smooth_swell() {
    // One crest and one trough always in view, the whole swell a cell
    // further right every eighth of its cycle. It stops two eighths short of
    // the cell's top, so it lies beside the verb rather than walling it off.
    for ms in (10..3_400).step_by(170) {
        let now = bars(&frame(Spinner::Tide, ms));
        let mut rolled = now.clone();
        rolled.rotate_right(1);
        assert_eq!(
            bars(&frame(Spinner::Tide, ms + 425)),
            rolled,
            "a cell on from {ms} ms"
        );
        assert!(now.iter().all(|height| (1..=6).contains(height)), "{now:?}");
        assert!(
            now.windows(2).all(|pair| pair[0].abs_diff(pair[1]) <= 2),
            "no step breaks the slope: {now:?}"
        );
    }
}

#[test]
fn the_breath_fills_quicker_than_it_lets_go() {
    let sizes: Vec<usize> = (0..3_200)
        .map(|ms| dots(&frame(Spinner::Breath, ms)).len())
        .collect();
    let mut seen = sizes.clone();
    seen.dedup();
    assert_eq!(
        seen,
        [4, 8, 12, 16, 20, 16, 12, 8, 4],
        "the orb grows through every size and back once a breath"
    );
    let full_from = sizes.iter().position(|&n| n == 20).expect("full");
    let full_until = sizes.iter().rposition(|&n| n == 20).expect("full");
    assert!(
        full_from < 3_200 - full_until,
        "in over {full_from} ms, out over {} ms",
        3_200 - full_until
    );
    // It glows as it fills: the middle cell, lit at every size, is dimmest
    // on the empty breath and brightest on the full one.
    let glow = |ms| light(spans(Spinner::Breath, ms)[1].style.fg);
    assert!(glow(0) < glow(500) && glow(500) < glow(1_200));
}

#[test]
fn the_helix_twists_one_way_on_two_mirrored_strands() {
    for ms in (10..3_000).step_by(190) {
        let now = dots(&frame(Spinner::Helix, ms));
        assert_eq!(now.len(), 32, "two unbroken strands at {ms} ms: {now:?}");
        let mirrored: BTreeSet<_> = now.iter().map(|&(col, row)| (col, 3 - row)).collect();
        assert_eq!(now, mirrored, "at {ms} ms: each strand mirrors the other");
        let turned: BTreeSet<_> = now
            .iter()
            .map(|&(col, row)| ((col + 2) % 16, row))
            .collect();
        assert_eq!(
            dots(&frame(Spinner::Helix, ms + 375)),
            turned,
            "a cell on from {ms} ms"
        );
    }
}

#[test]
fn the_ripple_lands_spreads_to_both_walls_and_goes_still() {
    let water: BTreeSet<_> = (0..16).map(|col| (col, 3)).collect();
    let above = |ms| -> BTreeSet<(usize, usize)> {
        dots(&frame(Spinner::Ripple, ms))
            .into_iter()
            .filter(|&(_, row)| row < 3)
            .collect()
    };
    // The drop: two dots in the middle, falling faster as they fall, over
    // water that lies still.
    let mut row = 0;
    for ms in 0..380 {
        assert!(
            dots(&frame(Spinner::Ripple, ms)).is_superset(&water),
            "still water at {ms} ms"
        );
        let drop = above(ms);
        let now = drop.first().expect("the drop is in the air").1;
        assert_eq!(drop, [(7, now), (8, now)].into(), "at {ms} ms");
        assert!(now >= row, "it never rises: at {ms} ms");
        row = now;
    }
    assert_eq!(row, 2, "it falls all the way to the water");
    // The ring: the same on both sides, its outer edge only ever moving out
    // until it reaches the walls.
    let mut edge = 8;
    let mut last_lift = 0;
    for ms in 380..2_800 {
        let ring = above(ms);
        let mirrored: BTreeSet<_> = ring.iter().map(|&(col, row)| (15 - col, row)).collect();
        assert_eq!(ring, mirrored, "at {ms} ms");
        if let Some(&(col, _)) = ring.last() {
            assert!(col >= edge, "the ring never comes back: at {ms} ms");
            (edge, last_lift) = (col, ms);
        }
    }
    assert_eq!(edge, 15, "it reaches the walls");
    // The calm before the next drop: bare, dim water.
    assert!(
        (2_100..2_500).contains(&last_lift),
        "still from {last_lift} ms"
    );
    assert_eq!(dots(&frame(Spinner::Ripple, 2_700)), water);
    for span in spans(Spinner::Ripple, 2_700) {
        assert_eq!(span.style.fg, Some(status_detail_color()), "{span:?}");
    }
}

// ===== steady =====

#[test]
fn the_gravity_ball_hops_along_the_floor_and_touches_down_at_each_wall() {
    // An eight-cell braille track: a floor along the bottom dot row, a 2×2
    // dot ball ping-ponging along it at constant speed (one round trip per
    // SPINNER_GRAVITY_SWEEP) while it hops on a parabola (one hop per
    // SPINNER_GRAVITY_HOP) — four hops a round trip, so it lands exactly as
    // it meets each wall.
    assert_eq!(
        frame(Spinner::Gravity, 0),
        "⣤⣀⣀⣀⣀⣀⣀⣀",
        "t=0: on the floor against the left wall"
    );
    assert_eq!(
        frame(Spinner::Gravity, 1_200),
        "⣀⣀⣀⣀⣀⣀⣀⣤",
        "half a sweep: on the floor against the right wall"
    );
    assert_eq!(
        frame(Spinner::Gravity, 2_400),
        "⣤⣀⣀⣀⣀⣀⣀⣀",
        "a full sweep later it is back where it started"
    );
    assert_eq!(
        frame(Spinner::Gravity, 150),
        "⣀⣛⣀⣀⣀⣀⣀⣀",
        "a quarter hop in: the ball is up in the top two dot rows, two dot columns in"
    );
    assert_eq!(
        frame(Spinner::Gravity, 250),
        "⣀⣘⣃⣀⣀⣀⣀⣀",
        "a dot further on it straddles two cells"
    );
    assert_eq!(
        frame(Spinner::Gravity, 300),
        "⣀⣀⣛⣀⣀⣀⣀⣀",
        "the apex: the whole ball in the top two dot rows, the floor intact under it"
    );
    // Every frame keeps the floor under every cell.
    for ms in (0..2_400).step_by(30) {
        let frame = frame(Spinner::Gravity, ms);
        for (i, c) in frame.chars().enumerate() {
            let bits = c as u32 - 0x2800;
            assert_eq!(
                bits & 0xC0,
                0xC0,
                "at {ms} ms cell {i} lost its floor: {frame}"
            );
        }
    }
}

#[test]
fn the_gravity_ball_rests_against_either_wall_for_as_long() {
    // With its column rounded down the ball stood at the left wall for 171 ms
    // of every trip and at the right one for a single one, which hardly a
    // draw ever landed on: it turned back a dot short, in plain sight.
    let ball = |ms| {
        let lit = dots(&frame(Spinner::Gravity, ms));
        let off_the_floor = lit.into_iter().find(|dot| dot.1 < 3);
        off_the_floor.expect("a ball over the floor").0
    };
    let against = |wall| (0..2_400).filter(|&ms| ball(ms) == wall).count();
    let (left, right) = (against(0), against(14));
    assert!(
        left.abs_diff(right) <= 2,
        "{left} ms at the left wall, {right} ms at the right one"
    );
    assert!(right > 64, "two draws at least land on it: {right} ms");
}

#[test]
fn the_gravity_ball_wears_the_gradient_over_a_dim_floor() {
    let (r0, g0, b0) = rgb_of(header_gradient_start());
    let (r1, g1, b1) = rgb_of(header_gradient_end());
    let at_left = spans(Spinner::Gravity, 0);
    assert_eq!(
        at_left[0].style.fg,
        Some(Color::Rgb(r0, g0, b0)),
        "the ball at the left wall is cyan"
    );
    for span in &at_left[1..] {
        assert_eq!(
            span.style.fg,
            Some(status_detail_color()),
            "the bare floor is dim: {:?}",
            span.content
        );
    }
    let at_right = spans(Spinner::Gravity, 1_200);
    assert_eq!(
        at_right[7].style.fg,
        Some(Color::Rgb(r1, g1, b1)),
        "the ball at the right wall is blue"
    );
    assert_eq!(
        at_right[7].content.as_ref(),
        "⣤ ",
        "the last cell carries the separator space"
    );
}

#[test]
fn the_moon_lingers_far_out_and_whips_past_the_planet() {
    // Kepler's second law on a path of dots: the planet sits near one end
    // and the moon spends its time at the other.
    let planet = ball(2, 2);
    let mut lit_for = std::collections::BTreeMap::new();
    for ms in 0..2_000 {
        let lit = dots(&frame(Spinner::Orbit, ms));
        assert!(lit.is_superset(&planet), "the planet holds still: {ms} ms");
        for dot in &lit - &planet {
            *lit_for.entry(dot).or_insert(0) += 1;
        }
    }
    assert_eq!(lit_for.len(), 20, "it goes all the way round: {lit_for:?}");
    let stays = SPINNER_ORBIT_PATH.map(|(col, _)| SPINNER_ORBIT_STAY[col]);
    assert_eq!(stays.iter().sum::<usize>(), 2_000, "its stays are one lap");
    for far in [(9, 1), (9, 2)] {
        for near in [(2, 0), (3, 0), (2, 3), (3, 3)] {
            assert!(
                lit_for[&far] > 2 * lit_for[&near],
                "{far:?} for {} ms, {near:?} for {} ms",
                lit_for[&far],
                lit_for[&near]
            );
        }
    }
    // At its farthest the moon is alone at the end of its path, lit, and the
    // planet it left behind is dim.
    let far_out = spans(Spinner::Orbit, 1_000);
    assert_eq!(far_out[1].style.fg, Some(status_detail_color()));
    assert_eq!(far_out[4].style.fg, Some(header_gradient_end()));
}

#[test]
fn the_cradle_swings_its_end_balls_in_turn() {
    let (left, middle, right) = (ball(4, 3), ball(7, 3), ball(10, 3));
    for ms in (0..1_600).step_by(8) {
        let lit = dots(&frame(Spinner::Cradle, ms));
        assert_eq!(lit.len(), 12, "three whole balls at {ms} ms: {lit:?}");
        assert!(lit.is_superset(&middle), "the middle hangs still: {ms} ms");
        let resting = if ms < 800 { &right } else { &left };
        assert!(
            lit.is_superset(resting),
            "one end swings at a time: at {ms} ms {lit:?}"
        );
    }
    // Out and up to the wall at the top of each swing, wearing the wash
    // where it hangs; the balls at rest are dim.
    for (ms, swung, cell, resting) in [(400, ball(0, 1), 0, 5), (1_200, ball(14, 1), 7, 2)] {
        assert!(dots(&frame(Spinner::Cradle, ms)).is_superset(&swung));
        let spans = spans(Spinner::Cradle, ms);
        assert_eq!(spans[cell].style.fg, Some(header_gradient_at(cell, 8)));
        assert_eq!(spans[resting].style.fg, Some(status_detail_color()));
    }
}

#[test]
fn the_heartbeat_is_traced_by_a_pen_that_never_meets_its_old_line() {
    for ms in (0..1_200).step_by(25) {
        let pen = ms as usize / 75;
        let drawn: BTreeSet<usize> = dots(&frame(Spinner::Heartbeat, ms))
            .into_iter()
            .map(|(col, _)| col)
            .collect();
        let blank: BTreeSet<usize> = (1..=3).map(|ahead| (pen + ahead) % 16).collect();
        assert!(drawn.contains(&pen), "the pen is down at {ms} ms");
        assert!(drawn.is_disjoint(&blank), "three dots clear ahead: {ms} ms");
        assert_eq!(drawn.len() + blank.len(), 16, "the rest is trace: {ms} ms");
    }
    // The beat itself stands the full height of the line, once a sweep, and
    // the line under the pen is the brightest.
    let beat = dots(&frame(Spinner::Heartbeat, 1_150));
    let at_row = |row| -> Vec<usize> {
        let on_it = beat.iter().filter(|dot| dot.1 == row);
        on_it.map(|dot| dot.0).collect()
    };
    assert_eq!(at_row(0), [7], "one stroke reaches the top: {beat:?}");
    assert!(at_row(3).contains(&8), "and falls to the bottom: {beat:?}");
    let glow: Vec<u32> = spans(Spinner::Heartbeat, 1_150)
        .iter()
        .map(|span| light(span.style.fg))
        .collect();
    assert!(
        glow[1..].is_sorted(),
        "it burns down behind the pen: {glow:?}"
    );
}

// ===== fast =====

#[test]
fn the_whirl_chases_its_tail_clockwise_stretching_as_it_goes() {
    /// The ring's eight dots, clockwise.
    const RING: [(usize, usize); 8] = [
        (1, 0),
        (2, 0),
        (3, 1),
        (3, 2),
        (2, 3),
        (1, 3),
        (0, 2),
        (0, 1),
    ];
    let mut lengths = BTreeSet::new();
    for ms in 0..1_440 {
        let lit = dots(&frame(Spinner::Whirl, ms));
        let head = ms as usize / 90;
        let arc: BTreeSet<_> = (0..lit.len())
            .map(|back| RING[(head + 8 - back) % 8])
            .collect();
        assert_eq!(lit, arc, "one unbroken arc behind its head at {ms} ms");
        lengths.insert(lit.len());
    }
    assert_eq!(lengths, (2..=6).collect(), "it never closes the ring");
}

#[test]
fn the_tempo_bars_jump_and_fall_back_each_on_its_own_beat() {
    let frames: Vec<Vec<usize>> = (0..12_000)
        .map(|ms| bars(&frame(Spinner::Tempo, ms)))
        .collect();
    let played: [Vec<usize>; 5] =
        std::array::from_fn(|bar| frames.iter().map(|heights| heights[bar]).collect());
    for (i, heights) in played.iter().enumerate() {
        // A level meter's motion: up at once, back down slower. Told by how
        // long the bar spends climbing against falling.
        let (mut climbing, mut falling, mut last, mut since) = (0, 0, heights[0], 0);
        for (ms, &height) in heights.iter().enumerate() {
            match height.cmp(&last) {
                std::cmp::Ordering::Greater => climbing += ms - since,
                std::cmp::Ordering::Less => falling += ms - since,
                std::cmp::Ordering::Equal => continue,
            }
            (last, since) = (height, ms);
        }
        assert!(
            falling > 2 * climbing,
            "bar {i} climbs for {climbing} ms and falls for {falling} ms"
        );
        assert!(
            !played[..i].contains(heights),
            "bar {i} keeps a beat of its own"
        );
    }
}

#[test]
fn the_meteor_streaks_across_and_its_embers_outlast_it() {
    // The head only ever moves right and is over the far wall inside three
    // quarters of a second…
    let front = |ms| dots(&frame(Spinner::Meteor, ms)).last().expect("lit").0;
    let mut reached = 0;
    for ms in 0..720 {
        assert!(front(ms) >= reached, "it never turns back: at {ms} ms");
        reached = front(ms);
    }
    assert_eq!(reached, 15, "it crosses the line");
    assert_eq!(front(0), 0, "from the near wall");
    // …and what it leaves burns out behind it, dimmer than the head was and
    // fewer by the moment, the last still glowing as the next one enters.
    let head = light(spans(Spinner::Meteor, 700)[7].style.fg);
    let mut left = usize::MAX;
    for ms in (830..1_100).step_by(10) {
        let embers = dots(&frame(Spinner::Meteor, ms)).len();
        assert!((1..=left).contains(&embers), "{embers} at {ms} ms");
        left = embers;
        for span in spans(Spinner::Meteor, ms) {
            assert!(light(span.style.fg) < head, "at {ms} ms: {span:?}");
        }
    }
    assert!(left <= 2, "all but burnt out: {left}");
}
