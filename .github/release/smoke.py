#!/usr/bin/env python3
"""Checks that a target's built executables run: vcc checks this repository,
and ide and grove serve their pages.

    smoke.py <directory with the executables>

grove runs in a repository made for it, so it leaves nothing in this one.
"""

import contextlib
import os
import pathlib
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[2]


def get(url):
    with urllib.request.urlopen(url, timeout=10) as r:
        return r.read()


@contextlib.contextmanager
def serving(exe, cwd):
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        addr = "127.0.0.1:%d" % s.getsockname()[1]
    child = subprocess.Popen([exe, "--addr", addr], cwd=cwd, stdin=subprocess.DEVNULL)
    try:
        for _ in range(100):
            if child.poll() is not None:
                sys.exit(f"smoke: {exe} exited with {child.returncode}")
            with contextlib.suppress(OSError):
                socket.create_connection((addr.split(":")[0], int(addr.split(":")[1])), 1).close()
                break
            time.sleep(0.2)
        else:
            sys.exit(f"smoke: {exe} didn't listen on {addr}")
        yield "http://" + addr
    finally:
        child.kill()
        child.wait()


def main():
    bins = pathlib.Path(sys.argv[1]).resolve()
    exe = lambda name: str(bins / (name + (".exe" if os.name == "nt" else "")))
    subprocess.run([exe("vcc"), "check"], cwd=ROOT, check=True)
    with serving(exe("ide"), ROOT) as url:
        assert b"<html" in get(url + "/").lower(), "ide's page"
        assert b"src/" in get(url + "/api/sources"), "ide's sources"
    # On Windows a killed server can hold its directory a moment longer.
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as repo:
        git = ["git", "-c", "user.name=smoke", "-c", "user.email=smoke@localhost", "-c", "commit.gpgsign=false"]
        subprocess.run([*git, "init", "-q", "-b", "main"], cwd=repo, check=True)
        subprocess.run([*git, "commit", "-q", "--allow-empty", "-m", "first"], cwd=repo, check=True)
        subprocess.run([exe("grove"), "help"], cwd=repo, check=True, stdout=subprocess.DEVNULL)
        with serving(exe("grove"), repo) as url:
            assert b"<html" in get(url + "/").lower(), "grove's page"
            assert b'"main"' in get(url + "/api/ideas"), "grove's tree"
    print("vcc, ide and grove run")


if __name__ == "__main__":
    main()
