import { act, plural, state } from './api.js';
import { h, icon } from './dom.js';
import { button, dialog, group, iconButton, menu, row, section, segments, toggle } from './ui.js';

const SITE = 'https://king-upe.github.io/DevDeck/';

export function settingsView() {
  const s = state.settings;
  const editors = state.openers.filter((o) => o.kind === 'editor');
  const ed = editors.find((o) => o.id === s.editor) || editors[0];
  const hidden = state.projects.filter((p) => p.hidden);
  const set = (key, value) => act('set_setting', { key, value });

  return h(
    'div',
    { class: 'page', key: 'settings' },
    h('header', { class: 'head' }, h('div', { class: 'head-text' }, h('h1', null, 'Settings'))),

    section(
      'Project folders',
      button('Look again', { kind: 'quiet', small: true, icon: 'refresh', busy: state.scanning, onclick: () => act('rescan') }),
      group(
        state.workspaces.map((w) =>
          row({
            key: w.path,
            lead: icon('folder'),
            title: w.name,
            note: w.found ? w.path : `Not found right now: ${w.path}`,
            trail: iconButton('close', `Remove ${w.name}`, {
              onclick: async () => {
                const n = state.projects.filter((p) => p.workspace === w.path).length;
                if (await dialog({ title: `Remove ${w.name}?`, text: `${plural(n, 'project')} will leave the list. The folder itself is not touched.`, confirm: 'Remove' })) act('remove_workspace', { path: w.path });
              },
            }),
          })
        ),
        row({ key: 'add', lead: icon('plus'), title: 'Add a folder', onclick: () => act('pick_workspace') })
      )
    ),

    section(
      'This app',
      null,
      group(
        row({ key: 'theme', title: 'Appearance', trail: segments(s.theme, [['system', 'Auto'], ['light', 'Light'], ['dark', 'Dark']], (v) => set('theme', v), 'Appearance') }),
        row({
          key: 'editor',
          title: 'Editor',
          note: editors.length ? null : 'None found. Install one and press Look again.',
          trail: editors.length
            ? h('button', { type: 'button', class: 'btn btn-plain btn-small', 'aria-haspopup': 'menu', onclick: (e) => menu(e.currentTarget, editors.map((o) => ({ label: o.name, checked: o.id === ed.id, onpick: () => set('editor', o.id) }))) }, h('span', null, ed.name), icon('down'))
            : null,
        }),
        row({
          key: 'close',
          title: 'Keep running when the window is closed',
          note: 'Projects stay up, and DevDeck stays in the tray.',
          trail: toggle(!s.close_quits, 'Keep running when the window is closed', (on) => set('close_quits', on ? '0' : '1')),
        })
      )
    ),

    hidden.length
      ? section(
          'Hidden projects',
          null,
          group(hidden.map((p) => row({ key: p.path, title: p.name, note: p.path, trail: button('Show again', { small: true, onclick: () => act('update_project', { path: p.path, change: { hidden: false } }) }) })))
        )
      : null,

    section(
      'About',
      null,
      group(
        row({ key: 'v', title: 'Version', trail: h('span', { class: 'quiet' }, state.version) }),
        row({ key: 'help', title: 'Help', onclick: () => act('open_url', { url: SITE + 'help.html' }), trail: icon('open') }),
        row({ key: 'code', title: 'Source code', onclick: () => act('open_url', { url: 'https://github.com/KING-UPE/DevDeck' }), trail: icon('open') })
      )
    )
  );
}
