import { REPO, icon } from '../layout.mjs';

const mb = (n) => (n < 1e7 ? (n / 1e6).toFixed(1) : Math.round(n / 1e6)) + '&nbsp;MB';

export default (ctx) => {
  const { release, BASE } = ctx;
  const link = (kind, label, main) => {
    const [name, size] = release.files[kind];
    return `<a class="btn ${main ? 'btn-main' : 'btn-plain'}" href="${REPO}/releases/download/v${release.version}/${name}" data-file="${kind}">${label}<span class="size">${mb(size)}</span></a>`;
  };
  return {
    file: 'download.html',
    path: 'download.html',
    title: 'Download DevDeck free for Windows, macOS and Linux',
    description: 'Download DevDeck for Windows 10 and 11, Macs with Apple silicon, Linux and Android. Free and open source. See how to open it the first time you install it.',
    body: `
<section class="wrap page-top">
  <h1>Download DevDeck</h1>
  <p class="lead">Free and open source. Version <span id="version">${release.version}</span>, <time id="date" datetime="${release.date}">${ctx.longDate(release.date)}</time>.</p>
</section>

<section class="wrap get" aria-label="Choose your computer">
  <article class="panel os" data-os="windows">
    <div><h2>Windows</h2><p>Windows 10 and 11, 64-bit</p></div>
    <div class="actions">${link('exe', 'Installer', true)}${link('msi', 'MSI')}</div>
  </article>
  <article class="panel os" data-os="mac">
    <div><h2>macOS</h2><p>Apple silicon, M1 and newer</p></div>
    <div class="actions">${link('dmg', 'Disk image', true)}</div>
  </article>
  <article class="panel os" data-os="linux">
    <div><h2>Linux</h2><p>64-bit Intel and AMD</p></div>
    <div class="actions">${link('AppImage', 'AppImage', true)}${link('deb', 'deb')}${link('rpm', 'rpm')}</div>
  </article>
</section>

<section class="wrap pad" id="phone" aria-labelledby="phone-title">
  <h2 id="phone-title">And for your phone</h2>
  <p class="under">The phone controls DevDeck on your computer, so install it there first.</p>
  <div class="two">
    <article class="panel os">
      <div><h3>Android</h3><p>Android 7.0 or newer. Your phone asks once to allow apps from your browser.</p></div>
      <div class="actions">${link('apk', 'APK', false)}</div>
    </article>
    <article class="panel os">
      <div><h3>iPhone, or no install</h3><p>Open Phone in DevDeck on your computer and scan the code. It opens in the browser, and you can add it to the home screen.</p></div>
    </article>
  </div>
</section>

<section class="wrap pad" id="first" aria-labelledby="first-title">
  <h2 id="first-title">The first time you open it</h2>
  <p class="under">DevDeck is not signed with a paid certificate, so Windows and macOS ask if you trust it. You answer once.</p>
  <div class="two first">
    <div>
      <h3>Windows</h3>
      <ol><li>Open the installer. A blue window says Windows protected your PC.</li><li>Press <strong>More info</strong>.</li><li>Press <strong>Run anyway</strong>.</li></ol>
    </div>
    <div>
      <h3>macOS</h3>
      <ol><li>Drag DevDeck to Applications and open it. Close the warning.</li><li>Open <strong>System Settings</strong>, then <strong>Privacy &amp; Security</strong>.</li><li>Scroll down and press <strong>Open Anyway</strong>.</li></ol>
    </div>
  </div>
  <p class="under">Every file is built in the open by GitHub from the <a href="${REPO}">source code</a>. Older versions and checksums are on the <a href="${REPO}/releases">releases page</a>.</p>
  <a class="link" href="${BASE}help.html">Next: add your projects${icon(ctx, 'right')}</a>
</section>`,
  };
};
