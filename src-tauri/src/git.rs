//! A glance at a project's repository: branch, unsaved work, unpushed work.
//!
//! Read-only on purpose. DevDeck is not a git client; it answers the one
//! question a list of projects should, which is where work is sitting on this
//! computer and nowhere else.

use serde::Serialize;
use std::path::Path;
use std::process::Command;

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct GitInfo {
    /// Top folder of the repository, so two projects in one repo count once.
    pub root: String,
    pub branch: String,
    /// Files changed, added or removed and not committed.
    pub changed: u32,
    /// Commits here that the remote does not have.
    pub ahead: u32,
    pub behind: u32,
    /// The branch follows one on a remote.
    pub tracked: bool,
    /// The repository has a remote at all.
    pub has_remote: bool,
    /// Unix seconds of the last commit, 0 before the first one.
    pub last_commit: i64,
    pub last_subject: String,
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new("git");
    // `status` takes a lock to refresh its index. Without this flag a glance
    // here could make the user's own commit fail with "index.lock exists".
    cmd.arg("--no-optional-locks").arg("-C").arg(dir).args(args);
    crate::system::hide_window(&mut cmd);
    let out = cmd.output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).to_string())
}

pub fn info(dir: &Path) -> Option<GitInfo> {
    let status = git(dir, &["status", "--porcelain=v2", "--branch"])?;
    let mut g = parse_status(&status);
    g.root = git(dir, &["rev-parse", "--show-toplevel"])?.trim().to_string();
    g.has_remote = g.tracked || git(dir, &["remote"]).is_some_and(|r| !r.trim().is_empty());
    if let Some(log) = git(dir, &["log", "-1", "--format=%ct%x09%s"]) {
        if let Some((when, subject)) = log.trim().split_once('\t') {
            g.last_commit = when.parse().unwrap_or(0);
            g.last_subject = subject.to_string();
        }
    }
    Some(g)
}

fn parse_status(text: &str) -> GitInfo {
    let mut g = GitInfo::default();
    for line in text.lines() {
        if let Some(b) = line.strip_prefix("# branch.head ") {
            g.branch = if b == "(detached)" { "no branch".into() } else { b.to_string() };
        } else if line.starts_with("# branch.upstream ") {
            g.tracked = true;
        } else if let Some(ab) = line.strip_prefix("# branch.ab ") {
            for part in ab.split_whitespace() {
                if let Some(n) = part.strip_prefix('+') {
                    g.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = part.strip_prefix('-') {
                    g.behind = n.parse().unwrap_or(0);
                }
            }
        } else if !line.starts_with('#') && !line.is_empty() {
            g.changed += 1;
        }
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_tracked_branch() {
        let g = parse_status("# branch.oid abc\n# branch.head main\n# branch.upstream origin/main\n# branch.ab +2 -1\n1 .M N... 100644 100644 100644 a b src/x.rs\n? new.txt\n");
        assert_eq!((g.branch.as_str(), g.changed, g.ahead, g.behind, g.tracked), ("main", 2, 2, 1, true));
    }

    #[test]
    fn reads_a_branch_that_was_never_pushed() {
        let g = parse_status("# branch.oid abc\n# branch.head feature/x\n");
        assert!(!g.tracked);
        assert_eq!(g.branch, "feature/x");
    }
}
