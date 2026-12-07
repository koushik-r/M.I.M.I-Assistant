//! Append-only event file (JSON lines) that the read-only companion watches.
use crate::config::Config;
use serde_json::{json, Map, Value};
use std::io::Write;

pub fn emit(cfg: &Config, kind: &str, data: Vec<(&str, Value)>) {
    let mut rec = Map::new();
    rec.insert("ts".into(), json!(crate::util::now_iso()));
    rec.insert("kind".into(), json!(kind));
    for (k, v) in data {
        rec.insert(k.into(), v);
    }
    let line = serde_json::to_string(&Value::Object(rec)).unwrap_or_default();
    let p = std::path::Path::new(&cfg.companion_watch_file);
    // the companion is optional; never let it affect the queue
    if let Some(parent) = p.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = f.write_all(format!("{line}\n").as_bytes());
    }
    crate::snapshot::write_snapshot(cfg); // keep the companion's read-only queue view current
}

fn status_label(state: &str) -> &str {
    match state {
        "NeedsInput" => "Needs your input",
        other => other,
    }
}

/// One result line. Carries both the Work Manager's own fields (kind/number/state) and the fields the
/// Mimi companion reads (status/type/card/environment/branch/summary).
pub fn emit_result(cfg: &Config, number: i64, ty: &str, state: &str, branch: Option<&str>, summary: &str, environment: &str) {
    emit(cfg, "result", vec![
        ("number", json!(number)),
        ("state", json!(state)),
        ("status", json!(status_label(state))),
        ("type", json!(ty)),
        ("card", json!(number.to_string())),
        ("environment", json!(environment)),
        ("branch", json!(branch)),
        ("summary", json!(crate::util::head_chars(summary, 300))),
    ]);
}
