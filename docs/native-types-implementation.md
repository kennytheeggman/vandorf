# Implementing native types

Notes for building [native types](native-types.md). Delete this file when the
work is done.

## The change in one paragraph

A native type is a new kind of type that sema never looks inside. Generated
code uses your type as it is, through an alias named after the typedef. It
already clones, moves, stores and zeroes values without knowing what they are,
so most of it needs no change. The work is in checking, in finding the type in
your files, in what generated Rust types derive, and in refusing entry points.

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

`vcc help rust` and `vcc help go` aren't part of this. They come with the plugin
registry.

## By stage

**Parser** (`ast.sys`, `parse_decl.sys`, `leaf.rs`)

- `TypeKind` gains `Native([]ImplRef)`. `PTypeDecl` takes it when a label and
  a string, or a string alone, follow the `=`. It isn't allowed anywhere else,
  since the name is what makes the type.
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
- One new question, for Rust's derives and for JSON: does this type hold a
  native value, at any depth?

**Rust** (`rust.sys`, `rust_procs.sys`, `rust_http.sys`, `gen_leaf.rs`)

- `types.rs`: `pub type Queue = crate::queue::Queue;`, and a check that it is
  `Clone + Send + Sync + 'static`, under a comment saying what to do. rustc's
  error shows that line. The check is always there, so a type doesn't start
  failing when someone adds a `spawn`.
- Calls of funcs, in all three places (a node, a spawn branch, inside an
  expression): `&` before a parameter whose own type is native. Results need
  nothing.
- The type's file is found as a func's is, and mounted in `mod.rs` if it's
  outside the crate's `src/`. `types.rs` no longer depends on nothing.
- Only a name may follow the file: anything else is an error that suggests an
  alias.

**Go** (`go.sys`, `go_leaf.rs`)

- An alias per native type in the types package, which gains imports.
- What `sql` means comes from the named file, so `GoBuild` reads those files
  before `GoGenerate` and passes their imports in. The IDE's Go preview does
  the same.
- An error for a type whose package imports the generated types, explaining
  that it needs a package of its own.

**Implementation checks** (`build.sys`, `cli_leaf.rs`)

- Check that each named type exists: a missing one is a warning. No doc
  comparison, since a library's type has no place for one.
- `go_sig` reads the result `(chan int, error)` as a value named `chan` of
  type `int`, so it would accept a leaf that returns `int`. Fix.
- `norm_ty` drops package names and then writes out aliases, so with
  `type Conn = go: "db.go:*Conn"` a correct `*Conn` becomes `**Conn`. Compare
  native types before that step.
- Messages show types with their spaces removed (`chanint`, `&mutConn`). Show
  them as written.

**HTTP and bins**

- Both servers write JSON code for every type in the table. Leave out types
  that hold a native value, or a program with a native type anywhere wouldn't
  compile once it has a server.
- Refuse native types in routes and bins, in the generators' existing checks,
  naming the path to it: `Main's result holds the native type Queue (in .queue)`.

**Viewer, `vcc graph` and the IDE**

- Signatures already show the name. Show a native type's references where the
  IDE shows a typedef's definition, and as `type` lines in `vcc graph`.

## What generated Rust types derive

Generated structs and enums derive `Debug`, `Clone` and `PartialEq`. The input
structs in `procs.rs` derive `Debug` and `Clone`, and the envs `Debug`, `Clone`
and `Default`. With a raw type inside, each of those asks the same of your type.
Only `Clone` is in the contract.

For a type that holds a native value, at any depth:

| Trait | What to generate | Why |
|---|---|---|
| `Clone` | derived, as today | your type has it |
| `Debug` | written out. A field whose type is native, or an array or map of one, prints `<native>`. Other fields print as today | "no match arm" prints `this`, and leaves print values while debugging |
| `PartialEq` | nothing | it can't be written without asking for it on your type. Generated code never compares structs |
| `Debug` on input structs and envs | dropped | nothing prints them |

- `==` on such a struct doesn't compile. `.sys` can't write one, so only your
  Rust code can meet it. **Adding a native field takes `==` away** from that
  struct and all that hold it, which can break a leaf or a test that uses it.
- `List` and `Map` need no change. Their traits already depend on what they
  hold.
- Types that hold no native value come out exactly as today, so no existing
  golden changes, nor vcc's own code.
- Go needs nothing. `==` on a struct holding a channel or pointer says whether
  it's the same one, and with a slice inside it doesn't compile, as in any Go.

## Every place a value can go

"Nothing" means that copying your type is already right.

| Place | Today | Needs |
|---|---|---|
| Node output, `this` | Rust clones it, or moves it at its last read. Go copies it | nothing |
| Go zeroing a slot | sets the slot to its zero value | nothing |
| Struct update | rebuilds the struct from its fields | nothing |
| Array `+`, map `+` and `-`, `.values`, indexing | copy or share the elements | nothing |
| Map keys | "map keys are ints or strings" | nothing |
| Enum payload, pattern binding | cloned out of the match | nothing |
| Coercion between struct shapes | a helper converts each field | nothing: both sides have the same native type |
| `id(..) as N` | type from the first value | nothing |
| `for each`, `collect` | the env is copied for each element, on threads or goroutines | nothing. Running at once isn't promised, so no test may rely on it |
| `spawn`, `detach` | arguments made first, then moved to a thread or goroutine. Always concurrent | `&` at the call |
| `setup`, `ctx` | Rust keeps it in a static and clones it per request | nothing. It's never dropped |
| Generic arguments | an instance per argument (`ResConn`) | its name in `IdentOf` |
| Recursive types | `Arc<T>` or `*T` where needed | nothing |
| "no match arm" error | prints `this` | the `Debug` above |
| Stubs | same signature as a leaf | `&` |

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
  wrong signature in each language (`&mut T` too), the two signature bugs
  above, a Rust reference that isn't a name, a type outside the crate, a Go
  import cycle, refused bins and routes, and a `setup` that returns one.
- **`guide.rs`**: a right and a wrong example in `vcc help language`.
- **Running it**, with a time limit so a hang fails: the queue example in both
  languages, Go with `-race`; in Rust also the program with a value in every
  place, with a type that has only the four traits, and types that lack `Clone`
  or `Sync` failing to compile. Goldens can't show that sharing works. If this
  is too slow for `cargo test`, it goes in `examples/`, with its command in
  `contributing.md`.
- `cargo test` in `rs/`, and the fixed point.

## Order of commits

0. `language labels`, merged into this idea.
1. Parser, sema, table and viewer.
2. Rust, with its checks and goldens.
3. Go, with its checks and goldens, and the parameter bug.
4. Entry points and JSON.
5. Docs: `language.md`, `projects.md`, `vcc help language`, the index.

None of them uses native types in `src/`, so they need no new row in
`bootstrap.sh`.

## What was tried

Programs were generated with today's vcc and a stand-in struct for the native
type. What this plan would generate was then written in by hand.

| | Result |
|---|---|
| The queue example, 20,000 numbers and two consumers | the right sum in Rust and in Go, and `-race` found nothing |
| Rust consumers that fail while the producer waits | still hanging after 4 seconds. Go stops with the error |
| A Go type in a package that imports the generated types | "import cycle not allowed" |
| A Rust type with only the four traits, in a struct, array, map, enum, recursive type, `for each`, `spawn` and `detach` | with today's derives, 21 errors, all about `Debug` and `PartialEq`. With the table above, it builds and runs |
| `==` on a struct holding it | "binary operation `==` cannot be applied to type `Work`" |
| A Rust type that isn't `Clone`, or isn't `Sync` | doesn't compile, and names the type |
| A plain `Clone` type with a counter | leaves changed copies, and later leaves saw 0. Inside an array, two copies of a struct showed the same change |
