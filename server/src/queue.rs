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
    pub info: String,
    pub output: String,
    pub phase: String,
    pub run_at: String,
    pub answer: String,
}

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

fn rank(ty: &str) -> u8 {
    match ty { "Story" => 1, "Bug" => 2, "Defect" => 3, "Issue" => 4, _ => 99 }
}

/// Position of a value in a priority list; values that are not listed (or an empty list) sort after the listed ones.
fn priority_index(list: &[String], value: &str) -> usize {
    list.iter().position(|p| p.eq_ignore_ascii_case(value)).unwrap_or(list.len())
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

    pub fn ingest(&self, c: &Card) -> Result<&'static str> {
        self.update(|d| {
            if d.cards.iter().any(|x| x.number == c.number && x.revision == c.revision) {
                for x in d.cards.iter_mut() {
                    if x.number == c.number && x.revision == c.revision && x.state == "Queued" && x.links != c.links {
                        x.links = c.links.clone();
                    }
                    if x.number == c.number && !c.info.is_empty() && x.info != c.info {
                        x.info = c.info.clone();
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
                    x.info = c.info.clone();
                    x.ado_state = c.ado_state.clone();
                    return Ok("updated");
                }
                if !c.ado_state.is_empty() {
                    for x in d.cards.iter_mut().filter(|x| x.number == c.number) {
                        x.info = c.info.clone();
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
                links: c.links.clone(), info: c.info.clone(), ado_state: c.ado_state.clone(), ..Default::default()
            });
            Ok("new")
        })
    }

    pub fn get(&self, number: i64) -> Result<Option<CardRow>> {
        let d = self.data()?;
        Ok(latest(&d, number).map(|i| d.cards[i].clone()))
    }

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

    /// The next card to work on. In Auto mode priority types come first (in the order listed), then priority states (in the order listed);
    /// cards that tie keep the usual order (type, then when it was assigned). In Manual mode (`approved_only`) the person chooses which cards
    /// to start, so the priorities are not used. With no priorities set nothing changes.
    pub fn next_queued(&self, approved_only: bool, work_states: &[String], prio_types: &[String], prio_states: &[String]) -> Result<Option<CardRow>> {
        let mut ready: Vec<CardRow> = sorted(&self.data()?.cards).into_iter().filter(|c| {
            c.state == "Queued"
                && (!approved_only || c.approved)
                && (work_states.is_empty() || c.ado_state.is_empty() || work_states.contains(&c.ado_state))
        }).collect();
        if !approved_only {
            ready.sort_by_key(|c| (priority_index(prio_types, &c.ty), priority_index(prio_states, &c.ado_state)));   // stable: ties keep the order above
        }
        Ok(ready.into_iter().next())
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

    pub fn blockers(&self) -> Result<Vec<CardRow>> {
        let d = self.data()?;
        Ok(sorted(&d.cards).into_iter().filter(|c| is_blocker(&d, c)).collect())
    }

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::Card;

    fn card(number: i64, ty: &str, ado_state: &str, assigned: &str) -> Card {
        Card { number, revision: 1, ty: ty.into(), title: format!("c{number}"), description: String::new(), acceptance: String::new(), environment: None,
               assigned_at: assigned.into(), links: String::new(), ado_state: ado_state.into(), info: String::new() }
    }

    #[test]
    fn priority_types_then_states_decide_which_card_is_next() {
        let dir = std::env::temp_dir().join(format!("wm-prio-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let q = Queue::open(&dir.join("summary.txt")).unwrap();
        // a New bug (assigned first) and a story that is already in Dev Doing
        q.ingest(&card(1, "Bug", "New", "2026-01-01T00:00:00Z")).unwrap();
        q.ingest(&card(2, "Story", "Dev Doing", "2026-01-02T00:00:00Z")).unwrap();
        q.ingest(&card(3, "Story", "New", "2026-01-03T00:00:00Z")).unwrap();
        let none: Vec<String> = vec![];
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        // no priorities: today's order (Story before Bug, then assigned date)
        assert_eq!(q.next_queued(false, &none, &none, &none).unwrap().unwrap().number, 2);
        // priority type Bug: the bug goes first
        assert_eq!(q.next_queued(false, &none, &s(&["Bug"]), &none).unwrap().unwrap().number, 1);
        // priority type Story + priority state Dev Doing: the Dev Doing story goes first, not the New one or the bug
        assert_eq!(q.next_queued(false, &none, &s(&["Story"]), &s(&["Dev Doing"])).unwrap().unwrap().number, 2);
        // priority state alone: Dev Doing first
        assert_eq!(q.next_queued(false, &none, &none, &s(&["dev doing"])).unwrap().unwrap().number, 2);
        // Manual mode: only the cards the person started are eligible, and the priorities are not used
        q.approve(1, true, &none).unwrap();
        q.approve(2, true, &none).unwrap();
        assert_eq!(q.next_queued(true, &none, &s(&["Bug"]), &none).unwrap().unwrap().number, 2);   // the usual order (Story first), not the priority (Bug first)
        assert_eq!(q.next_queued(false, &none, &s(&["Bug"]), &none).unwrap().unwrap().number, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
