// The app's own mascots, as block art: three rows of cells, each cell cut into
// quarters (src/app/mascot.rs, src/app/mascot_motion.rs; `website/test/mascots.test.js`
// compares them). See docs/distribution/website.md *How it is drawn*.

const HEAD = ' ▙▄▙▄▟▄▟';
const FEET = '  ▘▘ ▝▝';

/** Crest's faces, and how he sleeps: on his feet, and with his head down. */
export const CREST = {
  rest: [HEAD, '▝▜▄███▄▛▘', FEET],
  shut: [HEAD, '▝▜█████▛▘', FEET],
  left: [HEAD, '▝▜▟███▟▛▘', FEET],
  right: [HEAD, '▝▜▙███▙▛▘', FEET],
  wide: [HEAD, '▝▜▂███▂▛▘', FEET],
  flare: [' ▙▙▙▄▟▟▟', '▝▜▄███▄▛▘', FEET],
  arms: ['▝▙▄▙▄▟▄▟▘', ' ▜▄███▄▛', FEET],
  asleep: [HEAD, '▝▜━███━▛▘', FEET],
  squashed: [' ▖ ▖ ▗ ▗', '▗█▁███▁█▖', ' ▝▛▛▀▜▜▘'],
};

/** All six, facing out. */
export const CAST = {
  crest: CREST.rest,
  bloom: [' ▄█████▄', '▀█▄███▄█▀', ' ▝▝   ▘▘'],
  sprout: ['    █', '▗▟▀███▀▙▖', ' ▝▛▛▀▜▜▘'],
  twin: [' ██▄▄▄██', '▝▜▄███▄▛▘', '  ▘▘ ▝▝'],
  skiter: ['▗▟▀███▀▙▖', '▝▜█████▛▘', ' ▘▘▝ ▘▝▝'],
  gem: ['  ▄▟█▙▄', '▝▀██▄██▀▘', '   ▝▀▘'],
};

/** The six with their eyes closed. Gem's one eye is a facet, and never closes. */
export const BLINK = {
  crest: CREST.shut,
  bloom: [' ▄█████▄', '▀███████▀', ' ▝▝   ▘▘'],
  sprout: ['    █', '▗▟█████▙▖', ' ▝▛▛▀▜▜▘'],
  twin: [' ██▄▄▄██', '▝▜█████▛▘', '  ▘▘ ▝▝'],
  skiter: ['▗▟█████▙▖', '▝▜█████▛▘', ' ▘▘▝ ▘▝▝'],
  gem: CAST.gem,
};

/** The six with their eyes closed for longer than a blink: a thin line in the place of each. */
export const DOZE = {
  crest: CREST.asleep,
  bloom: [' ▄█████▄', '▀█━███━█▀', ' ▝▝   ▘▘'],
  sprout: ['    █', '▗▟━███━▙▖', ' ▝▛▛▀▜▜▘'],
  twin: [' ██▄▄▄██', '▝▜━███━▛▘', '  ▘▘ ▝▝'],
  skiter: ['▗▟━███━▙▖', '▝▜█████▛▘', ' ▘▘▝ ▘▝▝'],
  gem: ['  ▄▟█▙▄', '▝▀██━██▀▘', '   ▝▀▘'],
};

/** The six when something makes them jump, each in its own way. */
export const STARTLED = {
  crest: CREST.wide,
  bloom: [' ▄█████▄', '▀█▂███▂█▀', ' ▝▝   ▘▘'],
  sprout: ['    █', '▝▜▀███▀▛▘', ' ▝▛▛▀▜▜▘'],
  twin: [' ██▄▄▄██', '▝▜▂███▂▛▘', '  ▘▘ ▝▝'],
  skiter: ['▟█▀███▀█▙', '▜███████▛', ' ▘▘▝ ▘▝▝'],
  gem: ['  ▄▟█▙▄', '▝▀██▂██▀▘', '   ▝▀▘'],
};

const LEFT_FOOT = '  ▘  ▝';
const RIGHT_FOOT = '   ▘  ▝';
const steps = ([head, face]) => [FEET, LEFT_FOOT, FEET, RIGHT_FOOT].map((feet) => [head, face, feet]);

/** Crest's four steps, each way. */
export const WALK = { left: steps(CREST.left), right: steps(CREST.right) };

/** Skiter's six feet when he is in a hurry. */
export const SKITTER = [' ▝▝ ▘▝ ▘▘', '▝▝ ▘▝ ▘▘'].map((feet) => [...CAST.skiter.slice(0, 2), feet]);

// A cell is 2 dots wide and 4 tall. Each character is the rectangles it fills:
// left, top, width, height.
const TL = [0, 0, 1, 2];
const TR = [1, 0, 1, 2];
const BL = [0, 2, 1, 2];
const BR = [1, 2, 1, 2];
const CELL = {
  ' ': [],
  '▘': [TL], '▝': [TR], '▖': [BL], '▗': [BR],
  '▀': [TL, TR], '▄': [BL, BR], '▌': [TL, BL], '▐': [TR, BR], '▞': [TR, BL], '▚': [TL, BR],
  '▛': [TL, TR, BL], '▜': [TL, TR, BR], '▙': [TL, BL, BR], '▟': [TR, BL, BR],
  '█': [[0, 0, 2, 4]],
  '▂': [[0, 3, 2, 1]], '▆': [[0, 1, 2, 3]],
  // A closed eye is cut out of a sleeper's face, as the app cuts it: all of the cell but a thin line
  '▁': [[0, 0, 2, 3]], '━': [[0, 0, 2, 1], [0, 2, 2, 2]],
};

const cut = new Map();

/** The rectangles a piece of block art fills, in dots. */
export function blocks(art) {
  let list = cut.get(art);
  if (!list) {
    list = art.flatMap((row, y) => [...row].flatMap((c, x) => {
      if (!CELL[c]) throw new Error(`"${c}" is not block art`);
      return CELL[c].map(([dx, dy, w, h]) => [x * 2 + dx, y * 4 + dy, w, h]);
    }));
    cut.set(art, list);
  }
  return list;
}
