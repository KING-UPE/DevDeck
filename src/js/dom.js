// A very small view layer: describe the screen, and only what differs is
// touched, so a list can refresh under the pointer without losing the scroll,
// the focus or a half-typed command.
//
// Text is only ever set as text. Project names, commands and program output
// come from outside, and none of them can become markup here.
//
// `mobile/src/dom.js` is a copy of this file. `npm test` checks that it is.

const SVG = 'http://www.w3.org/2000/svg';

export function h(tag, props, ...kids) {
  props = props || {};
  return { tag, props, key: props.key, kids: flat(kids) };
}

function flat(kids) {
  return kids
    .flat(9)
    .filter((k) => k !== null && k !== undefined && k !== false && k !== true && k !== '')
    .map((k) => (typeof k === 'object' ? k : { text: String(k) }));
}

/** Make `parent` contain exactly `kids`. */
export function render(parent, ...kids) {
  const next = flat(kids);
  patchKids(parent, parent._kids || [], next, false);
  parent._kids = next;
}

/** Build one node outside any tree, for menus and toasts. */
export function build(v) {
  return create(v, false);
}

function first(v) {
  return String(v.props.class || '').split(' ')[0];
}

function same(a, b) {
  if (a.text !== undefined || b.text !== undefined) return a.text !== undefined && b.text !== undefined;
  return a.tag === b.tag && a.key === b.key && first(a) === first(b);
}

function create(v, svg) {
  if (v.text !== undefined) return (v.el = document.createTextNode(v.text));
  svg = svg || v.tag === 'svg';
  const el = (v.el = svg ? document.createElementNS(SVG, v.tag) : document.createElement(v.tag));
  setProps(el, {}, v.props);
  // `own` marks an element that fills itself, such as the log.
  if (!v.props.own) for (const k of v.kids) el.append(create(k, svg));
  if (v.props.ref) v.props.ref(el);
  return el;
}

function patch(a, b, svg) {
  const el = (b.el = a.el);
  if (b.text !== undefined) {
    if (a.text !== b.text) el.data = b.text;
    return;
  }
  svg = svg || b.tag === 'svg';
  setProps(el, a.props, b.props);
  if (!b.props.own) patchKids(el, a.kids, b.kids, svg);
}

function patchKids(parent, olds, news, svg) {
  const left = new Set(olds);
  const pairs = news.map((n) => {
    for (const o of left) {
      if (same(o, n)) {
        left.delete(o);
        return o;
      }
    }
    return null;
  });
  for (const o of left) o.el.remove();
  let at = parent.firstChild;
  news.forEach((n, i) => {
    if (pairs[i]) patch(pairs[i], n, svg);
    else create(n, svg);
    if (n.el === at) at = at.nextSibling;
    else parent.insertBefore(n.el, at);
  });
}

function setProps(el, a, b) {
  for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
    const v = b[k];
    if (k === 'key' || k === 'ref' || k === 'own') continue;
    if (k.startsWith('on')) {
      const name = k.slice(2).toLowerCase();
      el._on = el._on || {};
      if (!(name in el._on)) el.addEventListener(name, (e) => el._on[name] && el._on[name](e));
      el._on[name] = v || null;
    } else if (k === 'value' || k === 'checked') {
      if (el[k] !== v && v !== undefined) el[k] = v;
    } else if (k === 'style') {
      for (const s of Object.keys(a.style || {})) if (!(v && s in v)) el.style.removeProperty(s);
      for (const [s, x] of Object.entries(v || {})) el.style.setProperty(s, x);
    } else if (a[k] !== v) {
      if (v === undefined || v === null || v === false) el.removeAttribute(k);
      else el.setAttribute(k, v === true ? '' : v);
    }
  }
}

// Drawn after Lucide (ISC licence, lucide.dev), so they share one line weight.
export const ICONS = {
  home: ['M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8', 'M3 10a2 2 0 0 1 .709-1.528l7-5.999a2 2 0 0 1 2.582 0l7 5.999A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z'],
  phone: ['M7 2h10a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2z', 'M12 18h.01'],
  ports: ['M12 22v-5', 'M9 8V2', 'M15 8V2', 'M18 8v5a4 4 0 0 1-4 4h-4a4 4 0 0 1-4-4V8Z'],
  settings: ['M21 4h-7', 'M10 4H3', 'M21 12h-9', 'M8 12H3', 'M21 20h-5', 'M12 20H3', 'M14 2v4', 'M8 10v4', 'M16 18v4'],
  search: ['M19 11a8 8 0 1 1-16 0 8 8 0 0 1 16 0z', 'm21 21-4.3-4.3'],
  open: ['M15 3h6v6', 'M10 14 21 3', 'M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6'],
  folder: ['M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z'],
  plus: ['M5 12h14', 'M12 5v14'],
  terminal: ['m4 17 6-6-6-6', 'M12 19h8'],
  code: ['m16 18 6-6-6-6', 'm8 6-6 6 6 6'],
  pin: ['M12 17v5', 'M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z'],
  branch: ['M6 3v12', 'M21 6a3 3 0 1 1-6 0 3 3 0 0 1 6 0z', 'M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0z', 'M18 9a9 9 0 0 1-9 9'],
  refresh: ['M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8', 'M21 3v5h-5'],
  check: ['M20 6 9 17l-5-5'],
  close: ['M18 6 6 18', 'm6 6 12 12'],
  right: ['m9 18 6-6-6-6'],
  left: ['m15 18-6-6 6-6'],
  down: ['m6 9 6 6 6-6'],
  up: ['m5 12 7-7 7 7', 'M12 19V5'],
  link: ['M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71', 'M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71'],
  copy: ['M10 8h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H10a2 2 0 0 1-2-2V10a2 2 0 0 1 2-2z', 'M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2'],
  alert: ['M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0z', 'M12 8v4', 'M12 16h.01'],
  hide: ['M9.88 9.88a3 3 0 1 0 4.24 4.24', 'M10.73 5.08A10.43 10.43 0 0 1 12 5c7 0 10 7 10 7a13.16 13.16 0 0 1-1.67 2.68', 'M6.61 6.61A13.526 13.526 0 0 0 2 12s3 7 10 7a9.74 9.74 0 0 0 5.39-1.61', 'm2 2 20 20'],
  rename: ['M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z'],
  trash: ['M3 6h18', 'M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6', 'M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2'],
  globe: ['M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0z', 'M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20', 'M2 12h20'],
  user: ['M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2', 'M16 7a4 4 0 1 1-8 0 4 4 0 0 1 8 0z'],
  computer: ['M4 3h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z', 'M8 21h8', 'M12 17v4'],
};
const SOLID = {
  play: 'M8 5.2v13.6a.8.8 0 0 0 1.22.68l10.9-6.8a.8.8 0 0 0 0-1.36L9.22 4.52A.8.8 0 0 0 8 5.2z',
  stop: 'M8.5 6h7A2.5 2.5 0 0 1 18 8.5v7a2.5 2.5 0 0 1-2.5 2.5h-7A2.5 2.5 0 0 1 6 15.5v-7A2.5 2.5 0 0 1 8.5 6z',
  more: 'M6.6 12a1.6 1.6 0 1 1-3.2 0 1.6 1.6 0 0 1 3.2 0zM13.6 12a1.6 1.6 0 1 1-3.2 0 1.6 1.6 0 0 1 3.2 0zM20.6 12a1.6 1.6 0 1 1-3.2 0 1.6 1.6 0 0 1 3.2 0z',
};

export function icon(name) {
  const solid = SOLID[name];
  const paths = solid ? [solid] : ICONS[name];
  return h(
    'svg',
    { class: solid ? 'icon icon-solid' : 'icon', viewBox: '0 0 24 24', 'aria-hidden': 'true', key: 'i-' + name },
    paths.map((d) => h('path', { d }))
  );
}
