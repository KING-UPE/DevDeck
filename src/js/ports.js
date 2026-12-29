// Every port in use on this computer, whoever started it, and a way to free it.

import { act, ask, openPage, project } from './api.js';
import { h, icon } from './dom.js';
import { pick } from './project.js';
import { button, dialog, empty, group, iconButton, section, spinner } from './ui.js';

let rows = null;
let timer = 0;
let showSystem = false;
let freeing = new Set();
let redraw = () => {};

export function enter(draw) {
  redraw = draw;
  const load = async () => {
    try {
      rows = await ask('list_ports');
    } catch {
      rows = rows || [];
    }
    redraw();
  };
  load();
  // One look at a time, however long a busy computer takes over it.
  let looking = false;
  timer = setInterval(async () => {
    if (document.hidden || looking) return;
    looking = true;
    await load();
    looking = false;
  }, 3000);
}
export function leave() {
  clearInterval(timer);
}

async function free(r, name) {
  if (r.group === 'system') {
    const yes = await dialog({ title: `Stop ${r.program}?`, text: `It holds port ${r.port}. It does not look like one of your projects, so something else may need it.`, confirm: 'Stop it', danger: true });
    if (!yes) return;
  }
  freeing.add(r.port);
  redraw();
  await act('free_port', { port: r.port });
  freeing.delete(r.port);
  rows = await ask('list_ports').catch(() => rows);
  redraw();
}

function portRow(r, go) {
  const p = r.project && project(r.project);
  const own = p && p.parent ? project(p.parent) || p : p;
  const name = !p ? r.program : own === p ? p.name : `${own.name} / ${p.name}`;
  return h(
    'div',
    { class: 'row', key: `${r.port}-${r.pid}` },
    h('div', { class: 'port-number mono' }, r.port),
    h(
      'div',
      { class: 'row-text' },
      h('div', { class: 'row-title' }, p ? h('button', { type: 'button', class: 'linkish', onclick: () => (r.key && pick(own.path, r.key), go('project', own.path)) }, name) : name),
      h('div', { class: 'row-note', title: [r.command, r.folder].filter(Boolean).join('\n') }, p ? [r.program, r.key ? null : ' · started outside DevDeck'] : [r.args, r.folder].filter(Boolean).join(' · ') || `Process ${r.pid}`)
    ),
    h(
      'div',
      { class: 'row-trail' },
      r.group === 'project' && iconButton('open', `Open localhost:${r.port}`, { onclick: () => openPage(r.port) }),
      button('Stop', { small: true, icon: 'stop', busy: freeing.has(r.port), onclick: () => free(r, name) })
    )
  );
}

export function portsView(go) {
  const list = rows || [];
  const of = (g) => list.filter((r) => r.group === g);
  const [mine, dev, system] = [of('project'), of('dev'), of('system')];
  return h(
    'div',
    { class: 'page', key: 'ports' },
    h('header', { class: 'head' }, h('div', { class: 'head-text' }, h('h1', null, 'Ports'), h('p', { class: 'lede' }, 'What is listening on this computer, including servers left behind by a closed terminal or an AI agent.'))),
    !rows && h('div', { class: 'empty' }, spinner()),
    rows && !mine.length && !dev.length && empty('No development servers', 'When something holds a port you need, you can stop it here.'),
    mine.length ? section('Your projects', null, group(mine.map((r) => portRow(r, go)))) : null,
    dev.length ? section('Other development tools', null, group(dev.map((r) => portRow(r, go)))) : null,
    system.length
      ? section(
          'Everything else',
          h('button', { type: 'button', class: 'btn btn-quiet btn-small', 'aria-expanded': String(showSystem), onclick: () => ((showSystem = !showSystem), redraw()) }, showSystem ? 'Hide' : `Show ${system.length}`),
          showSystem && group(system.map((r) => portRow(r, go)))
        )
      : null
  );
}
