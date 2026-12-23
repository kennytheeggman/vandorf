#!/usr/bin/env python3
"""Evals of the guide and skills for agents: tasks in vandorf, and their checks.

  evals/run.py                     checks the checks, with no model: each task's
                                   solution must pass, and its start must not
  evals/run.py --agent '<cmd>'     has an agent do the tasks, and checks what it
                                   did. This runs a model, which costs money.

See README.md.
"""

import argparse
import concurrent.futures
import json
import os
import pathlib
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request

HERE = pathlib.Path(__file__).resolve().parent
VCC = HERE.parent / "rs/target/debug/vcc"


def sh(cmd, cwd, timeout=600, stdin=None):
    """Runs a shell command in cwd: its exit status and output."""
    env = {**os.environ, "PATH": f"{VCC.parent}{os.pathsep}{os.environ['PATH']}"}
    try:
        p = subprocess.run(cmd, shell=True, cwd=cwd, env=env, input=stdin, text=True, timeout=timeout,
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        return p.returncode, p.stdout
    except subprocess.TimeoutExpired:
        return -1, f"timed out after {timeout} s"


def tail(text, n=15):
    return "\n".join(text.strip().splitlines()[-n:])


def serve(check, cwd):
    """Starts a server the build made, makes the requests, and compares the JSON."""
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        addr = f"127.0.0.1:{s.getsockname()[1]}"
    exe = cwd / check["serve"]
    if not exe.exists():
        return f"there's no {check['serve']}"
    server = subprocess.Popen([exe, "--addr", addr], cwd=cwd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(100):
            try:
                socket.create_connection(tuple([addr.split(":")[0], int(addr.split(":")[1])]), 1).close()
                break
            except OSError:
                time.sleep(0.05)
        for r in check["requests"]:
            path = r.get("get") or r["post"]
            body = json.dumps(r["body"]).encode() if "post" in r else None
            try:
                got = json.load(urllib.request.urlopen(f"http://{addr}{path}", body, timeout=10))
            except (OSError, ValueError) as e:
                return f"{path}: {e}"
            if got != r["want"]:
                return f"{path}: got {got}, want {r['want']}"
    finally:
        server.kill()
        server.wait()
    return None


def failures(task, cwd):
    """What's wrong with the project in cwd as an answer to the task."""
    code, out = sh("vcc check", cwd)
    if code != 0:
        return [f"vcc check fails:\n{tail(out)}"]
    # The tests the agent didn't see go in only now.
    if (task / "hidden").exists():
        shutil.copytree(task / "hidden", cwd, dirs_exist_ok=True)
    bad = []
    code, out = sh("vcc test", cwd)
    if code != 0:
        bad.append(f"vcc test fails:\n{tail(out)}")
    for c in json.loads((task / "checks.json").read_text())["checks"]:
        if "graph" in c:
            code, out = sh(f"vcc graph {c['graph']}", cwd)
            if code != 0:
                bad.append(f"vcc graph {c['graph']}: {tail(out)}")
                continue
            bad += [f"the graph doesn't have /{r}/: {c['why']}" for r in c.get("has", []) if not re.search(r, out, re.M)]
            bad += [f"the graph has /{r}/: {c['why']}" for r in c.get("lacks", []) if re.search(r, out, re.M)]
        elif "serve" in c:
            why = serve(c, cwd)
            if why:
                bad.append(why)
        else:
            code, out = sh(c["run"], cwd)
            if code != 0:
                bad.append(f"{c['run']}: exits {code}\n{tail(out)}")
            elif "out" in c and not re.search(c["out"], out.strip()):
                bad.append(f"{c['run']}: printed {out.strip()!r}, not /{c['out']}/")
    return bad


def project(task, name, args):
    """A fresh project with the task's start, set up as vcc init does."""
    cwd = pathlib.Path(args.out) / f"{task.name}-{name}"
    if cwd.exists():
        sys.exit(f"{cwd} is there already: give another --out")
    cwd.mkdir(parents=True)
    if (task / "start").exists():
        shutil.copytree(task / "start", cwd, dirs_exist_ok=True)
    if not args.no_skills:
        code, out = sh("vcc init", cwd)
        assert code == 0, out
    return cwd


def verify(task, args):
    """Whether the task's checks tell its solution from its start."""
    cwd = project(task, "solution", args)
    shutil.copytree(task / "solution", cwd, dirs_exist_ok=True)
    bad = failures(task, cwd)
    if not failures(task, project(task, "start", args)):
        bad.append("the start passes: the checks don't check the task was done")
    return bad


def attempt(task, n, args):
    """Has the agent do the task, and checks it."""
    cwd = project(task, f"run{n}", args)
    sh("git init -q", cwd)
    began = time.time()
    code, out = sh(args.agent, cwd, args.timeout, (task / "prompt.md").read_text())
    (cwd.parent / f"{cwd.name}.log").write_text(out)
    bad = failures(task, cwd)
    if code != 0:
        bad.insert(0, f"the agent exits {code}: {tail(out, 3)}")
    print(f"  {cwd.name}: {time.time() - began:.0f} s", flush=True)
    return bad


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("tasks", nargs="*", help="only these tasks")
    p.add_argument("--agent", help="a shell command that does the task on its stdin in the current directory")
    p.add_argument("--runs", type=int, default=1, help="how often an agent does each task")
    p.add_argument("--no-skills", action="store_true", help="without vcc init, to see what the guide and skills add")
    p.add_argument("--timeout", type=int, default=1800, help="seconds an agent has for a task")
    p.add_argument("--jobs", type=int, default=3, help="how many run at once")
    p.add_argument("--out", help="where the projects go (kept); a temporary directory by default")
    args = p.parse_args()
    if not VCC.exists():
        sys.exit(f"{VCC} isn't built: see docs/contributing.md")
    args.out = args.out or tempfile.mkdtemp(prefix="vandorf-evals-")
    tasks = [t for t in sorted((HERE / "tasks").iterdir()) if t.is_dir() and (not args.tasks or t.name in args.tasks)]
    unknown = set(args.tasks) - {t.name for t in tasks}
    if unknown:
        sys.exit(f"no task {', '.join(sorted(unknown))}")
    jobs = [(t, n) for t in tasks for n in range(args.runs if args.agent else 1)]
    with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
        results = list(pool.map(lambda j: attempt(*j, args) if args.agent else verify(j[0], args), jobs))
    for (t, n), bad in zip(jobs, results):
        print(f"{'FAIL' if bad else 'ok  '} {t.name}{f' #{n}' if args.runs > 1 else ''}")
        for b in bad:
            print("     " + b.replace("\n", "\n     "))
    print(f"{sum(not b for b in results)} of {len(results)} passed; the projects are in {args.out}")
    sys.exit(any(results))


if __name__ == "__main__":
    main()
