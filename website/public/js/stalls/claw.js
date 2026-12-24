// Take one home: a claw machine that isn't rigged. It closes on whichever prize
// it hangs over. See docs/distribution/website.md *The page*.
import { awning } from '../dressing.js';
import { CAST, CREST } from '../mascots.js';
import { kept, lay, say } from '../page.js';
import { INK, RAMP, TINT } from '../paints.js';
import { Pix, clamp, ease, ink, mixInk, pickInk, rnd } from '../pixels.js';
import { within } from '../stage.js';

export const PRIZES = Object.keys(CAST);

/** Where prize `i` sits, as a share of the way along the rail. */
export const spot = (i) => (i + 0.5) / PRIZES.length;

/** Milliseconds into a round that each part of it is over. */
const AIMED = 300;
const LOWERED = 1200;
const CLOSED = 1500;
const RAISED = 2500;
const CARRIED = 3400;
const DROPPED = 3900;
/** Milliseconds a prize is shown off before the machine is filled again. */
const SHOWN = 2600;

/** One machine, away from the drawing. Places are shares of the way along the rail. */
export class Claw {
  constructor() {
    /** Where the claw hangs, and where it has been told to. */
    this.x = 0.62;
    this.at = 0.62;
    /** `idle`, `busy` with a round, or `won`. */
    this.phase = 'idle';
    this.since = 0;
    this.prize = null;
    this.gone = new Set();
    this.tray = null;
  }

  aim(at) { if (this.phase === 'idle') this.at = clamp(at, 0.02, 0.98); }
  nudge(side) { if (this.phase === 'idle') this.at = clamp(this.at + side * 0.17, 0.08, 0.92); }

  /** Goes for the nearest prize, unless a round is under way already. */
  drop(now) {
    if (this.phase === 'busy') return false;
    const away = (i) => Math.abs(spot(i) - this.x);
    this.prize = PRIZES.reduce((best, prize, i) => (away(i) < away(PRIZES.indexOf(best)) ? prize : best));
    this.gone = new Set();
    this.tray = null;
    this.phase = 'busy';
    this.since = now;
    return true;
  }

  win(now) {
    this.phase = 'won';
    this.since = now;
    this.tray = this.prize;
    this.gone = new Set([this.prize]);
  }

  /**
   * What the machine is doing at `now`, the chute being at `chute`: how `low`
   * the claw is and how far `shut`, the prize it has `held`, how far that has
   * to `fall`, and whether it was `won` just now.
   */
  step(now, chute) {
    const pose = { low: 0, shut: 0, held: null, fall: 0, won: false };
    const age = now - this.since;
    if (this.phase === 'won' && age > SHOWN) {
      this.phase = 'idle';
      this.at = 0.5;
      this.gone = new Set();
    }
    if (this.phase === 'idle') this.x += (this.at - this.x) * 0.16;
    if (this.phase !== 'busy') return pose;

    const over = spot(PRIZES.indexOf(this.prize));
    if (age < AIMED) this.x += (over - this.x) * 0.3;
    else if (age < RAISED) this.x = over;
    if (age >= RAISED) this.x = over + (chute - over) * ease((age - RAISED) / (CARRIED - RAISED));
    pose.low = age < LOWERED ? ease((age - AIMED) / (LOWERED - AIMED)) : age < CLOSED ? 1 : 1 - ease((age - CLOSED) / (RAISED - CLOSED));
    pose.shut = age < CARRIED ? clamp((age - LOWERED) / (CLOSED - LOWERED), 0, 1) : 0;
    if (age >= CLOSED) this.gone.add(this.prize);
    if (age >= CLOSED && age < CARRIED) pose.held = this.prize;
    if (age >= CARRIED) pose.fall = clamp((age - CARRIED) / (DROPPED - CARRIED), 0, 1) ** 2;
    if (age >= DROPPED) {
      this.win(now);
      pose.won = true;
    }
    return pose;
  }
}

/** Dots from the side of the machine to the glass, from the top to the rail, and from the foot to the floor of the case. */
const SIDE = 9;
const RAIL = 24;
const FLOOR = 52;
const U = 4;

export class ClawMachine {
  constructor(fair, footer) {
    this.fair = fair;
    this.canvas = footer.querySelector('.claw canvas');
    this.note = footer.querySelector('.claw .note');
    this.claw = new Claw();
    this.cabinet = kept();
    this.toys = new Map();
    for (const button of footer.querySelectorAll('.claw [data-claw]')) {
      button.addEventListener('click', () => this.press(button.dataset.claw));
    }
    // With a mouse the glass works too
    this.canvas.addEventListener('click', () => this.press('drop'));
    this.canvas.addEventListener('pointermove', (event) => this.point(event));
    fair.stage.play(this.canvas, 26, (t, still) => this.draw(t, still));
  }

  press(what) {
    const { claw } = this;
    const { stage } = this.fair;
    if (what === 'drop') {
      if (!claw.drop(performance.now())) return;
      if (stage.calm) this.win();
      else say(this.note, 'Steady…');
    } else {
      claw.nudge(what === 'left' ? -1 : 1);
      if (stage.calm) claw.x = claw.at;
    }
    stage.changed();
  }

  win() {
    const { claw } = this;
    if (claw.phase !== 'won') claw.win(performance.now());
    say(this.note, `${claw.prize[0].toUpperCase()}${claw.prize.slice(1)} is yours. Try /mascot.`);
  }

  point({ pointerType, clientX, clientY }) {
    if (pointerType === 'touch') return;
    const { clientWidth, clientHeight } = this.canvas;
    const [x, y] = within(this.canvas, { x: clientX, y: clientY });
    if (y < clientHeight - 200) this.claw.aim((x / U - SIDE - 23) / (clientWidth / U - SIDE * 2 - 26));
  }

  draw(t, still) {
    const { claw } = this;
    const { g, s, W, H, P } = this.fair.paper(this.canvas, U);
    const right = W - SIDE;
    const low = H - FLOOR;
    // The prizes hang along what the chute leaves of the case
    const rail = right - SIDE - 26;
    const along = (share) => SIDE + 23 + share * rail;
    const pose = still ? { low: 0, shut: 0, held: null, fall: 0 } : claw.step(performance.now(), -11 / (rail + 2));
    if (pose.won) this.win();
    const { back, balls } = this.cabinet([W, H], () => cabinet(W, H, right, low));

    P.copy(back);
    awning(P, 1, 0, W - 2, 'red', claw.phase === 'won' ? t * 3 : t, still);
    P.rect(SIDE, RAIL, right - SIDE, 3, INK.K);
    P.rect(SIDE, RAIL + 1, right - SIDE, 1, INK.S);

    const height = (i) => low - (i % 2 ? 24 : 14);
    const put = (i) => {
      const who = PRIZES[i];
      if (claw.gone.has(who)) return;
      const near = !still && claw.phase === 'idle' && Math.abs(along(claw.x) - along(spot(i))) < 6;
      const hop = near ? 1 + Math.round(Math.abs(Math.sin(t / 150)) * 2) : 0;
      this.toy(P, who, Math.round(along(spot(i)) - 9), height(i) - hop, who === 'crest' && near ? CREST.arms : undefined);
    };
    ['twin', 'crest', 'skiter'].forEach((who, i) => {
      this.toy(P, who, Math.round(SIDE + 28 + (i * (rail - 20)) / 2), low - 30 + (i % 2) * 3, undefined, true);
    });
    [1, 3, 5].forEach(put);
    P.paste(balls, 0, low - 16);
    [0, 2, 4].forEach(put);
    P.rect(SIDE + 20, low - 30, 2, 30, INK.K);
    P.rect(SIDE + 21, low - 30, 1, 30, ink('#7fb2ea'));
    if (pose.fall) this.toy(P, claw.prize, SIDE + 1, Math.min(low - 12, Math.round(RAIL + 26 + pose.fall * (low - RAIL - 26))));

    const x = Math.round(along(claw.x));
    const depth = claw.phase === 'busy' ? height(PRIZES.indexOf(claw.prize)) - RAIL - 19 : 0;
    this.hook(P, x, Math.round(RAIL + 7 + pose.low * depth), Math.round((1 - pose.shut) * 4), pose.held);
    glare(P, right);
    if (claw.tray) this.toy(P, claw.tray, SIDE + 5, low + 31);
    lay(g, P, s);
  }

  hook(P, x, y, open, held) {
    P.rect(x - 6, RAIL - 1, 13, 5, INK.K);
    P.rect(x - 5, RAIL, 11, 3, INK.y);
    for (let j = RAIL + 4; j < y; j += 1) P.dot(x, j, j % 2 ? INK.S : INK.z);
    if (held) this.toy(P, held, x - 9, y + 11, held === 'crest' ? CREST.wide : undefined);
    for (const side of [-1, 1]) {
      for (const [e, c] of [[-1, INK.K], [1, INK.K], [0, INK.S]]) {
        const elbow = x + side * (8 + open) + e;
        P.line(x + side * 4 + e, y + 5, elbow, y + 12, c);
        P.line(elbow, y + 12, x + side * (5 + open) + e, y + 19, c);
      }
    }
    P.rect(x - 5, y, 11, 6, INK.K);
    for (let i = 0; i < 9; i += 1) {
      for (let j = 0; j < 4; j += 1) P.dot(x - 4 + i, y + 1 + j, pickInk(RAMP.steel, 0.3 + i / 5, i, j));
    }
  }

  /** A soft toy: the mascot with a dark seam round it. The ones at the back are in the shade. */
  toy(P, who, x, y, art = CAST[who], back = false) {
    const name = `${who} ${art.join('/')} ${back}`;
    let sheet = this.toys.get(name);
    if (!sheet) {
      sheet = new Pix(20, 14);
      for (const [i, j] of [[0, 1], [2, 1], [1, 0], [1, 2]]) sheet.mascot(art, i, j, 1, INK.K);
      const tint = TINT[who];
      const shaded = (k) => mixInk(typeof tint === 'function' ? tint(k) : tint, GLASS[2], 0.62);
      sheet.mascot(art, 1, 1, 1, back ? shaded : tint);
      this.toys.set(name, sheet);
    }
    P.paste(sheet, x - 1, y - 1);
  }
}

function glare(P, right) {
  for (let j = 0; j < 40; j += 1) {
    if (j % 3 === 2) continue;
    P.dot(right - 8 - (j >> 1), RAIL + 6 + j, ink('#9cc6f2'));
    if (j < 26) P.dot(right - 14 - (j >> 1), RAIL + 6 + j, ink('#6f9fd6'));
  }
}

const GLASS = ['#2f63a8', '#234685', '#1b2c62', '#171b45'].map(ink);
const BALLS = [INK.T, INK.P, INK.Y, INK.V, INK.B, INK.R, INK.W];

/** The machine with nothing in it, and the paper balls that the prizes are buried in. */
function cabinet(W, H, right, low) {
  const back = new Pix(W, H);
  back.rect(2, 14, W - 4, H - 14, INK.K);
  for (let y = 15; y < H; y += 1) {
    for (let x = 3; x < W - 3; x += 1) back.dot(x, y, pickInk(RAMP.red, 0.7 + (x / W) * 1.1 + (y > low + 8 ? 0.3 : 0), x, y));
  }
  back.rect(SIDE - 2, RAIL - 2, right - SIDE + 4, low - RAIL + 4, INK.K);
  for (let y = RAIL; y < low; y += 1) {
    for (let x = SIDE; x < right; x += 1) back.dot(x, y, pickInk(GLASS, 0.2 + ((y - RAIL) / (low - RAIL)) * 2.4, x, y));
  }
  for (let i = 0; i < 26; i += 1) {
    back.dot(SIDE + 2 + rnd(i, 8) * (right - SIDE - 4), RAIL + 8 + rnd(i, 9) * (low - RAIL - 40), ink('#5c8fd0'));
  }
  for (let i = 0; i < 6; i += 1) {
    const x = 12 + (i * (W - 27)) / 5;
    back.rect(x, low + 4, 3, 3, INK.K);
    back.rect(x, low + 4, 2, 2, INK.Y);
  }
  back.rect(SIDE + 1, low + 27, 26, 18, INK.K);
  back.rect(SIDE + 3, low + 29, 22, 15, ink('#241028'));
  back.rect(SIDE + 3, low + 29, 22, 1, INK.q);
  back.rect(SIDE + 30, low + 27, right - SIDE - 31, 18, INK.K);
  back.rect(6, H - 3, 10, 3, INK.K);
  back.rect(W - 16, H - 3, 10, 3, INK.K);

  const balls = new Pix(W, 16);
  for (let i = 0; i < W * 1.5; i += 1) {
    const x = (SIDE + 24 + rnd(i, 21) * (right - SIDE - 26)) | 0;
    const y = (7 + rnd(i, 22) * 7) | 0;
    const c = mixInk(BALLS[(rnd(i, 23) * BALLS.length) | 0], GLASS[2], 0.28 + (1 - y / 14) * 0.3);
    balls.rect(x - 1, y, 4, 2, c);
    balls.rect(x, y - 1, 2, 4, c);
    balls.dot(x, y, mixInk(c, INK.W, 0.35));
    balls.rect(x, y + 2, 2, 1, mixInk(c, INK.K, 0.4));
  }
  return { back, balls };
}
