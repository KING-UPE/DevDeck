// Shows docs/ the way GitHub Pages does: node site/serve.mjs

import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const docs = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'docs');
const port = Number(process.env.PORT) || 4190;
const types = { html: 'text/html', css: 'text/css', js: 'text/javascript', webp: 'image/webp', png: 'image/png', jpg: 'image/jpeg', woff2: 'font/woff2', xml: 'text/xml', txt: 'text/plain' };

http.createServer((req, res) => {
  const { pathname } = new URL(req.url, 'http://x');
  if (pathname === '/') return res.writeHead(302, { location: '/DevDeck/' }).end();
  const file = path.join(docs, decodeURIComponent(pathname).replace(/^\/DevDeck/, '').replace(/\/$/, '/index.html'));
  const ok = file.startsWith(docs) && fs.existsSync(file) && fs.statSync(file).isFile();
  const send = ok ? file : path.join(docs, '404.html');
  res.writeHead(ok ? 200 : 404, { 'content-type': types[path.extname(send).slice(1)] || 'application/octet-stream', 'cache-control': 'no-store' }).end(fs.readFileSync(send));
}).listen(port, () => console.log(`http://localhost:${port}/DevDeck/`));
