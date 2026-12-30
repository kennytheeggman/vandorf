# Native types

> **Not built yet.** This is the contract, for review. **(Q1)** to **(Q10)**
> mark rules that wait for an answer; each is written as recommended. The
> questions are at the end. Q4 is answered.

A native type is a typedef that names a type written in each backend's
language, the way a func names its implementations:

```
type Queue = go: "../go/queue/queue.go:chan int", rust: "../rs/src/queue.rs:Queue";
type Conn = go: "../go/db/db.go:*sql.DB", rust: "../rs/src/db.rs:Conn";
```

Use one to hold a library's own value, such as a database connection, to
change a value in place, or to build something vandorf doesn't have, such as
a channel. The label before each reference is the language's table name in
`vandorf.toml`, as for funcs. It may be left out only in a project with exactly
one language. The file's extension decides nothing.

vandorf only holds the value and passes it on. Your leaves (the
funcs you write in Go or Rust) do everything else.

Three parties are responsible for something:

| | Responsible for |
|---|---|
| **vandorf** | Every holder has the same value. The same in every language. |
| **You**, writing the type and its leaves | What the value does, and whatever the guide says is yours. |
| **The language backend** | Making vandorf's promises true, in its own way, and saying how in its guide. |

Only the first part below is the same everywhere. A backend may do the rest as
it likes, hidden locks included, as long as its guide says so. If you need
something its guide doesn't say, that's a bug in the guide.

- [What vandorf promises](#what-vandorf-promises)
- [What you're responsible for](#what-youre-responsible-for)
- [What a language backend is responsible for](#what-a-language-backend-is-responsible-for)
- [The Rust guide](#the-rust-guide)
- [The Go guide](#the-go-guide)
- [A complete example: a queue](#a-complete-example-a-queue)

## What vandorf promises

1. **Every holder has the same value.** Passing it on never copies what it
   refers to.
2. **Leaves may change it, and every holder sees the change.** A leaf that
   runs after another in the graph sees what that one did. Leaves that run at
   the same time have no order.
3. **vandorf doesn't protect it.** Two leaves may use it at the same time,
   unless the language's guide says otherwise. That can happen in the branches
   of a `spawn`, detached ones included, in a `for each`, and between requests
   to a server.
4. **It can go anywhere an ordinary value can**, except a map's keys:
   parameters and results, structs, arrays, map values, enum payloads, `id`,
   loops, `spawn`, `for each`, and arguments of generic typedefs
   (`Res<Conn>`). Copying a struct that holds one, with `{ ..base, f = v }`
   for example, gives two structs with the same native value.
5. **It never looks inside.** There are no literals, fields, operators or
   `in` for one, and it can't be a map key. In a pattern it can only be
   bound or `_`. To compare two, write a leaf.
6. **Two declarations are two types**, even if they name the same thing. A
   typedef of a native type (`type Jobs = Queue;`) is another name for it,
   not a second type.
7. **Nothing is undone.** If a leaf changes the value and then fails, the
   change stays.

**`spawn` and `detach` always mean concurrent**, in every language: a branch
keeps going while another waits. **`for each` never promises that.** A
language may run its elements one after another or at once, as it likes. If
elements wait for each other, the program may hang; use `spawn` for that.

### At entry points

A program's entry point decides whether it takes native values.

- `bin` refuses them, in the arguments and in the result. **(Q7)**
- `http` routes and raw routes refuse them, in the request and in the
  response. **(Q7)**
- A server's `setup` may return one, alone or inside another type. Each route
  gets it in `ctx`, and requests share it. The rest of `ctx` still can't
  change.

"Refuse" includes a native type inside a struct, array, map or enum. The
error names the entry point and the type.

## What you're responsible for

- **Name a type and write its leaves**, in each language you build for.
- **Read the language's guide**, and make the type safe for what it doesn't
  cover: use a type that already is, such as a connection pool, or put a lock
  inside.
- **Say so when a leaf overwrites a value**, to reuse its memory for example.
  Put it in the leaf's doc comment. Every holder then has the new contents.
  Whoever needs the old ones copies them first, with a leaf. vcc checks
  nothing here.
- **Close it.** Nothing is closed for you. Write a leaf, and call it. Other
  holders still have the value afterwards, so your leaves must cope with a
  closed one.
- **Avoid deadlocks.** vcc can't find them. Don't hold a lock while you wait
  for something else.
- **Make waiting end.** If one branch of a `spawn` fails, the others aren't
  stopped, and the proc waits for them. A leaf waiting for the failed branch
  must have a way to give up. The guides say what helps.
- **Don't tie it to a thread.** Any leaf may run on any thread.

## What a language backend is responsible for

- Holding the value so that vandorf's promises are true.
- Passing it to leaves in the forms its guide gives, and no others.
- Checking that the type you named exists, and that your leaves' signatures
  match. A missing type is a warning, as a missing func is. A signature that
  doesn't match is an error, which shows every signature the leaf may have.
- Never hanging silently because of a lock it added itself, whatever values
  one call or two calls are given.
- Making a placeholder type, with a warning, when a native type has no
  reference for that language. The program can then be checked and drawn
  before the type is written.
- Shipping a guide, which `vcc help <label>` prints, by the same name as in
  `vandorf.toml`: `vcc help rust`, `vcc help go`. **(Q10)**

It doesn't compare doc comments on native types, as it does for funcs: a
library's type has no place for yours.

## The Rust guide

*This is what `vcc help rust` prints. It's meant to be enough on its own to write a
correct leaf.*

### Writing a leaf

```
func Find(names: []string, at: int): Got = rust: "../rs/src/names.rs:find";
```

```rust
pub fn find(names: types::List<types::Str>, at: i64) -> Result<types::Got, String>
```

- A leaf is a `pub fn` in the file named. It returns `Result<T, E>`. `E` is
  `String`, or anything that converts to `Box<dyn Error + Send + Sync>`. An
  `Err` fails the proc.
- Its parameters have the names and order of the declaration. `_at` may stand
  for `at`.
- A doc comment on the declaration must be repeated on the leaf, word for word.
- Generated types are in the output module, usually `crate::<module>::types`.

| vandorf | Rust |
|---|---|
| `int`, `float`, `bool`, `void` | `i64`, `f64`, `bool`, `()` |
| `string` | `types::Str`, an `Arc<str>` |
| `[]T` | `types::List<T>`: reads like a slice, made with `List::from(vec)` |
| `map[K]V` | `types::Map<K, V>`: reads like a `BTreeMap`, made with `Map::from(btree_map)` |
| struct, enum | `types::Name { .. }`, `types::Name::Variant(..)` |

### Naming a native type

- After the file's `:` goes the name of a `pub` type in that file. For a library's
  type, or one with parameters, write an alias there: `pub type Conn =
  rusqlite::Connection;`. **(Q6)**
- It must be `Send + 'static`, and also `Sync` if it has no lock (below). If
  it isn't, the crate doesn't compile.

### Leaves that take one

Write `&T` or `&mut T`, whichever the leaf needs. A leaf that makes one
returns `T`.

```rust
pub struct Tally {
    seen: Vec<i64>,
}

pub fn new() -> Result<Tally, String> {
    Ok(Tally { seen: vec![] })
}

pub fn note(tally: &mut Tally, item: i64) -> Result<(), String> {
    tally.seen.push(item);
    Ok(())
}

pub fn count(tally: &Tally) -> Result<i64, String> {
    Ok(tally.seen.len() as i64)
}
```

**Your leaves' signatures decide whether there's a lock.** The backend reads
all the program's leaves that take the type:

| | Every leaf takes `&T` | Any leaf takes `&mut T` |
|---|---|---|
| Lock | none | one for each value |
| Leaves on the same value | may run at the same time | **all** take turns, the `&T` ones too |
| The type must be | `Send + Sync` | `Send` |
| A leaf may wait for one in another `spawn` branch | yes | **no: it hangs** |

- **Never wait for another leaf in a type that has a lock.** The other leaf
  can't start until yours returns. A queue, whose `receive` waits for a
  `send`, must take `&T` everywhere and lock inside.
- **One `&mut` leaf changes the rules for all of the type's leaves.** `vcc
  build` says which types have a lock, and which leaf gave it to them: `note:
  Tally has a lock: note takes &mut Tally`. **(Q2)**
- **The lock is held only while your leaf runs.** Its arguments are worked out
  first. A sequence of two leaves isn't one step: another branch's leaf can
  run between them.
- **`&mut` lets you replace the whole value**, with `*tally = other`. Every
  holder then has the new one.

### One call with several values

- **Two different values** are both locked before the leaf runs, always in the
  same order whatever the parameters' order. `Move(from = A, to = B)` and
  `Move(from = B, to = A)` can't hang each other.
- **The same value twice**, `Move(from = A, to = A)`:
  - if both parameters are `&T`, the leaf gets the same value in both;
  - if either is `&mut T`, Rust can't allow it, so the leaf doesn't run and
    the proc fails: `Move was given the same Conn as from and to, and takes
    from as &mut`.

### Inside another type

In a struct, array, map or enum, a native value is a handle named after the
typedef. If `Work` has a field `queue: Queue`, its Rust field has the type
`types::Queue`. **(Q1)**

- `clone()` gives another handle to the same value.
- `types::Queue::from(q)` makes a handle from a new value.
- `==` says whether two handles are the same value. `{:?}` prints only the
  name.
- **Without a lock**, use it like a `&T`: `work.queue.sender`.
- **With a lock**, it's closed: you can store it and pass it on, but not look
  inside. To use the value, give the leaf a parameter of its own:
  `Note(tally = Work.tally)`. For an array, use `for each`. This is what lets
  the backend rule out hangs between its own locks.

**To keep a value, or return one you were given**, take it in a struct and
clone the handle. A leaf can't keep a `&T`.

### Things to know

- **A returned value moves.** Its address is fixed only once your leaf has
  returned it. Don't register its address in the leaf that makes it: use a
  second leaf, or `Box` what must not move.
- **It's freed when the last holder is gone.** That can be later than its last
  use, and what a server's `setup` returned is never dropped. Don't rely on
  `Drop` to signal anything. Close it with a leaf.
- **Nothing tells a waiting leaf that another branch failed.** Give up after a
  while, or have the failing leaf close the value first. **(Q3)**
- **If a leaf panics while it has the lock**, every later leaf given that value
  fails with an error that says so. **(Q9)**
- **Don't call a `run_<proc>` function from a leaf that has a lock.** If it
  uses the same value, it hangs.

## The Go guide

*This is what `vcc help go` prints. It's meant to be enough on its own to write a
correct leaf.*

### Writing a leaf

```
func Find(names: []string, at: int): Got = go: "../go/names/names.go:Find";
```

```go
func Find(ctx context.Context, names []string, at int) (types.Got, error)
```

- A leaf is an exported func in the file named. It takes `ctx` first, and
  returns its result and an `error`, or only an `error` for `void`. An error
  fails the proc.
- Its parameters have the names and order of the declaration. `_` may stand
  for any name.
- A doc comment on the declaration must be repeated on the leaf, word for word.
- Generated types are in the package `types`, under the output directory.

| vandorf | Go |
|---|---|
| `int`, `float`, `bool`, `string` | `int`, `float64`, `bool`, `string` |
| `[]T`, `map[K]V` | `[]T`, `map[K]V`. Never change one you were given |
| struct | `types.Name`, its fields capitalized |
| enum | `types.Name{Tag: "Item", Item: 3}`: `Tag` names the variant, and the field of that name holds its payload |

### Naming a native type

- After the file's `:` goes a type, as you'd write it in that file: `chan int`,
  `*sql.DB`, `*Conn`. Package names mean what that file imports, so
  `db.go:*sql.DB` needs `database/sql` imported in `db.go`.
- **It must be a reference**: a pointer, channel, map, func or interface.
  Anything else is copied each time it's passed, and holders stop seeing each
  other's changes. vcc refuses what it can see isn't one (`int`, `[]T`,
  `[4]T`, `struct{..}`). It can't tell for a name, such as `sql.DB`, so that's
  on you. **(Q5)**
- **A slice isn't one.** Its length is copied. Use a pointer to a struct that
  holds it.
- **A type of your own needs a package that doesn't import the generated
  types.** They import your type's package, and Go doesn't allow a cycle. The
  leaves can live elsewhere. This doesn't concern built-in and library types,
  such as `chan int`. **(Q8)**

### Leaves that take one

Everywhere, also inside structs, arrays, maps and enums, it's the type as you
wrote it. The backend adds nothing: no wrapper and no lock.

```go
type Tally struct {
	mu   sync.Mutex
	seen []int
}

func New(ctx context.Context) (*Tally, error) {
	return &Tally{}, nil
}

func Note(ctx context.Context, tally *Tally, item int) error {
	tally.mu.Lock()
	defer tally.mu.Unlock()
	tally.seen = append(tally.seen, item)
	return nil
}
```

- **Lock it yourself** if two leaves can use it at once and one changes it.
  Every leaf must take the lock, those that only read too. Nothing tells you
  if you forget; `go run -race` may.
- **A call can be given the same value twice.** `Move(from = A, to = A)` runs,
  and locking both hangs. Compare them first.
- **Lock two values in a fixed order**, by an id for example. If one call locks
  A then B, and another B then A, they can hang.
- **A leaf may keep the value, or return the one it was given.**

### Things to know

- **When another branch fails, `ctx` is cancelled.** A leaf that waits must
  watch `ctx.Done()`, or the proc waits for it forever. A detached branch's
  `ctx` isn't cancelled.
- **Copy slices and maps on the way in and out.** If a leaf returns a slice
  that the native value still uses and changes, an ordinary vandorf value
  changes with it. The same goes for keeping one you were given.
- **`nil` is passed on like any value.** Return an error instead.
- **It's freed by the garbage collector**, some time after the last holder is
  gone. Close it with a leaf.

## A complete example: a queue

A program sends numbers through a queue to two consumers and adds up what
they got. The queue is a native type. Everything that decides what happens
next is in the `.sys`.

`sys/queue.sys`:

```
type Queue = go: "../go/queue/queue.go:chan int", rust: "../rs/src/queue.rs:Queue";
type Got = enum { Closed, Item(int) };

proc Main(count: int): int {
	func Open(size: int): Queue = go: "../go/queue/queue.go:Open", rust: "../rs/src/queue.rs:open";

	Main -> Open(size = 4);
	Open -> spawn {
		Produce(work = { queue = this, left = Main.count }),
		Consume(jobs = this, sum = 0) as A,
		Consume(jobs = this, sum = 0) as B
	} join Add(a = this.A, b = this.B);
}

proc Produce(work: { queue: Queue, left: int }): void {
	func Send(jobs: Queue, item: int) = go: "../go/queue/queue.go:Send", rust: "../rs/src/queue.rs:send";
	func Close(jobs: Queue) = go: "../go/queue/queue.go:Close", rust: "../rs/src/queue.rs:close";

	Produce switch {
		(this.work.left == 0) -> Close(jobs = this.work.queue),
		else -> Send(jobs = this.work.queue, item = this.work.left)
	};
	Send -> Produce(work = { ..Produce.work, left = Produce.work.left - 1 });
}

proc Consume(jobs: Queue, sum: int): int {
	func Receive(jobs: Queue): Got = go: "../go/queue/queue.go:Receive", rust: "../rs/src/queue.rs:receive";

	Consume -> Receive(jobs = this.jobs);
	Receive switch {
		Item(n) -> Consume(jobs = Consume.jobs, sum = Consume.sum + n),
		Closed() -> id(Consume.sum)
	};
}

proc Add(a: int, b: int): int {
	Add -> id(this.a + this.b);
}
```

`go/queue/queue.go`. A Go channel is already a reference, and safe to share.
Each leaf that waits also watches `ctx`, so it gives up if another branch
fails:

```go
package queue

import (
	"context"

	"example.com/queue/app/types"
)

func Open(ctx context.Context, size int) (chan int, error) {
	return make(chan int, size), nil
}

func Send(ctx context.Context, jobs chan int, item int) error {
	select {
	case jobs <- item:
		return nil
	case <-ctx.Done():
		return ctx.Err()
	}
}

func Close(ctx context.Context, jobs chan int) error {
	close(jobs)
	return nil
}

func Receive(ctx context.Context, jobs chan int) (types.Got, error) {
	select {
	case item, ok := <-jobs:
		if !ok {
			return types.Got{Tag: "Closed"}, nil
		}
		return types.Got{Tag: "Item", Item: item}, nil
	case <-ctx.Done():
		return types.Got{}, ctx.Err()
	}
}
```

`rs/src/queue.rs`. Rust's channel has two ends, and its receiver can't be
shared, so both go in a type with locks of its own. Its leaves wait for each
other, so they all take `&Queue`:

```rust
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::Mutex;

use crate::app::types;

pub struct Queue {
    // None once it's closed.
    sender: Mutex<Option<SyncSender<i64>>>,
    receiver: Mutex<Receiver<i64>>,
}

pub fn open(size: i64) -> Result<Queue, String> {
    let (sender, receiver) = sync_channel(size as usize);
    Ok(Queue { sender: Mutex::new(Some(sender)), receiver: Mutex::new(receiver) })
}

pub fn send(jobs: &Queue, item: i64) -> Result<(), String> {
    // Clone the sender out, so the lock isn't held while waiting for room.
    let sender = jobs.sender.lock().unwrap().clone();
    sender.ok_or("the queue is closed")?.send(item).map_err(|e| e.to_string())
}

pub fn close(jobs: &Queue) -> Result<(), String> {
    *jobs.sender.lock().unwrap() = None;
    Ok(())
}

pub fn receive(jobs: &Queue) -> Result<types::Got, String> {
    // Other receivers wait for this lock instead of for an item.
    Ok(match jobs.receiver.lock().unwrap().recv() {
        Ok(item) => types::Got::Item(item),
        Err(_) => types::Got::Closed,
    })
}
```

Who did what:

- **vandorf** gave the three branches, and the struct in `Produce`, the same
  queue.
- **You** made it safe to share, closed it once the last number was sent, and
  didn't hold the sender's lock while waiting.
- **The backend** put the Rust queue in an `Arc`, with no lock, since every
  leaf takes `&Queue`. It passed Go's channel as it is.

If any Rust leaf here took `&mut Queue`, the program would hang: `receive`
would wait for an item with the lock held, and `send` could never bring one.

One thing is still open in the Rust version. If both consumers failed,
nothing would tell `send`, which would wait for room forever. In this program
`receive` never returns an error. A leaf that can fail should close the queue
first, or `send` should give up after a while. **(Q3)**

## Not in this version

Generic native types (`Queue<T>`), freeing in C, allocation in a kernel,
and vcc overwriting values by itself to save memory (your leaves may). For
now, a C backend never frees a native value.

## Open questions

- **Q1. What does a Rust leaf see when the value is inside another type?** It
  can't be `&T` there. *Recommended:* a generated handle, `types::Name`, that
  reads like a `&T` without a lock and is closed with one. If a locked handle
  could be opened, a leaf could lock two values in any order, and the backend
  could no longer rule out hangs. The cost: no leaf can work on an array of
  locked values at once.
- **Q2. How do you find out that a type got a lock?** One new `&mut` leaf makes
  all the type's leaves take turns, and can hang one that waits, with no
  change in the `.sys`. *Recommended:* a line in `vcc build`'s output each
  time, and a comment on the generated type.
- **Q3. How does a waiting Rust leaf learn that another branch failed?** Today
  Go cancels `ctx`, and Rust has nothing, so the Rust program hangs.
  *Recommended:* say so in the guide now, and give Rust leaves a way to be
  cancelled in an idea of its own.
- **Q5. Should vcc refuse Go types it can see aren't references?**
  *Recommended:* yes. Otherwise the first promise is silently false.
- **Q6. What may follow the file's `:` for Rust?** *Recommended:* only the name of a
  `pub` type in that file, with an alias for the rest. vcc can check a name,
  and it needn't work out what a whole type means in another file.
- **Q7. Do entry points refuse native results too?** The draft names `bin`
  arguments and `http` routes. *Recommended:* yes, both ways, at any depth.
  There's no text or JSON for one.
- **Q8. Is it all right that a Go type of your own needs its own package?**
  *Recommended:* yes, with an error from vcc that explains it, instead of
  Go's "import cycle not allowed". The way out would be generating types and
  code in one package.
- **Q9. What happens to a locked Rust value after a leaf panics with it?**
  *Recommended:* later leaves fail with an error. The other way is to carry
  on with a value that may be half changed. The cost: a server whose `setup`
  value breaks this way fails until it's restarted.
- **Q10. What does `vcc help go` do in a project without `[go]`?** *Recommended:*
  print the guide anyway, with a note on stderr that this project doesn't
  configure Go. You read it to decide whether to add the language. Outside a
  project it prints with no note.
