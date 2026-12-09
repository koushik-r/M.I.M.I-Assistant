use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub name: String,
    pub start_state: String,
    pub hotkey: String,
    pub port: u16,
    pub backend_url: String,
    pub backend_token_env: String,
    pub backend_kind: String,   // "custom" (her own JSON protocol) or "local" (an OpenAI-compatible server on this machine: Ollama, LM Studio...)
    pub backend_model: String,  // model name for "local"
    pub events_file: String,
    pub youtube_api_key: String,
    pub auto_start_work_manager: bool,
    pub check_updates: bool,
    pub companion_music: bool,     // whether the companion shows the music player and song announcements
    pub companion_cards: bool,     // whether the companion shows Work Manager card alerts
    pub companion_updates: bool,   // whether the companion mentions an available app update (Settings still checks either way)
    pub companion_chat: bool,      // whether the companion can be chatted with
    #[serde(skip)]
    pub file: PathBuf,
}

/// Ollama's OpenAI-compatible chat endpoint; LM Studio is http://localhost:1234/v1/chat/completions.
pub const DEFAULT_LOCAL_URL: &str = "http://127.0.0.1:11434/v1/chat/completions";

/// True only for http(s) URLs whose host is this computer, so a "local" model can never send her chat elsewhere.
pub fn is_loopback_url(url: &str) -> bool {
    let u = url.trim().to_lowercase();
    let Some(rest) = u.strip_prefix("http://").or_else(|| u.strip_prefix("https://")) else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') { return false; }
    let host = if let Some(v6) = authority.strip_prefix('[') { v6.split(']').next().unwrap_or("") } else { authority.split(':').next().unwrap_or("") };
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

impl Default for Config {
    fn default() -> Self {
        Config { name: "Mimi".into(), start_state: "last".into(), hotkey: "Control+I".into(), port: 47800, backend_url: String::new(),
            backend_token_env: "WORKMGMT_COMPANION_TOKEN".into(), backend_kind: "custom".into(), backend_model: String::new(), events_file: String::new(), youtube_api_key: String::new(),
            auto_start_work_manager: true, check_updates: true, companion_music: false, companion_cards: true, companion_updates: true, companion_chat: false, file: PathBuf::new() }
    }
}

impl Config {
    pub fn load(user_dir: &Path) -> Config {
        let file = user_dir.join("config.json");
        let mut c = match fs::read_to_string(&file) {
            Ok(t) => {
                let mut v: Value = serde_json::from_str(&t).unwrap_or(json!({}));
                if let Value::Object(m) = &mut v {   // settings saved before the rename
                    if let Some(old) = m.get("autoStartDispatcher").cloned() { m.entry("autoStartWorkManager").or_insert(old); }
                }
                serde_json::from_value(v).unwrap_or_default()
            }
            Err(_) => {
                let c = Config::default();
                let _ = fs::create_dir_all(user_dir);
                let _ = fs::write(&file, serde_json::to_string_pretty(&c).unwrap_or_default());
                c
            }
        };
        c.file = file;
        c
    }

    pub fn public(&self) -> Value {
        json!({ "name": self.name, "hotkey": self.hotkey, "port": self.port, "startState": self.start_state, "backendUrl": self.backend_url,
            "backendTokenEnv": self.backend_token_env, "backendKind": self.backend_kind, "backendModel": self.backend_model, "eventsFile": self.events_file, "youtubeApiKey": self.youtube_api_key,
            "autoStartWorkManager": self.auto_start_work_manager, "checkUpdates": self.check_updates,
            "companionMusic": self.companion_music, "companionCards": self.companion_cards, "companionUpdates": self.companion_updates, "companionChat": self.companion_chat })
    }

    pub fn validate(&self, c: &Value) -> Result<Config, String> {
        let s = |k: &str, max: usize| -> Result<String, String> {
            match c.get(k).and_then(Value::as_str) { Some(v) if v.chars().count() <= max => Ok(v.trim().to_string()), _ => Err(format!("{k} is not valid")) }
        };
        let mut out = self.clone();
        out.name = s("name", 40)?;
        if out.name.is_empty() { return Err("Name cannot be empty".into()); }
        out.hotkey = s("hotkey", 40)?;
        let port = c.get("port").and_then(|p| p.as_f64().or_else(|| p.as_str().and_then(|t| t.trim().parse().ok()))).unwrap_or(0.0);
        if port.fract() != 0.0 || !(1024.0..=65535.0).contains(&port) { return Err("Port must be 1024-65535".into()); }
        out.port = port as u16;
        out.start_state = match c.get("startState").and_then(Value::as_str) { Some(v @ ("last" | "on" | "off")) => v.to_string(), _ => return Err("Start state must be last, on or off".into()) };
        out.backend_url = s("backendUrl", 500)?;
        if !out.backend_url.is_empty() && !(out.backend_url.to_lowercase().starts_with("http://") || out.backend_url.to_lowercase().starts_with("https://")) {
            return Err("Backend URL must start with http:// or https://".into());
        }
        out.backend_token_env = s("backendTokenEnv", 100)?;
        let ok_var = |v: &str| v.chars().enumerate().all(|(i, ch)| ch == '_' || ch.is_ascii_alphabetic() || (i > 0 && ch.is_ascii_digit()));
        if !out.backend_token_env.is_empty() && !ok_var(&out.backend_token_env) { return Err("Token variable name may only use letters, digits and _".into()); }
        out.backend_kind = match c.get("backendKind").and_then(Value::as_str) { None | Some("custom") => "custom".into(), Some("local") => "local".into(), _ => return Err("Assistant type must be custom or local".into()) };
        out.backend_model = c.get("backendModel").and_then(Value::as_str).unwrap_or("").trim().to_string();
        if out.backend_kind == "local" {
            if out.backend_url.is_empty() { out.backend_url = DEFAULT_LOCAL_URL.into(); }
            if !is_loopback_url(&out.backend_url) { return Err("A local model must be on this computer: use http://localhost:... or http://127.0.0.1:...".into()); }
            if out.backend_model.is_empty() { return Err("Enter the model name (for Ollama, one from `ollama list`, e.g. llama3.2)".into()); }
        }
        if out.backend_model.chars().count() > 100 || !out.backend_model.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | ':' | '_' | '-' | '/')) {
            return Err("Model name may only use letters, digits and . : _ - /".into());
        }
        out.events_file = s("eventsFile", 500)?;
        out.youtube_api_key = c.get("youtubeApiKey").and_then(Value::as_str).unwrap_or("").trim().to_string();
        if out.youtube_api_key.len() > 80 || !out.youtube_api_key.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_') {
            return Err("YouTube API key may only use letters, digits, - and _".into());
        }
        out.auto_start_work_manager = c.get("autoStartWorkManager").and_then(Value::as_bool) != Some(false);
        out.check_updates = c.get("checkUpdates").and_then(Value::as_bool) != Some(false);
        // Absent (rather than explicitly true/false) keeps whatever was already saved, instead of guessing a default.
        if let Some(b) = c.get("companionMusic").and_then(Value::as_bool) { out.companion_music = b; }
        if let Some(b) = c.get("companionCards").and_then(Value::as_bool) { out.companion_cards = b; }
        if let Some(b) = c.get("companionUpdates").and_then(Value::as_bool) { out.companion_updates = b; }
        if let Some(b) = c.get("companionChat").and_then(Value::as_bool) { out.companion_chat = b; }
        Ok(out)
    }

    pub fn save(&self) -> Result<(), String> {
        let mut disk: Value = fs::read_to_string(&self.file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(json!({}));
        if let (Value::Object(d), Value::Object(n)) = (&mut disk, self.public()) { for (k, v) in n { d.insert(k, v); } }
        fs::write(&self.file, serde_json::to_string_pretty(&disk).unwrap_or_default()).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_like_before() {
        let c = Config::default();
        let ok = json!({ "name": " Aya ", "hotkey": "", "port": "47801", "startState": "on", "backendUrl": "", "backendTokenEnv": "TOKEN_1", "eventsFile": "", "youtubeApiKey": "abc_-9", "autoStartWorkManager": false });
        let v = c.validate(&ok).unwrap();
        assert_eq!((v.name.as_str(), v.port, v.auto_start_work_manager), ("Aya", 47801, false));
        assert!(c.validate(&json!({ "name": "", "hotkey": "", "port": 47800, "startState": "on", "backendUrl": "", "backendTokenEnv": "", "eventsFile": "", "youtubeApiKey": "" })).is_err());
        let mut bad = ok.clone(); bad["port"] = json!(80);
        assert!(c.validate(&bad).unwrap_err().contains("Port"));
        let mut bad = ok.clone(); bad["backendUrl"] = json!("ftp://x");
        assert!(c.validate(&bad).is_err());
        let mut bad = ok.clone(); bad["backendTokenEnv"] = json!("1X");
        assert!(c.validate(&bad).is_err());
    }

    #[test]
    fn local_models_stay_on_this_computer() {
        for ok in ["http://127.0.0.1:11434/v1/chat/completions", "http://localhost:1234/v1/chat/completions", "https://LOCALHOST/x", "http://[::1]:8080/v1"] { assert!(is_loopback_url(ok), "{ok}"); }
        for bad in ["http://example.com/v1", "http://127.0.0.1.evil.com/v1", "http://localhost@evil.com/v1", "ftp://localhost/x", "http://192.168.1.5:11434/v1", ""] { assert!(!is_loopback_url(bad), "{bad}"); }
        let c = Config::default();
        let base = json!({ "name": "Aya", "hotkey": "", "port": 47800, "startState": "on", "backendUrl": "", "backendTokenEnv": "", "eventsFile": "", "youtubeApiKey": "" });
        let mut local = base.clone(); local["backendKind"] = json!("local"); local["backendModel"] = json!("llama3.2:3b");
        let ok = c.validate(&local).unwrap();
        assert_eq!((ok.backend_kind.as_str(), ok.backend_url.as_str()), ("local", DEFAULT_LOCAL_URL));
        let mut remote = local.clone(); remote["backendUrl"] = json!("http://example.com/v1/chat/completions");
        assert!(c.validate(&remote).is_err());
        let mut nomodel = local.clone(); nomodel["backendModel"] = json!(" ");
        assert!(c.validate(&nomodel).is_err());
        assert_eq!(c.validate(&base).unwrap().backend_kind, "custom");
    }
}
