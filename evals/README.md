# Evals

Whether an agent with the guide and the skills ([`skills/`](../skills)) can
write vandorf. Each task is a small project and something to do in it; what the
agent did is checked by building it, running tests it didn't see, and matching
the shape of its graph.

| Task | Skill |
|---|---|
| `from-scratch` | the guide alone: a command line tool in an empty directory |
| `add-proc` | `vandorf-add-proc` |
| `extract-proc` | `vandorf-extract-proc` |
| `add-route` | `vandorf-add-route` |
| `fix-check` | `vandorf-fix-check` |
| `add-backend` | `vandorf-add-backend` |

## Checking the tasks

```
python3 evals/run.py
```

runs no model. It checks that each task's `solution/` passes its checks and
that its `start/` doesn't. It needs vcc built, Python 3, Rust and Go.

## Running them

**This runs a model, once for each task and run, which costs money.** The agent
also runs commands on your machine, in a temporary directory but not confined to
it, so mind what you let it do.

```
python3 evals/run.py --agent '<command>' [--runs 3] [--no-skills] [task...]
```

`<command>` is any shell command that reads the task from its stdin and does it
in the current directory, such as

```
claude -p --allowedTools Read Edit Write Glob Grep Skill 'Bash(vcc *)' 'Bash(cargo *)' 'Bash(go *)' 'Bash(curl *)'
```

Each run gets a fresh project, set up with `vcc init`. `--no-skills` leaves that
out, to compare: what the guide and skills add is the difference between the
two. An agent isn't consistent, so take a few `--runs` before reading much into
one. The projects and each agent's output (`<task>-run<n>.log`) are kept where
the last line says, to see what went wrong.

## A task

`tasks/<name>/`:

- `prompt.md`: what the agent is asked, on its stdin. It names what the checks
  need (procs, paths) and doesn't say which skill to use.
- `start/`: the project it starts from; an empty one if there's none.
- `hidden/`: files put in the project before it's checked, such as tests.
- `solution/`: files that, over `start/`, do the task.
- `checks.json`: beyond `vcc check` and `vcc test`, which always have to
  succeed, any of:
  - `{"graph": "<Proc>", "has": [..], "lacks": [..], "why": ".."}`: patterns in
    what `vcc graph` prints (every proc if it's `""`);
  - `{"run": "<command>", "out": "<pattern>"}`: a command that has to exit 0 and
    print that;
  - `{"serve": "<executable>", "requests": [..]}`: requests to a server, and the
    JSON each has to answer with.
