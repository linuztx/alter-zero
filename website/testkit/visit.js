// The whole landing page, open in the stand-in browser with everything on it
// where it really is. See docs/distribution/website.md *Working on it*.
import { browser } from './browser.js';

/** `count` boxes in rows of `across`, each so far from the last. */
const grid = (count, across, [left, top, wide, high], [right, down]) =>
  Array.from({ length: count }, (_, i) => [left + (i % across) * right, top + Math.floor(i / across) * down, wide, high]);

// Where things are, near enough: left, top, width, height, for each that fits the selector. Anything
// that isn't here is where the thing round it is, and the first line that fits counts.
export const WIDE = {
  size: [1440, 900],
  places: [
    ['.board', [[72, 474, 652, 165], [72, 10269, 560, 188]]],
    ['.stage', [[72, 1433, 1296, 528]]], ['.paper', [[72, 2095, 1296, 410]]],
    ['.found', [[72, 3241, 430, 232]]], ['.chest', grid(14, 5, [578, 2943, 153, 218], [159, 251])], ['.heap', [[72, 3527, 320, 226]]],
    ['.ring', [[72, 4363, 548, 832]]], ['.leaf', [[702, 4827, 616, 320]]],
    ['.key', [[78, 5907, 105, 176], [183, 5907, 105, 176], [720, 5907, 105, 176], [825, 5907, 105, 176]]],
    ['.keys', [[72, 5827, 1296, 476]]], ['.watch', [[832, 6498, 536, 401]]],
    ['.map', [[72, 7465, 1296, 474]]],
    ['.oil', [...grid(4, 4, [72, 8910, 117, 184], [117, 0]), ...grid(2, 2, [658, 8910, 117, 184], [117, 0]), ...grid(7, 7, [72, 9144, 117, 184], [117, 0]), ...grid(3, 3, [72, 9379, 117, 184], [117, 0])]],
    ['.hearth', [[920, 8885, 448, 678]]], ['.label', [[449, 9382, 443, 154]]],
    ['.meadow', [[688, 9999, 680, 575]]], ['.sheet', [[72, 10618, 560, 336]]],
    ['.slab', [869, 2597, 3837, 5271, 6991, 8378, 9635].map((top) => [0, top, 1440, 268])],
    ['.hero', [[0, 0, 1440, 869]]],
    ['section, footer', [[1137, 1460], [2865, 973], [4105, 1165], [5539, 1452], [7259, 1119], [8646, 989], [9903, 1115]].map(([top, high]) => [0, top, 1440, high])],
    ['.dungeon', [[0, 0, 1440, 11064]]],
  ],
};
export const PHONE = {
  size: [390, 844],
  places: [
    ['.board', [[20, 442, 350, 298], [20, 14233, 350, 298]]],
    ['.stage', [[20, 2048, 350, 636]]], ['.paper', [[12, 2988, 366, 555]]],
    ['.found', [[12, 4120, 366, 200]]], ['.chest', grid(14, 3, [20, 4346, 117, 153], [117, 169])], ['.heap', [[0, 0, 0, 0]]],
    ['.ring', [[20, 5991, 350, 452]]], ['.leaf', [[0, 0, 0, 0]]],
    ['.key', [[20, 7870, 88, 124], [108, 7870, 88, 124], [195, 8054, 88, 124], [283, 8054, 88, 124]]],
    ['.keys', [[20, 7801, 350, 552]]], ['.watch', [[12, 8762, 366, 519]]],
    ['.map', [[12, 9963, 366, 648]]],
    ['.oil', [...grid(4, 4, [20, 12677, 88, 148], [88, 0]), ...grid(2, 4, [20, 12872, 88, 148], [88, 0]), ...grid(7, 4, [20, 13067, 88, 148], [88, 162]), ...grid(3, 4, [20, 13423, 88, 148], [88, 0])]],
    ['.hearth', [[20, 12125, 350, 372]]], ['.label', [[12, 12497, 366, 134]]],
    ['.meadow', [[20, 14531, 350, 300]]], ['.sheet', [[12, 14861, 366, 354]]],
    ['.slab', [1300, 3635, 5350, 6979, 9365, 11537, 13643].map((top) => [0, top, 390, 222])],
    ['.hero', [[0, 0, 390, 1300]]],
    ['section, footer', [[1522, 2113], [3857, 1493], [5572, 1407], [7201, 2164], [9587, 1950], [11759, 1885], [13865, 1812]].map(([top, high]) => [0, top, 390, high])],
    ['.dungeon', [[0, 0, 390, 15732]]],
  ],
};

let visits = 0;

/** The page as a visitor finds it: the real index.html, with everything started. */
export async function visit({ place = WIDE, before = () => {}, ...options } = {}) {
  let page;
  let known = new Map();
  const find = (element) => {
    for (const [selector, boxes] of place.places) {
      const owner = element.closest(selector);
      if (owner) return boxes[page.findAll(selector).indexOf(owner)];
    }
    return [0, 0, ...place.size];
  };
  const layout = (element) => {
    if (!known.has(element)) known.set(element, find(element));
    return known.get(element);
  };
  const [width, height] = place.size;
  page = browser('index.html', { width, height, layout, positioned: '.dungeon, section, footer, .hero, .slab', fps: 10, ...options });
  /** Somebody turns their phone, or drags the window's edge. */
  page.become = (other) => {
    place = other;
    known = new Map();
    page.resize(...other.size);
  };
  before(page);
  visits += 1;
  await import(`../public/js/main.js?visit=${visits}`);
  await page.advance(300);
  return page;
}

export const says = (page, selector) => page.find(selector).textContent.replace(/\s+/g, ' ').trim();
export const told = (page) => says(page, '.says');
export const pressed = (page, name) => page.findAll(`button[data-${name}]`).filter((button) => button.getAttribute('aria-pressed') === 'true').map((button) => button.dataset[name]);
export const shown = (page, selector, name) => page.findAll(`${selector}[data-on=true]`).map((element) => element.dataset[name]);

/** What to call a canvas by when it lets a test down. */
export const home = ({ parentNode }) => `${parentNode.closest('[id]')?.id || 'a passage'} ${parentNode.className}`;

/** Scrolls until a part of the page is in the middle of the window, or begins near its top, and stays there a while. */
export async function go(page, selector, ms = 600) {
  const { top, height } = page.find(selector).getBoundingClientRect();
  page.scrollTo(top + page.scrollY - Math.max(100, (page.height - height) / 2));
  await page.advance(ms);
}

/** Whether a visitor could press it: some buttons are only there to answer a question that hasn't been asked. */
export const there = (button) => !button.closest('[hidden], [data-on=false]');
