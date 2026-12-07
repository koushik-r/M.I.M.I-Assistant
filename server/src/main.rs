//! mimi-work-manager: Mimi's Work Manager: polls Azure DevOps and works the card queue.
mod azauth;
mod claude;
mod companion;
mod config;
mod diagnose;
mod doctor;
mod events;
mod gitops;
mod guard;
mod postchecks;
mod queue;
mod store;
mod scheduler;
mod services;
mod snapshot;
mod sources;
mod summary;
mod util;
mod worker;

use clap::{Parser, Subcommand};
use config::{load_config, Config};
use queue::Queue;
use sources::{AdoSource, CardSource, MockSource};
use std::process::ExitCode;
use summary::SummaryWriter;

#[derive(Parser)]
#[command(name = "mimi-work-manager", version, about = "Mimi's Azure DevOps card Work Manager")]
struct Cli {
    #[arg(long)]
    config: Option<String>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// offline switch: on | off | status
    Switch { #[arg(value_parser = ["on", "off", "status"])] action: String },
    /// queue list|status|resume|skip|retry|approve|unapprove
    Queue {
        #[arg(value_parser = ["list", "status", "resume", "skip", "retry", "approve", "unapprove"])] action: String,
        /// card number (skip / retry / approve / unapprove)
        number: Option<i64>,
    },
    /// auto = work every queued card; manual = only cards you approved
    Mode { #[arg(value_parser = ["auto", "manual", "status"], default_value = "status")] value: String },
    Lock,
    /// preflight checks (read-only)
    Doctor { #[arg(long)] online: bool },
    /// desktop companion on/off (independent of the offline switch)
    Companion {
        #[arg(value_parser = ["on", "off", "status", "quit", "setup"])] action: String,
        #[arg(long)] name: Option<String>,
        #[arg(long)] hotkey: Option<String>,
    },
    /// control the companion's music player
    Music { #[arg(value_parser = ["play", "pause", "toggle", "next", "prev", "status"])] action: String },
    /// start the Work Manager loop and Mimi in the background
    Start,
    /// stop the Work Manager loop and Mimi (refuses while a card is running)
    Stop,
    /// preview env/branch resolution for queued cards (read-only)
    Plan,
    /// process ONE queued card now
    RunCard { number: i64 },
    /// process the queue (and with --loop, also poll) until stopped
    Run {
        #[arg(long = "loop")] looping: bool,
        /// JSON file of cards instead of Azure DevOps (testing)
        #[arg(long)] mock: Option<String>,
    },
    Poll {
        #[arg(long)] mock: Option<String>,
        #[arg(long = "loop")] looping: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let strict = matches!(&cli.cmd, Cmd::Poll { mock: None, .. } | Cmd::RunCard { .. } | Cmd::Run { mock: None, .. } | Cmd::Doctor { .. });
    let cfg = match load_config(cli.config.as_deref(), strict) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("config error: {e}");
            return ExitCode::from(2);
        }
    };
    let console = matches!(&cli.cmd, Cmd::RunCard { .. } | Cmd::Run { .. } | Cmd::Poll { .. });
    util::init_logging(&cfg.log_path(), console);
    match run(&cli, &cfg) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}

fn source_for(cfg: &Config, mock: &Option<String>) -> Box<dyn CardSource> {
    match mock {
        Some(m) => Box::new(MockSource(m.clone())),
        None => Box::new(AdoSource::new(cfg)),
    }
}

fn run(cli: &Cli, cfg: &Config) -> anyhow::Result<u8> {
    match &cli.cmd {
        Cmd::Switch { action } => {
            if action == "status" {
                println!("{}", if scheduler::switch_is_on(cfg) { "ON (automation active)" } else { "OFF (poller and worker idle)" });
            } else {
                scheduler::set_switch(cfg, action == "on")?;
                info!("offline switch set {}", action.to_uppercase());
                println!("switch {}", action.to_uppercase());
            }
        }
        Cmd::Mode { value } => {
            if value != "status" {
                scheduler::set_mode(cfg, value)?;
                info!("queue mode set to {value}");
            }
            let m = scheduler::get_mode(cfg);
            println!("mode: {m} ({})", if m == "manual" { "only cards you approve are worked on" } else { "every queued card is worked on" });
        }
        Cmd::Queue { action, number } => return queue_cmd(cfg, action, *number),
        Cmd::RunCard { number } => {
            if !scheduler::switch_is_on(cfg) {
                println!("offline switch is OFF; not starting");
                return Ok(1);
            }
            let q = Queue::open(std::path::Path::new(&cfg.summary_file))?;
            match q.get(*number)? {
                Some(row) if row.state == "Queued" => {
                    let mut w = SummaryWriter::new(&cfg.summary_file);
                    w.run_started();
                    let r = worker::process_card(cfg, &q, &row, &mut w)?;
                    println!("{}", r.unwrap_or_else(|| "None".into()));
                    w.run_ended();
                }
                _ => {
                    println!("card {number} is not Queued");
                    return Ok(1);
                }
            }
        }
        Cmd::Run { looping, mock } => {
            let q = Queue::open(std::path::Path::new(&cfg.summary_file))?;
            let mut w = SummaryWriter::new(&cfg.summary_file);
            if *looping {
                let mut lk = companion::loop_lock(cfg);
                if !lk.acquire() {
                    println!("Work Manager loop is already running");
                    return Ok(0);
                }
                let src = source_for(cfg, mock);
                scheduler::run_loop(cfg.clone(), &q, src.as_ref(), &mut w, 30);
                lk.release();
            } else {
                let res = scheduler::drain(cfg, &q, &mut w, &|_| None)?;
                println!("{}", util::show_value(&res));
            }
        }
        Cmd::Start => println!("{}", companion::start(cfg, cli.config.as_deref()).join("\n")),
        Cmd::Stop => println!("{}", companion::stop(cfg).join("\n")),
        Cmd::Plan => {
            for r in Queue::open(std::path::Path::new(&cfg.summary_file))?.all()? {
                if r.state != "Queued" {
                    continue;
                }
                match guard::plan_card(&r.ty, r.number, &r.title, r.environment.as_deref(), &cfg.default_environment_by_type) {
                    Ok(p) => {
                        let note = if p.env.production_to_uat { " (Production -> UAT)" } else { "" };
                        println!("{:>8} {:<8} base={:<22} {}{}", r.number, p.env.effective, p.base.as_deref().unwrap_or("staging|master (by repo)"), p.branch, note);
                    }
                    Err(e) => println!("{:>8} SKIP: {e}", r.number),
                }
            }
        }
        Cmd::Poll { mock, looping } => {
            let q = Queue::open(std::path::Path::new(&cfg.summary_file))?;
            let src = source_for(cfg, mock);
            if *looping {
                scheduler::poll_forever(cfg, &q, src.as_ref());
            } else {
                println!("{}", util::show_value(&scheduler::poll_once(cfg, &q, src.as_ref(), false)));
            }
        }
        Cmd::Companion { action, name, hotkey } => return companion_cmd(cfg, action, name.as_deref(), hotkey.as_deref()),
        Cmd::Music { action } => {
            let st = if action == "status" { companion::status(cfg) } else { Some(companion::music(cfg, action)?) };
            match st {
                None => println!("companion: not running"),
                Some(st) => {
                    let m = st.get("music").cloned().unwrap_or_default();
                    let title = m.get("title").and_then(|t| t.as_str()).filter(|t| !t.is_empty()).map(|t| format!(" - {t}")).unwrap_or_default();
                    println!("music: {}{} ({} song(s) in the playlist)", if m.get("playing").and_then(|p| p.as_bool()).unwrap_or(false) { "playing" } else { "stopped" },
                             title, m.get("count").and_then(|c| c.as_i64()).unwrap_or(0));
                }
            }
        }
        Cmd::Doctor { online } => {
            let res = doctor::run_doctor(cfg, *online);
            for (level, msg) in &res {
                println!("[{level:<4}] {msg}");
            }
            return Ok(res.iter().any(|(l, _)| *l == "FAIL") as u8);
        }
        Cmd::Lock => {
            let l = util::RunLock::new(cfg.lock_path());
            println!("{}", if !l.path.exists() { "free".to_string() } else if l.is_stale() { "stale".to_string() } else { format!("held by PID {}", l.holder().unwrap_or(0)) });
        }
    }
    Ok(0)
}

fn queue_cmd(cfg: &Config, action: &str, number: Option<i64>) -> anyhow::Result<u8> {
    let q = Queue::open(std::path::Path::new(&cfg.summary_file))?;
    if matches!(action, "resume" | "skip" | "retry" | "approve" | "unapprove") {
        let res: anyhow::Result<()> = (|| {
            if action == "resume" {
                let n = q.resume()?;
                info!("queue resume: {n} blocker(s) acknowledged");
                println!("resumed; {n} blocked card(s) acknowledged");
                return Ok(());
            }
            let Some(n) = number else {
                eprintln!("queue {action} needs a card number");
                std::process::exit(2);
            };
            match action {
                "approve" | "unapprove" => {
                    q.approve(n, action == "approve", &cfg.work_states)?;
                    info!("card {n} {action}d by user");
                    println!("card {n} {action}d");
                }
                "skip" => {
                    let was = q.user_skip(n)?;
                    info!("card {n} skipped by user (was {was})");
                    println!("card {n} skipped (was {was})");
                }
                _ => {
                    q.requeue(n, &cfg.work_states)?;
                    info!("card {n} re-queued by user");
                    println!("card {n} re-queued");
                }
            }
            Ok(())
        })();
        if let Err(e) = res {
            eprintln!("{e}");
            return Ok(1);
        }
        return Ok(0);
    }
    let rows = q.all()?;
    if action == "list" {
        for r in &rows {
            let mark = if r.approved && r.state == "Queued" { "*" } else { " " };
            println!("{:>8}{}r{:<3} {:<10} {:<7} {}  {}", r.number, mark, r.revision, r.state, r.ty,
                     r.branch.as_deref().filter(|b| !b.is_empty()).unwrap_or("-"), r.reason.as_deref().unwrap_or(""));
        }
        if rows.is_empty() {
            println!("(empty)");
        }
    } else {
        let mut counts: Vec<(String, usize)> = vec![];
        for r in &rows {
            match counts.iter_mut().find(|(s, _)| *s == r.state) {
                Some(c) => c.1 += 1,
                None => counts.push((r.state.clone(), 1)),
            }
        }
        if counts.is_empty() {
            println!("(empty)");
        } else {
            println!("{{{}}}", counts.iter().map(|(s, n)| format!("'{s}': {n}")).collect::<Vec<_>>().join(", "));
        }
        let b = q.blockers()?;
        match b.first() {
            None => println!("not halted"),
            Some(b) => {
                let why = b.reason.clone().filter(|s| !s.is_empty()).or_else(|| b.summary.clone().filter(|s| !s.is_empty())).unwrap_or_default();
                println!("HALTED at card {} ({}): {}", b.number, b.state, why);
                let (label, hint) = diagnose::explain(&b.state, b.reason.as_deref().unwrap_or(""), b.summary.as_deref().unwrap_or(""), &b.needs);
                let next = if hint.is_empty() { String::new() } else {
                    format!("\n  next step: {} (Mimi buttons, or `queue retry|skip {}`)", hint.replace("<n>", &b.number.to_string()), b.number)
                };
                println!("  waiting for: {label}{next}");
            }
        }
    }
    Ok(0)
}

fn companion_cmd(cfg: &Config, action: &str, name: Option<&str>, hotkey: Option<&str>) -> anyhow::Result<u8> {
    let res: anyhow::Result<()> = (|| {
        match action {
            "status" => match companion::status(cfg) {
                None => println!("companion: not running"),
                Some(st) => println!("companion: {} (running, {} unread alert(s))",
                                     if st.get("on").and_then(|o| o.as_bool()).unwrap_or(false) { "ON" } else { "OFF" },
                                     st.get("unread").and_then(|u| u.as_i64()).unwrap_or(0)),
            },
            "setup" => {
                let (path, changes) = companion::setup_config(cfg, name, hotkey)?;
                println!("updated {}: {}", path.display(), changes);
                println!("Restart the companion for it to take effect.");
            }
            "quit" => {
                companion::quit_app(cfg)?;
                info!("companion quit");
                println!("companion quit");
            }
            _ => {
                let on = action == "on";
                let mut note = String::new();
                if on && !companion::is_running(cfg) {
                    note = format!(" ({})", companion::launch(cfg));
                }
                if companion::is_running(cfg) {
                    companion::set_enabled(cfg, on)?;
                } else if !on {
                    note = " (it is not running, so nothing to turn off)".into();
                }
                info!("companion switch set {}", action.to_uppercase());
                println!("companion {}{}", action.to_uppercase(), note);
            }
        }
        Ok(())
    })();
    match res {
        Ok(()) => Ok(0),
        Err(e) => {
            eprintln!("{e}");
            Ok(1)
        }
    }
}
