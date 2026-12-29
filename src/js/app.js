import { act, busyOf, isRunning, on, onError, onState, problemOf, refresh, state, tops } from './api.js';
import { h, icon, render } from './dom.js';
import { homeView, welcome } from './home.js';
import { togglePalette } from './palette.js';
import * as phone from './phone.js';
import * as ports from './ports.js';
import * as detail from './project.js';
import { settingsView } from './settings.js';
import { dot, hush, spinner, toast } from './ui.js';

const root = document.getElementById('app');
let view = 'home';
let path = null;
const past = [];

// ----------------------------------------------------------- moving around

function go(to, where = null, back = false) {
  if (to === view && where === path) return;
  if (!back) past.push([view, path]);
  if (view === 'ports') ports.leave();
  if (view === 'project' && to !== 'project') detail.leave();
  view = to;
  path = where;
  if (view === 'home' || view === 'project') hush();
  if (view === 'ports') ports.enter(draw);
  if (view === 'phone') phone.enter(draw);
  if (view === 'project') {
    detail.recheck();
    act('refresh_git', { path });
  }
  draw();
  const main = document.querySelector('.main');
  if (main) main.scrollTop = 0;
}

function back() {
  const last = past.pop();
  if (last) go(last[0], last[1], true);
}

// ---------------------------------------------------------------- sidebar

const folded = new Set(JSON.parse(localStorage.getItem('folded') || '[]'));
function fold(id) {
  folded.has(id) ? folded.delete(id) : folded.add(id);
  localStorage.setItem('folded', JSON.stringify([...folded]));
  draw();
}

const nav = (id, name, text, extra) =>
  h('button', { type: 'button', class: 'nav', 'aria-current': view === id ? 'page' : null, onclick: () => go(id), key: id }, icon(name), h('span', null, text), extra);

function item(p) {
  const kind = isRunning(p) ? 'on' : problemOf(p) ? 'bad' : null;
  return h(
    'button',
    { type: 'button', class: 'nav nav-project', 'aria-current': view === 'project' && path === p.path ? 'page' : null, onclick: () => go('project', p.path), title: p.path, key: p.path },
    h('span', null, p.name),
    busyOf(p) ? spinner() : kind && dot(kind)
  );
}

function sidebar() {
  const list = tops().sort((a, b) => a.name.localeCompare(b.name));
  const live = list.filter((p) => isRunning(p) || busyOf(p)).length;
  const block = (id, title, items) =>
    items.length
      ? h(
          'div',
          { class: 'side-block', key: id },
          h('button', { type: 'button', class: `side-head${folded.has(id) ? ' is-folded' : ''}`, 'aria-expanded': String(!folded.has(id)), onclick: () => fold(id) }, h('span', null, title), icon('down')),
          // What runs stays in sight, folded or not.
          items.filter((p) => !folded.has(id) || isRunning(p) || busyOf(p)).map(item)
        )
      : null;
  return h(
    'aside',
    { class: 'side', key: 'side' },
    h('button', { type: 'button', class: 'find', onclick: () => togglePalette(go) }, icon('search'), h('span', null, 'Search'), h('kbd', null, state.os === 'macos' ? '⌘ K' : 'Ctrl K')),
    h('nav', { class: 'side-top', 'aria-label': 'Main' }, nav('home', 'home', 'Home', live > 0 && h('span', { class: 'nav-note', 'aria-label': `${live} running` }, live)), nav('ports', 'ports', 'Ports'), nav('phone', 'phone', 'Phone', state.phone.on && h('span', { class: 'nav-note' }, 'On'))),
    h(
      'div',
      { class: 'side-list' },
      block('pinned', 'Pinned', list.filter((p) => p.pinned)),
      state.workspaces.map((w) => block(w.path, w.name, list.filter((p) => p.workspace === w.path && !p.pinned)))
    ),
    h('nav', { class: 'side-end', 'aria-label': 'App' }, nav('settings', 'settings', 'Settings'))
  );
}

// ---------------------------------------------------------------- drawing

const dark = matchMedia('(prefers-color-scheme: dark)');
function theme() {
  const t = state.settings.theme;
  document.documentElement.dataset.theme = t === 'system' ? (dark.matches ? 'dark' : 'light') : t;
}
dark.addEventListener('change', () => state && theme());

let queued = false;
function draw() {
  if (queued || !state) return;
  queued = true;
  requestAnimationFrame(() => {
    queued = false;
    now();
  });
}

function now() {
  theme();
  const fresh = !state.workspaces.length;
  root.className = fresh ? 'is-fresh' : '';
  if (fresh) return render(root, h('main', { class: 'main', key: 'main' }, welcome()));
  if (view === 'project' && !state.projects.some((p) => p.path === path && !p.hidden)) {
    view = 'home';
    path = null;
  }
  const body = view === 'project' ? detail.projectView(path, go) : view === 'ports' ? ports.portsView(go) : view === 'phone' ? phone.phoneView(go) : view === 'settings' ? settingsView() : homeView(go, draw);
  render(root, sidebar(), h('main', { class: 'main', key: 'main' }, body));
}

// ----------------------------------------------------------------- events

onState(draw);
onError((text) => toast(text, { bad: true }));
detail.onRedraw(draw);
on('output', detail.onOutput);
on('ended', ({ name, key, ended }) => {
  // The page of the project, or of the one it is a part of, says it already.
  const here = view === 'project' && key.startsWith(path) && ':/\\'.includes(key[path.length]);
  if (!ended.problem || here || view === 'home') return;
  const p = state.projects.find((x) => key.startsWith(x.path + ':'));
  const top = p?.parent || p?.path;
  toast(`${name} stopped: ${ended.problem.title}`, { bad: true, action: top && ['Show', () => (detail.pick(top, key), go('project', top))] });
});

addEventListener('keydown', (e) => {
  const mod = e.ctrlKey || e.metaKey;
  const k = e.key.toLowerCase();
  if (mod && k === 'k') {
    e.preventDefault();
    if (state?.workspaces.length) togglePalette(go);
  } else if (mod && k === ',') {
    e.preventDefault();
    go('settings');
  } else if (e.key === 'F5' || (mod && k === 'r')) {
    // Reloading the page would lose what is on it. Look for projects instead.
    e.preventDefault();
    act('rescan');
  } else if (e.altKey && e.key === 'ArrowLeft') {
    e.preventDefault();
    back();
  }
});
addEventListener('mouseup', (e) => e.button === 3 && back());
addEventListener('contextmenu', (e) => {
  if (!e.target.closest('input, .log')) e.preventDefault();
});

// Files change while the window is behind an editor. Look again on return,
// but not on every glance.
let left = 0;
addEventListener('blur', () => (left = Date.now()));
addEventListener('focus', () => {
  const away = left ? Date.now() - left : 0;
  if (away > 120000) act('rescan');
  else if (away > 15000) act('refresh_git', { path: null });
  detail.recheck();
  draw();
});

/** Hand over what versions before 1.1 kept in this window's storage. */
async function importOld() {
  if (state.migrated) return;
  const read = (k, or) => {
    try {
      return JSON.parse(localStorage.getItem(k)) ?? or;
    } catch {
      return or;
    }
  };
  await act('import_legacy', {
    legacy: {
      workspaces: read('workspaces', []),
      known_projects: read('knownProjects', []),
      hidden_projects: read('hiddenProjects', []),
      pinned_projects: read('pinnedProjects', []),
      custom_project_names: read('customProjectNames', {}),
      default_ide: localStorage.getItem('defaultIde'),
      tour_completed: true,
    },
  });
}

await refresh();
await importOld();
now();
act('ready');
