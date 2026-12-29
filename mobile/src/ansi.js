// Turns what a program prints into elements: its colours and its links.
//
// `mobile/src/ansi.js` is a copy of this file. `npm test` checks that it is.

const URL_RE = /https?:\/\/[^\s"'<>`\u001b]+/g;
// Colours, then every other sequence, which moves a cursor this has none of.
const SGR_RE = /\u001b\[([\d;:]*)m|\u001b\[[\d;?]*[A-Za-ln-z]|\u001b\][^\u0007\u001b]*(?:\u0007|\u001b\\)|\u001b[()][A-Z0-9]|\u001b[=>78]/g;

function cube(n) {
  if (n < 16) return null;
  if (n >= 232) {
    const g = 8 + (n - 232) * 10;
    return [g, g, g];
  }
  const step = (v) => (v ? 55 + v * 40 : 0);
  n -= 16;
  return [step(Math.floor(n / 36)), step(Math.floor(n / 6) % 6), step(n % 6)];
}

/** What a list of codes changes. Exported for its test. */
export function applyCodes(style, codes) {
  const list = codes === '' ? [0] : codes.split(/[;:]/).map(Number);
  let s = { ...style };
  for (let i = 0; i < list.length; i++) {
    const c = list[i];
    if (c === 0) s = {};
    else if (c === 1) s.bold = true;
    else if (c === 2) s.dim = true;
    else if (c === 3) s.italic = true;
    else if (c === 4) s.underline = true;
    else if (c === 22) s.bold = s.dim = false;
    else if (c === 23) s.italic = false;
    else if (c === 24) s.underline = false;
    else if (c >= 30 && c <= 37) s.fg = c - 30;
    else if (c >= 90 && c <= 97) s.fg = c - 90 + 8;
    else if (c === 39) s.fg = undefined;
    else if (c === 38 || c === 48) {
      let v;
      if (list[i + 1] === 5) {
        v = list[i + 2] < 16 ? list[i + 2] : cube(list[i + 2]);
        i += 2;
      } else if (list[i + 1] === 2) {
        v = list.slice(i + 2, i + 5);
        i += 4;
      }
      // Backgrounds are left out: a program picks them for its own idea of
      // what is behind them, and here that is wrong half of the time.
      if (c === 38) s.fg = v;
    }
  }
  return s;
}

/** Split a line into pieces of one style each. */
export function pieces(text, style = {}) {
  const out = [];
  let at = 0;
  const push = (t) => t && out.push({ text: t, style });
  for (const m of text.matchAll(SGR_RE)) {
    push(text.slice(at, m.index));
    at = m.index + m[0].length;
    if (m[1] !== undefined) style = applyCodes(style, m[1]);
  }
  push(text.slice(at));
  return out;
}

export function plain(text) {
  return text.replace(SGR_RE, '');
}

/** The links in a line, found in its plain text: a colour often changes in the
 *  middle of an address, and half an address is no use. */
export function links(text) {
  return [...text.matchAll(URL_RE)].map((m) => {
    const url = m[0].replace(/[).,;:!?\]]+$/, '');
    return { from: m.index, to: m.index + url.length, url };
  });
}

/** Append one line's text to `el`. `open` is called with a pressed link. */
export function paint(el, text, open) {
  const parts = pieces(text);
  const found = links(parts.map((p) => p.text).join(''));
  let at = 0;
  for (const { text: t, style } of parts) {
    const end = at + t.length;
    // Cut the piece where a link begins or ends inside it.
    const cuts = [at, ...found.flatMap((l) => [l.from, l.to]).filter((c) => c > at && c < end), end];
    for (let i = 1; i < cuts.length; i++) {
      const link = found.find((l) => l.from <= cuts[i - 1] && l.to >= cuts[i]);
      add(el, t.slice(cuts[i - 1] - at, cuts[i] - at), style, link && link.url, open);
    }
    at = end;
  }
}

function add(el, text, s, link, open) {
  const cls = [s.bold && 'b', s.dim && 'd', s.italic && 'i', s.underline && 'u', typeof s.fg === 'number' && 'c' + s.fg].filter(Boolean);
  if (!link && !cls.length && !s.fg) return el.append(text);
  const x = document.createElement(link ? 'a' : 'span');
  if (cls.length) x.className = cls.join(' ');
  if (Array.isArray(s.fg)) {
    x.classList.add('rgb');
    x.style.setProperty('--c', `rgb(${s.fg.map(Number).join(' ')})`);
  }
  if (link) {
    x.href = link;
    x.addEventListener('click', (e) => {
      e.preventDefault();
      open(link);
    });
  }
  x.textContent = text;
  el.append(x);
}

/** The lines after number `last`, each of them once. */
export function fresh(lines, last) {
  return lines.filter((l) => {
    if (l.seq <= last) return false;
    last = l.seq;
    return true;
  });
}
