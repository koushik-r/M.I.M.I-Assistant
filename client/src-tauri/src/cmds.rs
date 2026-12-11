use crate::ctx::Ctx;
use crate::music::Track;
use crate::wm;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::menu::ContextMenu;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_opener::OpenerExt;

type C<'a> = State<'a, Arc<Ctx>>;

fn is_main(w: &WebviewWindow) -> bool { w.label() == "main" }
fn is_status_raw(w: &WebviewWindow) -> bool { w.label() == "status" && !crate::sentinel::locked() }
/// The Work Manager window, and someone is signed in: nothing but the sign-in itself works before that.
fn is_status(w: &WebviewWindow) -> bool { is_status_raw(w) && crate::unlock::signed_in() }
fn is_settings(w: &WebviewWindow) -> bool { is_status(w) }          // Settings is a layer inside that window, not a window of its own
const NOPE: &str = "not allowed";

/// Serializes window creation: `open_status` and `open_settings` can both decide "no status window
/// yet, let's build one" in the same instant (e.g. two single-instance relaunches close together),
/// and without this they would each build a window under the same label, leaving a stray duplicate.
static STATUS_BUILD: Mutex<()> = Mutex::new(());

fn show_status_window(ctx: &Arc<Ctx>, tab: Option<String>) {
    if let Some(w) = ctx.app.get_webview_window("status") {
        if let Some(t) = &tab { let _ = ctx.app.emit_to("status", "settings-open", t); }
        let _ = w.show(); let _ = w.unminimize(); let _ = w.set_focus();
        return;
    }
    let ctx = ctx.clone();
    tauri::async_runtime::spawn(async move {   // windows are built off the main thread (building them in a menu handler can deadlock)
        let _guard = STATUS_BUILD.lock().unwrap();
        if let Some(w) = ctx.app.get_webview_window("status") {   // someone else built it while we waited for the lock
            if let Some(t) = &tab { let _ = ctx.app.emit_to("status", "settings-open", t); }
            let _ = w.show(); let _ = w.unminimize(); let _ = w.set_focus();
            return;
        }
        let mut b = WebviewWindowBuilder::new(&ctx.app, "status", WebviewUrl::App("status.html".into()))
            .title("Work Management").inner_size(1360.0, 860.0).min_inner_size(880.0, 600.0).center()
            .background_color(ctx.theme_color()).content_protected(ctx.capture_proof());
        if let Some(t) = &tab { b = b.initialization_script(format!("history.replaceState(null,'','?settings={t}')")); }   // opens straight into Settings
        let _ = b.build();
        ctx.paint_windows();   // gives the window the logo in the theme's colours
    });
}

pub fn open_status(ctx: &Arc<Ctx>) { show_status_window(ctx, None); }

/// Open Settings: a layer inside the Work Manager window, which is opened first if it isn't already.
/// `tab` is always one of three fixed words (see `tab_ok`), so it is safe to splice into a script.
pub fn open_settings(ctx: &Arc<Ctx>, tab: Option<&str>) {
    let tab = match tab { Some("music" | "companion") if !ctx.has_companion() => "general", t => t.unwrap_or("general") }.to_string();
    show_status_window(ctx, Some(tab));
}

pub fn show_music(ctx: &Arc<Ctx>) {   // the Music service lives in the Work Manager window
    if !ctx.has_companion() { return; }
    let _ = ctx.app.emit_to("status", "settings-close", ());
    open_status(ctx);
    if ctx.ui_prefs()["view"] != "collage" { ctx.set_pref("service", json!("music")); }
}

fn tab_ok(t: &Option<String>) -> Option<&'static str> {
    match t.as_deref() { Some("general") => Some("general"), Some("workManager") => Some("workManager"), Some("music") => Some("music"), Some("companion") => Some("companion"), _ => None }
}

#[tauri::command]
pub fn settings_open(w: WebviewWindow, ctx: C, tab: Option<String>) {
    if is_status(&w) { open_settings(&ctx, tab_ok(&tab)); }
    else if is_main(&w) { if tab.as_deref() == Some("music") { show_music(&ctx); } else { open_settings(&ctx, tab_ok(&tab)); } }
}

#[tauri::command]
pub fn settings_close(w: WebviewWindow, ctx: C) {
    if is_settings(&w) { ctx.push_status(); }   // the layer hides itself; just refresh the dashboard
}

#[tauri::command]
pub fn ready(w: WebviewWindow, ctx: C) {
    if !is_main(&w) { return; }
    crate::fit_overlay(&ctx.app);
    ctx.ready.store(true, std::sync::atomic::Ordering::Relaxed);
    ctx.send("config", ctx.prefs());
    crate::announce_current(&ctx.app);
    let on = ctx.is_on();
    ctx.set_power(on);
}

#[tauri::command]
pub async fn ask(w: WebviewWindow, ctx: C<'_>, payload: Value) -> Result<Value, String> {
    if !is_main(&w) { return Ok(Value::Null); }
    let (name, url, env, kind, model) = { let c = ctx.config.lock().unwrap(); (c.name.clone(), c.backend_url.clone(), c.backend_token_env.clone(), c.backend_kind.clone(), c.backend_model.clone()) };
    Ok(crate::brain::ask(&payload, &name, &url, &env, &kind, &model))
}

/// Make the overlay click-through (or not). tao's own `set_ignore_cursor_events(false)` also strips
/// WS_EX_LAYERED, and a transparent WebView2 window that loses it can stop drawing on newer Windows 11
/// builds (the pet vanished as soon as the cursor touched her). So only the TRANSPARENT bit is flipped
/// and the window stays layered.
fn click_through(w: &WebviewWindow, through: bool) {
    #[cfg(windows)]
    if let Ok(h) = w.hwnd() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_LAYERED, WS_EX_TRANSPARENT};
        unsafe {
            let hw = h.0 as _;
            let mut ex = GetWindowLongPtrW(hw, GWL_EXSTYLE) | WS_EX_LAYERED as isize;
            if through { ex |= WS_EX_TRANSPARENT as isize; } else { ex &= !(WS_EX_TRANSPARENT as isize); }
            SetWindowLongPtrW(hw, GWL_EXSTYLE, ex);
        }
        return;
    }
    let _ = w.set_ignore_cursor_events(through);
}

#[tauri::command]
pub fn set_interactive(w: WebviewWindow, on: bool) { if is_main(&w) { click_through(&w, !on); } }

#[tauri::command]
pub fn focus_overlay(w: WebviewWindow) { if is_main(&w) { click_through(&w, false); let _ = w.set_focus(); } }

#[tauri::command]
pub fn menu(w: WebviewWindow, ctx: C) {
    if !is_main(&w) { return; }
    if let Ok(m) = ctx.build_menu() { let _ = m.popup(w.as_ref().window().clone()); }
}

#[tauri::command]
pub fn read(w: WebviewWindow, ctx: C) { if is_main(&w) { let mut s = ctx.store.lock().unwrap(); s.mark_read(); } }

#[tauri::command]
pub fn music_list(w: WebviewWindow, ctx: C) -> Value { if is_main(&w) { ctx.music.tracks() } else { json!([]) } }

/// Songs YouTube would not play in the app this session: track id -> YouTube error code. Only whole numbers, at most 500 entries.
fn clean_blocked(v: &Value) -> Value {
    let mut out = serde_json::Map::new();
    for (k, c) in v.as_object().into_iter().flatten().take(500) {
        if let (true, Some(code)) = (k.len() <= 12 && k.bytes().all(|b| b.is_ascii_digit()), c.as_u64().filter(|c| *c <= 999)) { out.insert(k.clone(), json!(code)); }
    }
    Value::Object(out)
}
fn clean_last_error(v: &Value) -> Value {
    match (v["id"].as_i64(), v["code"].as_u64()) {
        (Some(id), Some(code)) if code <= 999 => json!({ "id": id, "code": code, "title": v["title"].as_str().unwrap_or("").chars().take(200).collect::<String>() }),
        _ => Value::Null,
    }
}
/// What the YouTube window is showing (its page title, "- YouTube" removed); empty on the home or search pages.
static YT_TITLE: Mutex<String> = Mutex::new(String::new());
static YT_BUILDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Where the YouTube page belongs inside the Work Manager window (CSS pixels from its top-left corner) and whether it is on screen.
static YT_PLACE: Mutex<(f64, f64, f64, f64, bool)> = Mutex::new((0.0, 0.0, 1.0, 1.0, false));
const YT_VIEW: &str = "ytwatch";
fn yt_title(raw: &str) -> String {
    let t = raw.trim().trim_end_matches("- YouTube").trim().replace("&quot;", "\"").replace("&amp;", "&").replace("&#39;", "'");
    if t.eq_ignore_ascii_case("youtube") { String::new() } else { t.chars().take(200).collect() }
}
/// Only YouTube's own pages may be opened in the view.
fn yt_url_ok(u: &str) -> Option<tauri::Url> {
    u.parse::<tauri::Url>().ok().filter(|u| u.scheme() == "https" && matches!(u.host_str(), Some("www.youtube.com" | "m.youtube.com")))
}
fn yt_state(app: &AppHandle) -> Value {
    json!({ "open": app.get_webview_window(YT_VIEW).is_some(), "title": YT_TITLE.lock().unwrap().clone() })
}
/// Keeps the borderless YouTube window exactly over its place in the Work Manager window, and hidden whenever that
/// place is not on screen (another tab, Settings, a dialog, the window minimized) or the person chose to hide the video.
/// Hiding never stops it playing. Runs for as long as the YouTube window exists.
fn yt_follow(app: AppHandle) {
    use tauri::{PhysicalPosition, PhysicalSize};
    let mut last: Option<(i32, i32, u32, u32, bool)> = None;
    loop {
        std::thread::sleep(Duration::from_millis(60));
        let Some(yt) = app.get_webview_window(YT_VIEW) else { return };
        let Some(st) = app.get_webview_window("status") else { let _ = yt.hide(); continue };
        let (x, y, w, h, on) = *YT_PLACE.lock().unwrap();
        let on = on && st.is_visible().unwrap_or(false) && !st.is_minimized().unwrap_or(false);
        let (Ok(p), sf) = (st.inner_position(), st.scale_factor().unwrap_or(1.0)) else { continue };
        let now = (p.x + (x * sf).round() as i32, p.y + (y * sf).round() as i32, (w * sf).round().max(1.0) as u32, (h * sf).round().max(1.0) as u32, on);
        if last == Some(now) { continue; }
        if last.map(|l| (l.0, l.1)) != Some((now.0, now.1)) { let _ = yt.set_position(PhysicalPosition::new(now.0, now.1)); }
        if last.map(|l| (l.2, l.3)) != Some((now.2, now.3)) { let _ = yt.set_size(PhysicalSize::new(now.2, now.3)); }
        if last.map(|l| l.4) != Some(on) { if on { let _ = yt.show(); } else { let _ = yt.hide(); } }
        last = Some(now);
    }
}
/// The YouTube page shown over the area the page reports (`x y w h`, pixels inside the Work Manager window).
/// `active` is whether that area is on screen (the YouTube tab is open and nothing covers it); the window is created on first
/// use. `show` false keeps it hidden: it keeps playing, you just hear it. `url` navigates it (YouTube pages only).
/// It is YouTube's own site, ads and sign-in included, so the person can search for and watch anything; the window has no
/// access to the app (no capability is granted to its label). Built off the command thread: building a window inside a
/// synchronous command deadlocks on Windows.
#[tauri::command]
pub fn yt_view(w: WebviewWindow, ctx: C, x: f64, y: f64, width: f64, height: f64, active: bool, show: bool, url: Option<String>) -> Value {
    if !(is_status(&w) && ctx.has_companion()) { return json!({ "open": false, "title": "" }); }
    *YT_PLACE.lock().unwrap() = (x, y, width.clamp(1.0, 8000.0), height.clamp(1.0, 8000.0), active && show);
    let app = ctx.app.clone();
    let go = url.as_deref().and_then(yt_url_ok);
    if let Some(v) = app.get_webview_window(YT_VIEW) {
        if let Some(u) = go { std::thread::spawn(move || { let _ = v.navigate(u); }); }
    } else if active && !YT_BUILDING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        std::thread::spawn(move || {
            YT_TITLE.lock().unwrap().clear();
            let cap = app.try_state::<Arc<Ctx>>().map_or(true, |c| c.capture_proof());
            let start = go.or_else(|| yt_url_ok("https://www.youtube.com/")).unwrap();
            let mut b = WebviewWindowBuilder::new(&app, YT_VIEW, WebviewUrl::External(start))
                .title("YouTube").decorations(false).resizable(false).skip_taskbar(true).shadow(false).visible(false).focused(false)
                .inner_size(400.0, 300.0).content_protected(cap)
                .on_document_title_changed(|_, t| { *YT_TITLE.lock().unwrap() = yt_title(&t); });
            if let Some(st) = app.get_webview_window("status") { if let Ok(h) = st.hwnd() { b = b.owner_raw(h); } }
            let built = b.build().is_ok();
            YT_BUILDING.store(false, std::sync::atomic::Ordering::SeqCst);
            if built { std::thread::spawn({ let app = app.clone(); move || yt_follow(app) }); }
        });
    }
    yt_state(&ctx.app)
}
/// Whether the YouTube window exists and what it is showing.
#[tauri::command]
pub fn yt_status(w: WebviewWindow, ctx: C) -> Value {
    if !(is_status(&w) && ctx.has_companion()) { return json!({ "open": false, "title": "" }); }
    yt_state(&ctx.app)
}
/// Stops YouTube: closes the window (and its sound).
#[tauri::command]
pub fn yt_close(w: WebviewWindow, ctx: C) -> Value {
    if is_status(&w) && ctx.has_companion() { if let Some(v) = ctx.app.get_webview_window(YT_VIEW) { let _ = v.destroy(); } YT_TITLE.lock().unwrap().clear(); }
    yt_state(&ctx.app)
}
#[tauri::command]
pub fn music_state(w: WebviewWindow, ctx: C, s: Value) {
    if !is_main(&w) || !s.is_object() { return; }
    let title: String = s["title"].as_str().unwrap_or("").chars().take(200).collect();
    *ctx.music_state.lock().unwrap() = json!({ "playing": s["playing"] == true, "title": title, "count": s["count"].as_f64().unwrap_or(0.0),
        "blocked": clean_blocked(&s["blocked"]), "lastError": clean_last_error(&s["lastError"]) });
    ctx.rebuild_tray();
    ctx.push_settings();
    ctx.push_status();
}

/// The YouTube key from the environment: the new name, or the one used before the rename.
fn youtube_env_key() -> String {
    ["WORKMGMT_YOUTUBE_KEY", "YOUTUBE_API_KEY"].iter().find_map(|n| std::env::var(n).ok().filter(|k| !k.is_empty())).unwrap_or_default()
}

fn volume_ok(v: &Value) -> Option<f64> { v.as_f64().filter(|v| (0.0..=1.0).contains(v)) }

#[tauri::command]
pub fn music_volume(w: WebviewWindow, ctx: C, v: Value) { if is_main(&w) { if let Some(v) = volume_ok(&v) { ctx.set_pref("volume", json!(v)); } } }

/// The board address from the saved settings, for when the Work Manager has not written its own yet (not running, or just started).
fn configured_ado_url(ctx: &Ctx) -> String {
    let c = ctx.wm_config.read();
    let (org, project) = (c["orgUrl"].as_str().unwrap_or("").trim_end_matches('/'), c["project"].as_str().unwrap_or("").trim());
    if org.is_empty() || project.is_empty() || !devops_url_ok(org) { return String::new(); }
    format!("{org}/{}", project.replace(' ', "%20"))
}

fn details(ctx: &Ctx) -> Value {
    let mut d = ctx.wm.details();
    let d_ado_empty = d["adoUrl"].as_str().unwrap_or("").is_empty();
    let missing = ctx.wm_config.missing(ctx.wm.cached_pat_set());
    if let Value::Object(m) = &mut d {
        m.insert("companionOn".into(), json!(ctx.is_on()));
        m.insert("version".into(), json!(crate::update::CURRENT));
        m.insert("aiProvider".into(), json!(if ctx.wm_config.read()["aiProvider"] == "copilot" { "copilot" } else { "claude" }));
        if d_ado_empty { m.insert("adoUrl".into(), json!(configured_ado_url(ctx))); }
        m.insert("errorLog".into(), json!(ctx.wm_config.data_dir().join("work-manager-errors.txt").to_string_lossy()));
        m.insert("configured".into(), json!(missing.is_empty()));
        m.insert("missing".into(), json!(missing));
    }
    d
}

#[tauri::command]
pub async fn work_manager_get(w: WebviewWindow, ctx: C<'_>) -> Result<Value, String> { Ok(if is_status(&w) { details(&ctx) } else { Value::Null }) }

#[tauri::command]
pub fn work_manager_pollminutes(w: WebviewWindow, ctx: C, m: Value) -> bool { is_status(&w) && ctx.wm.set_poll_minutes(&m) }
#[tauri::command]
pub fn work_manager_idleminutes(w: WebviewWindow, ctx: C, m: Value) -> bool { is_status(&w) && ctx.wm.set_idle_minutes(&m) }
#[tauri::command]
pub fn graph_get(w: WebviewWindow, ctx: C) -> Value { if is_status(&w) { ctx.wm.graph_get() } else { Value::Null } }
#[tauri::command]
pub fn graph_save(w: WebviewWindow, ctx: C, g: Value) -> Value {
    if !is_status(&w) { return json!({ "ok": false, "error": NOPE }); }
    match ctx.wm.graph_save(&g) { Ok(()) => json!({ "ok": true }), Err(e) => json!({ "ok": false, "error": e }) }
}
#[tauri::command]
pub fn graph_now(w: WebviewWindow, ctx: C) { if is_status(&w) { ctx.wm.graph_now(); } }
/// Branches of one of the Work Manager's repos (looked up by the path the Settings page already lists).
#[tauri::command]
pub async fn repo_branches(w: WebviewWindow, path: String) -> Vec<String> { if is_status(&w) { crate::wm::repo_branches(&path) } else { vec![] } }
#[tauri::command]
pub fn work_manager_pollnow(w: WebviewWindow, ctx: C) { if is_status(&w) { ctx.wm.poll_now(); } }
#[tauri::command]
pub fn work_manager_companion(w: WebviewWindow, ctx: C, on: bool) { if is_status(&w) { ctx.set_power(on); } }
#[tauri::command]
pub fn work_manager_set(w: WebviewWindow, ctx: C, on: bool) { if is_status(&w) { ctx.wm.set_on(on); ctx.rebuild_tray(); } }
#[tauri::command]
pub fn work_manager_mode(w: WebviewWindow, ctx: C, mode: String) { if is_status(&w) { ctx.wm.set_mode(&mode); } }
#[tauri::command]
pub fn work_manager_act(w: WebviewWindow, ctx: C, number: Value, kind: String) { if is_status(&w) { ctx.wm.act(&number, &kind); } }
#[tauri::command]
pub fn work_manager_approve(w: WebviewWindow, ctx: C, number: Value, on: Option<bool>) { if is_status(&w) { ctx.wm.approve(&number, on != Some(false)); } }
#[tauri::command]
pub fn work_manager_answer(w: WebviewWindow, ctx: C, number: Value, text: String) -> bool { is_status(&w) && ctx.wm.answer(&number, &text) }

pub fn devops_url_ok(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.contains('@') || host.contains(':') { return false; }
    ["dev.azure.com", "visualstudio.com"].iter().any(|d| host == *d || host.ends_with(&format!(".{d}")))
}
#[tauri::command]
pub fn work_manager_open(w: WebviewWindow, ctx: C, url: String) -> bool {
    if !is_status(&w) || !devops_url_ok(&url) { return false; }
    ctx.app.opener().open_url(url, None::<&str>).is_ok()
}

pub fn copyable(t: &str) -> bool {
    let id = t.strip_prefix("claude --resume ").or_else(|| t.strip_prefix("copilot --resume=")).unwrap_or(t);
    let parts: Vec<&str> = id.split('-').collect();
    parts.len() == 5 && [8, 4, 4, 4, 12].iter().zip(&parts).all(|(n, p)| p.len() == *n && p.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}
#[tauri::command]
pub fn work_manager_copy(w: WebviewWindow, ctx: C, text: String) -> bool {
    is_status(&w) && copyable(&text) && ctx.app.clipboard().write_text(text).is_ok()
}

#[tauri::command]
pub fn ui_get(w: WebviewWindow, ctx: C) -> Value { if is_status_raw(&w) { ctx.ui_prefs() } else { Value::Null } }

#[tauri::command]
pub fn ui_set(w: WebviewWindow, ctx: C, key: String, value: Value) -> bool {
    if !is_status(&w) { return false; }
    let ok = match key.as_str() {
        "theme" => value.as_str().map_or(false, |v| crate::ctx::THEMES.contains(&v)),
        "view" => matches!(value.as_str(), Some("focus")) || (ctx.has_companion() && value.as_str() == Some("collage")),
        "service" => matches!(value.as_str(), Some("work")) || (ctx.has_companion() && value.as_str() == Some("music")) || (ctx.dev_mode() && value.as_str() == Some("code")),
        "position" => matches!(value.as_str(), Some("left" | "right")),
        "captureProof" => ctx.dev_mode() && value.is_boolean(),
        "workWidth" => value.as_f64().map_or(false, |v| v.fract() == 0.0 && (35.0..=65.0).contains(&v) && v % 5.0 == 0.0),
        _ => false,
    };
    if !ok { return false; }
    ctx.set_pref(&key, value);
    if key == "theme" { ctx.paint_windows(); }
    if key == "captureProof" { ctx.apply_capture_protection(); }
    true
}

fn pick_folder(app: &AppHandle, title: &str) -> Option<PathBuf> {
    app.dialog().file().set_title(title).blocking_pick_folder().and_then(|p| p.into_path().ok())
}
fn dir_name(p: &Path) -> String {
    wm::clean_name(p)
}

#[tauri::command]
pub async fn settings_folder(w: WebviewWindow, ctx: C<'_>, title: Option<String>) -> Result<Value, String> {
    if !is_settings(&w) { return Ok(Value::Null); }
    let t: String = title.unwrap_or_else(|| "Pick a folder".into()).chars().take(80).collect();
    Ok(pick_folder(&ctx.app, &t).map_or(Value::Null, |p| json!(p.to_string_lossy())))
}

#[tauri::command]
pub async fn services_pick(w: WebviewWindow, ctx: C<'_>) -> Result<Value, String> {
    if !is_settings(&w) { return Ok(Value::Null); }
    Ok(pick_folder(&ctx.app, "Pick the service folder (a git repo)").map_or(Value::Null, |d| json!({
        "path": d.to_string_lossy(), "name": dir_name(&d), "kind": wm::guess_kind(&d), "git": wm::is_git(&d.to_string_lossy()) })))
}

#[tauri::command]
pub async fn repos_scan(w: WebviewWindow, ctx: C<'_>) -> Result<Value, String> {
    if !is_settings(&w) { return Ok(Value::Null); }
    let Some(root) = pick_folder(&ctx.app, "Pick the folder that holds your repos") else { return Ok(Value::Null) };
    let repos: Vec<Value> = wm::find_repos(&root, 100).iter().map(|d| json!({ "name": dir_name(d), "path": d.to_string_lossy(), "kind": wm::guess_kind(d) })).collect();
    Ok(json!({ "folder": root.to_string_lossy(), "repos": repos }))
}

#[tauri::command]
pub fn services_save(w: WebviewWindow, ctx: C, rows: Value) -> Value {
    if !is_settings(&w) { return json!({ "ok": false, "error": NOPE }); }
    let r = ctx.wm.save_services(&wm::Wm::services_file(&ctx.wm_config.data_dir()), &rows);
    if r["ok"] == true { ctx.push_settings(); }
    r
}

fn events_path(ctx: &Ctx, configured: &str) -> String {
    if configured.is_empty() { ctx.wm_config.data_dir().join("events.jsonl").to_string_lossy().into_owned() } else { configured.to_string() }
}

#[tauri::command]
pub fn wm_save(w: WebviewWindow, ctx: C, values: Value) -> Value {
    if !is_settings(&w) { return json!({ "ok": false, "error": NOPE }); }
    let before = ctx.wm_config.read().to_string();
    if let Err(e) = ctx.wm_config.save(&values) { return json!({ "ok": false, "error": e }); }
    ctx.wm.set_dir(ctx.wm_config.data_dir());   // the dashboard now reads the Work Manager's new folder
    ctx.push_settings();
    let configured = ctx.config.lock().unwrap().events_file.clone();
    json!({ "ok": true, "changed": before != ctx.wm_config.read().to_string(), "restartApp": events_path(&ctx, &configured) != ctx.events_file })
}

/// Fetches the work item types the board has, for the "Work item types" picker.
#[tauri::command]
pub async fn wm_types_fetch(w: WebviewWindow, ctx: C<'_>) -> Result<Value, String> {
    if !is_settings(&w) { return Ok(json!({ "ok": false, "error": NOPE })); }
    let cfg = ctx.wm_config.read();
    let org = cfg["orgUrl"].as_str().unwrap_or("").to_string();
    let project = cfg["project"].as_str().unwrap_or("").to_string();
    let auth = cfg["auth"].as_str().unwrap_or("pat").to_string();
    let pat = ctx.wm.current_pat();
    let r = tauri::async_runtime::spawn_blocking(move || wm::fetch_types(&org, &project, &auth, pat.as_deref()))
        .await.map_err(|e| e.to_string())?;
    Ok(match r { Ok(types) => json!({ "ok": true, "types": types }), Err(e) => json!({ "ok": false, "error": e }) })
}

/// Fetches every state Azure DevOps has for the work item types given (or the saved ones, if none
/// are given yet -- used right after typing work item types but before saving them).
#[tauri::command]
pub async fn wm_states_fetch(w: WebviewWindow, ctx: C<'_>, types: Option<Vec<String>>) -> Result<Value, String> {
    if !is_settings(&w) { return Ok(json!({ "ok": false, "error": NOPE })); }
    let cfg = ctx.wm_config.read();
    let org = cfg["orgUrl"].as_str().unwrap_or("").to_string();
    let project = cfg["project"].as_str().unwrap_or("").to_string();
    let auth = cfg["auth"].as_str().unwrap_or("pat").to_string();
    let types = types.filter(|t| !t.is_empty()).unwrap_or_else(|| {
        cfg["workItemTypes"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect()
    });
    let pat = ctx.wm.current_pat();
    let r = tauri::async_runtime::spawn_blocking(move || wm::fetch_states(&org, &project, &auth, pat.as_deref(), &types))
        .await.map_err(|e| e.to_string())?;
    Ok(match r { Ok(states) => json!({ "ok": true, "states": states }), Err(e) => json!({ "ok": false, "error": e }) })
}

#[tauri::command]
pub async fn wm_pat(w: WebviewWindow, ctx: C<'_>, token: Option<String>) -> Result<Value, String> {
    if !is_settings(&w) { return Ok(json!({ "ok": false, "error": NOPE })); }
    let r = match token {
        None => ctx.wm.clear_pat(),
        Some(t) => {
            let cfg = ctx.wm_config.read();
            let (org, project) = (cfg["orgUrl"].as_str().unwrap_or("").to_string(), cfg["project"].as_str().unwrap_or("").to_string());
            let c2: Arc<Ctx> = ctx.inner().clone();
            tauri::async_runtime::spawn_blocking(move || c2.wm.set_pat(&t, &org, &project)).await.map_err(|e| e.to_string())?
        }
    };
    Ok(match r { Ok(()) => { ctx.push_settings(); json!({ "ok": true }) } Err(e) => json!({ "ok": false, "error": e }) })
}

async fn run(w: &WebviewWindow, ctx: &Arc<Ctx>, f: fn(&wm::Runner, &Path) -> Value) -> Result<Value, String> {
    if !is_settings(w) { return Ok(json!({ "ok": false, "message": NOPE })); }
    let (c2, dir) = (ctx.clone(), ctx.wm_config.data_dir());
    let r = tauri::async_runtime::spawn_blocking(move || f(&c2.runner, &dir)).await.map_err(|e| e.to_string())?;
    ctx.push_settings();
    Ok(r)
}
#[tauri::command]
pub async fn wm_start(w: WebviewWindow, ctx: C<'_>) -> Result<Value, String> { run(&w, &ctx, wm::Runner::start).await }
#[tauri::command]
pub async fn wm_stop(w: WebviewWindow, ctx: C<'_>) -> Result<Value, String> { run(&w, &ctx, wm::Runner::stop).await }
#[tauri::command]
pub async fn wm_restart(w: WebviewWindow, ctx: C<'_>) -> Result<Value, String> { run(&w, &ctx, wm::Runner::restart).await }

#[tauri::command]
pub fn az_login(w: WebviewWindow, ctx: C) -> bool { if is_settings(&w) { ctx.wm.az_login(); true } else { false } }
#[tauri::command]
pub async fn az_status(w: WebviewWindow, ctx: C<'_>) -> Result<Value, String> { Ok(if is_settings(&w) { ctx.wm.az_status() } else { Value::Null }) }

#[tauri::command]
pub async fn settings_get(w: WebviewWindow, ctx: C<'_>) -> Result<Value, String> {
    if !is_settings(&w) { return Ok(Value::Null); }
    let d = details(&ctx);
    let svc_file = wm::Wm::services_file(&ctx.wm_config.data_dir());
    let (public, file) = { let c = ctx.config.lock().unwrap(); (c.public(), c.file.to_string_lossy().into_owned()) };
    Ok(json!({
        "config": public, "configFile": file, "prefs": ctx.prefs(),
        "workManager": d,
        "music": { "tracks": ctx.music.tracks(), "state": ctx.music_state.lock().unwrap().clone() },
        "wmRun": { "program": ctx.runner.program_label(), "running": ctx.runner.running(&ctx.wm_config.data_dir()) },
        "wmConfig": { "values": ctx.wm_config.read(), "missing": ctx.wm_config.missing(ctx.wm.cached_pat_set()), "patSet": ctx.wm.cached_pat_set() == Some(true),
            "file": ctx.wm_config.file.to_string_lossy(), "dataDir": ctx.wm_config.data_dir().to_string_lossy(), "eventsFile": ctx.events_file },
        "devMode": ctx.dev_mode(), "adminMode": ctx.is_admin(), "role": ctx.role(), "devConfigured": crate::unlock::configured(),
        "update": { "current": crate::update::CURRENT, "available": ctx.update.lock().unwrap().clone() },
        "services": { "linked": true, "file": svc_file.to_string_lossy(), "note": d["servicesNote"], "rows": ctx.wm.service_rows(&svc_file) },
    }))
}

pub fn apply_hotkey(app: &AppHandle, old: &str, new: &str) -> Result<(), String> {
    if old == new { return Ok(()); }
    let gs = app.global_shortcut();
    if !old.is_empty() { let _ = gs.unregister(old); }
    let reg = |key: &str| -> Result<(), String> {
        if key.is_empty() { return Ok(()); }
        gs.on_shortcut(key, |app, _s, ev| {
            if ev.state == ShortcutState::Pressed { if let Some(c) = app.try_state::<Arc<Ctx>>() { c.set_power(!c.is_on()); } }
        }).map_err(|e| e.to_string())
    };
    if reg(new).is_err() {
        let _ = reg(old);
        return Err(format!("Hotkey {new} is not valid or is already taken"));
    }
    Ok(())
}

#[tauri::command]
pub fn settings_save(w: WebviewWindow, ctx: C, c: Value) -> Value {
    if !is_settings(&w) { return json!({ "ok": false, "error": NOPE }); }
    let go = || -> Result<Value, String> {
        let (cur, next) = { let cfg = ctx.config.lock().unwrap(); let n = cfg.validate(&c)?; (cfg.clone(), n) };
        apply_hotkey(&ctx.app, &cur.hotkey, &next.hotkey)?;
        next.save()?;
        let mut restart = vec![];
        if cur.port != next.port { restart.push("port"); }
        if cur.events_file != next.events_file { restart.push("eventsFile"); }
        *ctx.config.lock().unwrap() = next;
        ctx.send("config", ctx.prefs());
        ctx.rebuild_tray();
        Ok(json!({ "ok": true, "restart": restart }))
    };
    go().unwrap_or_else(|e| json!({ "ok": false, "error": e }))
}

#[tauri::command]
pub fn settings_pref(w: WebviewWindow, ctx: C, key: String, value: Value) -> bool {
    if !is_settings(&w) { return false; }
    let ok = match key.as_str() {
        "size" => value.as_f64().map_or(false, |v| [0.7, 1.0, 1.35].iter().any(|s| (s - v).abs() < 1e-9)),
        "roam" => matches!(value.as_str(), Some("floor" | "anywhere" | "follow" | "stay")),
        "volume" => volume_ok(&value).is_some(),
        _ => false,
    };
    if ok { ctx.set_pref(&key, value); }
    ok
}

const WORK_FILES: [&str; 14] = ["summary.txt", "queue_state.json", "loop_state.json", "loop.pid", "claude.lock", "offline.flag", "mode.txt",
    "poll_minutes.txt", "poll_now", "events.jsonl", "services.json", "work-manager.log", "start.err", "approve"];

/// Deletes the app's settings, playlist, companions and saved token (and, if asked, the Work Manager's queue and logs), then quits.
/// The native confirmation is asked here, so a page cannot skip it.
#[tauri::command]
pub async fn app_data_delete(w: WebviewWindow, ctx: C<'_>, work_data: bool) -> Result<Value, String> {
    if !is_settings(&w) || !ctx.dev_mode() { return Ok(json!({ "ok": false, "error": NOPE })); }
    let dir = crate::user_dir();
    if !matches!(dir.file_name().and_then(|n| n.to_str()), Some("Mimi" | "WorkManagement")) { return Ok(json!({ "ok": false, "error": "Unexpected data folder; nothing was deleted." })); }
    let data = ctx.wm_config.data_dir();
    let mut what = format!("This permanently deletes the app's settings, playlist, companion models and saved Azure DevOps token ({}).", dir.display());
    if work_data { what.push_str(&format!("

It also deletes the Work Manager's queue, run log and flags in {}.", data.display())); }
    what.push_str("

The app will then close. Delete everything?");
    let yes = ctx.app.dialog().message(what).title("Delete Work Management data").kind(MessageDialogKind::Warning).buttons(MessageDialogButtons::YesNo).blocking_show();
    if !yes { return Ok(json!({ "ok": false, "cancelled": true })); }
    let r = ctx.runner.stop(&data);
    if r["ok"] != true { return Ok(json!({ "ok": false, "error": r["message"] })); }
    let mut failed: Vec<String> = vec![];
    if let Err(e) = ctx.wm.clear_pat() { failed.push(e); }
    if work_data {
        for f in WORK_FILES { let p = data.join(f); if p.is_dir() { let _ = std::fs::remove_dir_all(&p); } else if p.exists() { let _ = std::fs::remove_file(&p); } }
    }
    if dir.exists() { if let Err(e) = std::fs::remove_dir_all(&dir) { failed.push(format!("{}: {e}", dir.display())); } }
    if !failed.is_empty() { return Ok(json!({ "ok": false, "error": format!("Some data could not be deleted: {}", failed.join("; ")) })); }
    std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_millis(600)); std::process::exit(0); });
    Ok(json!({ "ok": true }))
}

/// Asks GitHub for a newer release. `tell`: say so once (the pet speaks) when a version is new to the user.
pub fn look_for_update(ctx: &Ctx, tell: bool) -> Result<Option<Value>, String> {
    let found = crate::update::check()?;
    *ctx.update.lock().unwrap() = found.clone();
    ctx.rebuild_tray();
    ctx.push_settings();
    if let (true, Some(u)) = (tell, &found) {
        let v = u["version"].as_str().unwrap_or("").to_string();
        let seen = ctx.store.lock().unwrap().str("updateTold").map(str::to_string);
        if seen.as_deref() != Some(v.as_str()) {
            ctx.store.lock().unwrap().set("updateTold", json!(v));
            if ctx.config.lock().unwrap().companion_updates {
                ctx.on_alert(json!({ "status": "Update", "type": "Work Management", "summary": format!("Version {v} is available. Open Settings, General to install it.") }));
            }
        }
    }
    Ok(found)
}

#[tauri::command]
pub async fn update_check(w: WebviewWindow, ctx: C<'_>) -> Result<Value, String> {
    if !is_settings(&w) { return Ok(json!({ "ok": false, "error": NOPE })); }
    Ok(match look_for_update(&ctx, false) {
        Ok(u) => json!({ "ok": true, "current": crate::update::CURRENT, "update": u }),
        Err(e) => json!({ "ok": false, "error": e }),
    })
}

/// Downloads the newer installer, checks its checksum, runs it and quits so it can replace the files.
#[tauri::command]
pub async fn update_install(w: WebviewWindow, ctx: C<'_>) -> Result<Value, String> {
    if !is_settings(&w) { return Ok(json!({ "ok": false, "error": NOPE })); }
    let Some(u) = ctx.update.lock().unwrap().clone() else { return Ok(json!({ "ok": false, "error": "No update is waiting. Check for updates first." })) };
    let (v, tag) = (u["version"].as_str().unwrap_or("").to_string(), u["tag"].as_str().unwrap_or("").to_string());
    let yes = ctx.app.dialog().message(format!("Install Work Management {v} now? The app will close and restart. Your settings and data are kept.")).title("Update Work Management")
        .kind(MessageDialogKind::Info).buttons(MessageDialogButtons::YesNo).blocking_show();
    if !yes { return Ok(json!({ "ok": false, "cancelled": true })); }
    let exe = match crate::update::fetch_installer(&tag) { Ok(p) => p, Err(e) => return Ok(json!({ "ok": false, "error": e })) };
    // The background Work Manager (work-manager.exe) is a separate program that would keep its own file locked and make the
    // silent installer skip it, so it is stopped first (the app restarts it). Not while a card is running: that waits.
    let stopped = ctx.runner.stop(&ctx.wm_config.data_dir());
    if stopped["ok"] != true { return Ok(json!({ "ok": false, "error": format!("{} The update was not installed; try again then.", stopped["message"].as_str().unwrap_or("The Work Manager is busy.")) })); }
    if let Err(e) = crate::update::run_installer(&exe) { return Ok(json!({ "ok": false, "error": e })); }
    std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_millis(400)); std::process::exit(0); });
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub fn music_get(w: WebviewWindow, ctx: C) -> Value {
    if !is_status(&w) || !ctx.has_companion() { return Value::Null; }
    let key_set = !ctx.config.lock().unwrap().youtube_api_key.is_empty() || !youtube_env_key().is_empty();
    let volume = ctx.store.lock().unwrap().num("volume").unwrap_or(0.7);
    json!({ "tracks": ctx.music.tracks(), "state": ctx.music_state.lock().unwrap().clone(), "volume": volume, "youtubeSet": key_set })
}
#[tauri::command]
pub fn music_setvolume(w: WebviewWindow, ctx: C, v: Value) { if is_status(&w) && ctx.has_companion() { if let Some(v) = volume_ok(&v) { ctx.set_pref("volume", json!(v)); } } }
#[tauri::command]
pub fn music_languages(w: WebviewWindow, ctx: C) -> Value { if is_status(&w) && ctx.has_companion() { crate::music::Music::languages() } else { json!([]) } }

#[tauri::command]
pub async fn music_search(w: WebviewWindow, ctx: C<'_>, source: String, query: String, language: Option<String>) -> Result<Value, String> {
    if !is_status(&w) || !ctx.has_companion() { return Ok(json!({ "ok": false, "error": NOPE })); }
    let key = { let k = ctx.config.lock().unwrap().youtube_api_key.clone(); if k.is_empty() { youtube_env_key() } else { k } };
    let r = ctx.music.search(&source, &query, language.as_deref().unwrap_or(""), &key);
    Ok(match r {
        Ok((tracks, cached)) => json!({ "ok": true, "cached": cached, "results": ctx.music.remember(&tracks) }),
        Err(e) => json!({ "ok": false, "error": e }),
    })
}

#[tauri::command]
pub fn music_add(w: WebviewWindow, ctx: C, rid: String, play: Option<bool>) -> Value {
    if !is_status(&w) || !ctx.has_companion() { return json!({ "ok": false, "error": NOPE }); }
    let Some(t): Option<Track> = ctx.music.recall(&rid) else { return json!({ "ok": false, "error": "That result expired. Search again." }) };
    match ctx.music.add(&t) {
        Ok(id) => {
            ctx.send_music_list();
            if play == Some(true) { ctx.music_command("play-id", Some(id)); } else if ctx.music.count() == 1 { ctx.music_command("play", None); }
            json!({ "ok": true, "id": id })
        }
        Err(e) => json!({ "ok": false, "error": e }),
    }
}
#[tauri::command]
pub fn music_remove(w: WebviewWindow, ctx: C, id: Value) { if is_status(&w) && ctx.has_companion() { if let Some(i) = id.as_i64().or_else(|| id.as_f64().map(|f| f as i64)) { ctx.music.remove(i); ctx.send_music_list(); } } }
#[tauri::command]
pub fn music_clear(w: WebviewWindow, ctx: C) { if is_status(&w) && ctx.has_companion() { ctx.music.clear(); ctx.send_music_list(); } }
#[tauri::command]
pub fn music_play(w: WebviewWindow, ctx: C, id: Value) { if is_status(&w) && ctx.has_companion() { if let Some(i) = id.as_i64().or_else(|| id.as_f64().map(|f| f as i64)) { ctx.music_command("play-id", Some(i)); } } }
#[tauri::command]
pub fn music_cmd(w: WebviewWindow, ctx: C, action: String) { if is_status(&w) && ctx.has_companion() && ["toggle", "prev", "next"].contains(&action.as_str()) { ctx.music_command(&action, None); } }

const SIGN_IN_NEEDS_DEV: &str = "Only the developer can do that.";

/// Who is signed in, and (for the developer only) the name of the user account.
fn session_json(ctx: &Ctx) -> Value {
    let role = ctx.role();
    let mut v = json!({ "role": role, "configured": crate::unlock::configured(), "hasUser": crate::unlock::user_exists(&crate::user_dir()) });
    if role == "dev" { v["userName"] = json!(crate::unlock::user_name(&crate::user_dir())); }
    v
}

#[tauri::command]
pub fn session_get(w: WebviewWindow, ctx: C) -> Value { if is_status_raw(&w) { session_json(&ctx) } else { Value::Null } }

/// One sign-in for all three groups. The check happens here, never in the page.
#[tauri::command]
pub fn sign_in(w: WebviewWindow, ctx: C, id: String, password: String) -> Value {
    if !is_status_raw(&w) { return json!({ "ok": false, "error": NOPE }); }
    if !online() { return json!({ "ok": false, "error": OFFLINE }); }
    let role = match crate::unlock::sign_in(&crate::user_dir(), &id, &password) {
        Ok(role) => role,
        Err(e) => return json!({ "ok": false, "error": e }),
    };
    match role {
        crate::unlock::Role::Dev => { ctx.set_user_in(false); ctx.set_admin_mode(false); ctx.set_dev_mode(true); }
        crate::unlock::Role::Admin => { ctx.set_user_in(false); ctx.set_dev_mode(false); ctx.set_admin_mode(true); }
        crate::unlock::Role::User => { ctx.set_dev_mode(false); ctx.set_admin_mode(false); ctx.set_user_in(true); }
    }
    json!({ "ok": true, "session": session_json(&ctx) })
}

/// First run only: the person creates the one user account and is signed in with it.
#[tauri::command]
pub fn create_account(w: WebviewWindow, ctx: C, name: String, password: String) -> Value {
    if !is_status_raw(&w) || crate::unlock::signed_in() { return json!({ "ok": false, "error": NOPE }); }
    if !online() { return json!({ "ok": false, "error": OFFLINE }); }
    if let Err(e) = crate::unlock::create_account(&crate::user_dir(), &name, &password) { return json!({ "ok": false, "error": e }); }
    ctx.set_user_in(true);
    json!({ "ok": true, "session": session_json(&ctx) })
}

#[tauri::command]
pub fn sign_out(w: WebviewWindow, ctx: C) -> Value {
    if !is_status(&w) { return json!({ "ok": false, "error": NOPE }); }
    ctx.set_dev_mode(false); ctx.set_admin_mode(false); ctx.set_user_in(false);
    crate::unlock::clear_session(&crate::user_dir());
    json!({ "ok": true, "session": session_json(&ctx) })
}

/// The developer sets the name and password of the one user account (creating it, or replacing the password).
#[tauri::command]
pub fn user_save(w: WebviewWindow, ctx: C, name: String, password: String) -> Value {
    if !is_status(&w) || !ctx.dev_mode() { return json!({ "ok": false, "error": SIGN_IN_NEEDS_DEV }); }
    match crate::unlock::save_user(&crate::user_dir(), &name, &password) {
        Ok(()) => json!({ "ok": true, "session": session_json(&ctx) }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

/* ===================== the self-lock screen: shown instead of everything else while locked ===================== */

const OFFLINE: &str = "No internet connection. Connect to the internet to sign in.";
static NET: Mutex<Option<(std::time::Instant, bool)>> = Mutex::new(None);

/// Whether this computer is on the internet, read from Windows' own network status (the one behind the taskbar's
/// "No internet" icon). Nothing is sent and nothing is waited for: it answers at once. Wi-Fi or a LAN with no
/// internet counts as offline. Only if Windows cannot say does it try a quick connection to a public server.
fn probe_online() -> bool {
    use windows_sys::Win32::Networking::WinSock::{NL_NETWORK_CONNECTIVITY_HINT, NetworkConnectivityLevelHintInternetAccess};
    let mut hint: NL_NETWORK_CONNECTIVITY_HINT = unsafe { std::mem::zeroed() };
    // 0 = success. Levels: 0 unknown, 1 none, 2 local network only, 3 internet, 4 internet behind a sign-in page or limit.
    if unsafe { windows_sys::Win32::NetworkManagement::IpHelper::GetNetworkConnectivityHint(&mut hint) } == 0 && hint.ConnectivityLevel != 0 {
        return hint.ConnectivityLevel >= NetworkConnectivityLevelHintInternetAccess;
    }
    use std::net::{SocketAddr, TcpStream};
    let addr: SocketAddr = ([1, 1, 1, 1], 443).into();
    TcpStream::connect_timeout(&addr, Duration::from_millis(1000)).is_ok()
}
/// The result of the last check when it is under 10 seconds old, otherwise a fresh check.
fn online() -> bool {
    if let Some((at, ok)) = *NET.lock().unwrap() { if at.elapsed() < Duration::from_secs(10) { return ok; } }
    let ok = probe_online();
    *NET.lock().unwrap() = Some((std::time::Instant::now(), ok));
    ok
}

/// Reachable even while locked and signed out: the sign-in screen asks this before it offers sign-in.
#[tauri::command]
pub async fn net_online(w: WebviewWindow) -> bool {
    if w.label() != "status" { return true; }
    tauri::async_runtime::spawn_blocking(|| { *NET.lock().unwrap() = None; online() }).await.unwrap_or(false)
}

/// Reachable even while locked (and even signed out): what the lock screen needs to draw itself.
#[tauri::command]
pub fn lock_status(w: WebviewWindow) -> Value {
    if w.label() != "status" { return Value::Null; }
    match crate::sentinel::status() {
        Some((reason, code)) => json!({ "locked": true, "reason": reason, "code": code }),
        None => json!({ "locked": false }),
    }
}

/// The key the person was given unlocks only the one machine it was computed for.
#[tauri::command]
pub fn lock_unlock(w: WebviewWindow, key: String) -> Value {
    if w.label() != "status" { return json!({ "ok": false, "error": NOPE }); }
    match crate::sentinel::try_unlock(&key) {
        Ok(()) => json!({ "ok": true }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

/// Developer or Admin bypass: the ID and password are checked again here (a session isn't possible
/// while locked), and only then is this machine's unlock key computed and handed back.
///
/// A "virtual machine detected" lock is weaker evidence than a debugger or a changed program (plenty of
/// legitimate corporate and remote-desktop setups are VMs), so it skips the computed key entirely: any
/// of the three sign-ins (Developer, Admin or the person's own account) clears it immediately here, the
/// same session it would start normally. Every other reason is unchanged: only the computed key, from a
/// Developer or Admin who typed their own credentials, unlocks it.
#[tauri::command]
pub fn lock_dev_generate(w: WebviewWindow, ctx: C, id: String, password: String) -> Value {
    if w.label() != "status" { return json!({ "ok": false, "error": NOPE }); }
    let Some((reason, _)) = crate::sentinel::status() else { return json!({ "ok": false, "error": "This computer isn't locked." }); };
    if reason == crate::sentinel::VM_REASON {
        let role = match crate::unlock::sign_in(&crate::user_dir(), &id, &password) {
            Ok(role) => role,
            Err(e) => return json!({ "ok": false, "error": e }),
        };
        match role {
            crate::unlock::Role::Dev => { ctx.set_user_in(false); ctx.set_admin_mode(false); ctx.set_dev_mode(true); }
            crate::unlock::Role::Admin => { ctx.set_user_in(false); ctx.set_dev_mode(false); ctx.set_admin_mode(true); }
            crate::unlock::Role::User => { ctx.set_dev_mode(false); ctx.set_admin_mode(false); ctx.set_user_in(true); }
        }
        crate::sentinel::force_clear();
        return json!({ "ok": true, "cleared": true });
    }
    if !crate::unlock::verify_privileged(&id, &password) { return json!({ "ok": false, "error": "Wrong ID or password." }); }
    match crate::sentinel::dev_unlock_key() {
        Some(key) => json!({ "ok": true, "key": key }),
        None => json!({ "ok": false, "error": "This computer isn't locked." }),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn music_failures_are_cleaned() {
        let b = super::clean_blocked(&serde_json::json!({ "3": 101, "x": 5, "4": 99999, "5": "no" }));
        assert_eq!(b, serde_json::json!({ "3": 101 }));
        assert!(super::clean_last_error(&serde_json::json!({ "id": 3, "code": 150, "title": "A" }))["code"] == 150);
        assert!(super::clean_last_error(&serde_json::json!({ "id": "x" })).is_null());
    }
    use super::*;
    #[test]
    fn only_devops_https_links() {
        assert!(devops_url_ok("https://dev.azure.com/acme/P/_workitems/edit/5"));
        assert!(devops_url_ok("https://acme.visualstudio.com/P"));
        assert!(!devops_url_ok("http://dev.azure.com/x"));
        assert!(!devops_url_ok("https://dev.azure.com.evil.com/x"));
        assert!(!devops_url_ok("https://evil.com/dev.azure.com"));
        assert!(!devops_url_ok("https://dev.azure.com@evil.com/"));
        assert!(!devops_url_ok("file:///c:/windows"));
    }
    #[test]
    fn clipboard_only_takes_session_ids() {
        let id = "0123abcd-4567-89ab-cdef-0123456789ab";
        assert!(copyable(id) && copyable(&format!("claude --resume {id}")) && copyable(&format!("copilot --resume={id}")));
        assert!(!copyable("rm -rf /") && !copyable(&format!("{id}; calc")) && !copyable("0123ABCD-4567-89ab-cdef-0123456789ab"));
    }
}

/// Programmer tab (Developer only): the questions, the toolchains found on this computer, and the progress so far.
#[tauri::command]
pub async fn code_info(w: WebviewWindow, ctx: C<'_>) -> Result<Value, String> {
    if !is_status(&w) || !ctx.dev_mode() { return Ok(Value::Null); }
    let c = ctx.inner().clone();
    tauri::async_runtime::spawn_blocking(move || crate::code::info(&c)).await.map_err(|e| e.to_string())
}

/// Compiles and runs the learner's program against one question's fixed tests (off the UI thread: it can take a while).
#[tauri::command]
pub async fn code_run(w: WebviewWindow, ctx: C<'_>, id: String, lang: String, code: String) -> Result<Value, String> {
    if !is_status(&w) || !ctx.dev_mode() { return Ok(json!({ "ok": false, "error": NOPE })); }
    let c = ctx.inner().clone();
    let root = crate::user_dir().join("code-run");
    tauri::async_runtime::spawn_blocking(move || crate::code::run(&c, &root, &id, &lang, &code)).await.map_err(|e| e.to_string())
}
