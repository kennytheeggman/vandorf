---
name: vandorf-add-backend
description: Add Rust or Go implementations to a vandorf project that has only the other, or implement a func missing in one backend. Use when asked to make a vandorf system build in a second language.
---

# Add a backend

Read the `vandorf` skill first if you haven't, and its `projects.md`, which has
how each language writes vandorf's types.

The `.sys` files don't change, but for each func's list of implementations:
both backends run the same graph.

1. **Make the crate or module**, which vcc doesn't:
   - Rust: `Cargo.toml` (edition 2024) and `src/lib.rs` with `pub mod app;` and
     a `mod` line for each file of implementations.
   - Go: `go.mod`, and a directory for the code package.
2. **Add the target** to `vandorf.toml`, with its commands:

   ```toml
   [go]
   out = "go/app"
   post = ["go build -C ./go ./..."]
   test = ["go test -C ./go ./..."]
   ```

3. **Name an implementation for every func**, next to the one it has. Paths are
   relative to the `.sys` file, and the extension says which backend uses it:

   ```sys
   func Words(text: string): []string = "../rs/src/impls.rs:words", "../go/app/impl.go:Words";
   ```

   A func left without one calls a stub that fails when it's reached. That's
   fine while you work, not when you're done: `vcc graph` shows each func's
   implementations.
4. **`vcc build`** prints the signature of each function that's missing. Write
   them. Port what the other backend's do, not what you'd guess they do: read
   them, their errors included.
5. **Mind the differences.** Rust's `string` and arrays are shared and
   immutable; a Go map or slice can be changed by accident, so copy before
   changing one. Go's `len(s)` and indexing are bytes, as `.len` is in both;
   Rust slices of a `str` must end on character boundaries. Maps have no order
   in Go: sort the keys when order shows. Integers are 64-bit in both.
6. **Port the tests too**, with the same cases, and check both backends give
   the same answers. `vcc test` runs every backend's.

Add the generated paths to `.gitignore` (see `projects.md`).
