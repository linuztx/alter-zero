// Who does the thinking: every way to connect a model, as the buttons of a ticket
// machine. See docs/distribution/website.md *The page*.

/** What each is called, what it takes, the light behind its button, and how one connects to it. The style sheet has the lights too. */
export const MAKERS = {
  chatgpt: { name: 'ChatGPT', how: 'A ChatGPT plan that comes with Codex, such as Plus or Pro.', colour: '#2ecf9c', way: 'sign' },
  copilot: { name: 'GitHub Copilot', how: 'Your Copilot plan. Copilot Free counts too, once you switch it on.', colour: '#bcd2ff', way: 'sign' },
  console: { name: 'Anthropic Console', how: 'Your Console account, billed to your API organisation.', colour: '#e9ae78', way: 'sign' },
  pass: { name: 'ClinePass', how: 'A ClinePass subscription.', colour: '#b98af5', way: 'sign' },
  ollama: { name: 'Ollama', how: 'It runs on this computer, or on another one of yours.', colour: '#ffae36', way: 'own' },
  studio: { name: 'LM Studio', how: 'It runs on this computer. Start its server and he finds it.', colour: '#ff8a52', way: 'own' },
  zero: { name: 'Agent Zero', how: 'A key from the Agent Zero dashboard.', colour: '#6cb0ff', way: 'key' },
  anthropic: { name: 'Anthropic', how: 'A key from the Claude Console.', colour: '#f58a62', way: 'key' },
  cline: { name: 'Cline', how: 'A key, paid from your Cline credits.', colour: '#f47eb6', way: 'key' },
  meta: { name: 'Meta', how: 'A Meta Model API key, for Muse models.', colour: '#7fa2ff', way: 'key' },
  cloud: { name: 'Ollama Cloud', how: 'A key from ollama.com.', colour: '#b4c0d6', way: 'key' },
  router: { name: 'OpenRouter', how: 'One key for models from many places.', colour: '#a0a5fa', way: 'key' },
  venice: { name: 'Venice', how: 'A key from Venice.', colour: '#f4c22c', way: 'key' },
  grok: { name: 'xAI Grok', how: 'A SuperGrok subscription. xAI has not documented this sign-in for other apps.', colour: '#aab2c0', way: 'odd' },
  gravity: { name: 'Google Antigravity', how: 'Your Antigravity quota. Google may restrict accounts used outside Antigravity.', colour: '#a6d840', way: 'odd' },
  muse: { name: 'Meta Muse', how: 'A Meta account with a Muse subscription. This sign-in is not official.', colour: '#36cbea', way: 'odd' },
};

const BILLED = 'They send you the bill. The stall takes nothing on top.';

/** What is printed at the foot of a ticket. */
export const SMALL_PRINT = {
  sign: BILLED,
  own: 'Nothing to pay. It cooks on your own stove.',
  key: BILLED,
  odd: 'Not officially on the menu. Use it at your own risk.',
};
