//! Control of the desktop companion (Mimi, the Electron app in `companion.dir`), plus one-click start/stop of the loop.
//! The app owns its own on/off state; this module only talks to its local endpoint (127.0.0.1:<port>) and starts it.
use crate::config::Config;
use crate::util::{detach, pid_alive, RunLock};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const APP_DATA_NAME: &str = "Mimi";

pub const NOT_RUNNING: &str = "the companion is not running";

fn call(cfg: &Config, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
    let url = format!("http://127.0.0.1:{}{}", cfg.companion_port, path);
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(3)).build();
    let req = agent.request(method, &url);
    let resp = match body {
        Some(b) => req.send_json(b),
        None => req.call(),
    };
    match resp {
        Ok(r) => Ok(r.into_json().unwrap_or_else(|_| json!({}))),
        Err(ureq::Error::Status(code, _)) => bail!("companion returned HTTP {code}"),
        Err(_) => bail!(NOT_RUNNING),
    }
}

/// `{'on': bool, 'unread': int}`, or None when the app is not running.
pub fn status(cfg: &Config) -> Option<Value> {
    call(cfg, "GET", "/status", None).ok()
}

pub fn is_running(cfg: &Config) -> bool {
    status(cfg).is_some()
}

pub fn set_enabled(cfg: &Config, on: bool) -> Result<Value> {
    call(cfg, "POST", "/power", Some(json!({"on": on})))
}

pub fn music(cfg: &Config, action: &str) -> Result<Value> {
    if !["play", "pause", "toggle", "next", "prev"].contains(&action) {
        bail!("unknown music action: {action}");
    }
    call(cfg, "POST", "/music", Some(json!({"action": action})))
}

pub fn quit_app(cfg: &Config) -> Result<()> {
    call(cfg, "POST", "/quit", Some(json!({}))).map(|_| ())
}

pub fn electron_exe(cfg: &Config) -> PathBuf {
    Path::new(&cfg.companion_dir).join("node_modules").join("electron").join("dist").join("electron.exe")
}

/// Start the app (hidden: it is a tray app) if it is not already running.
pub fn launch(cfg: &Config) -> String {
    if is_running(cfg) {
        return "already running".into();
    }
    if cfg.companion_dir.is_empty() {
        return "not running, and no companion folder is configured: start Mimi.exe (or `npm start` in mimi/) yourself".into();
    }
    let exe = electron_exe(cfg);
    if !exe.is_file() {
        return format!("not running and Electron is missing ({}); run `npm ci` in {}", exe.display(), cfg.companion_dir);
    }
    let mut c = Command::new(&exe);
    c.arg(".").current_dir(&cfg.companion_dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    detach(&mut c);
    if let Err(e) = c.spawn() {
        return format!("could not start: {e}");
    }
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(500));
        if is_running(cfg) {
            return "started".into();
        }
    }
    "launched, but its endpoint did not answer in 20 s".into()
}

pub fn app_config_path() -> PathBuf {
    let base = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."));
    base.join(APP_DATA_NAME).join("config.json")
}

/// Point the app at the Work Manager's event file (`eventsFile`). Keeps every other setting. Restart the app to apply.
pub fn setup_config(cfg: &Config, name: Option<&str>, hotkey: Option<&str>) -> Result<(PathBuf, Value)> {
    let path = app_config_path();
    let mut current = if path.exists() {
        serde_json::from_str::<Value>(&std::fs::read_to_string(&path)?)
            .map_err(|_| anyhow!("{} is not valid JSON; fix or delete it first", path.display()))?
    } else {
        let ex = Path::new(&cfg.companion_dir).join("config.example.json");
        if ex.is_file() { serde_json::from_str(&std::fs::read_to_string(ex)?)? } else { json!({}) }
    };
    let mut changes = json!({"eventsFile": cfg.companion_watch_file, "port": cfg.companion_port});
    if let Some(n) = name { changes["name"] = json!(n); }
    if let Some(h) = hotkey { changes["hotkey"] = json!(h); }
    if let (Some(cur), Some(ch)) = (current.as_object_mut(), changes.as_object()) {
        for (k, v) in ch { cur.insert(k.clone(), v.clone()); }
    }
    if let Some(p) = path.parent() { std::fs::create_dir_all(p)?; }
    crate::util::atomic_write(&path, &serde_json::to_string_pretty(&current)?)?;
    Ok((path, changes))
}

// ------------------------------------------------------------- start / stop
pub fn loop_lock(cfg: &Config) -> RunLock {
    RunLock::new(cfg.data_dir.join("loop.pid"))
}

fn loop_pid(cfg: &Config) -> Option<u32> {
    let lk = loop_lock(cfg);
    lk.holder().filter(|_| !lk.is_stale())
}

pub fn start(cfg: &Config, config_path: Option<&str>) -> Vec<String> {
    let mut out = vec![];
    if let Some(pid) = loop_pid(cfg) {
        out.push(format!("Work Manager: already running (pid {pid})"));
    } else {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("mimi-work-manager"));
        let mut c = Command::new(&exe);
        if let Some(p) = config_path {
            c.args(["--config", p]);
        }
        c.args(["run", "--loop"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if let Some(d) = exe.parent() { c.current_dir(d); }
        detach(&mut c);
        let _ = c.spawn();
        let mut pid = None;
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(500));
            pid = loop_pid(cfg);
            if pid.is_some() { break; }
        }
        out.push(match pid {
            Some(p) => format!("Work Manager: started (pid {p})"),
            None => "Work Manager: did not start; run `mimi-work-manager doctor` and check data\\work-manager.log".into(),
        });
    }
    out.push(if is_running(cfg) { "companion: already running".into() } else { format!("companion: {}", launch(cfg)) });
    out
}

/// Stops the Work Manager loop, but never while Claude is working on a card.
pub fn stop(cfg: &Config) -> Vec<String> {
    let mut out = vec![];
    let card_lock = RunLock::new(cfg.lock_path());
    match loop_pid(cfg) {
        None => out.push("Work Manager: not running".into()),
        Some(_) if card_lock.holder().is_some() && !card_lock.is_stale() => {
            out.push("Work Manager: a card is running right now; not stopping. Try again when it finishes.".into())
        }
        Some(pid) => {
            kill_pid(pid);
            let _ = std::fs::remove_file(cfg.data_dir.join("loop.pid"));
            out.push(format!("Work Manager: stopped (pid {pid})"));
        }
    }
    if is_running(cfg) {
        let _ = quit_app(cfg);
        out.push("companion: quit".into());
    }
    out
}

fn kill_pid(pid: u32) {
    #[cfg(windows)]
    {
        let mut c = Command::new("taskkill");
        c.args(["/PID", &pid.to_string(), "/F"]).stdout(Stdio::null()).stderr(Stdio::null());
        crate::util::hide_window(&mut c);
        let _ = c.status();
    }
    #[cfg(unix)]
    unsafe {
        libc::kill(pid as i32, 15);
    }
    let _ = pid_alive(pid);
}
