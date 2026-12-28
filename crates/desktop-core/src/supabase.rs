//! Async Supabase client (GoTrue auth + PostgREST) for the native desktop apps.
//!
//! Shares the cached session file with `sam` CLI so a sign-in in one place is
//! reused everywhere. Never prompts on stdin: when no valid session exists the
//! caller renders the native sign-in gate. Access tokens are refreshed
//! transparently and requests that still get a 401 are refreshed and retried once.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{anyhow, Context, Result};
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::RwLock;

use crate::OWNER_EMAIL;

const DEFAULT_SUPABASE_URL: &str = "https://yrklwvnpkqhmhsmmaele.supabase.co";
const DEFAULT_SUPABASE_ANON_KEY: &str = "sb_publishable_cWyX02iHRP9tHRaFwyf8Wg_EXlZKv3I";

#[derive(Debug, Clone)]
struct Config {
    url: String,
    anon_key: String,
}

impl Config {
    fn load() -> Self {
        let env_any = |names: &[&str]| {
            names
                .iter()
                .find_map(|n| std::env::var(n).ok())
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        Self {
            url: env_any(&["SUPABASE_URL", "NEXT_PUBLIC_SUPABASE_URL"])
                .unwrap_or_else(|| DEFAULT_SUPABASE_URL.to_string()),
            anon_key: env_any(&["SUPABASE_ANON_KEY", "NEXT_PUBLIC_SUPABASE_ANON_KEY"])
                .unwrap_or_else(|| DEFAULT_SUPABASE_ANON_KEY.to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: i64,
    pub user_id: String,
    pub email: Option<String>,
}

impl Session {
    fn is_expired(&self) -> bool {
        self.expires_at - chrono::Utc::now().timestamp() <= 60
    }
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: String,
    expires_in: i64,
    user: TokenUser,
}

#[derive(Debug, Deserialize)]
struct TokenUser {
    id: String,
    email: Option<String>,
}

struct Inner {
    http: reqwest::Client,
    config: Config,
    session: RwLock<Session>,
}

#[derive(Clone)]
pub struct Supabase {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Supabase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Supabase").finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub enum SignUpOutcome {
    SignedIn(Supabase),
    ConfirmationSent,
}

impl std::fmt::Debug for SignUpOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SignUpOutcome::SignedIn(_) => f.write_str("SignUpOutcome::SignedIn"),
            SignUpOutcome::ConfirmationSent => f.write_str("SignUpOutcome::ConfirmationSent"),
        }
    }
}

fn session_path() -> Result<PathBuf> {
    let dirs = directories::ProjectDirs::from("com", "developersam", "sam-cli")
        .context("could not determine config directory")?;
    Ok(dirs.config_dir().join("session.json"))
}

fn load_session_file() -> Result<Option<Session>> {
    let path = session_path()?;
    let bytes = match fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    Ok(serde_json::from_slice(&bytes).ok())
}

fn save_session_file(session: &Session) -> Result<()> {
    let path = session_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    let bytes = serde_json::to_vec_pretty(session)?;
    fs::write(&tmp, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
    }
    fs::rename(&tmp, &path)?;
    Ok(())
}

pub fn remove_session_file() {
    if let Ok(path) = session_path() {
        let _ = fs::remove_file(path);
    }
}

impl Supabase {
    fn wrap(http: reqwest::Client, config: Config, session: Session) -> Self {
        Self {
            inner: Arc::new(Inner {
                http,
                config,
                session: RwLock::new(session),
            }),
        }
    }

    fn http() -> Result<reqwest::Client> {
        reqwest::Client::builder()
            .user_agent(concat!("sam-desktop/", env!("CARGO_PKG_VERSION")))
            .build()
            .context("building HTTP client")
    }

    /// Reuses the session shared with `sam-cli` (refreshing it if needed).
    /// Returns `None` when there is no usable session so the UI can ask to sign in.
    pub async fn connect_existing() -> Result<Option<Self>> {
        let config = Config::load();
        let http = Self::http()?;
        let Some(session) = load_session_file()? else {
            return Ok(None);
        };
        let session = if session.is_expired() {
            match refresh(&http, &config, &session).await {
                Ok(s) => {
                    let _ = save_session_file(&s);
                    s
                }
                Err(_) => return Ok(None),
            }
        } else {
            session
        };
        Ok(Some(Self::wrap(http, config, session)))
    }

    pub async fn sign_in(email: &str, password: &str) -> Result<Self> {
        let config = Config::load();
        let http = Self::http()?;
        let body = serde_json::json!({ "email": email.trim(), "password": password });
        let resp = auth_request(&http, &config, "token?grant_type=password", &body, None).await?;
        let session = token_to_session(resp).await?;
        save_session_file(&session)?;
        Ok(Self::wrap(http, config, session))
    }

    pub async fn sign_up(email: &str, password: &str, redirect_to: &str) -> Result<SignUpOutcome> {
        let config = Config::load();
        let http = Self::http()?;
        let body = serde_json::json!({ "email": email.trim(), "password": password });
        let url = format!(
            "{}/auth/v1/signup?redirect_to={}",
            config.url.trim_end_matches('/'),
            urlencoding_minimal(redirect_to)
        );
        let mut headers = HeaderMap::new();
        headers.insert(
            "apikey",
            HeaderValue::from_str(&config.anon_key).context("invalid anon key")?,
        );
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let resp = http.post(&url).headers(headers).json(&body).send().await?;
        let value: Value = check(resp)
            .await?
            .json()
            .await
            .context("decoding sign-up response")?;
        if value.get("access_token").is_some() {
            let token: TokenResponse =
                serde_json::from_value(value).context("decoding token response")?;
            let session = Session {
                access_token: token.access_token,
                refresh_token: token.refresh_token,
                expires_at: chrono::Utc::now().timestamp() + token.expires_in,
                user_id: token.user.id,
                email: token.user.email,
            };
            save_session_file(&session)?;
            Ok(SignUpOutcome::SignedIn(Self::wrap(http, config, session)))
        } else {
            Ok(SignUpOutcome::ConfirmationSent)
        }
    }

    pub async fn sign_out(&self) {
        remove_session_file();
    }

    pub async fn user_id(&self) -> String {
        self.inner.session.read().await.user_id.clone()
    }

    pub async fn email(&self) -> Option<String> {
        self.inner.session.read().await.email.clone()
    }

    /// Checks whether the signed-in account belongs to the owner-only list used
    /// by the In-Canada and Random Small Apps routes.
    pub async fn is_owner(&self) -> bool {
        self.email().await.as_deref() == Some(OWNER_EMAIL)
    }

    /// Budget route access: email present in `allowed_users` (see useWhitelist.ts).
    pub async fn check_whitelist(&self) -> Result<bool> {
        let Some(email) = self.email().await else {
            return Ok(false);
        };
        let query = format!(
            "select=email&email=eq.{}&limit=1",
            urlencoding_minimal(&email)
        );
        let rows: Vec<Value> = self.select("allowed_users", &query).await?;
        Ok(!rows.is_empty())
    }

    pub async fn select<T: DeserializeOwned>(&self, table: &str, query: &str) -> Result<T> {
        let url = format!(
            "{}/rest/v1/{table}?{query}",
            self.inner.config.url.trim_end_matches('/')
        );
        let resp = self.execute(Method::GET, &url, None, None).await?;
        resp.json::<T>()
            .await
            .context("decoding PostgREST response")
    }

    pub async fn select_all<T: DeserializeOwned>(
        &self,
        table: &str,
        query: &str,
        order: Option<&str>,
    ) -> Result<Vec<T>> {
        const PAGE: usize = 1000;
        let mut rows: Vec<T> = Vec::new();
        loop {
            let order_part = order.map(|o| format!("&order={o}")).unwrap_or_default();
            let page_query = format!("{query}{order_part}&limit={PAGE}&offset={}", rows.len());
            let batch: Vec<T> = self.select(table, &page_query).await?;
            let last = batch.len() < PAGE;
            rows.extend(batch);
            if last {
                return Ok(rows);
            }
        }
    }

    pub async fn insert(&self, table: &str, body: &Value) -> Result<()> {
        let url = format!(
            "{}/rest/v1/{table}",
            self.inner.config.url.trim_end_matches('/')
        );
        self.execute(
            Method::POST,
            &url,
            Some("return=minimal"),
            Some(body.clone()),
        )
        .await?;
        Ok(())
    }

    pub async fn insert_returning<T: DeserializeOwned>(
        &self,
        table: &str,
        body: &Value,
    ) -> Result<Vec<T>> {
        let url = format!(
            "{}/rest/v1/{table}",
            self.inner.config.url.trim_end_matches('/')
        );
        let resp = self
            .execute(
                Method::POST,
                &url,
                Some("return=representation"),
                Some(body.clone()),
            )
            .await?;
        resp.json::<Vec<T>>()
            .await
            .context("decoding inserted rows")
    }

    pub async fn upsert(&self, table: &str, body: &Value, on_conflict: &str) -> Result<()> {
        let url = format!(
            "{}/rest/v1/{table}?on_conflict={on_conflict}",
            self.inner.config.url.trim_end_matches('/')
        );
        self.execute(
            Method::POST,
            &url,
            Some("resolution=merge-duplicates,return=minimal"),
            Some(body.clone()),
        )
        .await?;
        Ok(())
    }

    pub async fn update(&self, table: &str, query: &str, body: &Value) -> Result<()> {
        let url = format!(
            "{}/rest/v1/{table}?{query}",
            self.inner.config.url.trim_end_matches('/')
        );
        self.execute(
            Method::PATCH,
            &url,
            Some("return=minimal"),
            Some(body.clone()),
        )
        .await?;
        Ok(())
    }

    pub async fn delete(&self, table: &str, query: &str) -> Result<()> {
        let url = format!(
            "{}/rest/v1/{table}?{query}",
            self.inner.config.url.trim_end_matches('/')
        );
        self.execute(Method::DELETE, &url, None, None).await?;
        Ok(())
    }

    async fn execute(
        &self,
        method: Method,
        url: &str,
        prefer: Option<&str>,
        body: Option<Value>,
    ) -> Result<reqwest::Response> {
        let resp = self
            .build_request(method.clone(), url, prefer, body.as_ref())
            .await?
            .send()
            .await?;
        let resp = if resp.status() == StatusCode::UNAUTHORIZED {
            if self.refresh_session().await.is_ok() {
                self.build_request(method, url, prefer, body.as_ref())
                    .await?
                    .send()
                    .await?
            } else {
                resp
            }
        } else {
            resp
        };
        check(resp).await
    }

    async fn build_request(
        &self,
        method: Method,
        url: &str,
        prefer: Option<&str>,
        body: Option<&Value>,
    ) -> Result<reqwest::RequestBuilder> {
        let token = self.inner.session.read().await.access_token.clone();
        let mut rb = self
            .inner
            .http
            .request(method, url)
            .header("apikey", &self.inner.config.anon_key)
            .header(AUTHORIZATION, format!("Bearer {token}"));
        if let Some(p) = prefer {
            rb = rb.header("Prefer", p);
        }
        if let Some(b) = body {
            rb = rb.json(b);
        }
        Ok(rb)
    }

    async fn refresh_session(&self) -> Result<()> {
        let current = self.inner.session.read().await.clone();
        let fresh = refresh(&self.inner.http, &self.inner.config, &current).await?;
        save_session_file(&fresh)?;
        *self.inner.session.write().await = fresh;
        Ok(())
    }
}

fn urlencoding_minimal(input: &str) -> String {
    let mut out = String::new();
    for b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

async fn refresh(http: &reqwest::Client, config: &Config, session: &Session) -> Result<Session> {
    let body = serde_json::json!({ "refresh_token": session.refresh_token });
    let resp = auth_request(http, config, "token?grant_type=refresh_token", &body, None).await?;
    token_to_session(resp).await
}

async fn auth_request(
    http: &reqwest::Client,
    config: &Config,
    path: &str,
    body: &Value,
    _extra: Option<&str>,
) -> Result<reqwest::Response> {
    let mut headers = HeaderMap::new();
    headers.insert(
        "apikey",
        HeaderValue::from_str(&config.anon_key).context("invalid anon key")?,
    );
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let url = format!("{}/auth/v1/{path}", config.url.trim_end_matches('/'));
    let resp = http
        .post(&url)
        .headers(headers)
        .json(body)
        .send()
        .await
        .context("contacting Supabase auth")?;
    if !resp.status().is_success() {
        return Err(read_error(resp).await);
    }
    Ok(resp)
}

async fn token_to_session(resp: reqwest::Response) -> Result<Session> {
    let token: TokenResponse = resp.json().await.context("decoding auth response")?;
    Ok(Session {
        access_token: token.access_token,
        refresh_token: token.refresh_token,
        expires_at: chrono::Utc::now().timestamp() + token.expires_in,
        user_id: token.user.id,
        email: token.user.email,
    })
}

async fn check(resp: reqwest::Response) -> Result<reqwest::Response> {
    if resp.status().is_success() {
        Ok(resp)
    } else {
        Err(read_error(resp).await)
    }
}

async fn read_error(resp: reqwest::Response) -> anyhow::Error {
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    let message = serde_json::from_str::<Value>(&body)
        .ok()
        .and_then(|v| {
            let obj = v
                .get("error_description")
                .or_else(|| v.get("msg"))
                .or_else(|| v.get("message"))
                .or_else(|| v.get("error"));
            obj.and_then(Value::as_str).map(str::to_string)
        })
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| {
            if body.is_empty() {
                status.to_string()
            } else {
                body
            }
        });
    if status == StatusCode::UNAUTHORIZED {
        anyhow!("Session expired — please sign in again ({message})")
    } else {
        anyhow!("{message} ({status})")
    }
}
