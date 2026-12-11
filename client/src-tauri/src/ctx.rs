use crate::config::Config;
use crate::music::Music;
use crate::store::Store;
use crate::wm::{Runner, Wm, WmConfig};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{TrayIcon, TrayIconBuilder, TrayIconEvent, MouseButton, MouseButtonState};
use tauri::{AppHandle, Emitter, Manager};

pub const THEMES: [&str; 4] = ["graphite", "arctic", "forest", "plum"];
pub const THEME_BG: [(u8, u8, u8); 4] = [(0x10, 0x17, 0x19), (0xee, 0xf3, 0xf5), (0x10, 0x1a, 0x15), (0x17, 0x13, 0x1f)];

pub struct Ctx {
    pub app: AppHandle,
    pub store: Mutex<Store>,
    pub config: Mutex<Config>,
    pub music: Music,
    pub music_state: Mutex<Value>,
    pub update: Mutex<Option<Value>>,
    pub wm: Wm,
    pub wm_config: WmConfig,
    pub runner: Runner,
    pub events_file: String,
    pub ready: AtomicBool,
    pub tray: Mutex<Option<TrayIcon>>,
}

impl Ctx {
    pub fn send(&self, channel: &str, payload: Value) {
        if self.ready.load(Ordering::Relaxed) { let _ = self.app.emit_to("main", channel, payload); }
    }
    pub fn push_settings(&self) { let _ = self.app.emit_to("status", "changed", ()); }
    pub fn push_status(&self) { let _ = self.app.emit_to("status", "refresh", ()); }
    pub fn push_ui(&self) {
        let p = self.ui_prefs();
        let _ = self.app.emit_to("status", "ui", p.clone());
    }

    pub fn ui_prefs(&self) -> Value {
        let s = self.store.lock().unwrap();
        let theme = s.str("theme").filter(|t| THEMES.contains(t)).unwrap_or("graphite");
        let w = s.num("workWidth").filter(|w| w.fract() == 0.0 && (35.0..=65.0).contains(w)).unwrap_or(55.0);
        let dev = self.dev_mode();
        let proof = s.state.get("captureProof").and_then(Value::as_bool).unwrap_or(true);
        let admin = self.is_admin();
        let companion = self.has_companion();
        json!({ "theme": theme, "devMode": dev, "adminMode": admin, "captureProof": proof, "role": self.role(), "view": if companion && s.str("view") == Some("collage") { "collage" } else { "focus" },
            "service": match s.str("service") { Some("music") if companion => "music", Some("code") if dev => "code", _ => "work" },
            "position": if s.str("position") == Some("right") { "right" } else { "left" }, "workWidth": w })
    }
    /// Screenshot and screen-share proof: on unless the developer switched it off (Settings, Developer mode).
    pub fn capture_proof(&self) -> bool {
        self.store.lock().unwrap().state.get("captureProof").and_then(Value::as_bool).unwrap_or(true)
    }
    /// Hides every window of the app (and so the companion) from screenshots and screen sharing.
    pub fn apply_capture_protection(&self) {
        let on = self.capture_proof();
        for (_, w) in self.app.webview_windows() { let _ = w.set_content_protected(on); }
    }
    pub fn theme_color(&self) -> tauri::window::Color {
        let t = self.ui_prefs()["theme"].as_str().unwrap_or("graphite").to_string();
        let (r, g, b) = THEME_BG[THEMES.iter().position(|x| *x == t).unwrap_or(0)];
        tauri::window::Color(r, g, b, 255)
    }
    /// The "WM" logo in the current theme's colours (used for the tray and the window).
    fn logo(&self) -> Option<tauri::image::Image<'static>> {
        let t = self.ui_prefs()["theme"].as_str().unwrap_or("graphite").to_string();
        let bytes: &[u8] = match t.as_str() {
            "arctic" => include_bytes!("../../assets/wm-arctic.png"),
            "forest" => include_bytes!("../../assets/wm-forest.png"),
            "plum" => include_bytes!("../../assets/wm-plum.png"),
            _ => include_bytes!("../../assets/wm-graphite.png"),
        };
        tauri::image::Image::from_bytes(bytes).ok()
    }
    pub fn paint_windows(&self) {
        let c = self.theme_color();
        let logo = self.logo();
        for label in ["status"] {
            if let Some(w) = self.app.get_webview_window(label) {
                let _ = w.set_background_color(Some(c));
                if let Some(i) = logo.clone() { let _ = w.set_icon(i); }
            }
        }
        if let (Some(t), Some(i)) = (self.tray.lock().unwrap().as_ref(), logo) { let _ = t.set_icon(Some(i)); }
    }

    pub fn prefs(&self) -> Value {
        let (name, port, music_on, cards_on, updates_on, chat_on) = {
            let c = self.config.lock().unwrap();
            (c.name.clone(), c.port, c.companion_music, c.companion_cards, c.companion_updates, c.companion_chat)
        };
        let s = self.store.lock().unwrap();
        json!({ "name": name, "size": s.state.get("size").cloned().unwrap_or(json!(1)), "roam": s.str("roam").unwrap_or("floor"),
            "volume": s.num("volume").unwrap_or(0.7), "theme": s.str("theme").filter(|t| THEMES.contains(t)).unwrap_or("graphite"), "port": port,
            "musicEnabled": music_on, "cardsEnabled": cards_on, "updatesEnabled": updates_on, "chatEnabled": chat_on })
    }

    /// Developer mode: Music and the Companion are available only while this is true.
    pub fn dev_mode(&self) -> bool {
        crate::unlock::configured() && crate::unlock::session() == Some(crate::unlock::Role::Dev)
    }

    /// Admin mode: Music and the Companion, like Developer, and can unlock this computer (sentinel.rs).
    /// Unlike Developer it never sees the one user account's settings or "Delete app data".
    pub fn is_admin(&self) -> bool {
        crate::unlock::admin_configured() && crate::unlock::session() == Some(crate::unlock::Role::Admin)
    }

    /// Music and the Companion are available to Developer and Admin alike.
    pub fn has_companion(&self) -> bool { self.dev_mode() || self.is_admin() }

    /// "dev", "admin", "user" or "none": who is signed in. The page only ever shows what this says.
    pub fn role(&self) -> &'static str {
        match crate::unlock::session() {
            Some(crate::unlock::Role::Dev) if self.dev_mode() => "dev",
            Some(crate::unlock::Role::Admin) if self.is_admin() => "admin",
            Some(_) => "user",
            None => "none",
        }
    }

    pub fn set_user_in(&self, signed_in: bool) {
        crate::unlock::set_session(if signed_in { Some(crate::unlock::Role::User) } else { None });
        self.after_role_change();
    }

    /// Admin gets Music and the Companion, same as Developer; see has_companion().
    pub fn set_admin_mode(&self, enabled: bool) {
        crate::unlock::set_session(if enabled { Some(crate::unlock::Role::Admin) } else { None });
        self.after_role_change();
    }

    pub fn set_dev_mode(&self, enabled: bool) {
        crate::unlock::set_session(if enabled { Some(crate::unlock::Role::Dev) } else { None });
        self.after_role_change();
    }

    /// Shows or hides the Companion/Music window to match whoever is signed in now
    /// (checked fresh, not from the `enabled` flag of whichever setter just ran, so the three
    /// setters above can be called in any order without fighting over the end state).
    fn after_role_change(&self) {
        if self.has_companion() {
            let on = self.store.lock().unwrap().on();
            self.set_power(on);
        } else {
            let _ = self.app.emit_to("main", "music", json!({ "action": "pause", "id": null }));
            if let Some(w) = self.app.get_webview_window("main") { crate::hide_window(&w); }
            if let Some(w) = self.app.get_webview_window("companions") { let _ = w.close(); }
        }
        self.rebuild_tray();
        self.push_settings();
        self.push_ui();
        self.push_status();
    }

    pub fn is_on(&self) -> bool { self.has_companion() && self.store.lock().unwrap().on() }

    pub fn status_json(&self) -> Value {
        json!({ "on": self.is_on(), "unread": self.store.lock().unwrap().pending().len(), "music": self.music_state.lock().unwrap().clone() })
    }

    pub fn flush(&self) {
        if !self.ready.load(Ordering::Relaxed) || !self.is_on() { return; }
        let pending = self.store.lock().unwrap().pending();
        for a in pending { self.send("alert", a); }
    }

    pub fn set_power(&self, on: bool) {
        if !self.has_companion() {   // the desktop companion is Developer/Admin only; keep it hidden
            if let Some(w) = self.app.get_webview_window("main") { crate::hide_window(&w); }
            self.rebuild_tray();
            return;
        }
        {
            let mut s = self.store.lock().unwrap();
            s.state.insert("on".into(), json!(on));
            s.save();
        }
        if let Some(w) = self.app.get_webview_window("main") {
            if on {
                crate::show_inactive(&w);
                let _ = w.set_ignore_cursor_events(true);
                self.send("power", json!(true));
                self.flush();
            } else {
                self.send("power", json!(false));
                let _ = w.set_ignore_cursor_events(true);
                crate::hide_window(&w);
            }
        }
        self.rebuild_tray();
    }

    pub fn on_alert(&self, alert: Value) {
        let stored = self.store.lock().unwrap().add(alert);
        if self.is_on() { self.send("alert", stored); }
    }

    pub fn command(&self, c: &str) {
        if !self.is_on() { self.set_power(true); }
        self.send("command", json!(c));
    }

    pub fn set_pref(&self, key: &str, value: Value) {
        self.store.lock().unwrap().set(key, value);
        self.send("config", self.prefs());
        self.rebuild_tray();
        self.push_settings();
        self.push_ui();
    }

    pub fn music_command(&self, action: &str, id: Option<i64>) {
        if !self.has_companion() { return; }
        if !self.is_on() {
            if !["play", "toggle", "play-id"].contains(&action) { return; }
            self.set_power(true);
        }
        self.send("music", json!({ "action": action, "id": id }));
    }
    pub fn send_music_list(&self) {
        if !self.has_companion() { return; }
        self.send("music-list", self.music.tracks());
        self.push_settings();
        self.push_status();
    }

    pub fn build_menu(&self) -> tauri::Result<Menu<tauri::Wry>> {
        let app = &self.app;
        let (on, roam, size) = { let s = self.store.lock().unwrap(); (s.on(), s.str("roam").unwrap_or("floor").to_string(), s.num("size").unwrap_or(1.0)) };
        let playing = self.music_state.lock().unwrap()["playing"] == true;
        let item = |id: &str, label: &str| MenuItem::with_id(app, id, label, true, None::<&str>);
        let sep = || PredefinedMenuItem::separator(app);
        let menu = Menu::new(app)?;
        let dev = self.has_companion();
        if dev { menu.append(&item("power", if on { "Turn off" } else { "Turn on" })?)?; }
        menu.append(&item("wm_open", "Work Management…")?)?;
        let (label, checked, enabled) = self.wm.menu_label();
        menu.append(&CheckMenuItem::with_id(app, "wm_toggle", label, enabled, checked, None::<&str>)?)?;
        menu.append(&sep()?)?;
        if !dev {
            if let Some(u) = self.update.lock().unwrap().as_ref() {
                menu.append(&item("update", &format!("Update to v{}…", u["version"].as_str().unwrap_or("")))?)?;
            }
            menu.append(&item("quit", "Quit")?)?;
            return Ok(menu);
        }
        menu.append(&item("ball", "Throw a ball")?)?;
        menu.append(&item("cookie", "Give a cookie")?)?;
        menu.append(&item("dance", "Dance")?)?;
        let music = Submenu::with_id(app, "music", "YouTube", true)?;
        music.append(&item("m_toggle", if playing { "Pause" } else { "Play" })?)?;
        music.append(&item("m_prev", "Previous")?)?;
        music.append(&item("m_next", "Next")?)?;
        music.append(&sep()?)?;
        music.append(&item("m_find", "Find music…")?)?;
        music.append(&item("m_player", "Show player")?)?;
        music.append(&item("m_clear", "Clear playlist")?)?;
        menu.append(&music)?;
        menu.append(&item("sleep", "Nap")?)?;
        menu.append(&item("companions", "Companions…")?)?;
        menu.append(&sep()?)?;
        let movement = Submenu::with_id(app, "movement", "Movement", true)?;
        for (id, label) in [("floor", "Walk along the bottom"), ("anywhere", "Roam the whole screen"), ("follow", "Follow my mouse"), ("stay", "Stay put")] {
            movement.append(&CheckMenuItem::with_id(app, format!("roam:{id}"), label, true, roam == id, None::<&str>)?)?;
        }
        menu.append(&movement)?;
        let sizes = Submenu::with_id(app, "size", "Size", true)?;
        for (v, label) in [(0.7, "Small"), (1.0, "Medium"), (1.35, "Large")] {
            sizes.append(&CheckMenuItem::with_id(app, format!("size:{v}"), label, true, (size - v).abs() < 1e-6, None::<&str>)?)?;
        }
        menu.append(&sizes)?;
        menu.append(&sep()?)?;
        if let Some(u) = self.update.lock().unwrap().as_ref() {
            menu.append(&item("update", &format!("Update to v{}…", u["version"].as_str().unwrap_or("")))?)?;
        }
        menu.append(&item("quit", "Quit")?)?;
        Ok(menu)
    }

    pub fn rebuild_tray(&self) {
        let Ok(menu) = self.build_menu() else { return };
        let name = self.config.lock().unwrap().name.clone();
        let tip = if self.has_companion() { format!("{name} ({})", if self.is_on() { "on" } else { "off" }) } else { "Work Management".to_string() };
        if let Some(t) = self.tray.lock().unwrap().as_ref() { let _ = t.set_menu(Some(menu)); let _ = t.set_tooltip(Some(tip)); }
    }

    pub fn create_tray(self: &Arc<Self>) -> tauri::Result<()> {
        let me = self.clone();
        let tray = TrayIconBuilder::with_id("workmgmt")
            .icon(self.logo().ok_or_else(|| tauri::Error::AssetNotFound("logo".into()))?)
            .menu(&self.build_menu()?)
            .show_menu_on_left_click(false)
            .on_tray_icon_event(move |_t, ev| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                    if me.has_companion() { me.set_power(!me.is_on()); } else { crate::cmds::open_status(&me); }
                }
            })
            .build(&self.app)?;
        *self.tray.lock().unwrap() = Some(tray);
        self.rebuild_tray();
        Ok(())
    }

    pub fn menu_event(self: &Arc<Self>, id: &str) {
        if !self.has_companion() && !matches!(id, "wm_open" | "wm_toggle" | "update" | "quit") { return; }
        match id {
            "power" => self.set_power(!self.is_on()),
            "wm_open" => crate::cmds::open_status(self),
            "wm_toggle" => { let on = self.wm.state()["on"] == true; self.wm.set_on(!on); self.rebuild_tray(); self.push_status(); }
            "ball" | "cookie" | "dance" | "sleep" => self.command(id),
            "m_toggle" => self.music_command("toggle", None),
            "m_prev" => self.music_command("prev", None),
            "m_next" => self.music_command("next", None),
            "m_find" => crate::cmds::show_music(self),
            "m_player" => self.command("player"),
            "m_clear" => { self.music.clear(); self.send_music_list(); }
            "companions" => crate::open_companions(&self.app),
            "update" => crate::cmds::open_settings(self, Some("general")),
            "quit" => self.app.exit(0),
            other => {
                if let Some(r) = other.strip_prefix("roam:") { self.set_pref("roam", json!(r)); }
                else if let Some(s) = other.strip_prefix("size:") { if let Ok(v) = s.parse::<f64>() { self.set_pref("size", json!(v)); } }
            }
        }
    }
}
