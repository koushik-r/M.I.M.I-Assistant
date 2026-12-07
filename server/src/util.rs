//! Shared helpers: time, atomic writes, run lock, logging and child-process capture.
use anyhow::Result;
use std::fs;
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub fn now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S+00:00").to_string()
}

pub fn epoch_secs() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn tail_chars(s: &str, n: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    if c.len() <= n { s.to_string() } else { c[c.len() - n..].iter().collect() }
}

pub fn head_chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Write via a temp file and rename, so a reader never sees a half-written file.
pub fn atomic_write(path: &Path, data: &str) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, data)?;
    replace_with_retry(&tmp, path)
}

pub fn replace_with_retry(src: &Path, dst: &Path) -> std::io::Result<()> {
    let mut last = None;
    for _ in 0..20 {
        match fs::rename(src, dst) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    Err(last.unwrap())
}

// ---------------------------------------------------------------- pid / lock
#[cfg(windows)]
pub fn pid_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h as usize == 0 {
            return false;
        }
        let mut code: u32 = 0;
        GetExitCodeProcess(h, &mut code);
        CloseHandle(h);
        code == 259 // STILL_ACTIVE
    }
}

#[cfg(unix)]
pub fn pid_alive(pid: u32) -> bool {
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

/// Single-run lock: exclusive creation is atomic, the owner PID is stored so a dead owner is detected.
pub struct RunLock {
    pub path: PathBuf,
    held: bool,
}

impl RunLock {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        RunLock { path: path.into(), held: false }
    }
    pub fn holder(&self) -> Option<u32> {
        fs::read_to_string(&self.path).ok()?.trim().parse().ok()
    }
    pub fn is_stale(&self) -> bool {
        if !self.path.exists() {
            return false;
        }
        match self.holder() {
            None => true,
            Some(p) => !pid_alive(p),
        }
    }
    pub fn acquire(&mut self) -> bool {
        if self.is_stale() {
            let _ = fs::remove_file(&self.path);
        }
        match fs::OpenOptions::new().write(true).create_new(true).open(&self.path) {
            Ok(mut f) => {
                let _ = write!(f, "{}", std::process::id());
                self.held = true;
                true
            }
            Err(_) => false,
        }
    }
    pub fn release(&mut self) {
        if self.held {
            let _ = fs::remove_file(&self.path);
            self.held = false;
        }
    }
}

impl Drop for RunLock {
    fn drop(&mut self) {
        self.release();
    }
}

// ------------------------------------------------------------------- logging
struct Logger {
    path: PathBuf,
    console: bool,
}
static LOGGER: Mutex<Option<Logger>> = Mutex::new(None);
const MAX_BYTES: u64 = 2_000_000;
const BACKUPS: usize = 5;

pub fn init_logging(path: &Path, console: bool) {
    let mut g = LOGGER.lock().unwrap();
    let console = console && std::io::stderr().is_terminal();
    match g.as_mut() {
        Some(l) => l.console |= console,
        None => *g = Some(Logger { path: path.to_path_buf(), console }),
    }
}

fn rotate(path: &Path) {
    let name = |i: usize| {
        let mut s = path.as_os_str().to_owned();
        s.push(format!(".{i}"));
        PathBuf::from(s)
    };
    let _ = fs::remove_file(name(BACKUPS));
    for i in (1..BACKUPS).rev() {
        let _ = fs::rename(name(i), name(i + 1));
    }
    let _ = fs::rename(path, name(1));
}

pub fn log(level: &str, msg: &str) {
    let g = LOGGER.lock().unwrap();
    let Some(l) = g.as_ref() else { return };
    let line = format!("{} {} {}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S,%3f"), level, msg);
    if fs::metadata(&l.path).map(|m| m.len() >= MAX_BYTES).unwrap_or(false) {
        rotate(&l.path);
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&l.path) {
        let _ = f.write_all(line.as_bytes());
    }
    if l.console {
        let _ = std::io::stderr().write_all(line.as_bytes());
    }
}

#[macro_export]
macro_rules! info { ($($a:tt)*) => { $crate::util::log("INFO", &format!($($a)*)) } }
#[macro_export]
macro_rules! warn { ($($a:tt)*) => { $crate::util::log("WARNING", &format!($($a)*)) } }

// --------------------------------------------------------- child processes
#[cfg(windows)]
pub fn hide_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
}
#[cfg(not(windows))]
pub fn hide_window(_cmd: &mut Command) {}

#[cfg(windows)]
pub fn detach(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0000_0008 | 0x0000_0200); // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
}
#[cfg(not(windows))]
pub fn detach(_cmd: &mut Command) {}

pub struct Running {
    child: std::process::Child,
    out: Option<JoinHandle<Vec<u8>>>,
    err: Option<JoinHandle<Vec<u8>>>,
}

pub enum Waited {
    Exited(i32),
    TimedOut,
    Aborted,
}

fn drain<R: Read + Send + 'static>(mut r: R) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = r.read_to_end(&mut v);
        v
    })
}

impl Running {
    pub fn spawn(cmd: &mut Command, stdin: Option<String>) -> std::io::Result<Running> {
        hide_window(cmd);
        cmd.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn()?;
        if let (Some(text), Some(mut si)) = (stdin, child.stdin.take()) {
            std::thread::spawn(move || {
                let _ = si.write_all(text.as_bytes());
            });
        }
        let out = child.stdout.take().map(drain);
        let err = child.stderr.take().map(drain);
        Ok(Running { child, out, err })
    }

    /// Polls until the process exits, the deadline passes, or `abort` (checked about every 2 s) returns true.
    pub fn wait(&mut self, deadline: Instant, mut abort: impl FnMut() -> bool) -> Waited {
        let mut last_abort = Instant::now();
        loop {
            if let Ok(Some(st)) = self.child.try_wait() {
                return Waited::Exited(st.code().unwrap_or(-1));
            }
            if last_abort.elapsed() >= Duration::from_secs(2) {
                last_abort = Instant::now();
                if abort() {
                    return Waited::Aborted;
                }
            }
            if Instant::now() >= deadline {
                return Waited::TimedOut;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    pub fn kill_tree(&mut self) {
        #[cfg(windows)]
        {
            let mut c = Command::new("taskkill");
            c.args(["/PID", &self.child.id().to_string(), "/T", "/F"]).stdout(Stdio::null()).stderr(Stdio::null());
            hide_window(&mut c);
            let _ = c.status();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    pub fn output(mut self) -> (String, String) {
        let o = self.out.take().and_then(|h| h.join().ok()).unwrap_or_default();
        let e = self.err.take().and_then(|h| h.join().ok()).unwrap_or_default();
        (String::from_utf8_lossy(&o).into_owned(), String::from_utf8_lossy(&e).into_owned())
    }
}

/// Run to completion with a timeout: (exit code, stdout, stderr). Err on spawn failure or timeout.
pub fn run_capture(cmd: &mut Command, timeout: Duration) -> Result<(i32, String, String)> {
    let mut r = Running::spawn(cmd, None)?;
    match r.wait(Instant::now() + timeout, || false) {
        Waited::Exited(code) => {
            let (o, e) = r.output();
            Ok((code, o, e))
        }
        _ => {
            r.kill_tree();
            anyhow::bail!("timed out")
        }
    }
}

/// Compact one-line display of a JSON value for CLI output, e.g. `{'new': 3, 'ok': True}`.
/// An array nested inside an array prints as a tuple, e.g. the `(card, state)` pairs of a run.
pub fn show_value(v: &serde_json::Value) -> String {
    show_value_at(v, 0)
}

fn show_value_at(v: &serde_json::Value, depth: usize) -> String {
    use serde_json::Value::*;
    match v {
        Null => "None".into(),
        Bool(b) => if *b { "True".into() } else { "False".into() },
        Number(n) => n.to_string(),
        String(s) => quoted(s),
        Array(a) if depth >= 2 => format!("({}{})", a.iter().map(|x| show_value_at(x, depth + 1)).collect::<Vec<_>>().join(", "), if a.len() == 1 { "," } else { "" }),
        Array(a) => format!("[{}]", a.iter().map(|x| show_value_at(x, depth + 1)).collect::<Vec<_>>().join(", ")),
        Object(o) => format!("{{{}}}", o.iter().map(|(k, v)| format!("{}: {}", quoted(k), show_value_at(v, depth + 1))).collect::<Vec<_>>().join(", ")),
    }
}

/// Single-quoted display of a string (`'it\'s'`), used where messages quote user-visible values.
pub fn quoted(s: &str) -> String {
    let q = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut o = String::from(q);
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if c == q => {
                o.push('\\');
                o.push(c);
            }
            c => o.push(c),
        }
    }
    o.push(q);
    o
}
