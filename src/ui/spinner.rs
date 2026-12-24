//! The status line's **spinner styles**: what each [`Spinner`] draws at a
//! moment of its turn (`docs/screen/spinner.md`).
//!
//! A style is a pure function from the turn's clock to a row of cells, each a
//! glyph and how lit it is, drawn in dots ([`Canvas`]), in bars ([`bar`]) or,
//! for the [`sparkle`], as a star. [`spinner_spans`] is the one place light
//! becomes colour: the banner's wash where the cell stands, fading to one
//! unlit ink, so every style follows `/theme` and matches the verb beside it.
//! How fast each one goes and how far it reaches is in `theme` (*The spinner
//! styles*).

use std::f32::consts::TAU;

use super::theme::*;
use super::wrap::blend_color;
use super::*;

use crate::app::Spinner;

/// One cell of a frame.
struct LitCell {
    glyph: char,
    /// From 0, the unlit ink, to 1, the banner's wash.
    light: f32,
}

/// The spinner opening the status line in the session's `spinner` style,
/// `elapsed` into the turn: one span a cell, the last one carrying the space
/// before the verb. Pure, like the shimmer, so the `/spinner` picker draws
/// its rows with it too.
pub(super) fn spinner_spans(spinner: Spinner, elapsed: Duration) -> Vec<Span<'static>> {
    let ms = elapsed.as_millis();
    let cells = match spinner {
        Spinner::Tide => tide(ms),
        Spinner::Pulse => pulse(ms),
        Spinner::Helix => helix(ms),
        Spinner::Wave => wave(ms),
        Spinner::Gravity => gravity(ms),
        Spinner::Cradle => cradle(ms),
        Spinner::Sparkle => sparkle(ms),
        Spinner::Dots => dots(ms),
        Spinner::Comet => comet(ms),
        Spinner::Orbit => orbit(ms),
        Spinner::Bars => bars(ms),
    };
    let total = cells.len();
    cells
        .iter()
        .enumerate()
        .map(|(col, cell)| {
            let mut text = cell.glyph.to_string();
            if col + 1 == total {
                text.push(' ');
            }
            let wash = header_gradient_at(col, total);
            let color = blend_color(wash, spinner_unlit_color(), cell.light);
            // Never bold: it smears dots into a blob, and in the terminal's
            // own colours it brightens them.
            Span::styled(text, Style::new().fg(color))
        })
        .collect()
}

// --- the styles, slowest first ---

/// A swell as long as the track, rolling along it.
fn tide(ms: u128) -> Vec<LitCell> {
    let roll = phase(ms, SPINNER_TIDE_ROLL);
    (0..SPINNER_TRACK_CELLS)
        .map(|cell| bar(swell(cell as f32 / SPINNER_TRACK_CELLS as f32 - roll)))
        .collect()
}

/// An orb in the middle of its cells, lighting up as it swells.
fn pulse(ms: u128) -> Vec<LitCell> {
    let breath = breath(ms, SPINNER_PULSE_BREATH);
    let [half_width, half_height] = [0, 1].map(|axis| {
        let (small, full) = (SPINNER_PULSE_OUT[axis], SPINNER_PULSE_IN[axis]);
        small + (full - small) * breath
    });
    let mut canvas = Canvas::new(SPINNER_PULSE_CELLS);
    let middle = |dots: usize| (dots - 1) as f32 / 2.0;
    for col in 0..canvas.cols() {
        for row in 0..DOT_ROWS {
            let x = (col as f32 - middle(canvas.cols())) / half_width;
            let y = (row as f32 - middle(DOT_ROWS)) / half_height;
            if x * x + y * y <= 1.0 {
                canvas.dot(col, row, breath);
            }
        }
    }
    canvas.cells()
}

/// Two strands, one the other's mirror, dimming where they pass.
fn helix(ms: u128) -> Vec<LitCell> {
    let mut canvas = Canvas::new(SPINNER_TRACK_CELLS);
    for (col, height) in rolling_line(canvas.cols(), phase(ms, SPINNER_HELIX_TURN)) {
        let row = line_row(height);
        let light = at_least_resting(height * height);
        canvas.dot(col, row, light);
        canvas.dot(col, DOT_ROWS - 1 - row, light);
    }
    canvas.cells()
}

/// One line, lit by how high it rides.
fn wave(ms: u128) -> Vec<LitCell> {
    let mut canvas = Canvas::new(SPINNER_TRACK_CELLS);
    for (col, height) in rolling_line(canvas.cols(), phase(ms, SPINNER_WAVE_ROLL)) {
        canvas.dot(
            col,
            line_row(height),
            at_least_resting((1.0 + height) / 2.0),
        );
    }
    canvas.cells()
}

/// A lit ball on an unlit floor, at one speed from wall to wall while it hops.
fn gravity(ms: u128) -> Vec<LitCell> {
    let mut canvas = Canvas::new(SPINNER_TRACK_CELLS);
    for col in 0..canvas.cols() {
        canvas.dot(col, DOT_ROWS - 1, 0.0);
    }
    let reach = (canvas.cols() - BALL) as f32;
    // To the nearest dot, so it is against either wall for as long.
    let col = (ping_pong(ms, SPINNER_GRAVITY_SWEEP) * reach).round() as usize;
    canvas.ball(col, hop(ms, SPINNER_GRAVITY_HOP), 1.0);
    canvas.cells()
}

/// Three balls a dot apart. The end ones swing out to the walls in turn, fast
/// off the knock and slow at the top, and the middle one never moves.
fn cradle(ms: u128) -> Vec<LitCell> {
    let mut canvas = Canvas::new(SPINNER_TRACK_CELLS);
    let middle = (canvas.cols() - BALL) / 2;
    let (left, right) = (middle - BALL - 1, middle + BALL + 1);
    // The left ball hangs as far from its wall as the right one from its own.
    let out_by = |swing: f32| (swing * left as f32).round() as usize;
    let swing = (TAU * phase(ms, SPINNER_CRADLE_SWING)).sin();
    let (swing_left, swing_right) = (swing.max(0.0), (-swing).max(0.0));
    for (col, swing) in [
        (left - out_by(swing_left), swing_left),
        (middle, 0.0),
        (right + out_by(swing_right), swing_right),
    ] {
        let light = at_least_resting((swing / SPINNER_CRADLE_LIT).min(1.0));
        canvas.ball(col, swing * swing, light);
    }
    canvas.cells()
}

/// A star opening from a point to full bloom and closing again. It is lit all
/// the way through: what grows is the star.
fn sparkle(ms: u128) -> Vec<LitCell> {
    let round = SPINNER_SPARKLE_STARS.len() * 2;
    let step = (ms / SPINNER_SPARKLE_STEP.as_millis() % round as u128) as usize;
    vec![LitCell {
        glyph: SPINNER_SPARKLE_STARS[step.min(round - 1 - step)],
        light: 1.0,
    }]
}

/// Three balls hopping one after another, then all down until the next round.
fn dots(ms: u128) -> Vec<LitCell> {
    let mut canvas = Canvas::new(SPINNER_DOTS_CELLS);
    let round = ms % SPINNER_DOTS_ROUND.as_millis();
    for (turn, col) in (0..canvas.cols()).step_by(BALL * 2).enumerate() {
        let height = round
            .checked_sub(SPINNER_DOTS_STAGGER.as_millis() * turn as u128)
            .filter(|&since| since < SPINNER_DOTS_HOP.as_millis())
            .map_or(0.0, |since| hop(since, SPINNER_DOTS_HOP));
        canvas.ball(col, height, at_least_resting(height));
    }
    canvas.cells()
}

/// A head two dots deep falling across the track. Every column it has passed
/// burns out where it is, and that is the tail.
fn comet(ms: u128) -> Vec<LitCell> {
    let mut canvas = Canvas::new(SPINNER_TRACK_CELLS);
    let step = SPINNER_COMET_STEP.as_millis();
    let apart = step * SPINNER_COMET_APART;
    let burn = step * SPINNER_COMET_TAIL;
    let last = (canvas.cols() - 1) as f32;
    for col in 0..canvas.cols() {
        let since = (ms % apart + apart - step * col as u128) % apart;
        if since >= burn {
            continue;
        }
        let row = spare_rows(col as f32 / last);
        let light = 1.0 - since as f32 / burn as f32;
        canvas.dot(col, row, light);
        if since < step * SPINNER_COMET_HEAD {
            canvas.dot(col, row + 1, light);
        }
    }
    canvas.cells()
}

/// An arc round a ring, its head the brightest dot, that stretches over one
/// lap and gathers over the next.
fn orbit(ms: u128) -> Vec<LitCell> {
    /// The ring by dot column and row, clockwise from the top left.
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
    let mut canvas = Canvas::new(SPINNER_ORBIT_CELLS);
    let head = (phase(ms, SPINNER_ORBIT_LAP) * RING.len() as f32) as usize;
    let (short, long) = SPINNER_ORBIT_ARC;
    let stretch = breath(ms, SPINNER_ORBIT_STRETCH) * (long - short) as f32;
    let arc = short + stretch.round() as usize;
    for back in 0..arc {
        let (col, row) = RING[(head + RING.len() - back) % RING.len()];
        canvas.dot(col, row, 1.0 - back as f32 / arc as f32);
    }
    canvas.cells()
}

/// Bars that jump on beats of their own, each under a slower swell, so no two
/// keep together and the eye finds no loop.
fn bars(ms: u128) -> Vec<LitCell> {
    let apart = SPINNER_BARS_APART.as_millis();
    SPINNER_BARS_BEATS
        .iter()
        .zip(0..)
        .map(|(&(beat, swell), nth)| {
            // The swells start apart; the beats all start from silence.
            let loudness = breath(ms + nth * apart, swell);
            bar(breath(ms, beat) * at_least(SPINNER_BARS_QUIET, loudness))
        })
        .collect()
}

// --- drawing ---

/// Dot rows down a braille cell.
const DOT_ROWS: usize = 4;

/// A ball is this many dots across and down.
const BALL: usize = 2;

/// The bits of a braille glyph (`U+2800` and up) by dot column and dot row.
/// Unicode numbers the bottom row's two dots last, out of the pattern.
const DOT_BITS: [[u8; DOT_ROWS]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];

/// A row of braille cells, two dot columns by [`DOT_ROWS`] each: enough
/// inside one text row for a ball to hop and a line to roll.
struct Canvas(Vec<(u8, f32)>);

impl Canvas {
    fn new(cells: usize) -> Self {
        Self(vec![(0, 0.0); cells])
    }

    /// Dot columns across.
    fn cols(&self) -> usize {
        self.0.len() * 2
    }

    /// Turn on the dot at `col` and `row`, the top row being 0. A cell is one
    /// glyph in one colour, so it takes the light of its brightest dot.
    fn dot(&mut self, col: usize, row: usize, light: f32) {
        let (bits, lit) = &mut self.0[col / 2];
        *bits |= DOT_BITS[col % 2][row];
        *lit = lit.max(light);
    }

    /// Draw a [`BALL`] with its left edge at `col`, `height` of 0 (on the
    /// floor) to 1 off it. It stays whole all the way up.
    fn ball(&mut self, col: usize, height: f32, light: f32) {
        let top = DOT_ROWS - BALL - spare_rows(height);
        for dx in 0..BALL {
            for dy in 0..BALL {
                self.dot(col + dx, top + dy, light);
            }
        }
    }

    fn cells(self) -> Vec<LitCell> {
        self.0
            .into_iter()
            .map(|(bits, light)| LitCell {
                // A cell with no dots is a space: some fonts draw the blank
                // braille glyph as eight hollow ones.
                glyph: char::from_u32(0x2800 + u32::from(bits))
                    .filter(|_| bits != 0)
                    .unwrap_or(' '),
                light,
            })
            .collect()
    }
}

/// The dot rows a two-dot shape has gone, `way` of 0 to 1 through the ones
/// it has to spare in a cell.
fn spare_rows(way: f32) -> usize {
    (way * (DOT_ROWS - BALL) as f32).round() as usize
}

/// A sine one track long, `rolled` of a wavelength along: each dot column
/// with its height there, 1 at the crest and -1 in the trough.
fn rolling_line(cols: usize, rolled: f32) -> impl Iterator<Item = (usize, f32)> {
    (0..cols).map(move |col| {
        // The middle of the dot, so the line is even about its crest.
        let at = (col as f32 + 0.5) / cols as f32;
        (col, (TAU * (at - rolled)).sin())
    })
}

/// The dot row a [`rolling_line`] passes through at `height`.
fn line_row(height: f32) -> usize {
    ((1.0 - height) / 2.0 * (DOT_ROWS - 1) as f32).round() as usize
}

/// A bar filling `height` of a cell, 0 to 1, and lit by it.
fn bar(height: f32) -> LitCell {
    let top = (SPINNER_BARS.len() - 1) as f32;
    LitCell {
        glyph: SPINNER_BARS[(height * top).round() as usize],
        light: at_least_resting(height),
    }
}

/// `light` of 0 to 1, raised so 0 still shows as [`SPINNER_REST_LIGHT`]: the
/// low parts of a shape rest, they don't go out.
fn at_least_resting(light: f32) -> f32 {
    at_least(SPINNER_REST_LIGHT, light)
}

/// `way` of 0 to 1, squeezed to start from `low` instead of from nothing.
fn at_least(low: f32, way: f32) -> f32 {
    low + (1.0 - low) * way
}

// --- motion ---

/// How far `ms` is through a loop of `period`, 0 to 1. Every clock here is
/// folded in whole milliseconds first, so a turn that has run for days still
/// draws the frames its first seconds did.
fn phase(ms: u128, period: Duration) -> f32 {
    let period = period.as_millis();
    (ms % period) as f32 / period as f32
}

/// 0 to 1 and back over each `period`, at one speed.
fn ping_pong(ms: u128, period: Duration) -> f32 {
    let period = period.as_millis();
    let at = ms % period;
    (2 * at.min(period - at)) as f32 / period as f32
}

/// 0 to 1 and back as `t` goes a whole turn, easing at both ends.
fn swell(t: f32) -> f32 {
    0.5 * (1.0 - (TAU * t).cos())
}

/// A [`swell`] over each `period`, its way out the exact mirror of its way in.
fn breath(ms: u128, period: Duration) -> f32 {
    swell(ping_pong(ms, period) / 2.0)
}

/// 0 to 1 and back over each `period` as a thrown ball goes: fast off the
/// floor, slow at the top.
fn hop(ms: u128, period: Duration) -> f32 {
    let period = period.as_millis();
    let at = ms % period;
    (4 * at * (period - at)) as f32 / (period * period) as f32
}
