import { DEV, EMAIL, REPO, downloadButton } from '../layout.mjs';

export default (ctx) => {
  const { asset } = ctx;
  return {
    file: 'about.html',
    path: 'about.html',
    type: 'AboutPage',
    title: `About DevDeck and its developer, ${DEV.name}`,
    description: `Why DevDeck exists and who makes it: ${DEV.name}, a software engineer from Sri Lanka, known as ${DEV.handle} on GitHub. See the portfolio and get in touch.`,
    body: `
<div class="wrap page-top about">
  <div>
    <h1>${DEV.name}</h1>
    <p class="lead">Software engineer from Sri Lanka, known as ${DEV.handle} on GitHub. I designed and built DevDeck.</p>
    <div class="dev-links">
      <a href="${DEV.portfolio}" rel="me">Portfolio</a>
      <a href="${DEV.github}" rel="me">GitHub</a>
      <a href="${DEV.linkedin}" rel="me">LinkedIn</a>
      <a href="mailto:${EMAIL}">Email</a>
    </div>
  </div>
  <img src="${asset('img/upendra-dasanayaka-720.webp')}" srcset="${asset('img/upendra-dasanayaka-720.webp')} 720w, ${asset('img/upendra-dasanayaka-1170.webp')} 1170w" sizes="(min-width: 900px) 460px, 92vw" width="1170" height="1323" alt="${DEV.name} in a garden at night with strings of lights" fetchpriority="high">
</div>
<div class="wrap pad prose about-why">
  <h2>Why DevDeck</h2>
  <p>Every project starts in its own way. One needs a package manager you have forgotten, one needs a second terminal, one needs a port that something else is holding. Come back after a month and you spend the first half hour getting it to run.</p>
  <p>DevDeck does that part. It knows how each project starts, starts it, and when it can't, it tells you what is wrong in a sentence instead of a page of output.</p>
  <p>It stays small on purpose. It is not an editor, a browser or a terminal. It opens the ones you already use.</p>
  <p>The <a href="${REPO}">source code</a> is open under the MIT licence. Ideas and bug reports are welcome.</p>
  ${downloadButton(ctx)}
</div>`,
  };
};
