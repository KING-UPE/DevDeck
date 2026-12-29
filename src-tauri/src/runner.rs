//! Starting scripts, following them, and stopping them.
//!
//! There used to be two copies of this, one for scripts and one for typed
//! commands, and both reported every exit as a success because the code was a
//! constant. This is the only path now.

use crate::diagnose::{self, Diagnosis, Fix};
use crate::processes::{LogLine, Registry};
use crate::system::{self, Tree};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// A line without an ending is shown after this long, so that a question such
/// as `Overwrite? (y/N)` can be read and answered.
const IDLE: Duration = Duration::from_millis(150);

/// Output is handed over in batches at most this often.
const BATCH: Duration = Duration::from_millis(60);

pub enum Event {
    Started,
    Output { key: String, lines: Vec<LogLine> },
    Port { key: String, port: u16 },
    Exited { key: String, ended: Ended },
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Ended {
    pub code: Option<i32>,
    /// A person stopped it, so there is nothing to explain.
    pub stopped: bool,
    pub problem: Option<Diagnosis>,
    pub at: i64,
}

#[derive(Clone, Debug)]
pub struct Running {
    pub pid: u32,
    pub started: i64,
    pub port: Option<u16>,
}

struct Run {
    id: u64,
    pid: u32,
    tree: Option<Tree>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    started: i64,
    port: Option<u16>,
    stopping: bool,
}

type Sink = Arc<dyn Fn(Event) + Send + Sync>;
/// Called once when the script ends, with whether it succeeded.
pub type Then = Box<dyn FnOnce(bool) + Send>;

struct Inner {
    runs: Mutex<HashMap<String, Run>>,
    gone: Condvar,
    ended: Mutex<HashMap<String, Ended>>,
    log: Registry,
    next: AtomicU64,
    sink: Sink,
}

#[derive(Clone)]
pub struct Runner(Arc<Inner>);

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

impl Runner {
    pub fn new(log: Registry, sink: Sink) -> Self {
        Runner(Arc::new(Inner {
            runs: Mutex::default(),
            gone: Condvar::new(),
            ended: Mutex::default(),
            log,
            next: AtomicU64::new(1),
            sink,
        }))
    }

    pub fn log(&self) -> &Registry {
        &self.0.log
    }

    pub fn is_running(&self, key: &str) -> bool {
        self.0.runs.lock().unwrap().contains_key(key)
    }

    pub fn running(&self) -> HashMap<String, Running> {
        self.0
            .runs
            .lock()
            .unwrap()
            .iter()
            .map(|(k, r)| (k.clone(), Running { pid: r.pid, started: r.started, port: r.port }))
            .collect()
    }

    pub fn ended(&self) -> HashMap<String, Ended> {
        self.0.ended.lock().unwrap().clone()
    }

    /// Record a failure that happened before anything could be started.
    pub fn fail(&self, key: &str, problem: Diagnosis) {
        self.0.log.begin(key, "");
        self.0.log.append(key, "note", &problem.title, false);
        let ended = Ended { code: None, stopped: false, problem: Some(problem), at: now() };
        self.0.ended.lock().unwrap().insert(key.to_string(), ended.clone());
        (self.0.sink)(Event::Exited { key: key.to_string(), ended });
    }

    pub fn forget_ended(&self, key: &str) {
        self.0.ended.lock().unwrap().remove(key);
    }

    pub fn start(&self, key: &str, dir: &Path, command: &str, then: Option<Then>) -> Result<(), String> {
        if !dir.is_dir() {
            return Err("That folder no longer exists. Rescan to update the list.".into());
        }
        let id = self.0.next.fetch_add(1, Ordering::Relaxed);
        let stdin = Arc::new(Mutex::new(None));

        let (mut child, tree_pid) = {
            // Held across the spawn so two quick presses cannot start two.
            let mut runs = self.0.runs.lock().unwrap();
            if runs.contains_key(key) {
                return Err("That is already running".into());
            }
            let mut cmd = if command == crate::website::COMMAND {
                crate::website::command().map_err(|e| format!("Could not start it: {e}"))?
            } else {
                system::shell(command)
            };
            cmd.current_dir(dir)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                // Most tools drop their colours when they are not in a
                // terminal. The log view can show them, so ask to keep them.
                .env("FORCE_COLOR", "1")
                .env("CARGO_TERM_COLOR", "always")
                // Python holds its output back until 8 KB otherwise, which
                // looks exactly like a server that never started.
                .env("PYTHONUNBUFFERED", "1")
                .env("PYTHONIOENCODING", "utf-8");
            let mut child = cmd.spawn().map_err(|e| format!("Could not start it: {e}"))?;
            let tree = Tree::adopt(&child);
            let pid = tree.pid();
            *stdin.lock().unwrap() = child.stdin.take();
            self.0.log.begin(key, command);
            self.0.ended.lock().unwrap().remove(key);
            runs.insert(
                key.to_string(),
                Run { id, pid, tree: Some(tree), stdin, started: now(), port: None, stopping: false },
            );
            (child, pid)
        };
        let _ = tree_pid;
        (self.0.sink)(Event::Started);

        let (tx, rx) = mpsc::channel::<(usize, Vec<u8>)>();
        let out = child.stdout.take().unwrap();
        let err = child.stderr.take().unwrap();
        read_into(out, 0, tx.clone());
        read_into(err, 1, tx);

        let (done_tx, done_rx) = mpsc::channel::<()>();
        {
            let (me, key) = (self.clone(), key.to_string());
            std::thread::spawn(move || {
                me.pump(&key, id, rx);
                let _ = done_tx.send(());
            });
        }

        let (me, key, dir) = (self.clone(), key.to_string(), dir.to_path_buf());
        std::thread::spawn(move || {
            let code = child.wait().ok().and_then(|s| s.code());
            // Let the last lines arrive: they are the ones that say why. A
            // helper the script left behind can hold the pipe open, hence the
            // limit.
            let _ = done_rx.recv_timeout(Duration::from_millis(800));
            me.finish(&key, id, code, &dir, then);
        });
        Ok(())
    }

    fn pump(&self, key: &str, id: u64, rx: mpsc::Receiver<(usize, Vec<u8>)>) {
        const NAMES: [&str; 2] = ["stdout", "stderr"];
        let mut parts = [Lines::default(), Lines::default()];
        loop {
            let first = rx.recv_timeout(IDLE);
            let mut batch = Vec::new();
            match first {
                Ok((n, bytes)) => {
                    let began = Instant::now();
                    let mut next = Some((n, bytes));
                    while let Some((n, bytes)) = next.take() {
                        for (text, more) in parts[n].push(&bytes) {
                            self.note_port(key, id, &text);
                            batch.extend(self.0.log.append(key, NAMES[n], &text, more));
                        }
                        let left = BATCH.saturating_sub(began.elapsed());
                        if !left.is_zero() {
                            next = rx.recv_timeout(left).ok();
                        }
                    }
                }
                Err(e) => {
                    for (n, part) in parts.iter_mut().enumerate() {
                        if let Some((text, more)) = part.flush() {
                            self.note_port(key, id, &text);
                            batch.extend(self.0.log.append(key, NAMES[n], &text, more));
                        }
                    }
                    if !batch.is_empty() {
                        (self.0.sink)(Event::Output { key: key.to_string(), lines: batch });
                    }
                    if e == mpsc::RecvTimeoutError::Disconnected {
                        return;
                    }
                    continue;
                }
            }
            if !batch.is_empty() {
                (self.0.sink)(Event::Output { key: key.to_string(), lines: batch });
            }
        }
    }

    fn note_port(&self, key: &str, id: u64, line: &str) {
        if let Some(port) = crate::ports::detect_port(line) {
            self.set_port(key, Some(id), port);
        }
    }

    /// Remember where a script is listening.
    ///
    /// The first address wins for as long as it answers. A Laravel `composer
    /// dev` prints the site and then its asset server, and taking the last one
    /// opened the asset server.
    pub fn set_port(&self, key: &str, id: Option<u64>, port: u16) {
        let current = {
            let runs = self.0.runs.lock().unwrap();
            match runs.get(key) {
                Some(r) if id.is_none_or(|i| i == r.id) => r.port,
                _ => return,
            }
        };
        if current == Some(port) || current.is_some_and(|p| local_address(p).is_some()) {
            return;
        }
        if let Some(r) = self.0.runs.lock().unwrap().get_mut(key) {
            r.port = Some(port);
        }
        (self.0.sink)(Event::Port { key: key.to_string(), port });
    }

    fn finish(&self, key: &str, id: u64, code: Option<i32>, dir: &Path, then: Option<Then>) {
        let run = {
            let mut runs = self.0.runs.lock().unwrap();
            if runs.get(key).is_none_or(|r| r.id != id) {
                return;
            }
            let run = runs.remove(key).unwrap();
            self.0.gone.notify_all();
            run
        };
        if let Some(tree) = run.tree {
            tree.release();
        }
        let ok = code == Some(0);
        let problem = (!ok && !run.stopping).then(|| {
            let mut d = diagnose::explain(code, &self.0.log.tail(key, 120), &diagnose::context(dir));
            if let Some(Fix::FreePort { port }) = d.fix {
                // Name the project when it is one of ours: "node" says nothing.
                let ours = self.0.runs.lock().unwrap().iter().map(|(k, r)| (r.pid, k.clone())).collect();
                let mine = crate::netports::of_ours(&ours).into_iter().find(|(_, p)| p.contains(&port)).map(|(k, _)| k);
                if let Some(other) = mine {
                    let (path, script) = crate::keys::split(&other);
                    let name = match path == crate::keys::path_of(key) {
                        true => script,
                        false => path.rsplit(['/', '\\']).next().unwrap_or(path),
                    };
                    d.detail = format!("{name} is running on it.");
                    d.fix_label = format!("Stop {name} and start");
                } else if let Some((_, name)) = crate::netports::holder(port) {
                    d.detail = format!("{name} is using it, often an earlier run of the same project.");
                }
            }
            d
        });
        let ended = Ended { code, stopped: run.stopping, problem, at: now() };
        self.0.ended.lock().unwrap().insert(key.to_string(), ended.clone());
        let stopped = run.stopping;
        (self.0.sink)(Event::Exited { key: key.to_string(), ended });
        if let Some(then) = then {
            then(ok && !stopped);
        }
    }

    /// Stop a script and wait until it is really gone.
    pub fn stop(&self, key: &str) {
        let (tree, command) = {
            let mut runs = self.0.runs.lock().unwrap();
            let Some(r) = runs.get_mut(key) else { return };
            r.stopping = true;
            (r.tree.take(), self.0.log.command(key).unwrap_or_default())
        };
        if let Some(t) = tree {
            t.kill();
        }
        // Ending the Compose client leaves its containers up and their ports
        // taken, so ask Docker as well.
        if command.contains("docker compose up") {
            let dir = PathBuf::from(crate::keys::path_of(key));
            let _ = system::shell("docker compose stop").current_dir(dir).output();
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut runs = self.0.runs.lock().unwrap();
        while runs.contains_key(key) && Instant::now() < deadline {
            runs = self.0.gone.wait_timeout(runs, Duration::from_millis(200)).unwrap().0;
        }
    }

    pub fn stop_all(&self) {
        let keys: Vec<String> = self.0.runs.lock().unwrap().keys().cloned().collect();
        let all: Vec<_> = keys
            .into_iter()
            .map(|k| {
                let me = self.clone();
                std::thread::spawn(move || me.stop(&k))
            })
            .collect();
        for t in all {
            let _ = t.join();
        }
    }

    /// Type a line into a running script.
    pub fn input(&self, key: &str, text: &str) -> Result<(), String> {
        let stdin = {
            let runs = self.0.runs.lock().unwrap();
            runs.get(key).ok_or("That is not running any more")?.stdin.clone()
        };
        // Not under the main lock: a script that is not reading its input can
        // block this write, and that must not freeze everything else.
        let mut guard = stdin.lock().unwrap();
        let pipe = guard.as_mut().ok_or("It does not accept input")?;
        pipe.write_all(format!("{text}\n").as_bytes())
            .and_then(|_| pipe.flush())
            .map_err(|_| "It has stopped accepting input".to_string())?;
        drop(guard);
        if let Some(l) = self.0.log.append(key, "note", &format!("> {text}"), false) {
            (self.0.sink)(Event::Output { key: key.to_string(), lines: vec![l] });
        }
        Ok(())
    }
}

/// Which loopback address answers on this port.
///
/// Node resolves `localhost` to `::1` first, so a Vite server is often not on
/// 127.0.0.1 at all. The phone's preview assumed it was and showed an error.
pub fn local_address(port: u16) -> Option<&'static str> {
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
    let wait = Duration::from_millis(250);
    if TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), wait).is_ok() {
        return Some("127.0.0.1");
    }
    if TcpStream::connect_timeout(&SocketAddr::from((Ipv6Addr::LOCALHOST, port)), wait).is_ok() {
        return Some("[::1]");
    }
    None
}

fn read_into(mut from: impl Read + Send + 'static, n: usize, tx: mpsc::Sender<(usize, Vec<u8>)>) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        while let Ok(len) = from.read(&mut buf) {
            if len == 0 || tx.send((n, buf[..len].to_vec())).is_err() {
                return;
            }
        }
    });
}

/// Cuts a stream of bytes into lines.
#[derive(Default)]
struct Lines {
    buf: Vec<u8>,
    /// The start of the current line has already been shown.
    open: bool,
}

impl Lines {
    fn push(&mut self, bytes: &[u8]) -> Vec<(String, bool)> {
        self.buf.extend_from_slice(bytes);
        let mut out = Vec::new();
        while let Some(end) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=end).collect();
            let text = last_frame(&String::from_utf8_lossy(&line[..line.len() - 1]));
            if !(self.open && text.is_empty()) {
                out.push((text, self.open));
            }
            self.open = false;
        }
        out
    }

    /// Give up what has arrived of an unfinished line.
    fn flush(&mut self) -> Option<(String, bool)> {
        // A spinner ends each frame with a carriage return; wait for the next.
        if self.buf.is_empty() || self.buf.ends_with(b"\r") {
            return None;
        }
        // Never cut a character in half.
        let good = match std::str::from_utf8(&self.buf) {
            Ok(_) => self.buf.len(),
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => self.buf.len(),
        };
        if good == 0 {
            return None;
        }
        let part: Vec<u8> = self.buf.drain(..good).collect();
        let more = std::mem::replace(&mut self.open, true);
        Some((last_frame(&String::from_utf8_lossy(&part)), more))
    }
}

/// Progress bars redraw a line with `\r`. Only the last drawing matters.
fn last_frame(line: &str) -> String {
    let line = line.trim_end_matches('\r');
    line.rsplit('\r').next().unwrap_or(line).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runner() -> (Runner, mpsc::Receiver<Event>) {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let sink: Sink = Arc::new(move |e| {
            let _ = tx.lock().unwrap().send(e);
        });
        (Runner::new(Registry::default(), sink), rx)
    }

    fn wait_end(rx: &mpsc::Receiver<Event>) -> Ended {
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if let Ok(Event::Exited { ended, .. }) = rx.recv_timeout(Duration::from_secs(20)) {
                return ended;
            }
        }
        panic!("it never ended");
    }

    fn here() -> PathBuf {
        std::env::temp_dir()
    }

    /// A command that stays up until it is stopped.
    fn forever() -> &'static str {
        if cfg!(windows) { "ping -n 60 127.0.0.1" } else { "sleep 60" }
    }

    #[test]
    fn a_failure_is_reported_as_one() {
        let (r, rx) = runner();
        r.start("p:x", &here(), "echo TypeError: boom 1>&2 & exit 3", None).unwrap();
        let e = wait_end(&rx);
        assert_eq!(e.code, Some(if cfg!(windows) { 3 } else { 3 }));
        assert!(!e.stopped);
        let p = e.problem.expect("a failure needs an explanation");
        assert!(p.title.contains("code 3"), "{p:?}");
        assert!(p.detail.contains("boom"), "{p:?}");
    }

    #[test]
    fn a_success_has_nothing_to_explain() {
        let (r, rx) = runner();
        r.start("p:x", &here(), "echo fine", None).unwrap();
        let e = wait_end(&rx);
        assert_eq!((e.code, e.problem.is_none()), (Some(0), true));
        assert_eq!(r.log().tail("p:x", 5)[0].trim(), "fine");
    }

    #[test]
    fn stopping_is_not_a_failure_and_waits_until_it_is_gone() {
        let (r, rx) = runner();
        r.start("p:x", &here(), forever(), None).unwrap();
        assert!(r.is_running("p:x"));
        assert!(r.start("p:x", &here(), forever(), None).is_err(), "started twice");
        let began = Instant::now();
        r.stop("p:x");
        assert!(!r.is_running("p:x"), "stop returned too early");
        assert!(began.elapsed() < Duration::from_secs(5));
        let e = wait_end(&rx);
        assert!(e.stopped && e.problem.is_none());
    }

    #[test]
    fn what_comes_next_only_runs_after_a_success() {
        let (r, _rx) = runner();
        let (tx, rx) = mpsc::channel();
        for (key, line) in [("p:ok", "exit 0"), ("p:bad", "exit 1")] {
            let tx = tx.clone();
            r.start(key, &here(), line, Some(Box::new(move |ok| tx.send((key, ok)).unwrap()))).unwrap();
        }
        let mut got = [rx.recv_timeout(Duration::from_secs(20)).unwrap(), rx.recv_timeout(Duration::from_secs(20)).unwrap()];
        got.sort();
        assert_eq!(got, [("p:bad", false), ("p:ok", true)]);
    }

    #[test]
    fn a_question_without_a_line_ending_can_be_read_and_answered() {
        let (r, rx) = runner();
        let ask = if cfg!(windows) {
            "set /p A=Overwrite? & call echo got %^A%"
        } else {
            "printf 'Overwrite?'; read A; echo got $A"
        };
        r.start("p:ask", &here(), ask, None).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !r.log().tail("p:ask", 5).iter().any(|l| l.contains("Overwrite?")) {
            assert!(Instant::now() < deadline, "the question never appeared");
            std::thread::sleep(Duration::from_millis(50));
        }
        r.input("p:ask", "yes").unwrap();
        wait_end(&rx);
        let all = r.log().tail("p:ask", 10).join("\n");
        assert!(all.contains("got yes"), "{all}");
    }

    #[test]
    fn lines_are_cut_once_and_carried_on() {
        let mut l = Lines::default();
        assert_eq!(l.push(b"one\r\ntw"), [("one".to_string(), false)]);
        assert_eq!(l.flush(), Some(("tw".to_string(), false)));
        assert_eq!(l.push(b"o\nthree\n"), [("o".to_string(), true), ("three".to_string(), false)]);
        assert_eq!(l.flush(), None);
    }

    #[test]
    fn a_progress_bar_shows_only_its_last_state() {
        let mut l = Lines::default();
        assert_eq!(l.push(b"10%\r50%\r"), []);
        assert_eq!(l.flush(), None, "a half-drawn frame was shown");
        assert_eq!(l.push(b"100%\n"), [("100%".to_string(), false)]);
    }

    #[test]
    fn a_character_is_never_cut_in_half() {
        let mut l = Lines::default();
        let arrow = "➜".as_bytes();
        l.push(b"a");
        l.push(&arrow[..2]);
        assert_eq!(l.flush(), Some(("a".to_string(), false)));
        assert_eq!(l.flush(), None);
        assert_eq!(l.push(&[&arrow[2..], b"\n"].concat()), [("➜".to_string(), true)]);
    }

    #[test]
    fn finds_a_server_on_either_loopback() {
        let v4 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        assert_eq!(local_address(v4.local_addr().unwrap().port()), Some("127.0.0.1"));
        if let Ok(v6) = std::net::TcpListener::bind("[::1]:0") {
            assert_eq!(local_address(v6.local_addr().unwrap().port()), Some("[::1]"));
        }
    }
}
