//! Finding, installing and opening the programs a project needs.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;

// ---------------------------------------------------------------- lookup

/// Find a program on PATH without starting another program to do it.
pub fn which(name: &str) -> Option<PathBuf> {
    let direct = Path::new(name);
    if direct.components().count() > 1 {
        return direct.is_file().then(|| direct.to_path_buf());
    }
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        if let Some(hit) = in_dir(&dir, name) {
            return Some(hit);
        }
    }
    None
}

fn in_dir(dir: &Path, name: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if Path::new(name).extension().is_some() && dir.join(name).is_file() {
            return Some(dir.join(name));
        }
        // An app alias in WindowsApps is a link that `is_file` cannot follow,
        // so its existence has to be enough.
        ["exe", "cmd", "bat"].iter().map(|e| dir.join(format!("{name}.{e}"))).find(|p| p.symlink_metadata().is_ok())
    }
    #[cfg(not(windows))]
    {
        let p = dir.join(name);
        p.is_file().then_some(p)
    }
}

/// Shell built-ins and the like, which are never on PATH.
const BUILT_IN: &[&str] = &["cd", "echo", "set", "call", "start", "if", "for", "exit", "export", "sh", "cmd", "devdeck"];

/// Can this tool be run right now?
///
/// Repairs this process's PATH as a side effect when the tool turns out to be
/// installed somewhere PATH does not cover, so a script started next finds it.
pub fn available(tool: &str) -> bool {
    let tool = tool.trim().to_lowercase();
    if tool.is_empty() || BUILT_IN.contains(&tool.as_str()) || which(&tool).is_some() {
        return true;
    }
    #[cfg(windows)]
    {
        windows::refresh_path();
        if which(&tool).is_some() {
            return true;
        }
        if let Some(dir) = windows::known_place(&tool) {
            windows::prepend_path(&dir);
            return true;
        }
    }
    false
}

/// The name people use for a tool.
pub fn display_name(tool: &str) -> &str {
    match tool {
        "node" | "npm" | "npx" => "Node.js",
        "php" => "PHP",
        "python" | "python3" | "py" => "Python",
        "composer" => "Composer",
        "docker" => "Docker",
        "git" => "Git",
        "cargo" | "rustc" => "Rust",
        "go" => "Go",
        "ruby" | "bundle" | "gem" => "Ruby",
        "flutter" => "Flutter",
        "java" => "Java",
        "mvn" => "Maven",
        "dotnet" => ".NET",
        "deno" => "Deno",
        "bun" => "Bun",
        "uv" => "uv",
        other => other,
    }
}

/// Is there a tested way to install this from here?
pub fn can_install(tool: &str) -> bool {
    cfg!(windows) && !packages(tool).is_empty()
}

/// Winget packages for a tool, best first.
fn packages(tool: &str) -> &'static [&'static str] {
    match tool {
        "php" => &["PHP.PHP.8.4", "PHP.PHP.8.3"],
        "composer" => &["ApacheFriends.Xampp.8.2"],
        "node" | "npm" | "npx" => &["OpenJS.NodeJS.LTS"],
        "python" | "python3" | "py" => &["Python.Python.3.13", "Python.Python.3.12"],
        "docker" => &["Docker.DockerDesktop"],
        "git" => &["Git.Git"],
        "cargo" | "rustc" => &["Rustlang.Rustup"],
        "go" => &["GoLang.Go"],
        "dotnet" => &["Microsoft.DotNet.SDK.9"],
        "deno" => &["DenoLand.Deno"],
        "bun" => &["Oven-sh.Bun"],
        "uv" => &["astral-sh.uv"],
        "cloudflared" => &["Cloudflare.cloudflared"],
        _ => &[],
    }
}

/// Install a tool. Takes minutes, so never call it on the UI thread.
pub fn install(tool: &str) -> Result<(), String> {
    let tool = tool.trim().to_lowercase();
    if available(&tool) {
        return Ok(());
    }
    let list = packages(&tool);
    if list.is_empty() || !cfg!(windows) {
        return Err(format!(
            "DevDeck cannot install {} on this computer. Install it from its website, then start again.",
            display_name(&tool)
        ));
    }
    #[cfg(windows)]
    {
        windows::install(&tool, list)
    }
    #[cfg(not(windows))]
    unreachable!()
}

#[cfg(windows)]
mod windows {
    use super::*;
    use crate::system::hide_window;

    /// Installers add themselves to PATH in the registry, which a program that
    /// is already running does not see. Read it back.
    pub fn refresh_path() {
        let mut all = vec![std::env::var("PATH").unwrap_or_default()];
        for key in [
            r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
            r"HKCU\Environment",
        ] {
            all.extend(registry_path(key));
        }
        std::env::set_var("PATH", merge(&all));
    }

    pub fn prepend_path(dir: &Path) {
        let all = [dir.to_string_lossy().to_string(), std::env::var("PATH").unwrap_or_default()];
        std::env::set_var("PATH", merge(&all));
    }

    pub fn merge(sources: &[String]) -> String {
        let mut seen = std::collections::HashSet::new();
        sources
            .iter()
            .flat_map(|s| s.split(';'))
            .map(|e| e.trim().trim_matches('"'))
            .filter(|e| !e.is_empty() && seen.insert(e.trim_end_matches('\\').to_lowercase()))
            .collect::<Vec<_>>()
            .join(";")
    }

    fn registry_path(key: &str) -> Option<String> {
        let out = hide_window(&mut Command::new("reg")).args(["query", key, "/v", "Path"]).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let line = text.lines().map(str::trim).find(|l| l.to_lowercase().starts_with("path"))?;
        let after = &line[line.find("REG_")?..];
        Some(expand(after[after.find(char::is_whitespace)?..].trim()))
    }

    /// Replace `%NAME%` with the variable's value, leaving unknown ones alone.
    pub fn expand(raw: &str) -> String {
        let mut out = String::new();
        let mut rest = raw;
        while let Some(start) = rest.find('%') {
            out.push_str(&rest[..start]);
            let after = &rest[start + 1..];
            let Some(end) = after.find('%') else {
                out.push_str(&rest[start..]);
                return out;
            };
            match std::env::var(&after[..end]) {
                Ok(v) => out.push_str(&v),
                Err(_) => out.push_str(&rest[start..start + end + 2]),
            }
            rest = &after[end + 1..];
        }
        out.push_str(rest);
        out
    }

    /// Places these tools live without being on PATH. XAMPP, Laragon and Herd
    /// all ship PHP without exporting it.
    pub fn known_place(tool: &str) -> Option<PathBuf> {
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let roaming = std::env::var("APPDATA").unwrap_or_default();
        let programs = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
        let mut dirs: Vec<String> = vec![
            format!(r"{local}\Microsoft\WinGet\Links"),
            format!(r"{local}\Microsoft\WinGet\Packages"),
        ];
        match tool {
            "php" => dirs.extend([
                r"C:\xampp\php".into(),
                r"C:\laragon\bin\php".into(),
                r"C:\tools\php".into(),
                r"C:\php".into(),
                r"C:\wamp64\bin\php".into(),
                format!(r"{local}\Herd\bin"),
                format!(r"{local}\Programs\Herd\resources\bin"),
            ]),
            "composer" => dirs.extend([
                r"C:\xampp".into(),
                r"C:\ProgramData\ComposerSetup\bin".into(),
                r"C:\laragon\bin\composer".into(),
                format!(r"{roaming}\Composer\vendor\bin"),
                format!(r"{local}\Herd\bin"),
            ]),
            "node" | "npm" | "npx" => dirs.extend([format!(r"{programs}\nodejs"), format!(r"{roaming}\npm")]),
            "cloudflared" => dirs.extend([
                r"C:\Program Files (x86)\cloudflared".into(),
                r"C:\Program Files\cloudflared".into(),
            ]),
            _ => {}
        }
        dirs.iter().find_map(|d| search(Path::new(d), tool, 2))
    }

    /// Look in a folder, its `bin`, and the versioned folders below it.
    fn search(dir: &Path, tool: &str, depth: u32) -> Option<PathBuf> {
        for d in [dir.to_path_buf(), dir.join("bin")] {
            if in_dir(&d, tool).is_some() {
                return Some(d);
            }
        }
        if depth == 0 {
            return None;
        }
        std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .find_map(|p| search(&p, tool, depth - 1))
    }

    fn winget() -> Option<PathBuf> {
        which("winget").or_else(|| {
            let local = std::env::var("LOCALAPPDATA").ok()?;
            let alias = Path::new(&local).join(r"Microsoft\WindowsApps\winget.exe");
            alias.symlink_metadata().is_ok().then_some(alias)
        })
    }

    pub fn install(tool: &str, list: &[&str]) -> Result<(), String> {
        let winget = winget().ok_or(
            "Windows Package Manager was not found. Install \"App Installer\" from the Microsoft Store, then try again.",
        )?;
        // PHP starts only with the Visual C++ runtime present.
        if tool == "php" {
            let _ = run(&winget, "Microsoft.VCRedist.2015+.x64");
        }
        let mut last = String::new();
        for id in list {
            match run(&winget, id) {
                Ok(()) if available(tool) => return Ok(()),
                Ok(()) => last = "It was installed, but Windows cannot find it yet. Restart DevDeck and try again.".into(),
                Err(e) => {
                    let cancelled = e.to_lowercase().contains("cancel");
                    last = e;
                    if cancelled {
                        break;
                    }
                }
            }
        }
        Err(format!("Could not install {}. {last}", display_name(tool)))
    }

    fn run(winget: &Path, id: &str) -> Result<(), String> {
        let out = hide_window(&mut Command::new(winget))
            .args([
                "install", "--id", id, "-e", "--source", "winget", "--silent", "--disable-interactivity",
                "--accept-source-agreements", "--accept-package-agreements",
            ])
            .output()
            .map_err(|e| format!("Windows Package Manager did not start: {e}"))?;
        if out.status.success() {
            return Ok(());
        }
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let low = text.to_lowercase();
        if low.contains("already installed") || low.contains("no applicable upgrade") {
            return Ok(());
        }
        // Winget draws progress bars into its output; keep the last real line.
        Err(text
            .lines()
            .rev()
            .map(|l| l.chars().filter(|c| !c.is_control() && !('\u{2500}'..='\u{259F}').contains(c)).collect::<String>())
            .map(|l| l.trim().to_string())
            .find(|l| l.len() > 3)
            .unwrap_or_else(|| "Windows Package Manager gave no reason.".into()))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn path_entries_are_merged_once() {
            let out = merge(&[r"C:\A;C:\b\".into(), r#"c:\a\;"C:\C";;"#.into()]);
            assert_eq!(out, r"C:\A;C:\b\;C:\C");
        }

        #[test]
        fn placeholders_are_expanded() {
            std::env::set_var("DEVDECK_TEST_DIR", r"C:\x");
            assert_eq!(expand(r"%DEVDECK_TEST_DIR%\bin;%NOT_SET_ANYWHERE%;50%"), r"C:\x\bin;%NOT_SET_ANYWHERE%;50%");
        }
    }
}

// ------------------------------------------------------- editors and agents

#[derive(Serialize, Clone, Debug)]
pub struct Opener {
    pub id: String,
    pub name: String,
    /// "editor" or "agent".
    pub kind: &'static str,
}

/// (id, name, program, kind, extra places to look on Windows)
const OPENERS: &[(&str, &str, &str, &str, &[&str])] = &[
    ("code", "VS Code", "code", "editor", &[r"%LOCALAPPDATA%\Programs\Microsoft VS Code\bin", r"%ProgramFiles%\Microsoft VS Code\bin"]),
    ("cursor", "Cursor", "cursor", "editor", &[r"%LOCALAPPDATA%\Programs\cursor\resources\app\bin"]),
    ("windsurf", "Windsurf", "windsurf", "editor", &[r"%LOCALAPPDATA%\Programs\Windsurf\bin"]),
    ("antigravity-ide", "Antigravity", "antigravity", "editor", &[r"%LOCALAPPDATA%\Programs\Antigravity\bin"]),
    ("zed", "Zed", "zed", "editor", &[r"%LOCALAPPDATA%\Programs\Zed\bin"]),
    ("webstorm", "WebStorm", "webstorm", "editor", &[r"%LOCALAPPDATA%\JetBrains\Toolbox\scripts"]),
    ("phpstorm", "PhpStorm", "phpstorm", "editor", &[r"%LOCALAPPDATA%\JetBrains\Toolbox\scripts"]),
    ("idea", "IntelliJ IDEA", "idea", "editor", &[r"%LOCALAPPDATA%\JetBrains\Toolbox\scripts"]),
    ("pycharm", "PyCharm", "pycharm", "editor", &[r"%LOCALAPPDATA%\JetBrains\Toolbox\scripts"]),
    ("studio", "Android Studio", "studio64", "editor", &[r"%ProgramFiles%\Android\Android Studio\bin"]),
    ("sublime", "Sublime Text", "subl", "editor", &[r"%ProgramFiles%\Sublime Text"]),
    ("claude", "Claude Code", "claude", "agent", &[]),
    ("codex", "Codex", "codex", "agent", &[]),
    ("agy", "Antigravity CLI", "agy", "agent", &[]),
    ("gemini", "Gemini CLI", "gemini", "agent", &[]),
    ("copilot", "Copilot CLI", "copilot", "agent", &[]),
    ("aider", "Aider", "aider", "agent", &[]),
];

fn locate(program: &str, places: &[&str]) -> Option<PathBuf> {
    if let Some(p) = which(program) {
        return Some(p);
    }
    #[cfg(windows)]
    {
        places.iter().find_map(|d| in_dir(Path::new(&windows::expand(d)), program))
    }
    #[cfg(not(windows))]
    {
        let _ = places;
        None
    }
}

/// The editors and agents that are really on this computer.
///
/// The menu used to list eighteen whether or not they were installed, and
/// picking a missing one did nothing at all.
pub fn openers() -> Vec<Opener> {
    OPENERS
        .iter()
        .filter(|(_, _, program, _, places)| locate(program, places).is_some())
        .map(|(id, name, _, kind, _)| Opener { id: id.to_string(), name: name.to_string(), kind })
        .collect()
}

/// Open a project in an editor, an agent, a terminal or the file manager.
pub fn open_with(id: &str, dir: &Path) -> Result<(), String> {
    if !dir.exists() {
        return Err("That folder no longer exists. Rescan to update the list.".into());
    }
    match id {
        "folder" => return crate::system::open_path(dir),
        "terminal" => return crate::system::open_terminal(dir, None),
        _ => {}
    }
    let (_, name, program, kind, places) =
        OPENERS.iter().find(|o| o.0 == id).ok_or_else(|| format!("DevDeck does not know {id}"))?;
    let found = locate(program, places).ok_or_else(|| format!("{name} is not installed on this computer"))?;
    if *kind == "agent" {
        return crate::system::open_terminal(dir, Some(program));
    }
    let mut cmd = Command::new(found);
    cmd.arg(dir).current_dir(if dir.is_dir() { dir } else { dir.parent().unwrap_or(dir) });
    crate::system::hide_window(&mut cmd);
    cmd.spawn().map(|_| ()).map_err(|e| format!("Could not open {name}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_every_machine_has() {
        assert!(which(if cfg!(windows) { "cmd" } else { "sh" }).is_some());
        assert!(which("no-such-tool-anywhere").is_none());
        assert!(available("echo"), "a shell built-in is always there");
    }

    #[test]
    fn an_unknown_editor_is_an_error() {
        assert!(open_with("not-an-editor", &std::env::temp_dir()).is_err());
    }
}
