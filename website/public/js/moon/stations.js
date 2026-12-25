// Who there is on the radio, in the order of the dial, and their names in lights.
// See docs/distribution/website.md *Facts live once*.
import { rnd } from '../pixels.js';
import { CAPITALS, capsWide } from './letters.js';

/** How you pay for each. The `near` ones are on your own machine; the `shaky` ones are sign-ins that nobody has promised to keep working. */
export const STATIONS = [
  { name: 'ChatGPT', pay: 'A ChatGPT plan that comes with Codex, such as Plus or Pro.' },
  { name: 'GitHub Copilot', pay: 'Your Copilot plan. Copilot Free counts too, once you switch it on.' },
  { name: 'Anthropic Console', pay: 'Your Console account, billed to your API organisation.' },
  { name: 'ClinePass', pay: 'A ClinePass subscription.' },
  { name: 'Ollama', pay: 'It runs on this machine, or another one of yours.', near: true },
  { name: 'LM Studio', pay: 'Start its server and he finds it.', near: true },
  { name: 'Agent Zero', pay: 'A key from the Agent Zero dashboard.' },
  { name: 'Anthropic', pay: 'A key from the Claude Console.' },
  { name: 'Cline', pay: 'A key, paid from your Cline credits.' },
  { name: 'Meta', pay: 'A Meta Model API key, for Muse models.' },
  { name: 'Ollama Cloud', pay: 'A key from ollama.com.' },
  { name: 'OpenRouter', pay: 'One key for models from many places.' },
  { name: 'Venice', pay: 'A key from Venice.' },
  { name: 'xAI Grok', pay: 'A SuperGrok subscription. xAI has not documented this sign-in for other apps.', shaky: true },
  { name: 'Google Antigravity', pay: 'Your Antigravity quota. Google may restrict accounts used outside Antigravity.', shaky: true },
  { name: 'Meta Muse', pay: 'A Meta account with a Muse subscription. This sign-in is not official.', shaky: true },
];

/** The rows of a line of capitals, and from the top of one to the top of the next. */
const [ROWS, LINE] = [5, 6];
const signs = new Map();

/**
 * A name in big capitals, and every dot of those is itself a letter of the name:
 * its `cells` are placed from the middle, each with a `when` between 0 and 1 for
 * the order they come up in. It is `wide` cells across, on two lines if it has two
 * words and would not fit in `cols`.
 */
export function sign(name, cols) {
  const text = name.toUpperCase();
  const lines = capsWide(text) > cols ? text.split(' ') : [text];
  const key = `${name} on ${lines.length}`;
  if (signs.has(key)) return signs.get(key);
  const own = text.replaceAll(' ', '');
  const cells = [];
  const high = lines.length * LINE - 1;
  lines.forEach((line, n) => {
    for (let j = 0; j < ROWS; j += 1) {
      [...line].forEach((letter, k) => {
        for (let b = 0; b < 3; b += 1) {
          if (!(CAPITALS[letter][j] & (4 >> b))) continue;
          const i = cells.length;
          cells.push({ x: k * 4 + b - (capsWide(line) - 1) / 2, y: n * LINE + j - (high - 1) / 2, letter: own[i % own.length], when: rnd(i, 5) });
        }
      });
    }
  });
  const made = { cells, wide: Math.max(...lines.map((line) => capsWide(line))) };
  signs.set(key, made);
  return made;
}
