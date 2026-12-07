use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

pub const REPO: &str = "koushik-r/M.I.M.I-Assistant";
pub const SETUP: &str = "Mimi-Setup.exe";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const MAX_BYTES: u64 = 300 * 1024 * 1024;

fn parse(v: &str) -> Option<(u64, u64, u64)> {
    let core = v.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>());
    let t = (it.next()?.ok()?, it.next().unwrap_or(Ok(0)).ok()?, it.next().unwrap_or(Ok(0)).ok()?);
    if it.next().is_some() { return None; }
    Some(t)
}

pub fn newer(latest: &str, current: &str) -> bool {
    match (parse(latest), parse(current)) { (Some(a), Some(b)) => a > b, _ => false }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(10)).timeout(Duration::from_secs(600)).user_agent("Mimi-updater").build()
}

/// The newest published release, if it is newer than this build and has the installer attached.
pub fn check() -> Result<Option<Value>, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let resp = match agent().get(&url).set("Accept", "application/vnd.github+json").timeout(Duration::from_secs(15)).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        Err(e) => return Err(format!("Could not reach GitHub: {e}")),
    };
    let rel: Value = resp.into_json().map_err(|e| e.to_string())?;
    let tag = rel["tag_name"].as_str().unwrap_or("");
    let has_setup = rel["assets"].as_array().map_or(false, |a| a.iter().any(|x| x["name"] == SETUP));
    if !newer(tag, CURRENT) || !has_setup { return Ok(None); }
    let notes: String = rel["body"].as_str().unwrap_or("").chars().take(600).collect();
    Ok(Some(json!({ "version": tag.trim_start_matches(['v', 'V']), "tag": tag, "page": rel["html_url"], "notes": notes })))
}

fn download(url: &str, to: &std::path::Path) -> Result<(), String> {
    let resp = agent().get(url).call().map_err(|e| format!("Download failed: {e}"))?;
    let mut f = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let mut r = resp.into_reader().take(MAX_BYTES + 1);
    let n = std::io::copy(&mut r, &mut f).map_err(|e| e.to_string())?;
    if n > MAX_BYTES { return Err("The download is larger than expected".into()); }
    f.flush().map_err(|e| e.to_string())
}

fn sha256(file: &std::path::Path) -> Result<String, String> {
    let mut c = Command::new("certutil");
    c.args(["-hashfile"]).arg(file).arg("SHA256");
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
    let out = c.output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    text.lines().map(|l| l.replace(' ', "").to_lowercase()).find(|l| l.len() == 64 && l.bytes().all(|b| b.is_ascii_hexdigit())).ok_or_else(|| "Could not hash the download".to_string())
}

fn tag_ok(tag: &str) -> bool { !tag.is_empty() && tag.len() <= 40 && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'+') }

/// Downloads the release's installer into a temp folder and checks it against the release's SHA256SUMS.
pub fn fetch_installer(tag: &str) -> Result<PathBuf, String> {
    if !tag_ok(tag) { return Err("Invalid version".into()); }
    let base = format!("https://github.com/{REPO}/releases/download/{tag}");
    let dir = std::env::temp_dir().join(format!("mimi-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (sums, exe) = (dir.join("SHA256SUMS"), dir.join(SETUP));
    download(&format!("{base}/SHA256SUMS"), &sums)?;
    download(&format!("{base}/{SETUP}"), &exe)?;
    let want = std::fs::read_to_string(&sums).map_err(|e| e.to_string())?.lines().find_map(|l| {
        let (h, n) = l.split_once(char::is_whitespace)?;
        (n.trim().trim_start_matches('*') == SETUP && h.len() == 64).then(|| h.to_lowercase())
    }).ok_or("The release has no checksum for the installer")?;
    if sha256(&exe)? != want { let _ = std::fs::remove_dir_all(&dir); return Err("Checksum mismatch: the download was not installed".into()); }
    Ok(exe)
}

/// Runs the installer silently (it restarts Mimi when done). The caller quits right after.
pub fn run_installer(exe: &std::path::Path) -> Result<(), String> {
    let mut c = Command::new(exe);
    c.args(["/S", "/UPDATE", "/R"]);
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(0x0000_0208); }
    c.spawn().map(|_| ()).map_err(|e| format!("Could not start the installer: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compares_versions() {
        assert!(newer("v1.0.1", "1.0.0") && newer("1.1", "1.0.9") && newer("v2.0.0", "1.9.9"));
        assert!(!newer("v1.0.0", "1.0.0") && !newer("0.9.0", "1.0.0") && !newer("junk", "1.0.0") && !newer("1.0.1-beta", "1.0.1"));
        assert!(tag_ok("v1.2.3") && !tag_ok("v1/../x") && !tag_ok("a b") && !tag_ok(""));
    }
}
