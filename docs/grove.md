# grove

`grove`, built alongside vcc in `rs/`, is the idea tree (#17): a way to
explore several ideas at once in one git repository, each with its own
branch, worktree and terminals, and switch between them in one window. It
works on any git repository with a working directory, not just vandorf
projects.

```
cd some/repo
grove                        # http://127.0.0.1:8090
grove --addr 127.0.0.1:9000
```

## HEAD and pull requests

The middle of the map is **HEAD**: the branch checked out in the
repository's own worktree, a large blue node with a ring. Ideas branch from
it and merge into it. With a detached HEAD, ideas still branch from its
commit, but there's no branch to merge into. Its name and sections are kept
in `grove/root.toml`; the name is the branch's to begin with, and renaming
it changes only grove's name for it.

Around it, on the first ring, are the **viewed pull requests**: the ones on
GitHub you've chosen to see here, kept in grove's metadata (nothing on
GitHub changes by viewing one). A pull request's details (title, author,
head and base, checks, review, mergeability) are read with `gh pr list
--json`. Each hangs from what its base is: HEAD, if its base is HEAD's
branch, or the viewed pull request whose branch its base is, so stacked
pull requests stack on the map too. One whose base is neither hangs from
HEAD **loosely**, on a dashed edge; its tooltip names its base, and if
that's an open pull request its menu offers to view it.

A viewed pull request's id is `pr@<number>`, and on the command line
`#<number>`. It has a worktree with its branch checked out (the one it's
checked out in already, else one of grove's in `grove/worktrees/pr@<n>`),
sections of its own, and ideas: they branch
from it and merge into it, by fast-forwarding its local branch, which then
has commits to push.

### Pull requests need gh

Pull requests are **on** when `gh` (GitHub's command line,
https://cli.github.com) can tell which repository this is: `gh repo view
--json nameWithOwner` succeeds. grove checks when it starts and on every
refresh; in between, once it has found them on, the page's actions don't
ask again. Off, the map is HEAD and ideas only, and pull request commands
fail saying why: `gh not found`, `gh auth login` (gh isn't logged in to the
remote's host), or `no GitHub remote` (also when gh can't pick a repository:
`gh repo set-default`).

When a remote is on a GitHub host but gh can't serve it, the page says once
per run of grove, in a toast, what's missing: install gh, run `gh auth
login --hostname <host>`, or run `gh repo set-default`. **Don't show again**
turns that off for the repository (`toast_off` in `grove/prefs.toml`).

The page refreshes the viewed pull requests when grove starts, every
minute, when the window gets focus, and with the refresh button: grove
fetches, reads the open pull requests with gh, and stores each viewed one's
details. One that's no longer open goes (see
[When a pull request goes](#when-a-pull-request-goes)). The same refresh
fetches HEAD's upstream, with or without gh, and moves the tree along (see
[Following HEAD's upstream](#following-heads-upstream)).

### Viewing one

**Add a pull request** (the sidebar button, right-click HEAD, or
Alt+Shift+P) opens the picker: the open pull requests, stacked by base as a
tree, with a search (number, title, branch or author) and filters for the
author (me, anyone, or someone picked), the status (draft, review required,
approved, changes requested, checks failing) and when it was updated (the
last 30 days, or any time). The filters are remembered for the repository.
Pick one and **View** it: grove makes its node and worktree, which
starts with no sections. That takes a few seconds; the
picker stays open, its View button spinning, until the node is there, and
says why if it can't be. A branch of the repository's own, not yet a local
branch, is fetched from HEAD's remote and checked out by git, tracking the
remote branch; a local branch that was rebased here and not pushed is
checked out as it is; a fork's branch, or any other that's a local branch
already, is checked out by `gh pr checkout`, which asks GitHub for it again.

In a worktree grove made, a viewed pull request's base
(`refs/worktree/base`, what the IDE's Diff compares with, see
[#55](https://github.com/kennytheeggman/vandorf/issues/55)) is where its
branch meets its base branch (HEAD's remote's, else the local branch). It's
set when it's viewed and again on each refresh, so it follows pushes,
rebases and a new base branch, but it only moves forward while the old base
is still in the branch: one stacked on a pull request that's squash-merged
and retargeted keeps diffing as its own commits until it's rebased (which
the refresh does at once, unless it's held). HEAD has no base.

**Stop viewing** one by right-clicking it. It discards the ideas on it, as
discarding does, so the tree asks first, listing them, and nothing changes
if any of them, or its worktree, has changes that aren't committed, or a
rebase is in progress in its worktree. Its
worktree goes if grove made it, and its terminals stop. The pull request
and its branch stay as they are.

### Opening one from an idea

An idea hanging from HEAD or from a viewed pull request can become a pull
request into that parent's branch: right-click it for **Open pull
request**, or run `grove open-pr` in it. The dialog asks for:

- the **branch** to push it as: a slug of the idea's name to begin with,
  checked as you type to be a valid name that's free here and on the
  remote;
- the **title** (the idea's name) and the **description**;
- the **base**, shown but not editable: it's the parent's branch;
- whether it's a **draft**.

grove renames the idea's branch (`idea/<id>`) to it, pushes it to the
parent's remote, and runs `gh pr create --base <parent's branch>`. The
idea's node becomes the pull request's, keeping its name, sections,
worktree and terminals, and its ideas hang from it; its idea metadata goes.
If a step fails, what was done is undone. An idea on another idea can't be
opened as a pull request: merge it into its parent first.

### Merging one

**Merge pull request**, in a viewed one's menu, asks GitHub for its state
and shows its checks, review and mergeability, with:

- the **method**: squash, merge or rebase, those the repository allows,
  starting from the one last used (`merge_method` in `grove/prefs.toml`);
- **delete its branch**, on by default: here and on the remote, once it's
  merged.

It can't be merged while it's a draft, while it conflicts with its base, or
with commits here that aren't pushed; failing checks need the override.
A branch that was only rebased here (see
[Following HEAD's upstream](#following-heads-upstream)) has nothing GitHub
hasn't, so it can be merged without pushing it: GitHub merges the commits
it has.
grove runs `gh pr merge <n> --<method>`, then moves the open pull requests
stacked on it (those into its head branch) onto its base, with `gh pr edit
<n> --base <base>`, and the pull request then goes as below. Its branch is
deleted only after that: GitHub closes a pull request whose base branch is
deleted. If any of them can't be listed or moved, the branch is kept, here
and on the remote, and grove says which, so they stay open. The message says
which moved, such as `#8 now merges into main`.

Its branch is **pushed** and **pulled** from its menu (or `grove push`,
`grove pull`); grove never pushes it by itself. For each, grove records the
last head of the remote branch whose commits the local one has:

- **Pushing** after a rebase replaces the remote branch, with a lease on
  that very commit. If someone else has pushed since, it's refused: pull
  first.
- **Pulling** fast-forwards. A branch that was only rebased here moves to
  the remote branch's head instead, and the queue rebases it again. One with
  commits of its own as well gets just the new ones, replayed onto it (then
  pushing replaces the remote branch); if they conflict, it's left as it
  was. If the remote branch was itself force-pushed, grove can't tell what's
  new, so it refuses and says how to take it.

The tooltip, `grove list` and `grove current` say when a branch was
**rebased here, not pushed**, rather than count its old commits as ones to
pull. **Rebase onto <parent>** replays its branch onto its
parent's head, HEAD's or the pull request's it's stacked on.

### When a pull request goes

A viewed pull request merged on GitHub, by grove or anyone, goes the next
time grove sees it: its node goes (it has no history on the map), its
worktree closes if grove made it, and its terminals stop. grove fetches,
and its parent's branch follows its remote branch, in the parent's
worktree: HEAD's fast-forwards, when its base is HEAD's branch; the pull
request's it was stacked on takes the commits the merge put there, as
pulling it would, even if it was rebased here. Its ideas move onto that
parent and are queued to be rebased onto it, past its commits, even after a
squash, as any move is (see
[Following HEAD's upstream](#following-heads-upstream)). If
HEAD can't fast-forward (it has commits of its own, or changes in the
way), it's flagged for attention instead, and the ideas move without a
rebase, flagged too. If a pull request can't take the new commits (it's
busy, or they conflict), it waits until it's pulled, and the ideas on it
with it. A pull request stacked on the merged one moves with
its base: merged by grove, it's retargeted onto the merged one's base before
the branch is deleted (see [Merging one](#merging-one)), and hangs from the
new base as soon as the merge is done; merged elsewhere, it's up to GitHub,
and the next refresh hangs it from the new base.

One closed without merging goes the same way, but its ideas, and those
under them, are discarded, as stopping viewing it would: not deleted, so
each can be restored from the history. Restored, one that was on the pull
request goes to HEAD (the others stay on their parents), and is queued at
once, so it's rebased there: only its own commits are replayed, not the
closed pull request's. One whose worktree, or one of whose ideas, has
changes that aren't committed stays, flagged, until they're committed or
removed; so does one with a rebase in progress in its worktree, until it's
finished or aborted.

### From pins

grove's pins (#35) are moved over the first time grove reads a repository
that has them: the checked-out branch's pin gives HEAD its name and
sections; a branch pin with an open pull request (when pull requests are
on) becomes that viewed pull request, keeping its name and sections; and
the other pins are dropped, grove's worktrees for them closed if they're
clean. Ideas hang from HEAD or from the viewed pull request they fork from.
`grove pin` and `grove unpin` are gone.

## Ideas

An idea is a local branch `idea/<id>` with its own worktree. Each is
branched from HEAD, a viewed pull request or another idea, at its head, and
its base (`refs/worktree/base`, see #16) is set to the commit it was
branched at, and moved to the new fork each time it's rebased. The IDE's
Diff compares with it
([#55](https://github.com/kennytheeggman/vandorf/issues/55)): what the idea
changed, not what its parent has done since. An idea moved without a
rebase keeps its fork, so it still diffs as its own commits. HEAD or the pull request at the top of an idea's line is **its
top**.

- **Branch** from any node: the branch button in the sidebar,
  Alt+Shift+N, or right-click a node. The new idea starts with
  no sections: open the ones you want from the line under its name.
- **Discard** removes the idea's worktree, and those of every idea under
  it, stops their terminals and the interiors and agents started for them,
  and keeps their branches, so each can be **restored**; an agent
  section's chat loads again in a restored idea. If any of them has changes
  that aren't committed, nothing is discarded. A restored idea is queued to
  follow its parent (see
  [Following HEAD's upstream](#following-heads-upstream)); one whose parent
  was a pull request no longer viewed goes to HEAD.
- **Delete permanently** is in a discarded or merged node's right-click
  menu in the history view. It removes the branch, remaining worktree and sessions, and
  idea metadata. Delete any child ideas first. Git protects uncommitted
  changes in a remaining worktree.
- **Merge** an idea into its parent (see [Merging](#merging)).
- **Open a pull request** from an idea on HEAD or on a pull request (see
  [Opening one from an idea](#opening-one-from-an-idea)).
- **Rename** any node: for HEAD and a pull request, only grove's name for
  it.

Everything is private to the machine. grove keeps its metadata in the
common git directory (`git rev-parse --git-common-dir`), under `grove/`:

```
grove/root.toml           HEAD's name and sections
grove/prs/<number>.toml   a viewed pull request: its details from gh, its
                          local branch, fork point and last remote head,
                          name and sections
grove/ideas/<id>.toml     an idea: name, parent, fork point, sections
grove/worktrees/<id>/     ideas' worktrees, and pull requests' that grove
                          made (pr@<number>)
grove/prefs.toml          the picker's filters, the last merge method,
                          toast_off
grove/interiors.toml      the repository's interiors and agents (optional)
grove/lock                held while a file is written
```

The tree is rebuilt from git each time it's read: a branch `idea/<x>` made
by hand (or an idea whose parent is gone) hangs from the node it forks
from, HEAD or the viewed pull request whose head has the most of its
commits, or HEAD when that's unclear; an idea whose worktree was removed
outside grove shows as discarded; one whose own commits are all in its top
(merged by hand) shows as merged; and the page catches up every few
seconds. Reading the tree never calls gh: a pull request's details are
those the last refresh stored.

### Merging

An idea is **based** on its parent (HEAD, a pull request or an idea) when
it's built on the parent's latest commit (its fork is the parent's head).
An idea merges into its parent and nothing further: one on another idea
merges into that idea, and HEAD doesn't move until that one is merged in
its turn. Merging takes an idea that's on its parent's head, so it's a
fast-forward and can't conflict:

1. Its parent's branch (HEAD's, an idea's, or the pull request's local
   branch) fast-forwards to the idea, in the parent's worktree, so its
   files change too; git refuses if that would overwrite changes there. A
   detached HEAD has no branch, so its ideas can't be merged, and nor can a
   pull request's or an idea's while a rebase is in progress in its
   worktree. A parent that's an idea has to be
   [idle](#following-heads-upstream) too: grove refuses while it has any
   changes that aren't committed, or an agent's turn or background job
   running there (`grove merge`, run outside grove, can't see agents). A
   pull request's branch then has commits to push.
2. The idea is **merged**: its worktree closes, its terminals stop, its
   branch stays. It leaves the map (the history button shows it), and its
   parent's tooltip lists it.
3. Its children become its parent's.
4. Every other idea under its parent is queued to be rebased onto its own,
   and the queue runs outwards, parents first, so the parent's whole tree
   comes onto its new head (see
   [Following HEAD's upstream](#following-heads-upstream)). An idea that
   isn't idle waits, and one that conflicts is left exactly as it was, in
   red; the merge's message names both, with why. An idea whose commits
   are all in its parent already (merged some other way, such as with git
   by hand) is left alone: it's merged, and replaying its commits would
   only copy them. Its children go to its parent, as if grove had merged
   it. An idea merged only partly that way replays just the commits its
   parent hasn't.

An idea not on its parent's head can't merge until it's rebased. Merging one
(the tree's **Merge** or `grove merge`) tests it first with `git
merge-tree`, so a conflict with its parent shows, naming the files, before
anything is attempted. To rebase one by hand, right-click it for **Rebase
onto <parent>**, which undoes itself on a conflict. An agent in the idea
can do it with `grove rebase`, which stops on a conflict for it to
resolve, then `grove rebase --continue`. Either way, once it succeeds, its
children are queued to follow it. A rebase only moves the idea's own
branch, so it's safe for agents; merging and discarding are people's. A
pull request isn't merged into anything here: it's merged on GitHub (see
[Merging one](#merging-one)).

### Following HEAD's upstream

grove keeps the tree on the branch it's built on. On the minute's refresh
(see [Pull requests need gh](#pull-requests-need-gh)), it fetches the
remote of HEAD's upstream (`git fetch <remote>`), and if HEAD's branch is
only behind its upstream, fast-forwards it in the repository's own
worktree. HEAD comes first: if it can't fast-forward, because changes that
aren't committed are in the way or it has diverged from its upstream,
nothing below it moves, and HEAD shows why (a yellow ring while it waits
for the changes, red when it has diverged). A detached HEAD, or a branch
with no upstream, follows nothing.

Viewed pull requests follow their parents (HEAD, or the one they're stacked
on) by the same rules as ideas, before the ideas on them: they wait until
they're idle, and a conflict holds them and what's on them. Only the local
branch moves: **nothing is pushed** until you push it. Each run of the queue
takes every one that's behind. grove records the parent's commit each is
built on, so one stacked on a branch that was itself rebased replays only
its own commits; one moved onto another base on GitHub keeps all of them,
unless the one it was on was merged. Some aren't moved:

- one whose remote branch has commits the local one never had (someone
  else's, say) is held, and what's on it, until you pull it: it needs
  attention, in red as a conflict does;
- one with merge commits past its fork, which a rebase would flatten, losing
  what they resolved: it needs attention, likewise, until you rebase it by
  hand;
- one whose branch is HEAD's: it shows as behind. The ideas on it, and on one
  with merge commits, follow their branches all the same;
- one whose base isn't HEAD's branch or a viewed pull request's.

When something moves, its ideas are rebased outwards along the tree, one
level at a time. There are no checks on a timer: events put ideas in a
**queue**, and the queue runs parents first.

- **Queued by:** HEAD moving after a fetch; a merge grove made or saw (an
  idea merged into its parent, a pull request that went); a rebase that
  succeeded, which queues that idea's children; a finished `grove
  rebase --continue` (or **Rebase onto <parent>**), likewise; and an idea
  being restored. The queue lives in memory, so when grove starts, its
  first run, whatever sets it off, checks HEAD against its upstream first
  (fetching, and fast-forwarding it or holding what's below it), so
  nothing is rebased onto a HEAD that's about to move, and then queues
  every active idea once to rebuild it.
- **Idle:** an idea is rebased only when it's idle: no turn or background
  job of an agent's is running there, its worktree has no changes that aren't committed, and
  no rebase or merge is going on there. grove never stashes. A turn runs
  from its prompt until the agent answers it or exits, however long that
  takes, and also while it waits for a permission. A turn the agent starts
  by itself counts too, and so does a background job of its, where it says
  so. Only
  [agents over ACP](#agents-over-acp) count: grove doesn't see one run in a
  terminal.
- **Busy:** an idea that isn't idle waits, its subtree with it. Its last
  running turn or job ending puts it back in the queue; changes being committed or
  removed are found on the next minute's refresh.
- **Conflict:** the idea and its subtree leave the queue; its siblings
  carry on. The conflict is remembered by the heads it was found between,
  its parent's and its own, so it isn't tried again until one of them
  moves. grove does nothing else: resolve it however you like (a terminal
  in the idea, an agent, `grove rebase`, or **Rebase onto <parent>**), and
  once that succeeds its children are queued.

Agents' writes don't go through grove, so there's no lock for them to
respect; the window in which a rebase could meet one is kept small
instead. The rebase is tested with `git merge-tree --write-tree`, which
also names the files of a conflict, and the rebased commits are built with
`git replay`, neither touching the worktree. Then grove checks the idea is
still idle and its branch hasn't moved, and moves its branch and worktree
in one `git reset --keep`, which refuses rather than overwrite a change
made meanwhile. With a git older than 2.44 (no `git replay`), or commits
`git replay` can't replay (merges), the idea is rebased in its worktree
instead, and the rebase undone on a conflict.

## The window

- **The map** (left): HEAD in the middle, the viewed pull requests and
  HEAD's ideas on the first ring, and each node on a ring by its depth.
  There are no labels: hover any node for its tooltip: its name, status,
  branch and head, and how its work stands with git; for a pull request
  `#42` and its title, author, head → base, checks, review and
  mergeability; and which ideas were merged into it.
  Click a node to show it: it and its line back to HEAD are highlighted,
  and the map pans only if the node is off screen. The map never turns.
  Double-clicking the map, or the target button, sees the whole map again.
  Drag or scroll to pan, pinch or Ctrl+scroll to zoom.
  Right-click a node for what it can do (below). The history button shows
  merged and discarded ideas. The sidebar can be resized, and hidden
  (Alt+Shift+B). Merging, discarding, stopping viewing and permanent
  deletion ask for confirmation. Enter confirms and Escape cancels.

  **How it's laid out.** The rings are evenly spaced. Ring 1 shares the
  whole circle, by the leaves under each node, ordered by depth (how many
  rings a subtree reaches) to fit the pane, which is taller than it's wide:
  the deepest at the top, the second deepest at the bottom, then
  alternating top and bottom towards the sides, so the shallowest end up at
  the left and right. Further out, a parent's children stay in its
  **slice** of the next ring, between its **boundary points**: where the
  line through the parent, perpendicular to the one from HEAD, crosses that
  ring, at the parent's bearing ± arccos((n−1)/n) on ring n (±60° on ring
  2, ±48° on ring 3). Where neighbouring parents' slices overlap, the
  overlap is split between them by the leaves under them, so families never
  interleave. Inside its share, a parent's children are spread by leaves and
  balanced around the parent's bearing: the first and last are equally far
  either side of it, and an only child is on it, so chains run straight
  out. Staying inside the share comes first, so a family squeezed by its
  neighbours can be off balance. Depth decides only the order: the deeper a
  child's subtree, the nearer it goes to the vertical (up or down, whichever
  is nearer the parent), where it can. When a share is too narrow for
  its children at the minimum gap (28 px), the rings get wider, never the
  slice. Ties are broken by id, so the same tree always lays out the same
  way.

  The layout changes only when the **topology** does: the drawn nodes or
  their parents (an idea branched, discarded, restored, merged or deleted;
  a pull request viewed, no longer viewed or gone; children moving to a new
  parent; the history button). Nodes then move to their new places. Showing
  a node, agents' status, renames, commits and rebases onto the same parent
  move nothing. Showing a merged or discarded node doesn't draw it: it's on
  the map only while the history button is on.

  Every node is a circle whose **form** says how its work stands with git,
  so work that exists only on this machine stands out:

  | Circle | Work |
  |---|---|
  | Empty, just the outline | none: the same as its parent |
  | A solid centre, with a gap inside the outline | only here: changes that aren't committed (new files too), or commits that aren't pushed |
  | Filled | all of it committed and pushed |
  | A ring inside the outline | behind the remote, with nothing to commit or push |

  Work that's only here wins: a node both ahead of its remote and behind it
  (a pull request just rebased, say), or behind with uncommitted changes,
  has the solid centre. The tooltip has the details in words: "uncommitted
  changes", "3 commits to push, 2 to pull", "rebased here, not pushed". The remote is the branch's
  upstream, as last fetched, and being behind it is separate from being
  behind the parent, which shows on the edge (below).

  - An idea has no remote until it's a pull request (unless you push its
    branch by hand), so one with any work of its own has the solid centre.
  - So has HEAD while its branch has no upstream.
  - A pull request's branch with no upstream (a fork's, say), or a detached
    HEAD, has nothing to compare with: it's filled unless it has
    uncommitted changes, and the tooltip says so.
  - A merged idea is empty, its commits being in what it merged into; a
    discarded one, dashed and faded, keeps a solid centre if its branch has
    commits, which deleting it would lose.

  The map looks again every five seconds, and at once when grove itself
  changes something.

  A node's **colour** says the rest, and never changes the form. An idle
  idea is gray, and so is a working one, inside its spinner. The shown node
  has a blue halo.

  A node shows what its agent is doing, as grove sees it over ACP (see
  [Agents over ACP](#agents-over-acp)): a spinner while it's **working**, a
  still, dotted ring while it's **waiting** on a background job with its turn
  over (there's nothing to acknowledge: viewing it changes nothing),
  amber with a pulse when it needs **attention**, green when it's **done**.
  The spinner shows on a red node too, while an agent works on its conflict.
  Once someone views the idea, a done report's node looks idle again (gray),
  and an attention report's turns a quieter blue. That
  acknowledgment applies across windows and reloads until the agent reports
  again. HEAD is the largest blue node, with a ring. A pull request is a
  blue node with an outer arc for its checks: green passing, red failing,
  amber pending, none without checks; a draft's node is a paler blue.

  How an idea or a pull request follows its parent (see
  [Following HEAD's upstream](#following-heads-upstream)) shows on the edge
  to it; what needs someone also marks the node:

  | State | Edge | Node |
  |---|---|---|
  | Up to date | gray, solid | as usual |
  | Behind, in the queue | gray, dotted | as usual |
  | Behind, waiting for it to be idle | yellow, broken | as usual |
  | Behind, conflict | red, broken | red |
  | A pull request with commits on GitHub to pull first | red, broken | red |
  | A pull request behind, to rebase by hand (it has merge commits) | red, broken | red |

  A red node needs attention, as an agent's amber does, and turns a quieter
  red once someone has shown it, until the conflict changes; a rebase
  stopped on a conflict in the idea is red too, until it finishes or is
  aborted. A rebase never turns a node amber: amber is an agent, an
  interior, or a pull request that went asking for attention. HEAD is red
  when it has diverged from its upstream, and has a yellow ring while
  changes are in the way of its fast-forward. The tooltip says why in
  words: "waiting for the agent to finish", "waiting for uncommitted
  changes", "conflicts in: a.rs, b.rs", "GitHub has commits this branch never had: pull
  them", "HEAD has diverged from
  origin/dev". A gray dashed edge is a pull request whose base isn't
  viewed.
- **Sections** (right): under a slim bar with the shown node's name and its
  [Build, Run and Test](#build-run-and-test) buttons, its
  interiors, stacked, each with a
  header like VS Code's sidebar views. Click a header to collapse or expand
  it (several can be open at once, sharing the height), drag headers to
  reorder them, and close one with its ×, which ends its terminal or its
  agent's chat (see [Agents over ACP](#agents-over-acp)); nothing else done
  to a section does. To open another, collapse every
  section: a line under them lists the interiors to pick from.

Each node keeps its own sections, their order and which are expanded. Switching keeps the last four ones' sections alive, hidden, so
switching back is instant.

A browser opens only about 6 connections to a host, for all its tabs, and a
long poll holds one. So a terminal or an agent's chat holds one only while
it's on screen: expanded, in the node shown, in the browser's shown tab.
Otherwise it reads what there is every 2 s, without waiting, which keeps its
header's title, and that it exited, up to date; shown again, it reads the
rest at once. The page itself holds one more, for changes to the tree. (Five
or more sections expanded together in the node shown, or that many over
several windows, can still use them all up.)

| Shortcut | |
|---|---|
| Alt+Shift+N | Branch a new idea from the shown node |
| Alt+Shift+P | Add a pull request: the picker |
| Alt+Shift+↑ / ↓ | Show the previous or next node in the tree |
| Alt+Shift+B | Show or hide the tree |

What each node's menu has:

| | HEAD | Pull request | Idea |
|---|---|---|---|
| Branch from here | yes | yes | yes |
| Rename (grove's name for it) | yes | yes | yes |
| Add a pull request | yes | | |
| View #<base> (a loose one's open base) | | yes | |
| Rebase onto its parent | | yes | when behind |
| Push, Pull | | yes | |
| Open on GitHub | | yes | |
| Merge | | Merge pull request (on GitHub) | into its parent |
| Open pull request | | | on HEAD or a pull request |
| Stop viewing (discarding its ideas) | | yes | |
| Discard, Restore, Delete permanently | | | yes |

## Build, Run and Test

The bar over the sections has an icon button for each action the shown node's
worktree configures, in a `grove.toml` at its root:

```toml
[actions]
build = "make"
run   = "make serve"
test  = "make test"
```

- Each is optional: one that isn't there has no button, and with no file, or
  no `[actions]`, there are none.
- Each is one line for the shell. Clicking its button types it into one of
  the node's terminals, picked as `grove run` does: the first one at its
  prompt, else a new one.
- The file is the worktree's own, so each idea can change it, and HEAD's and
  a viewed pull request's count too. Edits, committed or not, show within
  5 seconds.
- **Look before you click** on someone else's branch: the button's tooltip
  shows its name and command. Nothing in the file runs without a click.
- A file that can't be read, or has anything else in it, gives no buttons:
  the bar says it has an error, and why in the tooltip, or on a click.
- There are no buttons where terminals aren't offered (when grove isn't on a
  loopback address).

## Interiors

An interior renders one worktree in an iframe. Three are built in:

- **terminal**: a shell on a pty in the idea's worktree, served by grove
  itself, with grove's directory first on the `PATH` (see
  [Finding grove](#finding-grove)). A section keeps its terminal's id, so
  reloading the page reattaches to it, but only to a terminal grove opened
  in that node's worktree since it started. Ids start again when grove
  does, so an id kept from before a restart may be another node's terminal
  by now; the section starts a new terminal instead.
- **ide**: vandorf's IDE on the idea's worktree, one process per idea
  (`ide --addr 127.0.0.1:{port}`). Interiors are started with grove's own
  directory first on the `PATH`, so this finds the `ide` built next to
  `grove`.
- **claude**: a chat with Claude on grove's agent page, over ACP
  (`npx -y @agentclientprotocol/claude-agent-acp`, so it needs Node), one
  section a session, one process for every idea. Other agents come from manifests, each offered beside
  it (see [Agents over ACP](#agents-over-acp)).

The others come from manifests, the user's (`$XDG_CONFIG_HOME/grove/interiors.toml`,
else `~/.config/grove/interiors.toml`) and then the repository's
(`grove/interiors.toml` in the common git directory), which wins for a name
both have. A manifest can replace the `ide` and `claude` entries, not the
terminal's:

```toml
[agent.codex]
acp = "npx -y @agentclientprotocol/codex-acp"

[agent.opencode]
acp = "opencode acp"
shared = true                 # one process for every idea, a session each

[interior.notebook]
mode  = "shared"               # one process for every idea
start = "jupyter lab --no-browser --port {port}"
open  = "{url}/lab/tree/{idea}"
```

- `[agent.<name>]` has `acp`, the command that runs the agent speaking
  ACP on its stdio, with the shell, in the idea's worktree; and `shared`
  (`false` by default, also for a manifest's own `claude`), whether one
  process serves every idea. Share only an agent that works in each
  session's `cwd`: one that works where it was started would edit the wrong
  files. It must close sessions (`session/close`), or it's turned away. An agent is
  listed with the interiors (mode `agent`) and opens in grove's agent page.
  A name is an interior's or an agent's, not both.
- `mode`: `per-worktree` (the default) starts a process for each idea, in
  its worktree; `shared` starts one, in the main worktree, for every idea.
- `start` runs with the shell. With `{port}` in it, grove picks a free port
  and waits for the process to listen on it; without, it waits for the
  process to print an `http://` or `https://` URL. Either way it waits up to
  30 seconds.
- `open`, by default `{url}`, is where each section points.
- Placeholders: `{port}`, `{worktree}`, `{idea}`, `{base}` (the commit the
  idea was branched at) and `{repo}` (the main worktree), and `{url}` in
  `open`. Values are shell-quoted in `start` and percent-encoded in `open`.

An interior must allow framing by grove's origin (no `X-Frame-Options:
deny` or `frame-ancestors` that leaves it out).

### Agents over ACP

An agent section is a chat with any agent that speaks
[ACP](https://agentclientprotocol.com), the Agent Client Protocol:
JSON-RPC, a message a line, over the stdio of a process grove starts. One
bridge in grove serves every agent, and one page (`web/grove_agent.html`,
at `/agent`) shows the chat: your messages as bubbles, the agent's as
markdown (tables, task lists and code blocks with a copy button; links open
only for http, https and mailto, and nothing it writes becomes HTML), its
thinking and tool calls as one-line labels that open to show the rest
(diffs and output), shimmering while they're under way, a running tool
call with a spinner and a clock, a run of tool calls with nothing between
them as one label saying what they did ("Read 3 files, ran 2 commands",
from each call's kind, the one running beside it) that opens to show them, and a Thinking row whenever the agent is
working on nothing it has shown yet (a model's thought often comes late,
summarized, or not at all), how long each turn took, its plan and
permission prompts.
Below it is the box to type in, which stays open while a turn runs, and
under the text, as in Claude's apps, **+** to attach, the session's mode,
a ring for the context used (tokens and cost on hover), the model picker,
and **Stop** and **Send**. The picker says the model, its effort if it isn't
the default, and ⚡ in fast mode; it opens a menu of the models, each with
a submenu of efforts, and fast mode as a switch. These are ACP's session
config options (by category: model, thought_level, speed), so any agent
that has them gets them; an agent's other options are selects of their
own. Images and files can be attached with **+**,
pasted, or dropped on the page: images go as image blocks (scaled down to
2000 pixels a side, or under 4 MB), text files (up to 1 MB) and PDFs (up to
20 MB) embedded in the prompt as resources, under an `attachment:` URI, as
far as the agent says it takes them (`promptCapabilities`). A sent message
shows what it carried. The section's title
is the session's as the agent names it (`session_info_update`), else the
agent's name.

- **One process per agent per idea**, in its worktree, or **one for every
  idea** for an agent that's shared (Claude, and those whose manifest says
  so), in the common git directory, which is no idea's; with grove's
  environment as interiors have it (`$GROVE_BIN`, `$GROVE_URL`,
  `$GROVE_TOKEN`, grove's directory first on the `PATH`), started when a
  section first needs it and initialized (ACP version 1; grove offers
  `fs`, no terminals, and `session.compaction`). **Each section is a session** on it: a new one
  (`session/new`) when the section is opened from the picker, its id then
  kept in the section, in the idea's metadata (`session` in its
  `[[sections]]`). Opening the section again after grove restarts, or after
  the agent exits, starts the agent and loads the session
  (`session/load`), which replays the chat: the same for every agent, with
  no session files to search and no resume command lines. An agent that
  can't load sessions (no `loadSession`) says so instead. An idea's own
  process stops when the idea is discarded or merged, or with grove; on a
  shared one, just the idea's sessions are closed (`session/close`, which for
  Claude ends the session's `claude` and the commands it was running), and
  the others go on. If a shared process exits, every idea's chats on it
  stop, and each opens again as above, on one new process. A turn cut off
  mid tool call isn't carried on. Each agent runs in a process group of
  its own, so stopping it stops what it started, which puts it out of reach
  of the terminal's Ctrl+C. So on SIGINT, SIGTERM or SIGHUP grove kills
  every agent's group (SIGKILL) and then dies of the signal as before. That
  handler takes no lock and waits for nothing, so no agent can keep grove
  from exiting. It's installed only for a signal whose action is the
  default: one ignored (under `nohup`, say) stays ignored. Killed with
  SIGKILL, grove can't do this: its agents see their stdin close instead,
  which asks them to exit. An idea branched from one starts fresh
  chats in its sections.
- **Closing a chat.** A section's × closes its session, as `session/close`:
  its turn ends, its permission requests are answered as cancelled, its
  background jobs no longer count, and for
  Claude its `claude` process exits, with the commands it was running. The
  other sessions go on, and so does the agent's process. An agent that
  doesn't offer `session/close` has just the turn cancelled; the session
  stays in its process, idle, until that stops. A section closed while its
  chat is still opening has it closed once it's open. Only the × does this:
  a section that's collapsed, in a node that isn't shown, or on a page
  that's reloaded or left keeps its session running. Another window with the
  same chat says it was closed, and opens it again only if asked. The
  agent's own record of the chat (Claude's transcript) is kept. grove closes
  the session with the agent, and doesn't archive or delete it anywhere the
  agent lists it, such as claude.ai for a Claude with Remote Control on.
- **Whose a session is.** grove keeps each session's idea and worktree
  from the moment the agent names it (or before loading it). What a message
  may have grove read or write, and the node its status shows on, come from
  its session; one about a session grove doesn't have open gets no file and
  sets no status, and an idea's page can't reach another idea's session.
  That covers what an agent asks of grove. What it does itself, its shell
  and its edits, is bounded by its own permission prompts, shared or not.
- **Without npx.** npx asks the registry before each start. So for an agent
  run as `npx -y <package>` (named plainly, or at an exact version), grove
  keeps a copy of the package, and starts that. The first start is still
  npx's; behind each opened chat, at most once an hour, grove asks npm for
  the latest version and installs it for the next start, so a process
  that's running keeps its version until it exits or grove restarts. The
  copies are in `$XDG_CACHE_HOME/grove/agents` (`~/.cache/grove/agents`), a
  directory a version, since an agent may start programs from its package at
  any time; a version no grove runs any more is removed when a newer one
  comes. Claude's takes about 400 MB. They can be deleted: npx runs the
  agent until there's one again. Any other command, and every one on
  Windows, runs as it's written.
- **The stream.** The page reads only the bridge's stream of its session,
  by long polling from an offset as terminals are read (while it's on
  screen; see [above](#the-window)): what the agent
  sends (its `session/update`s, permission requests and answers) and what
  was sent to it (prompts, answers). A reload reads it from the start, so
  the chat, and a permission request still waiting, are there again. A new
  process starts a new stream (its `epoch`).
- **Compactions.** Where the agent summarized its context, the chat has a
  line across it, "Conversation compacted", that opens to show the summary.
  grove asks for these as updates of their own (`session.compaction`, then
  `compaction_update` and `compaction_summary_chunk`); without that,
  Claude's agent replays the summary as a message of yours.
- **Permissions.** The agent decides what needs asking (for Claude, its
  mode and its allow and deny rules); grove relays. A request shows in its
  section with the agent's options (allow once, allow always, reject once,
  reject always) and turns the node amber with what it wants to do; the
  turn waits for the answer. Stopping the turn answers it as cancelled, as
  ACP asks. A restart of grove cancels it, as the agent stops with grove.
  The session's modes (for Claude: Manual, Accept edits, Plan, Auto) are
  offered in a picker.
- **Files.** grove answers `fs/read_text_file` and `fs/write_text_file`
  itself, for absolute paths inside the session's idea's worktree only, once
  symlinks are resolved; anything else is turned down. It offers no
  terminals (`terminal/*`, turned down too, as are requests it doesn't
  know): agents run commands themselves and the page shows their output
  in the tool call. Otherwise grove enforces only what it does already:
  the agent has `$GROVE_TOKEN`, so it can't merge, discard or `unview
  --yes`.
- **The note.** An agent that takes additions to its system prompt, and says so
  (`sessionCapabilities.systemPrompt`, as Claude's does), is told with each
  session that it's in one of grove's ideas and to run `"$GROVE_BIN" help
  agents` before handing work out. Its own system prompt stays as it is
  (`mode: append`). An agent that doesn't say so isn't told: grove never adds
  to your prompts.
- **Status.** The bridge sets the node's status, from the messages it
  passes on, and nothing else says what an agent is doing:
  **working** while a turn runs, **attention** on a permission request, an
  error, a refusal or the agent exiting with something running, **waiting**
  when the last turn has ended but a background job of the agent's runs on
  (its message the job), **done** when nothing does (its message the stop
  reason when that isn't the turn simply ending, such as `cancelled`).
  There's nothing to set up. An agent run in a terminal shows no status.
- **Turns without a prompt.** Claude starts a turn by itself when a
  background job of its ends, say. It counts as any other: the node is
  working. A rebase waits for it, and for the jobs, which may be reading the
  worktree, as tests do. One that never ends, such as a dev server, holds
  the idea's rebases off until it's stopped. ACP version 1 has neither, so grove asks
  for them with an extension of JetBrains' (`asyncTasks`, under
  `_meta.jetbrains.air`), which Claude's and Codex's adapters have; from
  Codex's it's only the jobs. Without it, only prompted turns count. The
  adapter then takes grove for JetBrains' AIR, and leaves some things out of
  Claude's chats: the text of the files it reads and of searches given a
  path, and what its subagents write as they work. A job may end a moment
  before the turn it sets off, so the node can say done in between.

**Behaviours.** The bridge is split so its logic can later be a wasm
module or a plugin. The I/O is native (`src/grove/acp_io.rs`, behind the
`Acp` interface in `acp.sys`): the processes, the framing, the long poll and
the metadata. The behaviours are pure (`src/grove/acp_leaf.rs`, behind the
`Behaviour` interface in `behaviours.sys`): one hook, `on_message(direction,
msg, state) → (state, [msg])`, JSON in and out, the state passed in and
given back, no I/O. Every message passes it, in order, on one pump per
process, with a state for each idea on it, in (from the agent) and out (to
it); it can pass a message on, drop or change it, answer it, or emit grove
events: `{"grove": "status", ...}`, and `{"grove": "ended"}` when no turn
or background job of the idea's runs there any more, which lets a waiting rebase go ahead.
There's one behaviour so far, built in: the status above.

The page's routes, with the session's token, only where terminals are
offered:

- `POST /api/acp/open {idea, agent, session, section}`: the section's session (a new
  one for `""`; `section` is any name of the page's for the section, for
  `close`), started or loaded as above; answers `{session, title,
  modes, configOptions, prompt, agent, load}` (`prompt` the agent's
  `promptCapabilities`; modes and options as the agent last gave them), the
  title, for a session that isn't new, from
  `session/list` where the agent lists sessions: a loaded session's replay
  doesn't carry it.
- `GET /api/acp/read?idea=&agent=&session=&from=&epoch=&wait=`: the stream from an
  offset, waiting up to 20 s for something (`wait=0`: not at all): `{events: [{dir, msg, at}], next,
  epoch, closed}`, `at` when grove passed the message on (ms since the
  epoch), so a page can time a turn it didn't see start. For a session closed
  with its section and not opened since, `ended` is true.
- `POST /api/acp/prompt {idea, agent, session, prompt}`: a turn of ACP
  content blocks (text, image, resource, resource_link; others are left
  out), or `{.., text}` for text alone.
- `POST /api/acp/config {idea, agent, session, config, value}`: sets a
  session config option (`session/set_config_option`), such as the model;
  the options the agent gives back go on the stream as a
  `config_option_update`.
- `/api/acp/cancel {idea, agent, session}`, `/api/acp/permission {idea,
  agent, session, id, option}` (`""` cancels it) and `/api/acp/mode {idea,
  agent, session, mode}`.
- `POST /api/acp/close {idea, agent, session, section}`: closes the
  session, as above, answering once the agent has: the one last opened for
  `section`, else `session`; one still opening for `section` is closed when
  it's open. A session that isn't open, or is another idea's, is left alone,
  which is no error, and no agent is started for it.

Not yet: continuing a session started elsewhere (a `claude` in a
terminal), since nothing in ACP says whether another program has it open;
terminals (`terminal/*`); agents that outlive grove; elicitation and ACP's
unstable methods; more behaviours, and chaining them.

### Messages

Interiors and grove may talk by `postMessage`, all optional, each message
carrying `grove: 1`:

- **grove → interior:** `context` {idea, worktree, base, theme} when it
  loads (base is an idea's fork; "" for a pull request or HEAD, whose
  worktree's `refs/worktree/base` is the base, if any), `visible` {visible}
  as its section comes on screen (expanded, in the node shown) or leaves it,
  and
  `focus`.
- **interior → grove:** `ready`; `title` {title} for its header;
  `attention` {message}, a dot on its header and its idea's node until it's
  looked at; `session` {session}, from the agent page, kept in its section; `keys` {code, alt, shift, ctrl, meta} for the
  shortcuts it didn't use.

Interiors can't reach each other, or a terminal, through grove: there's no
message for it. An interior may show what a repository holds, and a script
that got into its page that way could otherwise run commands in your shell.
`run` {cmd} goes only from grove to its own terminal page, for the
[Build, Run and Test](#build-run-and-test) buttons.

## Commands, for agents

`grove` with a command works on the repository from the command line, so
an agent (Claude, say) in one of grove's terminals can grow the tree itself:

```
grove list                          # the tree; * marks this one, [..] how one follows its parent
grove current                       # this node: id, name, branch, worktree, and a pull request's state
grove branch "try a cache" --acp --prompt "make lookups cached"   # a new idea, with an agent in it
grove wait <idea>                   # until its agent is done or needs attention
grove chat <idea>                   # what it last said
grove prompt <idea> "now add tests" # its next turn
grove branch "on #42" --from '#42'  # from a viewed pull request
grove rename "cache, with eviction"
grove restore <idea>
grove run -- make test              # in this node's terminal at its prompt
grove run --idea <idea> --new "npm run dev"
grove acp --idea <idea> --prompt "make lookups cached"   # an agent's chat in it
grove rebase                        # onto its parent's latest commit
grove prs --author any --status failing    # the open pull requests
grove view 42                       # a node and a worktree for #42
grove open-pr --title "Cache lookups" --body-file notes.md --draft
grove push                          # this pull request's branch
grove merge '#42' --method squash   # people only
grove discard <idea>                # people only
grove help
grove help agents                   # the guide for agents
```

Each command runs in the node whose worktree it's in: HEAD in the
repository's own, a viewed pull request in the one its branch is checked
out in (or being rebased in, while a rebase is stopped there), an idea in its own. `--idea` (or `--from` for branch) names another:
`HEAD`, `#<number>` for a pull request, or an idea's id; a bare
`#<number>` argument does too. It makes the change itself, through git, gh
and grove's metadata, so it works with no grove running; all but `run`,
`acp`, `prompt`, `chat` and `wait`, which go to grove's terminals and agents
and fail without `$GROVE_URL`. Then
it tells grove, through `$GROVE_URL` and `$GROVE_TOKEN`. grove sets both in
its terminals and in the interiors it starts. The page catches up at once
and says which nodes are new.

**--json**, on any command, prints what it did as JSON on stdout: the tree
(`list`), the node (`current`), the picker's rows (`prs`), or
`{"ok": true, "message", "id"}`; an error as `{"ok": false, "error"}`, with
exit status 1. In the tree, each node's `follow` is how it follows its
parent: `null` when it's up to date, else `{"state", "why", "seen"}`, state
`queued`, `waiting`, `conflict` or `behind` (behind but not in the queue,
such as under a conflict, or a pull request the queue doesn't move), or for a
pull request that needs someone, `pull` or `by hand`; HEAD's says why it
can't fast-forward. An idea's `own` is whether it has commits its parent
doesn't. Its `agent` is what its agent last said: `{"state", "message",
"seen", "report", "jobEnded"}`, state `working`, `waiting` (on a background job,
the message), `attention` or `done`, `report` a number that grows with each
status, `jobEnded` when the job a done followed ended (seconds since 1970, else
0), or `null` for none. The queue and the statuses
live in the running grove, so `list` and `current` ask it through
`$GROVE_URL`: run anywhere else, they show none.

- **branch** makes a new idea from this one's head, with no sections. With
  `--run`, grove opens a terminal in it, kept as one of its sections, and
  types the command there.
  An agent's session can't follow it into another worktree, so the usual
  move is to start a fresh agent there: `--acp --prompt "<prompt>"`, a chat
  on grove's agent page (as `acp` below; `--agent` or `--prompt` imply
  `--acp`), which opens no terminal. One started in a terminal instead
  (`--run 'claude "<prompt>"'`) has no status, so `wait` can't wait for it
  and `chat` and `prompt` can't reach it.
- **run** types a command, and a return, into one of the node's
  terminals: its first terminal section whose shell is at its prompt, else
  a new terminal, kept as one of its sections (the page shows it at once).
  `--new` always opens one. One argument is a command line for the shell
  (`grove run 'make test && echo ok'`); several, or the rest after `--`,
  are quoted as words. Flags go before the command: from its first word
  on, everything is the command's.
  - **It never types into a program.** A terminal whose foreground isn't
    its shell (an agent, an editor, a server, or the terminal `grove run`
    itself runs in) is passed over, since what's typed would go to that
    program: to an agent, as its prompt. There's no way to make it type
    into one.
  - **Only the node's own terminals**: one counts only if grove opened it,
    since it started, in the node's worktree, so a section's stale id (from
    before grove restarted) never reaches another node's terminal.
  - The page's [Build, Run and Test](#build-run-and-test) buttons pick a
    terminal the same way.
- **acp** starts a new session of an agent (`--agent`, an `[agent.<name>]`
  of the interiors; `claude` by default) in the node's worktree, starting
  the agent's process there if none runs, and keeps it as one of its
  sections: a chat on grove's agent page, which the page shows at once.
  With `--prompt` it sends that as the session's first turn, and doesn't
  wait for the answer, which comes on the chat as any turn's does. It
  prints the session's id (`"session"` with `--json`). Like `run`, it
  needs grove running, and it waits for the agent to start (up to five
  minutes, for an `npx` that downloads it).
- **wait** `<idea>` blocks until the idea's agent is **done** or needs
  **attention** (`--until done`, `attention` or `any`, the default; or `turn`,
  below), or the
  idea is **gone** (discarded, merged, or its pull request merged or no
  longer viewed), and says which. `--timeout` (`90s`, `10m`, `1h30m`) gives
  up sooner; without it, it waits as long as it takes.

  | Exit code | |
  |---|---|
  | 0 | done |
  | 1 | attention |
  | 2 | gone |
  | 3 | timed out |
  | 4 | grove unreachable: not running, or stopped meanwhile |
  | 5 | any other error: the command line, or a node with no agent |
  | 6 | waiting on a background job, with `--until turn` |

  With `--json` it prints `{"ok", "result", "id", "name", "message",
  "report"}`, `result` being `done`, `attention`, `waiting`, `gone`, `timeout`,
  `unreachable` or `error`.
  - It returns at once for an agent that has stopped already. `--next`
    waits for its next report after this one instead. After `grove prompt`
    or `grove acp --prompt` a plain `wait` is right: the node says working
    before they return, so the turn before is never taken for this one.
  - **Done is the end of a turn**, whatever it ended on: an agent that
    stopped to ask a question is done too. Read what it said (`grove chat`)
    before taking its work as finished.
  - **Background jobs are waited for too.** An agent whose turn is over while a
    job of its runs on is waiting, not done ([Status](#agents-over-acp)), and
    often goes on by itself when the job ends. A job that never ends, such as a
    dev server, is never done: `--timeout` says so, naming the job, and
    `--until turn` returns at the end of the turn, jobs or not.
  - **A done right after a job's end has to last** 30 s (`--settle <d>`) before
    it's taken. Claude goes on when a job ends, but the turn may be told of only
    at its first output, and until then its node says done. Any other done is
    taken at once.
  - An agent's own `grove wait`, run in the background, is a job of the agent's:
    its idea is waiting until it ends, and isn't rebased.
  - It only reads, and needs no token: the node stays green or amber for
    whoever hasn't seen it.
  - An idea that becomes a pull request while it's waited for is followed
    to the pull request's node, as its agent's status and chat are.
  - A node whose agent has no status (none, one in a terminal, or one that
    hasn't been prompted since grove started) is an error, not a wait.
- **prompt** `<idea> <text>` sends text to the agent that's in the idea
  already, as its next turn, without waiting for the answer (`grove wait`
  does): to the session used last, or `--session`'s. A session that isn't
  open, as after grove restarted, is loaded first. The agent sees it as it
  would what you type on its page, so say who it's from if that matters.
- **chat** `<idea>` prints what the agent last said since its last prompt,
  and whether it's still working, has background jobs running (which it names), or
  waits for a permission (which only a
  person can answer, on its page); `--all` the whole chat, tool calls as a
  line each. `--session` as for `prompt`. With `--json`: `{"idea", "agent",
  "session", "state" (working, asking, waiting on a background job, or idle),
  "asking", "jobs", "answer",
  "stop"}`, and with `--all` `"chat"`, each `{"who", "text"}`.
- **status** is deprecated: it does nothing, prints nothing (but with
  `--json`) and succeeds, whatever its arguments and wherever it's run, so
  hooks set up for it before don't fail. They can be removed. grove takes
  agents' status from ACP alone (see [Agents over ACP](#agents-over-acp)).
- **rebase** moves this idea onto its parent's latest commit, replaying
  its own commits there, or a viewed pull request's branch onto its
  parent's head. On a conflict it stops for the agent (or you) to resolve
  it in the worktree, `git add` the files, and run `grove rebase
  --continue`. Afterwards its children are queued to follow it.
- **prs** lists the open pull requests, stacked by base, `*` on the viewed
  ones: `--author me|<login>|any`, `--status
  any|draft|review|approved|changes|failing`, `--updated 30d|any`; without
  them, the picker's last filters. `--viewed` lists just the viewed ones.
- **view** `<number>` and **unview** `<number>` view a pull request and
  stop viewing it (see [Viewing one](#viewing-one)); unviewing one with
  ideas on it, which discards them, needs `--yes`.
- **open-pr** opens a pull request from this idea (see
  [Opening one from an idea](#opening-one-from-an-idea)): `--branch`
  (a slug of its name by default), `--title` (its name), `--body` or
  `--body-file`, `--draft`.
- **push** and **pull** push this pull request's branch (with a lease
  after a rebase) and pull it (see [Merging one](#merging-one)).
- **merge** `[#<number>|<idea>]` merges this node (or the one named): an
  idea into its parent, or a viewed pull request on GitHub, `--method
  squash|merge|rebase` (the one last used by default), moving the pull
  requests stacked on it onto its base, then deleting its branch unless
  `--keep-branch` (or unless one of those couldn't be moved); one with
  failing checks needs `--ignore-checks`.
- **discard** `<idea>` discards an idea and those under it.

Pull request commands fail without gh, saying why: `gh not found`,
`gh auth login`, or `no GitHub remote` (see
[Pull requests need gh](#pull-requests-need-gh)).

**Agents can't merge, discard, or unview --yes.** Anything run with
`$GROVE_TOKEN` set, as in grove's terminals, is an agent: `grove merge`,
`grove discard` and `grove unview --yes` refuse there, as they're left to
people (in the tree, or a terminal of their own). An agent can do
everything else: branch, rebase, view pull requests, open one from its
idea, push and pull. `$GROVE_TOKEN` is a token of its own that only the
agent routes take, not grove's other writes.

### Finding grove

grove's terminals start with grove's own directory first on the `PATH`, so
`grove` and `ide` are found there. Startup files that set `PATH` outright
(`export PATH=/usr/bin:/bin:...` in a `.zshrc`) would drop it, so for zsh
and bash grove puts it back once the user's startup files have run:

- **zsh** starts with `ZDOTDIR` pointing at a `.zshenv` of grove's (in a
  directory of its own under the temporary directory, made once per run).
  It restores the user's `ZDOTDIR` (or unsets it) at once, sources the
  user's `.zshenv`, and adds a `precmd` hook; zsh then reads the user's
  own `.zprofile`, `.zshrc` and `.zlogin` as usual. The hook runs once,
  before the first prompt, putting grove's directory first and removing
  itself, so a `PATH` changed later is left alone.
- **bash** starts with `--rcfile` set to a file of grove's that sources
  `~/.bashrc` and then puts grove's directory first.
- **Other shells** get the `PATH` as grove sets it, which their startup
  files may change.

The user's files are never changed. Whatever the shell, grove's terminals
and interiors also carry `$GROVE_BIN`, grove's executable as an absolute
path. Scripts and agents that may run where `PATH` has been reset again
(a subshell that reads the user's startup files, say) can run
`"$GROVE_BIN" branch ...`.

The routes behind it:

- `POST /api/agent/notify {idea, open, run, rebase, was}`, with the agents'
  token: counts a change, and with `open` opens a terminal in the idea,
  typing `run`; with `rebase` (the idea was rebased), queues its children;
  with `was` (the idea a pull request was opened from), gives the pull
  request's node that idea's agents.
- `POST /api/agent/run {idea, cmd, new}`, with the agents' token: types
  `cmd` into a terminal of the idea as above, answering `{idea, opened}`.
- `POST /api/agent/acp {idea, agent, prompt}`, with the agents' token:
  starts a session of `agent` (`claude` if it's empty) in the idea, keeps
  it in its sections and sends it `prompt` unless that's empty, answering
  `{idea, agent, session, prompted}`.
- `POST /api/agent/prompt {idea, session, prompt}` and `POST
  /api/agent/chat {idea, session, all}`, with the agents' token: a turn in
  a session the idea has, and what was said in one (`""` for the one used
  last), as `grove prompt` and `grove chat` above.
- `POST /api/agent/follow {}`, with the agents' token: where each node
  stands in the queue (`follow`) and what its agents last said (`agents`),
  by id, for `grove list` and `grove current`.
- `GET /api/ideas/wait?v=`: the count of changes, as soon as it isn't `v`
  (up to 25 s). The page long-polls it, and so does `grove wait`.
- `GET /api/term/mine?idea=`, with the session's token: the ids of the
  terminals grove opened in the node's worktree since it started, which
  terminal sections check before reattaching.

The page's pull request routes, with the session's token: `POST
/api/prs/refresh`, `/api/prs/list {author, status, updated}`, `/api/prs/view
{number}`, `/api/prs/unview {id, yes}`, `/api/prs/promote-info {id,
branch}`, `/api/prs/open {id, branch, title, body, draft}`,
`/api/prs/merge-info {id}`, `/api/prs/merge {id, method, keep, ignore}`,
`/api/prs/push {id}`, `/api/prs/pull {id}`, and `/api/prefs {key,
value}`.

**`grove help agents`** prints a guide for agents: handing work out to ideas,
waiting for it in the background, reading what came of it, and what's left to
people. It's built into grove, so there's nothing to install or commit in a
repository whose other contributors may not use grove. grove tells the agents
it starts to read it, if they let it
([Agents over ACP](#agents-over-acp)). For others, say it in your own
instructions, for example in a `CLAUDE.md`: "If `$GROVE_URL` is set, you're in
a grove idea: run `"$GROVE_BIN" help agents` before handing work out."

## Not yet

Compare, and ship (#26);
restoring terminals after a restart, resume
rules for agent CLIs, and idle stops (#27); terminals that keep running
across a restart (#31); and the inbox (#29). Terminals die with grove for
now, and so do agents' processes, though their chats load again. There's no MCP server: agents work the tree with the commands above.

Writes need the per-run token the page is served with. Terminals and
interiors, which run commands, are offered only when grove listens on a
loopback address.
