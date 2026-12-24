// The trail camera's pictures, developed in green letters with what the night
// does to them. See docs/distribution/website.md *The page*.
import { dial, kept, say } from '../page.js';
import { FONT } from '../paints.js';
import { Pix, clamp, rnd } from '../pixels.js';
import { NEGATIVE, SHOTS } from './shots.js';

/** A picture is this many letters across and down, with two dots of its negative to a letter each way. */
const [ACROSS, DOWN] = NEGATIVE.map((dots) => dots / 2);
/** Letters from the darkest to the lightest. */
const LETTERS = '  .,:;-~+=*x%#@$';
const DARK = '#04120a';
const FLASH = 260;

export class Camera {
  constructor(camp, section) {
    this.camp = camp;
    this.canvas = section.querySelector('.case canvas');
    this.note = section.querySelector('.note');
    this.print = kept();
    this.taken = -Infinity;
    this.press = dial(section, 'shot', (name) => this.look(name, performance.now()));
    this.look('up');
    camp.stage.play(this.canvas, 14, (t, still) => this.draw(t, still));
  }

  look(name, now = -Infinity) {
    this.name = name;
    this.taken = now;
    this.press(name);
    say(this.note, SHOTS[name].note);
    this.canvas.setAttribute('aria-label', `Night picture made of green letters. ${SHOTS[name].seen}`);
    this.camp.stage.changed();
  }

  draw(t, still) {
    const { name } = this;
    const { g, w, h } = this.camp.paper(this.canvas);
    const small = w < 500;
    const bar = small ? 26 : 38;
    const high = h - bar;
    const scale = Math.min(devicePixelRatio || 1, 2);
    const loaded = document.fonts.check(`700 12px ${FONT.code}`);
    const print = this.print([w, high, scale, loaded, name], () => develop(SHOTS[name].paint, w, high, scale));
    g.fillStyle = DARK;
    g.fillRect(0, 0, w, h);
    // Now and then the picture slips
    g.drawImage(print, !still && Math.floor(t / 90) % 41 === 0 ? 5 : 0, 0, w, high);
    if (!still) noise(g, w, high, t, t - this.taken);

    g.fillStyle = DARK;
    g.fillRect(0, high, w, bar);
    g.fillStyle = '#c9ffd6';
    g.font = `600 ${small ? 12 : 17}px ${FONT.code}`;
    g.textBaseline = 'middle';
    const stamp = (text, x, align) => {
      g.textAlign = align;
      g.fillText(text, x, h - bar / 2 + 1);
    };
    stamp('CAM 2', 14, 'left');
    stamp('6 C', w * 0.36, 'center');
    stamp(`IMG_000${Object.keys(SHOTS).indexOf(name) + 4}`, w * 0.62, 'center');
    stamp(SHOTS[name].time, w - 14, 'right');
    g.textAlign = 'left';
  }
}

/** Types a negative out, `w` by `h` CSS pixels: a brighter place gets a denser letter. */
function develop(paint, w, h, scale) {
  const negative = new Pix(...NEGATIVE);
  paint(negative);
  const print = document.createElement('canvas');
  print.width = w * scale;
  print.height = h * scale;
  const g = print.getContext('2d');
  const [wide, high] = [w / ACROSS, h / DOWN];
  g.scale(scale, scale);
  g.font = `700 ${Math.max(5, high * 1.16)}px ${FONT.code}`;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  for (let y = 0; y < DOWN; y += 1) {
    for (let x = 0; x < ACROSS; x += 1) {
      const corner = Math.hypot((x - ACROSS / 2) / ACROSS, (y - DOWN / 2) / 52);
      const v = clamp(brightness(negative, x * 2, y * 2) * 1.12 - corner * 0.1 + (rnd(x, y) - 0.5) * 0.07, 0, 1);
      const letter = LETTERS[Math.min(15, Math.floor(v * 16))];
      if (letter === ' ') continue;
      if (v > 0.5) {
        g.fillStyle = `rgba(120, 255, 150, ${(v - 0.5) * 0.34})`;
        g.fillRect(x * wide, y * high, wide + 0.5, high + 0.5);
      }
      const lit = v ** 0.8;
      g.fillStyle = `rgb(${Math.floor(18 + lit * 190)}, ${Math.floor(70 + lit * 185)}, ${Math.floor(40 + lit * 160)})`;
      g.fillText(letter, (x + 0.5) * wide, (y + 0.54) * high);
    }
  }
  return print;
}

/** How bright four dots are together, from 0 to 1. */
function brightness(P, x, y) {
  let sum = 0;
  for (const [i, j] of [[0, 0], [1, 0], [0, 1], [1, 1]]) {
    const c = P.at(x + i, y + j);
    sum += (c & 255) * 0.3 + ((c >> 8) & 255) * 0.59 + ((c >> 16) & 255) * 0.11;
  }
  return sum / 1020;
}

/** Specks, a slow bright band, and the flash of a picture taken `age` ms ago. */
function noise(g, w, h, t, age) {
  g.font = `700 ${(h / DOWN) * 1.16}px ${FONT.code}`;
  g.textBaseline = 'middle';
  g.textAlign = 'left';
  g.fillStyle = 'rgba(150, 255, 175, 0.55)';
  const beat = Math.floor(t / 70);
  for (let i = 0; i < 46; i += 1) g.fillText("'.,:`"[i % 5], rnd(i, beat) * w, rnd(beat, i) * h);
  g.fillStyle = 'rgba(150, 255, 175, 0.07)';
  g.fillRect(0, ((t / 9) % (h + 128)) - 60, w, 46);
  if (age >= FLASH) return;
  g.fillStyle = `rgba(225, 255, 232, ${1 - Math.max(0, age) / FLASH})`;
  g.fillRect(0, 0, w, h);
}
