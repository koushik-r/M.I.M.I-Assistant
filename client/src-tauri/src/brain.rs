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

pub fn ask(payload: &Value, name: &str, backend_url: &str, token_env: &str) -> Value {
    let message = payload["message"].as_str().unwrap_or("");
    if backend_url.is_empty() { return offline(message, name); }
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
}
