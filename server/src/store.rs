//! The Work Manager's only storage: the summary file (`summary.txt`). No database.
//!
//! Layout of the file:
//!
//! ```text
//! ######## MIMI DATA (...) ########
//! log_month: 2026-12
//! next_id: 3
//! acked: 1,2
//! [card]
//! id: 1
//! number: 501
//! title: Fix login
//! ...
//! [/card]
//! ######## END MIMI DATA ########
//!
//! === Run started: 2026-12-07 10:00:00 ===
//! Card1: ...                          <- the human-readable run log, appended to
//! ```
//!
//! Every change is one locked read-modify-write that replaces the file atomically, so the Mimi CLI and the running loop
//! can both use it. A file with no data block (an old summary.txt) is read as an empty queue plus its log.
use crate::queue::CardRow;
use anyhow::{bail, Result};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const BEGIN: &str = "######## MIMI DATA (managed automatically by the Work Manager; do not edit while Mimi is running) ########";
const END: &str = "######## END MIMI DATA ########";

#[derive(Default, Clone, PartialEq)]
pub struct Data {
    pub next_id: i64,
    pub acked: BTreeSet<i64>,
    pub cards: Vec<CardRow>,
}

#[derive(Default, Clone)]
pub struct Doc {
    pub log_month: String,
    pub data: Data,
    pub log: String,
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r")
}

fn unesc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            o.push(c);
            continue;
        }
        match it.next() {
            Some('n') => o.push('\n'),
            Some('r') => o.push('\r'),
            Some(x) => o.push(x),
            None => o.push('\\'),
        }
    }
    o
}

fn card_pairs(c: &CardRow) -> Vec<(&'static str, Option<String>)> {
    let s = |v: &str| Some(v.to_string());
    vec![
        ("id", Some(c.id.to_string())),
        ("number", Some(c.number.to_string())),
        ("revision", Some(c.revision.to_string())),
        ("type", s(&c.ty)),
        ("title", s(&c.title)),
        ("description", s(&c.description)),
        ("acceptance", s(&c.acceptance)),
        ("environment", c.environment.clone()),
        ("assigned_at", s(&c.assigned_at)),
        ("state", s(&c.state)),
        ("branch", c.branch.clone()),
        ("base_branch", c.base_branch.clone()),
        ("repo", c.repo.clone()),
        ("session_id", c.session_id.clone()),
        ("reason", c.reason.clone()),
        ("summary", c.summary.clone()),
        ("enqueued_at", s(&c.enqueued_at)),
        ("updated_at", s(&c.updated_at)),
        ("approved", Some((c.approved as i64).to_string())),
        ("ado_state", s(&c.ado_state)),
        ("needs", s(&c.needs)),
        ("links", s(&c.links)),
        ("output", s(&c.output)),
        ("phase", s(&c.phase)),
        ("run_at", s(&c.run_at)),
        ("answer", s(&c.answer)),
    ]
}

fn card_from(m: &HashMap<String, String>) -> Option<CardRow> {
    let g = |k: &str| m.get(k).cloned();
    let s = |k: &str| m.get(k).cloned().unwrap_or_default();
    Some(CardRow {
        id: g("id")?.parse().ok()?,
        number: g("number")?.parse().ok()?,
        revision: g("revision")?.parse().ok()?,
        ty: s("type"),
        title: s("title"),
        description: s("description"),
        acceptance: s("acceptance"),
        environment: g("environment"),
        assigned_at: s("assigned_at"),
        state: s("state"),
        branch: g("branch"),
        base_branch: g("base_branch"),
        repo: g("repo"),
        session_id: g("session_id"),
        reason: g("reason"),
        summary: g("summary"),
        enqueued_at: s("enqueued_at"),
        updated_at: s("updated_at"),
        approved: s("approved") == "1",
        ado_state: s("ado_state"),
        needs: s("needs"),
        links: s("links"),
        output: s("output"),
        phase: s("phase"),
        run_at: s("run_at"),
        answer: s("answer"),
    })
}

impl Doc {
    pub fn parse(text: &str) -> Doc {
        let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
        let Some(end) = text.find(END) else {
            return Doc { log: text, data: Data { next_id: 1, ..Default::default() }, ..Default::default() }; // old summary.txt: all log, no queue yet
        };
        let head = &text[..end];
        let mut log = text[end + END.len()..].to_string();
        if log.starts_with('\n') {
            log.remove(0);
        }
        if log.starts_with('\n') {
            log.remove(0); // the single blank separator line
        }
        let mut doc = Doc { log, ..Default::default() };
        let mut cur: Option<HashMap<String, String>> = None;
        for line in head.lines() {
            match line {
                "[card]" => cur = Some(HashMap::new()),
                "[/card]" => {
                    if let Some(c) = cur.take().as_ref().and_then(card_from) {
                        doc.data.cards.push(c);
                    }
                }
                _ => {
                    let Some((k, v)) = line.split_once(':') else { continue };
                    let v = unesc(v.strip_prefix(' ').unwrap_or(v));
                    match cur.as_mut() {
                        Some(m) => {
                            m.insert(k.to_string(), v);
                        }
                        None => match k {
                            "log_month" => doc.log_month = v,
                            "next_id" => doc.data.next_id = v.parse().unwrap_or(0),
                            "acked" => doc.data.acked = v.split(',').filter_map(|x| x.trim().parse().ok()).collect(),
                            _ => {}
                        },
                    }
                }
            }
        }
        let max_id = doc.data.cards.iter().map(|c| c.id).max().unwrap_or(0);
        doc.data.next_id = doc.data.next_id.max(max_id + 1).max(1);
        doc
    }

    pub fn render(&self) -> String {
        let mut o = String::new();
        o.push_str(BEGIN);
        o.push('\n');
        o.push_str(&format!("log_month: {}\nnext_id: {}\n", self.log_month, self.data.next_id));
        let acked: Vec<String> = self.data.acked.iter().map(|i| i.to_string()).collect();
        o.push_str(&format!("acked: {}\n", acked.join(",")));
        for c in &self.data.cards {
            o.push_str("[card]\n");
            for (k, v) in card_pairs(c) {
                if let Some(v) = v {
                    o.push_str(&format!("{k}: {}\n", esc(&v)));
                }
            }
            o.push_str("[/card]\n");
        }
        o.push_str(END);
        o.push_str("\n\n");
        o.push_str(&self.log);
        o
    }
}

// ------------------------------------------------------------------- locking
struct LockGuard(PathBuf);

impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn lock(path: &Path) -> Result<LockGuard> {
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    let lock = PathBuf::from(name);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match fs::OpenOptions::new().write(true).create_new(true).open(&lock) {
            Ok(_) => return Ok(LockGuard(lock)),
            Err(_) => {
                let age = fs::metadata(&lock).and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok());
                if age.map_or(false, |a| a > Duration::from_secs(60)) {
                    let _ = fs::remove_file(&lock); // stale lock from a crash
                } else if Instant::now() > deadline {
                    bail!("summary file lock busy: {}", lock.display());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

// ----------------------------------------------------------------- read/write
/// Reads the file without locking: writers replace it atomically, so a reader always sees a whole file.
pub fn read(path: &Path) -> Result<Doc> {
    Ok(match fs::read(path) {
        Ok(b) => Doc::parse(&String::from_utf8_lossy(&b)),
        Err(_) => Doc { data: Data { next_id: 1, ..Default::default() }, ..Default::default() },
    })
}

/// One locked read-modify-write. The file is only rewritten when `f` changed something.
pub fn update<R>(path: &Path, f: impl FnOnce(&mut Doc) -> Result<R>) -> Result<R> {
    if let Some(p) = path.parent() {
        let _ = fs::create_dir_all(p);
    }
    let _guard = lock(path)?;
    let mut doc = read(path)?;
    let before = doc.render();
    let out = f(&mut doc)?;
    let after = doc.render();
    if after != before {
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        {
            use std::io::Write;
            let mut file = fs::File::create(&tmp)?;
            file.write_all(after.as_bytes())?;
            file.sync_all()?;
        }
        crate::util::replace_with_retry(&tmp, path)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_keeps_cards_log_and_odd_text() {
        let mut d = Doc { log_month: "2026-12".into(), log: "=== Run started ===\nCard1:\n  Type: Bug\n\n".into(), ..Default::default() };
        d.data.next_id = 3;
        d.data.acked.insert(2);
        d.data.cards.push(CardRow {
            id: 1, number: 501, revision: 2, ty: "Bug".into(), title: "a: b\\c".into(), description: "line1\nline2\r\nend".into(),
            state: "Queued".into(), environment: None, branch: Some(String::new()), approved: true, ..Default::default()
        });
        let back = Doc::parse(&d.render());
        assert!(back.data == d.data, "cards survive a round trip");
        assert_eq!(back.log, d.log);
        assert_eq!(back.log_month, "2026-12");
        assert_eq!(back.data.cards[0].environment, None);
        assert_eq!(back.data.cards[0].branch.as_deref(), Some(""));
    }

    #[test]
    fn old_summary_file_is_all_log() {
        let d = Doc::parse("=== Run started: x ===\nCard1:\n");
        assert!(d.data.cards.is_empty());
        assert_eq!(d.data.next_id, 1);
        assert!(d.log.starts_with("=== Run started"));
    }
}
