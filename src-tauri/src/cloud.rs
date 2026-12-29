//! Cloud accounts, so one login works on every device.
//!
//! Backed by Supabase: Postgres with authentication built in. Signup, email
//! verification, password reset and token issuing are all handled there rather
//! than hand-rolled here, because getting credential handling subtly wrong is
//! how people get breached.
//!
//! # What is stored in the cloud, and what is not
//!
//! The cloud holds an account and a short list of that account's machines:
//!
//! ```text
//! auth.users   email, password hash, verification state   (managed by Supabase)
//! devices      name, current tunnel URL, last seen
//! ```
//!
//! It does **not** hold workspaces, project paths, custom names or logs. Those
//! are absolute paths that mean nothing on another machine, and they leak
//! client names and employers - so they stay in the local database. The cloud's
//! only job is answering "where is this user's PC right now".
//!
//! Row Level Security scopes every row to its owner in Postgres, so isolation
//! does not depend on this client behaving.
//!
//! # Layered access
//!
//! A cloud login tells the phone *where* the PC is. The PC still decides
//! whether to let it in: it checks the presented token against Supabase and
//! only mints a local session when the account matches the machine's owner.
//! A compromised cloud account therefore yields a URL, not a dev server.

use crate::db::Db;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The project shipped builds use. Safe to compile in: the anon key carries no
/// privileges of its own and is meant to be public - it ships in every Supabase
/// browser client - while Row Level Security is what protects the data. The
/// service_role key must never appear here.
pub const DEFAULT_URL: &str = "https://bedkemoieumrwlhkfnoh.supabase.co";
pub const DEFAULT_ANON_KEY: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJpc3MiOiJzdXBhYmFzZSIsInJlZiI6ImJlZGtlbW9pZXVtcndsaGtmbm9oIiwicm9sZSI6ImFub24iLCJpYXQiOjE3OTA2Njk0NDgsImV4cCI6MjEwNjI0NTQ0OH0.B0L4hhCgBSAJ1JCpoINGWQD-vCcCHQpsfZ7QEMwxQwo";

/// Where a confirmation or reset link should land.
///
/// Supabase defaults to http://localhost:3000, which is nothing on a desktop
/// user's machine - the link "works" but shows a connection-refused page, so
/// people reasonably assume confirmation failed. This page just tells them to
/// go back to the app.
///
/// Must also be listed under Authentication -> URL Configuration -> Redirect
/// URLs in the Supabase dashboard, or GoTrue falls back to the Site URL.
pub const CONFIRM_REDIRECT: &str = "https://king-upe.github.io/DevDeck/confirmed.html";

const SETTING_URL: &str = "cloud_url";
const SETTING_KEY: &str = "cloud_anon_key";
const SETTING_OWNER: &str = "cloud_owner_id";
/// The refresh token, so a sign-in outlives the process.
///
/// Access tokens expire in an hour and were held only in memory, which meant
/// every restart silently signed the machine out while the owner id stayed
/// behind - the app said "signed in" and had no token to prove it. This is
/// stored in the same local database as the account's password hash, and is
/// worth exactly what access to that file is worth.
const SETTING_REFRESH: &str = "cloud_refresh_token";
/// The signed-in address, so the account chip can name the account before
/// the network has been asked anything.
const SETTING_EMAIL: &str = "cloud_email";

const TIMEOUT: Duration = Duration::from_secs(20);

/// Connection details for a Supabase project.
///
/// The anon key is designed to be public - it ships in every Supabase browser
/// client - and carries no privileges of its own; Row Level Security is what
/// protects the data.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct CloudConfig {
    pub url: String,
    pub anon_key: String,
}

#[derive(Clone, Serialize, Debug)]
pub struct CloudSession {
    pub access_token: String,
    pub refresh_token: String,
    pub user_id: String,
    pub email: String,
    /// Unix seconds after which `access_token` is refused.
    pub expires_at: i64,
}

/// Why a stored sign-in could not be used.
#[derive(Debug)]
pub enum RefreshError {
    /// The service said no. The account really is signed out.
    Refused(String),
    /// The service could not be asked. Being offline used to count as signed
    /// out, so starting DevDeck on a train forgot the account.
    Unreachable(String),
}

/// Read the configured project, if this build has one.
pub fn config(db: &Db) -> Option<CloudConfig> {
    // All-or-nothing: a stored URL is only ever paired with its own stored key.
    // Falling back field by field could pair someone's own project URL with the
    // shipped key, which would authenticate against the wrong project.
    let stored_url = db.setting(SETTING_URL).filter(|s| !s.trim().is_empty());
    let stored_key = db.setting(SETTING_KEY).filter(|s| !s.trim().is_empty());

    let (url, anon_key) = match (stored_url, stored_key) {
        (Some(u), Some(k)) => (u, k),
        _ if !DEFAULT_URL.is_empty() => (DEFAULT_URL.to_string(), DEFAULT_ANON_KEY.to_string()),
        _ => return None,
    };

    Some(CloudConfig {
        url: url.trim_end_matches('/').to_string(),
        anon_key,
    })
}

/// Use another project than the shipped one. There is no screen for it; it is
/// set in the database by people who host their own.
#[cfg(test)]
pub fn set_config(db: &Db, url: &str, anon_key: &str) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("The project URL must start with https://".into());
    }
    db.set_setting(SETTING_URL, url.trim().trim_end_matches('/'))?;
    db.set_setting(SETTING_KEY, anon_key.trim())?;
    Ok(())
}

#[cfg(test)]
pub fn is_configured(db: &Db) -> bool {
    config(db).is_some()
}

/// The account this machine belongs to, if one has signed in here.
pub fn owner(db: &Db) -> Option<String> {
    db.setting(SETTING_OWNER).filter(|s| !s.is_empty())
}

pub fn set_owner(db: &Db, user_id: &str) -> Result<(), String> {
    db.set_setting(SETTING_OWNER, user_id)
}

pub fn clear_owner(db: &Db) -> Result<(), String> {
    db.set_setting(SETTING_REFRESH, "")?;
    db.set_setting(SETTING_EMAIL, "")?;
    db.set_setting(SETTING_OWNER, "")
}

pub fn save_refresh(db: &Db, token: &str) -> Result<(), String> {
    db.set_setting(SETTING_REFRESH, token)
}

pub fn save_email(db: &Db, email: &str) -> Result<(), String> {
    db.set_setting(SETTING_EMAIL, email)
}

pub fn stored_email(db: &Db) -> Option<String> {
    db.setting(SETTING_EMAIL).filter(|s| !s.is_empty())
}

pub fn stored_refresh(db: &Db) -> Option<String> {
    db.setting(SETTING_REFRESH).filter(|s| !s.is_empty())
}

/// Trade a stored refresh token for a working session.
///
/// Supabase rotates the refresh token on every use, so the one that comes back
/// must replace the one that was sent or the next restart signs out again.
pub fn refresh(cfg: &CloudConfig, refresh_token: &str) -> Result<CloudSession, RefreshError> {
    let unreachable = |e: String| RefreshError::Unreachable(format!("Could not reach the account service: {e}"));
    let mut res = agent()
        .post(&format!("{}/auth/v1/token?grant_type=refresh_token", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .send_json(serde_json::json!({ "refresh_token": refresh_token }))
        .map_err(|e| unreachable(e.to_string()))?;

    let (status, text) = read_body(&mut res);
    if ok(status) {
        let body = serde_json::from_str(&text).map_err(|e| unreachable(e.to_string()))?;
        return parse_session(&body).map_err(RefreshError::Unreachable);
    }
    if refused(status) {
        Err(RefreshError::Refused(friendly_error(status, &text)))
    } else {
        Err(RefreshError::Unreachable(friendly_error(status, &text)))
    }
}

/// Does this answer mean the token is no good, rather than "ask me later"?
fn refused(status: u16) -> bool {
    matches!(status, 400 | 401 | 403)
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        // Without this, ureq turns a 4xx into an error that has already
        // discarded the body - and Supabase puts the useful message there.
        .http_status_as_error(false)
        .build()
        .new_agent()
}

/// Split a response into its status and body text.
fn read_body(res: &mut ureq::http::Response<ureq::Body>) -> (u16, String) {
    let status = res.status().as_u16();
    let text = res.body_mut().read_to_string().unwrap_or_default();
    (status, text)
}

fn ok(status: u16) -> bool {
    (200..300).contains(&status)
}

/// Turn a Supabase error body into something worth showing a person.
///
/// Its messages are aimed at developers ("invalid_grant"), so the common cases
/// are translated and anything unrecognised is passed through rather than
/// swallowed.
pub fn friendly_error(status: u16, body: &str) -> String {
    let parsed: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let code = parsed
        .get("error_code")
        .or_else(|| parsed.get("error"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let msg = parsed
        .get("msg")
        .or_else(|| parsed.get("error_description"))
        .or_else(|| parsed.get("message"))
        .and_then(|v| v.as_str())
        .unwrap_or("");

    match (status, code) {
        (400, "invalid_grant") | (400, "invalid_credentials") => {
            "Incorrect email or password.".into()
        }
        // An expired or malformed token comes back as 403/bad_jwt, not 401.
        (_, "bad_jwt") | (401, _) => {
            "That sign-in has expired. Sign in again.".into()
        }
        (400, "email_not_confirmed") | (_, "email_not_confirmed") => {
            "Check your inbox and confirm your email address first.".into()
        }
        (422, _) if msg.contains("already registered") => {
            "That email already has an account. Sign in instead.".into()
        }
        (422, _) if msg.to_lowercase().contains("password") => {
            "That password is too weak. Use at least 8 characters.".into()
        }
        // The server's own message is the only thing that says which limit was
        // hit and for how long, and the two are nothing alike: sign-in attempts
        // clear in minutes, while the built-in mail service allows a couple of
        // messages an hour. Telling someone to wait a minute for the second one
        // walks them straight back into the same wall.
        (429, "over_email_send_rate_limit") => {
            if msg.is_empty() {
                "Too many emails requested. The mail service allows only a couple an hour."
                    .into()
            } else {
                format!("Too many emails requested. {msg}")
            }
        }
        (429, _) if !msg.is_empty() => format!("Too many attempts. {msg}"),
        (429, _) => "Too many attempts. Wait a few minutes and try again.".into(),
        _ if !msg.is_empty() => msg.to_string(),
        _ => format!("The account service returned an error ({status})."),
    }
}

fn parse_session(body: &serde_json::Value) -> Result<CloudSession, String> {
    let access_token = body
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or("The account service did not return a session")?
        .to_string();
    let user = body.get("user").ok_or("The cloud response had no user")?;

    let lifetime = body.get("expires_in").and_then(|v| v.as_i64()).unwrap_or(3600);
    Ok(CloudSession {
        expires_at: crate::runner::now() + lifetime,
        access_token,
        refresh_token: body
            .get("refresh_token")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        user_id: user
            .get("id")
            .and_then(|v| v.as_str())
            .ok_or("The cloud response had no user id")?
            .to_string(),
        email: user
            .get("email")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
    })
}

/// Create an account. Whether a confirmation email is required is a project
/// setting on the Supabase side, not something this client decides.
pub fn sign_up(cfg: &CloudConfig, email: &str, password: &str) -> Result<String, String> {
    if password.len() < 8 {
        return Err("Password must be at least 8 characters".into());
    }
    let mut res = agent()
        .post(&format!(
            "{}/auth/v1/signup?redirect_to={}",
            cfg.url,
            urlencode(CONFIRM_REDIRECT)
        ))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .send_json(serde_json::json!({ "email": email.trim(), "password": password }))
        .map_err(|e| format!("Could not reach the account service: {e}"))?;

    let (status, body) = read_body(&mut res);
    if !ok(status) {
        return Err(friendly_error(status, &body));
    }
    Ok(signup_outcome(&body))
}

/// Say what actually happened, rather than guessing.
///
/// With email confirmation on, signup returns a user but no session, and the
/// account cannot sign in until the link is clicked. With it off, a session
/// comes back immediately. Confirmation applies to signup alone - later
/// password sign-ins never ask again.
pub fn signup_outcome(body: &str) -> String {
    let parsed: serde_json::Value = serde_json::from_str(body).unwrap_or_default();

    if parsed.get("access_token").and_then(|v| v.as_str()).is_some() {
        return "Account created. You are signed in.".into();
    }
    // Checked before the confirmation case, because a real response for an
    // address that already exists carries BOTH an empty identities array and a
    // confirmation_sent_at - so testing confirmation first reports a duplicate
    // signup as a brand new account.
    if parsed
        .get("identities")
        .and_then(|v| v.as_array())
        .map(|a| a.is_empty())
        .unwrap_or(false)
    {
        return "That email already has an account. Sign in instead.".into();
    }
    if parsed
        .get("confirmation_sent_at")
        .or_else(|| parsed.get("user").and_then(|u| u.get("confirmation_sent_at")))
        .map(|v| !v.is_null())
        .unwrap_or(false)
    {
        return "Account created. Check your email and click the confirmation link, then sign in."
            .into();
    }
    "Account created. Check your email if a confirmation was sent, then sign in.".into()
}

/// Exchange an email and password for a session.
pub fn sign_in(cfg: &CloudConfig, email: &str, password: &str) -> Result<CloudSession, String> {
    let mut res = agent()
        .post(&format!("{}/auth/v1/token?grant_type=password", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .send_json(serde_json::json!({ "email": email.trim(), "password": password }))
        .map_err(|e| format!("Could not reach the account service: {e}"))?;

    let (status, text) = read_body(&mut res);
    if !ok(status) {
        return Err(friendly_error(status, &text));
    }
    let body: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("Unexpected response from the account service: {e}"))?;
    parse_session(&body)
}

/// Confirm an access token really belongs to an account, and say which one.
///
/// Used by the gateway when a phone presents a cloud token: the check goes to
/// Supabase rather than verifying a signature locally, so no signing secret has
/// to live on the user's machine.
pub fn verify_token(cfg: &CloudConfig, access_token: &str) -> Result<String, String> {
    let mut res = agent()
        .get(&format!("{}/auth/v1/user", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Authorization", &format!("Bearer {access_token}"))
        .call()
        .map_err(|e| format!("Could not reach the account service: {e}"))?;

    let (status, text) = read_body(&mut res);
    if !ok(status) {
        return Err(friendly_error(status, &text));
    }
    let body: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("Unexpected response from the account service: {e}"))?;

    body.get("id")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| "The account service did not identify the account".into())
}

/// Advertise this machine's current tunnel URL under the signed-in account.
pub fn upsert_device(
    cfg: &CloudConfig,
    session_token: &str,
    user_id: &str,
    name: &str,
    tunnel_url: Option<&str>,
) -> Result<(), String> {
    let mut res = agent()
        .post(&format!("{}/rest/v1/devices", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Authorization", &format!("Bearer {session_token}"))
        .header("Content-Type", "application/json")
        // Re-registering the same machine updates it rather than piling up rows.
        .header("Prefer", "resolution=merge-duplicates,return=minimal")
        .send_json(serde_json::json!([{
            "user_id": user_id,
            "name": name,
            "tunnel_url": tunnel_url,
        }]))
        .map_err(|e| format!("Could not reach the account service: {e}"))?;

    let (status, body) = read_body(&mut res);
    if !ok(status) {
        return Err(friendly_error(status, &body));
    }
    Ok(())
}

/// Minimal percent-encoding for a URL used as a query value.
fn urlencode(raw: &str) -> String {
    raw.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// Send a password reset email.
///
/// Always reports success, whatever the service says: revealing that an
/// address is unknown would turn this into a way to discover who has an
/// account.
pub fn request_password_reset(cfg: &CloudConfig, email: &str) -> Result<String, String> {
    let mut res = agent()
        .post(&format!(
            "{}/auth/v1/recover?redirect_to={}",
            cfg.url,
            urlencode(CONFIRM_REDIRECT)
        ))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .send_json(serde_json::json!({ "email": email.trim() }))
        .map_err(|e| format!("Could not reach the account service: {e}"))?;

    let (status, body) = read_body(&mut res);
    // Rate limiting is worth surfacing; nothing else is.
    if status == 429 {
        return Err(friendly_error(status, &body));
    }
    Ok("If that address has an account, a reset link is on its way.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Db {
        Db::open_in_memory().unwrap()
    }

    /// A sign-in has to outlive the process. It did not: the owner id was
    /// written to disk while the tokens stayed in memory, so the next launch
    /// claimed to be signed in with nothing to prove it and no name to show.
    #[test]
    fn a_sign_in_survives_a_restart() {
        let d = db();
        set_owner(&d, "user-uuid-1").unwrap();
        save_refresh(&d, "refresh-abc").unwrap();
        save_email(&d, "someone@example.com").unwrap();

        // What a fresh process sees.
        assert_eq!(owner(&d).as_deref(), Some("user-uuid-1"));
        assert_eq!(stored_refresh(&d).as_deref(), Some("refresh-abc"));
        assert_eq!(stored_email(&d).as_deref(), Some("someone@example.com"));
    }

    /// Signing out must not leave a usable token behind.
    #[test]
    fn signing_out_clears_every_trace() {
        let d = db();
        set_owner(&d, "user-uuid-1").unwrap();
        save_refresh(&d, "refresh-abc").unwrap();
        save_email(&d, "someone@example.com").unwrap();

        clear_owner(&d).unwrap();

        assert_eq!(owner(&d), None, "still claimed by an account");
        assert_eq!(stored_refresh(&d), None, "a refresh token was left on disk");
        assert_eq!(stored_email(&d), None, "the address was left behind");
    }

    #[test]
    fn ships_with_a_project_configured() {
        let d = db();
        assert!(is_configured(&d), "builds should work out of the box");
        assert_eq!(config(&d).unwrap().url, DEFAULT_URL);
    }

    #[test]
    fn the_compiled_key_is_an_anon_key_not_service_role() {
        // service_role bypasses Row Level Security entirely; shipping it would
        // expose every user's rows to every other user.
        let payload = DEFAULT_ANON_KEY.split('.').nth(1).expect("malformed JWT");
        let mut b64 = payload.replace('-', "+").replace('_', "/");
        while b64.len() % 4 != 0 {
            b64.push('=');
        }
        let decoded = decode_b64(&b64);
        assert!(decoded.contains("\"role\":\"anon\""), "not an anon key: {decoded}");
        assert!(!decoded.contains("service_role"), "SERVICE ROLE KEY COMPILED IN");
    }

    /// Minimal base64 decode, so the guard above needs no dependency.
    fn decode_b64(input: &str) -> String {
        const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = Vec::new();
        let mut buf = 0u32;
        let mut bits = 0u32;
        for c in input.bytes() {
            if c == b'=' {
                break;
            }
            let Some(v) = TABLE.iter().position(|&t| t == c) else { continue };
            buf = (buf << 6) | v as u32;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((buf >> bits) as u8);
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    #[test]
    fn stores_and_normalises_the_project_url() {
        let d = db();
        set_config(&d, "https://abc.supabase.co/", "anon-key-123").unwrap();
        let c = config(&d).unwrap();
        assert_eq!(c.url, "https://abc.supabase.co", "trailing slash not trimmed");
        assert_eq!(c.anon_key, "anon-key-123");
        assert!(is_configured(&d));
    }

    #[test]
    fn refuses_a_plaintext_project_url() {
        // Credentials would cross the network in the clear.
        let d = db();
        assert!(set_config(&d, "http://abc.supabase.co", "k").is_err());
        // The shipped project still applies; the bad override simply is not stored.
        assert_eq!(config(&d).unwrap().url, DEFAULT_URL);
    }

    #[test]
    fn a_half_configured_override_falls_back_whole() {
        // A custom URL with no custom key must not borrow the shipped key and
        // authenticate against the wrong project.
        let d = db();
        d.set_setting(SETTING_URL, "https://someone-elses.supabase.co").unwrap();
        assert_eq!(config(&d).unwrap().url, DEFAULT_URL);
    }

    #[test]
    fn remembers_which_account_owns_this_machine() {
        let d = db();
        assert!(owner(&d).is_none());
        set_owner(&d, "user-uuid-1").unwrap();
        assert_eq!(owner(&d).as_deref(), Some("user-uuid-1"));
        clear_owner(&d).unwrap();
        assert!(owner(&d).is_none());
    }

    #[test]
    fn reports_what_signup_actually_did() {
        // Confirmation required: a user, no session.
        let pending = signup_outcome(
            r#"{"id":"u1","email":"a@b.com","confirmation_sent_at":"2026-09-29T10:00:00Z","identities":[{"id":"i1"}]}"#,
        );
        assert!(pending.contains("Check your email"), "got: {pending}");

        // Confirmation off: signed in straight away.
        let immediate = signup_outcome(r#"{"access_token":"jwt","user":{"id":"u1"}}"#);
        assert!(immediate.contains("signed in"), "got: {immediate}");
    }

    #[test]
    fn a_duplicate_signup_is_caught_even_though_it_looks_confirmed() {
        // The exact shape a live project returns for an address that exists:
        // an empty identities array alongside a confirmation timestamp.
        let out = signup_outcome(
            r#"{"id":"u1","email":"a@b.com","confirmation_sent_at":"2026-09-29T12:54:32Z","identities":[]}"#,
        );
        assert!(out.contains("already has an account"), "reported as new: {out}");
    }

    #[test]
    fn a_duplicate_signup_is_not_reported_as_success() {
        // Supabase returns a user with no identities rather than an error, to
        // avoid revealing which addresses are registered.
        let out = signup_outcome(r#"{"id":"u1","email":"a@b.com","identities":[]}"#);
        assert!(out.contains("already has an account"), "got: {out}");
    }

    #[test]
    fn confirmation_gates_signup_only_never_sign_in() {
        // The unconfirmed case is an error on sign-in, and the message says how
        // to fix it; there is no second factor on later sign-ins.
        let msg = friendly_error(400, r#"{"error_code":"email_not_confirmed"}"#);
        assert!(msg.contains("confirm"), "got: {msg}");
        assert!(!msg.to_lowercase().contains("code"), "must not imply an OTP prompt: {msg}");
    }

    #[test]
    fn encodes_the_redirect_url_safely() {
        let out = urlencode("https://a.test/x.html");
        assert!(!out.contains('/'), "slashes must be escaped: {out}");
        assert!(out.contains("%3A%2F%2F"), "scheme not encoded: {out}");
    }

    #[test]
    fn being_offline_is_not_being_signed_out() {
        for status in [400, 401, 403] {
            assert!(refused(status), "{status} means the token is no good");
        }
        for status in [408, 429, 500, 502, 503] {
            assert!(!refused(status), "{status} must not sign anyone out");
        }
        // Nothing listens on this port, which is what offline looks like.
        let cfg = CloudConfig { url: "http://127.0.0.1:9".into(), anon_key: "k".into() };
        assert!(matches!(refresh(&cfg, "token"), Err(RefreshError::Unreachable(_))));
    }

    #[test]
    fn rejects_a_short_password_before_any_network_call() {
        let cfg = CloudConfig {
            url: "https://abc.supabase.co".into(),
            anon_key: "k".into(),
        };
        assert!(sign_up(&cfg, "a@b.com", "short").is_err());
    }

    #[test]
    fn translates_supabase_errors_into_plain_language() {
        assert_eq!(
            friendly_error(400, r#"{"error_code":"invalid_grant"}"#),
            "Incorrect email or password."
        );
        assert!(friendly_error(429, "{}").contains("Too many attempts"));

        // A bare 429 says nothing useful, but these two do, and they mean very
        // different waits. Dropping the server's wording is what sent someone
        // retrying a password reset against an hourly limit.
        let email_limit = friendly_error(
            429,
            r#"{"code":429,"error_code":"over_email_send_rate_limit","msg":"For security purposes, you can only request this after 47 seconds."}"#,
        );
        assert!(email_limit.contains("47 seconds"), "lost the wait: {email_limit}");
        assert!(email_limit.contains("emails"), "did not say it was email: {email_limit}");

        let request_limit = friendly_error(
            429,
            r#"{"code":429,"error_code":"over_request_rate_limit","msg":"Request rate limit reached"}"#,
        );
        assert!(request_limit.contains("Request rate limit reached"), "{request_limit}");

        // No message to pass on: still say something, and do not promise a
        // minute when the wait may be far longer.
        let bare = friendly_error(429, r#"{"error_code":"over_email_send_rate_limit"}"#);
        assert!(bare.contains("an hour"), "{bare}");
        assert!(friendly_error(422, r#"{"msg":"User already registered"}"#).contains("Sign in instead"));
        assert!(friendly_error(400, r#"{"error_code":"email_not_confirmed"}"#).contains("confirm your email"));
    }

    #[test]
    fn handles_the_error_shapes_the_live_service_actually_returns() {
        // Captured from a real Supabase project rather than guessed.
        assert_eq!(
            friendly_error(400, r#"{"code":400,"error_code":"invalid_credentials","msg":"Invalid login credentials"}"#),
            "Incorrect email or password."
        );
        // An expired or malformed token is 403/bad_jwt, not 401.
        let expired = friendly_error(
            403,
            r#"{"code":403,"error_code":"bad_jwt","msg":"invalid JWT: unable to parse or verify signature"}"#,
        );
        assert!(expired.contains("expired"), "unhelpful message: {expired}");
    }

    #[test]
    fn an_unrecognised_error_is_passed_through_not_swallowed() {
        let out = friendly_error(500, r#"{"msg":"database is on fire"}"#);
        assert_eq!(out, "database is on fire");
        assert!(friendly_error(503, "not json").contains("503"));
    }

    #[test]
    fn parses_a_session_out_of_a_token_response() {
        let body = serde_json::json!({
            "access_token": "jwt-here",
            "refresh_token": "refresh-here",
            "user": { "id": "user-uuid-1", "email": "a@b.com" }
        });
        let s = parse_session(&body).unwrap();
        assert_eq!(s.user_id, "user-uuid-1");
        assert_eq!(s.email, "a@b.com");
        assert_eq!(s.access_token, "jwt-here");
        assert!(s.expires_at > crate::runner::now(), "a session without an end is never refreshed");
    }

    #[test]
    fn a_response_without_a_session_is_an_error() {
        assert!(parse_session(&serde_json::json!({ "user": { "id": "x" } })).is_err());
        assert!(parse_session(&serde_json::json!({ "access_token": "t" })).is_err());
    }
}
