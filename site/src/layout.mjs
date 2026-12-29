export const EMAIL = 'upendra.dasanayaka.dev@gmail.com';
export const DEV = {
  name: 'Upendra Dasanayaka',
  handle: 'KING-UPE',
  portfolio: 'https://upendradasanayaka.com/',
  github: 'https://github.com/KING-UPE',
  linkedin: 'https://www.linkedin.com/in/upendra-dasanayaka/',
  // Every profile that is the same person, so search engines join them up.
  profiles: [
    'https://github.com/KING-UPE',
    'https://www.linkedin.com/in/upendra-dasanayaka/',
    'https://x.com/Upe_Dasanayaka',
    'https://tryhackme.com/p/KINGUPE',
    'https://www.youtube.com/@upendra_dasanayaka',
    'https://web.facebook.com/UpendraDasanayak/',
    'https://www.instagram.com/upendra_dasanayaka/',
    'https://dev.to/kingupe',
    'https://www.crunchbase.com/person/upendra-dasanayaka',
    'https://www.wikidata.org/wiki/Q141201395',
  ],
};

// The person is one entity across every site he owns, so the id is the
// portfolio's rather than this one's. Pointing both here and there at the
// same id is what lets a search engine treat them as one person.
export const PERSON = 'https://upendradasanayaka.com/#person';
export const REPO = 'https://github.com/KING-UPE/DevDeck';

export const esc = (s) => s.replaceAll('&', '&amp;').replaceAll('"', '&quot;').replaceAll('<', '&lt;');

/** The app's own icons, so the site and the app never drift apart. */
export const icon = (ctx, name) => {
  const solid = ['play', 'stop'].includes(name);
  return `<svg class="icon${solid ? ' icon-solid' : ''}" viewBox="0 0 24 24" aria-hidden="true">${ctx.icons[name].map((d) => `<path d="${d}"/>`).join('')}</svg>`;
};

/** A real screenshot, in the visitor's own light or dark. */
export const shot = ({ asset, sizeOf }, name, alt, { sizes = '100vw', eager = false, cls = '' } = {}) => {
  const [w, h] = sizeOf(`img/${name}-light.webp`);
  const set = (theme) => `${asset(`img/${name}-${theme}-half.webp`)} ${Math.round(w / 2)}w, ${asset(`img/${name}-${theme}.webp`)} ${w}w`;
  return `<picture${cls ? ` class="${cls}"` : ''}><source media="(prefers-color-scheme: dark)" srcset="${set('dark')}" sizes="${sizes}"><img src="${asset(`img/${name}-light.webp`)}" srcset="${set('light')}" sizes="${sizes}" width="${w}" height="${h}" alt="${esc(alt)}" ${eager ? 'fetchpriority="high"' : 'loading="lazy"'} decoding="async"></picture>`;
};

export const downloadButton = (ctx) => `<a class="btn btn-main" href="${ctx.BASE}download.html" data-download>Download</a>`;

const links = (BASE) => [
  [`${BASE}#how`, 'How it works'],
  [`${BASE}help.html`, 'Help'],
  [`${BASE}about.html`, 'Developer'],
];

const person = (SITE) => ({
  '@type': 'Person',
  '@id': PERSON,
  name: DEV.name,
  alternateName: DEV.handle,
  jobTitle: 'Software Engineer',
  description: `Software engineer from Sri Lanka, known as ${DEV.handle} on GitHub. Designed and built DevDeck.`,
  url: DEV.portfolio,
  image: `${SITE}assets/img/upendra-dasanayaka-720.webp`,
  email: `mailto:${EMAIL}`,
  nationality: { '@type': 'Country', name: 'Sri Lanka' },
  sameAs: DEV.profiles,
});

export const appData = ({ SITE, release }) => ({
  '@type': 'SoftwareApplication',
  '@id': `${SITE}#app`,
  name: 'DevDeck',
  url: SITE,
  applicationCategory: 'DeveloperApplication',
  operatingSystem: 'Windows 10, Windows 11, macOS, Linux',
  softwareVersion: release.version,
  datePublished: release.date,
  downloadUrl: `${SITE}download.html`,
  releaseNotes: `${REPO}/releases`,
  softwareHelp: { '@type': 'CreativeWork', url: `${SITE}help.html` },
  screenshot: `${SITE}assets/img/home-light.webp`,
  image: `${SITE}assets/img/share.jpg`,
  license: 'https://opensource.org/licenses/MIT',
  isAccessibleForFree: true,
  description: 'DevDeck finds the projects on your computer, starts them with one button, explains why one did not start and offers the fix.',
  featureList: [
    'Finds projects and works out how each one starts',
    'Installs missing packages before starting',
    'Explains failed starts and offers a fix',
    'Shows what is listening on each port and stops it',
    'Starts, stops and opens projects from a phone',
    'Lists commits and files that exist only on this computer',
  ],
  offers: { '@type': 'Offer', price: '0', priceCurrency: 'USD', availability: 'https://schema.org/InStock' },
  author: { '@id': PERSON },
  codeRepository: REPO,
});

const structured = (page, ctx) => {
  const { SITE } = ctx;
  const url = SITE + page.path;
  return {
    '@context': 'https://schema.org',
    '@graph': [
      { '@type': page.type || 'WebPage', '@id': `${url}#page`, url, name: page.title, description: page.description, inLanguage: 'en', isPartOf: { '@id': `${SITE}#website` }, about: { '@id': `${SITE}#app` }, author: { '@id': PERSON } },
      ...(page.data || []),
      appData(ctx),
      { '@type': 'WebSite', '@id': `${SITE}#website`, name: 'DevDeck', url: SITE, inLanguage: 'en', description: 'The website of DevDeck, a free app that starts the projects on your computer.', publisher: { '@id': PERSON } },
      person(SITE),
    ],
  };
};

export function layout(page, ctx) {
  const { SITE, BASE, asset } = ctx;
  const listed = page.path !== undefined;
  const url = SITE + (page.path ?? '');
  const image = `${SITE}assets/img/share.jpg`;
  const alt = 'DevDeck logo and the words Press Start. It runs, or it tells you why, above the app with two projects running';
  const nav = links(BASE).map(([href, label]) => `<a href="${href}"${href === BASE + page.path ? ' aria-current="page"' : ''}>${label}</a>`).join('');

  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<meta http-equiv="Content-Security-Policy" content="default-src 'self'; img-src 'self' data:; connect-src https://api.github.com; object-src 'none'; base-uri 'none'; form-action 'none'">
<title>${esc(page.title)}</title>
<meta name="description" content="${esc(page.description)}">
<meta name="robots" content="${listed ? 'index, follow, max-image-preview:large, max-snippet:-1' : 'noindex, follow'}">
${listed ? `<link rel="canonical" href="${url}">
<meta name="google-site-verification" content="RdZXYOYQ8MDaXoRJQwWqoU8iVnyaSWaRL-9FbuEAXOU">
<meta name="author" content="${DEV.name}">
<meta property="og:type" content="website">
<meta property="og:site_name" content="DevDeck">
<meta property="og:title" content="${esc(page.title)}">
<meta property="og:description" content="${esc(page.description)}">
<meta property="og:url" content="${url}">
<meta property="og:locale" content="en_US">
<meta property="og:image" content="${image}">
<meta property="og:image:type" content="image/jpeg">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="${alt}">
<meta name="twitter:card" content="summary_large_image">
<meta name="twitter:title" content="${esc(page.title)}">
<meta name="twitter:description" content="${esc(page.description)}">
<meta name="twitter:image" content="${image}">
<meta name="twitter:image:alt" content="${alt}">` : ''}
<meta name="color-scheme" content="light dark">
<meta name="theme-color" content="#f4f4f2" media="(prefers-color-scheme: light)">
<meta name="theme-color" content="#131314" media="(prefers-color-scheme: dark)">
<link rel="icon" type="image/png" sizes="32x32" href="${asset('img/favicon-32.png')}">
<link rel="icon" type="image/png" sizes="192x192" href="${asset('img/icon-192.png')}">
<link rel="apple-touch-icon" sizes="180x180" href="${asset('img/apple-touch-icon.png')}">
<link rel="preload" href="${asset('fonts/geist.woff2')}" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="${asset('site.css')}">
<script src="${asset('site.js')}" defer></script>
${listed ? `<script type="application/ld+json">${JSON.stringify(structured(page, ctx)).replaceAll('<', '\\u003c')}</script>` : ''}
</head>
<body>
<a class="skip" href="#main">Skip to the page</a>
<header class="bar">
  <div class="wrap bar-row">
    <a class="brand" href="${BASE}"><img src="${asset('img/icon-192.png')}" width="30" height="30" alt="">DevDeck</a>
    <nav class="bar-links" aria-label="Main">${nav}</nav>
    <a class="btn btn-main btn-small" href="${BASE}download.html">Download</a>
    <details class="menu">
      <summary aria-label="Menu"><svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M4 8h16"/><path d="M4 16h16"/></svg></summary>
      <nav class="menu-panel" aria-label="Menu">${nav}</nav>
    </details>
  </div>
</header>
<main id="main">
${page.body}
</main>
<footer class="foot">
  <div class="wrap foot-row">
    <p>Designed and built by <a href="${DEV.portfolio}" rel="author">${DEV.name}</a>.<br>Open source under the MIT licence. © 2026</p>
    <nav aria-label="More">
      <a href="${BASE}download.html">Download</a>
      <a href="${BASE}help.html">Help</a>
      <a href="${REPO}">Source code</a>
      <a href="${REPO}/releases">Releases</a>
      <a href="${REPO}/issues">Report a problem</a>
    </nav>
  </div>
</footer>
</body>
</html>
`;
}
