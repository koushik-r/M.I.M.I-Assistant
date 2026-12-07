//! The card queue, stored in the summary file (see store.rs). Strict one-at-a-time ordering; no database.
use crate::sources::Card;
use crate::store::{self, Data};
use crate::util::now_iso;
use anyhow::{anyhow, bail, Result};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const REMOVED: &str = "Removed by user";
pub const BLOCKING: [&str; 3] = ["NeedsInput", "Failed", "Skipped"];
const STATES: [&str; 6] = ["Queued", "Running", "Done", "NeedsInput", "Failed", "Skipped"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardRow {
    pub id: i64,
    pub number: i64,
    pub revision: i64,
    pub ty: String,
    pub title: String,
    pub description: String,
    pub acceptance: String,
    pub environment: Option<String>,
    pub assigned_at: String,
    pub state: String,
    pub branch: Option<String>,
    pub base_branch: Option<String>,
    pub repo: Option<String>,
    pub session_id: Option<String>,
    pub reason: Option<String>,
    pub summary: Option<String>,
    pub enqueued_at: String,
    pub updated_at: String,
    pub approved: bool,
    pub ado_state: String,
    pub needs: String,
    pub links: String,
    pub output: String,
    pub phase: String,
    pub run_at: String,
    pub answer: String,
}

/// Optional column updates for `set_state`; `None` leaves a column alone, `Some("")` clears it.
#[derive(Default)]
pub struct Upd<'a> {
    pub reason: Option<&'a str>,
    pub summary: Option<&'a str>,
    pub branch: Option<&'a str>,
    pub base_branch: Option<&'a str>,
    pub repo: Option<&'a str>,
    pub session_id: Option<&'a str>,
    pub needs: Option<&'a str>,
    pub output: Option<&'a str>,
    pub answer: Option<&'a str>,
    pub phase: Option<&'a str>,
    pub run_at: Option<&'a str>,
    pub expect: Option<&'a str>,
}

// Strict processing order: Story, Bug, Defect, Issue; then oldest first within a type.
fn rank(ty: &str) -> u8 {
    match ty { "Story" => 1, "Bug" => 2, "Defect" => 3, "Issue" => 4, _ => 99 }
}

fn sorted(cards: &[CardRow]) -> Vec<CardRow> {
    let mut v = cards.to_vec();
    v.sort_by(|a, b| (rank(&a.ty), &a.assigned_at, a.id).cmp(&(rank(&b.ty), &b.assigned_at, b.id)));
    v
}

fn is_blocker(d: &Data, c: &CardRow) -> bool {
    BLOCKING.contains(&c.state.as_str()) && !d.acked.contains(&c.id)
}

fn latest(d: &Data, number: i64) -> Option<usize> {
    d.cards.iter().enumerate().filter(|(_, c)| c.number == number).max_by_key(|(_, c)| c.revision).map(|(i, _)| i)
}

fn must_get(d: &Data, number: i64) -> Result<usize> {
    latest(d, number).ok_or_else(|| anyhow!("no card {number}"))
}

fn apply(d: &mut Data, id: i64, state: &str, u: &Upd) -> bool {
    let Some(c) = d.cards.iter_mut().find(|c| c.id == id) else { return false };
    if u.expect.map_or(false, |e| c.state != e) {
        return false;
    }
    c.state = state.to_string();
    c.updated_at = now_iso();
    let set = |dst: &mut Option<String>, v: Option<&str>| if let Some(v) = v { *dst = Some(v.to_string()) };
    set(&mut c.reason, u.reason);
    set(&mut c.summary, u.summary);
    set(&mut c.branch, u.branch);
    set(&mut c.base_branch, u.base_branch);
    set(&mut c.repo, u.repo);
    set(&mut c.session_id, u.session_id);
    for (dst, v) in [(&mut c.needs, u.needs), (&mut c.output, u.output), (&mut c.answer, u.answer), (&mut c.phase, u.phase), (&mut c.run_at, u.run_at)] {
        if let Some(v) = v {
            *dst = v.to_string();
        }
    }
    if BLOCKING.contains(&state) {
        d.acked.remove(&id); // a fresh block must not inherit an old acknowledgement
    }
    true
}

/// Back to Queued, as for Retry: clears the previous outcome.
fn back_to_queue(d: &mut Data, i: usize) {
    let c = &mut d.cards[i];
    c.state = "Queued".into();
    c.reason = None;
    c.summary = None;
    c.needs.clear();
    c.updated_at = now_iso();
    let id = c.id;
    d.acked.remove(&id);
}

fn check_open(c: &CardRow, number: i64, work_states: &[String], what: &str) -> Result<()> {
    let st = &c.ado_state;
    if st == "Not on board" || (!work_states.is_empty() && !st.is_empty() && !work_states.contains(st)) {
        bail!("card {number} is no longer open for you in Azure DevOps ({st}); it cannot be {what}");
    }
    Ok(())
}

pub struct Queue {
    path: PathBuf,
}

impl Queue {
    /// `path` is the summary file.
    pub fn open(path: &Path) -> Result<Queue> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        Ok(Queue { path: path.to_path_buf() })
    }

    fn data(&self) -> Result<Data> {
        Ok(store::read(&self.path)?.data)
    }

    fn update<R>(&self, f: impl FnOnce(&mut Data) -> Result<R>) -> Result<R> {
        store::update(&self.path, |doc| f(&mut doc.data))
    }

    /// Poller entry point: 'new', 'updated' or 'known'. A finished or blocked card is never silently re-run because
    /// someone edited it; a still-Queued card with an older revision is refreshed in place.
    pub fn ingest(&self, c: &Card) -> Result<&'static str> {
        self.update(|d| {
            if d.cards.iter().any(|x| x.number == c.number && x.revision == c.revision) {
                // same revision seen again: a Pull Request/branch may have been linked since; keep that current
                for x in d.cards.iter_mut() {
                    if x.number == c.number && x.revision == c.revision && x.state == "Queued" && x.links != c.links {
                        x.links = c.links.clone();
                    }
                    if x.number == c.number && !c.ado_state.is_empty() && x.ado_state != c.ado_state {
                        x.ado_state = c.ado_state.clone();
                    }
                }
                return Ok("known");
            }
            let older = d.cards.iter().enumerate().filter(|(_, x)| x.number == c.number && x.revision < c.revision).max_by_key(|(_, x)| x.revision).map(|(i, _)| i);
            if let Some(i) = older {
                if d.cards[i].state == "Queued" {
                    let x = &mut d.cards[i];
                    x.revision = c.revision;
                    x.ty = c.ty.clone();
                    x.title = c.title.clone();
                    x.description = c.description.clone();
                    x.acceptance = c.acceptance.clone();
                    x.environment = c.environment.clone();
                    x.assigned_at = c.assigned_at.clone();
                    x.updated_at = now_iso();
                    x.links = c.links.clone();
                    x.ado_state = c.ado_state.clone();
                    return Ok("updated");
                }
                if !c.ado_state.is_empty() {
                    for x in d.cards.iter_mut().filter(|x| x.number == c.number) {
                        x.ado_state = c.ado_state.clone();
                    }
                }
                return Ok("known");
            }
            let t = now_iso();
            let id = d.next_id.max(1);
            d.next_id = id + 1;
            d.cards.push(CardRow {
                id, number: c.number, revision: c.revision, ty: c.ty.clone(), title: c.title.clone(),
                description: c.description.clone(), acceptance: c.acceptance.clone(), environment: c.environment.clone(),
                assigned_at: c.assigned_at.clone(), state: "Queued".into(), enqueued_at: t.clone(), updated_at: t,
                links: c.links.clone(), ado_state: c.ado_state.clone(), ..Default::default()
            });
            Ok("new")
        })
    }

    pub fn get(&self, number: i64) -> Result<Option<CardRow>> {
        let d = self.data()?;
        Ok(latest(&d, number).map(|i| d.cards[i].clone()))
    }

    /// After a successful poll: a Queued/halted/skipped card Azure DevOps no longer returns is flagged and never worked on.
    pub fn mark_off_board(&self, seen: &HashSet<i64>) -> Result<usize> {
        self.update(|d| {
            let mut n = 0;
            for c in d.cards.iter_mut() {
                if ["Queued", "NeedsInput", "Failed", "Skipped"].contains(&c.state.as_str()) && c.ado_state != "Not on board" && !seen.contains(&c.number) {
                    c.ado_state = "Not on board".into();
                    c.approved = false;
                    n += 1;
                }
            }
            Ok(n)
        })
    }

    pub fn all(&self) -> Result<Vec<CardRow>> {
        Ok(sorted(&self.data()?.cards))
    }

    pub fn next_queued(&self, approved_only: bool, work_states: &[String]) -> Result<Option<CardRow>> {
        Ok(sorted(&self.data()?.cards).into_iter().find(|c| {
            c.state == "Queued"
                && (!approved_only || c.approved)
                && (work_states.is_empty() || c.ado_state.is_empty() || work_states.contains(&c.ado_state))
        }))
    }

    pub fn approve(&self, number: i64, on: bool, work_states: &[String]) -> Result<()> {
        self.update(|d| {
            let i = must_get(d, number)?;
            let r = &d.cards[i];
            if r.state != "Queued" {
                bail!("card {number} is {}; only Queued cards can be approved (use `queue retry` for a NeedsInput/Failed/Skipped card first)", r.state);
            }
            if on && !work_states.is_empty() && !r.ado_state.is_empty() && !work_states.contains(&r.ado_state) {
                bail!("card {number} is in '{}' in Azure DevOps; it is shown, not worked on", r.ado_state);
            }
            if on && !r.links.is_empty() {
                bail!("card {number} already has a {} linked in Azure DevOps; it is left alone", r.links);
            }
            d.cards[i].approved = on;
            Ok(())
        })
    }

    pub fn running(&self) -> Result<Vec<CardRow>> {
        Ok(self.data()?.cards.into_iter().filter(|c| c.state == "Running").collect())
    }

    /// All unresolved blocking cards (NeedsInput/Failed/Skipped not yet acknowledged), in queue order.
    pub fn blockers(&self) -> Result<Vec<CardRow>> {
        let d = self.data()?;
        Ok(sorted(&d.cards).into_iter().filter(|c| is_blocker(&d, c)).collect())
    }

    /// Atomic transition; with `expect`, only applies if the card is in that state.
    pub fn set_state(&self, card_id: i64, state: &str, u: Upd) -> Result<bool> {
        if !STATES.contains(&state) {
            bail!("invalid state {state}");
        }
        self.update(|d| Ok(apply(d, card_id, state, &u)))
    }

    pub fn ack_blocker(&self, card_id: i64) -> Result<()> {
        self.update(|d| {
            d.acked.insert(card_id);
            Ok(())
        })
    }

    /// Acknowledge every current blocker so the queue continues. Cards keep their state.
    pub fn resume(&self) -> Result<usize> {
        self.update(|d| {
            let ids: Vec<i64> = d.cards.iter().filter(|c| is_blocker(d, c)).map(|c| c.id).collect();
            d.acked.extend(ids.iter().copied());
            Ok(ids.len())
        })
    }

    pub fn user_skip(&self, number: i64) -> Result<String> {
        self.update(|d| {
            let i = must_get(d, number)?;
            let (id, state, removed) = (d.cards[i].id, d.cards[i].state.clone(), d.cards[i].reason.as_deref() == Some(REMOVED));
            if state == "Running" || state == "Done" {
                bail!("card {number} is {state}; cannot skip");
            }
            if removed {
                return Ok(state);
            }
            apply(d, id, "Skipped", &Upd { reason: Some("Skipped by user"), ..Default::default() });
            d.acked.insert(id);
            Ok(state)
        })
    }

    pub fn set_ado_state(&self, number: i64, ado_state: &str) -> Result<()> {
        self.update(|d| {
            for c in d.cards.iter_mut().filter(|c| c.number == number) {
                c.ado_state = ado_state.to_string();
                c.approved = false;
            }
            Ok(())
        })
    }

    /// Take a card off the dashboard for good: parked as Skipped ('Removed by user') and hidden.
    pub fn remove(&self, number: i64) -> Result<String> {
        self.update(|d| {
            let i = must_get(d, number)?;
            let (id, state) = (d.cards[i].id, d.cards[i].state.clone());
            if state == "Running" || state == "Done" {
                bail!("card {number} is {state}; cannot remove");
            }
            apply(d, id, "Skipped", &Upd { reason: Some(REMOVED), ..Default::default() });
            d.acked.insert(id);
            Ok(state)
        })
    }

    /// Put a NeedsInput/Failed/Skipped card back in the queue (keeps its session id).
    pub fn requeue(&self, number: i64, work_states: &[String]) -> Result<()> {
        self.update(|d| {
            let i = must_get(d, number)?;
            if !BLOCKING.contains(&d.cards[i].state.as_str()) {
                bail!("card {number} is {}; only NeedsInput/Failed/Skipped can be retried", d.cards[i].state);
            }
            check_open(&d.cards[i], number, work_states, "retried")?;
            back_to_queue(d, i);
            Ok(())
        })
    }

    /// Your typed answer for a NeedsInput/Failed card: it goes back in the queue and its Claude session resumes with the text.
    pub fn give_answer(&self, number: i64, text: &str, work_states: &[String]) -> Result<()> {
        let text = text.trim();
        if text.is_empty() {
            bail!("the answer is empty");
        }
        self.update(|d| {
            let i = must_get(d, number)?;
            let r = &d.cards[i];
            if r.state != "NeedsInput" && r.state != "Failed" {
                bail!("card {number} is {}; only a NeedsInput/Failed card can be answered", r.state);
            }
            if r.session_id.as_deref().unwrap_or("").is_empty() {
                bail!("card {number} has no Claude session to continue; use Retry instead");
            }
            check_open(r, number, work_states, "continued")?;
            back_to_queue(d, i);
            d.cards[i].answer = crate::util::head_chars(text, 4000);
            d.cards[i].approved = true;
            Ok(())
        })
    }
}
