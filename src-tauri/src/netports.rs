//! Which program is listening on which port, and which project it belongs to.
//!
//! The process list this replaces asked PowerShell for programs named
//! `node.exe`. It missed Python, PHP, Go, Docker and everything on macOS and
//! Linux, and it could not answer the question people have, which is "what is
//! on port 3000".

use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

#[derive(Serialize, Clone, Debug)]
pub struct PortRow {
    pub port: u16,
    pub pid: u32,
    /// Program name without its extension: `node`, `php`, `postgres`.
    pub program: String,
    pub command: String,
    /// What it was told to run, and where: "server.js" in `D:\\old\\shop` says
    /// more than the path to node.
    pub args: String,
    pub folder: Option<String>,
    /// The project it runs in, when that can be worked out.
    pub project: Option<String>,
    /// Started by DevDeck: the process key to stop it with.
    pub key: Option<String>,
    /// "project", "dev" for other development tools, or "system".
    pub group: &'static str,
}

const DEV: &[&str] = &[
    "node", "bun", "deno", "python", "python3", "pythonw", "php", "php-cgi", "ruby", "java", "javaw",
    "go", "cargo", "dotnet", "nginx", "httpd", "apache2", "caddy", "postgres", "mysqld", "mariadbd",
    "mongod", "redis-server", "memurai", "com.docker.backend", "docker-proxy", "wslrelay", "esbuild",
    "workerd", "uvicorn", "gunicorn", "cloudflared", "adb",
];

fn normal(p: &str) -> String {
    p.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

/// The deepest known project that contains `place`.
fn project_at<'a>(place: &str, projects: &'a [(String, String)]) -> Option<&'a str> {
    let place = normal(place);
    projects
        .iter()
        .filter(|(n, _)| place == *n || place.starts_with(&format!("{n}/")))
        .max_by_key(|(n, _)| n.len())
        .map(|(_, original)| original.as_str())
}

/// Programs waiting for connections. The system's table also holds every
/// connection that is open or closing: a port that was freed a second ago is
/// still in it, and so is each request a program makes to somewhere else.
fn listening() -> Vec<listeners::Listener> {
    let all = listeners::get_all().unwrap_or_default();
    all.into_iter()
        .filter(|l| l.protocol == listeners::Protocol::TCP && l.state == listeners::SocketState::Listen)
        .filter(|l| l.socket.port() != 0)
        .collect()
}

/// The programs listening and the ones that started them, up to eight back.
fn families(sys: &System, listeners: &[listeners::Listener]) -> Vec<Pid> {
    let mut out: HashSet<Pid> = HashSet::new();
    for l in listeners {
        let mut at = Some(Pid::from_u32(l.process.pid));
        for _ in 0..8 {
            let Some(p) = at.filter(|p| out.insert(*p)) else { break };
            at = sys.process(p).and_then(|p| p.parent());
        }
    }
    out.into_iter().collect()
}

/// List every listening port. `ours` maps the pid DevDeck started to its key.
pub fn list(project_paths: &[String], ours: &HashMap<u32, String>) -> Vec<PortRow> {
    let projects: Vec<(String, String)> =
        project_paths.iter().map(|p| (normal(p), p.clone())).collect();
    let listeners = listening();

    // Who started whom first, for everything. Reading a program's folder and
    // command is slow, so that is only for the ones on the list.
    let Ok(mut sys) = System::new() else { return Vec::new() };
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let pids = families(&sys, &listeners);
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&pids),
        false,
        ProcessRefreshKind::nothing()
            .with_cwd(UpdateKind::Always)
            .with_cmd(UpdateKind::Always),
    );

    // One program usually listens on IPv4 and IPv6; that is one row, not two.
    let mut rows: BTreeMap<(u16, u32), PortRow> = BTreeMap::new();
    for l in listeners {
        let port = l.socket.port();
        let pid = l.process.pid;
        if pid == std::process::id() || rows.contains_key(&(port, pid)) {
            continue;
        }
        let name = l.process.name.trim_end_matches(".exe").to_string();
        let words: Vec<String> = sys
            .process(Pid::from_u32(pid))
            .map(|p| p.cmd().iter().map(|a| a.to_string_lossy().to_string()).collect())
            .unwrap_or_default();
        let (command, args) = (words.join(" "), words.get(1..).unwrap_or_default().join(" "));
        let folder = sys
            .process(Pid::from_u32(pid))
            .and_then(|p| p.cwd())
            .map(|c| c.to_string_lossy().trim_end_matches(['/', '\\']).to_string());

        // Walk up the family tree: the server is a grandchild of the shell
        // DevDeck started, and a tool launched from a project keeps its folder.
        let (mut key, mut project) = (None, None);
        let mut at = Some(Pid::from_u32(pid));
        for _ in 0..8 {
            let Some(p) = at else { break };
            if let Some(k) = ours.get(&p.as_u32()) {
                key = Some(k.clone());
                project = Some(crate::keys::path_of(k).to_string());
                break;
            }
            let Some(proc_) = sys.process(p) else { break };
            if project.is_none() {
                project = proc_
                    .cwd()
                    .and_then(|c| project_at(&c.to_string_lossy(), &projects))
                    .or_else(|| {
                        proc_.cmd().iter().find_map(|a| project_at(&a.to_string_lossy(), &projects))
                    })
                    .map(String::from);
            }
            at = proc_.parent();
        }

        let is_dev = DEV.contains(&name.to_lowercase().as_str());
        // An editor opened on a project folder listens too, but it is not the
        // project's server.
        let editor = ["code", "cursor", "windsurf", "zed", "idea64", "webstorm64", "claude", "devdeck"]
            .contains(&name.to_lowercase().as_str());
        let group = if key.is_some() || (project.is_some() && !editor) {
            "project"
        } else if is_dev {
            "dev"
        } else {
            "system"
        };
        rows.insert((port, pid), PortRow { port, pid, program: name, command, args, folder, project, key, group });
    }
    rows.into_values().collect()
}

/// The ports each of our own scripts is listening on, for the servers that
/// never print an address.
pub fn of_ours(ours: &HashMap<u32, String>) -> HashMap<String, Vec<u16>> {
    let mut out: HashMap<String, Vec<u16>> = HashMap::new();
    let listeners = listening();
    let Ok(mut sys) = System::new() else { return out };
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    for l in listeners {
        let mut at = Some(Pid::from_u32(l.process.pid));
        for _ in 0..8 {
            let Some(p) = at else { break };
            if let Some(key) = ours.get(&p.as_u32()) {
                out.entry(key.clone()).or_default().push(l.socket.port());
                break;
            }
            at = sys.process(p).and_then(|p| p.parent());
        }
    }
    out
}

/// The program holding one port, if any.
pub fn holder(port: u16) -> Option<(u32, String)> {
    listening().into_iter().find(|l| l.socket.port() == port).map(|l| {
        (l.process.pid, l.process.name.trim_end_matches(".exe").to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_deepest_project_wins() {
        let projects = vec![
            (normal(r"D:\work\shop"), r"D:\work\shop".to_string()),
            (normal(r"D:\work\shop\apps\web"), r"D:\work\shop\apps\web".to_string()),
        ];
        assert_eq!(project_at(r"d:/work/shop/apps/web/node_modules/vite", &projects), Some(r"D:\work\shop\apps\web"));
        assert_eq!(project_at(r"D:\work\shop\packages", &projects), Some(r"D:\work\shop"));
        assert_eq!(project_at(r"D:\work\shopping", &projects), None);
    }

    #[test]
    fn finds_a_port_this_test_opened() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let (pid, _) = holder(port).expect("the port was not found");
        assert_eq!(pid, std::process::id());
    }

    #[test]
    fn a_connection_is_not_a_listener() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let out = std::net::TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let (_in, _) = l.accept().unwrap();
        let from = out.local_addr().unwrap().port();
        assert!(holder(from).is_none(), "the calling end was taken for a server");
        let port = l.local_addr().unwrap().port();
        drop((l, _in, out));
        assert!(holder(port).is_none(), "a closing connection still counted as the port being taken");
    }
}
