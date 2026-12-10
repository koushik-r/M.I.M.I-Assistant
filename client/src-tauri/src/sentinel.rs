//! Self-lock: if a debugger is attached, the bundled Work Manager program has changed on disk, or a
//! known analysis tool is running alongside the app, this computer is locked until someone enters the
//! one key that matches it. The key is never stored anywhere: it is `sha256(PEPPER : fingerprint : nonce)`,
//! and the developer sign-in (devcreds.rs) can always recompute it for the exact machine it is run on,
//! because the pepper is already built into every copy of the app. See pepper.rs and integrity_hash.rs.
//!
//! Five wrong Developer-mode sign-in attempts in a row (unlock.rs) also locks the machine this way,
//! instead of only pausing for a minute.
use crate::pepper::PEPPER;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Called once at startup with the Work Manager data folder: where the lock marker lives,
/// alongside its other internal files.
pub fn init(dir: PathBuf) { let _ = DATA_DIR.set(dir); }
fn dir() -> PathBuf { DATA_DIR.get().cloned().unwrap_or_else(std::env::temp_dir) }

const NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
fn hide(c: &mut Command) -> &mut Command { use std::os::windows::process::CommandExt; c.creation_flags(NO_WINDOW) }
#[cfg(not(windows))]
fn hide(c: &mut Command) -> &mut Command { c }

/// Runs a command with a timeout, hidden (no console flash), and returns (exit code, stdout).
fn run(exe: &str, args: &[&str]) -> Option<(i32, String)> {
    let mut c = Command::new(exe);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = hide(&mut c).spawn().ok()?;
    let start = std::time::Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            let mut out = String::new();
            if let Some(mut o) = child.stdout.take() { use std::io::Read; let _ = o.read_to_string(&mut out); }
            return Some((status.code().unwrap_or(-1), out));
        }
        if start.elapsed() > Duration::from_secs(5) { let _ = child.kill(); return None; }
        std::thread::sleep(Duration::from_millis(20));
    }
}

static TRIPPED: AtomicBool = AtomicBool::new(false);

fn sha256_hex(bytes: &[u8]) -> String { Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect() }

fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// Whether this build can lock or unlock at all. Keep it off (empty pepper) unless you mean to ship it.
pub fn enabled() -> bool { !PEPPER.is_empty() }

// ---------- where the lock state lives: a name that doesn't read as "lock" or "tamper" ----------
fn marker_name() -> String { format!(".{}", &sha256_hex(b"wm-sentinel-marker-v1")[..20]) }
fn state_path(dir: &Path) -> PathBuf { dir.join(marker_name()) }

#[derive(Serialize, Deserialize, Clone)]
struct State { nonce: String, reason: String, since: u64 }

fn epoch() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

fn random_nonce() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = Sha256::new();
    for _ in 0..4 {
        let mut x = std::collections::hash_map::RandomState::new().build_hasher();
        x.write_u64(epoch());
        h.update(x.finish().to_le_bytes());
    }
    h.update(std::process::id().to_le_bytes());
    h.finalize().iter().take(12).map(|b| format!("{b:02x}")).collect()
}

fn read_state(dir: &Path) -> Option<State> {
    std::fs::read_to_string(state_path(dir)).ok().and_then(|t| serde_json::from_str(&t).ok())
}

/// True once this process has tripped a check, or a previous run of it left the machine locked.
pub fn locked() -> bool { enabled() && (TRIPPED.load(Ordering::Relaxed) || read_state(&dir()).is_some()) }

/// `(reason, code)` for the lock screen. `code` is what the on-screen "Developer unlock" step needs;
/// it is meaningless without the pepper built into this exact binary.
pub fn status() -> Option<(String, String)> {
    read_state(&dir()).map(|s| (s.reason, format!("{}-{}", fingerprint(), s.nonce)))
}

/// Locks this computer. Idempotent: calling it again for a different reason keeps the first nonce,
/// so a key already computed for this machine keeps working.
pub fn trigger(reason: &str) {
    if !enabled() { return; }
    TRIPPED.store(true, Ordering::Relaxed);
    let d = dir();
    if read_state(&d).is_some() { return; }
    let st = State { nonce: random_nonce(), reason: reason.to_string(), since: epoch() };
    let Ok(body) = serde_json::to_string(&st) else { return };
    let _ = std::fs::create_dir_all(&d);
    let tmp = d.join(format!("{}.tmp", marker_name()));
    if std::fs::write(&tmp, body).is_ok() { let _ = std::fs::rename(&tmp, state_path(&d)); }
}

fn expected_key(fp: &str, nonce: &str) -> String { sha256_hex(format!("{PEPPER}:{fp}:{nonce}").as_bytes()) }

/// Checked against what the person typed in. Case-insensitive, spaces trimmed.
pub fn try_unlock(candidate: &str) -> Result<(), String> {
    if !enabled() { return Err("This build has no unlock key configured.".into()); }
    let d = dir();
    let Some(st) = read_state(&d) else { TRIPPED.store(false, Ordering::Relaxed); return Ok(()); };
    let want = expected_key(&fingerprint(), &st.nonce);
    if same(&want, &candidate.trim().to_lowercase()) {
        let _ = std::fs::remove_file(state_path(&d));
        TRIPPED.store(false, Ordering::Relaxed);
        Ok(())
    } else {
        Err("That key doesn't match this computer.".into())
    }
}

/// Only reachable once the Developer ID and password (devcreds.rs) check out: computes the one key
/// that unlocks this exact machine right now, for "Developer mode > Copy unlock key".
pub fn dev_unlock_key() -> Option<String> {
    read_state(&dir()).map(|st| expected_key(&fingerprint(), &st.nonce))
}

// ---------- fingerprint: stable per machine, no network, no admin rights needed ----------
#[cfg(windows)]
fn machine_guid() -> Option<String> {
    let (code, out) = run("reg", &["query", r"HKLM\SOFTWARE\Microsoft\Cryptography", "/v", "MachineGuid"])?;
    if code != 0 { return None; }
    out.lines().find_map(|l| l.trim().strip_prefix("MachineGuid").map(|rest| rest.trim().trim_start_matches("REG_SZ").trim().to_string()))
}
#[cfg(not(windows))]
fn machine_guid() -> Option<String> { None }

pub fn fingerprint() -> String {
    let guid = machine_guid().unwrap_or_default();
    let name = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_default();
    sha256_hex(format!("{guid}|{name}").as_bytes())[..16].to_string()
}

// ---------- detectors ----------
#[cfg(windows)]
pub fn debugger_present() -> bool {
    use windows_sys::Win32::System::Diagnostics::Debug::{CheckRemoteDebuggerPresent, IsDebuggerPresent};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        if IsDebuggerPresent() != 0 { return true; }
        let mut present: windows_sys::Win32::Foundation::BOOL = 0;
        CheckRemoteDebuggerPresent(GetCurrentProcess(), &mut present) != 0 && present != 0
    }
}
#[cfg(not(windows))]
pub fn debugger_present() -> bool { false }

/// The BIOS vendor and product name Windows reports (lower-cased), the standard place a hypervisor identifies itself.
#[cfg(windows)]
fn bios_strings() -> (String, String) {
    let read = |value: &str| -> String {
        run("reg", &["query", r"HKLM\HARDWARE\DESCRIPTION\System\BIOS", "/v", value]).filter(|(c, _)| *c == 0)
            .and_then(|(_, out)| out.lines().find_map(|l| l.trim().strip_prefix(value).map(|r| r.trim().trim_start_matches("REG_SZ").trim().to_string())))
            .unwrap_or_default().to_lowercase()
    };
    (read("SystemManufacturer"), read("SystemProductName"))
}
#[cfg(not(windows))]
fn bios_strings() -> (String, String) { (String::new(), String::new()) }

/// Vendor strings a real PC's BIOS never reports; each belongs to one hypervisor.
const VM_VENDOR_MARKERS: &[&str] = &["vmware", "virtualbox", "innotek", "qemu", "xen", "parallels", "kvm"];

/// Whether (manufacturer, product), as reported by the BIOS, looks like a virtual machine rather than real hardware.
/// Pulled out of `virtual_machine_detected` so the matching itself is tested without a registry read.
fn looks_virtual(manufacturer: &str, product: &str) -> bool {
    if manufacturer.is_empty() && product.is_empty() { return false; }
    VM_VENDOR_MARKERS.iter().any(|m| manufacturer.contains(m) || product.contains(m))
        || (manufacturer.contains("microsoft corporation") && product.contains("virtual machine")) // Hyper-V's own BIOS strings
}

/// A weaker signal than the others: common in legitimate corporate and remote-desktop VMs, not only in an
/// analysis sandbox. `sweep` locks the machine the same way for it, but clearing a VM lock only asks the
/// person to sign in (any of Developer, Admin or their own account) rather than the per-machine unlock key.
pub fn virtual_machine_detected() -> bool {
    let (manufacturer, product) = bios_strings();
    looks_virtual(&manufacturer, &product)
}

const SUSPICIOUS: &[&str] = &[
    "x64dbg.exe", "x32dbg.exe", "ida.exe", "ida64.exe", "idaq.exe", "idaq64.exe", "idag.exe", "idag64.exe",
    "ghidra.exe", "ghidrarun.bat", "dnspy.exe", "dnspy.console.exe", "ilspy.exe", "ilspycmd.exe",
    "fiddler.exe", "wireshark.exe", "cheatengine-x86_64.exe", "ollydbg.exe", "windbg.exe", "windbgx.exe",
    "procmon.exe", "procmon64.exe", "de4dot.exe", "resourcehacker.exe", "pe-bear.exe", "detect-it-easy.exe",
    // added: other common tools for dumping, patching or tracing a running Windows process
    "processhacker.exe", "procexp.exe", "procexp64.exe", "scylla.exe", "scylla_x64.exe", "scylla_x86.exe",
    "megadumper.exe", "immunitydebugger.exe", "hiew32.exe", "hiew64.exe", "ces.exe", "lordpe.exe",
    "exeinfope.exe", "dbgview.exe", "dbgview64.exe", "apimonitor-x64.exe", "apimonitor-x86.exe",
    "charles.exe", "mitmproxy.exe", "r2.exe", "cutter.exe", "hxd.exe", "010editor.exe",
];

#[cfg(windows)]
fn running_processes() -> Vec<String> {
    let Some((code, out)) = run("tasklist", &["/fo", "csv", "/nh"]) else { return vec![] };
    if code != 0 { return vec![]; }
    out.lines().filter_map(|l| l.split(',').next()).map(|s| s.trim_matches('"').to_lowercase()).collect()
}
#[cfg(not(windows))]
fn running_processes() -> Vec<String> { vec![] }

pub fn suspicious_process_running() -> Option<String> {
    let procs = running_processes();
    SUSPICIOUS.iter().find(|p| procs.iter().any(|running| running == *p)).map(|p| p.to_string())
}

/// Compares the exact bytes of the bundled work-manager.exe against the hash recorded at build time.
pub fn bundle_tampered(work_manager_exe: Option<&Path>) -> bool {
    if crate::integrity_hash::EXPECTED_WORK_MANAGER_HASH.is_empty() { return false; }
    let Some(p) = work_manager_exe else { return false };
    match std::fs::read(p) {
        Ok(bytes) => !same(&sha256_hex(&bytes), crate::integrity_hash::EXPECTED_WORK_MANAGER_HASH),
        Err(_) => false, // missing is handled elsewhere (Runner already reports "not found")
    }
}

/// Compares this running program's own bytes against the hash `set-self-hash.ps1` wrote next to it at
/// build time (`self.sha256` in the resource folder, alongside work-manager.exe). Unlike the bundled
/// server's hash, this one can't be compiled in: embedding it in this very binary would change the
/// binary and so the hash, so it is a separate file instead. No such file (a dev build, or one built
/// without the release pipeline) means the check is skipped, exactly like an empty EXPECTED_WORK_MANAGER_HASH.
pub fn self_tampered(resource_dir: Option<&Path>) -> bool {
    let Some(dir) = resource_dir else { return false };
    let Ok(expected) = std::fs::read_to_string(dir.join("self.sha256")) else { return false };
    let expected = expected.trim();
    if expected.is_empty() { return false; }
    let Ok(exe) = std::env::current_exe() else { return false };
    match std::fs::read(&exe) {
        Ok(bytes) => !same(&sha256_hex(&bytes), expected),
        Err(_) => false, // can't read its own running image: treat as "can't tell", not as tampered
    }
}

/// Runs every detector once; locks and returns the reason on the first that trips.
pub fn sweep(work_manager_exe: Option<&Path>, resource_dir: Option<&Path>) -> Option<&'static str> {
    if !enabled() { return None; }
    let reason = if debugger_present() { Some("debugger") }
        else if bundle_tampered(work_manager_exe) { Some("changed program") }
        else if self_tampered(resource_dir) { Some("changed program (this app)") }
        else if suspicious_process_running().is_some() { Some("analysis tool running") }
        else if virtual_machine_detected() { Some(VM_REASON) }
        else { None };
    if let Some(r) = reason { trigger(r); }
    reason
}

pub const VM_REASON: &str = "virtual machine";

/// Clears a lock without the per-machine key, once the caller has independently verified sign-in
/// credentials (any of Developer, Admin or a saved user account). Reserved for a VM-reason lock: see
/// `cmds::lock_dev_generate`. A debugger, tampering or blacklisted-tool lock must still go through
/// `try_unlock` with the computed key, so this is never exposed as a general-purpose bypass.
pub fn force_clear() {
    let _ = std::fs::remove_file(state_path(&dir()));
    TRIPPED.store(false, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fingerprint_is_stable_and_short() {
        assert_eq!(fingerprint(), fingerprint());
        assert_eq!(fingerprint().len(), 16);
    }
    #[test]
    fn disabled_build_never_locks() {
        assert!(!locked()); // PEPPER is empty in this checkout, so enabled() is false
        trigger("test");
        assert!(!locked());
    }
    #[test]
    fn recognizes_known_hypervisors_only() {
        assert!(looks_virtual("innotek gmbh", "virtualbox"));
        assert!(looks_virtual("vmware, inc.", "vmware7,1"));
        assert!(looks_virtual("qemu", "standard pc"));
        assert!(looks_virtual("microsoft corporation", "virtual machine"));
        assert!(!looks_virtual("dell inc.", "xps 15 9530"));
        assert!(!looks_virtual("microsoft corporation", "surface laptop 5"));   // real Surface hardware: manufacturer alone is not enough
        assert!(!looks_virtual("", ""));
    }
    #[test]
    fn self_check_is_skipped_without_the_resource_file() {
        assert!(!self_tampered(None));
        let d = std::env::temp_dir().join(format!("wm-test-self-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        assert!(!self_tampered(Some(&d)));   // no self.sha256 written: nothing to compare against
        std::fs::write(d.join("self.sha256"), "not the real hash").unwrap();
        assert!(self_tampered(Some(&d)));    // present but wrong: this exe's bytes never match a placeholder
        let _ = std::fs::remove_dir_all(&d);
    }
}
