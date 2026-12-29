//! Recent output of everything DevDeck has started.
//!
//! Shared by the desktop window, the phone and the failure messages. Bounded,
//! because a chatty dev server left on for a week should not eat the memory of
//! the machine it runs on.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

/// Lines kept per script.
const MAX_LINES: usize = 2000;

/// Characters kept per line, so one enormous line cannot blow up memory.
const MAX_LINE: usize = 2000;

#[derive(Clone, serde::Serialize, Debug)]
pub struct LogLine {
    /// Counts up for as long as DevDeck runs, across restarts, so a client can
    /// ask for "everything after n" without ever seeing a number twice.
    pub seq: u64,
    /// "stdout", "stderr" or "note" for a remark by DevDeck itself.
    pub stream: String,
    pub text: String,
    /// Carries on the line before it. Programs that ask a question leave the
    /// line open, and waiting for its end meant the question never appeared.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
    /// The first line of a run. Whatever a screen still shows is the run
    /// before, and an old error above a working server reads as a new one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub first: bool,
}

#[derive(Clone, Default)]
struct Entry {
    lines: VecDeque<LogLine>,
    next_seq: u64,
    command: String,
    begun: bool,
}

#[derive(Clone)]
pub struct Registry {
    inner: Arc<Mutex<HashMap<String, Entry>>>,
    /// Fires with the process key whenever a line is appended.
    tx: broadcast::Sender<String>,
}

impl Default for Registry {
    fn default() -> Self {
        let (tx, _) = broadcast::channel(64);
        Registry { inner: Arc::new(Mutex::new(HashMap::new())), tx }
    }
}

impl Registry {
    /// Begin a run. The previous run's output is dropped.
    pub fn begin(&self, key: &str, command: &str) {
        let mut map = self.inner.lock().unwrap();
        let e = map.entry(key.to_string()).or_default();
        e.command = command.to_string();
        e.lines.clear();
        e.begun = true;
    }

    pub fn append(&self, key: &str, stream: &str, text: &str, more: bool) -> Option<LogLine> {
        let text = text.trim_end_matches(['\n', '\r']);
        let text: String = text.chars().take(MAX_LINE).collect();
        let line = {
            let mut map = self.inner.lock().unwrap();
            let e = map.get_mut(key)?;
            let line = LogLine { seq: e.next_seq, stream: stream.to_string(), text, more, first: std::mem::take(&mut e.begun) };
            e.next_seq += 1;
            e.lines.push_back(line.clone());
            while e.lines.len() > MAX_LINES {
                e.lines.pop_front();
            }
            line
        };
        // No receivers simply means nobody is watching.
        let _ = self.tx.send(key.to_string());
        Some(line)
    }

    /// Lines with `seq` greater than `after`, oldest first.
    pub fn since(&self, key: &str, after: Option<u64>) -> Vec<LogLine> {
        let map = self.inner.lock().unwrap();
        let Some(e) = map.get(key) else { return Vec::new() };
        e.lines.iter().filter(|l| after.is_none_or(|a| l.seq > a)).cloned().collect()
    }

    /// The last `n` lines as plain text, for working out why a script failed.
    pub fn tail(&self, key: &str, n: usize) -> Vec<String> {
        let map = self.inner.lock().unwrap();
        let Some(e) = map.get(key) else { return Vec::new() };
        let from = e.lines.len().saturating_sub(n);
        e.lines.iter().skip(from).filter(|l| l.stream != "note").map(|l| l.text.clone()).collect()
    }

    /// The command a script was last started with.
    pub fn command(&self, key: &str) -> Option<String> {
        let map = self.inner.lock().unwrap();
        map.get(key).map(|e| e.command.clone()).filter(|c| !c.is_empty())
    }

    pub fn subscribe(&self) -> broadcast::Receiver<String> {
        self.tx.subscribe()
    }

    pub fn clear(&self, key: &str) {
        if let Some(e) = self.inner.lock().unwrap().get_mut(key) {
            e.lines.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reg() -> Registry {
        let r = Registry::default();
        r.begin("proj:dev", "npm run dev");
        r
    }

    #[test]
    fn keeps_output_in_order() {
        let r = reg();
        r.append("proj:dev", "stdout", "one\r\n", false);
        r.append("proj:dev", "stderr", "two", false);
        let lines = r.since("proj:dev", None);
        assert_eq!((lines[0].text.as_str(), lines[0].seq), ("one", 0));
        assert_eq!((lines[1].stream.as_str(), lines[1].seq), ("stderr", 1));
    }

    #[test]
    fn since_returns_only_what_is_new() {
        let r = reg();
        for i in 0..5 {
            r.append("proj:dev", "stdout", &format!("line {i}"), false);
        }
        let tail = r.since("proj:dev", Some(2));
        assert_eq!(tail.iter().map(|l| l.seq).collect::<Vec<_>>(), [3, 4]);
    }

    #[test]
    fn output_is_bounded_but_the_count_keeps_climbing() {
        let r = reg();
        for i in 0..(MAX_LINES + 50) {
            r.append("proj:dev", "stdout", &format!("line {i}"), false);
        }
        let lines = r.since("proj:dev", None);
        assert_eq!(lines.len(), MAX_LINES);
        assert_eq!(lines[0].seq, 50);
    }

    #[test]
    fn one_huge_line_is_cut() {
        let r = reg();
        r.append("proj:dev", "stdout", &"x".repeat(MAX_LINE * 3), false);
        assert_eq!(r.since("proj:dev", None)[0].text.len(), MAX_LINE);
    }

    #[test]
    fn the_first_line_of_a_run_says_so() {
        let r = reg();
        r.append("proj:dev", "stderr", "it broke", false);
        r.append("proj:dev", "stdout", "more", false);
        r.begin("proj:dev", "npm run dev");
        let line = r.append("proj:dev", "stdout", "ready", false).unwrap();
        assert!(line.first && line.seq == 2);
        assert!(!r.append("proj:dev", "stdout", "again", false).unwrap().first);
    }

    #[test]
    fn a_new_run_starts_clean_but_never_reuses_a_number() {
        // A phone that has seen line 7 asks for what came after it. Counting
        // from zero again would hide the first lines of the new run.
        let r = reg();
        r.append("proj:dev", "stdout", "from the old run", false);
        r.begin("proj:dev", "npm run dev");
        assert!(r.since("proj:dev", None).is_empty());
        r.append("proj:dev", "stdout", "new", false);
        assert_eq!(r.since("proj:dev", Some(0)).len(), 1);
    }

    #[test]
    fn unknown_scripts_are_quiet() {
        let r = reg();
        assert!(r.append("ghost:dev", "stdout", "noise", false).is_none());
        assert!(r.since("ghost:dev", None).is_empty());
        assert!(r.command("ghost:dev").is_none());
        assert_eq!(r.command("proj:dev").as_deref(), Some("npm run dev"));
    }

    #[test]
    fn our_own_notes_do_not_count_as_the_scripts_output() {
        let r = reg();
        r.append("proj:dev", "note", "Installing packages", false);
        r.append("proj:dev", "stderr", "boom", false);
        assert_eq!(r.tail("proj:dev", 10), ["boom"]);
    }
}
