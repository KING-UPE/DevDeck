import { DEV, EMAIL, REPO, downloadButton, icon, shot } from '../layout.mjs';

const steps = [
  {
    shot: 'welcome',
    alt: 'DevDeck asking where you keep your projects, with a Choose a folder button',
    title: 'Choose a folder',
    text: 'DevDeck looks inside and finds every project: what it is built with, and which command starts it. Nothing to set up.',
  },
  {
    shot: 'project',
    alt: 'The bakery-shop project running in DevDeck, with its address, its scripts and the output of the dev server',
    title: 'Press Start',
    text: 'Missing packages are installed first. Then the server runs, and its page is one click away.',
  },
  {
    shot: 'problem',
    alt: 'DevDeck explaining that port 5173 is in use by another project, with a button that frees it and starts again',
    title: 'If it fails, you get the reason',
    text: 'A taken port, a missing tool, a setting that is not there. DevDeck reads the output, says it in one sentence and puts the fix on a button.',
  },
];

const kinds = ['Next.js', 'Vite', 'Astro', 'Nuxt', 'SvelteKit', 'Angular', 'Expo', 'Electron', 'Tauri', 'NestJS', 'Laravel', 'Symfony', 'WordPress', 'Django', 'FastAPI', 'Flask', 'Streamlit', 'Rails', 'Flutter', 'Go', 'Rust', 'Java', 'Deno', 'Docker'];

// Shown on the page and given to search engines. Plain text; links are added below.
const faq = [
  ['Is DevDeck free?', 'Yes. It is open source under the MIT licence. There is no paid version, no account to make and no tracking.'],
  ['Which computers does it run on?', 'Windows 10 and 11, Macs with Apple silicon, and Linux (AppImage, deb and rpm). There is no build for Intel Macs.'],
  ['How do I free port 3000?', 'Open Ports in DevDeck, find 3000 and press Stop. If a project failed because its port was taken, the message has a button that stops whatever holds the port and starts the project again.'],
  ['Does it change anything in my projects?', 'Only when you ask. Start installs packages that are missing, and one button copies .env.example to .env. Renaming or hiding a project happens in DevDeck and leaves your folders alone.'],
  ['Do I need an account to use my phone?', 'No. On the same Wi-Fi, a code is enough. With a free account, the Android app finds your computer by itself, from anywhere.'],
  ['Is there an iPhone app?', 'No. On an iPhone, DevDeck opens in the browser after you scan the code, and you can add it to the home screen.'],
  ['Why does Windows or macOS warn me when I install it?', 'DevDeck is not signed with a paid certificate, so your computer does not know its maker. The download page shows how to open it. You only do that once.'],
];

export default (ctx) => {
  const { SITE, BASE, asset } = ctx;
  return {
    file: 'index.html',
    path: '',
    title: 'DevDeck: start any project on your computer in one click',
    description: 'DevDeck is a free app for Windows, macOS and Linux that finds your projects, starts them with one button, says why one failed and offers the fix. Open source.',
    data: [{ '@type': 'FAQPage', '@id': `${SITE}#faq`, mainEntity: faq.map(([q, a]) => ({ '@type': 'Question', name: q, acceptedAnswer: { '@type': 'Answer', text: a } })) }],
    body: `
<section class="hero wrap">
  <h1>Press Start. It runs, or it tells you why.</h1>
  <p class="lead">DevDeck finds the projects on your computer, works out how each one starts, and offers the fix when one won't.</p>
  <div class="actions">
    ${downloadButton(ctx)}
    <a class="btn btn-plain" href="#how">See how it works</a>
  </div>
  <div class="hero-shots">
    ${shot(ctx, 'home', 'DevDeck on a computer, with two projects running and buttons to open or stop them', { cls: 'window', eager: true, sizes: '(min-width: 1240px) 1120px, 94vw' })}
    ${shot(ctx, 'phone-home', 'The same projects in DevDeck on a phone', { cls: 'phone', eager: true, sizes: '(min-width: 900px) 250px, 40vw' })}
  </div>
</section>

<section class="how wrap" id="how" aria-labelledby="how-title">
  <h2 id="how-title">How it works</h2>
  <div class="how-grid">
    <ol class="how-steps">
      ${steps.map((s, i) => `
      <li data-step="${i}">
        <h3>${s.title}</h3>
        <p>${s.text}</p>
        ${shot(ctx, s.shot, s.alt, { cls: 'window how-inline', sizes: '94vw' })}
      </li>`).join('')}
    </ol>
    <div class="how-stage" aria-hidden="true">
      ${steps.map((s, i) => shot(ctx, s.shot, '', { cls: `window${i ? '' : ' is-on'}`, sizes: '720px' })).join('')}
    </div>
  </div>
</section>

<section class="wrap pad" aria-labelledby="phone-title">
  <div class="panel onphone">
    <div class="onphone-text">
      <h2 id="phone-title">Your projects, on your phone</h2>
      <p>Scan a code, then start, stop and open anything from the sofa or from another city. Pages open in your phone's own browser, at full size.</p>
      <a class="link" href="${BASE}help.html#phone">Connect a phone${icon(ctx, 'right')}</a>
    </div>
    <div class="onphone-shots">
      ${shot(ctx, 'phone-project', 'A running project on the phone, with Open and Stop buttons and its scripts', { cls: 'phone', sizes: '(min-width: 900px) 280px, 44vw' })}
      ${shot(ctx, 'phone-problem', 'A project that did not start, with the reason and a fix button, on the phone', { cls: 'phone', sizes: '(min-width: 900px) 280px, 44vw' })}
    </div>
  </div>
</section>

<section class="wrap pad" aria-labelledby="rest-title">
  <h2 id="rest-title">What else it does</h2>
  <div class="bento">
    <article class="tile tile-ports">
      <h3>See what holds a port</h3>
      <p>Every development server on your computer, including the ones a closed terminal or an AI agent left behind. Stop any of them.</p>
      ${shot(ctx, 'crop-ports', 'The Ports page in DevDeck, listing servers with their port and a Stop button', { cls: 'tile-shot', sizes: '(min-width: 900px) 640px, 88vw' })}
    </article>
    <article class="tile tile-tint">
      <h3>Show it to a client</h3>
      <p>Make a link to a project running on your computer. Take it back when they have seen it.</p>
    </article>
    <article class="tile">
      <h3><kbd>Ctrl</kbd> <kbd>K</kbd></h3>
      <p>Find a project, start it or open it in your editor without reaching for the mouse.</p>
    </article>
    <article class="tile tile-resume">
      <h3>Carry on where you stopped</h3>
      <p>After a restart, one button brings back everything you had running.</p>
      ${shot(ctx, 'crop-resume', 'Pick up where you left off, with two projects and a Start button', { cls: 'tile-shot', sizes: '(min-width: 900px) 440px, 88vw' })}
    </article>
    <article class="tile tile-risk">
      <h3>Notice work you never pushed</h3>
      <p>Commits and files that exist only on this computer, in one list.</p>
      ${shot(ctx, 'crop-risk', 'A list called Only on this computer, with a count of files not committed for each project', { cls: 'tile-shot', sizes: '(min-width: 900px) 640px, 88vw' })}
    </article>
  </div>
</section>

<section class="kinds wrap pad" aria-labelledby="kinds-title">
  <h2 id="kinds-title">They all start the same way</h2>
  <p>${kinds.map((k) => `<span>${k}</span>`).join(' ')}</p>
  <p class="kinds-note">Anything else starts too. Choose its command once, and Start remembers it.</p>
</section>

<section class="say wrap pad">
  <h2>Your code stays on your computer</h2>
  <p>No account. No tracking. DevDeck is free, and every line of it is <a href="${REPO}">on GitHub</a>.</p>
</section>

<section class="faq wrap pad" id="faq" aria-labelledby="faq-title">
  <h2 id="faq-title">Questions</h2>
  <div class="faq-list">
    ${faq.map(([q, a]) => `<details><summary>${q}</summary><p>${a.replace('The download page', `The <a href="${BASE}download.html#first">download page</a>`)}</p></details>`).join('\n    ')}
  </div>
</section>

<section class="wrap pad" id="developer" aria-labelledby="dev-title">
  <div class="panel dev">
    <img src="${asset('img/upendra-dasanayaka-720.webp')}" srcset="${asset('img/upendra-dasanayaka-720.webp')} 720w, ${asset('img/upendra-dasanayaka-1170.webp')} 1170w" sizes="(min-width: 900px) 480px, 92vw" width="1170" height="1323" alt="${DEV.name}, the developer of DevDeck, in a garden at night with strings of lights" loading="lazy" decoding="async">
    <div class="dev-text">
      <h2 id="dev-title">Made by ${DEV.name}</h2>
      <p>I am a software engineer from Sri Lanka, known as ${DEV.handle} on GitHub. I designed and built DevDeck, the app and this website. Found a problem, or missing something? Write to me.</p>
      <div class="dev-links">
        <a href="${DEV.portfolio}" rel="me">Portfolio</a>
        <a href="${DEV.github}" rel="me">GitHub</a>
        <a href="${DEV.linkedin}" rel="me">LinkedIn</a>
        <a href="mailto:${EMAIL}">Email</a>
      </div>
    </div>
  </div>
</section>

<section class="last wrap pad">
  <img src="${asset('img/icon-192.png')}" width="88" height="88" alt="DevDeck logo" loading="lazy">
  <h2>Start your next project here</h2>
  ${downloadButton(ctx)}
</section>`,
  };
};
