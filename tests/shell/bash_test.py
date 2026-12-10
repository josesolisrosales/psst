#!/usr/bin/env python3
"""Checks that shell/psst.bash preloads psst-bin's output into the next prompt's readline
buffer. Drives a real interactive bash through a pty (stdlib only) with a fake psst-bin.
Needs bash 4+; macOS's /bin/bash 3.2 is unsupported and is skipped.

Usage: python3 -I tests/shell/bash_test.py      exit 0 = pass (or skipped), 1 = fail
Set BASH_BIN to test a specific bash.
"""
import os
import pty
import select
import shutil
import stat
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
BASH = os.environ.get("BASH_BIN") or shutil.which("bash") or "bash"

version = subprocess.run(
    [BASH, "-c", "echo ${BASH_VERSINFO[0]} $BASH_VERSION"], capture_output=True, text=True
).stdout.split(maxsplit=1)
if not version or int(version[0]) < 4:
    print(f"SKIP: bash 4+ required (found {version[1].strip() if version else 'none'} at {BASH})")
    sys.exit(0)

FAKE = """#!/bin/sh
case "$*" in
  --setup) echo "SETUP OUTPUT"; exit 0 ;;
  *boom*) echo "psst: simulated failure" >&2; exit 3 ;;
esac
echo "echo hello from psst"
"""

tmp = tempfile.mkdtemp()
os.mkdir(os.path.join(tmp, "bin"))
fake = os.path.join(tmp, "bin", "psst-bin")
with open(fake, "w") as f:
    f.write(FAKE)
os.chmod(fake, os.stat(fake).st_mode | stat.S_IXUSR)

env = dict(os.environ, PATH=os.path.join(tmp, "bin") + ":" + os.environ["PATH"], TERM="xterm")
pid, fd = pty.fork()
if pid == 0:
    os.execvpe(BASH, [BASH, "--norc", "--noprofile", "-i"], env)


def read_for(secs, until=None):
    """Collect output for up to `secs`. Like a terminal, answer the ESC[5n status request
    with ESC[0n, which is what triggers the preload. Stop early once `until` is seen."""
    out = ""
    end = time.time() + secs
    while time.time() < end:
        if select.select([fd], [], [], 0.1)[0]:
            try:
                data = os.read(fd, 4096)
            except OSError:
                break
            if not data:
                break
            out += data.decode(errors="replace")
            if b"\x1b[5n" in data:
                os.write(fd, b"\x1b[0n")
            if until and until in out:
                break
    return out


def finish(code, msg):
    try:
        os.write(fd, b"exit\n")
    except OSError:
        pass
    shutil.rmtree(tmp, ignore_errors=True)
    print(msg)
    sys.exit(code)


read_for(1.0)
os.write(fd, f"PS1='READY> '; source {ROOT}/shell/psst.bash\n".encode())
read_for(1.0)

# 1) success: the command is on the next prompt line, and Enter runs it
os.write(fd, b"psst list things\n")
shown = read_for(5.0, until="READY> echo hello from psst")
if "READY> echo hello from psst" not in shown:
    finish(1, f"FAIL: command was not preloaded (screen: {shown!r})")
os.write(fd, b"\r")
ran = read_for(5.0, until="hello from psst")
if "hello from psst" not in ran:
    finish(1, f"FAIL: Enter did not run the preloaded command (screen: {ran!r})")

# 2) failure: nothing is preloaded, so Enter runs nothing
os.write(fd, b"psst boom\n")
read_for(1.5)
os.write(fd, b"\r")
after = read_for(1.5)
if "hello from psst" in after:
    finish(1, f"FAIL: a failed psst must not preload anything (screen: {after!r})")

# 3) flags (--setup, --config, --help) show their output instead of preloading it
os.write(fd, b"psst --setup\n")
setup_out = read_for(5.0, until="SETUP OUTPUT")
if "SETUP OUTPUT" not in setup_out or "READY> SETUP OUTPUT" in setup_out:
    finish(1, f"FAIL: psst --setup output must be printed, not preloaded (screen: {setup_out!r})")

finish(0, f"PASS: bash {version[1].split('(')[0].strip()} preloads the command and does nothing on failure")
