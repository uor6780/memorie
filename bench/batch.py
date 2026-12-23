"""Runs several cases, three at a time, and starts nothing more after a usage limit.

python3 batch.py <work dir> A-plain-1 B-plain-1 ...
"""
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from threading import Event

stop = Event()


def one(case):
    if stop.is_set():
        return print(case, "not started: usage limit")
    code = subprocess.run([sys.executable, str(Path(__file__).with_name("run.py")), sys.argv[1], *case.split("-")]).returncode
    if code:
        stop.set()


with ThreadPoolExecutor(3) as pool:
    list(pool.map(one, sys.argv[2:]))
