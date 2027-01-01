use exact_app::{Error, State, http};
use exact_types::{BuildStatus, SaveReply};
use serde_json::Value;

const REPO: &str = "SamChou19815/SamChou19815";

pub fn test_token_store() -> bool {
    std::env::var("SAM_APPS_TEST_MODE")
        .map(|v| v == "1")
        .unwrap_or(false)
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
mod apple {
    use std::ffi::{CStr, CString, c_void};
    use std::sync::OnceLock;

    type Obj = *mut c_void;
    type OSStatus = i32;

    unsafe extern "C" {
        fn dlopen(path: *const i8, mode: i32) -> *mut c_void;
        fn dlsym(h: *mut c_void, sym: *const i8) -> *mut c_void;
    }

    struct Syms {
        msg_send: usize,
        get_class: usize,
        reg_sel: usize,
        add: usize,
        copy: usize,
        del: usize,
        k_sec_class: Obj,
        k_sec_generic: Obj,
        k_sec_service: Obj,
        k_sec_account: Obj,
        k_sec_value_data: Obj,
        k_sec_return_data: Obj,
    }
    unsafe impl Send for Syms {}
    unsafe impl Sync for Syms {}

    fn syms() -> &'static Syms {
        static S: OnceLock<Syms> = OnceLock::new();
        S.get_or_init(|| unsafe {
            let libobjc = dlopen(c"/usr/lib/libobjc.A.dylib".as_ptr(), 2);
            let secd = dlopen(
                c"/System/Library/Frameworks/Security.framework/Security".as_ptr(),
                2,
            );
            let sym = |h: *mut c_void, s: &CStr| dlsym(h, s.as_ptr()) as usize;
            let ptr_const =
                |h: *mut c_void, s: &CStr| *(dlsym(h, s.as_ptr()) as *const *const c_void);
            Syms {
                msg_send: sym(libobjc, c"objc_msgSend"),
                get_class: sym(libobjc, c"objc_getClass"),
                reg_sel: sym(libobjc, c"sel_registerName"),
                add: sym(secd, c"SecItemAdd"),
                copy: sym(secd, c"SecItemCopyMatching"),
                del: sym(secd, c"SecItemDelete"),
                k_sec_class: ptr_const(secd, c"kSecClass") as Obj,
                k_sec_generic: ptr_const(secd, c"kSecClassGenericPassword") as Obj,
                k_sec_service: ptr_const(secd, c"kSecAttrService") as Obj,
                k_sec_account: ptr_const(secd, c"kSecAttrAccount") as Obj,
                k_sec_value_data: ptr_const(secd, c"kSecValueData") as Obj,
                k_sec_return_data: ptr_const(secd, c"kSecReturnData") as Obj,
            }
        })
    }
    fn sel(name: &str) -> Obj {
        let c = CString::new(name).unwrap();
        let f: unsafe extern "C" fn(*const i8) -> Obj =
            unsafe { std::mem::transmute(syms().reg_sel) };
        unsafe { f(c.as_ptr()) }
    }

    fn cls(name: &str) -> Obj {
        let c = CString::new(name).unwrap();
        let f: unsafe extern "C" fn(*const i8) -> Obj =
            unsafe { std::mem::transmute(syms().get_class) };
        unsafe { f(c.as_ptr()) }
    }

    unsafe fn m0(o: Obj, s: Obj) -> Obj {
        let f: unsafe extern "C" fn(Obj, Obj) -> Obj = std::mem::transmute(syms().msg_send);
        f(o, s)
    }
    unsafe fn m1(o: Obj, s: Obj, a: *const c_void) -> Obj {
        let f: unsafe extern "C" fn(Obj, Obj, *const c_void) -> Obj =
            std::mem::transmute(syms().msg_send);
        f(o, s, a)
    }
    unsafe fn m1_bool(o: Obj, s: Obj, a: bool) -> Obj {
        let f: unsafe extern "C" fn(Obj, Obj, bool) -> Obj = std::mem::transmute(syms().msg_send);
        f(o, s, a)
    }
    unsafe fn m1_usize(o: Obj, s: Obj) -> usize {
        let f: unsafe extern "C" fn(Obj, Obj) -> usize = std::mem::transmute(syms().msg_send);
        f(o, s)
    }
    unsafe fn m_data_bytes(o: Obj, s: Obj, p: *const u8, n: usize) -> Obj {
        let f: unsafe extern "C" fn(Obj, Obj, *const u8, usize) -> Obj =
            std::mem::transmute(syms().msg_send);
        f(o, s, p, n)
    }
    unsafe fn m_dict(o: Obj, s: Obj, vals: *const Obj, keys: *const Obj, n: usize) -> Obj {
        let f: unsafe extern "C" fn(Obj, Obj, *const Obj, *const Obj, usize) -> Obj =
            std::mem::transmute(syms().msg_send);
        f(o, s, vals, keys, n)
    }
    fn pool_new() -> Obj {
        unsafe { m0(m0(cls("NSAutoreleasePool"), sel("alloc")), sel("init")) }
    }
    fn pool_drain(p: Obj) {
        unsafe {
            m0(p, sel("drain"));
        }
    }

    fn nsstr(s: &str) -> Obj {
        let c = CString::new(s).unwrap();
        unsafe {
            m1(
                cls("NSString"),
                sel("stringWithUTF8String:"),
                c.as_ptr() as *const c_void,
            )
        }
    }

    fn make_dict(pairs: &[(Obj, Obj)]) -> Obj {
        let mut keys: Vec<Obj> = pairs.iter().map(|p| p.0).collect();
        let mut vals: Vec<Obj> = pairs.iter().map(|p| p.1).collect();
        unsafe {
            m_dict(
                cls("NSDictionary"),
                sel("dictionaryWithObjects:forKeys:count:"),
                vals.as_mut_ptr(),
                keys.as_mut_ptr(),
                pairs.len(),
            )
        }
    }

    fn query_dict(extra: &[(Obj, Obj)]) -> Obj {
        let y = syms();
        let mut pairs = vec![
            (y.k_sec_class, y.k_sec_generic),
            (y.k_sec_service, nsstr(SERVICE)),
            (y.k_sec_account, nsstr(ACCOUNT)),
        ];
        pairs.extend_from_slice(extra);
        make_dict(&pairs)
    }

    const ITEM_NOT_FOUND: OSStatus = -25300;
    const SERVICE: &str = "com.developersam.sam-apps";
    const ACCOUNT: &str = "github.api.token";
    static KC_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn sec_item_copy(q: Obj) -> (OSStatus, *const c_void) {
        let f: unsafe extern "C" fn(*const c_void, *mut *const c_void) -> OSStatus =
            unsafe { std::mem::transmute(syms().copy) };
        let mut out: *const c_void = std::ptr::null();
        let st = unsafe { f(q as *const c_void, &mut out) };
        (st, out)
    }
    fn sec_item_delete(q: Obj) -> OSStatus {
        let f: unsafe extern "C" fn(*const c_void) -> OSStatus =
            unsafe { std::mem::transmute(syms().del) };
        unsafe { f(q as *const c_void) }
    }

    pub fn info_str(key: &str) -> Option<String> {
        let pool = pool_new();
        let out = unsafe {
            let bundle = m0(cls("NSBundle"), sel("mainBundle"));
            let v = if bundle.is_null() {
                std::ptr::null_mut()
            } else {
                m1(
                    bundle,
                    sel("objectForInfoDictionaryKey:"),
                    nsstr(key) as *const c_void,
                )
            };
            if v.is_null() {
                None
            } else {
                let c = m0(v, sel("UTF8String")) as *const i8;
                if c.is_null() {
                    None
                } else {
                    CStr::from_ptr(c).to_str().ok().map(str::to_string)
                }
            }
        };
        pool_drain(pool);
        out
    }

    pub fn kc_read() -> Option<String> {
        let y = syms();
        let pool = pool_new();
        let out = unsafe {
            let yes = m1_bool(cls("NSNumber"), sel("numberWithBool:"), true);
            let rq = query_dict(&[(y.k_sec_return_data, yes)]);
            let (st, res) = sec_item_copy(rq);
            if st != 0 || res.is_null() {
                None
            } else {
                let obj = res as Obj;
                let n = m1_usize(obj, sel("length"));
                let p = m0(obj, sel("bytes")) as *const u8;
                if p.is_null() || n == 0 || n > 65536 {
                    None
                } else {
                    String::from_utf8(std::slice::from_raw_parts(p, n).to_vec()).ok()
                }
            }
        };
        pool_drain(pool);
        out
    }

    pub fn kc_write(tok: &str) -> Result<(), String> {
        let _g = KC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let pool = pool_new();
        let st = unsafe {
            let data = m_data_bytes(
                cls("NSData"),
                sel("dataWithBytes:length:"),
                tok.as_ptr(),
                tok.len(),
            );
            let d = query_dict(&[(syms().k_sec_value_data, data)]);
            let addf: unsafe extern "C" fn(*const c_void, *mut *const c_void) -> OSStatus =
                std::mem::transmute(syms().add);
            sec_item_delete(query_dict(&[]));
            addf(d as *const c_void, std::ptr::null_mut())
        };
        pool_drain(pool);
        if st != 0 {
            Err(format!("Keychain write failed (status {st})"))
        } else {
            Ok(())
        }
    }

    pub fn kc_delete() -> Result<(), String> {
        let _g = KC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let pool = pool_new();
        let st = sec_item_delete(query_dict(&[]));
        pool_drain(pool);
        if st != 0 && st != ITEM_NOT_FOUND {
            Err(format!("Keychain delete failed (status {st})"))
        } else {
            Ok(())
        }
    }
}

#[cfg(not(any(target_os = "ios", target_os = "macos")))]
mod apple {
    pub fn info_str(_key: &str) -> Option<String> {
        None
    }
    pub fn read_token() -> Option<String> {
        None
    }
    pub fn write_token(_tok: &str) -> Result<(), String> {
        Err("Keychain unavailable on this host".into())
    }
    pub fn delete_token() -> Result<(), String> {
        Ok(())
    }
}

fn token_file_path() -> std::path::PathBuf {
    if let Ok(p) = std::env::var("SAM_APPS_TOKEN_FILE") {
        if !p.trim().is_empty() {
            return std::path::PathBuf::from(p);
        }
    }
    if let Ok(sp) = std::env::var("SAM_APPS_SESSION_FILE") {
        if let Some(parent) = std::path::Path::new(&sp).parent() {
            return parent.join("github-token.key");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
    std::path::PathBuf::from(home)
        .join("Library/Application Support/com.developersam.sam-apps/github-token.key")
}

fn file_read_token() -> Option<String> {
    std::fs::read_to_string(token_file_path())
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn file_write_token(tok: &str) -> Result<(), String> {
    let p = token_file_path();
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create storage folder: {e}"))?;
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts
        .open(&p)
        .map_err(|e| format!("Could not open token storage: {e}"))?;
    std::io::Write::write_all(&mut f, tok.as_bytes())
        .map_err(|e| format!("Could not write token: {e}"))
}

fn file_delete_token() {
    let _ = std::fs::remove_file(token_file_path());
}

pub fn current_token(mem: &State<Option<String>>) -> Option<String> {
    if test_token_store() {
        mem.get()
    } else {
        apple::kc_read().or_else(file_read_token)
    }
}

pub fn save_token(tok: String, mem: &State<Option<String>>) -> SaveReply {
    let t = tok.trim().to_string();
    if t.len() < 10 {
        return SaveReply {
            ok: false,
            message: "Enter a valid GitHub personal access token.".into(),
        };
    }
    if test_token_store() {
        mem.set(Some(t));
        return SaveReply {
            ok: true,
            message: "GitHub token saved on this device".into(),
        };
    }
    if apple::kc_write(&t).is_err() {
        if let Err(e) = file_write_token(&t) {
            return SaveReply {
                ok: false,
                message: e,
            };
        }
    }
    SaveReply {
        ok: true,
        message: "GitHub token saved on this device".into(),
    }
}

pub fn clear_token(mem: &State<Option<String>>) -> SaveReply {
    if test_token_store() {
        mem.set(None);
        return SaveReply {
            ok: true,
            message: "GitHub token removed".into(),
        };
    }
    let _ = apple::kc_delete();
    file_delete_token();
    SaveReply {
        ok: true,
        message: "GitHub token removed".into(),
    }
}

fn is_hex40(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn extract_sha(body: &str) -> Option<String> {
    let bytes = body.as_bytes();
    for i in 0..bytes.len().saturating_sub(39) {
        let w = &body[i..i + 40];
        if w.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(w.to_string());
        }
    }
    None
}

fn short12(s: &str) -> String {
    if s.is_empty() {
        "unknown".into()
    } else {
        s.chars().take(12).collect()
    }
}

fn age_of_secs(secs: i64) -> String {
    let now = chrono::Utc::now().timestamp();
    let diff = now - secs;
    if diff < 60 {
        "just now".into()
    } else if diff < 3600 {
        format!("{} min ago", diff / 60)
    } else if diff < 86400 {
        format!("{:.1} hours ago", (diff as f64) / 3600.0)
    } else {
        format!("{} days ago", diff / 86400)
    }
}

fn age_of_iso(iso: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(iso)
        .map(|dt| age_of_secs(dt.timestamp()))
        .unwrap_or_else(|_| "unknown time".into())
}

fn build_epoch(build: &str) -> Option<i64> {
    build
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|v| *v > 1_600_000_000)
}

async fn gh_get(url: &str, token: Option<&str>) -> Result<(u16, Value), Error> {
    let mut req = http::request("GET", url)
        .header("User-Agent", "SamApps-BuildStatus")
        .header("Accept", "application/vnd.github+json");
    if let Some(t) = token {
        req = req.header("Authorization", format!("Bearer {t}"));
    }
    let reply = req
        .send()
        .await
        .map_err(|e| Error::code("E_GH_NET", format!("GitHub request failed: {e}")))?;
    let body = serde_json::from_slice::<Value>(&reply.body).unwrap_or(Value::Null);
    Ok((reply.status, body))
}

fn platform_tag() -> (&'static str, &'static str) {
    if cfg!(target_os = "ios") {
        ("ios", "sam-apps-ios-latest")
    } else {
        ("macos", "sam-apps-latest")
    }
}

pub async fn load_status(mem: &State<Option<String>>, _tick: f64) -> Result<BuildStatus, Error> {
    let token = current_token(mem);
    let has_token = token.is_some();
    let (platform, tag) = platform_tag();
    let current_commit = if test_token_store() {
        "1111111111111111111111111111111111111111".to_string()
    } else {
        apple::info_str("SamAppsCommit")
            .or_else(|| std::env::var("SAM_APPS_BUILD_COMMIT").ok())
            .unwrap_or_else(|| "dev".into())
    };
    let current_version =
        apple::info_str("CFBundleShortVersionString").unwrap_or_else(|| "1.0.0".into());
    let current_build = apple::info_str("CFBundleVersion").unwrap_or_else(|| "0".into());
    let current_age_text = build_epoch(&current_build)
        .map(|e| format!("Built {} (epoch {e})", age_of_secs(e)))
        .unwrap_or_default();

    let base = BuildStatus {
        platform: platform.into(),
        current_commit,
        current_version,
        current_build,
        current_age_text,
        latest_commit: String::new(),
        latest_short: String::new(),
        latest_published_at: String::new(),
        latest_age_text: String::new(),
        release_name: tag.into(),
        release_url: format!("https://github.com/{REPO}/releases/tag/{tag}"),
        behind_text: String::new(),
        ahead_text: String::new(),
        status_text: String::new(),
        detail_text: String::new(),
        state: "idle".into(),
        has_token,
    };
    let url = format!("https://api.github.com/repos/{REPO}/releases/tags/{tag}");
    let (code, rel) = match gh_get(&url, token.as_deref()).await {
        Ok(r) => r,
        Err(e) => {
            return Ok(BuildStatus {
                status_text: "Could not reach GitHub".into(),
                detail_text: e.to_string(),
                state: "error".into(),
                ..base
            });
        }
    };
    if code != 200 {
        let msg = rel
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if code == 403 || code == 429 {
            let detail = if has_token {
                format!(
                    "Authenticated GitHub request failed ({code}). {msg} Remove or replace the token below."
                )
            } else {
                format!(
                    "Anonymous GitHub limit is 60 requests/hour per IP ({msg}). Paste a Personal Access Token below — stored only in Keychain."
                )
            };
            return Ok(BuildStatus {
                status_text: "GitHub API rate limit reached".into(),
                detail_text: detail,
                state: "rate-limited".into(),
                ..base
            });
        }
        return Ok(BuildStatus {
            status_text: format!("GitHub returned HTTP {code}"),
            detail_text: msg,
            state: "error".into(),
            ..base
        });
    }

    let latest_commit = rel
        .get("body")
        .and_then(Value::as_str)
        .and_then(extract_sha)
        .or_else(|| {
            rel.get("target_commitish")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();
    let latest_short = short12(&latest_commit);
    let latest_published_at = rel
        .get("published_at")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let latest_age_text = age_of_iso(&latest_published_at);
    let release_name = rel
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(tag)
        .to_string();
    let release_url = rel
        .get("html_url")
        .and_then(Value::as_str)
        .unwrap_or(&base.release_url)
        .to_string();
    let common = BuildStatus {
        latest_commit: latest_commit.clone(),
        latest_short,
        latest_published_at,
        latest_age_text,
        release_name,
        release_url,
        ..base
    };
    if !is_hex40(&common.current_commit) || !is_hex40(&common.latest_commit) {
        let detail = format!(
            "Current build: {} ({}). Latest release published {}. Install a CI-stamped release to see exact commit lag.",
            short12(&common.current_commit),
            if common.current_age_text.is_empty() {
                "build time unknown".to_string()
            } else {
                common.current_age_text.clone()
            },
            common.latest_age_text
        );
        return Ok(BuildStatus {
            status_text: format!("Latest build: {}", common.latest_short),
            detail_text: detail,
            state: "dev".into(),
            ..common
        });
    }

    if common
        .current_commit
        .eq_ignore_ascii_case(&common.latest_commit)
    {
        return Ok(BuildStatus {
            behind_text: "0".into(),
            ahead_text: "0".into(),
            status_text: "Up to date".into(),
            detail_text: format!(
                "This build is running the latest release commit ({}).",
                short12(&common.current_commit)
            ),
            state: "ok".into(),
            ..common
        });
    }

    let curl = format!(
        "https://api.github.com/repos/{REPO}/compare/{}...{}",
        common.current_commit, common.latest_commit
    );
    let (ccode, cmp) = match gh_get(&curl, token.as_deref()).await {
        Ok(r) => r,
        Err(e) => {
            return Ok(BuildStatus {
                status_text: "Commit comparison failed".into(),
                detail_text: e.to_string(),
                state: "error".into(),
                ..common
            });
        }
    };
    if ccode != 200 {
        let msg = cmp
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        return Ok(BuildStatus {
            status_text: "Could not compare build commits".into(),
            detail_text: format!("GitHub compare returned HTTP {ccode}. {msg}"),
            state: "error".into(),
            ..common
        });
    }
    // GitHub compare base...head: ahead_by = commits in head (latest) not in base (current) = our lag.
    let behind = cmp.get("ahead_by").and_then(Value::as_i64).unwrap_or(0);
    let ahead = cmp.get("behind_by").and_then(Value::as_i64).unwrap_or(0);
    let status_text = if behind > 0 {
        format!(
            "{} commit{} behind latest build",
            behind,
            if behind == 1 { "" } else { "s" }
        )
    } else if ahead > 0 {
        "At latest release commit".into()
    } else {
        "Up to date".into()
    };
    let detail_text = if ahead > 0 && behind > 0 {
        format!(
            "Current {} vs latest {} (diverged: {} behind, {} local commit(s) not in release).",
            short12(&common.current_commit),
            common.latest_short,
            behind,
            ahead
        )
    } else if ahead > 0 {
        format!(
            "Current build includes the latest release commit plus {} local commit(s) not yet in release ({}).",
            ahead,
            short12(&common.current_commit)
        )
    } else {
        format!(
            "Current {} -> latest {}. Latest build published {}.",
            short12(&common.current_commit),
            common.latest_short,
            common.latest_age_text
        )
    };
    Ok(BuildStatus {
        behind_text: behind.to_string(),
        ahead_text: ahead.to_string(),
        status_text,
        detail_text,
        state: if behind > 0 {
            "behind".into()
        } else {
            "ok".into()
        },
        ..common
    })
}
