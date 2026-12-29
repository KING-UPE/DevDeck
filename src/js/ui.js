// The pieces every screen uses: buttons, rows, menus, dialogs, messages.

import { build, h, icon, render } from './dom.js';

export function button(label, props = {}) {
  const { kind = 'plain', icon: name, busy, small, ...rest } = props;
  return h(
    'button',
    { type: 'button', ...rest, class: `btn btn-${kind}${small ? ' btn-small' : ''}`, disabled: rest.disabled || busy },
    busy ? spinner() : name && icon(name),
    label && h('span', null, label)
  );
}

export const iconButton = (name, label, props = {}) =>
  h('button', { type: 'button', class: 'icon-btn', title: label, 'aria-label': label, ...props }, icon(name));

export const spinner = () => h('span', { class: 'spinner', key: 'spinner', 'aria-hidden': 'true' });
export const dot = (kind) => h('span', { class: `dot dot-${kind}`, 'aria-hidden': 'true' });

export const section = (title, extra, ...kids) =>
  h('section', { class: 'section', key: 's-' + title }, h('header', { class: 'section-head' }, h('h2', null, title), extra), kids);

export const group = (...kids) => h('div', { class: 'group' }, kids);

/** One line of a list: what it is on the left, what to do on the right. */
export function row({ key, lead, title, note, trail, onclick, label }) {
  return h(
    'div',
    { class: `row${onclick ? ' row-press' : ''}`, key },
    onclick && h('button', { class: 'row-hit', type: 'button', onclick, 'aria-label': label || title }),
    lead && h('div', { class: 'row-lead' }, lead),
    h('div', { class: 'row-text' }, h('div', { class: 'row-title' }, title), note && h('div', { class: 'row-note' }, note)),
    trail && h('div', { class: 'row-trail' }, trail)
  );
}

export const toggle = (on, label, onchange) =>
  h('button', { type: 'button', class: 'switch', role: 'switch', 'aria-checked': String(!!on), 'aria-label': label, onclick: () => onchange(!on) }, h('span', { class: 'switch-knob' }));

export const segments = (value, options, onpick, label) =>
  h(
    'div',
    { class: 'segments', role: 'radiogroup', 'aria-label': label },
    options.map(([id, text]) =>
      h('button', { type: 'button', class: 'segment', role: 'radio', 'aria-checked': String(id === value), onclick: () => onpick(id), key: id }, text)
    )
  );

export const empty = (title, text, ...actions) =>
  h('div', { class: 'empty' }, h('h2', null, title), text && h('p', null, text), actions.length ? h('div', { class: 'empty-actions' }, actions) : null);

// --------------------------------------------------------------- messages

let toastTimer = 0;

/** A short message at the bottom. `action` is [label, function]. */
export function toast(text, { bad = false, action } = {}) {
  const host = document.getElementById('toast');
  clearTimeout(toastTimer);
  const hide = () => host.classList.remove('is-on');
  render(
    host,
    h(
      'div',
      { class: `toast${bad ? ' toast-bad' : ''}` },
      icon(bad ? 'alert' : 'check'),
      h('span', null, text),
      action && button(action[0], { kind: 'quiet', small: true, onclick: () => (hide(), action[1]()) }),
      bad && iconButton('close', 'Dismiss', { onclick: hide })
    )
  );
  host.classList.add('is-on');
  toastTimer = setTimeout(hide, bad ? 9000 : action ? 6000 : 2400);
}

/** Take the message away: the page now says the same. */
export function hush() {
  clearTimeout(toastTimer);
  document.getElementById('toast').classList.remove('is-on');
}

export async function copy(text, said = 'Copied') {
  try {
    await navigator.clipboard.writeText(text);
    toast(said);
  } catch {
    toast('Could not reach the clipboard', { bad: true });
  }
}

// ------------------------------------------------------------------ menus

let closeMenu = null;

/** Open a menu under a button. Items: {label, icon, onpick, danger, checked}, or '-'. */
export function menu(anchor, items) {
  if (closeMenu) {
    const was = closeMenu.anchor;
    closeMenu();
    if (was === anchor) return;
  }
  const el = build(
    h(
      'div',
      { class: 'menu', role: 'menu' },
      items.filter(Boolean).map((it, i) =>
        it === '-'
          ? h('hr', { key: i })
          : it.head
            ? h('div', { class: 'menu-head', key: i }, it.head)
            : h(
                'button',
                {
                  type: 'button',
                  class: `menu-item${it.danger ? ' is-danger' : ''}`,
                  role: it.checked === undefined ? 'menuitem' : 'menuitemcheckbox',
                  'aria-checked': it.checked === undefined ? null : String(it.checked),
                  key: i,
                  onclick: () => {
                    if (!it.stay) closeMenu?.();
                    it.onpick();
                  },
                },
                it.checked !== undefined ? h('span', { class: 'menu-check' }, it.checked && icon('check')) : it.icon && icon(it.icon),
                h('span', null, it.label)
              )
      )
    )
  );
  document.body.append(el);
  const a = anchor.getBoundingClientRect();
  const m = el.getBoundingClientRect();
  const below = a.bottom + 6 + m.height < innerHeight - 8;
  const left = Math.min(Math.max(8, a.right - m.width), innerWidth - m.width - 8);
  el.style.left = `${left}px`;
  el.style.top = `${below ? a.bottom + 6 : Math.max(8, a.top - 6 - m.height)}px`;
  el.style.transformOrigin = `${a.left + a.width / 2 - left}px ${below ? '0' : '100%'}`;
  el.classList.add('is-on');

  const list = [...el.querySelectorAll('button')];
  const move = (d) => {
    const i = list.indexOf(document.activeElement);
    list[(i + d + list.length) % list.length]?.focus();
  };
  const key = (e) => {
    if (e.key === 'Escape' || e.key === 'Tab') {
      e.preventDefault();
      e.stopPropagation();
      closeMenu();
      anchor.focus();
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      move(e.key === 'ArrowDown' ? 1 : list.includes(document.activeElement) ? -1 : 0);
    }
  };
  const away = (e) => !el.contains(e.target) && !anchor.contains(e.target) && closeMenu();
  document.addEventListener('keydown', key, true);
  document.addEventListener('pointerdown', away, true);
  addEventListener('blur', close);
  anchor.setAttribute('aria-expanded', 'true');
  function close() {
    document.removeEventListener('keydown', key, true);
    document.removeEventListener('pointerdown', away, true);
    removeEventListener('blur', close);
    anchor.removeAttribute('aria-expanded');
    el.remove();
    closeMenu = null;
  }
  closeMenu = close;
  closeMenu.anchor = anchor;
  list[0]?.focus({ focusVisible: false });
}

// ---------------------------------------------------------------- dialogs

/** Ask one question in a sheet. Resolves to the typed text, true, or null. */
export function dialog({ title, text, input, confirm = 'OK', danger = false }) {
  return new Promise((resolve) => {
    let field = null;
    const done = (v) => {
      el.close();
      el.remove();
      resolve(v);
    };
    const el = build(
      h(
        'dialog',
        { class: 'sheet', oncancel: (e) => (e.preventDefault(), done(null)), onclick: (e) => e.target === el && done(null) },
        h(
          'form',
          { onsubmit: (e) => (e.preventDefault(), done(field ? field.value.trim() : true)) },
          h('h2', null, title),
          text && h('p', null, text),
          input && h('input', { class: 'field', 'aria-label': title, placeholder: input.placeholder || '', ref: (n) => ((field = n), (n.value = input.value || '')), spellcheck: 'false' }),
          h(
            'div',
            { class: 'sheet-actions' },
            button('Cancel', { onclick: () => done(null) }),
            h('button', { type: 'submit', class: `btn btn-${danger ? 'danger' : 'main'}` }, h('span', null, confirm))
          )
        )
      )
    );
    document.body.append(el);
    el.showModal();
    field?.select();
  });
}
