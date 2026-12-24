// What the page claims, in one place. `website/test/facts.test.js` holds all of
// it to the repository's README. See docs/distribution/website.md.

/** Where the site is served from once the domain is attached (`wrangler.toml`). */
export const DOMAIN = 'alterzero.dev';

/** The repository's raw files; `_redirects` sends the short addresses here too. */
export const SCRIPTS = 'https://raw.githubusercontent.com/linuztx/alter-zero/main';

export const COMMANDS = {
  repository: {
    unix: `curl -fsSL ${SCRIPTS}/install.sh | sh`,
    windows: `irm '${SCRIPTS}/install.ps1' -UseBasicParsing -TimeoutSec 30 -ErrorAction Stop | iex`,
  },
  domain: {
    unix: `curl -fsSL https://${DOMAIN}/install.sh | sh`,
    windows: `irm https://${DOMAIN}/install.ps1 | iex`,
  },
};

/** The short commands are offered only by the address they fetch from, so a preview never hands out one that fails. */
export const commandsFor = (host) =>
  host === DOMAIN || host === `www.${DOMAIN}` ? COMMANDS.domain : COMMANDS.repository;

export const AGENTS = ['Alter Zero', 'Codex CLI', 'Claude Code', 'OpenCode'];

/** One figure per agent, in `AGENTS`' order. Lower is better in all four. */
export const BENCH = {
  startup: { unit: 'ms', digits: 0, values: [19, 338, 381, 505] },
  idle: { unit: '%', digits: 3, values: [0, 0.147, 0.806, 2.968] },
  editing: { unit: '%', digits: 3, values: [0.417, 1.927, 4.768, 16.824] },
  memory: { unit: 'MiB', digits: 2, values: [12.3, 296.24, 195.9, 445.78] },
};
