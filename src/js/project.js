// One project: start it, see what it says, answer it.

import { act, ask, busyOf, editor, family, isRunning, openPage, pageOf, parts, plural, problemOf, project, since, start, startable, state, stop } from './api.js';
import { h, icon } from './dom.js';
import { LogView } from './log.js';
import { button, copy, dialog, dot, iconButton, menu, spinner } from './ui.js';

const log = new LogView();
export const onOutput = (e) => log.output(e);

let checks = [];
let checksFor = '';
/** What the user picked in the script list, by project path. */
const picked = new Map();
/** Key of a script just started by hand, to show it as soon as it exists. */
let redraw = () => {};
export const onRedraw = (f) => (redraw = f);

async function loadChecks(p) {
  const id = JSON.stringify([p.path, p.running, p.busy, p.scripts.map((s) => s.ended?.at)]);
  if (id === checksFor) return;
  checksFor = id;
  const all = await Promise.all(startable(p).concat(p.main.length ? [] : [p]).map((x) => ask('project_checks', { path: x.path }).then((l) => l.map((c) => ({ ...c, path: x.path, part: x === p ? '' : x.name })), () => [])));
  if (checksFor !== id) return;
  checks = all.flat();
  redraw();
}

/** Look at the checks again, after a file may have changed outside. */
export const recheck = () => (checksFor = '');

/** The script whose output is shown: the user's choice, else what matters. */
function shown(all) {
  const mine = picked.get(all.path);
  const list = all.scripts;
  return (
    list.find((s) => s.key === mine) ||
    list.find((s) => s.ended?.problem) ||
    list.find((s) => s.running && s.port) ||
    list.find((s) => s.running) ||
    list.find((s) => s.ended) ||
    list.find((s) => s.main) ||
    list[0] ||
    null
  );
}

/** Show a script's output, from anywhere. */
export function pick(path, key) {
  picked.set(path, key);
  redraw();
}

export function leave() {
  log.show(null);
}

export function projectMenu(p, anchor, go) {
  const openers = state.openers;
  menu(anchor, [
    ...openers.filter((o) => o.kind === 'editor').slice(0, 6).map((o) => ({ label: `Open in ${o.name}`, icon: 'code', onpick: () => act('open_with', { path: p.path, id: o.id }) })),
    openers.some((o) => o.kind === 'agent') && '-',
    ...openers.filter((o) => o.kind === 'agent').map((o) => ({ label: `Open ${o.name} here`, icon: 'terminal', onpick: () => act('open_with', { path: p.path, id: o.id }) })),
    '-',
    { label: 'Open folder', icon: 'folder', onpick: () => act('open_with', { path: p.path, id: 'folder' }) },
    { label: 'Open terminal', icon: 'terminal', onpick: () => act('open_with', { path: p.path, id: 'terminal' }) },
    { label: 'Copy path', icon: 'copy', onpick: () => copy(p.path, 'Path copied') },
    '-',
    { label: p.pinned ? 'Unpin' : 'Pin', icon: 'pin', onpick: () => act('update_project', { path: p.path, change: { pinned: !p.pinned } }) },
    {
      label: 'Rename',
      icon: 'rename',
      onpick: async () => {
        const name = await dialog({ title: 'Rename', text: 'Only in DevDeck. The folder keeps its name.', input: { value: p.name }, confirm: 'Rename' });
        if (name !== null) act('update_project', { path: p.path, change: { name } });
      },
    },
    {
      label: 'Hide from DevDeck',
      icon: 'hide',
      onpick: async () => {
        const yes = await dialog({ title: `Hide ${p.name}?`, text: 'Nothing is deleted. You can bring it back in Settings.', confirm: 'Hide' });
        if (yes && (await act('update_project', { path: p.path, change: { hidden: true } }))) go?.('home');
      },
    },
  ]);
}

/** Choose what Start runs. */
function startMenu(p, anchor) {
  const open = () =>
    menu(anchor, [
      { head: 'What Start runs' },
      ...p.scripts
        .filter((s) => !s.name.startsWith('$ '))
        .map((s) => ({
          label: s.name,
          checked: p.main.includes(s.name),
          onpick: () => {
            const main = p.main.includes(s.name) ? p.main.filter((m) => m !== s.name) : [...p.main, s.name];
            act('update_project', { path: p.path, change: { main } });
          },
        })),
      p.main_chosen && '-',
      p.main_chosen && { label: 'Let DevDeck decide', onpick: () => act('update_project', { path: p.path, change: { main: [] } }) },
    ]);
  open();
}

export function problemCard(p, problem, { onshow } = {}) {
  return h(
    'div',
    { class: 'problem', key: 'problem', role: 'alert' },
    h('div', { class: 'problem-icon' }, icon('alert')),
    h('div', { class: 'problem-text' }, h('strong', null, problem.title), problem.detail && h('p', null, problem.detail)),
    h(
      'div',
      { class: 'problem-actions' },
      problem.fix && button(problem.fix_label, { kind: 'main', small: true, onclick: () => act('fix_problem', { key: problem.key }) }),
      !problem.fix && button('Try again', { small: true, onclick: () => start(p) }),
      onshow && button('Show output', { small: true, onclick: onshow }),
      iconButton('close', 'Dismiss', { onclick: () => act('dismiss_problem', { key: problem.key }) })
    )
  );
}

function uptime(p) {
  const t = since(Math.min(...p.scripts.filter((s) => s.started_at).map((s) => s.started_at)));
  return t === 'just now' ? 'Just started' : `Up for ${t}`;
}

function gitLine(p) {
  const g = p.git;
  if (!g) return null;
  const bits = [g.changed && plural(g.changed, 'change'), g.ahead && `${g.ahead} to push`, g.behind && `${g.behind} to pull`].filter(Boolean);
  return h('span', { class: 'meta-item' }, icon('branch'), g.branch, bits.length ? h('span', { class: 'meta-quiet' }, bits.join(', ')) : null);
}

function share(p) {
  const page = pageOf(p);
  if (!page) return null;
  const url = state.shares[page.path];
  if (url)
    return h(
      'div',
      { class: 'notice', key: 'share' },
      icon('globe'),
      h('div', { class: 'notice-text' }, h('strong', null, 'Anyone with the link can see this'), h('span', { class: 'mono' }, url.replace('https://', ''))),
      button('Copy link', { small: true, onclick: () => copy(url, 'Link copied') }),
      button('Stop sharing', { small: true, onclick: () => act('unshare_project', { path: page.path }) })
    );
  return null;
}

let sharing = '';
async function makeLink(page) {
  if (!(await ask('remote_ready'))) {
    const yes = await dialog({
      title: 'Install cloudflared?',
      text: 'Links run through a small free program from Cloudflare. No account is needed. DevDeck installs it with this computer’s package manager.',
      confirm: 'Install',
    });
    if (!yes) return;
    sharing = 'Installing';
    redraw();
    const ok = await act('install_remote');
    if (!ok) {
      sharing = '';
      return redraw();
    }
  }
  sharing = 'Making a link';
  redraw();
  const url = await act('share_project', { path: page.path });
  sharing = '';
  redraw();
  if (url) copy(url, 'Link copied');
}

function scriptRow(s, current, p) {
  const live = s.running;
  return h(
    'div',
    { class: `script${s === current ? ' is-current' : ''}`, key: s.key },
    h(
      'button',
      { type: 'button', class: 'script-pick', title: s.command, 'aria-current': s === current ? 'true' : null, onclick: () => pick(p.path, s.key) },
      dot(live ? 'on' : s.ended?.problem ? 'bad' : 'off'),
      h('span', { class: 'script-name' }, s.name),
      live && s.port && h('span', { class: 'script-port' }, `:${s.port}`)
    ),
    live
      ? iconButton('stop', `Stop ${s.name}`, { class: 'icon-btn script-go', onclick: () => act('stop_script', { key: s.key }) })
      : iconButton('play', `Run ${s.name}`, { class: 'icon-btn script-go', onclick: () => (pick(p.path, s.key), act('start_script', { key: s.key })) })
  );
}

export function projectView(path, go) {
  const p = project(path);
  if (!p) return h('div', { class: 'page', key: 'gone' }, h('p', { class: 'quiet' }, 'This project is no longer there.'));
  loadChecks(p);

  const list = parts(p.path);
  const all = { path: p.path, scripts: family(p).flatMap((x) => x.scripts.map((s) => (x === p ? s : { ...s, name: s.name, part: x }))) };
  const current = shown(all);
  log.show(current ? current.key : null);

  const running = isRunning(p);
  const doing = busyOf(p);
  const problem = problemOf(p);
  const page = pageOf(p);
  const ed = editor();
  const can = startable(p).length > 0;

  return h(
    'div',
    { class: 'page page-project', key: 'project-' + p.path },
    h(
      'header',
      { class: 'head' },
      h(
        'div',
        { class: 'head-text' },
        h('h1', null, p.name),
        h(
          'div',
          { class: 'meta' },
          h('span', { class: 'meta-item' }, p.kind),
          p.place && h('span', { class: 'meta-item' }, icon('folder'), p.place),
          gitLine(p),
          running && page && h('span', { class: 'meta-item meta-live' }, dot('on'), uptime(page))
        )
      ),
      h(
        'div',
        { class: 'head-actions' },
        page && button('Share', { icon: 'link', busy: !!sharing, onclick: () => makeLink(page), title: 'Give someone a link to this page' }),
        ed && button(ed.name, { icon: 'code', onclick: () => act('open_with', { path: p.path, id: ed.id }) }),
        iconButton('more', 'More', { class: 'icon-btn icon-btn-line', 'aria-haspopup': 'menu', onclick: (e) => projectMenu(p, e.currentTarget, go) })
      )
    ),

    h(
      'div',
      { class: `starter${running ? ' is-running' : ''}`, key: 'starter' },
      doing
        ? h('div', { class: 'starter-state' }, spinner(), h('span', null, doing))
        : running
          ? h('div', { class: 'starter-state' }, dot('on'), page ? h('button', { class: 'address', type: 'button', onclick: () => openPage(page.port) }, `localhost:${page.port}`) : h('span', null, 'Running'))
          : h(
              'div',
              { class: 'starter-state' },
              h('span', { class: 'quiet' }, can ? 'Start runs' : 'DevDeck cannot tell how this starts'),
              list.length && !p.main.length
                ? h('span', { class: 'mono' }, startable(p).map((x) => x.name).join(', '))
                : h('button', { type: 'button', class: 'choose', 'aria-haspopup': 'menu', onclick: (e) => startMenu(p, e.currentTarget) }, h('span', { class: 'mono' }, p.main.join(', ') || 'Choose a script'), icon('down'))
            ),
      h(
        'div',
        { class: 'starter-actions' },
        page && button('Open', { kind: 'main', icon: 'open', onclick: () => openPage(page.port), key: 'open' }),
        (running || doing) && button('Stop', { icon: 'stop', onclick: () => stop(p), key: 'stop' }),
        !running && !doing && button('Start', { kind: problem?.fix ? 'plain' : 'main', icon: 'play', disabled: !can, onclick: () => (picked.delete(p.path), start(p)), key: 'start' })
      )
    ),

    problem && problemCard(p, problem, { onshow: current?.key !== problem.key ? () => pick(p.path, problem.key) : null }),
    share(p),
    !running && !doing && !problem && checks.length && checksFor.includes(JSON.stringify(p.path))
      ? h(
          'div',
          { class: 'group checks', key: 'checks' },
          checks.map((c) =>
            h(
              'div',
              { class: 'check', key: c.path + c.id },
              h('div', { class: 'check-text' }, h('strong', null, c.part ? `${c.part}: ${c.title}` : c.title), h('span', null, c.detail)),
              c.action && button(c.action_label, { small: true, onclick: async () => (await act('fix_check', { path: c.path, action: c.action }), recheck(), redraw()) })
            )
          )
        )
      : null,

    h(
      'div',
      { class: 'work', key: 'work' },
      h(
        'nav',
        { class: 'scripts', 'aria-label': 'Scripts' },
        family(p).map((x) => [
          list.length && x.scripts.length ? h('div', { class: 'scripts-head', key: 'h' + x.path }, x === p ? 'Whole project' : x.name) : null,
          [...x.scripts].sort((a, b) => b.main - a.main || a.name.localeCompare(b.name)).map((s) => scriptRow(all.scripts.find((y) => y.key === s.key), current, p)),
        ])
      ),
      h(
        'div',
        { class: 'console' },
        h(
          'div',
          { class: 'console-head' },
          h('span', { class: 'mono console-command' }, current ? current.command : ''),
          current?.running && iconButton('refresh', 'Restart', { onclick: () => act('restart_script', { key: current.key }) }),
          iconButton('copy', 'Copy output', { onclick: () => copy(log.text(), 'Output copied') }),
          iconButton('trash', 'Clear output', { onclick: () => log.clear() })
        ),
        h(
          'div',
          { class: 'console-body' },
          h('div', { class: 'log mono', own: true, tabindex: '0', 'aria-label': 'Output', ref: (el) => log.attach(el) }),
          h('p', { class: 'log-empty' }, current?.running ? 'Nothing printed yet' : 'Output appears here'),
          h('button', { type: 'button', class: 'to-end', onclick: () => ((log.stick = true), log.toEnd()) }, 'Latest', icon('down'))
        ),
        commandBar(p, current)
      )
    )
  );
}

/** One field: answers a running script, or runs a command of your own. */
function commandBar(p, current) {
  const answering = !!current?.running;
  const send = async (e) => {
    e.preventDefault();
    const field = e.currentTarget.elements.line;
    const text = field.value;
    if (answering) {
      field.value = '';
      return act('send_input', { key: current.key, text });
    }
    if (!text.trim()) return;
    field.value = '';
    const key = await act('run_command', { path: (current?.part || p).path, line: text });
    if (typeof key === 'string') pick(p.path, key);
  };
  return h(
    'form',
    { class: 'command', onsubmit: send, key: 'command' },
    h('span', { class: 'command-sign mono', 'aria-hidden': 'true' }, answering ? '>' : '$'),
    h('input', {
      name: 'line',
      class: 'mono',
      autocomplete: 'off',
      spellcheck: 'false',
      placeholder: answering ? `Answer ${current.name}` : 'Run a command in this folder',
      'aria-label': answering ? `Answer ${current.name}` : 'Run a command in this folder',
    }),
    h('button', { type: 'submit', class: 'icon-btn', 'aria-label': 'Send', title: 'Send' }, icon('up'))
  );
}
