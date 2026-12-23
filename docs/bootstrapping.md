# Bootstrapping

vcc compiles itself: `vcc build` in the repository root turns `src/` into
the Rust in `rs/src/vcc` and `rs/src/bin`, then builds it. That generated
Rust isn't checked in, so a fresh clone needs some vcc to start from.
[`bootstrap.sh`](../bootstrap.sh), in the repository root, builds one:

```
./bootstrap.sh                  # vcc for the checked-out commit, in rs/target/debug/vcc
./bootstrap.sh --from <vcc>     # start from a vcc you already have, skipping the chain
./bootstrap.sh --verify         # also check the fixed point
./bootstrap.sh --force          # run even with uncommitted changes in src/ or rs/
```

It needs `git` and `cargo` (and Go, only if a commit it builds has a Go
backend; none does yet), the clone's full history (in a shallow clone, `git
fetch --unshallow` first), and POSIX `sh`.

## The reference compiler

Up to commit `caf0938`, the repository also held the **reference
compiler**: a hand-written Rust implementation of vandorf in `src/`, which
vcc was checked against until it reached a fixed point. Comments in `src/`
that mention "the reference" mean that code (`src/sema.rs` in the
reference, for example). Everything starts from it: `cargo build --release`
at `caf0938` builds the reference, the reference builds the first vcc, and
each vcc builds a later commit's.

## The chain

Once `src/` uses a language feature, only a compiler that has it can build
`src/`, so there is a chain of compilers from the reference to the
checked-out commit. The chain is data in `bootstrap.sh`, its `CHAIN`
variable, and the script is the source of truth: each row is a compiler and
the commit it builds, and the vcc that row builds is the next row's
compiler. The rows are the shortest route: a row is there only where the
compiler before it can't build later commits.

`bootstrap.sh` takes the rows whose commit is an ancestor of the checked-out
one, and then:

1. Builds each row's compiler in a temporary worktree (in `$TMPDIR`), from
   the commit it names, with the row before's. A `trap` removes the
   worktrees on exit, failures included.
2. Caches what it builds by commit, in
   `${XDG_CACHE_HOME:-~/.cache}/vandorf/bootstrap/<sha>/vcc` (for
   `caf0938`, that is the reference). A later run starts from the latest
   cached compiler, so after a pull it only builds what's new. Delete the
   directory to build the chain again.
3. Builds the checked-out commit in the working tree with the last row's
   vcc (or `--from`'s), then has the vcc that comes out rebuild itself, so
   the generated code in `rs/src` is its own. This is the only step that
   touches the working tree, so the script refuses to run with uncommitted
   changes in `src/` or `rs/`, unless `--force`.
4. With `--verify`, rebuilds once more and checks the generated code didn't
   change: the [fixed point](#the-fixed-point).

Each step says what it's doing, such as `[3/6] vcc@ce82afb builds 9df0c57`,
and a failing one says which step it was and the command to rerun it by
hand.

### Keeping it working

A commit that adds a language feature and uses it in `src/` in the same
commit breaks the chain: no earlier compiler can build it. So add the
feature in one commit and use it in a later one; then the commit that added
it is the compiler for the commits after it. When the last row's vcc can't
build `src/` any more, add a row to `CHAIN`: the commit with the feature,
built by the last row's commit. See [Contributing](contributing.md#commits).
CI runs `./bootstrap.sh --verify` from a fresh clone for each release, which
isn't published if it fails; see [Releasing](releasing.md).

## The fixed point

After bootstrapping, or after any change to the compiler, vcc should
rebuild itself identically. `./bootstrap.sh --verify` checks it; by hand:

```
cp -R rs/src/vcc /tmp/vcc-gen
rs/target/debug/vcc build
diff -r /tmp/vcc-gen rs/src/vcc && echo "fixed point holds"
```
