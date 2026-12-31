# grove, for agents

grove keeps work as a tree. HEAD is the repository's own checkout; pull
requests being viewed and ideas grow from it. An **idea** is a branch with a
worktree of its own, and one agent usually works in it. You're in the node
whose worktree you were started in: `"$GROVE_BIN" current` says which.

Run grove as `"$GROVE_BIN" <command>`, which works whatever your PATH is.
Every command takes `--json`. `"$GROVE_BIN" help` lists them all. If the
repository's own instructions (AGENTS.md, CLAUDE.md) say otherwise about any
of this, follow them.

Edit, build and commit in your own worktree only. Reading others is fine.

## Hand work out

    "$GROVE_BIN" branch "cache lookups" --acp --prompt "<the task>" --json

makes an idea from your node's last commit, starts an agent in it, and
prints the idea's `id`. Commit first what the new idea should build on; add
`--from HEAD` for work that doesn't build on yours.

The agent knows nothing of your conversation. Its prompt has to say: the
task and why, what's been decided and by whom, how to check the result, to
commit it in its idea, and what needs a person's approval.

Look at `"$GROVE_BIN" list` before branching: if an idea for the work exists,
use it. `[agent ..]` marks those with an agent.

- With an agent in it: `"$GROVE_BIN" prompt <id> "<text>"`. It reads it as it
  would a person's message, so say who you are and who asked.
- Without one: `"$GROVE_BIN" acp --idea <id> --prompt "<the task>"`.

## Wait for it

    "$GROVE_BIN" wait <id> --timeout 30m

blocks until the idea's agent has stopped, so **run it in the background**, one
per idea, and go on with something else. Don't poll `list` in a loop.

| Exit | Means | Then |
|---|---|---|
| 0 | done: its turn is over, and so are its background jobs | read what it said; see below |
| 1 | attention: it needs a permission, or failed | read its chat; a permission is for a person to give, so tell the user |
| 2 | gone: the idea was discarded or merged, or its pull request was merged or isn't viewed any more | stop waiting |
| 3 | timed out: it's still working, or waiting on a job of its own, which it names | wait again, or look at its chat |
| 4 | grove isn't reachable | tell the user |
| 5 | an error, such as an idea with no agent | read the message |
| 6 | waiting, only with `--until turn`: its turn is over, but a background job of its runs on | see below |

An agent whose turn is over may still have a job in the background, such as a
test run, and go on by itself when that ends. `wait` waits for all of it: for
"done", which it says up to 30 s after a job's end, in case the agent goes on.
**A job that never ends, such as a dev server, is never done**, so always give a
`--timeout`. When a server is meant to keep running, use `--until turn`: it
returns at the end of the turn, jobs or not.

**Done means it has stopped, not that the work is finished.** It fires every
time the agent stops, also to ask you something. So, each time:

1. `"$GROVE_BIN" chat <id>` prints what it last said.
2. If it asked something, or isn't finished: answer with `"$GROVE_BIN" prompt
   <id> "<text>"`, and `wait` again. A plain `wait` is right: it won't return
   for the turn before.
3. If it says it's finished, check the work itself.

Don't answer for the user what only they can decide: ask them.

## Collect the result

The result is the idea's branch, not what its agent says about it. The idea's
worktree and branch are in `"$GROVE_BIN" current --idea <id> --json`.

    git log --oneline HEAD..<branch>     # its commits
    git diff HEAD...<branch>             # what it changed since it branched
    git -C <worktree> status --short     # what it hasn't committed

(HEAD here is git's: your own last commit, if the idea was branched from your
node. Otherwise use its parent's branch.) Run its checks before you rely on
it, and tell the user which idea has what.

## What's left to people

grove refuses these from an agent. Don't work around it with git or gh:

- merging an idea (into its parent) or a pull request (`merge`);
- discarding an idea (`discard`), or unviewing a pull request in a way that
  discards the ideas on it (`unview --yes`).

Say it's ready, and what you'd do with it. Pushing (`push`) and opening a pull
request (`open-pr`) work for agents, but others see them: do them only when the
user, or the repository's instructions, said to.

## Your own idea

- `"$GROVE_BIN" rebase` moves it onto its parent's latest commit. On a conflict,
  resolve it, `git add` the files, then `"$GROVE_BIN" rebase --continue`.
- `"$GROVE_BIN" open-pr --title "<title>" --body-file <file>` opens its pull
  request, pushing the branch itself. Don't push first or use `gh pr create`:
  the node would stay an idea.
- `"$GROVE_BIN" rename "<name>"` names it for what it's become.
- Never `wait` for your own idea, also not in the background, nor for one whose
  agent waits for yours: neither would ever be done.
- A `wait` you run in the background is a job of yours. Until it ends your idea
  is waiting too, for whoever waits for you, and isn't rebased onto its parent.
