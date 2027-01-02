// The site's background scenes (docs/distribution/telemetry.md *The
// dashboard*): layered landscapes drawn as inline SVG, so the page has depth
// behind its panels and still loads nothing from anywhere. Each is a few
// shapes lit from one side; a theme shows one of them (dashboard-style.js).
// The editor palettes share `contour`, tinted by their own roles.

const WIDTH = 1600, HEIGHT = 1000;
const round = (n) => Math.round(n);

/** A ridge line: three waves at a seed's own phases, closed down to the floor. */
function ridge(base, height, seed, { rough = 1, floor = HEIGHT } = {}) {
  const points = [];
  for (let x = 0; x <= WIDTH; x += 25) {
    const at = x / WIDTH * Math.PI * 2;
    const y = Math.sin(at * 1.3 + seed) * .55 + Math.sin(at * 3.1 + seed * 2.3) * .3 * rough + Math.sin(at * 7.7 + seed * 4.1) * .15 * rough;
    points.push(`${x} ${round(base - y * height)}`);
  }
  return `M0 ${floor}L${points.join('L')}L${WIDTH} ${floor}Z`;
}

/** A curtain of light: a wave as its lower edge, and the same wave higher up. */
function curtain(base, height, tall, seed) {
  const edge = (lift) => {
    const points = [];
    for (let x = -50; x <= WIDTH + 50; x += 50) {
      const at = x / WIDTH * Math.PI * 2;
      points.push(`${x} ${round(base - lift + Math.sin(at * 1.1 + seed) * height + Math.sin(at * 2.7 + seed * 1.7) * height * .35)}`);
    }
    return points;
  };
  return `M${edge(0).join('L')}L${edge(tall).reverse().join('L')}Z`;
}

/** A closed contour round (cx, cy), the shape the same at every size. */
function contour(cx, cy, size, seed, squash = .72) {
  const points = [];
  for (let step = 0; step < 72; step += 1) {
    const at = step / 72 * Math.PI * 2;
    const reach = size * (1 + Math.sin(at * 2 + seed) * .16 + Math.sin(at * 3 + seed * 1.9) * .1 + Math.sin(at * 5 + seed * .7) * .045);
    points.push(`${round(cx + Math.cos(at) * reach)} ${round(cy + Math.sin(at) * reach * squash)}`);
  }
  return `M${points.join('L')}Z`;
}

const stops = (list) => list.map(([at, color, opacity]) => `<stop offset="${at}" stop-color="${color}"${opacity === undefined ? '' : ` stop-opacity="${opacity}"`}/>`).join('');
const down = (id, list) => `<linearGradient id="${id}" x1="0" y1="0" x2="0" y2="1">${stops(list)}</linearGradient>`;
const glow = (id, color, strength) => `<radialGradient id="${id}">${stops([[0, color, strength], [1, color, 0]])}</radialGradient>`;
const blur = (id, by) => `<filter id="${id}" x="-20%" y="-40%" width="140%" height="180%"><feGaussianBlur stdDeviation="${by}"/></filter>`;
const sky = (fill) => `<rect width="${WIDTH}" height="${HEIGHT}" fill="url(#${fill})"/>`;
const scene = (name, body, align = 'xMidYMax') => `<svg class="scene-${name}" viewBox="0 0 ${WIDTH} ${HEIGHT}" preserveAspectRatio="${align} slice" focusable="false">${body}</svg>`;

// The same sky every time: a spread of points from two irrational steps.
const stars = Array.from({ length: 90 }, (_, i) => {
  const x = round((i * .61803 % 1) * WIDTH), y = round((i * .75488 % 1) ** 1.5 * 560);
  return `<circle cx="${x}" cy="${y}" r="${i % 9 === 0 ? 1.7 : i % 3 ? .8 : 1.2}" opacity="${(.35 + (i * .37 % .6)).toFixed(2)}"/>`;
}).join('');

/** Night: curtains of light over three ridges, each nearer one darker. */
const aurora = scene('aurora', `<defs>
${down('au-sky', [[0, '#040a17'], [.45, '#0a1d33'], [.78, '#124156'], [1, '#1f6670']])}
${down('au-a', [[0, '#5fe8c4', 0], [.75, '#4fd8b4', .4], [1, '#62d6bb', .5]])}
${down('au-b', [[0, '#62b8ff', 0], [.8, '#4fb2e2', .38], [1, '#5fb4de', .42]])}
${down('au-c', [[0, '#a17bf0', 0], [.8, '#a17bf0', .55], [1, '#d6b8ff', .6]])}
${down('au-1', [[0, '#1c5866'], [1, '#123a48']])}${down('au-2', [[0, '#113a49'], [1, '#0a2430']])}${down('au-3', [[0, '#08202c'], [1, '#040f17']])}
${blur('au-blur', 16)}</defs>${sky('au-sky')}<g fill="#dff6ff">${stars}</g>
<g filter="url(#au-blur)"><path d="${curtain(250, 90, 300, 4.1)}" fill="url(#au-c)"/><path d="${curtain(370, 105, 330, .6)}" fill="url(#au-a)"/><path d="${curtain(500, 70, 260, 2.4)}" fill="url(#au-b)" opacity=".8"/></g>
<path d="${ridge(720, 85, 1.2)}" fill="url(#au-1)"/><path d="${ridge(810, 75, 3.7)}" fill="url(#au-2)"/><path d="${ridge(905, 60, 5.4, { rough: 1.5 })}" fill="url(#au-3)"/>`);

/** Dawn: haze between five ridges, the far ones nearly sky. */
const ridges = scene('ridge', `<defs>
${down('ri-sky', [[0, '#9fc3ea'], [.38, '#d3d8f0'], [.62, '#fbd7c4'], [.85, '#ffe6c9']])}
${glow('ri-sun', '#fff4d8', .95)}
${[['#c6c5e0', '#e5d3dc'], ['#a3aed3', '#c9c3dc'], ['#7d90bd', '#a7b0d2'], ['#566f9f', '#7c90b9'], ['#33507f', '#4d6996']].map(([top, foot], i) => down(`ri-${i}`, [[0, top], [1, foot]])).join('')}</defs>${sky('ri-sky')}
<circle cx="1180" cy="450" r="430" fill="url(#ri-sun)"/><circle cx="1180" cy="450" r="62" fill="#fffaf0"/>
${[[560, 70, 2.2], [650, 85, .4], [745, 80, 4.6], [840, 70, 1.5], [925, 50, 3.3]].map(([base, height, seed], i) => `<path d="${ridge(base, height, seed, { rough: 1.3 })}" fill="url(#ri-${i})"/>`).join('')}`);

/** Under water: light falling from the surface to a dark floor. */
const tide = scene('tide', `<defs>
${down('ti-sea', [[0, '#14788b'], [.25, '#0b5a73'], [.6, '#06324a'], [1, '#021420']])}
${down('ti-ray', [[0, '#c9fbff', .5], [1, '#c9fbff', 0]])}
${down('ti-1', [[0, '#0a3f57'], [1, '#04202f']])}${down('ti-2', [[0, '#05283a'], [1, '#02121c']])}
${blur('ti-blur', 12)}</defs>${sky('ti-sea')}
<g filter="url(#ti-blur)" fill="url(#ti-ray)">${[[180, 90, 60], [420, 60, 160], [700, 130, 210], [1010, 80, 330], [1290, 120, 430]].map(([x, wide, drift], i) => `<path d="M${x} -30h${wide}L${x + wide * 2.1 + drift} 900h${-wide * 1.6}Z" opacity="${[.38, .28, .46, .3, .36][i]}"/>`).join('')}</g>
<g fill="none" stroke="#d9fdff" stroke-width="1.5">${Array.from({ length: 22 }, (_, i) => `<circle cx="${round((i * .61803 % 1) * WIDTH)}" cy="${round(180 + (i * .47 % 1) * 620)}" r="${2 + i % 5 * 1.6}" opacity="${(.14 + i % 4 * .07).toFixed(2)}"/>`).join('')}</g>
<path d="${ridge(850, 60, 2.9, { rough: .6 })}" fill="url(#ti-1)"/><path d="${ridge(925, 48, .9, { rough: .6 })}" fill="url(#ti-2)"/>`);

const SHEETS = ['#d3e5e8', '#dcebed', '#e5f0f2', '#edf5f6', '#f4f9fa', '#fbfdfd'];
/** Cut paper: sheets stacked into two hills, each casting on the one below. */
const relief = scene('atlas', `<defs>${down('at-base', [[0, '#bfd8dd'], [1, '#aecdd4']])}
<filter id="at-cast" x="-10%" y="-10%" width="125%" height="130%"><feDropShadow dx="-6" dy="14" stdDeviation="13" flood-color="#1d5261" flood-opacity=".3"/></filter></defs>${sky('at-base')}
<g filter="url(#at-cast)">${SHEETS.map((color, i) => `<path filter="url(#at-cast)" d="${contour(1210, 300, 900 - i * 145, 1.3)}" fill="${color}"/>`).join('')}${SHEETS.slice(1).map((color, i) => `<path filter="url(#at-cast)" d="${contour(190, 900, 520 - i * 95, 4.2)}" fill="${color}"/>`).join('')}</g>`, 'xMidYMid');

/** Height lines over the palette's own colours, for the editor themes. */
const lines = scene('contour', `<g fill="none" stroke="currentColor" stroke-width="1.2">${Array.from({ length: 15 }, (_, i) => `<path d="${contour(1180, 330, 110 + i * 78, 2.1)}"/>`).join('')}</g>`, 'xMidYMid');

/** Every scene, behind the page; the theme decides which one shows. */
export const SCENES = `<div class="scene" aria-hidden="true">${aurora}${ridges}${tide}${relief}${lines}</div>`;
