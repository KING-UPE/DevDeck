// DevDeck on a phone: what is running, what went wrong, and one button for it.

import { paint, plain } from './ansi.js';
import { h, icon, render } from './dom.js';
import * as net from './net.js';

const root = document.getElementById('app');
const { packaged, computer } = net;

let data = null; // the computer's last answer
let link = 'connecting'; // 'connecting', 'on', 'off' or 'locked'
let query = '';
const pending = new Map(); // project path or key to what was just asked for

// ----------------------------------------------------------------- moving

let route = history.state?.view ? history.state : { view: 'home', n: 0 };
history.replaceState(route, '');
history.scrollRestoration = 'manual';
const places = new Map();

function go(view, params = {}) {
  places.set(route.n, scrollY);
  route = { view, ...params, n: route.n + 1 };
  history.pushState(route, '');
  move('forward', 0);
}
const back = () => (route.n > 0 ? history.back() : replace('home'));
function replace(view, params = {}) {
  route = { view, ...params, n: route.n };
  history.replaceState(route, '');
  move('none', 0);
}
addEventListener('popstate', (e) => {
  const to = e.state || { view: 'home', n: 0 };
  const way = to.n < route.n ? 'back' : 'forward';
  route = to;
  // Safari has already slid the page when the edge was swiped.
  move(e.hasUAVisualTransition ? 'none' : way, places.get(to.n) || 0);
});

function move(way, top) {
  const change = () => {
    now();
    scrollTo(0, top);
  };
  if (route.view !== 'output') watch(null);
  if (way === 'none' || !document.startViewTransition || matchMedia('(prefers-reduced-motion: reduce)').matches) return change();
  document.documentElement.dataset.way = way;
  document.startViewTransition(change).finished.finally(() => delete document.documentElement.dataset.way);
}

// ------------------------------------------------------------------ state

let turn = 0;
/** Follow the computer. Each answer waits there until something changes. */
async function follow() {
  const mine = ++turn;
  let after = null;
  let misses = 0;
  if (!net.current) return replace('computers');
  while (mine === turn) {
    if (document.hidden) {
      await new Promise((r) => document.addEventListener('visibilitychange', r, { once: true }));
      after = null;
      continue;
    }
    try {
      const next = await computer(`/api/state${after === null ? '' : `?after=${after}`}`, { wait: 40000 });
      if (mine !== turn) return;
      after = next.revision;
      data = next;
      link = 'on';
      misses = 0;
      pending.clear();
      draw();
    } catch (e) {
      if (mine !== turn) return;
      if (e.signIn) {
        link = 'locked';
        return packaged ? replace('connect', { again: true }) : draw();
      }
      after = null;
      // One lost request is a phone changing cells, not a computer gone.
      if (++misses > 1 || !data) link = 'off';
      if (packaged && net.account) net.findComputers().catch(() => {});
      draw();
      await new Promise((r) => setTimeout(r, Math.min(1000 * misses, 5000)));
    }
  }
}

const all = () => data?.projects || [];
const find = (path) => all().find((p) => p.path === path);
const parts = (p) => all().filter((x) => x.parent === p.path);
const family = (p) => [p, ...parts(p)];
const tops = () => all().filter((p) => !p.parent || !find(p.parent));
const running = (p) => family(p).some((x) => x.running);
const troubled = (p) => family(p).map((x) => x.problem).find(Boolean) || null;
const busy = (p) => pending.get(p.path) || family(p).map((x) => x.busy).find(Boolean) || null;
const startable = (p) => (p.main?.length ? [p] : parts(p).filter((x) => x.main?.length));
/** The script whose page Open shows: a website before an API. */
const page = (p) => [...family(p)].sort((a, b) => !!b.web - !!a.web).flatMap((x) => x.scripts).find((s) => s.running && s.port) || null;

/** Ask the computer to do something, and show it at once. */
async function act(path, { mark, says, body = {}, wait } = {}) {
  if (mark) {
    pending.set(mark, says);
    draw();
  }
  try {
    return (await computer(path, { body, wait })) || true;
  } catch (e) {
    pending.delete(mark);
    draw();
    tell(e instanceof net.Refused ? e.message : 'The computer did not answer. Try again.');
    return false;
  }
}
const q = encodeURIComponent;
const start = (p) => startable(p).forEach((x) => act(`/api/project/start?path=${q(x.path)}`, { mark: p.path, says: 'Starting' }));
const stop = (p) => family(p).filter((x) => x.running || x.busy).forEach((x) => act(`/api/project/stop?path=${q(x.path)}`, { mark: p.path, says: 'Stopping' }));

let opening = null;
async function open(s) {
  opening = s.key;
  draw();
  try {
    await net.openPage(() => computer(`/api/open?key=${q(s.key)}`, { body: {}, wait: 60000 }).then((r) => r.url));
  } catch (e) {
    tell(e instanceof net.Refused ? e.message : 'That page could not be opened.');
  }
  opening = null;
  draw();
}

// ----------------------------------------------------------------- pieces

let toastTimer = 0;
function tell(text) {
  const el = document.getElementById('toast');
  el.textContent = text;
  el.classList.add('is-on');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.classList.remove('is-on'), 4500);
}

const spinner = () => h('span', { class: 'spinner', key: 'spin' });
const dot = (kind) => h('span', { class: `dot dot-${kind}` });
const button = (label, { kind = 'plain', icon: name, busy: wait, ...props } = {}) =>
  h('button', { type: 'button', ...props, class: `btn btn-${kind}`, disabled: !!(props.disabled || wait) }, wait ? spinner() : name && icon(name), h('span', null, label));
const group = (...kids) => h('div', { class: 'group' }, kids);
const section = (title, ...kids) => h('section', { class: 'section', key: title }, h('h2', null, title), kids);

function row({ key, lead, title, note, trail, onclick, chevron }) {
  return h(
    'div',
    { class: 'row', key },
    onclick && h('button', { type: 'button', class: 'row-hit', onclick, 'aria-label': title }),
    lead && h('span', { class: 'row-lead' }, lead),
    h('span', { class: 'row-text' }, h('span', { class: 'row-title' }, title), note && h('span', { class: 'row-note' }, note)),
    trail && h('span', { class: 'row-trail' }, trail),
    chevron && h('span', { class: 'row-chevron' }, icon('right'))
  );
}

const round = (name, label, props) => h('button', { type: 'button', class: 'round', 'aria-label': label, ...props }, icon(name));

/** The bar at the top. Its title shows once the big one has scrolled away. */
const bar = (title, right, label = 'Back') =>
  h('header', { class: 'bar', key: 'bar' }, h('button', { type: 'button', class: 'bar-back', onclick: back, 'aria-label': label }, icon('left')), h('span', { class: 'bar-title', 'aria-hidden': 'true' }, title), h('span', { class: 'bar-right' }, right));

function problem(p, x) {
  return h(
    'div',
    { class: 'problem', key: 'problem' },
    h('div', { class: 'problem-text' }, icon('alert'), h('strong', null, x.title), x.detail && h('p', null, x.detail)),
    h(
      'div',
      { class: 'problem-actions' },
      x.fix ? button(x.fix_label, { kind: 'main', onclick: () => act(`/api/process/fix?key=${q(x.key)}`, { mark: p.path, says: 'Fixing' }) }) : button('Try again', { kind: 'main', onclick: () => start(p) }),
      button('Output', { onclick: () => go('output', { key: x.key }) })
    )
  );
}

function projectRow(p) {
  const s = page(p);
  const doing = busy(p);
  const on = running(p);
  return row({
    key: p.path,
    lead: doing ? spinner() : on ? dot('on') : troubled(p) ? dot('bad') : null,
    title: p.name,
    note: doing || (on ? (s ? `localhost:${s.local_port}` : 'Running') : p.kind),
    onclick: () => go('project', { path: p.path }),
    trail: doing
      ? null
      : on
        ? s && button('Open', { icon: 'open', busy: opening === s.key, onclick: () => open(s) })
        : startable(p).length
          ? round('play', `Start ${p.name}`, { onclick: () => start(p) })
          : null,
  });
}

// ---------------------------------------------------------------- screens

function lost() {
  const name = net.current?.name || 'your computer';
  return h(
    'div',
    { class: 'empty', key: 'lost' },
    h('h1', null, `Cannot reach ${name}`),
    h('p', null, net.current?.remote ? 'It may be asleep, or DevDeck may be closed.' : 'Check that it is awake, that DevDeck is open there, and that this phone is on the same Wi-Fi.'),
    h('p', { class: 'quiet' }, 'Still trying'),
    packaged && button('Other computers', { onclick: () => go('computers') })
  );
}

function home() {
  if (link === 'locked') return connect();
  if (!data) return link === 'off' ? lost() : h('div', { class: 'empty', key: 'wait' }, spinner());
  const list = tops();
  const word = query.trim().toLowerCase();
  const on = list.filter((p) => running(p) || busy(p));
  const bad = list.filter((p) => troubled(p) && !busy(p));
  const rest = list.filter((p) => !on.includes(p) && !bad.includes(p));
  const recent = rest.filter((p) => p.last_started).sort((a, b) => b.last_started - a.last_started).slice(0, 4);
  const others = rest.filter((p) => !recent.includes(p));
  const folders = [...new Set(others.map((p) => p.workspace))];
  const hits = word && list.filter((p) => p.name.toLowerCase().includes(word) || (p.place || '').toLowerCase().includes(word));

  return h(
    'main',
    { class: 'screen screen-home', key: 'home' },
    h(
      'button',
      { type: 'button', class: 'computer', onclick: () => go('computers') },
      link === 'off' ? dot('bad') : dot('on'),
      h('span', null, data.computer),
      link === 'off' && h('span', { class: 'quiet' }, 'not reachable'),
      icon('right')
    ),
    h('h1', null, on.length ? `${on.length} running` : 'Nothing running'),
    h(
      'div',
      { class: link === 'off' ? 'is-off' : '', key: 'lists' },
      word
        ? hits.length
          ? group(hits.map(projectRow))
          : h('p', { class: 'none' }, 'No project by that name')
        : [
            bad.map((p) => h('section', { class: 'section', key: 'bad' + p.path }, h('h2', null, h('button', { type: 'button', onclick: () => go('project', { path: p.path }) }, p.name, icon('right'))), problem(p, troubled(p)))),
            on.length ? h('div', { class: 'first', key: 'on' }, group(on.map(projectRow))) : null,
            recent.length ? section('Recent', group(recent.map(projectRow))) : null,
            folders.map((w) => section(others.find((p) => p.workspace === w).workspace_name, group(others.filter((p) => p.workspace === w).sort((a, b) => a.name.localeCompare(b.name)).map(projectRow)))),
            !list.length && h('p', { class: 'none' }, 'Add a project folder in DevDeck on your computer.'),
          ]
    ),
    list.length > 6 &&
      h(
        'div',
        { class: 'dock', key: 'dock' },
        h(
          'label',
          { class: 'find' },
          icon('search'),
          h('input', { type: 'search', placeholder: 'Search projects', 'aria-label': 'Search projects', enterkeyhint: 'search', autocomplete: 'off', oninput: (e) => ((query = e.target.value), draw(), scrollTo(0, 0)), onkeydown: (e) => e.key === 'Enter' && e.target.blur() })
        )
      )
  );
}

function project() {
  const p = find(route.path);
  if (!p) return data ? h('main', { class: 'screen', key: 'gone' }, bar(''), h('p', { class: 'none' }, 'This project is no longer there.')) : home();
  const on = running(p);
  const doing = busy(p);
  const s = page(p);
  const bad = troubled(p);
  const can = startable(p).length > 0;
  const git = p.git;
  const meta = [p.kind, git?.branch, git?.changed && `${git.changed} not committed`, git?.ahead && `${git.ahead} to push`].filter(Boolean);
  const scripts = (x) =>
    group(
      [...x.scripts]
        .sort((a, b) => b.running - a.running || b.main - a.main || a.name.localeCompare(b.name))
        .map((s) =>
          row({
            key: s.key,
            lead: pending.has(s.key) ? spinner() : s.running ? dot('on') : s.ended?.problem ? dot('bad') : null,
            title: s.name,
            note: s.running ? (s.local_port ? `localhost:${s.local_port}` : 'Running') : null,
            onclick: () => go('output', { key: s.key }),
            trail: s.running
              ? round('stop', `Stop ${s.name}`, { onclick: () => act(`/api/process/stop?key=${q(s.key)}`, { mark: s.key, says: 'Stopping' }) })
              : round('play', `Run ${s.name}`, { onclick: () => (act(`/api/process/start?key=${q(s.key)}`, { mark: s.key, says: 'Starting' }), go('output', { key: s.key })) }),
          })
        )
    );

  return h(
    'main',
    { class: 'screen', key: 'project' + p.path },
    bar(p.name),
    h('h1', null, p.name),
    h('p', { class: 'meta' }, meta.join(' · ')),
    bad && !doing ? problem(p, bad) : null,
    h(
      'div',
      { class: 'actions', key: 'actions' },
      s && button('Open', { kind: 'main', icon: 'open', busy: opening === s.key, onclick: () => open(s) }),
      on ? button('Stop', { icon: 'stop', busy: doing === 'Stopping', onclick: () => stop(p) }) : !bad && button(doing || 'Start', { kind: 'main', icon: 'play', busy: doing, disabled: !can, onclick: () => start(p) })
    ),
    !can && !on ? h('p', { class: 'none' }, 'Choose what Start runs in DevDeck on your computer.') : null,
    family(p).filter((x) => x.scripts.length).map((x) => section(x === p ? 'Scripts' : x.name, scripts(x))),
    h('div', { class: 'section', key: 'run' }, group(row({ key: 'run', lead: icon('terminal'), title: 'Run a command', onclick: () => go('output', { key: `${p.path}:$ `, path: p.path }), chevron: true })))
  );
}

// ----------------------------------------------------------------- output

const log = { key: null, last: -1, stop: null, el: null, stick: true };

/** Follow one script's output while its screen is open. */
async function watch(key) {
  if (key === log.key) return;
  log.stop?.abort();
  log.key = key;
  log.last = -1;
  log.stick = true;
  log.el?.replaceChildren();
  if (!key || key.endsWith(':$ ')) return;
  const stop = (log.stop = new AbortController());
  let first = true;
  while (!stop.signal.aborted) {
    try {
      const after = log.last >= 0 ? `&after=${log.last}` : '';
      const lines = await computer(`/api/logs${first ? '' : '/poll'}?key=${q(key)}${after}`, { signal: stop.signal, wait: 40000 });
      if (stop.signal.aborted) return;
      first = false;
      print(lines || []);
    } catch (e) {
      if (stop.signal.aborted || e.signIn) return;
      await new Promise((r) => setTimeout(r, 1500));
    }
  }
}

function print(lines) {
  const el = log.el;
  if (!el) return;
  let line = el.lastElementChild;
  for (const l of lines) {
    if (l.seq <= log.last) continue;
    log.last = l.seq;
    if (l.first) {
      el.replaceChildren();
      line = null;
    }
    if (!l.more || !line) {
      line = document.createElement('div');
      line.className = `line line-${l.stream}`;
      el.append(line);
    }
    paint(line, l.text, (url) => net.openPage(async () => url));
    if (!line.firstChild) line.append('\u200b');
  }
  while (el.childElementCount > 1000) el.firstElementChild.remove();
  if (log.stick) el.scrollTop = el.scrollHeight;
}

async function copyLog() {
  const text = [...log.el.children].map((l) => plain(l.textContent.replace('\u200b', ''))).join('\n');
  try {
    await navigator.clipboard.writeText(text);
    tell('Output copied');
  } catch {
    tell('This browser only copies on a secure page. Press and hold the text instead.');
  }
}

function output() {
  const { key } = route;
  const p = all().find((x) => key.startsWith(x.path + ':'));
  const s = p?.scripts.find((x) => x.key === key);
  const name = key.slice((p?.path.length ?? 0) + 1);
  const typing = name.startsWith('$ ');
  const on = !!s?.running;
  watch(key);

  const send = async (e) => {
    e.preventDefault();
    const field = e.currentTarget.elements.line;
    const text = field.value;
    if (on) {
      field.value = '';
      return act('/api/process/input', { body: { key, text } });
    }
    if (!text.trim()) return;
    field.value = '';
    const r = await act('/api/process/custom', { body: { path: p.path, command: text } });
    if (r?.key) replace('output', { key: r.key });
  };

  return h(
    'main',
    { class: 'screen screen-output', key: 'output' },
    bar(
      h('span', { class: 'bar-two' }, h('b', null, name === '$ ' ? 'Run a command' : name), h('span', null, p?.name)),
      [
        name !== '$ ' && h('button', { type: 'button', class: 'bar-btn', 'aria-label': 'Copy output', onclick: copyLog, key: 'copy' }, icon('copy')),
        on
          ? h('button', { type: 'button', class: 'bar-btn', 'aria-label': 'Stop', onclick: () => act(`/api/process/stop?key=${q(key)}`, { mark: key, says: 'Stopping' }), key: 'stop' }, pending.has(key) ? spinner() : icon('stop'))
          : s && h('button', { type: 'button', class: 'bar-btn', 'aria-label': 'Run', onclick: () => act(`/api/process/start?key=${q(key)}`, { mark: key, says: 'Starting' }), key: 'run' }, pending.has(key) ? spinner() : icon('play')),
      ]
    ),
    h('div', {
      class: 'log',
      own: true,
      key: 'log',
      ref: (el) => {
        log.el = el;
        el.addEventListener('scroll', () => (log.stick = el.scrollHeight - el.scrollTop - el.clientHeight < 30), { passive: true });
      },
    }),
    h('p', { class: 'log-empty' }, on ? 'Nothing printed yet' : typing ? '' : 'It has not run yet'),
    s?.ended?.problem && !on && !busy(p) ? h('div', { class: 'log-problem', key: 'problem' }, problem(p, { ...s.ended.problem, key })) : null,
    p &&
      h(
        'form',
        { class: 'line-in', onsubmit: send, key: 'in' },
        h('input', { name: 'line', autocomplete: 'off', autocapitalize: 'none', autocorrect: 'off', spellcheck: 'false', enterkeyhint: 'send', placeholder: on ? `Answer ${name}` : 'Type a command', 'aria-label': on ? `Answer ${name}` : 'Type a command' }),
        h('button', { type: 'submit', 'aria-label': 'Send' }, icon('up'))
      )
  );
}

// ------------------------------------------------------------- connecting

let trying = '';
let failed = '';
async function attempt(what, f) {
  trying = what;
  failed = '';
  now();
  try {
    await f();
    trying = '';
    return true;
  } catch (e) {
    trying = '';
    failed = e instanceof net.Refused || e.message !== 'unreachable' ? e.message : 'The computer did not answer. Check that DevDeck is open there.';
    now();
    return false;
  }
}

/** Type the code. The dash is put in for you. */
const codeField = () =>
  h('input', {
    class: 'field field-code',
    name: 'code',
    required: true,
    'aria-label': 'Code',
    placeholder: '',
    autocomplete: 'one-time-code',
    autocapitalize: 'characters',
    spellcheck: 'false',
    maxlength: '9',
    oninput: (e) => {
      const raw = e.target.value.toUpperCase().replace(/[^A-Z0-9]/g, '').slice(0, 8);
      e.target.value = raw.length > 4 ? `${raw.slice(0, 4)}-${raw.slice(4)}` : raw;
    },
  });

function connect() {
  const submit = async (e) => {
    e.preventDefault();
    const { address, code } = e.currentTarget.elements;
    if (await attempt('pair', () => net.pair(address?.value || '', code.value))) {
      link = 'connecting';
      data = null;
      if (packaged) replace('home');
      follow();
      draw();
    }
  };
  return h(
    'main',
    { class: 'screen screen-form', key: 'connect' },
    packaged && bar(''),
    h('h1', null, 'Connect to your computer'),
    h('p', { class: 'lede' }, 'Open DevDeck on the computer, choose Phone, and turn on phone access. The ', packaged ? 'address and code are' : 'code is', ' shown there.'),
    location.hash === '#expired' && !failed ? h('p', { class: 'form-note' }, 'That QR code has been replaced by a newer one. Scan it again, or type the code.') : null,
    h(
      'form',
      { onsubmit: submit },
      packaged && h('label', { class: 'label' }, 'Address', h('input', { class: 'field', name: 'address', required: true, inputmode: 'url', autocapitalize: 'none', autocorrect: 'off', spellcheck: 'false', placeholder: '192.168.', value: undefined })),
      h('label', { class: 'label' }, 'Code', codeField()),
      failed && h('p', { class: 'form-error', role: 'alert' }, failed),
      h('button', { type: 'submit', class: 'btn btn-main', disabled: !!trying }, trying && spinner(), h('span', null, 'Connect'))
    )
  );
}

let mode = 'in';
function account() {
  const [title, action] = { in: ['Sign in', 'Sign in'], up: ['Create an account', 'Create account'], reset: ['Reset your password', 'Send the email'] }[mode];
  const submit = async (e) => {
    e.preventDefault();
    const { email, password } = e.currentTarget.elements;
    const ok = await attempt('account', async () => {
      if (mode === 'reset') {
        await net.resetPassword(email.value.trim());
        tell('If that address has an account, the email is on its way.');
        mode = 'in';
        return now();
      }
      if (mode === 'up' && !(await net.signUp(email.value.trim(), password.value))) {
        tell('Open the email we sent to confirm your address, then sign in.');
        mode = 'in';
        return now();
      }
      if (mode === 'in') await net.signIn(email.value.trim(), password.value);
      await net.findComputers();
    });
    if (ok && net.account) back();
  };
  const other = (to, text) => h('button', { type: 'button', class: 'linkish', key: to, onclick: () => ((mode = to), (failed = ''), now()) }, text);
  return h(
    'main',
    { class: 'screen screen-form', key: 'account' + mode },
    bar(''),
    h('h1', null, title),
    mode !== 'reset' && h('p', { class: 'lede' }, 'Sign in here and in DevDeck on your computer, and this phone finds it from anywhere.'),
    h(
      'form',
      { onsubmit: submit },
      h('label', { class: 'label' }, 'Email', h('input', { class: 'field', name: 'email', type: 'email', required: true, autocomplete: 'username' })),
      mode !== 'reset' && h('label', { class: 'label' }, 'Password', h('input', { class: 'field', name: 'password', type: 'password', required: true, minlength: '8', autocomplete: mode === 'up' ? 'new-password' : 'current-password' })),
      failed && h('p', { class: 'form-error', role: 'alert' }, failed),
      h('button', { type: 'submit', class: 'btn btn-main', disabled: !!trying }, trying && spinner(), h('span', null, action))
    ),
    h('div', { class: 'links' }, mode === 'in' ? [other('up', 'Create an account'), other('reset', 'Forgot password')] : other('in', 'Back to sign in'))
  );
}

const alive = new Map();
async function checkComputers() {
  await net.findComputers().catch(() => {});
  draw();
  await Promise.all(net.computers.map(async (c) => (alive.set(c, !!(await net.reach(c))), draw())));
}

function computers() {
  if (!packaged)
    return h(
      'main',
      { class: 'screen', key: 'computers' },
      bar('This phone'),
      h('h1', null, data?.computer || 'Computer'),
      h('p', { class: 'meta' }, data ? `DevDeck ${data.version}` : 'Not reachable'),
      h(
        'div',
        { class: 'section' },
        group(
          row({
            key: 'out',
            title: 'Disconnect this phone',
            note: 'You can connect again with the code',
            onclick: async () => {
              await net.disconnect();
              data = null;
              link = 'locked';
              turn++;
              route.n > 0 ? history.go(-route.n) : replace('home');
            },
          })
        )
      ),
      h('p', { class: 'foot' }, 'Use your browser’s menu to add DevDeck to the home screen. It then opens like an app.')
    );

  const list = net.computers;
  return h(
    'main',
    { class: 'screen', key: 'computers' },
    route.n > 0 && bar('Computers'),
    h('h1', null, list.length ? 'Computers' : 'Your projects, on your phone'),
    !list.length && h('p', { class: 'lede' }, 'DevDeck on your computer finds and runs your projects. Connect to it to start, stop and open them from here.'),
    list.length
      ? group(
          list.map((c) =>
            row({
              key: c.name || c.lan,
              lead: alive.has(c) ? dot(alive.get(c) ? 'on' : 'off') : spinner(),
              title: c.name || c.lan,
              note: alive.get(c) === false ? 'Not reachable now' : c === net.current ? 'Connected' : null,
              onclick: () => {
                if (c !== net.current || !data) {
                  net.choose(c);
                  data = null;
                  link = 'connecting';
                  follow();
                }
                replace('home');
              },
              trail: h('button', { type: 'button', class: 'round', 'aria-label': `Remove ${c.name}`, onclick: () => (net.forget(c), alive.delete(c), (data = null), draw(), net.current && follow()) }, icon('close')),
            })
          )
        )
      : null,
    h(
      'div',
      { class: 'section', key: 'add' },
      group(
        row({ key: 'code', lead: icon('computer'), title: 'Connect with a code', note: 'On the same Wi-Fi', onclick: () => ((failed = ''), go('connect')), chevron: true }),
        net.account
          ? row({ key: 'acc', lead: icon('user'), title: net.account.email, note: 'Finds your computers from anywhere', trail: button('Sign out', { onclick: () => (net.signOut(), draw()) }) })
          : row({ key: 'acc', lead: icon('user'), title: 'Sign in', note: 'Finds your computers from anywhere', onclick: () => ((mode = 'in'), (failed = ''), go('account')), chevron: true })
      )
    )
  );
}

// ---------------------------------------------------------------- drawing

let queued = false;
function draw() {
  if (queued) return;
  queued = true;
  requestAnimationFrame(() => ((queued = false), now()));
}
let checked = false;
function now() {
  const view = { home, project, output, connect, account, computers }[route.view] || home;
  if (route.view === 'computers' && packaged && !checked) {
    checked = true;
    checkComputers();
  } else if (route.view !== 'computers') checked = false;
  render(root, view());
  scrolled();
}
const scrolled = () => document.documentElement.classList.toggle('is-scrolled', scrollY > 44);
addEventListener('scroll', scrolled, { passive: true });

if ('serviceWorker' in navigator && !packaged && isSecureContext) navigator.serviceWorker.register('/sw.js').catch(() => {});
now();
follow();
