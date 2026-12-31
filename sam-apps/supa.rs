use exact_app::{http, Error, State};
use exact_types::{AuthResult, SessionInfo};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;

pub const SUPABASE_URL: &str = "https://yrklwvnpkqhmhsmmaele.supabase.co";
pub const DEFAULT_ANON_KEY: &str = "sb_publishable_cWyX02iHRP9tHRaFwyf8Wg_EXlZKv3I";
pub const OWNER_EMAIL: &str = "sam@developersam.com";
pub const WWM_APP_ID: &str = "wwm-gear-tracker";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredSession {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: f64,
    pub user_id: String,
    pub email: String,
}

#[derive(Debug, Clone, Default)]
pub struct SessionCache {
    pub loaded_once: bool,
    pub session: Option<StoredSession>,
}

pub fn test_mode() -> bool {
    std::env::var("SAM_APPS_TEST_MODE").map(|v| v == "1").unwrap_or(false)
}

pub fn anon_key() -> String {
    std::env::var("SUPABASE_ANON_KEY").unwrap_or_else(|_| DEFAULT_ANON_KEY.to_string())
}

pub fn now_unix() -> f64 {
    chrono::Utc::now().timestamp_millis() as f64 / 1000.0
}

pub fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn is_probe_args() -> bool {
    std::env::args().any(|a| {
        a == "--exact-probe" || a == "--exact-control-socket" || a == "--exact-background"
    })
}

fn own_session_path() -> PathBuf {
    if let Ok(p) = std::env::var("SAM_APPS_SESSION_FILE") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    if is_probe_args() {
        return PathBuf::from("/tmp/sam-apps-probe-session.json");
    }
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home).join("Library/Application Support/com.developersam.sam-apps/session.json")
}

fn legacy_session_path() -> Option<PathBuf> {
    if std::env::var("SAM_APPS_SESSION_FILE").is_ok() || is_probe_args() {
        return None;
    }
    let home = std::env::var("HOME").unwrap_or_default();
    Some(PathBuf::from(home).join("Library/Application Support/com.developersam.sam-cli/session.json"))
}

fn read_session_file(path: &PathBuf) -> Option<StoredSession> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice::<StoredSession>(&bytes).ok()
}

fn cache_put(cache: &State<SessionCache>, session: Option<StoredSession>) {
    cache.set(SessionCache { loaded_once: true, session });
}

pub fn load_cached_session(cache: &State<SessionCache>) -> Option<StoredSession> {
    let c = cache.get();
    if c.loaded_once {
        return c.session;
    }
    if test_mode() {
        cache_put(cache, None);
        return None;
    }
    let own = read_session_file(&own_session_path());
    let found = match own {
        Some(s) => Some(s),
        None => legacy_session_path().and_then(|p| read_session_file(&p)),
    };
    cache_put(cache, found.clone());
    found
}

fn write_session_file(sess: &StoredSession) -> Result<(), Error> {
    if test_mode() {
        return Ok(());
    }
    let path = own_session_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| Error::code("E_SESSION_IO", e.to_string()))?;
    }
    let bytes = serde_json::to_vec_pretty(sess).map_err(|e| Error::code("E_SESSION_IO", e.to_string()))?;
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| Error::code("E_SESSION_IO", e.to_string()))?;
        f.write_all(&bytes).map_err(|e| Error::code("E_SESSION_IO", e.to_string()))?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&path, &bytes).map_err(|e| Error::code("E_SESSION_IO", e.to_string()))?;
    }
    Ok(())
}

fn clear_own_session(cache: &State<SessionCache>) {
    cache_put(cache, None);
    if test_mode() {
        return;
    }
    let own = own_session_path();
    if own.exists() {
        let _ = std::fs::remove_file(own);
    }
}

fn session_from_token_json(v: &Value, fallback_email: &str, fallback_refresh: &str) -> Result<StoredSession, Error> {
    let access_token = v
        .get("access_token")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if access_token.is_empty() {
        let msg = v
            .get("error_description")
            .or_else(|| v.get("msg"))
            .or_else(|| v.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("No access token in response");
        return Err(Error::code("E_AUTH", msg.to_string()));
    }
    let refresh_token = v
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_refresh)
        .to_string();
    let expires_in = v.get("expires_in").and_then(Value::as_f64).unwrap_or(3600.0);
    let user = v.get("user");
    let user_id = user
        .and_then(|u| u.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let email = user
        .and_then(|u| u.get("email"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_email)
        .to_string();
    Ok(StoredSession {
        access_token,
        refresh_token,
        expires_at: now_unix() + expires_in,
        user_id,
        email,
    })
}

pub async fn ensure_session(
    cache: &State<SessionCache>,
    force_refresh: bool,
) -> Result<StoredSession, Error> {
    let sess = load_cached_session(cache).ok_or_else(|| Error::code("E_AUTH", "Sign in required"))?;
    if !force_refresh && sess.expires_at - now_unix() > 60.0 {
        return Ok(sess);
    }
    let reply = http::post(format!("{SUPABASE_URL}/auth/v1/token?grant_type=refresh_token"))
        .header("apikey", anon_key())
        .header("Content-Type", "application/json")
        .body(serde_json::to_vec(&json!({ "refresh_token": sess.refresh_token })).unwrap_or_default())
        .send()
        .await
        .map_err(|e| Error::code("E_AUTH_NETWORK", e.to_string()))?;
    if !(200..300).contains(&reply.status) {
        if reply.status == 400 || reply.status == 401 {
            clear_own_session(cache);
        }
        return Err(Error::code("E_AUTH", format!("Session refresh failed ({})", reply.status)));
    }
    let val: Value = serde_json::from_slice(&reply.body)
        .map_err(|e| Error::code("E_AUTH_JSON", e.to_string()))?;
    let next = session_from_token_json(&val, &sess.email, &sess.refresh_token)?;
    write_session_file(&next)?;
    cache_put(cache, Some(next.clone()));
    Ok(next)
}

fn extract_error_message(status: u16, body: &[u8]) -> String {
    if let Ok(v) = serde_json::from_slice::<Value>(body) {
        for key in ["message", "msg", "error_description", "hint", "details"] {
            if let Some(s) = v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()) {
                return s.to_string();
            }
        }
        if let Some(s) = v.get("error").and_then(Value::as_str) {
            return s.to_string();
        }
    }
    let text = String::from_utf8_lossy(body).trim().to_string();
    if text.is_empty() {
        format!("Server returned HTTP {status}")
    } else {
        text.chars().take(300).collect()
    }
}

async fn send_once(
    method: &str,
    url: &str,
    token: &str,
    body: Option<&Value>,
    prefer: Option<&str>,
) -> Result<http::Reply, Error> {
    let mut req = http::request(method.to_string(), url.to_string())
        .header("apikey", anon_key())
        .bearer(token)
        .header("Accept", "application/json");
    if let Some(b) = body {
        req = req
            .header("Content-Type", "application/json")
            .body(serde_json::to_vec(b).map_err(|e| Error::code("E_JSON", e.to_string()))?);
    }
    if let Some(p) = prefer {
        req = req.header("Prefer", p.to_string());
    }
    req.send().await.map_err(|e| Error::code("E_NETWORK", e.to_string()))
}

pub async fn rest(
    cache: &State<SessionCache>,
    method: &str,
    path_and_query: &str,
    body: Option<&Value>,
    prefer: Option<&str>,
) -> Result<Value, Error> {
    let url = format!("{SUPABASE_URL}{path_and_query}");
    let sess = ensure_session(cache, false).await?;
    let mut reply = send_once(method, &url, &sess.access_token, body, prefer).await?;
    if reply.status == 401 {
        let sess2 = ensure_session(cache, true).await?;
        reply = send_once(method, &url, &sess2.access_token, body, prefer).await?;
    }
    if !(200..300).contains(&reply.status) {
        return Err(Error::code("E_SUPA", extract_error_message(reply.status, &reply.body)));
    }
    if reply.body.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(Value::Null);
    }
    serde_json::from_slice::<Value>(&reply.body).map_err(|e| Error::code("E_JSON", e.to_string()))
}

pub async fn rest_paginated(
    cache: &State<SessionCache>,
    table_query: &str,
) -> Result<Vec<Value>, Error> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    for _ in 0..50 {
        let sep = if table_query.contains('?') { '&' } else { '?' };
        let q = format!("{table_query}{sep}limit=1000&offset={offset}");
        let page = rest(cache, "GET", &q, None, None).await?;
        let arr = page.as_array().cloned().unwrap_or_default();
        let n = arr.len();
        out.extend(arr);
        if n < 1000 {
            break;
        }
        offset += 1000;
    }
    Ok(out)
}

pub async fn session_info(cache: &State<SessionCache>) -> Result<SessionInfo, Error> {
    let Some(sess) = load_cached_session(cache) else {
        return Ok(SessionInfo {
            signed_in: false,
            email: String::new(),
            user_id: String::new(),
            owner: false,
            budget_allowed: false,
            note: String::new(),
        });
    };
    let sess = match ensure_session(cache, false).await {
        Ok(s) => s,
        Err(e) => {
            return Ok(SessionInfo {
                signed_in: false,
                email: sess.email.clone(),
                user_id: sess.user_id.clone(),
                owner: false,
                budget_allowed: false,
                note: e.to_string(),
            });
        }
    };
    let owner = sess.email.eq_ignore_ascii_case(OWNER_EMAIL);
    let mut budget_allowed = owner;
    if !owner {
        let path = format!(
            "/rest/v1/allowed_users?select=email&email=eq.{}&limit=1",
            url_encode(&sess.email)
        );
        budget_allowed = rest(cache, "GET", &path, None, None)
            .await
            .ok()
            .and_then(|v| v.as_array().map(|a| !a.is_empty()))
            .unwrap_or(false);
    }
    Ok(SessionInfo {
        signed_in: true,
        email: sess.email,
        user_id: sess.user_id,
        owner,
        budget_allowed,
        note: String::new(),
    })
}

pub async fn sign_in(
    cache: &State<SessionCache>,
    email: String,
    password: String,
) -> Result<AuthResult, Error> {
    if email.trim().is_empty() || password.is_empty() {
        return Ok(AuthResult { ok: false, message: "Enter your email and password.".into() });
    }
    let reply = http::post(format!("{SUPABASE_URL}/auth/v1/token?grant_type=password"))
        .header("apikey", anon_key())
        .header("Content-Type", "application/json")
        .body(
            serde_json::to_vec(&json!({ "email": email.trim(), "password": password }))
                .unwrap_or_default(),
        )
        .send()
        .await
        .map_err(|e| Error::code("E_AUTH_NETWORK", format!("Could not reach sign-in server: {e}")))?;
    if !(200..300).contains(&reply.status) {
        return Ok(AuthResult {
            ok: false,
            message: extract_error_message(reply.status, &reply.body),
        });
    }
    let val: Value = serde_json::from_slice(&reply.body)
        .map_err(|e| Error::code("E_AUTH_JSON", e.to_string()))?;
    let sess = session_from_token_json(&val, email.trim(), "")?;
    write_session_file(&sess)?;
    cache_put(cache, Some(sess.clone()));
    let info = session_info(cache).await?;
    let message = if !info.budget_allowed && !info.owner {
        "Signed in. This account is not on the budget whitelist.".to_string()
    } else {
        "Signed in".to_string()
    };
    Ok(AuthResult { ok: true, message })
}

pub async fn sign_out(cache: &State<SessionCache>) -> Result<AuthResult, Error> {
    clear_own_session(cache);
    Ok(AuthResult { ok: true, message: "Signed out".into() })
}
