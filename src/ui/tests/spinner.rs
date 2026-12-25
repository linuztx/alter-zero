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
    SPINNER_ORBIT_PATH, SPINNER_ORBIT_STAY, SPINNER_SPARKLE_STARS, STATUS_FRAME_INTERVAL,
    header_gradient_at, header_gradient_end, header_gradient_start, spinner_ember_color,
    status_detail_color, status_done_color,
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

/// How much of a cell `glyph` fills: a braille cell's dots, a bar's eighths,
/// or how far open a star is.
fn ink(glyph: char) -> usize {
    match glyph {
        ' ' => 0,
        '▁'..='█' => bars(&glyph.to_string())[0],
        _ => match SPINNER_SPARKLE_STARS.iter().position(|&s| s == glyph) {
            Some(size) => size + 1,
            None => dots(&glyph.to_string()).len(),
        },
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
fn every_style_is_drawn_in_dots_or_bars_and_the_sparkle_alone_in_stars() {
    // Neither alphabet means anything else on screen, so no frame reads as
    // a cell's bullet, the footer's gauge or a task's box
    // (docs/architecture/tui-design.md *Glyphs*); the stars are the
    // sparkle's own. An unlit cell is a plain space: some fonts draw the
    // blank braille cell as eight hollow dots.
    for spinner in Spinner::ALL {
        for ms in draws() {
            let frame = frame(spinner, ms);
            assert!(
                frame.chars().all(|c| match spinner {
                    Spinner::Sparkle => SPINNER_SPARKLE_STARS.contains(&c),
                    _ => {
                        c == ' '
                            || ('\u{2801}'..='\u{28FF}').contains(&c)
                            || ('▁'..='▇').contains(&c)
                    }
                }),
                "{spinner:?} at {ms} ms: {frame:?}"
            );
            assert!(!frame.trim().is_empty(), "{spinner:?} at {ms} ms is blank");
        }
    }
}

#[test]
fn no_star_is_an_emoji_as_well() {
    // The dingbats that are emoji too. Some terminals draw those as coloured
    // pictures two columns wide, whatever the width tables say, and the verb
    // would jump each time one came round.
    const EMOJI: &str = "✂✅✈✉✊✋✌✍✏✒✔✖✝✡✨✳✴❄❇❌❎❓❔❕❗❣❤➕➖➗➡➰➿";
    for star in SPINNER_SPARKLE_STARS {
        assert!(!EMOJI.contains(star), "{star:?}");
    }
}

#[test]
fn the_sparkle_is_never_as_dim_as_a_finished_turns_star() {
    // A finished turn's line opens on one of the sparkle's own stars, dim and
    // still (docs/screen/status-indicator.md *The mark*). A sparkle as dim as
    // that, for a frame, would show a running turn as one that has ended. No
    // other style draws a star.
    for theme in Theme::ALL {
        with_theme(theme, || {
            for ms in draws() {
                let star = spans(Spinner::Sparkle, ms);
                assert_ne!(
                    star[0].style.fg,
                    Some(status_done_color()),
                    "{theme:?} at {ms} ms: {star:?}"
                );
            }
        });
    }
}

#[test]
fn no_style_stands_still_long_enough_to_look_stuck() {
    // The spinner is what says a turn is alive, and in a theme whose colours
    // can't blend it says so by shape alone, so even the calmest style takes
    // a new shape three times a second.
    for spinner in Spinner::ALL {
        let (mut last, mut since) = (frame(spinner, 0), 0);
        for ms in draws() {
            let now = frame(spinner, ms);
            if now != last {
                (last, since) = (now, ms);
            }
            assert!(
                ms - since <= 300,
                "{spinner:?} holds {last:?} from {since} ms to {ms} ms"
            );
        }
    }
}

#[test]
fn the_low_part_of_a_moving_shape_stays_in_sight() {
    // A trough, a strand behind the other and a bar between beats dim without
    // going out. One Dark has one of the faintest embers, and on a fifth of
    // the light the bottom of a wave was lost there, so its line fell into
    // pieces. Three tenths, give or take the rounding of a colour.
    with_theme(Theme::OneDark, || {
        for spinner in [Spinner::Tide, Spinner::Helix, Spinner::Wave, Spinner::Bars] {
            for ms in draws() {
                let spans = spans(spinner, ms);
                for (cell, span) in spans.iter().enumerate() {
                    let [ink, ember, wash] = [
                        light(span.style.fg),
                        light(Some(spinner_ember_color())),
                        light(Some(header_gradient_at(cell, spans.len()))),
                    ]
                    .map(|light| light as f32);
                    let kept = (ink - ember) / (wash - ember);
                    assert!(kept > 0.28, "{spinner:?} at {ms} ms, cell {cell}: {kept}");
                }
            }
        }
    });
}

#[test]
fn no_style_goes_dark_between_one_beat_and_the_next() {
    // Between one drop and the next the ripple lay as bare, dim water for two
    // thirds of a second, and the line read as stopped. A pause is a breath,
    // not a silence: something brighter than what rests is back within a
    // fifth of a second.
    let rests = light(Some(status_detail_color()));
    for spinner in Spinner::ALL {
        let mut lit_at = 0;
        for ms in draws() {
            let shines =
                |span: &Span| !span.content.trim().is_empty() && light(span.style.fg) > rests;
            if spans(spinner, ms).iter().any(shines) {
                lit_at = ms;
            }
            assert!(ms - lit_at <= 200, "{spinner:?} is dark from {lit_at} ms");
        }
    }
}

/// How often one cell of `spinner` lights up, a second: the times what it
/// shows (its ink by its colour's light) climbs past its own average, over a
/// minute, at the middle cell of the lot. It is what the eye reads as speed,
/// and it is read off the frames, so no constant can claim it.
fn flashes_a_second(spinner: Spinner) -> f64 {
    const SECONDS: u64 = 60;
    let minute: Vec<Vec<f64>> = (0..SECONDS * 1_000)
        .step_by(STATUS_FRAME_INTERVAL.as_millis() as usize)
        .map(|ms| {
            let shown = |span: &Span| {
                let glyph = span.content.chars().next().expect("a glyph");
                ink(glyph) as f64 * f64::from(light(span.style.fg))
            };
            spans(spinner, ms).iter().map(shown).collect()
        })
        .collect();
    let mut rates: Vec<f64> = (0..minute[0].len())
        .map(|cell| {
            let shown: Vec<f64> = minute.iter().map(|frame| frame[cell]).collect();
            let low = shown.iter().copied().fold(f64::MAX, f64::min);
            let high = shown.iter().copied().fold(f64::MIN, f64::max);
            let average = shown.iter().sum::<f64>() / shown.len() as f64;
            // A little past the average either way, so a cell resting on it
            // is not counted for trembling.
            let play = (high - low) * 0.06;
            let (mut lit, mut times) = (false, 0);
            for now in shown {
                if !lit && now > average + play {
                    (lit, times) = (true, times + 1);
                } else if lit && now < average - play {
                    lit = false;
                }
            }
            f64::from(times) / SECONDS as f64
        })
        .collect();
    rates.sort_by(f64::total_cmp);
    rates[rates.len() / 2]
}

#[test]
fn the_list_runs_from_the_slowest_style_to_the_fastest() {
    // Every style used to loop in about a second. Each keeps the pace of
    // what it draws now (docs/screen/spinner.md *Pace*), and the list is in
    // that order: a swell takes its time, a level meter does not. Slow is
    // not stuck, though: a crest that took five seconds to come round looked
    // it.
    let paces: Vec<(Spinner, f64)> = Spinner::ALL
        .into_iter()
        .map(|spinner| (spinner, flashes_a_second(spinner)))
        .collect();
    assert!(
        paces.is_sorted_by(|a, b| a.1 <= b.1),
        "out of order: {paces:?}"
    );
    // The word in a style's description is held to the same ruler, so typing
    // `slow` lists what moves slowly.
    for (spinner, pace) in &paces {
        let description = spinner.description();
        let range = if description.contains("slow") {
            0.25..0.55
        } else if description.contains("fast") {
            0.9..2.0
        } else {
            0.55..0.9
        };
        assert!(
            range.contains(pace),
            "{spinner:?} lights up {pace:.2} times a second, not {range:?}: {description:?}"
        );
    }
}

#[test]
fn every_cycle_closes_without_a_seam_however_long_the_turn_has_run() {
    // Whole-millisecond phases, so a frame an agentic turn draws hours in is
    // the very frame it drew in its first cycle, colour included. `bars` is
    // not here: its beats take seven weeks to line up again.
    for (spinner, cycle) in [
        (Spinner::Tide, 3_400),
        (Spinner::Ripple, 2_800),
        (Spinner::Helix, 4_000),
        (Spinner::Wave, 1_800),
        (Spinner::Sparkle, 1_440),
        (Spinner::Orbit, 2_400),
        (Spinner::Gravity, 2_400),
        (Spinner::Heartbeat, 1_200),
        (Spinner::Comet, 1_056),
        (Spinner::Whirl, 1_440), // two laps: it stretches over one, gathers over the next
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
            // The sparkle is one cell, and has room for the wash's near end.
            let from_end_to_end = spinner == Spinner::Sparkle || inks.contains(&Color::Blue);
            assert!(
                inks.contains(&Color::Cyan) && from_end_to_end,
                "{spinner:?} wears the wash from end to end"
            );
        }
    });
}

#[test]
fn every_style_lights_all_the_way_up_in_every_theme() {
    // What moves reaches the banner's own colours, accent on the left and
    // link blue on the right whatever the theme, so the spinner opens the
    // line in the wash its verb goes on in. None is bold: dots and bars are
    // dense already, and a synthesized bold blurs them.
    for theme in Theme::ALL.into_iter().filter(|&t| t != Theme::Ansi) {
        with_theme(theme, || {
            for spinner in Spinner::ALL {
                let mut furthest_off = u8::MAX;
                for ms in draws() {
                    let spans = spans(spinner, ms);
                    for (cell, span) in spans.iter().enumerate() {
                        assert!(span.style.add_modifier.is_empty(), "{spinner:?}: {span:?}");
                        let (r, g, b) = rgb_of(span.style.fg.expect("a coloured cell"));
                        let (wr, wg, wb) = rgb_of(header_gradient_at(cell, spans.len()));
                        let off = r.abs_diff(wr).max(g.abs_diff(wg)).max(b.abs_diff(wb));
                        furthest_off = furthest_off.min(off);
                    }
                }
                assert!(
                    furthest_off <= 8,
                    "{theme:?}: {spinner:?} stops {furthest_off} short of the wash"
                );
            }
        });
    }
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
fn the_helix_twists_one_way_on_two_mirrored_strands() {
    for ms in (10..4_000).step_by(190) {
        let now = dots(&frame(Spinner::Helix, ms));
        assert_eq!(now.len(), 32, "two unbroken strands at {ms} ms: {now:?}");
        let mirrored: BTreeSet<_> = now.iter().map(|&(col, row)| (col, 3 - row)).collect();
        assert_eq!(now, mirrored, "at {ms} ms: each strand mirrors the other");
        let turned: BTreeSet<_> = now
            .iter()
            .map(|&(col, row)| ((col + 2) % 16, row))
            .collect();
        assert_eq!(
            dots(&frame(Spinner::Helix, ms + 500)),
            turned,
            "a cell on from {ms} ms"
        );
    }
}

#[test]
fn the_ripple_lands_and_spreads_to_both_walls_sinking_into_the_water() {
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
        // It is made of the water, so it never shows darker than the water.
        for span in spans(Spinner::Ripple, ms) {
            assert!(
                light(span.style.fg) >= light(Some(status_detail_color())),
                "a hole in the water at {ms} ms: {span:?}"
            );
        }
    }
    assert_eq!(edge, 15, "it reaches the walls");
    // The calm before the next drop: a moment of bare, dim water.
    assert!(
        (2_600..2_790).contains(&last_lift),
        "still from {last_lift} ms"
    );
    assert_eq!(dots(&frame(Spinner::Ripple, 2_790)), water);
    for span in spans(Spinner::Ripple, 2_790) {
        assert_eq!(span.style.fg, Some(status_detail_color()), "{span:?}");
    }
}

// ===== steady =====

#[test]
fn the_wave_is_one_line_rolling_one_way() {
    for ms in (10..1_800).step_by(90) {
        let now = dots(&frame(Spinner::Wave, ms));
        let rows: Vec<usize> = now.iter().map(|dot| dot.1).collect();
        assert_eq!(rows.len(), 16, "one dot a column at {ms} ms: {now:?}");
        for (col, row) in rows.iter().enumerate() {
            // The last column runs on into the first: the line is one whole
            // wave long.
            assert!(
                row.abs_diff(rows[(col + 1) % 16]) <= 1,
                "the line never breaks: at {ms} ms {now:?}"
            );
        }
        let rolled: BTreeSet<_> = now
            .iter()
            .map(|&(col, row)| ((col + 2) % 16, row))
            .collect();
        assert_eq!(
            dots(&frame(Spinner::Wave, ms + 225)),
            rolled,
            "a cell on from {ms} ms"
        );
    }
    // Lit along the crest, low in the trough.
    let spans = spans(Spinner::Wave, 0);
    let glow = |cell: usize| light(spans[cell].style.fg);
    assert!(glow(1) > glow(3) && glow(3) > glow(5), "{spans:?}");
}

#[test]
fn the_sparkle_opens_a_point_into_a_star_and_closes_it() {
    // Out and back a step at a time, so the point and the full bloom are
    // each held for two. What grows is the star: its light holds.
    let twinkle: String = (0..12)
        .map(|step| frame(Spinner::Sparkle, step * 120))
        .collect();
    assert_eq!(twinkle, "·✢✲✶✻✽✽✻✶✲✢·");
    for ms in draws() {
        let star = spans(Spinner::Sparkle, ms);
        assert_eq!(star[0].style.fg, Some(header_gradient_start()), "{ms} ms");
    }
}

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
    for ms in 0..2_400 {
        let lit = dots(&frame(Spinner::Orbit, ms));
        assert!(lit.is_superset(&planet), "the planet holds still: {ms} ms");
        for dot in &lit - &planet {
            *lit_for.entry(dot).or_insert(0) += 1;
        }
    }
    assert_eq!(lit_for.len(), 20, "it goes all the way round: {lit_for:?}");
    let stays = SPINNER_ORBIT_PATH.map(|(col, _)| SPINNER_ORBIT_STAY[col]);
    assert_eq!(stays.iter().sum::<usize>(), 2_400, "its stays are one lap");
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
    let far_out = spans(Spinner::Orbit, 1_200);
    assert_eq!(far_out[1].style.fg, Some(status_detail_color()));
    assert_eq!(far_out[4].style.fg, Some(header_gradient_end()));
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

#[test]
fn the_heartbeats_spike_is_one_dot_wide() {
    // Its fall came down from nearly as high as its rise, so the spike was a
    // block two dots wide. The line either side of it stays at rest or under.
    let beat = dots(&frame(Spinner::Heartbeat, 1_150));
    let spike: Vec<(usize, usize)> = beat
        .into_iter()
        .filter(|&(col, row)| (5..=10).contains(&col) && row < 2)
        .collect();
    assert_eq!(spike, [(7, 0), (7, 1)]);
}

// ===== fast =====

#[test]
fn the_comet_falls_across_and_its_tail_burns_out_behind_it() {
    let columns = |ms| -> Vec<usize> {
        let mut lit: Vec<usize> = dots(&frame(Spinner::Comet, ms))
            .into_iter()
            .map(|dot| dot.0)
            .collect();
        lit.dedup();
        lit
    };
    // Ten dot columns long, the head a column on every 48 ms.
    for head in 9..16 {
        assert_eq!(
            columns(48 * head as u64),
            (head - 9..=head).collect::<Vec<_>>(),
            "its head at column {head}"
        );
    }
    // In high, out low.
    let highest = |ms, col| {
        let lit = dots(&frame(Spinner::Comet, ms));
        lit.iter().find(|dot| dot.0 == col).expect("the head").1
    };
    assert_eq!(highest(0, 0), 0);
    assert_eq!(highest(48 * 8, 8), 1);
    assert_eq!(highest(48 * 15, 15), 2);
    // Brightest at the head, dimmer the further back.
    let flying: Vec<u32> = spans(Spinner::Comet, 48 * 15)
        .iter()
        .map(|span| light(span.style.fg))
        .collect();
    assert!(flying[3..].is_sorted(), "{flying:?}");
    assert!(flying[3] < flying[7], "{flying:?}");
    // The next one comes in while the last one's tail is still burning.
    assert_eq!(columns(0), [0, 13, 14, 15]);
}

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
fn the_whirl_is_brightest_at_its_head() {
    // Lit all along, the arc was two cells of one light, and which way it
    // turned was hard to tell. Its tail fades now, so it is seen to chase.
    for ms in (0..1_440).step_by(10) {
        // The head runs down the right cell for half a lap, then up the left.
        let head = usize::from((90..450).contains(&(ms % 720)));
        let spans = spans(Spinner::Whirl, ms);
        assert_eq!(
            spans[head].style.fg,
            Some(header_gradient_at(head, 2)),
            "the head is lit all the way up at {ms} ms"
        );
        let tail = &spans[1 - head];
        assert!(
            tail.content.trim().is_empty()
                || light(tail.style.fg) < light(Some(header_gradient_at(1 - head, 2))),
            "the tail glows less at {ms} ms: {tail:?}"
        );
    }
}

#[test]
fn the_bars_jump_and_fall_back_each_on_its_own_beat() {
    let frames: Vec<Vec<usize>> = (0..12_000)
        .map(|ms| bars(&frame(Spinner::Bars, ms)))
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
