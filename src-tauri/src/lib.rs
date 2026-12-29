//! The desktop app: a window, a tray icon and the commands behind them.
//!
//! What DevDeck does is in [`engine`]. This file connects it to a screen, to
//! the phone and to the account.

mod auth;
mod catalog;
mod cloud;
mod db;
mod diagnose;
mod engine;
mod gateway;
mod git;
mod health;
mod keys;
mod livereload;
mod netports;
mod ports;
mod processes;
mod runner;
mod scan;
mod system;
mod tools;
mod tunnel;
mod website;

use engine::{Engine, Notice};
use gateway::Gateway;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

type Res<T> = Result<T, String>;

/// Access from anywhere: what it is doing, for the screen.
#[derive(Clone, serde::Serialize, Default)]
struct Remote {
    /// "off", "starting" or "on".
    state: &'static str,
    url: Option<String>,
    error: Option<String>,
}

struct App {
    db: Arc<Mutex<db::Db>>,
    engine: Engine,
    gateway: Mutex<Option<Arc<Gateway>>>,
    /// Why the phone cannot connect, when starting the gateway failed.
    gateway_error: Mutex<Option<String>>,
    tunnels: tunnel::Tunnels,
    account: Mutex<Option<cloud::CloudSession>>,
    /// Held while a sign-in is renewed. The token is good for one use, so two
    /// renewals at once would sign the computer out.
    renewing: Mutex<()>,
    remote: Mutex<Remote>,
    openers: Mutex<Option<Vec<tools::Opener>>>,
    /// The log the window is showing. Only that one is sent to it.
    watching: Mutex<Option<String>>,
    tray: Mutex<Vec<(String, String)>>,
    leaving: AtomicBool,
}

static APP: OnceLock<App> = OnceLock::new();
static HANDLE: OnceLock<AppHandle> = OnceLock::new();

fn app() -> &'static App {
    APP.get().expect("the app is set up before its window exists")
}

fn emit(event: &str, payload: Value) {
    if let Some(h) = HANDLE.get() {
        let _ = h.emit(event, payload);
    }
}

fn changed() {
    emit("changed", Value::Null);
    if let Some(gw) = app().gateway.lock().unwrap().clone() {
        gw.poke();
    }
    refresh_tray();
}

/// Run something slow away from the threads that keep the window alive.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| format!("Something went wrong: {e}"))
}

// ------------------------------------------------------------------ notices

fn on_notice(notice: Notice) {
    // Before the window exists there is nobody to tell.
    let Some(app) = APP.get() else { return };
    match notice {
        Notice::Changed => changed(),
        Notice::Output { key, lines } => {
            if app.watching.lock().unwrap().as_deref() == Some(&key) {
                emit("output", json!({ "key": key, "lines": lines }));
            }
        }
        // Waits for the server to answer, and this runs on the thread that
        // reads the server's output.
        Notice::Port { key, port } => {
            std::thread::spawn(move || publish(&key, port));
        }
        Notice::Ended { key, ended } => {
            if let Some(gw) = app.gateway.lock().unwrap().clone() {
                if let Some(port) = gw.preview_port(&key).filter(|_| ended.stopped) {
                    app.tunnels.close(port);
                }
                gw.remove_preview(&key);
            }
            let name = app
                .engine
                .projects()
                .into_iter()
                .find(|p| p.path == keys::path_of(&key))
                .map(|p| p.name)
                .unwrap_or_else(|| catalog::folder_name(keys::path_of(&key)));
            if let Some(p) = &ended.problem {
                notify_if_away(&format!("{name} stopped"), &p.title);
            }
            let path = keys::path_of(&key).to_string();
            std::thread::spawn(move || app.engine.refresh_git(Some(&path)));
            emit("ended", json!({ "key": key, "name": name, "ended": ended }));
        }
    }
}

/// Offer a running server to the phone.
fn publish(key: &str, port: u16) {
    let Some(gw) = app().gateway.lock().unwrap().clone() else { return };
    let there = || app().engine.runner().running().get(key).is_some_and(|r| r.port == Some(port));
    if there() {
        if let Err(e) = gw.add_preview(key, port) {
            eprintln!("[devdeck] could not offer {key} to the phone: {e}");
        }
        // It may have crashed in the meantime, and its end was already handled.
        // Left open, the address leads to whoever has that port now.
        if !there() {
            gw.remove_preview(key);
        }
    }
    emit("changed", Value::Null);
}

/// A crash matters most when nobody is looking at the window.
fn notify_if_away(title: &str, text: &str) {
    use tauri_plugin_notification::NotificationExt;
    let Some(h) = HANDLE.get() else { return };
    let here = h
        .get_webview_window("main")
        .is_some_and(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false));
    if !here {
        let _ = h.notification().builder().title(title).body(text).show();
    }
}

// -------------------------------------------------------------------- state

fn setting(key: &str) -> Option<String> {
    app().db.lock().unwrap().setting(key)
}

fn setting_on(key: &str) -> bool {
    setting(key).as_deref() == Some("1")
}

fn save(key: &str, value: &str) -> Res<()> {
    app().db.lock().unwrap().set_setting(key, value)
}

/// Everything the window shows, in one answer.
#[tauri::command]
async fn app_state() -> Res<Value> {
    blocking(|| {
        let app = app();
        let projects = app.engine.projects();
        let gw = app.gateway.lock().unwrap().clone();

        // A link exists while the project is public and its tunnel is open.
        let mut shares: HashMap<String, String> = HashMap::new();
        if let Some(gw) = &gw {
            for p in projects.iter().filter(|p| p.visibility == "public") {
                let url = p.scripts.iter().filter_map(|s| gw.preview_port(&s.key)).find_map(|port| app.tunnels.existing(port));
                shares.extend(url.map(|u| (p.path.clone(), u)));
            }
        }

        let openers = app.openers.lock().unwrap().get_or_insert_with(tools::openers).clone();
        let remote = app.remote.lock().unwrap().clone();
        let gateway_error = app.gateway_error.lock().unwrap().clone();
        let info = gw.as_ref().map(|g| g.info());
        let db = app.db.lock().unwrap();
        let workspaces: Vec<Value> = db
            .workspaces()
            .unwrap_or_default()
            .into_iter()
            .map(|w| json!({ "name": catalog::folder_name(&w), "found": Path::new(&w).is_dir(), "path": w }))
            .collect();
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "os": std::env::consts::OS,
            "computer": system::hostname(),
            "migrated": db.is_migrated(),
            "scanning": app.engine.is_scanning(),
            "workspaces": workspaces,
            "projects": projects,
            "resume": app.engine.resume_list(),
            "openers": openers,
            "shares": shares,
            "settings": {
                "theme": db.setting("theme").unwrap_or_else(|| "system".into()),
                "editor": db.setting("defaultIde").map(|s| s.trim_matches('"').to_string()),
                "close_quits": db.setting("close_quits").as_deref() == Some("1"),
            },
            "phone": {
                "on": info.is_some(),
                "error": gateway_error,
                "address": info.as_ref().and_then(|i| i.lan_url.clone()),
                "code": info.as_ref().map(|i| i.code.clone()),
                "connected": db.session_count(),
            },
            "remote": remote,
            "account": cloud::stored_email(&db),
        })
    })
    .await
}

/// The window has something to show, so show it.
#[tauri::command]
fn ready() {
    show_window();
}

// ----------------------------------------------------------------- projects

#[tauri::command]
async fn start_project(path: String) -> Res<()> {
    blocking(move || app().engine.start_project(&path)).await?
}

#[tauri::command]
async fn stop_project(path: String) -> Res<()> {
    blocking(move || app().engine.stop_project(&path)).await
}

#[tauri::command]
async fn start_script(key: String) -> Res<()> {
    blocking(move || app().engine.start_script(&key)).await?
}

#[tauri::command]
async fn stop_script(key: String) -> Res<()> {
    blocking(move || app().engine.stop(&key)).await
}

#[tauri::command]
async fn restart_script(key: String) -> Res<()> {
    blocking(move || app().engine.restart(&key)).await?
}

#[tauri::command]
async fn run_command(path: String, line: String) -> Res<String> {
    blocking(move || app().engine.run_command(&path, &line)).await?
}

#[tauri::command]
async fn send_input(key: String, text: String) -> Res<()> {
    blocking(move || app().engine.runner().input(&key, &text)).await?
}

#[tauri::command]
async fn stop_everything() -> Res<()> {
    blocking(|| app().engine.stop_everything()).await
}

/// Follow one script's output, or none. Returns what it has printed so far.
#[tauri::command]
fn watch_log(key: Option<String>) -> Vec<processes::LogLine> {
    *app().watching.lock().unwrap() = key.clone();
    key.map(|k| app().engine.runner().log().since(&k, None)).unwrap_or_default()
}

#[tauri::command]
fn clear_log(key: String) {
    app().engine.runner().log().clear(&key);
}

#[tauri::command]
async fn fix_problem(key: String) -> Res<()> {
    blocking(move || app().engine.fix(&key)).await?
}

#[tauri::command]
fn dismiss_problem(key: String) {
    app().engine.dismiss_problem(&key);
}

#[tauri::command]
async fn project_checks(path: String) -> Res<Vec<health::Check>> {
    blocking(move || app().engine.checks(&path)).await?
}

#[tauri::command]
async fn fix_check(path: String, action: String) -> Res<()> {
    if action == "open_env" {
        return blocking(move || open_file(&Path::new(&path).join(".env"))).await?;
    }
    blocking(move || app().engine.fix_check(&path, &action)).await?
}

/// Start again what was running when DevDeck was last closed, or drop it.
#[tauri::command]
async fn resume(start: bool) -> Res<()> {
    blocking(move || {
        let list = app().engine.resume_list();
        app().engine.clear_resume();
        for path in list.iter().filter(|_| start) {
            if let Err(e) = app().engine.start_project(path) {
                eprintln!("[devdeck] could not start {path} again: {e}");
            }
        }
    })
    .await
}

#[derive(serde::Deserialize)]
struct ProjectChange {
    /// An empty name goes back to the folder's.
    name: Option<String>,
    pinned: Option<bool>,
    hidden: Option<bool>,
    /// An empty list lets DevDeck decide again.
    main: Option<Vec<String>>,
}

#[tauri::command]
fn update_project(path: String, change: ProjectChange) -> Res<()> {
    {
        let db = app().db.lock().unwrap();
        if let Some(n) = change.name {
            db.set_custom_name(&path, Some(n.trim()).filter(|n| !n.is_empty()))?;
        }
        if let Some(v) = change.pinned {
            db.set_pinned(&path, v)?;
        }
        if let Some(v) = change.hidden {
            db.set_hidden(&path, v)?;
        }
        if let Some(v) = change.main {
            db.set_start_scripts(&path, &v)?;
        }
    }
    changed();
    Ok(())
}

// --------------------------------------------------------------- workspaces

/// Ask for a folder. Returns it, or nothing when the dialog was closed.
#[tauri::command]
async fn pick_workspace() -> Res<Option<String>> {
    let picked = rfd::AsyncFileDialog::new().set_title("Choose the folder your projects are in").pick_folder().await;
    let Some(folder) = picked else { return Ok(None) };
    let path = folder.path().to_string_lossy().to_string();
    add_workspace(path.clone()).await?;
    Ok(Some(path))
}

#[tauri::command]
async fn add_workspace(path: String) -> Res<()> {
    blocking(move || {
        if !Path::new(&path).is_dir() {
            return Err("That folder does not exist".to_string());
        }
        app().db.lock().unwrap().add_workspace(&path)?;
        app().engine.rescan();
        Ok(())
    })
    .await?
}

#[tauri::command]
fn remove_workspace(path: String) -> Res<()> {
    app().db.lock().unwrap().remove_workspace(&path)?;
    changed();
    Ok(())
}

#[tauri::command]
async fn rescan() -> Res<()> {
    blocking(|| {
        *app().openers.lock().unwrap() = None;
        app().engine.rescan();
    })
    .await
}

#[tauri::command]
async fn refresh_git(path: Option<String>) -> Res<()> {
    blocking(move || app().engine.refresh_git(path.as_deref())).await
}

/// Take over what a version before 1.1 kept in the browser's storage.
#[tauri::command]
async fn import_legacy(legacy: db::LegacyState) -> Res<()> {
    blocking(move || {
        app().db.lock().unwrap().import_legacy(&legacy)?;
        app().engine.rescan();
        Ok(())
    })
    .await?
}

// -------------------------------------------------------------------- ports

#[tauri::command]
async fn list_ports() -> Res<Vec<netports::PortRow>> {
    blocking(|| app().engine.ports()).await
}

#[tauri::command]
async fn free_port(port: u16) -> Res<()> {
    blocking(move || app().engine.free_port(port)).await?
}

// ------------------------------------------------------------------ opening

#[tauri::command]
fn open_with(path: String, id: String) -> Res<()> {
    tools::open_with(&id, Path::new(&path))
}

/// Open a web address. Nothing else: this takes text from project output, and
/// `file:` or a program name must not get through.
#[tauri::command]
fn open_url(url: String) -> Res<()> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("That is not a web address".into());
    }
    tauri_plugin_opener::open_url(&url, None::<&str>).map_err(|e| format!("Could not open the browser: {e}"))
}

fn open_file(file: &Path) -> Res<()> {
    let editor = setting("defaultIde").map(|e| e.trim_matches('"').to_string());
    if let Some(e) = editor.filter(|e| tools::openers().iter().any(|o| o.id == *e && o.kind == "editor")) {
        return tools::open_with(&e, file);
    }
    // `.env` has no program assigned to it on a fresh computer.
    let program = if cfg!(windows) { "notepad" } else { "" };
    if program.is_empty() {
        return system::open_path(file);
    }
    std::process::Command::new(program).arg(file).spawn().map(|_| ()).map_err(|e| e.to_string())
}

// ----------------------------------------------------------------- settings

#[tauri::command]
fn set_setting(key: String, value: String) -> Res<()> {
    match (key.as_str(), value.as_str()) {
        ("theme", "system" | "light" | "dark") => {
            save("theme", &value)?;
            apply_theme();
        }
        ("editor", _) => save("defaultIde", &value)?,
        ("close_quits", "0" | "1") => save("close_quits", &value)?,
        _ => return Err("That is not a setting".into()),
    }
    changed();
    Ok(())
}

/// Colour the title bar like the rest of the window.
fn apply_theme() {
    let theme = match setting("theme").as_deref() {
        Some("light") => Some(tauri::Theme::Light),
        Some("dark") => Some(tauri::Theme::Dark),
        _ => None,
    };
    if let Some(w) = HANDLE.get().and_then(|h| h.get_webview_window("main")) {
        let _ = w.set_theme(theme);
    }
}

// -------------------------------------------------------------------- phone

fn start_gateway() -> Res<()> {
    let app = app();
    if app.gateway.lock().unwrap().is_some() {
        return Ok(());
    }
    let share: gateway::Share = Arc::new(|port| self::app().tunnels.open(port));
    let result = Gateway::start(app.db.clone(), app.engine.clone(), share);
    *app.gateway_error.lock().unwrap() = result.as_ref().err().cloned();
    *app.gateway.lock().unwrap() = Some(Arc::new(result?));
    // Servers that were already up when the phone was let in.
    for (key, run) in app.engine.runner().running() {
        if let Some(port) = run.port {
            publish(&key, port);
        }
    }
    Ok(())
}

#[tauri::command]
async fn set_phone_access(on: bool) -> Res<()> {
    blocking(move || {
        save("phone_access", if on { "1" } else { "0" })?;
        let result = if on {
            start_gateway()
        } else {
            remote_down();
            if let Some(gw) = app().gateway.lock().unwrap().take() {
                gw.shutdown();
            }
            Ok(())
        };
        changed();
        result
    })
    .await?
}

/// The QR code, as an image the window can draw.
#[tauri::command]
fn pairing_qr() -> Res<String> {
    let gw = app().gateway.lock().unwrap().clone().ok_or("Phone access is off")?;
    let url = gw.info().pair_url.ok_or("This computer is not on a network")?;
    gateway::qr_svg(&url)
}

#[tauri::command]
fn disconnect_phones() -> Res<()> {
    auth::revoke_all_sessions(&app().db.lock().unwrap())?;
    changed();
    Ok(())
}

// ------------------------------------------------------ access from anywhere

fn set_remote(state: &'static str, url: Option<String>, error: Option<String>) {
    *app().remote.lock().unwrap() = Remote { state, url, error };
    changed();
}

fn remote_up() -> Res<()> {
    start_gateway()?;
    let port = app().gateway.lock().unwrap().as_ref().map(|g| g.info().port).ok_or("Phone access is off")?;
    if app().remote.lock().unwrap().state != "on" {
        set_remote("starting", None, None);
    }
    match app().tunnels.open(port) {
        Ok(url) => {
            // Known to the account, so the phone finds this computer without
            // being told where it is.
            let error = register_address(Some(&url)).err();
            set_remote("on", Some(url), error);
            Ok(())
        }
        Err(e) => {
            set_remote("off", None, Some(e.clone()));
            Err(e)
        }
    }
}

fn remote_down() {
    let was_on = app().remote.lock().unwrap().state != "off";
    app().tunnels.close_all();
    if was_on {
        // A dead address left behind makes the phone show this computer as on
        // and then fail to reach it.
        let _ = register_address(None);
    }
    set_remote("off", None, None);
}

#[tauri::command]
async fn set_remote_access(on: bool) -> Res<()> {
    blocking(move || {
        save("remote_anywhere", if on { "1" } else { "0" })?;
        if on {
            save("phone_access", "1")?;
            remote_up()
        } else {
            remote_down();
            Ok(())
        }
    })
    .await?
}

#[tauri::command]
async fn remote_ready() -> Res<bool> {
    blocking(tunnel::is_installed).await
}

#[tauri::command]
async fn install_remote() -> Res<()> {
    blocking(|| tools::install("cloudflared")).await?
}

/// Give a project a public address, for showing it to someone.
#[tauri::command]
async fn share_project(path: String) -> Res<String> {
    blocking(move || {
        start_gateway()?;
        let gw = app().gateway.lock().unwrap().clone().ok_or("Phone access is off")?;
        let project = app().engine.projects().into_iter().find(|p| p.path == path).ok_or("DevDeck does not know that project")?;
        let port = project
            .scripts
            .iter()
            .find_map(|s| gw.preview_port(&s.key))
            .ok_or("Start the project first. There is a link once it has a page to show.")?;
        let url = app().tunnels.open(port)?;
        // Only once the address exists: a failure must not leave it public.
        auth::set_visibility(&app().db.lock().unwrap(), &path, auth::Visibility::Public)?;
        changed();
        Ok(url)
    })
    .await?
}

#[tauri::command]
async fn unshare_project(path: String) -> Res<()> {
    blocking(move || {
        auth::set_visibility(&app().db.lock().unwrap(), &path, auth::Visibility::Private)?;
        if let Some(gw) = app().gateway.lock().unwrap().clone() {
            for s in app().engine.projects().into_iter().filter(|p| p.path == path).flat_map(|p| p.scripts) {
                if let Some(port) = gw.preview_port(&s.key) {
                    app().tunnels.close(port);
                }
            }
        }
        changed();
        Ok(())
    })
    .await?
}

// ------------------------------------------------------------------ account

/// A sign-in that is good right now, renewing it if it has run out.
fn fresh_account() -> Option<(cloud::CloudConfig, cloud::CloudSession)> {
    let app = app();
    let cfg = cloud::config(&app.db.lock().unwrap())?;
    let good = || app.account.lock().unwrap().clone().filter(|s| s.expires_at - runner::now() > 120);
    if let Some(s) = good() {
        return Some((cfg, s));
    }
    let _one_at_a_time = app.renewing.lock().unwrap();
    if let Some(s) = good() {
        return Some((cfg, s));
    }
    let token = cloud::stored_refresh(&app.db.lock().unwrap())?;
    match cloud::refresh(&cfg, &token) {
        Ok(s) => {
            keep_account(&s).ok()?;
            Some((cfg, s))
        }
        Err(cloud::RefreshError::Refused(e)) => {
            eprintln!("[devdeck] the account was signed out: {e}");
            *app.account.lock().unwrap() = None;
            let _ = cloud::clear_owner(&app.db.lock().unwrap());
            changed();
            None
        }
        // Kept as it is. It is tried again in a minute.
        Err(cloud::RefreshError::Unreachable(e)) => {
            eprintln!("[devdeck] account: {e}");
            None
        }
    }
}

fn keep_account(s: &cloud::CloudSession) -> Res<()> {
    let db = app().db.lock().unwrap();
    cloud::save_refresh(&db, &s.refresh_token)?;
    cloud::save_email(&db, &s.email)?;
    cloud::set_owner(&db, &s.user_id)?;
    drop(db);
    *app().account.lock().unwrap() = Some(s.clone());
    Ok(())
}

/// Tell the account where this computer is, or that it is nowhere.
fn register_address(url: Option<&str>) -> Res<()> {
    let signed_in = cloud::stored_refresh(&app().db.lock().unwrap()).is_some();
    if !signed_in {
        return Ok(());
    }
    let (cfg, s) = fresh_account().ok_or("Your account could not be reached, so your phone may not find this computer yet.")?;
    cloud::upsert_device(&cfg, &s.access_token, &s.user_id, &system::hostname(), url)
}

fn cloud_config() -> Res<cloud::CloudConfig> {
    cloud::config(&app().db.lock().unwrap()).ok_or_else(|| "This copy of DevDeck has no account service".into())
}

#[tauri::command]
async fn sign_in(email: String, password: String) -> Res<()> {
    blocking(move || {
        let session = cloud::sign_in(&cloud_config()?, &email, &password)?;
        keep_account(&session)?;
        let url = app().remote.lock().unwrap().url.clone();
        if let Some(url) = url {
            if let Err(e) = register_address(Some(&url)) {
                eprintln!("[devdeck] signed in, but could not register this computer: {e}");
            }
        }
        changed();
        Ok(())
    })
    .await?
}

#[tauri::command]
async fn sign_up(email: String, password: String) -> Res<String> {
    blocking(move || cloud::sign_up(&cloud_config()?, &email, &password)).await?
}

#[tauri::command]
async fn reset_password(email: String) -> Res<String> {
    blocking(move || cloud::request_password_reset(&cloud_config()?, &email)).await?
}

#[tauri::command]
async fn sign_out() -> Res<()> {
    blocking(|| {
        let _ = register_address(None);
        *app().account.lock().unwrap() = None;
        cloud::clear_owner(&app().db.lock().unwrap())?;
        changed();
        Ok(())
    })
    .await?
}

// ------------------------------------------------------------- window, tray

fn show_window() {
    if let Some(w) = HANDLE.get().and_then(|h| h.get_webview_window("main")) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Keep the tray menu listing what is running.
///
/// Compared first, because this is called on every change and rebuilding a
/// menu closes it under the pointer.
fn refresh_tray() {
    let Some(h) = HANDLE.get() else { return };
    let running: Vec<(String, String)> =
        app().engine.projects().into_iter().filter(|p| p.running).map(|p| (p.path, p.name)).collect();
    {
        let mut last = app().tray.lock().unwrap();
        if *last == running && !running.is_empty() {
            return;
        }
        *last = running.clone();
    }
    let handle = h.clone();
    let _ = h.run_on_main_thread(move || {
        if let Err(e) = build_tray(&handle, &running) {
            eprintln!("[devdeck] tray menu: {e}");
        }
    });
}

fn build_tray(h: &AppHandle, running: &[(String, String)]) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
    let menu = Menu::new(h)?;
    menu.append(&MenuItem::with_id(h, "show", "Open DevDeck", true, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(h)?)?;
    if running.is_empty() {
        menu.append(&MenuItem::with_id(h, "none", "Nothing is running", false, None::<&str>)?)?;
    }
    for (path, name) in running {
        menu.append(&MenuItem::with_id(h, format!("stop:{path}"), format!("Stop {name}"), true, None::<&str>)?)?;
    }
    if running.len() > 1 {
        menu.append(&MenuItem::with_id(h, "stop_all", "Stop everything", true, None::<&str>)?)?;
    }
    menu.append(&PredefinedMenuItem::separator(h)?)?;
    menu.append(&MenuItem::with_id(h, "quit", "Quit DevDeck", true, None::<&str>)?)?;
    let tip = match running.len() {
        0 => "DevDeck".to_string(),
        1 => format!("DevDeck: {} is running", running[0].1),
        n => format!("DevDeck: {n} projects are running"),
    };
    if let Some(tray) = h.tray_by_id("main") {
        tray.set_menu(Some(menu))?;
        let _ = tray.set_tooltip(Some(tip));
    }
    Ok(())
}

fn on_menu(h: &AppHandle, id: &str) {
    match id {
        "show" => show_window(),
        "quit" => h.exit(0),
        // Stopping waits for the processes to go, and this is the thread that
        // draws the window.
        "stop_all" => {
            std::thread::spawn(|| app().engine.stop_everything());
        }
        _ => {
            if let Some(path) = id.strip_prefix("stop:").map(String::from) {
                std::thread::spawn(move || app().engine.stop_project(&path));
            }
        }
    }
}

/// Leave nothing behind: no servers, no tunnels, no dead address.
fn shut_down() {
    let app = app();
    if app.leaving.swap(true, Ordering::AcqRel) {
        return;
    }
    let was_remote = app.remote.lock().unwrap().state == "on";
    app.engine.shut_down();
    app.tunnels.close_all();
    if let Some(gw) = app.gateway.lock().unwrap().take() {
        gw.shutdown();
        // Its runtime may not be taken apart on this thread, and the process
        // is about to end anyway.
        std::mem::forget(gw);
    }
    if was_remote {
        // Worth a moment, not worth making anyone wait for a slow network.
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = register_address(None);
            let _ = tx.send(());
        });
        let _ = rx.recv_timeout(Duration::from_secs(3));
    }
}

#[tauri::command]
fn quit(handle: AppHandle) {
    handle.exit(0);
}

// --------------------------------------------------------------- background

/// What should be running because it was last time.
fn restore() {
    system::adopt_login_path();
    app().engine.rescan();
    // Phones paired with an older version expect to be let in without anyone
    // opening the settings first.
    let known_phones = {
        let db = app().db.lock().unwrap();
        db.setting("phone_access").is_none() && (db.session_count() > 0 || cloud::owner(&db).is_some())
    };
    if setting_on("phone_access") || known_phones {
        if let Err(e) = start_gateway() {
            eprintln!("[devdeck] phone access: {e}");
        }
        changed();
    }
    fresh_account();
    if setting_on("remote_anywhere") {
        let _ = remote_up();
    }
}

fn look_after() {
    let mut tick = 0u32;
    let mut missed = 0u32;
    loop {
        std::thread::sleep(Duration::from_secs(3));
        tick += 1;
        app().engine.find_quiet_ports();
        if tick % 20 != 0 || app().leaving.load(Ordering::Acquire) {
            continue;
        }
        // Once a minute: keep the sign-in alive and the address true.
        fresh_account();
        if !setting_on("remote_anywhere") {
            continue;
        }
        let port = app().gateway.lock().unwrap().as_ref().map(|g| g.info().port);
        let url = port.and_then(|p| app().tunnels.existing(p));
        missed = if url.as_deref().is_some_and(tunnel::answers) { 0 } else { missed + 1 };
        // Twice, so one lost request does not change the address.
        if url.is_none() || missed >= 2 {
            missed = 0;
            if let Some(p) = port {
                app().tunnels.close(p);
            }
            let _ = remote_up();
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if website::asked() {
        return website::serve();
    }
    let db = Arc::new(Mutex::new(db::Db::open().expect("could not open the DevDeck database")));
    let engine = Engine::new(db.clone(), Arc::new(on_notice));
    let _ = APP.set(App {
        db,
        engine,
        gateway: Mutex::default(),
        gateway_error: Mutex::default(),
        tunnels: tunnel::Tunnels::default(),
        account: Mutex::default(),
        renewing: Mutex::default(),
        remote: Mutex::new(Remote { state: "off", ..Default::default() }),
        openers: Mutex::default(),
        watching: Mutex::default(),
        tray: Mutex::default(),
        leaving: AtomicBool::new(false),
    });

    let mut builder = tauri::Builder::default();
    // A development build with its own data is a different app, and must not
    // hand over to the installed one.
    if std::env::var_os("DEVDECK_DATA_DIR").is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|_, _, _| show_window()));
    }
    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let _ = HANDLE.set(app.handle().clone());
            use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
            let mut tray = TrayIconBuilder::with_id("main")
                .show_menu_on_left_click(cfg!(target_os = "macos"))
                .on_menu_event(|h, e| on_menu(h, e.id.as_ref()))
                .on_tray_icon_event(|_, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        if !cfg!(target_os = "macos") {
                            show_window();
                        }
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            build_tray(app.handle(), &[])?;
            apply_theme();

            std::thread::spawn(restore);
            std::thread::spawn(look_after);
            // The window opens once it has something to show. If its page
            // never says so, an empty window still beats no window.
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_secs(4));
                let hidden = HANDLE
                    .get()
                    .and_then(|h| h.get_webview_window("main"))
                    .is_some_and(|w| !w.is_visible().unwrap_or(true));
                if hidden && !std::env::args().any(|a| a == "--hidden") {
                    show_window();
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if setting_on("close_quits") {
                    window.app_handle().exit(0);
                    return;
                }
                api.prevent_close();
                let _ = window.hide();
                // Once, or closing the window looks like quitting.
                if !setting_on("tray_told") {
                    let _ = save("tray_told", "1");
                    notify_if_away("DevDeck is still here", "It keeps your projects running from the tray. Quit it there.");
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            app_state, ready, start_project, stop_project, start_script, stop_script, restart_script, run_command,
            send_input, stop_everything, watch_log, clear_log, fix_problem, dismiss_problem, project_checks, fix_check,
            resume, update_project, pick_workspace, add_workspace, remove_workspace, rescan, refresh_git, import_legacy,
            list_ports, free_port, open_with, open_url, set_setting, set_phone_access, pairing_qr, disconnect_phones,
            set_remote_access, remote_ready, install_remote, share_project, unshare_project, sign_in, sign_up,
            reset_password, sign_out, quit
        ])
        .build(tauri::generate_context!())
        .expect("error while building the DevDeck window")
        .run(|_, event| {
            if let tauri::RunEvent::Exit = event {
                shut_down();
            }
        });
}
