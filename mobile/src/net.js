// How the phone finds a computer and talks to it.
//
// The same files run in two places: inside the Android app, where computers
// are remembered and reached by address, and as the page a computer serves,
// where there is only the one it came from.

/** True in the Android app. */
export const packaged = !!window.__TAURI__;

// The account service. Both values are meant to be public: the key gives no
// rights of its own, and the rows are guarded by who is signed in.
const CLOUD = {
  url: 'https://bedkemoieumrwlhkfnoh.supabase.co',
  key: 'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJpc3MiOiJzdXBhYmFzZSIsInJlZiI6ImJlZGtlbW9pZXVtcndsaGtmbm9oIiwicm9sZSI6ImFub24iLCJpYXQiOjE3OTA2Njk0NDgsImV4cCI6MjEwNjI0NTQ0OH0.B0L4hhCgBSAJ1JCpoINGWQD-vCcCHQpsfZ7QEMwxQwo',
};

const store = {
  get(k, or) {
    try {
      return JSON.parse(localStorage.getItem(k)) ?? or;
    } catch {
      return or;
    }
  },
  set: (k, v) => (v === null ? localStorage.removeItem(k) : localStorage.setItem(k, JSON.stringify(v))),
};

/** Something the person has to act on, told apart from a dead network. */
export class Refused extends Error {}

async function call(url, { body, token, signal, wait = 12000 } = {}) {
  const stop = AbortSignal.timeout(wait);
  const headers = {};
  if (token) headers.Authorization = `Bearer ${token}`;
  if (body !== undefined) headers['Content-Type'] = 'application/json';
  const res = await fetch(url, {
    method: body === undefined ? 'GET' : 'POST',
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: signal ? AbortSignal.any([signal, stop]) : stop,
    cache: 'no-store',
  });
  const text = await res.text();
  let data = null;
  try {
    data = text ? JSON.parse(text) : null;
  } catch {
    data = text;
  }
  // An address that has moved on answers too, with a page of its own.
  if (res.status === 401) throw Object.assign(new Refused(data?.error || 'Connect again'), { signIn: true });
  if (res.status >= 502 && res.status <= 530 && !data?.error) throw new Error('unreachable');
  if (!res.ok) throw new Refused(data?.error || `The computer said no (${res.status})`);
  return data;
}

// --------------------------------------------------------------- computers

/** Known computers: {name, lan, home, remote, token}. `lan` is the address that
    worked from here, `home` the one the computer gives for itself. */
export let computers = packaged ? store.get('computers', []) : [{ name: '', lan: location.origin }];
export let current = packaged ? computers.find((c) => c.name === store.get('current', '')) || computers[0] || null : computers[0];

function keep() {
  if (!packaged) return;
  store.set('computers', computers);
  store.set('current', current?.name ?? null);
}

export function choose(c) {
  current = c;
  base = null;
  keep();
}

export function forget(c) {
  computers = computers.filter((x) => x !== c);
  if (current === c) choose(computers[0] || null);
  keep();
}

let base = null;

/** Is there a DevDeck at this address? */
const answers = (url, wait) => call(`${url}/api/health`, { wait }).then((t) => t === 'ok', () => false);

/** The way to reach a computer now: over the Wi-Fi when it is near. */
export async function reach(c) {
  if (!packaged) return location.origin;
  // With a VPN or a virtual network, a computer can be wrong about its own
  // address. So the one that worked comes first, and its own is for when the
  // router has given it a new one.
  const near = [...new Set([c.lan, c.home])].filter(Boolean).map((url) => answers(url, 2500).then((ok) => ok && url));
  const far = c.remote ? answers(c.remote, 9000) : Promise.resolve(false);
  for (const found of near) if (await found) return (c.lan = await found);
  if (await far) return c.remote;
  return null;
}

/** Ask the chosen computer for something. */
export async function computer(path, options = {}) {
  const c = current;
  if (!c) throw new Refused('No computer is connected');
  if (!base) base = await reach(c);
  if (!base) throw new Error('unreachable');
  try {
    const data = await call(base + path, { ...options, token: c.token });
    if (path.startsWith('/api/state') && data?.computer) {
      // Learned once it is reached: what it is called, and where it is at home.
      if (data.address) c.home = data.address;
      c.name = data.computer;
      keep();
    }
    return data;
  } catch (e) {
    if (!(e instanceof Refused) && !options.signal?.aborted) base = null;
    if (e.signIn && packaged && account) {
      // Its sessions were cleared. The account can open the door again.
      await enter(c);
      return call(base + path, { ...options, token: c.token });
    }
    throw e;
  }
}

/** Connect with the address and the code shown on the computer. */
export async function pair(address, code) {
  if (!packaged) return void (await call('/api/pair', { body: { code } }));
  let url = address.trim().replace(/\/+$/, '');
  if (!/^https?:\/\//.test(url)) url = 'http://' + url;
  if (url.startsWith('http://') && !/:\d+$/.test(url)) url += ':7420';
  if (!(await answers(url, 4000))) throw new Refused('No DevDeck answered there. Check the address, and that the phone is on the same Wi-Fi.');
  const { token } = await call(`${url}/api/pair`, { body: { code } });
  const { computer: name } = await call(`${url}/api/session`, { token });
  const known = computers.find((c) => c.name === name);
  const c = Object.assign(known || {}, { name, token, [url.startsWith('https') ? 'remote' : 'lan']: url });
  if (!known) computers.push(c);
  choose(c);
}

export async function disconnect() {
  await computer('/api/signout', { body: {} }).catch(() => {});
  if (packaged) forget(current);
}

// ----------------------------------------------------------------- account

export let account = store.get('account', null);

async function cloud(path, body, token) {
  let res;
  try {
    res = await fetch(CLOUD.url + path, {
      method: body ? 'POST' : 'GET',
      headers: { apikey: CLOUD.key, 'Content-Type': 'application/json', ...(token && { Authorization: `Bearer ${token}` }) },
      body: body && JSON.stringify(body),
      signal: AbortSignal.timeout(12000),
    });
  } catch {
    throw new Error('The account service cannot be reached. Check your connection.');
  }
  const data = await res.json().catch(() => null);
  if (res.ok) return data;
  const code = data?.error_code || data?.code;
  const said = data?.msg || data?.message || data?.error_description || '';
  const text =
    code === 'invalid_credentials' || code === 'invalid_grant'
      ? 'Incorrect email or password.'
      : code === 'email_not_confirmed'
        ? 'Open the email we sent and confirm your address first.'
        : /already registered/i.test(said)
          ? 'That email already has an account. Sign in instead.'
          : code === 'over_email_send_rate_limit'
            ? 'Too many emails were asked for. Wait an hour and try again.'
            : res.status === 429
              ? 'Too many tries. Wait a few minutes.'
              : said || `The account service said no (${res.status})`;
  throw Object.assign(new Refused(text), { status: res.status });
}

function keepAccount(data, email) {
  account = { access: data.access_token, refresh: data.refresh_token, until: Date.now() + (data.expires_in || 3600) * 1000, email: data.user?.email || email };
  store.set('account', account);
}

export async function signIn(email, password) {
  keepAccount(await cloud('/auth/v1/token?grant_type=password', { email, password }), email);
}

export async function signUp(email, password) {
  const back = encodeURIComponent('https://king-upe.github.io/DevDeck/confirmed.html');
  const data = await cloud(`/auth/v1/signup?redirect_to=${back}`, { email, password });
  // A taken address comes back as a person without identities, so that nobody
  // can use this to find out who has an account. The owner should still know.
  if (data?.identities?.length === 0) throw new Refused('That email already has an account. Sign in instead.');
  if (data?.access_token) keepAccount(data, email);
  return !!data?.access_token;
}

export const resetPassword = (email) => cloud(`/auth/v1/recover?redirect_to=${encodeURIComponent('https://king-upe.github.io/DevDeck/confirmed.html')}`, { email });

export function signOut() {
  account = null;
  store.set('account', null);
}

let renewing = null;
async function access() {
  if (account.until - Date.now() > 60000) return account.access;
  // The refresh token works once, so two renewals at a time would lose it.
  renewing ||= cloud('/auth/v1/token?grant_type=refresh_token', { refresh_token: account.refresh })
    .then((data) => keepAccount(data, account.email))
    .catch((e) => {
      if ([400, 401, 403].includes(e.status)) signOut();
      throw e;
    })
    .finally(() => (renewing = null));
  await renewing;
  return account.access;
}

/** Trade the account for a session on a computer. */
async function enter(c) {
  base = await reach(c);
  if (!base) throw new Error('unreachable');
  const { token } = await call(`${base}/api/cloud-login`, { body: { access_token: await access() } });
  c.token = token;
  keep();
}

/** Learn which computers the account has, and where they are now. */
export async function findComputers() {
  if (!packaged || !account) return;
  const rows = await cloud('/rest/v1/devices?select=name,tunnel_url&order=updated_at.desc', null, await access());
  for (const r of rows || []) {
    const known = computers.find((c) => c.name === r.name);
    if (known) known.remote = r.tunnel_url;
    else computers.push({ name: r.name, remote: r.tunnel_url });
  }
  if (!current) choose(computers[0] || null);
  keep();
}

/** Open a page outside this app, in the browser people already use. */
export async function openPage(get) {
  if (packaged) return window.__TAURI__.opener.openUrl(await get());
  // Opened before the answer is there: a browser blocks a window that comes
  // later than the tap that asked for it.
  const tab = window.open('', '_blank');
  try {
    const url = await get();
    if (tab) tab.location = url;
    else location.href = url;
  } catch (e) {
    tab?.close();
    throw e;
  }
}
