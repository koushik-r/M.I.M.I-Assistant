use crate::store;
use anyhow::Result;
use chrono::Local;
use std::fs;
use std::path::{Path, PathBuf};

fn status_text(s: &str) -> &str {
    match s { "NeedsInput" => "Needs your input", "Done" => "Completed", other => other }
}

pub struct SummaryWriter {
    path: PathBuf,
    n: u32,
    pub last_label: String,
}

impl SummaryWriter {
    pub fn new(path: &str) -> Self {
        let path = PathBuf::from(path);
        if let Some(p) = path.parent() {
            let _ = fs::create_dir_all(p);
        }
        SummaryWriter { path, n: 0, last_label: String::new() }
    }

    fn archive(path: &Path, month: &str, log: &str) {
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let dir = path.parent().unwrap_or_else(|| Path::new("."));
        let mut arch = dir.join(format!("{stem}-{month}{ext}"));
        let mut i = 1;
        while arch.exists() {
            i += 1;
            arch = dir.join(format!("{stem}-{month}-{i}{ext}"));
        }
        let _ = fs::write(arch, log);
    }

    fn append(&self, text: &str) -> Result<()> {
        store::update(&self.path, |doc| {
            let cur = Local::now().format("%Y-%m").to_string();
            if doc.log_month.is_empty() {
                doc.log_month = cur;
            } else if doc.log_month != cur {
                if !doc.log.trim().is_empty() {
                    Self::archive(&self.path, &doc.log_month, &doc.log);
                }
                doc.log.clear();
                doc.log_month = cur;
            }
            doc.log.push_str(text);
            Ok(())
        })
    }

    fn ts() -> String {
        Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
    }

    /// One line in the log for something you did to a card (Start, Stop, Remove), so the file shows what happened and when.
    pub fn action(&self, number: i64, what: &str) {
        let _ = self.append(&format!("[{}] Card {number}: {what}
", Self::ts()));
    }

    pub fn run_started(&mut self) {
        self.n = 0;
        let _ = self.append(&format!("=== Run started: {} ===\n", Self::ts()));
    }

    pub fn run_ended(&mut self) {
        let _ = self.append(&format!("=== Run ended: {} ===\n\n", Self::ts()));
    }

    pub fn card(&mut self, ty: &str, number: i64, raised_in: &str, branch: &str, status: &str, summary: &str, worked_on_uat: bool) {
        self.n += 1;
        self.last_label = format!("Card{}", self.n);
        let raised = if worked_on_uat { format!("{raised_in} (worked on UAT branch)") } else { raised_in.to_string() };
        let block = Self::block(&self.last_label, ty, number, &raised, branch, status_text(status), summary);
        let _ = self.append(&block);
    }

    pub fn not_started(&mut self, ty: &str, number: i64, raised_in: &str, halted_at: &str) {
        self.n += 1;
        let block = Self::block(&format!("Card{}", self.n), ty, number, raised_in, "-", &format!("Not started (queue halted at {halted_at})"), "-");
        let _ = self.append(&block);
    }

    fn block(label: &str, ty: &str, number: i64, raised: &str, branch: &str, status: &str, summary: &str) -> String {
        let summary = summary.split_whitespace().collect::<Vec<_>>().join(" ");
        let summary = if summary.is_empty() { "-".to_string() } else { summary };
        let branch = if branch.is_empty() { "-" } else { branch };
        format!("{label}:\n  Type: {ty}\n  Number: {number}\n  Raised in: {raised}\n  Branch: {branch}\n  Status: {status}\n  Summary: {summary}\n\n")
    }
}
