# Contributing

## Building

With a vcc built (`./bootstrap.sh`; see [Bootstrapping](bootstrapping.md)),
from the repository root:

```
rs/target/debug/vcc build      # regenerate rs/src/vcc and rs/src/bin, then cargo build
rs/target/debug/vcc check      # just check src/
```

`vcc build` runs `cargo build` in `rs/` after generating. The new vcc
replaces the one that built it, so a change that breaks vcc leaves a vcc
that may not build the fix. Keep a copy of a working one
(`cp rs/target/debug/vcc /tmp/vcc-ok`) before changing the compiler, and
build with it if the new one fails.

## Testing

```
cd rs && cargo test
```

| Test | What it checks |
|---|---|
| `parse.rs` | Every `.sys` file in `src/` and the demo parses; the corpus's ASTs; syntax errors and where they point. |
| `sema.rs` | Typedefs, declarations, how types show and accept each other, and each program's graph or errors. |
| `doc.rs` | Diagram layouts. |
| `gen.rs` | Generated Rust and Go: types, procs, servers. |
| `run.rs` | Generated Rust and Go, compiled and run: dividing by zero, wherever an expression can be, and the smallest int by -1 fail with the same words in both, Rust in debug and release. The Go half needs `go`, and is skipped without it. |
| `report.rs` | How diagnostics are rendered. |
| `manifest.rs` | Which manifests are accepted, and the errors for the rest. |
| `cli.rs` | The command line on small projects: namespaces, errors naming their file, finding projects, implementation paths, languages' labels, native types and their leaves, `check --json`, `graph`, `init`. |
| `native.rs` | Native types, compiled and run in Rust and Go (skipped without `go`): the queue in [native-types.md](native-types.md), a value in every place one can go, and Rust types that must not compile. |
| `guide.rs` | Every example in `vcc help language`: vcc accepts the right ones, and refuses each wrong one with the error it says. |
| `ide.rs` | The IDE's routes and their guards. |
| `grove.rs` | grove's routes on a repository made for the test: HEAD and its ideas, work that's only here (uncommitted, unpushed) and the form it gives a node, branching, merging and rebasing, following HEAD's upstream and the rebase queue (busy ideas waiting, a running ACP turn holding the rebase, conflicts held, an older git's fallback), layouts, discarding, manifests and guards, each worktree's actions and their buttons, moving pins over; how sections read their streams while they're on screen and not; viewing, opening and merging pull requests against a fake `gh` and a bare remote; pull requests rebased here without being pushed (stacked ones, others' commits on the remote, merges); the `grove` commands, `--json` and agents' limits, against a running grove; waiting for agents (their background jobs and own turns too), prompting them and reading what they said; the guide for agents, and who is told of it; and agent sections over ACP, against a small fake agent (the test binary run again as one), including one that ignores signals, which grove still kills when it's told to stop, one process shared by several ideas, closing one chat of several, and starting from grove's copy of a package against a fake `npm` and `npx`. |

Also check the **fixed point** after any change to `src/`: vcc rebuilds
itself identically.

```
cp -R rs/src/vcc /tmp/vcc-gen
rs/target/debug/vcc build
diff -r /tmp/vcc-gen rs/src/vcc && echo "fixed point holds"
```

### Golden files

Most tests compare vcc's output with a file in `rs/tests/golden/<group>/`,
over the programs in `rs/tests/corpus/` (and `examples/demo`). The corpus
files end in `.sys.txt`, so the IDE and the compilers don't take them for
sources: many are wrong on purpose.

When a change is meant to change output, record the new output and review
it:

```
cd rs
VCC_BLESS=1 cargo test         # write vcc's output as the golden files
git diff tests/golden          # every change should be one you meant
```

A mismatch names the group, the case and the first differing line. A test
fails, too, if a program with a golden file stops checking, so cases
can't silently drop out.

To add a test program, add a `.sys.txt` to `rs/tests/corpus/` and bless.

## Conventions

- **Control flow in `.sys`, leaves pure.** A new step that decides what
  happens next belongs in a proc. A leaf (`*_leaf.rs`) takes values and
  returns a value or an error; it does no I/O. Anything that touches the
  outside world goes through an interface in `io.sys` or `ide/ide.sys`.
- **Errors say what was expected and what was found**, and point at the
  span they're about.
- **Comments** say what a proc or type is for, at the top of the file and
  above each declaration, in plain sentences. The one directly above a
  declaration is its doc comment: a leaf's `///` doc must say the same,
  word for word, or `vcc build` fails. A comment about a group of
  declarations takes a blank line after it, so it's no one's doc.
- **The guide keeps up.** `vcc help language` (`src/cli/language_guide.md`) tells
  agents how to write vandorf. When you change the language, an error's text or a
  command, change it there too. Its ` ```sys ` examples are whole programs; a
  wrong one starts with `// error: ` and part of the message.
- **Go and Rust behave the same.** A language feature lands in both
  backends, with golden files for both.

## Commits

Commit the `.sys`, the leaves and the golden files together; generated code
isn't checked in.

Keep the bootstrap chain unbroken. Add a language feature in one commit and
use it in `src/` in a later one, so the compiler from the first commit can
build the second. And a commit that needs a newer compiler than the last
row of `CHAIN` in `bootstrap.sh` (its `src/` uses a feature the last row's
vcc doesn't have) adds a row there: the commit that added the feature,
built by the last row's commit. CI checks it, running `./bootstrap.sh
--verify` from a fresh clone for each [release](releasing.md); see [Bootstrapping](bootstrapping.md#the-chain). Before pushing: `cargo test` in `rs/`, the fixed point (`./bootstrap.sh
--verify` checks it too),
and `vcc build -C examples/demo` with both the demo's Go and Rust building.
