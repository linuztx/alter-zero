// Everything that burns: torches, the sparks off them, and the ring a torch is
// kept in. See docs/distribution/website.md *How it is drawn*.
import { FONT, INK, ramp } from '../paints.js';
import { grain, pickInk, rnd } from '../pixels.js';

/** From white-hot to nearly out. */
const FLAME = ramp('WYyopr');

/** A flame `w` dots to each side of `x` and about `h` high, standing on `base`. `colours` are its shades, hot to cold. */
export function flames(P, x, base, w, h, t, seed = 0, colours = FLAME) {
  for (let i = -w; i <= w; i += 1) {
    const side = Math.abs(i) / w;
    const tongue = 0.55 + 0.45 * Math.sin(i * 0.9 + t / 170 + seed) * Math.cos(i * 0.37 - t / 230);
    const high = h * (1 - side ** 1.7) * (0.62 + 0.38 * tongue) + 1;
    for (let y = 0; y < high; y += 1) {
      const lean = Math.round(Math.sin(t / 300 + y * 0.14 + seed) * y * 0.1);
      const cold = side * 2.4 + (y / high) * 5.2 + (rnd(i, Math.floor(t / 90) + y) - 0.5) * 0.9;
      P.dot(x + i + lean, base - y, pickInk(colours, cold, x + i, base - y));
    }
  }
}

/** A torch in an iron ring on the wall. One that isn't lit still has a thread of smoke. */
export function sconce(P, x, y, lit, t, colours = FLAME) {
  P.rect(x - 5, y + 9, 11, 3, INK.K);
  P.rect(x - 4, y + 9, 9, 1, INK.s);
  P.rect(x - 4, y + 10, 9, 1, INK.D);
  P.rect(x - 1, y + 12, 3, 6, INK.K);
  P.rect(x, y + 12, 1, 5, INK.d);
  P.rect(x - 3, y, 7, 17, INK.K);
  P.rect(x - 2, y + 1, 5, 14, INK.b);
  P.rect(x - 2, y + 1, 1, 14, INK.B);
  P.rect(x + 2, y + 1, 1, 14, INK.N);
  P.rect(x - 4, y - 3, 9, 5, INK.K);
  P.rect(x - 3, y - 2, 7, 3, INK.l);
  P.rect(x - 3, y, 7, 1, INK.b);
  if (lit) {
    flames(P, x, y - 3, 4, 15, t, x, colours);
    return;
  }
  P.rect(x - 2, y - 4, 5, 1, INK.X);
  if (Math.floor(t / 500) % 3) P.dot(x, y - 4, INK.P);
  for (let i = 0; i < 9; i += 1) {
    const age = (t / 2600 + i / 9) % 1;
    if (grain(i * 3, Math.floor(age * 40)) > age) P.dot(x + Math.round(Math.sin(age * 7 + i) * (1 + age * 3)), y - 6 - age * 22, INK.d);
  }
}

/** What a spark is, and how many ms until it is one again. */
const SPARKS = "*.'°+";
const SPARK = 2600;
/** As high as a spark goes, in CSS pixels. */
export const RISE = 260;

/** Sparks over a fire at `x`, `y`, in type. `colours` are CSS ones, for a fire that isn't orange. */
export function embers(g, x, y, t, count, colours = undefined) {
  g.font = `700 15px ${FONT.code}`;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  for (let i = 0; i < count; i += 1) {
    const age = (t / SPARK + i / count) % 1;
    g.globalAlpha = (1 - age) * 0.95;
    g.fillStyle = colours ? colours[1 + Math.floor(age * 2)] : `rgb(255 ${Math.round(210 - age * 110)} ${Math.round(110 - age * 70)})`;
    g.fillText(SPARKS[i % SPARKS.length], x + Math.sin(age * 7 + i * 2.4) * (8 + age * 46), y - 20 - age * 230);
  }
  g.globalAlpha = 1;
}
