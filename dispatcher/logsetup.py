import logging
import sys
from logging.handlers import RotatingFileHandler


def setup_logging(cfg, console: bool = True) -> logging.Logger:
    log = logging.getLogger("dispatcher")
    if log.handlers:
        return log
    log.setLevel(logging.INFO)
    fmt = logging.Formatter("%(asctime)s %(levelname)s %(message)s")
    fh = RotatingFileHandler(cfg.log_path, maxBytes=2_000_000, backupCount=5, encoding="utf-8")
    fh.setFormatter(fmt)
    log.addHandler(fh)
    if console and sys.stderr is not None:   # pythonw (scheduled task) has no console
        sh = logging.StreamHandler()
        sh.setFormatter(fmt)
        log.addHandler(sh)
    return log
