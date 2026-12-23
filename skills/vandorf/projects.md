# Projects

A project is a `vandorf.toml` and the `.sys` files under its `sources`.

```
vcc check [--json]       # check it
vcc graph [<proc>...]    # procs' nodes and edges, as text
vcc build [<bin>]        # generate code, check implementations, run the post commands
vcc test                 # build, then run the test commands
vcc init --refresh       # after upgrading vcc: update this guide and the skills
```

Each finds the nearest `vandorf.toml` at or above the working directory. `-C
<dir>` runs it elsewhere.

## vandorf.toml

```toml
[project]
name = "shop"
sources = ["sys"]                # directories searched for .sys files

[rust]
out = "rs/src/app"               # a module in a crate you own: `pub mod app;` in lib.rs
post = ["cargo build --manifest-path rs/Cargo.toml"]
test = ["cargo test --manifest-path rs/Cargo.toml"]

[go]
out = "go/app"                   # a package in a module you own; types in go/app/types
post = ["go build -C ./go ./..."]
test = ["go test -C ./go ./..."]

[bin.shop]                       # an executable for each backend
entry = "Main"                   # the proc it runs

[http.api]                       # a server for each backend
addr = "127.0.0.1:8099"
routes = { "POST /api/total" = "TotalRoute", "GET /api/hello" = "Hello" }
static = { "/" = "web/index.html" }
```

One backend is enough. `vcc` doesn't make the crate or the Go module:
`Cargo.toml` with `src/lib.rs`, and `go.mod`, are yours. Unknown fields are
errors. Generated code isn't checked in: put it in `.gitignore` (`rs/src/app/`,
`rs/src/bin/`, `go/app/*_vandorf.go`, `go/app/types/`, `go/cmd/`).

## Implementing funcs

Run `vcc build` and copy the signature it prints:

```
warning: Main.Words is implemented by fn words in rs/src/impls.rs, which does not define it
 --> sys/wc.sys:9:7
  = expected:
    /// The words of text.
    pub fn words(text: crate::app::types::Str) -> Result<crate::app::types::List<crate::app::types::Str>, E>
```

The build checks that the function's name, parameters, types and doc comment
match the declaration, word for word in the doc. When they don't, change
whichever is wrong; the declaration is the spec. A parameter that isn't used
may be called `_n` (Rust) or `_` (both).

### Rust

```rust
use crate::app::types::*;

/// The words of text.
pub fn words(text: Str) -> Result<List<Str>, String> {
    Ok(text.split_whitespace().map(Str::from).collect())
}
```

| vandorf | Rust |
|---|---|
| `int` `float` `bool` | `i64` `f64` `bool` |
| `string` | `Str` (`Arc<str>`): `&*s` is a `&str`, `"x".into()` makes one |
| `[]T` | `List<T>`: derefs to `[T]`; `.collect()` or `vec.into()` makes one |
| `map[K]V` | `Map<K, V>`: derefs to `BTreeMap<K, V>`; `.collect()` makes one |
| `void` | `()` |
| `type S = { a: int }` | `S { a: 1 }` |
| `type E = enum { A, B(int) }` | `E::A`, `E::B(1)` |

The error can be any type that turns into a boxed error; `String` does.
Fields that make a type contain itself are an `Arc<..>`: `.into()` wraps one.

### Go

```go
// The words of text.
func Words(ctx context.Context, text string) ([]string, error) {
	return strings.Fields(text), nil
}
```

`int`, `float64`, `bool`, `string`, `[]T`, `map[K]V`. A void func returns just
`error`. Structs have exported fields: `types.S{A: 1}`. An enum is a struct with
a `Tag` and a field per variant: `types.E{Tag: "B", B: 1}`, and `switch e.Tag {
case "B": .. e.B }`. Fields that make a type contain itself are pointers. Never
change a map or slice you're given.

### Names of types

A struct or enum with a typedef is called that. One written out in place is
named after where it first appears: `Main`'s func `Mk` returning a struct gives
`MainMkOut`. A generic's instance has its arguments after it: `Res<string>` is
`ResString`, `Res<[]Item>` is `ResItemList`. Give a type a typedef when
implementations use it.

## Executables

A bin's proc takes `int`, `float`, `bool` and `string` parameters from the
command line in order, or one `[]string` with all the arguments. Its result is
printed. A failure prints `error: ..` and exits 1.

## HTTP servers

A proc in `routes` takes its parameters from the JSON body, or from the query
string, and its result is sent back as JSON. Structs are objects, enums `"Tag"`
or `{"Tag": payload}`. A request that doesn't decode is a 400, a proc that fails
a 500. For anything else (headers, status codes, HTML) use `raw`, whose proc
takes and gives the whole request and response:

```sys
type HttpRequest = { method: string, path: string, query: map[string]string, headers: map[string]string, body: string };
type HttpResponse = { status: int, headers: map[string]string, body: string };

// Serves GET /health, a raw route.
proc Health(req: HttpRequest): HttpResponse {
	Health -> id({ status = 200, headers = ["Content-Type": "text/plain"], body = "ok" });
}
```

`setup` names a proc run once before serving, whose result every route takes as
a parameter `ctx`. State that changes between requests belongs behind an
interface.

## Testing

Test procs through their generated entry points, with values:

- Rust: `app::run_total(..)` for `proc Total`, giving a `Result`.
- Go: `app.RunTotal(ctx, ..)`, giving a value and an `error`.

Funcs are plain functions: test them directly.
