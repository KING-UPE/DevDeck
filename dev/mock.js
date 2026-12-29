// Stands in for the app behind the window, so the screens can be worked on in
// a browser: `npm run ui`. It is never part of a build.
//
// Add ?empty, ?long or ?theme=dark to the address for the harder cases.

(() => {
  const q = new URLSearchParams(location.search);
  const listeners = {};
  const emit = (name, payload) => (listeners[name] || []).forEach((f) => f({ payload }));
  const changed = () => emit('changed');
  const now = () => Math.floor(Date.now() / 1000);
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));

  const QR = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 21 21" shape-rendering="crispEdges"><path fill="#fff" d="M0 0h21v21H0z"/><path fill="#111113" d="M0 0h7v7H0zM14 0h7v7h-7zM0 14h7v7H0z"/><path fill="#fff" d="M1 1h5v5H1zM15 1h5v5h-5zM1 15h5v5H1z"/><path fill="#111113" d="M2 2h3v3H2zM16 2h3v3h-3zM2 16h3v3H2zM9 1h2v3H9zM12 4h1v4h-1zM8 8h4v2H8zM14 9h3v2h-3zM18 8h2v5h-2zM1 9h3v2H1zM5 8h2v4H5zM9 12h3v3H9zM13 13h2v4h-2zM17 15h3v2h-3zM10 17h2v3h-2zM15 18h4v2h-4z"/></svg>';
  const W = 'D:\\Work';
  const S = 'D:\\Side';
  const project = (ws, place, name, kind, scripts, main, more = {}) => {
    const path = [ws, place, name].filter(Boolean).join('\\');
    return {
      path, name, place, kind, workspace: ws, workspace_name: ws.split('\\').pop(), parent: null, pinned: false, hidden: false,
      visibility: 'private', custom_name: null, main, main_chosen: false, running: false, busy: null, port: null, problem: null,
      git: { root: path, branch: 'main', changed: 0, ahead: 0, behind: 0, tracked: true }, last_started: 0,
      scripts: Object.entries(scripts).map(([n, command]) => ({ name: n, key: `${path}:${n}`, command, main: main.includes(n), running: false, port: null, started_at: null, ended: null })),
      ...more,
    };
  };
  const vite = { dev: 'npm run dev', build: 'npm run build', lint: 'npm run lint', test: 'npm run test' };
  let projects = q.has('empty') ? [] : [
    project(W, '', 'bakery-shop', 'Next.js', vite, ['dev'], { last_started: now() - 1300, git: { root: 'a', branch: 'checkout', changed: 4, ahead: 2, behind: 0, tracked: true } }),
    project(W, '', 'clinic-booking', 'Laravel', { serve: 'php artisan serve', dev: 'npm run dev', migrate: 'php artisan migrate', 'composer test': 'composer run-script test' }, ['serve', 'dev'], { pinned: true, last_started: now() - 9000 }),
    project(W, 'internal', 'stock-api', 'FastAPI', { dev: 'uvicorn main:app --reload', test: 'pytest' }, ['dev'], { last_started: now() - 90000 }),
    project(S, '', 'chess-club', 'Monorepo', { build: 'npm run build' }, [], { last_started: now() - 400000 }),
    project(S, '', 'field-notes', 'Astro', vite, ['dev'], { git: { root: 'n', branch: 'main', changed: 12, ahead: 0, behind: 0, tracked: false } }),
    project(S, '', 'pocket-synth', 'Flutter', { run: 'flutter run' }, ['run'], { git: null }),
  ];
  if (projects.length) {
    const top = projects[3];
    projects.push(project(S, 'chess-club', 'web', 'Vite', vite, ['dev'], { parent: top.path, git: null }), project(S, 'chess-club', 'api', 'Node.js', { dev: 'npm run dev', seed: 'npm run seed' }, ['dev'], { parent: top.path, git: null }));
  }
  if (q.has('long')) {
    projects[0].name = 'a-really-long-project-name-that-somebody-generated-and-never-shortened-because-why-would-you';
    projects[0].git.branch = 'feature/JIRA-20931-rework-the-entire-checkout-flow-with-the-new-provider';
    projects[1].name = 'プロジェクト管理 🚀';
    for (let i = 0; i < 40; i++) projects.push(project(W, 'archive/2024', `old-site-${i}`, 'PHP', { serve: 'php -S localhost:8000' }, ['serve']));
    for (let i = 0; i < 24; i++) projects[0].scripts.push({ name: `generate:types:package-${i}`, key: `${projects[0].path}:g${i}`, command: `npm run generate:types:package-${i} -- --with --many --flags`, main: false, running: false, port: null, started_at: null, ended: null });
  }

  const logs = {};
  let seq = -1;
  let watching = null;
  const print = (key, text, stream = 'stdout', more = false) => {
    const line = { seq: ++seq, stream, text, more };
    (logs[key] ||= []).push(line);
    if (watching === key) emit('output', { key, lines: [line] });
  };
  const find = (key) => projects.flatMap((p) => p.scripts.map((s) => [p, s])).find(([, s]) => s.key === key);
  const E = '\u001b[';

  async function run(p, s) {
    s.running = p.running = true;
    s.started_at = now();
    s.ended = null;
    p.problem = null;
    p.last_started = now();
    logs[s.key] = [];
    print(s.key, `$ ${s.command}`, 'note');
    changed();
    await wait(350);
    if (p.name === 'stock-api' && !p.fixed) {
      print(s.key, `${E}32mINFO${E}0m:     Will watch for changes in these directories: ['${p.path}']`);
      print(s.key, `${E}31mERROR${E}0m:    [Errno 10048] error while attempting to bind on address ('127.0.0.1', 8000)`, 'stderr');
      s.running = p.running = false;
      const d = { title: 'Port 8000 is already in use', detail: 'python is holding it. DevDeck can stop it and start this again.', fix: { kind: 'free_port', port: 8000 }, fix_label: 'Free it and start' };
      s.ended = { code: 1, stopped: false, problem: d, at: now() };
      p.problem = { key: s.key, script: s.name, ...d };
      emit('ended', { key: s.key, name: p.name, ended: s.ended });
      return changed();
    }
    if (/build|lint|test|seed|migrate/.test(s.name)) {
      for (let i = 1; i <= 12; i++) (print(s.key, `${E}2m[${i}/12]${E}0m compiling module ${i}`), await wait(90));
      print(s.key, `${E}32m✓${E}0m done in ${E}1m1.24s${E}0m`);
      s.running = false;
      p.running = p.scripts.some((x) => x.running);
      s.ended = { code: 0, stopped: false, problem: null, at: now() };
      emit('ended', { key: s.key, name: p.name, ended: s.ended });
      return changed();
    }
    const port = { 'bakery-shop': 3000, 'clinic-booking': s.name === 'serve' ? 8000 : 5173, web: 5174, api: 4000, 'stock-api': 8000 }[p.name] || 4321;
    print(s.key, '');
    print(s.key, `  ${E}32m${E}1mVITE${E}22m v7.1.2${E}39m  ${E}2mready in ${E}0m${E}1m312${E}22m ms`);
    print(s.key, '');
    print(s.key, `  ${E}32m➜${E}39m  ${E}1mLocal${E}22m:   ${E}36mhttp://localhost:${E}1m${port}${E}22m/${E}39m`);
    print(s.key, `  ${E}2m➜  Network: use --host to expose${E}0m`);
    s.port = port;
    p.port = p.port || port;
    changed();
  }
  const halt = (p, s) => {
    if (!s.running) return;
    s.running = false;
    s.port = s.started_at = null;
    s.ended = { code: null, stopped: true, problem: null, at: now() };
    print(s.key, 'Stopped', 'note');
    p.running = p.scripts.some((x) => x.running);
    p.port = p.scripts.map((x) => x.port).find(Boolean) || null;
  };

  const settings = { theme: q.get('theme') || 'system', editor: 'code', close_quits: false };
  let phone = { on: q.has('phone'), error: null, address: 'http://192.168.1.20:7420', code: '7KQ4-M2XD', connected: 2 };
  let remote = { state: 'off', url: null, error: null };
  let resume = q.has('resume') ? projects.slice(0, 2).map((p) => p.path) : [];
  const shares = {};

  const commands = {
    app_state: () => structuredClone({
      version: '2.0.0', os: 'windows', computer: 'Studio', migrated: true, scanning: false,
      workspaces: q.has('empty') ? [] : [{ path: W, name: 'Work', found: true }, { path: S, name: 'Side', found: true }],
      projects, resume, shares, settings, phone, remote, account: null,
      openers: [{ id: 'code', name: 'VS Code', kind: 'editor' }, { id: 'cursor', name: 'Cursor', kind: 'editor' }, { id: 'claude', name: 'Claude Code', kind: 'agent' }],
    }),
    async start_project({ path }) {
      const p = projects.find((x) => x.path === path);
      if (p.name === 'bakery-shop' && !p.installed) {
        p.busy = 'Installing packages';
        changed();
        await wait(1400);
        p.installed = true;
        p.busy = null;
      }
      p.scripts.filter((s) => p.main.includes(s.name)).forEach((s) => run(p, s));
    },
    stop_project({ path }) {
      const p = projects.find((x) => x.path === path);
      p.scripts.forEach((s) => halt(p, s));
      changed();
    },
    start_script: ({ key }) => void run(...find(key)),
    stop_script: ({ key }) => (halt(...find(key)), changed()),
    restart_script: ({ key }) => (halt(...find(key)), void run(...find(key))),
    run_command({ path, line }) {
      const p = projects.find((x) => x.path === path);
      const key = `${path}:$ ${line}`;
      let s = p.scripts.find((x) => x.key === key);
      if (!s) p.scripts.push((s = { name: `$ ${line}`, key, command: line, main: false, running: false, port: null, started_at: null, ended: null }));
      logs[key] = [];
      print(key, `$ ${line}`, 'note');
      print(key, `'${line.split(' ')[0]}' ran`);
      s.ended = { code: 0, stopped: false, problem: null, at: now() };
      changed();
      return key;
    },
    send_input: ({ key, text }) => print(key, `> ${text}`, 'note'),
    stop_everything: () => (projects.forEach((p) => p.scripts.forEach((s) => halt(p, s))), changed()),
    watch_log: ({ key }) => ((watching = key), logs[key] || []),
    clear_log: ({ key }) => void (logs[key] = []),
    async fix_problem({ key }) {
      const [p, s] = find(key);
      p.busy = 'Freeing port 8000';
      p.problem = null;
      p.fixed = true;
      changed();
      await wait(900);
      p.busy = null;
      run(p, s);
    },
    dismiss_problem: ({ key }) => ((find(key)[0].problem = null), (find(key)[1].ended = null), changed()),
    project_checks: ({ path }) => (path.endsWith('field-notes') ? [
      { id: 'packages', title: 'Packages are not installed yet', detail: 'Start will run npm install first.', action: 'install', action_label: 'Install now' },
      { id: 'env', title: 'There is no .env file', detail: '.env.example shows what the project expects.', action: 'create_env', action_label: 'Create it' },
    ] : []),
    resume({ start }) {
      const list = resume;
      resume = [];
      changed();
      if (start) list.forEach((path) => commands.start_project({ path }));
    },
    update_project({ path, change }) {
      const p = projects.find((x) => x.path === path);
      if ('name' in change) p.name = change.name || path.split('\\').pop();
      if ('pinned' in change) p.pinned = change.pinned;
      if ('hidden' in change) p.hidden = change.hidden;
      if ('main' in change) (p.main = change.main.length ? change.main : ['dev']), (p.main_chosen = !!change.main.length);
      changed();
    },
    list_ports: () => [
      ...projects.flatMap((p) => p.scripts.filter((s) => s.port).map((s) => ({ port: s.port, pid: 100 + s.port, program: 'node', command: s.command, project: p.path, key: s.key, group: 'project' }))),
      { port: 5180, pid: 21873, program: 'node', command: 'node D:\\Side\\field-notes\\node_modules\\vite\\bin\\vite.js', project: projects[4]?.path, key: null, group: 'project' },
      { port: 5432, pid: 4312, program: 'postgres', command: 'postgres -D data', args: '-D data', folder: 'C:\\Program Files\\PostgreSQL\\17', project: null, key: null, group: 'dev' },
      { port: 445, pid: 4, program: 'System', command: '', project: null, key: null, group: 'system' },
    ].sort((a, b) => a.port - b.port),
    free_port: () => wait(600),
    set_setting({ key, value }) {
      if (key === 'close_quits') settings.close_quits = value === '1';
      else settings[key] = value;
      changed();
    },
    set_phone_access: ({ on }) => ((phone.on = on), changed()),
    pairing_qr: () => QR,
    disconnect_phones: () => ((phone.connected = 0), changed()),
    remote_ready: () => true,
    async set_remote_access({ on }) {
      remote.state = on ? 'starting' : 'off';
      changed();
      await wait(900);
      if (on) remote.state = 'on';
      changed();
    },
    async share_project({ path }) {
      await wait(900);
      shares[path] = 'https://quiet-river-stone-lamp.trycloudflare.com';
      projects.find((p) => p.path === path).visibility = 'public';
      changed();
      return shares[path];
    },
    unshare_project: ({ path }) => (delete shares[path], changed()),
    sign_in: () => Promise.reject('Incorrect email or password.'),
    open_with: ({ id }) => (id === 'cursor' ? Promise.reject('Cursor did not start') : null),
  };

  window.__TAURI__ = {
    core: { invoke: async (name, args) => (commands[name] ? commands[name](args || {}) : null) },
    event: { listen: async (name, f) => void (listeners[name] ||= []).push(f) },
  };
})();
