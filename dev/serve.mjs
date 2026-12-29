// Serves the desktop screens to a browser with a stand-in for the app behind
// them. For working on the interface only; the real app is `npm run dev`.

import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { extname, join, normalize } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = fileURLToPath(new URL('.', import.meta.url));
const src = join(here, '..', 'src');
const port = Number(process.env.PORT) || 4180;
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.png': 'image/png', '.woff2': 'font/woff2' };

// The app's own policy, so that what it would block is blocked here too.
const conf = JSON.parse(await readFile(join(here, '..', 'src-tauri', 'tauri.conf.json'), 'utf8'));

createServer(async (req, res) => {
  const path = normalize(decodeURIComponent(new URL(req.url, 'http://x').pathname)).replace(/^[\\/]+/, '') || 'index.html';
  const file = path === 'mock.js' ? join(here, path) : join(src, path);
  try {
    if (!file.startsWith(src) && !file.startsWith(here)) throw new Error('outside');
    let body = await readFile(file);
    if (path === 'index.html') body = String(body).replace('<script type="module"', '<script src="mock.js"></script>\n    <script type="module"');
    res.writeHead(200, { 'content-type': types[extname(file)] || 'application/octet-stream', 'cache-control': 'no-store', 'content-security-policy': conf.app.security.csp });
    res.end(body);
  } catch {
    res.writeHead(404).end('not found');
  }
}).listen(port, () => console.log(`http://localhost:${port}`));
