// Home: what is running, what went wrong, what you were doing, what is at risk.

import { act, ago, busyOf, isRunning, openPage, pageOf, plural, problemOf, project, since, start, startable, state, stop, tops } from './api.js';
import { h, icon } from './dom.js';
import { pick, problemCard } from './project.js';
import { button, dot, empty, group, iconButton, row, section, spinner } from './ui.js';

export function welcome() {
  return h(
    'div',
    { class: 'page page-welcome', key: 'welcome' },
    h(
      'div',
      { class: 'welcome' },
      h('img', { src: 'assets/logo.png', width: '56', height: '56', alt: '' }),
      h('h1', null, 'Where do you keep your projects?'),
      h('p', null, 'Choose the folder. DevDeck finds every project in it and works out how each one starts.'),
      button('Choose a folder', { kind: 'main', icon: 'folder', busy: state.scanning, onclick: () => act('pick_workspace') }),
      h('p', { class: 'quiet small' }, 'It only reads your folders. Nothing runs until you press Start.')
    )
  );
}

/** A project in any list, with the one button that makes sense for it now. */
export function projectRow(p, go, note) {
  const running = isRunning(p);
  const doing = busyOf(p);
  const page = pageOf(p);
  const started = running && Math.min(...[p, ...state.projects.filter((x) => x.parent === p.path)].flatMap((x) => x.scripts.map((s) => s.started_at || Infinity)));
  return row({
    key: p.path,
    lead: doing ? spinner() : running ? dot('on') : null,
    title: p.name,
    note: doing || (running ? [page && h('span', { class: 'mono' }, `localhost:${page.port}`), page && ' · ', since(started) === 'just now' ? 'Just started' : `Up for ${since(started)}`] : note),
    onclick: () => go('project', p.path),
    label: `Show ${p.name}`,
    trail: [
      page && button('Open', { small: true, icon: 'open', onclick: () => openPage(page.port), key: 'open' }),
      running || doing
        ? button('Stop', { small: true, icon: 'stop', onclick: () => stop(p), key: 'stop' })
        : startable(p).length
          ? button('Start', { small: true, icon: 'play', onclick: () => start(p), key: 'start' })
          : null,
    ],
  });
}

function atRisk() {
  // One row for each repository, however many projects are in it.
  const seen = new Set();
  return tops()
    .filter((p) => p.git && (p.git.changed || p.git.ahead || !p.git.tracked) && !seen.has(p.git.root) && seen.add(p.git.root))
    .map((p) => {
      const g = p.git;
      const what = [g.changed && `${plural(g.changed, 'file')} not committed`, g.tracked ? g.ahead && `${plural(g.ahead, 'commit')} not pushed` : 'never pushed'];
      const note = what.filter(Boolean).join(', ');
      return { p, note: note[0].toUpperCase() + note.slice(1), weight: (g.tracked ? 0 : 1e6) + g.ahead * 100 + g.changed };
    })
    .sort((a, b) => b.weight - a.weight);
}

let allRisk = false;

export function homeView(go, redraw) {
  const list = tops();
  const running = list.filter((p) => isRunning(p) || busyOf(p));
  const troubled = list.filter((p) => problemOf(p));
  const rest = list.filter((p) => !running.includes(p) && !troubled.includes(p));
  const recent = rest.filter((p) => p.last_started).sort((a, b) => b.last_started - a.last_started);
  const pinned = rest.filter((p) => p.pinned && !recent.slice(0, 5).includes(p));
  const shown = [...recent.slice(0, 5), ...pinned];
  const risk = atRisk();
  // A website and its API are one project to whoever left them running.
  const whole = (p) => (p?.parent && project(p.parent)) || p;
  const resume = [...new Set(state.resume.map((path) => whole(project(path))))].filter((p) => p && !isRunning(p));

  if (!list.length)
    return h(
      'div',
      { class: 'page', key: 'home' },
      state.scanning
        ? h('div', { class: 'empty' }, spinner(), h('p', null, 'Looking for projects'))
        : empty('No projects found', 'DevDeck looks for folders with a package.json, composer.json, requirements.txt and the like.', button('Add another folder', { kind: 'main', icon: 'folder', onclick: () => act('pick_workspace') }), button('Look again', { icon: 'refresh', onclick: () => act('rescan') }))
    );

  return h(
    'div',
    { class: 'page', key: 'home' },
    h(
      'header',
      { class: 'head' },
      h('div', { class: 'head-text' }, h('h1', null, running.length ? `${plural(running.length, 'project')} running` : 'Nothing is running')),
      h('div', { class: 'head-actions' }, running.length > 1 && button('Stop all', { icon: 'stop', onclick: () => act('stop_everything') }))
    ),

    resume.length
      ? h(
          'div',
          { class: 'notice notice-accent', key: 'resume' },
          h('div', { class: 'notice-text' }, h('strong', null, 'Pick up where you left off'), h('span', null, resume.map((p) => p.name).join(', '))),
          button('Not now', { small: true, kind: 'quiet', onclick: () => act('resume', { start: false }) }),
          button(resume.length > 1 ? `Start all ${resume.length}` : 'Start', { small: true, kind: 'main', icon: 'play', onclick: () => act('resume', { start: true }) })
        )
      : null,

    troubled.length
      ? section(
          'Needs a hand',
          null,
          troubled.map((p) => {
            const problem = problemOf(p);
            return h(
              'div',
              { key: p.path, class: 'trouble' },
              h('button', { type: 'button', class: 'trouble-name', onclick: () => (pick(p.path, problem.key), go('project', p.path)) }, p.name, icon('right')),
              problemCard(p, problem)
            );
          })
        )
      : null,

    running.length ? section('Running', null, group(running.map((p) => projectRow(p, go)))) : null,
    shown.length ? section(recent.length ? 'Recent' : 'Pinned', null, group(shown.map((p) => projectRow(p, go, p.last_started ? `${p.kind} · ${ago(p.last_started)}` : p.kind)))) : null,
    !shown.length && rest.length ? section('Your projects', null, group(rest.slice(0, 8).map((p) => projectRow(p, go, p.place ? `${p.kind} · ${p.place}` : p.kind)))) : null,

    risk.length
      ? section(
          'Only on this computer',
          risk.length > 4 && button(allRisk ? 'Show less' : `Show all ${risk.length}`, { kind: 'quiet', small: true, onclick: () => ((allRisk = !allRisk), redraw()) }),
          group(
            risk.slice(0, allRisk ? 99 : 4).map(({ p, note }) =>
              row({
                key: p.path,
                lead: icon('branch'),
                title: p.name,
                note,
                onclick: () => go('project', p.path),
                label: `Show ${p.name}`,
                trail: iconButton('terminal', 'Open a terminal here', { onclick: () => act('open_with', { path: p.path, id: 'terminal' }) }),
              })
            )
          )
        )
      : null
  );
}
