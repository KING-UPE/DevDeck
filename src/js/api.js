// The line between the screen and the app behind it.

const tauri = window.__TAURI__;
const invoke = tauri.core.invoke;

/** The last answer from the app. Everything on screen is drawn from it. */
export let state = null;

const watchers = new Set();
export const onState = (f) => watchers.add(f);

let busy = false;
let again = false;

/** Ask for the state. Calls made while one is under way become one more. */
export async function refresh() {
  if (busy) {
    again = true;
    return;
  }
  busy = true;
  try {
    do {
      again = false;
      state = await invoke('app_state');
      for (const f of watchers) f(state);
    } while (again);
  } finally {
    busy = false;
  }
}

let timer = 0;
tauri.event.listen('changed', () => {
  clearTimeout(timer);
  timer = setTimeout(refresh, 30);
});

export const on = (name, f) => tauri.event.listen(name, (e) => f(e.payload));

let report = () => {};
export const onError = (f) => (report = f);

/** Do something, and say so when it fails. True when it worked. */
export async function act(command, args) {
  try {
    const value = await invoke(command, args);
    return value === undefined || value === null ? true : value;
  } catch (e) {
    report(typeof e === 'string' ? e : e?.message || 'Something went wrong');
    return false;
  }
}

/** As `act`, for callers that show the failure themselves. */
export const ask = (command, args) => invoke(command, args);

export const project = (path) => state.projects.find((p) => p.path === path);
export const visible = () => state.projects.filter((p) => !p.hidden);
/** Projects that stand on their own, not as a part of another. */
export const tops = () => visible().filter((p) => !p.parent);
export const parts = (path) => visible().filter((p) => p.parent === path);
export const family = (p) => [p, ...parts(p.path)];

export const isRunning = (p) => family(p).some((x) => x.running);
export const problemOf = (p) => family(p).map((x) => x.problem).find(Boolean) || null;
export const busyOf = (p) => family(p).map((x) => x.busy).find(Boolean) || null;
/** The part of a project that has a page to open: its website before its API. */
export const pageOf = (p) => {
  const up = family(p).filter((x) => x.running && x.port);
  return up.find((x) => x.web) || up[0] || null;
};
/** What Start starts: the project, or its parts when it has no way of its own. */
export const startable = (p) => (p.main.length ? [p] : parts(p.path).filter((x) => x.main.length));

export const start = (p) => Promise.all(startable(p).map((x) => act('start_project', { path: x.path })));
export const stop = (p) => Promise.all(family(p).filter((x) => x.running || x.busy).map((x) => act('stop_project', { path: x.path })));
export const openPage = (port) => act('open_url', { url: `http://localhost:${port}` });

export function editor() {
  const list = state.openers.filter((o) => o.kind === 'editor');
  return list.find((o) => o.id === state.settings.editor) || list[0] || null;
}

export function since(seconds) {
  const s = Math.max(0, Date.now() / 1000 - seconds);
  if (s < 60) return 'just now';
  if (s < 3600) return `${Math.floor(s / 60)} min`;
  if (s < 86400) return `${Math.floor(s / 3600)} h`;
  return `${Math.floor(s / 86400)} d`;
}

export function ago(seconds) {
  const t = since(seconds);
  return t === 'just now' ? t : t + ' ago';
}

export const plural = (n, one, many = one + 's') => `${n} ${n === 1 ? one : many}`;
