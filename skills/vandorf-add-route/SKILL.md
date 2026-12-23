---
name: vandorf-add-route
description: Add an HTTP route or a server to a vandorf project ([http.*] in vandorf.toml). Use when asked for an endpoint, API or page served by a vandorf system.
---

# Add an HTTP route

Read the `vandorf` skill first if you haven't, and its `projects.md`.

1. **Pick the kind.**
   - `routes`: JSON in, JSON out. The proc has ordinary parameters and result.
     Use this unless you need something it can't do.
   - `raw`: the proc gets the whole request and gives the whole response. For
     status codes, headers, or anything that isn't JSON.
   - `static`: a file, embedded in the executable.
2. **Write the proc.** Its parameters are the fields of the JSON body, or of
   the query string (`?name=x&times=2`). For a `routes` proc, a failure is a
   500 with the error's text: when the caller should be told what's wrong,
   return an enum that says so.
3. **Add it to `vandorf.toml`**, as `"METHOD /path" = "Proc"`:

   ```toml
   [http.api]
   addr = "127.0.0.1:8099"
   routes = { "GET /api/hello" = "Hello", "POST /api/orders" = "AddOrder" }
   ```

   Paths are exact: there are no path parameters. Take the id in the query or
   the body.
4. If the server has a `setup`, every route's proc must also take `ctx`, of
   exactly the setup proc's type.
5. `vcc check`, `vcc build`, implement the funcs.
6. **Try it.** Run the server the build made (Rust `rs/target/debug/<name>`, Go
   `go run ./cmd/<name>`; `--addr` picks another address) and use curl:

   ```
   curl -s 'localhost:8099/api/hello?name=ada&times=2'
   curl -s localhost:8099/api/orders -d '{"item": "tea", "count": 2}'
   ```

   A 400 says which field didn't decode.

```sys
type Order = { item: string, count: int };
type Added = enum { Order({ id: int }), Invalid(string) };

interface Orders {
	// Keeps an order, giving its id.
	func Add(o: Order): int = "../rs/src/orders.rs:add";
}

// Serves POST /api/orders: {"Order": {"id": 7}}, or {"Invalid": "why"}.
proc AddOrder(item: string, count: int): Added {
	AddOrder switch {
		(this.item == "") -> id(Invalid("no item")),
		(this.count < 1) -> id(Invalid("count must be at least 1")),
		else -> Orders.Add(o = { item = this.item, count = this.count })
	};
	Orders.Add -> id(Order({ id = this }));
}
```
