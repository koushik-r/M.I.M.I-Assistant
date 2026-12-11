//! The Programmer tab (Developer mode only): static coding questions, compiled and run on this machine.
//!
//! The learner writes a whole program (Python). It reads the test input from standard input and prints
//! the answer, exactly like on LeetCode / HackerRank. Every test is a fixed stdin -> expected stdout pair from
//! `problems.json` (built by scripts/gen-problems.py). Only the first few tests of a question are ever sent to the page;
//! the rest stay hidden here and are reported as pass/fail only, so the code has to be general.
//! A level counts as done when Python pass every test; that is recorded here, never trusted from the page.
use crate::ctx::Ctx;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const LANGS: [&str; 1] = ["python"];
const TIME_LIMIT: Duration = Duration::from_secs(5);
const COMPILE_LIMIT: Duration = Duration::from_secs(90);
const MAX_CODE: usize = 100_000;
const MAX_OUT: usize = 1 << 20;

fn bank() -> &'static Value {
    static B: OnceLock<Value> = OnceLock::new();
    B.get_or_init(|| serde_json::from_str(include_str!("../problems.json")).unwrap_or_else(|_| json!({ "starters": {}, "problems": [] })))
}
fn problems() -> &'static Vec<Value> {
    static E: Vec<Value> = Vec::new();
    bank()["problems"].as_array().unwrap_or(&E)
}

fn hide(c: &mut Command) -> &mut Command { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000) }

/// Does `cmd args` start and exit 0? Returns its first output line (for the version text).
fn probe(cmd: &str, args: &[&str]) -> Option<String> {
    let mut c = Command::new(cmd);
    hide(c.args(args).stdin(Stdio::null()));
    let o = c.output().ok()?;
    if !o.status.success() { return None; }
    let t = String::from_utf8_lossy(if o.stdout.is_empty() { &o.stderr } else { &o.stdout }).lines().next().unwrap_or("").trim().to_string();
    Some(t)
}

/// The toolchain per language: what to run, found on PATH (and a few usual install places).
fn find_tools() -> Value {
    let py = ["python", "python3", "py"].iter().find_map(|c| probe(c, &["--version"]).filter(|v| v.starts_with("Python")).map(|v| (c.to_string(), v)));
    json!({
        "python": { "ok": py.is_some(), "version": py.map(|p| p.1).unwrap_or_default(), "hint": "Install Python 3 from python.org and tick \"Add to PATH\"." },
    })
}
fn python_cmd() -> Option<String> { ["python", "python3", "py"].iter().find(|c| probe(c, &["--version"]).map_or(false, |v| v.starts_with("Python"))).map(|c| c.to_string()) }

fn progress(ctx: &Ctx) -> Value { ctx.store.lock().unwrap().state.get("codeProgress").cloned().filter(Value::is_object).unwrap_or_else(|| json!({})) }
fn done_langs(p: &Value, id: &str) -> Vec<String> {
    p.get(id).and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default()
}
fn level_done(p: &Value, id: &str) -> bool { let d = done_langs(p, id); LANGS.iter().all(|l| d.iter().any(|x| x == l)) }
/// Levels 1..=n are playable, n being the first level not yet finished in Python.
fn unlocked_upto(p: &Value) -> usize {
    let mut n = 0;
    for (i, q) in problems().iter().enumerate() {
        n = i + 1;
        if !level_done(p, q["id"].as_str().unwrap_or("")) { break; }
    }
    n
}

/// Everything the page needs: the tools found, the questions (visible tests only) and the progress.
pub fn info(ctx: &Ctx) -> Value {
    let prog = progress(ctx);
    let open = unlocked_upto(&prog);
    let list: Vec<Value> = problems().iter().enumerate().map(|(i, q)| {
        let id = q["id"].as_str().unwrap_or("");
        let k = q["samples"].as_u64().unwrap_or(1) as usize;
        let samples: Vec<Value> = q["tests"].as_array().map(|t| t.iter().take(k).cloned().collect()).unwrap_or_default();
        json!({ "id": id, "level": q["level"], "title": q["title"], "topic": q["topic"], "locked": i + 1 > open, "done": done_langs(&prog, id),
                "statement": q["statement"], "input": q["input"], "output": q["output"], "samples": samples,
                "tests": q["tests"].as_array().map_or(0, Vec::len) })
    }).collect();
    json!({ "tools": find_tools(), "problems": list, "starters": bank()["starters"] })
}

/// Which native run settings a language needs: file name, optional compile step, run command.
struct Plan { file: &'static str, compile: Option<(String, Vec<String>)>, run: (String, Vec<String>) }
fn plan(lang: &str, dir: &Path) -> Result<Plan, String> {
    Ok(match lang {
        "python" => {
            let py = python_cmd().ok_or("Python was not found on this computer. Install Python 3 (python.org) and tick \"Add to PATH\".")?;
            Plan { file: "main.py", compile: None, run: (py, vec!["-I".into(), "-B".into(), "main.py".into()]) }
        }
        _ => return Err("Unknown language.".into()),
    })
}

/// Runs a command with `input` on stdin, killing it after `limit`. Returns (exit ok, stdout, stderr, timed out).
fn exec(cmd: &str, args: &[String], dir: &Path, input: &str, limit: Duration) -> Result<(bool, String, String, bool), String> {
    let mut c = Command::new(cmd);
    hide(c.args(args).current_dir(dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()));
    let mut child = c.spawn().map_err(|e| format!("Could not start {cmd}: {e}"))?;
    let mut stdin = child.stdin.take();
    let data = input.to_string();
    let w = std::thread::spawn(move || { if let Some(s) = stdin.as_mut() { let _ = s.write_all(data.as_bytes()); } });   // dropped at the end: closes stdin
    let mut so = child.stdout.take().unwrap();
    let mut se = child.stderr.take().unwrap();
    let ro = std::thread::spawn(move || { let mut b = Vec::new(); let _ = (&mut so).take(MAX_OUT as u64).read_to_end(&mut b); b });
    let re = std::thread::spawn(move || { let mut b = Vec::new(); let _ = (&mut se).take(64 * 1024).read_to_end(&mut b); b });
    let start = Instant::now();
    let (status, timed_out) = loop {
        match child.try_wait() {
            Ok(Some(s)) => break (Some(s), false),
            Ok(None) if start.elapsed() > limit => { let _ = child.kill(); let _ = child.wait(); break (None, true); }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => break (None, false),
        }
    };
    let _ = w.join();
    let out = String::from_utf8_lossy(&ro.join().unwrap_or_default()).into_owned();
    let err = String::from_utf8_lossy(&re.join().unwrap_or_default()).into_owned();
    Ok((status.map_or(false, |s| s.success()), out, err, timed_out))
}

/// Same answer if lines match after dropping trailing spaces and trailing blank lines.
fn norm(s: &str) -> String { s.replace("\r\n", "\n").lines().map(str::trim_end).collect::<Vec<_>>().join("\n").trim_end_matches('\n').to_string() }
fn clip(s: &str, n: usize) -> String { if s.chars().count() > n { format!("{}…", s.chars().take(n).collect::<String>()) } else { s.to_string() } }

/// A program that prints a fixed answer without reading its input cannot be a real solution.
fn reads_input(lang: &str, code: &str) -> bool {
    let toks: &[&str] = match lang { "python" => &["input", "stdin", "open("], _ => &["Scanner", "System.in", "BufferedReader", "InputStream"] };
    toks.iter().any(|t| code.contains(t))
}

fn temp_dir(root: &Path) -> PathBuf {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    root.join(format!("run-{}-{n}", std::process::id()))
}

pub fn run(ctx: &Ctx, root: &Path, id: &str, lang: &str, code: &str) -> Value {
    let fail = |m: &str| json!({ "ok": false, "error": m });
    if !LANGS.contains(&lang) { return fail("Unknown language."); }
    if code.len() > MAX_CODE { return fail("That program is too long."); }
    let Some(idx) = problems().iter().position(|q| q["id"] == id) else { return fail("Unknown question."); };
    if idx + 1 > unlocked_upto(&progress(ctx)) { return fail("That level is still locked. Finish the one before it in Python first."); }
    if code.trim().is_empty() { return fail("Write your program first."); }
    if !reads_input(lang, code) { return fail("Your program never reads its input. It has to read the test input and work out the answer, so it works for every test, not only the examples."); }
    let q = &problems()[idx];
    let dir = temp_dir(root);
    if std::fs::create_dir_all(&dir).is_err() { return fail("Could not create a working folder."); }
    let result = (|| -> Value {
        let p = match plan(lang, &dir) { Ok(p) => p, Err(e) => return fail(&e) };
        if std::fs::write(dir.join(p.file), code).is_err() { return fail("Could not write the program."); }
        if let Some((c, a)) = &p.compile {
            match exec(c, a, &dir, "", COMPILE_LIMIT) {
                Ok((true, _, _, _)) => {}
                Ok((_, so, se, to)) => return json!({ "ok": true, "compiled": false, "compileError": if to { "Compiling took too long.".to_string() } else { clip(&format!("{se}{so}").replace(&dir.to_string_lossy().to_string(), "."), 4000) } }),
                Err(e) => return fail(&e),
            }
        }
        let k = q["samples"].as_u64().unwrap_or(1) as usize;
        let tests = q["tests"].as_array().cloned().unwrap_or_default();
        let mut rows = Vec::new();
        let mut passed = 0;
        for (i, t) in tests.iter().enumerate() {
            let (input, want) = (t["in"].as_str().unwrap_or(""), t["out"].as_str().unwrap_or(""));
            let t0 = Instant::now();
            let (status, got, err) = match exec(&p.run.0, &p.run.1, &dir, input, TIME_LIMIT) {
                Ok((ok, o, e, to)) => (if to { "timeout" } else if !ok { "error" } else if norm(&o) == norm(want) { "pass" } else { "wrong" }, o, e),
                Err(e) => return fail(&e),
            };
            if status == "pass" { passed += 1; }
            let mut row = json!({ "n": i + 1, "status": status, "ms": t0.elapsed().as_millis() as u64, "hidden": i >= k });
            if i < k {   // a visible example: show what went in, what was expected and what came out
                row["input"] = json!(clip(input, 600)); row["expected"] = json!(clip(want, 600)); row["actual"] = json!(clip(&got, 600));
                if status == "error" { row["stderr"] = json!(clip(&err, 1500)); }
            } else if status == "error" {   // hidden: the crash message helps and leaks no test data
                row["stderr"] = json!(clip(&err, 600));
            }
            rows.push(row);
        }
        json!({ "ok": true, "compiled": true, "passed": passed, "total": tests.len(), "rows": rows })
    })();
    let _ = std::fs::remove_dir_all(&dir);
    let mut result = result;
    if result["compiled"] == true && result["passed"] == result["total"] {
        let (done, newly) = {
            let mut s = ctx.store.lock().unwrap();
            let mut prog = s.state.get("codeProgress").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
            let mut d = done_langs(&prog, id);
            let had = LANGS.iter().all(|l| d.iter().any(|x| x == l));
            if !d.iter().any(|x| x == lang) { d.push(lang.to_string()); }
            let all = LANGS.iter().all(|l| d.iter().any(|x| x == l));
            prog[id] = json!(d);
            s.set("codeProgress", prog);
            (d, all && !had)
        };
        result["done"] = json!(done);
        result["levelComplete"] = json!(newly);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn bank_is_sane() {
        assert!(problems().len() >= 10);
        for q in problems() { assert!(q["tests"].as_array().unwrap().len() > q["samples"].as_u64().unwrap() as usize, "{} needs hidden tests", q["id"]); }
    }
    #[test] fn compare_ignores_trailing_space() { assert_eq!(norm("a \nb\n\n"), norm("a\nb")); assert_ne!(norm("a b"), norm("ab")); }
    /// Compiles and runs real solutions through the same plan/exec path `run` uses (skipped where a toolchain is missing).
    fn grade(id: &str, lang: &str, code: &str) -> Option<(usize, usize)> {
        let q = problems().iter().find(|q| q["id"] == id)?;
        let dir = temp_dir(&std::env::temp_dir().join("code-test"));
        std::fs::create_dir_all(&dir).ok()?;
        let p = plan(lang, &dir).ok()?;
        std::fs::write(dir.join(p.file), code).ok()?;
        if let Some((c, a)) = &p.compile { if !exec(c, a, &dir, "", COMPILE_LIMIT).ok()?.0 { let _ = std::fs::remove_dir_all(&dir); return Some((0, 0)); } }
        let tests = q["tests"].as_array()?;
        let ok = tests.iter().filter(|t| exec(&p.run.0, &p.run.1, &dir, t["in"].as_str().unwrap(), TIME_LIMIT).map_or(false, |(s, o, _, _)| s && norm(&o) == norm(t["out"].as_str().unwrap()))).count();
        let _ = std::fs::remove_dir_all(&dir);
        Some((ok, tests.len()))
    }
    #[test] fn real_solutions_pass_and_wrong_ones_fail() {
        let py = "a, b = map(int, input().split())\nprint(a + b)\n";
        let wrong = "a, b = map(int, input().split())\nprint(a - b)\n";
        for (l, c) in [("python", py)] {
            if let Some((ok, n)) = grade("add", l, c) { assert_eq!((ok, n > 0), (n, true), "{l} should pass every test"); } else { eprintln!("skipped {l}: toolchain missing"); }
        }
        let (ok, n) = grade("add", "python", wrong).unwrap_or((0, 1));
        assert!(ok < n, "a wrong program must not pass");
        let sieve = "n=int(input())\nif n<2:\n    print(0)\nelse:\n    s=bytearray([1])*(n+1); s[0]=s[1]=0\n    for i in range(2,int(n**.5)+1):\n        if s[i]: s[i*i::i]=bytearray(len(s[i*i::i]))\n    print(sum(s))\n";
        if let Some((ok, n)) = grade("primes", "python", sieve) { assert_eq!(ok, n); }
    }
    #[test] fn must_read_input() { assert!(!reads_input("python", "print(7)")); assert!(reads_input("python", "x=input()")); }
}
