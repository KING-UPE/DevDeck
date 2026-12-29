import assert from 'node:assert/strict';
import { readFile, readdir } from 'node:fs/promises';
import { test } from 'node:test';
import { applyCodes, fresh, links, pieces, plain } from '../src/js/ansi.js';

const at = (p) => new URL(`../${p}`, import.meta.url);
const E = '\u001b[';

test('the phone and the desktop share the same two files', async () => {
  for (const f of ['dom.js', 'ansi.js']) {
    assert.equal(await readFile(at(`mobile/src/${f}`), 'utf8'), await readFile(at(`src/js/${f}`), 'utf8'), `copy src/js/${f} to mobile/src/${f}`);
  }
});

test('nothing writes markup from text', async () => {
  const files = [...(await readdir(at('src/js'))).map((f) => `src/js/${f}`), ...(await readdir(at('mobile/src'))).filter((f) => f.endsWith('.js')).map((f) => `mobile/src/${f}`)];
  for (const f of files) assert.doesNotMatch(await readFile(at(f), 'utf8'), /\.(inner|outer)HTML\s*=|insertAdjacentHTML|document\.write/, f);
});

test('colours start, change and end where the program says', () => {
  const p = pieces(`a${E}31mred${E}1mbold${E}0mplain${E}92mbright`);
  assert.deepEqual(p.map((x) => x.text), ['a', 'red', 'bold', 'plain', 'bright']);
  assert.deepEqual(p.map((x) => x.style.fg), [undefined, 1, 1, undefined, 10]);
  assert.equal(p[2].style.bold, true);
  assert.deepEqual(applyCodes({}, '38;2;10;20;30').fg, [10, 20, 30]);
  assert.deepEqual(applyCodes({}, '38;5;196').fg, [255, 0, 0]);
  assert.equal(applyCodes({}, '48;5;196').fg, undefined, 'a background is not a text colour');
  assert.equal(applyCodes({ fg: 1, bold: true }, '').fg, undefined, 'an empty code resets');
});

test('sequences that move a cursor leave nothing behind', () => {
  assert.equal(plain(`${E}2K${E}1Gdone ${E}?25h\u001b]0;title\u0007ok`), 'done ok');
});

test('an address is one link, whatever its colours', () => {
  const text = plain(`Local: ${E}36mhttp://localhost:${E}1m5173${E}22m/${E}39m.`);
  assert.deepEqual(links(text).map((l) => l.url), ['http://localhost:5173/']);
  assert.deepEqual(links('see (https://vite.dev/guide), then').map((l) => l.url), ['https://vite.dev/guide']);
  assert.deepEqual(links('javascript:alert(1) file:///etc/passwd'), []);
});

test('search puts the obvious match first', async () => {
  // palette.js needs a window; the scoring does not.
  globalThis.window = { __TAURI__: { core: { invoke: async () => null }, event: { listen: async () => {} } } };
  const { score } = await import('../src/js/palette.js');
  assert.ok(score('shop', 'shop-api') > score('shop', 'bakery-shop'));
  assert.ok(score('shop', 'bakery-shop') > score('shop', 'workshops'));
  assert.ok(score('bksh', 'bakery-shop') > 0, 'letters in order are enough');
  assert.equal(score('xyz', 'bakery-shop'), 0);
});

test('output starts at line 0 and shows no line twice', () => {
  const lines = [0, 1, 1, 2].map((seq) => ({ seq }));
  assert.deepEqual(fresh(lines, -1).map((l) => l.seq), [0, 1, 2]);
  assert.deepEqual(fresh(lines, 1).map((l) => l.seq), [2]);
});

test('the phone app finds a computer again at the address that worked', async () => {
  const saved = new Map([['computers', JSON.stringify([{ name: 'PC', lan: 'http://10.0.0.5:7420', token: 't' }])]]);
  globalThis.window = { __TAURI__: {} };
  globalThis.localStorage = { getItem: (k) => saved.get(k) ?? null, setItem: (k, v) => saved.set(k, v), removeItem: (k) => saved.delete(k) };
  let awake = ['http://10.0.0.5:7420'];
  const real = globalThis.fetch;
  globalThis.fetch = async (url) => {
    if (!awake.some((a) => url.startsWith(a))) throw new TypeError('refused');
    return new Response(url.endsWith('/health') ? 'ok' : JSON.stringify({ computer: 'PC', address: 'http://172.17.0.1:7420' }));
  };
  try {
    const net = await import('../mobile/src/net.js');
    await net.computer('/api/state');
    const kept = JSON.parse(saved.get('computers'))[0];
    assert.equal(kept.lan, 'http://10.0.0.5:7420', 'what the computer says of itself does not replace it');
    assert.equal(kept.home, 'http://172.17.0.1:7420');
    assert.equal(await net.reach(net.current), 'http://10.0.0.5:7420');
    awake = ['http://172.17.0.1:7420'];
    assert.equal(await net.reach(net.current), 'http://172.17.0.1:7420', 'and a new address from the router is found');
    awake = [];
    assert.equal(await net.reach(net.current), null);
  } finally {
    globalThis.fetch = real;
    delete globalThis.window;
    delete globalThis.localStorage;
  }
});
