//! Zip addons: a `manifest.json` and a JavaScript file, run by an embedded
//! QuickJS engine. Each addon gets its own engine on its own thread, and can
//! only reach the outside world through `host`:
//!
//! - `host.http(req)`: HTTPS requests, only to the hosts its manifest lists
//!   under `permissions`;
//! - `host.storage`: a small private key/value store (tokens, caches);
//! - `host.settings()`: what the user typed into the addon's settings;
//! - `host.oauth({url, port})`: opens a sign-in page in the browser and
//!   waits for it to redirect back to `http://127.0.0.1:<port>`;
//! - `host.md5`, `host.sha256`, `host.random`, `host.base64`, `host.log`.
//!
//! It answers by defining global functions: `home()`, `browse(id)`,
//! `search(q)`, `resolve(id, intent)` and optionally `status()` and actions
//! named in its manifest. See docs/extensions/zip-addons.md.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Result};
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{json, Value};

use super::Manifest;

/// How long one call may run its own JavaScript (host calls don't count).
const JS_BUDGET: Duration = Duration::from_secs(20);
const MAX_ZIP: u64 = 20 << 20;

static APP: OnceLock<tauri::AppHandle> = OnceLock::new();
static RUNNING: OnceLock<Mutex<HashMap<String, Arc<Engine>>>> = OnceLock::new();

pub fn init(app: &tauri::AppHandle) {
    let _ = APP.set(app.clone());
}

fn root() -> Result<PathBuf> {
    Ok(dirs::data_dir().ok_or_else(|| anyhow!("No app data folder"))?.join("com.ryanmah.rytunes").join("addons"))
}

pub fn addon_dir(id: &str) -> Result<PathBuf> {
    Ok(root()?.join(id))
}

fn data_file(id: &str) -> Result<PathBuf> {
    Ok(root()?.join(".data").join(format!("{id}.json")))
}

// ---- Installing ------------------------------------------------------------

/// Unpacks an addon zip into the addons folder and returns its manifest.
pub fn install_zip(zip_path: &Path) -> Result<Manifest> {
    let file = std::fs::File::open(zip_path).map_err(|e| anyhow!("Couldn't open that file: {e}"))?;
    if file.metadata()?.len() > MAX_ZIP {
        bail!("That file is too large to be an addon.");
    }
    let mut zip = zip::ZipArchive::new(file).map_err(|_| anyhow!("That isn't a zip file."))?;
    // The manifest may be at the top or inside one folder.
    let manifest_name = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().and_then(|f| f.name().ok().map(|n| n.to_string())))
        .filter(|n| n == "manifest.json" || (n.ends_with("/manifest.json") && n.matches('/').count() == 1))
        .min_by_key(|n| n.len())
        .ok_or_else(|| anyhow!("That zip has no manifest.json, so it isn't a ryTunes addon."))?;
    let prefix = manifest_name.trim_end_matches("manifest.json").to_string();
    let mut text = String::new();
    zip.by_name(&manifest_name)?.read_to_string(&mut text)?;
    let m: Manifest = serde_json::from_str(&text).map_err(|e| anyhow!("Its manifest.json can't be read: {e}"))?;
    // A built-in feature's addon carries no script: installing it turns the
    // feature on.
    if m.kind == "builtin" {
        if !BUILTIN_FEATURES.contains(&m.id.as_str()) {
            bail!("ryTunes doesn't have a built-in {} to turn on.", m.name);
        }
        return Ok(m);
    }
    let m = validate(m)?;
    let staging = root()?.join(format!(".installing-{}", m.id));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging)?;
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        let Some(rel) = f.enclosed_name() else { continue };
        let Ok(rel) = rel.strip_prefix(&prefix) else { continue };
        if f.is_dir() || rel.as_os_str().is_empty() {
            continue;
        }
        total += f.size();
        if total > 4 * MAX_ZIP {
            bail!("That addon unpacks to too much data.");
        }
        let out = staging.join(rel);
        std::fs::create_dir_all(out.parent().unwrap_or(&staging))?;
        let mut w = std::fs::File::create(&out)?;
        std::io::copy(&mut f, &mut w)?;
    }
    if !staging.join(&m.main).is_file() {
        bail!("The addon's script ({}) is missing from the zip.", m.main);
    }
    stop(&m.id);
    let dir = addon_dir(&m.id)?;
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::rename(&staging, &dir)?;
    Ok(m)
}

/// Features inside ryTunes that are packaged as addons you can remove and
/// add back (the assistant runs the server Claude connects to, so its code
/// stays in the app).
pub const BUILTIN_FEATURES: &[&str] = &["assistant", "innioasis", "ipod"];

/// Installs an addon shipped with ryTunes from its files.
pub fn install_files(files: &[(&str, &[u8])]) -> Result<Manifest> {
    let manifest = files.iter().find(|(n, _)| *n == "manifest.json").ok_or_else(|| anyhow!("no manifest.json"))?;
    let m = validate(serde_json::from_slice(manifest.1)?)?;
    let staging = root()?.join(format!(".installing-{}", m.id));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging)?;
    for (name, bytes) in files {
        if name.contains("..") || name.contains('/') || name.contains('\\') {
            bail!("bad file name {name}");
        }
        std::fs::write(staging.join(name), bytes)?;
    }
    stop(&m.id);
    let dir = addon_dir(&m.id)?;
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::rename(&staging, &dir)?;
    Ok(m)
}

pub fn uninstall(id: &str) {
    stop(id);
    if let Ok(d) = addon_dir(id) {
        let _ = std::fs::remove_dir_all(d);
    }
    if let Ok(f) = data_file(id) {
        let _ = std::fs::remove_file(f);
    }
}

pub fn validate(mut m: Manifest) -> Result<Manifest> {
    if m.id.is_empty() || !m.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
        bail!("The addon's id must be lowercase letters, digits and dashes.");
    }
    if m.name.trim().is_empty() {
        bail!("The addon has no name.");
    }
    if m.protocol > super::PROTOCOL {
        bail!("This addon needs a newer ryTunes (addon protocol {}).", m.protocol);
    }
    if m.main.is_empty() {
        m.main = "main.js".into();
    }
    if m.main.contains("..") || m.main.starts_with('/') || m.main.contains('\\') {
        bail!("The addon's main script must be a file inside the zip.");
    }
    for p in &m.permissions {
        let host = p.trim_start_matches("*.");
        if host.is_empty() || host.contains('/') || host.contains('*') || !host.contains('.') {
            bail!("The addon asks for an invalid host permission: {p}");
        }
    }
    if m.capabilities.is_empty() {
        m.capabilities = vec!["home".into()];
    }
    m.kind = "script".into();
    m.endpoint.clear();
    m.builtin = false;
    Ok(m)
}

// ---- Running ---------------------------------------------------------------

struct CallMsg {
    func: String,
    args: Vec<Value>,
    reply: mpsc::Sender<Result<Value, String>>,
}

struct Engine {
    tx: Mutex<mpsc::Sender<CallMsg>>,
}

fn running() -> &'static Mutex<HashMap<String, Arc<Engine>>> {
    RUNNING.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn stop(id: &str) {
    running().lock().remove(id);
}

/// Calls one of the addon's functions with JSON arguments. Blocks; returns
/// `Value::Null` for functions that return nothing.
pub fn call(m: &Manifest, func: &str, args: Vec<Value>, timeout: Duration) -> Result<Value> {
    let engine = {
        let mut r = running().lock();
        match r.get(&m.id) {
            Some(e) => e.clone(),
            None => {
                let e = Arc::new(start(m)?);
                r.insert(m.id.clone(), e.clone());
                e
            }
        }
    };
    let (tx, rx) = mpsc::channel();
    engine
        .tx
        .lock()
        .send(CallMsg { func: func.to_string(), args, reply: tx })
        .map_err(|_| {
            stop(&m.id);
            anyhow!("{} stopped; try again.", m.name)
        })?;
    match rx.recv_timeout(timeout) {
        Ok(r) => r.map_err(|e| anyhow!("{e}")),
        Err(_) => bail!("{} didn't answer in time.", m.name),
    }
}

const PRELUDE: &str = r#"
(function () {
  const call = (name, arg) => {
    const r = JSON.parse(__host(name, JSON.stringify(arg === undefined ? null : arg)));
    if (r && r.__error) throw new Error(r.__error);
    return r;
  };
  globalThis.host = Object.freeze({
    http: (req) => { const r = call("http", typeof req === "string" ? { url: req } : req); r.json = () => JSON.parse(r.body); return r; },
    storage: Object.freeze({
      get: (k) => call("storage.get", k),
      set: (k, v) => { call("storage.set", [k, v]); },
      remove: (k) => { call("storage.remove", k); },
    }),
    settings: () => call("settings"),
    forgetSetting: (k) => { call("settings.forget", k); },
    oauth: (o) => call("oauth", o),
    open: (url) => { call("open", String(url)); },
    sleep: (ms) => { call("sleep", Math.max(0, Number(ms) || 0)); },
    md5: (s) => call("md5", String(s)),
    sha256: (s, enc) => call("sha256", [String(s), enc || "hex"]),
    random: (n) => call("random", n || 32),
    base64: (s, urlSafe) => call("base64", [String(s), !!urlSafe]),
    unbase64: (s) => call("unbase64", String(s)),
    log: (...a) => { call("log", a.map(String).join(" ")); },
  });
  globalThis.console = Object.freeze({ log: host.log, warn: host.log, error: host.log });
})();
"#;

fn start(m: &Manifest) -> Result<Engine> {
    let dir = addon_dir(&m.id)?;
    let src = std::fs::read_to_string(dir.join(&m.main)).map_err(|e| anyhow!("{}'s script couldn't be read: {e}", m.name))?;
    let (tx, rx) = mpsc::channel::<CallMsg>();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
    let m = m.clone();
    std::thread::Builder::new().name(format!("addon-{}", m.id)).spawn(move || run(m, src, rx, ready_tx))?;
    ready_rx.recv().map_err(|_| anyhow!("The addon stopped while starting."))?.map_err(|e| anyhow!(e))?;
    Ok(Engine { tx: Mutex::new(tx) })
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn exception_text(ctx: &rquickjs::Ctx<'_>, e: rquickjs::Error) -> String {
    if matches!(e, rquickjs::Error::Exception) {
        let v = ctx.catch();
        if let Some(ex) = v.as_exception() {
            return ex.message().unwrap_or_else(|| "error".into());
        }
        if let Ok(s) = v.get::<String>() {
            return s;
        }
        return "The addon threw an error.".into();
    }
    e.to_string()
}

fn run(m: Manifest, src: String, rx: mpsc::Receiver<CallMsg>, ready: mpsc::Sender<Result<(), String>>) {
    use rquickjs::{Context, Function, Runtime};
    let rt = match Runtime::new() {
        Ok(r) => r,
        Err(e) => {
            let _ = ready.send(Err(e.to_string()));
            return;
        }
    };
    rt.set_memory_limit(96 << 20);
    rt.set_max_stack_size(1 << 20);
    let deadline = Arc::new(AtomicU64::new(u64::MAX));
    {
        let d = deadline.clone();
        rt.set_interrupt_handler(Some(Box::new(move || now_ms() > d.load(Ordering::Relaxed))));
    }
    let ctx = match Context::full(&rt) {
        Ok(c) => c,
        Err(e) => {
            let _ = ready.send(Err(e.to_string()));
            return;
        }
    };
    let host = Arc::new(Host::new(&m));
    let started = ctx.with(|ctx| -> Result<(), String> {
        let h = host.clone();
        let d = deadline.clone();
        let f = Function::new(ctx.clone(), move |name: String, arg: String| -> String {
            let out = match serde_json::from_str::<Value>(&arg) {
                Ok(a) => h.handle(&name, a).unwrap_or_else(|e| json!({ "__error": e.to_string() })),
                Err(e) => json!({ "__error": e.to_string() }),
            };
            // Time spent waiting on the network or the browser doesn't count.
            d.store(now_ms() + JS_BUDGET.as_millis() as u64, Ordering::Relaxed);
            out.to_string()
        })
        .map_err(|e| e.to_string())?;
        ctx.globals().set("__host", f).map_err(|e| e.to_string())?;
        ctx.eval::<(), _>(PRELUDE).map_err(|e| exception_text(&ctx, e))?;
        deadline.store(now_ms() + JS_BUDGET.as_millis() as u64, Ordering::Relaxed);
        let r = ctx.eval::<(), _>(src.as_str()).map_err(|e| format!("{}: {}", m.name, exception_text(&ctx, e)));
        deadline.store(u64::MAX, Ordering::Relaxed);
        r
    });
    let ok = started.is_ok();
    let _ = ready.send(started);
    if !ok {
        return;
    }
    while let Ok(msg) = rx.recv() {
        deadline.store(now_ms() + JS_BUDGET.as_millis() as u64, Ordering::Relaxed);
        let result = ctx.with(|ctx| -> Result<Value, String> {
            let f: Function = ctx
                .globals()
                .get::<_, Option<Function>>(msg.func.as_str())
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("{} can't do that ({}).", m.name, msg.func))?;
            let mut args = rquickjs::function::Args::new(ctx.clone(), msg.args.len());
            for a in &msg.args {
                let v = ctx.json_parse(a.to_string()).map_err(|e| e.to_string())?;
                args.push_arg(v).map_err(|e| e.to_string())?;
            }
            let v: rquickjs::Value = f.call_arg(args).map_err(|e| exception_text(&ctx, e))?;
            if v.is_undefined() || v.is_null() {
                return Ok(Value::Null);
            }
            let s = ctx.json_stringify(v).map_err(|e| exception_text(&ctx, e))?;
            let s = s.map(|s| s.to_string().unwrap_or_default()).unwrap_or_default();
            serde_json::from_str(&s).map_err(|e| e.to_string())
        });
        deadline.store(u64::MAX, Ordering::Relaxed);
        let _ = msg.reply.send(result);
    }
}

// ---- What an addon may do --------------------------------------------------

struct Host {
    id: String,
    name: String,
    permissions: Vec<String>,
    data: Mutex<Option<Value>>,
    http: reqwest::blocking::Client,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct HttpReq {
    url: String,
    method: String,
    headers: HashMap<String, String>,
    query: HashMap<String, String>,
    body: Option<String>,
    form: Option<HashMap<String, String>>,
    json: Option<Value>,
}

pub fn host_allowed(permissions: &[String], url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else { return false };
    let Some(host) = u.host_str() else { return false };
    let local_test = cfg!(debug_assertions) && u.scheme() == "http" && host == "127.0.0.1";
    if u.scheme() != "https" && !local_test {
        return false;
    }
    if local_test && std::env::var_os("RYTUNES_ADDON_LOCAL").is_some() {
        return true;
    }
    permissions.iter().any(|p| match p.strip_prefix("*.") {
        Some(base) => host == base || host.ends_with(&format!(".{base}")),
        None => host == p,
    })
}

impl Host {
    fn new(m: &Manifest) -> Self {
        // Redirects may only lead to hosts the addon is allowed to reach.
        let perms = m.permissions.clone();
        let policy = reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= 10 {
                attempt.error("too many redirects")
            } else if host_allowed(&perms, attempt.url().as_str()) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        });
        Self {
            id: m.id.clone(),
            name: m.name.clone(),
            permissions: m.permissions.clone(),
            data: Mutex::new(None),
            http: reqwest::blocking::Client::builder()
                .redirect(policy)
                .user_agent(concat!("ryTunes/", env!("CARGO_PKG_VERSION")))
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(40))
                .build()
                .expect("http client"),
        }
    }

    fn store(&self) -> Value {
        let mut d = self.data.lock();
        if d.is_none() {
            *d = Some(data_file(&self.id).ok().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| json!({})));
        }
        d.clone().unwrap_or_default()
    }

    fn save(&self, v: Value) -> Result<()> {
        let f = data_file(&self.id)?;
        std::fs::create_dir_all(f.parent().unwrap())?;
        let tmp = f.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(&v)?)?;
        crate::youtube::account::restrict(&tmp);
        std::fs::rename(&tmp, &f)?;
        *self.data.lock() = Some(v);
        Ok(())
    }

    fn handle(&self, name: &str, arg: Value) -> Result<Value> {
        match name {
            "http" => self.http(serde_json::from_value(arg)?),
            "storage.get" => Ok(self.store()["store"][arg.as_str().unwrap_or_default()].clone()),
            "storage.set" => {
                let k = arg[0].as_str().ok_or_else(|| anyhow!("storage keys are strings"))?.to_string();
                let mut d = self.store();
                if !d["store"].is_object() {
                    d["store"] = json!({});
                }
                d["store"][k] = arg[1].clone();
                self.save(d)?;
                Ok(Value::Null)
            }
            "storage.remove" => {
                let mut d = self.store();
                if let Some(o) = d["store"].as_object_mut() {
                    o.remove(arg.as_str().unwrap_or_default());
                }
                self.save(d)?;
                Ok(Value::Null)
            }
            "settings" => Ok(match &self.store()["settings"] {
                Value::Object(o) => Value::Object(o.clone()),
                _ => json!({}),
            }),
            // Lets an addon drop a password once it has a session token.
            "settings.forget" => {
                let mut d = self.store();
                if let Some(o) = d["settings"].as_object_mut() {
                    o.remove(arg.as_str().unwrap_or_default());
                }
                self.save(d)?;
                Ok(Value::Null)
            }
            "oauth" => self.oauth(arg),
            "open" => {
                let url = arg.as_str().unwrap_or_default();
                if !host_allowed(&self.permissions, url) {
                    bail!("{} isn't allowed to open {url}.", self.name);
                }
                if !(cfg!(debug_assertions) && std::env::var_os("RYTUNES_ADDON_REMAP").is_some()) {
                    use tauri_plugin_opener::OpenerExt;
                    let app = APP.get().ok_or_else(|| anyhow!("ryTunes isn't ready"))?;
                    app.opener().open_url(url, None::<&str>).map_err(|e| anyhow!("Couldn't open the browser: {e}"))?;
                }
                Ok(Value::Null)
            }
            // Waits up to 10 s (sign-in polling); not counted against the script's time.
            "sleep" => {
                std::thread::sleep(Duration::from_millis(arg.as_u64().unwrap_or(0).min(10_000)));
                Ok(Value::Null)
            }
            "md5" => {
                use md5::Digest;
                Ok(json!(format!("{:x}", md5::Md5::digest(arg.as_str().unwrap_or_default().as_bytes()))))
            }
            "sha256" => {
                use sha2::Digest;
                let d = sha2::Sha256::digest(arg[0].as_str().unwrap_or_default().as_bytes());
                Ok(json!(match arg[1].as_str() {
                    Some("base64url") => b64(&d, true),
                    _ => d.iter().map(|b| format!("{b:02x}")).collect::<String>(),
                }))
            }
            "random" => {
                let n = arg.as_u64().unwrap_or(32).clamp(1, 256) as usize;
                let mut bytes = vec![0u8; n];
                getrandom::getrandom(&mut bytes).map_err(|e| anyhow!("{e}"))?;
                const CH: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
                Ok(json!(bytes.iter().map(|b| CH[*b as usize % CH.len()] as char).collect::<String>()))
            }
            "base64" => Ok(json!(b64(arg[0].as_str().unwrap_or_default().as_bytes(), arg[1].as_bool().unwrap_or(false)))),
            "unbase64" => {
                use base64::Engine;
                let s = arg.as_str().unwrap_or_default();
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(s)
                    .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(s.trim_end_matches('=')))
                    .map_err(|e| anyhow!("{e}"))?;
                Ok(json!(String::from_utf8_lossy(&bytes)))
            }
            "log" => {
                log::info!("[{}] {}", self.id, arg.as_str().unwrap_or_default());
                Ok(Value::Null)
            }
            _ => bail!("Unknown host call {name}"),
        }
    }

    fn http(&self, mut r: HttpReq) -> Result<Value> {
        if !host_allowed(&self.permissions, &r.url) {
            bail!("{} isn't allowed to reach {} (not in its manifest's permissions).", self.name, r.url);
        }
        r.url = test_remap(&r.url);
        let method = if r.method.is_empty() { "GET".to_string() } else { r.method.to_uppercase() };
        let mut req = self.http.request(reqwest::Method::from_bytes(method.as_bytes())?, &r.url);
        if !r.query.is_empty() {
            req = req.query(&r.query);
        }
        for (k, v) in &r.headers {
            req = req.header(k, v);
        }
        if let Some(f) = &r.form {
            req = req.form(f);
        } else if let Some(j) = &r.json {
            req = req.json(j);
        } else if let Some(b) = r.body {
            req = req.body(b);
        }
        let resp = req.send().map_err(|e| anyhow!("{e}"))?;
        let status = resp.status().as_u16();
        let headers: HashMap<String, String> = resp.headers().iter().map(|(k, v)| (k.as_str().to_lowercase(), v.to_str().unwrap_or_default().to_string())).collect();
        let body = resp.text().unwrap_or_default();
        Ok(json!({ "status": status, "ok": (200..300).contains(&status), "headers": headers, "body": body }))
    }

    /// Opens `url` in the browser and waits (up to 5 minutes) for the sign-in
    /// page to redirect to http://127.0.0.1:<port>/…; returns its query.
    fn oauth(&self, arg: Value) -> Result<Value> {
        let url = arg["url"].as_str().ok_or_else(|| anyhow!("oauth needs a url"))?;
        // A fixed https redirect (an app's own) is caught in a ryTunes window;
        // otherwise the browser comes back to a loopback port.
        let redirect = arg["redirect"].as_str().filter(|r| r.starts_with("https://")).map(str::to_string);
        let port = match redirect {
            Some(_) => 0,
            None => arg["port"].as_u64().filter(|p| (1024..=65535).contains(p)).ok_or_else(|| anyhow!("oauth needs a port between 1024 and 65535"))? as u16,
        };
        if !host_allowed(&self.permissions, url) {
            bail!("{} isn't allowed to open {url}.", self.name);
        }
        // Debug test runs: the stand-in sign-in page redirects straight back.
        if cfg!(debug_assertions) && std::env::var_os("RYTUNES_ADDON_REMAP").is_some() && !(redirect.is_some() && std::env::var_os("RYTUNES_OAUTH_WINDOW").is_some()) {
            let resp = reqwest::blocking::Client::builder().redirect(reqwest::redirect::Policy::none()).build()?.get(test_remap(url)).send()?;
            let loc = resp.headers().get("location").and_then(|v| v.to_str().ok()).ok_or_else(|| anyhow!("no redirect"))?;
            let q: HashMap<String, String> = reqwest::Url::parse(loc)?.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
            return Ok(serde_json::to_value(q)?);
        }
        if let Some(redirect) = redirect {
            return self.oauth_window(url, &redirect);
        }
        let listener = std::net::TcpListener::bind(("127.0.0.1", port)).map_err(|e| anyhow!("Couldn't listen for the sign-in on port {port}: {e}"))?;
        listener.set_nonblocking(true)?;
        let app = APP.get().ok_or_else(|| anyhow!("ryTunes isn't ready"))?;
        {
            use tauri_plugin_opener::OpenerExt;
            app.opener().open_url(url, None::<&str>).map_err(|e| anyhow!("Couldn't open the browser: {e}"))?;
        }
        let until = Instant::now() + Duration::from_secs(300);
        loop {
            match listener.accept() {
                Ok((mut s, _)) => {
                    s.set_nonblocking(false)?;
                    s.set_read_timeout(Some(Duration::from_secs(5)))?;
                    let mut buf = [0u8; 8192];
                    let n = s.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let target = req.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/");
                    if target.starts_with("/favicon") {
                        let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                        continue;
                    }
                    let q: HashMap<String, String> = reqwest::Url::parse(&format!("http://127.0.0.1{target}"))
                        .map(|u| u.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect())
                        .unwrap_or_default();
                    let page = format!(
                        "<!doctype html><meta charset=utf-8><title>ryTunes</title><body style=\"font:16px system-ui;background:#111;color:#eee;display:grid;place-items:center;height:90vh\"><p>{} — you can close this tab and go back to ryTunes.</p>",
                        if q.contains_key("error") { "Sign-in was cancelled" } else { "Signed in" }
                    );
                    let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len()).as_bytes());
                    return Ok(serde_json::to_value(q)?);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() > until {
                        bail!("Sign-in timed out.");
                    }
                    std::thread::sleep(Duration::from_millis(150));
                }
                Err(e) => bail!("{e}"),
            }
        }
    }
}

impl Host {
    /// Opens the sign-in page in a ryTunes window and catches the navigation
    /// to `redirect`; returns its query. The page gets no access to ryTunes.
    fn oauth_window(&self, url: &str, redirect: &str) -> Result<Value> {
        use tauri::Manager;
        let app = APP.get().ok_or_else(|| anyhow!("ryTunes isn't ready"))?;
        const LABEL: &str = "addon-signin";
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.destroy();
        }
        let (tx, rx) = mpsc::channel::<Option<HashMap<String, String>>>();
        let nav_tx = Mutex::new(tx.clone());
        let want = redirect.to_string();
        let window = tauri::WebviewWindowBuilder::new(app, LABEL, tauri::WebviewUrl::External(test_remap(url).parse()?))
            .title(format!("Sign in to {}", self.name))
            .inner_size(480.0, 720.0)
            .center()
            .on_navigation(move |u| {
                if u.as_str().starts_with(&want) {
                    let q = u.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
                    let _ = nav_tx.lock().send(Some(q));
                    return false;
                }
                true
            })
            .build()
            .map_err(|e| anyhow!("Couldn't open the sign-in window: {e}"))?;
        let closed_tx = Mutex::new(tx);
        window.on_window_event(move |e| {
            if matches!(e, tauri::WindowEvent::Destroyed) {
                let _ = closed_tx.lock().send(None);
            }
        });
        let got = rx.recv_timeout(Duration::from_secs(600));
        let _ = window.destroy();
        match got {
            Ok(Some(q)) => Ok(serde_json::to_value(q)?),
            Ok(None) => bail!("The sign-in window was closed."),
            Err(_) => bail!("Sign-in timed out."),
        }
    }
}

/// Debug builds only: RYTUNES_ADDON_REMAP="https://api.example.com=http://127.0.0.1:8780;…"
/// sends an addon's requests to local stand-ins.
fn test_remap(url: &str) -> String {
    if !cfg!(debug_assertions) {
        return url.to_string();
    }
    if let Ok(map) = std::env::var("RYTUNES_ADDON_REMAP") {
        for pair in map.split(';') {
            if let Some((from, to)) = pair.split_once('=') {
                if let Some(rest) = url.strip_prefix(from) {
                    return format!("{to}{rest}");
                }
            }
        }
    }
    url.to_string()
}

fn b64(bytes: &[u8], url_safe: bool) -> String {
    use base64::Engine;
    if url_safe {
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
    } else {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }
}

/// The values the user entered in the addon's settings.
pub fn settings(id: &str) -> Value {
    data_file(id)
        .ok()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .map(|v| v["settings"].clone())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| json!({}))
}

pub fn set_settings(m: &Manifest, values: Value) -> Result<()> {
    let f = data_file(&m.id)?;
    let mut d: Value = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| json!({}));
    // Only the fields the manifest declares.
    let mut clean = serde_json::Map::new();
    for s in &m.settings {
        if let Some(v) = values.get(&s.key) {
            clean.insert(s.key.clone(), v.clone());
        }
    }
    d["settings"] = Value::Object(clean);
    std::fs::create_dir_all(f.parent().unwrap())?;
    std::fs::write(&f, serde_json::to_vec(&d)?)?;
    crate::youtube::account::restrict(&f);
    // The running engine caches the store: restart it so it sees the change.
    stop(&m.id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(id: &str, perms: &[&str]) -> Manifest {
        validate(Manifest { id: id.into(), name: id.into(), protocol: 2, permissions: perms.iter().map(|s| s.to_string()).collect(), ..Default::default() }).unwrap()
    }

    #[test]
    fn permissions() {
        let p = vec!["api.spotify.com".to_string(), "*.qobuz.com".to_string()];
        assert!(host_allowed(&p, "https://api.spotify.com/v1/me"));
        assert!(!host_allowed(&p, "http://api.spotify.com/v1/me"), "https only");
        assert!(!host_allowed(&p, "https://evil.com/?x=api.spotify.com"));
        assert!(host_allowed(&p, "https://www.qobuz.com/api.json/0.2/"));
        assert!(host_allowed(&p, "https://qobuz.com/"));
        assert!(!host_allowed(&p, "https://notqobuz.com/"));
        assert!(validate(Manifest { id: "x".into(), name: "X".into(), permissions: vec!["*".into()], ..Default::default() }).is_err());
    }

    #[test]
    fn runs_a_script_addon() {
        let id = format!("test-addon-{}", std::process::id());
        let m = manifest(&id, &[]);
        let dir = addon_dir(&id).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("main.js"),
            r#"
            function home() {
              host.storage.set("visits", (host.storage.get("visits") || 0) + 1);
              return { title: "Hi", sections: [{ title: "S", items: [{ id: "1", title: host.md5("abc"), play: { via: "resolve", url: "1" } }] }] };
            }
            function search(q) { return { title: q.toUpperCase(), visits: host.storage.get("visits") }; }
            function boom() { throw new Error("nope"); }
            function spin() { while (true) {} }
            function net() { return host.http("https://example.com/"); }
            "#,
        )
        .unwrap();
        let t = Duration::from_secs(30);
        let h = call(&m, "home", vec![], t).unwrap();
        assert_eq!(h["sections"][0]["items"][0]["title"], "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(call(&m, "search", vec![json!("abc")], t).unwrap(), json!({ "title": "ABC", "visits": 1 }));
        assert!(call(&m, "boom", vec![], t).unwrap_err().to_string().contains("nope"));
        assert!(call(&m, "missing", vec![], t).is_err());
        assert!(call(&m, "net", vec![], t).unwrap_err().to_string().contains("isn't allowed"), "no permission, no network");
        let started = Instant::now();
        assert!(call(&m, "spin", vec![], Duration::from_secs(60)).is_err(), "a runaway script is stopped");
        assert!(started.elapsed() < Duration::from_secs(40));
        // Still usable afterwards.
        assert_eq!(call(&m, "search", vec![json!("x")], t).unwrap()["title"], "X");
        uninstall(&id);
    }
}
