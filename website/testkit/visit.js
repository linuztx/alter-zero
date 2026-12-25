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
    ['nav a', [[72, 14, 189, 48], [305, 14, 106, 48], [441, 14, 73, 48], [544, 14, 103, 48], [678, 14, 64, 48], [772, 14, 64, 48]]],
    ['h1', [[72, 90, 1296, 209]]], ['.lead', [[72, 323, 570, 122]]], ['.panel', [[72, 471, 612, 181], [72, 7410, 612, 181]]],
    ['.globe', [[736, 56, 372, 372]]], ['.jumper', [[72, 769, 453, 81]]], ['.yard', [[0, 0, 1440, 880]]],
    ['.hop', [880, 2318, 3384].map((top) => [0, top, 1440, 212])], ['.strip', [880, 2318, 3384].map((top) => [0, top, 1440, 156])],
    ['h2', [[72, 1070, 1128, 73], [72, 2586, 600, 129], [72, 3622, 1296, 73], [72, 4781, 556, 129], [72, 5693, 616, 73], [72, 6574, 412, 145], [72, 7241, 612, 73]]],
    ['.intro', [[72, 1157, 600, 60], [72, 2734, 520, 60], [72, 3709, 1296, 30], [72, 4926, 556, 60], [72, 5779, 540, 60], [72, 6733, 412, 120], [72, 7328, 560, 60]]],
    ['.tabs', [[72, 1253, 611, 44], [72, 3755, 664, 44], [72, 4996, 556, 44]]], ['.ctl', [[1051, 1245, 317, 60], [0, 0, 0, 0], [68, 5857, 620, 60]]],
    ['.note', [[72, 1311, 680, 60], [72, 3807, 1296, 30], [72, 5046, 556, 120], [72, 5929, 520, 60], [72, 6867, 412, 60]]],
    ['.pad', grid(4, 4, [72, 1743, 282, 80], [338, 0])], ['.stage', [[72, 1371, 1296, 452]]], ['.air', [[0, 1070, 1440, 753]]], ['.plan', [[72, 1869, 1296, 380]]],
    ['.room', [...grid(2, 2, [896, 2710, 152, 132], [160, 0]), ...grid(12, 4, [736, 2846, 152, 132], [160, 136])]],
    ['.hold', [[708, 2586, 688, 772]]], ['.slate', [[72, 2820, 560, 206]]], ['.guide', [[52, 3086, 460, 176]]], ['.count', [[72, 3046, 600, 30]]],
    ['.wall', [[72, 3855, 244, 660], [1124, 3855, 244, 660]]], ['.crew', [[0, 4279, 1440, 436]]], ['.screen', [[362, 3879, 716, 612], [712, 4809, 628, 412]]],
    ['.aim', grid(4, 4, [232, 5555, 223, 50], [303, 0])], ['.reach', [[0, 5235, 1440, 400]]],
    ['.orb', [[728, 5693, 684, 640]]], ['.finds', [[72, 6005, 616, 105]]], ['.how', [[72, 6130, 520, 120]]], ['.nightshift', [[72, 6303, 1296, 177]]],
    ['.rds', [[556, 6765, 788, 33]]], ['.window', [[556, 6660, 788, 138]]], ['.dial input', [[628, 6812, 644, 56]]], ['.last', [[556, 7028, 392, 67]]],
    ['.set', [[532, 6640, 836, 476]]], ['.tuner', [[0, 6480, 1440, 682]]],
    ['.patch', [[72, 7750, 232, 232]]], ['.drop', [[712, 7241, 656, 350]]],
    ['.seagrid div', [[348, 7749, 451, 234], ...grid(5, 1, [348, 7786, 451, 31], [0, 31]), [843, 7756, 525, 220], [843, 7892, 525, 48]]],
    ['.seagrid', [[72, 7749, 1296, 234]]],
    ['.hero', [[0, 0, 1440, 880]]],
    ['section', [[1036, 1282], [2474, 910], [3540, 1175], [4715, 920], [5635, 885], [6520, 642], [7161, 845]].map(([top, high]) => [0, top, 1440, high])],
    ['.moon', [[0, 0, 1440, 8007]]],
  ],
};
export const PHONE = {
  size: [390, 844],
  places: [
    ['nav a', [[20, 14, 189, 48], ...Array(4).fill([0, 0, 0, 0]), [233, 14, 64, 48]]],
    ['h1', [[20, 90, 350, 111]]], ['.lead', [[20, 225, 350, 174]]], ['.panel', [[12, 425, 366, 294], [12, 10983, 366, 292]]],
    ['.globe', [[10, 749, 196, 196]]], ['.jumper', [[20, 1158, 350, 69]]], ['.yard', [[0, 729, 390, 516]]],
    ['.hop', [1245, 2999, 4385].map((top) => [0, top, 390, 206])], ['.strip', [1245, 2999, 4385].map((top) => [0, top, 390, 150])],
    ['h2', [[20, 1429, 350, 74], [20, 3261, 351, 74], [20, 4617, 350, 112], [20, 6309, 350, 74], [20, 7741, 350, 37], [20, 9456, 350, 74], [20, 10820, 350, 37]]],
    ['.intro', [[20, 1517, 350, 120], [20, 3353, 350, 90], [20, 4742, 350, 90], [20, 6399, 350, 90], [20, 7793, 350, 90], [20, 9544, 350, 150], [20, 10871, 350, 90]]],
    ['.tabs', [[30, 2083, 330, 88], [20, 4840, 350, 132], [20, 6499, 350, 88]]], ['.ctl', [[30, 2179, 250, 60], [0, 0, 0, 0], [16, 8341, 354, 60]]],
    ['.note', [[30, 2245, 330, 120], [20, 5048, 350, 90], [20, 6593, 350, 150], [20, 8413, 350, 90], [20, 9708, 350, 90]]],
    ['.pad', grid(4, 4, [4, 1967, 91, 78], [97, 0])], ['.stage', [[4, 1641, 382, 404]]], ['.air', [[0, 1429, 390, 950]]], ['.plan', [[10, 2423, 370, 507]]],
    ['.room', [...grid(2, 2, [78, 3721, 114, 102], [120, 0]), ...grid(12, 3, [18, 3826, 114, 102], [120, 105])]],
    ['.hold', [[0, 3655, 390, 660]]], ['.slate', [[10, 3469, 370, 176]]], ['.guide', [[0, 0, 0, 0]]], ['.count', [[20, 4329, 276, 30]]],
    ['.wall', [[12, 5925, 178, 168], [200, 5925, 178, 168]]], ['.crew', [[0, 5853, 390, 390]]], ['.screen', [[17, 5167, 356, 726], [25, 7086, 340, 584]]],
    ['.aim', grid(4, 4, [14, 7005, 80, 50], [94, 0])], ['.reach', [[0, 6743, 390, 330]]],
    ['.orb', [[8, 7927, 374, 390]]], ['.finds', [[20, 8519, 350, 189]]], ['.how', [[20, 8728, 350, 150]]], ['.nightshift', [[10, 8908, 370, 454]]],
    ['.rds', [[26, 10048, 338, 62]]], ['.window', [[26, 9918, 338, 192]]], ['.dial input', [[92, 10124, 206, 56]]], ['.last', [[26, 10550, 338, 127]]],
    ['.set', [[12, 9902, 366, 792]]], ['.tuner', [[0, 9362, 390, 1378]]],
    ['.patch', [[79, 11772, 232, 232]]], ['.drop', [[20, 11275, 350, 400]]],
    ['.seagrid div', [[20, 12030, 350, 264], ...grid(5, 1, [20, 12066, 350, 31], [0, 31]), [20, 12320, 350, 361], [20, 12549, 350, 100]]],
    ['.seagrid', [[20, 11771, 350, 909]]],
    ['.hero', [[0, 0, 390, 1245]]],
    ['section', [[1392, 1607], [3149, 1236], [4535, 1708], [6243, 1440], [7683, 1718], [9402, 1338], [10740, 2004]].map(([top, high]) => [0, top, 390, high])],
    ['.moon', [[0, 0, 390, 12743]]],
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
  page = browser('index.html', { width, height, layout, positioned: '.moon, section, .hero, .yard, .air, .stage, .hold, .reach, .seagrid', fps: 10, ...options });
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
export const home = ({ parentNode }) => `${parentNode.closest('[id]')?.id || 'a strip of ground'} ${parentNode.className}`;

/** Scrolls until a part of the page is in the middle of the window, or begins near its top, and stays there a while. */
export async function go(page, selector, ms = 600) {
  const { top, height } = page.find(selector).getBoundingClientRect();
  page.scrollTo(top + page.scrollY - Math.max(100, (page.height - height) / 2));
  await page.advance(ms);
}

/** Whether a visitor could press it: some buttons are only there to answer a question that hasn't been asked. */
export const there = (button) => !button.closest('[hidden], [data-on=false]');
