// Every way to connect a model, as sixteen kinds of lamp oil that each burn in a
// colour of their own. See docs/distribution/website.md *The page*.
import { INK } from '../paints.js';
import { ink, mixInk } from '../pixels.js';

/** What each is called, how somebody gets it, the colour it burns in and that colour's name, and its bottle. */
export const OILS = {
  chatgpt: {
    name: 'ChatGPT',
    note: 'A ChatGPT plan that comes with Codex, such as Plus or Pro.',
    colour: '#2ecf9c', shade: 'sea green', glass: 'flask',
  },
  copilot: {
    name: 'GitHub Copilot',
    note: 'Your Copilot plan. Copilot Free counts too, once you switch it on.',
    colour: '#bcd2ff', shade: 'white', glass: 'square',
  },
  console: {
    name: 'Anthropic Console',
    note: 'Your Console account, billed to your API organisation.',
    colour: '#e9ae78', shade: 'the colour of sand', glass: 'drop',
  },
  pass: {
    name: 'ClinePass',
    note: 'A ClinePass subscription.',
    colour: '#ae78f2', shade: 'violet', glass: 'cone',
  },
  ollama: {
    name: 'Ollama',
    note: 'Your own oil. It runs on this machine, or another one of yours.',
    colour: '#ffae36', shade: 'amber', glass: 'keg',
  },
  studio: {
    name: 'LM Studio',
    note: 'Your own oil. Start its server and he finds it.',
    colour: '#ff7438', shade: 'orange', glass: 'keg',
  },
  zero: {
    name: 'Agent Zero',
    note: 'A key from the Agent Zero dashboard.',
    colour: '#469cff', shade: 'blue', glass: 'tall',
  },
  anthropic: {
    name: 'Anthropic',
    note: 'A key from the Claude Console.',
    colour: '#dd6e4e', shade: 'copper', glass: 'jug',
  },
  cline: {
    name: 'Cline',
    note: 'A key, paid from your Cline credits.',
    colour: '#f47eb6', shade: 'pink', glass: 'cone',
  },
  meta: {
    name: 'Meta',
    note: 'A Meta Model API key, for Muse models.',
    colour: '#3c74ff', shade: 'cobalt', glass: 'square',
  },
  cloud: {
    name: 'Ollama Cloud',
    note: 'A key from ollama.com.',
    colour: '#b4c0d6', shade: 'silver', glass: 'drop',
  },
  router: {
    name: 'OpenRouter',
    note: 'One key for models from many places.',
    colour: '#7a80f4', shade: 'indigo', glass: 'flask',
  },
  venice: {
    name: 'Venice',
    note: 'A key from Venice.',
    colour: '#f4c22c', shade: 'gold', glass: 'tall',
  },
  grok: {
    name: 'xAI Grok',
    note: 'A SuperGrok subscription. xAI has not documented this sign-in for other apps.',
    colour: '#98a0b0', shade: 'grey', glass: 'jug',
  },
  gravity: {
    name: 'Google Antigravity',
    note: 'Your Antigravity quota. Google may restrict accounts used outside Antigravity.',
    colour: '#a6d840', shade: 'lime', glass: 'flask',
  },
  muse: {
    name: 'Meta Muse',
    note: 'A Meta account with a Muse subscription. This sign-in is not official.',
    colour: '#36cbea', shade: 'cyan', glass: 'drop',
  },
};

/** The ones whose sign-in is not official. */
export const ODD = ['grok', 'gravity', 'muse'];

const channels = (dot) => [dot & 255, (dot >> 8) & 255, (dot >> 16) & 255];

/** An oil's fire, each from white-hot to nearly out: its letters, a torch and the body of a big fire; and the light that it gives. */
function fire(colour) {
  const own = ink(colour);
  const flame = [
    mixInk(own, INK.W, 0.86), mixInk(own, INK.W, 0.46), own,
    mixInk(own, ink('#2a1240'), 0.34), mixInk(own, ink('#1c0f30'), 0.6), mixInk(own, ink('#120b22'), 0.8),
  ];
  const [white, light, , dark, dim, out] = flame;
  return {
    flame,
    css: flame.map((dot) => `rgb(${channels(dot).join(' ')})`),
    torch: [white, light, own, mixInk(own, dark, 0.6), dark, mixInk(dark, dim, 0.6)],
    body: [own, mixInk(own, dark, 0.4), mixInk(own, dark, 0.8), dark, mixInk(dark, dim, 0.5), dim, out],
    glow: channels(own).map((part) => 0.34 + (part / 255) * 1.02),
  };
}

export const FIRES = Object.fromEntries(Object.entries(OILS).map(([key, { colour }]) => [key, fire(colour)]));
