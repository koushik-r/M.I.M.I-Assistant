#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod brain;
mod cmds;
mod code;
mod companions;
mod config;
mod ctx;
mod music;
mod server;
mod store;
mod unlock;
mod devcreds;
mod admincreds;
mod pepper;
mod integrity_hash;
mod sentinel;
mod update;
mod watch;
mod wm;

use companions::{Item, Library, Store as Companions};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl, WebviewWindowBuilder};

struct App {
    store: Companions,
    lock: Mutex<()>,   // one library change at a time
}

#[derive(Serialize, Clone)]
struct Companion {
    id: Option<String>,
    name: String,
    scale: f64,
    #[serde(rename = "offsetY")]
    offset_y: f64,
    meta: Option<Item>,
}

#[derive(Serialize, Clone)]
struct LibraryView {
    active: String,
    items: Vec<Item>,
}

pub(crate) fn user_dir() -> PathBuf {
    wm::app_folder(&std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(".")))
}

fn dev_on(app: &AppHandle) -> bool { app.try_state::<Arc<ctx::Ctx>>().map_or(false, |c| c.has_companion()) }

fn view(lib: &Library) -> LibraryView { LibraryView { active: lib.active.clone(), items: lib.items.clone() } }

fn announce(app: &AppHandle, lib: &Library) {
    let c = match lib.items.iter().find(|i| i.id == lib.active) {
        Some(i) => Companion { id: Some(i.id.clone()), name: i.name.clone(), scale: i.scale, offset_y: i.offset_y, meta: Some(i.clone()) },
        None => Companion { id: None, name: "Mimi".into(), scale: 1.0, offset_y: 0.0, meta: None },
    };
    let _ = app.emit("companion", c);
    let _ = app.emit("companions-changed", view(lib));
}

pub(crate) fn announce_current(app: &AppHandle) {
    let st = app.state::<Arc<App>>();
    announce(app, &st.store.load());
}

pub(crate) fn hide_window(w: &tauri::WebviewWindow) {
    #[cfg(windows)]
    if let Ok(h) = w.hwnd() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
        unsafe { ShowWindow(h.0 as _, SW_HIDE) };
    }
    let _ = w.hide();
}

pub(crate) fn show_inactive(w: &tauri::WebviewWindow) {
    #[cfg(windows)]
    if let Ok(h) = w.hwnd() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};
        unsafe { ShowWindow(h.0 as _, SW_SHOWNOACTIVATE) };
        return;
    }
    let _ = w.show();
}

#[cfg(windows)]
fn work_area() -> (i32, i32, i32, i32) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWORKAREA};
    let mut r = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
    unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut _ as *mut _, 0) };
    (r.left, r.top, r.right - r.left, r.bottom - r.top)
}
#[cfg(not(windows))]
fn work_area() -> (i32, i32, i32, i32) { (0, 0, 1920, 1040) }

#[cfg(windows)]
fn cursor_and_idle() -> Option<(i32, i32, f64)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT { x: 0, y: 0 };
    let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        if GetCursorPos(&mut p) == 0 { return None; }
        let idle = if GetLastInputInfo(&mut li) != 0 { GetTickCount().wrapping_sub(li.dwTime) as f64 / 1000.0 } else { 0.0 };
        Some((p.x, p.y, idle))
    }
}
#[cfg(not(windows))]
fn cursor_and_idle() -> Option<(i32, i32, f64)> { None }

pub(crate) fn fit_overlay(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let (x, y, cw, ch) = work_area();
        let _ = w.set_position(PhysicalPosition::new(x, y));
        let _ = w.set_size(PhysicalSize::new(cw as u32, ch as u32));
    }
}

#[tauri::command]
fn companions_list(app: AppHandle, st: State<Arc<App>>) -> LibraryView { if !dev_on(&app) { return LibraryView { active: String::new(), items: vec![] }; } view(&st.store.load()) }

#[tauri::command]
fn companion_import(app: AppHandle, st: State<Arc<App>>, request: Request) -> Result<Item, String> {
    if !dev_on(&app) { return Err("not allowed".into()); }
    let InvokeBody::Raw(bytes) = request.body() else { return Err("No file received".into()) };
    let name = request.headers().get("x-file-name").and_then(|v| v.to_str().ok()).map(|s| s.to_string()).unwrap_or_default();
    let _g = st.lock.lock().map_err(|_| "busy".to_string())?;
    let item = st.store.add(&name, bytes)?;
    announce(&app, &st.store.load());
    Ok(item)
}

#[tauri::command]
fn companion_select(app: AppHandle, st: State<Arc<App>>, id: Option<String>) -> Result<LibraryView, String> {
    if !dev_on(&app) { return Err("not allowed".into()); }
    let _g = st.lock.lock().map_err(|_| "busy".to_string())?;
    let lib = st.store.select(id.as_deref())?;
    announce(&app, &lib);
    Ok(view(&lib))
}

#[tauri::command]
fn companion_remove(app: AppHandle, st: State<Arc<App>>, id: String) -> Result<LibraryView, String> {
    if !dev_on(&app) { return Err("not allowed".into()); }
    let _g = st.lock.lock().map_err(|_| "busy".to_string())?;
    let lib = st.store.remove(&id)?;
    announce(&app, &lib);
    Ok(view(&lib))
}

#[tauri::command]
fn companion_tune(app: AppHandle, st: State<Arc<App>>, id: String, scale: f64, offset_y: f64) -> Result<LibraryView, String> {
    if !dev_on(&app) { return Err("not allowed".into()); }
    let _g = st.lock.lock().map_err(|_| "busy".to_string())?;
    let lib = st.store.tune(&id, scale, offset_y)?;
    announce(&app, &lib);
    Ok(view(&lib))
}

#[tauri::command]
fn companion_read(app: AppHandle, st: State<Arc<App>>, id: String) -> Result<Response, String> { if !dev_on(&app) { return Err("not allowed".into()); } st.store.read(&id).map(Response::new) }

pub(crate) fn open_companions(app: &AppHandle) {
    if !dev_on(app) { return; }
    if let Some(w) = app.get_webview_window("companions") { let _ = w.show(); let _ = w.set_focus(); return; }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {   // not on the main thread: building a window from a menu handler can deadlock
        let _ = WebviewWindowBuilder::new(&app, "companions", WebviewUrl::App("companions.html".into()))
            .title("Companions").inner_size(520.0, 640.0).resizable(true)
            .content_protected(app.try_state::<Arc<ctx::Ctx>>().map_or(true, |c| c.capture_proof())).build();
    });
}

#[tauri::command]
fn companions_window(app: AppHandle) { open_companions(&app); }

fn main() {
    let state = Arc::new(App { store: Companions::new(&user_dir()), lock: Mutex::new(()) });
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(c) = app.try_state::<Arc<ctx::Ctx>>() { if c.dev_mode() { c.set_power(true); } else { cmds::open_status(c.inner()); } }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(state)
        .on_menu_event(|app, ev| {
            if let Some(c) = app.try_state::<Arc<ctx::Ctx>>() { let c = c.inner().clone(); c.menu_event(ev.id().as_ref()); }
        })
        .invoke_handler(tauri::generate_handler![
            companions_list, companion_import, companion_select, companion_remove, companion_tune, companion_read, companions_window,
            cmds::ready, cmds::ask, cmds::set_interactive, cmds::focus_overlay, cmds::menu, cmds::read, cmds::music_list, cmds::music_state,
            cmds::music_volume, cmds::settings_open, cmds::settings_close, cmds::settings_get, cmds::settings_save, cmds::settings_pref,
            cmds::settings_folder, cmds::services_pick, cmds::services_save, cmds::repos_scan, cmds::wm_save, cmds::wm_pat, cmds::wm_states_fetch, cmds::wm_types_fetch, cmds::wm_start,
            cmds::wm_stop, cmds::wm_restart, cmds::az_login, cmds::az_status, cmds::ui_get, cmds::ui_set, cmds::work_manager_get,
            cmds::graph_get, cmds::graph_save, cmds::graph_now, cmds::repo_branches, cmds::work_manager_pollminutes, cmds::work_manager_idleminutes, cmds::work_manager_pollnow, cmds::work_manager_companion, cmds::work_manager_open,
            cmds::work_manager_set, cmds::work_manager_mode, cmds::work_manager_copy, cmds::work_manager_act, cmds::work_manager_approve,
            cmds::work_manager_answer, cmds::music_get, cmds::yt_view, cmds::yt_status, cmds::yt_close, cmds::music_setvolume, cmds::music_languages, cmds::music_search, cmds::music_add,
            cmds::session_get, cmds::sign_in, cmds::create_account, cmds::sign_out, cmds::user_save, cmds::app_data_delete, cmds::update_check, cmds::update_install, cmds::music_remove, cmds::music_clear, cmds::music_play, cmds::music_cmd,
            cmds::net_online, cmds::lock_status, cmds::lock_unlock, cmds::lock_dev_generate, cmds::code_info, cmds::code_run,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let dir = user_dir();
            let config = config::Config::load(&dir);
            let mut store = store::Store::open(dir.join("state.json"));
            match config.start_state.as_str() { "on" => { store.state.insert("on".into(), serde_json::json!(true)); } "off" => { store.state.insert("on".into(), serde_json::json!(false)); } _ => {} }
            let wm_config = wm::WmConfig::new(&dir);
            sentinel::init(wm_config.data_dir());
            let events_file = if config.events_file.is_empty() || wm::in_git_repo(std::path::Path::new(&config.events_file)) { wm_config.data_dir().join("events.jsonl").to_string_lossy().into_owned() } else { config.events_file.clone() };
            let (port, hotkey, auto_start) = (config.port, config.hotkey.clone(), true);   // the Work Manager always starts with the app (no setting)
            let ctx = Arc::new(ctx::Ctx {
                app: handle.clone(), music: music::Music::new(&dir, store.state.get("music")), store: Mutex::new(store),
                config: Mutex::new(config), music_state: Mutex::new(serde_json::json!({ "playing": false, "title": "", "count": 0 })),
                update: Mutex::new(None), wm: wm::Wm::new(wm_config.data_dir()), wm_config, runner: wm::Runner::new(app.path().resource_dir().ok(), dir.clone()),
                events_file: events_file.clone(), ready: std::sync::atomic::AtomicBool::new(false), tray: Mutex::new(None),
            });
            app.manage(ctx.clone());
            // Every start asks for the sign-in again (after the internet check), so no earlier sign-in is restored.
            unlock::clear_session(&dir);
            ctx.create_tray()?;
            ctx.apply_capture_protection();   // the always-on-top companion window already exists; the others are built protected
            cmds::open_status(&ctx);   // the window opens at every start, and its first screen is the sign-in
            if !hotkey.is_empty() { if let Err(e) = cmds::apply_hotkey(&handle, "", &hotkey) { eprintln!("{e}"); } }
            server::start(ctx.clone(), port);
            watch::start(ctx.clone(), events_file);
            { let c = ctx.clone(); std::thread::spawn(move || {
                c.wm.pat_status();
                c.push_settings();
                let data = c.wm_config.data_dir();
                if auto_start && !sentinel::locked() && c.wm_config.missing(c.wm.cached_pat_set()).is_empty() && !c.runner.running(&data) { c.runner.start(&data); c.push_settings(); }
            }); }
            let resource_dir = app.path().resource_dir().ok();
            { let c = ctx.clone(); let resource_dir = resource_dir.clone(); std::thread::spawn(move || {
                // Checked once at startup, then again every so often; once locked there is nothing left to check.
                loop {
                    if sentinel::locked() { break; }
                    if sentinel::sweep(c.runner.source.as_deref(), resource_dir.as_deref()).is_some() {
                        let d = c.wm_config.data_dir();
                        if c.runner.running(&d) { c.runner.stop(&d); }
                        c.push_status();
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_secs(25));
                }
            }); }
            { let c = ctx.clone(); std::thread::spawn(move || loop { std::thread::sleep(std::time::Duration::from_secs(15)); c.rebuild_tray(); }); }
            { let c = ctx.clone(); std::thread::spawn(move || {
                let mut area = work_area();
                loop {
                    let on = c.is_on();
                    std::thread::sleep(std::time::Duration::from_millis(if on { 50 } else { 400 }));
                    let now = work_area();
                    if now != area { area = now; fit_overlay(&c.app); }
                    if !on { continue; }
                    let Some((x, y, idle)) = cursor_and_idle() else { continue };
                    c.send("cursor", serde_json::json!({ "x": x - area.0, "y": y - area.1, "idle": idle }));
                }
            }); }
            { let c = ctx.clone(); std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(30));
                loop {
                    if c.config.lock().unwrap().check_updates { let _ = cmds::look_for_update(&c, true); }
                    std::thread::sleep(std::time::Duration::from_secs(12 * 3600));
                }
            }); }
            if !dir.join("work-manager.json").exists() { cmds::open_settings(&ctx, Some("workManager")); }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Work Management failed to start");
}
