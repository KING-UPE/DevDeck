// Ctrl K: go anywhere, start anything. It opens at once, because it is opened
// many times a day.

import { act, busyOf, editor, isRunning, openPage, pageOf, start, startable, state, stop, visible } from './api.js';
import { build, h, icon, render } from './dom.js';
import { dot } from './ui.js';

let el = null;

/** Letters in order, better when they start words. 0 means no match. */
export function score(query, text) {
  const q = query.toLowerCase();
  const t = text.toLowerCase();
  if (!q) return 1;
  const at = t.indexOf(q);
  if (at === 0) return 100 - t.length / 100;
  if (at > 0) return (/[\s\-_/.]/.test(t[at - 1]) ? 80 : 60) - t.length / 100;
  let i = 0;
  for (const c of t) if (c === q[i]) i++;
  return i === q.length ? 20 - t.length / 100 : 0;
}

function commands(go) {
  const list = [
    { text: 'Home', icon: 'home', run: () => go('home') },
    { text: 'Ports', icon: 'ports', run: () => go('ports') },
    { text: 'Phone', icon: 'phone', run: () => go('phone') },
    { text: 'Settings', icon: 'settings', run: () => go('settings') },
    { text: 'Look for new projects', icon: 'refresh', run: () => act('rescan') },
    { text: 'Add a folder', icon: 'folder', run: () => act('pick_workspace') },
  ];
  if (state.projects.some((p) => p.running)) list.unshift({ text: 'Stop everything', icon: 'stop', run: () => act('stop_everything') });
  return list;
}

function results(query, go) {
  // "start shop" and "stop shop" do what they say.
  const verb = /^(start|stop|open|edit)\s+(.*)$/i.exec(query);
  const word = verb ? verb[2] : query;
  const ed = editor();
  const rows = visible()
    .map((p) => {
      const running = isRunning(p);
      const page = pageOf(p);
      const does = {
        start: !running && startable(p).length && { text: `Start ${p.name}`, icon: 'play', run: () => (start(p), go('project', p.path)) },
        stop: running && { text: `Stop ${p.name}`, icon: 'stop', run: () => stop(p) },
        open: page && { text: `Open ${p.name}`, icon: 'open', run: () => openPage(page.port) },
        edit: ed && { text: `Edit ${p.name} in ${ed.name}`, icon: 'code', run: () => act('open_with', { path: p.path, id: ed.id }) },
      };
      const s = Math.max(score(word, p.name), score(word, p.place) * 0.6);
      const row = verb ? does[verb[1].toLowerCase()] : { text: p.name, note: p.place || p.kind, dot: running || busyOf(p) ? 'on' : 'off', run: () => go('project', p.path), alt: does.stop || does.start };
      return row && s ? { ...row, score: s + (running ? 5 : 0) + (p.last_started ? 3 : 0) + (p.last_started / 1e10) } : null;
    })
    .filter(Boolean)
    .sort((a, b) => b.score - a.score)
    .slice(0, 8);
  const more = commands(go)
    .map((c) => ({ ...c, score: score(query, c.text) }))
    .filter((c) => c.score > 15)
    .sort((a, b) => (query ? b.score - a.score : 0));
  return [...rows, ...more].slice(0, query ? 10 : 14);
}

export function togglePalette(go) {
  if (el) return close();
  let query = '';
  let at = 0;
  let list = [];
  const run = (r, alt) => {
    if (!r) return;
    close();
    (alt && r.alt ? r.alt : r).run();
  };
  const draw = () => {
    list = results(query, go);
    at = Math.min(at, Math.max(0, list.length - 1));
    render(
      el,
      h(
        'div',
        { class: 'palette-in' },
        h(
          'div',
          { class: 'palette-field' },
          icon('search'),
          h('input', {
            placeholder: 'Find a project, or type start, stop, open, edit',
            'aria-label': 'Search',
            role: 'combobox',
            'aria-expanded': 'true',
            'aria-controls': 'palette-list',
            'aria-activedescendant': list.length ? `palette-${at}` : null,
            autocomplete: 'off',
            spellcheck: 'false',
            oninput: (e) => ((query = e.target.value.trimStart()), (at = 0), draw()),
          })
        ),
        h(
          'div',
          { class: 'palette-list', id: 'palette-list', role: 'listbox' },
          list.map((r, i) =>
            h(
              'div',
              { class: `palette-row${i === at ? ' is-at' : ''}`, role: 'option', id: `palette-${i}`, 'aria-selected': String(i === at), key: r.text + i, onclick: (e) => run(r, e.ctrlKey), onpointermove: () => i !== at && ((at = i), draw()) },
              r.icon ? icon(r.icon) : h('span', { class: 'palette-dot' }, dot(r.dot)),
              h('span', { class: 'palette-text' }, r.text),
              r.note && h('span', { class: 'palette-note' }, r.note),
              i === at && r.alt && h('span', { class: 'palette-alt' }, h('kbd', null, state.os === 'macos' ? '⌘ ↵' : 'Ctrl ↵'), r.alt.icon === 'stop' ? 'Stop' : 'Start')
            )
          ),
          !list.length && h('p', { class: 'palette-none' }, 'Nothing by that name')
        )
      )
    );
    el.querySelector('.is-at')?.scrollIntoView({ block: 'nearest' });
  };
  el = build(
    h('dialog', {
      class: 'palette',
      'aria-label': 'Search',
      oncancel: (e) => (e.preventDefault(), close()),
      onclick: (e) => e.target === el && close(),
      onkeydown: (e) => {
        const d = { ArrowDown: 1, ArrowUp: -1 }[e.key];
        if (d && list.length) {
          e.preventDefault();
          at = (at + d + list.length) % list.length;
          draw();
        } else if (e.key === 'Enter') {
          e.preventDefault();
          run(list[at], e.ctrlKey || e.metaKey);
        }
      },
    })
  );
  document.body.append(el);
  draw();
  el.showModal();
  el.querySelector('input').focus();
}

function close() {
  el.close();
  el.remove();
  el = null;
}
