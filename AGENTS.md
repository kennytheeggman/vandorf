# Working in this repository

Work happens in ideas. An idea is a branch with a worktree of its own (see
[grove](docs/grove.md)), and one agent works in it.

- **Edit, build and commit only in your own idea**: the one whose worktree
  you were started in. Reading others is fine.
- **Never work on HEAD.** HEAD is the repository's own checkout (usually
  `dev`): read it, but don't edit, build or commit there.
- **Commit your work in your idea by default**, without asking, once it's
  done and checked. Don't push it: pushing and opening a pull request need
  the user's say-so.
- **Hand anything else off.** However small the change, if it isn't your
  own idea's task, give it to an agent in an idea of its own.

## Writing vandorf

vcc and grove are written in vandorf. Before you change a `.sys` file, read
[skills/vandorf/SKILL.md](skills/vandorf/SKILL.md); the other directories in
`skills/` are for one task each, such as adding a proc or fixing a check
error. [Contributing](docs/contributing.md) has how to build and test.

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
     starting another: `"$GROVE_BIN" prompt <id> "<the task>"`. If you
     can't reach it, or can't tell whether there is one (`list --json` has
     each node's `agent`), ask the user.
3. Tell the user which idea has the work, and leave it to that agent.

The agent you start knows nothing of your conversation, so the prompt must
stand on its own:

- the task, and why it's wanted
- the decisions already made, and which of them are the user's
- what's done so far, and what's left
- how to check it
- what needs the user's approval first, such as pushing (committing in the
  idea doesn't)

Without `$GROVE_BIN`, use `grove` if it's on the PATH. If there's neither,
or grove isn't running (`acp` needs it), ask before changing anything.

## Opening a pull request

Open an idea's pull request with grove, never with `gh pr create` or on
GitHub's site. From the idea's worktree, with everything committed:

`"$GROVE_BIN" open-pr --title "<title>" --body-file <file>`

- It does what the map's **Open PR** button does: renames the idea's branch
  (to a slug of its name, or `--branch <name>`), pushes it, opens the pull
  request into its parent's branch, and turns the idea's node into the pull
  request's. One opened any other way leaves the node an idea.
- Don't push the branch first: grove refuses a name that's already on the
  remote.
- The worktree stays where it is. Push later commits from it with
  `"$GROVE_BIN" push`, not `git push`.
- If `$GROVE_BIN` names a file that's gone, use `grove` from the PATH, or
  the one built in your worktree (`rs/target/debug/grove`). If `open-pr`
  fails, tell the user why; don't fall back to `gh`.

Questions and reading need no idea. Merging an idea is left to people.
