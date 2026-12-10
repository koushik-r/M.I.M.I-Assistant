//! What a Claude session did, listed from the session's own transcript file on this computer.
//! Nothing is sent to Claude to produce it, so it costs no tokens.
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::SystemTime;

const MAX_FILE: u64 = 40 * 1024 * 1024;
const MAX_LINES: usize = 80;

type Cache = HashMap<String, (SystemTime, u64, Vec<String>)>;
static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

fn session_file(id: &str) -> Option<PathBuf> {
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') { return None; }
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).ok()?;
    let home = PathBuf::from(home);
    let claude = std::fs::read_dir(home.join(".claude").join("projects")).ok().and_then(|d| d.filter_map(|e| e.ok()).map(|e| e.path().join(format!("{id}.jsonl"))).find(|p| p.is_file()));
    // Copilot keeps each session in its own folder.
    claude.or_else(|| Some(home.join(".copilot").join("session-state").join(id).join("events.jsonl")).filter(|p| p.is_file()))
}

/// What Copilot calls a tool, mapped to the names used above so one description serves both. None = not worth listing.
fn copilot_tool(name: &str, a: &Value) -> Option<(&'static str, Value)> {
    let path = ["path", "file_path", "filePath"].iter().find_map(|k| a.get(*k).and_then(Value::as_str)).unwrap_or("");
    let p = serde_json::json!({"file_path": path, "command": a.get("command").and_then(Value::as_str).unwrap_or(""), "pattern": a.get("pattern").and_then(Value::as_str).unwrap_or("")});
    Some(match name.to_lowercase().as_str() {
        "powershell" | "bash" | "shell" | "sh" | "cmd" => ("Bash", p),
        "edit" | "str_replace" | "str_replace_editor" | "apply_patch" | "multiedit" => ("Edit", p),
        "create" | "write" => ("Write", p),
        "view" | "read" | "cat" => ("Read", p),
        "grep" | "rg" | "search" => ("Grep", p),
        "glob" | "find" | "ls" => ("Glob", p),
        "report_intent" | "task_complete" | "update_todo" | "todo" | "sql" | "store_memory" | "ask_user" | "read_powershell" | "read_bash" | "stop_powershell" | "stop_bash" | "write_powershell" | "write_bash" => return None,
        _ => ("Other", p),
    })
}

/// The last two folders and the file name, so a long path stays readable.
fn short_path(p: &str) -> String {
    let parts: Vec<&str> = p.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    let n = parts.len();
    if n <= 3 { parts.join("/") } else { format!("…/{}", parts[n - 3..].join("/")) }
}

fn one_line(s: &str, max: usize) -> String {
    let t = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > max { format!("{}…", t.chars().take(max).collect::<String>()) } else { t }
}

/// One readable line for a tool call, or None for the ones not worth listing on their own.
fn describe(name: &str, input: &Value) -> Option<String> {
    let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("");
    Some(match name {
        "Edit" | "MultiEdit" | "NotebookEdit" => format!("Edited {}", short_path(if s("file_path").is_empty() { s("notebook_path") } else { s("file_path") })),
        "Write" => format!("Wrote {}", short_path(s("file_path"))),
        "Bash" => format!("Ran: {}", one_line(s("command"), 110)),
        "Read" | "Grep" | "Glob" | "LS" => return None,
        "TodoWrite" | "ToolSearch" => return None,
        other => format!("Used {other}"),
    })
}

fn parse(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut looked = 0usize;
    let flush = |out: &mut Vec<String>, looked: &mut usize| {
        if *looked > 0 { out.push(format!("Looked through the code ({} read/search step{})", looked, if *looked == 1 { "" } else { "s" })); *looked = 0; }
    };
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if v["type"] == "tool.execution_start" {
            let raw = v["data"]["toolName"].as_str().unwrap_or("");
            let Some((name, input)) = copilot_tool(raw, &v["data"]["arguments"]) else { continue };
            let name = if name == "Other" { raw } else { name };
            match describe(name, &input) {
                None => { if matches!(name, "Read" | "Grep" | "Glob" | "LS") { looked += 1; } }
                Some(l) => { flush(&mut out, &mut looked); out.push(l); }
            }
            continue;
        }
        if v["type"] != "assistant" { continue; }
        for item in v["message"]["content"].as_array().into_iter().flatten() {
            if item["type"] != "tool_use" { continue; }
            let name = item["name"].as_str().unwrap_or("");
            match describe(name, &item["input"]) {
                None => { if matches!(name, "Read" | "Grep" | "Glob" | "LS") { looked += 1; } }
                Some(l) => { flush(&mut out, &mut looked); out.push(l); }
            }
        }
    }
    flush(&mut out, &mut looked);
    let mut merged: Vec<(String, usize)> = vec![];
    for l in out {
        match merged.last_mut() { Some((p, n)) if *p == l => *n += 1, _ => merged.push((l, 1)) }
    }
    let mut lines: Vec<String> = merged.into_iter().map(|(l, n)| if n > 1 { format!("{l} (x{n})") } else { l }).collect();
    if lines.len() > MAX_LINES {
        let more = lines.len() - MAX_LINES;
        lines.truncate(MAX_LINES);
        lines.push(format!("… and {more} more step(s)"));
    }
    lines
}

/// The steps of a session, oldest first. Empty when the session's file cannot be found.
pub fn for_session(id: &str) -> Vec<String> {
    let Some(path) = session_file(id) else { return vec![] };
    let Ok(meta) = std::fs::metadata(&path) else { return vec![] };
    let (mtime, len) = (meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), meta.len());
    if let Some((t, l, v)) = CACHE.lock().unwrap().as_ref().and_then(|c| c.get(id)) {
        if *t == mtime && *l == len { return v.clone(); }
    }
    if len > MAX_FILE { return vec![]; }
    let lines = std::fs::read_to_string(&path).map(|t| parse(&t)).unwrap_or_default();
    CACHE.lock().unwrap().get_or_insert_with(HashMap::new).insert(id.to_string(), (mtime, len, lines.clone()));
    lines
}

const MAX_LIVE: usize = 60;
type LiveCache = HashMap<String, (SystemTime, u64, Vec<Value>)>;
static LIVE: Mutex<Option<LiveCache>> = Mutex::new(None);

fn clip(s: &str, max: usize) -> String {
    let t = s.trim();
    if t.chars().count() > max { format!("{}…", t.chars().take(max).collect::<String>()) } else { t.to_string() }
}

/// What the user typed in a resume turn: the text between the <answer> tags the Work Manager wraps it in.
fn answer_of(text: &str) -> Option<String> {
    let a = text.find("<answer>")? + 8;
    let b = text[a..].find("</answer>")?;
    Some(text[a..a + b].trim().to_string())
}

fn tool_line(name: &str, input: &Value) -> String {
    let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("");
    match name {
        "Read" => format!("Read {}", short_path(s("file_path"))),
        "Grep" => format!("Searched for {}", one_line(s("pattern"), 60)),
        "Glob" => format!("Listed files {}", one_line(s("pattern"), 60)),
        _ => describe(name, input).unwrap_or_else(|| format!("Used {name}")),
    }
}

fn parse_live(text: &str) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    let mut first_user = true;
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let content = &v["message"]["content"];
        match v["type"].as_str() {
            Some("user.message") => {
                let t = v["data"]["content"].as_str().unwrap_or("");
                if t.trim().is_empty() { continue; }
                if first_user { first_user = false; out.push(serde_json::json!({"who": "start", "text": "Card sent to Copilot"})); continue; }
                if let Some(a) = answer_of(t) { out.push(serde_json::json!({"who": "you", "text": clip(&a, 1500)})); }
            }
            Some("assistant.message") => {
                let t = v["data"]["content"].as_str().unwrap_or("");
                if !t.trim().is_empty() { out.push(serde_json::json!({"who": "claude", "text": clip(t, 1500)})); }
            }
            Some("tool.execution_start") => {
                let raw = v["data"]["toolName"].as_str().unwrap_or("");
                if let Some((name, input)) = copilot_tool(raw, &v["data"]["arguments"]) {
                    out.push(serde_json::json!({"who": "tool", "text": tool_line(if name == "Other" { raw } else { name }, &input)}));
                }
            }
            Some("user") => {
                let t = match content {
                    Value::String(s) => s.clone(),
                    Value::Array(a) => a.iter().filter(|i| i["type"] == "text").filter_map(|i| i["text"].as_str()).collect::<Vec<_>>().join(" "),
                    _ => String::new(),
                };
                if t.trim().is_empty() { continue; }
                if first_user { first_user = false; out.push(serde_json::json!({"who": "start", "text": "Card sent to Claude"})); continue; }
                if let Some(a) = answer_of(&t) { out.push(serde_json::json!({"who": "you", "text": clip(&a, 1500)})); }
            }
            Some("assistant") => {
                for item in content.as_array().into_iter().flatten() {
                    match item["type"].as_str() {
                        Some("text") => { let t = item["text"].as_str().unwrap_or(""); if !t.trim().is_empty() { out.push(serde_json::json!({"who": "claude", "text": clip(t, 1500)})); } }
                        Some("tool_use") => out.push(serde_json::json!({"who": "tool", "text": tool_line(item["name"].as_str().unwrap_or(""), &item["input"])})),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    if out.len() > MAX_LIVE { out.drain(..out.len() - MAX_LIVE); }
    out
}

/// The latest messages of a session (Claude's text, its tool calls, your answers), read from its transcript on this computer. No tokens are used.
pub fn transcript(id: &str) -> Vec<Value> {
    let Some(path) = session_file(id) else { return vec![] };
    let Ok(meta) = std::fs::metadata(&path) else { return vec![] };
    let (mtime, len) = (meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), meta.len());
    if let Some((t, l, v)) = LIVE.lock().unwrap().as_ref().and_then(|c| c.get(id)) {
        if *t == mtime && *l == len { return v.clone(); }
    }
    if len > MAX_FILE { return vec![]; }
    let v = std::fs::read_to_string(&path).map(|t| parse_live(&t)).unwrap_or_default();
    LIVE.lock().unwrap().get_or_insert_with(HashMap::new).insert(id.to_string(), (mtime, len, v.clone()));
    v
}

type UsageCache = HashMap<String, (SystemTime, u64, Value)>;
static USAGE: Mutex<Option<UsageCache>> = Mutex::new(None);

/// Token use of a session, added up from the usage Claude wrote into its transcript. A reply written in several lines
/// carries the same message id each time, so only the last line of each message counts. No tokens are used to read it.
fn parse_usage(text: &str) -> Value {
    let mut by_msg: HashMap<String, [u64; 4]> = HashMap::new();
    let mut loose: [u64; 4] = [0; 4];
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if v["type"] == "session.usage_record" {
            let u = &v["data"]["usage"];
            let n = |k: &str| u[k].as_u64().unwrap_or(0);
            // Copilot's input count already includes what was served from the cache
            let cached = n("cacheReadTokens") + n("cacheWriteTokens");
            let id = v["id"].as_str().unwrap_or("").to_string();
            by_msg.insert(if id.is_empty() { format!("c{}", by_msg.len()) } else { id }, [n("inputTokens").saturating_sub(cached), 0, cached, n("outputTokens")]);
            continue;
        }
        if v["type"] != "assistant" { continue; }
        let u = &v["message"]["usage"];
        if !u.is_object() { continue; }
        let n = |k: &str| u[k].as_u64().unwrap_or(0);
        let row = [n("input_tokens"), n("cache_creation_input_tokens"), n("cache_read_input_tokens"), n("output_tokens")];
        match v["message"]["id"].as_str().filter(|i| !i.is_empty()) {
            Some(id) => { by_msg.insert(id.to_string(), row); }
            None => { for i in 0..4 { loose[i] += row[i]; } }
        }
    }
    let mut t = loose;
    for r in by_msg.values() { for i in 0..4 { t[i] += r[i]; } }
    let cached = t[1] + t[2];
    let (input, output) = (t[0] + cached, t[3]);
    serde_json::json!({"input": input, "output": output, "total": input + output, "cached": cached, "turns": by_msg.len() as u64 + (loose[3] > 0) as u64})
}

/// Input, output and total tokens a session has used (Null when its file cannot be found). Input counts everything sent to the model, cached parts included.
pub fn usage(id: &str) -> Value {
    let Some(path) = session_file(id) else { return Value::Null };
    let Ok(meta) = std::fs::metadata(&path) else { return Value::Null };
    let (mtime, len) = (meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), meta.len());
    if let Some((t, l, v)) = USAGE.lock().unwrap().as_ref().and_then(|c| c.get(id)) {
        if *t == mtime && *l == len { return v.clone(); }
    }
    if len > MAX_FILE * 3 { return Value::Null; }
    let v = std::fs::read_to_string(&path).map(|t| parse_usage(&t)).unwrap_or(Value::Null);
    USAGE.lock().unwrap().get_or_insert_with(HashMap::new).insert(id.to_string(), (mtime, len, v.clone()));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lists_what_the_session_did() {
        let t = [
            r#"{"type":"user","message":{"content":"hi"}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"C:\\r\\a.rs"}},{"type":"tool_use","name":"Grep","input":{}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Edit","input":{"file_path":"C:\\repo\\src\\lib.rs"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Edit","input":{"file_path":"C:\\repo\\src\\lib.rs"}},{"type":"tool_use","name":"Bash","input":{"command":"git -C x commit -m  hi"}}]}}"#,
            "not json",
        ].join("\n");
        assert_eq!(parse(&t), vec!["Looked through the code (2 read/search steps)", "Edited …/repo/src/lib.rs (x2)", "Ran: git -C x commit -m hi"]);
    }
    #[test]
    fn live_transcript_shows_text_tools_and_answers() {
        let t = [
            r#"{"type":"user","message":{"content":"the long card prompt"}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Looking."},{"type":"tool_use","name":"Read","input":{"file_path":"C:/r/src/a.rs"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"x"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Which one?"}]}}"#,
            r#"{"type":"user","message":{"content":"head <answer>\nUse the first.\n</answer> tail"}}"#,
        ].join("\n");
        let v = parse_live(&t);
        let who: Vec<&str> = v.iter().map(|x| x["who"].as_str().unwrap()).collect();
        assert_eq!(who, ["start", "claude", "tool", "claude", "you"]);
        assert_eq!(v[2]["text"], "Read …/r/src/a.rs");
        assert_eq!(v[4]["text"], "Use the first.");
    }
    #[test]
    fn adds_up_tokens_once_per_message() {
        let t = [
            r#"{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":10,"cache_creation_input_tokens":100,"cache_read_input_tokens":0,"output_tokens":5}}}"#,
            r#"{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":10,"cache_creation_input_tokens":100,"cache_read_input_tokens":0,"output_tokens":40}}}"#,
            r#"{"type":"assistant","message":{"id":"m2","usage":{"input_tokens":3,"cache_creation_input_tokens":0,"cache_read_input_tokens":110,"output_tokens":7}}}"#,
            r#"{"type":"user","message":{"content":"x"}}"#,
        ].join("\n");
        let u = parse_usage(&t);
        assert_eq!((u["input"].as_u64(), u["output"].as_u64(), u["total"].as_u64(), u["cached"].as_u64()), (Some(223), Some(47), Some(270), Some(210)));
    }
    #[test]
    fn reads_a_copilot_session() {
        let t = [
            r#"{"type":"user.message","data":{"content":"the card"}}"#,
            r#"{"type":"tool.execution_start","data":{"toolName":"view","arguments":{"path":"C:/r/a.rs"}}}"#,
            r#"{"type":"tool.execution_start","data":{"toolName":"powershell","arguments":{"command":"git status"}}}"#,
            r#"{"type":"tool.execution_start","data":{"toolName":"report_intent","arguments":{}}}"#,
            r#"{"type":"session.usage_record","id":"u1","data":{"usage":{"inputTokens":100,"outputTokens":5,"cacheReadTokens":60,"cacheWriteTokens":0}}}"#,
            r#"{"type":"assistant.message","data":{"content":"Which one?"}}"#,
            r#"{"type":"user.message","data":{"content":"x <answer>Use first.</answer>"}}"#,
        ].join("\n");
        assert_eq!(parse(&t), vec!["Looked through the code (1 read/search step)", "Ran: git status"]);
        let who: Vec<String> = parse_live(&t).iter().map(|x| x["who"].as_str().unwrap().to_string()).collect();
        assert_eq!(who, ["start", "tool", "tool", "claude", "you"]);
        let u = parse_usage(&t);
        assert_eq!((u["input"].as_u64(), u["output"].as_u64(), u["cached"].as_u64()), (Some(100), Some(5), Some(60)));
    }
    #[test]
    fn rejects_odd_session_ids() {
        assert!(session_file("../x").is_none() && session_file("").is_none());
    }
}
