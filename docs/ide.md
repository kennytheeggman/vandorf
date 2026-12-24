# The IDE

`ide`, built alongside vcc in `rs/`, serves an IDE on the working directory:

```
cd examples/demo
ide                          # http://127.0.0.1:8080
ide --addr 127.0.0.1:9000
```

![The IDE](images/ide.png)

- **Explorer** (left): every `.sys` file under the directory, grouped by
  project, with the procs in each (the `ƒ` button lists funcs, types and
  interfaces too). The active tab's proc is highlighted, its file and
  directories opened. Click a proc to open its diagram; click a project for its
  overview: its manifest, entry points, files and counts. An HTTP server's
  entry shows the command that starts it (`api [--addr host:port]`, the
  executable named after its Rust bin or Go package), and with a `cli` the
  proc a command runs instead (`grove <command> [args…]` → `GroveCli`).
  The other files are listed too (Rust, Go, Markdown, TOML, …): click one
  to open it in a file tab. The filter finds them by path, and the page
  button hides them. Hidden directories, `target` and `node_modules` are
  left out, but `.gitignore` isn't followed, so generated code is listed.
- **Tabs** (centre): a proc each, as a **diagram** or as **text**, compiled
  as you type. A file is compiled together with the rest of its project.
  Diagnostics show in place, with the same messages as `vcc check`.
  Use **Split right** or **Split down** to open the active tab in another
  group. Splitting a proc opens its other view, so you can edit text beside
  the diagram. All open views of a file share its draft.
  Drag a tab onto another group's tab strip to move it, or drop it at an
  edge of an editor to create a group there. Drag the divider to resize
  groups. Reloading restores the group layout, sizes, and tabs; the first
  time, the IDE opens on the overview of the project nearest the root.
  **Pop out tab** opens a separate window with the same draft. Use **Dock
  in IDE** or close the window to return the tab. Reloading the main IDE
  restores popped-out tabs in their original groups.
- **File tabs** view and edit any other text file, in Monaco, highlighted
  by its type (Markdown as source). They split, move, pop out, share drafts
  and come back after a reload like the other tabs, and Ctrl/⌘ + S saves. A
  `vandorf.toml` is saved only if it's a valid manifest. A binary file (not
  UTF-8 text) or one over 2 MB doesn't open; the tab says so. Monaco comes
  from a CDN, like the other editors and the terminal; without it, the tab
  is a plain text box.
- **Diagrams** are drawn from the graph: funcs, procs (orange), interface
  funcs (purple), switches with their arm labels, loops, for each regions
  and spawns. A proc's diagram starts with its signature node at the top,
  a pill with the proc's name; click it for the proc's signature and
  source. Click a proc in a diagram to expand it in place:
  its panel's header stands for its signature, so loops back to the
  signature end under the header. **Expand all** and **Collapse all**,
  beside **Fit diagram to window**, open or close every proc at once (with the diff on, Expand all
  opens only the procs with changes inside); a
  diagram is fitted to the window when it opens, and again when the diff's
  marks come in, unless you've moved it since. Click any node for its details,
  including its implementations' source, read out of their files. An
  implementation's link (`go/app/impl.go:63`) opens its file at the
  function, and saving there updates the details; one outside the source
  directory has no link. Edit in the text tab; the diagram follows.
- **Signatures and doc comments**: a node shows only its name. Hover over
  it for its full signature and doc comment. The doc reads as paragraphs: a
  line break inside a paragraph is a space, a blank line starts a new
  paragraph, and a line starting with `-` or `*` starts a list item. The
  details panel shows a func's, proc's or type's doc in full, under its signature (the
  signature node's is its proc's), and the explorer's tooltips and the
  project overview's entry points show them too.
- **Diff** (the `± Diff` button, shown when the worktree has a base): what
  this worktree changed against its parent, as marks on the diagram you
  already have ([#55](https://github.com/kennytheeggman/vandorf/issues/55)).
  The base is grove's (an idea's fork, or a viewed pull request's merge-base
  with its base branch, see [grove](grove.md#ideas)), else
  `refs/worktree/base`. Turning it on restyles the diagram and never moves
  anything: what changed is at full strength, what's next to a change a
  little faded, and the rest dimmed. Outlines say how: green with + for
  added, amber with ~ for modified (a node whose kind, arguments or
  expression changed), red with − for removed. A removed node becomes a
  tombstone pill on the node that survives next to it; a removed edge
  between two nodes that survive is drawn dashed red. A rewired edge or a
  rename is a removal and an addition. The explorer marks the procs and
  files that changed, dims the rest, and steps through the changed views
  under its filter: ‹ › (or `]` and `[` in a tab, outside its editor) go to
  the next or previous one, and the counter counts them. It follows you too:
  opening or switching to a tab that shows a change, or moving the cursor to
  one in a file's text, moves the counter to that view, and elsewhere it
  stays put. The bar is there as long as the diff is on; while a diff loads,
  it keeps the last one's views and place, with a line running under it. A
  **changed view** is one place that shows changes, counted once however
  many it shows: a changed proc's diagram; a changed type, interface or
  top-level func, in its `.sys` file's text, at its declaration; a changed
  implementation, in its file's tab, at its first line that changed; or any
  other file of the project that changed (Markdown, TOML, code no func
  names), in its tab, at its first change. What was removed is shown where
  it was, and a deleted file as its old text; a deleted `.sys` file has no
  tab, so there's nothing to step to, and the counter's tooltip lists what
  was in it. A diagram opens fitted, with its proc's changes marked; a proc
  without any stays as it is, all dimmed but for its calls into procs that
  changed. A step goes to the view's tab if it's open, or else to a
  **preview tab**, its title in italics, which the next step replaces rather
  than opening another. A click in its diagram or text, an edit, or a
  double-click on the tab keeps it as a normal tab, and the next step opens
  a new preview. The diff is asked for beside each compile, not after it. A
  node whose func's implementation changed has a badge. The new side is the
  working tree, with your edits, diffed again on each compile; the old side
  is the project at the base, read with git. The toggle is in every tab (a
  diagram, its text, a project's overview and manifest, any other file) and
  shared by all, and a project's overview marks its entry points (bins,
  commands and routes) whose procs changed, as the explorer does. The
  overview's **Collapse all** puts each entry point on one line, without its
  doc and backends; with the diff on it does so only to the unchanged ones,
  and dims them. **Expand all** shows them in full again. The explorer also
  marks every file that changed against the base, `.sys` or not: + added, ~
  changed, − deleted (struck through; click it for its old text), and ~ on
  the directories they're in. It dims the rest. That's the files as saved,
  committed or not, but not ignored ones; it looks again on a save, a
  refresh, or when you change tabs. A **file tab** has the toggle too. With
  the diff on, it shows the file's changes since the base in place, removed
  lines in red above the added ones in green, and counts them in its
  toolbar. The left line number is the base's, the right one the file's now.
  **Expand** shows the whole file, **Collapse** only the changes, with three
  lines around each (click a fold to see more; a file without changes stays
  whole); the choice is kept for the next file. It opens on the first
  change, or at the line it was opened for. It's still the editor: an edit
  updates the diff as you type. A deleted file opens as its old text,
  read-only. A renamed file counts as new, and without Monaco there's no
  diff.
- **Terminal** (bottom): shells in the project, and Check, Build and Test
  buttons that run vcc on the active file's project. Terminals are offered
  only when the IDE listens on a loopback address.

Settings (the gear in the status bar) pick the theme, where the terminal and
details panels sit, and the compiler the buttons run: `vcc` from the `PATH`,
or a path to one.

| Shortcut | |
|---|---|
| Ctrl/⌘ + S | Save the file |
| Ctrl + \` | Show or hide the terminal |
| Click a proc | Expand it in place (in a diagram); open its diagram (in the explorer) |
| Shift + click | Select a proc in a diagram without expanding it |
| Ctrl/⌘ + click | Open a proc in a new tab |
| Middle-click a tab | Close it |
| Double-click a tab | Keep a preview tab |
| `]` / `[` | With the diff on, the next or previous changed view |

Other pages:

- `/viewer?path=sys/calc.sys&proc=Calc`: one proc's diagram and text, as in
  a tab.
- `/file?path=go/app/impl.go&line=63`: one file, as in a file tab.
- `/workbench`: an editor beside the generated Go and Rust, for trying
  things out.
- `/viz`: the diagram on its own, for a `.sys` file given by path.
- `/diff-gallery?dir=rs/tests/corpus/diff`: each pair of programs in a
  directory (`<case>.old.sys.txt`, `<case>.new.sys.txt`) drawn with its
  diff's marks, its change list and its texts, for checking how diffs look.

`GET /api/base` names the base (`?rev=` resolves a revision instead), and
`POST /api/diff {path, source, base}` gives the marks for path's project
with source in place of its file, and for each change outside the diagrams
where it is (`at: { path, line }`, relative to the project, 0-based).
`GET /api/base/file?path=` (and `&rev=`) reads one file at the base, for a
file tab's diff, and `GET /api/base/changes` lists the files that changed,
`{path, status}`. In the first, `exists` is false for one that wasn't there, `here` for one
the working tree no longer has.

To show a place in a file tab, a panel posts the IDE `ide-open` with the
file's `path` and either `line` (0-based, in the file as it is now) or
`diffGo` (with the diff on, the number of a change: 0 is the first, -1 the
last). `preview: true` opens it in the preview tab.

Saving writes only text files that already exist, and refuses a path that
leads out of the source directory, through a symlink too. Writes and
terminals need the per-run token the pages are served with, so other sites
can't drive them. On a loopback address the IDE also requires a loopback
`Host`, against DNS rebinding.
