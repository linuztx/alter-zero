// Sparks made of type, for when a command has been copied.
// See docs/distribution/website.md *How it is drawn*.
import { FONT } from '../paints.js';
import { rnd } from '../pixels.js';

/** Embers, cream and gold. */
const HUES = ['#ffcf3f', '#ff8a3d', '#fff6d8'];
const MOST = 300;

export class Sparks {
  constructor() {
    this.flying = [];
  }

  /** Throws `n` of them up from a point, in CSS pixels. */
  throw(x, y, n) {
    const now = performance.now();
    for (let i = 0; i < n; i += 1) {
      const angle = -Math.PI / 2 + (rnd(i, now) - 0.5) * 2.6;
      const speed = 0.08 + rnd(i, 2 + now) * 0.3;
      this.flying.push({
        x, y, now,
        vx: Math.cos(angle) * speed,
        vy: Math.sin(angle) * speed,
        life: 900 + rnd(i, 5) * 1100,
        hue: HUES[i % HUES.length],
        letter: "*+o'.*"[i % 6],
      });
    }
    this.flying = this.flying.slice(-MOST);
  }

  draw(g, t) {
    this.flying = this.flying.filter((spark) => t - spark.now < spark.life);
    if (!this.flying.length) return;
    g.font = `700 20px ${FONT.code}`;
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    for (const { x, y, now, vx, vy, life, hue, letter } of this.flying) {
      // A frame can be older than the press that threw them
      const age = Math.max(0, t - now);
      const k = age / life;
      // Fast at first, then held back by the air
      const far = 840 * (1 - Math.exp(-age / 420));
      g.globalAlpha = 1 - k * k;
      g.fillStyle = hue;
      g.fillText(k > 0.7 ? '.' : letter, x + vx * far + Math.sin(age / 130 + x) * 6, y + vy * far + age * age * 0.00003);
    }
    g.globalAlpha = 1;
    g.textAlign = 'left';
  }
}
