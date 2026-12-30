# Implementing native types

Notes for building [native types](native-types.md), for review with it.
Delete this file when the work is done.

## The change in one paragraph

A native type is a new kind of type that sema never looks inside. Rust gets
one generated handle per native type, `types::Name`, holding an `Arc`, and a
lock when a leaf takes `&mut`. Go gets
an alias, `type Name = <what you wrote>`. Existing generated code already
clones, moves, stores and zeroes values without knowing what they are, so most
of it needs no change. The work is in checking, in calling leaves, in finding
the type and the leaves' signatures in your files, and in refusing entry
points.

## What this waits for

**The idea `language labels`**, a child of this one, adds `go:` and `rust:`
before references. It does it for funcs, in a form types can reuse. Building
native types starts from its result, once the owner has merged it here. This
plan relies on it for:

- parsing a labelled reference, and `ImplRef` carrying its label;
- picking a language's reference by label, not by extension;
- the rule for leaving the label out, and errors for unknown or repeated ones.

One difference: funcs keep choosing by extension for one release, with a
warning. Native types are new, so they never do.

## By stage

**Parser** (`ast.sys`, `parse_decl.sys`, `leaf.rs`)

- `TypeKind` gains `Native([]ImplRef)`. `PTypeDecl` takes it when a label and
  a string, or a string alone, follow the `=`. It isn't allowed anywhere else, since the name is what
  makes the type.
- `impl_of` splits at the last `:` and wants an identifier. Types need a
  second leaf that splits at the first `:` and keeps the rest as text, since
  `map[string]int` and `*sql.DB` aren't identifiers.
- Generic parameters with a native body: an error that says generic native
  types don't exist yet, instead of "type parameter T is unused".

**Sema** (`types.sys`, `typedefs.sys`, `sema_leaf.rs`)

- `Type` gains `Native({ name, imps })`. `Unfold` stops at it. `Accepts`
  compares names, which are unique in a program.
- Most refusals already follow, because each rule asks for a primitive,
  struct, array or map. Give the common ones their own wording: "Queue is a
  native type, so it has no fields".
- `ctors` gives none, so exhaustiveness needs a binding, `_` or `else`.

**Type table** (`table.sys`, `gen_leaf.rs`)

- `TyRef` gains `Native(int)`, into a new list `Table.natives` (name,
  references, doc). `shape_key` writes `native:<name>`, so a struct holding a
  `Queue` never shares a name with one holding a `Conn`.
- `find_boxed` stops at natives.

**Rust** (`rust.sys`, `rust_procs.sys`, `rust_http.sys`, `gen_leaf.rs`)

- `types.rs`: the handle, over `Arc<T>` or `Arc<Mutex<T>>`, with `Clone`,
  `From<T>`, `PartialEq` (same `Arc`) and `Debug` (the name only), written by
  hand so your type needs none of them. Without a lock, `Deref` too.
- A check there that the type is `Send + 'static`, and `Sync` without a lock,
  under a comment saying what to do. rustc's error shows that line. It's always
  there, so a type doesn't start failing when someone adds a `spawn`.
- Calls of funcs, in all three places (a node, a spawn branch, inside an
  expression), go through one helper that borrows, locks and wraps the result
  with `types::Name::from`. Procs and `run_<proc>` take the handle.
- A leaf with a lock is called in a block: the arguments into variables, then
  the locks, then the call. Next section.
- The type's file is found as a func's is, and mounted in `mod.rs` if it's
  outside the crate's `src/`. `types.rs` no longer depends on nothing.

**Go** (`go.sys`, `go_leaf.rs`)

- An alias per native type in the types package, which gains imports.
- What `sql` means comes from the named file, so `GoBuild` reads those files
  before `GoGenerate` and passes their imports in.
- Two errors: a type that visibly isn't a reference, and a type whose package
  imports the generated types.

**Implementation checks** (`build.sys`, `cli_leaf.rs`)

- Check that each named type exists: a missing one is a warning. No doc
  comparison.
- `go_sig` reads the result `(chan int, error)` as a value named `chan` of
  type `int`, so it would accept a leaf that returns `int`. Fix.
- `norm_ty` drops package names and then writes out aliases, so with
  `type Conn = "db.go:*Conn"` a correct `*Conn` becomes `**Conn`. Compare
  native types before that step.
- Messages show types with their spaces removed (`chanint`). Show them as
  written.

**HTTP and bins**

- Both servers write JSON code for every type in the table. Leave out types
  that hold a native value, or a program with a native type anywhere wouldn't
  compile once it has a server.
- Refuse native types in routes and bins, in the generators' existing checks,
  naming the path to it: `Main's result holds the native type Queue (in .queue)`.

**Viewer, `vcc graph` and the IDE**

- Signatures already show the name. Show a native type's references where the
  IDE shows a typedef's definition, and as `type` lines in `vcc graph`.

## Reading Rust signatures before generating

Today `RustBuild` generates, writes, then reads the leaves to check them. Now
the leaves decide what's generated.

1. Before `RustGenerate`, read the `.rs` file of every func with a parameter
   that is a native type, and find each such parameter's form with the parser
   the check already has (`find_def`, `rust_sig`).
2. Pass the result in: `forms`, from a func and parameter to `&` or `&mut`. The
   generator stays pure, and tests can give it any forms.
3. A type has a lock if any of its forms is `&mut`. Every func in the program
   counts, called or not, so what a leaf may do doesn't depend on the graph.
4. The check stays where it is, after writing. It accepts both forms, and its
   error shows both signatures.

- **A leaf that's missing or can't be found by name** (made by a macro, say)
  counts as `&T`. The build warns, as today. If it does take `&mut T`, rustc
  refuses the call, so it can't go wrong silently.
- **Generated code gets old when a signature changes.** From `&T` to `&mut T`,
  rustc refuses the old code until `vcc build` runs. The other way, the lock
  stays until then, which is only slower.
- **`vcc check` doesn't read leaves**, so locks appear only in `vcc build`.
- **The IDE's Rust preview** must read the same files, or show a comment that
  the lock isn't known. I'd read them.
- `norm_ty` turns `&mut Conn` into `&mutConn`, the same as a type of that name.
  Read the form before that step, and allow lifetimes (`&'a mut Conn`).

## Locking

For a call with locked native parameters, in this order:

1. **Work out all the arguments.** One of them can call a leaf that locks the
   same value: `F(c = Conn, n = Count(c = Conn))`. Its lock is gone before F's
   is taken. In a spawn, the lock is taken in the branch's thread, not when
   its arguments are made.
2. **Look for the same value twice**, by `Arc` address, among parameters of
   the same type. If one of a pair is `&mut`, fail the proc, naming both
   parameters. If both are `&`, lock once and pass the same reference twice.
3. **Lock the rest in address order**, over all the native types in the call.
   Every call uses that order, so no two calls can wait for each other. The
   address can't change while a call holds the handle.
4. **Call the leaf, then let go.** The result can't borrow from the value: the
   signature check doesn't allow it.

One leaf's call takes all its locks at once, and a locked handle can't be
opened, so no leaf holds one of these locks while it waits for another. What's
left is a leaf that calls `run_<proc>` itself, or waits for another leaf. The
guide forbids both, and vcc can't see them.

The lock is a `Mutex`, not an `RwLock`: that would need `Sync`, and the `&mut`
form is there for types without it. A panic poisons it, which gives the error
of Q9.

## `vcc help <label>`

The two guides in `native-types.md` move to `src/gen/rust_guide.md` and
`src/gen/go_guide.md`, built into vcc as `language_guide.md` is. The page then
links to them. `Vcc`'s switch looks the topic up in a list of guides, by the
name a language has in `vandorf.toml`, so a plugin can add its own later.

| Command | What it does |
|---|---|
| `vcc help rust`, in a project with `[rust]` | prints the guide on stdout |
| outside a project, or with a `vandorf.toml` that's wrong | the same: a guide mustn't need a working project |
| in a project without `[rust]` | the same, and a note on stderr: `this project has no [rust]` (Q10) |
| `vcc help python` | an error, exit 1: `no help on python, only on language, go and rust` |
| `vcc help language` | the guide to vandorf, as today |

- **`language` can't be a language's name**, since `vcc help language` is
  taken. `[language]` in `vandorf.toml` is refused today as an unknown table.
  Give it its own message, and refuse the name for plugins and their aliases
  when those exist.
- **Errors repeat the guide.** A signature that doesn't match shows every form
  allowed, and ends with `see vcc help rust`.
- `vcc --help` and `vcc help language` name the two new topics.

## Every place a value can go

What generated code does there today, and what a native value needs. "Nothing"
means that copying the handle or the Go reference is already right.

| Place | Today | Needs |
|---|---|---|
| Node output, `this` | Rust clones it, or moves it at its last read. Go copies it | nothing |
| Go zeroing a slot | sets the slot to its zero value | nothing: only the reference is cleared. Wrong for a non-reference (Q5) |
| Struct update | rebuilds the struct from its fields | nothing |
| Array `+`, map `+` and `-`, `.values`, indexing | copy or share the elements | nothing |
| Map keys | "map keys are ints or strings" | nothing |
| Enum payload, pattern binding | cloned out of the match | nothing |
| Coercion between struct shapes | a helper converts each field | nothing: both sides have the same native type |
| `id(..) as N` | type from the first value | nothing |
| `for each`, `collect` | the env is copied for each element, on threads or goroutines | nothing. Running at once isn't promised, so no test may rely on it |
| `spawn` | arguments made first, then moved to a scoped thread, or a goroutine. Always concurrent | the borrow or lock, inside the thread |
| `detach` | a thread that outlives the proc | the same as `spawn`. The handle keeps the value alive |
| `setup`, `ctx` | Rust keeps it in a static and clones it per request | nothing. It's never dropped |
| Generic arguments | an instance per argument (`ResConn`) | its name in `IdentOf` |
| Recursive types | `Arc<T>` or `*T` where needed | nothing |
| Derives on generated types | `Debug`, `Clone`, `PartialEq`. `List` and `Map` add `Eq`, `Ord` and `Hash` if their contents have them | the handle has the first three |
| "no match arm" error, bin result | print the value | sema makes the first unreachable. The second is refused (Q7) |
| Stubs | same signature as a leaf | `&T`. A stub never gives a type a lock |

## A bug to fix on the way

In Go, a parameter named like the package its leaf is in hides that package:
`proc Consume(queue: Queue)` calling `queue.Receive` doesn't compile. It
happens today, without native types, but `db: Conn` with a package `db` will
be common. Pick an import alias that no parameter uses.

## Tests

- **Corpus and goldens** (parse, sema, table, Rust, Go, servers, doc): one
  program with a native value in every row of the table above, and one wrong
  program for each refusal.
- **`sema.rs`**: acceptance between two native types with the same reference,
  and through a typedef of one.
- **`cli.rs`**: a missing file, a missing type, no reference for a language, a
  wrong signature in each language, the two signature bugs above, a type
  outside the crate, a Go import cycle, a Go type that isn't a reference,
  refused bins and routes, a `setup` that returns one, both Rust forms, the
  note about a lock, and a leaf changed from `&` to `&mut` and rebuilt.
- **`cli.rs`, for `vcc help`**: each row of its table, and `[language]` refused.
- **Goldens for locks**: the same program with all `&` and with one `&mut`, two
  native parameters, and an argument that calls a leaf on the same value.
- **`guide.rs`**: a right and a wrong example in `vcc help language`, and the
  leaves in the Rust and Go guides checked against their declarations.
- **Running it**, with a time limit so a hang fails: the queue example in both
  languages, Go with `-race`; in Rust also opposite orders, the same value twice
  in each form, a type that isn't `Sync` with and without a lock, and a panic.
  Goldens can't show that sharing works. If compiling in `cargo test` is too slow, it goes
  in `examples/`, with its command in `contributing.md`.
- `cargo test` in `rs/`, and the fixed point.

## Order of commits

0. `language labels`, merged into this idea.
1. Parser, sema, table and viewer.
2. Rust: reading signatures, handles and locks, with its checks and goldens.
3. Go, with its checks and goldens, and the parameter bug.
4. Entry points and JSON.
5. Docs: `language.md`, `projects.md`, `vcc help language`, `vcc help rust`,
   `vcc help go`, the index.

None of them uses native types in `src/`, so they need no new row in
`bootstrap.sh`.

## What was tried

With today's vcc, the queue example was generated with a stand-in struct for
`Queue`. What this plan would generate was then written in by hand: the handle,
the `&`s and the alias.

| | Result |
|---|---|
| 20,000 numbers, two consumers, three runs each | the right sum every time in Rust and in Go, and `-race` found nothing |
| A queue whose receiver isn't in a lock | Rust doesn't compile it, and names the type |
| Consumers that fail while the producer waits | Go stops with the error. Rust was still hanging after 4 seconds (Q3) |
| A Go type in a package that imports the generated types | "import cycle not allowed" (Q8) |

The locking was tried in a separate Rust program, with calls written as this
plan would generate them:

| | Result |
|---|---|
| Eight threads, 400,000 moves between two values, half in each direction | finished, and the totals were right |
| The same value twice, one `&mut` | an error, and the leaf didn't run |
| The same value twice, both `&` | the leaf got one value twice |
| An argument that calls a leaf on the same value | no hang |
| A type that isn't `Sync`, with a lock | compiles, and is shared by threads |
| A call after a leaf panicked | an error that says so |
