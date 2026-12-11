//! The banner mascot's idle animation: what each mascot does while it has
//! nothing to do, and when — how it watches the first message being typed,
//! naps when it is left alone, and starts awake when the user is back. See
//! `docs/screen/mascot-animation.md`.
//!
//! A mascot is three rows of block glyphs ([`Mascot::art`]). Its animation is
//! a set of **frames** — the same three rows with one part moved (the eyes
//! shut, a crest flared, a leaf unfurled, an ear folded, a foot lifted, a
//! spark opened, an arm raised from the body's side), the whole mascot moved
//! half a cell (a dip, a lean) or sunk below the floor of its block, or the
//! gem turned edge-on — played as short **clips** on a **timeline** that is
//! mostly stillness, with light laid over some of them. Every mascot has a
//! **repertoire** of forty clips or so: the looks its eyes give (a blink, a
//! glance, a wink, a stare, a daydream), the things its whole body does (a
//! bounce, a wiggle, a little dance, a peek to one side), **phrases** that
//! close on a blink or a wink (a wave, a cheer, a sneeze), the moves that
//! are its own (the thing its catalog description says it does, and
//! several more), and light (the greeting's sweep, a glint from either
//! side, a glow). The gem, which has no eyes, twinkles at its four corners,
//! turns its facet, spins and flashes instead, with twenty-eight. And each
//! has four to six **big moves**, on the scale of its entrance — the crest
//! marches off and back, the gem shoots off as a star — drawn to the
//! entrance's rule rather than the frame rule, and played once a round.
//!
//! The timeline is a **pure function of a seed and a clock** — no state, no
//! thread, nothing to advance: [`Mascot::pose`] says what the mascot looks
//! like at an instant and [`Mascot::pose_holds`] how long that lasts, which
//! is all the loop needs to draw a frame and sleep until the next one. It
//! opens on a scripted **greeting** (a light sweeps the mascot, it shows its
//! move, it blinks) and then runs in **beats** of [`BEAT_MS`], at most one
//! clip to a beat, started at a drawn offset. What a beat plays is **dealt,
//! not rolled**: the repertoire is a deck, shuffled afresh for every
//! **round** of some sixty beats (the gem's forty-two) and dealt a card a
//! beat, so a round of about three minutes shows everything the mascot
//! knows exactly as often as the deck holds it, never the same move twice
//! running, and never two rests in a row. Two sessions
//! never move in step, and the pose three hours in costs the same to compute
//! as the pose three seconds in.
//!
//! Over that timeline the banner's mascot keeps the user **company**
//! ([`Company`]). While they type the first message it **watches**: its
//! eyes toward the caret, read from where it stands ([`Gaze`]), blinking
//! now and then, until [`MASCOT_WATCH_LINGER`] after the last keystroke.
//! Left alone for three quarters of a minute it **naps** ([`Nap`]): its
//! eyes close, its head goes down once, and it sleeps there, all of it on
//! screen and **still** — a `z` and then a `Z` in the corner of its block
//! is all of it that moves — twice for the better part of a minute each,
//! and the third time, five minutes into being left, until someone is
//! back. And any key that finds it napping gives it a **start** — a `!`,
//! and it is wide awake, from where it lies or from where it still stood,
//! never down first — before it turns to what is being typed. All of it
//! is derived from what each frame finds
//! ([`App::set_mascot_clock`]: the draft, the caret, a count of keys
//! taken), and all of it is still a pure function of the clock.
//!
//! Only the *motion* lives here, beside the art it moves. What a pose looks
//! like on screen — the gradient, the light — is `ui::header`'s, and where it
//! may be drawn at all is the boundary's: the banner is repainted only while
//! the conversation under it is empty ([`App::banner_is_live`]), and what
//! reaches scrollback is always the rest pose.

use super::*;

mod packed;

use packed::{Reel, Table};

/// How often a light sweep repaints while it crosses the mascot — 25 frames
/// a second, a step of under a column for the band, and a whole number of
/// frames to a sweep so its last one is not a sliver.
pub const MASCOT_SHINE_FRAME: Duration = Duration::from_millis(40);

/// How long the scripted greeting runs, in milliseconds, before the beats
/// dealt from the deck begin.
pub const MASCOT_GREETING_MS: u64 = 3_600;

/// One beat of the timeline, in milliseconds: at most one clip starts in
/// each. Three seconds gives a move every three and a half on average — the
/// pace of something calm and awake.
const BEAT_MS: u64 = 3_000;

/// The stillness every beat keeps at its end, so a clip that ends a beat and
/// the one that opens the next never run together.
const BEAT_BREATH_MS: u64 = 200;

/// How many beats ahead [`Mascot::pose_holds`] looks for the next clip
/// before it settles for waking at a beat boundary to look again.
const BEAT_LOOKAHEAD: u64 = 8;

/// When each of the greeting's three clips starts, in milliseconds after the
/// banner appears: a moment to be seen standing still, then the sweep, the
/// mascot's own move, and a blink.
const GREETING_STARTS: [u64; 3] = [400, 1_500, 2_600];

/// Where each of the greeting's three slots begins — the first holds the
/// stillness before the sweep as well.
const GREETING_SLOTS: [u64; 3] = [0, 1_500, 2_600];

// --- The clips' timing. A blink is quick and asymmetric, the way a real one
// is: the lid drops faster than it lifts. ---

/// An eyelid on its way down.
const LID_DOWN_MS: u64 = 35;
/// Eyes shut, between the two lids.
const SHUT_MS: u64 = 90;
/// An eyelid on its way back up.
const LID_UP_MS: u64 = 50;
/// Eyes shut where the glyphs offer no lid: the whole blink in one frame.
const BLINK_MS: u64 = 120;
/// Eyes open between the two halves of a double blink.
const BLINK_APART_MS: u64 = 150;
/// A glance to one side.
const GLANCE_MS: u64 = 640;
/// Each side of a look around, and the beat at the middle between them.
const LOOK_MS: u64 = 460;
const LOOK_APART_MS: u64 = 150;
/// Each dart of a pair of shifty eyes.
const DART_MS: u64 = 170;
/// One eye shut — longer than a blink, so it reads as meant: in one frame
/// where the eye has no lid, held between two lid frames where it has.
const WINK_MS: u64 = 320;
const WINK_HELD_MS: u64 = 240;
/// Eyes held wide, half shut, one of each, and crossed.
const WIDE_MS: u64 = 420;
const SQUINT_MS: u64 = 760;
const HUH_MS: u64 = 680;
const CROSS_MS: u64 = 560;
/// The stillness inside a **phrase**, between a move and the blink or wink
/// that closes it — a beat, shorter than the breath that parts two clips.
const PHRASE_REST_MS: u64 = 150;
/// A daydream: the eyes gone to one side, before their blink and after it.
const DAYDREAM_MS: u64 = 520;
const DAYDREAM_AFTER_MS: u64 = 420;
/// One step of pattering feet, from one pair to the other.
const PATTER_MS: u64 = 70;
/// One sweep of light across the mascot — twenty-two
/// [`MASCOT_SHINE_FRAME`]s, the better part of a second: slow enough for the
/// eye to follow it across, where three quarters of one was over before it
/// was found.
const SWEEP_MS: u64 = 900;
/// One glint across it — fourteen frames: a narrow catch of the light,
/// gone in about half a second.
const GLINT_MS: u64 = 560;
/// Each level of a glow, swelling and fading.
const GLOW_STEP_MS: u64 = 70;
/// The three stills of a spark opening (and, played back, closing).
const SPARK_MS: u64 = 70;
const SPARK_OPEN_MS: u64 = 120;

// --- The whole mascot, moved half a cell and back. ---

/// A dip, and the stand between two of them: a bounce lands and is off
/// again.
const DIP_MS: u64 = 110;
const BOUNCE_APART_MS: u64 = 90;
/// Each side of a wiggle — straight from one lean into the other.
const STEP_MS: u64 = 80;
/// Each swing of a dance, and the stand between two.
const SWING_MS: u64 = 150;
const SWING_APART_MS: u64 = 70;
/// A peek to one side: the glance that leads it and closes it, and the lean
/// between them.
const PEEK_LEAD_MS: u64 = 140;
const PEEK_MS: u64 = 480;
/// A foot off the ground, and both feet down between two taps.
const TAP_MS: u64 = 110;
const TAP_APART_MS: u64 = 80;
/// Nodding off: an eyelid heavy, the eyes open again between two droops —
/// for less than the breath that would part two moves, like every pause
/// inside one — and the eyes closing, for good.
const DROWSE_MS: u64 = 420;
const DROWSE_APART_MS: u64 = 150;
const EYES_CLOSE_MS: u64 = 620;
/// The stone settling to sleep: a last light fading out of it, by thirds.
const SETTLE_MS: u64 = 330;
/// Asleep, and still: a quiet moment, then the snore — a `z` in the corner
/// of its block, and the `Z` it grows to. Nothing else of a sleeper moves,
/// so a breath is three frames of one cell each.
const SLEEP_QUIET_MS: u64 = 1_300;
const SNORE_MS: u64 = 900;
const SNORE_LOUD_MS: u64 = 1_200;
/// Waking by itself: an eye half open; open, on its feet; and a stretch.
const STIR_MS: u64 = 380;
const RISE_MS: u64 = 150;
const STRETCH_MS: u64 = 420;
/// Woken by a key: its eyes open where it lies; it is up with a start; and
/// the start wears off — three fifths of a second in all. One caught still
/// on its feet starts where it stands, for as long.
const JOLT_OPEN_MS: u64 = 130;
const JOLT_MS: u64 = 330;
const JOLT_AFTER_MS: u64 = 140;
/// Hiding: a row down, out of sight, back up to the eyes, a look each way
/// over the edge, and up.
const SINK_MS: u64 = 90;
const HIDDEN_MS: u64 = 380;
const SURFACE_MS: u64 = 160;
const PEEK_OVER_MS: u64 = 220;
/// A flip: the crouch (or the lean) either side of it, and the instant
/// upside down.
const CROUCH_MS: u64 = 80;
const UPSIDE_DOWN_MS: u64 = 150;
/// Each side of a pump — a limb up on one side, then the other.
const PUMP_MS: u64 = 120;
/// A sneeze: the crossed eyes it builds behind, the catch of its breath
/// between, the crossed eyes again — and the pause after it is out.
const SNEEZE_BUILD_MS: u64 = 260;
const SNEEZE_CATCH_MS: u64 = 100;
const SNEEZE_HOLD_MS: u64 = 180;
const SNEEZE_AFTER_MS: u64 = 160;
/// Each lean of a shake — the wiggle's, quicker.
const SHAKE_MS: u64 = 55;
/// The pose a trick lands in: a peekaboo's start, a somersault's ta-da.
const LANDED_MS: u64 = 380;
/// A peekaboo's boo, up from hiding.
const BOO_MS: u64 = 360;
/// A glitter: [`MASCOT_GLITTER_STEPS`] scatters of 80 ms each.
const GLITTER_MS: u64 = 80 * MASCOT_GLITTER_STEPS as u64;

/// The **lids** of a sleeper's closed eyes: the thin line each eye is drawn
/// as while it sleeps, where a face with its eyes filled in solid had none
/// (`docs/screen/mascot-animation.md` *Eyes*). A lid runs along the bottom of its
/// socket — along the bottom of its cell (`▁`) where the socket is the
/// cell's lower half, through its middle (`━`) where it is the upper — and
/// it is **cut out of the ink**: the banner draws a lid's cell in reverse,
/// the body's colour filling it and the line left in the ground's, so a
/// closed eye is a gap in the body like an open one and never a mark on it.
pub const MASCOT_LIDS: [char; 2] = ['▁', '━'];

/// One still of a mascot — its rows, drawn verbatim like [`Mascot::art`].
///
/// This and the tables made of it below — [`Step`], [`Clip`], [`Card`],
/// [`Motions`] — are how a mascot's moves are **written**. Nothing reads
/// them while the app runs: each mascot's are folded at compile time into
/// the integer tables of [`packed`], which is what the timeline plays and
/// what the binary keeps.
type Art = &'static [&'static str];

/// One step of a [`Clip`]: a still, how long it stays up, and how brightly
/// the whole mascot glows meanwhile (in percent; nearly always none).
#[derive(Debug, Clone, Copy)]
struct Step {
    art: Art,
    ms: u64,
    glow: u8,
}

/// A short run of [`Step`]s — a blink, a glance, a bounce, a mascot's own
/// move — optionally under a band of light that crosses the art once over
/// the clip's whole length: the greeting's broad sweep, or a glint.
#[derive(Debug, Clone, Copy)]
struct Clip {
    steps: &'static [Step],
    band: Option<ShineBand>,
}

/// A [`Clip`]: its steps in order, each `STILL for MILLISECONDS`.
macro_rules! clip {
    ($($art:ident for $ms:expr),+ $(,)?) => {
        Clip {
            steps: &[$(Step { art: $art, ms: $ms, glow: 0 }),+],
            band: None,
        }
    };
}

/// A [`Clip`] played under the broad sweep of light.
macro_rules! lit_clip {
    ($($art:ident for $ms:expr),+ $(,)?) => {
        Clip {
            steps: &[$(Step { art: $art, ms: $ms, glow: 0 }),+],
            band: Some(ShineBand::Sweep),
        }
    };
}

/// A [`Clip`] whose stills glow: its steps in order, each
/// `STILL at LEVEL for MILLISECONDS`.
macro_rules! glow_clip {
    ($($art:ident at $level:literal for $ms:expr),+ $(,)?) => {
        Clip {
            steps: &[$(Step { art: $art, ms: $ms, glow: $level }),+],
            band: None,
        }
    };
}

/// A [`Clip`] of light alone: the mascot at rest, glowing through each
/// `LEVEL for MILLISECONDS` in turn (`0` for dark between two flashes).
macro_rules! glowing {
    ($($level:literal for $ms:expr),+ $(,)?) => {
        Clip {
            steps: &[$(Step { art: REST, ms: $ms, glow: $level }),+],
            band: None,
        }
    };
}

#[cfg(test)]
impl Clip {
    /// The clip's whole length, in milliseconds.
    fn len(&self) -> u64 {
        self.steps.iter().map(|step| step.ms).sum()
    }
}

// --- The moves the mascots share. Each is written once, here, over the
// stills of whichever mascot's module asks for it: a macro's body names
// `REST`, `SHUT`, `DIPPED` and the rest where it is used, so the crest's
// blink and the bloom's are one clip over two sets of frames. A module asks
// only for what its mascot can do — a sprout has no lid and cannot dip, a
// bloom fills its block from edge to edge and cannot lean. ---

/// A blink — the mascot's own, its stills given as `$art for $ms`: down
/// through a lid and up again where the eyes have one, shut in one frame
/// where they have none — and the moves a blink closes or carries: a
/// double blink, a cross-eyed moment that ends on one, and a **daydream**,
/// the eyes gone to one side and staying there, blinking while they are
/// away.
macro_rules! blinks {
    ($($art:ident for $ms:expr),+) => {
        const BLINK: Clip = clip![$($art for $ms),+];
        const BLINK_TWICE: Clip = clip![
            $($art for $ms),+, REST for BLINK_APART_MS, $($art for $ms),+
        ];
        const CROSS_BLINK: Clip = clip![
            CROSSED for CROSS_MS, REST for PHRASE_REST_MS, $($art for $ms),+
        ];
        const DAYDREAM_LEFT: Clip = clip![
            LOOK_LEFT for DAYDREAM_MS, $($art for $ms),+, LOOK_LEFT for DAYDREAM_AFTER_MS
        ];
        const DAYDREAM_RIGHT: Clip = clip![
            LOOK_RIGHT for DAYDREAM_MS, $($art for $ms),+, LOOK_RIGHT for DAYDREAM_AFTER_MS
        ];
    };
}

/// What any pair of eyes does besides blink: a glance to either side, a
/// look around and a shifty dart from side to side — beside the sweep of
/// light every eyed mascot's greeting opens on.
macro_rules! looks {
    () => {
const SWEEP: Clip = lit_clip![REST for SWEEP_MS];
const GLANCE_LEFT: Clip = clip![LOOK_LEFT for GLANCE_MS];
const GLANCE_RIGHT: Clip = clip![LOOK_RIGHT for GLANCE_MS];
        const LOOK_AROUND: Clip = clip![
            LOOK_LEFT for LOOK_MS, REST for LOOK_APART_MS, LOOK_RIGHT for LOOK_MS,
        ];
        const SHIFTY: Clip = clip![
            LOOK_LEFT for DART_MS, LOOK_RIGHT for DART_MS,
            LOOK_LEFT for DART_MS, LOOK_RIGHT for DART_MS,
        ];
    };
}

/// A wink of either eye where the eyes have a lid: the one eye closes the
/// way both blink — through its lid, held shut, and back.
macro_rules! lidded_winks {
    () => {
        const WINK_LEFT: Clip = clip![
            LEFT_LID for LID_DOWN_MS, LEFT_SHUT for WINK_HELD_MS, LEFT_LID for LID_UP_MS,
        ];
        const WINK_RIGHT: Clip = clip![
            RIGHT_LID for LID_DOWN_MS, RIGHT_SHUT for WINK_HELD_MS, RIGHT_LID for LID_UP_MS,
        ];
    };
}

/// A wink of either eye where the eyes have no lid: shut in one frame.
macro_rules! lidless_winks {
    () => {
const WINK_LEFT: Clip = clip![LEFT_SHUT for WINK_MS];
const WINK_RIGHT: Clip = clip![RIGHT_SHUT for WINK_MS];
    };
}

/// The looks only lidded eyes can give — the eighth-block ramp that draws a
/// lid draws an eye opened wide too: a startled stare that collects itself
/// with a blink, a contented squint, and one of each, the look of something
/// that is not so sure.
macro_rules! stares {
    () => {
        const STARTLE: Clip = clip![
            WIDE for WIDE_MS, REST for PHRASE_REST_MS,
            LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS,
        ];
const SQUINT: Clip = clip![LID for SQUINT_MS];
const HUH: Clip = clip![ONE_WIDE for HUH_MS];
    };
}

/// Feet pattering on the spot: from one pair to the other and back, three
/// times over.
macro_rules! patter {
    () => {
        const PATTER: Clip = clip![
            PATTER_ONE for PATTER_MS, PATTER_TWO for PATTER_MS,
            PATTER_ONE for PATTER_MS, PATTER_TWO for PATTER_MS,
            PATTER_ONE for PATTER_MS, PATTER_TWO for PATTER_MS,
        ];
    };
}

/// A bounce: the whole mascot dips half a cell and is up again, twice.
macro_rules! bob {
    () => {
        const BOB: Clip = clip![
            DIPPED for DIP_MS, REST for BOUNCE_APART_MS, DIPPED for DIP_MS,
        ];
    };
}

/// A happy bounce: three of them, eyes squeezed shut on every landing.
macro_rules! happy {
    () => {
        const HAPPY: Clip = clip![
            DIPPED_SHUT for DIP_MS, REST for BOUNCE_APART_MS,
            DIPPED_SHUT for DIP_MS, REST for BOUNCE_APART_MS,
            DIPPED_SHUT for DIP_MS,
        ];
    };
}

/// A wiggle: half a cell to the left, half a cell to the right, twice,
/// without a stop in the middle.
macro_rules! wiggle {
    () => {
        const WIGGLE: Clip = clip![
            LEANT_LEFT for STEP_MS, LEANT_RIGHT for STEP_MS,
            LEANT_LEFT for STEP_MS, LEANT_RIGHT for STEP_MS,
        ];
    };
}

/// A peek: the eyes go to one side and the whole mascot leans after them.
macro_rules! peeks {
    () => {
        const PEEK_LEFT: Clip = clip![
            LOOK_LEFT for PEEK_LEAD_MS, PEEKING_LEFT for PEEK_MS, LOOK_LEFT for PEEK_LEAD_MS,
        ];
        const PEEK_RIGHT: Clip = clip![
            LOOK_RIGHT for PEEK_LEAD_MS, PEEKING_RIGHT for PEEK_MS, LOOK_RIGHT for PEEK_LEAD_MS,
        ];
    };
}

/// A little dance: down to the left, down to the right, twice.
macro_rules! dance {
    () => {
        const DANCE: Clip = clip![
            DIPPED_LEFT for SWING_MS, REST for SWING_APART_MS,
            DIPPED_RIGHT for SWING_MS, REST for SWING_APART_MS,
            DIPPED_LEFT for SWING_MS, REST for SWING_APART_MS,
            DIPPED_RIGHT for SWING_MS,
        ];
    };
}

/// Feet tapping: the left, the right, twice.
macro_rules! foot_taps {
    () => {
        const TAP: Clip = clip![
            LEFT_FOOT_UP for TAP_MS, REST for TAP_APART_MS,
            RIGHT_FOOT_UP for TAP_MS, REST for TAP_APART_MS,
            LEFT_FOOT_UP for TAP_MS, REST for TAP_APART_MS,
            RIGHT_FOOT_UP for TAP_MS,
        ];
    };
}

/// Hiding, for the four whose eyes are on the art's middle row: the mascot
/// sinks a row below the floor of its block, then out of sight but for its
/// top, comes back up to its eyes, looks both ways over the edge, and pops
/// up. Every frame is the mascot as drawn, moved down whole rows.
macro_rules! hide {
    () => {
        const SUNK: Art = &["", REST[0], REST[1]];
        const HIDDEN: Art = &["", "", REST[0]];
        const PEEKING_OVER_LEFT: Art = &["", REST[0], LOOK_LEFT[1]];
        const PEEKING_OVER_RIGHT: Art = &["", REST[0], LOOK_RIGHT[1]];
        const HIDE: Clip = clip![
            SUNK for SINK_MS, HIDDEN for HIDDEN_MS, SUNK for SURFACE_MS,
            PEEKING_OVER_LEFT for PEEK_OVER_MS, PEEKING_OVER_RIGHT for PEEK_OVER_MS,
            SUNK for SINK_MS,
        ];
    };
}

/// A somersault: a crouch, an instant upside down — legs in the air — and
/// the landing.
macro_rules! somersault {
    () => {
        const SOMERSAULT: Clip = clip![
            DIPPED for CROUCH_MS, UPSIDE_DOWN for UPSIDE_DOWN_MS, DIPPED for CROUCH_MS,
        ];
    };
}

/// A cartwheel: a lean to one side, upside down, and down on the other.
macro_rules! cartwheel {
    () => {
        const CARTWHEEL: Clip = clip![
            LEANT_LEFT for CROUCH_MS, UPSIDE_DOWN for UPSIDE_DOWN_MS, LEANT_RIGHT for CROUCH_MS,
        ];
    };
}

/// A pump — a little victory dance: a limb goes up on one side, then the
/// other, and again. Whose limbs they are is the mascot's to say: the
/// crest's arms, the bloom's petals, the sprout's arms, the twin's ears
/// (one folds as the other stands) — and the skitterer, which has no limb
/// to raise, puffs out one side of itself and then the other.
macro_rules! pump {
    ($left:ident, $right:ident) => {
        const PUMP: Clip = clip![
            $left for PUMP_MS, $right for PUMP_MS, $left for PUMP_MS, $right for PUMP_MS,
        ];
    };
}

/// A **sneeze**: its eyes cross as it builds, cross again after a catch of
/// its breath — and out it comes, in the mascot's own stills given as
/// `$achoo for $ms`: dipped, its eyes squeezed shut and a `!` beside its
/// head (the lidded three wide-eyed for an instant first; the sprout's
/// shoot whips over) — then a blink, its own given the same way.
macro_rules! sneeze {
    ($($achoo:ident for $achoo_ms:expr),+; $($blink:ident for $blink_ms:expr),+) => {
        const SNEEZE: Clip = clip![
            CROSSED for SNEEZE_BUILD_MS, REST for SNEEZE_CATCH_MS, CROSSED for SNEEZE_HOLD_MS,
            $($achoo for $achoo_ms,)+ REST for SNEEZE_AFTER_MS, $($blink for $blink_ms),+
        ];
    };
}

/// **Shaking itself off** like a wet dog: the wiggle's leans, quicker and
/// twice as many, and a blink — the mascot's own, as `$art for $ms`.
macro_rules! shake_off {
    ($($blink:ident for $ms:expr),+) => {
        const SHAKE_OFF: Clip = clip![
            LEANT_LEFT for SHAKE_MS, LEANT_RIGHT for SHAKE_MS,
            LEANT_LEFT for SHAKE_MS, LEANT_RIGHT for SHAKE_MS,
            LEANT_LEFT for SHAKE_MS, LEANT_RIGHT for SHAKE_MS,
            LEANT_LEFT for SHAKE_MS, LEANT_RIGHT for SHAKE_MS,
            REST for PHRASE_REST_MS, $($blink for $ms),+
        ];
    };
}

/// **Peekaboo**, for the four that [`hide`]: the hide as far as its look
/// both ways over the edge — and then up with a start, wide-eyed with a `!`
/// beside its head (`STARTLED`, the start a key gives it asleep), and a
/// blink, its own given as `$art for $ms`.
macro_rules! peekaboo {
    ($($blink:ident for $ms:expr),+) => {
        const PEEKABOO: Clip = clip![
            SUNK for SINK_MS, HIDDEN for HIDDEN_MS, SUNK for SURFACE_MS,
            PEEKING_OVER_LEFT for PEEK_OVER_MS, PEEKING_OVER_RIGHT for PEEK_OVER_MS,
            STARTLED for BOO_MS, REST for PHRASE_REST_MS, $($blink for $ms),+
        ];
    };
}

/// A somersault that lands in a **ta-da**: the [`somersault`], and then a
/// pose of the mascot's own (`$pose`: the bloom's petals up, the twin's ears
/// splayed, the skitterer puffed up) held a moment, and a blink, its own
/// given as `$art for $ms`.
macro_rules! ta_da {
    ($pose:ident; $($blink:ident for $ms:expr),+) => {
        const TA_DA: Clip = clip![
            DIPPED for CROUCH_MS, UPSIDE_DOWN for UPSIDE_DOWN_MS, DIPPED for CROUCH_MS,
            $pose for LANDED_MS, REST for PHRASE_REST_MS, $($blink for $ms),+
        ];
    };
}

/// One **breath** of a mascot asleep, from its own stills: a quiet moment
/// (`$asleep` — settled where it sleeps, its eyes closed, each a lid
/// ([`MASCOT_LIDS`]) where the eye was), then a `z` in the top corner of
/// its block (`$snore`) that grows to a `Z` (`$snore_loud`). The three
/// stills differ in that one cell: a sleeper **holds still**, and its snore
/// is all of it that moves — one that rose and sank with each breath read
/// as jumping on the spot. A nap plays this over and over.
macro_rules! breath {
    ($asleep:ident, $snore:ident, $snore_loud:ident) => {
        const BREATH: Clip = clip![
            $asleep for SLEEP_QUIET_MS, $snore for SNORE_MS, $snore_loud for SNORE_LOUD_MS,
        ];
    };
}

/// A nap for eyes with a lid: they grow heavy, open, grow heavy again and
/// close (`ASLEEP`), all of it on its feet — and its head goes down
/// (`ASLEEP_LOW`), once, where it sleeps ([`breath`]). It wakes by itself
/// the way it went: an eye half open, open, a stretch (`$stretch`, the
/// mascot's own), and two blinks to clear the sleep away. Woken by a key it
/// **starts**: its eyes open where it lies, a `!` where the snore was
/// (`$flinch`), and it is on its feet wide-eyed (`$startled`, the `!` still
/// beside it) before the start wears off. **Caught** still on its feet —
/// its eyes only closing — it starts where it stands: wide-eyed at once,
/// never down first.
macro_rules! lidded_nap {
    ($stretch:ident, $flinch:ident, $startled:ident) => {
        breath!(ASLEEP_LOW, SNORE, SNORE_LOUD);
        const NOD_OFF: Clip = clip![
            LID for DROWSE_MS, REST for DROWSE_APART_MS, LID for DROWSE_MS,
            ASLEEP for EYES_CLOSE_MS,
        ];
        const WAKE_UP: Clip = clip![
            LID for STIR_MS, REST for RISE_MS, $stretch for STRETCH_MS,
            REST for PHRASE_REST_MS, LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS,
            REST for PHRASE_REST_MS, LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS,
        ];
        const JOLT: Clip = clip![
            $flinch for JOLT_OPEN_MS, $startled for JOLT_MS, WIDE for JOLT_AFTER_MS,
        ];
        const CAUGHT: Clip = clip![
            $startled for JOLT_OPEN_MS + JOLT_MS, WIDE for JOLT_AFTER_MS,
        ];
        const NAP: Nap = Nap {
            nod_off: &NOD_OFF,
            breath: &BREATH,
            wake_up: &WAKE_UP,
            jolt: &JOLT,
            caught: &CAUGHT,
        };
    };
}

/// The light every mascot catches besides the greeting's sweep: a glint, a
/// narrow catch of it that crosses in half a second from either side, and a
/// glitter, a scatter of its cells twinkling. Light that crosses it or
/// twinkles on it, never light it gives off: a glow is the gem's alone
/// (`gem::GLOW`), once a mascot has arrived.
macro_rules! lights {
    () => {
        const GLINT_LEFT: Clip = Clip {
            steps: &[Step {
                art: REST,
                ms: GLINT_MS,
                glow: 0,
            }],
            band: Some(ShineBand::GlintFromLeft),
        };
        const GLINT_RIGHT: Clip = Clip {
            steps: &[Step {
                art: REST,
                ms: GLINT_MS,
                glow: 0,
            }],
            band: Some(ShineBand::GlintFromRight),
        };
        const GLITTER: Clip = Clip {
            steps: &[Step {
                art: REST,
                ms: GLITTER_MS,
                glow: 0,
            }],
            band: Some(ShineBand::Glitter),
        };
    };
}

/// One kind of card in a mascot's deck: a move, and how many copies of it
/// a round deals.
#[derive(Debug, Clone, Copy)]
struct Card {
    /// How many beats of a round play this card.
    copies: u8,
    /// The clips its copies play, taking turns: two copies of a card with a
    /// left and a right play one of each, in an order the round draws.
    moves: &'static [&'static Clip],
}

/// A card dealt `copies` times a round.
const fn card(copies: u8, moves: &'static [&'static Clip]) -> Card {
    Card { copies, moves }
}

/// The most kinds of card a deck holds, its big moves' among them — the
/// size of the hand a deal works in.
const DECK_KINDS: usize = 40;

// What tells the three draws a round makes from one seed apart.
const DEAL: u64 = 0xA076_1D64_78BD_642F;
const CLOSER: u64 = 0xE703_7ED1_A0B4_28DB;
const TURN: u64 = 0x8EBC_6AF0_9C88_C6E3;

/// Everything one mascot does: its greeting, and the deck its beats are
/// dealt from.
struct Motions {
    /// The greeting's three clips, in order — the sweep, the mascot's own
    /// move, and a blink (the gem's: a glint and two twinkles).
    greeting: [&'static Clip; 3],
    /// How many beats of a round the mascot stands still.
    rests: u8,
    /// The moves a round deals. The **first** card is the mascot's everyday
    /// move — the blink its greeting closes on (the gem's twinkle), which
    /// the first round therefore never opens with.
    deck: &'static [Card],
    /// What it looks at the composer with while the user types: its eyes
    /// turned left and turned right — the gem's facet slid to either side.
    gaze: [Art; 2],
    /// The blink it gives while it watches, now and then — `None` for the
    /// gem, which has no eyes to blink.
    watch_blink: Option<&'static Clip>,
    /// How it sleeps, left alone.
    nap: Nap,
    /// Its **big moves** (`docs/screen/mascot-animation.md` *Big moves*):
    /// moves on the scale of its entrance — the crest back into its egg,
    /// the twin off on its ears, the gem off as a shooting star. Each is a
    /// card of one copy, numbered after the deck's and shuffled into the
    /// round with them, so it plays once a round; its stills are held to
    /// the entrance's rule, not the frame rule. Each starts
    /// from the mascot as it stands and ends with it home again: its rest
    /// art, or a frame of its own moves.
    big_moves: &'static [&'static Clip],
    /// How it **arrives** on a banner that opens a session, before it
    /// greets (`docs/screen/mascot-animation.md` *The entrance*) — each
    /// mascot its own way: the crest rolls in as an egg and bursts out of
    /// it, the bloom pops like popcorn, the sprout grows from a seed in a
    /// time-lapse, the twin comes up ears first, the skitterer glitches in,
    /// the gem falls like a star. Its stills are drawn in the mascot's own
    /// block, but they are not held to the frame rule the timeline's are
    /// (one part moved, or all of it half a cell): an egg is no part of the
    /// crest, and a burst's sparks ring a mascot that keeps its own in its
    /// eyes. Its last still is the mascot, arrived, and unlit.
    entrance: &'static Clip,
}

/// How a mascot **naps** (`docs/screen/mascot-animation.md` *The nap*): the three
/// clips a nap is made of, and the two a key ends it with.
struct Nap {
    /// Falling asleep: it grows drowsy and its eyes close. Its last step is
    /// not the sleeper's own still — the breath's first is — so the frame
    /// that opens the first breath is the one that puts it down.
    nod_off: &'static Clip,
    /// One breath asleep — settled, quiet, and then a snore — played over
    /// and over for as long as the nap lasts. Its steps differ in the
    /// snore's one cell: a sleeper holds still.
    breath: &'static Clip,
    /// Waking by itself: it stirs, its eyes open, it stretches and blinks.
    wake_up: &'static Clip,
    /// Woken by a key instead, **sound asleep**: the start it gives — its
    /// eyes open where it lies, a `!` beside it, and it is up, wide awake
    /// inside half a second.
    jolt: &'static Clip,
    /// The start of one **caught nodding off**. The four that droop on
    /// their feet start where they stand: taking them down to the
    /// sleeper's still for an eighth of a second and straight back up was
    /// a flicker of the whole block. The skitterer and the stone, down
    /// from the first step of their nod, start as they do asleep.
    caught: &'static Clip,
}

#[cfg(test)]
impl Nap {
    /// The nap's clips: the three it plays in order, and the two starts
    /// that cut it short.
    const fn clips(&self) -> [&'static Clip; 5] {
        [
            self.nod_off,
            self.breath,
            self.wake_up,
            self.jolt,
            self.caught,
        ]
    }
}

/// A deck as a round deals it: how many copies of each kind of card it
/// holds, how many kinds there are, and how many beats of a round the
/// mascot stands still.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Deck {
    copies: [u8; DECK_KINDS],
    kinds: usize,
    rests: u8,
}

impl Deck {
    /// How many beats a round lasts: one a card, and its rests.
    fn beats(&self) -> u64 {
        let moves: u64 = self.copies.iter().map(|&n| u64::from(n)).sum();
        moves + u64::from(self.rests)
    }

    /// The round `beat` falls in, and how far into it.
    fn round_at(&self, beat: u64) -> (u64, u64) {
        let each = self.beats().max(1);
        (beat / each, beat % each)
    }

    /// The kind `round` closes on: one of the moves it holds a single copy
    /// of, drawn by the round. Fixed before the deal, it is what lets a
    /// round promise the next one a move to differ from without either
    /// being dealt first.
    fn closer(&self, seed: u64, round: u64) -> usize {
        let singles = (0..self.kinds).filter(|&kind| self.copies[kind] == 1);
        let count = u64::try_from(singles.clone().count()).unwrap_or(1).max(1);
        let pick = usize::try_from(lot(seed ^ CLOSER, round) % count).unwrap_or(0);
        singles.clone().nth(pick).unwrap_or(0)
    }

    /// The card dealt `at` beats into `round` — its kind, and how many of
    /// that kind the round dealt before it — or `None` for a rest.
    ///
    /// A round is its deck shuffled, with two rules a shuffle alone would
    /// not keep: **no move twice running** (not across a rest, not across
    /// the round's two ends) and **no two rests in a row**. So the moves
    /// are dealt one at a time, each drawn from every card left but the kind
    /// just played — and a kind that has come to make up more than half of
    /// what is left goes at once, the one way its copies can still be kept
    /// apart; the round's last move was drawn before the deal
    /// ([`closer`](Self::closer)); and each rest is slipped in ahead of a
    /// move of its own, drawn from the moves still to come.
    fn dealt(&self, seed: u64, round: u64, at: u64) -> Option<(usize, u8)> {
        let kinds = self.kinds;
        let mut copies = self.copies;
        let closer = self.closer(seed, round);
        // The closer's one copy is the round's last card.
        copies[closer] = 0;
        let mut moves_left: u64 = copies.iter().map(|&n| u64::from(n)).sum();
        let mut rests_left = u64::from(self.rests);
        let mut played = [0u8; DECK_KINDS];
        // The move before this round's first: the last round's closer — or,
        // ahead of the first round, the everyday move the greeting ends on.
        let mut last = round
            .checked_sub(1)
            .map_or(0, |before| self.closer(seed, before));
        let mut draw = lot(seed ^ DEAL, round);
        let mut beat = 0;
        loop {
            // A rest ahead of this move? Each rest left takes one of the
            // moves still to come, the closer among them.
            draw = lot(draw, beat);
            if draw % (moves_left + 1) < rests_left {
                if beat == at {
                    return None;
                }
                rests_left -= 1;
                beat += 1;
            }
            if moves_left == 0 {
                return Some((closer, 0));
            }
            let crowded = (0..kinds).find(|&kind| u64::from(copies[kind]) * 2 > moves_left);
            let kind = crowded.unwrap_or_else(|| {
                draw = lot(draw, beat);
                let mut pick = draw % (moves_left - u64::from(copies[last])).max(1);
                (0..kinds)
                    .filter(|&kind| kind != last)
                    .find(|&kind| {
                        let here = u64::from(copies[kind]);
                        let found = pick < here;
                        pick = pick.saturating_sub(here);
                        found
                    })
                    .unwrap_or(last)
            });
            if beat == at {
                return Some((kind, played[kind]));
            }
            copies[kind] = copies[kind].saturating_sub(1);
            played[kind] += 1;
            moves_left -= 1;
            last = kind;
            beat += 1;
        }
    }
}

/// Which of a card's `count` moves the `nth` copy of card `kind` plays in
/// `round`: the card's moves take turns, from one the round draws. `None`
/// for a card with no move.
fn turn(seed: u64, round: u64, kind: usize, nth: u8, count: usize) -> Option<usize> {
    let count = u64::try_from(count).ok().filter(|&count| count > 0)?;
    let card = u64::try_from(kind).unwrap_or(0);
    let turn = lot(
        seed ^ TURN,
        round.wrapping_mul(DECK_KINDS as u64).wrapping_add(card),
    );
    usize::try_from((turn % count + u64::from(nth)) % count).ok()
}

/// The deck as written, dealt the way the timeline deals the packed one —
/// what the dealer's tests read.
#[cfg(test)]
impl Motions {
    /// Every card a round deals: the deck's, then one of one copy for each
    /// big move.
    fn cards(&'static self) -> Vec<Card> {
        self.deck
            .iter()
            .copied()
            .chain(
                self.big_moves
                    .iter()
                    .map(|big| card(1, std::slice::from_ref(big))),
            )
            .collect()
    }

    /// The deck as a round deals it.
    fn dealing(&'static self) -> Deck {
        let cards = self.cards();
        let mut copies = [0; DECK_KINDS];
        for (kind, card) in cards.iter().enumerate().take(DECK_KINDS) {
            copies[kind] = card.copies;
        }
        Deck {
            copies,
            kinds: cards.len().min(DECK_KINDS),
            rests: self.rests,
        }
    }

    /// How many copies of each kind a round deals.
    fn copies(&'static self) -> [u8; DECK_KINDS] {
        self.dealing().copies
    }

    /// How many beats a round lasts: one a card, and its rests.
    fn beats(&'static self) -> u64 {
        self.dealing().beats()
    }

    /// The kind `round` closes on ([`Deck::closer`]).
    fn closer(&'static self, seed: u64, round: u64) -> usize {
        self.dealing().closer(seed, round)
    }

    /// The card dealt `at` beats into `round` ([`Deck::dealt`]).
    fn dealt(&'static self, seed: u64, round: u64, at: u64) -> Option<(usize, u8)> {
        self.dealing().dealt(seed, round, at)
    }

    /// The clip the `nth` copy of card `kind` plays in `round` ([`turn`]).
    fn played(&'static self, seed: u64, round: u64, kind: usize, nth: u8) -> Option<&'static Clip> {
        let moves = self.cards().get(kind)?.moves;
        moves
            .get(turn(seed, round, kind, nth, moves.len())?)
            .copied()
    }

    /// The clips of its repertoire: its greeting, and its deck — what the
    /// frame rule holds it to.
    fn repertoire(&self) -> impl Iterator<Item = &'static Clip> {
        self.greeting
            .into_iter()
            .chain(self.deck.iter().flat_map(|card| card.moves.iter().copied()))
    }

    /// Every clip of the mascot's timeline: its repertoire, and its big
    /// moves.
    fn clips(&self) -> impl Iterator<Item = &'static Clip> {
        self.repertoire().chain(self.big_moves.iter().copied())
    }
}

/// One mascot's [`MOTIONS`](crest::MOTIONS) as the binary keeps them
/// ([`packed`]): folded here, at compile time, into a table cut to the size
/// they come to.
macro_rules! packed {
    () => {
        const BUILT: packed::Built = packed::build(&MOTIONS);
        pub(super) static TABLE: packed::Packed<
            { BUILT.text },
            { BUILT.rows },
            { BUILT.steps },
            { BUILT.clips },
        > = BUILT.fit();
    };
}

/// The crested hatchling: lidded eyes, and a frill it flares — the spikes
/// pull in for an instant, fan out to six, and settle — ripples from end to
/// end, and flattens when it ducks.
mod crest {
    use super::*;

    const REST: Art = Mascot::Crest.art();
    // The eyes.
    const LID: Art = &[" ▙▄▙▄▟▄▟", "▝▜▆███▆▛▘", "  ▘▘ ▝▝"];
    const SHUT: Art = &[" ▙▄▙▄▟▄▟", "▝▜█████▛▘", "  ▘▘ ▝▝"];
    const LOOK_LEFT: Art = &[" ▙▄▙▄▟▄▟", "▝▜▟███▟▛▘", "  ▘▘ ▝▝"];
    const LOOK_RIGHT: Art = &[" ▙▄▙▄▟▄▟", "▝▜▙███▙▛▘", "  ▘▘ ▝▝"];
    const LEFT_LID: Art = &[" ▙▄▙▄▟▄▟", "▝▜▆███▄▛▘", "  ▘▘ ▝▝"];
    const RIGHT_LID: Art = &[" ▙▄▙▄▟▄▟", "▝▜▄███▆▛▘", "  ▘▘ ▝▝"];
    const LEFT_SHUT: Art = &[" ▙▄▙▄▟▄▟", "▝▜████▄▛▘", "  ▘▘ ▝▝"];
    const RIGHT_SHUT: Art = &[" ▙▄▙▄▟▄▟", "▝▜▄████▛▘", "  ▘▘ ▝▝"];
    const WIDE: Art = &[" ▙▄▙▄▟▄▟", "▝▜▂███▂▛▘", "  ▘▘ ▝▝"];
    const ONE_WIDE: Art = &[" ▙▄▙▄▟▄▟", "▝▜▂███▆▛▘", "  ▘▘ ▝▝"];
    const CROSSED: Art = &[" ▙▄▙▄▟▄▟", "▝▜▙███▟▛▘", "  ▘▘ ▝▝"];
    // The frill: pulled in, flared, each spike dropped in turn, and flat.
    const RUFFLE: Art = &[" ▟▄▟▄▙▄▙", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const FLARE: Art = &[" ▙▙▙▄▟▟▟", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const DROP_1: Art = &[" ▄▄▙▄▟▄▟", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const DROP_2: Art = &[" ▙▄▄▄▟▄▟", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const DROP_3: Art = &[" ▙▄▙▄▄▄▟", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const DROP_4: Art = &[" ▙▄▙▄▟▄▄", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const FLAT: Art = &[" ▄▄▄▄▄▄▄", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    // The arms, from the body's sides: half up, and high — one, or both.
    const RIGHT_ARM_UP: Art = &[" ▙▄▙▄▟▄▟▖", "▝▜▄███▄▛", "  ▘▘ ▝▝"];
    const RIGHT_ARM_HIGH: Art = &[" ▙▄▙▄▟▄▟▘", "▝▜▄███▄▛", "  ▘▘ ▝▝"];
    const LEFT_ARM_UP: Art = &["▗▙▄▙▄▟▄▟", " ▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const LEFT_ARM_HIGH: Art = &["▝▙▄▙▄▟▄▟", " ▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const ARMS_UP: Art = &["▗▙▄▙▄▟▄▟▖", " ▜▄███▄▛", "  ▘▘ ▝▝"];
    const ARMS_HIGH: Art = &["▝▙▄▙▄▟▄▟▘", " ▜▄███▄▛", "  ▘▘ ▝▝"];
    // The feet: one lifted, or a pair of them in turn.
    const LEFT_FOOT_UP: Art = &[" ▙▄▙▄▟▄▟", "▝▜▄███▄▛▘", "   ▘ ▝▝"];
    const RIGHT_FOOT_UP: Art = &[" ▙▄▙▄▟▄▟", "▝▜▄███▄▛▘", "  ▘▘ ▝"];
    const PATTER_ONE: Art = &[" ▙▄▙▄▟▄▟", "▝▜▄███▄▛▘", "  ▘  ▝"];
    const PATTER_TWO: Art = &[" ▙▄▙▄▟▄▟", "▝▜▄███▄▛▘", "   ▘  ▝"];
    // The whole hatchling, half a cell off.
    const DIPPED: Art = &[" ▖ ▖ ▗ ▗", "▗█▀███▀█▖", " ▝▛▛▀▜▜▘"];
    const DIPPED_SHUT: Art = &[" ▖ ▖ ▗ ▗", "▗███████▖", " ▝▛▛▀▜▜▘"];
    const DIPPED_LEFT: Art = &["▗ ▗  ▖ ▖", "▟▛▜██▛▜▙", " ▜▜▀▀▛▛"];
    const DIPPED_RIGHT: Art = &[" ▗ ▗  ▖ ▖", " ▟▛▜██▛▜▙", "  ▜▜▀▀▛▛"];
    const LEANT_LEFT: Art = &["▐▄▟▄▄▙▄▌", "▀▙▟██▙▟▀", " ▝▝  ▘▘"];
    const LEANT_RIGHT: Art = &[" ▐▄▟▄▄▙▄▌", " ▀▙▟██▙▟▀", "  ▝▝  ▘▘"];
    const PEEKING_LEFT: Art = &["▐▄▟▄▄▙▄▌", "▀▙███▙█▀", " ▝▝  ▘▘"];
    const PEEKING_RIGHT: Art = &[" ▐▄▟▄▄▙▄▌", " ▀█▟███▟▀", "  ▝▝  ▘▘"];
    // …and upside down, legs in the air.
    const UPSIDE_DOWN: Art = &["  ▖▖ ▗▗", "▗▟▀███▀▙▖", " ▛▀▛▀▜▀▜"];

    blinks!(LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS);
    looks!();
    lidded_winks!();
    lights!();
    stares!();
    bob!();
    happy!();
    wiggle!();
    peeks!();
    dance!();
    hide!();
    somersault!();
    cartwheel!();
    pump!(LEFT_ARM_HIGH, RIGHT_ARM_HIGH);
    foot_taps!();
    patter!();
    // Asleep: its eyes closed — a lid along the bottom of each socket — on
    // its feet as they close, and with its head down from there; and
    // snoring, a `z` in the block's top corner, then a `Z`.
    const ASLEEP: Art = &[SHUT[0], "▝▜━███━▛▘", SHUT[2]];
    const ASLEEP_LOW: Art = &[DIPPED_SHUT[0], "▗█▁███▁█▖", DIPPED_SHUT[2]];
    const SNORE: Art = &[" ▖ ▖ ▗ ▗z", ASLEEP_LOW[1], ASLEEP_LOW[2]];
    const SNORE_LOUD: Art = &[" ▖ ▖ ▗ ▗Z", ASLEEP_LOW[1], ASLEEP_LOW[2]];
    // Woken with a start: its eyes open where it lies, and up wide-eyed —
    // a `!` beside its head.
    const FLINCH: Art = &[" ▖ ▖ ▗ ▗!", "▗█▀███▀█▖", " ▝▛▛▀▜▜▘"];
    const STARTLED: Art = &[" ▙▄▙▄▟▄▟!", "▝▜▂███▂▛▘", "  ▘▘ ▝▝"];
    lidded_nap!(FLARE, FLINCH, STARTLED);
    const FLARE_FRILL: Clip = clip![RUFFLE for 70, FLARE for 460, RUFFLE for 70];
    const RIPPLE: Clip = clip![
        DROP_1 for 70, DROP_2 for 70, DROP_3 for 70, DROP_4 for 70,
        DROP_3 for 70, DROP_2 for 70, DROP_1 for 70,
    ];
    const DUCK: Clip = clip![FLAT for 340, RUFFLE for 60, FLARE for 260, RUFFLE for 60];
    /// A hello: an arm waves from the shoulder, and the eye beside it winks.
    const WAVE_RIGHT: Clip = clip![
        RIGHT_ARM_UP for 70, RIGHT_ARM_HIGH for 120, RIGHT_ARM_UP for 80,
        RIGHT_ARM_HIGH for 120, RIGHT_ARM_UP for 70, REST for PHRASE_REST_MS,
        RIGHT_LID for LID_DOWN_MS, RIGHT_SHUT for WINK_HELD_MS, RIGHT_LID for LID_UP_MS,
    ];
    const WAVE_LEFT: Clip = clip![
        LEFT_ARM_UP for 70, LEFT_ARM_HIGH for 120, LEFT_ARM_UP for 80,
        LEFT_ARM_HIGH for 120, LEFT_ARM_UP for 70, REST for PHRASE_REST_MS,
        LEFT_LID for LID_DOWN_MS, LEFT_SHUT for WINK_HELD_MS, LEFT_LID for LID_UP_MS,
    ];
    /// A cheer: it springs with both arms high, twice, and blinks.
    const CHEER: Clip = clip![
        DIPPED for 90, ARMS_HIGH for 160, DIPPED for 90, ARMS_HIGH for 160,
        ARMS_UP for 70, REST for PHRASE_REST_MS,
        LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS,
    ];

    // Its sneeze, dipped with its eyes squeezed shut and a `!` beside it;
    // its frill raised a spike at a time; and a waddle, half a cell off on
    // one foot.
    const ACHOO: Art = &[FLINCH[0], DIPPED_SHUT[1], DIPPED_SHUT[2]];
    const ONE_SPIKE: Art = &[" ▙▄▄▄▄▄▄", REST[1], REST[2]];
    const TWO_SPIKES: Art = &[" ▙▄▙▄▄▄▄", REST[1], REST[2]];
    const WADDLE_LEFT: Art = &[LEANT_LEFT[0], LEANT_LEFT[1], " ▝▝  ▘"];
    const WADDLE_RIGHT: Art = &[LEANT_RIGHT[0], LEANT_RIGHT[1], "   ▝  ▘▘"];
    sneeze!(WIDE for 140, ACHOO for 170; LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS);
    shake_off!(LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS);
    peekaboo!(LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS);
    /// Its frill **raised** from flat, a spike at a time, and flared.
    const FAN_UP: Clip = clip![
        FLAT for 200, ONE_SPIKE for 90, TWO_SPIKES for 90, DROP_4 for 90, REST for 90,
        FLARE for 340, RUFFLE for 70,
    ];
    /// A ripple that runs on into a flare: each spike drops in turn, there
    /// and back, quicker than the ripple, and the frill flares.
    const RIPPLE_FLARE: Clip = clip![
        DROP_1 for 60, DROP_2 for 60, DROP_3 for 60, DROP_4 for 60, DROP_3 for 60, DROP_2 for 60,
        DROP_1 for 60, FLARE for 320, RUFFLE for 70,
    ];
    /// A waddle, like a penguin: half a cell to one side on one foot, half
    /// a cell to the other on the other, twice.
    const WADDLE: Clip = clip![
        WADDLE_LEFT for 150, REST for 60, WADDLE_RIGHT for 150, REST for 60, WADDLE_LEFT for 150,
        REST for 60, WADDLE_RIGHT for 150,
    ];
    /// A stretch: both arms high and held there, and a slow, sleepy blink.
    const STRETCH: Clip = clip![
        ARMS_UP for 120, ARMS_HIGH for 640, ARMS_UP for 120, REST for PHRASE_REST_MS, LID for 120,
        SHUT for 300, LID for 160,
    ];

    /// Its entrance: it **rolls in as an egg**. The egg rolls in from the
    /// edge of the screen a cell at a time, rocking as it rolls — upright,
    /// its top tipped one way, upright, tipped the other — and stops where
    /// the crest will stand. It rocks there once more, its top tipped half a
    /// cell to either side; it cracks across its middle; and the crest
    /// bursts out of it in a flash, its frill up and sparks at its block's
    /// corners. The sparks dim to specks and go, the light fades, and it
    /// ruffles its frill and puts it up again.
    const EGG: Art = &["   ▟█▙", "  ▐███▌", "  ▝███▘"];
    const EGG_TIPPED_LEFT: Art = &["  ▗██▖", EGG[1], EGG[2]];
    const EGG_TIPPED_RIGHT: Art = &["   ▗██▖", EGG[1], EGG[2]];
    const EGG_CRACKED: Art = &[EGG[0], "  ▝▞▞▞▖", EGG[2]];
    // The egg rolling in, each still named for the cells it has still to
    // roll.
    const ROLLING_6: Art = &["", "▌", "▘"];
    const ROLLING_5: Art = &["█▖", "█▌", "█▘"];
    const ROLLING_4: Art = &["█▙", "██▌", "██▘"];
    const ROLLING_3: Art = &["██▖", "███▌", "███▘"];
    const ROLLING_2: Art = &[" ▟█▙", "▐███▌", "▝███▘"];
    const ROLLING_1: Art = &["  ▗██▖", " ▐███▌", " ▝███▘"];
    // Out of the shell: the crest, its frill up, ringed by sparks that dim.
    const BURST: Art = &["✶▙▙▙▄▟▟▟✶", FLARE[1], "✢ ▘▘ ▝▝ ✢"];
    const BURST_FADING: Art = &["·▙▙▙▄▟▟▟·", FLARE[1], "· ▘▘ ▝▝ ·"];
    const ENTRANCE: Clip = glow_clip![
        ROLLING_6 at 0 for 80, ROLLING_5 at 0 for 80, ROLLING_4 at 0 for 80,
        ROLLING_3 at 0 for 80, ROLLING_2 at 0 for 80, ROLLING_1 at 0 for 80,
        EGG at 0 for 110,
        EGG_TIPPED_LEFT at 0 for 70, EGG at 0 for 70, EGG_TIPPED_RIGHT at 0 for 70,
        EGG at 0 for 160, EGG_CRACKED at 0 for 180,
        BURST at 100 for 120, BURST_FADING at 60 for 120, FLARE at 25 for 120,
        RUFFLE at 0 for 90, FLARE at 0 for 260,
    ];

    // Its big moves (`docs/screen/mascot-animation.md` *Big moves*): each
    // drawn to its entrance's rule, not the frame rule, and dealt once a round.

    // Its frill tucked in and its eyes shut; and the egg in a shower of
    // sparks at its corners that shrink to specks.
    const TUCKED: Art = &[FLAT[0], SHUT[1], SHUT[2]];
    const EGG_SPARKS: Art = &["✢  ▟█▙  ✢", EGG[1], "✶ ▝███▘ ✶"];
    const EGG_SPARKS_FADING: Art = &["·  ▟█▙  ·", EGG[1], "· ▝███▘ ·"];
    /// Back **into its egg**: it tucks its frill in and shuts its eyes, and
    /// pops back into its shell in a shower of sparks; the egg rocks,
    /// cracks, and the crest bursts out of it again, its frill flared — its
    /// entrance from the egg on, without the entrance's light: glow is the
    /// gem's.
    const BACK_INTO_ITS_EGG: Clip = clip![
        TUCKED for 180, EGG_SPARKS for 120, EGG_SPARKS_FADING for 110, EGG for 300,
        EGG_TIPPED_LEFT for 80, EGG for 80, EGG_TIPPED_RIGHT for 80, EGG for 140,
        EGG_CRACKED for 180, BURST for 120, BURST_FADING for 120, FLARE for 120, RUFFLE for 90,
        FLARE for 220,
    ];

    // Marching off, each named for the cells it has gone, and back, for
    // the cells it has still to go — and gone, between.
    const MARCH_OUT_1: Art = &["  ▙▄▙▄▟▄▟", " ▝▜▙███▙▛", "   ▘▘ ▝"];
    const MARCH_OUT_2: Art = &["   ▙▄▙▄▟▄", "  ▝▜▙███▙", "    ▘ ▝▝"];
    const MARCH_OUT_3: Art = &["    ▙▄▙▄▟", "   ▝▜▙███", "     ▘▘ ▝"];
    const MARCH_OUT_4: Art = &["     ▙▄▙▄", "    ▝▜▙██", "      ▘ ▝"];
    const MARCH_OUT_5: Art = &["      ▙▄▙", "     ▝▜▙█", "       ▘▘"];
    const MARCH_OUT_6: Art = &["       ▙▄", "      ▝▜▙", "        ▘"];
    const MARCH_OUT_7: Art = &["        ▙", "       ▝▜", ""];
    const MARCH_OUT_8: Art = &["", "        ▝", ""];
    const GONE: Art = &["", "", ""];
    const MARCH_IN_6: Art = &["       ▙▄", "      ▝▜▟", ""];
    const MARCH_IN_5: Art = &["      ▙▄▙", "     ▝▜▟█", "       ▘▘"];
    const MARCH_IN_4: Art = &["     ▙▄▙▄", "    ▝▜▟██", "       ▘"];
    const MARCH_IN_3: Art = &["    ▙▄▙▄▟", "   ▝▜▟███", "     ▘▘ ▝"];
    const MARCH_IN_2: Art = &["   ▙▄▙▄▟▄", "  ▝▜▟███▟", "     ▘ ▝▝"];
    const MARCH_IN_1: Art = &["  ▙▄▙▄▟▄▟", " ▝▜▟███▟▛", "   ▘▘ ▝"];
    /// A **march**: it turns to the title and marches off that way, a cell
    /// a step, its feet going; gone a moment, it marches back in looking the
    /// other way, faces the composer and flares its frill.
    const MARCH_OFF: Clip = clip![
        LOOK_RIGHT for 160, MARCH_OUT_1 for 85, MARCH_OUT_2 for 85, MARCH_OUT_3 for 85,
        MARCH_OUT_4 for 85, MARCH_OUT_5 for 85, MARCH_OUT_6 for 85, MARCH_OUT_7 for 85,
        MARCH_OUT_8 for 85, GONE for 260, MARCH_OUT_8 for 85, MARCH_OUT_7 for 85, MARCH_IN_6 for 85,
        MARCH_IN_5 for 85, MARCH_IN_4 for 85, MARCH_IN_3 for 85, MARCH_IN_2 for 85,
        MARCH_IN_1 for 85, LOOK_LEFT for 145, REST for 160, FLARE for 305,
    ];

    // The fin, a cell further off each time, and coming round again — each
    // named for the cells it has still to go — then up through the floor
    // in a splash.
    const FIN_1: Art = &["", "", "  ▙▄▙▄▟▄▟"];
    const FIN_2: Art = &["", "", "   ▙▄▙▄▟▄"];
    const FIN_3: Art = &["", "", "    ▙▄▙▄▟"];
    const FIN_4: Art = &["", "", "     ▙▄▙▄"];
    const FIN_5: Art = &["", "", "      ▙▄▙"];
    const FIN_6: Art = &["", "", "       ▙▄"];
    const FIN_7: Art = &["", "", "        ▙"];
    const FIN_IN_6: Art = &["", "", "▄▟"];
    const FIN_IN_4: Art = &["", "", "▄▟▄▟"];
    const FIN_IN_2: Art = &["", "", "▄▙▄▟▄▟"];
    const SURFACING: Art = &["", DIPPED[0], DIPPED[1]];
    const SPLASH: Art = &["·▖ ▖ ▗ ▗·", DIPPED[1], DIPPED[2]];
    /// A **shark fin**: it sinks until only its frill shows above the floor
    /// of its block, glides off like a fin, comes round again from the other
    /// side, and surfaces with a splash.
    const SHARK_FIN: Clip = clip![
        SUNK for 90, HIDDEN for 200, FIN_1 for 70, FIN_2 for 70, FIN_3 for 70, FIN_4 for 70,
        FIN_5 for 70, FIN_6 for 70, FIN_7 for 70, GONE for 200, FIN_IN_6 for 115, FIN_IN_4 for 115,
        FIN_IN_2 for 115, HIDDEN for 290, SURFACING for 65, SUNK for 65, SPLASH for 80,
        DIPPED for 100, REST for 80, FLARE for 290,
    ];

    // The crest turned three quarters, side on, and edge on.
    const TURNING: Art = &[" ▐▄▄▄▄▄▌", " ▝▙▟█▙▟▘", "  ▝   ▘"];
    const SIDE_ON: Art = &["   ▄▄▄", "  ▝▙█▟▘", ""];
    const EDGE_ON: Art = &["    ▄", "    ▄", ""];
    /// A **spin**, like a top: three turns, the second the quickest, the
    /// third slowing to a stop — and it flares its frill.
    const SPIN_LIKE_A_TOP: Clip = clip![
        TURNING for 70, SIDE_ON for 60, EDGE_ON for 55, SIDE_ON for 50, TURNING for 50, REST for 50,
        TURNING for 45, SIDE_ON for 45, EDGE_ON for 45, SIDE_ON for 45, TURNING for 45, REST for 50,
        TURNING for 55, SIDE_ON for 65, EDGE_ON for 80, SIDE_ON for 95, TURNING for 110,
        REST for 130, RUFFLE for 100, FLARE for 260,
    ];

    // Specks of dust at its feet, then sparks, under its crouch; lifting
    // off on a trail of sparks, each named for the half-rows it has risen;
    // and floating down with its arms high, for the half-rows it has still
    // to fall.
    const DUST: Art = &[DIPPED[0], DIPPED[1], "·▝▛▛▀▜▜▘·"];
    const IGNITION: Art = &[DIPPED[0], DIPPED[1], "✶▝▛▛▀▜▜▘✶"];
    const LIFTING_OFF_1: Art = &["▝█▀███▀█▘", " ▝▛▛▀▜▜▘", "   ✢✶✢"];
    const LIFTING_OFF_2: Art = &[" ▜▄███▄▛", "  ▘▘ ▝▝", "   ·✶·"];
    const LIFTING_OFF_3: Art = &[" ▝▛▛▀▜▜▘", "    ✶", "    ✢"];
    const LIFTING_OFF_4: Art = &["  ▘▘ ▝▝", "    ✢", "    ·"];
    const LIFTING_OFF_5: Art = &["", "    ·", "    ·"];
    const LIFTED_OFF: Art = &["    ·", "", ""];
    const LANDING_4: Art = &["  ▘▘ ▝▝", "", ""];
    const LANDING_3: Art = &[" ▝▛▛▀▜▜▘", "", ""];
    const LANDING_2: Art = &[" ▜▄███▄▛", "  ▘▘ ▝▝", ""];
    const LANDING_1: Art = &[" █▀███▀█", " ▝▛▛▀▜▜▘", ""];
    /// **Blasts off like a rocket**: it crouches, sparks flare under its
    /// feet, and it shoots up out of its block on a trail of them; gone a
    /// moment, it floats back down with its arms high, lands in a puff of
    /// dust, and flares its frill.
    const BLAST_OFF: Clip = clip![
        DIPPED for 150, DUST for 90, IGNITION for 90, LIFTING_OFF_1 for 70, LIFTING_OFF_2 for 65,
        LIFTING_OFF_3 for 60, LIFTING_OFF_4 for 60, LIFTING_OFF_5 for 60, LIFTED_OFF for 90,
        GONE for 320, LANDING_4 for 100, LANDING_3 for 100, LANDING_2 for 100, LANDING_1 for 100,
        ARMS_HIGH for 120, DUST for 120, RUFFLE for 90, FLARE for 260,
    ];

    // A skateboard rolling in under its feet, and the crest on it: riding,
    // pushing off, and rolling off with a speck of dust behind, each named
    // for the cells it has gone, and back, for the cells it has still to
    // go; braking, and hopping off as the board rolls on.
    const BOARD_COMING: Art = &[REST[0], REST[1], "▄▄▙▘ ▝▝"];
    const BOARD_UNDER: Art = &[REST[0], REST[1], "▗▄▙▙▄▟▝"];
    const ON_A_BOARD: Art = &[REST[0], REST[1], " ▗▙▙▄▟▟▖"];
    const PUSHING_OFF: Art = &[REST[0], REST[1], " ▗▙▙▄▟▄▖"];
    const SKATING_OUT_1: Art = &["  ▙▄▙▄▟▄▟", " ▝▜▄███▄▛", " ·▗▙▙▄▟▟▖"];
    const SKATING_OUT_2: Art = &["   ▙▄▙▄▟▄", "  ▝▜▄███▄", "  ·▗▙▙▄▟▟"];
    const SKATING_OUT_3: Art = &["    ▙▄▙▄▟", "   ▝▜▄███", "   ·▗▙▙▄▟"];
    const SKATING_OUT_4: Art = &["     ▙▄▙▄", "    ▝▜▄██", "    ·▗▙▙▄"];
    const SKATING_OUT_5: Art = &["      ▙▄▙", "     ▝▜▄█", "     ·▗▙▙"];
    const SKATING_OUT_6: Art = &["       ▙▄", "      ▝▜▄", "      ·▗▙"];
    const SKATING_OUT_7: Art = &["        ▙", "       ▝▜", "       ·▗"];
    const SKATING_OUT_8: Art = &["", "        ▝", "        ·"];
    const SKATING_IN_8: Art = &["", "▘", ""];
    const SKATING_IN_7: Art = &["▟", "▛▘", "▖"];
    const SKATING_IN_6: Art = &["▄▟", "▄▛▘", "▟▖"];
    const SKATING_IN_5: Art = &["▟▄▟", "█▄▛▘", "▟▟▖"];
    const SKATING_IN_4: Art = &["▄▟▄▟", "██▄▛▘", "▄▟▟▖"];
    const SKATING_IN_3: Art = &["▙▄▟▄▟", "███▄▛▘", "▙▄▟▟▖"];
    const SKATING_IN_2: Art = &["▄▙▄▟▄▟", "▄███▄▛▘", "▙▙▄▟▟▖"];
    const SKATING_IN_1: Art = &["▙▄▙▄▟▄▟", "▜▄███▄▛▘", "▗▙▙▄▟▟▖"];
    const BRAKING: Art = &[REST[0], REST[1], " ▗▙▙▄▟▟▖·"];
    const HOPPING_OFF: Art = &[DIPPED[1], DIPPED[2], " ▗▄▄▄▄▄▖"];
    const BOARD_ROLLING_ON: Art = &[DIPPED[1], DIPPED[2], "    ▗▄▄▄▄"];
    /// **Skates off on a board**: a skateboard rolls in under its feet; it
    /// pushes off and rolls out of its block, a cell at a time, rolls back
    /// in from the other side and brakes, hops off as the board rolls on,
    /// and flares its frill.
    const SKATE_OFF: Clip = clip![
        LOOK_LEFT for 140, BOARD_COMING for 70, BOARD_UNDER for 70, ON_A_BOARD for 120,
        PUSHING_OFF for 110, ON_A_BOARD for 90, SKATING_OUT_1 for 70, SKATING_OUT_2 for 70,
        SKATING_OUT_3 for 55, SKATING_OUT_4 for 55, SKATING_OUT_5 for 55, SKATING_OUT_6 for 55,
        SKATING_OUT_7 for 55, SKATING_OUT_8 for 55, GONE for 150, SKATING_IN_8 for 55,
        SKATING_IN_7 for 55, SKATING_IN_6 for 55, SKATING_IN_5 for 55, SKATING_IN_4 for 55,
        SKATING_IN_3 for 70, SKATING_IN_2 for 70, SKATING_IN_1 for 70, BRAKING for 130,
        HOPPING_OFF for 90, BOARD_ROLLING_ON for 70, DIPPED for 100, RUFFLE for 90, FLARE for 260,
    ];

    pub(super) const MOTIONS: Motions = Motions {
        greeting: [&SWEEP, &FLARE_FRILL, &BLINK],
        // Eleven, where most rest eight: six big moves make a round of it
        // move more, and the rests keep it still three quarters of the time.
        rests: 11,
        entrance: &ENTRANCE,
        big_moves: &[
            &BACK_INTO_ITS_EGG,
            &MARCH_OFF,
            &SHARK_FIN,
            &SPIN_LIKE_A_TOP,
            &BLAST_OFF,
            &SKATE_OFF,
        ],
        gaze: [LOOK_LEFT, LOOK_RIGHT],
        watch_blink: Some(&BLINK),
        nap: NAP,
        deck: &[
            card(4, &[&BLINK, &BLINK_TWICE, &BLINK, &BLINK]),
            card(2, &[&GLANCE_LEFT, &GLANCE_RIGHT]),
            card(2, &[&DAYDREAM_RIGHT, &DAYDREAM_LEFT]),
            card(2, &[&WINK_LEFT, &WINK_RIGHT]),
            card(4, &[&STARTLE, &SQUINT, &HUH, &CROSS_BLINK]),
            card(2, &[&PEEK_LEFT, &PEEK_RIGHT]),
            card(3, &[&BOB, &HAPPY, &BOB]),
            card(2, &[&FLARE_FRILL]),
            card(2, &[&WAVE_RIGHT, &WAVE_LEFT]),
            card(1, &[&CHEER]),
            card(1, &[&LOOK_AROUND]),
            card(1, &[&SHIFTY]),
            card(2, &[&WIGGLE, &SHAKE_OFF]),
            card(1, &[&DANCE]),
            card(2, &[&RIPPLE, &RIPPLE_FLARE]),
            card(1, &[&DUCK]),
            card(2, &[&HIDE, &PEEKABOO]),
            card(2, &[&SOMERSAULT, &CARTWHEEL]),
            card(1, &[&PUMP]),
            card(2, &[&TAP, &PATTER]),
            card(1, &[&SWEEP]),
            card(2, &[&GLINT_LEFT, &GLINT_RIGHT]),
            card(1, &[&GLITTER]),
            card(1, &[&SNEEZE]),
            card(1, &[&FAN_UP]),
            card(1, &[&WADDLE]),
            card(1, &[&STRETCH]),
        ],
    };

    packed!();
}

/// The round creature in bloom: lidded eyes, and petals at its sides that
/// it flutters — down and up, three times, like something about to lift
/// off — seesaws, and tucks in; and a head it puffs up to its full width.
/// It fills its block from edge to edge, so it bounces but never leans.
mod bloom {
    use super::*;

    const REST: Art = Mascot::Bloom.art();
    // The eyes.
    const LID: Art = &[" ▄█████▄", "▀█▆███▆█▀", " ▝▝   ▘▘"];
    const SHUT: Art = &[" ▄█████▄", "▀███████▀", " ▝▝   ▘▘"];
    const LOOK_LEFT: Art = &[" ▄█████▄", "▀█▟███▟█▀", " ▝▝   ▘▘"];
    const LOOK_RIGHT: Art = &[" ▄█████▄", "▀█▙███▙█▀", " ▝▝   ▘▘"];
    const LEFT_LID: Art = &[" ▄█████▄", "▀█▆███▄█▀", " ▝▝   ▘▘"];
    const RIGHT_LID: Art = &[" ▄█████▄", "▀█▄███▆█▀", " ▝▝   ▘▘"];
    const LEFT_SHUT: Art = &[" ▄█████▄", "▀█████▄█▀", " ▝▝   ▘▘"];
    const RIGHT_SHUT: Art = &[" ▄█████▄", "▀█▄█████▀", " ▝▝   ▘▘"];
    const WIDE: Art = &[" ▄█████▄", "▀█▂███▂█▀", " ▝▝   ▘▘"];
    const ONE_WIDE: Art = &[" ▄█████▄", "▀█▂███▆█▀", " ▝▝   ▘▘"];
    const CROSSED: Art = &[" ▄█████▄", "▀█▙███▟█▀", " ▝▝   ▘▘"];
    // The petals: both down, one down, tucked in — and both up at the head.
    const DOWN: Art = &[" ▄█████▄", "▄█▄███▄█▄", " ▝▝   ▘▘"];
    const LEFT_DOWN: Art = &[" ▄█████▄", "▄█▄███▄█▀", " ▝▝   ▘▘"];
    const RIGHT_DOWN: Art = &[" ▄█████▄", "▀█▄███▄█▄", " ▝▝   ▘▘"];
    const TUCKED: Art = &[" ▄█████▄", " █▄███▄█", " ▝▝   ▘▘"];
    const PETALS_UP: Art = &["▄▄█████▄▄", " █▄███▄█", " ▝▝   ▘▘"];
    const LEFT_PETAL_UP: Art = &["▄▄█████▄", " █▄███▄█▀", " ▝▝   ▘▘"];
    const RIGHT_PETAL_UP: Art = &[" ▄█████▄▄", "▀█▄███▄█", " ▝▝   ▘▘"];
    // The head: puffing up, swelling out to the block's edges, its crown
    // tilted to either side.
    const PUFFING: Art = &[" ▟█████▙", "▀█▄███▄█▀", " ▝▝   ▘▘"];
    const PUFFED: Art = &[" ███████", "▀█▄███▄█▀", " ▝▝   ▘▘"];
    const SWELLING: Art = &["▗▄█████▄▖", "▀█▄███▄█▀", " ▝▝   ▘▘"];
    const SWOLLEN: Art = &["▄███████▄", "▀█▄███▄█▀", " ▝▝   ▘▘"];
    const TILT_LEFT: Art = &[" ▟████▙▄", "▀█▄███▄█▀", " ▝▝   ▘▘"];
    const TILT_RIGHT: Art = &[" ▄▟████▙", "▀█▄███▄█▀", " ▝▝   ▘▘"];
    // The feet: one lifted, or a pair of them in turn.
    const LEFT_FOOT_UP: Art = &[" ▄█████▄", "▀█▄███▄█▀", "  ▝   ▘▘"];
    const RIGHT_FOOT_UP: Art = &[" ▄█████▄", "▀█▄███▄█▀", " ▝▝   ▘"];
    const PATTER_ONE: Art = &[" ▄█████▄", "▀█▄███▄█▀", " ▝    ▘"];
    const PATTER_TWO: Art = &[" ▄█████▄", "▀█▄███▄█▀", "  ▝    ▘"];
    // The whole creature, half a cell down.
    const DIPPED: Art = &["  ▄▄▄▄▄", "▄█▀███▀█▄", " ▜▜▀▀▀▛▛"];
    const DIPPED_SHUT: Art = &["  ▄▄▄▄▄", "▄███████▄", " ▜▜▀▀▀▛▛"];
    // …and upside down, feet in the air.
    const UPSIDE_DOWN: Art = &[" ▗▗   ▖▖", "▄█▀███▀█▄", " ▀█████▀"];

    blinks!(LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS);
    looks!();
    lidded_winks!();
    lights!();
    stares!();
    bob!();
    happy!();
    hide!();
    somersault!();
    pump!(LEFT_PETAL_UP, RIGHT_PETAL_UP);
    foot_taps!();
    patter!();
    // Asleep: its eyes closed — a lid along the bottom of each socket — on
    // its feet as they close, and with its head down from there; and
    // snoring, a `z` in the block's top corner, then a `Z`.
    const ASLEEP: Art = &[SHUT[0], "▀█━███━█▀", SHUT[2]];
    const ASLEEP_LOW: Art = &[DIPPED_SHUT[0], "▄█▁███▁█▄", DIPPED_SHUT[2]];
    const SNORE: Art = &["  ▄▄▄▄▄ z", ASLEEP_LOW[1], ASLEEP_LOW[2]];
    const SNORE_LOUD: Art = &["  ▄▄▄▄▄ Z", ASLEEP_LOW[1], ASLEEP_LOW[2]];
    // Woken with a start: its eyes open where it lies, and up wide-eyed —
    // a `!` beside its head.
    const FLINCH: Art = &["  ▄▄▄▄▄ !", "▄█▀███▀█▄", " ▜▜▀▀▀▛▛"];
    const STARTLED: Art = &[" ▄█████▄!", "▀█▂███▂█▀", " ▝▝   ▘▘"];
    lidded_nap!(SWOLLEN, FLINCH, STARTLED);
    const FLUTTER: Clip = clip![
        DOWN for 110, REST for 110, DOWN for 110, REST for 110, DOWN for 110,
    ];
    /// The petals beat — up to the head, down to the hem, twice.
    const FLAP: Clip = clip![
        PETALS_UP for 80, REST for 50, DOWN for 80, REST for 50,
        PETALS_UP for 80, REST for 50, DOWN for 80,
    ];
    const SEESAW: Clip = clip![
        LEFT_DOWN for 150, RIGHT_DOWN for 150, LEFT_DOWN for 150, RIGHT_DOWN for 150,
    ];
    const PUFF: Clip = clip![PUFFING for 80, PUFFED for 420, PUFFING for 80];
    const SWELL: Clip = clip![SWELLING for 80, SWOLLEN for 260, SWELLING for 80];
    /// The crown wobbles: to one side, the other, and the first again.
    const WOBBLE_LEFT: Clip = clip![
        TILT_LEFT for 150, REST for 60, TILT_RIGHT for 150, REST for 60, TILT_LEFT for 150,
    ];
    const WOBBLE_RIGHT: Clip = clip![
        TILT_RIGHT for 150, REST for 60, TILT_LEFT for 150, REST for 60, TILT_RIGHT for 150,
    ];
    const SHY: Clip = clip![TUCKED for 560];
    /// A cheer: it springs with its petals up, twice, and blinks.
    const CHEER: Clip = clip![
        DIPPED for 90, PETALS_UP for 160, DIPPED for 90, PETALS_UP for 160,
        REST for PHRASE_REST_MS, LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS,
    ];

    // Its sneeze, dipped with its eyes squeezed shut and a `!` beside it.
    const ACHOO: Art = &[FLINCH[0], DIPPED_SHUT[1], DIPPED_SHUT[2]];
    sneeze!(WIDE for 140, ACHOO for 170; LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS);
    peekaboo!(LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS);
    ta_da!(PETALS_UP; LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS);
    /// A deep breath: it puffs up its head, swells out to the edges of its
    /// block and holds it, lets it go, and blinks.
    const DEEP_BREATH: Clip = clip![
        PUFFING for 140, PUFFED for 200, SWOLLEN for 440, SWELLING for 110, REST for PHRASE_REST_MS,
        LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS,
    ];
    /// Trying to fly: it flaps its petals faster and faster, as if to lift
    /// off, lands with a bump, eyes shut, and blinks.
    const TRY_TO_FLY: Clip = clip![
        PETALS_UP for 80, DOWN for 80, PETALS_UP for 60, DOWN for 60, PETALS_UP for 45, DOWN for 45,
        PETALS_UP for 45, DOWN for 45, DIPPED_SHUT for 150, REST for PHRASE_REST_MS,
        LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS,
    ];
    /// A shiver through its crown: the wobble, quicker, three times over,
    /// and a blink.
    const SHIVER: Clip = clip![
        TILT_LEFT for 65, TILT_RIGHT for 65, TILT_LEFT for 65, TILT_RIGHT for 65, TILT_LEFT for 65,
        TILT_RIGHT for 65, REST for PHRASE_REST_MS, LID for LID_DOWN_MS, SHUT for SHUT_MS,
        LID for LID_UP_MS,
    ];

    /// Its entrance: it **pops like popcorn**. A kernel lies on the floor
    /// in the middle of its block — the lower half of one cell — and
    /// jiggles, half a cell to one side and the other, twice; it swells,
    /// and pops: the bloom, puffed out to its block's edges in a flash,
    /// sparks at its corners. It settles to its size as the sparks dim to
    /// specks and go and the light fades, and throws its petals up.
    const KERNEL: Art = &["", "", "    ▄"];
    const KERNEL_LEFT: Art = &["", "", "   ▗▖"];
    const KERNEL_RIGHT: Art = &["", "", "    ▗▖"];
    const KERNEL_SWOLLEN: Art = &["", "    ▄", "   ▝█▘"];
    const POPPED: Art = &["✶███████✶", PUFFED[1], "✢▝▝   ▘▘✢"];
    const POPPED_FADING: Art = &["·▄█████▄·", REST[1], "·▝▝   ▘▘·"];
    const ENTRANCE: Clip = glow_clip![
        KERNEL at 0 for 240, KERNEL_LEFT at 0 for 90, KERNEL_RIGHT at 0 for 90,
        KERNEL at 0 for 90, KERNEL_LEFT at 0 for 70, KERNEL_RIGHT at 0 for 70,
        KERNEL_SWOLLEN at 0 for 60,
        POPPED at 100 for 130, POPPED_FADING at 70 for 120,
        REST at 40 for 120, REST at 15 for 110, PETALS_UP at 0 for 300,
    ];

    // Its big moves (`docs/screen/mascot-animation.md` *Big moves*): each
    // drawn to its entrance's rule, not the frame rule, and dealt once a round.

    // Curling up into a bud, and the bud shrinking.
    const CURLED_UP: Art = &["   ▄█▄", "  ▐███▌", "   ▀▀▀"];
    const SHRINKING: Art = &["   ▗█▖", "   ███", "   ▝▀▘"];
    /// **Pops again**: it shuts its eyes, curls up into a bud and shrinks
    /// back to the kernel it arrived as; the kernel jiggles, swells, and
    /// pops in a ring of sparks — its entrance from the kernel on, without
    /// the entrance's light — and it throws its petals up.
    const POP_AGAIN: Clip = clip![
        SHUT for 140, CURLED_UP for 100, SHRINKING for 90, KERNEL_SWOLLEN for 80,
        KERNEL for 240, KERNEL_LEFT for 90, KERNEL_RIGHT for 90, KERNEL for 90,
        KERNEL_LEFT for 70, KERNEL_RIGHT for 70, KERNEL_SWOLLEN for 60, POPPED for 130,
        POPPED_FADING for 120, REST for PHRASE_REST_MS, PETALS_UP for 300,
    ];

    // The bloom turned three quarters, side on, and edge on.
    const TURNING: Art = &["  ▟███▙", " ▝▙▟█▙▟▘", "   ▘ ▝"];
    const SIDE_ON: Art = &["   ▟█▙", "  ▝▙█▟▘", "   ▝ ▘"];
    const EDGE_ON: Art = &["    █", "    ▄", "    ▀"];
    /// A **pinwheel**: it spins round three times, slower each time, and
    /// throws its petals up.
    const PINWHEEL: Clip = clip![
        TURNING for 60, SIDE_ON for 55, EDGE_ON for 50, SIDE_ON for 50, TURNING for 50, REST for 55,
        TURNING for 50, SIDE_ON for 50, EDGE_ON for 50, SIDE_ON for 55, TURNING for 60, REST for 70,
        TURNING for 80, SIDE_ON for 95, EDGE_ON for 110, SIDE_ON for 120, TURNING for 130,
        REST for 150, PETALS_UP for 300,
    ];

    // Floating up, each named for the half-rows it has risen, and drifting
    // down, for the half-rows it has still to fall; gone between.
    const FLOATING_1: Art = &["▀█▀███▀█▀", " ▜▜▀▀▀▛▛", ""];
    const FLOATING_2: Art = &[" █▄███▄█", " ▝▝   ▘▘", ""];
    const FLOATING_3: Art = &[" ▜▜▀▀▀▛▛", "", ""];
    const FLOATING_4: Art = &[" ▝▝   ▘▘", "", ""];
    const GONE: Art = &["", "", ""];
    const DRIFTING_4: Art = &[" ▘▘  ▝▝", "", ""];
    const DRIFTING_3: Art = &[" ▝▛▛▀▀▜▜▘", "", ""];
    const DRIFTING_2: Art = &["▜▙▟██▙▟▛▘", " ▘▘  ▝▝", ""];
    const DRIFTING_1: Art = &["▄█▀███▀█▄", " ▜▜▀▀▀▛▛", ""];
    /// **Floats away**: it lifts its petals and floats up out of its block
    /// half a row at a time, gone a moment; then it drifts back down like a
    /// petal, rocking from side to side, and lands.
    const FLOAT_AWAY: Clip = clip![
        PETALS_UP for 160, FLOATING_1 for 85, FLOATING_2 for 85, FLOATING_3 for 85,
        FLOATING_4 for 85, GONE for 365, DRIFTING_4 for 160, DRIFTING_3 for 160, DRIFTING_2 for 160,
        DRIFTING_1 for 160, REST for 70, DIPPED for 110, REST for 90, PETALS_UP for 270,
    ];

    // Puffed up round into a balloon; the balloon rising, each named for
    // the half-rows it has risen, a speck of its string trailing; and
    // popping.
    const BALLOON: Art = &["▄███████▄", "██▄███▄██", "▝▀█████▀▘"];
    const BALLOON_RISING_1: Art = &["██▀███▀██", "▜███████▛", "  ▀▀▀▀▀"];
    const BALLOON_RISING_2: Art = &["██▄███▄██", "▝▀█████▀▘", "    ·"];
    const BALLOON_RISING_3: Art = &["▜███████▛", "  ▀▀▀▀▀", ""];
    const BALLOON_RISING_4: Art = &["▝▀█████▀▘", "", ""];
    const BALLOON_RISING_5: Art = &["  ▀▀▀▀▀", "", ""];
    const BALLOON_POPPING: Art = &["  ✶ ✢ ✶", "", ""];
    const BALLOON_POPPED: Art = &[" ·     ·", "    ·", ""];
    /// **Puffs up like a balloon**: it takes a deep breath and puffs up
    /// rounder and rounder until it floats up out of its block; it pops,
    /// drops back in with a bump, wide-eyed, and throws its petals up.
    const PUFF_INTO_A_BALLOON: Clip = clip![
        PUFFING for 100, SWELLING for 100, SWOLLEN for 130, BALLOON for 220,
        BALLOON_RISING_1 for 85, BALLOON_RISING_2 for 85, BALLOON_RISING_3 for 85,
        BALLOON_RISING_4 for 85, BALLOON_RISING_5 for 85, GONE for 160, BALLOON_POPPING for 90,
        BALLOON_POPPED for 80, GONE for 55, FLOATING_4 for 55, FLOATING_3 for 55, FLOATING_2 for 55,
        FLOATING_1 for 55, DIPPED for 110, WIDE for 120, PETALS_UP for 280,
    ];

    // A sneeze too big for it: the atchoo, a spark beside it; the bloom
    // blown backwards out of its block, each named for the cells it has
    // gone; and pattering back in, its feet going, for the cells it has
    // still to go.
    const BIG_ACHOO: Art = &["  ▄▄▄▄▄ ✶", DIPPED_SHUT[1], DIPPED_SHUT[2]];
    const BLOWN_BACK_2: Art = &["▄▄▄▄▄   ✢", "██████▄ ·", "▜▀▀▀▛▛"];
    const BLOWN_BACK_5: Art = &["██▄    ·", "█▄█", " ▘▘"];
    const PATTERING_IN_7: Art = &["▄", "█▀", "▘"];
    const PATTERING_IN_6: Art = &["█▄", "▄█▀", "▘"];
    const PATTERING_IN_5: Art = &["██▄", "█▄█▀", "  ▘"];
    const PATTERING_IN_4: Art = &["███▄", "██▄█▀", "  ▘"];
    const PATTERING_IN_3: Art = &["████▄", "███▄█▀", "    ▘"];
    const PATTERING_IN_2: Art = &["█████▄", "▄███▄█▀", "    ▘"];
    const PATTERING_IN_1: Art = &["▄█████▄", "█▄███▄█▀", " ▝    ▘"];
    /// **Sneezes itself away**: a sneeze builds — ah, ah — and the atchoo
    /// blows it backwards right out of its block; gone a moment, it
    /// patters back in, blinks, and tucks its petals in, sheepish.
    const SNEEZE_AWAY: Clip = clip![
        CROSSED for 140, PUFFING for 110, CROSSED for 90, SWELLING for 120, BIG_ACHOO for 90,
        BLOWN_BACK_2 for 60, BLOWN_BACK_5 for 55, GONE for 275, PATTERING_IN_7 for 70,
        PATTERING_IN_6 for 70, PATTERING_IN_5 for 70, PATTERING_IN_4 for 70, PATTERING_IN_3 for 70,
        PATTERING_IN_2 for 70, PATTERING_IN_1 for 70, REST for 120, SHUT for 90, TUCKED for 300,
    ];

    pub(super) const MOTIONS: Motions = Motions {
        greeting: [&SWEEP, &FLUTTER, &BLINK],
        rests: 8,
        entrance: &ENTRANCE,
        big_moves: &[
            &POP_AGAIN,
            &PINWHEEL,
            &FLOAT_AWAY,
            &PUFF_INTO_A_BALLOON,
            &SNEEZE_AWAY,
        ],
        gaze: [LOOK_LEFT, LOOK_RIGHT],
        watch_blink: Some(&BLINK),
        nap: NAP,
        deck: &[
            card(4, &[&BLINK, &BLINK_TWICE, &BLINK, &BLINK]),
            card(2, &[&GLANCE_LEFT, &GLANCE_RIGHT]),
            card(2, &[&DAYDREAM_RIGHT, &DAYDREAM_LEFT]),
            card(2, &[&WINK_LEFT, &WINK_RIGHT]),
            card(4, &[&STARTLE, &SQUINT, &HUH, &CROSS_BLINK]),
            card(4, &[&BOB, &HAPPY, &BOB, &HAPPY]),
            card(3, &[&FLUTTER, &FLAP, &TRY_TO_FLY]),
            card(2, &[&SEESAW]),
            card(3, &[&PUFF, &SWELL, &DEEP_BREATH]),
            card(3, &[&WOBBLE_LEFT, &WOBBLE_RIGHT, &SHIVER]),
            card(1, &[&CHEER]),
            card(1, &[&LOOK_AROUND]),
            card(1, &[&SHIFTY]),
            card(1, &[&SHY]),
            card(2, &[&HIDE, &PEEKABOO]),
            card(2, &[&SOMERSAULT, &TA_DA]),
            card(1, &[&PUMP]),
            card(2, &[&TAP, &PATTER]),
            card(1, &[&SWEEP]),
            card(2, &[&GLINT_LEFT, &GLINT_RIGHT]),
            card(1, &[&GLITTER]),
            card(1, &[&SNEEZE]),
        ],
    };

    packed!();
}

/// The seedling: eyes in the lower half of their cells, where the font-safe
/// glyphs offer no lid, so it blinks in one frame — and a shoot that sways
/// in a draught, unfurls a leaf to either side or both, and sinks to a bud
/// to push up again; and arms it throws up, or waves. Its feet stand on
/// the block's last half-row, so it leans but never bounces — and falls
/// asleep without a nod.
mod sprout {
    use super::*;

    const REST: Art = Mascot::Sprout.art();
    // The eyes.
    const SHUT: Art = &["    █", "▗▟█████▙▖", " ▝▛▛▀▜▜▘"];
    const LOOK_LEFT: Art = &["    █", "▗▟▜███▜▙▖", " ▝▛▛▀▜▜▘"];
    const LOOK_RIGHT: Art = &["    █", "▗▟▛███▛▙▖", " ▝▛▛▀▜▜▘"];
    const LEFT_SHUT: Art = &["    █", "▗▟████▀▙▖", " ▝▛▛▀▜▜▘"];
    const RIGHT_SHUT: Art = &["    █", "▗▟▀████▙▖", " ▝▛▛▀▜▜▘"];
    const CROSSED: Art = &["    █", "▗▟▛███▜▙▖", " ▝▛▛▀▜▜▘"];
    // The shoot: its tip bent, a leaf out, both out — small, full, and
    // spread wide — and sunk to a bud.
    const TIP_RIGHT: Art = &["    ▟▘", "▗▟▀███▀▙▖", " ▝▛▛▀▜▜▘"];
    const TIP_LEFT: Art = &["   ▝▙", "▗▟▀███▀▙▖", " ▝▛▛▀▜▜▘"];
    const LEAF: Art = &["    █▀", "▗▟▀███▀▙▖", " ▝▛▛▀▜▜▘"];
    const LEAF_LEFT: Art = &["   ▀█", "▗▟▀███▀▙▖", " ▝▛▛▀▜▜▘"];
    const BUDDING: Art = &["   ▝█▘", "▗▟▀███▀▙▖", " ▝▛▛▀▜▜▘"];
    const LEAVES: Art = &["   ▀█▀", "▗▟▀███▀▙▖", " ▝▛▛▀▜▜▘"];
    const LEAVES_SPREAD: Art = &["  ▝▀█▀▘", "▗▟▀███▀▙▖", " ▝▛▛▀▜▜▘"];
    const BUD: Art = &["    ▄", "▗▟▀███▀▙▖", " ▝▛▛▀▜▜▘"];
    // The arms.
    const ARMS_UP: Art = &["    █", "▝▜▀███▀▛▘", " ▝▛▛▀▜▜▘"];
    const LEFT_ARM_UP: Art = &["    █", "▝▜▀███▀▙▖", " ▝▛▛▀▜▜▘"];
    const RIGHT_ARM_UP: Art = &["    █", "▗▟▀███▀▛▘", " ▝▛▛▀▜▜▘"];
    // The feet, a pair of them lifted in turn.
    const PATTER_ONE: Art = &["    █", "▗▟▀███▀▙▖", " ▝▛▀▀▜▀▘"];
    const PATTER_TWO: Art = &["    █", "▗▟▀███▀▙▖", " ▝▀▛▀▀▜▘"];
    // The whole seedling, half a cell off.
    const LEANT_LEFT: Art = &["   ▐▌", "▄▛▜██▛▜▄", " ▜▜▀▀▛▛"];
    const LEANT_RIGHT: Art = &["    ▐▌", " ▄▛▜██▛▜▄", "  ▜▜▀▀▛▛"];
    const PEEKING_LEFT: Art = &["   ▐▌", "▄▛███▛█▄", " ▜▜▀▀▛▛"];
    const PEEKING_RIGHT: Art = &["    ▐▌", " ▄█▜███▜▄", "  ▜▜▀▀▛▛"];
    // …and upside down, standing on its shoot.
    const UPSIDE_DOWN: Art = &[" ▗▙▙▄▟▟▖", "▝▜▄███▄▛▘", "    █"];

    blinks!(SHUT for BLINK_MS);
    looks!();
    lidless_winks!();
    lights!();
    wiggle!();
    peeks!();
    hide!();
    cartwheel!();
    pump!(LEFT_ARM_UP, RIGHT_ARM_UP);
    patter!();
    // Asleep: its eyes closed — a lid along the bottom of each socket. It
    // has no room to dip, so its shoot droops to a bud and stays there — a
    // `z` in the block's top corner, then a `Z`.
    const ASLEEP: Art = &[SHUT[0], "▗▟▁███▁▙▖", SHUT[2]];
    const DROOPED: Art = &["    ▄", ASLEEP[1], ASLEEP[2]];
    const SNORE: Art = &["    ▄   z", ASLEEP[1], ASLEEP[2]];
    const SNORE_LOUD: Art = &["    ▄   Z", ASLEEP[1], ASLEEP[2]];
    breath!(DROOPED, SNORE, SNORE_LOUD);
    /// Nodding off with no lid to lower: its eyes close, open, and close
    /// for good, its shoot still up — it droops as the first breath opens.
    const NOD_OFF: Clip = clip![
        ASLEEP for DROWSE_MS, REST for DROWSE_APART_MS, ASLEEP for EYES_CLOSE_MS,
    ];
    /// Woken with a start: its eyes open, a `!` beside its drooped shoot,
    /// and it is up with both arms thrown in the air.
    const FLINCH: Art = &["    ▄   !", REST[1], REST[2]];
    const STARTLED: Art = &["    █   !", "▝▜▀███▀▛▘", " ▝▛▛▀▜▜▘"];
    const JOLT: Clip = clip![
        FLINCH for JOLT_OPEN_MS, STARTLED for JOLT_MS, ARMS_UP for JOLT_AFTER_MS,
    ];
    /// Caught with its shoot still up, it starts as it stands.
    const CAUGHT: Clip = clip![
        STARTLED for JOLT_OPEN_MS + JOLT_MS, ARMS_UP for JOLT_AFTER_MS,
    ];
    /// Awake again: its eyes open, its shoot comes up, its leaves spread as
    /// wide as they go — and it blinks the sleep away, twice.
    const WAKE_UP: Clip = clip![
        BUD for STIR_MS, REST for RISE_MS, LEAVES_SPREAD for STRETCH_MS,
        REST for PHRASE_REST_MS, SHUT for BLINK_MS,
        REST for PHRASE_REST_MS, SHUT for BLINK_MS,
    ];
    const NAP: Nap = Nap {
        nod_off: &NOD_OFF,
        breath: &BREATH,
        wake_up: &WAKE_UP,
        jolt: &JOLT,
        caught: &CAUGHT,
    };
    const SWAY: Clip = clip![TIP_RIGHT for 170, REST for 110, TIP_LEFT for 170];
    const UNFURL: Clip = clip![TIP_RIGHT for 90, LEAF for 520, TIP_RIGHT for 90];
    const UNFURL_LEFT: Clip = clip![TIP_LEFT for 90, LEAF_LEFT for 520, TIP_LEFT for 90];
    const SPREAD: Clip = clip![
        TIP_RIGHT for 80, LEAF for 90, LEAVES for 520, LEAF for 90, TIP_RIGHT for 80,
    ];
    /// Two leaves open from the tip, spread as wide as they go, and fold
    /// away again.
    const BLOSSOM: Clip = clip![
        BUDDING for 90, LEAVES for 90, LEAVES_SPREAD for 520, LEAVES for 90, BUDDING for 90,
    ];
    const GROW: Clip = clip![
        BUD for 320, REST for 140, TIP_RIGHT for 90, LEAF for 420, TIP_RIGHT for 90,
    ];
    /// A cheer: both arms thrown up, three times, and a blink.
    const CHEER: Clip = clip![
        ARMS_UP for 150, REST for 90, ARMS_UP for 150, REST for 90, ARMS_UP for 150,
        REST for PHRASE_REST_MS, SHUT for BLINK_MS,
    ];
    const WAVE_RIGHT: Clip = clip![
        RIGHT_ARM_UP for 140, REST for 90, RIGHT_ARM_UP for 140, REST for 90,
        RIGHT_ARM_UP for 140,
    ];
    const WAVE_LEFT: Clip = clip![
        LEFT_ARM_UP for 140, REST for 90, LEFT_ARM_UP for 140, REST for 90,
        LEFT_ARM_UP for 140,
    ];
    /// A hello: an arm waves, and the eye beside it winks.
    const HELLO_RIGHT: Clip = clip![
        RIGHT_ARM_UP for 140, REST for 90, RIGHT_ARM_UP for 140, REST for 90,
        RIGHT_ARM_UP for 140, REST for PHRASE_REST_MS, RIGHT_SHUT for WINK_MS,
    ];
    const HELLO_LEFT: Clip = clip![
        LEFT_ARM_UP for 140, REST for 90, LEFT_ARM_UP for 140, REST for 90,
        LEFT_ARM_UP for 140, REST for PHRASE_REST_MS, LEFT_SHUT for WINK_MS,
    ];

    // Its sneeze, its shoot whipped over and a `!` beside it; a double
    // take's start, its eyes as they were; and basking, its leaves spread
    // and its eyes closed.
    const ACHOO: Art = &["   ▝▙   !", SHUT[1], SHUT[2]];
    const SURPRISED: Art = &[STARTLED[0], REST[1], REST[2]];
    const BASKING: Art = &[LEAVES_SPREAD[0], SHUT[1], SHUT[2]];
    sneeze!(ACHOO for 120, SHUT_TIPPED_RIGHT for 110; SHUT for BLINK_MS);
    shake_off!(SHUT for BLINK_MS);
    peekaboo!(SHUT for BLINK_MS);
    /// A double take: a look to one side, back, and a snap round to look
    /// again, startled — a `!` beside its head — and a blink.
    const DOUBLE_TAKE_RIGHT: Clip = clip![
        LOOK_RIGHT for 300, REST for PHRASE_REST_MS, LOOK_RIGHT for 140, SURPRISED for 380,
        REST for PHRASE_REST_MS, SHUT for BLINK_MS,
    ];
    const DOUBLE_TAKE_LEFT: Clip = clip![
        LOOK_LEFT for 300, REST for PHRASE_REST_MS, LOOK_LEFT for 140, SURPRISED for 380,
        REST for PHRASE_REST_MS, SHUT for BLINK_MS,
    ];
    /// Sunbathing: it spreads its leaves to the sun and basks a while, its
    /// eyes closed, before it opens them. It basks unlit: glow is the gem's.
    const SUNBATHE: Clip = clip![
        BUDDING for 90, LEAVES for 90, BASKING for 900, LEAVES_SPREAD for 200, LEAVES for 90,
    ];
    /// A breeze: its shoot sways further than its sway, the leaf fluttering
    /// out on either side.
    const BREEZE: Clip = clip![
        TIP_RIGHT for 130, LEAF for 120, TIP_RIGHT for 90, REST for 90, TIP_LEFT for 130,
        LEAF_LEFT for 120, TIP_LEFT for 90,
    ];

    /// Its entrance: it **grows from a seed in a time-lapse**. A seed lies
    /// on the floor in the middle of its block — a speck — and sprouts: a
    /// mound, a stem over its first feet, the lower half of its body, the
    /// whole of it with its shoot's tip, each as even on both sides as the
    /// sprout itself and its eyes shut, while days and nights flicker past
    /// — every stage seen dark, then lit. Grown, it turns its stem after
    /// the sun, one way and then the other, and opens its eyes in the last
    /// day's light; then two leaves open from the tip of its shoot and
    /// spread.
    const SEED: Art = &["", "", "    ·"];
    // Sprouting, in the order it grows.
    const SPROUTING_1: Art = &["", "", "   ▗▄▖"];
    const SPROUTING_2: Art = &["", "    ▄", "  ▝█▀█▘"];
    const SPROUTING_3: Art = &["", "  ▗▄█▄▖", " ▝▜▜▀▛▛▘"];
    const SPROUTING_4: Art = &["    ▄", " ▄▄▄█▄▄▄", "  ▜▛▀▜▛"];
    // Grown, its eyes still shut, its stem turned after the sun.
    const SHUT_TIPPED_LEFT: Art = &[TIP_LEFT[0], SHUT[1], SHUT[2]];
    const SHUT_TIPPED_RIGHT: Art = &[TIP_RIGHT[0], SHUT[1], SHUT[2]];
    const ENTRANCE: Clip = glow_clip![
        SEED at 0 for 110, SEED at 45 for 70,
        SPROUTING_1 at 0 for 100, SPROUTING_1 at 45 for 70,
        SPROUTING_2 at 0 for 100, SPROUTING_2 at 45 for 70,
        SPROUTING_3 at 0 for 100, SPROUTING_3 at 45 for 70,
        SPROUTING_4 at 0 for 100, SPROUTING_4 at 45 for 70,
        SHUT at 0 for 90, SHUT_TIPPED_LEFT at 45 for 70, SHUT_TIPPED_RIGHT at 0 for 90,
        REST at 45 for 70, REST at 0 for 120, BUDDING at 0 for 110, LEAVES_SPREAD at 0 for 300,
    ];

    // Its big moves (`docs/screen/mascot-animation.md` *Big moves*): each
    // drawn to its entrance's rule, not the frame rule, and dealt once a round.

    // Wilting: its shoot down to a stub.
    const WILTING: Art = &["    ▄", SHUT[1], SHUT[2]];
    /// **Grows again**: it shuts its eyes and wilts, back down into the
    /// ground to the seed it came from — and grows from it again, its
    /// entrance from the seed on without the days and nights its arrival
    /// flickers through, and spreads its leaves.
    const GROW_AGAIN: Clip = clip![
        SHUT for 120, WILTING for 90, SPROUTING_4 for 90, SPROUTING_3 for 90, SPROUTING_2 for 90,
        SPROUTING_1 for 100, SEED for 155, SPROUTING_1 for 145, SPROUTING_2 for 145,
        SPROUTING_3 for 145, SPROUTING_4 for 145, SHUT for 75, SHUT_TIPPED_LEFT for 60,
        SHUT_TIPPED_RIGHT for 75, REST for PHRASE_REST_MS, BUDDING for 95, LEAVES_SPREAD for 255,
    ];

    // A gust, and the sprout blown off, each named for the cells it has
    // gone; blown back in, for the cells it has still to come; gone
    // between.
    const GUST: Art = &["·   █", REST[1], "·▝▛▛▀▜▜▘"];
    const BLOWN_1: Art = &[" ·  ▐▌", " ▄▛▜██▛▜▄", "· ▜▜▀▀▛▛"];
    const BLOWN_2: Art = &["  ·  ▐▌", "  ▄▛▜██▛▜", " · ▜▜▀▀▛▛"];
    const BLOWN_3: Art = &["   ·  ▐▌", "   ▄▛▜██▛", "  · ▜▜▀▀▛"];
    const BLOWN_4: Art = &["    ·  ▐▌", "    ▄▛▜██", "   · ▜▜▀▀"];
    const BLOWN_5: Art = &["     ·  ▐", "     ▄▛▜█", "    · ▜▜▀"];
    const BLOWN_6: Art = &["      ·", "      ▄▛▜", "     · ▜▜"];
    const BLOWN_7: Art = &["       ·", "       ▄▛", "      · ▜"];
    const BLOWN_OFF: Art = &["        ·", "", ""];
    const GONE: Art = &["", "", ""];
    const BLOWN_IN_4: Art = &["   ·", "▛▜▄", "▛▛   ·"];
    const BLOWN_IN_3: Art = &["▐▌    ·", "██▛▜▄·", "▀▀▛▛   ·"];
    const BLOWN_IN_2: Art = &["  █    ·", "▀███▀▙▖ ·", "▛▛▀▜▜▘  ·"];
    const BLOWN_IN_1: Art = &["   █    ·", "▟▀███▀▙▖", "▝▛▛▀▜▜▘"];
    /// **Blown away**: a gust catches it and blows it off one side of its
    /// block, specks of the wind streaming past; the wind brings it back in
    /// from the other, and it rocks to a stop and spreads its leaves.
    const BLOWN_AWAY: Clip = clip![
        GUST for 80, BLOWN_1 for 80, BLOWN_2 for 80, BLOWN_3 for 70, BLOWN_4 for 70, BLOWN_5 for 70,
        BLOWN_6 for 70, BLOWN_7 for 70, BLOWN_OFF for 70, GONE for 150, BLOWN_IN_4 for 70,
        BLOWN_IN_3 for 70, BLOWN_IN_2 for 75, BLOWN_IN_1 for 85, LEANT_LEFT for 95, REST for 110,
        LEANT_RIGHT for 135, PATTER_ONE for 75, PATTER_TWO for 75, LEANT_LEFT for 95, REST for 100,
        LEAVES_SPREAD for 270,
    ];

    // Its leaves spun out flat as rotor blades; and the sprout off the
    // ground, each named for the half-rows it has risen — lifting off or
    // pulled up — or has still to fall.
    const ROTOR: Art = &["▀▀▀▀█▀▀▀▀", REST[1], REST[2]];
    const RISEN_1: Art = &[" ▗▄▄█▄▄▖", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const RISEN_2: Art = &["▗▟▀███▀▙▖", " ▝▛▛▀▜▜▘", ""];
    const RISEN_3: Art = &["▝▜▄███▄▛▘", "  ▘▘ ▝▝", ""];
    const RISEN_4: Art = &[" ▝▛▛▀▜▜▘", "", ""];
    const RISEN_5: Art = &["  ▘▘ ▝▝", "", ""];
    /// **Flies off like a helicopter**: it spins its leaves faster and
    /// faster, like a rotor, and lifts off out of the top of its block;
    /// gone a moment, it hovers back down, its rotor slowing, and lands
    /// with its leaves spread.
    const HELICOPTER: Clip = clip![
        LEAVES for 90, LEAVES_SPREAD for 90, ROTOR for 75, LEAVES_SPREAD for 70, REST for 65,
        LEAVES_SPREAD for 60, ROTOR for 55, LEAVES_SPREAD for 50, RISEN_1 for 55, RISEN_2 for 55,
        RISEN_3 for 55, RISEN_4 for 55, RISEN_5 for 55, GONE for 170, RISEN_5 for 95,
        RISEN_4 for 95, RISEN_3 for 95, RISEN_2 for 95, RISEN_1 for 95, ROTOR for 90,
        LEAVES_SPREAD for 110, REST for 130, LEAVES_SPREAD for 390,
    ];

    // Tugged at, specks of soil at its feet, then harder; pulled clear in
    // a spray of soil and flung up; a crumb of soil falling back; and
    // planted, half a cell into the ground.
    const TUGGED: Art = &[RISEN_1[0], RISEN_1[1], " ·▘▘ ▝▝·"];
    const TUGGED_HARDER: Art = &[RISEN_1[0], RISEN_1[1], "· ▘▘ ▝▝ ·"];
    const UPROOTED: Art = &[RISEN_2[0], RISEN_2[1], " ✢  ·  ✢"];
    const FLUNG_UP: Art = &[RISEN_3[0], RISEN_3[1], "·       ·"];
    const CRUMB_FALLING: Art = &["", "   ·", ""];
    const CRUMB_FALLEN: Art = &["", "", "   ·"];
    const PLANTED: Art = &["    ▄", " ▗▄▄█▄▄▖", "▝▜▄███▄▛▘"];
    /// **Pulled up like a radish**: something tugs at its shoot — it slips
    /// back once — and it pops out of the ground in a spray of soil and
    /// off the top of its block; a crumb of soil falls back, then the
    /// sprout drops back in, plants itself, and shakes out its leaves.
    const PULLED_UP: Clip = clip![
        TIP_RIGHT for 110, TUGGED for 100, REST for 110, TIP_RIGHT for 80, TUGGED_HARDER for 80,
        UPROOTED for 70, FLUNG_UP for 60, RISEN_4 for 55, RISEN_5 for 55, CRUMB_FALLING for 90,
        CRUMB_FALLEN for 90, GONE for 110, RISEN_5 for 50, RISEN_4 for 50, RISEN_3 for 50,
        RISEN_2 for 50, RISEN_1 for 50, PLANTED for 140, REST for 90, TIP_LEFT for 80,
        TIP_RIGHT for 80, LEAVES_SPREAD for 260,
    ];

    // Its roots twisted into a pogo stick, and squashed down on it; and
    // boinging off, up on the stick and down with a speck of dust, each
    // named for the cells it has gone, and back, for the cells it has
    // still to go.
    const ON_A_POGO: Art = &[REST[0], REST[1], "   ▝█▘"];
    const POGO_DOWN: Art = &["    ▄", " ▗▄▄█▄▄▖", "▝▀ ▜█▛ ▀▘"];
    const BOING_OUT_1: Art = &[" ▗▟▀███▀▙", "     █", ""];
    const BOING_OUT_2: Art = &["      █", "  ▗▟▀███▀", "·    ▝█▘"];
    const BOING_OUT_3: Art = &["   ▗▟▀███", "       █", ""];
    const BOING_OUT_4: Art = &["        █", "    ▗▟▀██", "  ·    ▝█"];
    const BOING_OUT_5: Art = &["     ▗▟▀█", "", ""];
    const BOING_OUT_6: Art = &["", "      ▗▟▀", "    ·"];
    const BOING_OUT_7: Art = &["       ▗▟", "", ""];
    const BOING_OUT_8: Art = &["", "        ▗", ""];
    const BOING_IN_7: Art = &["▙▖", "", ""];
    const BOING_IN_6: Art = &["", "▀▙▖", ""];
    const BOING_IN_5: Art = &["█▀▙▖", "", ""];
    const BOING_IN_4: Art = &["█", "██▀▙▖", "█▘"];
    const BOING_IN_3: Art = &["███▀▙▖", " █", ""];
    const BOING_IN_2: Art = &["  █", "▀███▀▙▖", " ▝█▘"];
    const BOING_IN_1: Art = &["▟▀███▀▙▖", "   █", ""];
    /// **Pogos off on its root**: it twists its roots into a pogo stick and
    /// boings off out of its block, a hop at a time; it boings back in from
    /// the other side and throws its arms up.
    const POGO_OFF: Clip = clip![
        SHUT for 110, ON_A_POGO for 120, POGO_DOWN for 80, BOING_OUT_1 for 70, BOING_OUT_2 for 60,
        BOING_OUT_3 for 70, BOING_OUT_4 for 60, BOING_OUT_5 for 70, BOING_OUT_6 for 60,
        BOING_OUT_7 for 70, BOING_OUT_8 for 60, GONE for 160, BOING_IN_7 for 70, BOING_IN_6 for 60,
        BOING_IN_5 for 70, BOING_IN_4 for 60, BOING_IN_3 for 70, BOING_IN_2 for 60,
        BOING_IN_1 for 70, ON_A_POGO for 60, POGO_DOWN for 80, REST for 100, ARMS_UP for 280,
    ];

    pub(super) const MOTIONS: Motions = Motions {
        greeting: [&SWEEP, &UNFURL, &BLINK],
        // Eleven, where most rest eight: five big moves make a round of it
        // move more, and the rests keep it still three quarters of the time.
        rests: 11,
        entrance: &ENTRANCE,
        big_moves: &[&GROW_AGAIN, &BLOWN_AWAY, &HELICOPTER, &PULLED_UP, &POGO_OFF],
        gaze: [LOOK_LEFT, LOOK_RIGHT],
        watch_blink: Some(&BLINK),
        nap: NAP,
        deck: &[
            card(4, &[&BLINK, &BLINK_TWICE, &BLINK, &BLINK]),
            card(2, &[&GLANCE_LEFT, &GLANCE_RIGHT]),
            card(2, &[&DAYDREAM_RIGHT, &DAYDREAM_LEFT]),
            card(2, &[&WINK_LEFT, &WINK_RIGHT]),
            card(2, &[&PEEK_LEFT, &PEEK_RIGHT]),
            card(3, &[&WIGGLE, &SHAKE_OFF, &WIGGLE]),
            card(2, &[&UNFURL, &UNFURL_LEFT]),
            card(3, &[&SWAY, &BREEZE, &SWAY]),
            card(2, &[&WAVE_RIGHT, &WAVE_LEFT]),
            card(2, &[&HELLO_LEFT, &HELLO_RIGHT]),
            card(1, &[&LOOK_AROUND]),
            card(1, &[&SHIFTY]),
            card(1, &[&CROSS_BLINK]),
            card(2, &[&SPREAD, &BLOSSOM]),
            card(1, &[&GROW]),
            card(1, &[&CHEER]),
            card(1, &[&PATTER]),
            card(2, &[&HIDE, &PEEKABOO]),
            card(1, &[&CARTWHEEL]),
            card(1, &[&PUMP]),
            card(1, &[&SWEEP]),
            card(2, &[&GLINT_LEFT, &GLINT_RIGHT]),
            card(1, &[&GLITTER]),
            card(1, &[&SNEEZE]),
            card(2, &[&DOUBLE_TAKE_RIGHT, &DOUBLE_TAKE_LEFT]),
            card(1, &[&SUNBATHE]),
        ],
    };

    packed!();
}

/// The two-eared one: lidded eyes, and ears that flick — fold flat and
/// spring back, twice, now the right, now the left — wiggle out and in,
/// sway together, and droop only to spring up again.
mod twin {
    use super::*;

    const REST: Art = Mascot::Twin.art();
    // The eyes.
    const LID: Art = &[" ██▄▄▄██", "▝▜▆███▆▛▘", "  ▘▘ ▝▝"];
    const SHUT: Art = &[" ██▄▄▄██", "▝▜█████▛▘", "  ▘▘ ▝▝"];
    const LOOK_LEFT: Art = &[" ██▄▄▄██", "▝▜▟███▟▛▘", "  ▘▘ ▝▝"];
    const LOOK_RIGHT: Art = &[" ██▄▄▄██", "▝▜▙███▙▛▘", "  ▘▘ ▝▝"];
    const LEFT_LID: Art = &[" ██▄▄▄██", "▝▜▆███▄▛▘", "  ▘▘ ▝▝"];
    const RIGHT_LID: Art = &[" ██▄▄▄██", "▝▜▄███▆▛▘", "  ▘▘ ▝▝"];
    const LEFT_SHUT: Art = &[" ██▄▄▄██", "▝▜████▄▛▘", "  ▘▘ ▝▝"];
    const RIGHT_SHUT: Art = &[" ██▄▄▄██", "▝▜▄████▛▘", "  ▘▘ ▝▝"];
    const WIDE: Art = &[" ██▄▄▄██", "▝▜▂███▂▛▘", "  ▘▘ ▝▝"];
    const ONE_WIDE: Art = &[" ██▄▄▄██", "▝▜▂███▆▛▘", "  ▘▘ ▝▝"];
    const CROSSED: Art = &[" ██▄▄▄██", "▝▜▙███▟▛▘", "  ▘▘ ▝▝"];
    // The ears: one folding, both apart, together, to a side, flat, pricked,
    // and splayed out to the block's corners.
    const LEFT_HALF: Art = &[" █▄▄▄▄██", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const LEFT_FLAT: Art = &[" ▄▄▄▄▄██", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const RIGHT_HALF: Art = &[" ██▄▄▄▄█", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const RIGHT_FLAT: Art = &[" ██▄▄▄▄▄", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const EARS_OUT: Art = &["▝█▙▄▄▄▟█▘", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const EARS_IN: Art = &[" ▟█▙▄▟█▙", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const EARS_LEFT: Art = &["▝█▙▄▄▟█▙", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const EARS_RIGHT: Art = &[" ▟█▙▄▄▟█▘", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const EARS_FLAT: Art = &[" ▄▄▄▄▄▄▄", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const EARS_PRICKED: Art = &[" ▟▙▄▄▄▟▙", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    const EARS_SPLAYED: Art = &["▐█▄▄▄▄▄█▌", "▝▜▄███▄▛▘", "  ▘▘ ▝▝"];
    // The feet: one lifted, or a pair of them in turn.
    const LEFT_FOOT_UP: Art = &[" ██▄▄▄██", "▝▜▄███▄▛▘", "   ▘ ▝▝"];
    const RIGHT_FOOT_UP: Art = &[" ██▄▄▄██", "▝▜▄███▄▛▘", "  ▘▘ ▝"];
    const PATTER_ONE: Art = &[" ██▄▄▄██", "▝▜▄███▄▛▘", "  ▘  ▝"];
    const PATTER_TWO: Art = &[" ██▄▄▄██", "▝▜▄███▄▛▘", "   ▘  ▝"];
    // The whole creature, half a cell off.
    const DIPPED: Art = &[" ▄▄   ▄▄", "▗█▀███▀█▖", " ▝▛▛▀▜▜▘"];
    const DIPPED_SHUT: Art = &[" ▄▄   ▄▄", "▗███████▖", " ▝▛▛▀▜▜▘"];
    const DIPPED_LEFT: Art = &["▗▄▖  ▗▄▖", "▟▛▜██▛▜▙", " ▜▜▀▀▛▛"];
    const DIPPED_RIGHT: Art = &[" ▗▄▖  ▗▄▖", " ▟▛▜██▛▜▙", "  ▜▜▀▀▛▛"];
    const LEANT_LEFT: Art = &["▐█▙▄▄▟█▌", "▀▙▟██▙▟▀", " ▝▝  ▘▘"];
    const LEANT_RIGHT: Art = &[" ▐█▙▄▄▟█▌", " ▀▙▟██▙▟▀", "  ▝▝  ▘▘"];
    const PEEKING_LEFT: Art = &["▐█▙▄▄▟█▌", "▀▙███▙█▀", " ▝▝  ▘▘"];
    const PEEKING_RIGHT: Art = &[" ▐█▙▄▄▟█▌", " ▀█▟███▟▀", "  ▝▝  ▘▘"];
    // …and upside down, standing on its ears.
    const UPSIDE_DOWN: Art = &["  ▖▖ ▗▗", "▗▟▀███▀▙▖", " ██▀▀▀██"];

    blinks!(LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS);
    looks!();
    lidded_winks!();
    lights!();
    stares!();
    bob!();
    happy!();
    wiggle!();
    peeks!();
    dance!();
    hide!();
    somersault!();
    cartwheel!();
    pump!(LEFT_FLAT, RIGHT_FLAT);
    foot_taps!();
    patter!();
    // Asleep: its eyes closed — a lid along the bottom of each socket — on
    // its feet as they close, and with its head down from there; and
    // snoring, a `z` in the block's top corner, then a `Z`.
    const ASLEEP: Art = &[SHUT[0], "▝▜━███━▛▘", SHUT[2]];
    const ASLEEP_LOW: Art = &[DIPPED_SHUT[0], "▗█▁███▁█▖", DIPPED_SHUT[2]];
    const SNORE: Art = &[" ▄▄   ▄▄z", ASLEEP_LOW[1], ASLEEP_LOW[2]];
    const SNORE_LOUD: Art = &[" ▄▄   ▄▄Z", ASLEEP_LOW[1], ASLEEP_LOW[2]];
    // Woken with a start: its eyes open where it lies, and up wide-eyed —
    // a `!` beside its head.
    const FLINCH: Art = &[" ▄▄   ▄▄!", "▗█▀███▀█▖", " ▝▛▛▀▜▜▘"];
    const STARTLED: Art = &[" ██▄▄▄██!", "▝▜▂███▂▛▘", "  ▘▘ ▝▝"];
    lidded_nap!(EARS_SPLAYED, FLINCH, STARTLED);
    const FLICK_RIGHT: Clip = clip![
        RIGHT_HALF for 60, RIGHT_FLAT for 110, RIGHT_HALF for 60,
        REST for 100,
        RIGHT_HALF for 60, RIGHT_FLAT for 110, RIGHT_HALF for 60,
    ];
    const FLICK_LEFT: Clip = clip![
        LEFT_HALF for 60, LEFT_FLAT for 110, LEFT_HALF for 60,
        REST for 100,
        LEFT_HALF for 60, LEFT_FLAT for 110, LEFT_HALF for 60,
    ];
    const EAR_WIGGLE: Clip = clip![
        EARS_OUT for 110, EARS_IN for 110, EARS_OUT for 110, EARS_IN for 110,
    ];
    /// The ears splay to the corners and back, twice.
    const SPLAY: Clip = clip![EARS_SPLAYED for 90, REST for 70, EARS_SPLAYED for 90];
    const EAR_SWAY: Clip = clip![EARS_LEFT for 170, REST for 80, EARS_RIGHT for 170];
    const DROOP: Clip = clip![EARS_FLAT for 380, EARS_PRICKED for 160];
    /// A cheer: it springs with its ears splayed, twice, and blinks.
    const CHEER: Clip = clip![
        DIPPED for 90, EARS_SPLAYED for 160, DIPPED for 90, EARS_SPLAYED for 160,
        REST for PHRASE_REST_MS, LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS,
    ];

    // Its sneeze, dipped with its eyes squeezed shut and a `!` beside it.
    const ACHOO: Art = &[FLINCH[0], DIPPED_SHUT[1], DIPPED_SHUT[2]];
    sneeze!(WIDE for 140, ACHOO for 170; LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS);
    shake_off!(LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS);
    peekaboo!(LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS);
    ta_da!(EARS_SPLAYED; LID for LID_DOWN_MS, SHUT for SHUT_MS, LID for LID_UP_MS);
    /// An ear twirl: its ears round and round, twice, and splayed wide.
    const EAR_TWIRL: Clip = clip![
        EARS_LEFT for 70, EARS_IN for 70, EARS_RIGHT for 70, EARS_OUT for 70, EARS_LEFT for 70,
        EARS_IN for 70, EARS_RIGHT for 70, EARS_OUT for 70, EARS_SPLAYED for 220,
    ];
    /// Listening: its ears prick up and turn to a sound, and its eyes
    /// follow — one way, then the other.
    const LISTEN: Clip = clip![
        EARS_PRICKED for 300, EARS_LEFT for 260, LOOK_LEFT for 320, REST for 120,
        EARS_RIGHT for 260, LOOK_RIGHT for 320,
    ];
    /// A scratch: a foot lifts and the ear above it flicks, three times,
    /// and it blinks.
    const SCRATCH: Clip = clip![
        LEFT_FOOT_UP for 90, LEFT_HALF for 90, LEFT_FOOT_UP for 90, LEFT_HALF for 90,
        LEFT_FOOT_UP for 90, LEFT_HALF for 90, REST for PHRASE_REST_MS, LID for LID_DOWN_MS,
        SHUT for SHUT_MS, LID for LID_UP_MS,
    ];
    /// An ear flop: one ear flops, then the other, and both spring back up
    /// and splay.
    const EAR_FLOP: Clip = clip![
        LEFT_HALF for 80, LEFT_FLAT for 260, EARS_FLAT for 340, EARS_PRICKED for 160,
        EARS_SPLAYED for 140,
    ];

    /// Its entrance: it **comes up ears first**. The tips of its ears poke
    /// up out of the floor of its block, then the ears to their roots, the
    /// top of its head between them; they twitch there, in and out, twice,
    /// as if it were listening — and it hops out, lands with a bump, half
    /// a cell low, and splays its ears.
    const EAR_TIPS: Art = &["", "", DIPPED[0]];
    const EARS_IN_UNDER: Art = &["", "", EARS_IN[0]];
    const EARS_OUT_UNDER: Art = &["", "", EARS_OUT[0]];
    const ENTRANCE: Clip = clip![
        EAR_TIPS for 160, HIDDEN for 160,
        EARS_IN_UNDER for 120, EARS_OUT_UNDER for 120, EARS_IN_UNDER for 120, EARS_OUT_UNDER for 120,
        SUNK for 70, REST for 80, DIPPED for 130, EARS_SPLAYED for 260,
    ];

    // Its big moves (`docs/screen/mascot-animation.md` *Big moves*): each
    // drawn to its entrance's rule, not the frame rule, and dealt once a round.

    // Gone from its block a moment: nothing of it on screen.
    const GONE: Art = &["", "", ""];
    /// **Dives**, and comes up **ears first**: it crouches, springs with its
    /// ears splayed and dives into the floor of its block; gone a moment,
    /// the tips of its ears poke up, twitch, and it hops out — its entrance,
    /// from the ear tips on.
    const EARS_FIRST: Clip = clip![
        DIPPED for 100, EARS_SPLAYED for 90, SUNK for 70, HIDDEN for 70, GONE for 220,
        EAR_TIPS for 160, HIDDEN for 160, EARS_IN_UNDER for 120, EARS_OUT_UNDER for 120,
        EARS_IN_UNDER for 120, EARS_OUT_UNDER for 120, SUNK for 70, REST for 80, DIPPED for 130,
        EARS_SPLAYED for 260,
    ];

    // The hat over it, and on the floor rocking — and its ears out of the
    // top; and the puff it jumps out in.
    const UNDER_THE_HAT: Art = &["  ▐███▌", " ▗▟███▙▖", REST[2]];
    const HAT: Art = &["", "  ▐███▌", " ▗▟███▙▖"];
    const HAT_ROCKED_LEFT: Art = &["", "  ████", " ▄████▄"];
    const HAT_ROCKED_RIGHT: Art = &["", "   ████", "  ▄████▄"];
    const HAT_EAR_TIPS: Art = &["   ▄ ▄", HAT[1], HAT[2]];
    const HAT_EARS: Art = &["   █ █", HAT[1], HAT[2]];
    const HAT_EARS_TWITCH: Art = &["   ▙ ▟", HAT[1], HAT[2]];
    const POOF: Art = &["✶██▄▄▄██✶", WIDE[1], "✢ ▘▘ ▝▝ ✢"];
    const POOF_FADING: Art = &["·██▄▄▄██·", WIDE[1], "· ▘▘ ▝▝ ·"];
    /// A **magic hat**: wide-eyed, it watches a top hat drop over it; the
    /// hat rocks on the floor, its ears poke out of the top and twitch, and
    /// it jumps back out in a puff of sparks.
    const MAGIC_HAT: Clip = clip![
        WIDE for 140, UNDER_THE_HAT for 120, HAT for 220, HAT_ROCKED_LEFT for 70, HAT for 55,
        HAT_ROCKED_RIGHT for 70, HAT for 125, HAT_EAR_TIPS for 160, HAT_EARS for 155,
        HAT_EARS_TWITCH for 80, HAT_EARS for 80, POOF for 110, POOF_FADING for 110, DIPPED for 100,
        REST for 80, EARS_SPLAYED for 250,
    ];

    // Its two halves, each named for how far they have come apart.
    const SPLIT_1: Art = &["██▄▖ ▗▄██", "▜▄█▌ ▐█▄▛", " ▘▘   ▝▝"];
    const SPLIT_2: Art = &["█▄▖   ▗▄█", "▄█▌   ▐█▄", "▘▘     ▝▝"];
    const SPLIT_3: Art = &["▄▖     ▗▄", "█▌     ▐█", "▘       ▝"];
    const SPLIT_4: Art = &["▖       ▗", "▌       ▐", ""];
    /// **Splits in two**: its eyes shut, it comes apart down the middle and
    /// its halves slide off either side; gone a moment, they slide back
    /// together, and its ears prick up and splay.
    const SPLIT_IN_TWO: Clip = clip![
        SHUT for 120, SPLIT_1 for 110, SPLIT_2 for 100, SPLIT_3 for 100, SPLIT_4 for 100,
        GONE for 160, SPLIT_4 for 120, SPLIT_3 for 120, SPLIT_2 for 120, SPLIT_1 for 120,
        REST for PHRASE_REST_MS, EARS_PRICKED for 130, EARS_SPLAYED for 260,
    ];

    // Lifting off, each named for the half-rows it has risen; and flying
    // back in, its ears flapping, in the order it comes.
    const FLYING_1: Art = &["▗█▀███▀█▖", " ▝▛▛▀▜▜▘", ""];
    const FLYING_2: Art = &["▝▜▄███▄▛▘", "  ▘▘ ▝▝", ""];
    const FLYING_3: Art = &[" ▝▛▛▀▜▜▘", "", ""];
    const FLYING_4: Art = &["  ▘▘ ▝▝", "", ""];
    const FLYING_IN_1: Art = &["▌", "", ""];
    const FLYING_IN_2: Art = &["▄", "▛▘", ""];
    const FLYING_IN_3: Art = &["▀█▌", "▜▘", ""];
    const FLYING_IN_4: Art = &["▄▄▄", "█▄▛▘", "▝▝"];
    const FLYING_IN_5: Art = &["██▀█▌", "▀▜▜▘", ""];
    const FLYING_IN_6: Art = &["▄▄▄▄▄", "███▄▛▘", "▘ ▝▝"];
    const FLYING_IN_7: Art = &["▀███▀█▌", "▛▛▀▜▜▘", ""];
    const FLYING_IN_8: Art = &["▄▄▄▄▄▄▄", "▜▄███▄▛▘", " ▘▘ ▝▝"];
    const FLYING_IN_9: Art = &["▐█▀███▀█▌", " ▝▛▛▀▜▜▘", ""];
    /// **Flies off** on its ears: it flaps them like wings and lifts off, up
    /// out of its block; gone a moment, it flies back in from the edge,
    /// flapping, and lands.
    const FLY_OFF: Clip = clip![
        EARS_SPLAYED for 90, EARS_FLAT for 80, EARS_SPLAYED for 80, EARS_FLAT for 70,
        FLYING_1 for 70, FLYING_2 for 70, FLYING_3 for 70, FLYING_4 for 70, GONE for 290,
        FLYING_IN_1 for 75, FLYING_IN_2 for 75, FLYING_IN_3 for 75, FLYING_IN_4 for 75,
        FLYING_IN_5 for 75, FLYING_IN_6 for 75, FLYING_IN_7 for 75, FLYING_IN_8 for 75,
        FLYING_IN_9 for 80, EARS_FLAT for 70, DIPPED for 110, REST for 80, EARS_PRICKED for 100,
        EARS_SPLAYED for 235,
    ];

    // The twin turned three quarters, side on, and edge on.
    const TURNING: Art = &[" ▐▙▄▄▄▟▌", " ▝▙▟█▙▟▘", "  ▝   ▘"];
    const SIDE_ON: Art = &["  ▐▙▄▟▌", "  ▝▙█▟▘", ""];
    const EDGE_ON: Art = &["    ▄", "    ▄", ""];
    /// **Spins till it is dizzy**: it whirls round with its ears flung out,
    /// slower and slower, sways cross-eyed, and shakes it off.
    const DIZZY: Clip = clip![
        TURNING for 55, SIDE_ON for 50, EDGE_ON for 50, SIDE_ON for 50, TURNING for 50,
        EARS_SPLAYED for 55, TURNING for 55, EARS_SPLAYED for 60, TURNING for 60, SIDE_ON for 65,
        EDGE_ON for 70, SIDE_ON for 75, TURNING for 85, EARS_SPLAYED for 95, CROSSED for 260,
        LEANT_LEFT for 130, LEANT_RIGHT for 130, CROSSED for 120, LOOK_LEFT for 70,
        LOOK_RIGHT for 70, LOOK_LEFT for 70, REST for 90, EARS_PRICKED for 110,
        EARS_SPLAYED for 260,
    ];

    pub(super) const MOTIONS: Motions = Motions {
        greeting: [&SWEEP, &FLICK_RIGHT, &BLINK],
        rests: 8,
        entrance: &ENTRANCE,
        big_moves: &[&EARS_FIRST, &MAGIC_HAT, &SPLIT_IN_TWO, &FLY_OFF, &DIZZY],
        gaze: [LOOK_LEFT, LOOK_RIGHT],
        watch_blink: Some(&BLINK),
        nap: NAP,
        deck: &[
            card(4, &[&BLINK, &BLINK_TWICE, &BLINK, &BLINK]),
            card(2, &[&GLANCE_LEFT, &GLANCE_RIGHT]),
            card(2, &[&DAYDREAM_RIGHT, &DAYDREAM_LEFT]),
            card(2, &[&WINK_LEFT, &WINK_RIGHT]),
            card(4, &[&STARTLE, &SQUINT, &HUH, &CROSS_BLINK]),
            card(2, &[&PEEK_LEFT, &PEEK_RIGHT]),
            card(3, &[&BOB, &HAPPY, &BOB]),
            card(2, &[&FLICK_RIGHT, &FLICK_LEFT]),
            card(1, &[&CHEER]),
            card(1, &[&LOOK_AROUND]),
            card(1, &[&SHIFTY]),
            card(2, &[&WIGGLE, &SHAKE_OFF]),
            card(1, &[&DANCE]),
            card(2, &[&EAR_WIGGLE, &SPLAY]),
            card(1, &[&EAR_SWAY]),
            card(2, &[&DROOP, &EAR_FLOP]),
            card(2, &[&HIDE, &PEEKABOO]),
            card(3, &[&SOMERSAULT, &CARTWHEEL, &TA_DA]),
            card(1, &[&PUMP]),
            card(2, &[&TAP, &PATTER]),
            card(1, &[&SWEEP]),
            card(2, &[&GLINT_LEFT, &GLINT_RIGHT]),
            card(1, &[&GLITTER]),
            card(1, &[&SNEEZE]),
            card(1, &[&EAR_TWIRL]),
            card(1, &[&LISTEN]),
            card(1, &[&SCRATCH]),
        ],
    };

    packed!();
}

/// The skitterer: eyes in the lower half of their cells (a one-frame blink,
/// like the seedling's), six legs that scuttle on the spot, ripple one
/// after another, and stretch — and a body it puffs up to the edges of its
/// block where another mascot would throw its arms up.
mod skiter {
    use super::*;

    const REST: Art = Mascot::Skiter.art();
    // The eyes.
    const SHUT: Art = &["▗▟█████▙▖", "▝▜█████▛▘", " ▘▘▝ ▘▝▝"];
    const LOOK_LEFT: Art = &["▗▟▜███▜▙▖", "▝▜█████▛▘", " ▘▘▝ ▘▝▝"];
    const LOOK_RIGHT: Art = &["▗▟▛███▛▙▖", "▝▜█████▛▘", " ▘▘▝ ▘▝▝"];
    const LEFT_SHUT: Art = &["▗▟████▀▙▖", "▝▜█████▛▘", " ▘▘▝ ▘▝▝"];
    const RIGHT_SHUT: Art = &["▗▟▀████▙▖", "▝▜█████▛▘", " ▘▘▝ ▘▝▝"];
    const CROSSED: Art = &["▗▟▛███▜▙▖", "▝▜█████▛▘", " ▘▘▝ ▘▝▝"];
    // The legs: a step to each side, each lifted in turn, drawn in, spread.
    const LEGS_RIGHT: Art = &["▗▟▀███▀▙▖", "▝▜█████▛▘", " ▝▝ ▘▝ ▘▘"];
    const LEGS_LEFT: Art = &["▗▟▀███▀▙▖", "▝▜█████▛▘", "▝▝ ▘▝ ▘▘"];
    const LEG_1_UP: Art = &["▗▟▀███▀▙▖", "▝▜█████▛▘", "  ▘▝ ▘▝▝"];
    const LEG_2_UP: Art = &["▗▟▀███▀▙▖", "▝▜█████▛▘", " ▘ ▝ ▘▝▝"];
    const LEG_3_UP: Art = &["▗▟▀███▀▙▖", "▝▜█████▛▘", " ▘▘  ▘▝▝"];
    const LEG_4_UP: Art = &["▗▟▀███▀▙▖", "▝▜█████▛▘", " ▘▘▝  ▝▝"];
    const LEG_5_UP: Art = &["▗▟▀███▀▙▖", "▝▜█████▛▘", " ▘▘▝ ▘ ▝"];
    const LEG_6_UP: Art = &["▗▟▀███▀▙▖", "▝▜█████▛▘", " ▘▘▝ ▘▝"];
    const TUCKED: Art = &["▗▟▀███▀▙▖", "▝▜█████▛▘", " ▝▝▝ ▘▘▘"];
    const SPLAYED: Art = &["▗▟▀███▀▙▖", "▝▜█████▛▘", "▝ ▘▝ ▘▝ ▘"];
    // The body, puffed up: it swells to the edges of its block — both
    // sides of it, or one — its eyes and its legs as drawn. It has no arm
    // to throw up, and twice it was given one: the bumps at its sides were
    // claws it raised, a thin stick at each shoulder that read as a small
    // hand stuck to its head, and then it stood tall on the tips of its
    // legs, which was liked no better.
    const PUFFED: Art = &["▟█▀███▀█▙", "▜███████▛", " ▘▘▝ ▘▝▝"];
    const LEFT_PUFFED: Art = &["▟█▀███▀▙▖", "▜██████▛▘", " ▘▘▝ ▘▝▝"];
    const RIGHT_PUFFED: Art = &["▗▟▀███▀█▙", "▝▜██████▛", " ▘▘▝ ▘▝▝"];
    // The whole skitterer, half a cell off.
    const DIPPED: Art = &[" ▗▄▄▄▄▄▖", "▐█▄███▄█▌", " ▞▛▜▀▛▜▚"];
    const DIPPED_SHUT: Art = &[" ▗▄▄▄▄▄▖", "▐███████▌", " ▞▛▜▀▛▜▚"];
    const DIPPED_LEFT: Art = &[" ▄▄▄▄▄▄", "█▙▟██▙▟█", "▗▜▀▛▜▀▛▖"];
    const DIPPED_RIGHT: Art = &["  ▄▄▄▄▄▄", " █▙▟██▙▟█", " ▗▜▀▛▜▀▛▖"];
    const LEANT_LEFT: Art = &["▄▛▜██▛▜▄", "▀██████▀", "▝▝ ▘▝ ▘▘"];
    const LEANT_RIGHT: Art = &[" ▄▛▜██▛▜▄", " ▀██████▀", " ▝▝ ▘▝ ▘▘"];
    const PEEKING_LEFT: Art = &["▄▛███▛█▄", "▀██████▀", "▝▝ ▘▝ ▘▘"];
    const PEEKING_RIGHT: Art = &[" ▄█▜███▜▄", " ▀██████▀", " ▝▝ ▘▝ ▘▘"];
    // …and upside down, on its back with its legs in the air.
    const UPSIDE_DOWN: Art = &[" ▖▖▗ ▖▗▗", "▗▟█████▙▖", "▝▜▄███▄▛▘"];
    // Sunk below the floor: its legs gone, then down to its eyes — which is
    // as far as it hides, since its eyes are on its top row — looking each
    // way from there.
    const SUNK: Art = &["", REST[0], REST[1]];
    const SUNK_TO_EYES: Art = &["", "", REST[0]];
    const SUNK_LOOKING_LEFT: Art = &["", "", LOOK_LEFT[0]];
    const SUNK_LOOKING_RIGHT: Art = &["", "", LOOK_RIGHT[0]];

    blinks!(SHUT for BLINK_MS);
    looks!();
    lidless_winks!();
    lights!();
    bob!();
    happy!();
    wiggle!();
    peeks!();
    dance!();
    somersault!();
    cartwheel!();
    pump!(LEFT_PUFFED, RIGHT_PUFFED);
    /// Hiding: it sinks until only its eyes show over the floor of its
    /// block, looks both ways from there, and is up again.
    const HIDE: Clip = clip![
        SUNK for SINK_MS, SUNK_TO_EYES for HIDDEN_MS,
        SUNK_LOOKING_LEFT for PEEK_OVER_MS, SUNK_LOOKING_RIGHT for PEEK_OVER_MS,
        SUNK_TO_EYES for SURFACE_MS, SUNK for SINK_MS,
    ];
    // Asleep: on its belly, its eyes closed — a lid along the bottom of
    // each socket — and snoring, a `z` in the block's top corner, then a
    // `Z`.
    const ASLEEP_LOW: Art = &[DIPPED_SHUT[0], "▐█━███━█▌", DIPPED_SHUT[2]];
    const SNORE: Art = &[" ▗▄▄▄▄▄▖z", ASLEEP_LOW[1], ASLEEP_LOW[2]];
    const SNORE_LOUD: Art = &[" ▗▄▄▄▄▄▖Z", ASLEEP_LOW[1], ASLEEP_LOW[2]];
    breath!(ASLEEP_LOW, SNORE, SNORE_LOUD);
    /// Nodding off: it settles onto its belly first — on its feet its top
    /// row leaves a snore, or a `!`, no corner — and there its eyes close,
    /// open once more, and close for good as the first breath opens.
    const NOD_OFF: Clip = clip![
        DIPPED for DROWSE_MS, ASLEEP_LOW for DROWSE_MS, DIPPED for DROWSE_APART_MS,
    ];
    /// Woken with a start: its eyes open and it freezes where it lies, a
    /// `!` over it — and it is up, puffed out to the edges of its block,
    /// long enough to be seen swollen rather than to flash. Down from the
    /// first step of its nod, it is never caught on its feet.
    const STARTLED: Art = &[" ▗▄▄▄▄▄▖!", "▐█▄███▄█▌", " ▞▛▜▀▛▜▚"];
    const JOLT: Clip = clip![
        STARTLED for JOLT_MS, PUFFED for JOLT_OPEN_MS + JOLT_AFTER_MS,
    ];
    /// Awake again: its eyes open, it is up, it stretches every leg — and
    /// blinks the sleep away, twice.
    const WAKE_UP: Clip = clip![
        DIPPED for STIR_MS, REST for RISE_MS, SPLAYED for STRETCH_MS,
        REST for PHRASE_REST_MS, SHUT for BLINK_MS,
        REST for PHRASE_REST_MS, SHUT for BLINK_MS,
    ];
    const NAP: Nap = Nap {
        nod_off: &NOD_OFF,
        breath: &BREATH,
        wake_up: &WAKE_UP,
        jolt: &JOLT,
        caught: &JOLT,
    };
    const SKITTER: Clip = clip![
        LEGS_RIGHT for 75, LEGS_LEFT for 75, LEGS_RIGHT for 75,
        LEGS_LEFT for 75, LEGS_RIGHT for 75, LEGS_LEFT for 75,
    ];
    const LEG_WAVE: Clip = clip![
        LEG_1_UP for 55, LEG_2_UP for 55, LEG_3_UP for 55,
        LEG_4_UP for 55, LEG_5_UP for 55, LEG_6_UP for 55,
        LEG_1_UP for 55, LEG_2_UP for 55, LEG_3_UP for 55,
        LEG_4_UP for 55, LEG_5_UP for 55, LEG_6_UP for 55,
    ];
    const STRETCH: Clip = clip![TUCKED for 140, SPLAYED for 380, TUCKED for 140];
    /// Puffed up to the edges of its block, let out, and puffed up again —
    /// each held long enough to be seen swollen, not to flash.
    const PUFF: Clip = clip![PUFFED for 260, REST for 140, PUFFED for 260];
    /// A cheer: it springs from a crouch and puffs itself up, twice, and
    /// blinks.
    const CHEER: Clip = clip![
        DIPPED for 90, PUFFED for 160, DIPPED for 90, PUFFED for 160,
        REST for PHRASE_REST_MS, SHUT for BLINK_MS,
    ];
    /// A scuttle: half a cell to one side, the other, and back — stopping
    /// between, where a wiggle runs straight through.
    const SCUTTLE: Clip = clip![
        LEANT_LEFT for 100, REST for 60, LEANT_RIGHT for 100, REST for 60, LEANT_LEFT for 100,
    ];

    // Its sneeze, dipped with its eyes squeezed shut and a `!` beside it;
    // and a scurry, half a cell off, its legs one way and then the other.
    const ACHOO: Art = &[" ▗▄▄▄▄▄▖!", DIPPED_SHUT[1], DIPPED_SHUT[2]];
    const SCURRY_LEFT: Art = &[LEANT_LEFT[0], LEANT_LEFT[1], "▘▘▝ ▘▝▝"];
    const SCURRY_LEFT_LEGS: Art = &[LEANT_LEFT[0], LEANT_LEFT[1], REST[2]];
    const SCURRY_RIGHT: Art = &[LEANT_RIGHT[0], LEANT_RIGHT[1], "  ▘▘▝ ▘▝▝"];
    const SCURRY_RIGHT_LEGS: Art = &[LEANT_RIGHT[0], LEANT_RIGHT[1], REST[2]];
    sneeze!(ACHOO for 170; SHUT for BLINK_MS);
    shake_off!(SHUT for BLINK_MS);
    ta_da!(PUFFED; SHUT for BLINK_MS);
    /// Playing dead: over onto its back, legs in the air, a long moment —
    /// and back on its feet, and a blink.
    const PLAY_DEAD: Clip = clip![
        LEANT_LEFT for 80, UPSIDE_DOWN for 900, LEANT_RIGHT for 80, REST for PHRASE_REST_MS,
        SHUT for BLINK_MS,
    ];
    /// Push-ups: down half a cell and up, three times, and it puffs itself
    /// up, proud.
    const PUSH_UPS: Clip = clip![
        DIPPED for 150, REST for 120, DIPPED for 150, REST for 120, DIPPED for 150,
        REST for PHRASE_REST_MS, PUFFED for 280,
    ];
    /// Peekaboo: it sinks to its eyes as it hides, peeks both ways over
    /// the edge, and pops up puffed with a boo, and blinks.
    const PEEKABOO: Clip = clip![
        SUNK for SINK_MS, SUNK_TO_EYES for HIDDEN_MS, SUNK_LOOKING_LEFT for PEEK_OVER_MS,
        SUNK_LOOKING_RIGHT for PEEK_OVER_MS, SUNK_TO_EYES for SURFACE_MS, PUFFED for BOO_MS,
        REST for PHRASE_REST_MS, SHUT for BLINK_MS,
    ];
    /// A scurry: half a cell to one side, its legs a blur, and half a cell
    /// to the other.
    const SCURRY: Clip = clip![
        SCURRY_LEFT for 65, SCURRY_LEFT_LEGS for 65, SCURRY_LEFT for 65, SCURRY_LEFT_LEGS for 65,
        REST for 80, SCURRY_RIGHT for 65, SCURRY_RIGHT_LEGS for 65, SCURRY_RIGHT for 65,
        SCURRY_RIGHT_LEGS for 65,
    ];

    /// Its entrance: it **glitches in**, like a picture off a bad signal.
    /// It flickers in torn — each half-row of it slid out of line, or gone
    /// — lit and dark by turns, every tear no wider than the one before,
    /// until it snaps into place in a glow that fades; and it blinks, and
    /// looks about.
    const TORN_1: Art = &["▗▄ ▄▟█▀█▛", "▄▄▄▄▖", ""];
    const TORN_2: Art = &["▗▄▄▖▜█▀▀▀", "▝▀▀▀▀▀▀▀▘", ""];
    const TORN_3: Art = &["▀▀▜█▀▙▄▄", "", "▘▝ ▘▝▝"];
    const TORN_4: Art = &["▜█▀██▙ ▄▖", "▟████▛▀▀▘", "   ▘▘▝ ▘▝"];
    const TORN_5: Art = &["▖▗▄█▛▜█▀▀", "▝▀▀▀▀▀▀▀▘", "▝ ▘▝ ▘▘"];
    const TORN_6: Art = &["▝▜█▀██▙ ▄", " ▐█████▛▀", " ▘▘▝ ▘▝▝"];
    const TORN_7: Art = &["▄▝███▀█▌", " ▝▀▀▀▀▀▀▀", " ▘▘▝ ▘▝▝"];
    const TORN_8: Art = &[" ▄▛▜██▛▜▄", " ██████▀▀", "▝▝ ▘▝ ▘▘"];
    const ENTRANCE: Clip = glow_clip![
        TORN_1 at 0 for 75, TORN_2 at 70 for 75, TORN_3 at 0 for 75, TORN_4 at 0 for 75,
        TORN_5 at 70 for 75, TORN_6 at 0 for 75, TORN_7 at 0 for 75, TORN_8 at 70 for 75,
        REST at 60 for 90, REST at 25 for 90, SHUT at 0 for 120, LOOK_RIGHT at 0 for 240,
    ];

    // Its big moves (`docs/screen/mascot-animation.md` *Big moves*): each
    // drawn to its entrance's rule, not the frame rule, and dealt once a round.

    // Gone from its block a moment: nothing of it on screen.
    const GONE: Art = &["", "", ""];
    /// A **glitch**, like a picture off a bad signal: it tears, flickers and
    /// drops out; gone a moment, it flickers back in torn and snaps into
    /// place — its entrance, without the entrance's light — and blinks, and
    /// looks about.
    const GLITCH: Clip = clip![
        TORN_8 for 70, TORN_7 for 70, TORN_4 for 70, TORN_2 for 70, GONE for 120, TORN_1 for 75,
        TORN_2 for 75, TORN_3 for 75, TORN_4 for 75, TORN_5 for 75, TORN_6 for 75, TORN_7 for 75,
        TORN_8 for 75, REST for PHRASE_REST_MS, SHUT for 120, LOOK_RIGHT for 240,
    ];

    // The ball, and turned a quarter as it rolls; rolling off, each named
    // for the cells it has gone, and back in, for the cells it has still
    // to come.
    const BALL: Art = &["  ▗▟█▙▖", "  ▟████", "  ▝▜█▛▘"];
    const ROLLING_1: Art = &["    ▗██▄", "   ▐████▌", "    ▀██▀"];
    const ROLLING_2: Art = &["    ▗▟█▙▖", "    ▟████", "    ▝▜█▛▘"];
    const ROLLING_3: Art = &["      ▗██", "     ▐███", "      ▀██"];
    const ROLLING_4: Art = &["      ▗▟█", "      ▟██", "      ▝▜█"];
    const ROLLING_5: Art = &["        ▗", "       ▐█", "        ▀"];
    const ROLLING_6: Art = &["        ▗", "        ▟", "        ▝"];
    const ROLLING_IN_6: Art = &["▖", "█", "▘"];
    const ROLLING_IN_5: Art = &["▙", "██", "▛▘"];
    const ROLLING_IN_4: Art = &["█▙▖", "██▛", "█▛▘"];
    const ROLLING_IN_3: Art = &["▟█▙▖", "████", "▜█▛"];
    const ROLLING_IN_2: Art = &["▗▟█▙▖", "█████", "▝▜▜▛▘"];
    const ROLLING_IN_1: Art = &[" ▗▟█▙▖", " █████", "  ▜█▛▘"];
    const BALL_TURNED: Art = &["   ▗██▄", "  ▐████▌", "   ▀██▀"];
    const UNCURLING: Art = &["   ▟█▙▖", "  █████", "  ▝▜█▛▘"];
    /// **Rolls away**, like a pill bug: it crouches, curls up into a ball and
    /// rolls off one side of its block; gone a moment, it rolls back in from
    /// the other, uncurls, and stretches its legs.
    const ROLL_AWAY: Clip = clip![
        DIPPED for 110, BALL for 140, ROLLING_1 for 75, ROLLING_2 for 75, ROLLING_3 for 75,
        ROLLING_4 for 70, ROLLING_5 for 70, ROLLING_6 for 70, GONE for 140, ROLLING_IN_6 for 70,
        ROLLING_IN_5 for 70, ROLLING_IN_4 for 70, ROLLING_IN_3 for 70, ROLLING_IN_2 for 70,
        ROLLING_IN_1 for 70, BALL for 70, BALL_TURNED for 100, BALL for 115, UNCURLING for 135,
        DIPPED for 125, REST for 100, SPLAYED for 250,
    ];

    // The mound it pushes up as it tunnels, here and either side.
    const MOUND: Art = &["", "", " ▗▄▄▄▄▄▖"];
    const MOUND_RIGHT: Art = &["", "", "  ▗▄▄▄▄▄▖"];
    const MOUND_LEFT: Art = &["", "", "▗▄▄▄▄▄▖"];
    /// **Burrows**: it digs down out of sight, a mound of earth moving about
    /// under the floor of its block; it comes up to its eyes, looks both
    /// ways, climbs out and puffs itself up.
    const BURROW: Clip = clip![
        DIPPED for 90, SUNK for 100, SUNK_TO_EYES for 100, MOUND for 160, MOUND_RIGHT for 110,
        MOUND for 110, MOUND_LEFT for 110, MOUND for 110, SUNK_TO_EYES for 220,
        SUNK_LOOKING_LEFT for 260, SUNK_LOOKING_RIGHT for 260, SUNK_TO_EYES for 100, SUNK for 90,
        REST for 80, PUFFED for 260,
    ];

    // Scattered, a little further each time, down to the one last speck.
    const SCATTERED_1: Art = &["▖▞▀███▀▙▖", REST[1], REST[2]];
    const SCATTERED_2: Art = &["▝▞▝▙▜█▀▙▖", "▐▐▜█▐██▛▘", "▝▘ ▝ ▘▝▝"];
    const SCATTERED_3: Art = &["▘▙▌▗▛▛▚▚▖", "▝▜▀▙▐▞█▛▘", " ▘▀ ▝ ▝"];
    const SCATTERED_4: Art = &["▙ ▗▄▀▛▘▚▖", "▐▞▛▜▚▟▙▀▘", "▝▘▘▘ ▘▝"];
    const SCATTERED_5: Art = &["▗▞ ▟▗▝▘▙", "▙▀▀▖▀▄▗▀", "▘▀ ▘▝ ▘"];
    const SCATTERED_6: Art = &["▗▞▌▖▘▖▘▖", "▝▘▄▄▖▞ ▘", " ▘ ▘▘"];
    const SCATTERED_7: Art = &["▘▌▝▐▖▖", "▝▝▗▌▘▝▘", ""];
    const SCATTERED_8: Art = &["▝▝▗▘", " ▐  ▞", ""];
    const SCATTERED_9: Art = &["   ▖", "", ""];
    /// Breaks into a **swarm**: it scatters into specks that stream off the
    /// edge of its block until none is left; and they swarm back the way
    /// they went and pull together into it, and it blinks and skitters.
    const SWARM: Clip = clip![
        SCATTERED_1 for 65, SCATTERED_2 for 65, SCATTERED_3 for 65, SCATTERED_4 for 65,
        SCATTERED_5 for 65, SCATTERED_6 for 65, SCATTERED_7 for 65, SCATTERED_8 for 65,
        SCATTERED_9 for 65, GONE for 120, SCATTERED_9 for 70, SCATTERED_8 for 70,
        SCATTERED_7 for 70, SCATTERED_6 for 70, SCATTERED_5 for 70, SCATTERED_4 for 70,
        SCATTERED_3 for 70, SCATTERED_2 for 70, SCATTERED_1 for 70, REST for 110, SHUT for 80,
        REST for 70, LEGS_LEFT for 70, LEGS_RIGHT for 70, SPLAYED for 250,
    ];

    // Its wings open, and buzzing off, a frame at a time.
    const WINGS_OPEN: Art = &["██▄███▄██", "▝▜▜▜▀▛▛▛▘", ""];
    const BUZZING_1: Art = &[" ▐█▄███▄█", "  ▐▜▜▀▛▛▌", ""];
    const BUZZING_2: Art = &["  ██▄███▄", "  ▝▜▜▜▀▛▛", ""];
    const BUZZING_3: Art = &["   ▐█▄███", "    ▐▜▜▀▛", ""];
    const BUZZING_4: Art = &["    ██▄██", "    ▝▜▜▜▀", ""];
    const BUZZING_5: Art = &["     ▐█▄█", "      ▐▜▜", ""];
    const BUZZING_6: Art = &["      ██▄", "      ▝▜▜", ""];
    const BUZZING_7: Art = &["       ▐█", "        ▐", ""];
    const BUZZING_8: Art = &["        █", "        ▝", ""];
    /// **Flies off** like a beetle: it opens its wings and buzzes off towards
    /// the title; gone a moment, it buzzes back the way it went, folds its
    /// wings, lands and skitters.
    const BEETLE: Clip = clip![
        WINGS_OPEN for 140, BUZZING_1 for 60, BUZZING_2 for 60, BUZZING_3 for 60, BUZZING_4 for 60,
        BUZZING_5 for 60, BUZZING_6 for 60, BUZZING_7 for 60, BUZZING_8 for 60, GONE for 200,
        BUZZING_8 for 60, BUZZING_7 for 60, BUZZING_6 for 60, BUZZING_5 for 60, BUZZING_4 for 60,
        BUZZING_3 for 60, BUZZING_2 for 60, BUZZING_1 for 60, WINGS_OPEN for 65, TUCKED for 65,
        SPLAYED for 125, REST for 80, LEGS_LEFT for 70, LEGS_RIGHT for 70, LOOK_RIGHT for 250,
    ];

    pub(super) const MOTIONS: Motions = Motions {
        greeting: [&SWEEP, &SKITTER, &BLINK],
        rests: 8,
        entrance: &ENTRANCE,
        big_moves: &[&GLITCH, &ROLL_AWAY, &BURROW, &SWARM, &BEETLE],
        gaze: [LOOK_LEFT, LOOK_RIGHT],
        watch_blink: Some(&BLINK),
        nap: NAP,
        deck: &[
            card(4, &[&BLINK, &BLINK_TWICE, &BLINK, &BLINK]),
            card(2, &[&GLANCE_LEFT, &GLANCE_RIGHT]),
            card(2, &[&DAYDREAM_RIGHT, &DAYDREAM_LEFT]),
            card(2, &[&WINK_LEFT, &WINK_RIGHT]),
            card(2, &[&PEEK_LEFT, &PEEK_RIGHT]),
            card(3, &[&BOB, &HAPPY, &BOB]),
            card(3, &[&SKITTER, &SCURRY, &SKITTER]),
            card(3, &[&WIGGLE, &SCUTTLE, &SHAKE_OFF]),
            card(2, &[&LEG_WAVE]),
            card(1, &[&PUFF]),
            card(1, &[&CHEER]),
            card(1, &[&LOOK_AROUND]),
            card(1, &[&SHIFTY]),
            card(1, &[&CROSS_BLINK]),
            card(1, &[&DANCE]),
            card(1, &[&STRETCH]),
            card(2, &[&HIDE, &PEEKABOO]),
            card(3, &[&SOMERSAULT, &CARTWHEEL, &TA_DA]),
            card(1, &[&PUMP]),
            card(1, &[&SWEEP]),
            card(2, &[&GLINT_LEFT, &GLINT_RIGHT]),
            card(1, &[&GLITTER]),
            card(1, &[&SNEEZE]),
            card(1, &[&PLAY_DEAD]),
            card(1, &[&PUSH_UPS]),
        ],
    };

    packed!();
}

/// The cut gem: no eyes to blink, so it catches the light instead — a spark
/// opens at one of its four corners where the others blink, or at each in
/// turn; its one facet slides from side to side as the stone turns, and
/// stands tall when it gleams; and now and then a glint crosses the whole
/// of it. The facet is never shut: that would be an eye.
mod gem {
    use super::*;

    const REST: Art = Mascot::Gem.art();
    // The sparks: high on the right, low on the left, far up on the left,
    // near down on the right — each opening in three stills.
    const HIGH_1: Art = &["  ▄▟█▙▄ ·", "▝▀██▄██▀▘", "   ▝▀▘"];
    const HIGH_2: Art = &["  ▄▟█▙▄ ✢", "▝▀██▄██▀▘", "   ▝▀▘"];
    const HIGH_3: Art = &["  ▄▟█▙▄ ✶", "▝▀██▄██▀▘", "   ▝▀▘"];
    const LOW_1: Art = &["  ▄▟█▙▄", "▝▀██▄██▀▘", " · ▝▀▘"];
    const LOW_2: Art = &["  ▄▟█▙▄", "▝▀██▄██▀▘", " ✢ ▝▀▘"];
    const LOW_3: Art = &["  ▄▟█▙▄", "▝▀██▄██▀▘", " ✶ ▝▀▘"];
    const FAR_1: Art = &["· ▄▟█▙▄", "▝▀██▄██▀▘", "   ▝▀▘"];
    const FAR_2: Art = &["✢ ▄▟█▙▄", "▝▀██▄██▀▘", "   ▝▀▘"];
    const FAR_3: Art = &["✶ ▄▟█▙▄", "▝▀██▄██▀▘", "   ▝▀▘"];
    const NEAR_1: Art = &["  ▄▟█▙▄", "▝▀██▄██▀▘", "   ▝▀▘ ·"];
    const NEAR_2: Art = &["  ▄▟█▙▄", "▝▀██▄██▀▘", "   ▝▀▘ ✢"];
    const NEAR_3: Art = &["  ▄▟█▙▄", "▝▀██▄██▀▘", "   ▝▀▘ ✶"];
    // The facet: half a cell and a whole one to each side, and stood tall.
    const FACET_HALF_LEFT: Art = &["  ▄▟█▙▄", "▝▀█▙▟██▀▘", "   ▝▀▘"];
    const FACET_LEFT: Art = &["  ▄▟█▙▄", "▝▀█▄███▀▘", "   ▝▀▘"];
    const FACET_HALF_RIGHT: Art = &["  ▄▟█▙▄", "▝▀██▙▟█▀▘", "   ▝▀▘"];
    const FACET_RIGHT: Art = &["  ▄▟█▙▄", "▝▀███▄█▀▘", "   ▝▀▘"];
    const FACET_TALL: Art = &["  ▄▟█▙▄", "▝▀██▂██▀▘", "   ▝▀▘"];
    // The whole stone, half a cell off.
    const DIPPED: Art = &["   ▗▄▖", "▗▄██▀██▄▖", "  ▀▜█▛▀"];
    const DIPPED_LEFT: Art = &["   ▄▄", "▄▟█▛▜█▙▄", " ▝▀██▀▘"];
    const DIPPED_RIGHT: Art = &["    ▄▄", " ▄▟█▛▜█▙▄", "  ▝▀██▀▘"];
    const LEANT_LEFT: Art = &[" ▗▄██▄▖", "▀▜█▙▟█▛▀", "   ▀▀"];
    const LEANT_RIGHT: Art = &["  ▗▄██▄▖", " ▀▜█▙▟█▛▀", "    ▀▀"];
    // The stone turned away: narrower, thin, and edge-on — its facet out of
    // sight from the moment it thins.
    const NARROW: Art = &["  ▗▟█▙▖", " ▝▜█▄█▛▘", "   ▝▀▘"];
    const THIN: Art = &["   ▗█▖", "   ▜█▛", "    ▀"];
    const EDGE_ON: Art = &["    █", "    █", "    ▀"];
    // The stone sunk below the floor of its block: half down, and down to
    // its tip — a sun on the horizon.
    const HALF_SET: Art = &["", REST[0], REST[1]];
    const SET_LOW: Art = &["", "", REST[0]];

    /// A spark opening and closing through its three stills.
    macro_rules! twinkle {
        ($one:ident, $two:ident, $three:ident) => {
            clip![
                $one for SPARK_MS, $two for SPARK_MS, $three for SPARK_OPEN_MS,
                $two for SPARK_MS, $one for SPARK_MS,
            ]
        };
    }

    const TWINKLE_HIGH: Clip = twinkle!(HIGH_1, HIGH_2, HIGH_3);
    const TWINKLE_LOW: Clip = twinkle!(LOW_1, LOW_2, LOW_3);
    const TWINKLE_FAR: Clip = twinkle!(FAR_1, FAR_2, FAR_3);
    const TWINKLE_NEAR: Clip = twinkle!(NEAR_1, NEAR_2, NEAR_3);
    const TWINKLE_BOTH: Clip = clip![
        HIGH_1 for SPARK_MS, HIGH_2 for SPARK_MS, HIGH_3 for SPARK_OPEN_MS,
        HIGH_2 for SPARK_MS, HIGH_1 for SPARK_MS,
        REST for 160,
        LOW_1 for SPARK_MS, LOW_2 for SPARK_MS, LOW_3 for SPARK_OPEN_MS,
        LOW_2 for SPARK_MS, LOW_1 for SPARK_MS,
    ];
    /// A spark at each corner in turn, round the stone.
    const SPARKLE_ROUND: Clip = clip![
        HIGH_2 for 60, HIGH_3 for 90, HIGH_2 for 60,
        NEAR_2 for 60, NEAR_3 for 90, NEAR_2 for 60,
        LOW_2 for 60, LOW_3 for 90, LOW_2 for 60,
        FAR_2 for 60, FAR_3 for 90, FAR_2 for 60,
    ];
    /// The sweep, with the high spark opening as the light passes it —
    /// open wide as the band's crest reaches the stone's top corner, two
    /// thirds of the way across.
    const SWEEP_SPARK: Clip = lit_clip![
        REST for 400,
        HIGH_1 for SPARK_MS, HIGH_2 for SPARK_MS, HIGH_3 for SPARK_OPEN_MS,
        HIGH_2 for SPARK_MS, HIGH_1 for SPARK_MS,
        REST for 100,
    ];
    const TURN_FACET: Clip = clip![
        FACET_HALF_LEFT for 90, FACET_LEFT for 150, FACET_HALF_LEFT for 90,
        REST for 110,
        FACET_HALF_RIGHT for 90, FACET_RIGHT for 150, FACET_HALF_RIGHT for 90,
    ];
    const GLEAM: Clip = clip![FACET_TALL for 480];
    lights!();
    /// The gem's own way with light: a flash to full strength, dark, and a
    /// flash again — a cut stone catching it, colour only.
    const FLASH: Clip = glowing![
        50 for 40, 100 for 70, 50 for 40, 0 for 110, 50 for 40, 100 for 70, 50 for 40,
    ];
    const PULSE: Clip = clip![FACET_TALL for 140, REST for 100, FACET_TALL for 140];
    bob!();
    wiggle!();
    dance!();
    /// A slow rock from side to side.
    const ROCK: Clip = clip![LEANT_LEFT for 260, REST for 80, LEANT_RIGHT for 260];
    /// A spin: round to edge-on and back the way it went.
    const SPIN: Clip = clip![
        NARROW for 90, THIN for 80, EDGE_ON for 70, THIN for 80, NARROW for 90,
    ];
    /// A float: it hangs half a cell low, rises, and hangs there again — a
    /// slow bob, the way a stone in the air would.
    const FLOAT: Clip = clip![DIPPED for 300, REST for PHRASE_REST_MS, DIPPED for 300];
    /// It sets like a sun — half down, down to its tip — and rises glowing,
    /// the glow fading once it is whole again.
    const SET: Clip = Clip {
        steps: &[
            Step {
                art: HALF_SET,
                ms: 140,
                glow: 0,
            },
            Step {
                art: SET_LOW,
                ms: 420,
                glow: 0,
            },
            Step {
                art: HALF_SET,
                ms: 140,
                glow: 30,
            },
            Step {
                art: REST,
                ms: 100,
                glow: 44,
            },
            Step {
                art: REST,
                ms: 100,
                glow: 22,
            },
        ],
        band: None,
    };

    // Asleep: the stone stops floating and settles half a cell low — a `z`
    // in the block's top corner, then a `Z`.
    const SNORE: Art = &["   ▗▄▖  z", DIPPED[1], DIPPED[2]];
    const SNORE_LOUD: Art = &["   ▗▄▖  Z", DIPPED[1], DIPPED[2]];
    breath!(DIPPED, SNORE, SNORE_LOUD);
    /// Nodding off with no eyes to close: it settles, a last light fading
    /// out of it — and sleeps dark, as still as the rest.
    const NOD_OFF: Clip = glow_clip![
        DIPPED at 30 for SETTLE_MS, DIPPED at 20 for SETTLE_MS, DIPPED at 10 for SETTLE_MS,
    ];
    /// Woken with a start: a `!` beside it and it lights up where it lies,
    /// then it is up in a flash that is still fading as the start wears
    /// off.
    const FLINCH: Art = &["   ▗▄▖  !", DIPPED[1], DIPPED[2]];
    const STARTLED: Art = &["  ▄▟█▙▄ !", "▝▀██▄██▀▘", "   ▝▀▘"];
    const JOLT: Clip = glow_clip![
        FLINCH at 50 for JOLT_OPEN_MS, STARTLED at 100 for JOLT_MS, REST at 40 for JOLT_AFTER_MS,
    ];
    /// Day breaks: its light comes up where it lies, it rises in a glow
    /// that fades once it is afloat again, and a spark opens at its corner.
    const WAKE_UP: Clip = glow_clip![
        DIPPED at 40 for STIR_MS, REST at 54 for RISE_MS, REST at 26 for RISE_MS,
        REST at 0 for PHRASE_REST_MS,
        HIGH_1 at 0 for SPARK_MS, HIGH_2 at 0 for SPARK_MS, HIGH_3 at 0 for SPARK_OPEN_MS,
        HIGH_2 at 0 for SPARK_MS, HIGH_1 at 0 for SPARK_MS,
    ];
    const NAP: Nap = Nap {
        nod_off: &NOD_OFF,
        breath: &BREATH,
        wake_up: &WAKE_UP,
        jolt: &JOLT,
        caught: &JOLT,
    };

    /// A **glow**, the gem's own: the light swells through the whole stone
    /// by degrees and fades the same way, a breath of light. No other
    /// mascot glows once it has arrived (`docs/screen/mascot-animation.md`
    /// *Light*).
    const GLOW: Clip = glowing![
        10 for GLOW_STEP_MS, 20 for GLOW_STEP_MS, 32 for GLOW_STEP_MS,
        44 for GLOW_STEP_MS, 56 for GLOW_STEP_MS, 66 for GLOW_STEP_MS,
        56 for GLOW_STEP_MS, 44 for GLOW_STEP_MS, 32 for GLOW_STEP_MS,
        20 for GLOW_STEP_MS, 10 for GLOW_STEP_MS,
    ];
    /// A **brighter glow**: the glow, swelling higher and held a moment at
    /// its height before it fades.
    const BRIGHT_GLOW: Clip = glowing![
        12 for GLOW_STEP_MS, 26 for GLOW_STEP_MS, 42 for GLOW_STEP_MS,
        58 for GLOW_STEP_MS, 72 for GLOW_STEP_MS, 84 for GLOW_STEP_MS,
        90 for 220,
        84 for GLOW_STEP_MS, 72 for GLOW_STEP_MS, 58 for GLOW_STEP_MS,
        42 for GLOW_STEP_MS, 26 for GLOW_STEP_MS, 12 for GLOW_STEP_MS,
    ];
    /// A double spin, like a coin settling: round once, quick, and again,
    /// slower.
    const DOUBLE_SPIN: Clip = clip![
        NARROW for 60, THIN for 50, EDGE_ON for 45, THIN for 50, NARROW for 60, REST for 60,
        NARROW for 80, THIN for 90, EDGE_ON for 100, THIN for 110, NARROW for 130,
    ];
    /// A prism: its facet turns through the light, glowing where it catches
    /// it — to one side, and the other.
    const PRISM: Clip = glow_clip![
        FACET_HALF_LEFT at 20 for 90, FACET_LEFT at 45 for 150, FACET_HALF_LEFT at 20 for 90,
        REST at 0 for 110, FACET_HALF_RIGHT at 20 for 90, FACET_RIGHT at 45 for 150,
        FACET_HALF_RIGHT at 20 for 90,
    ];
    /// A spin that throws off a spark: edge-on and back, and a spark opens
    /// and closes high on its right.
    const SPIN_AND_SPARK: Clip = clip![
        NARROW for 90, THIN for 80, EDGE_ON for 70, THIN for 80, NARROW for 90, HIGH_1 for 60,
        HIGH_2 for 60, HIGH_3 for 130, HIGH_2 for 60, HIGH_1 for 60,
    ];
    /// A pulse in a glow: its facet beats tall twice, glowing each time.
    const PULSE_GLOWING: Clip = glow_clip![
        FACET_TALL at 45 for 140, REST at 0 for 100, FACET_TALL at 60 for 160, REST at 20 for 90,
    ];
    /// A shiver: half a cell either way, quick, four times.
    const SHIVER: Clip = clip![
        LEANT_LEFT for 50, LEANT_RIGHT for 50, LEANT_LEFT for 50, LEANT_RIGHT for 50,
        LEANT_LEFT for 50, LEANT_RIGHT for 50, LEANT_LEFT for 50, LEANT_RIGHT for 50,
    ];

    /// Its entrance: it **falls like a star**. A spark streaks down from
    /// the top corner of its block to its middle, where the stone will
    /// stand, a speck trailing it, and bursts into the stone in a flash,
    /// sparks open at the four corners its twinkles open at. They dim to
    /// specks and go, the light fades, and its facet gleams.
    const STAR_1: Art = &["        ·", "", ""];
    const STAR_2: Art = &["       ✢·", "", ""];
    const STAR_3: Art = &["      ✶·", "", ""];
    const STAR_4: Art = &["", "     ✶·", ""];
    const STAR_5: Art = &["", "    ✶", ""];
    const STARBURST: Art = &["✢ ▄▟█▙▄ ✢", REST[1], " ✢ ▝▀▘ ✢"];
    const STARBURST_FADING: Art = &["· ▄▟█▙▄ ·", REST[1], " · ▝▀▘ ·"];
    const ENTRANCE: Clip = glow_clip![
        STAR_1 at 0 for 100, STAR_2 at 0 for 90, STAR_3 at 0 for 90, STAR_4 at 0 for 90,
        STAR_5 at 0 for 80,
        STARBURST at 100 for 160, STARBURST_FADING at 75 for 140,
        REST at 50 for 130, REST at 25 for 130, FACET_TALL at 0 for 120,
    ];

    // Its big moves (`docs/screen/mascot-animation.md` *Big moves*): each
    // drawn to its entrance's rule, not the frame rule, and dealt once a round.

    // The spark shooting off, a speck trailing it, and gone.
    const SHOOTING_1: Art = &["     ✶", "    ·", ""];
    const SHOOTING_2: Art = &["       ✶", "      ·", ""];
    const GONE: Art = &["", "", ""];
    /// A **shooting star**: it spins down into a spark, brightening, and
    /// shoots off up and out of its block; gone a moment, it falls back down
    /// as a star and bursts into the stone — its entrance, from the star on.
    const SHOOTING_STAR: Clip = glow_clip![
        REST at 45 for 70, NARROW at 65 for 55, THIN at 80 for 55, EDGE_ON at 100 for 60,
        STAR_5 at 0 for 80, SHOOTING_1 at 0 for 70, SHOOTING_2 at 0 for 70, STAR_1 at 0 for 70,
        GONE at 0 for 200, STAR_1 at 0 for 100, STAR_2 at 0 for 90, STAR_3 at 0 for 90,
        STAR_4 at 0 for 90, STAR_5 at 0 for 80, STARBURST at 100 for 160,
        STARBURST_FADING at 75 for 140, REST at 50 for 130, REST at 25 for 130,
        FACET_TALL at 0 for 120,
    ];

    // The stone white-hot, every cell of it.
    const WHITE_HOT: Art = &["  ▓▓▓▓▓", "▓▓▓▓▓▓▓▓▓", "   ▓▓▓"];
    /// **White-hot**: it heats up until it glows white, then cools, sparks
    /// flying off its corners one after another as it dims.
    const WHITE_HEAT: Clip = glow_clip![
        REST at 30 for 90, REST at 60 for 90, REST at 85 for 90, WHITE_HOT at 100 for 180,
        HIGH_3 at 100 for 130, LOW_3 at 90 for 130, FAR_3 at 78 for 130, NEAR_3 at 66 for 130,
        HIGH_1 at 54 for 130, REST at 42 for 150, REST at 28 for 150, REST at 14 for 150,
    ];

    // Crumbling from the top, each named for the half-rows gone, and the
    // speck it comes to.
    const CRUMBLING_1: Art = &["  ▄▄▄▄▄", REST[1], REST[2]];
    const CRUMBLING_2: Art = &["", REST[1], REST[2]];
    const CRUMBLING_3: Art = &["", "  ▄▄▄▄▄", REST[2]];
    const CRUMBLING_4: Art = &["", "", REST[2]];
    const CRUMBLED: Art = &["", "", "    ·"];
    /// **Regrows** like a crystal: it crumbles away from the top, down to a
    /// speck, and grows back up from its point, layer by layer, in a glow.
    const REGROW: Clip = glow_clip![
        CRUMBLING_1 at 20 for 90, CRUMBLING_2 at 40 for 90, CRUMBLING_3 at 20 for 90,
        CRUMBLING_4 at 40 for 90, CRUMBLED at 0 for 100, GONE at 0 for 140, GONE at 45 for 130,
        CRUMBLING_4 at 15 for 130, CRUMBLING_3 at 45 for 130, CRUMBLING_2 at 15 for 130,
        CRUMBLING_1 at 45 for 130, REST at 60 for 130, FACET_TALL at 35 for 130, REST at 10 for 140,
    ];

    // The spark dimming, and dying to a speck.
    const SPARK_DIMMING: Art = &["", "    ✢", ""];
    const SPARK_DYING: Art = &["", "    ·", ""];
    /// **Spins into a spark**: it spins down to a spark that flares and goes
    /// out; and it spins back out of it, glowing brighter, in a flash.
    const INTO_A_SPARK: Clip = glow_clip![
        NARROW at 0 for 60, THIN at 0 for 55, EDGE_ON at 0 for 55, STAR_5 at 0 for 100,
        SPARK_DIMMING at 0 for 90, SPARK_DYING at 0 for 90, GONE at 0 for 120, EDGE_ON at 30 for 80,
        THIN at 40 for 80, NARROW at 50 for 90, REST at 60 for 90, NARROW at 66 for 70,
        THIN at 72 for 60, EDGE_ON at 78 for 60, THIN at 84 for 60, NARROW at 90 for 70,
        REST at 100 for 110, REST at 60 for 90, REST at 30 for 80, REST at 12 for 110,
    ];

    pub(super) const MOTIONS: Motions = Motions {
        greeting: [&SWEEP_SPARK, &TWINKLE_LOW, &TWINKLE_HIGH],
        rests: 8,
        entrance: &ENTRANCE,
        big_moves: &[&SHOOTING_STAR, &WHITE_HEAT, &REGROW, &INTO_A_SPARK],
        gaze: [FACET_LEFT, FACET_RIGHT],
        watch_blink: None,
        nap: NAP,
        deck: &[
            card(
                4,
                &[&TWINKLE_HIGH, &TWINKLE_LOW, &TWINKLE_FAR, &TWINKLE_NEAR],
            ),
            card(2, &[&TWINKLE_BOTH, &SPARKLE_ROUND]),
            card(3, &[&TURN_FACET, &PRISM, &TURN_FACET]),
            card(2, &[&BOB, &FLOAT]),
            card(2, &[&SPIN, &SPIN_AND_SPARK]),
            card(1, &[&SET]),
            card(2, &[&SWEEP_SPARK]),
            card(2, &[&GLOW, &BRIGHT_GLOW]),
            card(2, &[&GLINT_LEFT, &GLINT_RIGHT]),
            card(1, &[&GLITTER]),
            card(1, &[&FLASH]),
            card(1, &[&GLEAM]),
            card(2, &[&PULSE, &PULSE_GLOWING]),
            card(2, &[&WIGGLE, &SHIVER]),
            card(1, &[&DANCE]),
            card(1, &[&ROCK]),
            card(1, &[&DOUBLE_SPIN]),
        ],
    };

    packed!();
}

/// How long the mascot keeps its eyes on the composer after a keystroke —
/// long enough to wait out a pause to think, short enough that a draft left
/// alone gives the mascot back to itself (`docs/screen/mascot-animation.md`).
pub const MASCOT_WATCH_LINGER: Duration = Duration::from_millis(WATCH_LINGER_MS);
const WATCH_LINGER_MS: u64 = 4_000;

/// While it watches, the mascot blinks once in every window of this many
/// milliseconds — the pace of something reading — no sooner than
/// [`WATCH_BLINK_FIRST_MS`] into it, so the eyes turning to the text is
/// what a watch opens on.
const WATCH_BLINK_EVERY_MS: u64 = 3_200;
const WATCH_BLINK_FIRST_MS: u64 = 900;

/// What tells the watch's blinks from the timeline's draws under one seed.
const WATCH: u64 = 0x2545_F491_4F6C_DD1D;

/// How long a mascot left alone stays up before it can nod off, in
/// milliseconds — three quarters of a minute: long enough that one asleep
/// was plainly left, short enough to be seen.
const NAP_AFTER_MS: u64 = 45_000;
/// How much later than that a nap may begin: its start is drawn from the
/// quarter of a minute after it.
const NAP_AFTER_SPREAD_MS: u64 = 15_000;
/// One **stretch** of being left alone — two minutes, with one nap in it,
/// begun [`NAP_AFTER_MS`] to a minute in and over before the stretch is.
const NAP_STRETCH_MS: u64 = 120_000;
/// How many breaths a nap lasts: this many, and up to
/// [`NAP_BREATHS_SPREAD`] more — about three quarters of a minute.
const NAP_BREATHS: u64 = 9;
const NAP_BREATHS_SPREAD: u64 = 4;
/// How many naps end by themselves. The one after them — five minutes into
/// being left alone — lasts until the user is back.
const CAT_NAPS: u64 = 2;

/// What tells a nap's draws from the timeline's under one seed.
const NAP: u64 = 0x9FB2_1C65_1E98_DF25;

/// One nap on the mascot's clock: when it nods off, and when it is on its
/// feet again — `None` for the sleep that lasts until it is woken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sleep {
    from: u64,
    until: Option<u64>,
}

/// Since when a mascot has been **left to itself**, on its clock — two
/// moments, which a key that types nothing tells apart: it puts the nap
/// off and leaves the move under way alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Alone {
    /// Since when its moves are its own: nothing it plays began before
    /// this.
    up: u64,
    /// Since the last sign of anyone, which its naps are counted from.
    since: u64,
}

#[cfg(test)]
impl Alone {
    /// Left to itself, and untouched, since `since`.
    const fn from(since: u64) -> Self {
        Self { up: since, since }
    }
}

/// What a mascot left alone is doing at an instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Idle {
    /// Up, playing the moves its timeline deals: from `from` — when it was
    /// last disturbed, or a breath after it woke — until `until`, when it
    /// nods off.
    Up { from: u64, until: u64 },
    /// Napping.
    Asleep(Sleep),
}

/// Which way the banner mascot looks to see what the user is typing — where
/// the caret is **from where the mascot stands** (`docs/screen/mascot-animation.md`
/// *Watching the user type*).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gaze {
    /// The caret is off to its left.
    Left,
    /// The caret is under it — the eyes straight ahead.
    Ahead,
    /// The caret is past it, to its right: where a line runs, and where the
    /// rest of the screen is.
    Right,
}

impl Gaze {
    /// The gaze of a mascot standing over the screen columns `stands`
    /// toward a caret in screen column `caret`.
    ///
    /// A line is typed left to right, so a caret past the mascot's middle
    /// has the text's growing end — and, for a mascot at the screen's left
    /// edge, everything else on screen — to its **right**. A caret that has
    /// not reached its middle is still under it: it looks straight
    /// **ahead**. It looks **left** only at a caret short of the columns it
    /// stands over, which a mascot at the screen's edge never sees: reading
    /// the caret by the third of the composer it sat in had it staring at
    /// that edge, at nothing, through every short message.
    #[must_use]
    pub fn toward(caret: usize, stands: std::ops::Range<usize>) -> Self {
        let middle = stands.start + stands.end.saturating_sub(stands.start) / 2;
        if caret < stands.start {
            Self::Left
        } else if caret > middle {
            Self::Right
        } else {
            Self::Ahead
        }
    }
}

/// A run of typing the banner mascot is watching, on its clock: from the
/// moment its eyes turn to the text — the first keystroke, or the end of
/// the start that keystroke gave it — to the moment it looks away,
/// [`MASCOT_WATCH_LINGER`] after the last one, or at once when the
/// composer is emptied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Watch {
    began: u64,
    until: u64,
}

/// A **start**: a sign of the user that found the mascot napping, on its
/// clock — when, and where in its nap, which is what the start it gives
/// plays from ([`Mascot::start`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Woke {
    at: u64,
    /// Whether it was still **nodding off** — its eyes closing, the four
    /// that droop on their feet not yet down — rather than sound asleep.
    nodding: bool,
}

/// What the banner mascot has seen of the user, on its clock — the little
/// it needs to be **company**: to watch what is typed, to stay up while
/// someone is there, to nap once left alone, and to start awake when they
/// are back (`docs/screen/mascot-animation.md` *The nap*). Kept by
/// [`App::set_mascot_clock`] from what each frame finds; everything the
/// mascot does with it is still a pure function of the clock.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Company {
    /// The run of typing it is watching, or last watched.
    watch: Option<Watch>,
    /// When the user last gave a sign of being there — a key, a paste —
    /// which is what a nap is counted from. Zero until the first: a mascot
    /// nobody has touched has been alone since its banner appeared.
    last: u64,
    /// The last sign of the user that found it napping: the start it gives
    /// plays from here.
    woke: Option<Woke>,
    /// Since when its timeline has been its own to play, by the signs of
    /// the user that gave it nothing to look at: a key that types nothing
    /// leaves this where it was, so the move under way plays on.
    up: u64,
}

/// Which band of light crosses the mascot ([`MascotShine`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShineBand {
    /// The broad sweep the greeting opens on: a wide, soft light passing
    /// over the whole mascot from the left.
    Sweep,
    /// A glint — a narrow, quick catch of the light — entering from the
    /// left.
    GlintFromLeft,
    /// A glint entering from the right.
    GlintFromRight,
    /// Glitter: no band at all — scattered cells twinkle, a different
    /// scatter at each of [`MASCOT_GLITTER_STEPS`] steps.
    Glitter,
}

/// How many steps a glitter twinkles through, each a different scatter of
/// lit cells — `progress` of the way through it is step
/// `progress × MASCOT_GLITTER_STEPS`.
pub const MASCOT_GLITTER_STEPS: u32 = 9;

/// A band of light partway across the mascot. How it falls on each cell is
/// `ui::header`'s to draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MascotShine {
    /// Which band.
    pub band: ShineBand,
    /// How far across it is, `0.0..1.0`, from the side it entered on.
    pub progress: f32,
}

/// What a mascot looks like at one instant: the rows to draw, and the light
/// on them — a band crossing, a glow. `ui::header` turns one into banner
/// rows; [`MascotPose::rest`] is the pose every banner outside the live one
/// wears — the one committed to scrollback, the Ctrl+O transcript's, an
/// export's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MascotPose {
    /// The art's rows — the rest art's own count, none wider than
    /// [`Mascot::art_width`], so a pose never moves the banner's metadata
    /// column or its height.
    pub art: [&'static str; 3],
    /// A band of light crossing the art — `None` when none is, which is
    /// nearly always.
    pub shine: Option<MascotShine>,
    /// How brightly the whole mascot glows, in percent of the light's full
    /// strength — `0` but for the length of a glow or a flash.
    pub glow: u8,
}

impl MascotPose {
    /// `mascot` standing still: its catalog art, unlit.
    #[must_use]
    pub const fn rest(mascot: Mascot) -> Self {
        let art = mascot.art();
        Self {
            art: [art[0], art[1], art[2]],
            shine: None,
            glow: 0,
        }
    }
}

/// Whole milliseconds of `clock`, saturating — the timeline's resolution.
fn millis(clock: Duration) -> u64 {
    u64::try_from(clock.as_millis()).unwrap_or(u64::MAX)
}

/// The timeline slot `ms` falls in: the greeting's three, then one per beat.
fn slot_at(ms: u64) -> u64 {
    if ms >= MASCOT_GREETING_MS {
        return 3 + (ms - MASCOT_GREETING_MS) / BEAT_MS;
    }
    // The last greeting slot that has begun.
    GREETING_SLOTS
        .iter()
        .rposition(|&start| ms >= start)
        .map_or(0, |slot| slot as u64)
}

/// The millisecond `slot` begins at.
fn slot_start(slot: u64) -> u64 {
    usize::try_from(slot)
        .ok()
        .and_then(|slot| GREETING_SLOTS.get(slot).copied())
        .unwrap_or_else(|| {
            MASCOT_GREETING_MS.saturating_add(slot.saturating_sub(3).saturating_mul(BEAT_MS))
        })
}

/// The lot `seed` draws for `beat` — `SplitMix64`'s finalizer over the pair,
/// so neighbouring beats and neighbouring seeds share nothing. A beat draws
/// its clip's start from it, and a round its deal: each draw of a deal is
/// the lot of the draw before.
const fn lot(seed: u64, beat: u64) -> u64 {
    let mut z = seed.wrapping_add(beat.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Mascot {
    /// Everything this mascot does (`docs/screen/mascot-animation.md`), as the
    /// timeline reads it: the integer tables its moves were folded into
    /// ([`packed`]).
    fn table(self) -> Table {
        match self {
            Self::Crest => crest::TABLE.table(),
            Self::Bloom => bloom::TABLE.table(),
            Self::Sprout => sprout::TABLE.table(),
            Self::Twin => twin::TABLE.table(),
            Self::Skiter => skiter::TABLE.table(),
            Self::Gem => gem::TABLE.table(),
        }
    }

    /// Everything this mascot does, **as written** — the tables the ones
    /// above are folded from, which only the tests read.
    #[cfg(test)]
    const fn motions(self) -> &'static Motions {
        match self {
            Self::Crest => &crest::MOTIONS,
            Self::Bloom => &bloom::MOTIONS,
            Self::Sprout => &sprout::MOTIONS,
            Self::Twin => &twin::MOTIONS,
            Self::Skiter => &skiter::MOTIONS,
            Self::Gem => &gem::MOTIONS,
        }
    }

    /// What tells this mascot's timeline from another's under the same seed
    /// — its place in the catalog, spread across the word.
    const fn salt(self) -> u64 {
        (self as u64 + 1).wrapping_mul(0xD6E8_FEB8_6659_FD93)
    }

    /// Every frame the animation can draw besides the rest art, each once —
    /// its moves' and its nap's: the catalog the tests hold to the art's own
    /// rules (three rows, no wider than the art, single-width glyphs) and to
    /// the animation's: one row redrawn, or the whole mascot moved. Read off
    /// the tables as written, so it is the tests' alone.
    #[cfg(test)]
    #[must_use]
    pub fn motion_frames(self) -> Vec<&'static [&'static str]> {
        let mut frames: Vec<Art> = Vec::new();
        let motions = self.motions();
        for step in motions
            .repertoire()
            .chain(motions.nap.clips())
            .flat_map(|clip| clip.steps)
        {
            if step.art != self.art() && !frames.contains(&step.art) {
                frames.push(step.art);
            }
        }
        frames
    }

    /// Every frame **only its nap** draws, each once — falling asleep, a
    /// breath, waking, the two starts — and no move of its own: read off
    /// the tables as written, like [`motion_frames`](Self::motion_frames).
    /// What tells a snore or a start from a move's own `!` (a sneeze, a
    /// double take, or a peekaboo's boo, which wears the start's face).
    #[cfg(test)]
    #[must_use]
    pub fn nap_only_frames(self) -> Vec<&'static [&'static str]> {
        let motions = self.motions();
        let moves: Vec<Art> = motions
            .clips()
            .flat_map(|clip| clip.steps)
            .map(|step| step.art)
            .collect();
        let mut frames: Vec<Art> = Vec::new();
        for step in motions.nap.clips().iter().flat_map(|clip| clip.steps) {
            if step.art != self.art() && !moves.contains(&step.art) && !frames.contains(&step.art) {
                frames.push(step.art);
            }
        }
        frames
    }

    /// Every still its entrance shows besides the rest art, each once, in
    /// the order it first shows them — read off the tables as written, like
    /// [`motion_frames`](Self::motion_frames), and held to the art's own
    /// rules but not to the frame rule (`docs/screen/mascot-animation.md`
    /// *The entrance*).
    #[cfg(test)]
    #[must_use]
    pub fn entrance_frames(self) -> Vec<&'static [&'static str]> {
        let mut frames: Vec<Art> = Vec::new();
        for step in self.motions().entrance.steps {
            if step.art != self.art() && !frames.contains(&step.art) {
                frames.push(step.art);
            }
        }
        frames
    }

    /// This mascot's big moves, each as the steps it plays — its still,
    /// how long it stays up, and how brightly the mascot glows meanwhile:
    /// read off the tables as written, like
    /// [`motion_frames`](Self::motion_frames), and held to the art's own
    /// rules and the entrance's, but not to the frame rule
    /// (`docs/screen/mascot-animation.md` *Big moves*).
    #[cfg(test)]
    #[must_use]
    pub fn big_moves(self) -> Vec<Vec<(&'static [&'static str], u64, u8)>> {
        self.motions()
            .big_moves
            .iter()
            .map(|clip| {
                clip.steps
                    .iter()
                    .map(|step| (step.art, step.ms, step.glow))
                    .collect()
            })
            .collect()
    }

    /// How long this mascot's entrance lasts, in milliseconds.
    #[cfg(test)]
    #[must_use]
    pub fn entrance_ms(self) -> u64 {
        self.table().entrance().len()
    }

    /// How long this mascot's entrance lasts.
    fn entrance_length(self) -> Duration {
        Duration::from_millis(self.table().entrance().len())
    }

    /// The clip that plays in `slot` of the timeline `seed`, and the
    /// millisecond it starts at — `None` for a beat the mascot stands still.
    ///
    /// The greeting's three slots are scripted. A beat plays the card its
    /// round deals it ([`Deck::dealt`]) — a round being the mascot's deck
    /// shuffled over the seed **and the mascot**, so no two mascots play one
    /// sequence (walking the `/mascot` list, each goes on from its greeting
    /// in an order of its own) — and starts it anywhere that leaves it whole
    /// inside the beat with [`BEAT_BREATH_MS`] to spare. No round deals two
    /// rests in a row, so the stillness is never longer than a beat and the
    /// two clips either side of it — about eight seconds — however the
    /// cards fall.
    fn cue(self, seed: u64, slot: u64) -> Option<(u64, Reel)> {
        let table = self.table();
        let Some(beat) = slot.checked_sub(3) else {
            let slot = usize::try_from(slot).ok()?;
            return Some((GREETING_STARTS[slot], table.greeting(slot)));
        };
        let seed = seed ^ self.salt();
        let deck = table.deck();
        let (round, at) = deck.round_at(beat);
        let (kind, nth) = deck.dealt(seed, round, at)?;
        let clip = table.played(seed, round, kind, nth)?;
        let room = BEAT_MS.saturating_sub(BEAT_BREATH_MS + clip.len());
        Some((
            slot_start(slot) + (lot(seed, beat) >> 32) % (room + 1),
            clip,
        ))
    }

    /// What this mascot looks like `clock` into the timeline `seed` plays —
    /// the rest art unless a clip is on at that instant.
    ///
    /// `clock` runs from the moment the banner first reached the screen, so
    /// the scripted greeting plays once, at launch; `seed` is the session's,
    /// so no two sessions keep the same rhythm. Pure and stateless: the pose
    /// at any instant costs the deal of one round — some forty cards —
    /// however long the session has idled.
    ///
    /// This is the mascot **kept awake** — its moves, and nothing of what
    /// being left alone or typed at does to it. The banner's own pose is
    /// [`App::banner_pose`], which naps and watches as well; the `/mascot`
    /// picker's preview is this.
    #[must_use]
    pub fn pose(self, seed: u64, clock: Duration) -> MascotPose {
        self.pose_between(seed, millis(clock), 0, u64::MAX)
    }

    /// What this mascot looks like `clock` after a banner that **makes an
    /// entrance** reached the screen (`docs/screen/mascot-animation.md`
    /// *The entrance*): its entrance, and then its timeline from the top —
    /// the greeting and the beats — as [`pose`](Self::pose) plays it, as
    /// much later as the entrance took. Kept awake, like `pose`: the
    /// `/mascot` picker's preview is this, and the banner's own is
    /// [`App::banner_pose`].
    #[must_use]
    pub fn entering_pose(self, seed: u64, clock: Duration) -> MascotPose {
        let entrance = self.table().entrance();
        entrance
            .pose_at(millis(clock))
            .unwrap_or_else(|| self.pose(seed, clock.saturating_sub(self.entrance_length())))
    }

    /// How long [`entering_pose`](Self::entering_pose) holds at `clock`:
    /// through the entrance, to the end of its step; from there, as
    /// [`pose_holds`](Self::pose_holds) says. Never zero.
    #[must_use]
    pub fn entering_holds(self, seed: u64, clock: Duration) -> Duration {
        let entrance = self.table().entrance();
        entrance.holds_at(millis(clock)).map_or_else(
            || self.pose_holds(seed, clock.saturating_sub(self.entrance_length())),
            |left| Duration::from_millis(left.max(1)),
        )
    }

    /// Whether the clip `cue` plays for a mascot that is up from `from`
    /// until `until`: begun no sooner than it was up — joining a move half
    /// way would be a move with no start — and over a breath before it
    /// nods off, so a nap never cuts one in two.
    fn plays(cue: (u64, Reel), from: u64, until: u64) -> bool {
        let (start, clip) = cue;
        start >= from && start.saturating_add(clip.len() + BEAT_BREATH_MS) <= until
    }

    /// The timeline's pose at `ms` for a mascot up from `from` until
    /// `until` ([`plays`](Self::plays)): it stands still through a clip the
    /// stretch does not hold whole. From zero with no end, the timeline
    /// itself.
    fn pose_between(self, seed: u64, ms: u64, from: u64, until: u64) -> MascotPose {
        self.cue(seed, slot_at(ms))
            .filter(|&cue| Self::plays(cue, from, until))
            .and_then(|(start, clip)| clip.pose_at(ms.checked_sub(start)?))
            .unwrap_or_else(|| MascotPose::rest(self))
    }

    /// The `n`th nap of this mascot left alone since `since`
    /// (`docs/screen/mascot-animation.md` *The nap*): begun [`NAP_AFTER_MS`] to a
    /// minute into its stretch of idleness and a drawn number of breaths
    /// long — both drawn from the session, the mascot, and the moment it
    /// was left, so it never nods off on the dot. The first [`CAT_NAPS`]
    /// end by themselves; the one after them has no end.
    fn nap(self, seed: u64, since: u64, n: u64) -> Sleep {
        let nap = self.table().nap();
        let draw = lot(seed ^ NAP ^ self.salt() ^ since.rotate_left(23), n);
        let from = since
            .saturating_add(n.saturating_mul(NAP_STRETCH_MS))
            .saturating_add(NAP_AFTER_MS + draw % (NAP_AFTER_SPREAD_MS + 1));
        let breaths = NAP_BREATHS + (draw >> 32) % (NAP_BREATHS_SPREAD + 1);
        let length = nap.nod_off.len() + breaths * nap.breath.len() + nap.wake_up.len();
        Sleep {
            from,
            until: (n < CAT_NAPS).then(|| from.saturating_add(length)),
        }
    }

    /// What this mascot is doing at `ms`, left to itself since `alone`:
    /// up, or napping. A stretch of idleness holds one nap, so this is the
    /// draw of two naps at most, however long it has been left.
    fn idle(self, seed: u64, alone: Alone, ms: u64) -> Idle {
        let since = alone.since;
        let n = (ms.saturating_sub(since) / NAP_STRETCH_MS).min(CAT_NAPS);
        let nap = self.nap(seed, since, n);
        // On its feet a breath before its timeline has it move again.
        let up_after = |sleep: Sleep| Some(sleep.until?.saturating_add(BEAT_BREATH_MS));
        if ms < nap.from {
            let from = n
                .checked_sub(1)
                .and_then(|before| up_after(self.nap(seed, since, before)))
                .unwrap_or(alone.up);
            return Idle::Up {
                from,
                until: nap.from,
            };
        }
        match (nap.until, up_after(nap)) {
            (Some(until), Some(from)) if ms >= until => Idle::Up {
                from,
                until: self.nap(seed, since, n + 1).from,
            },
            _ => Idle::Asleep(nap),
        }
    }

    /// The clip of its nap a sleeping mascot is in at `ms`, and how far
    /// into it: nodding off, a breath of however many it has taken, or —
    /// when the nap has an end — waking for it.
    fn sleeping(self, sleep: Sleep, ms: u64) -> (Reel, u64) {
        let nap = self.table().nap();
        let into = ms.saturating_sub(sleep.from);
        let Some(asleep) = into.checked_sub(nap.nod_off.len()) else {
            return (nap.nod_off, into);
        };
        match sleep
            .until
            .map(|until| until.saturating_sub(nap.wake_up.len()))
        {
            Some(waking) if ms >= waking => (nap.wake_up, ms - waking),
            _ => (nap.breath, asleep % nap.breath.len().max(1)),
        }
    }

    /// This mascot's pose at `ms`, **left to itself** since `alone`: its
    /// timeline while it is up, its nap once it has nodded off.
    fn idle_pose(self, seed: u64, ms: u64, alone: Alone) -> MascotPose {
        match self.idle(seed, alone, ms) {
            Idle::Up { from, until } => self.pose_between(seed, ms, from, until),
            Idle::Asleep(sleep) => {
                let (clip, at) = self.sleeping(sleep, ms);
                clip.pose_at(at).unwrap_or_else(|| MascotPose::rest(self))
            }
        }
    }

    /// How long [`idle_pose`](Self::idle_pose) holds at `ms`, in
    /// milliseconds: asleep, to the end of the step of its nap it is in —
    /// a breath is three, of one cell each — so a sleeping mascot costs a
    /// frame a second and nothing between.
    fn idle_holds(self, seed: u64, ms: u64, alone: Alone) -> u64 {
        match self.idle(seed, alone, ms) {
            Idle::Up { from, until } => self.holds_between(seed, ms, from, until),
            Idle::Asleep(sleep) => {
                let (clip, at) = self.sleeping(sleep, ms);
                clip.holds_at(at).unwrap_or(1)
            }
        }
    }

    /// The blink the mascot gives in window `window` of `watch` — every
    /// [`WATCH_BLINK_EVERY_MS`] from the watch's first keystroke, at an
    /// offset the seed draws — and the millisecond it starts at. `None` for
    /// the gem, which has no eyes to blink.
    fn watch_blink(self, seed: u64, watch: Watch, window: u64) -> Option<(u64, Reel)> {
        let blink = self.table().watch_blink()?;
        let room = WATCH_BLINK_EVERY_MS.saturating_sub(WATCH_BLINK_FIRST_MS + blink.len());
        let start = watch.began
            + window * WATCH_BLINK_EVERY_MS
            + WATCH_BLINK_FIRST_MS
            + lot(seed ^ WATCH ^ self.salt(), window) % (room + 1);
        Some((start, blink))
    }

    /// The mascot **watching** at `ms`: its eyes turned the way `gaze`
    /// says the caret lies (the gem's facet slid toward it), but for a
    /// blink now and then.
    fn watching(self, seed: u64, ms: u64, watch: Watch, gaze: Gaze) -> MascotPose {
        let window = ms.saturating_sub(watch.began) / WATCH_BLINK_EVERY_MS;
        if let Some(pose) = self
            .watch_blink(seed, watch, window)
            .and_then(|(start, blink)| blink.pose_at(ms.checked_sub(start)?))
        {
            return pose;
        }
        let [left, right] = self.table().gaze();
        let rest = MascotPose::rest(self);
        let art = match gaze {
            Gaze::Left => left,
            Gaze::Ahead => rest.art,
            Gaze::Right => right,
        };
        MascotPose { art, ..rest }
    }

    /// The clip a start plays: from where it lies for one found sound
    /// asleep, from where it stands for one caught nodding off — a start
    /// never takes a mascot **down**.
    fn start(self, woke: Woke) -> Reel {
        let nap = self.table().nap();
        if woke.nodding { nap.caught } else { nap.jolt }
    }

    /// Since when this mascot has been left to itself, by what it has
    /// seen of the user. Its **timeline** plays from the end of its watch
    /// or of the start a key gave it — or from the key that last started
    /// it over ([`Company::up`]); its next **nap** is counted from the
    /// last sign of anyone, which is never sooner.
    fn alone(self, company: Company) -> Alone {
        let watched = company.watch.map_or(0, |watch| watch.until);
        let started = company
            .woke
            .map_or(0, |woke| woke.at.saturating_add(self.start(woke).len()));
        let up = company.up.max(watched).max(started);
        Alone {
            up,
            since: company.last.max(up),
        }
    }

    /// Whether this mascot, left to itself, has a move **under way** at
    /// `ms`: begun, and not yet over.
    fn moving(self, seed: u64, ms: u64, company: Company) -> bool {
        let Idle::Up { from, until } = self.idle(seed, self.alone(company), ms) else {
            return false;
        };
        self.cue(seed, slot_at(ms))
            .filter(|&cue| Self::plays(cue, from, until))
            .is_some_and(|(start, clip)| ms >= start && ms - start < clip.len())
    }

    /// The start a key gave it, while it lasts: the clip, and how far into
    /// it `ms` is.
    fn jolting(self, company: Company, ms: u64) -> Option<(Reel, u64)> {
        let woke = company.woke?;
        let start = self.start(woke);
        let at = ms.checked_sub(woke.at)?;
        (at < start.len()).then_some((start, at))
    }

    /// The start a sign of the user at `ms` gives this mascot, when it
    /// finds it **napping** — nodding off, or sound asleep. One that is up,
    /// already stirring by itself, watching, or mid-start is not surprised.
    fn startled(self, seed: u64, ms: u64, company: Company) -> Option<Woke> {
        if self.jolting(company, ms).is_some()
            || company.watch.is_some_and(|watch| ms < watch.until)
        {
            return None;
        }
        let Idle::Asleep(sleep) = self.idle(seed, self.alone(company), ms) else {
            return None;
        };
        let nap = self.table().nap();
        let stirring = sleep
            .until
            .is_some_and(|until| ms >= until.saturating_sub(nap.wake_up.len()));
        (!stirring).then(|| Woke {
            at: ms,
            nodding: ms.saturating_sub(sleep.from) < nap.nod_off.len(),
        })
    }

    /// This mascot's pose `clock` into the timeline `seed`, **in company**:
    /// the start a key just gave it; else its eyes on the caret while it
    /// watches; else what it does left to itself since
    /// [`alone`](Self::alone) — its moves, and its naps.
    fn company_pose(self, seed: u64, clock: Duration, company: Company, gaze: Gaze) -> MascotPose {
        let ms = millis(clock);
        if let Some((jolt, at)) = self.jolting(company, ms) {
            return jolt.pose_at(at).unwrap_or_else(|| MascotPose::rest(self));
        }
        match company.watch {
            Some(watch) if ms < watch.until => self.watching(seed, ms, watch, gaze),
            _ => self.idle_pose(seed, ms, self.alone(company)),
        }
    }

    /// How long [`company_pose`](Self::company_pose) holds at `clock`:
    /// through a start, to the end of its step; while it watches, to its
    /// next blink's next edge or the end of the watch — the caret's moves
    /// come with frames of their own; left alone, as
    /// [`idle_holds`](Self::idle_holds) says.
    fn company_holds(self, seed: u64, clock: Duration, company: Company) -> Duration {
        let ms = millis(clock);
        let wait = if let Some((jolt, at)) = self.jolting(company, ms) {
            jolt.holds_at(at).unwrap_or(1)
        } else {
            match company.watch {
                Some(watch) if ms < watch.until => {
                    let window = ms.saturating_sub(watch.began) / WATCH_BLINK_EVERY_MS;
                    let blink_edge = [window, window + 1].into_iter().find_map(|window| {
                        let (start, blink) = self.watch_blink(seed, watch, window)?;
                        match ms.checked_sub(start) {
                            None => Some(start - ms),
                            Some(into) => blink.holds_at(into),
                        }
                    });
                    blink_edge.map_or(watch.until - ms, |edge| edge.min(watch.until - ms))
                }
                _ => self.idle_holds(seed, ms, self.alone(company)),
            }
        };
        Duration::from_millis(wait.max(1))
    }

    /// How long the pose at `clock` holds — when the loop should draw next.
    ///
    /// A still mascot holds until its next clip starts, which is seconds
    /// away: the loop sleeps the whole time and an idle session stays idle.
    /// A step of a clip holds to its end, and a sweep of light for one
    /// [`MASCOT_SHINE_FRAME`]. Never zero.
    #[must_use]
    pub fn pose_holds(self, seed: u64, clock: Duration) -> Duration {
        Duration::from_millis(self.holds_between(seed, millis(clock), 0, u64::MAX).max(1))
    }

    /// How long [`pose_between`](Self::pose_between) holds at `ms`, in
    /// milliseconds — never past `until`, where the mascot nods off.
    fn holds_between(self, seed: u64, ms: u64, from: u64, until: u64) -> u64 {
        let plays = |cue: &(u64, Reel)| Self::plays(*cue, from, until);
        let slot = slot_at(ms);
        let held = match self.cue(seed, slot).filter(plays) {
            // Still, ahead of this slot's clip.
            Some((start, _)) if ms < start => Some(start - ms),
            // Inside it (`None` once it is over).
            Some((start, clip)) => clip.holds_at(ms - start),
            None => None,
        };
        held.unwrap_or_else(|| {
            // Still, with this slot's clip behind (or left out): until the
            // next one ahead starts — or, past a run of still beats, a beat
            // boundary.
            (slot + 1..=slot + BEAT_LOOKAHEAD)
                .find_map(|ahead| self.cue(seed, ahead).filter(plays))
                .map_or_else(|| slot_start(slot + BEAT_LOOKAHEAD + 1), |(start, _)| start)
                .saturating_sub(ms)
        })
        .min(until.saturating_sub(ms))
    }
}

impl App {
    /// Seed the mascot's idle animation — the boundary's entropy, handed
    /// over once at bootstrap (the [`seed_tips`](App::seed_tips) pattern).
    /// An `App` nobody seeded never animates, which is every unit test's and
    /// a headless run's.
    pub const fn seed_mascot_motion(&mut self, seed: u64) {
        self.mascot_motion = Some(seed);
    }

    /// Say whether the banner the mascot's clock counts from **makes an
    /// entrance** before it greets (`docs/screen/mascot-animation.md` *The
    /// entrance*) — the boundary's word, given as it starts the clock over:
    /// a banner that opens a session does (the first frame, a worktree
    /// switch's, a mascot just chosen), and `/clear`'s does not. Until it is
    /// said, no banner does.
    pub const fn set_mascot_entrance(&mut self, enters: bool) {
        self.mascot_entrance = enters;
    }

    /// Inject the animation's clock before a draw (the
    /// [`set_pulse`](App::set_pulse) pattern): time since a fresh banner
    /// reached the screen, so its entrance, where it makes one, and its
    /// greeting play as the screen opens.
    ///
    /// The same reading starts the `/mascot` picker's preview: the frame
    /// that first shows a mascot under the highlight is the one its preview
    /// counts from, so each mascot **greets** as the highlight lands on it
    /// — however it got there, a key or a search — and one already seen
    /// greets again. A reading older than the one a preview counts from
    /// (the clock started over) starts the preview over with it.
    ///
    /// The banner's company is kept on the clock of its **timeline**, which
    /// starts once its entrance is over (`banner_clock`): a key pressed
    /// during an entrance neither cuts it short nor turns the mascot's
    /// eyes, and the watch it starts begins once the mascot has arrived.
    pub fn set_mascot_clock(&mut self, clock: Duration) {
        self.mascot_clock = clock;
        self.mascot_preview = self
            .highlighted_mascot()
            .map(|mascot| match self.mascot_preview {
                Some((shown, since)) if shown == mascot && since <= clock => (shown, since),
                _ => (mascot, clock),
            });
        self.keep_company(self.banner_clock());
    }

    /// How far into its entrance the banner's mascot is, while it is
    /// making one.
    fn banner_entering(&self) -> Option<Duration> {
        (self.mascot_entrance && self.mascot_clock < self.mascot.entrance_length())
            .then_some(self.mascot_clock)
    }

    /// How far into its **timeline** the banner's mascot is: its clock,
    /// less the entrance it made first, if it made one — zero until it has
    /// arrived.
    fn banner_clock(&self) -> Duration {
        if self.mascot_entrance {
            self.mascot_clock
                .saturating_sub(self.mascot.entrance_length())
        } else {
            self.mascot_clock
        }
    }

    /// Keep the banner mascot **company**, from what this frame finds
    /// (`docs/screen/mascot-animation.md` *Watching the user type*, *The nap*).
    /// Derived, never tracked through the keys' meanings: the draft, its
    /// caret and the count of keys and pastes taken
    /// ([`keys_taken`](Self::keys_taken)) are compared with the last
    /// frame's, and any change is a **sign of the user**. It is what a nap
    /// is counted from; it gives a mascot it finds asleep a start; and over
    /// a draft it starts a watch, or carries the one under way on for
    /// another [`MASCOT_WATCH_LINGER`] — while one that leaves the composer
    /// **empty** (a message sent, a `/clear` run, Ctrl+U, an arrow key with
    /// nothing typed) ends the watch at once: there is nothing to read.
    /// The first frame only looks; and what was seen before the clock
    /// started over (`/clear`, a `/mascot` choice) is forgotten, so the
    /// fresh banner greets.
    fn keep_company(&mut self, clock: Duration) {
        let now = millis(clock);
        if now < self.mascot_company.last {
            self.mascot_company = Company::default();
        }
        let mut hasher = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(
            &(self.input.text(), self.input.cursor(), self.keys_taken),
            &mut hasher,
        );
        let seen = std::hash::Hasher::finish(&hasher);
        match self.mascot_seen.replace(seen) {
            Some(before) if before != seen => {}
            _ => return,
        }
        let company = self.mascot_company;
        let startled = self
            .mascot_seed()
            .and_then(|seed| self.mascot.startled(seed, now, company));
        let watch = if self.input.is_empty() {
            company.watch.map(|watch| Watch {
                until: watch.until.min(now),
                ..watch
            })
        } else {
            let until = now.saturating_add(WATCH_LINGER_MS);
            Some(match company.watch {
                Some(watch) if now < watch.until => Watch { until, ..watch },
                // Its eyes turn to the text once the start is over, and
                // the watch's blinks are counted from there: one that
                // came a third of a second after them made a flurry of
                // what should be a look.
                _ => Watch {
                    began: startled.map_or(now, |woke| {
                        now.saturating_add(self.mascot.start(woke).len())
                    }),
                    until,
                },
            })
        };
        let mut next = Company {
            watch,
            last: now,
            woke: startled.or(company.woke),
            up: company.up,
        };
        // A key that gives it nothing to do leaves its timeline where it
        // was: the move under way plays on, where it used to stop dead at
        // the key. But the nap this key put off was holding a move back —
        // one it would have cut in two — and with the nap gone that move
        // would start from its middle: then its timeline starts over
        // here instead.
        let joins = self.mascot_seed().is_some_and(|seed| {
            self.mascot.moving(seed, now, next) && !self.mascot.moving(seed, now, company)
        });
        if joins {
            next.up = now;
        }
        self.mascot_company = next;
    }

    /// The animation's seed, when the mascot animates at all in this
    /// session: one was handed over, and the `/settings` **Animate mascot**
    /// row is on.
    const fn mascot_seed(&self) -> Option<u64> {
        if self.settings.animate_mascot {
            self.mascot_motion
        } else {
            None
        }
    }

    /// Whether the mascot animates at all in this session — seeded, and the
    /// `/settings` **Animate mascot** row on.
    #[must_use]
    pub const fn mascot_animates(&self) -> bool {
        self.mascot_seed().is_some()
    }

    /// Whether the banner is still **the banner of an empty conversation** —
    /// no cell recorded under it and no turn in flight to record one — which
    /// is the only time it may be repainted. The first cell ends that for
    /// good: from then on the banner is scrollback, and scrollback does not
    /// move (`docs/screen/mascot-animation.md`). An agent's session view shows
    /// another conversation under the same banner, so it never qualifies.
    #[must_use]
    pub fn banner_is_live(&self) -> bool {
        self.history.is_empty() && !self.turn_active() && self.agent_view.is_none()
    }

    /// The banner mascot's pose now: its animation's, while the banner is
    /// live and the mascot animates — the rest pose otherwise. While the
    /// user types it watches the composer, looking straight ahead; the
    /// banner itself is drawn by [`banner_pose_watching`](Self::banner_pose_watching),
    /// which knows where the caret is.
    #[must_use]
    pub fn banner_pose(&self) -> MascotPose {
        self.banner_pose_watching(Gaze::Ahead)
    }

    /// The banner mascot's pose now, its eyes — while the user types —
    /// toward the caret (`gaze`, read from where the mascot stands, which
    /// is `ui`'s to measure). See `docs/screen/mascot-animation.md` *Watching the
    /// user type*.
    #[must_use]
    pub fn banner_pose_watching(&self, gaze: Gaze) -> MascotPose {
        match self.mascot_seed() {
            Some(seed) if self.banner_is_live() => match self.banner_entering() {
                Some(at) => self.mascot.entering_pose(seed, at),
                None => {
                    self.mascot
                        .company_pose(seed, self.banner_clock(), self.mascot_company, gaze)
                }
            },
            _ => MascotPose::rest(self.mascot),
        }
    }

    /// How far into its own entrance and timeline the `/mascot` picker's
    /// preview of `mascot` is: time since the frame that first showed it
    /// under the highlight. Zero — the top of its entrance — for a mascot no
    /// frame has shown yet.
    fn preview_clock(&self, mascot: Mascot) -> Duration {
        match self.mascot_preview {
            Some((shown, since)) if shown == mascot => self.mascot_clock.saturating_sub(since),
            _ => Duration::ZERO,
        }
    }

    /// `mascot`'s pose in the `/mascot` picker's preview, which shows each
    /// mascot moving so one can be chosen for how it behaves — on a clock
    /// of its own, so the mascot under the highlight opens on its entrance
    /// and its greeting whatever the banner is doing. The rest pose when
    /// the mascot does not animate.
    #[must_use]
    pub fn mascot_pose_for(&self, mascot: Mascot) -> MascotPose {
        self.mascot_seed().map_or_else(
            || MascotPose::rest(mascot),
            |seed| mascot.entering_pose(seed, self.preview_clock(mascot)),
        )
    }

    /// How long until the next animation frame is due, or `None` when no
    /// mascot is moving on screen — the loop's one question, asked after
    /// every draw.
    ///
    /// Two things can be moving: the banner (`banner_on_screen` — the
    /// boundary's word that it is still above the composer where it can be
    /// repainted) and the open `/mascot` picker's preview, each on its own
    /// clock. Neither is on
    /// screen behind an alternate-screen overlay, and a frame there would
    /// wake the loop to repaint nothing.
    #[must_use]
    pub fn mascot_frame_in(&self, banner_on_screen: bool) -> Option<Duration> {
        let seed = self.mascot_seed()?;
        if self.view.is_overlay() {
            return None;
        }
        let banner =
            (banner_on_screen && self.banner_is_live()).then(|| match self.banner_entering() {
                Some(at) => self.mascot.entering_holds(seed, at),
                None => self
                    .mascot
                    .company_holds(seed, self.banner_clock(), self.mascot_company),
            });
        let preview = self
            .highlighted_mascot()
            .map(|mascot| mascot.entering_holds(seed, self.preview_clock(mascot)));
        match (banner, preview) {
            (Some(banner), Some(preview)) => Some(banner.min(preview)),
            (banner, preview) => banner.or(preview),
        }
    }
}

/// The dealer's own promises, checked on the cards rather than on the
/// timeline they make — what the pose tests (`app/tests/mascot_motion.rs`)
/// can only sample. See `docs/screen/mascot-animation.md`.
#[cfg(test)]
mod tests {
    use super::*;

    const SEEDS: [u64; 6] = [0, 1, 0x5EED, 0xDEAD_BEEF, 0x0123_4567_89AB_CDEF, u64::MAX];

    /// Enough rounds to meet every way a deal can fall out.
    const ROUNDS: u64 = 60;

    /// Whether two clips are one move: the same stills, for the same time,
    /// under the same light.
    fn same(a: &Clip, b: &Clip) -> bool {
        a.band == b.band
            && a.steps.len() == b.steps.len()
            && a.steps
                .iter()
                .zip(b.steps)
                .all(|(x, y)| x.art == y.art && x.ms == y.ms && x.glow == y.glow)
    }

    /// Whether the clip the binary keeps plays as `clip` was written: the
    /// same stills, for the same time, under the same light.
    fn plays_as(kept: &Reel, clip: &Clip) -> bool {
        let steps = kept.steps();
        kept.band() == clip.band
            && kept.len() == clip.len()
            && steps.len() == clip.steps.len()
            && steps.iter().zip(clip.steps).all(|((art, ms, glow), step)| {
                art.as_slice() == step.art && *ms == step.ms && *glow == step.glow
            })
    }

    #[test]
    fn the_tables_the_binary_keeps_are_the_tables_as_written() {
        // The moves are written as tables of references and folded, at
        // compile time, into the integer tables the timeline plays
        // (`packed`). Everything the written ones say must be in them:
        // every clip in the order it is listed, step for step, its big
        // moves and its entrance among them; the deck, the big moves' cards
        // after it, and what each copy of each card plays; the stills it
        // watches with; and its nap.
        for mascot in Mascot::ALL {
            let (motions, table) = (mascot.motions(), mascot.table());
            let name = mascot.name();
            let listed: Vec<&Clip> = motions
                .clips()
                .chain(motions.watch_blink)
                .chain(motions.nap.clips())
                .chain([motions.entrance])
                .collect();
            assert_eq!(table.clips(), listed.len(), "{name}");
            for (id, clip) in listed.iter().enumerate() {
                assert!(plays_as(&table.clip(id), clip), "{name}: clip {id}");
            }
            for (slot, clip) in motions.greeting.iter().enumerate() {
                assert!(
                    plays_as(&table.greeting(slot), clip),
                    "{name}: greeting {slot}"
                );
            }
            assert_eq!(table.deck(), motions.dealing(), "{name}");
            for seed in SEEDS {
                for number in 0..ROUNDS {
                    for (kind, card) in motions.cards().iter().enumerate() {
                        for nth in 0..card.copies {
                            let written = motions.played(seed, number, kind, nth).expect("a move");
                            let kept = table.played(seed, number, kind, nth).expect("a move");
                            assert!(
                                plays_as(&kept, written),
                                "{name}: card {kind}, copy {nth}, round {number}"
                            );
                        }
                    }
                }
            }
            assert!(
                table.played(0, 0, motions.cards().len(), 0).is_none(),
                "{name}: a card past the deck"
            );
            let gaze = table.gaze();
            assert_eq!(gaze[0].as_slice(), motions.gaze[0], "{name}");
            assert_eq!(gaze[1].as_slice(), motions.gaze[1], "{name}");
            match (table.watch_blink(), motions.watch_blink) {
                (Some(kept), Some(written)) => assert!(plays_as(&kept, written), "{name}"),
                (None, None) => {}
                _ => panic!("{name}: a blink for its watch in one table only"),
            }
            let nap = table.nap();
            let kept = [nap.nod_off, nap.breath, nap.wake_up, nap.jolt, nap.caught];
            for (kept, written) in kept.iter().zip(motions.nap.clips()) {
                assert!(plays_as(kept, written), "{name}: its nap");
            }
            assert!(
                plays_as(&table.entrance(), motions.entrance),
                "{name}: its entrance"
            );
        }
    }

    /// Every card `round` deals, in order — `None` a rest.
    fn round(motions: &'static Motions, seed: u64, round: u64) -> Vec<Option<(usize, u8)>> {
        (0..motions.beats())
            .map(|at| motions.dealt(seed, round, at))
            .collect()
    }

    #[test]
    fn every_deck_fits_the_dealers_hand() {
        for mascot in Mascot::ALL {
            let motions = mascot.motions();
            assert!(motions.cards().len() <= DECK_KINDS, "{}", mascot.name());
            for card in motions.cards() {
                assert!(card.copies >= 1, "{}: a card never dealt", mascot.name());
                assert!(
                    !card.moves.is_empty(),
                    "{}: a card with no move",
                    mascot.name()
                );
                // Every move a card lists gets its turn within a round.
                assert!(
                    card.moves.len() <= usize::from(card.copies),
                    "{}: more moves than copies",
                    mascot.name()
                );
            }
        }
    }

    #[test]
    fn a_round_deals_every_card_it_holds_and_every_rest() {
        for mascot in Mascot::ALL {
            let motions = mascot.motions();
            for seed in SEEDS {
                for number in 0..ROUNDS {
                    let cards = round(motions, seed, number);
                    let rests = cards.iter().filter(|card| card.is_none()).count();
                    assert_eq!(rests, usize::from(motions.rests), "{}", mascot.name());
                    let mut dealt = [0u8; DECK_KINDS];
                    for (kind, nth) in cards.iter().flatten() {
                        // Its copies are numbered in the order they come.
                        assert_eq!(*nth, dealt[*kind], "{}", mascot.name());
                        dealt[*kind] += 1;
                    }
                    assert_eq!(
                        dealt,
                        motions.copies(),
                        "{} round {number} (seed {seed:#x})",
                        mascot.name()
                    );
                }
            }
        }
    }

    #[test]
    fn no_move_is_dealt_twice_running_and_no_two_rests_meet() {
        // Not across a rest, and not across the two ends of a round.
        for mascot in Mascot::ALL {
            let motions = mascot.motions();
            for seed in SEEDS {
                // The greeting closes on the everyday move.
                let mut last_move = Some(0);
                let mut rested = false;
                for number in 0..ROUNDS {
                    for (at, card) in round(motions, seed, number).into_iter().enumerate() {
                        match card {
                            None => {
                                assert!(
                                    !rested,
                                    "{} round {number} beat {at} (seed {seed:#x}): two rests",
                                    mascot.name()
                                );
                                rested = true;
                            }
                            Some((kind, _)) => {
                                assert_ne!(
                                    Some(kind),
                                    last_move,
                                    "{} round {number} beat {at} (seed {seed:#x})",
                                    mascot.name()
                                );
                                last_move = Some(kind);
                                rested = false;
                            }
                        }
                    }
                    // A round closes on a move — the one drawn for it.
                    assert_eq!(
                        last_move,
                        Some(motions.closer(seed, number)),
                        "{}",
                        mascot.name()
                    );
                    assert!(!rested, "{}: a round closing on a rest", mascot.name());
                }
            }
        }
    }

    #[test]
    fn a_cards_moves_take_turns() {
        // Two copies of a card with a left and a right play one of each;
        // three of the blink card — a blink, a double, a blink — play two
        // blinks and a double: every move as often as the card lists it.
        for mascot in Mascot::ALL {
            let motions = mascot.motions();
            for seed in SEEDS {
                for number in 0..ROUNDS {
                    for (kind, card) in motions.cards().iter().enumerate() {
                        let played: Vec<&Clip> = (0..card.copies)
                            .map(|nth| motions.played(seed, number, kind, nth).expect("a move"))
                            .collect();
                        let whole_turns = usize::from(card.copies) / card.moves.len();
                        for listed in card.moves {
                            let times = |clips: &[&Clip]| {
                                clips.iter().filter(|clip| same(clip, listed)).count()
                            };
                            let (listings, plays) = (times(card.moves), times(&played));
                            assert!(
                                plays >= listings * whole_turns,
                                "{}: a move played {plays} times, listed {listings}",
                                mascot.name()
                            );
                            assert!(
                                plays <= listings * (whole_turns + 1),
                                "{}: a move played {plays} times, listed {listings}",
                                mascot.name()
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_card_takes_its_turns_from_a_different_move_round_by_round() {
        // Which of a card's moves comes first is the round's draw, so a
        // left does not always lead its right.
        for mascot in Mascot::ALL {
            let motions = mascot.motions();
            for (kind, card) in motions.cards().iter().enumerate() {
                let distinct = (1..card.moves.len())
                    .filter(|&i| !same(card.moves[i], card.moves[0]))
                    .count();
                if distinct == 0 {
                    continue;
                }
                let firsts: Vec<bool> = (0..ROUNDS)
                    .filter_map(|number| motions.played(SEEDS[2], number, kind, 0))
                    .map(|clip| same(clip, card.moves[0]))
                    .collect();
                assert!(
                    firsts.contains(&true) && firsts.contains(&false),
                    "{}: card {kind} always leads with the same move",
                    mascot.name()
                );
            }
        }
    }

    #[test]
    fn a_decks_first_card_is_the_move_its_greeting_closes_on() {
        // …which is what the first round is told not to open with.
        for mascot in Mascot::ALL {
            let motions = mascot.motions();
            let closing = motions.greeting[2];
            assert!(
                motions.deck[0].moves.iter().any(|clip| same(clip, closing)),
                "{}",
                mascot.name()
            );
            for seed in SEEDS {
                let first = round(motions, seed, 0).into_iter().flatten().next();
                assert_ne!(first.map(|card| card.0), Some(0), "{}", mascot.name());
            }
        }
    }

    #[test]
    fn every_clip_fits_a_beat_with_a_breath_to_spare() {
        for mascot in Mascot::ALL {
            for clip in mascot.motions().clips() {
                assert!(
                    clip.len() + BEAT_BREATH_MS <= BEAT_MS,
                    "{}: a {}ms clip",
                    mascot.name(),
                    clip.len()
                );
                assert!(
                    clip.steps.iter().all(|step| step.ms > 0),
                    "{}",
                    mascot.name()
                );
            }
        }
    }

    #[test]
    fn a_clip_stands_still_for_less_than_a_breath_and_never_at_its_ends() {
        // A pause inside a clip — between two bounces, the two halves of a
        // double blink — must stay shorter than the stillness that parts
        // two clips, or one move would read as two.
        for mascot in Mascot::ALL {
            let rest = mascot.art();
            for clip in mascot.motions().clips().filter(|clip| clip.band.is_none()) {
                let still = |step: &Step| step.art == rest && step.glow == 0;
                assert!(
                    clip.steps
                        .iter()
                        .filter(|step| still(step))
                        .all(|step| step.ms <= 160),
                    "{}: a clip pauses as long as a breath",
                    mascot.name()
                );
                assert!(
                    clip.steps.first().is_some_and(|step| !still(step))
                        && clip.steps.last().is_some_and(|step| !still(step)),
                    "{}: a clip that opens or closes standing still",
                    mascot.name()
                );
            }
        }
    }

    #[test]
    fn no_card_crowds_its_round() {
        // The deal keeps a card's copies apart for certain only while no
        // card starts out as more than half of the moves — and can part
        // every rest only while the moves outnumber them.
        for mascot in Mascot::ALL {
            let motions = mascot.motions();
            let copies = motions.copies();
            let moves: u64 = copies.iter().map(|&n| u64::from(n)).sum();
            let most = u64::from(copies.iter().copied().max().unwrap_or(0));
            // One move is set aside to close the round.
            assert!(most * 2 < moves, "{}", mascot.name());
            assert!(u64::from(motions.rests) < moves, "{}", mascot.name());
        }
    }

    #[test]
    fn every_round_has_several_moves_to_close_on() {
        for mascot in Mascot::ALL {
            let motions = mascot.motions();
            let singles = motions.copies().iter().filter(|&&n| n == 1).count();
            assert!(singles >= 4, "{}: {singles} single cards", mascot.name());
            for seed in SEEDS {
                let closers: std::collections::BTreeSet<usize> = (0..ROUNDS)
                    .map(|number| motions.closer(seed, number))
                    .collect();
                assert!(closers.len() >= 4, "{}: {closers:?}", mascot.name());
            }
        }
    }

    #[test]
    fn no_two_cards_play_the_same_move() {
        for mascot in Mascot::ALL {
            let deck = mascot.motions().cards();
            for (a, first) in deck.iter().enumerate() {
                for second in &deck[a + 1..] {
                    for x in first.moves {
                        for y in second.moves {
                            assert!(!same(x, y), "{}: one move on two cards", mascot.name());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_round_deals_every_big_move_once_after_the_decks_cards() {
        // A big move is a card of its own, one copy, after the deck's: once
        // a round, every two or three minutes, and never twice in one.
        for mascot in Mascot::ALL {
            let motions = mascot.motions();
            let name = mascot.name();
            let deck = motions.deck.len();
            assert!(!motions.big_moves.is_empty(), "{name}");
            assert_eq!(
                motions.cards().len(),
                deck + motions.big_moves.len(),
                "{name}"
            );
            for (nth, big) in motions.big_moves.iter().enumerate() {
                assert_eq!(motions.copies()[deck + nth], 1, "{name}");
                for seed in SEEDS {
                    for number in 0..ROUNDS {
                        let played = motions.played(seed, number, deck + nth, 0);
                        assert!(played.is_some_and(|clip| same(clip, big)), "{name}");
                    }
                }
            }
            // …and the deck's own cards are none of them.
            for card in motions.deck {
                for clip in card.moves {
                    assert!(
                        !motions.big_moves.iter().any(|big| same(big, clip)),
                        "{name}: a big move in the deck"
                    );
                }
            }
        }
    }

    #[test]
    fn every_round_is_shuffled_afresh() {
        for mascot in Mascot::ALL {
            let motions = mascot.motions();
            let kinds = |seed: u64, number: u64| -> Vec<Option<usize>> {
                round(motions, seed, number)
                    .into_iter()
                    .map(|card| card.map(|card| card.0))
                    .collect()
            };
            // Round to round, and session to session.
            assert_ne!(kinds(SEEDS[2], 1), kinds(SEEDS[2], 2), "{}", mascot.name());
            assert_ne!(kinds(SEEDS[2], 1), kinds(SEEDS[3], 1), "{}", mascot.name());
            // …and the same round of the same session is always the same.
            assert_eq!(kinds(SEEDS[2], 7), kinds(SEEDS[2], 7), "{}", mascot.name());
        }
    }

    #[test]
    fn a_nap_is_over_before_the_next_stretch_of_idleness_begins() {
        // One nap to a stretch, begun three quarters of a minute to a
        // minute in — and done with room for a move before the stretch is,
        // which is what lets the schedule find any instant's nap without
        // counting the ones before it.
        for mascot in Mascot::ALL {
            for seed in SEEDS {
                for since in [0, 1, 4_321, 86_400_000] {
                    for n in 0..CAT_NAPS {
                        let nap = mascot.nap(seed, since, n);
                        let stretch = since + n * NAP_STRETCH_MS;
                        assert!(
                            (NAP_AFTER_MS..=NAP_AFTER_MS + NAP_AFTER_SPREAD_MS)
                                .contains(&(nap.from - stretch)),
                            "{}: nap {n} from {}",
                            mascot.name(),
                            nap.from - stretch
                        );
                        let until = nap.until.expect("a cat-nap ends by itself");
                        assert!(
                            until + BEAT_BREATH_MS + BEAT_MS <= stretch + NAP_STRETCH_MS,
                            "{}: nap {n} runs to {}",
                            mascot.name(),
                            until - stretch
                        );
                        // Asleep at its two ends, and up either side of it.
                        assert_eq!(
                            mascot.idle(seed, Alone::from(since), nap.from),
                            Idle::Asleep(nap)
                        );
                        assert_eq!(
                            mascot.idle(seed, Alone::from(since), until - 1),
                            Idle::Asleep(nap)
                        );
                        assert!(matches!(
                            mascot.idle(seed, Alone::from(since), nap.from - 1),
                            Idle::Up { until, .. } if until == nap.from
                        ));
                        assert!(matches!(
                            mascot.idle(seed, Alone::from(since), until),
                            Idle::Up { from, .. } if from == until + BEAT_BREATH_MS
                        ));
                    }
                    // …and the one after them has no end.
                    let last = mascot.nap(seed, since, CAT_NAPS);
                    assert_eq!(last.until, None, "{}", mascot.name());
                    assert_eq!(
                        mascot.idle(seed, Alone::from(since), u64::MAX),
                        Idle::Asleep(last),
                        "{}",
                        mascot.name()
                    );
                }
            }
        }
    }

    #[test]
    fn a_nap_is_drawn_from_the_session_the_mascot_and_the_moment_it_was_left() {
        let start = |mascot: Mascot, seed: u64, since: u64| mascot.nap(seed, since, 0).from - since;
        let crest = Mascot::Crest;
        assert_ne!(start(crest, SEEDS[2], 0), start(crest, SEEDS[3], 0));
        assert_ne!(start(crest, SEEDS[2], 0), start(Mascot::Twin, SEEDS[2], 0));
        assert_ne!(start(crest, SEEDS[2], 0), start(crest, SEEDS[2], 30_000));
        // …and the same three always draw the same nap.
        assert_eq!(crest.nap(SEEDS[2], 7, 1), crest.nap(SEEDS[2], 7, 1));
    }

    #[test]
    fn a_nap_is_three_clips_of_a_sleepers_pace() {
        for mascot in Mascot::ALL {
            let nap = &mascot.motions().nap;
            for clip in nap.clips() {
                assert!(clip.band.is_none(), "{}", mascot.name());
                assert!(
                    clip.steps.iter().all(|step| step.ms > 0),
                    "{}",
                    mascot.name()
                );
            }
            // It takes a second or two to go under, and to come round.
            assert!(
                (900..=2_000).contains(&nap.nod_off.len()),
                "{}: nods off in {}ms",
                mascot.name(),
                nap.nod_off.len()
            );
            assert!(
                (1_200..=3_000).contains(&nap.wake_up.len()),
                "{}: wakes in {}ms",
                mascot.name(),
                nap.wake_up.len()
            );
            // A breath every three or four seconds, the same for all six.
            assert_eq!(nap.breath.len(), Mascot::Crest.motions().nap.breath.len());
            assert!(
                (3_000..=4_000).contains(&nap.breath.len()),
                "{}",
                mascot.name()
            );
            // No step of it stands as it stands at rest: a sleeper is
            // never mistaken for one awake.
            let rest = mascot.art();
            assert!(
                nap.breath.steps.iter().all(|step| step.art != rest),
                "{}",
                mascot.name()
            );
            // A breath is three stills of one body: quiet, a `z`, a `Z`.
            assert_eq!(nap.breath.steps.len(), 3, "{}", mascot.name());
            // The breath opens on a frame the nod did not end on — the one
            // that puts it down — so no frame is drawn for nothing.
            let (nodded, asleep) = (nap.nod_off.steps.last(), nap.breath.steps.first());
            assert!(
                nodded.map(|step| (step.art, step.glow))
                    != asleep.map(|step| (step.art, step.glow)),
                "{}: the nod ends on the sleeper's own still",
                mascot.name()
            );
            // Either start lasts as long as the other: three fifths of a
            // second.
            assert_eq!(nap.jolt.len(), 600, "{}", mascot.name());
            assert_eq!(nap.caught.len(), nap.jolt.len(), "{}", mascot.name());
        }
    }

    #[test]
    fn every_mascot_knows_a_score_of_moves() {
        // The repertoire the timeline is dealt from, its big moves aside:
        // the gem, with no eyes to make faces with, twenty-eight; the rest
        // thirty-eight and more.
        for mascot in Mascot::ALL {
            let mut known: Vec<&Clip> = Vec::new();
            for clip in mascot.motions().deck.iter().flat_map(|card| card.moves) {
                if !known.iter().any(|seen| same(seen, clip)) {
                    known.push(clip);
                }
            }
            let wanted = if mascot == Mascot::Gem { 28 } else { 38 };
            assert!(
                known.len() >= wanted,
                "{} knows {} moves",
                mascot.name(),
                known.len()
            );
        }
    }
}
