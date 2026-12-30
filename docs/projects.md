# Projects

A project is a `vandorf.toml` and the `.sys` files under its source
directories. All of them share one namespace, so any file can use any
other's types, interfaces and procs.

## Commands

```
vcc init                 # start a project here: a vandorf.toml to fill in
vcc check                # check the project
vcc build [<bin>]        # generate the libraries, and every bin or just <bin>
vcc test                 # build, then run each language's test commands
vcc graph [<proc>...]    # each proc's nodes and edges, or these procs', as text
vcc doc                  # the visualizer document (JSON), on stdout
vcc help language        # how to write vandorf: a guide
vcc --help
```

All but `init` work on the nearest `vandorf.toml` in the current directory or its
parents. `-C <dir>`, anywhere in a command, runs it as if started in `<dir>`:
`vcc check -C examples/demo`. Errors name the file and position they're in,
with the line and a caret under it.

`vcc check --json` prints what it found as JSON on stdout instead, for tools
and agents: `{"ok", "files", "procs", "errors", "warnings"}`, each error `{"file",
"line", "col", "endLine", "endCol", "at", "end", "message"}`. Lines and
columns count from 1, in characters; the end is just past the span; `at` and
`end` are byte offsets. When the project can't be loaded (no manifest, or a
wrong one) `file` is `""` and there's only the message. It exits 1 if there
are errors, as `vcc check` does. A warning has the same fields, its `level`
(`"warning"` or `"note"`) and its `notes`, the lines under it.

`vcc graph` prints the graphs the diagram draws as text: for each proc, its
signature and where it's declared, its nodes with their signatures and
implementations, and its edges, one per call an edge can end in, a back edge
marked `// loop`. A nested proc is named `Outer.Inner`:

```
$ vcc graph Calc -C examples/demo
proc Calc(base: int): int  // sys/calc.sys:7
nodes:
  func Build(base: int): Expr  // go: ../go/app/impl.go:Build, rust: ../rs/src/impls.rs:build
  func Eval(e: Expr, scale: int): int  // go: ../go/app/impl.go:Eval, rust: ../rs/src/impls.rs:eval
  Twice = Eval(e: Expr, scale: int): int
  func Total(xs: []int): int  // go: ../go/app/impl.go:Total, rust: ../rs/src/impls.rs:total
edges:
  Calc -> Build(base = this.base)
  Build -> Eval(e = Add({ l = Neg(this), r = Lit(10) }), scale = 1)
  Eval -> Eval(e = Build, scale = 2) as Twice
  Twice -> Total(xs = [Eval, Twice, 100])
```

`vcc init` writes a `vandorf.toml` to fill in, named after the current directory.
In a project already, it changes nothing.

`vcc help language` prints a guide to writing vandorf, for people and agents: the
workflow, the language with the error each rule gives, idioms, and projects. It's
built into vcc, so it matches its version and there's nothing to install.

After generating a language, `build` runs that language's `post` commands;
`test` builds everything, then runs each language's `test` commands. They're
shell commands run in order in the manifest's directory; the first that
fails fails the command.

## vandorf.toml

```toml
[project]
name = "demo"
sources = ["sys"]          # directories searched for .sys files; default ["."]

[go]                       # optional: the Go library
out = "go/app"             # the code package; types in out/types
# package = "app"          # default: out's directory name
# module = "example.com/demo/go/app"   # out's import path; default from go.mod
# types_dir = "types"      # the types package, relative to out; "." inlines it
post = ["go build -C ./go ./cmd/demo"]
# test = ["go test -C ./go ./..."]

[rust]                     # optional: the Rust library
out = "rs/src/app"         # a module under a crate's src/
# module_dir = "app"       # out relative to src/; default from the crate's Cargo.toml
post = ["cargo build --manifest-path rs/Cargo.toml"]
test = ["cargo test --manifest-path rs/Cargo.toml"]

[bin.demo]                 # an executable per backend, running a proc
entry = "Main"             # default "Main"
# go = "go/cmd/demo"       # Go main package; default <go.out>/../cmd/<name>
# rust = "bin/demo.rs"     # under the crate's src/; default bin/<name>.rs

[http.api]                 # an HTTP server per backend
addr = "127.0.0.1:8099"
# setup = "Setup"
# cli = "Cli"              # `api <command> ...` runs proc Cli instead of serving
routes = { "POST /api/measure" = "Measure", "GET /api/hello" = "Hello" }
# raw = { "GET /health" = "Health" }
static = { "/" = "web/index.html" }
# go = "go/cmd/api"
# rust = "bin/api.rs"
```

Unknown fields and tables are errors, so a typo doesn't go unnoticed.
Hidden directories, `target` and `node_modules` aren't searched for
sources.

## Generated code

Each backend emits two artifacts:

- **types**: a named type for every struct and enum shape. Structurally equal
  types share one name, taken from their typedef or from where the shape
  first appears (e.g. `ForEachStartOut`, `MainStartOut`). Depends on
  nothing but the files of the program's [native types](native-types.md).
- **code**: one state machine per proc. Depends on the types and the
  implementations.

| | types | code |
|---|---|---|
| Go | `<out>/types/types_vandorf.go`, its own package (`types_dir = "."` to inline) | `<out>/*_vandorf.go` |
| Rust | `<out>/types.rs` | `<out>/mod.rs`, `<out>/procs.rs` |

Go needs the separate package: the code package imports the
implementations, so implementations in other packages can only reach the
types if they live elsewhere.

Each top-level proc gets a typed entry point: `run_<proc>` in Rust,
`Run<Proc>` in Go. Generated code isn't meant to be checked in: run
`vcc build` before building or testing the Go module or the Rust crate.
Neither backend overwrites a file it didn't generate.

## Implementations

A func names its implementation in each language by the language's table in
`vandorf.toml`: `go:` for `[go]`, `rust:` for `[rust]`:

```
func Start(i: int): { l: []int, s: string } = go: "../go/app/impl.go:Range", rust: "../rs/src/impls.rs:range";
```

- A project that configures one language can leave the label out: the
  reference is for that language. A file's extension decides nothing.
- Two references for one language in a declaration are an error.
- A label that's no language of the project is allowed, since projects that
  build other languages can share a `.sys` file. `vcc check` notes each such
  label once, in case it's a typo.
- Until the next release, a project with several languages can still leave
  labels out, and a reference then goes by its extension (`.go`, `.rs`), as it
  did before labels. `vcc` warns, showing the declaration to write.

Paths are relative to the `.sys` file naming them; each backend resolves
them against its output directory.

- **Go**: the module needs `go 1.22` or later in its `go.mod`. With an older
  one, generated code compiles, but the branches of a `spawn` mix up their
  arguments. A file in the code package is called directly; one elsewhere is
  imported (its path from `go.mod`, or `module`).
  `func Range(ctx context.Context, i int) (types.ForEachStartOut, error)`;
  void funcs return just `error`.
- **Rust**: a file in the crate is mapped to a module path (`src/impls.rs` →
  `crate::impls`; the output's place under `src/` comes from `Cargo.toml`,
  or `module_dir`). A file outside the crate's `src/` is mounted in the
  generated `mod.rs` (`#[path = "../../leaves/io.rs"] mod io;`) and called
  as `super::io::f`; its stem must be unique among such files.
  `pub fn range(i: i64) -> Result<types::ForEachStartOut, E>` with
  `E: Into<Box<dyn Error + Send + Sync>>`; void is `()`.

`vcc build` warns when a referenced file or function is missing, naming
where the func is declared and printing the expected signature, after the
func's doc comment; the generated code calls it, so it doesn't compile until
it's written. A func that names no implementation for a language calls a
generated stub there, which fails when it runs.

An implementation that exists is checked against its declaration, after
generating each language and before its `post` commands compile it:

- **Its signature**: the parameters' names and types, and the result, as
  above. Types compare by the names codegen gives them, without module or
  package paths, so a generic typedef's instance is its generated name
  (`func Read(path: string): Res<string>` is
  `pub fn read(path: Str) -> Result<ResString, String>`, `R<[]Tok>` is
  `RTokList`), a struct equal to an instance is that instance (`R<int>` and
  `{ x: int, pos: int }` are both `RInt`), and a typedef alias may be
  written either way (`Ids` or `List<i64>`). A parameter may be `_x` (Rust)
  or `_` (both) for any name, and Go's `a, b int` names two.
- **Its doc comment**, `///` lines in Rust and `//` lines in Go above the
  function (and above any attributes): the same text as the declaration's
  [doc comment](language.md#doc-comments), apart from the markers. A doc on
  one side only is a mismatch too.

```
error: Read is implemented by fn read in rs/src/impls.rs, whose signature doesn't match: it returns `Result<Str, _>`, expected `Result<ResString, _>`
 --> sys/io.sys:8:6
  |
8 | func Read(path: string): Res<string> = go: "../go/app/impl.go:Read", rust: "../rs/src/impls.rs:read";
  |      ^^^^
  = expected:
    /// Reads the file at path.
    pub fn read(path: crate::app::types::Str) -> Result<crate::app::types::ResString, E>
  = found: fn read(path: Str) -> Result<Str, String>
```

A [native type](native-types.md) may be written as itself or by its typedef's
name (`*sql.DB` or `types.Conn`), and a Rust parameter of one is `&T`. Its own
reference is checked too: a missing file or type is a warning, and so is having
none for a language, where generated code gets a placeholder.

Each mismatch is an error, and the build stops with all of a language's.
So a func's declaration, its signature and its doc, is a complete spec of
its implementation: whoever writes it can work from that alone, and
vcc rejects one that drifts from it.

## Executables

A bin (`[bin.<name>]`) runs a top-level proc, `Main` by default (an error if
there is none). Its parameters are either `int`, `float`, `bool` or
`string`, taken from the command line in declared order (`usage: demo <a:
int> <b: string>`), or a single `[]string`, which gets the arguments as they
are. The result is printed. It can't be or hold a
[native type](native-types.md), and neither can the parameters.

- **Go**: a `package main` importing the code package
  (`<go.out>/../cmd/<name>`).
- **Rust**: a file under the crate's `src/` (`bin/<name>.rs`) calling
  `<crate>::<module>::run_<entry>`, so the crate needs a `lib.rs` that
  declares the module.

An existing hand-written `src/main.rs` is left alone (the command fails
instead).

## HTTP servers

`[http.<name>]` generates a server for each configured backend, with the
same routes, JSON and responses. Each listens on `addr` unless given
`--addr host:port`.

**Routes** (`routes`) run a top-level proc through its typed entry point;
only the request and the result cross as JSON.

- A proc's parameters come from a JSON object body, or from the query string
  (each value read as JSON if it parses, else as a string).
- Structs are objects, maps objects keyed by string, and enums `"Tag"` or
  `{"Tag": payload}`.
- Results are 200 and JSON. A request that doesn't decode is a 400, a proc
  that fails a 500, both with `{"error": ".."}`.
- Neither can be or hold a [native type](native-types.md), except in `ctx`.

**Raw routes** (`raw`) hand the proc the request and send back what it
returns, for anything that isn't JSON in and out. The proc takes one
parameter shaped `{ method: string, path: string, query: map[string]string,
headers: map[string]string, body: string }` and returns `{ status: int,
headers: map[string]string, body: string }`. vcc's own IDE is served this
way.

**Static files** (`static`) map a URL path to a file, relative to the
manifest, embedded in the executable.

**Setup**: a server with `setup` runs that top-level proc, which takes no
parameters, once before it listens; if it fails, the server exits without
listening. Its result is the server's context: every route and raw proc must
take a parameter `ctx` of exactly its type, which the server fills (a
request's `ctx` is ignored). Each request gets a copy, so state that changes
between requests belongs in a [native type](native-types.md) that's a handle,
such as a connection pool, or behind an interface.

**Commands**: a server with `cli` is a command line too. When its first
argument is a command rather than a flag (or is `-h` or `--help`), it runs
that top-level proc on the arguments instead of serving. The proc takes a
single `[]string` and gives nothing (`void`); it fails to exit 1 with its
error. With no arguments, or `--addr`, the server serves as usual. grove
uses this for `grove branch` and the other commands it gives agents.

- **Go**: `http_vandorf.go` in the code package (the JSON codec, a
  `net/http` server and an `HTTPHandle<Name>` per server, standard library
  only) and a `package main` per server. Static files are written into the
  main package as strings (`go:embed` can't reach outside its directory), so
  rebuild after changing one.
- **Rust**: `http.rs` in the module (the JSON codec, a std-only server and a
  `handle_<name>` per server) and the server's executable under the crate's
  `src/`.

The demo's `[http.api]` serves `examples/demo/sys/api.sys`:

```
curl -s localhost:8099/api/measure -d '{"shapes": ["Dot", {"Circle": 1}, {"Rect": {"w": 2, "h": 3}}]}'
curl -s 'localhost:8099/api/hello?name=vandorf&times=2'
```
