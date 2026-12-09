use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_TRACKS: usize = 500;
const BEGIN: &str = "######## MIMI MUSIC (one [song] block per song; you may add a YouTube link on its own line) ########";
const END: &str = "######## END MIMI MUSIC ########";
const TTL_MS: f64 = 7.0 * 24.0 * 3600.0 * 1000.0;
const CACHE_MAX: usize = 200;
const MAX_RESULTS: usize = 25;
const YT: &str = "https://www.googleapis.com/youtube/v3";

const LANGUAGES: [(&str, &str, &str); 15] = [
    ("english", "English", "english"), ("hindi", "Hindi", "hindi"), ("tamil", "Tamil", "tamil"), ("telugu", "Telugu", "telugu"),
    ("malayalam", "Malayalam", "malayalam"), ("kannada", "Kannada", "kannada"), ("punjabi", "Punjabi", "punjabi"), ("bengali", "Bengali", "bengali"),
    ("marathi", "Marathi", "marathi"), ("spanish", "Spanish", "spanish"), ("french", "French", "french"), ("korean", "Korean", "kpop"),
    ("japanese", "Japanese", "japanese"), ("arabic", "Arabic", "arabic"), ("instrumental", "Instrumental (no words)", "instrumental"),
];

pub fn video_ok(v: &str) -> bool { v.len() == 11 && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') }

#[derive(Clone, Default, Debug)]
pub struct Track {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub source: String,
    pub video_id: String,
    pub duration: i64,
}

fn esc(s: &str) -> String { s.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r") }
fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' { out.push(c); continue; }
        match it.next() { Some('n') => out.push('\n'), Some('r') => out.push('\r'), Some(o) => out.push(o), None => out.push('\\') }
    }
    out
}

pub struct Parsed {
    pub tracks: Vec<Track>,
    pub next_id: i64,
    pub links: Vec<String>,
}

pub fn parse(text: &str) -> Parsed {
    let yt = Regex::new(r"(?i)^https?://(?:www\.|m\.|music\.)?(?:youtube\.com/watch\?(?:[^\s#]*&)?v=|youtu\.be/)([A-Za-z0-9_-]{11})(?:[^A-Za-z0-9_-]|$)").unwrap();
    let key = Regex::new(r"^([a-z_]+):\s?(.*)$").unwrap();
    let mut out = Parsed { tracks: vec![], next_id: 1, links: vec![] };
    let mut cur: Option<Track> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("########") { continue; }
        if line == "[song]" { cur = Some(Track::default()); continue; }
        if line == "[/song]" {
            if let Some(t) = cur.take() { if t.id > 0 && video_ok(&t.video_id) { out.tracks.push(t); } }
            continue;
        }
        let m = key.captures(line);
        if let Some(t) = cur.as_mut() {
            let Some(m) = m else { continue };
            let v = unesc(&m[2]);
            match &m[1] {
                "id" => t.id = v.trim().parse().unwrap_or(0),
                "title" => t.title = v.chars().take(200).collect(),
                "artist" => t.artist = v.chars().take(200).collect(),
                "source" => t.source = v,
                "video" => t.video_id = v,
                _ => {}
            }
        } else if let Some(y) = yt.captures(line) { out.links.push(y[1].to_string());   // before the key check: "https:" looks like a key
        } else if let Some(m) = &m {
            if &m[1] == "next_id" { if let Ok(n) = m[2].trim().parse::<i64>() { if n > 0 { out.next_id = n; } } }
        }
    }
    let top = out.tracks.iter().map(|t| t.id).max().unwrap_or(0);
    if out.next_id <= top { out.next_id = top + 1; }
    out
}

pub fn render(tracks: &[Track], next_id: i64) -> String {
    let blocks: Vec<String> = tracks.iter().map(|t| format!("[song]\nid: {}\ntitle: {}\nartist: {}\nsource: {}\nvideo: {}\n[/song]", t.id, esc(&t.title), esc(&t.artist), esc(&t.source), t.video_id)).collect();
    format!("{BEGIN}\nnext_id: {next_id}\n\n{}{}{END}\n", blocks.join("\n\n"), if blocks.is_empty() { "" } else { "\n\n" })
}

struct Lib {
    tracks: Vec<Track>,
    next_id: i64,
    stamp: Option<SystemTime>,
    loaded: bool,
}

pub struct Music {
    file: PathBuf,
    cache_file: PathBuf,
    lib: Mutex<Lib>,
    cache: Mutex<serde_json::Map<String, Value>>,
    found: Mutex<HashMap<String, Track>>,
    rid: Mutex<u64>,
}

fn mtime(f: &PathBuf) -> Option<SystemTime> { fs::metadata(f).and_then(|m| m.modified()).ok() }
fn now_ms() -> f64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0) }

impl Music {
    pub fn new(user_dir: &PathBuf, legacy: Option<&Value>) -> Music {
        let cache_file = user_dir.join("youtube-cache.json");
        let cache = fs::read_to_string(&cache_file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default();
        let m = Music { file: user_dir.join("music.txt"), cache_file, lib: Mutex::new(Lib { tracks: vec![], next_id: 1, stamp: None, loaded: false }), cache: Mutex::new(cache), found: Mutex::new(HashMap::new()), rid: Mutex::new(0) };
        m.load(legacy);
        m
    }

    fn write(&self, lib: &mut Lib) {
        let tmp = self.file.with_extension("txt.tmp");
        if fs::write(&tmp, render(&lib.tracks, lib.next_id)).is_ok() && fs::rename(&tmp, &self.file).is_ok() { lib.stamp = mtime(&self.file); }
    }

    fn load(&self, legacy: Option<&Value>) {
        let mut lib = self.lib.lock().unwrap();
        let stamp = mtime(&self.file);
        if lib.loaded && stamp == lib.stamp { return; }
        lib.loaded = true;
        if stamp.is_none() {
            lib.tracks.clear();
            lib.next_id = 1;
            if let Some(old) = legacy.and_then(|l| l["tracks"].as_array()) {
                for t in old {
                    let v = t["videoId"].as_str().unwrap_or("");
                    if !video_ok(v) { continue; }
                    lib.tracks.push(Track { id: t["id"].as_i64().unwrap_or(0), title: t["title"].as_str().unwrap_or("").into(), artist: t["artist"].as_str().unwrap_or("").into(), source: t["source"].as_str().unwrap_or("").into(), video_id: v.into(), duration: 0 });
                }
                lib.tracks.retain(|t| t.id > 0);
                let top = lib.tracks.iter().map(|t| t.id).max().unwrap_or(0);
                lib.next_id = legacy.and_then(|l| l["nextId"].as_i64()).unwrap_or(1).max(top + 1);
            }
            self.write(&mut lib);
            return;
        }
        let p = parse(&fs::read_to_string(&self.file).unwrap_or_default());
        lib.tracks = p.tracks;
        lib.next_id = p.next_id;
        let mut changed = false;
        for v in p.links {   // a link pasted into the file becomes a song; its title is filled in when it is first searched or edited
            if lib.tracks.len() >= MAX_TRACKS || lib.tracks.iter().any(|t| t.video_id == v) { continue; }
            let id = lib.next_id;
            lib.next_id += 1;
            lib.tracks.push(Track { id, title: format!("YouTube {v}"), source: "youtube".into(), video_id: v, ..Default::default() });
            changed = true;
        }
        lib.stamp = stamp;
        if changed { self.write(&mut lib); }
    }

    pub fn tracks(&self) -> Value {
        self.load(None);
        let lib = self.lib.lock().unwrap();
        Value::Array(lib.tracks.iter().map(|t| json!({ "id": t.id, "title": t.title, "artist": t.artist, "source": t.source, "videoId": t.video_id })).collect())
    }
    pub fn count(&self) -> usize { self.load(None); self.lib.lock().unwrap().tracks.len() }

    pub fn add(&self, t: &Track) -> Result<i64, String> {
        if !video_ok(&t.video_id) { return Err("Not a valid video".into()); }
        self.load(None);
        let mut lib = self.lib.lock().unwrap();
        if let Some(have) = lib.tracks.iter().find(|x| x.video_id == t.video_id) { return Ok(have.id); }
        if lib.tracks.len() >= MAX_TRACKS { return Err(format!("The playlist is full ({MAX_TRACKS} songs). Remove some first.")); }
        let id = lib.next_id;
        lib.next_id += 1;
        lib.tracks.push(Track { id, title: t.title.chars().take(200).collect(), artist: t.artist.chars().take(200).collect(), source: t.source.clone(), video_id: t.video_id.clone(), duration: 0 });
        self.write(&mut lib);
        Ok(id)
    }
    pub fn remove(&self, id: i64) {
        self.load(None);
        let mut lib = self.lib.lock().unwrap();
        let n = lib.tracks.len();
        lib.tracks.retain(|t| t.id != id);
        if lib.tracks.len() != n { self.write(&mut lib); }
    }
    pub fn clear(&self) {
        self.load(None);
        let mut lib = self.lib.lock().unwrap();
        lib.tracks.clear();
        self.write(&mut lib);
    }

    pub fn languages() -> Value { Value::Array(LANGUAGES.iter().map(|(id, label, _)| json!({ "id": id, "label": label })).collect()) }

    pub fn remember(&self, results: &[Track]) -> Vec<Value> {
        let mut found = self.found.lock().unwrap();
        found.clear();
        results.iter().map(|r| {
            let mut n = self.rid.lock().unwrap();
            *n += 1;
            let rid = format!("{:x}{:x}", now_ms() as u64, *n);
            found.insert(rid.clone(), r.clone());
            json!({ "rid": rid, "title": r.title, "artist": r.artist, "source": r.source, "duration": r.duration })
        }).collect()
    }
    pub fn recall(&self, rid: &str) -> Option<Track> { self.found.lock().unwrap().get(rid).cloned() }

    fn cache_key(q: &str, lang: &str) -> String { format!("{}|{}", q.trim().to_lowercase(), lang) }

    fn track_to_json(t: &Track) -> Value { json!({ "title": t.title, "artist": t.artist, "source": t.source, "duration": t.duration, "videoId": t.video_id }) }
    fn track_from_json(v: &Value) -> Option<Track> {
        let id = v["videoId"].as_str().filter(|x| video_ok(x))?;
        Some(Track { id: 0, title: v["title"].as_str()?.into(), artist: v["artist"].as_str().unwrap_or("").into(), source: v["source"].as_str().unwrap_or("youtube").into(), video_id: id.into(), duration: v["duration"].as_i64().unwrap_or(0) })
    }

    pub fn cached(&self, q: &str, lang: &str) -> Option<Vec<Track>> {
        let c = self.cache.lock().unwrap();
        let e = c.get(&Self::cache_key(q, lang))?;
        if now_ms() - e["at"].as_f64()? >= TTL_MS { return None; }
        Some(e["results"].as_array()?.iter().filter_map(Self::track_from_json).collect())
    }
    fn cache_set(&self, q: &str, lang: &str, results: &[Track]) {
        let mut c = self.cache.lock().unwrap();
        c.insert(Self::cache_key(q, lang), json!({ "at": now_ms(), "results": results.iter().map(Self::track_to_json).collect::<Vec<_>>() }));
        let mut entries: Vec<(String, Value)> = c.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        entries.sort_by(|a, b| b.1["at"].as_f64().partial_cmp(&a.1["at"].as_f64()).unwrap_or(std::cmp::Ordering::Equal));
        entries.truncate(CACHE_MAX);
        *c = entries.into_iter().collect();
        let tmp = self.cache_file.with_extension("json.tmp");
        if fs::write(&tmp, Value::Object(c.clone()).to_string()).is_ok() { let _ = fs::rename(&tmp, &self.cache_file); }
    }

    pub fn search(&self, source: &str, query: &str, language: &str, key: &str) -> Result<(Vec<Track>, bool), String> {
        let q = query.trim();
        if q.chars().count() > 80 { return Err("That search is too long".into()); }
        let lang = if language.is_empty() { None } else { Some(LANGUAGES.iter().find(|l| l.0 == language).ok_or("Unknown language")?) };
        if source != "youtube" { return Err("Unknown source".into()); }
        if q.chars().count() < 2 && lang.is_none() { return Err("Type at least 2 characters to search".into()); }
        if let Some(hit) = self.cached(q, language) { return Ok((hit, true)); }
        let full = match lang { Some(l) => format!("{q} {} songs", l.2).trim().to_string(), None => q.to_string() };
        let results = search_youtube(&full, key)?;
        self.cache_set(q, language, &results);
        Ok((results, false))
    }
}

fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { o.push(b as char); } else { o.push_str(&format!("%{b:02X}")); }
    }
    o
}

fn decode(t: &str) -> String { t.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'") }

pub fn iso_seconds(d: &str) -> i64 {
    let Some(m) = Regex::new(r"^PT(?:(\d+)H)?(?:(\d+)M)?(?:(\d+)S)?$").unwrap().captures(d) else { return 0 };
    let g = |i: usize| m.get(i).and_then(|x| x.as_str().parse::<i64>().ok()).unwrap_or(0);
    g(1) * 3600 + g(2) * 60 + g(3)
}

fn yt_get(path: &str, params: &[(&str, String)], key: &str) -> Result<Value, String> {
    let qs: Vec<String> = params.iter().map(|(k, v)| format!("{k}={}", enc(v))).chain(std::iter::once(format!("key={}", enc(key)))).collect();
    let url = format!("{YT}/{path}?{}", qs.join("&"));
    match ureq::get(&url).set("accept", "application/json").timeout(Duration::from_secs(10)).call() {
        Ok(r) => r.into_json::<Value>().map_err(|_| "YouTube answered something unreadable".to_string()),
        Err(ureq::Error::Status(code, resp)) => {
            let body: Value = resp.into_json().unwrap_or(json!({}));
            let reason = body["error"]["errors"][0]["reason"].as_str().unwrap_or("").to_string();
            let message = body["error"]["message"].as_str().unwrap_or("").to_string();
            if reason == "quotaExceeded" || reason == "rateLimitExceeded" { return Err("YouTube: the free daily search limit is used up. It resets at midnight Pacific time; cached searches still work.".into()); }
            if code == 400 || code == 403 {
                // Google's own message says exactly what's wrong (API not enabled, key invalid, key restricted...); show it verbatim when present.
                let why = if !message.is_empty() { message } else if !reason.is_empty() { reason } else { format!("HTTP {code}") };
                return Err(format!(
                    "YouTube rejected the API key: {why}\n\nCheck in Google Cloud Console, for the SAME project the key belongs to: \"YouTube Data API v3\" is enabled (APIs & Services > Library), and under the key's own settings (APIs & Services > Credentials) its Application restrictions are \"None\" or \"IP addresses\" -- \"HTTP referrers\", \"Android apps\" and \"iOS apps\" all block a desktop app like this one, even once the API is enabled."
                ));
            }
            Err(format!("YouTube answered HTTP {code}{}", if message.is_empty() { String::new() } else { format!(": {message}") }))
        }
        Err(ureq::Error::Transport(t)) => Err(if t.to_string().to_lowercase().contains("timed out") { "YouTube did not answer in 10 seconds".into() } else { "YouTube could not be reached".into() }),
    }
}

fn search_youtube(query: &str, key: &str) -> Result<Vec<Track>, String> {
    if key.len() < 20 || key.len() > 80 || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        return Err("YouTube needs a free API key. Create one in Google Cloud Console (enable \"YouTube Data API v3\") and enter it in Settings > YouTube.".into());
    }
    let s = yt_get("search", &[("part", "snippet".into()), ("type", "video".into()), ("videoCategoryId", "10".into()), ("videoEmbeddable", "true".into()), ("maxResults", MAX_RESULTS.to_string()), ("q", query.into())], key)?;
    let items = s["items"].as_array().cloned().unwrap_or_default();
    let ids: Vec<String> = items.iter().filter_map(|i| i["id"]["videoId"].as_str()).filter(|v| video_ok(v)).map(str::to_string).collect();
    if ids.is_empty() { return Ok(vec![]); }
    let v = yt_get("videos", &[("part", "contentDetails,status".into()), ("id", ids.join(","))], key)?;
    let info: HashMap<String, Value> = v["items"].as_array().into_iter().flatten().filter_map(|i| Some((i["id"].as_str()?.to_string(), i.clone()))).collect();
    let mut out = vec![];
    for it in &items {
        let Some(id) = it["id"]["videoId"].as_str().filter(|v| video_ok(v)) else { continue };
        let Some(extra) = info.get(id) else { continue };
        if extra["status"]["embeddable"] == false { continue; }
        let artist = decode(it["snippet"]["channelTitle"].as_str().unwrap_or("")).trim_end_matches(" - Topic").chars().take(120).collect();
        out.push(Track { id: 0, title: decode(it["snippet"]["title"].as_str().unwrap_or("Video")).trim().chars().take(120).collect(), artist, source: "youtube".into(),
            video_id: id.to_string(), duration: iso_seconds(extra["contentDetails"]["duration"].as_str().unwrap_or("")) });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlist_text_roundtrip_and_links() {
        let tracks = vec![Track { id: 4, title: "T\\\nx".into(), artist: "Z".into(), source: "youtube".into(), video_id: "aaaaaaaaaaa".into(), duration: 0 }];
        let text = format!("{}\nhttps://youtu.be/bbbbbbbbbbb\nhttps://www.youtube.com/watch?feature=x&v=ccccccccccc&t=3\nnot a link\n", render(&tracks, 9));
        let p = parse(&text);
        assert_eq!(p.tracks.len(), 1);
        assert_eq!((p.tracks[0].title.as_str(), p.next_id), ("T\\\nx", 9));
        assert_eq!(p.links, vec!["bbbbbbbbbbb", "ccccccccccc"]);
    }

    #[test]
    fn library_add_remove_and_migration() {
        let d = std::env::temp_dir().join(format!("wm-music-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let legacy = json!({ "tracks": [{ "id": 3, "title": "Old", "artist": "A", "source": "youtube", "videoId": "dQw4w9WgXcQ" }, { "id": 4, "title": "Bad", "videoId": "x" }], "nextId": 4 });
        let m = Music::new(&d, Some(&legacy));
        assert_eq!(m.count(), 1);
        let id = m.add(&Track { title: "New".into(), video_id: "aaaaaaaaaaa".into(), source: "youtube".into(), ..Default::default() }).unwrap();
        assert_eq!(id, 4);
        assert_eq!(m.add(&Track { title: "Again".into(), video_id: "aaaaaaaaaaa".into(), ..Default::default() }).unwrap(), 4);
        assert!(m.add(&Track { video_id: "bad".into(), ..Default::default() }).is_err());
        m.remove(3);
        assert_eq!(Music::new(&d, None).count(), 1);
        let hit = m.remember(&[Track { title: "R".into(), video_id: "ccccccccccc".into(), ..Default::default() }]);
        assert!(m.recall(hit[0]["rid"].as_str().unwrap()).is_some() && m.recall("nope").is_none());
        m.clear();
        assert_eq!(m.count(), 0);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn parses_durations_and_search_guards() {
        assert_eq!(iso_seconds("PT1H2M3S"), 3723);
        assert_eq!(iso_seconds("PT45S"), 45);
        assert_eq!(enc("a b&c"), "a%20b%26c");
        let d = std::env::temp_dir().join(format!("wm-music2-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let m = Music::new(&d, None);
        assert!(m.search("youtube", "a", "", "").unwrap_err().contains("at least 2"));
        assert!(m.search("youtube", "hello", "", "short").unwrap_err().contains("API key"));
        assert!(m.search("spotify", "hello", "", "").is_err());
        assert!(m.search("youtube", "hello", "klingon", "").is_err());
        let _ = fs::remove_dir_all(d);
    }
}
