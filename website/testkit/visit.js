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
    ['.panel', [[72, 419, 592, 168], [72, 7466, 544, 192]]], ['.intro', [[72, 80, 660, 507]]], ['.bell', [[948, 824, 420, 54]]],
    ['.front', grid(4, 4, [72, 1288, 303, 460], [331, 0])], ['.sheet', [[72, 1860, 1296, 365]]],
    ['.strip', grid(14, 14, [72, 2558, 84, 171], [93, 0])], ['.ticked', [[72, 2799, 480, 384]]], ['.soup', [[592, 2743, 776, 476]]],
    ['.slip', [[84, 3541, 165, 184], [261, 3525, 165, 184], [439, 3525, 165, 184]]], ['.pass', [[72, 3525, 544, 720]]],
    ['#orders .screen', [[680, 3549, 664, 640]]], ['.case', [[656, 3481, 712, 764]]],
    ['.burner', grid(4, 4, [72, 4569, 312, 112], [328, 0])], ['.dish', grid(4, 4, [82, 5017, 121, 185], [133, 0])], ['.guard', [[672, 4729, 680, 478]]], ['.range', [[72, 4713, 540, 510]]],
    ['.chops', [[72, 5629, 1296, 328]]], ['.pot', [[88, 5995, 400, 180]]], ['.shut', [[72, 5979, 1296, 212]]],
    ['.key', [...grid(6, 6, [102, 6778, 101, 60], [111, 0]), ...grid(7, 7, [102, 6875, 101, 60], [111, 0]), ...grid(3, 3, [102, 6971, 101, 60], [111, 0])]],
    ['.lights', [[102, 6691, 764, 60]]], ['.coins', [[765, 6778, 101, 60]]], ['.tray', [[434, 6945, 432, 132]]], ['.doze', [[600, 6525, 108, 72]]], ['.casing', [[72, 6581, 824, 518]]],
    ['[data-name]', [[964, 6707, 376, 32]]], ['.stub', [[936, 6603, 432, 304]]], ['.line', [[936, 6919, 432, 180]]], ['#tickets .head', [[72, 6409, 1296, 90]]],
    ['.bill', [[1016, 7305, 352, 516]]], ['.lift', [[708, 7271, 216, 216]]], ['.last', [[0, 7494, 1440, 444]]],
    ['.lane', [[0, 1036, 72, 1239], [1368, 2399, 72, 819], [0, 3343, 72, 956], [1368, 4423, 72, 850], [0, 5397, 72, 840], [1368, 6361, 72, 778], [0, 7261, 72, 432]]],
    ['.gap', [912, 2275, 3219, 4299, 5273, 6237, 7139].map((top) => [0, top, 1440, 124])],
    ['.hero', [[0, 0, 1440, 912]]],
    ['section, footer', [[1036, 1239], [2399, 819], [3343, 956], [4423, 850], [5397, 840], [6361, 778], [7263, 786], [7914, 136]].map(([top, high]) => [0, top, 1440, high])],
    ['.ramen', [[0, 0, 1440, 8050]]],
  ],
};
export const PHONE = {
  size: [390, 844],
  places: [
    ['.panel', [[20, 405, 350, 275], [20, 12163, 350, 275]]], ['.intro', [[20, 80, 350, 600]]], ['.bell', [[20, 1222, 336, 92]]],
    ['.front', grid(4, 2, [20, 1862, 168, 354], [182, 448])], ['.sheet', [[14, 3012, 362, 527]]],
    ['.strip', grid(14, 14, [20, 4015, 75, 132], [84, 0])], ['.ticked', [[20, 4503, 350, 384]]], ['.soup', [[20, 4177, 350, 300]]],
    ['.slip', [[26, 5294, 107, 166], [141, 5278, 107, 166], [257, 5278, 107, 166]]], ['.pass', [[20, 5278, 350, 490]]],
    ['#orders .screen', [[28, 5854, 334, 600]]], ['.case', [[10, 5803, 370, 695]]],
    ['.burner', grid(4, 2, [14, 6963, 176, 201], [186, 215])], ['.dish', grid(4, 4, [18, 7636, 82, 158], [91, 0])], ['.guard', [[20, 7845, 350, 500]]], ['.range', [[10, 7411, 370, 396]]],
    ['.chops', [[10, 8992, 370, 552]]], ['.pot', [[36, 9582, 318, 180]]], ['.shut', [[20, 9566, 350, 606]]],
    ['.key', [...grid(4, 2, [30, 11119, 160, 54], [170, 62]), ...grid(2, 2, [30, 11278, 160, 54], [170, 0]), ...grid(3, 3, [30, 11375, 103, 54], [113, 0]), ...grid(4, 2, [30, 11437, 160, 54], [170, 62]), ...grid(3, 3, [30, 11596, 103, 54], [113, 0])]],
    ['.lights', [[30, 11033, 330, 48]]], ['.coins', [[0, 0, 0, 0]]], ['.tray', [[30, 11666, 330, 112]]], ['.doze', [[235, 10887, 80, 54]]], ['.casing', [[10, 10929, 370, 865]]],
    ['[data-name]', [[42, 10741, 306, 29]]], ['.stub', [[20, 10663, 350, 258]]], ['.line', [[0, 0, 0, 0]]], ['#tickets .head', [[20, 10391, 350, 254]]],
    ['.bill', [[20, 12472, 350, 516]]], ['.lift', [[181, 13138, 162, 102]]], ['.last', [[0, 13218, 390, 348]]],
    ['.lane', [[0, 1452, 20, 2137], [370, 3713, 20, 1214], [0, 5051, 20, 1501], [370, 6676, 20, 1733], [0, 8533, 20, 1685], [370, 10343, 20, 1491], [0, 11956, 20, 1389]]],
    ['.gap', [1328, 3589, 4927, 6552, 8409, 10219, 11834].map((top) => [0, top, 390, 124])],
    ['.hero', [[0, 0, 390, 1328]]],
    ['section, footer', [[1452, 2137], [3713, 1214], [5051, 1501], [6676, 1733], [8533, 1685], [10343, 1491], [11958, 1926], [13548, 335]].map(([top, high]) => [0, top, 390, high])],
    ['.ramen', [[0, 0, 390, 13883]]],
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
  page = browser('index.html', { width, height, layout, positioned: '.ramen, section, footer, .hero, .gap, .stub', fps: 10, ...options });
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
export const pressed = (page, name) => page.findAll(`button[data-${name}]`).filter((button) => button.getAttribute('aria-pressed') === 'true').map((button) => button.dataset[name]);
export const shown = (page, selector, name) => page.findAll(`${selector}[data-on=true]`).map((element) => element.dataset[name]);

/** What to call a canvas by when it lets a test down. */
export const home = ({ parentNode }) => `${parentNode.closest('[id]')?.id || 'a strip of street'} ${parentNode.className}`;

/** Scrolls until a part of the page is in the middle of the window, or begins near its top, and stays there a while. */
export async function go(page, selector, ms = 600) {
  const { top, height } = page.find(selector).getBoundingClientRect();
  page.scrollTo(top + page.scrollY - Math.max(100, (page.height - height) / 2));
  await page.advance(ms);
}

/** Whether a visitor could press it: some buttons are only there to answer a question that hasn't been asked. */
export const there = (button) => !button.closest('[hidden], [data-on=false]');
