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
    pub fn push_settings(&self) { let _ = self.app.emit_to("settings", "changed", ()); }
    pub fn push_status(&self) { let _ = self.app.emit_to("status", "refresh", ()); }
    pub fn push_ui(&self) {
        let p = self.ui_prefs();
        let _ = self.app.emit_to("status", "ui", p.clone());
        let _ = self.app.emit_to("settings", "ui", p);
    }

    pub fn ui_prefs(&self) -> Value {
        let s = self.store.lock().unwrap();
        let theme = s.str("theme").filter(|t| THEMES.contains(t)).unwrap_or("graphite");
        let w = s.num("workWidth").filter(|w| w.fract() == 0.0 && (35.0..=65.0).contains(w)).unwrap_or(55.0);
        json!({ "theme": theme, "view": if s.str("view") == Some("collage") { "collage" } else { "focus" },
            "service": if s.str("service") == Some("music") { "music" } else { "work" },
            "position": if s.str("position") == Some("right") { "right" } else { "left" }, "workWidth": w })
    }
    pub fn theme_color(&self) -> tauri::window::Color {
        let t = self.ui_prefs()["theme"].as_str().unwrap_or("graphite").to_string();
        let (r, g, b) = THEME_BG[THEMES.iter().position(|x| *x == t).unwrap_or(0)];
        tauri::window::Color(r, g, b, 255)
    }
    pub fn paint_windows(&self) {
        let c = self.theme_color();
        for label in ["status", "settings"] { if let Some(w) = self.app.get_webview_window(label) { let _ = w.set_background_color(Some(c)); } }
    }

    pub fn prefs(&self) -> Value {
        let (name, port) = { let c = self.config.lock().unwrap(); (c.name.clone(), c.port) };
        let s = self.store.lock().unwrap();
        json!({ "name": name, "size": s.state.get("size").cloned().unwrap_or(json!(1)), "roam": s.str("roam").unwrap_or("floor"),
            "volume": s.num("volume").unwrap_or(0.7), "theme": s.str("theme").filter(|t| THEMES.contains(t)).unwrap_or("graphite"), "port": port })
    }

    pub fn is_on(&self) -> bool { self.store.lock().unwrap().on() }

    pub fn status_json(&self) -> Value {
        json!({ "on": self.is_on(), "unread": self.store.lock().unwrap().pending().len(), "music": self.music_state.lock().unwrap().clone() })
    }

    pub fn flush(&self) {
        if !self.ready.load(Ordering::Relaxed) || !self.is_on() { return; }
        let pending = self.store.lock().unwrap().pending();
        for a in pending { self.send("alert", a); }
    }

    pub fn set_power(&self, on: bool) {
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
                let _ = w.hide();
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
        if !self.is_on() {
            if !["play", "toggle", "play-id"].contains(&action) { return; }
            self.set_power(true);
        }
        self.send("music", json!({ "action": action, "id": id }));
    }
    pub fn send_music_list(&self) {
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
        menu.append(&item("power", if on { "Turn off" } else { "Turn on" })?)?;
        menu.append(&item("wm_open", "Work Manager…")?)?;
        let (label, checked, enabled) = self.wm.menu_label();
        menu.append(&CheckMenuItem::with_id(app, "wm_toggle", label, enabled, checked, None::<&str>)?)?;
        menu.append(&sep()?)?;
        menu.append(&item("ball", "Throw a ball")?)?;
        menu.append(&item("cookie", "Give a cookie")?)?;
        menu.append(&item("dance", "Dance")?)?;
        let music = Submenu::with_id(app, "music", "Music", true)?;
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
        let tip = format!("{name} ({})", if self.is_on() { "on" } else { "off" });
        if let Some(t) = self.tray.lock().unwrap().as_ref() { let _ = t.set_menu(Some(menu)); let _ = t.set_tooltip(Some(tip)); }
    }

    pub fn create_tray(self: &Arc<Self>) -> tauri::Result<()> {
        let me = self.clone();
        let tray = TrayIconBuilder::with_id("mimi")
            .icon(tauri::image::Image::from_bytes(include_bytes!("../../assets/tray.png"))?)
            .menu(&self.build_menu()?)
            .show_menu_on_left_click(false)
            .on_tray_icon_event(move |_t, ev| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev { me.set_power(!me.is_on()); }
            })
            .build(&self.app)?;
        *self.tray.lock().unwrap() = Some(tray);
        self.rebuild_tray();
        Ok(())
    }

    pub fn menu_event(self: &Arc<Self>, id: &str) {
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
