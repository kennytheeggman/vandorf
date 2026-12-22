# Working in this repository

Work happens in ideas. An idea is a branch with a worktree of its own (see
[grove](docs/grove.md)), and one agent works in it.

- **Edit, build and commit only in your own idea**: the one whose worktree
  you were started in. Reading others is fine.
- **Never work on HEAD.** HEAD is the repository's own checkout (usually
  `dev`): read it, but don't edit, build or commit there.
- **Hand anything else off.** However small the change, if it isn't your
  own idea's task, give it to an agent in an idea of its own.

## Handing work off

1. Run `"$GROVE_BIN" current` to see which node you're in. If it's the idea
   for this task, do the work there: there's nothing to hand off.
2. Otherwise look for an idea for it with `"$GROVE_BIN" list`.
   - **There's none**: make one, with an agent in it:
     `"$GROVE_BIN" branch "<what it's for>" --acp --prompt "<the task>"`.
     It branches from the node you're in; add `--from HEAD` for work that
     doesn't build on that node's.
   - **There's one, with no agent working in it**: start one there:
     `"$GROVE_BIN" acp --idea <id> --prompt "<the task>"`.
   - **An agent is already working in it**: message that agent instead of
     starting another. If you can't reach it, or can't tell whether there
     is one, ask the user.
3. Tell the user which idea has the work, and leave it to that agent.

The agent you start knows nothing of your conversation, so the prompt must
stand on its own:

- the task, and why it's wanted
- the decisions already made, and which of them are the user's
- what's done so far, and what's left
- how to check it
- what needs the user's approval first, such as committing or pushing

Without `$GROVE_BIN`, use `grove` if it's on the PATH. If there's neither,
or grove isn't running (`acp` needs it), ask before changing anything.

Questions and reading need no idea. Merging an idea is left to people.
