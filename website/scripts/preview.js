// Serves public/ on this machine alone, with the headers, redirects and 404 page
// it will have once it is deployed. See docs/distribution/website.md *Working on it*.
import { createServer } from 'node:http';
import { Host } from './host.js';

const port = Number(process.env.WEBSITE_PREVIEW_PORT || 8789);
const host = new Host(new URL('../public/', import.meta.url));

createServer((request, response) => {
  const { status, headers, body } = host.answer(`http://127.0.0.1${request.url}`);
  response.writeHead(status, headers).end(request.method === 'HEAD' ? undefined : body);
}).listen(port, '127.0.0.1', () => console.log(`Website preview: http://127.0.0.1:${port}`));
