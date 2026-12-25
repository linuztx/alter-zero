// Somebody has always lived on the far side. He has three feet and two socks, and
// it is cold there. Once a light has fallen on the third one, his arm goes right
// across his world to get it. See docs/distribution/website.md *The page*.
import { ease, lerp } from '../pixels.js';
import { LOST, lost } from './finds.js';
import { local, reach } from './local.js';

/** Where on the edge of the ball he stands, as an angle, and how far above his feet his eyes are. */
const [HOME, EYES] = [-2.085, 27];

/** He looks at it for a while. Then, from when his arm sets out, when it is there, when it has the sock, when it leaves, when it is home and when he has the sock on, in ms. */
const LOOKS = 1500;
const [THERE, HAS, LEAVES, BACK, ON] = [750, 900, 1050, 1850, 2050];
/** And how long he is glad about it. */
const GLAD = 2600;

/** How near a lamp dazzles him: the visitor's to his eyes, in dots, and a scout's to his feet, as a share of the ball's radius. */
const [DAZZLES, NEAR] = [24, 0.42];

export class Neighbour {
  /** `glad` is told once he has his sock on. */
  constructor(glad) {
    this.glad = glad;
    this.wornAt = undefined;
    this.startOver();
  }

  /** A sock that nobody has seen yet, unless he wears it. */
  startOver() {
    this.seenAt = undefined;
    this.reachesAt = undefined;
  }

  get worn() {
    return this.wornAt !== undefined;
  }

  /** `now` a light fell on his sock. */
  spot(now) {
    this.seenAt ??= now;
  }

  /** Puts it on him without any of that, for a visitor who wants no motion. */
  dress() {
    this.wear(-Infinity);
  }

  wear(at) {
    if (this.worn) return;
    this.wornAt = at;
    this.glad();
  }

  /** How long his arm has been out, or nothing. */
  since(now) {
    return this.worn || this.reachesAt === undefined ? -1 : now - this.reachesAt;
  }

  /** Whether the sock lies where he lost it, and somebody has seen it there. */
  lies(now) {
    return !this.worn && this.seenAt !== undefined && this.since(now) < HAS;
  }

  /** He goes for it when it is `quiet`, with nobody on their way round. */
  think(now, quiet) {
    if (this.since(now) > ON) this.wear(now);
    else if (quiet && this.seenAt !== undefined && now - this.seenAt > LOOKS) this.reachesAt ??= now;
  }

  /**
   * Draws him on a ball at `{ x, y, R }`. He looks at `lamp`, where a visitor
   * points to, or else at the first of the `scouts` under way: both are places
   * seen from the middle of the ball, a scout with a `lamp` of their own.
   */
  draw(P, { x: ox, y: oy, R }, { t, still, now, lamp, scouts }) {
    const edge = (a) => -Math.sqrt(Math.max(0, R * R - a * a));
    const across = Math.round(Math.cos(HOME) * R);
    const [x, y] = [ox + across, Math.round(oy + edge(across)) + 1];
    const from = ([a, b]) => [a - across, b - edge(across)];
    const q = still ? -1 : this.since(now);
    const glad = !still && this.worn && now - this.wornAt < GLAD;

    const near = lamp && from(lamp);
    const dazzled = (near && Math.hypot(near[0], near[1] + EYES) < DAZZLES) || scouts.some((scout) => Math.hypot(...from(scout.lamp)) < R * NEAR);
    const seen = near || (scouts.length && from([scouts[0].x, scouts[0].y]));
    const to = seen && [seen[0], seen[1] + EYES];
    const far = to && (Math.hypot(...to) || 1);
    // His bare foot is off the ground a good deal
    const step = t % 5600;
    const cold = !this.worn && !still && q < 0 && step < 1500 ? Math.abs(Math.sin((step / 1500) * 9.42)) * 4 : 0;

    let look = cold ? [0.5, 1] : [Math.sin(t / 1700), 0];
    if (q >= 0) look = [0.7, 0.8];
    else if (to) look = to.map((v) => v / far);
    let eyes = !still && Math.floor(t / 130) % 29 === 0 ? 'shut' : 'open';
    if (glad) eyes = 'glad';
    else if (q >= 0) eyes = 'open';
    else if (dazzled) eyes = 'squint';
    let right = dazzled ? [8, -11, 5, 2] : [7, 6];
    if (q >= 0) right = undefined;
    else if (glad) right = [9, -9, 2, 2];

    const hop = glad ? Math.abs(Math.sin(t / 150)) * 5 : 0;
    const shoulder = local(P, x, y - hop, {
      floor: (a) => edge(across + a) - edge(across),
      socks: [1, this.worn ? 1 : 0, 1],
      lift: [0, cold, 0],
      left: glad ? [-9, -9, -2, 2] : [-7, 6],
      right, eyes, look,
    });
    if (q > 0) this.fetch(P, shoulder, [ox + LOST[0] * R, oy + LOST[1] * R - 6], q, R);
  }

  /** Out goes the arm from `[x, y]`, and back it comes with something in it. */
  fetch(P, [x, y], sock, q, R) {
    const out = q < LEAVES ? ease(q / THERE) : 1 - ease((q - LEAVES) / (BACK - LEAVES));
    if (out <= 0) return;
    const hand = [lerp(x, sock[0], out), lerp(y, sock[1], out)];
    const sag = R * 0.1 * out;
    if (q >= HAS) lost(P, hand[0], hand[1] + 8);
    reach(P, [x + 1, y], [lerp(x, hand[0], 0.3) - sag, lerp(y, hand[1], 0.7) + sag], hand, q >= HAS || out > 0.97);
  }
}
