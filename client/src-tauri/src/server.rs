use crate::ctx::Ctx;
use serde_json::{json, Value};
use std::io::Read;
use std::sync::Arc;
use tiny_http::{Header, Method, Request, Response, Server};

const FIELDS: [&str; 6] = ["status", "type", "card", "environment", "branch", "summary"];
const MUSIC_ACTIONS: [&str; 5] = ["play", "pause", "toggle", "next", "prev"];

pub fn clean(body: &Value) -> Option<Value> {
    let mut out = serde_json::Map::new();
    for f in FIELDS {
        match &body[f] {
            Value::Null => {}
            Value::String(s) => { out.insert(f.into(), json!(s.chars().take(600).collect::<String>())); }
            other => { out.insert(f.into(), json!(other.to_string().chars().take(600).collect::<String>())); }
        }
    }
    if out.get("status").map_or(true, |s| s == "") { None } else { Some(Value::Object(out)) }
}

fn yt_page(id: &str) -> String {
    format!(r#"<!doctype html><meta charset="utf-8"><meta name="referrer" content="strict-origin-when-cross-origin"><body style="margin:0;background:#000"><div id="p"></div><script>
var player, ready = false, pending = [], vol = 0.7;
function send(m) {{ parent.postMessage(m, '*'); }}
function run(m) {{ if (m.c === 'play') player.playVideo(); else if (m.c === 'pause') player.pauseVideo(); else if (m.c === 'volume') {{ vol = m.v; player.setVolume(Math.round(m.v * 100)); }} }}
var tag = document.createElement('script'); tag.src = 'https://www.youtube.com/iframe_api'; document.head.appendChild(tag);
window.onYouTubeIframeAPIReady = function () {{
  player = new YT.Player('p', {{ width: '100%', height: '100%', videoId: '{id}', playerVars: {{ autoplay: 1, playsinline: 1, rel: 0, origin: location.origin }},
    events: {{ onReady: function () {{ ready = true; send({{ yt: 'ready' }}); pending.forEach(run); pending = []; }},
      onStateChange: function (e) {{ send({{ yt: 'state', s: e.data }}); }}, onError: function (e) {{ send({{ yt: 'error', c: e.data }}); }} }} }});
}};
addEventListener('message', function (e) {{ var m = e.data; if (e.source !== parent || !m || m.yt !== 'cmd') return; if (ready) run(m); else pending.push(m); }});
</script>"#)
}

fn header(k: &str, v: &str) -> Header { Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap() }

fn json_reply(req: Request, code: u16, data: Value) {
    let _ = req.respond(Response::from_string(data.to_string()).with_status_code(code).with_header(header("Content-Type", "application/json")));
}

fn host_ok(h: &str) -> bool {
    let (name, port) = h.split_once(':').map_or((h, ""), |(a, b)| (a, b));
    (name == "127.0.0.1" || name == "localhost") && (port.is_empty() || port.bytes().all(|b| b.is_ascii_digit()))
}

fn handle(ctx: &Arc<Ctx>, mut req: Request) {
    let hdr = |name: &'static str| req.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str().to_string());
    if hdr("Origin").is_some() || !host_ok(&hdr("Host").unwrap_or_default()) { return json_reply(req, 403, json!({ "error": "local callers only" })); }
    let url = req.url().to_string();
    let (path, query) = url.split_once('?').map_or((url.as_str(), ""), |(a, b)| (a, b));
    if *req.method() == Method::Get {
        if path == "/status" && query.is_empty() { return json_reply(req, 200, ctx.status_json()); }
        if path == "/yt" {
            let v = query.split('&').find_map(|kv| kv.strip_prefix("v=")).unwrap_or("");
            if !crate::music::video_ok(v) { return json_reply(req, 400, json!({ "error": "bad video id" })); }
            let csp = "default-src 'none'; script-src 'unsafe-inline' https://www.youtube.com https://s.ytimg.com; frame-src https://www.youtube.com https://www.youtube-nocookie.com; style-src 'unsafe-inline'; img-src https:";
            return { let _ = req.respond(Response::from_string(yt_page(v)).with_header(header("Content-Type", "text/html; charset=utf-8")).with_header(header("Cache-Control", "no-store")).with_header(header("Referrer-Policy", "strict-origin-when-cross-origin")).with_header(header("Content-Security-Policy", csp))); };
        }
        return json_reply(req, 404, json!({ "error": "not found" }));
    }
    if *req.method() != Method::Post { return json_reply(req, 404, json!({ "error": "not found" })); }
    if !hdr("Content-Type").unwrap_or_default().to_lowercase().starts_with("application/json") { return json_reply(req, 415, json!({ "error": "send application/json" })); }
    let mut raw = String::new();
    if req.as_reader().take(20001).read_to_string(&mut raw).is_err() || raw.len() > 20000 { return json_reply(req, 413, json!({ "error": "too large" })); }
    let Ok(body) = serde_json::from_str::<Value>(if raw.trim().is_empty() { "{}" } else { &raw }) else { return json_reply(req, 400, json!({ "error": "invalid JSON" })) };
    match path {
        "/notify" => match clean(&body) {
            Some(alert) => { ctx.on_alert(alert); json_reply(req, 200, json!({ "ok": true })) }
            None => json_reply(req, 400, json!({ "error": "status is required" })),
        },
        "/power" | "/music" if !ctx.dev_mode() => json_reply(req, 404, json!({ "error": "not found" })),
        "/power" if body["on"].is_boolean() => { ctx.set_power(body["on"] == true); json_reply(req, 200, ctx.status_json()) }
        "/music" if body["action"].as_str().map_or(false, |a| MUSIC_ACTIONS.contains(&a)) => { ctx.music_command(body["action"].as_str().unwrap(), None); json_reply(req, 200, ctx.status_json()) }
        "/quit" => { json_reply(req, 200, json!({ "ok": true })); ctx.app.exit(0); }
        _ => json_reply(req, 404, json!({ "error": "not found" })),
    }
}

pub fn start(ctx: Arc<Ctx>, port: u16) {
    std::thread::spawn(move || {
        let server = match Server::http(("127.0.0.1", port)) { Ok(s) => s, Err(e) => { eprintln!("Notify endpoint unavailable: {e}"); return; } };
        for req in server.incoming_requests() { handle(&ctx, req); }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleans_alerts_and_checks_hosts() {
        assert!(clean(&json!({ "card": "1" })).is_none());
        let a = clean(&json!({ "status": "Done", "card": 12, "junk": "x", "summary": "y".repeat(900) })).unwrap();
        assert_eq!((a["status"].as_str(), a["card"].as_str(), a["summary"].as_str().map(str::len)), (Some("Done"), Some("12"), Some(600)));
        assert!(a.get("junk").is_none());
        assert!(host_ok("127.0.0.1:47800") && host_ok("localhost") && !host_ok("evil.com") && !host_ok("127.0.0.1.evil.com:80"));
        assert!(yt_page("abcdefghijk").contains("videoId: 'abcdefghijk'"));
        // YouTube's embedded player needs the page's Referer (error 153 otherwise): the policy must never suppress it
        assert!(yt_page("abcdefghijk").contains(r#"name="referrer" content="strict-origin-when-cross-origin""#));
    }
}
