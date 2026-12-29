//! Reaching this computer from another network, through Cloudflare.
//!
//! On the same Wi-Fi the local address is enough. From anywhere else something
//! has to get through the router, and `cloudflared` does that without port
//! forwarding and without an account.
//!
//! A quick tunnel carries one local port, so the phone's app has one and every
//! project that is opened from outside gets its own, opened when it is asked
//! for and not before.

use crate::system::{hide_window, Tree};
use regex::Regex;
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::Duration;

/// How long to wait for Cloudflare to hand back an address before giving up.
const URL_TIMEOUT: Duration = Duration::from_secs(45);

fn url_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"https://[a-z0-9]+(?:-[a-z0-9]+)+\.trycloudflare\.com").unwrap())
}

struct Tunnel {
    id: u32,
    url: String,
    tree: Tree,
}

/// Every open tunnel, by the local port it carries.
///
/// The map is only ever locked for a moment. Opening a tunnel takes up to 45
/// seconds, and holding the lock for that long froze the window, because it
/// asks this for its state while it draws.
#[derive(Clone, Default)]
pub struct Tunnels {
    open: Arc<Mutex<HashMap<u16, Tunnel>>>,
    /// Held while one is being opened, so two requests for the same port do
    /// not start two.
    opening: Arc<Mutex<()>>,
}

pub fn is_installed() -> bool {
    crate::tools::available("cloudflared")
}

impl Tunnels {
    /// The address already carrying `port`, without opening one.
    pub fn existing(&self, port: u16) -> Option<String> {
        self.open.lock().unwrap().get(&port).map(|t| t.url.clone())
    }

    /// Expose `port` and return its public address. Blocks until Cloudflare
    /// has one, so never call it on the UI thread.
    pub fn open(&self, port: u16) -> Result<String, String> {
        let _one_at_a_time = self.opening.lock().unwrap();
        if let Some(url) = self.existing(port) {
            return Ok(url);
        }
        if !is_installed() {
            return Err("Remote access needs a small free program from Cloudflare that is not installed yet.".into());
        }
        let mut child = hide_window(&mut Command::new("cloudflared"))
            .args(["tunnel", "--url", &format!("http://127.0.0.1:{port}"), "--no-autoupdate"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("The Cloudflare program did not start: {e}"))?;
        let tree = Tree::adopt(&child);
        let id = child.id();

        let (tx, rx) = mpsc::channel::<String>();
        let stderr = child.stderr.take().ok_or("The Cloudflare program gave no output")?;
        let open = self.open.clone();
        std::thread::spawn(move || {
            // Read to the end, or the program blocks once the pipe is full.
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if let Some(m) = url_re().find(&line) {
                    let _ = tx.send(m.as_str().to_string());
                }
            }
            let _ = child.wait();
            // It ended on its own. Forget it, so nobody is sent to an address
            // that no longer answers and the next request opens a new one.
            let mut open = open.lock().unwrap();
            if open.get(&port).is_some_and(|t| t.id == id) {
                open.remove(&port);
            }
        });

        match rx.recv_timeout(URL_TIMEOUT) {
            Ok(url) => {
                self.open.lock().unwrap().insert(port, Tunnel { id, url: url.clone(), tree });
                Ok(url)
            }
            Err(_) => {
                tree.kill();
                Err("Cloudflare did not answer. Check your internet connection and try again.".into())
            }
        }
    }

    pub fn close(&self, port: u16) {
        let gone = self.open.lock().unwrap().remove(&port);
        if let Some(t) = gone {
            t.tree.kill();
        }
    }

    pub fn close_all(&self) {
        let all: Vec<Tunnel> = self.open.lock().unwrap().drain().map(|(_, t)| t).collect();
        for t in all {
            t.tree.kill();
        }
    }
}

/// Does a public address really lead back here?
///
/// Cloudflare drops a quick tunnel now and then, usually over a night of
/// sleep, while the local program carries on as if nothing happened.
pub fn answers(url: &str) -> bool {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .new_agent()
        .get(&format!("{url}/api/health"))
        .call()
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_address() {
        let line = "2026-09-29T10:00:00Z INF |  https://frozen-maple-tree-42.trycloudflare.com  |";
        assert_eq!(url_re().find(line).unwrap().as_str(), "https://frozen-maple-tree-42.trycloudflare.com");
    }

    #[test]
    fn ignores_other_lines() {
        for line in [
            "INF Requesting new quick Tunnel on trycloudflare.com...",
            // Printed when a request to it fails, and not an address of ours.
            "ERR failed to request quick Tunnel: Post \"https://api.trycloudflare.com/tunnel\": timeout",
            "",
        ] {
            assert!(url_re().find(line).is_none(), "matched: {line}");
        }
    }

    #[test]
    fn closing_what_is_not_open_is_harmless() {
        let t = Tunnels::default();
        t.close(9999);
        t.close_all();
        assert!(t.existing(9999).is_none());
    }
}
