// The windows a page is tried in, and what the style sheet makes of them.
// See docs/distribution/website.md *Working on it*.

/** Every width a window is likely to have, from a small phone to a wide screen, and both sides of each step in the style sheet. */
export const WIDTHS = [320, 360, 390, 430, 600, 759, 760, 820, 899, 900, 1000, 1180, 1240, 1241, 1310, 1311, 1366, 1440, 1680, 1920, 2560];

/** CSS pixels to a dot. */
export const dotOf = (width) => (width < 760 ? 3 : 4);

/** Where the page's text begins. */
export const marginOf = (width) => Math.max(20, Math.min(72, width * 0.05), (width - 1296) / 2);

/** How the bell's words and its button stand on a phone: how far from the foot of the picture, how far apart, and how high each is. */
export const BELL_STANDS = { bottom: 14, gap: 8, line: 30, button: 54 };
