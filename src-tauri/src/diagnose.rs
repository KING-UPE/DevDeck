//! Turning a failed script into one sentence and, where there is one, a fix.
//!
//! A dev server that dies prints forty lines of stack trace around one fact.
//! The facts are few and they repeat: the port is taken, the packages are not
//! installed, the database is not running. This reads the tail of the output
//! for them so the screen can say which it was and offer the way out.

use regex::Regex;
use serde::Serialize;
use std::sync::OnceLock;

/// What the button does. Applied by [`crate::apply_fix`].
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Fix {
    /// Stop whatever holds the port, then start again.
    FreePort { port: u16 },
    /// Run this command first, then start again.
    RunFirst { command: String },
    /// Install a missing tool on this computer.
    InstallTool { tool: String },
    /// Copy the example env file to `.env`, then start again.
    CreateEnv,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Diagnosis {
    pub title: String,
    pub detail: String,
    pub fix: Option<Fix>,
    /// What the fix button says. Empty when there is no fix.
    pub fix_label: String,
}

impl Diagnosis {
    /// A failure with nothing to press.
    pub fn plain(title: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::new(title, detail)
    }
    fn new(title: impl Into<String>, detail: impl Into<String>) -> Self {
        Diagnosis { title: title.into(), detail: detail.into(), fix: None, fix_label: String::new() }
    }
    fn with(mut self, label: &str, fix: Fix) -> Self {
        self.fix = Some(fix);
        self.fix_label = label.into();
        self
    }
}

/// What the diagnosis may assume about the project.
#[derive(Default)]
pub struct Context {
    /// The command that installs this project's packages, when it has any.
    pub install: Option<String>,
    pub has_requirements: bool,
    pub python: String,
    /// The example a missing `.env` can be made from. None once there is one.
    pub env_example: Option<&'static str>,
}

/// Read what [`explain`] needs to know from the project's folder.
pub fn context(dir: &std::path::Path) -> Context {
    let install = if dir.join("package.json").is_file() {
        Some(format!("{} install", crate::scan::package_manager(dir)))
    } else if dir.join("composer.json").is_file() {
        Some("composer install".into())
    } else {
        None
    };
    Context {
        install,
        has_requirements: dir.join("requirements.txt").is_file(),
        python: crate::scan::python(dir),
        env_example: crate::health::example_file(dir).filter(|_| !dir.join(".env").exists()),
    }
}

macro_rules! re {
    ($name:ident, $pattern:expr) => {
        fn $name() -> &'static Regex {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| Regex::new($pattern).unwrap())
        }
    };
}

re!(port_taken, r"(?i)EADDRINUSE|address already in use|port \d+ is (already )?in use|port \d+ is already|Only one usage of each socket address|Failed to listen on");
re!(port_number, r"(?i)(?:port:? |:)(\d{2,5})\b");
re!(not_found_windows, r#"'"?([^'"]+)"?' is not recognized as an internal or external command"#);
re!(not_found_unix, r"(?:sh|bash|zsh)?:?(?: line)?(?: ?\d+)?:? ?([\w.\-/]+): (?:command )?not found");
re!(node_module, r#"(?:Cannot find (?:module|package)|Can't resolve|Failed to resolve import) ['"]([^'"]+)['"]"#);
re!(python_module, r#"(?:ModuleNotFoundError|ImportError): No module named ['"]([^'"]+)['"]"#);
re!(refused, r"(?i)ECONNREFUSED [^\s]*:(\d{2,5})|connection to server at .*port (\d+) failed|Can't reach database server at [^\s]*:(\d+)|\[2002\]");
re!(missing_script, r#"(?i)missing script:? "?([^"\s]+)|Command "([^"]+)" not found|ERR_PNPM_NO_SCRIPT"#);
re!(missing_env, r"(?i)missing (?:required )?env(?:ironment)?(?: variables?)?:? ?([A-Z][A-Z0-9_]{2,})|environment variable (?:not found: |')?([A-Z][A-Z0-9_]{2,})");
re!(env_file, r"(?i)(?:no such file|not found|unable to read|cannot (?:find|open|read)|could not (?:find|open|read)|ENOENT|FileNotFoundError).*\.env\b(?:[^.\w]|$)|\.env(?:[^.\w].*)?(?:is missing|does not exist|not found|no such file)");
re!(node_version, r"(?i)(You are using Node\.js [^\n]+|Unsupported engine[^\n]*|requires (?:a )?Node(?:\.js)? (?:version )?[^\n]+|The engine .node. is incompatible[^\n]*)");
re!(noise, r"^(npm (ERR!|error)|\s*at |\s*$|>|ELIFECYCLE|error Command failed|info Visit|\s*\^+\s*$|Node\.js v\d)");

/// The service people mean by a well-known port.
fn service(port: u16) -> Option<&'static str> {
    Some(match port {
        5432 => "PostgreSQL",
        3306 => "MySQL",
        6379 => "Redis",
        27017 => "MongoDB",
        1433 => "SQL Server",
        5672 => "RabbitMQ",
        9200 => "Elasticsearch",
        _ => return None,
    })
}

/// What to say, and offer, when a program is not there.
pub fn missing_tool(tool: &str, cx: &Context) -> Diagnosis {
    let base = tool.rsplit(['/', '\\']).next().unwrap_or(tool).to_lowercase();
    let name = crate::tools::display_name(&base).to_string();
    if crate::tools::can_install(&base) {
        return Diagnosis::new(format!("{name} is not installed on this computer"), "This project needs it to run.")
            .with("Install it", Fix::InstallTool { tool: base });
    }
    if ["pnpm", "yarn"].contains(&base.as_str()) {
        return Diagnosis::new(format!("{base} is not installed on this computer"), "This project uses it to manage its packages.")
            .with("Install and start", Fix::RunFirst { command: format!("npm install -g {base}") });
    }
    // A tool people install by name is the computer's business. Anything else,
    // such as `vite`, lives in node_modules and is missing with it.
    if name != base || ["mvn", "gradle", "uv", "poetry"].contains(&base.as_str()) {
        return Diagnosis::new(format!("{name} is not installed on this computer"), "Install it from its website, then start again.");
    }
    match &cx.install {
        Some(i) => Diagnosis::new(format!("{tool} was not found"), "It comes with the project's packages, which look incomplete.")
            .with("Install and start", Fix::RunFirst { command: i.clone() }),
        None => Diagnosis::new(format!("{tool} was not found"), "It is not installed, or not on this computer's PATH."),
    }
}

/// Explain why a script stopped. `lines` is the tail of its output.
pub fn explain(code: Option<i32>, lines: &[String], cx: &Context) -> Diagnosis {
    let clean: Vec<String> = lines.iter().map(|l| crate::ports::strip_ansi(l)).collect();
    // Newest first: the last failure is the one that ended the process.
    let find = |re: &Regex| clean.iter().rev().find(|l| re.is_match(l));

    if let Some(line) = find(port_taken()) {
        // Some tools name the port on the line after the one that says EADDRINUSE.
        let port = clean
            .iter()
            .rev()
            .filter(|l| port_taken().is_match(l) || l.trim_start().starts_with("port:"))
            .chain(std::iter::once(line))
            .find_map(|l| {
                port_number().captures_iter(l).last().and_then(|c| c[1].parse::<u16>().ok())
            });
        return match port {
            Some(p) => Diagnosis::new(
                format!("Port {p} is already taken"),
                "Another program is using it, often an earlier run of the same project.",
            )
            .with("Free it and start", Fix::FreePort { port: p }),
            None => Diagnosis::new(
                "Its port is already taken",
                "Another program is using it. Open Ports to see which one.",
            ),
        };
    }

    if clean.iter().any(|l| {
        l.contains("Cannot connect to the Docker daemon")
            || l.contains("error during connect")
            || l.contains("dockerDesktopLinuxEngine")
    }) {
        return Diagnosis::new("Docker is not running", "Open Docker Desktop, wait until it is ready, then start again.");
    }

    if clean.iter().any(|l| l.contains("No connected devices") || l.contains("No supported devices connected")) {
        return Diagnosis::new("No phone or emulator is connected", "Plug in a phone with USB debugging on, or start an emulator, then try again.");
    }

    if let Some(c) = clean.iter().rev().find_map(|l| python_module().captures(l)) {
        let d = Diagnosis::new(
            format!("The Python package {} is missing", &c[1]),
            "It is not installed in the environment this project runs in.",
        );
        return if cx.has_requirements {
            d.with("Install and start", Fix::RunFirst {
                command: format!("{} -m pip install -r requirements.txt", cx.python),
            })
        } else {
            d
        };
    }

    if clean.iter().any(|l| l.contains("@prisma/client did not initialize")) {
        return Diagnosis::new("The Prisma client has not been generated", "Prisma writes its client from your schema, and that has not happened yet here.")
            .with("Generate and start", Fix::RunFirst { command: "npx prisma generate".into() });
    }

    if clean.iter().any(|l| l.contains("vendor/autoload.php")) {
        return Diagnosis::new("The PHP packages are not installed", "There is no vendor folder yet.")
            .with("Install and start", Fix::RunFirst { command: "composer install".into() });
    }

    if let Some(c) = clean.iter().rev().find_map(|l| node_module().captures(l)) {
        let name = c[1].to_string();
        // A relative path is a mistake in the code, which installing cannot fix.
        if !name.starts_with('.') && !name.starts_with('/') && !name.contains(":\\") && !name.starts_with("@/") {
            let d = Diagnosis::new(
                format!("The package {name} is missing"),
                "The project uses it, but it is not installed here.",
            );
            return match &cx.install {
                Some(i) => d.with("Install and start", Fix::RunFirst { command: i.clone() }),
                None => d,
            };
        }
        return Diagnosis::new(format!("Cannot find {name}"), "A file the project imports does not exist at that path.");
    }

    let tool = clean
        .iter()
        .rev()
        .find_map(|l| not_found_windows().captures(l).or_else(|| not_found_unix().captures(l)))
        .map(|c| c[1].to_string());
    if let Some(tool) = tool {
        return missing_tool(&tool, cx);
    }

    if let Some(c) = clean.iter().rev().find_map(|l| refused().captures(l)) {
        let port = (1..=3).find_map(|i| c.get(i)).and_then(|m| m.as_str().parse::<u16>().ok()).or(
            // PDO reports a refused MySQL connection without its port.
            if c[0].contains("2002") { Some(3306) } else { None },
        );
        return match port.map(|p| (p, service(p))) {
            Some((_, Some(name))) => Diagnosis::new(
                format!("{name} is not running"),
                "The project tried to reach its database and nothing answered. Start it, then start this again.",
            ),
            Some((p, None)) => Diagnosis::new(
                format!("Nothing answered on port {p}"),
                "The project needs another service that is not running yet.",
            ),
            None => Diagnosis::new("A service it needs did not answer", "Check that the database or API it uses is running."),
        };
    }

    let missing = clean.iter().rev().find_map(|l| missing_env().captures(l));
    if let Some(c) = &missing {
        let name = c.get(1).or_else(|| c.get(2)).map(|m| m.as_str()).unwrap_or("A value");
        if cx.env_example.is_none() {
            return Diagnosis::new(format!("{name} is not set"), "Add it to the project's .env file, then start again.");
        }
    }
    if missing.is_some() || find(env_file()).is_some() {
        return match cx.env_example {
            Some(example) => Diagnosis::new("There is no .env file", format!("The project keeps its settings there. {example} shows what it expects."))
                .with("Create it and start", Fix::CreateEnv),
            None => Diagnosis::new("The .env file is missing", "The project keeps its settings there. Ask whoever made it for one."),
        };
    }

    if let Some(c) = clean.iter().rev().find_map(|l| node_version().captures(l)) {
        return Diagnosis::new("This project needs a different Node.js version", c[1].trim().to_string());
    }

    if find(missing_script()).is_some() {
        return Diagnosis::new("That script is no longer in the project", "It was renamed or removed. Rescan to refresh the list.");
    }

    if clean.iter().any(|l| l.contains("heap out of memory")) {
        return Diagnosis::new("It ran out of memory", "Node.js hit its memory limit. Close other programs, or raise --max-old-space-size.");
    }

    // Nothing recognised, so quote the most telling line instead of guessing.
    let quote = clean
        .iter()
        .rev()
        .find(|l| !noise().is_match(l) && l.to_lowercase().contains("error"))
        .or_else(|| clean.iter().rev().find(|l| !noise().is_match(l)))
        .map(|l| l.trim().chars().take(200).collect::<String>())
        .unwrap_or_else(|| "It printed nothing before it stopped.".into());
    match code {
        Some(c) => Diagnosis::new(format!("Stopped with an error (code {c})"), quote),
        None => Diagnosis::new("Stopped unexpectedly", quote),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node() -> Context {
        Context { install: Some("pnpm install".into()), python: "python".into(), ..Default::default() }
    }
    fn run(text: &str) -> Diagnosis {
        explain(Some(1), &text.lines().map(String::from).collect::<Vec<_>>(), &node())
    }

    #[test]
    fn names_the_port_that_is_taken() {
        for text in [
            "Error: listen EADDRINUSE: address already in use :::3000\n    at Server.setupListenHandle",
            "Error: listen EADDRINUSE: address already in use 127.0.0.1:3000",
            "Error: Port 3000 is already in use",
            "Failed to listen on localhost:3000 (reason: Address already in use)",
            "  code: 'EADDRINUSE',\n  errno: -4091,\n  port: 3000\n}\n\nNode.js v24.1.0",
        ] {
            let d = run(text);
            assert_eq!(d.fix, Some(Fix::FreePort { port: 3000 }), "{text}\n{d:?}");
            assert_eq!(d.title, "Port 3000 is already taken");
        }
    }

    #[test]
    fn a_missing_package_is_installed_with_the_projects_own_manager() {
        for text in [
            "'vite' is not recognized as an internal or external command,\noperable program or batch file.",
            "sh: 1: vite: not found",
            "sh: vite: command not found",
            "Error: Cannot find module 'express'\nRequire stack:",
            "Module not found: Can't resolve 'framer-motion'",
        ] {
            let d = run(text);
            assert_eq!(d.fix, Some(Fix::RunFirst { command: "pnpm install".into() }), "{text}\n{d:?}");
        }
    }

    #[test]
    fn a_wrong_import_path_is_not_blamed_on_packages() {
        let d = run("Error: Cannot find module './config/db'");
        assert!(d.fix.is_none());
        assert_eq!(d.title, "Cannot find ./config/db");
    }

    #[test]
    fn a_missing_tool_is_offered_for_install() {
        // The one-click install is winget's, so only Windows gets the button.
        // Every platform still names the tool rather than echoing the shell.
        let d = run("'php' is not recognized as an internal or external command,");
        assert_eq!(d.title, "PHP is not installed on this computer");
        let offered = if cfg!(windows) { Some(Fix::InstallTool { tool: "php".into() }) } else { None };
        assert_eq!(d.fix, offered);

        // pnpm comes from npm, which is there whatever the platform.
        let d = run("'pnpm' is not recognized as an internal or external command,");
        assert_eq!(d.fix, Some(Fix::RunFirst { command: "npm install -g pnpm".into() }));
    }

    #[test]
    fn names_the_database_that_is_down() {
        assert_eq!(run("Error: connect ECONNREFUSED 127.0.0.1:5432").title, "PostgreSQL is not running");
        assert_eq!(run("SQLSTATE[HY000] [2002] No connection could be made").title, "MySQL is not running");
        assert_eq!(run("Error: connect ECONNREFUSED ::1:4000").title, "Nothing answered on port 4000");
    }

    #[test]
    fn python_packages_come_from_requirements() {
        let cx = Context { has_requirements: true, python: r".venv\Scripts\python".into(), ..Default::default() };
        let d = explain(Some(1), &["ModuleNotFoundError: No module named 'flask'".into()], &cx);
        assert_eq!(d.fix, Some(Fix::RunFirst {
            command: r".venv\Scripts\python -m pip install -r requirements.txt".into()
        }));
    }

    #[test]
    fn an_unknown_failure_quotes_the_useful_line() {
        let d = run("building\nTypeError: x is not a function\n    at main (index.js:3:1)\n\nNode.js v24.1.0");
        assert_eq!(d.title, "Stopped with an error (code 1)");
        assert_eq!(d.detail, "TypeError: x is not a function");
        assert!(d.fix.is_none());
    }

    #[test]
    fn colour_codes_do_not_hide_the_cause() {
        let d = run("\x1b[31mError\x1b[39m: listen \x1b[1mEADDRINUSE\x1b[22m: address already in use :::5173");
        assert_eq!(d.fix, Some(Fix::FreePort { port: 5173 }));
    }

    #[test]
    fn silence_is_still_an_answer() {
        assert_eq!(explain(None, &[], &node()).title, "Stopped unexpectedly");
    }

    #[test]
    fn a_missing_env_file_is_made_from_the_example() {
        let cx = || Context { env_example: Some(".env.example"), ..node() };
        for line in [
            r"Error: ENOENT: no such file or directory, open 'W:\Work\menu\.env'",
            "FileNotFoundError: [Errno 2] No such file or directory: '.env'",
            "file_get_contents(/srv/app/.env): Failed to open stream: No such file or directory",
            "Missing required environment variable: DATABASE_URL",
        ] {
            let d = explain(Some(1), &[line.to_string()], &cx());
            assert_eq!(d.fix, Some(Fix::CreateEnv), "{line}: {d:?}");
        }
        // Without an example there is nothing to copy, so nothing to press.
        let d = explain(Some(1), &["Error: ENOENT: no such file or directory, open '/x/.env'".into()], &node());
        assert_eq!((d.title.as_str(), d.fix), ("The .env file is missing", None));
        // Not every file with those letters in it is that file.
        let d = explain(Some(1), &["Error: ENOENT: no such file or directory, open '/x/.env.ts'".into()], &cx());
        assert_eq!(d.fix, None, "{d:?}");
    }
}
