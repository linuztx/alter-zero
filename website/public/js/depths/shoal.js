// A shoal that swims in the shape of a zero. It opens up round the pointer and
// closes again. See docs/distribution/website.md *The page*.
import { FONT } from '../paints.js';
import { rnd } from '../pixels.js';

const COUNT = 280;
/** How near the pointer may come to a fish, in pixels. */
const SHY = 120;

export class Shoal {
  constructor() {
    this.fish = Array.from({ length: COUNT }, (_, i) => ({
      // Where round the zero it started, how far out of line it swims, how near it is to us, and how fast it goes
      start: ((i + rnd(i, 1) * 5) / COUNT) * 2 * Math.PI,
      stray: rnd(i, 2) + rnd(i, 3) - 1,
      near: rnd(i, 4),
      pace: 0.8 + rnd(i, 5) * 0.45,
      // There is always one
      way: i === 7 ? -1 : 1,
      // How far it has been scared off
      x: 0,
      y: 0,
    })).sort((a, b) => a.near - b.near);
  }

  /** Where a fish belongs at `t`, from the middle of a zero that is `rx` by `ry`, and how far round that is. */
  place(fish, t, rx, ry) {
    const a = fish.start + (fish.way * fish.pace * t) / 9000;
    const sway = Math.sin(t / 700 + fish.start * 9) * 5;
    const out = 1 + fish.stray * 0.3;
    return [Math.cos(a) * rx * out + sway * 0.6, Math.sin(a) * ry * out + sway, a];
  }

  /** Keeps a fish that belongs at `x`, `y` clear of a pointer at `px`, `py`, and lets it back once that has gone. */
  flee(fish, x, y, px, py) {
    const dx = x + fish.x - px;
    const dy = y + fish.y - py;
    const away = Math.hypot(dx, dy) || 1;
    const push = away < SHY ? ((SHY - away) / away) * 0.16 : 0;
    fish.x = (fish.x + dx * push) * 0.9;
    fish.y = (fish.y + dy * push) * 0.9;
  }

  draw(g, cx, cy, rx, ry, t, [px, py]) {
    g.font = `700 15px ${FONT.code}`;
    g.textBaseline = 'middle';
    g.textAlign = 'center';
    this.fish.forEach((fish, i) => {
      const [x, y, a] = this.place(fish, t, rx, ry);
      this.flee(fish, x, y, px - cx, py - cy);
      const heading = Math.atan2(Math.cos(a) * ry * fish.way + fish.y * 2, -Math.sin(a) * rx * fish.way + fish.x * 2);
      const size = 0.78 + fish.near * 0.42;
      g.save();
      g.translate(cx + x + fish.x, cy + y + fish.y);
      g.rotate(heading);
      // Never belly up
      g.scale(size, Math.abs(heading) > Math.PI / 2 ? -size : size);
      g.fillStyle = colour(fish, a);
      g.fillText(fish.way < 0 ? '><o>' : fish.near > 0.6 || i % 3 ? '><>' : '>->', 0, 0);
      g.restore();
    });
    g.textAlign = 'left';
  }
}

/** Brighter up on the left, where the light comes from, and the nearer it is. */
function colour({ way, near }, a) {
  if (way < 0) return '#ff7a5c';
  const light = 0.5 + Math.cos(a + 2.3) * 0.32 + near * 0.45;
  return light > 0.92 ? '#fffbe6' : light > 0.66 ? '#c9f5e6' : light > 0.4 ? '#79d3c8' : '#3da6a6';
}
