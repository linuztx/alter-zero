//! The status line's **spinner**: the small moving picture it opens with, in
//! the style `/spinner` chose (`docs/screen/spinner.md`; `gravity` is the
//! default).
//!
//! Each style draws one thing that really moves, at the pace it really moves
//! at: a swell rolls by for seconds, a meteor is gone in under one. They
//! share two canvases, a braille [`Track`] and a row of block [`bars`], and
//! one rule of light ([`glow`]): what rests wears the line's dim, what moves
//! wears the banner's wash by where it is, and a light going out fades to an
//! ember first. The glyphs, sizes and times are in `theme`.
//!
//! Pure: a frame is a function of the elapsed time alone, worked out in
//! whole milliseconds ([`into_cycle`]), so an hour into a turn a style draws
//! the very frames its first cycle did. The status line
//! ([`super::status`]) and every row of the `/spinner` page
//! ([`super::spinner_view`]) take their spinner from the one
//! [`spinner_spans`], so what the page shows and what a turn shows can't
//! disagree.

use std::f32::consts::{FRAC_PI_2, TAU};

use super::theme::*;
use super::wrap::{blend_color, lerp_color};
use super::*;

use crate::app::Spinner;

/// The spinner opening the status line: the frame `spinner` shows at
/// `elapsed`, a span a cell, the last ending in the separator space before
/// the verb.
pub(super) fn spinner_spans(spinner: Spinner, elapsed: Duration) -> Vec<Span<'static>> {
    match spinner {
        Spinner::Tide => tide(elapsed),
        Spinner::Breath => breath(elapsed),
        Spinner::Helix => helix(elapsed),
        Spinner::Ripple => ripple(elapsed),
        Spinner::Gravity => gravity(elapsed),
        Spinner::Orbit => orbit(elapsed),
        Spinner::Cradle => cradle(elapsed),
        Spinner::Heartbeat => heartbeat(elapsed),
        Spinner::Whirl => whirl(elapsed),
        Spinner::Tempo => tempo(elapsed),
        Spinner::Meteor => meteor(elapsed),
    }
}

// --- Time ---

/// How far into its `period` a cycle is at `elapsed`, in whole milliseconds:
/// nothing is lost to rounding however long the turn has run.
fn into_cycle(elapsed: Duration, period: Duration) -> usize {
    (elapsed.as_millis() % period.as_millis()) as usize
}

/// Which of `steps` equal steps of its `period` a cycle is on.
fn step(elapsed: Duration, period: Duration, steps: usize) -> usize {
    into_cycle(elapsed, period) * steps / period.as_millis() as usize
}

/// The share of its `period` a cycle has run, from 0 up to 1.
fn phase(elapsed: Duration, period: Duration) -> f32 {
    into_cycle(elapsed, period) as f32 / period.as_millis() as f32
}

/// Out and back at constant speed, 0 → 1 → 0 once a `period`, turning hard
/// at both ends.
fn ping_pong(elapsed: Duration, period: Duration) -> f32 {
    let (ms, period) = (into_cycle(elapsed, period), period.as_millis() as usize);
    (2 * ms.min(period - ms)) as f32 / period as f32
}

/// One parabolic arc a `period`, 0 at take-off and landing and 1 at the
/// apex: gravity with no damping.
fn hop(elapsed: Duration, period: Duration) -> f32 {
    let (ms, period) = (into_cycle(elapsed, period), period.as_millis() as usize);
    (4 * ms * (period - ms)) as f32 / (period * period) as f32
}

/// A raised cosine easing 0 → 1 → 0 once a turn, `turns` round.
fn swell(turns: f32) -> f32 {
    0.5 * (1.0 - (TAU * turns).cos())
}

// --- Light ---

/// The banner's wash at `cell` of a picture `cells` wide, `light` of its
/// full strength: the wash itself at 1, the ember it goes out in at 0.
fn glow(cell: usize, cells: usize, light: f32) -> Color {
    blend_color(
        header_gradient_at(cell, cells),
        spinner_ember_color(),
        light,
    )
}

/// The light on a part that dims without ever going out, `level` of the way
/// from its dimmest ([`SPINNER_LOW_LIGHT`]) to full.
fn dimmed(level: f32) -> f32 {
    SPINNER_LOW_LIGHT + (1.0 - SPINNER_LOW_LIGHT) * level
}

/// A frame's cells as spans, the last carrying the separator space before
/// the verb. Not bold: dots and bars are dense already, and a synthesized
/// bold blurs them.
fn frame_spans(cells: impl IntoIterator<Item = (char, Color)>) -> Vec<Span<'static>> {
    let mut spans: Vec<Span<'static>> = cells
        .into_iter()
        .map(|(glyph, color)| Span::styled(glyph.to_string(), Style::new().fg(color)))
        .collect();
    if let Some(last) = spans.last_mut() {
        last.content.to_mut().push(' ');
    }
    spans
}

// --- The canvases ---

/// The dot bits of a braille cell (`U+2800 + bits`) by dot column (0 left,
/// 1 right) and dot row (0 top … 3 bottom). Unicode numbers dots 1–3 down
/// the left and 4–6 down the right, then 7 and 8 along the bottom, which is
/// why the bottom row's bits (`0x40`, `0x80`) break the doubling pattern.
const BRAILLE_DOTS: [[u8; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];

/// A braille **track**: `CELLS` cells of 2 × 4 dots. A cell is one glyph, so
/// it carries one colour: the dim [`status_detail_color`] until something
/// coloured lands on it.
struct Track<const CELLS: usize> {
    cells: [u8; CELLS],
    colors: [Color; CELLS],
}

impl<const CELLS: usize> Track<CELLS> {
    /// Dot columns across the track, two a cell.
    const COLS: usize = CELLS * 2;
    /// The bottom dot row, which things stand on.
    const FLOOR: usize = 3;

    fn new() -> Self {
        Self {
            cells: [0; CELLS],
            colors: [status_detail_color(); CELLS],
        }
    }

    /// Light the dot at (`col`, `row`) and give its cell `color`, over
    /// whatever it had; `None` leaves the cell's colour alone, as something
    /// at rest does.
    fn dot(&mut self, col: usize, row: usize, color: Option<Color>) {
        self.cells[col / 2] |= BRAILLE_DOTS[col % 2][row];
        if let Some(color) = color {
            self.colors[col / 2] = color;
        }
    }

    /// The dot at (`col`, `row`), glowing at `light` ([`glow`]).
    fn light(&mut self, col: usize, row: usize, light: f32) {
        self.dot(col, row, Some(glow(col / 2, CELLS, light)));
    }

    /// A ball two dots square, its left column at `col` and `lift` dots off
    /// the floor.
    fn ball(&mut self, col: usize, lift: usize, color: Option<Color>) {
        for dx in 0..2 {
            for dy in 0..2 {
                self.dot(col + dx, Self::FLOOR - lift - dy, color);
            }
        }
    }

    /// The track as spans ([`frame_spans`]). A cell with no dot is a plain
    /// space: some fonts draw the blank braille cell as eight hollow dots.
    fn spans(self) -> Vec<Span<'static>> {
        frame_spans(
            self.cells
                .into_iter()
                .zip(self.colors)
                .map(|(bits, color)| {
                    let glyph = match bits {
                        0 => ' ',
                        // Every value 0x2800..=0x28FF is an assigned braille
                        // pattern, so the fallback never fires.
                        _ => char::from_u32(0x2800 + u32::from(bits)).unwrap_or(' '),
                    };
                    (glyph, color)
                }),
        )
    }
}

/// `count` block **bars** side by side, each `height(bar)` tall: from 0, the
/// lowest bar, so the row never has a hole in it, to 1, [`SPINNER_BARS`]'
/// `crest`th. The higher a bar stands, the brighter it glows.
fn bars(count: usize, crest: usize, height: impl Fn(usize) -> f32) -> Vec<Span<'static>> {
    frame_spans((0..count).map(|bar| {
        let height = height(bar);
        let step = (height * (crest - 1) as f32).round() as usize;
        (SPINNER_BARS[step], glow(bar, count, dimmed(height)))
    }))
}

// --- The styles, from the calmest to the quickest ---

/// `tide`: one long swell rolling through, a crest and a trough always in
/// view.
fn tide(elapsed: Duration) -> Vec<Span<'static>> {
    let rolled = phase(elapsed, SPINNER_TIDE_PERIOD);
    bars(SPINNER_TRACK_CELLS, SPINNER_TIDE_CREST, |cell| {
        swell(cell as f32 / SPINNER_TRACK_CELLS as f32 - rolled)
    })
}

/// `breath`: an orb that fills, holds, lets go for longer than it filled, as
/// a breath at rest does, and waits a moment before the next.
fn breath(elapsed: Duration) -> Vec<Span<'static>> {
    let [filling, held, emptying] = [SPINNER_BREATH_IN, SPINNER_BREATH_HOLD, SPINNER_BREATH_OUT]
        .map(|part| part.as_millis() as usize);
    let ms = into_cycle(elapsed, SPINNER_BREATH_PERIOD);
    let full = if ms < filling {
        ms as f32 / filling as f32
    } else {
        // Never fuller than full, which is the hold, nor emptier than empty,
        // which is the rest.
        let left = (filling + held + emptying).saturating_sub(ms);
        left.min(emptying) as f32 / emptying as f32
    };
    let size = full * (SPINNER_BREATH_ORBS.len() - 1) as f32;
    let orb = SPINNER_BREATH_ORBS[size.round() as usize];
    frame_spans(
        orb.into_iter()
            .enumerate()
            .map(|(cell, glyph)| (glyph, glow(cell, orb.len(), dimmed(full)))),
    )
}

/// `helix`: two strands turning about the line, each the other's mirror,
/// brightest where they stand furthest apart and dimmest where they cross.
fn helix(elapsed: Duration) -> Vec<Span<'static>> {
    let mut track = Track::<SPINNER_TRACK_CELLS>::new();
    let turned = phase(elapsed, SPINNER_HELIX_PERIOD);
    let cols = Track::<SPINNER_TRACK_CELLS>::COLS;
    let floor = Track::<SPINNER_TRACK_CELLS>::FLOOR;
    for col in 0..cols {
        let height = (TAU * ((col as f32 + 0.5) / cols as f32 - turned)).sin();
        let row = ((1.0 - height) / 2.0 * floor as f32).round() as usize;
        for strand in [row, floor - row] {
            track.light(col, strand, dimmed(height * height));
        }
    }
    track.spans()
}

/// `ripple`: a drop falling on still water, and the one ring it raises
/// running out to both walls, sinking and dimming as it goes.
fn ripple(elapsed: Duration) -> Vec<Span<'static>> {
    let mut track = Track::<SPINNER_TRACK_CELLS>::new();
    let cols = Track::<SPINNER_TRACK_CELLS>::COLS;
    let floor = Track::<SPINNER_TRACK_CELLS>::FLOOR;
    let ms = into_cycle(elapsed, SPINNER_RIPPLE_PERIOD);
    let fall = SPINNER_RIPPLE_FALL.as_millis() as usize;
    if ms < fall {
        for col in 0..cols {
            track.dot(col, floor, None);
        }
        let fallen = ms as f32 / fall as f32;
        let row = (fallen * fallen * floor as f32) as usize;
        for col in [cols / 2 - 1, cols / 2] {
            track.light(col, row, 1.0);
        }
        return track.spans();
    }
    let run = (ms - fall) as f32 / (SPINNER_RIPPLE_PERIOD.as_millis() as usize - fall) as f32;
    for col in 0..cols {
        let out = (col as f32 - (cols - 1) as f32 / 2.0).abs();
        let off = (out - run * SPINNER_RIPPLE_REACH) / SPINNER_RIPPLE_HALF_WIDTH;
        let crest = if off.abs() < 1.0 {
            (FRAC_PI_2 * off).cos()
        } else {
            0.0
        };
        match ((1.0 - run) * SPINNER_RIPPLE_HEIGHT * crest).round() as usize {
            0 => track.dot(col, floor, None),
            lift => track.light(col, floor - lift, dimmed(1.0 - run)),
        }
    }
    track.spans()
}

/// `gravity`: a ball ping-ponging along a dim floor at constant speed, one
/// round trip a [`SPINNER_GRAVITY_SWEEP`] with a hard reversal at each wall,
/// while it hops on a parabola, one hop a [`SPINNER_GRAVITY_HOP`]: four a
/// round trip, so it touches down exactly as it meets each wall. At rest its
/// bottom row is the floor's, so it reads as landing rather than hovering.
/// It wears the banner's wash by where it is along the track.
fn gravity(elapsed: Duration) -> Vec<Span<'static>> {
    let mut track = Track::<SPINNER_TRACK_CELLS>::new();
    let cols = Track::<SPINNER_TRACK_CELLS>::COLS;
    for col in 0..cols {
        track.dot(col, Track::<SPINNER_TRACK_CELLS>::FLOOR, None);
    }
    // The ball's left dot column, so its right one stays on the track, and
    // the nearest one, so it rests against either wall for as long.
    let reach = (cols - 2) as f32;
    let col = (ping_pong(elapsed, SPINNER_GRAVITY_SWEEP) * reach).round() as usize;
    let lift = (hop(elapsed, SPINNER_GRAVITY_HOP) * 2.0).round() as usize;
    let color = lerp_color(
        header_gradient_start(),
        header_gradient_end(),
        col as f32 / reach,
    );
    track.ball(col, lift, Some(color));
    track.spans()
}

/// `orbit`: a planet holding still near one end of a long path and a moon
/// going round it, the last places it was glowing behind it.
fn orbit(elapsed: Duration) -> Vec<Span<'static>> {
    let mut track = Track::<SPINNER_ORBIT_CELLS>::new();
    track.ball(SPINNER_ORBIT_PLANET, 1, None);
    for (ago, light) in SPINNER_ORBIT_TRAIL {
        // A lap on, so the trail reaches back before the turn began.
        let (col, row) = moon(elapsed + SPINNER_ORBIT_PERIOD - ago);
        track.light(col, row, light);
    }
    track.spans()
}

/// The dot of its path the moon is on at `elapsed`, each held for as long as
/// [`SPINNER_ORBIT_STAY`] says.
fn moon(elapsed: Duration) -> (usize, usize) {
    let mut ms = into_cycle(elapsed, SPINNER_ORBIT_PERIOD);
    for dot in SPINNER_ORBIT_PATH {
        let stay = SPINNER_ORBIT_STAY[dot.0];
        if ms < stay {
            return dot;
        }
        ms -= stay;
    }
    SPINNER_ORBIT_PATH[0]
}

/// `cradle`: Newton's cradle. The left ball swings out and back, the click
/// passes through the middle one, and the right one swings in its turn: a
/// pendulum, so it hangs at the top of each swing and is quickest as it
/// strikes.
fn cradle(elapsed: Duration) -> Vec<Span<'static>> {
    let mut track = Track::<SPINNER_TRACK_CELLS>::new();
    let swing = (TAU * phase(elapsed, SPINNER_CRADLE_PERIOD)).sin().abs();
    let out = (swing * SPINNER_CRADLE_REACH).round() as usize;
    let lift = (swing * swing * 2.0).round() as usize;
    let mut swinging = |col: usize| {
        let wash = glow(col / 2, SPINNER_TRACK_CELLS, 1.0);
        track.ball(col, lift, Some(wash));
    };
    let [left, middle, right] = SPINNER_CRADLE_BALLS;
    let resting = if step(elapsed, SPINNER_CRADLE_PERIOD, 2) == 0 {
        swinging(left - out);
        right
    } else {
        swinging(right + out);
        left
    };
    track.ball(middle, 0, None);
    track.ball(resting, 0, None);
    track.spans()
}

/// `heartbeat`: a monitor's trace. The pen draws the beat across the line,
/// the line burning down behind it, and a gap runs ahead of the pen so it
/// never meets what it drew the last time over.
fn heartbeat(elapsed: Duration) -> Vec<Span<'static>> {
    let mut track = Track::<SPINNER_TRACK_CELLS>::new();
    let cols = SPINNER_HEARTBEAT_TRACE.len();
    let pen = step(elapsed, SPINNER_HEARTBEAT_SWEEP, cols);
    let trace = cols - SPINNER_HEARTBEAT_GAP;
    // The oldest first, so a cell shines as bright as its newest dot.
    for behind in (0..trace).rev() {
        let col = (pen + cols - behind) % cols;
        let (top, bottom) = SPINNER_HEARTBEAT_TRACE[col];
        for row in top..=bottom {
            track.light(col, row, 1.0 - behind as f32 / trace as f32);
        }
    }
    track.spans()
}

/// `whirl`: an arc running round a ring no bigger than two cells, stretching
/// after its own tail over one lap and gathering itself over the next. It
/// never catches it: a closed ring would stand still.
fn whirl(elapsed: Duration) -> Vec<Span<'static>> {
    let mut track = Track::<SPINNER_WHIRL_CELLS>::new();
    let dots = SPINNER_WHIRL_RING.len();
    let head = step(elapsed, SPINNER_WHIRL_LAP, dots);
    let (short, long) = SPINNER_WHIRL_ARC;
    let stretch = swell(phase(elapsed, SPINNER_WHIRL_LAP * 2)) * (long - short) as f32;
    for behind in 0..short + stretch.round() as usize {
        let (col, row) = SPINNER_WHIRL_RING[(head + dots - behind) % dots];
        track.light(col, row, 1.0);
    }
    track.spans()
}

/// `tempo`: a level meter playing. Each bar jumps and falls back on a beat
/// of its own, and a longer measure swells under them all, so no two bars
/// move together and no bounce is quite the last one.
fn tempo(elapsed: Duration) -> Vec<Span<'static>> {
    let measure = phase(elapsed, SPINNER_TEMPO_MEASURE);
    bars(SPINNER_TEMPO_BEATS.len(), SPINNER_TEMPO_CREST, |bar| {
        let apart = bar as f32 * SPINNER_TEMPO_STAGGER;
        let beat = (phase(elapsed, SPINNER_TEMPO_BEATS[bar]) + apart).fract();
        let bounce = if beat < SPINNER_TEMPO_ATTACK {
            beat / SPINNER_TEMPO_ATTACK
        } else {
            (1.0 - beat) / (1.0 - SPINNER_TEMPO_ATTACK)
        };
        let loudness = SPINNER_TEMPO_QUIET + (1.0 - SPINNER_TEMPO_QUIET) * swell(measure + apart);
        bounce * loudness
    })
}

/// `meteor`: a bright body crossing at full tilt, and the embers it sheds,
/// scattered and burning out one by one where they fell. The last still
/// glows as the next meteor comes in, so the line is never bare.
fn meteor(elapsed: Duration) -> Vec<Span<'static>> {
    let mut track = Track::<SPINNER_TRACK_CELLS>::new();
    let crossing = SPINNER_METEOR_CROSSING.as_millis() as usize;
    let head = into_cycle(elapsed, SPINNER_METEOR_PERIOD) * SPINNER_METEOR_EMBERS.len() / crossing;
    for (col, (row, burns)) in SPINNER_METEOR_EMBERS.into_iter().enumerate() {
        match head.checked_sub(col) {
            Some(behind) if behind < SPINNER_METEOR_BODY => {
                track.light(col, 1, 1.0);
                track.light(col, 2, 1.0);
            }
            Some(behind) if behind < burns => {
                track.light(col, row, 1.0 - behind as f32 / SPINNER_METEOR_FADE);
            }
            // Burnt out, or not reached yet.
            _ => {}
        }
    }
    track.spans()
}
