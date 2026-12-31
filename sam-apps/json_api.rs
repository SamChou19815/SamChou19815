use crate::supa::{SessionCache, ensure_session, rest, url_encode};
use exact_app::{Error, State};
use exact_types::{FormatResult, JsonCheck, JsonDocReply, SaveReply};
use sam_logic::date::format_utc_iso;
use serde_json::{json, Value};

pub async fn load_small_app_json(
    cache: &State<SessionCache>,
    app_id: &str,
) -> Result<JsonDocReply, Error> {
    let sess = ensure_session(cache, false).await?;
    let path = format!(
        "/rest/v1/random_small_apps?select=data&user_id=eq.{}&app_id=eq.{}&limit=1",
        url_encode(&sess.user_id),
        url_encode(app_id)
    );
    let val = rest(cache, "GET", &path, None, None).await?;
    let data = val.as_array().and_then(|a| a.first()).and_then(|r| r.get("data")).cloned();
    let exists = data.is_some();
    let text = match data {
        Some(v) => format!("{}\n", serde_json::to_string_pretty(&v).unwrap_or_else(|_| "{}".into())),
        None => "{}\n".to_string(),
    };
    Ok(JsonDocReply { text, exists, app_id: app_id.to_string() })
}

pub fn validate_json_text(text: String) -> JsonCheck {
    if text.trim().is_empty() {
        return JsonCheck { ok: false, message: "Document is empty".into() };
    }
    match serde_json::from_str::<Value>(&text) {
        Ok(_) => JsonCheck { ok: true, message: "Valid JSON".into() },
        Err(e) => JsonCheck { ok: false, message: format!("Line {} column {}: {}", e.line(), e.column(), e) },
    }
}

pub fn format_json_text(text: String, minify: bool) -> FormatResult {
    match serde_json::from_str::<Value>(&text) {
        Ok(v) => {
            let out = if minify {
                serde_json::to_string(&v)
            } else {
                serde_json::to_string_pretty(&v).map(|s| format!("{s}\n"))
            };
            match out {
                Ok(t) => FormatResult { ok: true, text: t, message: if minify { "Minified" } else { "Formatted" }.into() },
                Err(e) => FormatResult { ok: false, text: String::new(), message: e.to_string() },
            }
        }
        Err(e) => FormatResult {
            ok: false,
            text: String::new(),
            message: format!("Invalid JSON at line {} column {}: {}", e.line(), e.column(), e),
        },
    }
}

pub async fn save_small_app_json(
    cache: &State<SessionCache>,
    app_id: &str,
    text: &str,
) -> Result<SaveReply, Error> {
    let sess = ensure_session(cache, false).await?;
    if app_id.trim().is_empty() || app_id == "edit-json" {
        return Ok(SaveReply { ok: false, message: "Choose a valid small app.".into() });
    }
    let data: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) => return Ok(SaveReply { ok: false, message: format!("Invalid JSON: {e}") }),
    };
    let body = json!([{
        "user_id": sess.user_id,
        "app_id": app_id,
        "data": data,
        "updated_at": format_utc_iso(chrono::Utc::now()),
    }]);
    rest(
        cache,
        "POST",
        "/rest/v1/random_small_apps?on_conflict=user_id,app_id",
        Some(&body),
        Some("resolution=merge-duplicates,return=minimal"),
    )
    .await?;
    Ok(SaveReply { ok: true, message: format!("Saved JSON for {app_id}") })
}
