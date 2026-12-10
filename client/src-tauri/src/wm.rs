use regex::Regex;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const EXE: &str = "work-manager.exe";
pub const PAT_VAR: &str = "WORKMGMT_ADO_PAT";
const OLD_PAT_VAR: &str = "MIMI_ADO_PAT";   // tokens saved before the rename keep working
const NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
fn hide(c: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    c.creation_flags(NO_WINDOW)
}
#[cfg(not(windows))]
fn hide(c: &mut Command) -> &mut Command { c }

pub fn now_ms() -> f64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0) }

#[cfg(windows)]
pub fn alive(pid: i64) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    if pid <= 0 || pid > u32::MAX as i64 { return false; }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid as u32);
        if h.is_null() { return GetLastError() == ERROR_ACCESS_DENIED; }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code) != 0 && code == 259;   // STILL_ACTIVE
        CloseHandle(h);
        ok
    }
}
#[cfg(not(windows))]
pub fn alive(pid: i64) -> bool { pid > 0 }

fn read_pid(f: &Path) -> i64 { fs::read_to_string(f).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(-1) }
fn read_json(f: &Path) -> Option<Value> { fs::read_to_string(f).ok().and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok()) }
fn write_atomic(f: &Path, text: &str) -> std::io::Result<()> {
    if let Some(p) = f.parent() { fs::create_dir_all(p)?; }
    let tmp = f.with_extension("tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, f)
}

/// "WorkManagement" under `base`, unless only the folder from before the rename ("Mimi") exists.
pub fn app_folder(base: &Path) -> PathBuf {
    let (new, old) = (base.join("WorkManagement"), base.join("Mimi"));
    if !new.exists() && old.exists() { old } else { new }
}

fn local_base() -> PathBuf {
    std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("AppData").join("Local"))
}

pub fn default_data_dir() -> PathBuf { app_folder(&local_base()).join("data") }

/// Whether the folder is, or sits inside, a git work tree. The Work Manager's own files never go into one.
pub fn in_git_repo(p: &Path) -> bool { p.ancestors().any(|a| a.join(".git").exists()) }

/// The variable that holds the token: the new name, or the old one if that is the only one this user has.
pub fn pat_var() -> &'static str { if !userenv::exists(PAT_VAR) && userenv::exists(OLD_PAT_VAR) { OLD_PAT_VAR } else { PAT_VAR } }

/// The user's own environment variables (HKCU\Environment), edited through the registry API directly.
#[cfg(windows)]
mod userenv {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};

    fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }

    fn open(access: u32) -> Option<HKEY> {
        let mut k: HKEY = null_mut();
        (unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, wide("Environment").as_ptr(), 0, access, &mut k) } == ERROR_SUCCESS).then_some(k)
    }
    fn announce() {
        let area = wide("Environment");
        unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, area.as_ptr() as isize, SMTO_ABORTIFHUNG, 2000, null_mut()) };
    }
    pub fn exists(name: &str) -> bool {
        let Some(k) = open(KEY_QUERY_VALUE) else { return false };
        let r = unsafe { RegQueryValueExW(k, wide(name).as_ptr(), null(), null_mut(), null_mut(), null_mut()) } == ERROR_SUCCESS;
        unsafe { RegCloseKey(k) };
        r
    }
    pub fn set(name: &str, value: &str) -> bool {
        let Some(k) = open(KEY_SET_VALUE) else { return false };
        let v = wide(value);
        let r = unsafe { RegSetValueExW(k, wide(name).as_ptr(), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32) } == ERROR_SUCCESS;
        unsafe { RegCloseKey(k) };
        if r { announce(); }
        r
    }
    pub fn remove(name: &str) -> bool {
        let Some(k) = open(KEY_SET_VALUE) else { return false };
        let r = unsafe { RegDeleteValueW(k, wide(name).as_ptr()) };
        unsafe { RegCloseKey(k) };
        announce();
        r == ERROR_SUCCESS || r == 2   // 2: it was not there
    }
    /// Reads the value back (used to fetch states from Azure DevOps with the saved token, without
    /// asking for it again -- `std::env::var` alone only sees it once this process has set it itself).
    pub fn get(name: &str) -> Option<String> {
        let k = open(KEY_QUERY_VALUE)?;
        let mut len: u32 = 0;
        let ok = unsafe { RegQueryValueExW(k, wide(name).as_ptr(), null(), null_mut(), null_mut(), &mut len) } == ERROR_SUCCESS && len > 0;
        let mut buf = vec![0u16; (len as usize) / 2 + 1];
        let got = ok && unsafe { RegQueryValueExW(k, wide(name).as_ptr(), null(), null_mut(), buf.as_mut_ptr() as *mut u8, &mut len) } == ERROR_SUCCESS;
        unsafe { RegCloseKey(k) };
        if !got { return None; }
        let s = String::from_utf16_lossy(&buf);
        let s = s.trim_end_matches('\0').to_string();
        (!s.is_empty()).then_some(s)
    }
}
#[cfg(not(windows))]
mod userenv {
    pub fn exists(_: &str) -> bool { false }
    pub fn get(_: &str) -> Option<String> { None }
    pub fn set(_: &str, _: &str) -> bool { false }
    pub fn remove(_: &str) -> bool { true }
}

pub struct Wm {
    dir: Mutex<PathBuf>,           // the Work Manager's data folder; follows the Data folder setting
    pat: Mutex<Option<bool>>,
}

impl Wm {
    pub fn new(data_dir: PathBuf) -> Wm { Wm { dir: Mutex::new(data_dir), pat: Mutex::new(None) } }
    pub fn dir(&self) -> PathBuf { self.dir.lock().unwrap().clone() }
    pub fn set_dir(&self, d: PathBuf) { *self.dir.lock().unwrap() = d; }
    fn flag(&self) -> PathBuf { self.dir().join("offline.flag") }

    pub fn state(&self) -> Value {
        let next = read_json(&self.dir().join("loop_state.json")).and_then(|j| j["next_poll"].as_f64()).map(|n| n * 1000.0);
        json!({ "running": alive(read_pid(&self.dir().join("loop.pid"))), "on": !self.flag().exists(),
            "working": alive(read_pid(&self.dir().join("claude.lock"))), "nextPoll": next })
    }
    pub fn set_on(&self, on: bool) { if on { let _ = fs::remove_file(self.flag()); } else { let _ = fs::write(self.flag(), "off\n"); } }

    pub fn mode(&self) -> &'static str {
        if let Ok(v) = fs::read_to_string(self.dir().join("mode.txt")) { match v.trim() { "auto" => return "auto", "manual" => return "manual", _ => {} } }
        if read_json(&self.dir().join("queue_state.json")).map_or(false, |s| s["mode"] == "auto") { "auto" } else { "manual" }   // manual unless you chose Auto
    }
    pub fn set_mode(&self, mode: &str) { if mode == "auto" || mode == "manual" { let _ = fs::write(self.dir().join("mode.txt"), format!("{mode}\n")); } }

    fn number(n: &Value) -> Option<i64> { n.as_i64().or_else(|| n.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64)).filter(|n| *n > 0) }

    pub fn approve(&self, number: &Value, on: bool) {
        let Some(n) = Self::number(number) else { return };
        let d = self.dir().join("approve");
        let _ = fs::create_dir_all(&d);
        let _ = fs::write(d.join(if on { n.to_string() } else { format!("{n}.off") }), "");
    }
    pub fn act(&self, number: &Value, kind: &str) {
        let Some(n) = Self::number(number) else { return };
        if !["skip", "stop"].contains(&kind) { return; }   // cards are never deleted from the list; Retry and Remove are gone
        let d = self.dir().join("actions");
        let _ = fs::create_dir_all(&d);
        let _ = fs::write(d.join(format!("{n}.{kind}")), "");
    }
    pub fn answer(&self, number: &Value, text: &str) -> bool {
        let Some(n) = Self::number(number) else { return false };
        if text.trim().is_empty() || text.chars().count() > 4000 { return false; }
        let (stage, d) = (self.dir().join("answers_tmp"), self.dir().join("actions"));
        if fs::create_dir_all(&stage).is_err() || fs::create_dir_all(&d).is_err() { return false; }
        let tmp = stage.join(format!("{n}.answer"));
        fs::write(&tmp, text).is_ok() && fs::rename(&tmp, d.join(format!("{n}.answer"))).is_ok()
    }
    pub fn poll_now(&self) { let _ = fs::write(self.dir().join("poll_now"), ""); }
    pub fn set_poll_minutes(&self, m: &Value) -> bool {
        match m.as_i64().or_else(|| m.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64)) {
            Some(n) if (1..=1440).contains(&n) => fs::write(self.dir().join("poll_minutes.txt"), format!("{n}\n")).is_ok(),
            _ => false,
        }
    }

    /// Minutes a waiting card keeps its session open (0 = never close it).
    pub fn set_idle_minutes(&self, m: &Value) -> bool {
        match m.as_i64().or_else(|| m.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64)) {
            Some(n) if (0..=525_600).contains(&n) => fs::write(self.dir().join("idle_timeout.txt"), format!("{n}
")).is_ok(),
            _ => false,
        }
    }

    // ---------- the code graph (settings in graph.json, progress in graph_state.json, both in the data folder) ----------
    pub fn graph_get(&self) -> Value {
        let v = read_json(&self.dir().join("graph.json")).unwrap_or(json!({}));
        json!({ "root": v["root"].as_str().unwrap_or(""), "method": if v["method"] == "claude" { "claude" } else { "command" },
            "buildCommand": v["buildCommand"].as_str().unwrap_or(""), "updateCommand": v["updateCommand"].as_str().unwrap_or(""),
            "targets": v["targets"].as_array().cloned().unwrap_or_default() })
    }
    pub fn graph_save(&self, v: &Value) -> Result<(), String> {
        let clean = graph_validate(v)?;
        let dir = self.dir();
        fs::create_dir_all(&dir).map_err(|_| "Could not save the graph settings.".to_string())?;
        let tmp = dir.join("graph.json.tmp");
        fs::write(&tmp, clean.to_string()).and_then(|_| fs::rename(&tmp, dir.join("graph.json"))).map_err(|_| "Could not save the graph settings.".to_string())
    }
    pub fn graph_now(&self) { let _ = fs::write(self.dir().join("graph_now"), ""); }

    pub fn details(&self) -> Value {
        let mut d = match self.state() { Value::Object(m) => m, _ => Map::new() };
        let loop_state = read_json(&self.dir().join("loop_state.json")).unwrap_or(json!({}));
        let q = read_json(&self.dir().join("queue_state.json")).unwrap_or(json!({ "cards": [], "halted_at": null }));
        let cards: Vec<Value> = q["cards"].as_array().cloned().unwrap_or_default();
        let st = |c: &Value| c["state"].as_str().unwrap_or("").to_string();
        let handled = |c: &Value| {
            (st(c) == "Queued" && !c["links"].is_null() && c["links"] != json!(false) && c["links"] != json!(""))
                || (st(c) == "Skipped" && c["reason"].as_str().unwrap_or("").starts_with("Already has"))
        };
        let count = |s: &str| cards.iter().filter(|c| st(c) == s && !handled(c)).count();
        let mut ado: Map<String, Value> = Map::new();
        for s in q["fetch_states"].as_array().into_iter().flatten().filter_map(Value::as_str) { ado.insert(s.to_string(), json!(0)); }
        for c in &cards {
            if let Some(a) = c["ado_state"].as_str().filter(|a| !a.is_empty()) {
                let n = ado.get(a).and_then(Value::as_i64).unwrap_or(0);
                ado.insert(a.to_string(), json!(n + 1));
            }
        }
        let mut last_poll = loop_state["last_poll"].clone();
        if let Some(at) = last_poll["at"].as_f64() { last_poll["at"] = json!(at * 1000.0); }
        let mut sorted = cards.clone();
        sorted.sort_by(|a, b| b["updated_at"].as_str().unwrap_or("").cmp(a["updated_at"].as_str().unwrap_or("")));
        let get = |k: &str| q.get(k).cloned().unwrap_or(Value::Null);
        d.insert("now".into(), json!(now_ms()));
        d.insert("lastPoll".into(), last_poll);
        d.insert("haltedAt".into(), get("halted_at"));
        d.insert("mode".into(), json!(self.mode()));
        d.insert("current".into(), cards.iter().find(|c| st(c) == "Running").cloned().unwrap_or(Value::Null));
        d.insert("counts".into(), json!({ "queued": count("Queued"), "running": count("Running"), "done": count("Done"), "failed": count("Failed"),
            "needsInput": count("NeedsInput"), "skipped": count("Skipped"), "linked": cards.iter().filter(|c| handled(c)).count(), "total": cards.len() }));
        d.insert("adoUrl".into(), json!(q["ado_url"].as_str().unwrap_or("")));
        d.insert("pollMinutes".into(), q["poll_interval_minutes"].as_i64().map_or(Value::Null, |n| json!(n)));
        d.insert("graph".into(), q["graph"].clone());
        d.insert("idleMinutes".into(), q["idle_timeout_minutes"].as_i64().map_or(Value::Null, |n| json!(n)));
        d.insert("workStates".into(), q.get("work_states").cloned().unwrap_or(json!([])));
        d.insert("priorityTypes".into(), q.get("priority_types").cloned().unwrap_or(json!([])));
        d.insert("priorityStates".into(), q.get("priority_states").cloned().unwrap_or(json!([])));
        d.insert("fetchStates".into(), q.get("fetch_states").cloned().unwrap_or(json!([])));
        d.insert("onBlock".into(), json!(q["on_block"].as_str().unwrap_or("")));
        d.insert("pollPending".into(), json!(self.dir().join("poll_now").exists()));
        d.insert("adoCounts".into(), Value::Object(ado));
        d.insert("services".into(), q.get("services").cloned().unwrap_or(json!([])));
        d.insert("servicesNote".into(), json!(q["services_note"].as_str().unwrap_or("")));
        d.insert("cards".into(), Value::Array(sorted));
        Value::Object(d)
    }

    pub fn menu_label(&self) -> (String, bool, bool) {
        let s = self.state();
        if s["running"] != true { return ("Work Manager: not running (open Work Management)".into(), false, false); }
        let on = s["on"] == true;
        let mut label = "Work Manager".to_string();
        if !on { label.push_str(" (off)"); }
        else if s["working"] == true { label.push_str(" (working on a card)"); }
        else if let Some(np) = s["nextPoll"].as_f64() {
            let now = now_ms();
            if np <= now { label.push_str(" (syncing now)"); } else { label.push_str(&format!(" (next sync in {})", countdown(np - now))); }
        } else { label.push_str(" (starting)"); }
        (label, on, true)
    }

    pub fn pat_status(&self) -> bool {
        let ok = userenv::exists(PAT_VAR) || userenv::exists(OLD_PAT_VAR);
        *self.pat.lock().unwrap() = Some(ok);
        ok
    }
    pub fn cached_pat_set(&self) -> Option<bool> { *self.pat.lock().unwrap() }

    /// The saved token's plain value, for a request this app makes itself (states, token check).
    /// Never sent to the page: only used server-side-in-process and discarded.
    pub fn current_pat(&self) -> Option<String> {
        std::env::var(pat_var()).ok().filter(|t| !t.is_empty()).or_else(|| userenv::get(pat_var()))
    }

    pub fn set_pat(&self, token: &str, org: &str, project: &str) -> Result<(), String> {
        let t = token.trim();
        if t.is_empty() || t.len() > 300 || t.chars().any(|c| c.is_whitespace() || c.is_control()) { return Err("That does not look like a token (no spaces or line breaks)".into()); }
        verify_read_only(org, project, t)?;   // nothing is stored unless the token can only read
        if !userenv::set(PAT_VAR, t) { return Err("Could not save the token to your Windows user environment".into()); }
        std::env::set_var(PAT_VAR, t);   // a Work Manager started from this app picks it up without a restart
        *self.pat.lock().unwrap() = Some(true);
        Ok(())
    }
    pub fn clear_pat(&self) -> Result<(), String> {
        if !userenv::remove(PAT_VAR) || !userenv::remove(OLD_PAT_VAR) { return Err("Could not remove the token".into()); }
        std::env::remove_var(PAT_VAR); std::env::remove_var(OLD_PAT_VAR);
        *self.pat.lock().unwrap() = Some(false);
        Ok(())
    }
    pub fn az_login(&self) {
        let mut c = Command::new("cmd.exe");
        c.args(["/c", "start", "Azure sign-in", "cmd", "/k", "az login"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let _ = c.spawn();
    }
    pub fn az_status(&self) -> Value {
        let mut c = Command::new("cmd.exe");
        c.args(["/c", "az", "account", "show", "--output", "json"]);
        let out = hide(&mut c).output();
        match out {
            Ok(o) if o.status.success() => {
                if let Ok(d) = serde_json::from_slice::<Value>(&o.stdout) {
                    return json!({ "installed": true, "signedIn": true, "user": d["user"]["name"].as_str().unwrap_or(""), "tenant": d["tenantDisplayName"].as_str().or(d["tenantId"].as_str()).unwrap_or("") });
                }
                json!({ "installed": true, "signedIn": false, "error": "" })
            }
            Ok(o) => {
                let text = String::from_utf8_lossy(&o.stderr).to_string();
                let low = text.to_lowercase();
                json!({ "installed": !(low.contains("not recognized") || low.contains("cannot find")), "signedIn": false,
                    "error": text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").chars().take(200).collect::<String>() })
            }
            Err(e) => json!({ "installed": false, "signedIn": false, "error": e.to_string() }),
        }
    }
}

pub const READ_ONLY_MSG: &str = "Provide a read-only token. Create it with only Work Items (Read) selected; tokens that can write (including Full access) are not stored.";

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 { if i <= c.len() { o.push(T[(n >> (18 - 6 * i)) as usize & 63] as char) } else { o.push('=') } }
    }
    o
}

/// What a dry-run work item create answered. `Some(true)`: the token can write. `Some(false)`: refused for lack of permission, so it is read-only. `None`: inconclusive.
fn writes(status: u16) -> Option<bool> {
    match status { 200 | 201 => Some(true), 401 | 403 => Some(false), _ => None }
}

/// Server-side check that a token can read work items but cannot write them. Creates nothing: the probe is a `validateOnly` create.
pub fn verify_read_only(org: &str, project: &str, token: &str) -> Result<(), String> {
    let org = org.trim().trim_end_matches('/');
    let project = project.trim();
    if org.is_empty() || project.is_empty() { return Err("Save the Organization URL and Project first, then save the token, so it can be checked.".into()); }
    let proj = project.replace(' ', "%20");
    let auth = format!("Basic {}", b64(format!(":{token}").as_bytes()));
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(30)).build();

    let read = agent.get(&format!("{org}/{proj}/_apis/wit/workitemtypes?api-version=7.1")).set("Authorization", &auth).set("Accept", "application/json").call();
    match read {
        Ok(r) => {
            let body = r.into_string().unwrap_or_default();
            if !body.trim_start().starts_with('{') { return Err("Azure DevOps did not accept this token (it may be wrong, expired or for another organization). Provide a valid read-only token.".into()); }
        }
        Err(ureq::Error::Status(401, _)) => return Err("Azure DevOps did not accept this token (wrong, expired or for another organization). Provide a valid read-only token.".into()),
        Err(ureq::Error::Status(403, _)) => return Err("This token cannot read work items. Provide a read-only token with Work Items (Read).".into()),
        Err(ureq::Error::Status(404, _)) => return Err("The Organization URL or Project name is wrong, so the token could not be checked.".into()),
        Err(ureq::Error::Status(c, _)) => return Err(format!("Azure DevOps answered HTTP {c} while checking the token. Try again.")),
        Err(e) => return Err(format!("Could not reach Azure DevOps to check the token: {e}")),
    }

    for ty in ["Task", "Bug", "User%20Story", "Issue", "Product%20Backlog%20Item", "Epic"] {
        let url = format!("{org}/{proj}/_apis/wit/workitems/${ty}?validateOnly=true&api-version=7.1");
        let res = agent.post(&url).set("Authorization", &auth).set("Content-Type", "application/json-patch+json")
            .send_string(r#"[{"op":"add","path":"/fields/System.Title","value":"Work Management token check (not created)"}]"#);
        let status = match res { Ok(r) => r.status(), Err(ureq::Error::Status(c, _)) => c, Err(e) => return Err(format!("Could not reach Azure DevOps to check the token: {e}")) };
        match writes(status) {
            Some(true) => return Err(READ_ONLY_MSG.into()),
            Some(false) => return Ok(()),
            None => continue,
        }
    }
    Err(format!("Could not confirm that this token is read-only. {READ_ONLY_MSG}"))
}

const ADO_RESOURCE: &str = "499b84ac-1321-427f-aa17-267ca6975798";

/// A bearer token from the Azure CLI, for the same organization the Work Manager itself would use
/// when "auth" is "az". Requires `az login` to already have been run.
fn az_bearer_token() -> Result<String, String> {
    let mut c = Command::new("az");
    c.args(["account", "get-access-token", "--resource", ADO_RESOURCE, "--output", "json"]);
    let out = hide(&mut c).output().map_err(|e| format!("Could not run az: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let last = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
        return Err(format!("az could not get a token; run `az login` first.{}", if last.is_empty() { String::new() } else { format!(" ({last})") }));
    }
    let d: Value = serde_json::from_slice(&out.stdout).map_err(|_| "az returned an unreadable token response".to_string())?;
    d.get("accessToken").and_then(|t| t.as_str()).map(str::to_string).filter(|t| !t.is_empty())
        .ok_or_else(|| "az returned an unreadable token response".to_string())
}

/// Every work item type the board's process has (disabled ones left out), so "Work item types" is picked from a list
/// instead of typed.
pub fn fetch_types(org: &str, project: &str, auth: &str, pat: Option<&str>) -> Result<Vec<String>, String> {
    let org = org.trim().trim_end_matches('/');
    let project = project.trim();
    if org.is_empty() || project.is_empty() { return Err("Save the Organization URL and Project first.".into()); }
    let auth_header = if auth == "az" {
        format!("Bearer {}", az_bearer_token()?)
    } else {
        let token = pat.filter(|t| !t.is_empty()).ok_or_else(|| "Save the Azure DevOps token first, then fetch from the board.".to_string())?;
        format!("Basic {}", b64(format!(":{token}").as_bytes()))
    };
    let proj = project.replace(' ', "%20");
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).build();
    let res = agent.get(&format!("{org}/{proj}/_apis/wit/workitemtypes?api-version=7.1")).set("Authorization", &auth_header).set("Accept", "application/json").call();
    let body: Value = match res {
        Ok(r) => r.into_json().map_err(|_| "Azure DevOps did not accept the token or sign-in, or answered something unreadable.".to_string())?,
        Err(ureq::Error::Status(401, _)) => return Err("Azure DevOps did not accept the token or sign-in.".into()),
        Err(ureq::Error::Status(404, _)) => return Err("The Organization URL or Project name is wrong.".into()),
        Err(ureq::Error::Status(c, _)) => return Err(format!("Azure DevOps answered HTTP {c} while fetching work item types.")),
        Err(e) => return Err(format!("Could not reach Azure DevOps: {e}")),
    };
    let mut out: Vec<String> = body["value"].as_array().into_iter().flatten()
        .filter(|t| t["isDisabled"] != true)
        .filter_map(|t| t["name"].as_str().map(str::to_string)).collect();
    out.sort_by_key(|n| n.to_lowercase());
    out.dedup();
    if out.is_empty() { return Err("Azure DevOps returned no work item types for this project.".into()); }
    Ok(out)
}

/// Every state Azure DevOps has for the given work item types, board order preserved and duplicates
/// removed (states shared by several types, e.g. "New", only appear once). Used so the person picks
/// "States to show" / "States to work on" from the board's real list instead of typing them.
pub fn fetch_states(org: &str, project: &str, auth: &str, pat: Option<&str>, types: &[String]) -> Result<Vec<String>, String> {
    let org = org.trim().trim_end_matches('/');
    let project = project.trim();
    if org.is_empty() || project.is_empty() { return Err("Save the Organization URL and Project first.".into()); }
    let types: Vec<&str> = types.iter().map(|t| t.trim()).filter(|t| !t.is_empty()).collect();
    if types.is_empty() { return Err("Enter at least one work item type first, then fetch states.".into()); }
    let auth_header = if auth == "az" {
        format!("Bearer {}", az_bearer_token()?)
    } else {
        let token = pat.filter(|t| !t.is_empty()).ok_or_else(|| "Save the Azure DevOps token first, then fetch states.".to_string())?;
        format!("Basic {}", b64(format!(":{token}").as_bytes()))
    };
    let proj = project.replace(' ', "%20");
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).build();
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    for ty in &types {
        let url = format!("{org}/{proj}/_apis/wit/workitemtypes/{}/states?api-version=7.1", ty.replace(' ', "%20"));
        let res = agent.get(&url).set("Authorization", &auth_header).set("Accept", "application/json").call();
        let body: Value = match res {
            Ok(r) => r.into_json().map_err(|_| "Azure DevOps answered something unreadable".to_string())?,
            Err(ureq::Error::Status(401, _)) => return Err("Azure DevOps did not accept the token or sign-in.".into()),
            Err(ureq::Error::Status(404, _)) => return Err(format!("Work item type '{ty}' was not found in this project.")),
            Err(ureq::Error::Status(c, _)) => return Err(format!("Azure DevOps answered HTTP {c} while fetching states for '{ty}'.")),
            Err(e) => return Err(format!("Could not reach Azure DevOps: {e}")),
        };
        for s in body["value"].as_array().cloned().unwrap_or_default() {
            if let Some(name) = s["name"].as_str() {
                if seen.insert(name.to_string()) { out.push(name.to_string()); }
            }
        }
    }
    if out.is_empty() { return Err("Azure DevOps returned no states for these work item types.".into()); }
    Ok(out)
}

fn countdown(ms: f64) -> String {
    if ms <= 0.0 { return "now".into(); }
    let m = (ms / 60000.0).ceil() as i64;
    let h = m / 60;
    if h > 0 { format!("{h}h {:02}m", m % 60) } else { format!("{m}m") }
}

fn graph_validate(v: &Value) -> Result<Value, String> {
    let root = folder(&v["root"], "Graph folder")?;
    let method = if v["method"] == "claude" { "claude" } else { "command" };
    let cmd = |k: &str, what: &str| -> Result<String, String> {
        let s = v[k].as_str().unwrap_or("").trim().to_string();
        if s.chars().count() > 300 || s.chars().any(|c| c.is_control() || matches!(c, '&' | '|' | ';' | '<' | '>' | '`')) {
            return Err(format!("{what}: use plain words only (no & | ; < > or backticks); {{path}} stands for the folder"));
        }
        Ok(s)
    };
    let name = Regex::new(r"^[A-Za-z0-9][\w.\-]{0,79}$").unwrap();
    let branch = Regex::new(r"^[A-Za-z0-9_][\w./\-]{0,199}$").unwrap();
    let mut targets = vec![];
    for t in v["targets"].as_array().cloned().unwrap_or_default() {
        let (r, b) = (t["repo"].as_str().unwrap_or("").trim().to_string(), t["branch"].as_str().unwrap_or("").trim().to_string());
        if r.is_empty() && b.is_empty() { continue; }
        if !name.is_match(&r) || !branch.is_match(&b) || b.contains("..") || b.ends_with(".lock") || b.ends_with('/') { return Err("A repo or branch name is not valid".into()); }
        if !targets.iter().any(|x: &Value| x["repo"] == r && x["branch"] == b) { targets.push(json!({ "repo": r, "branch": b })); }
    }
    if targets.len() > 40 { return Err("At most 40 repo and branch pairs".into()); }
    Ok(json!({ "root": root, "method": method, "buildCommand": cmd("buildCommand", "First build command")?, "updateCommand": cmd("updateCommand", "Update command")?, "targets": targets }))
}

/// The branches of a repo (local ones and origin's), for the graph's branch list.
pub fn repo_branches(path: &str) -> Vec<String> {
    let p = Path::new(path);
    if path.is_empty() || !p.join(".git").exists() { return vec![]; }
    let mut c = Command::new("git");
    c.args(["-C", path, "for-each-ref", "--format=%(refname:short)", "refs/heads", "refs/remotes/origin"]);
    let Ok(o) = hide(&mut c).output() else { return vec![] };
    let mut v: Vec<String> = String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().trim_start_matches("origin/").to_string())
        .filter(|l| plain_branch(l) && l != "origin" && l != "HEAD").collect();
    v.sort_by_key(|b| b.to_lowercase()); v.dedup(); v.truncate(500);
    v
}

/// Only plain branch names (Master, Develop, testing, uat ...) are offered for the graph: nothing with a slash, dash, dot or
/// other special character, which leaves out the per-card branches such as 273743/story or bug/7838.
fn plain_branch(name: &str) -> bool { !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric()) }

pub struct WmConfig {
    pub file: PathBuf,
    old_file: PathBuf,
}

fn defaults() -> Value {
    json!({ "orgUrl": "", "project": "", "auth": "pat", "environmentField": "Custom.AffectedEnvironment",
        "workItemTypes": ["User Story", "Story", "Defect", "Bug", "Issue"], "states": ["New", "Dev Queue", "Dev Doing", "Dev Testing"],
        "workStates": ["New", "Dev Queue"], "priorityTypes": [], "priorityStates": [], "reposDir": "", "dataDir": "", "onBlock": "continue", "pollMinutes": 300, "cardTimeout": 45, "openPr": false, "aiProvider": "claude", "copilotModel": "", "ctxDescription": true, "ctxAcceptance": true, "ctxComments": false, "ctxLinks": false, "attachToContext": false, "attachTypes": ["pdf", "png", "jpg", "jpeg", "gif", "webp", "txt", "md", "csv", "json", "xml", "log", "eml"], "summaryName": "summary.txt", "summaryDir": "" })
}

fn list(v: &Value, what: &str) -> Result<Vec<String>, String> {
    let items: Vec<String> = match v {
        Value::Array(a) => a.iter().map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string())).collect(),
        Value::String(s) => s.split(',').map(str::to_string).collect(),
        _ => vec![],
    }.into_iter().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    if items.is_empty() { return Err(format!("{what}: enter at least one value")); }
    if items.len() > 30 || items.iter().any(|x| x.chars().count() > 60 || x.chars().any(|c| c.is_control())) { return Err(format!("{what}: invalid list")); }
    Ok(items)
}
/// File types of attachments that may go to Claude. Only the ones the Work Manager can actually hand over are accepted.
const ATTACH_TYPES: &[&str] = &["pdf", "png", "jpg", "jpeg", "gif", "webp", "txt", "md", "csv", "json", "xml", "log", "eml", "html", "htm", "yaml", "yml", "sql"];
fn attach_types(v: &Value) -> Result<Vec<String>, String> {
    let items = match v {
        Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect::<Vec<_>>(),
        Value::String(s) => s.split(',').map(str::to_string).collect(),
        _ => vec![],
    };
    let mut out: Vec<String> = vec![];
    for t in items.iter().map(|t| t.trim().trim_start_matches('.').to_lowercase()).filter(|t| !t.is_empty()) {
        if !ATTACH_TYPES.contains(&t.as_str()) { return Err(format!("Attachment type '{t}' is not supported")); }
        if !out.contains(&t) { out.push(t); }
    }
    Ok(out)
}
/// Like `list`, but an empty list is fine (nothing is prioritised).
fn opt_list(v: &Value, what: &str) -> Result<Vec<String>, String> {
    let empty = match v { Value::Null => true, Value::String(s) => s.trim().is_empty(), Value::Array(a) => a.is_empty(), _ => false };
    if empty { Ok(vec![]) } else { list(v, what) }
}
fn int_in(v: &Value, what: &str, lo: i64, hi: i64) -> Result<i64, String> {
    let n = v.as_i64().or_else(|| v.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64)).or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()));
    match n { Some(n) if (lo..=hi).contains(&n) => Ok(n), _ => Err(format!("{what} must be a whole number from {lo} to {hi}")) }
}
/// The summary file name pattern: letters, digits, space . _ - and the tokens {dd} {MM} {yyyy} {project} {user}. Never a folder.
fn summary_name(v: &Value) -> Result<String, String> {
    let s = v.as_str().unwrap_or("summary.txt").trim().to_string();
    if s.is_empty() { return Ok("summary.txt".into()); }
    let plain = ["{dd}", "{MM}", "{yyyy}", "{project}", "{user}"].iter().fold(s.clone(), |a, t| a.replace(t, ""));
    if s.chars().count() > 80 || !plain.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-')) {
        return Err("Summary file name may only use letters, digits, spaces, . _ - and {dd} {MM} {yyyy} {project} {user}".into());
    }
    Ok(s)
}
fn folder(v: &Value, what: &str) -> Result<String, String> {
    let s = v.as_str().unwrap_or("").trim().to_string();
    if !s.is_empty() && (s.chars().count() > 500 || !Path::new(&s).is_absolute()) { return Err(format!("{what} must be a full folder path")); }
    Ok(s)
}

fn data_folder(v: &Value) -> Result<String, String> {
    let s = folder(v, "Data folder")?;
    if !s.is_empty() && in_git_repo(Path::new(&s)) { return Err("Data folder must be outside any git repo: the Work Manager's own files (events, loop state, locks) must not land in your code. Leave it empty to use the app data folder.".into()); }
    Ok(s)
}

pub fn validate(v: &Value) -> Result<Value, String> {
    let org = v["orgUrl"].as_str().unwrap_or("").trim().trim_end_matches('/').to_string();
    if !org.is_empty() && (org.len() > 200 || !Regex::new(r"(?i)^https://[^\s/]+(/[^\s/]+)?$").unwrap().is_match(&org)) {
        return Err("Organization URL must look like https://dev.azure.com/your-org".into());
    }
    let project = v["project"].as_str().unwrap_or("").trim().to_string();
    if project.chars().count() > 100 || project.chars().any(|c| c == '\\' || c == '/' || c.is_control()) { return Err("Project name is not valid".into()); }
    let auth = match v["auth"].as_str() { Some(a @ ("pat" | "az")) => a, _ => return Err("Sign-in must be a token or Azure sign-in".into()) };
    let env = v["environmentField"].as_str().unwrap_or("").trim().to_string();
    if !env.is_empty() && !Regex::new(r"^[\w.\-]{1,100}$").unwrap().is_match(&env) { return Err("Environment field may only use letters, digits, . _ -".into()); }
    let ai = match v["aiProvider"].as_str() { None | Some("") | Some("claude") => "claude", Some("copilot") => "copilot", _ => return Err("AI assistant must be Claude or Copilot".into()) };
    let model = v["copilotModel"].as_str().unwrap_or("").trim().to_string();
    if !Regex::new(r"^[\w.\-]{0,60}$").unwrap().is_match(&model) { return Err("Copilot model may only use letters, digits, . _ - (leave empty to let Copilot choose)".into()); }
    let on_block = match v["onBlock"].as_str() { Some(b @ ("continue" | "halt")) => b, _ => return Err("When a card needs you must be continue or halt".into()) };
    Ok(json!({ "orgUrl": org, "project": project, "auth": auth, "environmentField": env,
        "workItemTypes": list(&v["workItemTypes"], "Work item types")?, "states": list(&v["states"], "Fetched states")?, "workStates": list(&v["workStates"], "Worked-on states")?,
        "priorityTypes": opt_list(&v["priorityTypes"], "Priority work item types")?, "priorityStates": opt_list(&v["priorityStates"], "Priority states")?,
        "reposDir": folder(&v["reposDir"], "Repos folder")?, "dataDir": data_folder(&v["dataDir"])?, "onBlock": on_block,
        "pollMinutes": int_in(&v["pollMinutes"], "Refresh interval", 1, 1440)?, "cardTimeout": int_in(&v["cardTimeout"], "Card timeout", 1, 1440)?, "openPr": v["openPr"] == true, "aiProvider": ai, "copilotModel": model, "ctxDescription": v["ctxDescription"] != false, "ctxAcceptance": v["ctxAcceptance"] != false, "ctxComments": v["ctxComments"] == true, "ctxLinks": v["ctxLinks"] == true,
        "attachToContext": v["attachToContext"] == true, "attachTypes": attach_types(&v["attachTypes"])?, "summaryName": summary_name(&v["summaryName"])?, "summaryDir": folder(&v["summaryDir"], "Summary folder")? }))
}

fn to_file(c: &Value) -> Value {
    let data = c["dataDir"].as_str().filter(|d| !d.is_empty()).map(str::to_string).unwrap_or_else(|| default_data_dir().to_string_lossy().into_owned());
    json!({
        "azure_devops": { "org_url": c["orgUrl"], "project": c["project"], "auth": c["auth"], "pat_env_var": pat_var(), "environment_field": c["environmentField"],
            "wiql": { "work_item_types": c["workItemTypes"], "states": c["states"], "work_states": c["workStates"],
                "priority_types": c["priorityTypes"], "priority_states": c["priorityStates"] } },
        "paths": { "data_dir": data, "claude_project_dir": c["reposDir"], "summary_name": c["summaryName"], "summary_dir": c["summaryDir"] },
        "ai": { "provider": c["aiProvider"], "copilot_model": c["copilotModel"] },
        "queue": { "on_block": c["onBlock"], "poll_interval_minutes": c["pollMinutes"], "card_timeout_minutes": c["cardTimeout"], "open_pr": c["openPr"], "context": { "description": c["ctxDescription"], "acceptance": c["ctxAcceptance"], "comments": c["ctxComments"], "links": c["ctxLinks"],
            "attachments": c["attachToContext"], "attachment_types": c["attachTypes"] } },
    })
}

fn from_file(j: &Value) -> Value {
    let d = defaults();
    let pick = |v: &Value, k: &str| if v.is_null() || v == "" { d[k].clone() } else { v.clone() };
    let (a, w, p, q) = (&j["azure_devops"], &j["azure_devops"]["wiql"], &j["paths"], &j["queue"]);
    json!({
        "orgUrl": pick(&a["org_url"], "orgUrl"), "project": pick(&a["project"], "project"), "auth": if a["auth"] == "az" { "az" } else { "pat" },
        "environmentField": pick(&a["environment_field"], "environmentField"), "workItemTypes": pick(&w["work_item_types"], "workItemTypes"),
        "states": pick(&w["states"], "states"), "workStates": pick(&w["work_states"], "workStates"),
        "priorityTypes": pick(&w["priority_types"], "priorityTypes"), "priorityStates": pick(&w["priority_states"], "priorityStates"),
        "reposDir": if p["claude_project_dir"].is_null() { json!("") } else { p["claude_project_dir"].clone() },
        "dataDir": if p["data_dir"].is_null() { json!("") } else { p["data_dir"].clone() },
        "onBlock": if q["on_block"] == "halt" { "halt" } else { "continue" },
        "pollMinutes": pick(&q["poll_interval_minutes"], "pollMinutes"), "cardTimeout": pick(&q["card_timeout_minutes"], "cardTimeout"),
        "openPr": q["open_pr"] == true,
        "aiProvider": if j["ai"]["provider"] == "copilot" { "copilot" } else { "claude" }, "copilotModel": j["ai"]["copilot_model"].as_str().unwrap_or(""),
        "ctxDescription": q["context"]["description"] != false, "ctxAcceptance": q["context"]["acceptance"] != false,
        "ctxComments": q["context"]["comments"] == true, "ctxLinks": q["context"]["links"] == true,
        "attachToContext": q["context"]["attachments"] == true, "attachTypes": pick(&q["context"]["attachment_types"], "attachTypes"),
        "summaryDir": match p["summary_dir"].as_str() { Some(s) => json!(s), _ => json!("") },
        "summaryName": match p["summary_name"].as_str() { Some(s) if !s.is_empty() => json!(s), _ => json!("summary.txt") },
    })
}

fn merge(base: &mut Value, over: &Value) {
    match (base, over) {
        (Value::Object(b), Value::Object(o)) => { for (k, v) in o { merge(b.entry(k.clone()).or_insert(Value::Null), v); } }
        (b, o) => *b = o.clone(),
    }
}

impl WmConfig {
    pub fn new(user_dir: &Path) -> WmConfig { WmConfig { file: user_dir.join("work-manager.json"), old_file: user_dir.join("dispatcher.json") } }
    fn raw(&self) -> Option<Value> { read_json(&self.file).or_else(|| read_json(&self.old_file)) }
    pub fn read(&self) -> Value { from_file(&self.raw().unwrap_or(Value::Null)) }
    pub fn data_dir(&self) -> PathBuf {
        match self.read()["dataDir"].as_str() { Some(d) if !d.is_empty() && !in_git_repo(Path::new(d)) => PathBuf::from(d), _ => default_data_dir() }
    }
    pub fn missing(&self, pat_set: Option<bool>) -> Vec<&'static str> {
        let c = self.read();
        let mut m = vec![];
        if c["orgUrl"] == "" { m.push("Organization URL"); }
        if c["project"] == "" { m.push("Project"); }
        if c["environmentField"] == "" { m.push("Environment field"); }
        if c["reposDir"] == "" { m.push("Repos folder"); }
        if c["auth"] == "pat" && pat_set != Some(true) { m.push("Personal access token"); }
        m
    }
    pub fn save(&self, values: &Value) -> Result<Value, String> {
        let c = validate(values)?;
        let mut merged = self.raw().unwrap_or(json!({}));   // keep anything this window does not manage (paths.summary_file, claude.*)
        merge(&mut merged, &to_file(&c));
        write_atomic(&self.file, &serde_json::to_string_pretty(&merged).unwrap_or_default()).map_err(|e| e.to_string())?;
        Ok(c)
    }
}

pub struct Runner {
    pub source: Option<PathBuf>,
    pub program_dir: PathBuf,
    pub user_dir: PathBuf,
}

impl Runner {
    pub fn new(resource_dir: Option<PathBuf>, user_dir: PathBuf) -> Runner {
        let local = std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default();
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
        let mut cands = vec![];
        if let Some(r) = resource_dir { cands.push(r.join(EXE)); }
        if let Some(e) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) { cands.push(e.join(EXE)); }
        cands.push(repo.join("server").join("target").join("release").join(EXE));
        Runner { source: cands.into_iter().find(|c| c.exists()), program_dir: app_folder(&local).join("program"), user_dir }
    }
    fn target(&self) -> PathBuf { self.program_dir.join(EXE) }
    pub fn program_label(&self) -> Option<&'static str> { self.source.as_ref().map(|_| "the built-in Work Manager") }

    fn ensure_program(&self, source: &Path) -> std::io::Result<()> {
        fs::create_dir_all(&self.program_dir)?;
        let a = fs::read(source)?;
        if fs::read(self.target()).map_or(true, |b| b != a) { fs::write(self.target(), a)?; }
        Ok(())
    }
    pub fn running(&self, data: &Path) -> bool { alive(read_pid(&data.join("loop.pid"))) }

    pub fn start(&self, data: &Path) -> Value {
        if self.running(data) { return json!({ "ok": true, "message": "The Work Manager is already running." }); }
        let Some(source) = &self.source else {
            return json!({ "ok": false, "message": format!("The Work Manager program ({EXE}) was not found. Build it with \"server\\build-release.ps1\".") });
        };
        let go = || -> Result<Value, String> {
            self.ensure_program(source).map_err(|e| e.to_string())?;
            fs::create_dir_all(data).map_err(|e| e.to_string())?;
            let err_file = data.join("start.err");
            let err = fs::File::create(&err_file).map_err(|e| e.to_string())?;
            let mut c = Command::new(self.target());
            c.args(["run", "--loop"]).current_dir(&self.program_dir).env("WORKMGMT_USER_DIR", &self.user_dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(err);
            #[cfg(windows)]
            { use std::os::windows::process::CommandExt; c.creation_flags(NO_WINDOW | 0x0000_0200 | 0x0000_0008); }   // new group, detached
            c.spawn().map_err(|e| e.to_string())?;
            for _ in 0..20 {                       // up to ~6 s for the loop to write its pid
                std::thread::sleep(Duration::from_millis(300));
                if self.running(data) { return Ok(json!({ "ok": true, "message": "The Work Manager started." })); }
            }
            let why: String = fs::read_to_string(&err_file).unwrap_or_default().trim().lines().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" ").chars().take(400).collect();
            Ok(json!({ "ok": false, "message": format!("The Work Manager did not start{}. Details: {}", if why.is_empty() { String::new() } else { format!(": {why}") }, data.join("work-manager-errors.txt").display()) }))
        };
        go().unwrap_or_else(|e| json!({ "ok": false, "message": format!("Could not start the Work Manager: {e}") }))
    }

    pub fn stop(&self, data: &Path) -> Value {
        let pid = read_pid(&data.join("loop.pid"));
        if !alive(pid) { return json!({ "ok": true, "message": "The Work Manager is not running." }); }
        if alive(read_pid(&data.join("claude.lock"))) { return json!({ "ok": false, "message": "A card is running right now. Try again when it finishes." }); }
        let mut c = Command::new("taskkill");
        c.args(["/PID", &pid.to_string(), "/T", "/F"]).stdout(Stdio::null()).stderr(Stdio::null());
        let _ = hide(&mut c).status();
        let _ = fs::remove_file(data.join("loop.pid"));
        json!({ "ok": true, "message": "The Work Manager stopped." })
    }
    pub fn restart(&self, data: &Path) -> Value {
        let s = self.stop(data);
        if s["ok"] == true { self.start(data) } else { s }
    }
}

fn service_name_ok(n: &str) -> bool { Regex::new(r"^[A-Za-z0-9][\w.\-]{0,79}$").unwrap().is_match(n) }
pub fn is_git(p: &str) -> bool { !p.is_empty() && Path::new(p).join(".git").exists() }
pub fn clean_name(dir: &Path) -> String {
    dir.file_name().map(|n| n.to_string_lossy().chars().map(|c| if c.is_alphanumeric() || c == '_' || c == '.' || c == '-' { c } else { '_' }).take(80).collect()).unwrap_or_default()
}
pub fn guess_kind(dir: &Path) -> &'static str {
    let names: Vec<String> = fs::read_dir(dir).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().to_lowercase()).collect()).unwrap_or_default();
    if names.iter().any(|n| n == "package.json") && !names.iter().any(|n| n.ends_with(".sln") || n.ends_with(".csproj")) { "ui" } else { "backend" }
}
pub fn find_repos(root: &Path, limit: usize) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: u32, limit: usize, out: &mut Vec<PathBuf>) {
        if out.len() >= limit { return; }
        if dir.join(".git").exists() { out.push(dir.to_path_buf()); return; }
        if depth == 0 { return; }
        let mut names: Vec<PathBuf> = fs::read_dir(dir).map(|d| d.flatten().filter(|e| e.path().is_dir()).map(|e| e.path()).collect()).unwrap_or_default();
        names.retain(|p| { let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default(); !n.starts_with('.') && n != "node_modules" });
        names.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
        for n in names { walk(&n, depth - 1, limit, out); }
    }
    let mut out = vec![];
    walk(root, 2, limit, &mut out);
    out
}

impl Wm {
    /// `services.json` lives in the Work Manager's current data folder (the one it reads at start), not the folder Mimi started with.
    pub fn services_file(data_dir: &Path) -> PathBuf { data_dir.join("services.json") }
    fn overrides(file: &Path) -> Map<String, Value> {
        match read_json(file).map(|j| j["services"].clone()) { Some(Value::Object(m)) => m, _ => Map::new() }
    }
    pub fn service_rows(&self, file: &Path) -> Vec<Value> {
        let d = self.details();
        let ov = Self::overrides(file);
        let mut base: Map<String, Value> = Map::new();
        for s in d["services"].as_array().into_iter().flatten() { if !s["yaml"].is_null() { if let Some(n) = s["name"].as_str() { base.insert(n.to_string(), s["yaml"].clone()); } } }
        let mut names: Vec<String> = base.keys().chain(ov.keys()).cloned().collect();
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup();
        names.into_iter().map(|name| {
            let y = base.get(&name);
            let o = ov.get(&name).filter(|o| o.is_object()).cloned().unwrap_or(json!({}));
            let kind = o["kind"].as_str().or(y.and_then(|y| y["kind"].as_str())).unwrap_or("backend").to_string();
            let path = o["path"].as_str().or(y.and_then(|y| y["path"].as_str())).unwrap_or("").to_string();
            let source = if y.is_some() { if o.as_object().map_or(false, |m| !m.is_empty()) { "config.yaml+settings" } else { "config.yaml" } } else { "settings" };
            let problem = if !service_name_ok(&name) { "name may only use letters, digits, . _ -" } else if kind != "backend" && kind != "ui" { "kind must be backend or ui" }
                else if path.is_empty() { "no path set" } else if source != "config.yaml" && !is_git(&path) { "path is not a git work tree" } else { "" };
            json!({ "name": name, "kind": kind, "path": path, "enabled": o["enabled"] != false, "yaml": y.cloned().unwrap_or(Value::Null), "source": source, "problem": problem })
        }).collect()
    }
    pub fn save_services(&self, file: &Path, rows: &Value) -> Value {
        let go = || -> Result<Value, String> {
            let rows = rows.as_array().filter(|r| r.len() <= 200).ok_or("invalid list")?;
            let base: Map<String, Value> = self.service_rows(file).into_iter().filter(|r| !r["yaml"].is_null()).map(|r| (r["name"].as_str().unwrap_or("").to_string(), r["yaml"].clone())).collect();
            let (mut out, mut seen) = (Map::new(), std::collections::HashSet::new());
            for r in rows {
                let name = r["name"].as_str().unwrap_or("").trim().to_string();
                let kind = r["kind"].as_str().unwrap_or("").to_string();
                let p = r["path"].as_str().unwrap_or("").trim().to_string();
                if !service_name_ok(&name) { return Err(format!("\"{name}\" is not a valid service name (letters, digits, . _ -)")); }
                if !seen.insert(name.to_lowercase()) { return Err(format!("\"{name}\" is listed twice")); }
                if kind != "backend" && kind != "ui" { return Err(format!("{name}: kind must be backend or ui")); }
                if p.is_empty() || p.chars().count() > 500 { return Err(format!("{name}: path is required")); }
                let enabled = r["enabled"] != false;
                if let Some(y) = base.get(&name) {   // a config.yaml service: store only what differs from it
                    let mut o = Map::new();
                    if kind != y["kind"].as_str().unwrap_or("") { o.insert("kind".into(), json!(kind)); }
                    if p != y["path"].as_str().unwrap_or("") { o.insert("path".into(), json!(p)); }
                    if !enabled { o.insert("enabled".into(), json!(false)); }
                    if !o.is_empty() { out.insert(name, Value::Object(o)); }
                } else { out.insert(name, json!({ "kind": kind, "path": p, "enabled": enabled })); }
            }
            write_atomic(file, &serde_json::to_string_pretty(&json!({ "version": 1, "services": out })).unwrap_or_default()).map_err(|e| e.to_string())?;
            let skipped: Vec<String> = self.service_rows(file).iter().filter(|r| r["enabled"] == true && r["problem"] != "" && r["source"] != "config.yaml")
                .map(|r| format!("{}: {}", r["name"].as_str().unwrap_or(""), r["problem"].as_str().unwrap_or(""))).collect();
            Ok(json!({ "ok": true, "skipped": skipped }))
        };
        go().unwrap_or_else(|e| json!({ "ok": false, "error": e }))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn data_folder_inside_a_repo_is_refused() {
        let d = std::env::temp_dir().join(format!("wm-test-df-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("repo").join(".git")).unwrap();
        assert!(data_folder(&json!(d.join("repo").join("x").to_string_lossy())).is_err());
        assert!(data_folder(&json!(d.join("elsewhere").to_string_lossy())).is_ok());
        assert_eq!(data_folder(&json!("")).unwrap(), "");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn ai_assistant_choice_is_saved_and_read_back() {
        let mut v = from_file(&json!({}));
        assert_eq!(v["aiProvider"], "claude");   // Claude until changed
        v["aiProvider"] = json!("copilot"); v["copilotModel"] = json!(" gpt-5 ");
        let ok = validate(&v).unwrap();
        assert_eq!(to_file(&ok)["ai"]["provider"], "copilot");
        let back = from_file(&to_file(&ok));
        assert_eq!((back["aiProvider"].clone(), back["copilotModel"].clone()), (json!("copilot"), json!("gpt-5")));
        v["aiProvider"] = json!("other");
        assert!(validate(&v).is_err());
        v["aiProvider"] = json!("copilot"); v["copilotModel"] = json!("a b");
        assert!(validate(&v).is_err());
    }

    #[test]
    fn attachments_switch_is_saved_and_read_back() {
        let mut v = from_file(&json!({}));
        assert_eq!(v["attachToContext"], false);
        v["attachToContext"] = json!(true);
        let ok = validate(&v).unwrap();
        assert_eq!(ok["attachToContext"], true);
        assert_eq!(to_file(&ok)["queue"]["context"]["attachments"], true);
        assert_eq!(from_file(&to_file(&ok))["attachToContext"], true);
        // what Claude gets from the card: description and acceptance on, comments and links off, until changed
        assert_eq!((v["ctxDescription"].clone(), v["ctxAcceptance"].clone(), v["ctxComments"].clone(), v["ctxLinks"].clone()), (json!(true), json!(true), json!(false), json!(false)));
        let mut w = ok.clone(); w["ctxComments"] = json!(true); w["ctxDescription"] = json!(false); w["attachTypes"] = json!("PDF, .eml");
        let back = from_file(&to_file(&validate(&w).unwrap()));
        assert_eq!((back["ctxComments"].clone(), back["ctxDescription"].clone(), back["attachTypes"].clone()), (json!(true), json!(false), json!(["pdf", "eml"])));
        w["attachTypes"] = json!("pdf, exe");
        assert!(validate(&w).is_err());
    }
    use super::*;

    #[cfg(windows)]
    #[test]
    fn user_env_roundtrip() {
        let n = format!("WORKMGMT_TEST_VAR_{}", std::process::id());
        assert!(!userenv::exists(&n));
        assert!(userenv::set(&n, "abc 123"));
        assert!(userenv::exists(&n));
        assert!(userenv::remove(&n));
        assert!(!userenv::exists(&n));
        assert!(userenv::remove(&n));
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wm-test-wm-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn config_roundtrip_and_missing() {
        let d = temp("cfg");
        let c = WmConfig::new(&d);
        assert_eq!(c.missing(Some(false)).len(), 4);   // the environment field has a default
        let mut v = defaults();
        v["orgUrl"] = json!("https://dev.azure.com/acme/"); v["project"] = json!("P"); v["reposDir"] = json!(d.to_string_lossy());
        let saved = c.save(&v).unwrap();
        assert_eq!(saved["orgUrl"], "https://dev.azure.com/acme");
        assert_eq!(c.read()["project"], "P");
        assert_eq!(c.missing(Some(true)).len(), 0);
        assert!(c.save(&json!({ "orgUrl": "http://x" })).is_err());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn token_probe_and_base64() {
        assert_eq!(b64(b":abc"), "OmFiYw==");
        assert_eq!(b64(b"ab"), "YWI=");
        assert_eq!(b64(b"abc"), "YWJj");
        assert_eq!((writes(200), writes(401), writes(403), writes(400), writes(404)), (Some(true), Some(false), Some(false), None, None));
        assert!(verify_read_only("", "P", "t").is_err());
    }

    #[test]
    fn graph_branch_list_keeps_plain_names_only() {
        assert!(plain_branch("Master") && plain_branch("develop") && plain_branch("uat2"));
        for bad in ["273743/story", "bug/7838", "story/1234-fix", "release-1.0", "feature_x", "origin/", ""] { assert!(!plain_branch(bad), "{bad}"); }
    }
    #[test]
    fn controls_and_details() {
        let d = temp("ctl");
        let wm = Wm::new(d.clone());
        wm.set_on(false);
        assert_eq!(wm.state()["on"], false);
        wm.set_on(true);
        assert_eq!(wm.state()["on"], true);
        wm.set_mode("manual");
        assert_eq!(wm.mode(), "manual");
        wm.act(&json!(12), "skip"); wm.act(&json!(14), "remove"); wm.act(&json!(13), "bogus"); wm.approve(&json!(7), true); wm.approve(&json!(8), false);
        assert!(d.join("actions").join("12.skip").exists() && !d.join("actions").join("14.remove").exists() && !d.join("actions").join("13.bogus").exists());
        assert!(d.join("approve").join("7").exists() && d.join("approve").join("8.off").exists());
        assert!(wm.answer(&json!(5), "go ahead") && d.join("actions").join("5.answer").exists() && !wm.answer(&json!(5), "  "));
        assert!(wm.set_poll_minutes(&json!(15)) && !wm.set_poll_minutes(&json!(0)));
        assert!(graph_validate(&json!({"root": "C:/g", "targets": [{"repo": "Api", "branch": "feature/x-1"}, {"repo": "Api", "branch": "feature/x-1"}]})).unwrap()["targets"].as_array().unwrap().len() == 1);
        assert!(graph_validate(&json!({"updateCommand": "a && b"})).is_err() && graph_validate(&json!({"targets": [{"repo": "Api", "branch": "../x"}]})).is_err());
        assert!(wm.set_idle_minutes(&json!(0)) && wm.set_idle_minutes(&json!(90)) && !wm.set_idle_minutes(&json!(-1)));
        fs::write(d.join("queue_state.json"), r#"{"cards":[{"number":1,"state":"Queued","updated_at":"2026-01-01"},{"number":2,"state":"Running","updated_at":"2026-01-02"},{"number":3,"state":"Skipped","reason":"Already has a PR","updated_at":"2026-01-03"}],"fetch_states":["New"],"halted_at":null}"#).unwrap();
        let det = wm.details();
        assert_eq!(det["counts"]["queued"], 1);
        assert_eq!(det["counts"]["linked"], 1);
        assert_eq!(det["current"]["number"], 2);
        assert_eq!(det["cards"][0]["number"], 3);
        assert_eq!(det["mode"], "manual");
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn services_overrides() {
        let d = temp("svc");
        let wm = Wm::new(d.clone());
        let repo = d.join("api"); fs::create_dir_all(repo.join(".git")).unwrap();
        let f = Wm::services_file(&d);
        let r = wm.save_services(&f, &json!([{ "name": "api", "kind": "backend", "path": repo.to_string_lossy(), "enabled": true }]));
        assert_eq!(r["ok"], true, "{r}");
        let rows = wm.service_rows(&f);
        assert_eq!(rows[0]["source"], "settings");
        assert_eq!(rows[0]["problem"], "");
        assert_eq!(wm.save_services(&f, &json!([{ "name": "a b", "kind": "ui", "path": "x" }]))["ok"], false);
        assert_eq!(find_repos(&d, 10).len(), 1);
        assert_eq!(countdown(61.0 * 60000.0), "1h 01m");
        let _ = fs::remove_dir_all(d);
    }
}
