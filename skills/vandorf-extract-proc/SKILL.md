---
name: vandorf-extract-proc
description: Turn a hand-written Rust or Go function into a vandorf proc with small leaf funcs, keeping what it does. Use when a func in a vandorf project has grown branches, loops or I/O that should be in the graph, or when moving existing code into vandorf.
---

# Turn a function into a proc

Read the `vandorf` skill first if you haven't, and its `idioms.md`.

1. **Pin down what it does now.** Find or write tests that call it, with a
   case for each branch and for its errors. They must pass before and after.
2. **Mark up the function.** Go through it and label each part:
   - a decision the reader cares about → a `switch`;
   - a loop → a back edge carrying its variables, or `for each` if the rounds
     are independent;
   - I/O, time, randomness, global state → a func of an interface;
   - a stretch of plain computation → one leaf func;
   - an early return → an edge to `id(value)`;
   - an error the caller handles → a value (an enum) to switch on; one nobody
     handles → leave it as the leaf's error.
3. **List the variables that live across parts.** They become reads of earlier
   nodes, or fields of the loop's state struct.
4. **Write the proc** with those funcs. Give the leaves small signatures: only
   what each uses. Turn the function's comment into the proc's doc comment.
5. `vcc check`, `vcc graph <Proc>`, compare with the original branch by branch.
6. **Move the code into the leaves**, using the signatures `vcc build` prints.
   Cut and paste, don't rewrite. Delete the old function and point its callers
   at the proc: `run_<proc>` / `Run<Proc>` from code, an edge from `.sys`.
7. Run the tests from step 1.

For example, this function:

```rust
pub fn retry_fetch(url: &str) -> Result<String, String> {
    for attempt in 0..3 {
        let r = http_get(url);
        if r.status == 200 {
            return Ok(clean(&r.body));
        }
        if r.status != 503 {
            return Err(format!("status {}", r.status));
        }
        sleep_secs(1 << attempt);
    }
    Err("gave up".into())
}
```

has a loop over `attempt`, three decisions and two kinds of I/O. As a proc:

```sys
type Fetched = enum { Body(string), Failed(string) };

interface Net {
	func Get(url: string): { status: int, body: string } = "../rs/src/net.rs:get";
	func Sleep(secs: int) = "../rs/src/net.rs:sleep";
}

// The body at url, cleaned, trying three times while the server is busy.
proc RetryFetch(url: string, attempt: int): Fetched {
	func Clean(body: string): string = "../rs/src/text.rs:clean";
	func Itoa(i: int): string = "../rs/src/text.rs:itoa";
	func Backoff(attempt: int): int = "../rs/src/text.rs:backoff";
	RetryFetch switch {
		(this.attempt == 3) -> id(Failed("gave up")),
		else -> Net.Get(url = this.url)
	};
	Net.Get switch {
		(this.status == 200) -> Clean(body = this.body),
		(this.status != 503) -> id(Failed("status " + Itoa(i = this.status))),
		else -> Net.Sleep(secs = Backoff(attempt = RetryFetch.attempt))
	};
	Clean -> id(Body(this));
	Net.Sleep -> RetryFetch(url = RetryFetch.url, attempt = RetryFetch.attempt + 1);
}
```

Stop when the leaves are one computation each. Don't turn arithmetic or string
work into nodes: a graph of trivial steps is no clearer than the code was.
