//! The assistant page: ask Claude for playlists and recommendations inside
//! ryTunes. Two ways to reach Claude:
//! * Claude Code, if installed and signed in (uses the person's Claude
//!   plan): run headless with ryTunes' own MCP server and nothing else.
//! * An Anthropic API key: ryTunes runs the conversation and tools itself.
//! Either way each step is sent to the page as an "assistant-event".

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::Stdio;

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

const MODEL: &str = "claude-sonnet-5-5";
const MAX_TURNS: usize = 16;

const IN_APP: &str = "You are the assistant inside the ryTunes music player. The user sees your tool results as cards (artists, songs, playlists) right under your reply, so keep your text short: a sentence or two on what you made and why, no long lists of songs. When asked for a playlist, create it with create_playlist (don't just describe one). Covers you save and fixes you propose also appear as cards, where the user can undo a cover or review and apply fixes, so just point to them. Use the user's language.";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub turn: u64,
    /// "status" (engine starting), "tool" (a tool ran: name, input, result), "text", "done", "error".
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

impl Event {
    fn new(turn: u64, kind: &'static str) -> Self {
        Event { turn, kind, tool: None, input: None, result: None, text: None }
    }
}

/// Conversation memory for follow-ups ("make it longer").
#[derive(Default)]
pub struct Session {
    /// Messages for the API engine.
    messages: Vec<Value>,
    /// Claude Code's session id, for --resume.
    claude_session: Option<String>,
    pub busy: bool,
}

pub static SESSION: Mutex<Option<Session>> = Mutex::new(None);

pub fn reset() {
    *SESSION.lock() = Some(Session::default());
}

// ---- Settings: engine and API key ----------------------------------------

fn key_path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("com.ryanmah.rytunes").join("anthropic-key"))
}

pub fn api_key() -> Option<String> {
    std::fs::read_to_string(key_path()?).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
}

pub fn set_api_key(key: &str) -> Result<(), String> {
    let p = key_path().ok_or("No app data folder")?;
    if key.trim().is_empty() {
        let _ = std::fs::remove_file(&p);
        return Ok(());
    }
    std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&p, key.trim()).map_err(|e| e.to_string())?;
    crate::youtube::account::restrict(&p);
    Ok(())
}

/// Where Claude Code is installed, looking past a desktop app's short PATH.
pub fn find_claude() -> Option<PathBuf> {
    if cfg!(debug_assertions) {
        if let Ok(p) = std::env::var("RYTUNES_CLAUDE") {
            return Some(PathBuf::from(p));
        }
    }
    let names: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd"] } else { &["claude"] };
    let mut dirs_: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if let Some(h) = dirs::home_dir() {
        dirs_.extend([h.join(".local/bin"), h.join(".claude/local"), h.join(".npm-global/bin"), h.join(".bun/bin")]);
        if cfg!(windows) {
            if let Some(a) = dirs::data_dir() {
                dirs_.push(a.join("npm"));
            }
        }
    }
    dirs_.extend([PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")]);
    dirs_.iter().flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    /// "claude-code", "api" or "" (neither available).
    pub engine: &'static str,
    pub claude_code: Option<String>,
    pub has_api_key: bool,
    pub preferred: String,
}

pub fn setup(preferred: &str) -> Setup {
    let cc = find_claude();
    let key = api_key().is_some();
    let engine = match (preferred, cc.is_some(), key) {
        ("api", _, true) => "api",
        (_, true, _) => "claude-code",
        (_, false, true) => "api",
        _ => "",
    };
    Setup { engine, claude_code: cc.map(|p| p.to_string_lossy().into()), has_api_key: key, preferred: preferred.to_string() }
}

// ---- Running a prompt ---------------------------------------------------------

fn emit(app: &AppHandle, e: Event) {
    let _ = app.emit("assistant-event", &e);
}

/// Answers `prompt` in the background, emitting events tagged `turn`.
pub fn ask(app: AppHandle, prompt: String, turn: u64, engine: &'static str) -> Result<(), String> {
    {
        let mut g = SESSION.lock();
        let s = g.get_or_insert_with(Session::default);
        if s.busy {
            return Err("The assistant is still working on the last request.".into());
        }
        s.busy = true;
    }
    std::thread::spawn(move || {
        emit(&app, Event { text: Some(engine.into()), ..Event::new(turn, "status") });
        let r = match engine {
            "api" => run_api(&app, &prompt, turn),
            _ => run_claude_code(&app, &prompt, turn),
        };
        if let Err(e) = r {
            emit(&app, Event { text: Some(e), ..Event::new(turn, "error") });
        }
        emit(&app, Event::new(turn, "done"));
        if let Some(s) = SESSION.lock().as_mut() {
            s.busy = false;
        }
    });
    Ok(())
}

/// A tool result as JSON, whether it came as a value or as text.
fn result_value(content: &Value) -> Value {
    let text = match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join(""),
        other => return other.clone(),
    };
    serde_json::from_str(&text).unwrap_or(Value::String(text))
}

/// Claude Code, headless, with only ryTunes' tools.
fn run_claude_code(app: &AppHandle, prompt: &str, turn: u64) -> Result<(), String> {
    let exe = find_claude().ok_or("Claude Code isn't installed. Install it (claude.com/claude-code) and sign in, or add an Anthropic API key.")?;
    let me = crate::mcp::launch_command().ok_or("Couldn't find ryTunes' own location.")?;
    let dir = dirs::data_dir().ok_or("No app data folder")?.join("com.ryanmah.rytunes").join("assistant");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let cfg = dir.join("mcp.json");
    std::fs::write(&cfg, json!({ "mcpServers": { "rytunes": { "command": me, "args": ["--mcp"] } } }).to_string()).map_err(|e| e.to_string())?;
    let resume = SESSION.lock().as_ref().and_then(|s| s.claude_session.clone());

    let mut args: Vec<String> = vec![
        "-p".into(), "--output-format".into(), "stream-json".into(), "--verbose".into(),
        "--tools".into(), "".into(),
        "--mcp-config".into(), cfg.to_string_lossy().into(), "--strict-mcp-config".into(),
        "--allowedTools".into(), "mcp__rytunes".into(),
        "--append-system-prompt".into(), IN_APP.into(),
    ];
    if let Some(id) = resume {
        args.extend(["--resume".into(), id]);
    }
    let is_cmd = exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd"));
    let mut cmd = if is_cmd {
        let mut c = crate::youtube::ytdlp::command(std::path::Path::new("cmd"));
        c.arg("/C").arg(&exe);
        c
    } else {
        crate::youtube::ytdlp::command(&exe)
    };
    let mut child = cmd
        .args(&args)
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Couldn't start Claude Code: {e}"))?;
    // The prompt goes on stdin: no quoting trouble, any length.
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(prompt.as_bytes());
    }
    let stderr = child.stderr.take().unwrap();
    let err_t = std::thread::spawn(move || std::io::read_to_string(stderr).unwrap_or_default());
    let mut pending: std::collections::HashMap<String, (String, Value)> = Default::default();
    let mut got_result = false;
    for line in BufReader::new(child.stdout.take().unwrap()).lines().map_while(|l| l.ok()) {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(id) = v["session_id"].as_str() {
            if let Some(s) = SESSION.lock().as_mut() {
                s.claude_session = Some(id.to_string());
            }
        }
        match v["type"].as_str() {
            Some("assistant") => {
                for c in v["message"]["content"].as_array().into_iter().flatten() {
                    match c["type"].as_str() {
                        Some("tool_use") => {
                            let name = c["name"].as_str().unwrap_or("").trim_start_matches("mcp__rytunes__").to_string();
                            pending.insert(c["id"].as_str().unwrap_or("").to_string(), (name.clone(), c["input"].clone()));
                            emit(app, Event { tool: Some(name), input: Some(c["input"].clone()), ..Event::new(turn, "tool") });
                        }
                        Some("text") => {
                            let t = c["text"].as_str().unwrap_or("").trim();
                            if !t.is_empty() {
                                emit(app, Event { text: Some(t.to_string()), ..Event::new(turn, "text") });
                            }
                        }
                        _ => {}
                    }
                }
            }
            Some("user") => {
                for c in v["message"]["content"].as_array().into_iter().flatten() {
                    if c["type"] == "tool_result" {
                        let id = c["tool_use_id"].as_str().unwrap_or("");
                        if let Some((name, input)) = pending.remove(id) {
                            let failed = c["is_error"].as_bool().unwrap_or(false);
                            let r = result_value(&c["content"]);
                            emit(app, Event { tool: Some(name), input: Some(input), result: Some(if failed { json!({ "error": r }) } else { r }), ..Event::new(turn, "tool") });
                        }
                    }
                }
            }
            Some("result") => {
                got_result = true;
                if v["is_error"].as_bool() == Some(true) {
                    let msg = v["result"].as_str().unwrap_or("Claude Code reported an error.");
                    return Err(explain_claude_code(msg));
                }
            }
            _ => {}
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let err = err_t.join().unwrap_or_default();
    if !status.success() && !got_result {
        let msg = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("Claude Code stopped unexpectedly.");
        if msg.to_lowercase().contains("session") && SESSION.lock().as_ref().is_some_and(|s| s.claude_session.is_some()) {
            // A stale session to resume: start fresh next time.
            if let Some(s) = SESSION.lock().as_mut() {
                s.claude_session = None;
            }
        }
        return Err(explain_claude_code(msg));
    }
    Ok(())
}

fn explain_claude_code(msg: &str) -> String {
    let l = msg.to_lowercase();
    if l.contains("login") || l.contains("log in") || l.contains("authenticat") || l.contains("api key") {
        format!("Claude Code isn't signed in. Open a terminal, run claude, and sign in, then try again. ({msg})")
    } else {
        msg.to_string()
    }
}

/// The Messages API with ryTunes' tools, run here.
fn run_api(app: &AppHandle, prompt: &str, turn: u64) -> Result<(), String> {
    let key = api_key().ok_or("Add an Anthropic API key in Settings → Addons → Claude assistant.")?;
    let base = if cfg!(debug_assertions) { std::env::var("RYTUNES_ANTHROPIC_URL").unwrap_or_else(|_| "https://api.anthropic.com".into()) } else { "https://api.anthropic.com".into() };
    let tools: Vec<Value> = crate::mcp::tools()
        .as_array()
        .unwrap()
        .iter()
        .map(|t| json!({ "name": t["name"], "description": t["description"], "input_schema": t["inputSchema"] }))
        .collect();
    let system = format!("{}\n\n{IN_APP}", crate::mcp::INSTRUCTIONS);
    let http = reqwest::blocking::Client::builder().timeout(std::time::Duration::from_secs(180)).build().map_err(|e| e.to_string())?;
    let mut messages = SESSION.lock().as_ref().map(|s| s.messages.clone()).unwrap_or_default();
    messages.push(json!({ "role": "user", "content": prompt }));
    for _ in 0..MAX_TURNS {
        let resp = http
            .post(format!("{base}/v1/messages"))
            .header("x-api-key", &key)
            .header("anthropic-version", "2023-06-01")
            .json(&json!({ "model": MODEL, "max_tokens": 4096, "system": system, "tools": tools, "messages": messages }))
            .send()
            .map_err(|e| format!("Couldn't reach Claude: {e}"))?;
        let status = resp.status();
        let v: Value = resp.json().map_err(|e| format!("Claude sent something unexpected: {e}"))?;
        if !status.is_success() {
            let msg = v["error"]["message"].as_str().unwrap_or("request failed");
            return Err(if status.as_u16() == 401 { "The Anthropic API key was refused. Check it in Settings.".into() } else { format!("Claude: {msg}") });
        }
        let content = v["content"].clone();
        messages.push(json!({ "role": "assistant", "content": content }));
        let mut results = vec![];
        for c in content.as_array().into_iter().flatten() {
            match c["type"].as_str() {
                Some("text") => {
                    let t = c["text"].as_str().unwrap_or("").trim();
                    if !t.is_empty() {
                        emit(app, Event { text: Some(t.to_string()), ..Event::new(turn, "text") });
                    }
                }
                Some("tool_use") => {
                    let name = c["name"].as_str().unwrap_or("").to_string();
                    emit(app, Event { tool: Some(name.clone()), input: Some(c["input"].clone()), ..Event::new(turn, "tool") });
                    let r = tauri::async_runtime::block_on(crate::mcp::call(app, &name, c["input"].clone()));
                    let (value, is_error) = match &r {
                        Ok(v) => (v.clone(), false),
                        Err(e) => (json!({ "error": e }), true),
                    };
                    emit(app, Event { tool: Some(name), input: Some(c["input"].clone()), result: Some(value.clone()), ..Event::new(turn, "tool") });
                    results.push(json!({ "type": "tool_result", "tool_use_id": c["id"], "content": value.to_string(), "is_error": is_error }));
                }
                _ => {}
            }
        }
        if results.is_empty() || v["stop_reason"] != "tool_use" {
            break;
        }
        messages.push(json!({ "role": "user", "content": results }));
    }
    // Keep the conversation short enough to send again.
    if messages.len() > 60 {
        let cut = messages.len() - 60;
        let start = (cut..messages.len()).find(|&i| messages[i]["role"] == "user" && messages[i]["content"].is_string()).unwrap_or(cut);
        messages.drain(..start);
    }
    if let Some(s) = SESSION.lock().as_mut() {
        s.messages = messages;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_results_parse_either_shape() {
        assert_eq!(result_value(&json!("{\"a\":1}")), json!({ "a": 1 }));
        assert_eq!(result_value(&json!([{ "type": "text", "text": "{\"b\":" }, { "type": "text", "text": "2}" }])), json!({ "b": 2 }));
        assert_eq!(result_value(&json!("plain words")), json!("plain words"));
    }

    #[test]
    fn signed_out_message() {
        assert!(explain_claude_code("Invalid API key · Please run /login").contains("isn't signed in"));
        assert_eq!(explain_claude_code("rate limited"), "rate limited");
    }
}
