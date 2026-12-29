//! Is this project ready to run?
//!
//! Looks for the usual reasons a project that worked last month does not start
//! today, before anyone presses anything. Reading only: DevDeck used to copy
//! `.env.example` and create a database file the moment a project was clicked,
//! which is not something a click on a list should do to a repository.

use crate::{scan, tools};
use serde::Serialize;
use std::fs;
use std::path::Path;
use std::time::SystemTime;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Check {
    pub id: &'static str,
    pub title: String,
    pub detail: String,
    /// The action behind the button: `install`, `create_env`, `open_env`,
    /// `install_tool:<name>`. Empty when there is nothing to press.
    pub action: String,
    pub action_label: String,
}

fn check(id: &'static str, title: impl Into<String>, detail: impl Into<String>, action: impl Into<String>, label: &str) -> Check {
    Check { id, title: title.into(), detail: detail.into(), action: action.into(), action_label: label.into() }
}

const EXAMPLES: &[&str] = &[".env.example", ".env.sample", ".env.dist", "env.example"];
const ENV_FILES: &[&str] = &[".env", ".env.local", ".env.development", ".env.development.local"];

fn modified(p: &Path) -> Option<SystemTime> {
    fs::metadata(p).ok()?.modified().ok()
}

/// Every key an env file sets, with or without a value.
fn env_keys(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.trim_start_matches("export ").split_once('='))
        .map(|(k, _)| k.trim().to_string())
        .filter(|k| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .collect()
}

pub fn example_file(dir: &Path) -> Option<&'static str> {
    EXAMPLES.iter().copied().find(|f| dir.join(f).is_file())
}

/// Create `.env` from the example. Never replaces an existing one.
pub fn create_env(dir: &Path) -> Result<(), String> {
    let example = example_file(dir).ok_or("This project has no example env file")?;
    let target = dir.join(".env");
    if target.exists() {
        return Err(".env already exists".into());
    }
    fs::copy(dir.join(example), target).map(|_| ()).map_err(|e| format!("Could not create .env: {e}"))
}

pub fn checks(dir: &Path, scripts: &std::collections::HashMap<String, String>, main: &[String]) -> Vec<Check> {
    let mut out = Vec::new();

    // The tool each start command begins with, and `node` behind the package
    // managers, which are useless without it.
    let mut needed: Vec<String> = main
        .iter()
        .filter_map(|m| scripts.get(m))
        .filter_map(|c| c.split_whitespace().next())
        .map(|t| t.trim_matches('"').to_lowercase())
        .filter(|t| !t.contains(['\\', '/']))
        .collect();
    needed.sort();
    needed.dedup();
    for tool in needed {
        if tools::available(&tool) {
            continue;
        }
        let name = tools::display_name(&tool);
        let (action, label) = if tools::can_install(&tool) {
            (format!("install_tool:{tool}"), "Install")
        } else {
            (String::new(), "")
        };
        out.push(check("tool", format!("{name} is not installed"), "This project needs it to start.", action, label));
    }

    if let Some((_, cmd)) = scan::missing_packages(dir) {
        out.push(check("packages", "Packages are not installed yet", format!("Start will run {cmd} first."), "install", "Install now"));
    } else if stale_packages(dir) {
        out.push(check(
            "stale",
            "Packages may be out of date",
            "The lockfile changed after the last install, usually after pulling someone's work.",
            "install",
            "Install now",
        ));
    }

    if let Some(example) = example_file(dir) {
        let present: Vec<String> = ENV_FILES
            .iter()
            .filter_map(|f| fs::read_to_string(dir.join(f)).ok())
            .flat_map(|t| env_keys(&t))
            .collect();
        let any = ENV_FILES.iter().any(|f| dir.join(f).is_file());
        if !any {
            out.push(check("env", "There is no .env file", format!("{example} shows what the project expects."), "create_env", "Create it"));
        } else {
            let wanted = env_keys(&fs::read_to_string(dir.join(example)).unwrap_or_default());
            let missing: Vec<String> = wanted.into_iter().filter(|k| !present.contains(k)).collect();
            if !missing.is_empty() {
                let shown = missing.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
                let more = missing.len().saturating_sub(3);
                let n = missing.len();
                out.push(check(
                    "env_keys",
                    if n == 1 { "1 setting is missing from .env".to_string() } else { format!("{n} settings are missing from .env") },
                    if more > 0 { format!("{shown} and {more} more are in {example}.") } else { format!("{shown} in {example}.") },
                    "open_env",
                    "Open .env",
                ));
            }
        }
    }
    out
}

/// Did the lockfile change since packages were last installed?
fn stale_packages(dir: &Path) -> bool {
    // Each manager leaves a file it rewrites on every install.
    for (lock, marker) in [
        ("package-lock.json", "node_modules/.package-lock.json"),
        ("pnpm-lock.yaml", "node_modules/.modules.yaml"),
        ("yarn.lock", "node_modules/.yarn-integrity"),
        ("composer.lock", "vendor/composer/installed.json"),
    ] {
        if let (Some(l), Some(m)) = (modified(&dir.join(lock)), modified(&dir.join(marker))) {
            // An install writes both within moments of each other, in either
            // order, so only a real gap counts.
            if l.duration_since(m).is_ok_and(|d| d.as_secs() > 120) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("devdeck-health-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn looking_never_writes() {
        let d = dir("readonly");
        fs::write(d.join(".env.example"), "A=1").unwrap();
        let found = checks(&d, &HashMap::new(), &[]);
        assert_eq!(found[0].id, "env");
        assert!(!d.join(".env").exists(), "a check created a file");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn creating_env_never_overwrites() {
        let d = dir("env");
        fs::write(d.join(".env.example"), "A=1").unwrap();
        create_env(&d).unwrap();
        fs::write(d.join(".env"), "A=secret").unwrap();
        assert!(create_env(&d).is_err());
        assert_eq!(fs::read_to_string(d.join(".env")).unwrap(), "A=secret");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn lists_the_settings_that_are_missing() {
        let d = dir("keys");
        fs::write(d.join(".env.example"), "# note\nA=1\nB=\nexport C=3\nD=4\nE=5").unwrap();
        fs::write(d.join(".env"), "A=1").unwrap();
        fs::write(d.join(".env.local"), "B=2").unwrap();
        let found = checks(&d, &HashMap::new(), &[]);
        assert_eq!(found[0].title, "3 settings are missing from .env");
        assert_eq!(found[0].detail, "C, D, E in .env.example.");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_ready_project_has_nothing_to_say() {
        let d = dir("ready");
        fs::write(d.join("package.json"), "{}").unwrap();
        assert!(checks(&d, &HashMap::new(), &[]).is_empty());
        let _ = fs::remove_dir_all(&d);
    }
}
