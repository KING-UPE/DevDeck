//! What DevDeck does, with no window attached.
//!
//! The desktop, the tray menu and the phone all press the same buttons, so the
//! buttons live here and none of those three has its own version of them. It
//! also means the whole of it can be tested without opening an app.

use crate::catalog::{self, Live, ProjectView};
use crate::db::{Db, Project};
use crate::diagnose::{self, Diagnosis, Fix};
use crate::git::{self, GitInfo};
use crate::netports::{self, PortRow};
use crate::processes::{LogLine, Registry};
use crate::runner::{self, Ended, Event, Runner};
use crate::{health, keys, scan, system, tools};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const LAST_SESSION: &str = "last_session";

/// What the engine tells whoever is watching.
pub enum Notice {
    /// Something on the screen is out of date.
    Changed,
    Output { key: String, lines: Vec<LogLine> },
    Port { key: String, port: u16 },
    Ended { key: String, ended: Ended },
}

struct Inner {
    db: Arc<Mutex<Db>>,
    runner: Runner,
    /// Project path to what is being done for it.
    busy: Mutex<HashMap<String, String>>,
    git: Mutex<HashMap<String, Option<GitInfo>>>,
    git_busy: AtomicBool,
    scanning: AtomicBool,
    /// Projects that were running when DevDeck was last closed.
    resume: Mutex<Vec<String>>,
    tell: Arc<dyn Fn(Notice) + Send + Sync>,
}

#[derive(Clone)]
pub struct Engine(Arc<Inner>);

impl Engine {
    pub fn new(db: Arc<Mutex<Db>>, tell: Arc<dyn Fn(Notice) + Send + Sync>) -> Self {
        let sink_tell = tell.clone();
        let sink_db = db.clone();
        let runner = Runner::new(
            Registry::default(),
            Arc::new(move |event| match event {
                Event::Started => sink_tell(Notice::Changed),
                Event::Output { key, lines } => sink_tell(Notice::Output { key, lines }),
                Event::Port { key, port } => {
                    sink_tell(Notice::Port { key, port });
                    sink_tell(Notice::Changed);
                }
                Event::Exited { key, ended } => {
                    // Something that falls over as soon as it starts is not
                    // worth offering to start again next time.
                    if ended.problem.is_some() {
                        let db = sink_db.lock().unwrap();
                        let path = keys::path_of(&key);
                        let started = db.project(path).ok().flatten().map(|p| p.last_started).unwrap_or(0);
                        if runner::now() - started < 30 {
                            remember(&db, path, false);
                        }
                    }
                    sink_tell(Notice::Ended { key, ended });
                    sink_tell(Notice::Changed);
                }
            }),
        );
        let resume = {
            let db = db.lock().unwrap();
            let list = session(&db);
            let _ = db.set_setting(LAST_SESSION, "[]");
            list.into_iter().filter(|p| Path::new(p).is_dir()).collect()
        };
        Engine(Arc::new(Inner {
            db,
            runner,
            busy: Mutex::default(),
            git: Mutex::default(),
            git_busy: AtomicBool::new(false),
            scanning: AtomicBool::new(false),
            resume: Mutex::new(resume),
            tell,
        }))
    }

    pub fn runner(&self) -> &Runner {
        &self.0.runner
    }

    fn changed(&self) {
        (self.0.tell)(Notice::Changed);
    }

    // ------------------------------------------------------------- reading

    pub fn projects(&self) -> Vec<ProjectView> {
        let running = self.0.runner.running();
        let ended = self.0.runner.ended();
        let busy = self.0.busy.lock().unwrap().clone();
        let git = self.0.git.lock().unwrap().clone();
        let log = self.0.runner.log().clone();
        let db = self.0.db.lock().unwrap();
        catalog::build(&db, &Live {
            running: &running,
            ended: &ended,
            busy: &busy,
            git: &git,
            command: &|k| log.command(k),
        })
    }

    pub fn is_scanning(&self) -> bool {
        self.0.scanning.load(Ordering::Relaxed)
    }

    pub fn resume_list(&self) -> Vec<String> {
        self.0.resume.lock().unwrap().clone()
    }

    pub fn clear_resume(&self) {
        self.0.resume.lock().unwrap().clear();
        self.changed();
    }

    /// Only a project a scan has found may be used to run anything. The phone
    /// sends paths, and a path is not a permission.
    fn project(&self, path: &str) -> Result<Project, String> {
        let db = self.0.db.lock().unwrap();
        let known = db
            .project(path)?
            .filter(|p| !p.scripts.is_empty())
            .filter(|p| {
                let ws = db.workspaces().unwrap_or_default();
                catalog::closest(&p.path, ws.iter().map(String::as_str)).is_some()
            });
        known.ok_or_else(|| "DevDeck does not know that project. Rescan and try again.".into())
    }

    pub fn checks(&self, path: &str) -> Result<Vec<health::Check>, String> {
        let p = self.project(path)?;
        Ok(health::checks(Path::new(path), &p.scripts, &catalog::main_of(&p)))
    }

    // -------------------------------------------------------------- scanning

    /// Look through every workspace again.
    pub fn rescan(&self) {
        if self.0.scanning.swap(true, Ordering::AcqRel) {
            return;
        }
        self.changed();
        let mut roots = self.0.db.lock().unwrap().workspaces().unwrap_or_default();
        // An outer workspace first, so an inner one, which sees deeper, has
        // the last word about its own projects.
        roots.sort_by_key(String::len);
        for root in roots {
            // An unplugged drive is not an empty folder. Leave its list alone.
            if !Path::new(&root).is_dir() {
                continue;
            }
            let found = scan::scan(Path::new(&root));
            if let Err(e) = self.0.db.lock().unwrap().save_scanned(&root, &found) {
                eprintln!("[devdeck] could not save the scan of {root}: {e}");
            }
        }
        self.0.scanning.store(false, Ordering::Release);
        self.changed();
        self.refresh_git(None);
    }

    /// Read the state of the repositories, a few at a time.
    pub fn refresh_git(&self, only: Option<&str>) {
        let paths: Vec<String> = match only {
            Some(p) => vec![p.to_string()],
            None => {
                if self.0.git_busy.swap(true, Ordering::AcqRel) {
                    return;
                }
                self.projects().into_iter().filter(|p| !p.hidden && p.parent.is_none()).map(|p| p.path).collect()
            }
        };
        let queue = Mutex::new(paths.into_iter());
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| loop {
                    let Some(path) = queue.lock().unwrap().next() else { return };
                    let info = git::info(Path::new(&path));
                    self.0.git.lock().unwrap().insert(path, info);
                });
            }
        });
        if only.is_none() {
            self.0.git_busy.store(false, Ordering::Release);
        }
        self.changed();
    }

    // -------------------------------------------------------------- starting

    /// Say what is being done for a project. False when something already is.
    fn claim(&self, path: &str, what: &str) -> bool {
        let mut busy = self.0.busy.lock().unwrap();
        if busy.contains_key(path) {
            return false;
        }
        busy.insert(path.to_string(), what.to_string());
        drop(busy);
        self.changed();
        true
    }

    fn doing(&self, path: &str, what: &str) {
        self.0.busy.lock().unwrap().insert(path.to_string(), what.to_string());
        self.changed();
    }

    fn done(&self, path: &str) {
        self.0.busy.lock().unwrap().remove(path);
        self.changed();
    }

    /// Start a project: whatever it takes, in the right order.
    pub fn start_project(&self, path: &str) -> Result<(), String> {
        let p = self.project(path)?;
        let main = catalog::main_of(&p);
        if main.is_empty() {
            return Err("DevDeck cannot tell how this project starts. Choose what Start runs on its page.".into());
        }
        self.begin(p, main)
    }

    /// Start one script.
    pub fn start_script(&self, key: &str) -> Result<(), String> {
        let (path, script) = keys::split(key);
        let p = self.project(path)?;
        if !p.scripts.contains_key(script) {
            // A typed command that ended can be run again from its own row.
            return match self.0.runner.log().command(key) {
                Some(cmd) if script.starts_with("$ ") => self.0.runner.start(key, Path::new(path), &cmd, None),
                _ => Err("That script is no longer in the project. Rescan to refresh the list.".into()),
            };
        }
        self.begin(p, vec![script.to_string()])
    }

    fn begin(&self, p: Project, scripts: Vec<String>) -> Result<(), String> {
        if !Path::new(&p.path).is_dir() {
            return Err("That folder no longer exists. Rescan to update the list.".into());
        }
        let scripts: Vec<String> =
            scripts.into_iter().filter(|s| !self.0.runner.is_running(&keys::join(&p.path, s))).collect();
        if scripts.is_empty() || !self.claim(&p.path, "Starting") {
            return Ok(());
        }
        let me = self.clone();
        std::thread::spawn(move || me.launch(p, scripts));
        Ok(())
    }

    fn launch(&self, p: Project, scripts: Vec<String>) {
        let dir = Path::new(&p.path).to_path_buf();
        let main = catalog::main_of(&p);
        let first_key = keys::join(&p.path, &scripts[0]);

        // Old failures stop being news once the project is started again.
        for s in p.scripts.keys().chain(scripts.iter()) {
            self.0.runner.forget_ended(&keys::join(&p.path, s));
        }

        let needs_packages = scripts.iter().any(|s| {
            main.contains(s) || p.scripts[s].contains(" run ") || p.scripts[s].starts_with("php artisan")
        });
        let install = if needs_packages { scan::missing_packages(&dir) } else { None };

        let commands = install.iter().map(|(_, c)| c.as_str()).chain(scripts.iter().map(|s| p.scripts[s].as_str()));
        for command in commands {
            let tool = command.split_whitespace().next().unwrap_or("").trim_matches('"').to_string();
            if !tool.contains(['/', '\\']) && !tools::available(&tool) {
                self.done(&p.path);
                self.0.runner.fail(&first_key, diagnose::missing_tool(&tool, &diagnose::context(&dir)));
                return;
            }
        }

        let me = self.clone();
        let go = {
            let (p, dir, main) = (p.clone(), dir.clone(), main.clone());
            move || {
                {
                    let db = me.0.db.lock().unwrap();
                    let _ = db.set_last_started(&p.path, runner::now());
                    if scripts.iter().any(|s| main.contains(s)) {
                        remember(&db, &p.path, true);
                    }
                }
                for s in &scripts {
                    let key = keys::join(&p.path, s);
                    if let Err(e) = me.0.runner.start(&key, &dir, &p.scripts[s], None) {
                        me.0.runner.fail(&key, Diagnosis::plain("It could not be started", e));
                    }
                }
                me.done(&p.path);
            }
        };

        let Some((name, command)) = install else { return go() };
        self.doing(&p.path, "Installing packages");
        let me = self.clone();
        let path = p.path.clone();
        let started = self.0.runner.start(
            &keys::join(&p.path, name),
            &dir,
            &command,
            Some(Box::new(move |ok| if ok { go() } else { me.done(&path) })),
        );
        if let Err(e) = started {
            self.done(&p.path);
            self.0.runner.fail(&first_key, Diagnosis::plain("Its packages could not be installed", e));
        }
    }

    /// Run a command the user typed.
    pub fn run_command(&self, path: &str, line: &str) -> Result<String, String> {
        let line = line.trim();
        if line.is_empty() {
            return Err("Type a command first".into());
        }
        self.project(path)?;
        let key = keys::join(path, &format!("$ {line}"));
        let tool = line.split_whitespace().next().unwrap_or("");
        // Only for its side effect of finding tools that PATH misses.
        tools::available(tool);
        self.0.runner.start(&key, Path::new(path), line, None)?;
        Ok(key)
    }

    // -------------------------------------------------------------- stopping

    pub fn stop(&self, key: &str) {
        self.0.runner.stop(key);
        let path = keys::path_of(key);
        if !self.0.runner.running().keys().any(|k| keys::path_of(k) == path) {
            remember(&self.0.db.lock().unwrap(), path, false);
        }
    }

    /// Stop everything a project has running.
    pub fn stop_project(&self, path: &str) {
        let mine: Vec<String> =
            self.0.runner.running().into_keys().filter(|k| keys::path_of(k) == path).collect();
        std::thread::scope(|s| {
            for k in &mine {
                s.spawn(move || self.0.runner.stop(k));
            }
        });
        remember(&self.0.db.lock().unwrap(), path, false);
    }

    /// Stop everything because the user said so.
    pub fn stop_everything(&self) {
        self.0.runner.stop_all();
        let _ = self.0.db.lock().unwrap().set_setting(LAST_SESSION, "[]");
    }

    /// Stop everything because DevDeck is closing, and remember what it was.
    pub fn shut_down(&self) {
        self.0.runner.stop_all();
    }

    pub fn restart(&self, key: &str) -> Result<(), String> {
        let (path, script) = keys::split(key);
        let typed = self.0.runner.log().command(key);
        self.0.runner.stop(key);
        match self.project(path) {
            Ok(p) if p.scripts.contains_key(script) => self.begin(p, vec![script.to_string()]),
            Ok(_) => self.0.runner.start(key, Path::new(path), &typed.ok_or("DevDeck did not start this")?, None),
            Err(e) => Err(e),
        }
    }

    // ---------------------------------------------------------------- fixing

    /// Do what the button under a failure offers, then start again.
    pub fn fix(&self, key: &str) -> Result<(), String> {
        let fix = self
            .0
            .runner
            .ended()
            .get(key)
            .and_then(|e| e.problem.clone())
            .and_then(|p| p.fix)
            .ok_or("There is nothing to fix here any more")?;
        let (path, script) = keys::split(key);
        let p = self.project(path)?;
        let what = match &fix {
            Fix::FreePort { port } => format!("Freeing port {port}"),
            Fix::RunFirst { command } => format!("Running {command}"),
            Fix::InstallTool { tool } => format!("Installing {}", tools::display_name(tool)),
            Fix::CreateEnv => "Creating .env".into(),
        };
        if !self.claim(path, &what) {
            return Ok(());
        }
        self.0.runner.forget_ended(key);
        let (me, key, script) = (self.clone(), key.to_string(), script.to_string());
        std::thread::spawn(move || {
            let again = {
                let (me, p, script) = (me.clone(), p.clone(), script.clone());
                move || {
                    me.done(&p.path);
                    let main = catalog::main_of(&p);
                    // A part of Start failing usually left the rest unstarted.
                    let list = if main.contains(&script) { main } else { vec![script.clone()] };
                    let result = if p.scripts.contains_key(&script) {
                        me.begin(p.clone(), list)
                    } else {
                        me.start_script(&keys::join(&p.path, &script))
                    };
                    if let Err(e) = result {
                        me.0.runner.fail(&keys::join(&p.path, &script), Diagnosis::plain("It could not be started", e));
                    }
                }
            };
            let result = match fix {
                Fix::FreePort { port } => me.free_port(port).map(|_| again()),
                Fix::InstallTool { tool } => tools::install(&tool).map(|_| again()),
                Fix::CreateEnv => health::create_env(Path::new(&p.path)).map(|_| again()),
                Fix::RunFirst { command } => {
                    // Under the project's own script name when it has one, so
                    // "install" is one row and not two.
                    let name = p
                        .scripts
                        .iter()
                        .find(|(_, c)| **c == command)
                        .map(|(n, _)| n.clone())
                        .unwrap_or_else(|| format!("$ {command}"));
                    let (you, path) = (me.clone(), p.path.clone());
                    me.0.runner.start(
                        &keys::join(&p.path, &name),
                        Path::new(&p.path),
                        &command,
                        Some(Box::new(move |ok| if ok { again() } else { you.done(&path) })),
                    )
                }
            };
            if let Err(e) = result {
                me.done(&p.path);
                me.0.runner.fail(&key, Diagnosis::plain("That did not work", e));
            }
        });
        Ok(())
    }

    /// Fix something a check found, before starting.
    pub fn fix_check(&self, path: &str, action: &str) -> Result<(), String> {
        let p = self.project(path)?;
        let dir = Path::new(path);
        if let Some(tool) = action.strip_prefix("install_tool:") {
            if !tools::can_install(tool) {
                return Err("DevDeck cannot install that".into());
            }
            if !self.claim(path, &format!("Installing {}", tools::display_name(tool))) {
                return Ok(());
            }
            let result = tools::install(tool);
            self.done(path);
            return result;
        }
        match action {
            "create_env" => health::create_env(dir).map(|_| self.changed()),
            "install" => {
                let cx = diagnose::context(dir);
                let command = scan::missing_packages(dir).map(|(_, c)| c).or(cx.install).ok_or("There is nothing to install")?;
                let name = p.scripts.iter().find(|(_, c)| **c == command).map(|(n, _)| n.clone()).unwrap_or(format!("$ {command}"));
                self.0.runner.start(&keys::join(path, &name), dir, &command, None)
            }
            _ => Err("DevDeck does not know how to do that".into()),
        }
    }

    pub fn dismiss_problem(&self, key: &str) {
        self.0.runner.forget_ended(key);
        self.changed();
    }

    // ----------------------------------------------------------------- ports

    fn ours(&self) -> HashMap<u32, String> {
        self.0.runner.running().into_iter().map(|(k, r)| (r.pid, k)).collect()
    }

    pub fn ports(&self) -> Vec<PortRow> {
        let paths: Vec<String> = self.projects().into_iter().map(|p| p.path).collect();
        netports::list(&paths, &self.ours())
    }

    /// Stop whatever holds a port, and wait until it is free.
    pub fn free_port(&self, port: u16) -> Result<(), String> {
        let Some((pid, name)) = netports::holder(port) else { return Ok(()) };
        if pid <= 4 || pid == std::process::id() {
            return Err(format!("Port {port} is held by the system, so DevDeck will not stop it."));
        }
        // Through the front door when it is one of ours, so its row and its
        // log end properly.
        let mine = netports::of_ours(&self.ours()).into_iter().find(|(_, p)| p.contains(&port)).map(|(k, _)| k);
        match mine {
            Some(key) => self.stop(&key),
            None => system::kill_tree(pid)?,
        }
        for _ in 0..30 {
            if netports::holder(port).is_none() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(format!("{name} is still holding port {port}. Something starts it again when it stops."))
    }

    /// Find the address of servers that never print one.
    pub fn find_quiet_ports(&self) {
        let now = runner::now();
        let running = self.0.runner.running();
        let waiting: Vec<&String> = running
            .iter()
            .filter(|(_, r)| r.port.is_none() && (2..90).contains(&(now - r.started)))
            .map(|(k, _)| k)
            .collect();
        if waiting.is_empty() {
            return;
        }
        let views = self.projects();
        let found = netports::of_ours(&self.ours());
        for key in waiting {
            let path = keys::path_of(key);
            let is_server = views.iter().any(|p| {
                p.path == path
                    // These keep helper processes with ports of their own.
                    && !["Android", "Flutter", "Gradle"].contains(&p.kind.as_str())
                    && p.scripts.iter().any(|s| s.key == *key && s.main)
            });
            // Above 32768 are the numbers a system hands out to whoever asks,
            // and 9229 is the Node debugger. Neither is a page to open.
            let port = found.get(key).into_iter().flatten().copied().filter(|p| *p < 32768 && !(9229..9240).contains(p)).min();
            if let (true, Some(port)) = (is_server, port) {
                self.0.runner.set_port(key, None, port);
            }
        }
    }
}

fn session(db: &Db) -> Vec<String> {
    db.setting(LAST_SESSION).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn remember(db: &Db, path: &str, on: bool) {
    let mut list = session(db);
    list.retain(|p| p != path);
    if on {
        list.push(path.to_string());
    }
    let _ = db.set_setting(LAST_SESSION, &serde_json::to_string(&list).unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::Instant;

    struct Lab {
        root: PathBuf,
        db: Arc<Mutex<Db>>,
        engine: Engine,
    }
    impl Lab {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("devdeck-engine-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            let db = Arc::new(Mutex::new(Db::open_in_memory().unwrap()));
            db.lock().unwrap().add_workspace(&root.to_string_lossy()).unwrap();
            let engine = Engine::new(db.clone(), Arc::new(|_| {}));
            Lab { root, db, engine }
        }
        /// A project whose scripts are plain shell lines, so that the test
        /// needs no Node or PHP on the machine it runs on.
        fn project(&self, name: &str, scripts: &[(&str, &str)]) -> String {
            let dir = self.root.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.to_string_lossy().to_string();
            let mut all: Vec<scan::Found> = Vec::new();
            all.push(scan::Found {
                path: path.clone(),
                kind: "Node.js".into(),
                scripts: scripts.iter().map(|(n, c)| (n.to_string(), c.to_string())).collect(),
            });
            self.db.lock().unwrap().save_scanned(&path, &all).unwrap();
            path
        }
        fn view(&self, path: &str) -> ProjectView {
            self.engine.projects().into_iter().find(|p| p.path == path).unwrap()
        }
        fn until(&self, what: &str, f: impl Fn() -> bool) {
            let end = Instant::now() + Duration::from_secs(15);
            while !f() {
                assert!(Instant::now() < end, "timed out waiting for: {what}");
                std::thread::sleep(Duration::from_millis(40));
            }
        }
    }
    impl Drop for Lab {
        fn drop(&mut self) {
            self.engine.shut_down();
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn forever() -> &'static str {
        if cfg!(windows) { "ping -n 60 127.0.0.1" } else { "sleep 60" }
    }

    #[test]
    fn start_runs_every_part_and_stop_ends_them_all() {
        let lab = Lab::new("parts");
        let p = lab.project("shop", &[("dev:api", forever()), ("dev:web", forever()), ("build", "echo built")]);
        lab.engine.start_project(&p).unwrap();
        lab.until("both parts", || lab.engine.runner().running().len() == 2);
        lab.until("not busy", || lab.view(&p).busy.is_none());
        let v = lab.view(&p);
        assert!(v.running && v.last_started > 0);
        lab.engine.stop_project(&p);
        assert!(!lab.view(&p).running);
        assert!(lab.view(&p).problem.is_none(), "stopping is not a problem");
    }

    #[test]
    fn a_folder_nobody_scanned_cannot_run_anything() {
        let lab = Lab::new("unknown");
        let temp = std::env::temp_dir().to_string_lossy().to_string();
        assert!(lab.engine.run_command(&temp, "echo hi").is_err());
        assert!(lab.engine.start_project(&temp).is_err());
        assert!(lab.engine.start_script(&keys::join(&temp, "$ echo hi")).is_err());
    }

    #[test]
    fn a_failure_is_shown_until_the_next_start() {
        let lab = Lab::new("fail");
        let p = lab.project("api", &[("start", "echo Error: connect ECONNREFUSED 127.0.0.1:5432 & exit 1")]);
        lab.engine.start_project(&p).unwrap();
        lab.until("the problem", || lab.view(&p).problem.is_some());
        let problem = lab.view(&p).problem.unwrap();
        assert_eq!(problem.diagnosis.title, "PostgreSQL is not running");
        lab.engine.dismiss_problem(&problem.key);
        assert!(lab.view(&p).problem.is_none());
    }

    #[test]
    fn a_fix_runs_first_and_then_starts() {
        let lab = Lab::new("fix");
        // Fails until the file is there, and says so the way Node does.
        let (check, make) = if cfg!(windows) {
            ("if exist ready.txt (ping -n 60 127.0.0.1) else (echo Error: Cannot find module 'left-pad' & exit 1)", "echo x> ready.txt")
        } else {
            ("if [ -f ready.txt ]; then sleep 60; else echo \"Error: Cannot find module 'left-pad'\"; exit 1; fi", "touch ready.txt")
        };
        let p = lab.project("web", &[("start", check)]);
        std::fs::write(Path::new(&p).join("package.json"), "{}").unwrap();
        lab.engine.start_project(&p).unwrap();
        lab.until("the problem", || lab.view(&p).problem.is_some());
        let key = lab.view(&p).problem.unwrap().key;
        // Stand in for `npm install`, which has nothing to fetch here.
        let mut d = lab.view(&p).problem.unwrap().diagnosis;
        assert_eq!(d.fix, Some(Fix::RunFirst { command: "npm install".into() }));
        d.fix = Some(Fix::RunFirst { command: make.into() });
        lab.engine.runner().fail(&key, d);
        lab.engine.fix(&key).unwrap();
        lab.until("it to run after the fix", || lab.engine.runner().is_running(&key));
    }

    #[test]
    fn a_taken_port_is_freed_through_the_front_door() {
        let lab = Lab::new("port");
        assert!(lab.engine.free_port(1).is_ok(), "nothing holds port 1");
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        assert!(lab.engine.free_port(port).is_err(), "DevDeck must never stop itself");
    }

    #[test]
    fn what_was_running_is_offered_next_time() {
        let lab = Lab::new("resume");
        let a = lab.project("a", &[("dev", forever())]);
        let b = lab.project("b", &[("dev", forever())]);
        for p in [&a, &b] {
            lab.engine.start_project(p).unwrap();
        }
        lab.until("both", || lab.engine.runner().running().len() == 2);
        lab.engine.stop_project(&b);
        lab.engine.shut_down();
        let next = Engine::new(lab.db.clone(), Arc::new(|_| {}));
        assert_eq!(next.resume_list(), [a]);
        assert!(Engine::new(lab.db.clone(), Arc::new(|_| {})).resume_list().is_empty(), "offered twice");
    }

    #[test]
    fn a_typed_command_can_be_run_again() {
        let lab = Lab::new("typed");
        let p = lab.project("a", &[("dev", forever())]);
        let key = lab.engine.run_command(&p, "exit 2").unwrap();
        lab.until("it to end", || !lab.engine.runner().is_running(&key));
        lab.until("its row", || lab.view(&p).scripts.iter().any(|s| s.key == key));
        assert!(lab.engine.start_script(&key).is_ok());
    }
}
