// The three regulars of floor 3, made of code. Each has a space of its own to
// stand in, and is lit by the torch in front of it.
// See docs/distribution/website.md *The page*.
import { FONT, shades } from '../paints.js';
import { clamp, lerp, rnd } from '../pixels.js';
import { along, bend, eye, unit } from './code.js';

/** The space each of them has, in its own pixels, and where its feet are in it. */
export const LAIR = { w: 620, h: 640 };
export const SOLE = 622;
/** The characters that fill that space, and where the first of them is. */
export const GRID = { cols: 69, rows: 43, x: 4, y: 4 };

const DARK = '#0b0a16';
/** The box round a line `r` thick. */
const round = ([ax, ay], [bx, by], r) => [Math.min(ax, bx) - r, Math.min(ay, by) - r, Math.max(ax, bx) + r, Math.max(ay, by) + r];
const towards = (v) => clamp(v / 200, -1, 1);
/** Whether they have their eyes shut for a moment. */
const blinks = (t) => Math.floor(t / 260) % 15 === 0;

// ---- Off-by-One: twenty-one rows long. The last one has been running to catch up for years

/** The way it goes: along the floor, and back and forth up the wall. A point every few pixels. */
const TRAIL = (() => {
  const step = 4;
  const way = [];
  const straight = (ax, ay, bx, by) => {
    const n = Math.hypot(bx - ax, by - ay) / step;
    for (let i = 0; i < n; i += 1) way.push([lerp(ax, bx, i / n), lerp(ay, by, i / n)]);
  };
  const turn = (x, y, r, from, to) => {
    const n = (Math.abs(to - from) * r) / step;
    for (let i = 0; i < n; i += 1) {
      const angle = lerp(from, to, i / n);
      way.push([x + Math.cos(angle) * r, y + Math.sin(angle) * r]);
    }
  };
  const down = Math.PI / 2;
  straight(112, 544, 486, 548);
  turn(486, 460, 88, down, -down);
  straight(486, 372, 186, 372);
  turn(186, 297, 75, down, down * 3);
  straight(186, 222, 494, 222);
  turn(494, 151, 71, down, -down);
  straight(494, 80, -80, 90);
  return Object.assign(way, { step });
})();
const ROWS = 21;
const CRAWLER = { head: [252, 186, 70], odd: [128, 200, 84], even: [204, 220, 86], late: [250, 104, 70], leg: [232, 150, 74] };

/** Where the head and each row of it are, and how big. */
function crawl(t) {
  return Array.from({ length: ROWS + 1 }, (_, k) => {
    const late = k === ROWS ? 30 + Math.abs(Math.sin(t / 620)) * 30 : 0;
    const i = Math.min(TRAIL.length - 2, Math.round((k * 83 + (k ? 16 : 0) + late) / TRAIL.step));
    const [x, y] = TRAIL[i];
    const [dx, dy] = [TRAIL[i + 1][0] - x, TRAIL[i + 1][1] - y];
    const far = Math.hypot(dx, dy) || 1;
    const wave = Math.sin(t / 330 - k * 0.62) * (k ? 8 : 4);
    return [x - (dy / far) * wave, y + (dx / far) * wave, k ? 48 - k * 0.5 : 63];
  });
}

function offByOne(it, t, torch) {
  const rows = crawl(t);
  const skin = (k) => {
    if (k === 0) return CRAWLER.head;
    if (k === ROWS) return CRAWLER.late;
    return k & 1 ? CRAWLER.odd : CRAWLER.even;
  };
  it.clear();
  rows.forEach(([x, y, r], k) => it.fill([x - r, y - r, x + r, y + r], (px, py) => {
    const [dx, dy] = [(px - x) / r, (py - y) / r];
    const d = dx * dx + dy * dy;
    return d < 1 && [unit(dx, dy, Math.sqrt(1 - d)), skin(k)];
  }, torch, t, { gloss: 0.7, fill: 1.05 }));
  rows.forEach(([x, y, r], k) => {
    for (const side of [-19, 19]) {
      const swing = Math.sin(t / 150 - k * 0.8 + side) * 11;
      const leg = [[x + side, y + r - 8], [x + side * 1.3 + swing, y + r + 20]];
      it.fill(round(...leg, 6), (px, py) => along(px, py, ...leg[0], ...leg[1])[0] < 6 && [unit(-0.4, 0.2, 0.8), CRAWLER.leg], torch, t, { letter: swing > 0 ? '\\' : '/' });
    }
  });
  const [x, y] = rows[0];
  for (const side of [-1, 1]) {
    const feeler = [[x + side * 20, y - 52], [x + side * 40 - 22, y - 112 + Math.sin(t / 260 + side) * 8]];
    it.fill(round(...feeler, 7), (px, py) => along(px, py, ...feeler[0], ...feeler[1])[0] < 7 && [unit(0, 0, 1), CRAWLER.head], torch, t);
  }
  return { rows, eyes: [{ x: x - 30, y: y - 14 }, { x: x + 16, y: y - 16 }] };
}

/** Its rows have numbers, and it has two eyes that follow the light. */
function countRows(g, { rows, eyes }, { dot, torch, t, awake }) {
  g.font = `700 28px ${FONT.code}`;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  g.lineJoin = 'round';
  g.lineWidth = 9;
  g.strokeStyle = '#14121c';
  rows.forEach(([x, y], k) => {
    if (!k) return;
    g.strokeText(String(k), x, y + 1);
    g.fillStyle = k === ROWS ? '#ffd98a' : '#fff6d8';
    g.fillText(String(k), x, y + 1);
  });
  for (const { x, y } of eyes) eye(g, x, y, 5, dot, { x: towards(torch[0] - x), y: towards(torch[1] - y), shut: !awake && blinks(t) });
}

// ---- Heisenbug: a sheet full of questions, which is not there when somebody looks

const ASKS = '???¿?!';
const SHEET = [170, 204, 250];

/** `x` is where it floats, and `seen` how hard somebody is looking at it, from 0 to 1. */
function heisenbug(it, t, torch, { x, seen }) {
  const size = 172;
  const bob = Math.sin(t / 700) * 10;
  const y = 262 + bob;
  const ripple = (px) => Math.sin(px / 29 + t / 260);
  const arms = [-1, 1].map((side) => [side, x + side * 150, y + 92, x + side * 226, y + 44 + Math.sin(t / 300 + side) * 26]);
  it.clear();
  for (let j = 0; j < it.rows; j += 1) {
    for (let i = 0; i < it.cols; i += 1) {
      if (seen > 0 && rnd(i, j + 5) < seen * 1.04) continue;
      const [px, py] = [it.x + i * 9, it.y + j * 15];
      const [u, v] = [(px - x) / size, (py - y) / size];
      let normal = null;
      if (Math.abs(u) < 1 && v < 0 && u * u + v * v < 1) normal = unit(u, v, Math.sqrt(1 - u * u - v * v));
      else if (Math.abs(u) < 1 && v >= 0 && py < 578 + bob + ripple(px) * 22) normal = unit(u + ripple(px) * 0.3 * Math.min(1, v), 0.1, Math.sqrt(1 - u * u));
      else {
        for (const [side, ...arm] of arms) {
          const [far, k] = along(px, py, ...arm);
          if (far < 27 - k * 6) normal = unit(side * 0.4, -0.3, 0.8);
        }
      }
      if (!normal) continue;
      const fade = 1 - clamp((py - 500) / 110, 0, 1) * 0.5;
      const letter = ASKS[Math.floor(rnd(i, j + Math.floor(t / 900 + rnd(j, i))) * ASKS.length)];
      it.shade(i, j, normal, SHEET.map((c) => c * fade), torch, t, { fill: 1.2, gloss: 0.5, letter });
    }
  }
  return { x, y };
}

/** Two holes in the sheet, and somebody behind them who watches the visitor's light. */
function peer(g, { x, y }, { dot, wisp, seen }) {
  if (seen >= 0.6) return;
  for (const side of [-1, 1]) {
    const middle = x + side * 54 - 8;
    g.fillStyle = DARK;
    for (let j = -7; j <= 7; j += 1) {
      const half = Math.round(Math.sqrt(1 - (j / 7.6) ** 2) * 5) * dot;
      g.fillRect(middle - half, y + j * dot, half * 2, dot + 0.6);
    }
    g.fillStyle = '#fff6d8';
    g.fillRect(middle - dot * 2 + Math.round(towards(wisp[0] - x) * 2) * dot, y - dot * 4, dot * 2, dot * 3);
  }
}

// ---- Merge hydra: one body, and two heads that have been arguing about the same line

const [OURS, THEIRS, HORN] = [[92, 156, 250], [255, 146, 66], [252, 230, 176]];
const tint = (skin, by) => skin.map((c) => c * by);

function hydra(it, t, torch) {
  const [a, b] = [Math.sin(t / 640), Math.sin(t / 560 + 2)];
  const heads = [[190 + a * 14, 226 + b * 10], [448 - b * 14, 196 + a * 10]];
  const necks = [
    bend([[290, 560], [104, 540], [76, 346], [heads[0][0] - 44, heads[0][1] + 26]], 12),
    bend([[380, 556], [566, 532], [584, 326], [heads[1][0] + 44, heads[1][1] + 26]], 12),
  ];
  const tail = bend([[480, 578], [566, 604], [612, 560], [596, 474 + a * 14]], 10);
  const paint = (box, part, letter) => it.fill(box, part, torch, t, { letter, gloss: 0.5, fill: 1.1 });
  it.clear();
  for (const q of [1, 0]) {
    const [x, y] = heads[q];
    const skin = q ? THEIRS : OURS;
    // Both look inwards, at each other
    const side = q ? -1 : 1;
    const letter = q ? '>' : '<';
    for (const z of [1, 0]) {
      const horn = [[x - side * (20 + z * 24), y - 42], [x - side * (40 + z * 30), y - 86 + z * 14]];
      paint(round(...horn, 10), (px, py) => along(px, py, ...horn[0], ...horn[1])[0] < 10 && [unit(-0.2, -0.6, 0.7), HORN], '^');
    }
    const wide = 9 + Math.max(0, Math.sin(t / 420 + q * 3.1)) * 21;
    for (const z of [1, -1]) {
      const jaw = [[x + side * 32, y + 13 + z * 11], [x + side * 104, y + 15 + z * wide]];
      paint(round(...jaw, 20), (px, py) => {
        const [far, k] = along(px, py, ...jaw[0], ...jaw[1]);
        return far < 20 - k * 7 && [unit(side * 0.3, z * 0.5 - 0.2, 0.8), tint(skin, z > 0 ? 0.82 : 1.1)];
      }, letter);
    }
    paint([x - 68, y - 55, x + 68, y + 55], (px, py) => {
      const [u, v] = [(px - x) / 68, (py - y) / 55];
      const d = u * u + v * v;
      return d < 1 && [unit(u, v, Math.sqrt(1 - d)), tint(skin, 1.06)];
    }, letter);
    necks[q].slice(1).forEach((to, k) => {
      const from = necks[q][k];
      const r = 48 - k * 1.5;
      paint(round(from, to, r), (px, py) => {
        // Where they meet the body, each keeps to its own side
        if (q ? px <= 390 : px >= 320) return null;
        const [far, l] = along(px, py, ...from, ...to);
        if (far >= r) return null;
        const ring = Math.floor(k * 7 + l * 7) % 4 === 0;
        return [unit((px - lerp(from[0], to[0], l)) / r, (py - lerp(from[1], to[1], l)) / r, Math.sqrt(1 - (far / r) ** 2)), ring ? tint(skin, 0.74) : skin];
      }, letter);
    });
  }
  for (const foot of [226, 440]) {
    paint([foot - 50, 586, foot + 50, 630], (px, py) => ((px - foot) / 50) ** 2 + ((py - 608) / 22) ** 2 < 1 && [unit((px - foot) / 70, -0.6, 0.7), foot < 300 ? OURS : THEIRS], '=');
  }
  paint([148, 450, 520, 613], (px, py) => {
    const [u, v] = [(px - 334) / 186, (py - 548) / 98];
    const d = u * u + v * v;
    if (d >= 1) return null;
    const mix = clamp((px - 210) / 250, 0, 1);
    const belly = Math.abs(u) < 0.5 && v > -0.25;
    return [unit(u, v, Math.sqrt(1 - d)), OURS.map((c, i) => lerp(c, THEIRS[i], mix) * (belly ? 1.12 : 0.82))];
  }, '=');
  tail.slice(1).forEach((to, k) => {
    const r = 28 - k * 2.4;
    paint(round(tail[k], to, r), (px, py) => along(px, py, ...tail[k], ...to)[0] < r && [unit(0.2, -0.5, 0.8), THEIRS], '=');
  });
  return { heads, eyes: heads.map(([x, y], q) => ({ x: x + (q ? -16 : 16), y: y - 18, side: q ? -1 : 1 })) };
}

const CROSS = shades('#fffbe0', '#ffe9a0', '#f2c04a', '#b8762a');

/** An eye for each head, under one angry brow. */
function glare(g, { eyes }, { dot, torch, t, awake }) {
  for (const { x, y, side } of eyes) {
    eye(g, x, y, 6, dot, { x: side, y: towards(torch[1] - y), shut: !awake && blinks(t), colours: CROSS });
    g.fillStyle = DARK;
    for (let i = -6; i <= 6; i += 1) g.fillRect(x + i * dot, y - dot * 6 + Math.round(i * side * 0.5) * dot, dot + 0.6, dot * 2);
  }
}

/**
 * Each of them: `shape` fills a creature and says where its parts are, `face`
 * draws on top of it when it has been printed, `hit` is where the blow lands,
 * `pose` is the moment it stands still at, and `remains` is what it was all along.
 */
export const MONSTERS = {
  one: { shape: offByOne, face: countRows, hit: [112, 544], pose: 700, remains: [
    '....KKKKKKK....',
    '..KKOOOOoooKK..',
    '.KOOooooooooPK.',
    '.KOoWKooKWoopK.',
    'KOooKKooKKoooPK',
    'KoooooooooooopK',
    'KooWWWoooWooopK',
    'KoooooWooWooopK',
    'KooWWWoooWoopPK',
    '.KoWoooooWooPK.',
    '.KoWWWoooWoppK.',
    '..KKopppppPKK..',
    '....KKKKKKK....',
    '....KzK.KzK....',
    '....KKK.KKK....',
  ] },
  two: { shape: heisenbug, face: peer, hit: [320, 330], pose: 700, remains: [
    'KKKKK.........KKKKK',
    'KUUUKKKKKKKKKKKUUUK',
    'KUKKKwwwwwwwwwKKKUK',
    'KUKwwWWWWWWWWWwwKUK',
    'KUKwWWKKWWWKKWWwKUK',
    'KUKwWWKKWWWKKWWwKUK',
    'KUKwWWWWWWWWWWWwKUK',
    'KUKwWHWKKKKKWHWwKUK',
    'KUKwWWWWKHKWWWWwKUK',
    'KUKKKwwwwKwwwwKKKUK',
    'KUUUKKKKKKKKKKKUUUK',
    'KKKKK.........KKKKK',
    '.KzK...........KzK.',
    '.KKK...........KKK.',
  ] },
  three: { shape: hydra, face: glare, hit: [330, 420], pose: 300, remains: [
    '...KKKKK........',
    '..KUuuuuK.......',
    '.KUuuWKuuK......',
    '.KuuuKKuuK......',
    '.KuuuuuuuK....K.',
    '..KKKuuuuK...KoK',
    '....KuuuuKKKKooK',
    '...KUuuuAAAooooK',
    '...KuuuAAAoooooK',
    '...KuuuAAAooooK.',
    '...KKuuKKKooKKK.',
    '....KzK...KzK...',
    '....KKK...KKK...',
  ] },
};
