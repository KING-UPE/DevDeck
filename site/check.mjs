// Checks the built website before it is pushed: tags, files, links and leftovers.

import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const docs = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'docs');
const SITE = 'https://king-upe.github.io/DevDeck/';
const wrong = [];
const text = (f) => fs.readFileSync(path.join(docs, f), 'utf8');
const local = (url) => decodeURIComponent(url.replace(SITE, '/DevDeck/').replace(/^\/DevDeck\//, '').split(/[?#]/)[0]) || 'index.html';
const pages = fs.readdirSync(docs).filter((f) => f.endsWith('.html'));
const isPublic = (f) => !['404.html', 'confirmed.html'].includes(f);

for (const f of pages) {
  const html = text(f);
  const bad = (what) => wrong.push(`${f}: ${what}`);
  const one = (re) => html.match(re)?.[1]?.replaceAll('&amp;', '&');
  const meta = (name) => one(new RegExp(`<meta (?:name|property)="${name}" content="([^"]*)"`));
  const body = html.slice(html.indexOf('<body'));
  const said = body.replace(/<(script|style|svg)[\s\S]*?<\/\1>/g, ' ');

  if ((body.match(/<h1[\s>]/g) || []).length !== 1) bad('needs exactly one h1');
  if (!/<html lang="en">/.test(html) || !meta('viewport')) bad('lang or viewport');
  if (/[\u2013\u2014]/.test(html)) bad('has a long dash');
  for (const m of said.matchAll(/<img (?![^>]*alt=)[^>]*>/g)) bad(`image without alt: ${m[0].slice(0, 80)}`);
  const leftover = html.match(/lorem ipsum|example\.com|TODO|FIXME|\bTB[AD]\b|XXX|href="#"|John Doe|your@|test@|555-/i);
  if (leftover) bad(`leftover: ${leftover[0]}`);

  if (isPublic(f)) {
    const title = one(/<title>([^<]*)/);
    const description = meta('description');
    const url = SITE + (f === 'index.html' ? '' : f);
    if (title.length < 50 || title.length > 60) bad(`title has ${title.length} characters`);
    if (description.length < 150 || description.length > 160) bad(`description has ${description.length} characters`);
    if (one(/rel="canonical" href="([^"]*)"/) !== url || meta('og:url') !== url) bad('canonical or og:url');
    for (const t of ['og:type', 'og:site_name', 'og:title', 'og:description', 'og:locale', 'og:image', 'og:image:width', 'og:image:height', 'og:image:alt', 'twitter:title', 'twitter:description', 'twitter:image']) if (!meta(t)) bad(`no ${t}`);
    if (meta('twitter:card') !== 'summary_large_image') bad('twitter:card');
    if (/noindex/.test(html)) bad('noindex on a public page');
    for (const i of ['sizes="32x32"', 'sizes="192x192"', 'rel="apple-touch-icon" sizes="180x180"']) if (!html.includes(i)) bad(`no icon ${i}`);
    try { JSON.parse(one(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/)); } catch { bad('structured data'); }
    if (!text('sitemap.xml').includes(`<loc>${url}</loc>`)) bad('not in the sitemap');
  } else if (!/noindex/.test(html)) bad('should be noindex');

  // Every file and every anchor it points at.
  const refs = [...html.matchAll(/(?:href|src|content)="([^"]+)"/g)].map((m) => m[1]);
  for (const m of html.matchAll(/srcset="([^"]+)"/g)) refs.push(...m[1].split(',').map((s) => s.trim().split(' ')[0]));
  for (const r of new Set(refs)) {
    if (!r.startsWith('/DevDeck/') && !r.startsWith(SITE)) continue;
    const file = local(r);
    if (!fs.existsSync(path.join(docs, file))) bad(`missing file ${file}`);
    const anchor = r.split('#')[1];
    if (anchor && file.endsWith('.html') && !text(file).includes(`id="${anchor}"`)) bad(`no #${anchor} in ${file}`);
  }
}

const share = fs.readFileSync(path.join(docs, 'assets/img/share.jpg'));
let at = 2;
while (share[at] === 0xff && ![0xc0, 0xc2].includes(share[at + 1])) at += 2 + share.readUInt16BE(at + 2);
const [h, w] = [share.readUInt16BE(at + 5), share.readUInt16BE(at + 7)];
if (w !== 1200 || h !== 630) wrong.push(`share.jpg is ${w}x${h}`);
if (share.length > 300_000) wrong.push(`share.jpg is ${share.length} bytes`);
if (!text('robots.txt').includes(`Sitemap: ${SITE}sitemap.xml`)) wrong.push('robots.txt has no sitemap');
for (const m of text('sitemap.xml').matchAll(/<(?:image:)?loc>([^<]+)</g)) if (!fs.existsSync(path.join(docs, local(m[1])))) wrong.push(`sitemap: ${m[1]}`);

// With --online, also ask GitHub whether each download is there.
if (process.argv.includes('--online')) {
  const links = [...text('download.html').matchAll(/href="(https:\/\/github\.com\/[^"]+\/download\/[^"]+)"/g)].map((m) => m[1]);
  // One at a time and patiently: a slow line is not a missing file.
  for (const l of links) {
    const said = spawnSync('curl', ['-sIL', '-o', process.platform === 'win32' ? 'NUL' : '/dev/null', '-w', '%{http_code}', '--retry', '2', '--max-time', '40', l], { encoding: 'utf8' }).stdout;
    if (said !== '200') wrong.push(`download ${said === '000' ? 'could not be reached' : 'is not there'}: ${l}`);
  }
}

console.log(wrong.length ? wrong.join('\n') : `${pages.length} pages are fine.`);
process.exit(wrong.length ? 1 : 0);
