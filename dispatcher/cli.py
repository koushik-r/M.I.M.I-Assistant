"""CLI:  py -m dispatcher [--config FILE] switch on|off|status | queue list|status | lock"""
import argparse
import sys

from . import switch
from .config import ConfigError, load_config
from .lock import RunLock
from .logsetup import setup_logging
from .queue_db import Queue


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(prog="dispatcher")
    ap.add_argument("--config")
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("switch")
    s.add_argument("action", choices=["on", "off", "status"])
    q = sub.add_parser("queue")
    q.add_argument("action", choices=["list", "status", "resume", "skip", "retry", "approve", "unapprove"])
    q.add_argument("number", nargs="?", type=int, help="card number (skip / retry / approve / unapprove)")
    md = sub.add_parser("mode", help="auto = work every queued card; manual = only cards you approved")
    md.add_argument("value", nargs="?", choices=["auto", "manual", "status"], default="status")
    sub.add_parser("lock")
    dc = sub.add_parser("doctor", help="preflight checks (read-only)")
    dc.add_argument("--online", action="store_true", help="also run the WIQL query against Azure DevOps")
    cp = sub.add_parser("companion", help="desktop companion on/off (independent of the offline switch)")
    cp.add_argument("action", choices=["on", "off", "status", "quit", "setup"])
    cp.add_argument("--name", help="setup: the companion's name (e.g. Mimi)")
    cp.add_argument("--hotkey", help="setup: global hotkey, e.g. F8 or Control+Alt+C")
    ms = sub.add_parser("music", help="control the companion's music player (she dances while it plays)")
    ms.add_argument("action", choices=["play", "pause", "toggle", "next", "prev", "status"])
    sub.add_parser("start", help="start the dispatcher loop and Mimi in the background (what Mimi.exe runs)")
    sub.add_parser("stop", help="stop the dispatcher loop and Mimi (refuses while a card is running)")
    sub.add_parser("plan", help="preview env/branch resolution for queued cards (read-only)")
    rc = sub.add_parser("run-card", help="process ONE queued card now (Stage 4 testing)")
    rc.add_argument("number", type=int)
    rn = sub.add_parser("run", help="process the queue (and with --loop, also poll) until stopped")
    rn.add_argument("--loop", action="store_true")
    rn.add_argument("--mock", help="JSON file of cards instead of Azure DevOps (testing)")
    p = sub.add_parser("poll")
    p.add_argument("--mock", help="JSON file of cards instead of Azure DevOps")
    p.add_argument("--loop", action="store_true", help="poll every queue.poll_interval_minutes")
    a = ap.parse_args(argv)
    try:
        cfg = load_config(a.config, strict=(a.cmd in ("poll", "run-card", "run", "doctor") and not getattr(a, "mock", None)))
    except ConfigError as e:
        print(f"config error: {e}", file=sys.stderr)
        return 2
    log = setup_logging(cfg, console=False)

    if a.cmd == "switch":
        if a.action == "status":
            print("ON (automation active)" if switch.is_on(cfg) else "OFF (poller and worker idle)")
        else:
            switch.set_switch(cfg, a.action == "on")
            log.info("offline switch set %s", a.action.upper())
            print(f"switch {a.action.upper()}")
    elif a.cmd == "mode":
        from .manual import get_mode, set_mode
        if a.value != "status":
            set_mode(cfg, a.value)
            log.info("queue mode set to %s", a.value)
        m = get_mode(cfg)
        print(f"mode: {m} ({'only cards you approve are worked on' if m == 'manual' else 'every queued card is worked on'})")
    elif a.cmd == "queue" and a.action in ("resume", "skip", "retry", "approve", "unapprove"):
        qd = Queue(cfg.db_path)
        try:
            if a.action == "resume":
                n = qd.resume()
                log.info("queue resume: %d blocker(s) acknowledged", n)
                print(f"resumed; {n} blocked card(s) acknowledged")
            else:
                if a.number is None:
                    print(f"queue {a.action} needs a card number", file=sys.stderr); return 2
                if a.action in ("approve", "unapprove"):
                    qd.approve(a.number, on=(a.action == "approve"), work_states=cfg.work_states)
                    log.info("card %s %sd by user", a.number, a.action)
                    print(f"card {a.number} {a.action}d")
                elif a.action == "skip":
                    was = qd.user_skip(a.number)
                    log.info("card %s skipped by user (was %s)", a.number, was)
                    print(f"card {a.number} skipped (was {was})")
                else:
                    qd.requeue(a.number, work_states=cfg.work_states)
                    log.info("card %s re-queued by user", a.number)
                    print(f"card {a.number} re-queued")
        except ValueError as e:
            print(str(e), file=sys.stderr); return 1
    elif a.cmd == "queue":
        qd = Queue(cfg.db_path)
        rows = qd.all()
        if a.action == "list":
            for r in rows:
                mark = "*" if r["approved"] and r["state"] == "Queued" else " "
                print(f"{r['number']:>8}{mark}r{r['revision']:<3} {r['state']:<10} {r['type']:<7} "
                      f"{r['branch'] or '-'}  {r['reason'] or ''}")
            if not rows:
                print("(empty)")
        else:
            counts = {}
            for r in rows:
                counts[r["state"]] = counts.get(r["state"], 0) + 1
            print(counts or "(empty)")
            b = qd.blockers()
            print(f"HALTED at card {b[0]['number']} ({b[0]['state']}): {b[0]['reason'] or b[0]['summary'] or ''}"
                  if b else "not halted")
            if b:
                from .diagnose import explain
                label, hint = explain(b[0]["state"], b[0]["reason"], b[0]["summary"], b[0]["needs"])
                print(f"  waiting for: {label}" + (f"\n  next step: {hint.replace('<n>', str(b[0]['number']))} (Mimi buttons, or `queue retry|skip {b[0]['number']}`)" if hint else ""))
    elif a.cmd == "run-card":
        from .summary import SummaryWriter
        from .worker import process_card
        if not switch.is_on(cfg):
            print("offline switch is OFF; not starting"); return 1
        qd = Queue(cfg.db_path)
        row = qd.get(a.number)
        if row is None or row["state"] != "Queued":
            print(f"card {a.number} is not Queued"); return 1
        setup_logging(cfg, console=True)
        w = SummaryWriter(cfg.summary_file)
        w.run_started()
        print(process_card(cfg, qd, row, w))
        w.run_ended()
    elif a.cmd == "run":
        from .scheduler import drain, run_loop
        from .sources import AdoSource, MockSource
        from .summary import SummaryWriter
        setup_logging(cfg, console=True)
        qd, w = Queue(cfg.db_path), SummaryWriter(cfg.summary_file)
        if a.loop:
            from .launcher import loop_lock
            lk = loop_lock(cfg)
            if not lk.acquire():
                print("dispatcher loop is already running")
                return 0
            try:
                run_loop(cfg, qd, MockSource(a.mock) if a.mock else AdoSource(cfg), w)
            except KeyboardInterrupt:
                pass
            finally:
                lk.release()
        else:
            print(drain(cfg, qd, w))
    elif a.cmd in ("start", "stop"):
        from . import launcher
        lines = launcher.start(cfg, a.config) if a.cmd == "start" else launcher.stop(cfg)
        print("\n".join(lines))
    elif a.cmd == "plan":
        from .guard import Skip, plan_card
        for r in Queue(cfg.db_path).all():
            if r["state"] != "Queued":
                continue
            try:
                p = plan_card(r["type"], r["number"], r["title"], r["environment"],
                              cfg.default_environment_by_type)
                note = " (Production -> UAT)" if p.env.production_to_uat else ""
                print(f"{r['number']:>8} {p.env.effective:<8} base={p.base or 'staging|master (by repo)':<22} "
                      f"{p.branch}{note}")
            except Skip as e:
                print(f"{r['number']:>8} SKIP: {e}")
    elif a.cmd == "poll":
        from .poller import poll_forever, poll_once
        from .sources import AdoSource, MockSource
        qd = Queue(cfg.db_path)
        src = MockSource(a.mock) if a.mock else AdoSource(cfg)
        if a.loop:
            setup_logging(cfg, console=True)
            try:
                poll_forever(cfg, qd, src)
            except KeyboardInterrupt:
                pass
        else:
            print(poll_once(cfg, qd, src))
    elif a.cmd == "companion":
        from . import companion as comp
        try:
            if a.action == "status":
                st = comp.status(cfg)
                print("companion: not running" if st is None else
                      f"companion: {'ON' if st.get('on') else 'OFF'} (running, {st.get('unread', 0)} unread alert(s))")
            elif a.action == "setup":
                path, changes = comp.setup_config(cfg, a.name, a.hotkey)
                print(f"updated {path}: {changes}")
                print("Restart the companion for it to take effect.")
            elif a.action == "quit":
                comp.quit_app(cfg)
                log.info("companion quit")
                print("companion quit")
            else:
                on = a.action == "on"
                note = ""
                if on and not comp.is_running(cfg):
                    note = f" ({comp.launch(cfg)})"
                if comp.is_running(cfg):
                    comp.set_enabled(cfg, on)
                elif not on:
                    note = " (it is not running, so nothing to turn off)"
                log.info("companion switch set %s", a.action.upper())
                print(f"companion {a.action.upper()}{note}")
        except comp.CompanionError as e:
            print(str(e), file=sys.stderr)
            return 1
    elif a.cmd == "music":
        from . import companion as comp
        try:
            st = comp.status(cfg) if a.action == "status" else comp.music(cfg, a.action)
            if st is None:
                print("companion: not running")
            else:
                m = st.get("music") or {}
                print(f"music: {'playing' if m.get('playing') else 'stopped'}"
                      + (f" - {m['title']}" if m.get("title") else "") + f" ({m.get('count', 0)} song(s) in the playlist)")
        except comp.CompanionError as e:
            print(str(e), file=sys.stderr)
            return 1
    elif a.cmd == "doctor":
        from .doctor import run_doctor
        res = run_doctor(cfg, online=a.online)
        for level, msg in res:
            print(f"[{level:<4}] {msg}")
        return 1 if any(l == "FAIL" for l, _ in res) else 0
    elif a.cmd == "lock":
        l = RunLock(cfg.lock_path)
        print("free" if not l.path.exists()
              else ("stale" if l.is_stale() else f"held by PID {l.holder()}"))
    return 0


if __name__ == "__main__":
    sys.exit(main())

