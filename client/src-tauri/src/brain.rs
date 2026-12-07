use regex::Regex;
use serde_json::{json, Value};
use std::time::Duration;

const EMOTIONS: [&str; 9] = ["neutral", "happy", "love", "sad", "cry", "angry", "surprised", "curious", "sleepy"];
const GESTURES: [&str; 5] = ["wave", "nod", "shake", "jump", "dance"];

pub fn normalise(reply: &Value) -> Value {
    let raw = if let Some(s) = reply.as_str() { json!({ "response": s }) } else if reply.is_object() { reply.clone() } else { json!({}) };
    let text = ["response", "reply", "text"].iter().find_map(|k| raw[*k].as_str()).unwrap_or("").to_string();
    let mut emotion = raw["emotion"].as_str().map(str::to_string);
    let mut gesture = raw["gesture"].as_str().map(str::to_string);
    let tag = Regex::new(r"\[(\w+)\]\s*").unwrap();
    let cleaned = tag.replace_all(&text, |c: &regex::Captures| {
        let t = c[1].to_lowercase();
        if EMOTIONS.contains(&t.as_str()) { if emotion.is_none() { emotion = Some(t); } String::new() }
        else if GESTURES.contains(&t.as_str()) { if gesture.is_none() { gesture = Some(t); } String::new() }
        else { c[0].to_string() }
    }).trim().to_string();
    json!({
        "response": if cleaned.is_empty() { "…".to_string() } else { cleaned },
        "emotion": emotion.filter(|e| EMOTIONS.contains(&e.as_str())).unwrap_or_else(|| "neutral".into()),
        "gesture": gesture.filter(|g| GESTURES.contains(&g.as_str())),
        "typing": raw["typing"] != false,
    })
}

pub fn offline(message: &str, name: &str) -> Value {
    let m = message.to_lowercase();
    let rules: [(&str, String); 6] = [
        (r"\b(hi|hello|hey)\b", format!("Hi! {name} is here. [happy] [wave]")),
        (r"\b(sad|tired|stressed|bad day)\b", "Oh no… take a small break with me? [sad]".into()),
        (r"\b(love|cute|good girl|thank)", "Ehehe, that makes me so happy! [love]".into()),
        (r"\b(stupid|hate|bad|go away)\b", "Hmph! That was mean. [angry] [shake]".into()),
        (r"\b(dance|party)\b", "Watch this! [happy] [dance]".into()),
        (r"\?\s*$", "I can't think that through offline. Connect my backend and ask me again. [curious]".into()),
    ];
    let hit = rules.iter().find(|(re, _)| Regex::new(re).unwrap().is_match(&m)).map(|(_, r)| r.clone())
        .unwrap_or_else(|| "I'm listening! My backend isn't connected, so I can only chat a little. [happy] [nod]".into());
    normalise(&json!(hit))
}

/// The messages for an OpenAI-compatible chat endpoint (Ollama, LM Studio...). Her emotions and gestures
/// come back as [tags] in the text, which `normalise` already understands.
pub fn local_messages(payload: &Value, name: &str) -> Vec<Value> {
    let system = format!(
        "You are {name}, a small, warm, playful desktop companion who lives on the user's screen. Reply in one to three short, friendly sentences, in plain text with no markdown. \
         Begin with one emotion tag in square brackets, one of [neutral] [happy] [love] [sad] [cry] [angry] [surprised] [curious] [sleepy], and add a gesture tag only when it fits, one of [wave] [nod] [shake] [jump] [dance]. \
         Example: [happy] [wave] Hi, I'm {name}!");
    let mut msgs = vec![json!({ "role": "system", "content": system })];
    if let Some(h) = payload["history"].as_array() {
        for m in h.iter().rev().take(20).rev() {
            let role = match m["role"].as_str() { Some("user") => "user", Some("assistant") => "assistant", _ => continue };
            if let Some(text) = m["content"].as_str().filter(|t| !t.is_empty()) { msgs.push(json!({ "role": role, "content": text })); }
        }
    }
    let text = payload["message"].as_str().unwrap_or("");
    msgs.push(match payload["image"].as_str().filter(|i| i.starts_with("data:image/")) {
        Some(img) => json!({ "role": "user", "content": [{ "type": "text", "text": text }, { "type": "image_url", "image_url": { "url": img } }] }),
        None => json!({ "role": "user", "content": text }),
    });
    msgs
}

/// Reasoning models put their thinking in <think> blocks; she should only say the answer.
pub fn strip_thinking(text: &str) -> String {
    Regex::new(r"(?s)<think>.*?</think>").unwrap().replace_all(text, "").trim().to_string()
}

fn ask_local(payload: &Value, name: &str, url: &str, model: &str, token_env: &str) -> Value {
    let mut req = ureq::post(url).set("content-type", "application/json").timeout(Duration::from_secs(120));
    if !token_env.is_empty() { if let Ok(t) = std::env::var(token_env) { if !t.is_empty() { req = req.set("authorization", &format!("Bearer {t}")); } } }
    let body = json!({ "model": model, "messages": local_messages(payload, name), "stream": false, "temperature": 0.8 });
    match req.send_json(body) {
        Ok(r) => match r.into_json::<Value>() {
            Ok(v) => match v["choices"][0]["message"]["content"].as_str() {
                Some(t) if !strip_thinking(t).is_empty() => normalise(&json!(strip_thinking(t))),
                _ => normalise(&json!("My local model sent back an empty answer. [curious]")),
            },
            Err(e) => normalise(&json!(format!("I couldn't read my local model's answer ({e}). [sad]"))),
        },
        Err(ureq::Error::Status(404, _)) => normalise(&json!(format!("My local model doesn't know '{model}'. Check the model name in Settings, Companion. [sad]"))),
        Err(ureq::Error::Status(code, _)) => normalise(&json!(format!("My local model answered with HTTP {code}. [sad]"))),
        Err(_) => normalise(&json!("I can't reach my local model. Is it running (for Ollama: `ollama serve`)? [sad]")),
    }
}

pub fn ask(payload: &Value, name: &str, backend_url: &str, token_env: &str, kind: &str, model: &str) -> Value {
    let message = payload["message"].as_str().unwrap_or("");
    if backend_url.is_empty() { return offline(message, name); }
    if kind == "local" && crate::config::is_loopback_url(backend_url) { return ask_local(payload, name, backend_url, model, token_env); }
    let mut req = ureq::post(backend_url).set("content-type", "application/json").timeout(Duration::from_secs(60));
    if !token_env.is_empty() { if let Ok(t) = std::env::var(token_env) { if !t.is_empty() { req = req.set("authorization", &format!("Bearer {t}")); } } }
    let body = json!({ "message": payload["message"], "image": payload["image"], "history": payload["history"] });
    match req.send_json(body) {
        Ok(r) => match r.into_string() {
            Ok(text) => normalise(&serde_json::from_str::<Value>(&text).unwrap_or(json!(text))),
            Err(e) => normalise(&json!(format!("I couldn't reach my brain ({e}). [sad]"))),
        },
        Err(ureq::Error::Status(code, _)) => normalise(&json!(format!("I couldn't reach my brain (HTTP {code}). [sad]"))),
        Err(e) => normalise(&json!(format!("I couldn't reach my brain ({e}). [sad]"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tags_and_rules() {
        let r = normalise(&json!("[happy] [wave] Hi! [unknown]"));
        assert_eq!((r["response"].as_str(), r["emotion"].as_str(), r["gesture"].as_str()), (Some("Hi! [unknown]"), Some("happy"), Some("wave")));
        let r = normalise(&json!({ "reply": "x", "emotion": "bogus", "typing": false }));
        assert_eq!((r["emotion"].as_str(), r["typing"] == false, r["gesture"].is_null()), (Some("neutral"), true, true));
        assert_eq!(offline("hello there", "Aya")["gesture"], "wave");
        assert_eq!(offline("what is rust?", "Aya")["emotion"], "curious");
        assert_eq!(normalise(&json!("")), json!({ "response": "…", "emotion": "neutral", "gesture": null, "typing": true }));
    }

    #[test]
    fn local_chat_messages() {
        let p = json!({ "message": "hi", "image": null, "history": [{ "role": "user", "content": "a" }, { "role": "assistant", "content": "b" }, { "role": "system", "content": "ignored" }, { "role": "user", "content": "" }] });
        let m = local_messages(&p, "Aya");
        let roles: Vec<_> = m.iter().map(|x| x["role"].as_str().unwrap()).collect();
        assert_eq!(roles, ["system", "user", "assistant", "user"]);
        assert!(m[0]["content"].as_str().unwrap().contains("Aya") && m[3]["content"] == "hi");
        let pic = local_messages(&json!({ "message": "see", "image": "data:image/png;base64,AAA", "history": [] }), "Aya");
        assert_eq!(pic[1]["content"][1]["image_url"]["url"], "data:image/png;base64,AAA");
        assert_eq!(local_messages(&json!({ "message": "x", "image": "http://evil/x.png", "history": [] }), "A")[1]["content"], "x");
        assert_eq!(strip_thinking("<think>hmm\nokay</think>\n[happy] Hi!"), "[happy] Hi!");
        assert_eq!(ask(&json!({ "message": "hi" }), "Aya", "", "", "local", "m")["gesture"], "wave");   // nothing configured: offline replies
    }
}
