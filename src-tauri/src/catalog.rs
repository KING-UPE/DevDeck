//! One description of a project, for every screen that shows one.
//!
//! The desktop named projects after `package.json` and the phone named them
//! after their folder, so the same project had two names. Both read this now.

use crate::db::{Db, Project};
use crate::diagnose::Diagnosis;
use crate::git::GitInfo;
use crate::keys;
use crate::runner::{Ended, Running};
use crate::scan;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Serialize, Clone, Debug)]
pub struct ScriptView {
    pub name: String,
    pub key: String,
    pub command: String,
    /// Start runs this one.
    pub main: bool,
    pub running: bool,
    pub port: Option<u16>,
    /// Unix seconds since it has been running.
    pub started_at: Option<i64>,
    /// How its last run ended, once it has.
    pub ended: Option<Ended>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Problem {
    pub key: String,
    pub script: String,
    #[serde(flatten)]
    pub diagnosis: Diagnosis,
}

#[derive(Serialize, Clone, Debug)]
pub struct ProjectView {
    pub path: String,
    pub name: String,
    /// The folders between the workspace and the project, to tell two projects
    /// called `web` apart.
    pub place: String,
    pub kind: String,
    pub workspace: String,
    pub workspace_name: String,
    /// The project this one is a part of, in a repository with several.
    pub parent: Option<String>,
    pub pinned: bool,
    pub hidden: bool,
    pub visibility: String,
    pub custom_name: Option<String>,
    pub scripts: Vec<ScriptView>,
    pub main: Vec<String>,
    /// The user picked what Start runs.
    pub main_chosen: bool,
    pub running: bool,
    /// What DevDeck is doing before it can start, e.g. installing packages.
    pub busy: Option<String>,
    /// The port Open goes to.
    pub port: Option<u16>,
    /// Made to be looked at. In a project with a website and an API, this is
    /// the part Open should show.
    pub web: bool,
    pub problem: Option<Problem>,
    pub git: Option<GitInfo>,
    pub last_started: i64,
}

fn normal(p: &str) -> String {
    p.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

/// Is `path` inside `folder`, or the folder itself?
pub fn contains(folder: &str, path: &str) -> bool {
    let (f, p) = (normal(folder), normal(path));
    p == f || p.strip_prefix(&f).is_some_and(|rest| rest.starts_with('/'))
}

/// The closest folder of `list` that `path` is in. Closest, so that a
/// workspace inside another one keeps its own projects.
pub fn closest<'a>(path: &str, list: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    list.filter(|w| contains(w, path)).max_by_key(|w| normal(w).len())
}

/// The last part of a path, which is what people call a folder.
pub fn folder_name(path: &str) -> String {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

/// `D:\work\acme\site` in workspace `D:\work` is in `acme`.
fn place(path: &str, workspace: &str) -> String {
    let rest: Vec<&str> = path
        .get(workspace.trim_end_matches(['/', '\\']).len()..)
        .unwrap_or("")
        .split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .collect();
    rest[..rest.len().saturating_sub(1)].join(" / ")
}

pub fn main_of(p: &Project) -> Vec<String> {
    let chosen: Vec<String> = p
        .start_scripts
        .iter()
        .flatten()
        .filter(|s| p.scripts.contains_key(*s))
        .cloned()
        .collect();
    if chosen.is_empty() {
        scan::main_scripts(&p.project_type, &p.scripts)
    } else {
        chosen
    }
}

pub struct Live<'a> {
    pub running: &'a HashMap<String, Running>,
    pub ended: &'a HashMap<String, Ended>,
    pub busy: &'a HashMap<String, String>,
    pub git: &'a HashMap<String, Option<GitInfo>>,
    pub command: &'a dyn Fn(&str) -> Option<String>,
}

/// Every project worth showing, in one consistent order.
pub fn build(db: &Db, live: &Live) -> Vec<ProjectView> {
    let workspaces = db.workspaces().unwrap_or_default();
    let mut out: Vec<ProjectView> = db
        .projects()
        .unwrap_or_default()
        .into_iter()
        .filter(|p| !p.scripts.is_empty())
        .filter_map(|p| {
            // A project outside every workspace belongs to one that was removed.
            let ws = closest(&p.path, workspaces.iter().map(String::as_str))?.to_string();
            Some(view(p, ws, live))
        })
        .collect();

    // A part belongs to the closest project around it, if that one is shown.
    let shown: Vec<String> = out.iter().filter(|p| !p.hidden).map(|p| p.path.clone()).collect();
    for p in &mut out {
        p.parent = closest(&p.path, shown.iter().filter(|o| **o != p.path).map(String::as_str))
            .filter(|parent| normal(parent) != normal(&p.workspace))
            .map(String::from);
    }
    out.sort_by_key(|p| (p.name.to_lowercase(), p.path.to_lowercase()));
    out
}

fn view(p: Project, workspace: String, live: &Live) -> ProjectView {
    let main = main_of(&p);
    let script = |name: &str, command: String| {
        let key = keys::join(&p.path, name);
        let run = live.running.get(&key);
        ScriptView {
            main: main.iter().any(|m| m == name),
            running: run.is_some(),
            port: run.and_then(|r| r.port),
            started_at: run.map(|r| r.started),
            ended: live.ended.get(&key).cloned(),
            name: name.to_string(),
            command,
            key,
        }
    };

    let mut scripts: Vec<ScriptView> = p.scripts.iter().map(|(n, c)| script(n, c.clone())).collect();
    // A typed command is not one of the project's scripts, but while it runs,
    // or right after it failed, it has to be somewhere.
    let mut typed: Vec<&str> = live
        .running
        .keys()
        .chain(live.ended.iter().filter(|(_, e)| e.problem.is_some()).map(|(k, _)| k))
        .filter(|k| keys::path_of(k) == p.path)
        .map(|k| keys::split(k).1)
        .filter(|s| !p.scripts.contains_key(*s))
        .collect();
    typed.sort();
    typed.dedup();
    for name in typed {
        let command = (live.command)(&keys::join(&p.path, name)).unwrap_or_default();
        scripts.push(script(name, command));
    }
    // Start's own scripts first and in the order they are started.
    scripts.sort_by_key(|s| {
        (main.iter().position(|m| *m == s.name).unwrap_or(usize::MAX), !s.running, s.name.to_lowercase())
    });

    let port = scripts.iter().find_map(|s| s.port);
    let problem = scripts
        .iter()
        .filter(|s| !s.running)
        .filter_map(|s| {
            let e = s.ended.as_ref()?;
            let d = e.problem.clone()?;
            Some((e.at, Problem { key: s.key.clone(), script: s.name.clone(), diagnosis: d }))
        })
        .max_by_key(|(at, _)| *at)
        .map(|(_, p)| p);

    ProjectView {
        name: p.custom_name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| folder_name(&p.path)),
        place: place(&p.path, &workspace),
        web: scan::is_web(&p.project_type),
        kind: p.project_type,
        workspace_name: folder_name(&workspace),
        workspace,
        parent: None,
        pinned: p.pinned,
        hidden: p.hidden,
        visibility: p.visibility,
        custom_name: p.custom_name,
        running: scripts.iter().any(|s| s.running),
        main_chosen: p.start_scripts.is_some(),
        busy: live.busy.get(&p.path).cloned(),
        git: live.git.get(&p.path).cloned().flatten(),
        last_started: p.last_started,
        path: p.path,
        port,
        problem,
        scripts,
        main,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::Found;

    fn found(path: &str, scripts: &[&str]) -> Found {
        Found {
            path: path.into(),
            kind: "Node.js".into(),
            scripts: scripts.iter().map(|s| (s.to_string(), format!("npm run {s}"))).collect(),
        }
    }

    fn views(db: &Db, running: &[(&str, Option<u16>)]) -> Vec<ProjectView> {
        let running = running
            .iter()
            .map(|(k, port)| (k.to_string(), Running { pid: 1, started: 5, port: *port }))
            .collect();
        build(db, &Live {
            running: &running,
            ended: &HashMap::new(),
            busy: &HashMap::new(),
            git: &HashMap::new(),
            command: &|_| Some("typed".into()),
        })
    }

    #[test]
    fn a_project_belongs_to_the_closest_workspace() {
        let ws = ["D:/code", "D:/code/clients", "D:/unrelated"];
        let near = |p| closest(p, ws.iter().copied());
        assert_eq!(near("D:/code/clients/acme"), Some("D:/code/clients"));
        assert_eq!(near("D:/code/sideproject"), Some("D:/code"));
        assert_eq!(near("E:/elsewhere"), None);
        assert_eq!(near(r"d:\CODE\clientsOld\x"), Some("D:/code"), "a shared prefix is not a parent");
    }

    #[test]
    fn projects_of_a_removed_workspace_are_gone() {
        let mut db = Db::open_in_memory().unwrap();
        db.add_workspace("D:/w").unwrap();
        db.save_scanned("D:/w", &[found("D:/w/a", &["dev"])]).unwrap();
        assert_eq!(views(&db, &[]).len(), 1);
        db.remove_workspace("D:/w").unwrap();
        assert!(views(&db, &[]).is_empty());
    }

    #[test]
    fn parts_of_a_repository_know_their_parent() {
        let mut db = Db::open_in_memory().unwrap();
        db.add_workspace(r"D:\w").unwrap();
        db.save_scanned(r"D:\w", &[
            found(r"D:\w\acme\shop", &["dev"]),
            found(r"D:\w\acme\shop\apps\web", &["dev"]),
        ])
        .unwrap();
        let v = views(&db, &[]);
        let web = v.iter().find(|p| p.name == "web").unwrap();
        assert_eq!(web.parent.as_deref(), Some(r"D:\w\acme\shop"));
        let shop = v.iter().find(|p| p.name == "shop").unwrap();
        assert_eq!((shop.parent.as_deref(), shop.place.as_str()), (None, "acme"));
    }

    #[test]
    fn typed_commands_show_while_they_run_and_scripts_with_colons_match() {
        let mut db = Db::open_in_memory().unwrap();
        db.add_workspace(r"D:\w").unwrap();
        db.save_scanned(r"D:\w", &[found(r"D:\w\a", &["dev:web", "build"])]).unwrap();
        let v = views(&db, &[(r"D:\w\a:dev:web", Some(5173)), (r"D:\w\a:$ npm run x:y", None)]);
        let p = &v[0];
        assert_eq!(p.port, Some(5173));
        let on: Vec<&str> = p.scripts.iter().filter(|s| s.running).map(|s| s.name.as_str()).collect();
        assert_eq!(on, ["dev:web", "$ npm run x:y"]);
    }

    #[test]
    fn a_choice_of_start_scripts_wins_until_they_are_gone() {
        let mut db = Db::open_in_memory().unwrap();
        db.add_workspace("D:/w").unwrap();
        db.save_scanned("D:/w", &[found("D:/w/a", &["dev", "worker"])]).unwrap();
        db.set_start_scripts("D:/w/a", &["worker".into()]).unwrap();
        assert_eq!(views(&db, &[])[0].main, ["worker"]);
        db.save_scanned("D:/w", &[found("D:/w/a", &["dev"])]).unwrap();
        assert_eq!(views(&db, &[])[0].main, ["dev"], "kept a script that no longer exists");
    }
}
