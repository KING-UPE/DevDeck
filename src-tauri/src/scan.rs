//! Finding projects on disk and working out how each one is run.
//!
//! The scanner answers three questions about a folder: is it a project, what
//! can be run in it, and which of those is the one that means "start". The last
//! one matters most. A list of fifteen npm scripts is a menu; knowing that
//! `pnpm run dev` is the one to press is the thing a person wanted.

use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Found {
    pub path: String,
    pub kind: String,
    pub scripts: HashMap<String, String>,
}

/// Folders that never contain a project worth listing. Build output is here
/// because `dist/index.html` used to be reported as a project of its own.
const SKIP: &[&str] = &[
    "node_modules", "bower_components", "vendor", "target", "dist", "build", "out", "coverage",
    "venv", "env", "__pycache__", "site-packages", "Pods", "DerivedData", "AppData", "Library",
    "$RECYCLE.BIN", "System Volume Information", "Windows", "Program Files", "Program Files (x86)",
];

/// How far below a workspace to look. Deep enough for
/// `workspace/client/repo/apps/web`.
const MAX_DEPTH: u32 = 5;

/// Files that make a folder a project wherever it is.
const STRONG: &[&str] = &[
    "package.json", "Cargo.toml", "go.mod", "manage.py", "composer.json", "artisan", "pom.xml",
    "Gemfile", "pubspec.yaml", "wp-config.php", "deno.json", "settings.gradle",
    "settings.gradle.kts", "docker-compose.yml", "docker-compose.yaml", "compose.yml",
    "compose.yaml",
];

/// Files that only count when the folder is not already inside a project. A
/// loose `index.html` three levels into an app is a template, not a website.
const WEAK: &[&str] = &[
    "index.html", "index.php", "server.php", "main.py", "app.py", "requirements.txt",
    "pyproject.toml",
];

/// Scan a workspace.
pub fn scan(root: &Path) -> Vec<Found> {
    let mut dirs = Vec::new();
    walk(root, 0, false, false, &mut dirs);
    let mut found: Vec<Found> = dirs.iter().filter_map(|d| describe(d)).collect();
    found.sort_by(|a, b| a.path.to_lowercase().cmp(&b.path.to_lowercase()));
    found
}

fn walk(dir: &Path, depth: u32, inside: bool, inside_node: bool, out: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else { return };

    let (mut strong, mut weak, mut node) = (false, false, false);
    let mut subdirs = Vec::new();

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        // A link can point back up the tree, and following it would list the
        // same project over and over until the depth ran out.
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            if name.starts_with('.') || SKIP.contains(&name.as_str()) {
                continue;
            }
            // The Rust half of a Tauri app is part of that app.
            if name == "src-tauri" && inside_node {
                continue;
            }
            subdirs.push(entry.path());
        } else if STRONG.contains(&name.as_str()) {
            strong = true;
            node |= name == "package.json";
        } else if WEAK.contains(&name.as_str()) || name.ends_with(".sln") || name.ends_with(".csproj") {
            weak = true;
        }
    }

    let is_project = strong || (weak && !inside);
    if is_project {
        out.push(dir.to_path_buf());
    }
    // A stray index.html in the workspace folder itself must not turn every
    // project below it into a part of that one page.
    let now_inside = inside || (is_project && (strong || depth > 0));
    for sub in subdirs {
        // `src-tauri` is judged against its own parent, which is this folder.
        if node && sub.file_name().is_some_and(|n| n == "src-tauri") {
            continue;
        }
        walk(&sub, depth + 1, now_inside, node, out);
    }
}

fn read(dir: &Path, file: &str) -> Option<String> {
    fs::read_to_string(dir.join(file)).ok()
}

fn read_json(dir: &Path, file: &str) -> Option<serde_json::Value> {
    let text = read(dir, file)?;
    // Editors on Windows still write a byte order mark, which is not JSON.
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

/// Which package manager a Node project is meant to be used with.
///
/// Read from the project rather than assumed: running `npm install` in a pnpm
/// repository leaves a second lockfile and a broken `node_modules` behind. The
/// lockfile of a monorepo sits at its root, so parents are checked too.
pub fn package_manager(dir: &Path) -> &'static str {
    for d in dir.ancestors().take(5) {
        if let Some(v) = read_json(d, "package.json") {
            if let Some(pm) = v.get("packageManager").and_then(|p| p.as_str()) {
                for known in ["pnpm", "yarn", "bun", "npm"] {
                    if pm.starts_with(known) {
                        return known;
                    }
                }
            }
        }
        for (file, pm) in [
            ("pnpm-lock.yaml", "pnpm"),
            ("yarn.lock", "yarn"),
            ("bun.lock", "bun"),
            ("bun.lockb", "bun"),
            ("package-lock.json", "npm"),
        ] {
            if d.join(file).is_file() {
                return pm;
            }
        }
        if d.join(".git").exists() {
            break;
        }
    }
    "npm"
}

/// npm runs these on its own; nobody starts one by hand.
fn is_lifecycle(name: &str, all: &serde_json::Map<String, serde_json::Value>) -> bool {
    const HOOKS: &[&str] = &[
        "preinstall", "install", "postinstall", "prepare", "prepublish", "prepublishOnly",
        "prepack", "postpack",
    ];
    if HOOKS.contains(&name) {
        return true;
    }
    ["pre", "post"]
        .iter()
        .any(|p| name.strip_prefix(p).is_some_and(|rest| all.contains_key(rest)))
}

fn has_dep(pkg: &serde_json::Value, name: &str) -> bool {
    ["dependencies", "devDependencies"]
        .iter()
        .any(|k| pkg.get(k).and_then(|d| d.get(name)).is_some())
}

fn node_kind(dir: &Path, pkg: &serde_json::Value) -> &'static str {
    if dir.join("src-tauri").is_dir() {
        return "Tauri";
    }
    for (dep, kind) in [
        ("next", "Next.js"),
        ("nuxt", "Nuxt"),
        ("@angular/core", "Angular"),
        ("astro", "Astro"),
        ("@sveltejs/kit", "SvelteKit"),
        ("expo", "Expo"),
        ("react-native", "React Native"),
        ("electron", "Electron"),
        ("@nestjs/core", "NestJS"),
        ("svelte", "Svelte"),
        ("vue", "Vue"),
        ("react", "React"),
        ("vite", "Vite"),
    ] {
        if has_dep(pkg, dep) {
            return kind;
        }
    }
    "Node.js"
}

/// The interpreter a Python project should use: its own environment first.
pub fn python(dir: &Path) -> String {
    if dir.join("uv.lock").is_file() {
        return "uv run python".into();
    }
    if dir.join("poetry.lock").is_file() {
        return "poetry run python".into();
    }
    for env in [".venv", "venv"] {
        if cfg!(windows) && dir.join(env).join("Scripts/python.exe").is_file() {
            return format!(r"{env}\Scripts\python");
        }
        if !cfg!(windows) && dir.join(env).join("bin/python").is_file() {
            return format!("{env}/bin/python");
        }
    }
    if cfg!(windows) { "python".into() } else { "python3".into() }
}

/// Work out what a folder is and what can be run in it.
pub fn describe(dir: &Path) -> Option<Found> {
    let mut scripts: HashMap<String, String> = HashMap::new();
    // In order of how well each one describes the project; the first wins.
    let mut kinds: Vec<&str> = Vec::new();
    let add = |scripts: &mut HashMap<String, String>, name: &str, cmd: String| {
        scripts.entry(name.to_string()).or_insert(cmd);
    };

    // ---- PHP -----------------------------------------------------------
    if let Some(json) = read_json(dir, "composer.json") {
        if let Some(map) = json.get("scripts").and_then(|s| s.as_object()) {
            for name in map.keys().filter(|n| !n.starts_with("post-") && !n.starts_with("pre-")) {
                // Prefixed, because Laravel ships a composer `dev` beside an
                // npm `dev` and one used to silently replace the other.
                add(&mut scripts, &format!("composer {name}"), format!("composer run-script {name}"));
            }
        }
        add(&mut scripts, "composer install", "composer install".into());
    }
    if dir.join("artisan").is_file() {
        kinds.push("Laravel");
        add(&mut scripts, "artisan serve", "php artisan serve".into());
        add(&mut scripts, "artisan migrate", "php artisan migrate".into());
    } else if dir.join("wp-config.php").is_file() || dir.join("wp-content").is_dir() {
        kinds.push("WordPress");
        add(&mut scripts, "php serve", "php -S localhost:8000".into());
    } else if dir.join("symfony.lock").is_file() || dir.join("bin/console").is_file() {
        kinds.push("Symfony");
        add(&mut scripts, "php serve", "php -S localhost:8000 -t public".into());
    } else if dir.join("composer.json").is_file()
        || dir.join("index.php").is_file()
        || dir.join("server.php").is_file()
    {
        // A front controller in public/ is the usual layout for a PHP package.
        let root = if dir.join("public/index.php").is_file() { " -t public" } else { "" };
        if dir.join("index.php").is_file() || !root.is_empty() {
            add(&mut scripts, "php serve", format!("php -S localhost:8000{root}"));
        }
        kinds.push("PHP");
    }

    // ---- Python --------------------------------------------------------
    let py = python(dir);
    let deps = format!(
        "{}\n{}",
        read(dir, "requirements.txt").unwrap_or_default(),
        read(dir, "pyproject.toml").unwrap_or_default()
    )
    .to_lowercase();
    if dir.join("manage.py").is_file() {
        kinds.push("Django");
        add(&mut scripts, "runserver", format!("{py} manage.py runserver"));
        add(&mut scripts, "migrate", format!("{py} manage.py migrate"));
    } else {
        for file in ["main.py", "app.py"] {
            if !dir.join(file).is_file() {
                continue;
            }
            let module = file.trim_end_matches(".py");
            if deps.contains("fastapi") {
                kinds.push("FastAPI");
                add(&mut scripts, "serve api", format!("{py} -m uvicorn {module}:app --reload"));
            } else if deps.contains("streamlit") {
                kinds.push("Streamlit");
                add(&mut scripts, "streamlit", format!("{py} -m streamlit run {file}"));
            } else if deps.contains("flask") {
                kinds.push("Flask");
                add(&mut scripts, "flask run", format!("{py} -m flask --app {module} run --debug"));
            }
            kinds.push("Python");
            add(&mut scripts, &format!("run {module}"), format!("{py} {file}"));
        }
    }
    if dir.join("requirements.txt").is_file() {
        kinds.push("Python");
        add(&mut scripts, "pip install", format!("{py} -m pip install -r requirements.txt"));
    }

    // ---- Ruby ----------------------------------------------------------
    if dir.join("Gemfile").is_file() {
        let rails = dir.join("bin/rails").is_file() || dir.join("config/application.rb").is_file();
        kinds.push(if rails { "Rails" } else { "Ruby" });
        add(&mut scripts, "bundle install", "bundle install".into());
        if rails {
            add(&mut scripts, "rails server", "bundle exec rails server".into());
        }
    }

    // ---- Node ----------------------------------------------------------
    if let Some(pkg) = read_json(dir, "package.json") {
        let pm = package_manager(dir);
        kinds.push(node_kind(dir, &pkg));
        if let Some(map) = pkg.get("scripts").and_then(|s| s.as_object()) {
            for (name, cmd) in map {
                if cmd.is_string() && !is_lifecycle(name, map) {
                    // npm script names are nearly free text; quote the odd ones.
                    let arg = if name.contains(' ') { format!("\"{name}\"") } else { name.clone() };
                    add(&mut scripts, name, format!("{pm} run {arg}"));
                }
            }
            if dir.join("src-tauri").is_dir() && map.contains_key("tauri") {
                add(&mut scripts, "tauri dev", format!("{pm} run tauri dev"));
                add(&mut scripts, "tauri build", format!("{pm} run tauri build"));
            }
        }
        add(&mut scripts, "install", format!("{pm} install"));
    }
    if dir.join("deno.json").is_file() {
        kinds.push("Deno");
        if let Some(map) = read_json(dir, "deno.json")
            .as_ref()
            .and_then(|j| j.get("tasks"))
            .and_then(|t| t.as_object())
        {
            for name in map.keys() {
                add(&mut scripts, name, format!("deno task {name}"));
            }
        }
    }

    // ---- compiled languages --------------------------------------------
    if let Some(toml) = read(dir, "Cargo.toml") {
        kinds.push("Rust");
        let binary = dir.join("src/main.rs").is_file()
            || toml.contains("[[bin]]")
            || toml.contains("[workspace]");
        if binary {
            add(&mut scripts, "cargo run", "cargo run".into());
        }
        add(&mut scripts, "cargo build", "cargo build".into());
        add(&mut scripts, "cargo test", "cargo test".into());
    }
    if dir.join("go.mod").is_file() {
        kinds.push("Go");
        if dir.join("main.go").is_file() {
            add(&mut scripts, "go run", "go run .".into());
        }
        add(&mut scripts, "go build", "go build ./...".into());
        add(&mut scripts, "go test", "go test ./...".into());
    }
    if dir.join("pubspec.yaml").is_file() {
        kinds.push("Flutter");
        add(&mut scripts, "flutter run", "flutter run".into());
        add(&mut scripts, "flutter pub get", "flutter pub get".into());
    }
    if dir.join("pom.xml").is_file() {
        kinds.push("Java");
        let mvn = wrapper(dir, "mvnw", "mvnw.cmd", "mvn");
        add(&mut scripts, "spring boot", format!("{mvn} spring-boot:run"));
        add(&mut scripts, "mvn install", format!("{mvn} clean install"));
    }
    if dir.join("settings.gradle").is_file() || dir.join("settings.gradle.kts").is_file() {
        let gradle = wrapper(dir, "gradlew", "gradlew.bat", "gradle");
        let android = ["app/src/main/AndroidManifest.xml", "app/build.gradle.kts", "app/build.gradle"]
            .iter()
            .any(|f| dir.join(f).is_file());
        if android {
            kinds.push("Android");
            add(&mut scripts, "install debug", format!("{gradle} installDebug"));
            add(&mut scripts, "assemble debug", format!("{gradle} assembleDebug"));
            add(&mut scripts, "test", format!("{gradle} testDebugUnitTest"));
        } else {
            kinds.push("Gradle");
            add(&mut scripts, "gradle run", format!("{gradle} run"));
            add(&mut scripts, "gradle build", format!("{gradle} build"));
        }
    }
    let dotnet = fs::read_dir(dir).ok().is_some_and(|it| {
        it.flatten().any(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.ends_with(".csproj") || n.ends_with(".sln")
        })
    });
    if dotnet {
        kinds.push(".NET");
        add(&mut scripts, "dotnet run", "dotnet run".into());
        add(&mut scripts, "dotnet build", "dotnet build".into());
    }

    // ---- containers and plain pages --------------------------------------
    let compose = ["compose.yaml", "compose.yml", "docker-compose.yml", "docker-compose.yaml"]
        .iter()
        .any(|f| dir.join(f).is_file());
    if compose {
        kinds.push("Docker");
        // The `docker-compose` binary was retired; Compose is a subcommand now.
        add(&mut scripts, "docker up", "docker compose up".into());
        add(&mut scripts, "docker down", "docker compose down".into());
    }
    if dir.join("index.html").is_file() && !dir.join("package.json").is_file() {
        if kinds.is_empty() {
            kinds.push("Website");
        }
        add(&mut scripts, "live server", crate::website::COMMAND.into());
    }

    if scripts.is_empty() {
        return None;
    }
    Some(Found {
        path: dir.to_string_lossy().to_string(),
        kind: kinds.first().copied().unwrap_or("Project").to_string(),
        scripts,
    })
}

/// Kinds that are something to look at in a browser.
pub fn is_web(kind: &str) -> bool {
    matches!(
        kind,
        "Next.js" | "Nuxt" | "Angular" | "Astro" | "SvelteKit" | "Svelte" | "Vue" | "React" | "Vite" | "Expo" | "Website" | "WordPress" | "Streamlit"
    )
}

fn wrapper(dir: &Path, unix: &str, windows: &str, fallback: &str) -> String {
    if cfg!(windows) && dir.join(windows).is_file() {
        // `.\` because cmd can be configured not to look in the current folder.
        format!(r".\{windows}")
    } else if !cfg!(windows) && dir.join(unix).is_file() {
        format!("./{unix}")
    } else {
        fallback.to_string()
    }
}

/// The script, or scripts, that mean "start this project".
///
/// Usually one. More than one when a project is honestly made of parts that run
/// side by side: a Laravel backend with its Vite watcher, or a repository with
/// `dev:api` and `dev:web` and nothing that starts both.
pub fn main_scripts(kind: &str, scripts: &HashMap<String, String>) -> Vec<String> {
    let has = |n: &str| scripts.contains_key(n);
    let one = |n: &str| vec![n.to_string()];

    if kind == "Laravel" {
        if has("composer dev") {
            return one("composer dev");
        }
        let mut both = one("artisan serve");
        if has("dev") {
            both.push("dev".into());
        }
        return both;
    }
    if kind == "Tauri" && has("tauri dev") {
        return one("tauri dev");
    }
    for name in ["runserver", "rails server"] {
        if has(name) {
            return one(name);
        }
    }
    if has("dev") {
        return one("dev");
    }
    let mut parts: Vec<String> = scripts
        .keys()
        .filter(|k| k.starts_with("dev:") && k.matches(':').count() == 1)
        .cloned()
        .collect();
    if (2..=3).contains(&parts.len()) {
        parts.sort();
        return parts;
    }
    for name in [
        "start:dev", "develop", "serve", "start", "watch", "serve api", "streamlit", "flask run",
        "spring boot", "gradle run", "dotnet run", "flutter run", "install debug", "cargo run",
        "go run", "run main", "run app", "php serve", "live server", "docker up",
    ] {
        if has(name) {
            return one(name);
        }
    }
    parts.sort();
    parts.truncate(1);
    parts
}

/// The command that fetches a project's packages, if they are missing.
///
/// Packages of a monorepo may be hoisted to its root, so a part with no
/// `node_modules` of its own is fine as long as a parent has one.
pub fn missing_packages(dir: &Path) -> Option<(&'static str, String)> {
    if let Some(pkg) = read_json(dir, "package.json") {
        let wants = ["dependencies", "devDependencies"].iter().any(|k| {
            pkg.get(k).and_then(|d| d.as_object()).is_some_and(|m| !m.is_empty())
        }) || pkg.get("workspaces").is_some();
        let have = dir.ancestors().take(5).any(|d| {
            d.join("node_modules").is_dir()
                // Yarn's zero-install mode has no node_modules at all.
                || d.join(".pnp.cjs").is_file()
        });
        if wants && !have {
            return Some(("install", format!("{} install", package_manager(dir))));
        }
    }
    if let Some(json) = read_json(dir, "composer.json") {
        let wants = json.get("require").and_then(|r| r.as_object()).is_some_and(|m| {
            // `php` and `ext-*` are requirements on the machine, not packages.
            m.keys().any(|k| k.contains('/'))
        });
        if wants && !dir.join("vendor/autoload.php").is_file() {
            return Some(("composer install", "composer install".into()));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("devdeck-scan-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(&d).unwrap();
            Tmp(d)
        }
        fn put(&self, file: &str, body: &str) -> &Self {
            let p = self.0.join(file);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, body).unwrap();
            self
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn uses_the_package_manager_the_project_uses() {
        let t = Tmp::new("pm");
        t.put("package.json", r#"{"scripts":{"dev":"vite"},"devDependencies":{"vite":"1"}}"#)
            .put("pnpm-lock.yaml", "");
        let p = describe(&t.0).unwrap();
        assert_eq!(p.scripts["dev"], "pnpm run dev");
        assert_eq!(p.scripts["install"], "pnpm install");
        assert_eq!(p.kind, "Vite");
    }

    #[test]
    fn a_monorepo_part_finds_the_lockfile_at_the_root() {
        let t = Tmp::new("mono");
        t.put(".git/HEAD", "").put("package.json", "{}").put("yarn.lock", "")
            .put("apps/web/package.json", r#"{"scripts":{"dev":"next dev"},"dependencies":{"next":"1"}}"#);
        let p = describe(&t.0.join("apps/web")).unwrap();
        assert_eq!(p.scripts["dev"], "yarn run dev");
        assert_eq!(p.kind, "Next.js");
    }

    #[test]
    fn a_rust_project_is_not_offered_npm_install() {
        let t = Tmp::new("rust");
        t.put("Cargo.toml", "[package]").put("src/main.rs", "fn main(){}");
        let p = describe(&t.0).unwrap();
        assert!(!p.scripts.contains_key("install"));
        assert_eq!(main_scripts(&p.kind, &p.scripts), ["cargo run"]);
    }

    #[test]
    fn build_output_and_nested_pages_are_not_projects() {
        let t = Tmp::new("noise");
        t.put("app/package.json", r#"{"scripts":{"dev":"x"}}"#)
            .put("app/dist/index.html", "")
            .put("app/templates/index.html", "")
            .put("app/node_modules/x/package.json", "{}")
            .put("site/index.html", "");
        let paths: Vec<String> = scan(&t.0)
            .into_iter()
            .map(|p| p.path.replace('\\', "/").rsplit('/').next().unwrap().to_string())
            .collect();
        assert_eq!(paths, ["app", "site"]);
    }

    #[test]
    fn a_tauri_app_is_one_project_not_two() {
        let t = Tmp::new("tauri");
        t.put("desk/package.json", r#"{"scripts":{"tauri":"tauri"}}"#)
            .put("desk/src-tauri/Cargo.toml", "[package]");
        let found = scan(&t.0);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].kind, "Tauri");
        assert_eq!(main_scripts("Tauri", &found[0].scripts), ["tauri dev"]);
    }

    #[test]
    fn laravel_starts_its_server_and_its_assets() {
        let t = Tmp::new("laravel");
        t.put("artisan", "").put("composer.json", r#"{"scripts":{"test":"phpunit","post-install-cmd":"x"}}"#)
            .put("package.json", r#"{"scripts":{"dev":"vite","test":"vitest"}}"#);
        let p = describe(&t.0).unwrap();
        assert_eq!(p.kind, "Laravel");
        assert_eq!(main_scripts(&p.kind, &p.scripts), ["artisan serve", "dev"]);
        assert_eq!(p.scripts["test"], "npm run test", "composer must not replace the npm script");
        assert!(p.scripts.contains_key("composer test"));
        assert!(!p.scripts.keys().any(|k| k.contains("post-")));
    }

    #[test]
    fn parts_that_run_side_by_side_start_together() {
        let scripts: HashMap<String, String> = ["dev:api", "dev:web", "build"]
            .iter()
            .map(|s| (s.to_string(), String::new()))
            .collect();
        assert_eq!(main_scripts("Node.js", &scripts), ["dev:api", "dev:web"]);
    }

    #[test]
    fn npm_hooks_are_not_offered() {
        let t = Tmp::new("hooks");
        t.put("package.json", r#"{"scripts":{"build":"x","prebuild":"y","postinstall":"z","prettier":"p"}}"#);
        let p = describe(&t.0).unwrap();
        let mut names: Vec<_> = p.scripts.keys().cloned().collect();
        names.sort();
        assert_eq!(names, ["build", "install", "prettier"]);
    }

    #[test]
    fn notices_missing_packages_but_accepts_hoisted_ones() {
        let t = Tmp::new("deps");
        t.put(".git/HEAD", "").put("package-lock.json", "")
            .put("package.json", r#"{"workspaces":["web"]}"#)
            .put("web/package.json", r#"{"dependencies":{"react":"1"}}"#);
        assert_eq!(missing_packages(&t.0.join("web")).unwrap().1, "npm install");
        t.put("node_modules/react/package.json", "{}");
        assert!(missing_packages(&t.0.join("web")).is_none());
    }

    #[test]
    fn a_project_without_packages_has_nothing_to_install() {
        let t = Tmp::new("nodeps");
        t.put("package.json", r#"{"scripts":{"start":"node server.js"}}"#);
        assert!(missing_packages(&t.0).is_none());
    }
}
