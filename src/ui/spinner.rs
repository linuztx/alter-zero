//! The status line's **spinner styles**: what each [`Spinner`] draws at a
//! moment of its turn (`docs/screen/spinner.md`).
//!
//! A style is a pure function from the turn's clock to a row of cells, each a
//! glyph and how lit it is, drawn in dots ([`Canvas`]), in bars ([`bar`]) or,
//! for the [`sparkle`], as a star. [`spinner_spans`] is the one place light
//! becomes colour: the banner's wash where the cell stands, going out to one
//! faint ember, so every style follows `/theme` and matches the verb beside
//! it. What no light touches wears the line's own dim. How fast each one goes
//! and how far it reaches is in `theme` (*The spinner styles*).

use std::f32::consts::TAU;

use super::theme::*;
use super::wrap::blend_color;
use super::*;

use crate::app::Spinner;

/// One cell of a frame.
struct LitCell {
    glyph: char,
    /// From 0, gone out, to 1, the banner's wash. `None` where there is no
    /// light to go out: the floor under a ball, still water.
    light: Option<f32>,
}

/// The spinner opening the status line in the session's `spinner` style,
/// `elapsed` into the turn: one span a cell, the last one carrying the space
/// before the verb. Pure, like the shimmer, so the `/spinner` picker draws
/// its rows with it too.
pub(super) fn spinner_spans(spinner: Spinner, elapsed: Duration) -> Vec<Span<'static>> {
    let ms = elapsed.as_millis();
    let cells = match spinner {
        Spinner::Tide => tide(ms),
        Spinner::Ripple => ripple(ms),
        Spinner::Helix => helix(ms),
        Spinner::Wave => wave(ms),
        Spinner::Gravity => gravity(ms),
        Spinner::Sparkle => sparkle(ms),
        Spinner::Heartbeat => heartbeat(ms),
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
            let color = cell.light.map_or_else(status_detail_color, |light| {
                blend_color(wash, spinner_ember_color(), light)
            });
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

/// A drop on still water, and the ring it sends out to both walls, sinking
/// and dimming as it goes. The next drop is in the air by the time the ring
/// has gone, so the water never looks to have stopped.
fn ripple(ms: u128) -> Vec<LitCell> {
    let mut canvas = Canvas::new(SPINNER_TRACK_CELLS);
    let (every, fall) = (SPINNER_RIPPLE_EVERY, SPINNER_RIPPLE_FALL);
    // The ring sets out as the drop lands.
    let run = phase(ms + (every - fall).as_millis(), every);
    let strength = 1.0 - run;
    let middle = (canvas.cols() - 1) as f32 / 2.0;
    for col in 0..canvas.cols() {
        let out = (col as f32 - middle).abs();
        // How far across the ring the column stands, its two edges at 0 and 1.
        let across = 0.5 + (out - run * SPINNER_RIPPLE_REACH) / SPINNER_RIPPLE_WIDTH;
        let height = strength * SPINNER_RIPPLE_HEIGHT * swell(across.clamp(0.0, 1.0));
        match height.round() as usize {
            0 => canvas.rest(col),
            rows => canvas.dot(col, DOT_ROWS - 1 - rows, never_out(strength)),
        }
    }
    let at = ms % every.as_millis();
    if at < fall.as_millis() {
        // Squared, as a fall is: it hangs, then it drops.
        let fallen = (at as f32 / fall.as_millis() as f32).powi(2);
        let row = (fallen * (DOT_ROWS - 1) as f32) as usize;
        for col in [canvas.cols() / 2 - 1, canvas.cols() / 2] {
            canvas.dot(col, row, 1.0);
        }
    }
    canvas.cells()
}

/// Two strands, one the other's mirror, dimming where they pass.
fn helix(ms: u128) -> Vec<LitCell> {
    let mut canvas = Canvas::new(SPINNER_TRACK_CELLS);
    for (col, height) in rolling_line(canvas.cols(), phase(ms, SPINNER_HELIX_TURN)) {
        let row = line_row(height);
        let light = never_out(height * height);
        canvas.dot(col, row, light);
        canvas.dot(col, DOT_ROWS - 1 - row, light);
    }
    canvas.cells()
}

/// One line, lit by how high it rides.
fn wave(ms: u128) -> Vec<LitCell> {
    let mut canvas = Canvas::new(SPINNER_TRACK_CELLS);
    for (col, height) in rolling_line(canvas.cols(), phase(ms, SPINNER_WAVE_ROLL)) {
        canvas.dot(col, line_row(height), never_out((1.0 + height) / 2.0));
    }
    canvas.cells()
}

/// A lit ball on a floor that isn't, at one speed from wall to wall while it
/// hops.
fn gravity(ms: u128) -> Vec<LitCell> {
    let mut canvas = Canvas::new(SPINNER_TRACK_CELLS);
    for col in 0..canvas.cols() {
        canvas.rest(col);
    }
    let reach = (canvas.cols() - BALL) as f32;
    // To the nearest dot, so it is against either wall for as long.
    let col = (ping_pong(ms, SPINNER_GRAVITY_SWEEP) * reach).round() as usize;
    canvas.ball(col, hop(ms, SPINNER_GRAVITY_HOP));
    canvas.cells()
}

/// A star opening from a point to full bloom and closing again. It is lit all
/// the way through: what grows is the star.
fn sparkle(ms: u128) -> Vec<LitCell> {
    let round = SPINNER_SPARKLE_STARS.len() * 2;
    let step = (ms / SPINNER_SPARKLE_STEP.as_millis() % round as u128) as usize;
    vec![LitCell {
        glyph: SPINNER_SPARKLE_STARS[step.min(round - 1 - step)],
        light: Some(1.0),
    }]
}

/// A heart monitor's line: the pen draws one beat a sweep, brightest where it
/// is, and what it has drawn burns out behind it. It is cleared ahead of the
/// pen, so a beat never runs into the one before.
fn heartbeat(ms: u128) -> Vec<LitCell> {
    let mut canvas = Canvas::new(SPINNER_TRACK_CELLS);
    let cols = SPINNER_HEARTBEAT_TRACE.len();
    let pen = (phase(ms, SPINNER_HEARTBEAT_SWEEP) * cols as f32) as usize;
    let drawn = cols - SPINNER_HEARTBEAT_GAP;
    for back in 0..drawn {
        let col = (pen + cols - back) % cols;
        let (top, bottom) = SPINNER_HEARTBEAT_TRACE[col];
        for row in top..=bottom {
            canvas.dot(col, row, 1.0 - back as f32 / drawn as f32);
        }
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

/// Bars struck by beats of their own, each under a slower swell, so no two
/// keep together and the eye finds no loop.
fn bars(ms: u128) -> Vec<LitCell> {
    let apart = SPINNER_BARS_APART.as_millis();
    SPINNER_BARS_BEATS
        .iter()
        .zip(0..)
        .map(|(&(beat, swell), nth)| {
            // The swells start apart; the beats all start from silence.
            let loudness = breath(ms + nth * apart, swell);
            bar(strike(ms, beat) * at_least(SPINNER_BARS_QUIET, loudness))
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
struct Canvas(Vec<(u8, Option<f32>)>);

impl Canvas {
    fn new(cells: usize) -> Self {
        Self(vec![(0, None); cells])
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
        *lit = Some(lit.map_or(light, |lit| lit.max(light)));
    }

    /// Turn on the bottom dot at `col` with no light on it, as part of a floor
    /// or of still water. It shares the light of whatever is in its cell.
    fn rest(&mut self, col: usize) {
        self.0[col / 2].0 |= DOT_BITS[col % 2][DOT_ROWS - 1];
    }

    /// Draw a lit [`BALL`] with its left edge at `col`, `height` of 0 (on the
    /// floor) to 1 off it. It stays whole all the way up.
    fn ball(&mut self, col: usize, height: f32) {
        let top = DOT_ROWS - BALL - spare_rows(height);
        for dx in 0..BALL {
            for dy in 0..BALL {
                self.dot(col + dx, top + dy, 1.0);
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
        light: Some(never_out(height)),
    }
}

/// `light` of 0 to 1, raised so 0 still shows as [`SPINNER_LOW_LIGHT`]: the
/// low parts of a shape dim, they don't go out.
fn never_out(light: f32) -> f32 {
    at_least(SPINNER_LOW_LIGHT, light)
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

/// 0 to 1 and back over each `period` as a level meter's bar goes: up at once,
/// in [`SPINNER_BARS_JUMP`] of it, and down over the rest.
fn strike(ms: u128, period: Duration) -> f32 {
    let at = phase(ms, period);
    if at < SPINNER_BARS_JUMP {
        at / SPINNER_BARS_JUMP
    } else {
        (1.0 - at) / (1.0 - SPINNER_BARS_JUMP)
    }
}

/// 0 to 1 and back over each `period` as a thrown ball goes: fast off the
/// floor, slow at the top.
fn hop(ms: u128, period: Duration) -> f32 {
    let period = period.as_millis();
    let at = ms % period;
    (4 * at * (period - at)) as f32 / (period * period) as f32
}
