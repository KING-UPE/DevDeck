//! Serves a folder of plain pages: a project with an `index.html` and nothing
//! to run it.
//!
//! This used to be `npx live-server`, which needed Node.js, downloaded an
//! abandoned package the first time, and answered the whole network. The app
//! already carries a web server, so it runs a second copy of itself with
//! `--serve` instead. That keeps it a script like any other: it has output, it
//! can be stopped, and it ends with its row.

use crate::livereload::{self, Reloader};
use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What the project's script says. [`crate::runner`] knows it by this name.
pub const COMMAND: &str = "devdeck serve";
const FLAG: &str = "--serve";

/// The command that runs [`serve`] in the folder it is started in.
pub fn command() -> std::io::Result<std::process::Command> {
    let mut cmd = std::process::Command::new(std::env::current_exe()?);
    cmd.arg(FLAG);
    crate::system::hide_window(&mut cmd);
    Ok(cmd)
}

/// Was this process started to serve a folder, not to be the app?
pub fn asked() -> bool {
    std::env::args().nth(1).as_deref() == Some(FLAG)
}

/// Serve the current folder until stopped.
pub fn serve() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("no runtime");
    runtime.block_on(async {
        let root = match std::env::current_dir().and_then(|d| d.canonicalize()) {
            Ok(d) => d,
            Err(e) => return eprintln!("Error: this folder cannot be read: {e}"),
        };
        // The usual port, or the next free one. Only this computer can reach it.
        let mut listener = None;
        for port in (8080..8100).chain([0]) {
            if let Ok(l) = tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
                listener = Some(l);
                break;
            }
        }
        let Some(listener) = listener else { return eprintln!("Error: no port is free") };
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        println!("Serving this folder on http://localhost:{port}");
        println!("Pages reload when a file changes.");
        if let Err(e) = axum::serve(listener, router(root)).await {
            eprintln!("Error: {e}");
        }
    });
}

fn router(root: PathBuf) -> Router {
    let watcher = Reloader::watch(&root);
    let changes = get(move || {
        let watcher: Option<Arc<Reloader>> = watcher.clone();
        async move {
            match watcher {
                Some(w) if livereload::wait_for_change(w.subscribe()).await => StatusCode::OK,
                Some(_) => StatusCode::NO_CONTENT,
                // Nothing to wait for, so do not let the page ask in a loop.
                None => StatusCode::NOT_FOUND,
            }
        }
    });
    Router::new().route(livereload::RELOAD_PATH, changes).fallback(get(page)).with_state(Arc::new(root))
}

async fn page(State(root): State<Arc<PathBuf>>, uri: Uri, headers: HeaderMap) -> Response {
    let path = uri.path().to_string();
    let found = tokio::task::spawn_blocking(move || find(&root, &path).map(|f| (std::fs::read(&f), f)).ok_or((root, path))).await;
    match found {
        Ok(Ok((Ok(bytes), file))) => answer(&file, bytes, &headers),
        Ok(Err((root, path))) => {
            // `/docs` for a folder: without the slash its links would break.
            if !path.ends_with('/') && find(&root, &format!("{path}/")).is_some() {
                return (StatusCode::FOUND, [(header::LOCATION, format!("{path}/"))]).into_response();
            }
            println!("Not found: {path}");
            let own = std::fs::read(root.join("404.html")).unwrap_or_else(|_| b"<!doctype html><title>Not found</title><p>There is no file at this address.".to_vec());
            let mut r = answer(Path::new("404.html"), own, &HeaderMap::new());
            *r.status_mut() = StatusCode::NOT_FOUND;
            r
        }
        _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// The file behind an address, if it is one this folder should hand out.
fn find(root: &Path, path: &str) -> Option<PathBuf> {
    let mut file = root.to_path_buf();
    for part in decode(path)?.split('/').filter(|p| !p.is_empty()) {
        // `.env` and `.git` are in the folder, and are not part of the site.
        if (part.starts_with('.') && part != ".well-known") || part.contains(['\\', ':']) {
            return None;
        }
        file.push(part);
    }
    if file.is_dir() {
        if !path.ends_with('/') {
            return None;
        }
        file.push("index.html");
    } else if !file.is_file() && file.extension().is_none() {
        file.set_extension("html");
    }
    // A link inside the folder can still point out of it.
    let file = file.canonicalize().ok()?;
    (file.is_file() && file.starts_with(root)).then_some(file)
}

fn decode(path: &str) -> Option<String> {
    let mut out = Vec::with_capacity(path.len());
    let mut bytes = path.bytes();
    while let Some(b) = bytes.next() {
        out.push(if b == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?
        } else {
            b
        });
    }
    String::from_utf8(out).ok()
}

fn answer(file: &Path, bytes: Vec<u8>, headers: &HeaderMap) -> Response {
    let kind = kind_of(file);
    let base = [(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "no-store"), (header::ACCEPT_RANGES, "bytes")];
    if kind.starts_with("text/html") {
        return (base, livereload::inject(&String::from_utf8_lossy(&bytes))).into_response();
    }
    // Browsers ask for video in pieces, and Safari plays nothing without them.
    let total = bytes.len();
    let range = headers.get(header::RANGE).and_then(|r| r.to_str().ok()).and_then(|r| piece(r, total));
    match range {
        Some((from, to)) => (
            StatusCode::PARTIAL_CONTENT,
            base,
            [(header::CONTENT_RANGE, format!("bytes {from}-{to}/{total}"))],
            Body::from(bytes[from..=to].to_vec()),
        )
            .into_response(),
        None => (base, Body::from(bytes)).into_response(),
    }
}

/// `bytes=100-199`, `bytes=100-` and `bytes=-100`.
fn piece(range: &str, total: usize) -> Option<(usize, usize)> {
    let (from, to) = range.strip_prefix("bytes=")?.split_once('-')?;
    let last = total.checked_sub(1)?;
    let (from, to) = match (from.parse::<usize>(), to.parse::<usize>()) {
        (Ok(f), Ok(t)) => (f, t.min(last)),
        (Ok(f), Err(_)) if to.is_empty() => (f, last),
        (Err(_), Ok(n)) if from.is_empty() && n > 0 => (total.saturating_sub(n), last),
        _ => return None,
    };
    (from <= to).then_some((from, to))
}

fn kind_of(file: &Path) -> &'static str {
    let ext = file.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "txt" | "md" => "text/plain; charset=utf-8",
        "xml" => "application/xml",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "pdf" => "application/pdf",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("devdeck-site-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("docs")).unwrap();
        std::fs::create_dir_all(d.join(".git")).unwrap();
        for (f, t) in [("index.html", "<body>home</body>"), ("about us.html", "about"), ("docs/index.html", "docs"), (".env", "KEY=1"), (".git/config", "x"), ("a.css", "body{}")] {
            std::fs::write(d.join(f), t).unwrap();
        }
        d.canonicalize().unwrap()
    }

    #[test]
    fn finds_pages_the_way_a_host_does() {
        let d = site("find");
        assert_eq!(find(&d, "/"), Some(d.join("index.html")));
        assert_eq!(find(&d, "/a.css"), Some(d.join("a.css")));
        assert_eq!(find(&d, "/about%20us"), Some(d.join("about us.html")), "the ending can be left out");
        assert_eq!(find(&d, "/docs/"), Some(d.join("docs").join("index.html")));
        assert_eq!(find(&d, "/docs"), None, "a folder needs its slash, so the page is sent there");
        assert_eq!(find(&d, "/nothing"), None);
    }

    #[test]
    fn hands_out_nothing_that_is_not_the_site() {
        let d = site("safe");
        for p in ["/.env", "/.git/config", "/../Cargo.toml", "/%2e%2e/%2e%2e/x", "/docs/..%5c..%5cx", "/C:/Windows/win.ini", "/%"] {
            assert_eq!(find(&d, p), None, "{p}");
        }
    }

    #[test]
    fn sends_a_piece_of_a_file() {
        assert_eq!(piece("bytes=0-3", 10), Some((0, 3)));
        assert_eq!(piece("bytes=4-", 10), Some((4, 9)));
        assert_eq!(piece("bytes=-3", 10), Some((7, 9)));
        assert_eq!(piece("bytes=4-99", 10), Some((4, 9)));
        for bad in ["bytes=9-2", "bytes=20-", "bytes=x-y", "bytes=-", "items=0-1", "bytes=0-1,4-5"] {
            assert_eq!(piece(bad, 10), None, "{bad}");
        }
        assert_eq!(piece("bytes=0-", 0), None);
    }

    #[test]
    fn answers_over_http_and_reloads_pages() {
        let d = site("http");
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let port = runtime.block_on(async {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = l.local_addr().unwrap().port();
            tokio::spawn(async move { axum::serve(l, router(d)).await });
            port
        });
        let ask = |path: &str| {
            use std::io::{Read, Write};
            let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            out
        };
        let home = ask("/");
        assert!(home.contains("200 OK") && home.contains("home") && home.contains(livereload::RELOAD_PATH), "{home}");
        assert!(ask("/a.css").contains("text/css") && !ask("/a.css").contains(livereload::RELOAD_PATH));
        assert!(ask("/docs").contains("302 Found") && ask("/docs").to_lowercase().contains("location: /docs/"));
        assert!(ask("/.env").contains("404 Not Found"));
    }
}
