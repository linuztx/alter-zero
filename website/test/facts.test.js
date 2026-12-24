import test from 'node:test';
import assert from 'node:assert/strict';
import { read, table } from '../testkit/repo.js';
import { AGENTS, BENCH, COMMANDS, DOMAIN, commandsFor } from '../public/js/facts.js';

const README = read('README.md');

test('the install commands are the README\'s, word for word', () => {
  assert.ok(README.includes('```bash\n' + COMMANDS.repository.unix + '\n```'));
  assert.ok(README.includes('```powershell\n' + COMMANDS.repository.windows + '\n```'));
});

test('the benchmark is the README\'s table', () => {
  const shown = (metric, i) => {
    const { unit, values, digits } = BENCH[metric];
    return values[i].toFixed(digits) + (unit === '%' ? '' : ' ') + unit;
  };
  const site = AGENTS.map((name, i) => [name, ...['startup', 'idle', 'editing', 'memory'].map((metric) => shown(metric, i))]);
  const readme = table(README, 'Coding agent').map(([name, , ...figures]) => [name, ...figures]);
  assert.deepEqual(site, readme);
});

test('the short command is offered only by the address that serves it', () => {
  assert.equal(commandsFor(DOMAIN), COMMANDS.domain);
  assert.equal(commandsFor(`www.${DOMAIN}`), COMMANDS.domain);
  for (const host of ['', 'localhost', '127.0.0.1', 'alter-zero-website.example.workers.dev', `not${DOMAIN}`, `${DOMAIN}.example.com`]) {
    assert.equal(commandsFor(host), COMMANDS.repository, host);
  }
});

test('the short commands fetch the scripts from the site itself', () => {
  assert.equal(COMMANDS.domain.unix, `curl -fsSL https://${DOMAIN}/install.sh | sh`);
  assert.equal(COMMANDS.domain.windows, `irm https://${DOMAIN}/install.ps1 | iex`);
});
