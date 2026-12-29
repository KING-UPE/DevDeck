// The site works without this. It names your computer on the button, follows
// the steps on the home page and keeps the download links current.

const agent = `${navigator.userAgentData?.platform || ''} ${navigator.platform} ${navigator.userAgent}`;
const system = /android|iphone|ipad/i.test(agent) ? null : /win/i.test(agent) ? 'windows' : /mac/i.test(agent) ? 'mac' : /linux/i.test(agent) ? 'linux' : null;
const names = { windows: 'Windows', mac: 'Mac', linux: 'Linux' };

if (system) {
  for (const a of document.querySelectorAll('[data-download]')) a.textContent = `Download for ${names[system]}`;
  const yours = document.querySelector(`[data-os="${system}"]`);
  yours?.classList.add('is-yours');
  yours?.parentElement.classList.add('is-known');
}

const steps = [...document.querySelectorAll('.how-steps [data-step]')];
if (steps.length) {
  const shots = document.querySelectorAll('.how-stage .window');
  const show = (n) => {
    steps.forEach((s, i) => s.classList.toggle('is-on', i === n));
    shots.forEach((s, i) => s.classList.toggle('is-on', i === n));
  };
  show(0);
  // A step is current while it crosses the middle of the window.
  const middle = new IntersectionObserver((seen) => seen.forEach((e) => e.isIntersecting && show(Number(e.target.dataset.step))), { rootMargin: '-50% 0px -50% 0px' });
  steps.forEach((s) => middle.observe(s));
}

for (const m of document.querySelectorAll('.menu')) {
  m.addEventListener('click', (e) => e.target.closest('a') && (m.open = false));
  document.addEventListener('click', (e) => m.contains(e.target) || (m.open = false));
}

// The links in the page are to the release it was built with. If a newer one
// is out, point at that instead.
const files = document.querySelectorAll('[data-file]');
if (files.length) {
  fetch('https://api.github.com/repos/KING-UPE/DevDeck/releases/latest')
    .then((r) => (r.ok ? r.json() : Promise.reject()))
    .then((release) => {
      for (const a of files) {
        const file = release.assets.find((f) => f.name.endsWith(`.${a.dataset.file}`));
        if (!file?.browser_download_url.startsWith('https://github.com/KING-UPE/DevDeck/')) continue;
        a.href = file.browser_download_url;
        const mb = file.size / 1e6;
        a.querySelector('.size').textContent = `${mb < 10 ? mb.toFixed(1) : Math.round(mb)}\u00a0MB`;
      }
      const date = new Date(release.published_at);
      document.getElementById('version').textContent = release.tag_name.replace(/^v/, '');
      const time = document.getElementById('date');
      time.dateTime = release.published_at.slice(0, 10);
      time.textContent = date.toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' });
    })
    .catch(() => {});
}
