// Builds the website from site/src into docs/, which GitHub Pages serves.
// No packages needed: node site/build.mjs, then node site/check.mjs

import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const src = path.join(here, 'src');
const out = path.join(here, '..', 'docs');

const SITE = 'https://king-upe.github.io/DevDeck/';
const BASE = new URL(SITE).pathname;

// Assets carry a short hash in the address, so a changed file is a new file.
//
// Text is hashed with its line endings normalised. Git hands a Windows
// checkout CRLF where the repository and the Linux runner have LF, so hashing
// the bytes as they sit on disk built two different pages from one source,
// and the workflow's `git diff --exit-code -- docs` caught the mismatch.
const TEXT = /\.(css|js|mjs|json|svg|txt|xml|html)$/;
const hashable = (file) => {
  const bytes = fs.readFileSync(path.join(src, 'assets', file));
  return TEXT.test(file) ? Buffer.from(bytes.toString('utf8').replaceAll('\r\n', '\n')) : bytes;
};
const asset = (file) => `${BASE}assets/${file}?v=${crypto.createHash('sha256').update(hashable(file)).digest('hex').slice(0, 8)}`;

/** Width and height of a WebP file, read from its header. */
const sizeOf = (file) => {
  const b = fs.readFileSync(path.join(src, 'assets', file));
  const kind = b.toString('latin1', 12, 16);
  if (kind === 'VP8X') return [b.readUIntLE(24, 3) + 1, b.readUIntLE(27, 3) + 1];
  if (kind === 'VP8 ') return [b.readUInt16LE(26) & 0x3fff, b.readUInt16LE(28) & 0x3fff];
  if (kind === 'VP8L') { const n = b.readUInt32LE(21); return [(n & 0x3fff) + 1, ((n >> 14) & 0x3fff) + 1]; }
  throw new Error(`${file} is not a WebP image`);
};

const release = JSON.parse(fs.readFileSync(path.join(src, 'release.json'), 'utf8'));
const longDate = (iso) => new Date(`${iso}T00:00:00Z`).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' });
const { ICONS: icons } = await import('../src/js/dom.js');
const ctx = { SITE, BASE, asset, sizeOf, release, longDate, icons };

const { layout, DEV, EMAIL, REPO } = await import('./src/layout.mjs');

// Only what this script writes is replaced. The verification key stays.
fs.rmSync(path.join(out, 'assets'), { recursive: true, force: true });
fs.cpSync(path.join(src, 'assets'), path.join(out, 'assets'), { recursive: true });
// The same address the page preloads, or the font is fetched twice.
const css = path.join(out, 'assets', 'site.css');
fs.writeFileSync(css, fs.readFileSync(css, 'utf8').replace("'fonts/geist.woff2'", `'${asset('fonts/geist.woff2')}'`));

// A page keeps its date in the sitemap until the page itself changes.
const today = new Date().toISOString().slice(0, 10);
const old = fs.existsSync(path.join(out, 'sitemap.xml')) ? fs.readFileSync(path.join(out, 'sitemap.xml'), 'utf8') : '';
const dates = {};
const pages = [];
for (const name of ['home', 'download', 'help', 'about', 'confirmed', '404']) {
  const page = (await import(`./src/pages/${name}.mjs`)).default(ctx);
  pages.push(page);
  const [file, html] = [path.join(out, page.file), layout(page, ctx)];
  const same = fs.existsSync(file) && fs.readFileSync(file, 'utf8').replaceAll('\r\n', '\n') === html;
  dates[page.file] = (same && old.split(`<loc>${SITE}${page.path}</loc><lastmod>`)[1]?.slice(0, 10)) || today;
  if (!same) fs.writeFileSync(file, html);
}

const listed = pages.filter((p) => p.path !== undefined);
const images = { '': ['home-light', 'project-light', 'problem-light', 'phone-home-light'].map((n) => `${n}.webp`), 'about.html': ['upendra-dasanayaka-1170.webp'] };
fs.writeFileSync(path.join(out, 'sitemap.xml'), `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:image="http://www.google.com/schemas/sitemap-image/1.1">
${listed.map((p) => `  <url><loc>${SITE}${p.path}</loc><lastmod>${dates[p.file]}</lastmod>${(images[p.path] || []).map((n) => `<image:image><image:loc>${SITE}assets/img/${n}</image:loc></image:image>`).join('')}</url>`).join('\n')}
</urlset>
`);
fs.writeFileSync(path.join(out, 'robots.txt'), `User-agent: *\nAllow: /\n\nSitemap: ${SITE}sitemap.xml\n`);
fs.writeFileSync(path.join(out, 'llms.txt'), `# DevDeck

> DevDeck is a free, open-source app for Windows, macOS and Linux that finds the projects on your computer, starts them with one button, explains why one did not start and offers the fix. A phone can start, stop and open the same projects. It was designed and built by ${DEV.name} (${DEV.handle}), a software engineer from Sri Lanka.

## Pages

- [Home](${SITE}): what DevDeck does, how it works and common questions
- [Download](${SITE}download.html): Windows, macOS, Linux and Android
- [Help](${SITE}help.html): projects, ports, phone, sharing and keyboard shortcuts
- [Developer](${SITE}about.html): why DevDeck exists and who makes it

## Links

- Source code: ${REPO}
- Portfolio: ${DEV.portfolio}
- Email: ${EMAIL}
`);
console.log(`Built ${pages.length} pages into docs/. Downloads point at version ${release.version}.`);
