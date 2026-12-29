import { REPO, EMAIL } from '../layout.mjs';

const parts = [
  ['projects', 'Add your projects', `
<p>The first time you open DevDeck, press <strong>Choose a folder</strong> and pick the folder you keep your projects in. DevDeck finds the projects inside it, several folders deep, and works out how each one starts.</p>
<p>Your projects are in more than one place? Add the other folders in <strong>Settings</strong>. New projects show up by themselves. If one does not, press <kbd>F5</kbd>.</p>
<p>To take a project off the list, open its menu and choose <strong>Hide from DevDeck</strong>. Nothing is deleted, and Settings brings it back.</p>`],
  ['start', 'Start, stop and open', `
<p><strong>Start</strong> runs what the project needs. If its packages are not installed, that happens first. When the server is up, <strong>Open</strong> takes you to its page.</p>
<p>A repository with a website and an API in it starts both with one press. You can also start each part, or any script, by itself.</p>
<p>If DevDeck picks the wrong command, open the project's menu and change <strong>What Start runs</strong>. It remembers your choice.</p>
<p>To answer a question from a script, type in the field under its output. The same field runs any command in the project's folder.</p>`],
  ['problems', 'When something goes wrong', `
<p>When a project does not start, DevDeck reads what it printed and tells you the reason. If it knows the fix, the fix is a button:</p>
<ul>
<li>The port is taken: stop what holds it, and start again.</li>
<li>Packages are missing or out of date: install them, and start again.</li>
<li>A tool such as Node.js or PHP is missing: install it.</li>
<li>There is no .env file: make one from the example in the project.</li>
</ul>
<p>The whole output is always there too, with its colours, and you can copy it.</p>`],
  ['ports', 'Free a port', `
<p><strong>Ports</strong> shows what is listening on your computer: your projects first, then other development tools. That includes servers left behind by a closed terminal or an AI agent.</p>
<p>Find the port and press <strong>Stop</strong>. If it belongs to something other than a development tool, DevDeck asks you first.</p>`],
  ['phone', 'Connect a phone', `
<p>Open <strong>Phone</strong> in DevDeck and turn it on. Scan the code with the phone's camera. It opens in the browser, with nothing to install, as long as both are on the same Wi-Fi.</p>
<p>In the Android app, choose <strong>Connect with a code</strong> and type the address and the code shown there.</p>
<p>To use it away from home, turn on <strong>Reach it from anywhere</strong>. This uses a small free program from Cloudflare, which DevDeck offers to install. Sign in with the same free account on the computer and in the Android app, and the phone finds the computer by itself.</p>
<p>A connected phone can start and stop programs on your computer, so only share the code with people you trust. <strong>Disconnect all</strong> signs out every phone at once.</p>`],
  ['share', 'Share a running project', `
<p>Open a running project's menu and choose <strong>Give someone a link to this page</strong>. Anyone with the link can see the page for as long as the project runs and you keep sharing it. They see only that project, never DevDeck itself.</p>`],
  ['keys', 'Keyboard', `
<dl class="keys">
<div><dt><kbd>Ctrl</kbd> <kbd>K</kbd></dt><dd>Search projects and commands</dd></div>
<div><dt><kbd>Enter</kbd></dt><dd>Open the project you found</dd></div>
<div><dt><kbd>Ctrl</kbd> <kbd>Enter</kbd></dt><dd>Start or stop it from the search</dd></div>
<div><dt><kbd>Alt</kbd> <kbd>←</kbd></dt><dd>Go back</dd></div>
<div><dt><kbd>Ctrl</kbd> <kbd>,</kbd></dt><dd>Settings</dd></div>
<div><dt><kbd>F5</kbd></dt><dd>Look for new projects</dd></div>
</dl>
<p>On a Mac, use <kbd>⌘</kbd> in place of <kbd>Ctrl</kbd>.</p>`],
  ['closing', 'Closing the window', `
<p>When you close the window, your projects keep running and DevDeck waits in the tray. To stop everything, right-click its icon and choose <strong>Quit</strong>. If you want closing to quit instead, turn off <strong>Keep running when the window is closed</strong> in Settings.</p>
<p>The next time you open DevDeck, it offers to start what was running before.</p>`],
  ['more', 'Get more help', `
<p>Write to <a href="mailto:${EMAIL}">${EMAIL}</a>, or <a href="${REPO}/issues">report a problem on GitHub</a>. Say what you pressed, and include the output if there is any.</p>`],
];

export default () => ({
  file: 'help.html',
  path: 'help.html',
  type: 'TechArticle',
  title: 'DevDeck help: add projects, fix ports, use your phone',
  description: 'How to add your projects to DevDeck, start and stop them, fix one that fails, free a port that is in use, connect your phone and share a running project.',
  body: `
<div class="wrap page-top">
  <h1>Help</h1>
</div>
<div class="wrap doc">
  <nav class="toc" aria-label="On this page">${parts.map(([id, title]) => `<a href="#${id}">${title}</a>`).join('')}</nav>
  <div class="prose">
    ${parts.map(([id, title, text]) => `<section id="${id}"><h2>${title}</h2>${text}\n</section>`).join('\n    ')}
  </div>
</div>`,
});
