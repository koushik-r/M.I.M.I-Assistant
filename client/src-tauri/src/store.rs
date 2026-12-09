use serde_json::{json, Map, Value};
use std::fs;
use std::path::PathBuf;

pub struct Store {
    path: PathBuf,
    pub state: Map<String, Value>,
}

impl Store {
    pub fn open(path: PathBuf) -> Store {
        let mut state = match json!({ "on": false, "size": 1, "roam": "floor", "unread": [], "nextId": 1 }) { Value::Object(m) => m, _ => Map::new() };
        if let Ok(Value::Object(m)) = fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).ok_or(()) {
            for (k, v) in m { state.insert(k, v); }
        }
        state.insert("on".into(), json!(false));   // the companion overlay never reopens on its own at app start; it must be turned on again this run
        Store { path, state }
    }

    pub fn save(&self) {
        let tmp = self.path.with_extension("json.tmp");
        if let Some(p) = self.path.parent() { let _ = fs::create_dir_all(p); }
        if fs::write(&tmp, Value::Object(self.state.clone()).to_string()).is_ok() { let _ = fs::rename(&tmp, &self.path); }
    }

    pub fn on(&self) -> bool { self.state.get("on").and_then(Value::as_bool).unwrap_or(false) }
    pub fn str(&self, key: &str) -> Option<&str> { self.state.get(key).and_then(Value::as_str) }
    pub fn num(&self, key: &str) -> Option<f64> { self.state.get(key).and_then(Value::as_f64) }

    pub fn set(&mut self, key: &str, value: Value) {
        self.state.insert(key.to_string(), value);
        self.save();
    }

    pub fn add(&mut self, alert: Value) -> Value {
        let id = self.state.get("nextId").and_then(Value::as_i64).unwrap_or(1);
        self.state.insert("nextId".into(), json!(id + 1));
        let mut item = alert;
        if let Value::Object(m) = &mut item { m.insert("id".into(), json!(id)); }
        let mut list = self.pending();
        list.push(item.clone());
        let skip = list.len().saturating_sub(100);
        self.state.insert("unread".into(), Value::Array(list.into_iter().skip(skip).collect()));
        self.save();
        item
    }

    pub fn pending(&self) -> Vec<Value> { self.state.get("unread").and_then(Value::as_array).cloned().unwrap_or_default() }

    pub fn mark_read(&mut self) {
        self.state.insert("unread".into(), json!([]));
        self.save();
    }
}
