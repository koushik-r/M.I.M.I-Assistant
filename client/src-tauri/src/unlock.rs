//! Sign-in: the built-in developer pair unlocks Developer mode; the one user account is the normal view. Music and the Companion exist only after the right ID and password are entered.
//! This is an access gate, not strong security: only salted hashes are built into the app, but anyone who can edit the program could remove the gate.
use crate::devcreds::{ID_HASH, PW_HASH, SALT};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_FAILS: u32 = 5;
const LOCKOUT: Duration = Duration::from_secs(60);
static FAILS: Mutex<(u32, Option<Instant>)> = Mutex::new((0, None));

fn hash(value: &str) -> String {
    let mut h = Sha256::new();
    h.update(SALT.as_bytes());
    h.update(b":");
    h.update(value.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

pub fn configured() -> bool { !ID_HASH.is_empty() && !PW_HASH.is_empty() }

/// Who is signed in. Kept in memory only, so the app asks for a sign-in at every start and nothing in a file can fake it.
static SESSION: Mutex<Option<Role>> = Mutex::new(None);
pub fn session() -> Option<Role> { *SESSION.lock().unwrap() }
pub fn set_session(r: Option<Role>) { *SESSION.lock().unwrap() = r; }
pub fn signed_in() -> bool { session().is_some() }

fn check(id: &str, password: &str) -> bool {
    let (a, b) = (same(&hash(id.trim()), ID_HASH), same(&hash(password), PW_HASH));
    configured() && a && b
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Role { Dev, User }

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
    if f.0 >= MAX_FAILS { f.1 = Some(Instant::now()); }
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

/// First-run account creation: allowed only while there is no user account yet, and never with the developer's ID as the name.
pub fn create_account(dir: &Path, name: &str, password: &str) -> Result<(), String> {
    if user_exists(dir) { return Err("An account already exists on this computer.".into()); }
    if configured() && same(&hash(name.trim()), ID_HASH) { return Err("That name can't be used.".into()); }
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

/// One sign-in for both groups: the built-in developer pair, or the user account. The answer never says which group a wrong try was meant for.
pub fn sign_in(dir: &Path, id: &str, password: &str) -> Result<Role, String> {
    locked()?;
    let dev = configured() && check(id, password);
    let user = !dev && check_user(dir, id, password);
    if dev || user { *FAILS.lock().unwrap() = (0, None); return Ok(if dev { Role::Dev } else { Role::User }); }
    Err(failed())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unconfigured_build_never_unlocks() {
        if !configured() { assert!(check("a", "b") == false); }
    }
    #[test]
    fn pbkdf2_matches_the_standard_vector() {
        // RFC 7914 test vector: PBKDF2-HMAC-SHA256("passwd", "salt", 1, 32)
        assert_eq!(pbkdf2("passwd", b"salt", 1), "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc");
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
        assert_eq!(hash("x"), hash("x"));
        assert_ne!(hash("x"), hash("y"));
    }
}
