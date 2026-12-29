//! The door to this computer for the phone.
//!
//! Dev servers listen on loopback, so a phone on the same Wi-Fi cannot reach
//! them. The gateway runs on the computer, talks to loopback itself and serves
//! that to the network, without touching a single dev-server flag.
//!
//! # Every request needs a session
//!
//! This can start programs. It used to let anyone on the network in until an
//! account was made, and to answer requests from any website, which together
//! meant a page open in a browser at the same café could run a command here.
//! Pairing hands out a session, so there is no reason for an open door.
//!
//! # Why a port per project, not a path prefix
//!
//! Serving project A at `/p/a/` off one port looks tidier, but breaks every
//! absolute URL the project emits: a page asking for `/assets/index.js` would
//! reach the gateway and not the project. A listener per project keeps the
//! project's own URLs correct. One session still covers all of them because
//! browsers ignore the port when they decide which cookies to send.

use crate::auth::{self, Visibility};
use crate::cloud;
use crate::db::Db;
use crate::engine::Engine;
use crate::keys;
use crate::livereload::{self, Reloader};
use crate::processes::Registry;
use axum::{
    body::{Body, Bytes},
    extract::{Query, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use axum_reverse_proxy::ReverseProxy;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{oneshot, watch};

/// Port the phone's app is served on. Previews are allocated above it.
pub const CONTROL_PORT: u16 = 7420;
const PREVIEW_PORT_BASE: u16 = 7421;
const SESSION_COOKIE: &str = "devdeck_session";
/// Query parameter carrying a preview key, and the cookie it is promoted to.
///
/// The parameter only arrives with the first request. The stylesheets and
/// scripts the page then asks for do not carry it, so it is kept as a cookie or
/// the page loads as unstyled wreckage.
const PREVIEW_KEY_PARAM: &str = "dd_key";
const PREVIEW_COOKIE: &str = "devdeck_preview";

/// The only pages, other than the gateway's own, that may call it: the
/// packaged phone app, under the names Android, iOS and Windows give it.
const APP_ORIGINS: &[&str] = &["http://tauri.localhost", "https://tauri.localhost", "tauri://localhost"];

/// Publish one local port and return its public address.
pub type Share = Arc<dyn Fn(u16) -> Result<String, String> + Send + Sync>;

struct Preview {
    port: u16,
    /// Held so the file watcher lives exactly as long as the preview does.
    _reloader: Option<Arc<Reloader>>,
    /// Firing this stops the listener.
    shutdown: Option<oneshot::Sender<()>>,
}

#[derive(Default)]
struct Shared {
    previews: HashMap<String, Preview>,
    /// The port a script had last time. A restarted server comes back at the
    /// same address, so a tab left open on the phone still works.
    last_port: HashMap<String, u16>,
    /// One key per project, by project path. A link has to work in a plain
    /// browser tab, and the owner's session must never be the thing in it.
    keys: HashMap<String, String>,
    /// When somebody last got a code or a password wrong.
    failures: Vec<Instant>,
}

impl Shared {
    fn key_for(&mut self, path: &str) -> String {
        self.keys.entry(path.to_string()).or_insert_with(auth::random_token).clone()
    }
}

/// Everything the running gateway owns.
pub struct Gateway {
    /// Carried by the QR code.
    token: String,
    /// The same thing, short enough to type.
    code: String,
    lan_ip: Option<IpAddr>,
    /// 0.0.0.0 in production; loopback under test, where binding a wildcard
    /// address would trip Windows Firewall.
    bind: IpAddr,
    runtime: Arc<tokio::runtime::Runtime>,
    shared: Arc<Mutex<Shared>>,
    db: Arc<Mutex<Db>>,
    revision: watch::Sender<u64>,
    control_shutdown: Mutex<Option<oneshot::Sender<()>>>,
    control_port: u16,
    /// First of the 200 ports that projects are served on.
    preview_base: u16,
}

#[derive(Clone)]
struct Control {
    token: String,
    code: String,
    log: Registry,
    /// Absent in tests, where there is nothing to drive.
    engine: Option<Engine>,
    share: Option<Share>,
    shared: Arc<Mutex<Shared>>,
    lan_ip: Option<IpAddr>,
    port: u16,
    db: Arc<Mutex<Db>>,
    revision: watch::Receiver<u64>,
}

/// What the desktop needs to show the pairing panel.
#[derive(Serialize, Clone)]
pub struct GatewayInfo {
    pub lan_url: Option<String>,
    pub pair_url: Option<String>,
    pub code: String,
    pub port: u16,
}

fn lan_ip() -> Option<IpAddr> {
    local_ip_address::local_ip().ok()
}

/// Eight characters without the ones people mix up: no 0/O, no 1/I/L.
fn pairing_code() -> String {
    const LETTERS: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
    let hex = auth::random_token();
    let raw: Vec<u8> = (0..8).map(|i| u8::from_str_radix(&hex[i * 4..i * 4 + 2], 16).unwrap_or(0)).collect();
    let mut out: String = raw.iter().map(|b| LETTERS[*b as usize % LETTERS.len()] as char).collect();
    out.insert(4, '-');
    out
}

/// How a typed code is compared: case, spaces and the dash do not matter.
fn plain_code(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_uppercase()
}

impl Gateway {
    pub fn start(db: Arc<Mutex<Db>>, engine: Engine, share: Share) -> Result<Self, String> {
        let log = engine.runner().log().clone();
        // A development build can stand beside the installed app, and stay off
        // the network, so trying something raises no firewall question.
        let port = std::env::var("DEVDECK_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(CONTROL_PORT);
        let host = std::env::var("DEVDECK_HOST").ok().and_then(|h| h.parse().ok()).unwrap_or(IpAddr::from([0, 0, 0, 0]));
        Self::start_on(host, port, db, log, Some(engine), Some(share))
    }

    fn start_on(
        bind: IpAddr,
        control_port: u16,
        db: Arc<Mutex<Db>>,
        log: Registry,
        engine: Option<Engine>,
        share: Option<Share>,
    ) -> Result<Self, String> {
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .thread_name("devdeck-gateway")
                .build()
                .map_err(|e| format!("could not start gateway runtime: {e}"))?,
        );
        let (revision, seen) = watch::channel(1u64);
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (token, code, ip) = (auth::random_token(), pairing_code(), lan_ip());

        let state = Control {
            token: token.clone(),
            code: code.clone(),
            log,
            engine,
            share,
            shared: shared.clone(),
            lan_ip: ip,
            port: control_port,
            db: db.clone(),
            revision: seen,
        };

        let protected = Router::new()
            .route("/api/state", get(app_state))
            .route("/api/projects", get(list_projects))
            .route("/api/previews", get(list_previews))
            .route("/api/logs", get(read_logs))
            .route("/api/logs/poll", get(poll_logs))
            .route("/api/project/start", post(project_start))
            .route("/api/project/stop", post(project_stop))
            .route("/api/process/start", post(process_start))
            .route("/api/process/stop", post(process_stop))
            .route("/api/process/restart", post(process_restart))
            .route("/api/process/fix", post(process_fix))
            .route("/api/process/dismiss", post(process_dismiss))
            .route("/api/process/input", post(process_input))
            .route("/api/process/custom", post(custom_command))
            .route("/api/open", post(open_preview))
            .route("/api/share", post(share_preview))
            .route("/api/signout", post(sign_out))
            .layer(middleware::from_fn_with_state(state.clone(), require_session));

        // The app itself, and the ways to get a session, have to be reachable
        // without one.
        let app = Router::new()
            .route("/", get(index))
            .route("/app.js", get(|| async { asset("text/javascript; charset=utf-8", include_str!("../../mobile/src/app.js")) }))
            .route("/net.js", get(|| async { asset("text/javascript; charset=utf-8", include_str!("../../mobile/src/net.js")) }))
            .route("/dom.js", get(|| async { asset("text/javascript; charset=utf-8", include_str!("../../mobile/src/dom.js")) }))
            .route("/ansi.js", get(|| async { asset("text/javascript; charset=utf-8", include_str!("../../mobile/src/ansi.js")) }))
            .route("/app.css", get(|| async { asset("text/css; charset=utf-8", include_str!("../../mobile/src/app.css")) }))
            .route("/geist.woff2", get(|| async { file("font/woff2", include_bytes!("../../mobile/src/geist.woff2")) }))
            .route("/manifest.webmanifest", get(|| async { asset("application/manifest+json", include_str!("../ui/manifest.webmanifest")) }))
            .route("/sw.js", get(|| async { asset("text/javascript; charset=utf-8", include_str!("../ui/sw.js")) }))
            .route("/icon-256.png", get(|| async { file("image/png", include_bytes!("../icons/128x128@2x.png")) }))
            .route("/icon-512.png", get(|| async { file("image/png", include_bytes!("../icons/icon.png")) }))
            .route("/api/health", get(|| async { "ok" }))
            .route("/api/session", get(session_info))
            .route("/api/pair", post(pair))
            .route("/api/login", post(login))
            .route("/api/cloud-login", post(cloud_login))
            .merge(protected)
            .layer(middleware::from_fn(cross_origin))
            .with_state(state);

        let listener = runtime
            .block_on(tokio::net::TcpListener::bind(SocketAddr::new(bind, control_port)))
            .map_err(|_| format!("Port {control_port} is in use. Another copy of DevDeck may be running."))?;
        // Port 0 means "pick one", so read back what was actually bound.
        let control_port = listener.local_addr().map(|a| a.port()).unwrap_or(control_port);

        let (tx, rx) = oneshot::channel::<()>();
        runtime.spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = rx.await;
                })
                .await;
        });

        Ok(Gateway {
            token,
            code,
            lan_ip: ip,
            bind,
            preview_base: PREVIEW_PORT_BASE,
            runtime,
            shared,
            db,
            revision,
            control_shutdown: Mutex::new(Some(tx)),
            control_port,
        })
    }

    pub fn info(&self) -> GatewayInfo {
        // Asked for again each time: a laptop changes networks.
        let base = lan_ip().or(self.lan_ip).map(|ip| format!("http://{ip}:{}", self.control_port));
        GatewayInfo {
            pair_url: base.as_ref().map(|b| format!("{b}/?t={}", self.token)),
            lan_url: base,
            code: self.code.clone(),
            port: self.control_port,
        }
    }

    /// Tell every phone that is looking that something changed.
    pub fn poke(&self) {
        self.revision.send_modify(|v| *v += 1);
    }

    /// Serve the dev server on `upstream_port` to the network.
    pub fn add_preview(&self, key: &str, upstream_port: u16) -> Result<u16, String> {
        self.remove_preview(key);

        // A server announces its address a moment before it answers there, and
        // it may only answer on one of the two loopbacks.
        let mut address = None;
        for _ in 0..12 {
            address = crate::runner::local_address(upstream_port);
            if address.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        let upstream = format!("http://{}:{upstream_port}", address.unwrap_or("127.0.0.1"));

        let (project_path, script) = keys::split(key);
        let reloader = livereload::needs_injection(script)
            .then(|| Reloader::watch(std::path::Path::new(project_path)))
            .flatten();

        let proxy: Router = ReverseProxy::new("/", &upstream).into();
        let mut app = Router::new();
        if let Some(r) = reloader.clone() {
            // Registered before the proxy so the project cannot shadow it.
            app = app.route(
                livereload::RELOAD_PATH,
                get(move || {
                    let r = r.clone();
                    async move {
                        if livereload::wait_for_change(r.subscribe()).await {
                            StatusCode::OK
                        } else {
                            StatusCode::NO_CONTENT
                        }
                    }
                }),
            );
        }
        let mut app = app.merge(proxy);
        if reloader.is_some() {
            app = app.layer(middleware::from_fn(inject_livereload));
        }
        // A closure, because the proxy router's state is `()` and the `State`
        // extractor cannot infer its way through that.
        let (shared, db, path) = (self.shared.clone(), self.db.clone(), project_path.to_string());
        let app = app.layer(middleware::from_fn(move |req: Request, next: Next| {
            let (shared, db, path) = (shared.clone(), db.clone(), path.clone());
            async move { require_preview_access(shared, db, path, req, next).await }
        }));

        // Claim a port by binding it. Another program may hold one we have
        // never handed out, and only bind() knows that.
        let bind = |port: u16| {
            let addr = SocketAddr::new(self.bind, port);
            self.runtime.block_on(tokio::net::TcpListener::bind(addr)).ok().map(|l| (l, port))
        };
        let (last, others) = {
            let shared = self.shared.lock().unwrap();
            let others: Vec<u16> = shared.last_port.iter().filter(|(k, _)| *k != key).map(|(_, p)| *p).collect();
            (shared.last_port.get(key).copied(), others)
        };
        // Its own port first, so an address open on a phone still works. After
        // a quick restart the old listener takes a moment to let go of it.
        let own = last.and_then(|port| {
            (0..6).find_map(|n| {
                if n > 0 {
                    std::thread::sleep(Duration::from_millis(50));
                }
                bind(port)
            })
        });
        // Then one that no stopped project is coming back to.
        let range = self.preview_base..self.preview_base + 200;
        let (listener, port) = own
            .or_else(|| range.clone().filter(|p| !others.contains(p)).find_map(bind))
            .or_else(|| range.clone().find_map(bind))
            .ok_or_else(|| format!("no free preview port in {}-{}", range.start, range.end - 1))?;

        let (tx, rx) = oneshot::channel::<()>();
        self.runtime.spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = rx.await;
                })
                .await;
        });

        let mut shared = self.shared.lock().unwrap();
        shared.last_port.insert(key.to_string(), port);
        shared.previews.insert(key.to_string(), Preview { port, _reloader: reloader, shutdown: Some(tx) });
        drop(shared);
        self.poke();
        Ok(port)
    }

    /// The port a script is served to the network on.
    pub fn preview_port(&self, key: &str) -> Option<u16> {
        self.shared.lock().unwrap().previews.get(key).map(|p| p.port)
    }

    pub fn remove_preview(&self, key: &str) {
        let gone = self.shared.lock().unwrap().previews.remove(key);
        if let Some(tx) = gone.and_then(|mut p| p.shutdown.take()) {
            let _ = tx.send(());
        }
    }

    pub fn shutdown(&self) {
        let all: Vec<String> = self.shared.lock().unwrap().previews.keys().cloned().collect();
        for k in all {
            self.remove_preview(&k);
        }
        if let Some(tx) = self.control_shutdown.lock().unwrap().take() {
            let _ = tx.send(());
        }
        // Phones wait on this between changes; let them go.
        self.poke();
    }
}

/// The pairing address as an SVG, which stays sharp at any size.
pub fn qr_svg(data: &str) -> Result<String, String> {
    use qrcode::render::svg;
    use qrcode::{EcLevel, QrCode};
    let code = QrCode::with_error_correction_level(data.as_bytes(), EcLevel::M)
        .map_err(|e| format!("could not make the QR code: {e}"))?;
    Ok(code
        .render::<svg::Color>()
        .min_dimensions(200, 200)
        .quiet_zone(false)
        .dark_color(svg::Color("#111113"))
        .light_color(svg::Color("#ffffff"))
        .build())
}

// ------------------------------------------------------------------ helpers

fn fail(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "error": message.into() }))).into_response()
}

fn ok() -> Response {
    Json(json!({ "ok": true })).into_response()
}

fn asset(kind: &'static str, body: &'static str) -> Response {
    // Never kept: a phone holding on to last month's app against this month's
    // computer is a bug nobody can explain.
    ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "no-cache")], body).into_response()
}

fn file(kind: &'static str, body: &'static [u8]) -> Response {
    ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "max-age=86400")], body).into_response()
}

/// Read a JSON body without insisting on its label.
///
/// The released phone app sends JSON and forgets to say so. Every command it
/// ran and every answer it typed was turned away for that.
fn body<T: serde::de::DeserializeOwned>(bytes: &Bytes) -> Result<T, Response> {
    serde_json::from_slice(bytes).map_err(|_| fail(StatusCode::BAD_REQUEST, "That request could not be read"))
}

/// Run something that blocks, off the threads that answer requests.
async fn act<T: Send + 'static>(
    st: &Control,
    f: impl FnOnce(Engine) -> Result<T, String> + Send + 'static,
) -> Result<T, Response> {
    let Some(engine) = st.engine.clone() else {
        return Err(fail(StatusCode::SERVICE_UNAVAILABLE, "DevDeck is not ready"));
    };
    match tokio::task::spawn_blocking(move || f(engine)).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(fail(StatusCode::BAD_REQUEST, e)),
        Err(_) => Err(fail(StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong on the computer")),
    }
}

fn answer(r: Result<(), Response>) -> Response {
    r.map(|_| ok()).unwrap_or_else(|e| e)
}

// ----------------------------------------------------------------- sessions

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    raw.split(';').filter_map(|c| c.trim().split_once('=')).find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
}

/// The session a request carries. The packaged app runs on its own origin, so
/// its cookies are dropped and it sends a bearer token instead.
fn session_of(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")))
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .or_else(|| cookie(headers, SESSION_COOKIE))
}

fn signed_in(db: &Mutex<Db>, headers: &HeaderMap) -> bool {
    session_of(headers).is_some_and(|t| auth::is_valid_session(&db.lock().unwrap(), &t))
}

async fn require_session(State(st): State<Control>, req: Request, next: Next) -> Response {
    if signed_in(&st.db, req.headers()) {
        next.run(req).await
    } else {
        fail(StatusCode::UNAUTHORIZED, "Connect this phone first")
    }
}

/// Hand out a session, as a cookie for a browser and in the body for the app.
fn welcome(st: &Control) -> Response {
    match auth::mint_session(&st.db.lock().unwrap()) {
        Ok(token) => ([(header::SET_COOKIE, session_cookie(&token))], Json(json!({ "ok": true, "token": token }))).into_response(),
        Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

fn session_cookie(token: &str) -> String {
    format!("{SESSION_COOKIE}={token}; Path=/; Max-Age=31536000; SameSite=Lax; HttpOnly")
}

/// Slow down guessing. Ten wrong tries in a minute, from anyone, and every
/// try is refused until the minute is over.
fn too_many(st: &Control) -> Option<Response> {
    let mut shared = st.shared.lock().unwrap();
    shared.failures.retain(|t| t.elapsed() < Duration::from_secs(60));
    (shared.failures.len() >= 10)
        .then(|| fail(StatusCode::TOO_MANY_REQUESTS, "Too many tries. Wait a minute and try again."))
}

fn wrong(st: &Control, message: impl Into<String>) -> Response {
    st.shared.lock().unwrap().failures.push(Instant::now());
    fail(StatusCode::UNAUTHORIZED, message)
}

#[derive(Deserialize)]
struct PairBody {
    code: String,
}

/// Connect a phone with the code shown on the computer.
async fn pair(State(st): State<Control>, bytes: Bytes) -> Response {
    let b: PairBody = match body(&bytes) {
        Ok(b) => b,
        Err(e) => return e,
    };
    if let Some(r) = too_many(&st) {
        return r;
    }
    if plain_code(&b.code) == plain_code(&st.code) || b.code.trim() == st.token {
        welcome(&st)
    } else {
        wrong(&st, "That code is not right. Check it on your computer.")
    }
}

#[derive(Deserialize)]
struct LoginBody {
    username: String,
    password: String,
}

async fn login(State(st): State<Control>, bytes: Bytes) -> Response {
    let b: LoginBody = match body(&bytes) {
        Ok(b) => b,
        Err(e) => return e,
    };
    if let Some(r) = too_many(&st) {
        return r;
    }
    let result = auth::login(&st.db.lock().unwrap(), &b.username, &b.password);
    match result {
        Ok(token) => ([(header::SET_COOKIE, session_cookie(&token))], Json(json!({ "ok": true, "token": token }))).into_response(),
        Err(e) => wrong(&st, e),
    }
}

#[derive(Deserialize)]
struct CloudLoginBody {
    access_token: String,
}

/// Trade a DevDeck account's token for a session on this computer.
///
/// The computer asks the account service itself whether the token is genuine
/// and whose it is, so nothing the phone claims is taken on trust and no
/// signing secret has to live here.
async fn cloud_login(State(st): State<Control>, bytes: Bytes) -> Response {
    let b: CloudLoginBody = match body(&bytes) {
        Ok(b) => b,
        Err(e) => return e,
    };
    let (cfg, owner) = {
        let db = st.db.lock().unwrap();
        match (cloud::config(&db), cloud::owner(&db)) {
            (Some(c), Some(o)) => (c, o),
            _ => return fail(StatusCode::NOT_IMPLEMENTED, "This computer is not attached to an account."),
        }
    };
    if let Some(r) = too_many(&st) {
        return r;
    }
    match tokio::task::spawn_blocking(move || cloud::verify_token(&cfg, &b.access_token)).await {
        Ok(Ok(id)) if id == owner => welcome(&st),
        Ok(Ok(_)) => fail(StatusCode::FORBIDDEN, "This computer is signed in to a different account."),
        Ok(Err(e)) => wrong(&st, e),
        Err(_) => fail(StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong on the computer"),
    }
}

async fn sign_out(State(st): State<Control>, headers: HeaderMap) -> Response {
    if let Some(t) = session_of(&headers) {
        let _ = st.db.lock().unwrap().remove_session(&t);
    }
    ([(header::SET_COOKIE, format!("{SESSION_COOKIE}=; Path=/; Max-Age=0"))], Json(json!({ "ok": true }))).into_response()
}

/// What the sign-in screen needs to know before anyone has signed in.
async fn session_info(State(st): State<Control>, headers: HeaderMap) -> Json<serde_json::Value> {
    let authenticated = signed_in(&st.db, &headers);
    let db = st.db.lock().unwrap();
    // Only offered once this computer has an owner; before that there is no
    // account to match a token against. Both values are public by design.
    let cloud = cloud::config(&db)
        .filter(|_| cloud::owner(&db).is_some())
        .map(|c| json!({ "url": c.url, "anon_key": c.anon_key }));
    Json(json!({
        "authenticated": authenticated,
        "has_account": auth::has_account(&db),
        "username": auth::username(&db),
        "computer": authenticated.then(crate::system::hostname),
        "cloud": cloud,
    }))
}

#[derive(Deserialize)]
struct PairQuery {
    t: Option<String>,
}

/// The app. A `?t=` from the QR code is traded for a session on the way in.
async fn index(State(st): State<Control>, Query(q): Query<PairQuery>) -> Response {
    if let Some(t) = q.t {
        if let Some(r) = too_many(&st) {
            return r;
        }
        if t != st.token {
            st.shared.lock().unwrap().failures.push(Instant::now());
            // Not an error page: an old QR code is an ordinary thing to have.
            return Redirect::to("/#expired").into_response();
        }
        let session = auth::mint_session(&st.db.lock().unwrap()).unwrap_or_default();
        return ([(header::SET_COOKIE, session_cookie(&session))], Redirect::to("/")).into_response();
    }
    let mut res = Html(include_str!("../../mobile/src/index.html")).into_response();
    let h = res.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; img-src 'self' data:; style-src 'self'; connect-src 'self' https:; frame-ancestors 'none'",
        ),
    );
    res
}

/// Let the packaged app call the gateway from its own origin, and nobody else.
async fn cross_origin(req: Request, next: Next) -> Response {
    let origin = req
        .headers()
        .get(header::ORIGIN)
        .filter(|o| APP_ORIGINS.iter().any(|a| o.as_bytes() == a.as_bytes()))
        .cloned();
    let mut res = if req.method() == Method::OPTIONS {
        StatusCode::NO_CONTENT.into_response()
    } else {
        next.run(req).await
    };
    let h = res.headers_mut();
    h.append(header::VARY, HeaderValue::from_static("Origin"));
    if let Some(origin) = origin {
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        h.insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("GET, POST, OPTIONS"));
        h.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("Authorization, Content-Type"));
        h.insert(header::ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static("86400"));
    }
    res
}

// ----------------------------------------------------------------- projects

#[derive(Deserialize)]
struct KeyQuery {
    key: String,
}

#[derive(Deserialize)]
struct PathQuery {
    path: String,
}

/// The projects as the phone sees them.
///
/// `port` and `url` point at the gateway, because the dev server's own port is
/// not reachable from outside. Released apps read those two, so they stay.
async fn project_rows(st: &Control) -> Result<serde_json::Value, Response> {
    let views = act(st, |e| Ok(e.projects())).await?;
    let host = st.lan_ip.map(|i| i.to_string()).unwrap_or_else(|| "127.0.0.1".into());
    let ports: HashMap<String, u16> =
        st.shared.lock().unwrap().previews.iter().map(|(k, p)| (k.clone(), p.port)).collect();
    let mut rows: Vec<serde_json::Value> = Vec::new();
    for v in views.into_iter().filter(|v| !v.hidden) {
        let mut row = serde_json::to_value(v).unwrap_or_default();
        let mut any = false;
        for s in row["scripts"].as_array_mut().into_iter().flatten() {
            let port = s["key"].as_str().and_then(|k| ports.get(k)).copied();
            any |= port.is_some();
            s["local_port"] = s["port"].take();
            s["port"] = json!(port);
            s["url"] = json!(port.map(|p| format!("http://{host}:{p}")));
        }
        row["can_open"] = json!(any);
        rows.push(row);
    }
    // What is live is what you came for.
    rows.sort_by_key(|r| !r["running"].as_bool().unwrap_or(false));
    Ok(json!(rows))
}

async fn list_projects(State(st): State<Control>) -> Response {
    project_rows(&st).await.map(|r| Json(r).into_response()).unwrap_or_else(|e| e)
}

#[derive(Deserialize)]
struct StateQuery {
    /// Wait until something is newer than this.
    after: Option<u64>,
}

/// Everything the phone shows. With `after`, answers as soon as it changes.
async fn app_state(State(st): State<Control>, Query(q): Query<StateQuery>) -> Response {
    let mut seen = st.revision.clone();
    if let Some(after) = q.after {
        let _ = tokio::time::timeout(Duration::from_secs(25), seen.wait_for(|v| *v != after)).await;
        // One press causes several changes. Let them settle into one answer.
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    let revision = *seen.borrow();
    match project_rows(&st).await {
        Ok(rows) => Json(json!({
            "revision": revision,
            "computer": crate::system::hostname(),
            "version": env!("CARGO_PKG_VERSION"),
            // So a phone that came in from outside finds the short way at home.
            "address": st.lan_ip.map(|ip| format!("http://{ip}:{}", st.port)),
            "projects": rows,
        }))
        .into_response(),
        Err(e) => e,
    }
}

async fn list_previews(State(st): State<Control>) -> Json<serde_json::Value> {
    let host = st.lan_ip.map(|i| i.to_string()).unwrap_or_else(|| "127.0.0.1".into());
    let shared = st.shared.lock().unwrap();
    Json(json!(shared
        .previews
        .iter()
        .map(|(k, p)| json!({ "key": k, "port": p.port, "url": format!("http://{host}:{}", p.port) }))
        .collect::<Vec<_>>()))
}

async fn project_start(State(st): State<Control>, Query(q): Query<PathQuery>) -> Response {
    answer(act(&st, move |e| e.start_project(&q.path)).await)
}

async fn project_stop(State(st): State<Control>, Query(q): Query<PathQuery>) -> Response {
    answer(act(&st, move |e| Ok(e.stop_project(&q.path))).await)
}

async fn process_start(State(st): State<Control>, Query(q): Query<KeyQuery>) -> Response {
    answer(act(&st, move |e| e.start_script(&q.key)).await)
}

async fn process_stop(State(st): State<Control>, Query(q): Query<KeyQuery>) -> Response {
    answer(act(&st, move |e| Ok(e.stop(&q.key))).await)
}

async fn process_restart(State(st): State<Control>, Query(q): Query<KeyQuery>) -> Response {
    answer(act(&st, move |e| e.restart(&q.key)).await)
}

async fn process_fix(State(st): State<Control>, Query(q): Query<KeyQuery>) -> Response {
    answer(act(&st, move |e| e.fix(&q.key)).await)
}

async fn process_dismiss(State(st): State<Control>, Query(q): Query<KeyQuery>) -> Response {
    answer(act(&st, move |e| Ok(e.dismiss_problem(&q.key))).await)
}

#[derive(Deserialize)]
struct InputBody {
    key: String,
    text: String,
}

/// Type a line into a running script. Tools ask questions, and a phone that
/// cannot answer leaves them stuck.
async fn process_input(State(st): State<Control>, bytes: Bytes) -> Response {
    match body::<InputBody>(&bytes) {
        Ok(b) => answer(act(&st, move |e| e.runner().input(&b.key, &b.text)).await),
        Err(e) => e,
    }
}

#[derive(Deserialize)]
struct CustomBody {
    path: String,
    command: String,
}

/// Run a command in a project. The engine refuses folders it has not scanned.
async fn custom_command(State(st): State<Control>, bytes: Bytes) -> Response {
    let b: CustomBody = match body(&bytes) {
        Ok(b) => b,
        Err(e) => return e,
    };
    match act(&st, move |e| e.run_command(&b.path, &b.command)).await {
        Ok(key) => Json(json!({ "ok": true, "key": key })).into_response(),
        Err(e) => e,
    }
}

// --------------------------------------------------------------------- logs

#[derive(Deserialize)]
struct LogQuery {
    key: String,
    /// Only lines newer than this one.
    after: Option<u64>,
}

async fn read_logs(State(st): State<Control>, Query(q): Query<LogQuery>) -> Response {
    Json(st.log.since(&q.key, q.after)).into_response()
}

/// Wait for new output, then return it. Unlike a WebSocket this survives a
/// phone changing networks, and the page needs nothing but `fetch`.
async fn poll_logs(State(st): State<Control>, Query(q): Query<LogQuery>) -> Response {
    // Listening starts before looking, or a line written between the two is
    // not seen until the next one.
    let mut rx = st.log.subscribe();
    let ready = st.log.since(&q.key, q.after);
    if !ready.is_empty() {
        return Json(ready).into_response();
    }
    let _ = tokio::time::timeout(Duration::from_secs(25), async {
        use tokio::sync::broadcast::error::RecvError;
        loop {
            match rx.recv().await {
                Ok(key) if key != q.key => continue,
                Ok(_) | Err(RecvError::Lagged(_)) | Err(RecvError::Closed) => return,
            }
        }
    })
    .await;
    Json(st.log.since(&q.key, q.after)).into_response()
}

// ----------------------------------------------------------------- previews

/// Did this request come through the tunnel rather than the local network?
fn from_outside(headers: &HeaderMap) -> bool {
    headers.contains_key("cf-ray")
        || headers.get(header::HOST).and_then(|h| h.to_str().ok()).is_some_and(|h| h.ends_with(".trycloudflare.com"))
}

/// An address the phone can open for a running script, from where it is.
async fn open_preview(State(st): State<Control>, Query(q): Query<KeyQuery>, headers: HeaderMap) -> Response {
    let Some(port) = st.shared.lock().unwrap().previews.get(&q.key).map(|p| p.port) else {
        return fail(StatusCode::NOT_FOUND, "That is not running, or has no page to open.");
    };
    if from_outside(&headers) {
        return outside_url(&st, &q.key, port).await;
    }
    // The name the phone already reached us by is one that works for it.
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .map(|h| h.rsplit_once(':').map(|(h, _)| h).unwrap_or(h).to_string())
        .unwrap_or_else(|| st.lan_ip.map(|i| i.to_string()).unwrap_or_else(|| "127.0.0.1".into()));
    let url = with_key(&st, &q.key, format!("http://{host}:{port}/"));
    Json(json!({ "url": url })).into_response()
}

/// As above, but always a public address. Released apps ask for this one.
async fn share_preview(State(st): State<Control>, Query(q): Query<KeyQuery>) -> Response {
    let Some(port) = st.shared.lock().unwrap().previews.get(&q.key).map(|p| p.port) else {
        return fail(StatusCode::NOT_FOUND, "That is not running, or has no page to open.");
    };
    outside_url(&st, &q.key, port).await
}

async fn outside_url(st: &Control, key: &str, port: u16) -> Response {
    let Some(share) = st.share.clone() else {
        return fail(StatusCode::SERVICE_UNAVAILABLE, "DevDeck is not ready");
    };
    match tokio::task::spawn_blocking(move || share(port)).await {
        Ok(Ok(url)) => Json(json!({ "url": with_key(st, key, format!("{url}/")) })).into_response(),
        Ok(Err(e)) => fail(StatusCode::BAD_GATEWAY, e),
        Err(_) => fail(StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong on the computer"),
    }
}

/// A private project's link has to carry its own permission, or the owner
/// opens it and is turned away by their own computer.
fn with_key(st: &Control, key: &str, url: String) -> String {
    let path = keys::path_of(key);
    if auth::visibility_of(&st.db.lock().unwrap(), key) == Visibility::Public {
        return url;
    }
    let k = st.shared.lock().unwrap().key_for(path);
    format!("{url}?{PREVIEW_KEY_PARAM}={k}")
}

fn query_param(req: &Request, name: &str) -> Option<String> {
    req.uri().query()?.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == name).then(|| v.to_string())
    })
}

/// Gate one project's page unless its owner made it public.
async fn require_preview_access(
    shared: Arc<Mutex<Shared>>,
    db: Arc<Mutex<Db>>,
    path: String,
    req: Request,
    next: Next,
) -> Response {
    // Decided before any await: a lock held across one cannot be sent between
    // threads, which axum needs.
    let public = auth::visibility_of(&db.lock().unwrap(), &path) == Visibility::Public;
    if public || signed_in(&db, req.headers()) {
        return next.run(req).await;
    }
    let from_query = query_param(&req, PREVIEW_KEY_PARAM);
    let offered = from_query.clone().or_else(|| cookie(req.headers(), PREVIEW_COOKIE));
    let fits = offered.is_some() && shared.lock().unwrap().keys.get(&path) == offered.as_ref();
    if !fits {
        return (StatusCode::UNAUTHORIZED, Html(include_str!("../ui/private.html"))).into_response();
    }
    // The released app shows previews in a frame, where only a cookie marked
    // None is kept, and that needs https. On the local network there is no
    // https, so there it has to be Lax or the browser drops it.
    let flags = if from_outside(req.headers()) { "SameSite=None; Secure" } else { "SameSite=Lax" };
    let mut res = next.run(req).await;
    if let Some(k) = from_query {
        if let Ok(v) = HeaderValue::from_str(&format!("{PREVIEW_COOKIE}={k}; Path=/; Max-Age=86400; HttpOnly; {flags}")) {
            res.headers_mut().append(header::SET_COOKIE, v);
        }
    }
    res
}

/// Add the reload client to pages of projects that have none of their own.
/// Skips compressed bodies, which editing would corrupt.
async fn inject_livereload(req: Request, next: Next) -> Response {
    let (mut parts, body) = next.run(req).await.into_parts();
    let is_html = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/html"));
    if !is_html || parts.headers.contains_key(header::CONTENT_ENCODING) {
        return Response::from_parts(parts, body);
    }
    let Ok(bytes) = axum::body::to_bytes(body, 8 * 1024 * 1024).await else {
        return fail(StatusCode::BAD_GATEWAY, "That page is too large to show");
    };
    let page = livereload::inject(&String::from_utf8_lossy(&bytes));
    // The page grew, so its old length is wrong.
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(page))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{Ipv4Addr, TcpListener as StdListener, TcpStream};

    const CRLF: &str = "\r\n";

    /// Minimal upstream that answers one fixed body, standing in for a dev server.
    fn spawn_upstream(body: &'static str) -> u16 {
        let l = StdListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in l.incoming().take(8) {
                let Ok(mut s) = stream else { continue };
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = s.write_all(resp.as_bytes());
            }
        });
        port
    }

    fn get(port: u16, path: &str) -> String {
        let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        s.write_all(
            format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").as_bytes(),
        )
        .unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    }

    /// Byte-level fetch, for responses that are not valid UTF-8 (PNG icons).
    fn get_bytes(port: u16, path: &str) -> Vec<u8> {
        let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        s.write_all(
            format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").as_bytes(),
        )
        .unwrap();
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out);
        out
    }

    /// GET with a session cookie attached.
    fn get_auth(port: u16, path: &str, cookie: &str) -> String {
        let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        s.write_all(
            format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: devdeck_session={cookie}\r\nConnection: close\r\n\r\n").as_bytes(),
        )
        .unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    }

    /// Upstream that answers with an HTML document.
    fn spawn_html_upstream() -> u16 {
        let l = StdListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in l.incoming().take(8) {
                let Ok(mut s) = stream else { continue };
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf);
                let body = "<html><body><h1>static site</h1></body></html>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = s.write_all(resp.as_bytes());
            }
        });
        port
    }

    /// A gateway with nothing behind it, and a session to use it with.
    fn test_gateway() -> (Gateway, String) {
        let (gw, _, token) = gateway_with(Registry::default());
        (gw, token)
    }

    fn gateway_with(log: Registry) -> (Gateway, Arc<Mutex<Db>>, String) {
        // Loopback and port 0 keep the test off the wildcard address, which
        // would raise a Windows Firewall prompt on every run.
        let db = Arc::new(Mutex::new(Db::open_in_memory().unwrap()));
        let token = auth::mint_session(&db.lock().unwrap()).unwrap();
        let mut gw = Gateway::start_on(IpAddr::V4(Ipv4Addr::LOCALHOST), 0, db.clone(), log, None, None).unwrap();
        // Ports of its own, so tests running side by side cannot take them.
        static NEXT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0);
        gw.preview_base = 20_000 + 200 * (NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 40);
        (gw, db, token)
    }

    fn send(port: u16, method: &str, path: &str, headers: &[&str], body: &str) -> String {
        let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        let extra: String = headers.iter().map(|h| format!("{h}{CRLF}")).collect();
        s.write_all(
            format!("{method} {path} HTTP/1.1{CRLF}Host: 127.0.0.1{CRLF}{extra}Content-Length: {}{CRLF}Connection: close{CRLF}{CRLF}{body}", body.len()).as_bytes(),
        )
        .unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    }

    #[test]
    fn proxies_an_upstream_dev_server() {
        let (gw, token) = test_gateway();
        let port = gw.add_preview("proj:dev", spawn_upstream("hello from vite")).unwrap();
        let resp = get_auth(port, "/", &token);
        assert!(resp.contains("200 OK") && resp.contains("hello from vite"), "{resp}");
    }

    #[test]
    fn reaches_a_server_that_only_listens_on_ipv6() {
        // What Vite does on a machine where localhost means ::1.
        let Ok(l) = StdListener::bind("[::1]:0") else { return };
        let upstream = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut s in l.incoming().take(4).flatten() {
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nsix");
            }
        });
        let (gw, token) = test_gateway();
        let port = gw.add_preview("proj:dev", upstream).unwrap();
        assert!(get_auth(port, "/", &token).contains("six"));
    }

    #[test]
    fn each_project_gets_its_own_port_and_keeps_it() {
        let (gw, _) = test_gateway();
        let a = gw.add_preview("a:dev", spawn_upstream("a")).unwrap();
        let b = gw.add_preview("b:dev", spawn_upstream("b")).unwrap();
        assert_ne!(a, b);
        gw.remove_preview("a:dev");
        assert_eq!(gw.preview_port("a:dev"), None);
        std::thread::sleep(Duration::from_millis(100));
        // Another project starting in between must not take its place.
        let c = gw.add_preview("c:dev", spawn_upstream("c")).unwrap();
        assert!(c != a && c != b, "took the address of a project that was only stopped");
        assert_eq!(gw.add_preview("a:dev", spawn_upstream("a")).unwrap(), a, "moved after a restart");
        // And again at once, before the old listener has let go.
        assert_eq!(gw.add_preview("a:dev", spawn_upstream("a")).unwrap(), a, "moved after a quick restart");
    }

    // ------------------------------------------------------ who gets in

    /// The whole surface, listed, so that a new route is a decision.
    #[test]
    fn nothing_answers_without_a_session() {
        let (gw, _) = test_gateway();
        for path in ["/api/state", "/api/projects", "/api/previews", "/api/logs?key=a", "/api/logs/poll?key=a"] {
            let r = get(gw.control_port, path);
            assert!(r.contains(" 401 "), "{path} answered a stranger: {r}");
        }
        for path in [
            "/api/project/start?path=a", "/api/project/stop?path=a", "/api/process/start?key=a", "/api/process/stop?key=a",
            "/api/process/restart?key=a", "/api/process/fix?key=a", "/api/process/input", "/api/process/custom",
            "/api/open?key=a", "/api/share?key=a",
        ] {
            let r = send(gw.control_port, "POST", path, &[], "{}");
            assert!(r.contains(" 401 "), "{path} answered a stranger: {r}");
        }
    }

    #[test]
    fn a_private_project_refuses_strangers_even_without_an_account() {
        let (gw, _) = test_gateway();
        let port = gw.add_preview("secret:dev", spawn_upstream("top secret")).unwrap();
        let r = get(port, "/");
        assert!(r.contains(" 401 ") && !r.contains("top secret"), "{r}");
    }

    #[test]
    fn a_public_project_is_open_to_anyone() {
        let (gw, db, _) = gateway_with(Registry::default());
        auth::set_visibility(&db.lock().unwrap(), "demo:dev", Visibility::Public).unwrap();
        let port = gw.add_preview("demo:dev", spawn_upstream("client demo")).unwrap();
        assert!(get(port, "/").contains("client demo"));
    }

    #[test]
    fn other_websites_get_no_permission_and_the_app_does() {
        let (gw, _) = test_gateway();
        let site = send(gw.control_port, "OPTIONS", "/api/process/custom", &["Origin: https://evil.example"], "");
        assert!(!site.to_lowercase().contains("access-control-allow-origin"), "{site}");
        for app in APP_ORIGINS {
            let r = send(gw.control_port, "OPTIONS", "/api/state", &[&format!("Origin: {app}")], "").to_lowercase();
            assert!(r.contains(&format!("access-control-allow-origin: {app}")), "{r}");
            assert!(r.contains("authorization"), "{r}");
        }
    }

    // --------------------------------------------------------- pairing

    fn token_in(r: &str) -> String {
        r.split("\"token\":\"").nth(1).and_then(|t| t.split('"').next()).unwrap_or("").to_string()
    }

    #[test]
    fn a_typed_code_connects_however_it_is_typed() {
        let (gw, _) = test_gateway();
        let typed = gw.info().code.to_lowercase().replace('-', " ");
        let r = send(gw.control_port, "POST", "/api/pair", &[], &json!({ "code": typed }).to_string());
        let token = token_in(&r);
        assert_eq!(token.len(), 64, "{r}");
        assert!(get_bearer(gw.control_port, "/api/previews", &token).contains("200 OK"));
    }

    #[test]
    fn guessing_the_code_is_cut_short() {
        let (gw, _) = test_gateway();
        let guess = || send(gw.control_port, "POST", "/api/pair", &[], r#"{"code":"AAAA-AAAA"}"#);
        for _ in 0..10 {
            assert!(guess().contains(" 401 "));
        }
        assert!(guess().contains(" 429 "));
        let right = json!({ "code": gw.info().code }).to_string();
        assert!(send(gw.control_port, "POST", "/api/pair", &[], &right).contains(" 429 "), "the limit can be walked around");
    }

    #[test]
    fn the_qr_code_signs_a_browser_in_and_an_old_one_does_not() {
        let (gw, _) = test_gateway();
        let r = get(gw.control_port, &format!("/?t={}", gw.token));
        assert!(r.contains("303") && r.contains(SESSION_COOKIE) && r.contains("HttpOnly"), "{r}");
        let old = get(gw.control_port, "/?t=from-yesterday");
        assert!(old.contains("/#expired") && !old.contains(SESSION_COOKIE), "{old}");
    }

    #[test]
    fn codes_have_no_letters_people_mix_up() {
        for _ in 0..50 {
            let c = pairing_code();
            assert_eq!(c.len(), 9);
            assert!(!c.contains(['0', 'O', '1', 'I', 'L']), "{c}");
        }
    }

    #[test]
    fn signing_out_ends_only_this_phone() {
        let (gw, db, mine) = gateway_with(Registry::default());
        let other = auth::mint_session(&db.lock().unwrap()).unwrap();
        send(gw.control_port, "POST", "/api/signout", &[&format!("Authorization: Bearer {mine}")], "");
        assert!(get_bearer(gw.control_port, "/api/previews", &mine).contains(" 401 "));
        assert!(get_bearer(gw.control_port, "/api/previews", &other).contains("200 OK"));
    }

    #[test]
    fn a_password_change_ends_old_sessions() {
        let (gw, db, _) = gateway_with(Registry::default());
        auth::set_account(&db.lock().unwrap(), "upe", "correct-horse").unwrap();
        // The released app does not label its JSON. It has to work anyway.
        let r = send(gw.control_port, "POST", "/api/login", &[], r#"{"username":"upe","password":"correct-horse"}"#);
        let token = token_in(&r);
        assert!(get_bearer(gw.control_port, "/api/previews", &token).contains("200 OK"), "{r}");
        auth::set_account(&db.lock().unwrap(), "upe", "a-brand-new-one").unwrap();
        assert!(get_bearer(gw.control_port, "/api/previews", &token).contains(" 401 "));
    }

    #[test]
    fn an_account_cannot_be_used_where_none_is_attached() {
        let (gw, _) = test_gateway();
        let r = send(gw.control_port, "POST", "/api/cloud-login", &[], r#"{"access_token":"anything"}"#);
        assert!(r.contains(" 501 "), "{r}");
        let info = get(gw.control_port, "/api/session");
        assert!(info.contains("\"cloud\":null") && info.contains("\"computer\":null"), "{info}");
    }

    // ----------------------------------------------------- preview links

    #[test]
    fn opening_gives_an_address_that_works_on_its_own() {
        let (gw, token) = test_gateway();
        gw.add_preview("secret:dev:web", spawn_upstream("top secret")).unwrap();
        let r = send(gw.control_port, "POST", "/api/open?key=secret%3Adev%3Aweb", &[&format!("Authorization: Bearer {token}")], "");
        let url = r.split("\"url\":\"").nth(1).and_then(|u| u.split('"').next()).expect("no url").to_string();
        let port: u16 = url.split(':').nth(2).unwrap().split('/').next().unwrap().parse().unwrap();
        let query = url.split("/?").nth(1).unwrap();
        let page = get(port, &format!("/?{query}"));
        assert!(page.contains("top secret"), "{page}");
        // The page's own requests come without the key, so it has to be a
        // cookie, and one a browser keeps without https.
        assert!(page.contains(PREVIEW_COOKIE) && page.contains("SameSite=Lax") && !page.contains("Secure"), "{page}");
    }

    #[test]
    fn a_key_opens_one_project_and_no_other() {
        let (gw, _) = test_gateway();
        let port = gw.add_preview("secret:dev", spawn_upstream("top secret")).unwrap();
        let other = gw.shared.lock().unwrap().key_for("some-other-project");
        for key in [other.as_str(), "not-a-real-key", ""] {
            let r = get(port, &format!("/?{PREVIEW_KEY_PARAM}={key}"));
            assert!(r.contains(" 401 ") && !r.contains("top secret"), "{key}: {r}");
        }
    }

    // ------------------------------------------------------------- app

    #[test]
    fn serves_the_installable_app() {
        let (gw, _) = test_gateway();
        let port = gw.control_port;
        let shell = get(port, "/");
        assert!(shell.contains("200 OK") && shell.contains("manifest.webmanifest"), "{shell}");
        assert!(shell.to_lowercase().contains("content-security-policy"), "no policy on the page");
        for (path, kind) in [("/app.js", "text/javascript"), ("/net.js", "text/javascript"), ("/dom.js", "text/javascript"), ("/ansi.js", "text/javascript"), ("/app.css", "text/css"), ("/manifest.webmanifest", "application/manifest+json"), ("/sw.js", "text/javascript")] {
            let r = get(port, path);
            assert!(r.contains("200 OK") && r.contains(kind), "{path}: {}", &r[..r.len().min(200)]);
        }
        for (path, magic) in [("/icon-256.png", &b"PNG"[..]), ("/icon-512.png", b"PNG"), ("/geist.woff2", b"wOF2")] {
            let raw = get_bytes(port, path);
            assert!(raw.windows(magic.len()).any(|w| w == magic), "{path} did not arrive whole");
        }
    }

    #[test]
    fn a_php_project_gets_the_live_reload_client() {
        let (gw, token) = test_gateway();
        // A directory of our own, not the shared temp root. Watching that
        // recursively means watching every file every other process has left
        // there, which on a CI runner is enough to exhaust the kernel's
        // inotify limit - the watch then fails, nothing is injected, and the
        // failure looks like a bug in the injector.
        let dir = std::env::temp_dir().join(format!(
            "devdeck-livereload-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let key = format!("{}:php serve", dir.display());
        let port = gw.add_preview(&key, spawn_html_upstream()).unwrap();

        let resp = get_auth(port, "/", &token);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(resp.contains("200 OK"), "not served: {resp}");
        assert!(resp.contains("static site"), "original content lost");
        assert!(
            resp.contains(crate::livereload::RELOAD_PATH),
            "live-reload client was not injected: {resp}"
        );
    }

    #[test]
    fn a_framework_project_is_left_alone() {
        // Vite ships its own HMR; injecting would cause double reloads.
        let (gw, token) = test_gateway();
        let key = format!("{}:dev", std::env::temp_dir().display());
        let port = gw.add_preview(&key, spawn_html_upstream()).unwrap();

        let resp = get_auth(port, "/", &token);
        assert!(resp.contains("static site"));
        assert!(
            !resp.contains(crate::livereload::RELOAD_PATH),
            "injected into a project that hot-reloads itself"
        );
    }

    #[test]
    fn injection_does_not_touch_non_html_responses() {
        let (gw, token) = test_gateway();
        let key = format!("{}:php serve", std::env::temp_dir().display());
        // spawn_upstream serves text/plain.
        let port = gw.add_preview(&key, spawn_upstream("body { color: red }")).unwrap();

        let resp = get_auth(port, "/site.css", &token);
        assert!(resp.contains("body { color: red }"));
        assert!(!resp.contains(crate::livereload::RELOAD_PATH), "injected into CSS");
    }

    // ------------------------------------------------------------ logs

    #[test]
    fn serves_a_log_and_only_what_is_new_of_it() {
        let log = Registry::default();
        let (gw, _, token) = gateway_with(log.clone());
        log.begin("proj:dev", "npm run dev");
        for i in 0..4 {
            log.append("proj:dev", "stderr", &format!("line {i}"), false);
        }
        let all = get_auth(gw.control_port, "/api/logs?key=proj%3Adev", &token);
        assert!(all.contains("line 0") && all.contains("stderr"), "{all}");
        let new = get_auth(gw.control_port, "/api/logs?key=proj%3Adev&after=2", &token);
        assert!(new.contains("line 3") && !new.contains("line 0"), "{new}");
        let none = get_auth(gw.control_port, "/api/logs?key=ghost%3Adev", &token);
        assert!(none.contains("200 OK") && none.contains("[]"), "{none}");
    }

    #[test]
    fn a_waiting_phone_hears_about_a_new_line() {
        let log = Registry::default();
        let (gw, _, token) = gateway_with(log.clone());
        log.begin("proj:dev", "npm run dev");
        let port = gw.control_port;
        let waiting = std::thread::spawn(move || get_auth(port, "/api/logs/poll?key=proj%3Adev", &token));
        std::thread::sleep(Duration::from_millis(300));
        log.append("proj:dev", "stdout", "ready in 200 ms", false);
        assert!(waiting.join().unwrap().contains("ready in 200 ms"));
    }

    #[test]
    fn control_is_refused_when_there_is_no_app_behind_it() {
        let (gw, token) = test_gateway();
        let r = send(gw.control_port, "POST", "/api/process/stop?key=a", &[&format!("Authorization: Bearer {token}")], "");
        assert!(r.contains(" 503 "), "{r}");
    }

    /// GET with an Authorization header, as the packaged app sends.
    fn get_bearer(port: u16, path: &str, token: &str) -> String {
        let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        s.write_all(
            format!("GET {path} HTTP/1.1{CRLF}Host: 127.0.0.1{CRLF}Authorization: Bearer {token}{CRLF}Connection: close{CRLF}{CRLF}").as_bytes(),
        )
        .unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    }
}
