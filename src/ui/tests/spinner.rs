//! The spinner styles' look (`docs/screen/spinner.md`): the rules every
//! style keeps, how fast each one really moves, and what each one draws.

use super::*;
use crate::app::{Spinner, Theme};
use crate::ui::palette::with_theme;
use crate::ui::spinner::spinner_spans;
use crate::ui::theme::{
    SPINNER_BARS, SPINNER_SPARKLE_STARS, SPINNER_TRACK_CELLS, header_gradient_at,
    header_gradient_end, header_gradient_start, spinner_ember_color, status_detail_color,
};
use crate::ui::wrap::cols;

/// The clock the app draws a turn's frames on
/// ([`STATUS_FRAME_INTERVAL`](crate::ui::STATUS_FRAME_INTERVAL)), from the
/// turn's start to `until` milliseconds in.
fn clock(until: u64) -> impl Iterator<Item = u64> {
    let frame = u64::try_from(crate::ui::STATUS_FRAME_INTERVAL.as_millis()).expect("a short frame");
    (0..until / frame).map(move |i| i * frame)
}

/// The style's spans at `ms`: one a cell, the last one with the separator.
fn spans(spinner: Spinner, ms: u64) -> Vec<Span<'static>> {
    spinner_spans(spinner, Duration::from_millis(ms))
}

/// The style's glyphs at `ms`, without the one space that keeps the verb off
/// them.
fn frame(spinner: Spinner, ms: u64) -> String {
    let text: String = spans(spinner, ms)
        .iter()
        .map(|span| span.content.as_ref())
        .collect();
    text.strip_suffix(' ')
        .unwrap_or_else(|| panic!("{spinner:?} at {ms} ms: no separator: {text:?}"))
        .to_string()
}

/// Which cells at `ms` no light has touched: they wear the line's own dim,
/// the metrics' beside them.
fn at_rest(spinner: Spinner, ms: u64) -> Vec<bool> {
    spans(spinner, ms)
        .iter()
        .map(|span| span.style.fg == Some(status_detail_color()))
        .collect()
}

/// How lit each cell is at `ms`: 1 on the banner's wash where the cell
/// stands, 0 on the ember it goes out to or [`at_rest`], read back off the
/// colour. A colour that is no blend of the two, nor the dim, fails here.
fn lights(spinner: Spinner, ms: u64) -> Vec<f32> {
    let spans = spans(spinner, ms);
    spans
        .iter()
        .zip(at_rest(spinner, ms))
        .enumerate()
        .map(|(i, (span, at_rest))| {
            if at_rest {
                return 0.0;
            }
            let channels = |color: Color| {
                let (r, g, b) = rgb_of(color);
                [r, g, b].map(f32::from)
            };
            let ink = channels(span.style.fg.expect("a coloured cell"));
            let ember = channels(spinner_ember_color());
            let wash = channels(header_gradient_at(i, spans.len()));
            let widest = (0..3)
                .max_by_key(|&c| (wash[c] - ember[c]).abs() as u32)
                .expect("three channels");
            let light = (ink[widest] - ember[widest]) / (wash[widest] - ember[widest]);
            for c in 0..3 {
                let blend = ember[c] + (wash[c] - ember[c]) * light;
                assert!(
                    (ink[c] - blend).abs() <= 2.0,
                    "{spinner:?} at {ms} ms, cell {i}: {ink:?} is off the wash"
                );
            }
            light
        })
        .collect()
}

/// Which dots of a braille frame are on, by dot column and then by row, the
/// top row first.
fn dots(spinner: Spinner, ms: u64) -> Vec<[bool; 4]> {
    frame(spinner, ms)
        .chars()
        .flat_map(|glyph| {
            let bits = if glyph == ' ' {
                0
            } else {
                u32::from(glyph) - 0x2800
            };
            [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]]
                .map(|rows: [u32; 4]| rows.map(|bit| bits & bit != 0))
        })
        .collect()
}

/// How much of a cell its glyph fills, in eighths or near enough: a braille
/// cell's dots, a bar's height, how far open a star is.
fn ink(glyph: char) -> f32 {
    let size = |sizes: &[char]| sizes.iter().position(|&size| size == glyph);
    match glyph {
        ' ' => 0.0,
        '\u{2800}'..='\u{28FF}' => (u32::from(glyph) - 0x2800).count_ones() as f32,
        _ => {
            1.0 + size(&SPINNER_BARS)
                .or_else(|| size(&SPINNER_SPARKLE_STARS))
                .unwrap_or_else(|| panic!("{glyph:?} is no dot cell, bar or star"))
                as f32
        }
    }
}

// ===== the rules every style keeps =====

#[test]
fn every_frame_of_a_style_is_one_width_of_single_width_glyphs() {
    // A wide glyph would shear the verb and the metrics after it
    // (docs/rendering/table-streaming.md "Wide glyphs"), and a frame of
    // another width would jitter them.
    for spinner in Spinner::ALL {
        let width = cols(&frame(spinner, 0));
        assert!(
            (1..=SPINNER_TRACK_CELLS).contains(&width),
            "{spinner:?} is {width} cells wide"
        );
        for ms in clock(12_000) {
            let drawn = frame(spinner, ms);
            assert_eq!(
                drawn.chars().count(),
                width,
                "{spinner:?} at {ms} ms: {drawn:?}"
            );
            assert_eq!(cols(&drawn), width, "{spinner:?} at {ms} ms: {drawn:?}");
            assert_eq!(spans(spinner, ms).len(), width, "one span a cell");
        }
    }
}

#[test]
fn the_styles_draw_in_dots_and_bars_and_the_sparkle_alone_in_stars() {
    // One glyph, one meaning (docs/architecture/tui-design.md *Glyphs*): a
    // spinner never opens the line with a cell's `●` or the `/effort`
    // track's `○`. Dots and bars are what the styles have to themselves, and
    // the `sparkle` its stars, the smallest of them a point.
    for spinner in Spinner::ALL {
        for ms in clock(12_000) {
            for glyph in frame(spinner, ms).chars() {
                let drawn = if spinner == Spinner::Sparkle {
                    SPINNER_SPARKLE_STARS.contains(&glyph)
                } else {
                    glyph == ' '
                        || ('\u{2801}'..='\u{28FF}').contains(&glyph)
                        || SPINNER_BARS.contains(&glyph)
                };
                assert!(drawn, "{spinner:?} at {ms} ms: {glyph:?}");
            }
        }
    }
}

#[test]
fn every_style_wears_the_banners_wash() {
    // Accent on the left, link blue on the right, whatever the width, and
    // every cell a light touches somewhere between that and the ember it goes
    // out to (`lights` holds it): the spinner follows `/theme` with the verb
    // beside it. None is bold, which would smear the dots and brighten the
    // sixteen colours.
    for theme in Theme::ALL.into_iter().filter(|&t| t != Theme::Ansi) {
        with_theme(theme, || {
            for spinner in Spinner::ALL {
                let mut brightest = 0.0_f32;
                for ms in clock(6_000) {
                    brightest = lights(spinner, ms).into_iter().fold(brightest, f32::max);
                }
                assert!(
                    brightest > 0.97,
                    "{theme:?}: {spinner:?} never lights all the way: {brightest}"
                );
                assert!(
                    spans(spinner, 0)
                        .iter()
                        .all(|span| span.style.add_modifier.is_empty()),
                    "{spinner:?} is drawn plain"
                );
            }
        });
    }
}

#[test]
fn the_terminal_theme_draws_every_style_in_the_terminals_own_colours() {
    // `ansi` has no shades to blend, so a light steps there: lit, its cell is
    // the accent or the link, and out, it is the grey its surroundings are.
    with_theme(Theme::Ansi, || {
        let own = [
            header_gradient_start(),
            header_gradient_end(),
            spinner_ember_color(),
            status_detail_color(),
        ];
        for spinner in Spinner::ALL {
            for ms in clock(6_000) {
                for span in spans(spinner, ms) {
                    let ink = span.style.fg.expect("a coloured cell");
                    assert!(own.contains(&ink), "{spinner:?} at {ms} ms: {ink:?}");
                }
            }
        }
    });
}

#[test]
fn no_style_ever_goes_blank() {
    // An empty spinner is a verb hanging off a gap: it reads as broken, so
    // a comet's tail is still burning out as the next one comes in.
    for spinner in Spinner::ALL {
        for ms in clock(12_000) {
            let drawn = frame(spinner, ms);
            assert!(!drawn.trim().is_empty(), "{spinner:?} is blank at {ms} ms");
        }
    }
}

#[test]
fn no_style_ever_stands_still() {
    // Slow is not stopped: a spinner is there to say the turn is alive, and
    // one that holds a shape for half a second says it hung. By shape alone,
    // since the terminal's own sixteen colours have no shades between them
    // (`wrap::blend_color` steps there) and a style that moved by light would
    // stand still in that theme for good.
    for spinner in Spinner::ALL {
        let mut moved_at = 0;
        let mut last = frame(spinner, 0);
        for ms in clock(12_000) {
            let now = frame(spinner, ms);
            if now != last {
                moved_at = ms;
                last = now;
            }
            assert!(
                ms - moved_at < 300,
                "{spinner:?} stood still from {moved_at} ms"
            );
        }
    }
}

// ===== how fast each one moves =====

#[test]
fn each_style_loops_in_its_own_time_without_a_seam() {
    // The clock is folded in whole milliseconds, so a loop's last frame runs
    // into its first, and a turn that has run for days draws exactly the
    // frames its first seconds did.
    for (spinner, loop_ms) in [
        (Spinner::Tide, 3_400),
        (Spinner::Ripple, 2_400),
        (Spinner::Helix, 4_000),
        (Spinner::Wave, 1_800),
        (Spinner::Gravity, 3_200),
        (Spinner::Sparkle, 1_440),
        (Spinner::Heartbeat, 1_200),
        (Spinner::Comet, 1_056),
        (Spinner::Orbit, 1_800), // two laps: the arc grows on one, shrinks on the next
    ] {
        for ms in (0..loop_ms).step_by(16) {
            let first = spans(spinner, ms);
            for later in [loop_ms, loop_ms * 100_000] {
                assert_eq!(
                    spans(spinner, ms + later),
                    first,
                    "{spinner:?}: {ms} ms, {later} ms on"
                );
            }
        }
    }
}

/// How often one cell of the style lights up, a second: the times its light
/// (its ink by its colour) climbs past its own average, over a minute, taken
/// at the middle cell of the lot. It is what the eye reads as speed, and it
/// is read off the frames, so no constant can claim it.
fn flashes_a_second(spinner: Spinner) -> f32 {
    const SECONDS: u32 = 60;
    let minute: Vec<Vec<f32>> = clock(u64::from(SECONDS) * 1_000)
        .map(|ms| {
            frame(spinner, ms)
                .chars()
                .zip(lights(spinner, ms))
                .map(|(glyph, light)| ink(glyph) * (0.3 + 0.7 * light))
                .collect()
        })
        .collect();
    let mut rates: Vec<f32> = (0..minute[0].len())
        .filter_map(|cell| {
            let light: Vec<f32> = minute.iter().map(|frame| frame[cell]).collect();
            let low = light.iter().copied().fold(f32::MAX, f32::min);
            let high = light.iter().copied().fold(f32::MIN, f32::max);
            let mean = light.iter().sum::<f32>() / light.len() as f32;
            // A little past the average either way, so a cell resting on it
            // is not counted for trembling.
            let play = (high - low) * 0.06;
            let mut lit = false;
            let mut times = 0;
            for now in light {
                if !lit && now > mean + play {
                    lit = true;
                    times += 1;
                } else if lit && now < mean - play {
                    lit = false;
                }
            }
            (high > low).then(|| f32::from(u16::try_from(times).expect("a few")) / SECONDS as f32)
        })
        .collect();
    rates.sort_by(f32::total_cmp);
    rates[rates.len() / 2]
}

#[test]
fn the_list_runs_from_slow_to_fast() {
    // Every style used to loop inside about a second. Now each moves at the
    // speed of the thing it draws, and the list is in that order: a swell
    // takes its time, a level meter does not. Slow is not stuck, though: a
    // crest every five seconds dragged beside a ball that lands every 0.8.
    let speeds: Vec<(Spinner, f32)> = Spinner::ALL
        .into_iter()
        .map(|spinner| (spinner, flashes_a_second(spinner)))
        .collect();
    for pair in speeds.windows(2) {
        assert!(pair[0].1 <= pair[1].1, "out of order: {speeds:?}");
    }
    let (slowest, fastest) = (speeds[0].1, speeds[speeds.len() - 1].1);
    assert!(
        (0.25..0.33).contains(&slowest),
        "a swell takes three to four seconds: {speeds:?}"
    );
    assert!(fastest > 1.5, "a beat takes well under one: {speeds:?}");
}

// ===== what each one draws =====

#[test]
fn the_tide_carries_one_swell_along_the_line() {
    let mut swell: Vec<char> = "▁▂▄▆▇▆▄▂".chars().collect();
    for eighth in 0..8 {
        assert_eq!(
            frame(Spinner::Tide, eighth * 425),
            swell.iter().collect::<String>(),
            "an eighth of a roll carries it one cell on"
        );
        swell.rotate_right(1);
    }
    let lights = lights(Spinner::Tide, 0);
    assert!(lights[4] > 0.97, "the crest is lit: {lights:?}");
    assert!(
        (0.2..0.4).contains(&lights[0]),
        "the trough rests, and is still water: {lights:?}"
    );
}

#[test]
fn the_ripple_sends_a_ring_from_a_drop_to_both_walls() {
    for (ms, drawn) in [
        (0, "⣀⣀⣀⣈⣁⣀⣀⣀"),     // a drop, high over still water,
        (300, "⣀⣀⣀⣐⣂⣀⣀⣀"),   // gathers speed
        (420, "⣀⣀⣀⠔⠢⣀⣀⣀"),   // and lands: the water jumps,
        (900, "⣀⣀⠔⢂⡐⠢⣀⣀"),   // the ring opens
        (1_500, "⣀⠤⢄⣀⣀⡠⠤⣀"), // and sinks as it runs out
        (2_100, "⢄⣀⣀⣀⣀⣀⣀⡠"), // to the walls,
        (2_300, "⣀⣀⣀⣀⣀⣀⣀⣀"), // and the next drop is on its way
    ] {
        assert_eq!(frame(Spinner::Ripple, ms), drawn, "at {ms} ms");
    }
    for ms in clock(2_400) {
        let water = dots(Spinner::Ripple, ms);
        assert!(
            water.iter().eq(water.iter().rev()),
            "it runs both ways alike: {ms} ms"
        );
        assert!(
            water.iter().all(|column| column.contains(&true)),
            "the water has no hole in it: {ms} ms"
        );
    }
    let still = [true, true, true, false, false, true, true, true];
    assert_eq!(
        at_rest(Spinner::Ripple, 0),
        still,
        "only the drop is lit; the water it falls to is not"
    );
    let ring: Vec<f32> = [420, 900, 1_500, 2_100]
        .into_iter()
        .map(|ms| lights(Spinner::Ripple, ms).into_iter().fold(0.0, f32::max))
        .collect();
    assert!(
        ring[0] > 0.97 && ring.iter().rev().is_sorted() && ring[3] < 0.6,
        "the ring dims as it goes: {ring:?}"
    );
}

#[test]
fn the_helix_winds_two_strands_round_each_other() {
    const TURN: u64 = 4_000;
    assert_eq!(frame(Spinner::Helix, 0), "⠶⣉⣉⠶⠶⣉⣉⠶");
    for ms in clock(TURN) {
        for (col, dots) in dots(Spinner::Helix, ms).iter().enumerate() {
            assert_eq!(
                dots.iter().filter(|&&on| on).count(),
                2,
                "both strands cross column {col} at {ms} ms"
            );
            assert_eq!(dots[0], dots[3], "one mirrors the other: {ms} ms");
        }
    }
    let mut strands = dots(Spinner::Helix, 0);
    strands.rotate_right(1);
    assert_eq!(
        dots(Spinner::Helix, TURN / 16),
        strands,
        "a sixteenth of a turn carries the winding one dot along"
    );
    let lights = lights(Spinner::Helix, 0);
    assert!(
        lights[1] > lights[0] + 0.2 && lights[2] > lights[3] + 0.2,
        "the strands dim as they pass each other: {lights:?}"
    );
}

#[test]
fn the_wave_rolls_one_way_down_the_track() {
    const ROLL: u64 = 1_800;
    let row = |column: &[bool; 4]| {
        assert_eq!(column.iter().filter(|&&on| on).count(), 1, "one line");
        column.iter().position(|&on| on).expect("the line's dot")
    };
    for ms in clock(ROLL) {
        let line = dots(Spinner::Wave, ms);
        for (i, column) in line.iter().enumerate() {
            let next = &line[(i + 1) % line.len()];
            assert!(
                row(column).abs_diff(row(next)) <= 1,
                "the line never breaks, and meets itself: {ms} ms"
            );
        }
    }
    let mut rolled = dots(Spinner::Wave, 0);
    for step in 0..=16 {
        assert_eq!(
            dots(Spinner::Wave, step * ROLL / 16),
            rolled,
            "a sixteenth of the roll carries it one dot along"
        );
        rolled.rotate_right(1);
    }
    let lights = lights(Spinner::Wave, 0);
    assert!(
        lights[1] > 0.9 && lights[5] < 0.4,
        "the crest is lit and the trough rests: {lights:?}"
    );
}

#[test]
fn the_gravity_ball_hops_along_the_floor_and_lands_at_each_wall() {
    // Four hops a trip there and back, so it touches down exactly as it
    // meets each wall.
    assert_eq!(frame(Spinner::Gravity, 0), "⣤⣀⣀⣀⣀⣀⣀⣀", "the left wall");
    assert_eq!(
        frame(Spinner::Gravity, 200),
        "⣀⣛⣀⣀⣀⣀⣀⣀",
        "a quarter hop in: up in the top two rows, one cell along"
    );
    assert_eq!(
        frame(Spinner::Gravity, 400),
        "⣀⣀⣛⣀⣀⣀⣀⣀",
        "the top of the hop, the floor whole under it"
    );
    assert_eq!(frame(Spinner::Gravity, 800), "⣀⣀⣀⣠⣄⣀⣀⣀", "landed midway");
    assert_eq!(frame(Spinner::Gravity, 1_600), "⣀⣀⣀⣀⣀⣀⣀⣤", "the right wall");
    for ms in clock(3_200) {
        assert!(
            dots(Spinner::Gravity, ms).iter().all(|column| column[3]),
            "the floor runs under every frame: {ms} ms"
        );
    }
    let ball = lights(Spinner::Gravity, 0)[0];
    assert!(ball > 0.97, "the ball is lit: {ball}");
    let floor = [false, true, true, true, true, true, true, true];
    assert_eq!(
        at_rest(Spinner::Gravity, 0),
        floor,
        "the bare floor wears the line's dim: an ember's ink is too faint to stand on"
    );
}

#[test]
fn the_gravity_ball_is_against_either_wall_for_as_long() {
    // With its column rounded down the ball sat at the left wall for two
    // hundred milliseconds and at the right one for a single one, which no
    // frame lands on: on screen it turned back a dot short.
    let ball = |ms: u64| {
        dots(Spinner::Gravity, ms)
            .iter()
            .position(|column| column[..3].contains(&true))
            .expect("a ball over the floor")
    };
    let against = |wall: usize| (0..3_200).filter(|&ms| ball(ms) == wall).count();
    let far = SPINNER_TRACK_CELLS * 2 - 2; // the ball is two dots across
    let (left, right) = (against(0), against(far));
    assert!(
        left.abs_diff(right) <= 2,
        "{left} ms against the left wall, {right} ms against the right one"
    );
    assert!(left > 64, "long enough to be drawn: {left} ms");
}

#[test]
fn the_sparkle_opens_a_point_into_a_star_and_closes_it() {
    // A frame every 120 ms, out and back, so the point and the full star are
    // each held for two. What grows is the star: its colour holds.
    let round: String = (0..12)
        .map(|step| frame(Spinner::Sparkle, step * 120))
        .collect();
    assert_eq!(round, "·✢✲✶✻✽✽✻✶✲✢·");
    for ms in clock(1_440) {
        assert_eq!(lights(Spinner::Sparkle, ms).len(), 1, "one cell");
        assert!(
            lights(Spinner::Sparkle, ms)[0] > 0.97,
            "always lit: {ms} ms"
        );
    }
}

#[test]
fn no_star_is_an_emoji_as_well() {
    // The dingbats Unicode lists as emoji too. Some systems draw those as
    // coloured pictures two columns wide, whatever the width tables say,
    // and the verb would jump each time one came round.
    const EMOJI: &str = "✂✅✈✉✊✋✌✍✏✒✔✖✝✡✨✳✴❄❇❌❎❓❔❕❗❣❤➕➖➗➡➰➿";
    for star in SPINNER_SPARKLE_STARS {
        assert!(!EMOJI.contains(star), "{star:?}");
    }
}

#[test]
fn the_heartbeat_traces_one_beat_a_sweep_behind_its_pen() {
    // The pen takes a dot column every 75 ms, so a sweep is 1.2 s: fifty
    // beats a minute, a heart at rest.
    for (ms, drawn) in [
        (150, "⠤⠄ ⡸⡤⠔⠢⠤"),
        (300, "⠤⠔⠄ ⡤⠔⠢⠤"),   // a small bump,
        (450, "⠤⠔⠤⡀ ⠔⠢⠤"),   // a dip,
        (525, "⠤⠔⠤⡸ ⠐⠢⠤"),   // the spike,
        (600, "⠤⠔⠤⡸⡄ ⠢⠤"),   // its fall,
        (900, "⠤⠔⠤⡸⡤⠔⠂ "),   // a rounder bump,
        (1_125, " ⠐⠤⡸⡤⠔⠢⠤"), // and the line runs on level
    ] {
        assert_eq!(frame(Spinner::Heartbeat, ms), drawn, "at {ms} ms");
    }
    for ms in clock(1_200) {
        let pen = usize::try_from(ms / 75).expect("a few");
        let trace = dots(Spinner::Heartbeat, ms);
        for ahead in 1..=3 {
            assert!(
                !trace[(pen + ahead) % 16].contains(&true),
                "clear ahead of the pen, so it never meets its last sweep: {ms} ms"
            );
        }
        for behind in 0..13 {
            assert!(
                trace[(pen + 16 - behind) % 16].contains(&true),
                "one line behind it: {ms} ms"
            );
        }
        assert!(
            (0..16).all(|col| !trace[col][0] || col == 7),
            "only the spike reaches the top: {ms} ms"
        );
    }
    let burning = lights(Spinner::Heartbeat, 1_125);
    assert!(
        burning[1..].is_sorted() && burning[7] > 0.97 && burning[1] < 0.2,
        "brightest at the pen, burning out behind it: {burning:?}"
    );
}

#[test]
fn the_comet_falls_across_and_its_tail_burns_out() {
    // The head is two dots deep and takes one dot column every 48 ms.
    let lit = |ms| -> Vec<usize> {
        dots(Spinner::Comet, ms)
            .iter()
            .enumerate()
            .filter(|(_, column)| column.iter().any(|&on| on))
            .map(|(col, _)| col)
            .collect()
    };
    let row = |ms, col: usize| {
        dots(Spinner::Comet, ms)[col]
            .iter()
            .position(|&on| on)
            .expect("the comet's dot")
    };
    for col in 10..16 {
        let ms = 48 * col as u64;
        assert_eq!(
            lit(ms),
            (col - 9..=col).collect::<Vec<_>>(),
            "ten dots long, its head at column {col}"
        );
    }
    assert!(
        row(0, 0) < row(48 * 8, 8) && row(48 * 8, 8) < row(48 * 15, 15),
        "it comes in high and goes out low"
    );
    let flying = lights(Spinner::Comet, 48 * 15);
    assert!(
        flying[3..].is_sorted() && flying[7] > 0.9 && flying[3] < 0.2,
        "brightest at the head, burning out behind it: {flying:?}"
    );
    assert_eq!(
        lit(0),
        [0, 13, 14, 15],
        "the next one comes in as the last one's tail leaves"
    );
}

#[test]
fn the_orbit_chases_its_own_tail_round_a_ring() {
    /// The ring's eight dots, clockwise from the top left, by dot column and
    /// row.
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
    let mut longest = 0;
    let mut shortest = usize::MAX;
    for ms in clock(1_800) {
        let on = dots(Spinner::Orbit, ms);
        let head = usize::try_from(ms * 8 / 900).expect("a few") % 8;
        let is_lit = |back: usize| {
            let (col, row) = RING[(head + 8 - back) % 8];
            on[col][row]
        };
        let arc = (0..8).take_while(|&back| is_lit(back)).count();
        assert_eq!(
            on.concat().iter().filter(|&&on| on).count(),
            arc,
            "one unbroken arc behind the head, nothing inside the ring: {ms} ms"
        );
        longest = longest.max(arc);
        shortest = shortest.min(arc);
    }
    assert_eq!((shortest, longest), (2, 6), "the arc grows and shrinks");
}

#[test]
fn the_bars_each_keep_their_own_beat() {
    let heights = |bar: usize| -> Vec<u32> {
        clock(60_000)
            .map(|ms| {
                let glyph = frame(Spinner::Bars, ms).chars().nth(bar);
                ink(glyph.expect("five bars")) as u32
            })
            .collect()
    };
    let bars: Vec<Vec<u32>> = (0..5).map(heights).collect();
    for (i, bar) in bars.iter().enumerate() {
        assert_eq!(bar.iter().min(), Some(&1), "bar {i} falls all the way");
        assert_eq!(bar.iter().max(), Some(&7), "bar {i} rises all the way");
        for (j, other) in bars.iter().enumerate().skip(i + 1) {
            let together = bar.iter().zip(other).filter(|(a, b)| a == b).count();
            assert!(
                together * 3 < bar.len(),
                "bars {i} and {j} move together: {together} of {} frames",
                bar.len()
            );
        }
    }
    assert_eq!(frame(Spinner::Bars, 0), "▁▁▁▁▁", "a turn opens on silence");
}

#[test]
fn the_bars_jump_up_and_fall_back_slower() {
    // As a level meter's do: struck by the beat, let go after it. Climbing as
    // slowly as they fell, they breathed.
    for bar in 0..5 {
        let (mut up, mut down) = (0, 0);
        let mut last = 0.0;
        let mut climbing = false;
        for ms in (0..60_000).step_by(8) {
            let glyph = frame(Spinner::Bars, ms).chars().nth(bar);
            let height = ink(glyph.expect("five bars"));
            if height != last {
                climbing = height > last;
                last = height;
            }
            *(if climbing { &mut up } else { &mut down }) += 1;
        }
        assert!(
            down * 2 > up * 3,
            "bar {bar} climbs for {up} looks and falls for {down}"
        );
    }
}
