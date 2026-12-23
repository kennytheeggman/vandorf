---
name: vandorf-add-proc
description: Add a new proc, or a new step or branch in a proc, to an existing vandorf system (.sys files). Use when asked for new behaviour in a vandorf project.
---

# Add a proc to a vandorf system

Read the `vandorf` skill first if you haven't, and its `language.md`.

1. **See what's there.** `vcc check` must be clean before you start. `vcc
   graph` lists every proc with its signature and file. Look for types, funcs
   and interfaces to reuse: all `.sys` files share one namespace, so a second
   `type Item` is an error, and a second func that does the same is a waste.
2. **Decide the graph before writing it.** What are the inputs and the
   result? What steps, what decisions, what repeats? Each decision is a
   `switch`, each repetition a back edge or a `for each`, each touch of the
   outside world an interface's func.
3. **Write the declaration first**: a doc comment, parameters, the result
   type, then the funcs it needs with their implementation paths, following
   the paths other funcs in the project use.
4. **Write the edges**, starting from the proc's own name. Then hook it in:
   the caller's edge, a `[bin]`, or a route in `vandorf.toml`.
5. **`vcc check`**, fix, and repeat until clean (see `vandorf-fix-check`).
6. **`vcc graph <Proc>`**: is every node you wrote in it? One that's missing
   is one nothing leads to. Does every branch end where you meant?
7. **`vcc build`** and implement the funcs from the signatures it prints, in
   every backend `vandorf.toml` has.
8. **Test the proc** through `run_<proc>` (Rust) or `Run<Proc>` (Go): one test
   per way through the graph, so per arm of each switch. Then `vcc test`.

To add a step in the middle of a proc, point the edge before it at the new
node, and give the new node the old edge. What used `this` after it now sees
the new node's output: read the earlier node by name instead.

```sys
proc Greet(name: string): string {
	func Clean(name: string): string;
	func Shout(text: string): string;
	Greet -> Clean(name = this.name);
	// Added: Clean led straight to id("hello " + this).
	Clean -> Shout(text = "hello " + this);
	Shout -> id(this + " (" + Clean + ")");
}
```
