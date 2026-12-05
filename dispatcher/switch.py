"""Offline switch. ON = automation active; OFF = poller and worker do nothing.

The flag is a file: present means OFF. A missing file means ON, so a deleted flag
cannot silently stop the automation (use `switch status` to check explicitly).
Turning OFF never interrupts a running card; the worker checks the switch only
before starting the next card.
"""
from pathlib import Path


def is_on(cfg) -> bool:
    return not Path(cfg.switch_path).exists()


def set_switch(cfg, on: bool) -> None:
    p = Path(cfg.switch_path)
    if on:
        p.unlink(missing_ok=True)
    else:
        p.write_text("off\n", encoding="utf-8")
