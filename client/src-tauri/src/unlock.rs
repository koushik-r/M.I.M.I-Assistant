//! Sign-in: the built-in developer pair unlocks Developer mode (all access); the built-in admin pair
//! unlocks Admin mode (delete app data, unlock this computer -- nothing else visible); the one user
//! account is the normal view. Music and the Companion exist only after the Developer ID and password.
//! This is an access gate, not strong security: only salted hashes are built into the app, but anyone who can edit the program could remove the gate.
use crate::devcreds;
use crate::admincreds;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_FAILS: u32 = 5;
const LOCKOUT: Duration = Duration::from_secs(60);
static FAILS: Mutex<(u32, Option<Instant>)> = Mutex::new((0, None));

fn hash_with(salt: &str, value: &str) -> String {
    let mut h = Sha256::new();
    h.update(salt.as_bytes());
    h.update(b":");
    h.update(value.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

pub fn configured() -> bool { !devcreds::ID_HASH.is_empty() && !devcreds::PW_HASH.is_empty() }
pub fn admin_configured() -> bool { !admincreds::ID_HASH.is_empty() && !admincreds::PW_HASH.is_empty() }

/// Checks the Developer or Admin ID and password without starting a session. Used by the lock
/// screen's unlock step, which must work even while signed out (and even while locked).
pub fn verify_privileged(id: &str, password: &str) -> bool { check_dev(id, password) || check_admin(id, password) }

/// Who is signed in, for this run of the app.
static SESSION: Mutex<Option<Role>> = Mutex::new(None);
pub fn session() -> Option<Role> { *SESSION.lock().unwrap() }
pub fn set_session(r: Option<Role>) { *SESSION.lock().unwrap() = r; }
pub fn signed_in() -> bool { session().is_some() }

fn role_tag(r: Role) -> &'static str { match r { Role::Dev => "dev", Role::Admin => "admin", Role::User => "user" } }

/// Today's date, local time, as YYYY-MM-DD -- all that a day-boundary check needs.
fn today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let tz_offset = {
        #[cfg(windows)] { windows_utc_offset_secs() }
        #[cfg(not(windows))] { 0 }
    };
    let days = (secs + tz_offset).div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}
#[cfg(windows)]
fn windows_utc_offset_secs() -> i64 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_ID_INVALID};
    unsafe {
        let mut tzi: windows_sys::Win32::System::Time::TIME_ZONE_INFORMATION = std::mem::zeroed();
        if GetTimeZoneInformation(&mut tzi) == TIME_ZONE_ID_INVALID { return 0; }
        -(tzi.Bias as i64) * 60
    }
}
/// Howard Hinnant's civil-from-days algorithm (proleptic Gregorian), good for any date this app will ever see.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn session_mac(role: Role, date: &str) -> String { hash_with(&crate::sentinel::fingerprint(), &format!("{}:{date}", role_tag(role))) }
fn session_file(dir: &Path) -> PathBuf { dir.join("session.json") }

/// Remembers who is signed in, for today only. Tomorrow the file no longer matches and is ignored (and removed),
/// so a user who never reopens the app before closing it still needs to sign in again every day.
#[allow(dead_code)]
pub fn save_session(dir: &Path, role: Role) {
    let date = today();
    let v = serde_json::json!({ "role": role_tag(role), "date": date, "mac": session_mac(role, &date) });
    let _ = std::fs::create_dir_all(dir);
    let tmp = dir.join("session.json.tmp");
    if std::fs::write(&tmp, v.to_string()).is_ok() { let _ = std::fs::rename(&tmp, session_file(dir)); }
}

#[allow(dead_code)]   // the app no longer restores a sign-in at start; kept with its tests
/// What a fresh app start should sign back in as, if anything: only a session saved today, for this machine.
pub fn load_session(dir: &Path) -> Option<Role> {
    let v: serde_json::Value = std::fs::read_to_string(session_file(dir)).ok().and_then(|t| serde_json::from_str(&t).ok())?;
    let role = match v["role"].as_str()? { "dev" => Role::Dev, "admin" => Role::Admin, "user" => Role::User, _ => return None };
    let date = v["date"].as_str()?.to_string();
    let today = today();
    let ok = date == today && same(v["mac"].as_str().unwrap_or(""), &session_mac(role, &date));
    if !ok { let _ = std::fs::remove_file(session_file(dir)); return None; }
    if role == Role::User && !user_exists(dir) { let _ = std::fs::remove_file(session_file(dir)); return None; }
    Some(role)
}

/// Forgets the remembered sign-in (used on sign-out).
pub fn clear_session(dir: &Path) { let _ = std::fs::remove_file(session_file(dir)); }

fn check_dev(id: &str, password: &str) -> bool {
    let (a, b) = (same(&hash_with(devcreds::SALT, id.trim()), devcreds::ID_HASH), same(&hash_with(devcreds::SALT, password), devcreds::PW_HASH));
    configured() && a && b
}
fn check_admin(id: &str, password: &str) -> bool {
    let (a, b) = (same(&hash_with(admincreds::SALT, id.trim()), admincreds::ID_HASH), same(&hash_with(admincreds::SALT, password), admincreds::PW_HASH));
    admin_configured() && a && b
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Role { Dev, Admin, User }

/// Five wrong tries in a row lock further tries for a minute (developer and user sign-ins share the counter).
fn locked() -> Result<(), String> {
    let mut f = FAILS.lock().unwrap();
    if let Some(t) = f.1 {
        if t.elapsed() < LOCKOUT { return Err("Too many wrong attempts. Wait a minute and try again.".into()); }
        *f = (0, None);
    }
    Ok(())
}
fn failed() -> String {
    let mut f = FAILS.lock().unwrap();
    f.0 += 1;
    if f.0 >= MAX_FAILS {
        f.1 = Some(Instant::now());
        crate::sentinel::trigger("too many wrong sign-ins");
    }
    "Wrong ID or password.".into()
}

// ---------- the one user account on this computer (the developer pair is built in) ----------
const ITER: u32 = 100_000;

fn hmac(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 { k[..32].copy_from_slice(&Sha256::digest(key)); } else { k[..key.len()].copy_from_slice(key); }
    let (mut ip, mut op) = ([0x36u8; 64], [0x5cu8; 64]);
    for i in 0..64 { ip[i] ^= k[i]; op[i] ^= k[i]; }
    let inner = Sha256::new().chain_update(ip).chain_update(msg).finalize();
    Sha256::new().chain_update(op).chain_update(inner).finalize().into()
}

/// PBKDF2-HMAC-SHA256, one 32-byte block: slow on purpose, so a stolen file cannot be guessed against quickly.
fn pbkdf2(password: &str, salt: &[u8], iter: u32) -> String {
    let mut u = hmac(password.as_bytes(), &[salt, &1u32.to_be_bytes()].concat());
    let mut t = u;
    for _ in 1..iter { u = hmac(password.as_bytes(), &u); for i in 0..32 { t[i] ^= u[i]; } }
    t.iter().map(|b| format!("{b:02x}")).collect()
}

fn random_salt() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = Sha256::new();
    for _ in 0..4 { let mut x = std::collections::hash_map::RandomState::new().build_hasher(); x.write_u64(0); h.update(x.finish().to_le_bytes()); }
    h.update(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0).to_le_bytes());
    h.finalize().iter().take(16).map(|b| format!("{b:02x}")).collect()
}

fn users_file(dir: &Path) -> PathBuf { dir.join("users.json") }
fn read_user(dir: &Path) -> Option<serde_json::Value> {
    std::fs::read_to_string(users_file(dir)).ok().and_then(|t| serde_json::from_str(&t).ok()).filter(|v: &serde_json::Value| v["hash"].is_string() && v["salt"].is_string() && v["name"].is_string())
}

/// The account's name (shown to the developer only).
pub fn user_name(dir: &Path) -> Option<String> { read_user(dir).and_then(|v| v["name"].as_str().map(str::to_string)) }

pub fn user_exists(dir: &Path) -> bool { read_user(dir).is_some() }

/// First-run account creation: allowed only while there is no user account yet, and never with the developer's or admin's ID as the name.
pub fn create_account(dir: &Path, name: &str, password: &str) -> Result<(), String> {
    if user_exists(dir) { return Err("An account already exists on this computer.".into()); }
    let taken = (configured() && same(&hash_with(devcreds::SALT, name.trim()), devcreds::ID_HASH))
        || (admin_configured() && same(&hash_with(admincreds::SALT, name.trim()), admincreds::ID_HASH));
    if taken { return Err("That name can't be used.".into()); }
    save_user(dir, name, password)
}

/// Creates or replaces the one user account. Only the developer calls this (checked in the command).
pub fn save_user(dir: &Path, name: &str, password: &str) -> Result<(), String> {
    let name = name.trim();
    if name.chars().count() < 3 || name.chars().count() > 100 || name.chars().any(|c| c.is_control()) { return Err("Enter a username or email of 3 to 100 characters.".into()); }
    if password.chars().count() < 8 || password.chars().count() > 128 { return Err("The password must be 8 to 128 characters.".into()); }
    let salt = random_salt();
    let v = serde_json::json!({ "name": name, "salt": salt, "iter": ITER, "hash": pbkdf2(password, salt.as_bytes(), ITER) });
    std::fs::create_dir_all(dir).map_err(|_| "Could not save the account.".to_string())?;
    let tmp = dir.join("users.json.tmp");
    std::fs::write(&tmp, v.to_string()).and_then(|_| std::fs::rename(&tmp, users_file(dir))).map_err(|_| "Could not save the account.".to_string())
}

fn check_user(dir: &Path, name: &str, password: &str) -> bool {
    let Some(v) = read_user(dir) else { return false };
    let iter = v["iter"].as_u64().unwrap_or(ITER as u64).clamp(1, 2_000_000) as u32;
    let h = pbkdf2(password, v["salt"].as_str().unwrap_or("").as_bytes(), iter);
    let same_name = same(&v["name"].as_str().unwrap_or("").trim().to_lowercase(), &name.trim().to_lowercase());
    same(&h, v["hash"].as_str().unwrap_or("")) && same_name
}

/// One sign-in for all three groups: the built-in developer pair, the built-in admin pair, or the
/// user account. The answer never says which group a wrong try was meant for.
pub fn sign_in(dir: &Path, id: &str, password: &str) -> Result<Role, String> {
    locked()?;
    let dev = check_dev(id, password);
    let admin = !dev && check_admin(id, password);
    let user = !dev && !admin && check_user(dir, id, password);
    if dev || admin || user {
        *FAILS.lock().unwrap() = (0, None);
        return Ok(if dev { Role::Dev } else if admin { Role::Admin } else { Role::User });
    }
    Err(failed())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unconfigured_build_never_unlocks() {
        if !configured() { assert!(check_dev("a", "b") == false); }
        if !admin_configured() { assert!(check_admin("a", "b") == false); }
    }
    #[test]
    fn pbkdf2_matches_the_standard_vector() {
        // RFC 7914 test vector: PBKDF2-HMAC-SHA256("passwd", "salt", 1, 32)
        assert_eq!(pbkdf2("passwd", b"salt", 1), "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc");
    }
    #[test]
    fn session_survives_a_restart_but_not_a_new_day() {
        let dir = std::env::temp_dir().join(format!("wm-session-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        save_user(&dir, "pat@example.com", "first-pass-1").unwrap();
        assert_eq!(load_session(&dir), None);   // nothing saved yet
        save_session(&dir, Role::User);
        assert_eq!(load_session(&dir), Some(Role::User));   // same run, or app reopened the same day
        // a file edited to claim a different role or day does not pass the check
        let raw = std::fs::read_to_string(session_file(&dir)).unwrap();
        let mut bad: serde_json::Value = serde_json::from_str(&raw).unwrap();
        bad["role"] = serde_json::json!("dev");
        std::fs::write(session_file(&dir), bad.to_string()).unwrap();
        assert_eq!(load_session(&dir), None);
        save_session(&dir, Role::User);
        let raw = std::fs::read_to_string(session_file(&dir)).unwrap();
        let mut stale: serde_json::Value = serde_json::from_str(&raw).unwrap();
        stale["date"] = serde_json::json!("2000-01-01");
        std::fs::write(session_file(&dir), stale.to_string()).unwrap();
        assert_eq!(load_session(&dir), None);   // yesterday's (or any other day's) session asks to sign in again
        clear_session(&dir);
        assert_eq!(load_session(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn the_user_account_signs_in_and_resets() {
        let dir = std::env::temp_dir().join(format!("wm-users-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(sign_in(&dir, "pat@example.com", "whatever12").is_err());   // no account yet
        assert!(!user_exists(&dir));
        assert!(save_user(&dir, "pat@example.com", "short").is_err());
        save_user(&dir, "Pat@Example.com", "first-pass-1").unwrap();
        assert!(create_account(&dir, "other@example.com", "another-pass-1").is_err());   // only one account
        let before = std::fs::read_to_string(users_file(&dir)).unwrap();
        assert_eq!(sign_in(&dir, " pat@example.com ", "first-pass-1"), Ok(Role::User));
        assert!(sign_in(&dir, "pat@example.com", "nope-nope-1").is_err());
        save_user(&dir, "pat@example.com", "second-pass-2").unwrap();
        assert_ne!(before, std::fs::read_to_string(users_file(&dir)).unwrap());   // a new password gets a new salt and hash
        assert_eq!(sign_in(&dir, "pat@example.com", "second-pass-2"), Ok(Role::User));
        assert!(sign_in(&dir, "pat@example.com", "first-pass-1").is_err());
        *FAILS.lock().unwrap() = (0, None);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn compares_without_shortcuts() {
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("abc", "ab"));
        assert_eq!(hash_with("s", "x"), hash_with("s", "x"));
        assert_ne!(hash_with("s", "x"), hash_with("s", "y"));
    }
}
