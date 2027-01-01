# Native types

A native type is a typedef that names a type written in each backend's
language, the way a func names its implementations:

```
type Queue = go: "../go/queue/queue.go:chan int", rust: "../rs/src/queue.rs:Queue";
type Conn = go: "../go/db/db.go:*sql.DB", rust: "../rs/src/db.rs:Conn";
```

Use one to hold a library's own value, such as a database connection, or to
build something vandorf doesn't have, such as a channel. Only your leaves, the
funcs you write in Go or Rust, look inside it.

The label before each reference is the language's table name in
`vandorf.toml`, as for funcs. It may be left out only in a project with exactly
one language.

## The rule: vandorf copies it

**vandorf copies a native value whenever it passes it on, the way the language
copies that type. It adds nothing: no wrapper and no lock.**

So the type you name decides whether the value is shared:

| | A handle: copies share one value | A plain value: each copy is its own |
|---|---|---|
| Go | `*T`, `chan T`, `map[K]V`, `func(..)`, most interfaces | `int`, structs, arrays, `[]T` (its length is copied) |
| Rust | a type whose `clone()` shares, such as one around an `Arc` | any other `Clone` type |

**Name a handle, unless the value never changes.** If a leaf changes a plain
value, it changes one copy, and the others don't show it. Don't count on which
ones do: vandorf shares its arrays and maps instead of copying them, and Rust
moves a value it won't read again. vcc doesn't warn you, and refuses nothing for
this reason.

## What vandorf promises

These are the same in every language.

1. **A native value can go anywhere an ordinary value can**, except a map's
   keys: parameters and results, structs, arrays, map values, enum payloads,
   `id`, loops, `spawn`, `for each`, and arguments of generic typedefs
   (`Res<Conn>`). There, too, it has the type you wrote.
2. **vandorf never looks inside.** There are no literals, fields, operators
   or `in` for one. In a pattern it can only be bound or `_`. To compare two,
   write a leaf.
3. **Two declarations are two types**, even if they name the same thing. A
   typedef of a native type (`type Jobs = Queue;`) is another name for it,
   not a second type.
4. **Leaves run in the graph's order.** Through a handle, a leaf sees what the
   leaves before it changed. Nothing is undone when a leaf fails.
5. **`spawn` and `detach` always mean concurrent**: a branch keeps going while
   another waits. **`for each` never promises that.** A language may run its
   elements one after another or at once, as it likes. If elements wait for
   each other, the program may hang; use `spawn` for that.

vcc checks that the type you named exists, and that your leaves' signatures
match. A missing type is a warning. A wrong signature is an error, which shows
the right one. If a native type has no reference for a language, vcc makes a
placeholder and warns, so you can check and draw a program before writing the
type.

### At entry points

- `bin` and `http`, raw routes included, refuse native values, in and out, at
  any depth. The error names the entry point and the type.
- A server's `setup` may return one, alone or inside another type. Each route
  gets a copy in `ctx`. With a handle, all requests share the value.

## What you're responsible for

- **Make it safe to use at once.** Two leaves can have the same value at the
  same time in the branches of a `spawn`, in a `for each`, and between requests
  to a server. Use a type that's already safe, such as a channel or a
  connection pool, or put a lock inside.
- **Avoid deadlocks.** Don't hold a lock while you wait for something else. One
  call may be given the same value twice, `Move(from = A, to = A)`, so compare
  before locking both. Lock two values in a fixed order.
- **Make waiting end.** If one branch of a `spawn` fails, the proc still waits
  for the others. A leaf that waits needs a way to give up.
- **Say so when a leaf overwrites a value**, to reuse its memory for example.
  Put it in the leaf's doc comment. Whoever needs the old contents copies them
  first, with a leaf. vcc checks nothing here.
- **Close it.** Nothing is closed for you. Write a leaf, and call it. Others may
  still have the value, so your leaves must cope with a closed one.
- **Don't tie it to a thread.** Any leaf may run on any thread.

## Rust

```rust
#[derive(Clone)]
pub struct Conn(Arc<Mutex<rusqlite::Connection>>);

pub fn open(path: types::Str) -> Result<Conn, String>
pub fn count(conn: &Conn, table: types::Str) -> Result<i64, String>
```

- **Name a `pub` type in the file.** For anything else, write an alias there. A
  library's type that's already a handle, as most connection pools are, needs
  nothing more: `pub type Pool = r2d2::Pool<Manager>;`.
- **It must be `Clone + Send + Sync + 'static`.** If it isn't, the crate
  doesn't compile. It needs nothing else, not even `Debug`.
- **`derive(Clone)` alone doesn't make a handle.** What must be shared goes in
  an `Arc`, and what changes goes in a lock inside the `Arc`.
- **Leaves take `&T`.** One that makes a value returns `T`. `&mut T` isn't a
  form. To keep a value, or return the one you were given, `clone()` it.
- **Inside a struct, array, map or enum** it's your type too: `work.queue` is a
  `Queue`.
- **You can't use `==` on a generated type that holds one**, however deep,
  since your type may not have `==`. `{:?}` works, and prints `<native>` in its
  place.
- **Nothing tells a waiting leaf that another branch failed.** Give up after a
  while, or have the failing leaf close the value first.
- **A panic is your type's business.** A `std` `Mutex` is poisoned by a leaf
  that panics while holding it, and `lock().unwrap()` panics from then on.
- **Don't rely on `Drop` to signal anything.** The proc may hold a copy for
  longer than your last leaf uses it, and what a server's `setup` returned is
  never dropped.

## Go

```go
func Open(ctx context.Context, path string) (*sql.DB, error)
func Count(ctx context.Context, conn *sql.DB, table string) (int, error)
```

- **Write the type as you would in that file**: `chan int`, `*sql.DB`, `*Conn`.
  Package names mean what the file imports, so `db.go:*sql.DB` needs
  `database/sql` imported in `db.go`.
- **Leaves take and return it as you wrote it**, and it has that type inside
  structs, arrays, maps and enums.
- **A struct with a lock in it must be a pointer.** A copied `sync.Mutex`
  protects nothing.
- **A type of your own needs a package that doesn't import the generated
  types.** They import your type's package, and Go doesn't allow a cycle. The
  leaves can live elsewhere, and vcc's error explains this. vcc looks in the
  files your references name; an import in another file of the package gives
  Go's own error, `import cycle not allowed`. None of this concerns
  built-in and library types, such as `chan int`.
- **When another branch fails, `ctx` is cancelled.** A leaf that waits must
  watch `ctx.Done()`. A detached branch's `ctx` isn't cancelled.
- **Nothing tells you if a value isn't safe to share.** `go run -race` may.
- **Copy slices and maps on the way in and out.** If a leaf returns a slice
  that the native value still uses and changes, an ordinary vandorf value
  changes with it. The same goes for keeping one you were given.

## A complete example: a queue

A program sends numbers through a queue to two consumers and adds up what
they got. Everything that decides what happens next is in the `.sys`.

(`examples/demo/sys/pool.sys` is another to run: a pool of workers, with a Go
type of its own.)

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

`go/queue/queue.go`. A Go channel is already a handle, and safe to share. Each
leaf that waits also watches `ctx`:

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

`rs/src/queue.rs`. Rust's channel has two ends. Each goes in an `Arc`, so that
clones share it, and in a lock:

```rust
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};

use crate::app::types;

#[derive(Clone)]
pub struct Queue {
    // None once it's closed.
    sender: Arc<Mutex<Option<SyncSender<i64>>>>,
    receiver: Arc<Mutex<Receiver<i64>>>,
}

pub fn open(size: i64) -> Result<Queue, String> {
    let (sender, receiver) = sync_channel(size as usize);
    Ok(Queue {
        sender: Arc::new(Mutex::new(Some(sender))),
        receiver: Arc::new(Mutex::new(receiver)),
    })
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

If both Rust consumers failed, nothing would tell `send`, which would wait for
room forever. Here `receive` never returns an error. A leaf that can fail should
close the queue first.

## Not in this version

- Generic native types (`Queue<T>`).
- Telling a waiting Rust leaf that another branch failed.
- Freeing in C: for now, a C backend never frees a native value.
- Allocation in a kernel.
- vcc overwriting values by itself to save memory. Your leaves may.
