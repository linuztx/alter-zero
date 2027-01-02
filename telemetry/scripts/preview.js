// The whole collector on this machine, over made-up numbers held in memory:
//
//   npm run preview              http://127.0.0.1:8788, already signed in
//   npm run preview -- --empty   the same with nothing in it yet
//
// It is the real worker with a real SQLite, so what works here works there,
// and the app can talk to it too: run it with
// ALTER_ZERO_TELEMETRY_URL=http://127.0.0.1:8788/v1/ping to see an
// announcement arrive and its answer come back. Nothing leaves this machine
// and nothing is kept. See telemetry/README.md *Trying it locally*.
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';

import worker from '../src/worker.js';
import { database } from './local-d1.js';
import { fillWithSamples } from './sample-data.js';

const PORT = Number(process.env.TELEMETRY_PREVIEW_PORT || 8788);
const TOKEN = 'preview';
const empty = process.argv.includes('--empty');
const TYPES = { woff2: 'font/woff2', txt: 'text/plain; charset=utf-8' };

const db = database();
if (!empty) fillWithSamples(db, new Date());
const always = { limit: async () => ({ success: true }) };
const env = { DB: db, DASHBOARD_TOKEN: TOKEN, RATE_LIMIT_SECRET: '00'.repeat(32), PING_RATE_LIMITER: always, ANSWER_RATE_LIMITER: always };

/** What Cloudflare serves before the worker is asked: the files in `public/`. */
async function asset(path) {
  if (!/^\/fonts\/[\w-]+\.(woff2|txt)$/.test(path)) return null;
  const body = await readFile(new URL(`../public${path}`, import.meta.url)).catch(() => null);
  return body && new Response(body, { headers: { 'content-type': TYPES[path.split('.').at(-1)] } });
}

const server = createServer(async (incoming, outgoing) => {
  const chunks = [];
  for await (const chunk of incoming) chunks.push(chunk);
  const url = new URL(incoming.url, `http://${incoming.headers.host ?? `127.0.0.1:${PORT}`}`);
  const hasBody = !['GET', 'HEAD'].includes(incoming.method);
  const request = new Request(url, {
    method: incoming.method,
    // The two facts Cloudflare's edge adds.
    headers: { ...incoming.headers, 'cf-connecting-ip': '127.0.0.1', 'cf-ipcountry': process.env.TELEMETRY_PREVIEW_COUNTRY || 'PH' },
    body: hasBody ? Buffer.concat(chunks) : undefined,
  });
  const response = (await asset(url.pathname)) ?? await worker.fetch(request, env);
  let body = Buffer.from(await response.arrayBuffer());
  if (response.headers.get('content-type')?.startsWith('text/html')) {
    body = body.toString().replace('<main id="main">', `<main id="main"><p class="dim">A local preview: every number here is ${empty ? 'still to come' : 'made up'}</p>`);
  }
  outgoing.writeHead(response.status, Object.fromEntries(response.headers)).end(body);
});
server.listen(PORT, '127.0.0.1', () => console.log(`Preview: http://127.0.0.1:${PORT}/?token=${TOKEN}`));
